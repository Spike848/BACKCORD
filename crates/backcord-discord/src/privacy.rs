//! The account's privacy and safety settings, as Discord's user settings
//! keep them: who can send it DMs and friend requests, where its activity
//! shows and who can join it, who sees its full profile, and how DMs and
//! servers filter spam and sexual media.
//!
//! They are two fields of the settings' protobuf, `PreloadedUserSettings`:
//! `privacy` and `text_and_images`. A PATCH puts each top-level field it
//! carries in place of the old one, so a change sends its field whole,
//! with the rest of it, unknown parts too, as they were.

use base64::Engine;

use crate::settings::{Field, VARINT, fields, message, put_bytes, put_field, put_varint};

/// `PreloadedUserSettings.text_and_images` and `.privacy`.
const TEXT_AND_IMAGES: u64 = 6;
const PRIVACY: u64 = 8;
/// `PrivacySettings.allow_activity_party_privacy_friends` and
/// `_voice_channel`, `BoolValue`s that are on when left out.
const PARTY_FRIENDS: u64 = 1;
const PARTY_VOICE: u64 = 2;
/// `PrivacySettings.restricted_guild_ids`: the servers whose members can't
/// send DMs; and `default_guilds_restricted`, a `bool`, for servers joined
/// later.
const DMS_RESTRICTED: u64 = 3;
const DMS_RESTRICTED_DEFAULT: u64 = 4;
/// `PrivacySettings.friend_source_flags`, a `UInt32Value`.
const FRIEND_SOURCES: u64 = 11;
/// `PrivacySettings.activity_restricted_guild_ids`: the servers that don't
/// see the activity; `activity_joining_restricted_guild_ids`: the servers
/// whose members can't join it.
const ACTIVITY_RESTRICTED: u64 = 13;
const JOINING_RESTRICTED: u64 = 15;
/// `PrivacySettings.default_guilds_activity_restricted_v2`, an enum.
const ACTIVITY_DEFAULT: u64 = 29;
/// `PrivacySettings.profile_visibility`, an enum.
const PROFILE_VISIBILITY: u64 = 32;
/// `TextAndImagesSettings.dm_spam_filter_v2`, an enum, and
/// `explicit_content_settings`, whose fields 1 to 3 say how servers, DMs
/// from friends and DMs from others treat sexual media.
const SPAM_FILTER: u64 = 27;
const EXPLICIT: u64 = 29;
/// `TextAndImagesSettings.include_stickers_in_autocomplete`, a
/// `BoolValue`: the composer's `:` suggestions list stickers too; off when
/// left out.
const STICKERS_AUTOCOMPLETE: u64 = 28;

/// Friend requests from friends of friends, from members of a shared
/// server, and from anyone (which takes the other two).
pub const FROM_FRIENDS_OF_FRIENDS: u32 = 1 << 1;
pub const FROM_SERVER_MEMBERS: u32 = 1 << 2;
pub const FROM_EVERYONE: u32 = 1 << 3 | FROM_FRIENDS_OF_FRIENDS | FROM_SERVER_MEMBERS;

/// Which servers show the activity when they're joined.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivityDefault {
    All,
    /// Servers with 200 or fewer members.
    Small,
    None,
}

/// Who sees the full profile; the rest see a limited one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileVisibility {
    FriendsAndAllServers,
    FriendsAndSmallServers,
    FriendsOnly,
}

/// Which DMs go to the Spam inbox.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpamFilter {
    All,
    NonFriends,
    Off,
}

/// What happens to media that may be sexual.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Redaction {
    Show,
    Blur,
    Block,
}

/// Where the media filter applies: `Privacy::media` in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaFrom {
    FriendDms = 0,
    OtherDms = 1,
    Servers = 2,
}

/// What the settings say, with Discord's defaults where they say nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Privacy {
    /// Members of servers joined from now on can't send DMs.
    pub dms_off_in_new_servers: bool,
    /// The servers whose members can't send DMs.
    pub dms_off_in: Vec<String>,
    /// [`FROM_EVERYONE`] and the others, together.
    pub friend_sources: u32,
    /// Friends join the game without asking.
    pub party_friends: bool,
    /// Who's in the voice channel joins the game without asking.
    pub party_voice: bool,
    pub activity_default: ActivityDefault,
    /// The servers that don't see the activity.
    pub activity_off_in: Vec<String>,
    /// The servers whose members can't join it.
    pub joining_off_in: Vec<String>,
    pub profile: ProfileVisibility,
    pub spam: SpamFilter,
    /// By [`MediaFrom`].
    pub media: [Redaction; 3],
    /// Chat's "Show stickers in autocomplete results".
    pub stickers_in_autocomplete: bool,
}

