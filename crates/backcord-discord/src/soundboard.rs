//! Soundboard sounds: Discord's own, which every account may play, and each
//! server's. Playing one asks Discord to send VOICE_CHANNEL_EFFECT_SEND to
//! everyone in the call, and each client downloads the sound from the CDN
//! and plays it itself; nothing goes through the voice connection.
//! See <https://docs.discord.food/resources/soundboard>.

use base64::Engine;
use serde_json::Value;

use crate::{
    ready::cdn,
    settings::{Field, fields, message, put_bytes, put_field, put_fixed32, put_fixed64},
};

/// `PreloadedUserSettings.voice_and_video`, and in it `soundboard_settings`,
/// whose `volume` is a float from 0 to 100: the slider's value on the
/// power curve of [`crate`]'s other volumes, 100 unless set.
const VOICE_AND_VIDEO: u64 = 5;
const SOUNDBOARD_SETTINGS: u64 = 9;
const VOLUME: u64 = 1;
/// `PreloadedUserSettings.guilds`, an `AllGuildSettings`, whose `guilds`
/// map each server's id, or 0 for every server, to its `GuildSettings`;
/// their `join_sound` is a `CustomCallSound` of a sound and its server, 0
/// for Discord's own.
const GUILDS: u64 = 3;
const ALL_GUILDS: u64 = 1;
const KEY: u64 = 1;
const VALUE: u64 = 2;
const JOIN_SOUND: u64 = 6;
const JOIN_SOUND_ID: u64 = 1;
const JOIN_SOUND_GUILD: u64 = 2;
/// `FrecencyUserSettings.favorite_soundboard_sounds`: the favourites, and
/// the same in the order the picker shows them.
const FAVORITE_SOUNDS: u64 = 8;
const SOUND_IDS: u64 = 1;
const ORDERED_SOUND_IDS: u64 = 2;
/// `FrecencyUserSettings.played_sound_frecency`, whose `played_sounds`
/// map a sound's id to its uses, which Discord's client counts as this
/// account plays sounds.
const PLAYED_SOUND_FRECENCY: u64 = 11;
const PLAYED_SOUNDS: u64 = 1;
/// Discord's client keeps no more favourites than this.
pub const MOST_FAVORITES: usize = 250;
/// The soundboard's volume unless the settings say.
pub const DEFAULT_VOLUME: f32 = 100.0;

/// A soundboard sound, as Discord describes one.
#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    pub id: String,
    pub name: String,
    /// The server it belongs to; none for Discord's own.
    pub guild: Option<String>,
    /// How loud it plays, from 0 to 1, as whoever added it chose.
    pub volume: f32,
    /// Its custom emoji's id, or its Unicode emoji in `emoji_name`.
    pub emoji_id: Option<String>,
    pub emoji_name: Option<String>,
    /// False while the server lacks the boosts its slot needs.
    pub available: bool,
    /// Who added it, by id; none for Discord's own.
    pub user: Option<String>,
}

/// A sound object from Discord, or none without an id or a name. Discord's
/// own sounds come without a server, or with "0".
pub fn parse(sound: &Value) -> Option<Sound> {
    let text = |key: &str| {
        sound[key]
            .as_str()
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    Some(Sound {
        id: text("sound_id")?,
        name: text("name")?,
        guild: text("guild_id").filter(|guild| guild != "0"),
        volume: sound["volume"].as_f64().unwrap_or(1.0).clamp(0.0, 1.0) as f32,
        emoji_id: text("emoji_id"),
        emoji_name: text("emoji_name"),
        available: sound["available"].as_bool().unwrap_or(true),
        user: text("user_id").filter(|user| user != "0"),
    })
}

/// A list of sound objects, leaving out any [`parse`] doesn't take.
pub fn parse_all(sounds: &Value) -> Vec<Sound> {
    sounds
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(parse)
        .collect()
}

/// A server's most played sounds, from `GET
/// /guilds/{id}/top-soundboard-sounds`: `{items: [{sound_id, sound_rank}]}`,
/// by id, the best ranked first, as Discord's client lists them under "Top
/// Sounds in {guildName}".
pub fn parse_top(top: &Value) -> Vec<String> {
    let mut ranked: Vec<(u64, String)> = top["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let id = item["sound_id"].as_str().filter(|id| !id.is_empty())?;
            Some((
                item["sound_rank"].as_u64().unwrap_or(u64::MAX),
                id.to_owned(),
            ))
        })
        .collect();
    ranked.sort_by_key(|(rank, _)| *rank);
    ranked.into_iter().map(|(_, id)| id).collect()
}

