//! The servers and channels this account uses, as Discord's client counts
//! them to rank places: `FrecencyUserSettings.guild_and_channel_frecency`,
//! in the second settings protobuf, a map from a server's or channel's id to
//! a `FrecencyItem`. Discord's client ranks from the uses alone, working
//! the item's `frecency` and `score` out again. The same protobuf keeps the
//! account's favourite emoji and the emoji it uses, which every client of
//! the account shares.

use std::{
    sync::{Arc, Mutex, MutexGuard},
    time::Instant,
};

use base64::Engine;
use tokio::sync::broadcast;

use crate::{
    commands::Stale,
    service::Live,
    settings::{Field, fields, varint},
};

const FAVORITE_EMOJIS: u64 = 5;
const EMOJI_FRECENCY: u64 = 6;
/// `application_command_frecency`: an `ApplicationCommandFrecency`, whose
/// `application_commands` (1) maps a command's key to its uses.
const APPLICATION_COMMAND_FRECENCY: u64 = 7;
const APPLICATION_COMMANDS: u64 = 1;
const GUILD_AND_CHANNEL_FRECENCY: u64 = 12;
const EMOJI_REACTION_FRECENCY: u64 = 13;
const GUILD_AND_CHANNELS: u64 = 1;
/// `FavoriteEmojis.emojis` and `EmojiFrecency.emojis`, which both emoji
/// frecencies use.
const EMOJIS: u64 = 1;
/// A map entry's key and value.
const KEY: u64 = 1;
const VALUE: u64 = 2;
/// `FrecencyItem`'s fields.
const TOTAL_USES: u64 = 1;
const RECENT_USES: u64 = 2;

/// How often a place was used: in all, and when lately.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Uses {
    pub total: u32,
    /// Unix milliseconds, oldest first; Discord's client keeps ten.
    pub recent: Vec<u64>,
}

/// The places used, by server or channel id, in base64 `FrecencyUserSettings`
/// as GET `/users/@me/settings-proto/2` or USER_SETTINGS_PROTO_UPDATE carries
/// them; `None` when they don't say, as a partial update may not.
pub fn read_places(encoded: &str) -> Option<Vec<(String, Uses)>> {
    let data = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .ok()?;
    let places = fields(&data).find_map(|(number, value)| match value {
        Field::Bytes(bytes) if number == GUILD_AND_CHANNEL_FRECENCY => Some(bytes),
        _ => None,
    })?;
    let mut read = Vec::new();
    for (number, value) in fields(places) {
        let (GUILD_AND_CHANNELS, Field::Bytes(entry)) = (number, value) else {
            continue;
        };
        let mut id = None;
        let mut uses = Uses::default();
        for (number, value) in fields(entry) {
            match (number, value) {
                (KEY, Field::Fixed64(key)) => id = Some(key),
                (VALUE, Field::Bytes(item)) => uses = read_uses(item),
                _ => {}
            }
        }
        if let Some(id) = id {
            read.push((id.to_string(), uses));
        }
    }
    Some(read)
}

/// A `FrecencyItem`'s uses, the recent ones oldest first.
pub(crate) fn read_uses(item: &[u8]) -> Uses {
    let mut uses = Uses::default();
    for (number, value) in fields(item) {
        match (number, value) {
            (TOTAL_USES, Field::Varint(total)) => uses.total = total as u32,
            (RECENT_USES, Field::Varint(at)) => uses.recent.push(at),
            // Packed, as proto3 writes a repeated number.
            (RECENT_USES, Field::Bytes(mut packed)) => {
                while let Some(at) = varint(&mut packed) {
                    uses.recent.push(at);
                }
            }
            _ => {}
        }
    }
    uses.recent.retain(|at| *at > 0);
    uses.recent.sort_unstable();
    uses
}

/// A `FrecencyItem` holding `uses`: Discord's client works its frecency and
/// score out again from them.
pub(crate) fn write_uses(uses: &Uses) -> Vec<u8> {
    let mut item = Vec::new();
    crate::settings::put_varint(&mut item, TOTAL_USES << 3);
    crate::settings::put_varint(&mut item, u64::from(uses.total));
    let mut packed = Vec::new();
    for at in &uses.recent {
        crate::settings::put_varint(&mut packed, *at);
    }
    crate::settings::put_bytes(&mut item, RECENT_USES, &packed);
    item
}

