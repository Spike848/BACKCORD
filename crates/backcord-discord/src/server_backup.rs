//! A server's backup: what Discord says of its settings, roles, categories
//! and channels, kept to read in a file of its own, and what changed between
//! two of them. Nothing here writes to Discord: a backup is only looked at.

use std::collections::{BTreeMap, HashMap, HashSet};

use anyhow::{Context as _, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::ready::OBFUSCATED_NAME;

/// What the file says it is, and the newest form of it known here.
const WHAT: &str = "BACKCORD server backup";
const FORMAT: u32 = 1;

/// The largest file read as a backup.
pub const LARGEST: u64 = 32 * 1024 * 1024;

/// The fields of a guild, a role and a channel object that are kept.
const SETTINGS: [&str; 17] = [
    "name",
    "description",
    "icon",
    "banner",
    "splash",
    "verification_level",
    "explicit_content_filter",
    "default_message_notifications",
    "mfa_level",
    "afk_channel_id",
    "afk_timeout",
    "system_channel_id",
    "system_channel_flags",
    "rules_channel_id",
    "public_updates_channel_id",
    "preferred_locale",
    "premium_progress_bar_enabled",
];
const ROLE: [&str; 10] = [
    "id",
    "name",
    "position",
    "permissions",
    "color",
    "colors",
    "hoist",
    "mentionable",
    "icon",
    "unicode_emoji",
];
const CHANNEL: [&str; 19] = [
    "id",
    "type",
    "name",
    "position",
    "parent_id",
    "permission_overwrites",
    "topic",
    "nsfw",
    "rate_limit_per_user",
    "bitrate",
    "user_limit",
    "rtc_region",
    "video_quality_mode",
    "default_auto_archive_duration",
    "default_thread_rate_limit_per_user",
    "available_tags",
    "default_reaction_emoji",
    "default_sort_order",
    "default_forum_layout",
];

/// The fields told of by themselves: a place in the order, and rights.
const APART: [&str; 4] = ["id", "position", "permissions", "permission_overwrites"];

type Fields = Map<String, Value>;

/// A backup, as its file has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ServerBackup {
    what: String,
    format: u32,
    /// The server's id.
    pub server: String,
    pub name: String,
    /// When it was made, in Unix seconds.
    pub taken: u64,
    settings: Fields,
    roles: Vec<Fields>,
    /// Its channels, categories among them. One this account couldn't see
    /// then has only its id and `hidden`.
    channels: Vec<Fields>,
}

/// What a change is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackupItem {
    Server,
    Role,
    Category,
    /// By Discord's channel type.
    Channel(u64),
}

/// A value, before or now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BackupValue {
    None,
    Yes(bool),
    Number(i64),
    Text(String),
    /// A picture, which only its own hash names.
    Picture,
}

/// Whose rights in a channel changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BackupWho {
    /// By name.
    Role(String),
    /// By user id.
    Member(String),
}

/// One thing that's different.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BackupDifference {
    /// A field, by Discord's key.
    Value {
        key: String,
        from: BackupValue,
        to: BackupValue,
    },
    /// It has another place among the others.
    Moved,
    /// A role gives a permission, by its bit's number, or no longer does.
    Permission { bit: u32, given: bool },
    /// What a role or member may do in a channel: allowed, denied or
    /// neither.
    Right {
        who: BackupWho,
        bit: u32,
        from: Option<bool>,
        to: Option<bool>,
    },
}

/// What happened to a thing since the backup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BackupChanged {
    Added,
    Removed,
    Changed(Vec<BackupDifference>),
}

/// A thing that isn't as it was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupChange {
    pub item: BackupItem,
    /// Its name now, or the last one it had.
    pub name: String,
    pub changed: BackupChanged,
}

fn text<'a>(fields: &'a Fields, key: &str) -> &'a str {
    fields.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn number(fields: &Fields, key: &str) -> i64 {
    fields.get(key).and_then(Value::as_i64).unwrap_or_default()
}