/// Where the sound's file is: MP3 or Ogg, at most 512 KiB.
pub fn file(id: &str) -> String {
    format!("{}/soundboard-sounds/{id}", cdn())
}

/// Someone played a sound in a call, from VOICE_CHANNEL_EFFECT_SEND; none
/// for an effect without a sound, such as an emoji alone.
#[derive(Clone, Debug, PartialEq)]
pub struct Played {
    pub channel: String,
    pub user: String,
    pub sound: String,
    /// The sound's own volume, from 0 to 1.
    pub volume: f32,
    /// The server the sound is from; none for Discord's own.
    pub source_guild: Option<String>,
}

/// An id Discord may send as a string or a number.
fn snowflake(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(str::to_owned)
        .or_else(|| value.as_u64().map(|id| id.to_string()))
        .filter(|id| !id.is_empty() && id != "0")
}

pub fn played(effect: &Value) -> Option<Played> {
    Some(Played {
        channel: effect["channel_id"].as_str()?.to_owned(),
        user: effect["user_id"].as_str()?.to_owned(),
        sound: effect["sound_id"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| effect["sound_id"].as_u64().map(|id| id.to_string()))?,
        volume: effect["sound_volume"]
            .as_f64()
            .unwrap_or(1.0)
            .clamp(0.0, 1.0) as f32,
        source_guild: snowflake(&effect["source_guild_id"]),
    })
}

/// Someone sent an emoji in a call, from VOICE_CHANNEL_EFFECT_SEND: an
/// emoji reaction alone, or a join sound's, which comes with its sound and
/// an animation. A sound played from the soundboard isn't one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reacted {
    pub channel: String,
    pub user: String,
    /// A custom emoji's id, or none for a Unicode one in `emoji_name`.
    pub emoji_id: Option<String>,
    pub emoji_name: Option<String>,
    pub animated: bool,
    /// The animation of a join sound, rather than a reaction.
    pub join_sound: bool,
}

pub fn reacted(effect: &Value) -> Option<Reacted> {
    let emoji = &effect["emoji"];
    let emoji_id = snowflake(&emoji["id"]);
    let emoji_name = emoji["name"]
        .as_str()
        .filter(|name| !name.is_empty())
        .map(str::to_owned);
    if emoji_id.is_none() && emoji_name.is_none() {
        return None;
    }
    let sound = !effect["sound_id"].is_null();
    let animated_join = !effect["animation_type"].is_null();
    if sound && !animated_join {
        return None;
    }
    Some(Reacted {
        channel: effect["channel_id"].as_str()?.to_owned(),
        user: effect["user_id"].as_str()?.to_owned(),
        emoji_id,
        emoji_name,
        animated: emoji["animated"].as_bool().unwrap_or(false),
        join_sound: sound,
    })
}

/// Discord's voice channel effect animations: Nitro's, which picks one of
/// 21 by `animation_id`, and the standard one.
pub const ANIMATION_PREMIUM: u32 = 0;
pub const ANIMATION_BASIC: u32 = 1;
/// The most Nitro animation's id.
pub const LAST_PREMIUM_ANIMATION: u32 = 20;

/// A sound that plays as this account joins a voice channel, with Nitro.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JoinSound {
    /// The server it's for; none for every server without one of its own.
    pub server: Option<String>,
    pub sound: String,
    /// The sound's server; none for Discord's own.
    pub guild: Option<String>,
}

/// What `PreloadedUserSettings` say of the soundboard, where they say:
/// a settings update carries only the top-level fields it changes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings {
    pub volume: Option<f32>,
    pub join_sounds: Option<Vec<JoinSound>>,
}

fn decode(encoded: &str) -> Vec<u8> {
    base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .unwrap_or_default()
}

fn encode(data: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(data)
}

/// The id a settings proto keeps as `fixed64`: 0 for none.
fn id(value: u64) -> Option<String> {
    (value != 0).then(|| value.to_string())
}

