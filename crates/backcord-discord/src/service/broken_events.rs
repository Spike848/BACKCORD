//! Broken data for what reads the gateway's events: the account built from a
//! READY with wrong, missing and repeated values, and every event BACKCORD
//! acts on the same way. See broken.rs.

use std::sync::{Arc, RwLock};

use serde_json::{Value, json};

use super::tracker::Tracker;
use crate::{
    broken::{MIB, throw_json},
    event::Event,
    message::{self, Names},
};

const ME: &str = "100000000000000001";
const ANN: &str = "100000000000000002";
const GUILD: &str = "200000000000000001";
const TEXT: &str = "300000000000000001";
const VOICE: &str = "300000000000000002";
const FORUM: &str = "300000000000000003";
const DM: &str = "300000000000000004";
const ROLE: &str = "400000000000000001";
const MESSAGE: &str = "500000000000000001";
const AT: &str = "2025-01-01T00:00:00.000000+00:00";

fn user(id: &str) -> Value {
    json!({
        "id": id, "username": format!("user{id}"), "global_name": "Ann", "discriminator": "0",
        "avatar": "a_0123456789abcdef0123456789abcdef", "public_flags": 64, "bot": false,
        "avatar_decoration_data": {"asset": "a_1", "sku_id": "9", "expires_at": null},
        "primary_guild": {"identity_guild_id": GUILD, "identity_enabled": true, "tag": "TAG", "badge": "b"},
        "collectibles": {"nameplate": {"asset": "nameplates/a/", "label": "L", "palette": "cobalt", "sku_id": "8"}},
    })
}

fn member(id: &str) -> Value {
    json!({
        "user": user(id), "user_id": id, "roles": [ROLE], "nick": "Nick", "joined_at": AT,
        "flags": 0, "pending": false, "communication_disabled_until": AT, "avatar": null,
        "presence": presence(id),
    })
}

fn presence(id: &str) -> Value {
    json!({
        "user": {"id": id}, "user_id": id, "guild_id": GUILD, "status": "online",
        "client_status": {"desktop": "online"},
        "activities": [
            {"type": 4, "name": "Custom Status", "state": "around", "id": "custom",
             "emoji": {"name": "wave", "id": "7", "animated": true}},
            {"type": 0, "name": "Game", "application_id": "11", "created_at": 1_700_000_000_000_u64,
             "timestamps": {"start": 1_700_000_000_000_u64, "end": 1_700_000_100_000_u64},
             "party": {"id": "p", "size": [1, 4]}, "assets": {"large_image": "mp:external/x", "large_text": "t"}},
            {"type": 2, "name": "Spotify", "id": "spotify:1", "sync_id": "s", "details": "Song",
             "state": "Artist", "assets": {"large_image": "spotify:ab"}},
        ],
    })
}

