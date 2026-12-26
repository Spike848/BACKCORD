//! The call as RPC tells of it: channels, who is in them, who speaks, and
//! this account's mute and deafen.

use std::collections::HashMap;

use serde_json::{Value, json};

use crate::service::{RpcVoice, Snapshot, VoiceMember};

/// The voice channel this account is in on this session.
pub(super) fn own_channel(snapshot: &Snapshot) -> Option<&str> {
    let me = snapshot.user_id.as_deref()?;
    snapshot
        .voice
        .iter()
        .find(|(_, members)| {
            members
                .iter()
                .any(|member| member.user_id == me && !member.elsewhere)
        })
        .map(|(channel, _)| channel.as_str())
}

/// The server a voice channel is in, or `Some(None)` for a DM's call; none
/// for a channel this account can't see.
pub(super) fn guild(snapshot: &Snapshot, channel: &str) -> Option<Option<String>> {
    if let Some(server) = snapshot.servers.iter().find(|server| {
        server
            .server
            .voice_channels
            .iter()
            .any(|found| found.id == channel)
    }) {
        return Some(Some(server.server.id.clone()));
    }
    snapshot
        .conversations
        .iter()
        .any(|conversation| conversation.id == channel)
        .then_some(None)
}

/// RPC's channel object, with who is in it.
pub(super) fn channel(snapshot: &Snapshot, id: &str) -> Option<Value> {
    let states: Vec<Value> = snapshot
        .voice
        .get(id)
        .map(|members| members.iter().map(voice_state).collect())
        .unwrap_or_default();
    for server in &snapshot.servers {
        if let Some(found) = server.server.voice_channels.iter().find(|c| c.id == id) {
            return Some(json!({
                "id": id, "guild_id": server.server.id, "name": found.name,
                "type": found.channel_type.unwrap_or(2), "topic": found.topic.as_deref().unwrap_or(""),
                "bitrate": 64000, "user_limit": 0, "position": found.position,
                "voice_states": states, "messages": [],
            }));
        }
    }
    let conversation = snapshot.conversations.iter().find(|c| c.id == id)?;
    Some(json!({
        "id": id, "guild_id": null, "name": conversation.name,
        "type": if conversation.group { 3 } else { 1 }, "topic": "",
        "bitrate": 64000, "user_limit": 0, "position": 0,
        "voice_states": states, "messages": [],
    }))
}

/// RPC's voice state of someone in a channel.
fn voice_state(member: &VoiceMember) -> Value {
    // Their avatar's hash, from its address.
    let avatar = member
        .avatar
        .split("/avatars/")
        .nth(1)
        .and_then(|rest| rest.split('/').nth(1))
        .and_then(|file| file.split('.').next())
        .filter(|hash| !hash.is_empty());
    json!({
        "nick": member.name,
        "mute": false,
        "volume": 100,
        "pan": {"left": 1.0, "right": 1.0},
        "voice_state": {
            "mute": member.server_muted,
            "deaf": member.server_deafened,
            "self_mute": member.muted && !member.server_muted,
            "self_deaf": member.deafened && !member.server_deafened,
            "suppress": member.suppressed,
        },
        "user": {"id": member.user_id, "username": member.name, "discriminator": "0",
            "avatar": avatar, "bot": false},
    })
}

/// RPC's voice settings: only mute and deafen, which BACKCORD shares.
pub(super) fn settings(call: &RpcVoice) -> Value {
    // Stream Deck: in the whole shape Discord's client gives them.
    if super::stream_deck::on() {
        return super::stream_deck::settings(call);
    }
    json!({"mute": call.mute, "deaf": call.deaf})
}

/// The call as a client was last told of it.
#[derive(Default)]
pub(super) struct Seen {
    channel: Option<String>,
    mute_deaf: Option<(bool, bool)>,
    states: HashMap<String, Vec<(String, Value)>>,
    speaking: HashMap<String, Vec<String>>,
}

fn dispatch(event: &str, data: Value) -> Value {
    json!({"cmd": "DISPATCH", "evt": event, "nonce": null, "data": data})
}

impl Seen {
    /// The events the subscriptions want for what changed since last time.
    pub(super) fn changes(
        &mut self,
        snapshot: &Snapshot,
        call: &RpcVoice,
        subscribed: &[(String, Option<String>)],
    ) -> Vec<Value> {
        let wants = |event: &str, channel: Option<&str>| {
            subscribed
                .iter()
                .any(|(e, c)| e == event && c.as_deref() == channel)
        };
        let mut out = Vec::new();
        let own = own_channel(snapshot).map(str::to_owned);
        if self.channel != own {
            if wants("VOICE_CHANNEL_SELECT", None) {
                let guild = own
                    .as_deref()
                    .and_then(|channel| guild(snapshot, channel))
                    .flatten();
                out.push(dispatch(
                    "VOICE_CHANNEL_SELECT",
                    json!({"channel_id": own, "guild_id": guild}),
                ));
            }
            self.channel.clone_from(&own);
        }
        let mute_deaf = Some((call.mute, call.deaf));
        if self.mute_deaf != mute_deaf {
            if self.mute_deaf.is_some() && wants("VOICE_SETTINGS_UPDATE", None) {
                out.push(dispatch("VOICE_SETTINGS_UPDATE", settings(call)));
            }
            self.mute_deaf = mute_deaf;
        }
        let channels: Vec<&str> = subscribed
            .iter()
            .filter_map(|(_, channel)| channel.as_deref())
            .collect();
        self.states
            .retain(|channel, _| channels.contains(&channel.as_str()));
        self.speaking
            .retain(|channel, _| channels.contains(&channel.as_str()));
        for channel in channels {
            let now: Vec<(String, Value)> = snapshot
                .voice
                .get(channel)
                .map(|members| {
                    members
                        .iter()
                        .map(|member| (member.user_id.clone(), voice_state(member)))
                        .collect()
                })
                .unwrap_or_default();
            if let Some(before) = self.states.get(channel) {
                for (user, state) in &now {
                    match before.iter().find(|(other, _)| other == user) {
                        None if wants("VOICE_STATE_CREATE", Some(channel)) => {
                            out.push(dispatch("VOICE_STATE_CREATE", state.clone()));
                        }
                        Some((_, old))
                            if old != state && wants("VOICE_STATE_UPDATE", Some(channel)) =>
                        {
                            out.push(dispatch("VOICE_STATE_UPDATE", state.clone()));
                        }
                        _ => {}
                    }
                }
                for (user, state) in before {
                    if !now.iter().any(|(other, _)| other == user)
                        && wants("VOICE_STATE_DELETE", Some(channel))
                    {
                        out.push(dispatch("VOICE_STATE_DELETE", state.clone()));
                    }
                }
            }
            self.states.insert(channel.to_owned(), now);
            let speaking: Vec<String> = if own.as_deref() == Some(channel) {
                call.speaking.clone()
            } else {
                Vec::new()
            };
            if let Some(before) = self.speaking.get(channel) {
                for user in speaking.iter().filter(|user| !before.contains(user)) {
                    if wants("SPEAKING_START", Some(channel)) {
                        out.push(dispatch(
                            "SPEAKING_START",
                            json!({"channel_id": channel, "user_id": user}),
                        ));
                    }
                }
                for user in before.iter().filter(|user| !speaking.contains(user)) {
                    if wants("SPEAKING_STOP", Some(channel)) {
                        out.push(dispatch(
                            "SPEAKING_STOP",
                            json!({"channel_id": channel, "user_id": user}),
                        ));
                    }
                }
            }
            self.speaking.insert(channel.to_owned(), speaking);
        }
        out
    }
}