/// The soundboard's settings in base64 `PreloadedUserSettings`, as READY's
/// `user_settings_proto` or a USER_SETTINGS_PROTO_UPDATE carries them.
pub fn read_settings(encoded: &str) -> Settings {
    let data = decode(encoded);
    // Discord's client takes a `soundboard_settings` without a volume as 0,
    // as proto3 leaves a 0 out, and none at all as 100.
    let volume = message(&data, VOICE_AND_VIDEO).map(|voice| {
        message(voice, SOUNDBOARD_SETTINGS).map_or(DEFAULT_VOLUME, |soundboard| {
            fields(soundboard)
                .find_map(|(number, value)| match value {
                    Field::Fixed32(bits) if number == VOLUME => Some(f32::from_bits(bits)),
                    _ => None,
                })
                .unwrap_or(0.0)
                .clamp(0.0, 100.0)
        })
    });
    let join_sounds = message(&data, GUILDS).map(|guilds| {
        fields(guilds)
            .filter_map(|(number, value)| match value {
                Field::Bytes(entry) if number == ALL_GUILDS => Some(entry),
                _ => None,
            })
            .filter_map(|entry| {
                let (mut server, mut settings) = (None, None);
                for (number, value) in fields(entry) {
                    match (number, value) {
                        (KEY, Field::Fixed64(key)) => server = Some(key),
                        (VALUE, Field::Bytes(value)) => settings = Some(value),
                        _ => {}
                    }
                }
                let sound = message(settings?, JOIN_SOUND)?;
                let (mut id_of, mut guild) = (0, 0);
                for (number, value) in fields(sound) {
                    match (number, value) {
                        (JOIN_SOUND_ID, Field::Fixed64(value)) => id_of = value,
                        (JOIN_SOUND_GUILD, Field::Fixed64(value)) => guild = value,
                        _ => {}
                    }
                }
                Some(JoinSound {
                    server: id(server.unwrap_or(0)),
                    sound: id(id_of)?,
                    guild: id(guild),
                })
            })
            .collect()
    });
    Settings {
        volume,
        join_sounds,
    }
}

/// `message` with its field `number` taken out, the rest as it was.
fn without(message: &[u8], number: u64) -> Vec<u8> {
    let mut kept = Vec::with_capacity(message.len());
    for (field, value) in fields(message) {
        if field != number {
            put_field(&mut kept, field, &value);
        }
    }
    kept
}

/// Base64 settings holding the whole of `voice_and_video` from `current`,
/// the account's settings, with the soundboard's volume set to `volume`. A
/// PATCH puts each top-level field it carries in place of the old one, so
/// the rest of it has to come along.
pub fn write_volume(current: &str, volume: f32) -> String {
    let data = decode(current);
    let voice = message(&data, VOICE_AND_VIDEO).unwrap_or_default();
    let soundboard = message(voice, SOUNDBOARD_SETTINGS).unwrap_or_default();
    let mut soundboard = without(soundboard, VOLUME);
    put_fixed32(&mut soundboard, VOLUME, volume.clamp(0.0, 100.0).to_bits());
    let mut voice = without(voice, SOUNDBOARD_SETTINGS);
    put_bytes(&mut voice, SOUNDBOARD_SETTINGS, &soundboard);
    let mut settings = Vec::new();
    put_bytes(&mut settings, VOICE_AND_VIDEO, &voice);
    encode(&settings)
}