impl Default for Privacy {
    fn default() -> Self {
        Self {
            dms_off_in_new_servers: false,
            dms_off_in: Vec::new(),
            friend_sources: FROM_EVERYONE,
            party_friends: true,
            party_voice: true,
            activity_default: ActivityDefault::All,
            activity_off_in: Vec::new(),
            joining_off_in: Vec::new(),
            profile: ProfileVisibility::FriendsAndAllServers,
            spam: SpamFilter::NonFriends,
            // Unset, Discord blocks it in DMs from others and shows it
            // elsewhere.
            media: [Redaction::Show, Redaction::Block, Redaction::Show],
            stickers_in_autocomplete: false,
        }
    }
}

/// A change made from the settings or a server's Privacy Settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// DMs from members of servers joined later; and the servers already
    /// joined, all of them, when the change goes for them too.
    DmsInNewServers {
        allowed: bool,
        existing: Option<Vec<String>>,
    },
    /// DMs from one server's members.
    DmsIn {
        server: String,
        allowed: bool,
    },
    FriendSources(u32),
    PartyFriends(bool),
    PartyVoice(bool),
    ActivityDefault(ActivityDefault),
    /// One server sees the activity, or doesn't.
    ActivityIn {
        server: String,
        shared: bool,
    },
    /// One server's members can join it, or can't.
    JoiningIn {
        server: String,
        allowed: bool,
    },
    Profile(ProfileVisibility),
    Spam(SpamFilter),
    Media(MediaFrom, Redaction),
    StickersInAutocomplete(bool),
}

impl Privacy {
    /// Takes in what base64 settings, all or some of them, say: a partial
    /// update leaves the fields it doesn't carry as they were.
    pub fn update(&mut self, encoded: &str) {
        let Ok(data) = base64::engine::general_purpose::STANDARD.decode(encoded) else {
            return;
        };
        if let Some(privacy) = message(&data, PRIVACY) {
            self.read_privacy(privacy);
        }
        if let Some(text) = message(&data, TEXT_AND_IMAGES) {
            self.read_text(text);
        }
    }

    /// Whether base64 settings carry any of these.
    pub fn in_settings(encoded: &str) -> bool {
        base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .is_ok_and(|data| {
                message(&data, PRIVACY).is_some() || message(&data, TEXT_AND_IMAGES).is_some()
            })
    }

    fn read_privacy(&mut self, privacy: &[u8]) {
        let defaults = Self::default();
        self.dms_off_in_new_servers = defaults.dms_off_in_new_servers;
        self.dms_off_in.clear();
        self.friend_sources = defaults.friend_sources;
        self.party_friends = true;
        self.party_voice = true;
        self.activity_default = defaults.activity_default;
        self.activity_off_in.clear();
        self.joining_off_in.clear();
        self.profile = defaults.profile;
        for (number, value) in fields(privacy) {
            match number {
                PARTY_FRIENDS => self.party_friends = wrapped(&value).is_none_or(|on| on != 0),
                PARTY_VOICE => self.party_voice = wrapped(&value).is_none_or(|on| on != 0),
                DMS_RESTRICTED => self.dms_off_in.extend(ids(&value)),
                DMS_RESTRICTED_DEFAULT => {
                    self.dms_off_in_new_servers = matches!(value, Field::Varint(on) if on != 0);
                }
                FRIEND_SOURCES => {
                    self.friend_sources = wrapped(&value).unwrap_or(0) as u32;
                }
                ACTIVITY_RESTRICTED => self.activity_off_in.extend(ids(&value)),
                JOINING_RESTRICTED => self.joining_off_in.extend(ids(&value)),
                ACTIVITY_DEFAULT => {
                    self.activity_default = match value {
                        Field::Varint(2) => ActivityDefault::Small,
                        Field::Varint(3) => ActivityDefault::None,
                        _ => ActivityDefault::All,
                    };
                }
                PROFILE_VISIBILITY => {
                    self.profile = match value {
                        Field::Varint(1) => ProfileVisibility::FriendsOnly,
                        Field::Varint(2) => ProfileVisibility::FriendsAndSmallServers,
                        _ => ProfileVisibility::FriendsAndAllServers,
                    };
                }
                _ => {}
            }
        }
    }