/// The account's favourite emoji and the emoji it uses, in messages and in
/// reactions, each a custom emoji's id or a Unicode emoji's Discord name, such
/// as `skull_crossbones`; `None` for one the settings leave out, as a partial
/// update does when it didn't change.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Emojis {
    /// In the order the account favourited them.
    pub favorites: Option<Vec<String>>,
    pub used: Option<Vec<(String, Uses)>>,
    pub reactions: Option<Vec<(String, Uses)>>,
}

/// The app commands used, by Discord's key for each (the command's id,
/// which a subcommand's name or a server's id may follow), in base64
/// `FrecencyUserSettings` as for [`read_places`]; `None` when it doesn't
/// say.
pub fn read_commands(encoded: &str) -> Option<Vec<(String, Uses)>> {
    let data = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .ok()?;
    let commands = fields(&data).find_map(|(number, value)| match value {
        Field::Bytes(bytes) if number == APPLICATION_COMMAND_FRECENCY => Some(bytes),
        _ => None,
    })?;
    let mut read = Vec::new();
    for (number, value) in fields(commands) {
        let (APPLICATION_COMMANDS, Field::Bytes(entry)) = (number, value) else {
            continue;
        };
        let mut key = None;
        let mut uses = Uses::default();
        for (number, value) in fields(entry) {
            match (number, value) {
                (KEY, Field::Bytes(bytes)) => key = String::from_utf8(bytes.to_vec()).ok(),
                (VALUE, Field::Bytes(item)) => uses = read_uses(item),
                _ => {}
            }
        }
        if let Some(key) = key.filter(|key| !key.is_empty()) {
            read.push((key, uses));
        }
    }
    Some(read)
}

/// An `EmojiFrecency`'s emoji and their uses.
fn read_emoji_uses(frecency: &[u8]) -> Vec<(String, Uses)> {
    let mut read = Vec::new();
    for (number, value) in fields(frecency) {
        let (EMOJIS, Field::Bytes(entry)) = (number, value) else {
            continue;
        };
        let mut name = None;
        let mut uses = Uses::default();
        for (number, value) in fields(entry) {
            match (number, value) {
                (KEY, Field::Bytes(key)) => name = String::from_utf8(key.to_vec()).ok(),
                (VALUE, Field::Bytes(item)) => uses = read_uses(item),
                _ => {}
            }
        }
        if let Some(name) = name.filter(|name| !name.is_empty()) {
            read.push((name, uses));
        }
    }
    read
}

/// The favourite and used emoji in base64 `FrecencyUserSettings`, as for
/// [`read_places`]; `None` when it has none of them.
pub fn read_emojis(encoded: &str) -> Option<Emojis> {
    let data = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .ok()?;
    let mut emojis = Emojis::default();
    for (number, value) in fields(&data) {
        let Field::Bytes(bytes) = value else { continue };
        match number {
            FAVORITE_EMOJIS => {
                emojis.favorites = Some(
                    fields(bytes)
                        .filter_map(|(number, value)| match value {
                            Field::Bytes(name) if number == EMOJIS => {
                                String::from_utf8(name.to_vec()).ok()
                            }
                            _ => None,
                        })
                        .collect(),
                );
            }
            EMOJI_FRECENCY => emojis.used = Some(read_emoji_uses(bytes)),
            EMOJI_REACTION_FRECENCY => emojis.reactions = Some(read_emoji_uses(bytes)),
            _ => {}
        }
    }
    (emojis != Emojis::default()).then_some(emojis)
}

/// The most favourite emoji Discord's client keeps.
pub const MOST_FAVORITE_EMOJIS: usize = 250;

