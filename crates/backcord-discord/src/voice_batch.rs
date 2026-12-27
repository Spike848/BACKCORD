//! VOICE_STATE_UPDATE_BATCH, several voice states in one event. Discord sends
//! it for calls and documents it nowhere, so it's read by what a voice state
//! is wherever the event holds it: an object of a list with `user_id` and
//! `channel_id`, as in GUILD_CREATE's `voice_states`, its server its own
//! `guild_id` or that of what holds it. Each goes on as a VOICE_STATE_UPDATE.
//!
//! What isn't understood is left: a `channel_id` that isn't there isn't a
//! null one, so nobody leaves a call by guess. "What Discord changed" then has
//! the event's fields, until one is read whole.

use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
};

use serde_json::Value;

use crate::{changes, event::Event};

/// How deep lists of voice states are looked for: in the event, in one of its
/// fields, or in each of a list of servers there.
const DEEP: usize = 5;

/// What a batch has.
#[derive(Debug, Default)]
pub(crate) struct Batch {
    /// The states understood, in order, each as VOICE_STATE_UPDATE has it.
    pub(crate) states: Vec<Value>,
    /// Something in it looks like a voice state, or a list of them, that
    /// couldn't be read.
    left: bool,
    /// It has a list of voice states, by its name, be it empty.
    listed: bool,
}

/// An id, as Discord sends them.
fn id(value: &Value) -> Option<&str> {
    value
        .as_str()
        .filter(|id| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()))
}

/// Finds the voice states in a batch's data.
pub(crate) fn read(data: &Value) -> Batch {
    let mut batch = Batch::default();
    batch.look(data, "", None, DEEP);
    batch
}

impl Batch {
    /// Looks in `value`, called `name` in what holds it, whose server is
    /// `guild`.
    fn look(&mut self, value: &Value, name: &str, guild: Option<&str>, deep: usize) {
        if deep == 0 {
            return;
        }
        match value {
            Value::Object(fields) => {
                for (name, inner) in fields {
                    if inner.is_array() || inner.is_object() {
                        self.look(inner, name, id(&value["guild_id"]).or(guild), deep - 1);
                    }
                }
            }
            Value::Array(items) => {
                let named = name.contains("voice_state");
                self.listed |= named;
                for item in items {
                    if item.get("user_id").is_some() {
                        match state(item, guild) {
                            Some(state) => self.states.push(state),
                            // Others than voice states name a person too.
                            None => self.left |= named || item.get("session_id").is_some(),
                        }
                        continue;
                    }
                    let before = self.states.len();
                    if item.is_object() {
                        // A server of a list of them has its id as `id`.
                        let server = matches!(name, "guilds" | "servers")
                            .then(|| id(&item["id"]))
                            .flatten();
                        self.look(item, name, server.or(guild), deep - 1);
                    }
                    self.left |= named && self.states.len() == before;
                }
            }
            _ => {}
        }
    }
}

/// `item` as VOICE_STATE_UPDATE's data, if it says who, where and in which
/// server, a null one being a DM's.
fn state(item: &Value, holder: Option<&str>) -> Option<Value> {
    id(&item["user_id"])?;
    let channel = item.get("channel_id")?;
    if !channel.is_null() {
        id(channel)?;
    }
    let guild = id(&item["guild_id"]).or(holder);
    if guild.is_none() && !item.get("guild_id").is_some_and(Value::is_null) {
        return None;
    }
    let mut state = item.clone();
    if let Some(guild) = guild {
        state["guild_id"] = guild.into();
    }
    Some(state)
}

/// The states of a batch's `data`, in order, each as VOICE_STATE_UPDATE has
/// it, and notes for "What Discord changed" whether it could be read. `me` is
/// this account: a state of its own without its session is left, as it can't
/// tell this BACKCORD's call from another client's.
pub(crate) fn expand(data: &Value, me: &str) -> Vec<Value> {
    let mut batch = read(data);
    let found = batch.states.len();
    batch
        .states
        .retain(|state| state["user_id"] != me || state["session_id"].is_string());
    batch.left |= batch.states.len() != found;
    let event = Event::VoiceStateUpdateBatch;
    if batch.left || (batch.states.is_empty() && !batch.listed) {
        changes::event_with(event.name(), data);
    } else if !batch.states.is_empty() {
        changes::event_read(event.name());
    }
    batch.states
}