/// Base64 settings holding the whole of `guilds` from `current`, with the
/// join sound of `server`, or of every server with none, set to `sound`,
/// its id and its own server's, none for Discord's own, or taken away;
/// the rest of each server's settings as they were.
pub fn write_join_sound(
    current: &str,
    server: Option<&str>,
    sound: Option<(&str, Option<&str>)>,
) -> String {
    let data = decode(current);
    let guilds = message(&data, GUILDS).unwrap_or_default();
    let key: u64 = server.and_then(|server| server.parse().ok()).unwrap_or(0);
    let join_sound = |settings: &[u8]| {
        let mut settings = without(settings, JOIN_SOUND);
        if let Some((id, guild)) = sound {
            let mut chosen = Vec::new();
            put_fixed64(&mut chosen, JOIN_SOUND_ID, id.parse().unwrap_or(0));
            let guild = guild.and_then(|guild| guild.parse().ok());
            put_fixed64(&mut chosen, JOIN_SOUND_GUILD, guild.unwrap_or(0));
            put_bytes(&mut settings, JOIN_SOUND, &chosen);
        }
        settings
    };
    let entry = |settings: &[u8]| {
        let mut entry = Vec::new();
        put_fixed64(&mut entry, KEY, key);
        put_bytes(&mut entry, VALUE, settings);
        entry
    };
    let mut written = Vec::with_capacity(guilds.len() + 32);
    let mut found = false;
    for (number, value) in fields(guilds) {
        let Field::Bytes(old) = value else {
            put_field(&mut written, number, &value);
            continue;
        };
        // Every server's key, 0, may be left out, as proto3 leaves it.
        let of_server = number == ALL_GUILDS
            && fields(old)
                .find_map(|(field, value)| match value {
                    Field::Fixed64(at) if field == KEY => Some(at),
                    _ => None,
                })
                .unwrap_or(0)
                == key;
        if !of_server {
            put_field(&mut written, number, &value);
            continue;
        }
        found = true;
        let settings = message(old, VALUE).unwrap_or_default();
        put_bytes(&mut written, ALL_GUILDS, &entry(&join_sound(settings)));
    }
    if !found {
        put_bytes(&mut written, ALL_GUILDS, &entry(&join_sound(&[])));
    }
    let mut settings = Vec::new();
    put_bytes(&mut settings, GUILDS, &written);
    encode(&settings)
}

/// How many plays of a sound Discord's client keeps the times of.
const RECENT_PLAYS: usize = 10;
/// Discord refuses the settings with more sounds played than this.
const MOST_PLAYED: usize = 100;

/// Counts a play of the sound `id` at `now_ms` among `played`, as Discord's
/// client does: one more in all, its time kept with the last
/// [`RECENT_PLAYS`]. Past [`MOST_PLAYED`] sounds, those not played for the
/// longest go.
pub fn count_play(played: &mut Vec<(String, crate::frecency::Uses)>, id: &str, now_ms: u64) {
    let at = match played.iter().position(|(known, _)| known == id) {
        Some(at) => at,
        None => {
            played.push((id.to_owned(), crate::frecency::Uses::default()));
            played.len() - 1
        }
    };
    let uses = &mut played[at].1;
    uses.total = uses.total.saturating_add(1);
    uses.recent.push(now_ms);
    let over = uses.recent.len().saturating_sub(RECENT_PLAYS);
    uses.recent.drain(..over);
    while played.len() > MOST_PLAYED {
        let oldest = (0..played.len())
            .filter(|&index| played[index].0 != id)
            .min_by_key(|&index| played[index].1.recent.last().copied().unwrap_or(0));
        let Some(oldest) = oldest else { break };
        played.remove(oldest);
    }
}

/// Base64 `FrecencyUserSettings` holding only `played_sound_frecency`, every
/// sound played with its uses, which a PATCH puts in place of the old.
pub fn write_played(played: &[(String, crate::frecency::Uses)]) -> String {
    let mut map = Vec::new();
    for (id, uses) in played {
        let mut entry = Vec::new();
        put_bytes(&mut entry, KEY, id.as_bytes());
        put_bytes(&mut entry, VALUE, &crate::frecency::write_uses(uses));
        put_bytes(&mut map, PLAYED_SOUNDS, &entry);
    }
    let mut settings = Vec::new();
    put_bytes(&mut settings, PLAYED_SOUND_FRECENCY, &map);
    encode(&settings)
}

/// The favourite sounds in base64 `FrecencyUserSettings`, in the order the
/// picker shows them; `None` when the settings don't say.
pub fn read_favorites(encoded: &str) -> Option<Vec<String>> {
    let data = decode(encoded);
    let favorites = message(&data, FAVORITE_SOUNDS)?;
    let (mut ids, mut ordered) = (Vec::new(), Vec::new());
    for (number, value) in fields(favorites) {
        let list = match number {
            SOUND_IDS => &mut ids,
            ORDERED_SOUND_IDS => &mut ordered,
            _ => continue,
        };
        match value {
            Field::Fixed64(value) => list.push(value),
            Field::Bytes(packed) => list.extend(
                packed
                    .chunks_exact(8)
                    .map(|bytes| u64::from_le_bytes(bytes.try_into().expect("eight bytes"))),
            ),
            _ => {}
        }
    }
    // The order, then any favourite it leaves out, as an older client
    // kept only the set.
    for id in ids {
        if !ordered.contains(&id) {
            ordered.push(id);
        }
    }
    Some(ordered.into_iter().filter_map(id).collect())
}