/// The favourite emoji, each a custom emoji's id or a Unicode emoji's Discord
/// name, as base64 `FrecencyUserSettings` holding only them, which a PATCH of
/// `/users/@me/settings-proto/2` puts in place of the old.
pub fn write_favorite_emojis(favorites: &[String]) -> String {
    let mut message = Vec::new();
    for name in favorites {
        crate::settings::put_bytes(&mut message, EMOJIS, name.as_bytes());
    }
    let mut settings = Vec::new();
    crate::settings::put_bytes(&mut settings, FAVORITE_EMOJIS, &message);
    base64::engine::general_purpose::STANDARD.encode(settings)
}

/// The places and commands used, kept from an answer of the second settings
/// that was asked for something else, as the start does for the favourite
/// GIFs and emoji: the quick switcher and the command list, which each ask
/// once, take theirs from here rather than have the whole settings sent
/// again. Only what ranks lists: what's written back whole, such as the
/// favourite sounds, is always read afresh.
///
/// The gateway's updates change what's kept. It's dropped when one may have
/// gone by unseen: a new session, or the listener fallen behind.
#[derive(Clone, Default)]
pub(crate) struct Kept(Arc<Mutex<Waiting>>);

/// What waits to be taken.
#[derive(Default)]
struct Waiting {
    places: Option<Vec<(String, Uses)>>,
    commands: Option<Vec<(String, Uses)>>,
    /// When the answer they're from was asked for.
    asked: Option<Instant>,
    /// When the gateway's session began.
    session: Option<Instant>,
    /// How many updates came, or may have.
    changes: u64,
}

/// When the settings were asked for, and how many updates had come by then.
pub(crate) struct Asked(Instant, u64);

impl Kept {
    /// Keeps them, following the gateway.
    pub(crate) fn watching(mut live: broadcast::Receiver<Live>) -> Self {
        let kept = Self::default();
        let watched = kept.clone();
        tokio::spawn(async move {
            loop {
                match live.recv().await {
                    Ok(live) => watched.heard(&live),
                    Err(broadcast::error::RecvError::Lagged(_)) => watched.missed(),
                    Err(broadcast::error::RecvError::Closed) => return,
                }
            }
        });
        kept
    }

    fn lock(&self) -> MutexGuard<'_, Waiting> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// An event of the gateway's, which may change what's kept.
    fn heard(&self, live: &Live) {
        match live {
            Live::PlacesUsed(places) => {
                let mut waiting = self.lock();
                waiting.changes += 1;
                if let Some(kept) = &mut waiting.places {
                    kept.clone_from(places);
                }
            }
            Live::CommandsUsed(commands) => {
                let mut waiting = self.lock();
                waiting.changes += 1;
                if let Some(kept) = &mut waiting.commands {
                    kept.clone_from(commands);
                }
            }
            // A new session: what changed between the two went unseen.
            Live::CommandIndexStale(Stale::Before(begun)) => {
                let mut waiting = self.lock();
                waiting.session = Some(*begun);
                if waiting.asked.is_some_and(|asked| asked <= *begun) {
                    waiting.places = None;
                    waiting.commands = None;
                }
            }
            _ => {}
        }
    }

    /// Updates may have gone by unseen.
    fn missed(&self) {
        let mut waiting = self.lock();
        waiting.changes += 1;
        waiting.places = None;
        waiting.commands = None;
    }

    /// The settings are about to be asked for.
    pub(crate) fn asking(&self) -> Asked {
        Asked(Instant::now(), self.lock().changes)
    }

    /// Keeps what base64 `settings`, the whole `FrecencyUserSettings`
    /// `asked` for, say was used, unless something may have changed since.
    pub(crate) fn keep(&self, settings: &str, asked: &Asked) {
        // Nothing at all is more likely an answer not understood.
        if settings.is_empty() {
            return;
        }
        let places = read_places(settings).unwrap_or_default();
        let commands = read_commands(settings).unwrap_or_default();
        let mut waiting = self.lock();
        if waiting.changes != asked.1 || waiting.session.is_some_and(|begun| asked.0 <= begun) {
            return;
        }
        waiting.places = Some(places);
        waiting.commands = Some(commands);
        waiting.asked = Some(asked.0);
    }