fn message() -> Value {
    json!({
        "id": MESSAGE, "channel_id": TEXT, "guild_id": GUILD, "type": 0, "timestamp": AT,
        "edited_timestamp": AT, "author": user(ANN), "member": member(ANN), "flags": 0,
        "content": format!("hi <@{ME}> <#{TEXT}> <@&{ROLE}> <:wave:7> <t:1700000000:R> é💥 **a** ||b||"),
        "mentions": [user(ME)], "mention_roles": [ROLE], "mention_everyone": false, "pinned": false,
        "attachments": [{"id": "1", "filename": "a.png", "size": 10, "width": 100, "height": 50,
            "url": "https://cdn.discordapp.com/a.png", "proxy_url": "https://media.discordapp.net/a.png",
            "content_type": "image/png", "duration_secs": 1.5, "waveform": "AAEC", "placeholder": "1QcSHQRnh493V4dIh4eXh1h4kJUI"}],
        "embeds": [{"type": "rich", "title": "T", "description": "D", "color": 1, "url": "https://example.com",
            "fields": [{"name": "n", "value": "v", "inline": true}], "footer": {"text": "f"},
            "image": {"url": "https://example.com/a.png", "width": 4, "height": 3}, "timestamp": AT,
            "author": {"name": "A"}, "provider": {"name": "P"},
            "video": {"url": "https://example.com/a.mp4", "width": 1, "height": 1}}],
        "reactions": [{"count": 2, "me": true, "me_burst": false, "burst_colors": ["#ff0000"],
            "count_details": {"burst": 1, "normal": 1}, "emoji": {"id": null, "name": "👍"}}],
        "sticker_items": [{"id": "749054660769218631", "name": "Wave", "format_type": 3}],
        "poll": {"question": {"text": "Q"}, "answers": [{"answer_id": 1, "poll_media": {"text": "A"}}],
            "expiry": AT, "allow_multiselect": false, "layout_type": 1,
            "results": {"is_finalized": false, "answer_counts": [{"id": 1, "count": 3, "me_voted": true}]}},
        "components": [
            {"type": 1, "id": 1, "components": [
                {"type": 2, "style": 1, "label": "Press", "custom_id": "c", "emoji": {"name": "👍"}},
                {"type": 3, "custom_id": "m", "options": [{"label": "o", "value": "v"}], "min_values": 0, "max_values": 1}]},
            {"type": 17, "accent_color": 5, "components": [
                {"type": 10, "content": "text"},
                {"type": 12, "items": [{"media": {"url": "https://example.com/a.png", "width": 1, "height": 1}}]},
                {"type": 9, "components": [{"type": 10, "content": "x"}],
                 "accessory": {"type": 11, "media": {"url": "https://example.com/b.png"}}}]}],
        "message_reference": {"type": 1, "message_id": MESSAGE, "channel_id": TEXT, "guild_id": GUILD},
        "message_snapshots": [{"message": {"content": "was", "timestamp": AT, "attachments": [], "embeds": []}}],
        "referenced_message": {"id": MESSAGE, "channel_id": TEXT, "author": user(ME), "content": "before",
            "timestamp": AT, "attachments": [], "embeds": []},
        "interaction_metadata": {"id": "1", "type": 2, "user": user(ME)},
        "call": {"participants": [ME], "ended_timestamp": AT}, "nonce": "12", "tts": false,
    })
}

fn channel(id: &str, kind: u64) -> Value {
    json!({
        "id": id, "guild_id": GUILD, "type": kind, "name": "general", "position": 1, "parent_id": null,
        "topic": "about", "last_message_id": MESSAGE, "last_pin_timestamp": AT, "nsfw": false,
        "rate_limit_per_user": 5, "bitrate": 64000, "user_limit": 9, "rtc_region": null, "flags": 0,
        "permission_overwrites": [{"id": ROLE, "type": 0, "allow": "1024", "deny": "2048"},
            {"id": ME, "type": 1, "allow": "1024", "deny": "0"}],
        "available_tags": [{"id": "1", "name": "tag", "moderated": false, "emoji_id": null, "emoji_name": "👍"}],
        "default_reaction_emoji": {"emoji_name": "👍"}, "status": "chatting",
        "thread_metadata": {"archived": false, "locked": false, "archive_timestamp": AT, "auto_archive_duration": 60},
        "member": {"flags": 1, "join_timestamp": AT}, "owner_id": ANN, "message_count": 3, "member_count": 2,
        "applied_tags": ["1"], "recipients": [user(ANN)], "recipient_ids": [ANN], "icon": null,
    })
}

fn role() -> Value {
    json!({"id": ROLE, "name": "role", "color": 255, "position": 1, "permissions": "8", "hoist": true,
           "mentionable": true, "managed": false, "icon": null, "unicode_emoji": "👍",
           "colors": {"primary_color": 1, "secondary_color": 2, "tertiary_color": null}, "tags": {"bot_id": ANN}})
}

fn voice_state(id: &str) -> Value {
    json!({"guild_id": GUILD, "channel_id": VOICE, "user_id": id, "session_id": "s", "member": member(id),
           "mute": false, "deaf": false, "self_mute": true, "self_deaf": false, "self_video": true,
           "self_stream": true, "suppress": false, "request_to_speak_timestamp": AT})
}

