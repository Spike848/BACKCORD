//! Stream Deck (Plugins): what Elgato's Discord plugin asks of the local
//! RPC server beyond the call's mute and deafen, answered while its switch
//! is on (`own_activity::stream_deck`): the servers and their channels
//! for its pickers, a text channel to open, the soundboard's sounds and
//! one to play, and voice settings in the whole shape Discord gives, of
//! which only mute and deafen are BACKCORD's to tell or change.
//! Commands and payloads: https://docs.discord.food/topics/rpc.

use serde_json::{Value, json};

use crate::{
    service::{RpcVoice, Snapshot},
    soundboard::Sound,
};

/// Whether these are answered.
pub(super) fn on() -> bool {
    crate::own_activity::stream_deck_on()
}

/// GET_GUILDS: the account's servers.
pub(super) fn guilds(snapshot: &Snapshot) -> Value {
    let guilds: Vec<Value> = snapshot
        .servers
        .iter()
        .filter(|server| !server.server.unavailable)
        .map(|server| guild(&server.server))
        .collect();
    json!({"guilds": guilds})
}

fn guild(server: &crate::ready::Server) -> Value {
    json!({"id": server.id, "name": server.name, "icon_url": server.icon})
}

/// GET_GUILD: one server; none for one this account isn't in.
pub(super) fn guild_of(snapshot: &Snapshot, id: &str) -> Option<Value> {
    let server = snapshot.servers.iter().find(|server| server.id == id)?;
    let mut guild = guild(&server.server);
    guild["members"] = json!([]);
    Some(guild)
}

/// GET_CHANNELS: a server's text and voice channels, in its order.
pub(super) fn channels(snapshot: &Snapshot, guild: &str) -> Option<Value> {
    let server = snapshot.servers.iter().find(|server| server.id == guild)?;
    let listed = |channels: &[crate::ready::Channel], kind: u8| -> Vec<Value> {
        channels
            .iter()
            .map(|channel| {
                json!({"id": channel.id, "name": channel.name,
                    "type": channel.channel_type.unwrap_or(kind)})
            })
            .collect()
    };
    let mut channels = listed(&server.server.text_channels, 0);
    channels.extend(listed(&server.server.voice_channels, 2));
    Some(json!({"channels": channels}))
}

/// SELECT_TEXT_CHANNEL: the link that opens a text channel or a DM here,
/// with RPC's channel object for it; none for one this account can't see.
pub(super) fn text_channel(snapshot: &Snapshot, id: &str) -> Option<(String, Value)> {
    for server in &snapshot.servers {
        if let Some(channel) = server
            .server
            .text_channels
            .iter()
            .find(|channel| channel.id == id)
        {
            return Some((
                format!("https://discord.com/channels/{}/{id}", server.id),
                json!({"id": id, "guild_id": server.id, "name": channel.name,
                    "type": channel.channel_type.unwrap_or(0),
                    "topic": channel.topic.as_deref().unwrap_or(""),
                    "position": channel.position, "messages": [], "voice_states": []}),
            ));
        }
    }
    let conversation = snapshot.conversations.iter().find(|c| c.id == id)?;
    Some((
        format!("https://discord.com/channels/@me/{id}"),
        json!({"id": id, "guild_id": null, "name": conversation.name,
            "type": if conversation.group { 3 } else { 1 }, "topic": "",
            "position": 0, "messages": [], "voice_states": []}),
    ))
}

/// A sound as GET_SOUNDBOARD_SOUNDS lists it; Discord's own have "0" for
/// their server.
pub(super) fn sound(sound: &Sound) -> Value {
    json!({
        "name": sound.name,
        "sound_id": sound.id,
        "volume": sound.volume,
        "emoji_id": sound.emoji_id,
        "emoji_name": sound.emoji_name,
        "guild_id": sound.guild.as_deref().unwrap_or("0"),
        "available": sound.available,
        "user_id": sound.user,
    })
}