fn hidden(fields: &Fields) -> bool {
    fields.contains_key("hidden")
}

/// Only `keys` of an object.
fn kept(object: &Value, keys: &[&str]) -> Fields {
    keys.iter()
        .filter_map(|key| Some(((*key).to_owned(), object.get(key)?.clone())))
        .collect()
}

impl ServerBackup {
    /// From Discord's guild object and its channels, as of `taken`.
    pub fn read(guild: &Value, channels: &Value, taken: u64) -> Result<Self> {
        let server = guild["id"].as_str().context("Discord sent no server")?;
        let roles = guild["roles"].as_array().context("Discord sent no roles")?;
        let channels = channels.as_array().context("Discord sent no channels")?;
        Ok(Self {
            what: WHAT.to_owned(),
            format: FORMAT,
            server: server.to_owned(),
            name: guild["name"].as_str().unwrap_or_default().to_owned(),
            taken,
            settings: kept(guild, &SETTINGS),
            roles: roles.iter().map(|role| kept(role, &ROLE)).collect(),
            channels: channels
                .iter()
                .map(|channel| {
                    if channel["name"] != OBFUSCATED_NAME {
                        return kept(channel, &CHANNEL);
                    }
                    let mut unseen = kept(channel, &["id", "type"]);
                    unseen.insert("hidden".to_owned(), Value::Bool(true));
                    unseen
                })
                .collect(),
        })
    }

    /// The file's words.
    pub fn write(&self) -> Result<Vec<u8>> {
        Ok(serde_json::to_vec_pretty(self)?)
    }

    /// A file's, or why it isn't one.
    pub fn parse(file: &[u8]) -> Result<Self> {
        let Ok(backup) = serde_json::from_slice::<Self>(file) else {
            bail!("That file isn't a server backup.");
        };
        if backup.what != WHAT {
            bail!("That file isn't a server backup.");
        }
        if backup.format > FORMAT {
            bail!("That backup was made by a newer BACKCORD.");
        }
        Ok(backup)
    }

    /// How many roles it has besides @everyone, and how many channels and
    /// categories it could see.
    pub fn counts(&self) -> (usize, usize) {
        (
            self.roles.len().saturating_sub(1),
            self.channels.iter().filter(|one| !hidden(one)).count(),
        )
    }

    fn channel_name(&self, id: &str) -> Option<&str> {
        self.channels
            .iter()
            .find(|channel| text(channel, "id") == id)
            .map(|channel| text(channel, "name"))
            .filter(|name| !name.is_empty())
    }

    fn role_name(&self, id: &str) -> Option<&str> {
        self.roles
            .iter()
            .find(|role| text(role, "id") == id)
            .map(|role| text(role, "name"))
    }

    /// A field as it reads here.
    fn value(&self, key: &str, value: Option<&Value>) -> BackupValue {
        let words = |words: Vec<String>| {
            if words.is_empty() {
                BackupValue::None
            } else {
                BackupValue::Text(words.join(", "))
            }
        };
        let hex = |rgb: u64| format!("#{rgb:06X}");
        match (key, value) {
            (_, None | Some(Value::Null)) => BackupValue::None,
            ("icon" | "banner" | "splash", Some(_)) => BackupValue::Picture,
            ("color", Some(rgb)) => match rgb.as_u64() {
                Some(rgb) if rgb != 0 => BackupValue::Text(hex(rgb)),
                _ => BackupValue::None,
            },
            ("colors", Some(colors)) => words(
                ["primary_color", "secondary_color", "tertiary_color"]
                    .iter()
                    .filter_map(|key| colors[key].as_u64())
                    .filter(|rgb| *rgb != 0)
                    .map(hex)
                    .collect(),
            ),
            ("available_tags", Some(tags)) => words(
                tags.as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|tag| tag["name"].as_str().map(str::to_owned))
                    .collect(),
            ),
            ("default_reaction_emoji", Some(emoji)) => words(
                emoji["emoji_name"]
                    .as_str()
                    .or_else(|| emoji["emoji_id"].as_str())
                    .map(str::to_owned)
                    .into_iter()
                    .collect(),
            ),
            (_, Some(Value::Bool(on))) => BackupValue::Yes(*on),
            (_, Some(Value::Number(number))) => number.as_i64().map_or_else(
                || BackupValue::Text(number.to_string()),
                BackupValue::Number,
            ),
            (_, Some(Value::String(words)))
                if key == "parent_id" || key.ends_with("channel_id") =>
            {
                BackupValue::Text(self.channel_name(words).unwrap_or(words).to_owned())
            }
            (_, Some(Value::String(words))) if words.is_empty() => BackupValue::None,
            (_, Some(Value::String(words))) => BackupValue::Text(words.clone()),
            (_, Some(other)) => BackupValue::Text(other.to_string()),
        }
    }
}