fn guild() -> Value {
    let emoji =
        json!({"id": "7", "name": "wave", "animated": true, "available": true, "roles": []});
    json!({
        "id": GUILD, "joined_at": AT, "member_count": 3, "large": false, "premium_subscription_count": 2,
        "properties": {"id": GUILD, "name": "Server", "icon": "a", "owner_id": ANN, "features": ["COMMUNITY"],
            "premium_tier": 1, "rules_channel_id": TEXT, "afk_timeout": 60, "afk_channel_id": VOICE,
            "default_message_notifications": 1, "system_channel_id": TEXT, "vanity_url_code": null},
        "channels": [channel(TEXT, 0), channel(VOICE, 2), channel(FORUM, 15)],
        "roles": [role(), {"id": GUILD, "name": "@everyone", "permissions": "1024", "position": 0}],
        "emojis": [emoji], "stickers": [{"id": "5", "name": "s", "format_type": 1, "tags": "x"}],
        "threads": [channel("300000000000000009", 11)],
        "guild_scheduled_events": [{"id": "1", "guild_id": GUILD, "name": "E", "scheduled_start_time": AT,
            "status": 1, "entity_type": 2, "channel_id": VOICE, "user_count": 2}],
        "stage_instances": [{"id": "1", "guild_id": GUILD, "channel_id": VOICE, "topic": "T"}],
        "voice_states": [voice_state(ANN)], "members": [member(ANN)], "presences": [presence(ANN)],
        "soundboard_sounds": [{"sound_id": "1", "name": "s", "volume": 1.0, "emoji_name": "👍", "available": true}],
        "version": 1_700_000_000_000_u64, "data_mode": "full",
    })
}

fn ready() -> Value {
    json!({
        "v": 9, "user": user(ME), "session_id": "s", "resume_gateway_url": "wss://gateway.discord.gg",
        "users": [user(ME), user(ANN)], "guilds": [guild()], "merged_members": [[member(ME), member(ANN)]],
        "relationships": [{"id": ANN, "user_id": ANN, "type": 1, "nickname": "A", "since": AT}],
        "private_channels": [{"id": DM, "type": 1, "recipient_ids": [ANN], "last_message_id": MESSAGE, "flags": 0},
            {"id": "300000000000000005", "type": 3, "recipient_ids": [ANN], "name": "G", "owner_id": ME, "icon": null}],
        "read_state": {"version": 1, "partial": false, "entries": [
            {"id": TEXT, "last_message_id": "1", "mention_count": 2, "flags": 0, "last_viewed": 1000,
             "last_pin_timestamp": AT, "read_state_type": 0}]},
        "user_guild_settings": {"version": 1, "partial": false, "entries": [
            {"guild_id": GUILD, "muted": true, "message_notifications": 1, "suppress_everyone": true,
             "mute_config": {"end_time": AT, "selected_time_window": 900}, "flags": 0,
             "channel_overrides": [{"channel_id": TEXT, "muted": true, "message_notifications": 2, "flags": 0}]}]},
        "sessions": [{"session_id": "s", "status": "online", "activities": [], "client_info": {"client": "desktop"}}],
        "user_settings_proto": "CgIIAQ==", "notes": {ANN: "note"}, "auth_token": null,
    })
}

