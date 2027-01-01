//! Surveillance, in Plugins: a panel of what the people and servers chosen
//! do, as the gateway already tells this account (messages, edits, status,
//! voice, typing, arrivals and departures), newest first, kept only in
//! memory on this PC. Nothing is asked of Discord for it.
//!
//! It also tells Message Statistics of each message this account sends,
//! from any of its devices, and Backy Scanner's Presence Lab and Stalking of
//! each event, while one logs presence changes or stalks someone.

use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Mutex, RwLock,
        atomic::{AtomicBool, Ordering},
    },
};

use serde_json::Value;

/// The events kept.
pub const KEPT: usize = 400;

/// What Surveillance watches: people and servers by id.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Watch {
    pub people: Vec<String>,
    pub servers: Vec<String>,
}

/// Something seen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    /// When, in Unix milliseconds.
    pub at: u64,
    /// Who, by name as the event gave it, else their id.
    pub who: String,
    pub user: String,
    /// What happened, in English for the window to translate.
    pub what: &'static str,
    /// What else there is to say: the message's text, the status.
    pub detail: String,
    pub server: String,
    pub channel: String,
}

/// Shared, so each event takes it without copying its lists.
static WATCH: RwLock<Option<std::sync::Arc<Watch>>> = RwLock::new(None);
static SEEN: Mutex<VecDeque<Seen>> = Mutex::new(VecDeque::new());
/// The status each watched person last had, so only changes show.
static STATUS: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);
/// When each watched person was last seen typing, so a long stretch of
/// typing shows once.
static TYPING: Mutex<Option<HashMap<String, u64>>> = Mutex::new(None);
/// The voice channel each person was last seen in: a mute, or a camera,
/// tells of them anew.
static VOICE: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);
static COUNTS_SENT: AtomicBool = AtomicBool::new(false);
static ON_SENT: RwLock<Option<fn()>> = RwLock::new(None);
/// Stalking's ear for every event, while it stalks someone.
static ON_EVENT: RwLock<Option<Hears>> = RwLock::new(None);
/// What hears an event: its name, and what came.
type Hears = fn(&str, &Value);
/// The last messages counted, so one heard twice counts once.
static COUNTED: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());

/// Sets what Surveillance watches; none turns it off and forgets what it saw.
pub fn set(watch: Option<Watch>) {
    let off = watch.is_none();
    *WATCH.write().unwrap_or_else(|p| p.into_inner()) = watch.map(std::sync::Arc::new);
    if off {
        leave_account();
    }
}

/// Forgets what was seen, and the statuses and typing it goes by, as it's
/// turned off or BACKCORD leaves its account: what one account saw isn't the
/// next one's, and a status kept would hide the first one after.
pub fn leave_account() {
    clear();
    *STATUS.lock().unwrap_or_else(|p| p.into_inner()) = None;
    *TYPING.lock().unwrap_or_else(|p| p.into_inner()) = None;
    *VOICE.lock().unwrap_or_else(|p| p.into_inner()) = None;
}

/// What happens with each message this account sends: none stops counting.
pub fn on_sent(hook: Option<fn()>) {
    COUNTS_SENT.store(hook.is_some(), Ordering::Relaxed);
    *ON_SENT.write().unwrap_or_else(|p| p.into_inner()) = hook;
}

/// What hears every event as it came, by its name: none stops it.
pub fn on_event(hook: Option<Hears>) {
    *ON_EVENT.write().unwrap_or_else(|p| p.into_inner()) = hook;
}

/// What was seen, newest first.
pub fn seen() -> Vec<Seen> {
    SEEN.lock()
        .unwrap_or_else(|p| p.into_inner())
        .iter()
        .rev()
        .cloned()
        .collect()
}

/// Forgets what was seen.
pub fn clear() {
    SEEN.lock().unwrap_or_else(|p| p.into_inner()).clear();
}

fn text<'a>(data: &'a Value, path: &[&str]) -> &'a str {
    path.iter()
        .try_fold(data, |value, key| value.get(*key))
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// A gateway event as it came, with this account's user id.
pub fn note(name: &str, data: &Value, me: &str) {
    if COUNTS_SENT.load(Ordering::Relaxed)
        && name == "MESSAGE_CREATE"
        && !me.is_empty()
        && text(data, &["author", "id"]) == me
    {
        count_sent(text(data, &["id"]));
    }
    if let Some(hook) = *ON_EVENT.read().unwrap_or_else(|p| p.into_inner()) {
        hook(name, data);
    }
    let watch = WATCH.read().unwrap_or_else(|p| p.into_inner()).clone();
    if let Some(watch) = watch
        && let Some(seen) = observe(&watch, name, data, crate::service::now_ms())
    {
        let mut kept = SEEN.lock().unwrap_or_else(|p| p.into_inner());
        kept.push_back(seen);
        while kept.len() > KEPT {
            kept.pop_front();
        }
    }
}