    fn read_text(&mut self, text: &[u8]) {
        let defaults = Self::default();
        self.spam = defaults.spam;
        self.media = defaults.media;
        self.stickers_in_autocomplete = defaults.stickers_in_autocomplete;
        for (number, value) in fields(text) {
            match (number, value) {
                (STICKERS_AUTOCOMPLETE, value) => {
                    self.stickers_in_autocomplete = wrapped(&value).is_some_and(|on| on != 0);
                }
                (SPAM_FILTER, Field::Varint(filter)) => {
                    self.spam = match filter {
                        1 => SpamFilter::Off,
                        3 => SpamFilter::All,
                        _ => SpamFilter::NonFriends,
                    };
                }
                (EXPLICIT, Field::Bytes(explicit)) => {
                    for (number, value) in fields(explicit) {
                        let place = match number {
                            1 => MediaFrom::Servers,
                            2 => MediaFrom::FriendDms,
                            3 => MediaFrom::OtherDms,
                            _ => continue,
                        };
                        let redaction = match value {
                            Field::Varint(1) => Redaction::Show,
                            Field::Varint(2) => Redaction::Blur,
                            Field::Varint(3) => Redaction::Block,
                            _ => continue,
                        };
                        self.media[place as usize] = redaction;
                    }
                }
                _ => {}
            }
        }
    }

    /// Whether one server's members can send DMs.
    pub fn dms_allowed_in(&self, server: &str) -> bool {
        !self.dms_off_in.iter().any(|id| id == server)
    }

    /// Whether one server sees the activity.
    pub fn activity_shared_in(&self, server: &str) -> bool {
        !self.activity_off_in.iter().any(|id| id == server)
    }

    /// Whether one server's members can join the activity.
    pub fn joining_allowed_in(&self, server: &str) -> bool {
        !self.joining_off_in.iter().any(|id| id == server)
    }

    /// The settings with a change made, as they show until Discord says.
    pub fn apply(&mut self, change: &Change) {
        let set = |list: &mut Vec<String>, server: &str, off: bool| {
            list.retain(|id| id != server);
            if off {
                list.push(server.to_owned());
            }
        };
        match change {
            Change::DmsInNewServers { allowed, existing } => {
                self.dms_off_in_new_servers = !allowed;
                if let Some(servers) = existing {
                    self.dms_off_in = if *allowed {
                        Vec::new()
                    } else {
                        servers.clone()
                    };
                }
            }
            Change::DmsIn { server, allowed } => set(&mut self.dms_off_in, server, !allowed),
            Change::FriendSources(flags) => self.friend_sources = *flags,
            Change::PartyFriends(on) => self.party_friends = *on,
            Change::PartyVoice(on) => self.party_voice = *on,
            Change::ActivityDefault(default) => self.activity_default = *default,
            Change::ActivityIn { server, shared } => {
                set(&mut self.activity_off_in, server, !shared);
            }
            Change::JoiningIn { server, allowed } => {
                set(&mut self.joining_off_in, server, !allowed);
            }
            Change::Profile(profile) => self.profile = *profile,
            Change::Spam(spam) => self.spam = *spam,
            Change::Media(from, redaction) => self.media[*from as usize] = *redaction,
            Change::StickersInAutocomplete(on) => self.stickers_in_autocomplete = *on,
        }
    }
}

/// A `BoolValue` or `UInt32Value`'s value: none for a field that isn't one,
/// 0 for one that leaves its value out.
fn wrapped(value: &Field<'_>) -> Option<u64> {
    let Field::Bytes(wrapper) = value else {
        return None;
    };
    Some(
        fields(wrapper)
            .find_map(|(number, value)| match value {
                Field::Varint(value) if number == 1 => Some(value),
                _ => None,
            })
            .unwrap_or(0),
    )
}