/// Whether two values say the same: one left out is as good as none.
fn same(a: Option<&Value>, b: Option<&Value>) -> bool {
    fn some(value: Option<&Value>) -> Option<&Value> {
        value.filter(|value| !value.is_null() && value.as_str() != Some(""))
    }
    some(a) == some(b)
}

/// The fields that differ, but those told of by themselves.
fn differences(
    before: &ServerBackup,
    now: &ServerBackup,
    was: &Fields,
    is: &Fields,
    keys: &[&str],
) -> Vec<BackupDifference> {
    keys.iter()
        .filter(|key| !APART.contains(key))
        // A role's `colors` say its `color` too.
        .filter(|key| {
            **key != "color" || !(was.contains_key("colors") && is.contains_key("colors"))
        })
        .filter(|key| !same(was.get(**key), is.get(**key)))
        .map(|key| BackupDifference::Value {
            key: (*key).to_owned(),
            from: before.value(key, was.get(*key)),
            to: now.value(key, is.get(*key)),
        })
        .collect()
}

/// Permission bits as Discord writes them, a decimal string.
fn bits(value: &Value) -> u64 {
    value
        .as_str()
        .and_then(|bits| bits.parse().ok())
        .or_else(|| value.as_u64())
        .unwrap_or_default()
}

fn each(bits: u64) -> impl Iterator<Item = u32> {
    (0..u64::BITS).filter(move |bit| bits & (1 << bit) != 0)
}

/// A channel's overwrites: for each role or member, whether it's a member,
/// and what's allowed and denied.
fn rights(channel: &Fields) -> BTreeMap<&str, (bool, u64, u64)> {
    channel
        .get("permission_overwrites")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|right| {
            Some((
                right["id"].as_str()?,
                (
                    // Discord has sent the type as a word too.
                    right["type"] == 1 || right["type"] == "member",
                    bits(&right["allow"]),
                    bits(&right["deny"]),
                ),
            ))
        })
        .collect()
}

fn right_differences(
    before: &ServerBackup,
    now: &ServerBackup,
    was: &Fields,
    is: &Fields,
) -> Vec<BackupDifference> {
    let (was, is) = (rights(was), rights(is));
    let mut ids: Vec<&str> = was.keys().chain(is.keys()).copied().collect();
    ids.sort_unstable();
    ids.dedup();
    let mut found = Vec::new();
    for id in ids {
        let (old, new) = (was.get(id), is.get(id));
        let (_, allowed, denied) = old.copied().unwrap_or_default();
        let (_, allows, denies) = new.copied().unwrap_or_default();
        let member = new.or(old).is_some_and(|(member, ..)| *member);
        let state = |allow: u64, deny: u64, bit: u32| {
            if allow & (1 << bit) != 0 {
                Some(true)
            } else if deny & (1 << bit) != 0 {
                Some(false)
            } else {
                None
            }
        };
        for bit in each((allowed ^ allows) | (denied ^ denies)) {
            let (from, to) = (state(allowed, denied, bit), state(allows, denies, bit));
            if from == to {
                continue;
            }
            let who = if member {
                BackupWho::Member(id.to_owned())
            } else {
                let name = now.role_name(id).or_else(|| before.role_name(id));
                BackupWho::Role(name.unwrap_or(id).to_owned())
            };
            found.push(BackupDifference::Right { who, bit, from, to });
        }
    }
    found
}