/// The most people whose last voice state is remembered.
const MOST: usize = 10_000;

/// The last voice state heard of each person in each server, so that one that
/// comes both alone and in a batch is told once.
#[derive(Default)]
pub(crate) struct Heard(HashMap<u64, (u64, bool)>);

impl Heard {
    /// Takes in a voice state, `batched` or alone: whether it's the one heard
    /// last, and either came in a batch.
    pub(crate) fn again(&mut self, state: &Value, batched: bool) -> bool {
        let whose = print(|hasher| {
            state["guild_id"].as_str().hash(hasher);
            state["user_id"].as_str().hash(hasher);
        });
        let says = print(|hasher| {
            let channel = state["channel_id"].as_str();
            channel.hash(hasher);
            // Out of voice, nothing else matters.
            if channel.is_none() {
                return;
            }
            for text in ["session_id", "request_to_speak_timestamp"] {
                state[text].as_str().hash(hasher);
            }
            for flag in [
                "self_mute",
                "self_deaf",
                "self_video",
                "self_stream",
                "mute",
                "deaf",
                "suppress",
            ] {
                (state[flag] == true).hash(hasher);
            }
        });
        if self.0.len() >= MOST && !self.0.contains_key(&whose) {
            self.0.clear();
        }
        self.0
            .insert(whose, (says, batched))
            .is_some_and(|(last, was_batched)| last == says && (batched || was_batched))
    }
}