/// A `repeated fixed64`'s ids, packed or one a field.
fn ids(value: &Field<'_>) -> Vec<String> {
    match value {
        Field::Fixed64(id) => vec![id.to_string()],
        Field::Bytes(packed) => packed
            .chunks_exact(8)
            .map(|bytes| u64::from_le_bytes(bytes.try_into().expect("eight bytes")).to_string())
            .collect(),
        _ => Vec::new(),
    }
}

/// Base64 settings for a PATCH that makes `change` to `current`, the
/// account's settings in base64: the one top-level field it touches,
/// whole, the rest of that field as it was.
pub fn write(current: &str, change: &Change) -> String {
    let data = base64::engine::general_purpose::STANDARD
        .decode(current)
        .unwrap_or_default();
    let mut settings = Vec::new();
    match change {
        Change::Spam(_) | Change::Media(..) | Change::StickersInAutocomplete(_) => {
            let text = message(&data, TEXT_AND_IMAGES).unwrap_or_default();
            put_bytes(&mut settings, TEXT_AND_IMAGES, &write_text(text, change));
        }
        _ => {
            let privacy = message(&data, PRIVACY).unwrap_or_default();
            put_bytes(&mut settings, PRIVACY, &write_privacy(privacy, change));
        }
    }
    base64::engine::general_purpose::STANDARD.encode(settings)
}

/// `message` without the fields `numbers`, the rest as it was.
fn without(message: &[u8], numbers: &[u64]) -> Vec<u8> {
    let mut kept = Vec::new();
    for (number, value) in fields(message) {
        if !numbers.contains(&number) {
            put_field(&mut kept, number, &value);
        }
    }
    kept
}

/// A wrapper message, `BoolValue` or `UInt32Value`, holding `value`.
fn wrapper(value: u64) -> Vec<u8> {
    let mut wrapper = Vec::new();
    if value != 0 {
        put_varint(&mut wrapper, 1 << 3 | VARINT);
        put_varint(&mut wrapper, value);
    }
    wrapper
}

fn put_enum(out: &mut Vec<u8>, number: u64, value: u64) {
    if value != 0 {
        put_varint(out, number << 3 | VARINT);
        put_varint(out, value);
    }
}

/// Server ids as a packed `repeated fixed64`.
fn put_ids(out: &mut Vec<u8>, number: u64, ids: &[String]) {
    let packed: Vec<u8> = ids
        .iter()
        .filter_map(|id| id.parse::<u64>().ok())
        .flat_map(u64::to_le_bytes)
        .collect();
    if !packed.is_empty() {
        put_bytes(out, number, &packed);
    }
}

fn write_privacy(privacy: &[u8], change: &Change) -> Vec<u8> {
    let mut now = Privacy::default();
    now.read_privacy(privacy);
    now.apply(change);
    let touched: &[u64] = match change {
        Change::DmsInNewServers { existing, .. } => {
            if existing.is_some() {
                &[DMS_RESTRICTED_DEFAULT, DMS_RESTRICTED]
            } else {
                &[DMS_RESTRICTED_DEFAULT]
            }
        }
        Change::DmsIn { .. } => &[DMS_RESTRICTED],
        Change::FriendSources(_) => &[FRIEND_SOURCES],
        Change::PartyFriends(_) => &[PARTY_FRIENDS],
        Change::PartyVoice(_) => &[PARTY_VOICE],
        Change::ActivityDefault(_) => &[ACTIVITY_DEFAULT],
        Change::ActivityIn { .. } => &[ACTIVITY_RESTRICTED],
        Change::JoiningIn { .. } => &[JOINING_RESTRICTED],
        Change::Profile(_) => &[PROFILE_VISIBILITY],
        Change::Spam(_) | Change::Media(..) | Change::StickersInAutocomplete(_) => &[],
    };
    let mut out = without(privacy, touched);
    for &number in touched {
        match number {
            DMS_RESTRICTED_DEFAULT => {
                put_enum(&mut out, number, u64::from(now.dms_off_in_new_servers));
            }
            DMS_RESTRICTED => put_ids(&mut out, number, &now.dms_off_in),
            FRIEND_SOURCES => {
                // Its wrapper goes even for none, which differs from unset.
                let mut wrapper = Vec::new();
                put_varint(&mut wrapper, 1 << 3 | VARINT);
                put_varint(&mut wrapper, u64::from(now.friend_sources));
                put_bytes(&mut out, number, &wrapper);
            }
            PARTY_FRIENDS => put_bytes(&mut out, number, &wrapper(u64::from(now.party_friends))),
            PARTY_VOICE => put_bytes(&mut out, number, &wrapper(u64::from(now.party_voice))),
            ACTIVITY_DEFAULT => put_enum(
                &mut out,
                number,
                match now.activity_default {
                    ActivityDefault::All => 1,
                    ActivityDefault::Small => 2,
                    ActivityDefault::None => 3,
                },
            ),
            ACTIVITY_RESTRICTED => put_ids(&mut out, number, &now.activity_off_in),
            JOINING_RESTRICTED => put_ids(&mut out, number, &now.joining_off_in),
            PROFILE_VISIBILITY => put_enum(
                &mut out,
                number,
                match now.profile {
                    ProfileVisibility::FriendsOnly => 1,
                    ProfileVisibility::FriendsAndSmallServers => 2,
                    ProfileVisibility::FriendsAndAllServers => 3,
                },
            ),
            _ => {}
        }
    }
    out
}