/// Which of the things in `before` and `now`, both the same ones in their
/// orders, have to move for the one order to become the other: as few as can
/// be, so that one dragged past ten is one moved.
fn moved<'a>(before: &[&'a str], now: &[&str]) -> HashSet<&'a str> {
    let place: HashMap<&str, usize> = now.iter().enumerate().map(|(at, id)| (*id, at)).collect();
    let places: Vec<usize> = before
        .iter()
        .map(|id| place.get(id).copied().unwrap_or_default())
        .collect();
    // The longest run still in order, by where each run's last came from.
    let mut longest = vec![1usize; places.len()];
    let mut from = vec![None; places.len()];
    for at in 0..places.len() {
        for earlier in 0..at {
            if places[earlier] < places[at] && longest[earlier] + 1 > longest[at] {
                longest[at] = longest[earlier] + 1;
                from[at] = Some(earlier);
            }
        }
    }
    let mut stays = HashSet::new();
    let mut at = (0..places.len()).max_by_key(|at| (longest[*at], std::cmp::Reverse(*at)));
    while let Some(here) = at {
        stays.insert(before[here]);
        at = from[here];
    }
    before
        .iter()
        .copied()
        .filter(|id| !stays.contains(id))
        .collect()
}

/// Voice and stage channels list under a category's others.
fn voice(kind: i64) -> bool {
    matches!(kind, 2 | 13)
}

const CATEGORY: i64 = 4;

/// The channels in order, by what they're listed among: their category and
/// whether they're voice channels, or the categories.
type Listed<'a> = BTreeMap<(&'a str, i64), Vec<&'a str>>;

fn listed<'a>(backup: &'a ServerBackup, among: &HashMap<&str, (&str, i64)>) -> Listed<'a> {
    let mut channels: Vec<&Fields> = backup.channels.iter().filter(|one| !hidden(one)).collect();
    channels.sort_by_key(|one| {
        (
            number(one, "position"),
            text(one, "id").len(),
            text(one, "id"),
        )
    });
    let mut groups = Listed::new();
    for channel in channels {
        let id = text(channel, "id");
        let group = group(channel);
        if among.get(id) == Some(&group) {
            groups.entry(group).or_default().push(id);
        }
    }
    groups
}

fn group(channel: &Fields) -> (&str, i64) {
    match number(channel, "type") {
        CATEGORY => ("", CATEGORY),
        kind => (text(channel, "parent_id"), i64::from(voice(kind))),
    }
}

/// The channels and categories that changed places among their neighbours.
fn moved_channels<'a>(before: &'a ServerBackup, now: &ServerBackup) -> HashSet<&'a str> {
    let old: HashMap<&str, (&str, i64)> = before
        .channels
        .iter()
        .filter(|one| !hidden(one))
        .map(|one| (text(one, "id"), group(one)))
        .collect();
    // Those in the same place of both: one that went to another category
    // says so by itself.
    let both: HashMap<&str, (&str, i64)> = now
        .channels
        .iter()
        .filter(|one| !hidden(one))
        .map(|one| (text(one, "id"), group(one)))
        .filter(|(id, group)| old.get(id) == Some(group))
        .collect();
    let (was, is) = (listed(before, &both), listed(now, &both));
    was.iter()
        .filter_map(|(group, ids)| Some(moved(ids, is.get(group)?)))
        .flatten()
        .collect()
}