/// The sound PLAY_SOUNDBOARD_SOUND names: its id, and its server unless
/// it's one of Discord's own ("0" or "DEFAULT").
pub(super) fn asked_sound(args: &Value) -> Option<Sound> {
    let digits =
        |id: &&str| !id.is_empty() && id.len() <= 20 && id.bytes().all(|b| b.is_ascii_digit());
    let id = args["sound_id"].as_str().filter(digits)?;
    let guild = args["guild_id"]
        .as_str()
        .or_else(|| args["source_guild_id"].as_str())
        .filter(|guild| *guild != "0")
        .filter(digits);
    Some(Sound {
        id: id.to_owned(),
        name: args["name"].as_str().unwrap_or_default().to_owned(),
        guild: guild.map(str::to_owned),
        volume: 1.0,
        emoji_id: None,
        emoji_name: None,
        available: true,
        user: None,
    })
}

/// Voice settings in the shape Discord's client gives them, for a plugin
/// that reads more than mute and deafen: the rest says voice activity on
/// the default devices, whatever BACKCORD's own settings are.
pub(super) fn settings(call: &RpcVoice) -> Value {
    let device = || {
        json!({"available_devices": [{"id": "default", "name": "Default"}],
        "device_id": "default", "volume": 100.0})
    };
    json!({
        "mute": call.mute,
        "deaf": call.deaf,
        "input": device(),
        "output": device(),
        "mode": {"type": "VOICE_ACTIVITY", "auto_threshold": true, "threshold": -60.0,
            "shortcut": [], "delay": 0.0},
        "automatic_gain_control": true,
        "echo_cancellation": true,
        "noise_suppression": true,
        "qos": false,
        "silence_warning": false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sound_asked_for_names_its_server_unless_discords_own() {
        let own = asked_sound(&json!({"sound_id": "1", "guild_id": "DEFAULT", "name": "quack"}))
            .expect("a sound");
        assert_eq!((own.id.as_str(), own.guild.as_deref()), ("1", None));
        assert_eq!(own.name, "quack");
        let own = asked_sound(&json!({"sound_id": "1", "guild_id": "0"})).expect("a sound");
        assert_eq!(own.guild, None);
        let servers = asked_sound(&json!({"sound_id": "22", "guild_id": "10"})).expect("a sound");
        assert_eq!(servers.guild.as_deref(), Some("10"));
        assert_eq!(asked_sound(&json!({"sound_id": "../x"})), None);
        assert_eq!(asked_sound(&json!({})), None);
        assert_eq!(sound(&servers)["guild_id"], "10");
        assert_eq!(sound(&own)["guild_id"], "0");
    }

    #[test]
    fn voice_settings_keep_discords_shape_around_mute_and_deafen() {
        let told = settings(&RpcVoice {
            mute: true,
            ..Default::default()
        });
        assert_eq!(told["mute"], true);
        assert_eq!(told["deaf"], false);
        assert_eq!(told["mode"]["type"], "VOICE_ACTIVITY");
        assert_eq!(told["input"]["device_id"], "default");
    }

    #[test]
    fn servers_and_channels_are_listed_for_the_pickers() {
        let ready = json!({"session_id": "s", "user": {"id": "1", "username": "me"},
            "guilds": [{"id": "10", "name": "Server", "properties": {"id": "10", "name": "Server"},
                "channels": [
                    {"id": "11", "type": 0, "name": "general", "position": 0},
                    {"id": "12", "type": 2, "name": "Lounge", "position": 1}]}]});
        let snapshot = crate::service::snapshot_of_ready(&ready);
        let listed = guilds(&snapshot);
        assert_eq!(listed["guilds"][0]["id"], "10");
        assert_eq!(listed["guilds"][0]["name"], "Server");
        let listed = channels(&snapshot, "10").expect("its channels");
        assert_eq!(
            listed["channels"],
            json!([{"id": "11", "name": "general", "type": 0},
                {"id": "12", "name": "Lounge", "type": 2}])
        );
        assert_eq!(channels(&snapshot, "99"), None);
        let (link, channel) = text_channel(&snapshot, "11").expect("it opens");
        assert_eq!(link, "https://discord.com/channels/10/11");
        assert_eq!(channel["name"], "general");
        assert_eq!(text_channel(&snapshot, "12"), None, "a voice channel");
        assert_eq!(guild_of(&snapshot, "10").expect("it")["members"], json!([]));
    }
}