fn write_text(text: &[u8], change: &Change) -> Vec<u8> {
    match change {
        Change::Spam(spam) => {
            let mut out = without(text, &[SPAM_FILTER]);
            put_enum(
                &mut out,
                SPAM_FILTER,
                match spam {
                    SpamFilter::Off => 1,
                    SpamFilter::NonFriends => 2,
                    SpamFilter::All => 3,
                },
            );
            out
        }
        Change::Media(from, redaction) => {
            let explicit = fields(text)
                .find_map(|(number, value)| match value {
                    Field::Bytes(explicit) if number == EXPLICIT => Some(explicit),
                    _ => None,
                })
                .unwrap_or_default();
            let number = match from {
                MediaFrom::Servers => 1,
                MediaFrom::FriendDms => 2,
                MediaFrom::OtherDms => 3,
            };
            let mut explicit = without(explicit, &[number]);
            put_enum(
                &mut explicit,
                number,
                match redaction {
                    Redaction::Show => 1,
                    Redaction::Blur => 2,
                    Redaction::Block => 3,
                },
            );
            let mut out = without(text, &[EXPLICIT]);
            put_bytes(&mut out, EXPLICIT, &explicit);
            out
        }
        Change::StickersInAutocomplete(on) => {
            // Its wrapper goes even when off, which differs from unset.
            let mut out = without(text, &[STICKERS_AUTOCOMPLETE]);
            let mut wrapper = Vec::new();
            put_varint(&mut wrapper, 1 << 3 | VARINT);
            put_varint(&mut wrapper, u64::from(*on));
            put_bytes(&mut out, STICKERS_AUTOCOMPLETE, &wrapper);
            out
        }
        _ => text.to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(changes: &[Change]) -> (String, Privacy) {
        let mut settings = String::new();
        for change in changes {
            let patch = write(&settings, change);
            settings = merge(&settings, &patch);
        }
        let mut read = Privacy::default();
        read.update(&settings);
        (settings, read)
    }

    /// The account's settings with a PATCH's top-level fields in place of
    /// theirs, as Discord keeps them.
    fn merge(current: &str, patch: &str) -> String {
        let decode = |text: &str| {
            base64::engine::general_purpose::STANDARD
                .decode(text)
                .unwrap_or_default()
        };
        let (current, patch) = (decode(current), decode(patch));
        let patched: Vec<u64> = fields(&patch).map(|(number, _)| number).collect();
        let mut out = without(&current, &patched);
        out.extend_from_slice(&patch);
        base64::engine::general_purpose::STANDARD.encode(out)
    }

    #[test]
    fn reads_discords_defaults_from_settings_that_say_nothing() {
        let mut read = Privacy::default();
        read.update("");
        assert_eq!(read, Privacy::default());
        assert!(read.dms_allowed_in("1"));
        assert_eq!(read.friend_sources, FROM_EVERYONE);
        assert_eq!(read.media[MediaFrom::OtherDms as usize], Redaction::Block);
    }

    #[test]
    fn each_change_keeps_the_others() {
        let (_, read) = after(&[
            Change::DmsIn {
                server: "11".into(),
                allowed: false,
            },
            Change::DmsInNewServers {
                allowed: false,
                existing: None,
            },
            Change::FriendSources(FROM_FRIENDS_OF_FRIENDS),
            Change::PartyFriends(false),
            Change::ActivityIn {
                server: "12".into(),
                shared: false,
            },
            Change::JoiningIn {
                server: "13".into(),
                allowed: false,
            },
            Change::ActivityDefault(ActivityDefault::Small),
            Change::Profile(ProfileVisibility::FriendsOnly),
            Change::Spam(SpamFilter::All),
            Change::Media(MediaFrom::Servers, Redaction::Blur),
            Change::Media(MediaFrom::FriendDms, Redaction::Block),
            Change::StickersInAutocomplete(true),
        ]);
        assert_eq!(
            read,
            Privacy {
                dms_off_in_new_servers: true,
                dms_off_in: vec!["11".into()],
                friend_sources: FROM_FRIENDS_OF_FRIENDS,
                party_friends: false,
                party_voice: true,
                activity_default: ActivityDefault::Small,
                activity_off_in: vec!["12".into()],
                joining_off_in: vec!["13".into()],
                profile: ProfileVisibility::FriendsOnly,
                spam: SpamFilter::All,
                media: [Redaction::Block, Redaction::Block, Redaction::Blur],
                stickers_in_autocomplete: true,
            }
        );
        assert!(!read.dms_allowed_in("11") && read.dms_allowed_in("12"));
    }

    #[test]
    fn applying_to_existing_servers_sets_them_all() {
        let servers = vec!["1".to_owned(), "2".to_owned()];
        let (_, read) = after(&[Change::DmsInNewServers {
            allowed: false,
            existing: Some(servers.clone()),
        }]);
        assert!(read.dms_off_in_new_servers);
        assert_eq!(read.dms_off_in, servers);
        let (_, read) = after(&[
            Change::DmsInNewServers {
                allowed: false,
                existing: Some(servers.clone()),
            },
            Change::DmsInNewServers {
                allowed: true,
                existing: None,
            },
        ]);
        assert!(!read.dms_off_in_new_servers);
        assert_eq!(read.dms_off_in, servers, "the servers stay as they were");
        let (_, read) = after(&[
            Change::DmsInNewServers {
                allowed: false,
                existing: Some(servers.clone()),
            },
            Change::DmsInNewServers {
                allowed: true,
                existing: Some(servers),
            },
        ]);
        assert!(read.dms_off_in.is_empty());
    }

    #[test]
    fn keeps_what_it_doesnt_know() {
        // privacy { detect_platform_accounts { value: true } }, and
        // text_and_images { message_display_compact { value: true } }.
        let mut privacy = Vec::new();
        put_bytes(&mut privacy, 8, &wrapper(1));
        let mut text = Vec::new();
        put_bytes(&mut text, 17, &wrapper(1));
        let mut settings = Vec::new();
        put_bytes(&mut settings, PRIVACY, &privacy);
        put_bytes(&mut settings, TEXT_AND_IMAGES, &text);
        let settings = base64::engine::general_purpose::STANDARD.encode(settings);
        let patch = write(&settings, &Change::Profile(ProfileVisibility::FriendsOnly));
        let data = base64::engine::general_purpose::STANDARD
            .decode(&patch)
            .unwrap();
        let written = message(&data, PRIVACY).unwrap();
        assert!(message(written, 8).is_some(), "the unknown field stays");
        assert!(
            message(&data, TEXT_AND_IMAGES).is_none(),
            "one field a write"
        );
        let patch = write(&settings, &Change::Spam(SpamFilter::Off));
        let data = base64::engine::general_purpose::STANDARD
            .decode(&patch)
            .unwrap();
        assert!(message(message(&data, TEXT_AND_IMAGES).unwrap(), 17).is_some());
    }

    #[test]
    fn stickers_in_autocomplete_turn_off_again() {
        let (_, read) = after(&[
            Change::StickersInAutocomplete(true),
            Change::StickersInAutocomplete(false),
        ]);
        assert!(!read.stickers_in_autocomplete);
        let (_, read) = after(&[Change::StickersInAutocomplete(true)]);
        assert!(read.stickers_in_autocomplete);
    }

    #[test]
    fn no_friend_requests_at_all_is_kept_as_none() {
        let (_, read) = after(&[Change::FriendSources(0)]);
        assert_eq!(read.friend_sources, 0);
    }
}