fn print(of: impl FnOnce(&mut DefaultHasher)) -> u64 {
    let mut hasher = DefaultHasher::new();
    of(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// Who, where and in which server, of each state read.
    fn told(data: &Value) -> Vec<(String, Option<String>, Option<String>)> {
        let text = |value: &Value| value.as_str().map(str::to_owned);
        read(data)
            .states
            .iter()
            .map(|state| {
                let who = text(&state["user_id"]).unwrap();
                (who, text(&state["channel_id"]), text(&state["guild_id"]))
            })
            .collect()
    }

    fn one(
        who: &str,
        channel: Option<&str>,
        guild: Option<&str>,
    ) -> (String, Option<String>, Option<String>) {
        (who.into(), channel.map(Into::into), guild.map(Into::into))
    }

    #[test]
    fn states_are_found_wherever_a_batch_holds_them() {
        let bare = json!([
            {"user_id": "1", "channel_id": "11"},
            {"user_id": "2", "channel_id": null},
        ]);
        let own = json!([
            {"user_id": "1", "channel_id": "11", "guild_id": "10"},
            {"user_id": "2", "channel_id": null, "guild_id": "10"},
        ]);
        let wanted = [one("1", Some("11"), Some("10")), one("2", None, Some("10"))];
        for data in [
            own.clone(),
            json!({"voice_states": own}),
            json!({"guild_id": "10", "voice_states": bare}),
            json!({"guild_id": "10", "updates": bare}),
            json!({"data": {"guild_id": "10", "voice_states": bare}}),
            json!({"guilds": [{"id": "10", "voice_states": bare}]}),
            json!({"guilds": [{"guild_id": "10", "voice_states": bare}]}),
            json!({"voice_states": [{"guild_id": "10", "states": bare}]}),
            json!([{"guild_id": "10", "voice_states": bare}]),
        ] {
            assert_eq!(told(&data), wanted, "{data}");
            assert!(!read(&data).left, "{data}");
        }
        // A state's own server goes before its holder's; a null one is a DM's.
        let mixed = json!({"guild_id": "10", "voice_states": [
            {"user_id": "1", "channel_id": "21", "guild_id": "20"}]});
        assert_eq!(told(&mixed), [one("1", Some("21"), Some("20"))]);
        let call =
            json!({"voice_states": [{"user_id": "1", "channel_id": "31", "guild_id": null}]});
        assert_eq!(told(&call), [one("1", Some("31"), None)]);
    }

    #[test]
    fn what_isnt_understood_moves_nobody() {
        for data in [
            Value::Null,
            json!("hello"),
            json!([1, "2", null]),
            json!({"voice_states": {"1": {"channel_id": "11"}}}),
            // No channel isn't a null one.
            json!({"guild_id": "10", "voice_states": [{"user_id": "1"}]}),
            json!({"guild_id": "10", "voice_states": [{"user_id": "1", "channel_id": 11}]}),
            json!({"guild_id": "10", "voice_states": [{"user_id": 1, "channel_id": "11"}]}),
            // Neither it nor what holds it says the server.
            json!({"voice_states": [{"user_id": "1", "channel_id": null}]}),
            json!({"guild_id": "10", "removed_voice_states": ["1"]}),
        ] {
            assert!(read(&data).states.is_empty(), "{data}");
        }
        // The rest of a batch is read, and what's left is told.
        let batch = read(&json!({"guild_id": "10", "voice_states": [
            {"user_id": "1"}, {"user_id": "2", "channel_id": "11"}]}));
        assert_eq!((batch.states.len(), batch.left), (1, true));
        // Members beside them aren't voice states.
        let batch = read(
            &json!({"guild_id": "10", "members": [{"user_id": "2", "roles": []}],
            "voice_states": [{"user_id": "2", "channel_id": "11"}]}),
        );
        assert_eq!((batch.states.len(), batch.left), (1, false));
    }

    #[test]
    fn a_batch_is_told_as_new_until_its_read() {
        changes::on_this_thread_alone();
        let odd = json!({"guild_id": "10", "voice_states": [{"place": "11", "user_id": "1"}]});
        assert!(expand(&odd, "7").is_empty());
        assert!(expand(&odd, "7").is_empty());
        let noted = changes::list();
        assert_eq!((noted.len(), noted[0].count), (1, 2));
        assert_eq!(
            noted[0].fields_text(),
            "guild_id: text, voice_states: list, voice_states[]: object, \
             voice_states[].place: text, voice_states[].user_id: text"
        );
        // This account's own, without a session, isn't guessed at.
        let own = json!({"guild_id": "10", "voice_states": [{"user_id": "7", "channel_id": null}]});
        assert!(expand(&own, "7").is_empty());
        assert_eq!(changes::list()[0].count, 3);
        let read =
            json!({"guild_id": "10", "voice_states": [{"user_id": "1", "channel_id": "11"}]});
        assert_eq!(expand(&read, "7").len(), 1);
        assert!(changes::list().is_empty());
        // Nor is an empty list news.
        assert!(expand(&json!({"guild_id": "10", "voice_states": []}), "7").is_empty());
        assert!(changes::list().is_empty());
    }

    #[test]
    fn a_state_alone_and_in_a_batch_is_heard_once() {
        let state = |channel: Option<&str>, muted: bool| json!({"guild_id": "10", "user_id": "1", "channel_id": channel, "self_mute": muted});
        let mut heard = Heard::default();
        assert!(!heard.again(&state(Some("11"), false), false));
        assert!(heard.again(&state(Some("11"), false), true));
        assert!(heard.again(&state(Some("11"), false), false));
        // Alone twice, as before there were batches.
        assert!(!heard.again(&state(Some("11"), false), false));
        assert!(!heard.again(&state(Some("11"), true), true));
        assert!(!heard.again(&state(None, false), true));
        assert!(heard.again(&state(None, true), false), "out is out");
        assert!(!heard.again(&state(Some("11"), true), true), "back again");
        let mut elsewhere = state(Some("11"), true);
        elsewhere["guild_id"] = "20".into();
        assert!(!heard.again(&elsewhere, true));
    }
}