fn moved_roles<'a>(before: &'a ServerBackup, now: &ServerBackup) -> HashSet<&'a str> {
    fn order<'b>(backup: &'b ServerBackup, other: &ServerBackup) -> Vec<&'b str> {
        let mut roles: Vec<&Fields> = backup
            .roles
            .iter()
            .filter(|role| other.role_name(text(role, "id")).is_some())
            .collect();
        roles.sort_by_key(|role| {
            let id = text(role, "id");
            (std::cmp::Reverse(number(role, "position")), id.len(), id)
        });
        roles.into_iter().map(|role| text(role, "id")).collect()
    }
    moved(&order(before, now), &order(now, before))
}

fn by_id(list: &[Fields]) -> HashMap<&str, &Fields> {
    list.iter().map(|one| (text(one, "id"), one)).collect()
}

/// What's different in `now` from `before`: the server's settings, then its
/// roles, categories and channels.
pub fn changes(before: &ServerBackup, now: &ServerBackup) -> Vec<BackupChange> {
    let mut found = Vec::new();
    let mut tell = |item, name: &str, changed| {
        if changed != BackupChanged::Changed(Vec::new()) {
            found.push(BackupChange {
                item,
                name: name.to_owned(),
                changed,
            });
        }
    };
    let settings = differences(before, now, &before.settings, &now.settings, &SETTINGS);
    tell(
        BackupItem::Server,
        &now.name,
        BackupChanged::Changed(settings),
    );

    let places = moved_roles(before, now);
    let was = by_id(&before.roles);
    let mut roles: Vec<&Fields> = now.roles.iter().collect();
    roles.sort_by_key(|role| std::cmp::Reverse(number(role, "position")));
    for role in roles {
        let (id, name) = (text(role, "id"), text(role, "name"));
        let Some(old) = was.get(id) else {
            tell(BackupItem::Role, name, BackupChanged::Added);
            continue;
        };
        let mut different = differences(before, now, old, role, &ROLE);
        if places.contains(id) {
            different.push(BackupDifference::Moved);
        }
        let of = |role: &Fields| role.get("permissions").map_or(0, bits);
        let (had, has) = (of(old), of(role));
        different.extend(each(had ^ has).map(|bit| BackupDifference::Permission {
            bit,
            given: has & (1 << bit) != 0,
        }));
        tell(BackupItem::Role, name, BackupChanged::Changed(different));
    }
    for role in &before.roles {
        if now.role_name(text(role, "id")).is_none() {
            tell(BackupItem::Role, text(role, "name"), BackupChanged::Removed);
        }
    }

    let item = |channel: &Fields| match number(channel, "type") {
        CATEGORY => BackupItem::Category,
        kind => BackupItem::Channel(kind.unsigned_abs()),
    };
    let places = moved_channels(before, now);
    let (was, is) = (by_id(&before.channels), by_id(&now.channels));
    for categories in [true, false] {
        let of = |channel: &&Fields| (number(channel, "type") == CATEGORY) == categories;
        let mut channels: Vec<&Fields> = now.channels.iter().filter(of).collect();
        channels.sort_by_key(|channel| number(channel, "position"));
        for channel in channels {
            let (id, name) = (text(channel, "id"), text(channel, "name"));
            match was.get(id) {
                // One this account can't see now, or couldn't, says nothing.
                _ if hidden(channel) => {}
                Some(old) if hidden(old) => {}
                None => tell(item(channel), name, BackupChanged::Added),
                Some(old) => {
                    let mut different = differences(before, now, old, channel, &CHANNEL);
                    if places.contains(id) {
                        different.push(BackupDifference::Moved);
                    }
                    different.extend(right_differences(before, now, old, channel));
                    tell(item(channel), name, BackupChanged::Changed(different));
                }
            }
        }
        for channel in before.channels.iter().filter(of) {
            if !hidden(channel) && !is.contains_key(text(channel, "id")) {
                tell(item(channel), text(channel, "name"), BackupChanged::Removed);
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn guild() -> Value {
        json!({
            "id": "10", "name": "Crew", "afk_channel_id": "12", "afk_timeout": 300,
            "verification_level": 1, "owner_id": "99",
            "roles": [
                {"id": "10", "name": "@everyone", "position": 0, "permissions": "1024"},
                {"id": "20", "name": "Mods", "position": 2, "permissions": "2", "color": 0x3498db,
                 "hoist": true, "tags": {}},
                {"id": "30", "name": "Bots", "position": 1, "permissions": "0", "color": 0},
            ],
        })
    }

    fn channel(id: &str, kind: u64, name: &str, position: i64, parent: Option<&str>) -> Value {
        json!({"id": id, "type": kind, "name": name, "position": position, "parent_id": parent,
               "permission_overwrites": [], "last_message_id": "5"})
    }

    fn channels() -> Vec<Value> {
        vec![
            channel("4", 4, "Talk", 0, None),
            channel("5", 4, "Play", 1, None),
            channel("11", 0, "general", 0, Some("4")),
            channel("13", 0, "memes", 1, Some("4")),
            channel("14", 0, "news", 2, Some("4")),
            channel("12", 2, "Lounge", 0, Some("4")),
        ]
    }

    fn backup(guild: &Value, channels: Vec<Value>) -> ServerBackup {
        ServerBackup::read(guild, &Value::Array(channels), 1_000).expect("a server")
    }

    fn since(guild: &Value, channels: Vec<Value>) -> Vec<BackupChange> {
        changes(
            &backup(&self::guild(), self::channels()),
            &backup(guild, channels),
        )
    }

    #[test]
    fn a_backup_comes_back_from_its_file_as_it_was() {
        let made = backup(&guild(), channels());
        assert_eq!(made.counts(), (2, 6));
        let file = made.write().unwrap();
        assert_eq!(ServerBackup::parse(&file).unwrap(), made);
        let words = String::from_utf8(file).unwrap();
        assert!(!words.contains("last_message_id"), "only what it's for");
        assert!(!words.contains("owner_id"));
    }

    #[test]
    fn another_file_or_a_newer_backup_is_refused() {
        let why = |file: &[u8]| ServerBackup::parse(file).unwrap_err().to_string();
        assert_eq!(why(b"hello"), "That file isn't a server backup.");
        let mut file = serde_json::to_value(backup(&guild(), channels())).unwrap();
        file["format"] = json!(FORMAT + 1);
        assert_eq!(
            why(file.to_string().as_bytes()),
            "That backup was made by a newer BACKCORD."
        );
        file["what"] = json!("something else");
        assert_eq!(
            why(file.to_string().as_bytes()),
            "That file isn't a server backup."
        );
        assert!(ServerBackup::read(&json!({"id": "10"}), &json!([]), 0).is_err());
    }

    #[test]
    fn a_server_left_as_it_was_has_no_changes() {
        assert_eq!(since(&guild(), channels()), []);
        // Discord leaving a field out says the same as none.
        let mut same = channels();
        same[2]["topic"] = Value::Null;
        same[3]["topic"] = json!("");
        assert_eq!(since(&guild(), same), []);
    }

    #[test]
    fn settings_say_their_channels_by_name() {
        let mut now = guild();
        now["afk_channel_id"] = Value::Null;
        now["verification_level"] = json!(3);
        let found = since(&now, channels());
        let [change] = found.as_slice() else {
            panic!("{found:?}");
        };
        assert_eq!(
            (change.item, change.name.as_str()),
            (BackupItem::Server, "Crew")
        );
        assert_eq!(
            change.changed,
            BackupChanged::Changed(vec![
                BackupDifference::Value {
                    key: "verification_level".into(),
                    from: BackupValue::Number(1),
                    to: BackupValue::Number(3),
                },
                BackupDifference::Value {
                    key: "afk_channel_id".into(),
                    from: BackupValue::Text("Lounge".into()),
                    to: BackupValue::None,
                },
            ])
        );
    }

    #[test]
    fn roles_say_what_they_give_now_and_which_moved() {
        let mut now = guild();
        now["roles"] = json!([
            {"id": "10", "name": "@everyone", "position": 0, "permissions": "1024"},
            {"id": "20", "name": "Mods", "position": 1, "permissions": "4", "color": 0x3498db,
             "hoist": true},
            {"id": "30", "name": "Bots", "position": 2, "permissions": "0", "color": 0},
            {"id": "40", "name": "New", "position": 3, "permissions": "0"},
        ]);
        let found = since(&now, channels());
        assert_eq!(found[0].name, "New");
        assert_eq!(found[0].changed, BackupChanged::Added);
        let moves = found
            .iter()
            .filter(|change| {
                matches!(&change.changed, BackupChanged::Changed(list)
                    if list.contains(&BackupDifference::Moved))
            })
            .count();
        assert_eq!(moves, 1, "one of the two moved, not both: {found:?}");
        let mods = found.iter().find(|change| change.name == "Mods").unwrap();
        let BackupChanged::Changed(list) = &mods.changed else {
            panic!("changed");
        };
        assert!(list.contains(&BackupDifference::Permission {
            bit: 1,
            given: false
        }));
        assert!(list.contains(&BackupDifference::Permission {
            bit: 2,
            given: true
        }));
    }

    #[test]
    fn channels_say_what_became_of_them_and_whose_rights_changed() {
        let mut now = channels();
        // #memes goes, #general moves to Play, #news is made slow and shuts
        // out Mods, and someone alone may speak in Lounge.
        now.remove(3);
        now[2]["parent_id"] = json!("5");
        now[3]["rate_limit_per_user"] = json!(30);
        now[3]["permission_overwrites"] =
            json!([{"id": "20", "type": 0, "allow": "0", "deny": "1024"}]);
        now[4]["permission_overwrites"] =
            json!([{"id": "7", "type": 1, "allow": "2097152", "deny": "0"}]);
        let found = since(&guild(), now);
        let of = |name: &str| {
            &found
                .iter()
                .find(|change| change.name == name)
                .unwrap_or_else(|| panic!("{name}"))
                .changed
        };
        assert_eq!(found.len(), 4, "{found:?}");
        assert_eq!(*of("memes"), BackupChanged::Removed);
        assert_eq!(
            *of("general"),
            BackupChanged::Changed(vec![BackupDifference::Value {
                key: "parent_id".into(),
                from: BackupValue::Text("Talk".into()),
                to: BackupValue::Text("Play".into()),
            }])
        );
        assert_eq!(
            *of("news"),
            BackupChanged::Changed(vec![
                BackupDifference::Value {
                    key: "rate_limit_per_user".into(),
                    from: BackupValue::None,
                    to: BackupValue::Number(30),
                },
                BackupDifference::Right {
                    who: BackupWho::Role("Mods".into()),
                    bit: 10,
                    from: None,
                    to: Some(false),
                },
            ])
        );
        assert_eq!(
            *of("Lounge"),
            BackupChanged::Changed(vec![BackupDifference::Right {
                who: BackupWho::Member("7".into()),
                bit: 21,
                from: None,
                to: Some(true),
            }])
        );
    }

    #[test]
    fn one_channel_dragged_past_others_is_the_only_one_moved() {
        let mut now = channels();
        for (at, position) in [(2, 2), (3, 0), (4, 1)] {
            now[at]["position"] = json!(position);
        }
        let found = since(&guild(), now);
        let [change] = found.as_slice() else {
            panic!("{found:?}");
        };
        assert_eq!(change.name, "general");
        assert_eq!(
            change.changed,
            BackupChanged::Changed(vec![BackupDifference::Moved])
        );
    }

    #[test]
    fn a_channel_this_account_cant_see_is_never_called_gone_or_new() {
        let mut now = channels();
        now[3]["name"] = json!(OBFUSCATED_NAME);
        assert_eq!(since(&guild(), now.clone()), []);
        let before = backup(&guild(), now);
        assert_eq!(before.counts().1, 5);
        assert_eq!(changes(&before, &backup(&guild(), channels())), []);
    }
}