/// One of each kind of event, in Discord's shape.
fn events() -> Vec<Value> {
    let of = |name: &str, data: Value| json!({"t": name, "d": data});
    let reaction = json!({"guild_id": GUILD, "channel_id": TEXT, "message_id": MESSAGE, "user_id": ANN,
        "message_author_id": ME, "emoji": {"id": null, "name": "👍"}, "burst": true, "burst_colors": ["#fff"],
        "type": 1, "member": member(ANN),
        "reactions": [{"emoji": {"name": "👍"}, "users": [ANN]}], "answer_id": 1});
    let id = |id: &str| json!({"id": id, "guild_id": GUILD, "channel_id": TEXT, "type": 0});
    let list = json!({
        "guild_id": GUILD, "id": "everyone", "member_count": 3, "online_count": 2,
        "groups": [{"id": "online", "count": 2}],
        "ops": [{"op": "SYNC", "range": [0, 99], "items": [{"group": {"id": "online", "count": 2}}, {"member": member(ANN)}]},
            {"op": "INSERT", "index": 1, "item": {"member": member(ME)}},
            {"op": "UPDATE", "index": 1, "item": {"member": member(ANN)}},
            {"op": "DELETE", "index": 1}, {"op": "INVALIDATE", "range": [0, 99]}],
    });
    vec![
        of("MESSAGE_CREATE", message()),
        of("MESSAGE_UPDATE", message()),
        of("MESSAGE_DELETE", id(MESSAGE)),
        of(
            "MESSAGE_DELETE_BULK",
            json!({"ids": [MESSAGE], "channel_id": TEXT, "guild_id": GUILD}),
        ),
        of(
            "MESSAGE_ACK",
            json!({"channel_id": TEXT, "message_id": MESSAGE, "version": 3, "mention_count": 1}),
        ),
        of("MESSAGE_REACTION_ADD", reaction.clone()),
        of("MESSAGE_REACTION_ADD_MANY", reaction.clone()),
        of("MESSAGE_REACTION_REMOVE", reaction.clone()),
        of("MESSAGE_POLL_VOTE_ADD", reaction),
        of("CHANNEL_CREATE", channel("300000000000000008", 0)),
        of("CHANNEL_UPDATE", channel(TEXT, 0)),
        of("CHANNEL_DELETE", channel(FORUM, 15)),
        of(
            "CHANNEL_UPDATE_PARTIAL",
            json!({"id": TEXT, "last_message_id": MESSAGE}),
        ),
        of("THREAD_CREATE", channel("300000000000000010", 11)),
        of("THREAD_UPDATE", channel("300000000000000009", 11)),
        of(
            "THREAD_LIST_SYNC",
            json!({"guild_id": GUILD, "threads": [channel("300000000000000009", 11)], "channel_ids": [TEXT]}),
        ),
        of("GUILD_CREATE", guild()),
        of("GUILD_UPDATE", guild()),
        of("GUILD_DELETE", json!({"id": GUILD, "unavailable": true})),
        of(
            "GUILD_POWERUP_ENTITLEMENTS_DELETE",
            json!({"guild_id": GUILD, "entitlements": [{"id": "9", "sku_id": "8"}]}),
        ),
        of(
            "GUILD_ROLE_UPDATE",
            json!({"guild_id": GUILD, "role": role()}),
        ),
        of(
            "GUILD_ROLE_DELETE",
            json!({"guild_id": GUILD, "role_id": ROLE}),
        ),
        of(
            "GUILD_EMOJIS_UPDATE",
            json!({"guild_id": GUILD, "emojis": [{"id": "7", "name": "wave"}]}),
        ),
        of(
            "GUILD_MEMBER_UPDATE",
            json!({"guild_id": GUILD, "user": user(ME), "roles": [ROLE], "nick": "N"}),
        ),
        of("GUILD_MEMBER_LIST_UPDATE", list),
        of(
            "GUILD_MEMBERS_CHUNK",
            json!({"guild_id": GUILD, "members": [member(ANN)], "chunk_index": 0, "chunk_count": 1, "presences": [presence(ANN)]}),
        ),
        of(
            "PASSIVE_UPDATE_V2",
            json!({"guild_id": GUILD, "updated_channels": [{"id": TEXT, "last_message_id": MESSAGE}], "updated_voice_states": [voice_state(ANN)], "removed_voice_states": [ME], "updated_members": [member(ANN)]}),
        ),
        of("PRESENCE_UPDATE", presence(ANN)),
        of(
            "TYPING_START",
            json!({"channel_id": TEXT, "guild_id": GUILD, "user_id": ANN, "timestamp": 1_700_000_000, "member": member(ANN)}),
        ),
        of("VOICE_STATE_UPDATE", voice_state(ANN)),
        of(
            "VOICE_CHANNEL_STATUS_UPDATE",
            json!({"guild_id": GUILD, "id": VOICE, "status": "hello"}),
        ),
        of(
            "CALL_CREATE",
            json!({"channel_id": DM, "message_id": MESSAGE, "region": "x", "ringing": [ME], "voice_states": [voice_state(ANN)]}),
        ),
        of(
            "CALL_UPDATE",
            json!({"channel_id": DM, "message_id": MESSAGE, "region": "x", "ringing": []}),
        ),
        of(
            "RELATIONSHIP_ADD",
            json!({"id": ANN, "type": 3, "user": user(ANN), "since": AT, "should_notify": true}),
        ),
        of("RELATIONSHIP_REMOVE", json!({"id": ANN, "type": 1})),
        of("USER_UPDATE", user(ME)),
        of(
            "USER_GUILD_SETTINGS_UPDATE",
            json!({"guild_id": GUILD, "muted": true, "channel_overrides": [{"channel_id": TEXT, "muted": true}], "version": 4}),
        ),
        of(
            "USER_SETTINGS_PROTO_UPDATE",
            json!({"partial": true, "settings": {"type": 1, "proto": "CgIIAQ=="}}),
        ),
        of(
            "STAGE_INSTANCE_CREATE",
            json!({"id": "1", "guild_id": GUILD, "channel_id": VOICE, "topic": "T"}),
        ),
        of(
            "GUILD_SCHEDULED_EVENT_CREATE",
            json!({"id": "2", "guild_id": GUILD, "name": "E", "scheduled_start_time": AT, "status": 1, "entity_type": 3, "entity_metadata": {"location": "here"}}),
        ),
        of(
            "SESSIONS_REPLACE",
            json!([{"session_id": "s", "status": "idle", "activities": [], "client_info": {}}]),
        ),
        of(
            "READY_SUPPLEMENTAL",
            json!({"merged_presences": {"friends": [presence(ANN)], "guilds": [[presence(ANN)]]}, "merged_members": [[member(ANN)]], "guilds": [{"id": GUILD, "voice_states": [voice_state(ANN)], "activity_instances": []}]}),
        ),
    ]
}