/// The sounds this account played and how often, by id, in base64
/// `FrecencyUserSettings`; `None` when the settings don't say.
pub fn read_played(encoded: &str) -> Option<Vec<(String, crate::frecency::Uses)>> {
    let data = decode(encoded);
    let played = message(&data, PLAYED_SOUND_FRECENCY)?;
    let mut read = Vec::new();
    for (number, value) in fields(played) {
        let (PLAYED_SOUNDS, Field::Bytes(entry)) = (number, value) else {
            continue;
        };
        let (mut id, mut uses) = (None, crate::frecency::Uses::default());
        for (number, value) in fields(entry) {
            match (number, value) {
                (KEY, Field::Bytes(key)) => id = String::from_utf8(key.to_vec()).ok(),
                (VALUE, Field::Bytes(item)) => uses = crate::frecency::read_uses(item),
                _ => {}
            }
        }
        if let Some(id) = id.filter(|id| !id.is_empty()) {
            read.push((id, uses));
        }
    }
    Some(read)
}

/// Base64 `FrecencyUserSettings` holding only the favourite sounds, in
/// order, which a PATCH puts in place of the old.
pub fn write_favorites(favorites: &[String]) -> String {
    let packed: Vec<u8> = favorites
        .iter()
        .filter_map(|id| id.parse::<u64>().ok())
        .flat_map(u64::to_le_bytes)
        .collect();
    let mut message = Vec::new();
    put_bytes(&mut message, SOUND_IDS, &packed);
    put_bytes(&mut message, ORDERED_SOUND_IDS, &packed);
    let mut settings = Vec::new();
    put_bytes(&mut settings, FAVORITE_SOUNDS, &message);
    encode(&settings)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn reads_a_servers_top_sounds_best_ranked_first() {
        let top = parse_top(&json!({"items": [
            {"sound_id": "7", "sound_rank": 2},
            {"sound_id": "9", "sound_rank": 1},
            {"sound_id": "", "sound_rank": 3},
            {"sound_rank": 4},
        ]}));
        assert_eq!(top, ["9", "7"]);
        assert!(parse_top(&json!({})).is_empty());
    }

    #[test]
    fn reads_discords_and_servers_sounds() {
        let sounds = parse_all(&json!([
            {"name": "quack", "sound_id": "1", "volume": 1.0, "emoji_id": null,
             "emoji_name": "🦆", "override_path": null, "user_id": "0", "available": true},
            {"name": "Airhorn", "sound_id": "9", "volume": 0.5, "emoji_id": "77",
             "emoji_name": "horn", "guild_id": "10", "available": false},
            {"name": "", "sound_id": "11"},
        ]));
        assert_eq!(
            sounds,
            [
                Sound {
                    id: "1".into(),
                    name: "quack".into(),
                    guild: None,
                    volume: 1.0,
                    emoji_id: None,
                    emoji_name: Some("🦆".into()),
                    available: true,
                    user: None,
                },
                Sound {
                    id: "9".into(),
                    name: "Airhorn".into(),
                    guild: Some("10".into()),
                    volume: 0.5,
                    emoji_id: Some("77".into()),
                    emoji_name: Some("horn".into()),
                    available: false,
                    user: None,
                },
            ]
        );
    }

    /// Settings with the custom status, a server's own settings with a
    /// channel's in them, and the AFK timeout beside the soundboard's.
    fn settings() -> String {
        let mut channel = Vec::new();
        put_bytes(&mut channel, 1, &[7, 7]);
        let mut server = Vec::new();
        put_bytes(&mut server, 1, &channel);
        let mut entry = Vec::new();
        put_fixed64(&mut entry, KEY, 10);
        put_bytes(&mut entry, VALUE, &server);
        let mut guilds = Vec::new();
        put_bytes(&mut guilds, ALL_GUILDS, &entry);
        let mut afk = Vec::new();
        crate::settings::put_varint(&mut afk, 1 << 3);
        crate::settings::put_varint(&mut afk, 600);
        let mut voice = Vec::new();
        put_bytes(&mut voice, 6, &afk);
        let mut data = decode(&crate::settings::encode_status(
            &crate::settings::write_status(&[], "idle", 1),
        ));
        put_bytes(&mut data, GUILDS, &guilds);
        put_bytes(&mut data, VOICE_AND_VIDEO, &voice);
        encode(&data)
    }

    #[test]
    fn writes_the_volume_and_join_sounds_keeping_the_rest_of_their_fields() {
        let current = settings();
        assert_eq!(
            read_settings(&current),
            Settings {
                volume: Some(DEFAULT_VOLUME),
                join_sounds: Some(vec![]),
            }
        );
        assert_eq!(
            read_settings(&crate::settings::encode_status(
                &crate::settings::write_status(&[], "idle", 1)
            )),
            Settings::default()
        );

        let volume = write_volume(&current, 42.5);
        assert_eq!(read_settings(&volume).volume, Some(42.5));
        assert_eq!(crate::settings::read(&volume).afk_timeout, Some(600));
        // Only that top-level field goes.
        assert_eq!(crate::settings::read(&volume).status, None);

        let joined = write_join_sound(&current, Some("10"), Some(("9", Some("10"))));
        let joined = write_join_sound(&joined, None, Some(("1", None)));
        assert_eq!(
            read_settings(&joined).join_sounds.unwrap(),
            [
                JoinSound {
                    server: Some("10".into()),
                    sound: "9".into(),
                    guild: Some("10".into()),
                },
                JoinSound {
                    server: None,
                    sound: "1".into(),
                    guild: None,
                },
            ]
        );
        // The server's own settings stay.
        let data = decode(&joined);
        let entry = fields(message(&data, GUILDS).unwrap())
            .find_map(|(_, value)| match value {
                Field::Bytes(entry) => Some(entry),
                _ => None,
            })
            .unwrap();
        assert_eq!(
            message(message(message(entry, VALUE).unwrap(), 1).unwrap(), 1),
            Some(&[7u8, 7][..])
        );
        let cleared = write_join_sound(&joined, Some("10"), None);
        assert_eq!(read_settings(&cleared).join_sounds.unwrap().len(), 1);
    }

    #[test]
    fn every_servers_join_sound_replaces_one_whose_key_was_left_out() {
        let mut sound = Vec::new();
        put_fixed64(&mut sound, JOIN_SOUND_ID, 5);
        let mut server = Vec::new();
        put_bytes(&mut server, JOIN_SOUND, &sound);
        let mut entry = Vec::new();
        put_bytes(&mut entry, VALUE, &server);
        let mut guilds = Vec::new();
        put_bytes(&mut guilds, ALL_GUILDS, &entry);
        let mut data = Vec::new();
        put_bytes(&mut data, GUILDS, &guilds);
        let written = write_join_sound(&encode(&data), None, Some(("1", None)));
        assert_eq!(
            read_settings(&written).join_sounds.unwrap(),
            [JoinSound {
                server: None,
                sound: "1".into(),
                guild: None,
            }]
        );
    }

    #[test]
    fn the_sound_not_played_for_the_longest_makes_room() {
        let mut played = Vec::new();
        for sound in 0..100_u64 {
            count_play(&mut played, &sound.to_string(), 1_000 + sound);
        }
        count_play(&mut played, "0", 5_000);
        // An earlier clock than all the others': still the one just played.
        count_play(&mut played, "new", 10);
        assert_eq!(played.len(), MOST_PLAYED);
        let has = |id: &str| played.iter().any(|(known, _)| known == id);
        assert!(has("0") && has("new") && has("2"));
        assert!(!has("1"));
    }

    #[test]
    fn reads_the_sounds_played_and_their_uses() {
        let mut item = Vec::new();
        crate::settings::put_varint(&mut item, 1 << 3);
        crate::settings::put_varint(&mut item, 4);
        put_bytes(&mut item, 2, &[0x90, 0x4e]);
        let mut entry = Vec::new();
        put_bytes(&mut entry, KEY, b"9");
        put_bytes(&mut entry, VALUE, &item);
        let mut played = Vec::new();
        put_bytes(&mut played, PLAYED_SOUNDS, &entry);
        let mut settings = Vec::new();
        put_bytes(&mut settings, PLAYED_SOUND_FRECENCY, &played);
        assert_eq!(
            read_played(&encode(&settings)),
            Some(vec![(
                "9".to_owned(),
                crate::frecency::Uses {
                    total: 4,
                    recent: vec![10_000],
                }
            )])
        );
        assert_eq!(read_played(&write_favorites(&[])), None);
    }

    #[test]
    fn counts_a_play_and_writes_the_sounds_played_back() {
        let mut played = vec![(
            "9".to_owned(),
            crate::frecency::Uses {
                total: 4,
                recent: (1..=10).collect(),
            },
        )];
        count_play(&mut played, "9", 50);
        count_play(&mut played, "1", 60);
        assert_eq!(played[0].1.total, 5);
        assert_eq!(played[0].1.recent.len(), RECENT_PLAYS, "the last ten");
        assert_eq!(played[0].1.recent.last(), Some(&50));
        assert_eq!(read_played(&write_played(&played)), Some(played));
    }

    #[test]
    fn reads_and_writes_favourites_in_order() {
        let favorites = vec!["9".to_owned(), "1".to_owned()];
        assert_eq!(
            read_favorites(&write_favorites(&favorites)),
            Some(favorites)
        );
        assert_eq!(
            read_favorites(&crate::settings::encode_status(
                &crate::settings::write_status(&[], "idle", 1)
            )),
            None
        );
        // A favourite the order leaves out comes after it.
        let mut message = Vec::new();
        put_fixed64(&mut message, SOUND_IDS, 3);
        put_fixed64(&mut message, SOUND_IDS, 4);
        put_fixed64(&mut message, ORDERED_SOUND_IDS, 4);
        let mut settings = Vec::new();
        put_bytes(&mut settings, FAVORITE_SOUNDS, &message);
        assert_eq!(
            read_favorites(&encode(&settings)),
            Some(vec!["4".into(), "3".into()])
        );
    }

    #[test]
    fn reads_a_played_sound_and_skips_an_emoji_alone() {
        let effect = json!({"channel_id": "5", "guild_id": "10", "user_id": "2",
            "sound_id": "9", "sound_volume": 0.5, "emoji": null, "animation_type": null});
        assert_eq!(
            played(&effect),
            Some(Played {
                channel: "5".into(),
                user: "2".into(),
                sound: "9".into(),
                volume: 0.5,
                source_guild: None,
            })
        );
        let emoji = json!({"channel_id": "5", "user_id": "2", "emoji": {"name": "🔥"},
            "animation_type": 0, "animation_id": 3});
        assert_eq!(played(&emoji), None);
    }

    #[test]
    fn reads_an_emoji_and_a_join_sounds_animation_but_not_a_plain_sound() {
        let emoji = json!({"channel_id": "5", "user_id": "2",
            "emoji": {"id": "77", "name": "talk", "animated": true},
            "animation_type": 1, "animation_id": 0});
        assert_eq!(
            reacted(&emoji),
            Some(Reacted {
                channel: "5".into(),
                user: "2".into(),
                emoji_id: Some("77".into()),
                emoji_name: Some("talk".into()),
                animated: true,
                join_sound: false,
            })
        );
        let join = json!({"channel_id": "5", "user_id": "2", "sound_id": "9",
            "source_guild_id": "10", "emoji": {"id": null, "name": "🦆"},
            "animation_type": 0, "animation_id": 12});
        assert!(reacted(&join).is_some_and(|join| join.join_sound));
        assert_eq!(
            played(&join).and_then(|played| played.source_guild),
            Some("10".into())
        );
        let sound = json!({"channel_id": "5", "user_id": "2", "sound_id": "9",
            "emoji": {"name": "🦆"}, "animation_type": null});
        assert_eq!(reacted(&sound), None);
        assert_eq!(reacted(&json!({"channel_id": "5", "user_id": "2"})), None);
    }
}