fn count_sent(id: &str) {
    {
        let mut counted = COUNTED.lock().unwrap_or_else(|p| p.into_inner());
        if !id.is_empty() {
            if counted.iter().any(|one| one == id) {
                return;
            }
            counted.push_back(id.to_owned());
            while counted.len() > 64 {
                counted.pop_front();
            }
        }
    }
    if let Some(hook) = *ON_SENT.read().unwrap_or_else(|p| p.into_inner()) {
        hook();
    }
}

/// What `watch` makes of the event `name` with `data`, at `at`.
pub fn observe(watch: &Watch, name: &str, data: &Value, at: u64) -> Option<Seen> {
    let server = text(data, &["guild_id"]).to_owned();
    let channel = text(data, &["channel_id"]).to_owned();
    let person = |id: &str| watch.people.iter().any(|one| one == id);
    let in_server = !server.is_empty() && watch.servers.contains(&server);
    let named = |user: &Value| {
        ["global_name", "username"]
            .iter()
            .find_map(|key| {
                user.get(*key)
                    .and_then(Value::as_str)
                    .filter(|n| !n.is_empty())
            })
            .map(str::to_owned)
    };
    let seen = |user: &str, who: Option<String>, what, detail: String| Seen {
        at,
        who: who.unwrap_or_else(|| user.to_owned()),
        user: user.to_owned(),
        what,
        detail,
        server: server.clone(),
        channel: channel.clone(),
    };
    let excerpt = |body: &str| {
        let line = body.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.chars().count() > 120 {
            format!("{}…", line.chars().take(120).collect::<String>())
        } else {
            line
        }
    };
    match name {
        // Discord also sends a whole MESSAGE_UPDATE for a link's embed or a
        // pin, which aren't edits: an edit has its time.
        "MESSAGE_UPDATE" if !data["edited_timestamp"].is_string() => None,
        "MESSAGE_CREATE" | "MESSAGE_UPDATE" => {
            let user = text(data, &["author", "id"]);
            if user.is_empty() || !(person(user) || in_server) {
                return None;
            }
            let what = if name == "MESSAGE_CREATE" {
                "sent a message"
            } else {
                "edited a message"
            };
            Some(seen(
                user,
                data.get("author").and_then(named),
                what,
                excerpt(text(data, &["content"])),
            ))
        }
        "MESSAGE_DELETE" if in_server => {
            Some(seen("", None, "a message was deleted", String::new()))
        }
        "PRESENCE_UPDATE" => {
            let user = text(data, &["user", "id"]);
            if !person(user) {
                return None;
            }
            let status = text(data, &["status"]).to_owned();
            let mut last = STATUS.lock().unwrap_or_else(|p| p.into_inner());
            let last = last.get_or_insert_with(HashMap::new);
            if last.get(user) == Some(&status) {
                return None;
            }
            last.insert(user.to_owned(), status.clone());
            Some(seen(
                user,
                data.get("user").and_then(named),
                "is now",
                status,
            ))
        }
        "VOICE_STATE_UPDATE" => {
            let user = text(data, &["user_id"]);
            if user.is_empty() || !(person(user) || in_server) {
                return None;
            }
            let mut last = VOICE.lock().unwrap_or_else(|p| p.into_inner());
            let last = last.get_or_insert_with(HashMap::new);
            if channel.is_empty() {
                last.remove(user);
            } else if last.insert(user.to_owned(), channel.clone()).as_deref() == Some(&channel) {
                return None;
            }
            let who = data
                .get("member")
                .and_then(|member| member.get("user"))
                .and_then(named);
            Some(if channel.is_empty() {
                seen(user, who, "left voice", String::new())
            } else {
                seen(user, who, "is in voice", String::new())
            })
        }
        "TYPING_START" => {
            let user = text(data, &["user_id"]);
            if !person(user) {
                return None;
            }
            let mut last = TYPING.lock().unwrap_or_else(|p| p.into_inner());
            let last = last.get_or_insert_with(HashMap::new);
            if last
                .get(user)
                .is_some_and(|when| at.saturating_sub(*when) < 30_000)
            {
                return None;
            }
            last.insert(user.to_owned(), at);
            let who = data
                .get("member")
                .and_then(|member| member.get("user"))
                .and_then(named);
            Some(seen(user, who, "started typing", String::new()))
        }
        "GUILD_MEMBER_ADD" | "GUILD_MEMBER_REMOVE" => {
            let user = text(data, &["user", "id"]);
            if !(person(user) || in_server) {
                return None;
            }
            let what = if name == "GUILD_MEMBER_ADD" {
                "joined the server"
            } else {
                "left the server"
            };
            Some(seen(
                user,
                data.get("user").and_then(named),
                what,
                String::new(),
            ))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn watch() -> Watch {
        Watch {
            people: vec!["1".into()],
            servers: vec!["9".into()],
        }
    }

    #[test]
    fn messages_of_those_watched_are_seen() {
        let message = json!({
            "author": { "id": "1", "username": "ann", "global_name": "Ann" },
            "guild_id": "5",
            "channel_id": "6",
            "content": "hello   there"
        });
        let seen = observe(&watch(), "MESSAGE_CREATE", &message, 7).expect("seen");
        assert_eq!(
            (seen.who.as_str(), seen.what, seen.detail.as_str()),
            ("Ann", "sent a message", "hello there")
        );
        let stranger = json!({ "author": { "id": "2" }, "guild_id": "5", "content": "x" });
        assert!(observe(&watch(), "MESSAGE_CREATE", &stranger, 7).is_none());
        let in_server = json!({ "author": { "id": "2" }, "guild_id": "9", "content": "x" });
        assert!(observe(&watch(), "MESSAGE_CREATE", &in_server, 7).is_some());
    }

    #[test]
    fn only_an_update_with_an_edit_time_is_an_edit() {
        let mut message = json!({
            "author": { "id": "1", "username": "ann" },
            "channel_id": "6",
            "content": "a link",
            "edited_timestamp": null
        });
        // A link's embed, or a pin.
        assert!(observe(&watch(), "MESSAGE_UPDATE", &message, 7).is_none());
        message["edited_timestamp"] = json!("2026-12-13T00:00:00+00:00");
        let seen = observe(&watch(), "MESSAGE_UPDATE", &message, 7).expect("an edit");
        assert_eq!(seen.what, "edited a message");
    }

    #[test]
    fn a_status_shows_only_when_it_changes() {
        let presence = json!({ "user": { "id": "1" }, "status": "idle" });
        let first = observe(&watch(), "PRESENCE_UPDATE", &presence, 1);
        assert_eq!(first.map(|seen| seen.detail), Some("idle".to_owned()));
        assert!(observe(&watch(), "PRESENCE_UPDATE", &presence, 2).is_none());
        // Turned off, it forgets: the same one shows once it's on again.
        set(None);
        assert!(observe(&watch(), "PRESENCE_UPDATE", &presence, 3).is_some());
        // So does leaving the account.
        leave_account();
        assert!(observe(&watch(), "PRESENCE_UPDATE", &presence, 4).is_some());
    }

    #[test]
    fn voice_says_joining_and_leaving() {
        let joined = json!({ "user_id": "1", "channel_id": "4", "guild_id": "5" });
        assert_eq!(
            observe(&watch(), "VOICE_STATE_UPDATE", &joined, 1).map(|seen| seen.what),
            Some("is in voice")
        );
        let left = json!({ "user_id": "1", "channel_id": null, "guild_id": "5" });
        assert_eq!(
            observe(&watch(), "VOICE_STATE_UPDATE", &left, 1).map(|seen| seen.what),
            Some("left voice")
        );
    }

    /// Each mute or camera said "is in voice" again, and pushed the rest out.
    #[test]
    fn a_mute_is_no_arrival_in_voice() {
        let watch = Watch {
            servers: vec!["77".into()],
            ..Default::default()
        };
        let state = |channel: Option<&str>, mute: bool| {
            let data = json!({ "user_id": "901", "channel_id": channel, "guild_id": "77", "self_mute": mute });
            observe(&watch, "VOICE_STATE_UPDATE", &data, 1).map(|seen| seen.what)
        };
        assert_eq!(state(Some("4"), false), Some("is in voice"));
        assert_eq!(state(Some("6"), false), Some("is in voice"), "moved");
        assert_eq!(state(None, false), Some("left voice"));
        assert_eq!(state(Some("4"), false), Some("is in voice"), "back");
        // Another test may forget everything at any moment: of many, most
        // say nothing.
        let said = (0..20).filter(|at| state(Some("4"), at % 2 == 0).is_some());
        assert!(said.count() < 10);
    }
}