    /// The places kept, for the core to follow from here on.
    pub(crate) fn take_places(&self) -> Option<Vec<(String, Uses)>> {
        self.lock().places.take()
    }

    /// The commands kept, as [`Self::take_places`].
    pub(crate) fn take_commands(&self) -> Option<Vec<(String, Uses)>> {
        self.lock().commands.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::put_bytes;

    /// The whole settings, with one place and one command used `total`
    /// times.
    fn used(total: u32) -> String {
        let uses = write_uses(&Uses {
            total,
            recent: vec![5],
        });
        let mut place = vec![(KEY << 3 | 1) as u8];
        place.extend(20u64.to_le_bytes());
        put_bytes(&mut place, VALUE, &uses);
        let mut command = Vec::new();
        put_bytes(&mut command, KEY, b"30");
        put_bytes(&mut command, VALUE, &uses);
        let mut settings = Vec::new();
        for (field, map, entry) in [
            (GUILD_AND_CHANNEL_FRECENCY, GUILD_AND_CHANNELS, place),
            (APPLICATION_COMMAND_FRECENCY, APPLICATION_COMMANDS, command),
        ] {
            let mut entries = Vec::new();
            put_bytes(&mut entries, map, &entry);
            put_bytes(&mut settings, field, &entries);
        }
        base64::engine::general_purpose::STANDARD.encode(settings)
    }

    /// The switcher and the command list asked for the whole settings again
    /// each, though the start had just read them.
    #[test]
    fn what_was_used_is_taken_from_an_answer_already_had() {
        let kept = Kept::default();
        assert_eq!(kept.take_places(), None, "nothing was asked yet");
        kept.keep(&used(1), &kept.asking());
        assert_eq!(kept.take_places(), read_places(&used(1)));
        assert_eq!(kept.take_places(), None, "once: the core has it now");
        // An update since is what's given.
        let commands = read_commands(&used(9)).expect("a command");
        kept.heard(&Live::CommandsUsed(commands.clone()));
        assert_eq!(kept.take_commands(), Some(commands));
    }

    #[test]
    fn what_was_used_is_asked_again_once_a_change_may_have_gone_unseen() {
        let kept = Kept::default();
        // An update while they were asked for: which is newer isn't known.
        let asked = kept.asking();
        kept.heard(&Live::PlacesUsed(Vec::new()));
        kept.keep(&used(1), &asked);
        assert_eq!(kept.take_places(), None);
        // A new session, whether the answer came before it or after.
        kept.keep(&used(1), &kept.asking());
        let asked = kept.asking();
        let session = |begun| Live::CommandIndexStale(Stale::Before(begun));
        kept.heard(&session(Instant::now()));
        assert_eq!((kept.take_places(), kept.take_commands()), (None, None));
        kept.keep(&used(1), &asked);
        assert_eq!(kept.take_places(), None);
        // One asked for in the session stays as its news comes late.
        let begun = Instant::now();
        std::thread::sleep(std::time::Duration::from_millis(20));
        kept.keep(&used(1), &kept.asking());
        kept.heard(&session(begun));
        assert!(kept.take_places().is_some());
        // Fallen behind the gateway.
        kept.keep(&used(1), &kept.asking());
        kept.missed();
        assert_eq!(kept.take_places(), None);
        assert_eq!(kept.take_commands(), None);
    }

    #[test]
    fn writes_the_favourite_emoji_as_it_reads_them() {
        let favorites = vec![
            "1400000000000000300".to_owned(),
            "skull_crossbones".to_owned(),
        ];
        let read = read_emojis(&write_favorite_emojis(&favorites)).expect("they read back");
        assert_eq!(read.favorites, Some(favorites));
        // Only the favourites: the uses aren't said, so a PATCH leaves them.
        assert_eq!((read.used, read.reactions), (None, None));
        // None at all is said too, as an empty list.
        let none = base64::engine::general_purpose::STANDARD
            .decode(write_favorite_emojis(&[]))
            .unwrap();
        assert_eq!(none, [(FAVORITE_EMOJIS << 3 | 2) as u8, 0]);
    }

    #[test]
    fn reads_the_commands_used() {
        let item = vec![(TOTAL_USES << 3) as u8, 3, (RECENT_USES << 3) as u8, 9];
        let key = b"1100000000000000001";
        let mut entry = Vec::new();
        put_bytes(&mut entry, KEY, key);
        put_bytes(&mut entry, VALUE, &item);
        let mut frecency = Vec::new();
        put_bytes(&mut frecency, APPLICATION_COMMANDS, &entry);
        let mut settings = Vec::new();
        put_bytes(&mut settings, APPLICATION_COMMAND_FRECENCY, &frecency);
        let encoded = base64::engine::general_purpose::STANDARD.encode(settings);
        assert_eq!(
            read_commands(&encoded),
            Some(vec![(
                "1100000000000000001".to_owned(),
                Uses {
                    total: 3,
                    recent: vec![9]
                }
            )])
        );
        assert_eq!(read_commands(""), None);
    }

    #[test]
    fn reads_the_places_used_and_when() {
        let mut item = vec![(TOTAL_USES << 3) as u8, 7];
        let mut packed = Vec::new();
        for at in [1_700_000_000_000u64, 1_600_000_000_000, 0] {
            crate::settings::put_varint(&mut packed, at);
        }
        put_bytes(&mut item, RECENT_USES, &packed);
        let mut entry = vec![(KEY << 3 | 1) as u8];
        entry.extend(81_384_788_765_712_384u64.to_le_bytes());
        put_bytes(&mut entry, VALUE, &item);
        let mut map = Vec::new();
        put_bytes(&mut map, GUILD_AND_CHANNELS, &entry);
        let mut settings = Vec::new();
        put_bytes(&mut settings, GUILD_AND_CHANNEL_FRECENCY, &map);
        let encoded = base64::engine::general_purpose::STANDARD.encode(settings);
        assert_eq!(
            read_places(&encoded),
            Some(vec![(
                "81384788765712384".into(),
                Uses {
                    total: 7,
                    recent: vec![1_600_000_000_000, 1_700_000_000_000],
                }
            )])
        );
        assert_eq!(read_places(""), None, "an update without them");
    }

    #[test]
    fn reads_the_favourite_and_used_emoji() {
        let mut favorites = Vec::new();
        put_bytes(&mut favorites, EMOJIS, b"skull_crossbones");
        put_bytes(&mut favorites, EMOJIS, b"1234567890");
        let mut item = vec![(TOTAL_USES << 3) as u8, 3];
        let mut packed = Vec::new();
        crate::settings::put_varint(&mut packed, 1_700_000_000_000);
        put_bytes(&mut item, RECENT_USES, &packed);
        let mut entry = Vec::new();
        put_bytes(&mut entry, KEY, b"joy");
        put_bytes(&mut entry, VALUE, &item);
        let mut used = Vec::new();
        put_bytes(&mut used, EMOJIS, &entry);
        let mut settings = Vec::new();
        put_bytes(&mut settings, FAVORITE_EMOJIS, &favorites);
        put_bytes(&mut settings, EMOJI_FRECENCY, &used);
        put_bytes(&mut settings, EMOJI_REACTION_FRECENCY, &used);
        let encoded = base64::engine::general_purpose::STANDARD.encode(settings);
        let joy = vec![(
            "joy".to_owned(),
            Uses {
                total: 3,
                recent: vec![1_700_000_000_000],
            },
        )];
        assert_eq!(
            read_emojis(&encoded),
            Some(Emojis {
                favorites: Some(vec!["skull_crossbones".into(), "1234567890".into()]),
                used: Some(joy.clone()),
                reactions: Some(joy),
            })
        );
        assert_eq!(read_emojis(""), None, "an update without them");
        // A partial update leaves out what didn't change.
        let mut only = Vec::new();
        put_bytes(&mut only, FAVORITE_EMOJIS, &favorites);
        let only = base64::engine::general_purpose::STANDARD.encode(only);
        assert_eq!(read_emojis(&only).unwrap().used, None);
    }
}