fn account(ready: &Value) -> Tracker {
    let names = Arc::new(RwLock::new(Names::default()));
    Tracker::from_ready(ME.into(), ready, names)
}

#[test]
fn broken_data_ready_still_makes_an_account() {
    throw_json("ready", vec![ready()], 32 * MIB, |ready| {
        let mut tracker = account(ready);
        tracker.view(GUILD, Some(TEXT));
        tracker.snapshot();
        tracker.kept_state();
    });
}

/// Into one account, as they come in a session: what one leaves behind the
/// next meets. A new account now and then, so its state doesn't only grow.
#[test]
fn broken_data_events_leave_the_account_standing() {
    let ready = ready();
    let mut tracker = account(&ready);
    let mut left = 0;
    throw_json("gateway events", events(), 64 * MIB, move |event| {
        if left == 0 {
            tracker = account(&ready);
            tracker.view(GUILD, Some(TEXT));
            left = 200;
        }
        left -= 1;
        let name = Event::parse(event["t"].as_str().unwrap_or_default());
        tracker.apply(&name, &event["d"]);
        tracker.snapshot();
    });
}

/// VOICE_STATE_UPDATE_BATCH, whose shape Discord doesn't say.
#[test]
fn broken_data_voice_batches_are_read_or_left() {
    let states = json!([voice_state(ANN), voice_state(ME)]);
    let batches = vec![
        json!({"guild_id": GUILD, "voice_states": states}),
        json!({"guilds": [{"id": GUILD, "voice_states": states}]}),
        states,
    ];
    let mut tracker = account(&ready());
    throw_json("voice batches", batches, 16 * MIB, move |batch| {
        for state in crate::voice_batch::read(batch).states {
            tracker.apply(&Event::VoiceStateUpdate, &state);
        }
        tracker.snapshot();
    });
}

#[test]
fn broken_data_messages_are_read_or_left() {
    throw_json("messages", vec![message()], 16 * MIB, |value| {
        message::parse(value);
        crate::embed::parse(&value["embeds"]);
        crate::components::parse(&value["components"]);
    });
}
