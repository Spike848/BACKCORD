//! The account's status as Discord's user settings keep it: online, idle, do not
//! disturb or invisible, and a custom status; and its server list's order and
//! folders.
//! The settings are a protobuf message, `PreloadedUserSettings`, in base64;
//! BACKCORD reads its `status` and `guild_folders` fields and writes only `status`,
//! by hand, always whole: Discord resets what a write of it leaves out. `status`
//! also says whether the account shares the game it plays.
//!
//! Each session tells the gateway its presence, so BACKCORD sends the status the
//! settings hold once connected, and again when they change.

use base64::Engine;
use serde_json::{Value, json};

/// `PreloadedUserSettings.status`.
const STATUS: u64 = 11;
/// Voice and video settings, and in them the AFK timeout.
const VOICE_AND_VIDEO: u64 = 5;
const VOICE_AFK_TIMEOUT: u64 = 6;
/// `VoiceAndVideoSettings.disable_stream_previews`, a `BoolValue`: this
/// account's streams send no preview (Discord's Show Stream Previews, off).
const DISABLE_STREAM_PREVIEWS: u64 = 10;
/// `PreloadedUserSettings.clips`, and in it `allow_voice_recording`, a
/// `BoolValue`: Discord's "Allow my voice to be recorded in Clips", on
/// unless the settings say otherwise.
const CLIPS: u64 = 19;
const CLIPS_ALLOW_VOICE: u64 = 1;
/// `StatusSettings.status`, a `StringValue`, and `StatusSettings.custom_status`.
const STATUS_STATUS: u64 = 1;
const STATUS_CUSTOM: u64 = 2;
/// `StatusSettings.show_current_game`, a `BoolValue`: whether the account
/// shares the game it plays and the Rich Presence games send.
const STATUS_SHOW_GAME: u64 = 3;
/// `PreloadedUserSettings.text_and_images`, and in it `view_nsfw_commands`,
/// a `BoolValue`: age-restricted commands are offered in DMs.
const TEXT_AND_IMAGES: u64 = 6;
const VIEW_NSFW_COMMANDS: u64 = 23;
/// `PreloadedUserSettings.notifications`, and in it
/// `reaction_notifications`, a `ReactionNotificationType`: whether
/// reactions to this account's messages notify it, as
/// [`REACTIONS_ALL`], [`REACTIONS_ONLY_DMS`] or [`REACTIONS_NEVER`].
const NOTIFICATIONS: u64 = 7;
const REACTION_NOTIFICATIONS: u64 = 7;
/// `ReactionNotificationType`'s values: all messages (the default), only
/// those in DMs, never.
pub const REACTIONS_ALL: u8 = 0;
pub const REACTIONS_ONLY_DMS: u8 = 1;
pub const REACTIONS_NEVER: u8 = 2;
/// `TextAndImagesSettings.convert_emoticons`, a `BoolValue`: emoticons
/// such as `:)` go as emoji. Unset, Discord's client takes it as on.
const CONVERT_EMOTICONS: u64 = 21;
/// `StatusSettings.status_expires_at_ms`, a `fixed64`, and
/// `status_created_at_ms`, a `UInt64Value`: when a status set for a while
/// ends, and when it was set.
const STATUS_EXPIRES: u64 = 4;
const STATUS_CREATED: u64 = 5;
/// `CustomStatus`'s fields.
const CUSTOM_TEXT: u64 = 1;
const CUSTOM_EMOJI_ID: u64 = 2;
const CUSTOM_EMOJI_NAME: u64 = 3;
const CUSTOM_EXPIRES: u64 = 4;
/// `CustomStatus.created_at_ms`, a `fixed64`: when it was set.
const CUSTOM_CREATED: u64 = 5;
/// `PreloadedUserSettings.guild_folders`, a `GuildFolders`: its `folders`, in
/// the order the server list shows them, and `guild_positions`, the order
/// older clients kept.
const GUILD_FOLDERS: u64 = 14;
const FOLDERS: u64 = 1;
const GUILD_POSITIONS: u64 = 2;
/// `GuildFolder.guild_ids`: one server outside a folder, or a folder's.
const FOLDER_GUILDS: u64 = 1;
/// `GuildFolder`'s `id`, an `Int64Value` that only a folder has; its `name`,
/// a `StringValue`; and its `color`, a `UInt64Value` holding RGB.
const FOLDER_ID: u64 = 2;
const FOLDER_NAME: u64 = 3;
const FOLDER_COLOR: u64 = 4;

pub(crate) const VARINT: u64 = 0;
const FIXED64: u64 = 1;
const BYTES: u64 = 2;
const FIXED32: u64 = 5;

/// A custom status: its text, its emoji, and when it ends.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CustomStatus {
    pub text: String,
    /// A Unicode emoji, or a custom emoji's name.
    pub emoji_name: Option<String>,
    /// A custom emoji's id.
    pub emoji_id: Option<String>,
    /// The custom emoji moves. The settings don't say: who holds the
    /// servers' emoji looks it up.
    #[serde(default)]
    pub emoji_animated: bool,
    /// Unix milliseconds when it clears itself; none when it stays.
    pub expires_at_ms: Option<u64>,
}

impl CustomStatus {
    pub fn is_empty(&self) -> bool {
        self.text.is_empty() && self.emoji_name.is_none() && self.emoji_id.is_none()
    }

    /// Whether it has ended by `now_ms`.
    pub fn expired(&self, now_ms: u64) -> bool {
        self.expires_at_ms.is_some_and(|expires| expires <= now_ms)
    }
}

/// What the settings say of the status. `None` where they don't say: a
/// partial update leaves the rest as it was.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StatusSettings {
    /// `online`, `idle`, `dnd` or `invisible`.
    pub status: Option<String>,
    /// The custom status, `Some(None)` when it's cleared.
    pub custom: Option<Option<CustomStatus>>,
    /// How long, in seconds, nobody uses a client before it tells Discord
    /// it's away from the keyboard.
    pub afk_timeout: Option<u64>,
    /// Whether the account shares the game it plays.
    pub show_game: Option<bool>,
    /// Whether apps' age-restricted commands are offered in DMs.
    pub nsfw_commands_in_dms: Option<bool>,
    /// Which reactions to this account's messages notify it.
    pub reaction_notifications: Option<u8>,
    /// Whether emoticons in messages go as emoji.
    pub convert_emoticons: Option<bool>,
}

/// The status in base64 settings, as READY's `user_settings_proto` or a
/// USER_SETTINGS_PROTO_UPDATE carries them.
pub fn read(encoded: &str) -> StatusSettings {
    let Ok(data) = base64::engine::general_purpose::STANDARD.decode(encoded) else {
        return StatusSettings::default();
    };
    // A UInt32Value: the number in its field 1.
    let afk_timeout = message(&data, VOICE_AND_VIDEO)
        .and_then(|voice| message(voice, VOICE_AFK_TIMEOUT))
        .map(wrapped_varint);
    let nsfw_commands_in_dms = message(&data, TEXT_AND_IMAGES)
        .and_then(|text| message(text, VIEW_NSFW_COMMANDS))
        .map(bool_value);
    // `notifications` comes whole: without the field, it's the default.
    let reaction_notifications = message(&data, NOTIFICATIONS).map(|notifications| {
        fields(notifications)
            .filter_map(|(number, value)| match value {
                Field::Varint(kind) if number == REACTION_NOTIFICATIONS => u8::try_from(kind)
                    .ok()
                    .filter(|&kind| kind <= REACTIONS_NEVER),
                _ => None,
            })
            .last()
            .unwrap_or(REACTIONS_ALL)
    });
    let convert_emoticons = message(&data, TEXT_AND_IMAGES)
        .and_then(|text| message(text, CONVERT_EMOTICONS))
        .map(bool_value);
    let mut settings = StatusSettings {
        afk_timeout,
        nsfw_commands_in_dms,
        reaction_notifications,
        convert_emoticons,
        ..StatusSettings::default()
    };
    let Some(status) = message(&data, STATUS) else {
        return settings;
    };
    // `status` comes whole: one without a custom status has none, as
    // when another device clears it or it runs out there.
    settings.custom = Some(None);
    for (number, value) in fields(status) {
        match (number, value) {
            (STATUS_STATUS, Field::Bytes(wrapper)) => {
                settings.status = fields(wrapper).find_map(|(number, value)| match value {
                    Field::Bytes(text) if number == 1 => {
                        Some(String::from_utf8_lossy(text).into_owned())
                    }
                    _ => None,
                });
            }
            (STATUS_CUSTOM, Field::Bytes(custom)) => {
                let mut status = CustomStatus::default();
                for (number, value) in fields(custom) {
                    match (number, value) {
                        (CUSTOM_TEXT, Field::Bytes(text)) => {
                            status.text = String::from_utf8_lossy(text).into_owned();
                        }
                        (CUSTOM_EMOJI_ID, Field::Fixed64(id)) if id != 0 => {
                            status.emoji_id = Some(id.to_string());
                        }
                        (CUSTOM_EMOJI_NAME, Field::Bytes(name)) if !name.is_empty() => {
                            status.emoji_name = Some(String::from_utf8_lossy(name).into_owned());
                        }
                        (CUSTOM_EXPIRES, Field::Fixed64(at)) if at != 0 => {
                            status.expires_at_ms = Some(at);
                        }
                        _ => {}
                    }
                }
                settings.custom = Some((!status.is_empty()).then_some(status));
            }
            (STATUS_SHOW_GAME, Field::Bytes(wrapper)) => {
                settings.show_game = Some(bool_value(wrapper));
            }
            _ => {}
        }
    }
    settings
}

/// A `BoolValue`'s value, which leaves out a false one.
fn bool_value(wrapper: &[u8]) -> bool {
    fields(wrapper)
        .any(|(number, value)| number == 1 && matches!(value, Field::Varint(on) if on != 0))
}

/// The last field `number` of `data` that holds a message.
pub(crate) fn message(data: &[u8], number: u64) -> Option<&[u8]> {
    fields(data)
        .filter_map(|(field, value)| match value {
            Field::Bytes(bytes) if field == number => Some(bytes),
            _ => None,
        })
        .last()
}

/// A folder in the account's server list.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Folder {
    /// Discord's id for it.
    pub id: String,
    /// Its name; none when it has none, and the rail names it by its servers.
    pub name: Option<String>,
    /// Its colour as RGB; none for Discord's default.
    pub color: Option<u32>,
    /// Its servers' ids, in order.
    pub servers: Vec<String>,
}

/// The account's server list, as its settings keep it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerList {
    /// Every server it places, in order, each folder's in its place.
    pub order: Vec<String>,
    pub folders: Vec<Folder>,
}

/// The account's server list. `None` when the settings don't say: a partial
/// update leaves it as it was.
pub fn server_list(encoded: &str) -> Option<ServerList> {
    let data = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .ok()?;
    let folders = fields(&data).find_map(|(number, value)| match value {
        Field::Bytes(bytes) if number == GUILD_FOLDERS => Some(bytes),
        _ => None,
    })?;
    let mut list = ServerList::default();
    let mut positions = Vec::new();
    for (number, value) in fields(folders) {
        match (number, value) {
            (FOLDERS, Field::Bytes(entry)) => {
                let mut folder = Folder::default();
                let mut id = None;
                for (number, value) in fields(entry) {
                    match (number, value) {
                        (FOLDER_GUILDS, value) => folder
                            .servers
                            .extend(fixed64s(value).into_iter().map(|id| id.to_string())),
                        (FOLDER_ID, Field::Bytes(wrapper)) => id = Some(wrapped_varint(wrapper)),
                        (FOLDER_NAME, Field::Bytes(wrapper)) => {
                            folder.name = fields(wrapper)
                                .find_map(|(number, value)| match value {
                                    Field::Bytes(text) if number == 1 => {
                                        Some(String::from_utf8_lossy(text).into_owned())
                                    }
                                    _ => None,
                                })
                                .filter(|name| !name.trim().is_empty());
                        }
                        (FOLDER_COLOR, Field::Bytes(wrapper)) => {
                            folder.color = u32::try_from(wrapped_varint(wrapper)).ok();
                        }
                        _ => {}
                    }
                }
                list.order.extend(folder.servers.iter().cloned());
                // An entry without an id is one server outside any folder.
                if let Some(id) = id
                    && !folder.servers.is_empty()
                {
                    folder.id = id.to_string();
                    list.folders.push(folder);
                }
            }
            (GUILD_POSITIONS, value) => positions.extend(fixed64s(value)),
            _ => {}
        }
    }
    if list.order.is_empty() {
        list.order = positions.into_iter().map(|id| id.to_string()).collect();
    }
    Some(list)
}

/// The server list as its settings hold it, from the servers in their
/// order and the folders they sit in: each folder whole, each server outside
/// one an entry of its own with no id.
pub fn server_entries<'a>(
    order: impl IntoIterator<Item = &'a str>,
    folders: &[Folder],
) -> Vec<Folder> {
    let mut entries: Vec<Folder> = Vec::new();
    for id in order {
        let folder = folders
            .iter()
            .find(|folder| folder.servers.iter().any(|server| server == id));
        match folder {
            Some(folder) => {
                if !entries.iter().any(|entry| entry.id == folder.id) {
                    entries.push(folder.clone());
                }
            }
            None => entries.push(Folder {
                servers: vec![id.to_owned()],
                ..Folder::default()
            }),
        }
    }
    entries
}

/// The server list with `moved`, a server or a folder by its id, put before
/// `before` (or last, without one). A server goes into the folder `before`
/// sits in, there; a folder goes before that folder. `None` when nothing
/// changes.
pub fn move_in_list(entries: &[Folder], moved: &str, before: Option<&str>) -> Option<Vec<Folder>> {
    if before == Some(moved) {
        return None;
    }
    let (mut list, entry) = take_out(entries, moved)?;
    let folder = !entry.id.is_empty();
    let Some(before) = before else {
        list.push(entry);
        return (list != entries).then_some(list);
    };
    let Some(to) = list.iter().position(|entry| holds(entry, before)) else {
        // Before the folder it was alone in, which went with it: it stands
        // where the folder did.
        let at = entries
            .iter()
            .position(|entry| !entry.id.is_empty() && entry.id == before)?;
        list.insert(at, entry);
        return Some(list);
    };
    let inside = !list[to].id.is_empty() && list[to].id != before;
    if inside && !folder {
        let servers = &mut list[to].servers;
        let at = servers.iter().position(|server| server == before)?;
        servers.insert(at, moved.to_owned());
    } else {
        list.insert(to, entry);
    }
    (list != entries).then_some(list)
}

/// The server list with the server `moved` dropped onto `target`: into the
/// folder `target` is or sits in, last, or with a server outside any into a
/// new folder where that server was, as Discord makes one. `None` for a
/// folder dropped, or when nothing changes.
pub fn join_in_list(
    entries: &[Folder],
    moved: &str,
    target: &str,
    new_id: u64,
) -> Option<Vec<Folder>> {
    if moved == target {
        return None;
    }
    let (mut list, entry) = take_out(entries, moved)?;
    if !entry.id.is_empty() {
        return None;
    }
    let to = list.iter().position(|entry| holds(entry, target))?;
    if list[to].id.is_empty() {
        list[to] = Folder {
            id: new_id.to_string(),
            name: None,
            color: None,
            servers: vec![target.to_owned(), moved.to_owned()],
        };
    } else {
        list[to].servers.push(moved.to_owned());
    }
    (list != entries).then_some(list)
}

/// The server list with the folder `folder` named `name` and coloured
/// `color` (none for Discord's default), as Discord's Folder Settings
/// writes them. `None` when there's no such folder, or nothing changes.
pub fn set_folder_in_list(
    entries: &[Folder],
    folder: &str,
    name: Option<&str>,
    color: Option<u32>,
) -> Option<Vec<Folder>> {
    let at = entries
        .iter()
        .position(|entry| !entry.id.is_empty() && entry.id == folder)?;
    let name = name
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned);
    let entry = &entries[at];
    if entry.name == name && entry.color == color {
        return None;
    }
    let mut list = entries.to_vec();
    list[at].name = name;
    list[at].color = color.map(|color| color & 0xff_ffff);
    Some(list)
}

/// A change to the server list, made to the list as it is once its turn
/// comes: two made at once both stay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListChange {
    /// See [`move_in_list`].
    Move {
        moved: String,
        before: Option<String>,
    },
    /// See [`join_in_list`].
    Join {
        moved: String,
        target: String,
        new_id: u64,
    },
    /// See [`set_folder_in_list`].
    Folder {
        folder: String,
        name: Option<String>,
        color: Option<u32>,
    },
}

impl ListChange {
    /// The server list with this change; `None` when nothing changes.
    pub fn apply(&self, entries: &[Folder]) -> Option<Vec<Folder>> {
        match self {
            Self::Move { moved, before } => move_in_list(entries, moved, before.as_deref()),
            Self::Join {
                moved,
                target,
                new_id,
            } => join_in_list(entries, moved, target, *new_id),
            Self::Folder {
                folder,
                name,
                color,
            } => set_folder_in_list(entries, folder, name.as_deref(), *color),
        }
    }
}

/// Whether an entry is the folder or server `id`, or holds that server.
fn holds(entry: &Folder, id: &str) -> bool {
    (!entry.id.is_empty() && entry.id == id) || entry.servers.iter().any(|server| server == id)
}

/// The list without `moved`, and `moved` as an entry of its own: a folder
/// whole, a server alone, its folder gone if it was the last in it.
fn take_out(entries: &[Folder], moved: &str) -> Option<(Vec<Folder>, Folder)> {
    let mut list = entries.to_vec();
    let from = list.iter().position(|entry| holds(entry, moved))?;
    if list[from].id == moved || list[from].id.is_empty() {
        let entry = list.remove(from);
        return Some((list, entry));
    }
    list[from].servers.retain(|server| server != moved);
    if list[from].servers.is_empty() {
        list.remove(from);
    }
    Some((
        list,
        Folder {
            servers: vec![moved.to_owned()],
            ..Folder::default()
        },
    ))
}

/// The value of a wrapper such as `Int64Value`, whose field 1 is a varint;
/// 0, protobuf's default, when it's left out.
fn wrapped_varint(wrapper: &[u8]) -> u64 {
    fields(wrapper)
        .find_map(|(number, value)| match value {
            Field::Varint(value) if number == 1 => Some(value),
            _ => None,
        })
        .unwrap_or_default()
}

/// Base64 settings holding only a server order: each folder's servers, a
/// server outside a folder as a folder of one.
#[cfg(test)]
pub(crate) fn write_server_order(folders: &[&[u64]]) -> String {
    let entries: Vec<_> = folders
        .iter()
        .map(|servers| Folder {
            servers: servers.iter().map(u64::to_string).collect(),
            ..Folder::default()
        })
        .collect();
    write_server_list(&entries)
}

/// Base64 settings holding only a server list, as a PATCH of them puts it
/// in place of the old. An entry with an empty `id` is a server outside
/// any folder.
pub fn write_server_list(entries: &[Folder]) -> String {
    let mut message = Vec::new();
    for entry in entries {
        let packed: Vec<u8> = entry
            .servers
            .iter()
            .flat_map(|id| id.parse::<u64>().unwrap().to_le_bytes())
            .collect();
        let mut folder = Vec::new();
        put_bytes(&mut folder, FOLDER_GUILDS, &packed);
        if let Ok(id) = entry.id.parse::<u64>() {
            let mut wrapper = Vec::new();
            put_varint(&mut wrapper, 1 << 3 | VARINT);
            put_varint(&mut wrapper, id);
            put_bytes(&mut folder, FOLDER_ID, &wrapper);
        }
        if let Some(name) = &entry.name {
            let mut wrapper = Vec::new();
            put_bytes(&mut wrapper, 1, name.as_bytes());
            put_bytes(&mut folder, FOLDER_NAME, &wrapper);
        }
        if let Some(color) = entry.color {
            let mut wrapper = Vec::new();
            put_varint(&mut wrapper, 1 << 3 | VARINT);
            put_varint(&mut wrapper, u64::from(color));
            put_bytes(&mut folder, FOLDER_COLOR, &wrapper);
        }
        put_bytes(&mut message, FOLDERS, &folder);
    }
    let mut settings = Vec::new();
    put_bytes(&mut settings, GUILD_FOLDERS, &message);
    base64::engine::general_purpose::STANDARD.encode(settings)
}

/// The values of a repeated `fixed64` field: packed, or one by one.
fn fixed64s(value: Field<'_>) -> Vec<u64> {
    match value {
        Field::Fixed64(value) => vec![value],
        Field::Bytes(packed) => packed
            .chunks_exact(8)
            .map(|bytes| u64::from_le_bytes(bytes.try_into().expect("eight bytes")))
            .collect(),
        _ => Vec::new(),
    }
}

/// The settings' `status` as they hold it, its bytes, when they have one:
/// what a write of it starts from.
pub fn status_field(encoded: &str) -> Option<Vec<u8>> {
    let data = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .ok()?;
    message(&data, STATUS).map(<[u8]>::to_vec)
}

/// Base64 settings holding `status` alone, as a PATCH sends them: Discord
/// puts each top-level field it carries in place of the old one, and resets
/// what that field leaves out, so `status` always goes whole.
pub fn encode_status(status: &[u8]) -> String {
    let mut settings = Vec::new();
    put_bytes(&mut settings, STATUS, status);
    base64::engine::general_purpose::STANDARD.encode(settings)
}

/// `current`, the settings' `status`, with its field `number` set to
/// `value`, or left out with `None`, and the fields in `stale` taken out;
/// the rest as it was, unknown fields too, as Discord's client keeps them.
fn with_status_field(current: &[u8], number: u64, value: Option<&[u8]>, stale: &[u64]) -> Vec<u8> {
    let mut status = Vec::new();
    for (field, kept) in fields(current) {
        if field != number && !stale.contains(&field) {
            put_field(&mut status, field, &kept);
        }
    }
    if let Some(value) = value {
        put_bytes(&mut status, number, value);
    }
    status
}

/// `current`, the settings' `status`, with the custom status set, or left
/// out to clear it with `None`, as Discord's client clears it. A new one
/// says when it was set, `now_ms`, as the client's does.
pub fn write_custom(current: &[u8], custom: Option<&CustomStatus>, now_ms: u64) -> Vec<u8> {
    let message = custom.map(|custom| {
        let mut message = Vec::new();
        put_bytes(&mut message, CUSTOM_TEXT, custom.text.as_bytes());
        if let Some(id) = custom
            .emoji_id
            .as_deref()
            .and_then(|id| id.parse::<u64>().ok())
        {
            put_fixed64(&mut message, CUSTOM_EMOJI_ID, id);
        }
        if let Some(name) = &custom.emoji_name {
            put_bytes(&mut message, CUSTOM_EMOJI_NAME, name.as_bytes());
        }
        if let Some(at) = custom.expires_at_ms {
            put_fixed64(&mut message, CUSTOM_EXPIRES, at);
        }
        put_fixed64(&mut message, CUSTOM_CREATED, now_ms);
        message
    });
    with_status_field(current, STATUS_CUSTOM, message.as_deref(), &[])
}

/// `current`, the settings' `status`, with the status set: `online`,
/// `idle`, `dnd` or `invisible`. As in Discord's client it stays until
/// changed, the old one's end going with it, and says when it was set,
/// `now_ms`, or keeps when the same status was.
pub fn write_status(current: &[u8], status: &str, now_ms: u64) -> Vec<u8> {
    write_status_until(current, status, None, now_ms)
}

/// As [`write_status`], the status ending by itself at `until`, in Unix
/// milliseconds, as Discord's "For 1 Hour" and the like set it; none to
/// keep it until changed.
pub fn write_status_until(
    current: &[u8],
    status: &str,
    until: Option<u64>,
    now_ms: u64,
) -> Vec<u8> {
    let mut wrapper = Vec::new();
    put_bytes(&mut wrapper, 1, status.as_bytes());
    let created = fields(current).find_map(|(number, value)| match value {
        Field::Bytes(created) if number == STATUS_CREATED => Some(created.to_vec()),
        _ => None,
    });
    let same = status_of(current).as_deref() == Some(status);
    let created = match created.filter(|_| same) {
        Some(created) => created,
        None => {
            let mut created = Vec::new();
            put_varint(&mut created, 1 << 3 | VARINT);
            put_varint(&mut created, now_ms);
            created
        }
    };
    let status = with_status_field(
        current,
        STATUS_STATUS,
        Some(&wrapper),
        &[STATUS_EXPIRES, STATUS_CREATED],
    );
    let mut status = with_status_field(&status, STATUS_CREATED, Some(&created), &[]);
    if let Some(until) = until {
        put_fixed64(&mut status, STATUS_EXPIRES, until);
    }
    status
}

/// When the status base64 settings hold ends by itself, in Unix
/// milliseconds: `Some(None)` when it stays until changed, none when the
/// settings don't carry the status.
pub fn status_until(encoded: &str) -> Option<Option<u64>> {
    let data = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .ok()?;
    let status = message(&data, STATUS)?;
    Some(fields(status).find_map(|(number, value)| match value {
        Field::Fixed64(at) if number == STATUS_EXPIRES && at != 0 => Some(at),
        _ => None,
    }))
}

/// The status `status`, the settings' field, holds, if any.
fn status_of(status: &[u8]) -> Option<String> {
    fields(status).find_map(|(number, value)| match value {
        Field::Bytes(wrapper) if number == STATUS_STATUS => {
            fields(wrapper).find_map(|(number, value)| match value {
                Field::Bytes(text) if number == 1 => {
                    Some(String::from_utf8_lossy(text).into_owned())
                }
                _ => None,
            })
        }
        _ => None,
    })
}

/// `current`, the settings' `status`, sharing the game the account plays,
/// or not.
pub fn write_show_game(current: &[u8], shown: bool) -> Vec<u8> {
    let mut wrapper = Vec::new();
    if shown {
        put_varint(&mut wrapper, 1 << 3 | VARINT);
        put_varint(&mut wrapper, 1);
    }
    with_status_field(current, STATUS_SHOW_GAME, Some(&wrapper), &[])
}

/// Base64 settings holding the whole of `notifications` from `current`,
/// the account's settings in base64, with `reaction_notifications` set to
/// `kind`, as Discord's Notifications settings write it: the default left
/// out. A PATCH puts each top-level field it carries in place of the old
/// one, so the rest of it comes along.
pub fn write_reaction_notifications(current: &str, kind: u8) -> String {
    let data = base64::engine::general_purpose::STANDARD
        .decode(current)
        .unwrap_or_default();
    let mut notifications = Vec::new();
    if let Some(old) = message(&data, NOTIFICATIONS) {
        // Each field as it was, but the one set here.
        let mut rest = old;
        while !rest.is_empty() {
            let Some((number, length)) = field_length(rest) else {
                break;
            };
            if number != REACTION_NOTIFICATIONS {
                notifications.extend_from_slice(&rest[..length]);
            }
            rest = &rest[length..];
        }
    }
    if kind != REACTIONS_ALL {
        put_varint(&mut notifications, REACTION_NOTIFICATIONS << 3 | VARINT);
        put_varint(&mut notifications, u64::from(kind));
    }
    let mut settings = Vec::new();
    put_bytes(&mut settings, NOTIFICATIONS, &notifications);
    base64::engine::general_purpose::STANDARD.encode(settings)
}

/// Whether the settings allow this account's voice in Clips; none where
/// they don't say. `clips` comes whole, so one without the field allows
/// it, Discord's default.
pub fn clips_voice_allowed(encoded: &str) -> Option<bool> {
    let data = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .ok()?;
    let clips = message(&data, CLIPS)?;
    Some(message(clips, CLIPS_ALLOW_VOICE).is_none_or(bool_value))
}

/// Base64 settings holding the whole of `clips` from `current`, the
/// account's settings in base64, with `allow_voice_recording` set to
/// `allowed`. A false `BoolValue` is an empty one, as Discord's client
/// writes it.
pub fn write_clips_voice_allowed(current: &str, allowed: bool) -> String {
    let data = base64::engine::general_purpose::STANDARD
        .decode(current)
        .unwrap_or_default();
    let mut clips = Vec::new();
    let mut rest = message(&data, CLIPS).unwrap_or_default();
    while !rest.is_empty() {
        let Some((number, length)) = field_length(rest) else {
            break;
        };
        if number != CLIPS_ALLOW_VOICE {
            clips.extend_from_slice(&rest[..length]);
        }
        rest = &rest[length..];
    }
    let mut wrapper = Vec::new();
    if allowed {
        put_varint(&mut wrapper, 1 << 3 | VARINT);
        put_varint(&mut wrapper, 1);
    }
    put_bytes(&mut clips, CLIPS_ALLOW_VOICE, &wrapper);
    let mut settings = Vec::new();
    put_bytes(&mut settings, CLIPS, &clips);
    base64::engine::general_purpose::STANDARD.encode(settings)
}

/// Whether the settings hide this account's stream previews; none where
/// they don't say. `voice_and_video` comes whole, so without the field
/// previews show, Discord's default.
pub fn stream_previews_hidden(encoded: &str) -> Option<bool> {
    let data = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .ok()?;
    let voice = message(&data, VOICE_AND_VIDEO)?;
    Some(message(voice, DISABLE_STREAM_PREVIEWS).is_some_and(bool_value))
}

/// Base64 settings holding the whole of `voice_and_video` from `current`,
/// the account's settings in base64, with `disable_stream_previews` set to
/// `hidden`, a false one left out as Discord's client leaves it.
pub fn write_stream_previews_hidden(current: &str, hidden: bool) -> String {
    let data = base64::engine::general_purpose::STANDARD
        .decode(current)
        .unwrap_or_default();
    let mut voice = Vec::new();
    let mut rest = message(&data, VOICE_AND_VIDEO).unwrap_or_default();
    while !rest.is_empty() {
        let Some((number, length)) = field_length(rest) else {
            break;
        };
        if number != DISABLE_STREAM_PREVIEWS {
            voice.extend_from_slice(&rest[..length]);
        }
        rest = &rest[length..];
    }
    if hidden {
        let mut wrapper = Vec::new();
        put_varint(&mut wrapper, 1 << 3 | VARINT);
        put_varint(&mut wrapper, 1);
        put_bytes(&mut voice, DISABLE_STREAM_PREVIEWS, &wrapper);
    }
    let mut settings = Vec::new();
    put_bytes(&mut settings, VOICE_AND_VIDEO, &voice);
    base64::engine::general_purpose::STANDARD.encode(settings)
}

/// The number of the field `data` starts with, and how many bytes it takes,
/// tag and all.
fn field_length(data: &[u8]) -> Option<(u64, usize)> {
    let mut rest = data;
    let key = varint(&mut rest)?;
    let skip = match key & 7 {
        VARINT => {
            varint(&mut rest)?;
            0
        }
        FIXED64 => 8,
        BYTES => usize::try_from(varint(&mut rest)?).ok()?,
        FIXED32 => 4,
        _ => return None,
    };
    let length = data.len() - rest.len() + skip;
    (length <= data.len()).then_some((key >> 3, length))
}

/// The presence a session sends the gateway, in IDENTIFY or opcode 3: the
/// status, and the custom status as an activity unless it has ended.
/// `away` marks the session AFK, so Discord sends this account's
/// notifications to its phone, and may show an online status as idle.
pub fn presence(status: &str, custom: Option<&CustomStatus>, now_ms: u64, away: Away) -> Value {
    let activities: Vec<Value> = custom
        .filter(|custom| !custom.is_empty() && !custom.expired(now_ms))
        .map(|custom| {
            let mut activity = json!({"type": 4, "name": "Custom Status"});
            if !custom.text.is_empty() {
                activity["state"] = json!(custom.text);
            }
            if custom.emoji_name.is_some() || custom.emoji_id.is_some() {
                activity["emoji"] = json!({
                    "name": custom.emoji_name,
                    "id": custom.emoji_id,
                    "animated": custom.emoji_animated,
                });
            }
            activity
        })
        .into_iter()
        .collect();
    let status = match away.idle_since {
        Some(_) if status == "online" => "idle",
        _ => status,
    };
    json!({
        "status": status,
        "since": away.idle_since.unwrap_or(0),
        "activities": activities,
        "afk": away.afk,
    })
}

/// Nobody has used BACKCORD for a while: as the web client decides it, from
/// [`Away::after`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Away {
    /// Away from the keyboard: Discord sends notifications to the phone.
    pub afk: bool,
    /// Shown idle since then, in Unix milliseconds.
    pub idle_since: Option<u64>,
}

/// The web client shows its account idle after 10 minutes without input;
/// Custom Idle chooses another time ([`set_idle_after_minutes`]).
const IDLE_AFTER_MS: u64 = 10 * 60 * 1000;
static IDLE_AFTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(IDLE_AFTER_MS);

/// Custom Idle: shown idle after `minutes` without input (10 by default).
pub fn set_idle_after_minutes(minutes: u64) {
    IDLE_AFTER.store(
        minutes.clamp(1, 1440) * 60 * 1000,
        std::sync::atomic::Ordering::Relaxed,
    );
}

fn idle_after_ms() -> u64 {
    IDLE_AFTER.load(std::sync::atomic::Ordering::Relaxed)
}
/// The AFK timeout the settings hold when they say none, in seconds.
pub const AFK_TIMEOUT: u64 = 60;

impl Away {
    /// How a session is away when nobody has used BACKCORD since
    /// `inactive_since`, in Unix milliseconds: AFK after the account's AFK
    /// timeout, at most 10 minutes, and idle after 10 minutes unless
    /// `show_idle` is off. Also returns when that next changes.
    pub fn after(
        inactive_since: Option<u64>,
        afk_timeout: u64,
        show_idle: bool,
        now_ms: u64,
    ) -> (Self, Option<u64>) {
        let Some(since) = inactive_since else {
            return (Self::default(), None);
        };
        let idle_after = idle_after_ms();
        let afk_at = since + afk_timeout.saturating_mul(1000).min(idle_after);
        let idle_at = since + idle_after;
        let away = Self {
            afk: now_ms >= afk_at,
            idle_since: (show_idle && now_ms >= idle_at).then_some(since),
        };
        let next = [afk_at, idle_at]
            .into_iter()
            .filter(|&at| at > now_ms && (show_idle || at == afk_at))
            .min();
        (away, next)
    }
}

pub(crate) enum Field<'a> {
    Varint(u64),
    Fixed64(u64),
    Bytes(&'a [u8]),
    Fixed32(u32),
}

/// A protobuf message's fields, as far as they parse.
pub(crate) fn fields(mut data: &[u8]) -> impl Iterator<Item = (u64, Field<'_>)> {
    std::iter::from_fn(move || {
        let key = varint(&mut data)?;
        let value = match key & 7 {
            VARINT => Field::Varint(varint(&mut data)?),
            FIXED64 => {
                let (bytes, rest) = data.split_first_chunk::<8>()?;
                data = rest;
                Field::Fixed64(u64::from_le_bytes(*bytes))
            }
            BYTES => {
                let length = usize::try_from(varint(&mut data)?).ok()?;
                let bytes = data.get(..length)?;
                data = &data[length..];
                Field::Bytes(bytes)
            }
            FIXED32 => {
                let (bytes, rest) = data.split_first_chunk::<4>()?;
                data = rest;
                Field::Fixed32(u32::from_le_bytes(*bytes))
            }
            _ => return None,
        };
        Some((key >> 3, value))
    })
}

pub(crate) fn varint(data: &mut &[u8]) -> Option<u64> {
    let mut value = 0u64;
    for shift in (0..64).step_by(7) {
        let (&byte, rest) = data.split_first()?;
        *data = rest;
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

pub(crate) fn put_varint(out: &mut Vec<u8>, mut value: u64) {
    loop {
        let byte = (value & 0x7f) as u8;
        value >>= 7;
        if value == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

pub(crate) fn put_bytes(out: &mut Vec<u8>, number: u64, bytes: &[u8]) {
    put_varint(out, number << 3 | BYTES);
    put_varint(out, bytes.len() as u64);
    out.extend_from_slice(bytes);
}

pub(crate) fn put_fixed64(out: &mut Vec<u8>, number: u64, value: u64) {
    put_varint(out, number << 3 | FIXED64);
    out.extend_from_slice(&value.to_le_bytes());
}

pub(crate) fn put_fixed32(out: &mut Vec<u8>, number: u64, value: u32) {
    put_varint(out, number << 3 | FIXED32);
    out.extend_from_slice(&value.to_le_bytes());
}

/// Writes a field as [`fields`] read it, to keep it as it was.
pub(crate) fn put_field(out: &mut Vec<u8>, number: u64, field: &Field<'_>) {
    match *field {
        Field::Varint(value) => {
            put_varint(out, number << 3 | VARINT);
            put_varint(out, value);
        }
        Field::Fixed64(value) => put_fixed64(out, number, value),
        Field::Bytes(bytes) => put_bytes(out, number, bytes),
        Field::Fixed32(value) => put_fixed32(out, number, value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn servers_and_folders_move_as_the_list_is_dragged() {
        let alone = |id: &str| Folder {
            servers: vec![id.into()],
            ..Folder::default()
        };
        let games = Folder {
            id: "9".into(),
            name: Some("Games".into()),
            color: None,
            servers: vec!["3".into(), "4".into()],
        };
        let list = vec![alone("1"), alone("2"), games.clone(), alone("5")];
        let ids = |list: &[Folder]| -> Vec<String> {
            list.iter()
                .map(|entry| {
                    if entry.id.is_empty() {
                        entry.servers.join(",")
                    } else {
                        format!("[{}]", entry.servers.join(","))
                    }
                })
                .collect()
        };
        // A server before another, and last.
        assert_eq!(
            ids(&move_in_list(&list, "5", Some("1")).unwrap()),
            ["5", "1", "2", "[3,4]"]
        );
        assert_eq!(
            ids(&move_in_list(&list, "1", None).unwrap()),
            ["2", "[3,4]", "5", "1"]
        );
        // A whole folder; a server before one in a folder goes into it there.
        assert_eq!(
            ids(&move_in_list(&list, "9", Some("1")).unwrap()),
            ["[3,4]", "1", "2", "5"]
        );
        assert_eq!(
            ids(&move_in_list(&list, "5", Some("4")).unwrap()),
            ["1", "2", "[3,5,4]"]
        );
        assert_eq!(
            ids(&move_in_list(&list, "5", Some("9")).unwrap()),
            ["1", "2", "5", "[3,4]"]
        );
        // Dropped onto a folder, into it last; onto a server, a new folder
        // of the two where that one was; a folder doesn't go into one.
        assert_eq!(
            ids(&join_in_list(&list, "1", "9", 77).unwrap()),
            ["2", "[3,4,1]", "5"]
        );
        assert_eq!(
            ids(&join_in_list(&list, "5", "3", 77).unwrap()),
            ["1", "2", "[3,4,5]"]
        );
        let joined = join_in_list(&list, "5", "2", 77).unwrap();
        assert_eq!(ids(&joined), ["1", "[2,5]", "[3,4]"]);
        assert_eq!(joined[1].id, "77");
        assert_eq!(
            ids(&join_in_list(&list, "4", "1", 77).unwrap()),
            ["[1,4]", "2", "[3]", "5"]
        );
        assert_eq!(join_in_list(&list, "9", "1", 77), None);
        assert_eq!(
            join_in_list(&list, "4", "9", 77),
            None,
            "already last in it"
        );
        // Within the folder, and out of it.
        assert_eq!(
            ids(&move_in_list(&list, "4", Some("3")).unwrap()),
            ["1", "2", "[4,3]", "5"]
        );
        assert_eq!(
            ids(&move_in_list(&list, "3", Some("1")).unwrap()),
            ["3", "1", "2", "[4]", "5"]
        );
        // Nothing changes.
        assert_eq!(move_in_list(&list, "2", Some("2")), None);
        assert_eq!(move_in_list(&list, "1", Some("2")), None);
        // The order and folders give the entries back.
        let order = ["1", "2", "3", "4", "5"];
        assert_eq!(server_entries(order, &[games]), list);
        // Written and read back, the same list.
        let read = server_list(&write_server_list(&list)).unwrap();
        assert_eq!(read.order, order);
        assert_eq!(read.folders.len(), 1);
    }

    #[test]
    fn a_folders_only_server_dropped_before_it_takes_its_place() {
        let entry = |id: &str, server: &str| Folder {
            id: id.into(),
            servers: vec![server.into()],
            ..Folder::default()
        };
        let list = [
            entry("", "1"),
            entry("9", "3"),
            entry("", "5"),
            entry("8", "6"),
        ];
        let moved = move_in_list(&list, "3", Some("9"));
        let alone = [
            entry("", "1"),
            entry("", "3"),
            entry("", "5"),
            entry("8", "6"),
        ];
        assert_eq!(moved.as_deref(), Some(&alone[..]), "nothing else moves");
        assert_eq!(move_in_list(&list, "3", Some("7")), None, "no such place");
    }

    #[test]
    fn a_folder_is_renamed_and_coloured() {
        let folder = |id: &str, name: Option<&str>, color| Folder {
            id: id.into(),
            name: name.map(Into::into),
            color,
            servers: vec!["10".into()],
        };
        let list = [folder("", None, None), folder("7", Some("Games"), None)];
        let coloured = set_folder_in_list(&list, "7", Some("Games"), Some(0x1abc9c)).unwrap();
        assert_eq!(coloured[1], folder("7", Some("Games"), Some(0x1abc9c)));
        assert_eq!(coloured[0], list[0], "the others stay");
        // A blank name is none; the colour back to Discord's default.
        let reset = set_folder_in_list(&coloured, "7", Some("  "), None).unwrap();
        assert_eq!(reset[1], folder("7", None, None));
        // Nothing changed, a server, or no such folder: nothing to write.
        assert_eq!(set_folder_in_list(&list, "7", Some("Games"), None), None);
        assert_eq!(set_folder_in_list(&list, "10", None, Some(1)), None);
        assert_eq!(set_folder_in_list(&list, "9", None, Some(1)), None);
        // Written and read back, the colour and name are kept.
        let read = server_list(&write_server_list(&coloured)).unwrap();
        assert_eq!(read.folders[0].color, Some(0x1abc9c));
        assert_eq!(read.folders[0].name.as_deref(), Some("Games"));
    }

    #[test]
    fn reads_the_server_list_with_its_folders() {
        let folder = |id: &str, name: Option<&str>, color, servers: &[&str]| Folder {
            id: id.into(),
            name: name.map(Into::into),
            color,
            servers: servers.iter().map(|&id| id.into()).collect(),
        };
        let written = write_server_list(&[
            folder("", None, None, &["30"]),
            folder("7", Some("Games"), Some(0x5865f2), &["10", "40"]),
            folder("8", Some(" "), None, &["20"]),
        ]);
        let list = server_list(&written).unwrap();
        assert_eq!(list.order, ["30", "10", "40", "20"]);
        assert_eq!(
            list.folders,
            [
                folder("7", Some("Games"), Some(0x5865f2), &["10", "40"]),
                // A blank name counts as none; a folder of one is still a folder.
                folder("8", None, None, &["20"]),
            ]
        );
        // Settings that leave the list out don't empty it.
        assert_eq!(server_list(&status_only("idle")), None);
    }

    /// Settings holding a status written over none.
    fn status_only(status: &str) -> String {
        encode_status(&write_status(&[], status, 1))
    }

    fn custom_only(custom: Option<&CustomStatus>) -> String {
        encode_status(&write_custom(&[], custom, 1))
    }

    #[test]
    fn reads_and_writes_the_custom_status() {
        let status = CustomStatus {
            text: "Fixing the bridge".into(),
            emoji_name: Some("pog".into()),
            emoji_id: Some("1400000000000000300".into()),
            expires_at_ms: Some(1_791_300_000_000),
            ..CustomStatus::default()
        };
        let written = custom_only(Some(&status));
        assert_eq!(
            read(&written),
            StatusSettings {
                status: None,
                custom: Some(Some(status)),
                afk_timeout: None,
                show_game: None,
                nsfw_commands_in_dms: None,
                reaction_notifications: None,
                convert_emoticons: None,
            }
        );
        assert_eq!(read(&custom_only(None)).custom, Some(None));
        assert_eq!(
            read(&status_only("idle")),
            StatusSettings {
                status: Some("idle".into()),
                custom: Some(None),
                afk_timeout: None,
                show_game: None,
                nsfw_commands_in_dms: None,
                reaction_notifications: None,
                convert_emoticons: None,
            },
            "the status comes whole: none in it is none"
        );
        // Other settings around it, and a status, are read past and read.
        let mut settings = Vec::new();
        put_bytes(&mut settings, 1, b"\x08\x01");
        put_varint(&mut settings, 6 << 3 | VARINT);
        put_varint(&mut settings, 300);
        let mut inner = Vec::new();
        let mut wrapper = Vec::new();
        put_bytes(&mut wrapper, 1, b"dnd");
        put_bytes(&mut inner, STATUS_STATUS, &wrapper);
        put_fixed64(&mut inner, 4, 9);
        put_bytes(&mut settings, STATUS, &inner);
        let read = read(&base64::engine::general_purpose::STANDARD.encode(settings));
        assert_eq!(read.status.as_deref(), Some("dnd"));
        assert_eq!(
            read.custom,
            Some(None),
            "a status without a custom status clears it, as another device's clearing does"
        );
        assert_eq!(super::read("not base64!"), StatusSettings::default());
    }

    #[test]
    fn a_status_set_for_a_while_says_when_it_ends() {
        let dnd = write_status_until(&[], "dnd", Some(5_000), 1_000);
        let encoded = encode_status(&dnd);
        assert_eq!(read(&encoded).status.as_deref(), Some("dnd"));
        assert_eq!(status_until(&encoded), Some(Some(5_000)));
        // A new status, for good, takes the end away.
        let online = write_status(&dnd, "online", 2_000);
        assert_eq!(status_until(&encode_status(&online)), Some(None));
        assert_eq!(status_until(""), None);
    }

    #[test]
    fn reads_and_writes_whether_the_game_shows() {
        let game = |shown| encode_status(&write_show_game(&[], shown));
        assert_eq!(read(&game(false)).show_game, Some(false));
        assert_eq!(read(&game(true)).show_game, Some(true));
        assert_eq!(read(&status_only("idle")).show_game, None);
    }

    #[test]
    fn each_write_keeps_the_rest_of_the_status() {
        let custom = CustomStatus {
            text: "away for lunch".into(),
            ..CustomStatus::default()
        };
        // The account's status: Do Not Disturb, set at 5 for a while, and a
        // field BACKCORD doesn't know.
        let mut current = Vec::new();
        put_bytes(&mut current, STATUS_STATUS, b"\x0a\x03dnd");
        put_fixed64(&mut current, STATUS_EXPIRES, 9);
        put_bytes(&mut current, STATUS_CREATED, b"\x08\x05");
        put_bytes(&mut current, 9, b"kept");
        let has = |status: &[u8], number: u64| fields(status).any(|(field, _)| field == number);

        let written = write_custom(&current, Some(&custom), 100);
        let expected = StatusSettings {
            status: Some("dnd".into()),
            custom: Some(Some(custom)),
            afk_timeout: None,
            show_game: None,
            nsfw_commands_in_dms: None,
            reaction_notifications: None,
            convert_emoticons: None,
        };
        assert_eq!(read(&encode_status(&written)), expected);
        let data = base64::engine::general_purpose::STANDARD
            .decode(encode_status(&written))
            .unwrap();
        assert_eq!(
            fields(&data).map(|(number, _)| number).collect::<Vec<_>>(),
            [STATUS],
            "only the status goes, the rest stay as they are"
        );
        assert!(
            fields(&written)
                .any(|(number, value)| number == STATUS_EXPIRES
                    && matches!(value, Field::Fixed64(9))),
            "the status still ends when it would"
        );
        assert!(
            has(&written, 9),
            "unknown fields stay, as the client keeps them"
        );
        assert!(
            fields(message(&written, STATUS_CUSTOM).unwrap())
                .any(|(number, value)| number == CUSTOM_CREATED
                    && matches!(value, Field::Fixed64(100))),
            "a custom status says when it was set"
        );

        let written = write_show_game(&written, false);
        assert_eq!(
            read(&encode_status(&written)),
            StatusSettings {
                show_game: Some(false),
                ..expected.clone()
            }
        );

        // The same status again keeps when it was set; another is set now
        // and stays until changed.
        let same = write_status(&written, "dnd", 200);
        assert_eq!(message(&same, STATUS_CREATED), Some(&b"\x08\x05"[..]));
        let written = write_status(&written, "idle", 200);
        assert_eq!(
            read(&encode_status(&written)),
            StatusSettings {
                status: Some("idle".into()),
                show_game: Some(false),
                ..expected
            }
        );
        assert!(
            !has(&written, STATUS_EXPIRES),
            "a new status stays until changed"
        );
        assert_eq!(
            message(&written, STATUS_CREATED),
            Some(&b"\x08\xc8\x01"[..]),
            "and says when it was set"
        );

        // A cleared custom status is left out, as the client clears it.
        let cleared = write_custom(&written, None, 300);
        assert!(!has(&cleared, STATUS_CUSTOM));
        assert_eq!(read(&encode_status(&cleared)).custom, Some(None));
    }

    #[test]
    fn reads_whether_age_restricted_commands_are_offered_in_dms() {
        let encoded = |on: bool| {
            let mut wrapper = Vec::new();
            if on {
                put_varint(&mut wrapper, 1 << 3 | VARINT);
                put_varint(&mut wrapper, 1);
            }
            let mut text = Vec::new();
            put_bytes(&mut text, VIEW_NSFW_COMMANDS, &wrapper);
            let mut settings = Vec::new();
            put_bytes(&mut settings, TEXT_AND_IMAGES, &text);
            base64::engine::general_purpose::STANDARD.encode(settings)
        };
        assert_eq!(read(&encoded(true)).nsfw_commands_in_dms, Some(true));
        assert_eq!(read(&encoded(false)).nsfw_commands_in_dms, Some(false));
        assert_eq!(read(&status_only("idle")).nsfw_commands_in_dms, None);
    }

    #[test]
    fn reads_whether_emoticons_become_emoji() {
        let encoded = |on: bool| {
            let mut wrapper = Vec::new();
            if on {
                put_varint(&mut wrapper, 1 << 3 | VARINT);
                put_varint(&mut wrapper, 1);
            }
            let mut text = Vec::new();
            put_bytes(&mut text, CONVERT_EMOTICONS, &wrapper);
            let mut settings = Vec::new();
            put_bytes(&mut settings, TEXT_AND_IMAGES, &text);
            base64::engine::general_purpose::STANDARD.encode(settings)
        };
        assert_eq!(read(&encoded(true)).convert_emoticons, Some(true));
        assert_eq!(read(&encoded(false)).convert_emoticons, Some(false));
        // Unsaid, Discord's client takes it as on: the tracker starts so.
        assert_eq!(read(&status_only("idle")).convert_emoticons, None);
    }

    #[test]
    fn reads_the_server_order_with_folders_in_place() {
        let packed = |ids: &[u64]| {
            ids.iter()
                .flat_map(|id| id.to_le_bytes())
                .collect::<Vec<_>>()
        };
        let mut folders = Vec::new();
        // A server on its own, a folder of two, then one written unpacked.
        let mut folder = Vec::new();
        put_bytes(&mut folder, FOLDER_GUILDS, &packed(&[30]));
        put_bytes(&mut folders, FOLDERS, &folder);
        let mut folder = Vec::new();
        put_bytes(&mut folder, FOLDER_GUILDS, &packed(&[10, 20]));
        put_bytes(&mut folder, 3, b"\x0a\x05Games");
        put_bytes(&mut folders, FOLDERS, &folder);
        let mut folder = Vec::new();
        put_fixed64(&mut folder, FOLDER_GUILDS, 5);
        put_bytes(&mut folders, FOLDERS, &folder);
        put_bytes(&mut folders, GUILD_POSITIONS, &packed(&[1, 2]));
        let mut settings = Vec::new();
        put_bytes(&mut settings, STATUS, b"");
        put_bytes(&mut settings, GUILD_FOLDERS, &folders);
        let encoded = base64::engine::general_purpose::STANDARD.encode(&settings);
        assert_eq!(
            server_list(&encoded).unwrap().order,
            ["30", "10", "20", "5"]
        );

        // Older settings keep only the flat order.
        let mut folders = Vec::new();
        put_bytes(&mut folders, GUILD_POSITIONS, &packed(&[2, 1]));
        let mut settings = Vec::new();
        put_bytes(&mut settings, GUILD_FOLDERS, &folders);
        let encoded = base64::engine::general_purpose::STANDARD.encode(&settings);
        assert_eq!(server_list(&encoded).unwrap().order, ["2", "1"]);
        assert_eq!(server_list(&custom_only(None)), None);
    }

    #[test]
    fn presence_carries_the_custom_status_until_it_ends() {
        let status = CustomStatus {
            text: "Away".into(),
            emoji_name: Some("🌙".into()),
            expires_at_ms: Some(2_000),
            ..CustomStatus::default()
        };
        let shown = presence("idle", Some(&status), 1_000, Away::default());
        assert_eq!(shown["status"], "idle");
        assert_eq!(
            shown["activities"],
            json!([{"type": 4, "name": "Custom Status", "state": "Away",
                "emoji": {"name": "🌙", "id": null, "animated": false}}])
        );
        assert_eq!(
            presence("online", Some(&status), 2_000, Away::default())["activities"],
            json!([])
        );
    }

    #[test]
    fn a_session_nobody_uses_goes_afk_then_idle_as_the_web_client_does() {
        const MINUTE: u64 = 60_000;
        let since = 1_000_000;
        let at = |minutes: u64, show_idle| {
            Away::after(Some(since), 60, show_idle, since + minutes * MINUTE)
        };
        assert_eq!(Away::after(None, 60, true, since), (Away::default(), None));
        assert_eq!(at(0, true), (Away::default(), Some(since + MINUTE)));
        let afk = Away {
            afk: true,
            idle_since: None,
        };
        assert_eq!(at(1, true), (afk, Some(since + 10 * MINUTE)));
        let idle = Away {
            afk: true,
            idle_since: Some(since),
        };
        assert_eq!(at(10, true), (idle, None));
        assert_eq!(at(10, false), (afk, None), "never idle when that's off");
        // A long AFK timeout still goes AFK at 10 minutes.
        assert_eq!(
            Away::after(Some(since), 3600, true, since + 10 * MINUTE).0,
            idle
        );

        let shown = presence("online", None, 0, idle);
        assert_eq!(
            (&shown["status"], &shown["since"], &shown["afk"]),
            (&json!("idle"), &json!(since), &json!(true))
        );
        let shown = presence("online", None, 0, afk);
        assert_eq!(
            (&shown["status"], &shown["since"]),
            (&json!("online"), &json!(0))
        );
        assert_eq!(presence("dnd", None, 0, idle)["status"], "dnd");
    }

    #[test]
    fn reads_and_writes_which_reactions_notify() {
        let decode = |encoded: &str| {
            base64::engine::general_purpose::STANDARD
                .decode(encoded)
                .unwrap()
        };
        // notifications { show_in_app_notifications { value: true } }
        let mut notifications = Vec::new();
        put_bytes(&mut notifications, 1, b"\x08\x01");
        let mut settings = Vec::new();
        put_bytes(&mut settings, NOTIFICATIONS, &notifications);
        let current = base64::engine::general_purpose::STANDARD.encode(&settings);
        assert_eq!(read(&current).reaction_notifications, Some(REACTIONS_ALL));
        assert_eq!(read(&status_only("dnd")).reaction_notifications, None);

        let dms = write_reaction_notifications(&current, REACTIONS_ONLY_DMS);
        assert_eq!(read(&dms).reaction_notifications, Some(REACTIONS_ONLY_DMS));
        let written = decode(&dms);
        let kept = message(&written, NOTIFICATIONS).unwrap();
        assert_eq!(message(kept, 1), Some(&b"\x08\x01"[..]), "the rest stays");
        let never = write_reaction_notifications(&dms, REACTIONS_NEVER);
        assert_eq!(read(&never).reaction_notifications, Some(REACTIONS_NEVER));
        // Back to the default, the field is left out.
        let all = write_reaction_notifications(&never, REACTIONS_ALL);
        assert_eq!(decode(&all), settings);
    }

    #[test]
    fn reads_the_afk_timeout() {
        // voice_and_video { afk_timeout { value: 300 } }
        let mut wrapper = Vec::new();
        wrapper.extend([1 << 3, 0xac, 0x02]);
        let mut voice = Vec::new();
        put_bytes(&mut voice, VOICE_AFK_TIMEOUT, &wrapper);
        let mut settings = Vec::new();
        put_bytes(&mut settings, VOICE_AND_VIDEO, &voice);
        let encoded = base64::engine::general_purpose::STANDARD.encode(settings);
        assert_eq!(read(&encoded).afk_timeout, Some(300));
        assert_eq!(read(&status_only("dnd")).afk_timeout, None);
    }

    #[test]
    fn reads_and_writes_whether_voice_may_be_in_clips() {
        assert_eq!(clips_voice_allowed(&status_only("dnd")), None);
        let off = write_clips_voice_allowed("", false);
        assert_eq!(clips_voice_allowed(&off), Some(false));
        let on = write_clips_voice_allowed(&off, true);
        assert_eq!(clips_voice_allowed(&on), Some(true));
        // A `clips` without the field allows it.
        let mut clips = Vec::new();
        put_bytes(&mut clips, 9, &[]);
        let mut settings = Vec::new();
        put_bytes(&mut settings, CLIPS, &clips);
        let bare = base64::engine::general_purpose::STANDARD.encode(settings);
        assert_eq!(clips_voice_allowed(&bare), Some(true));
        // The other fields of `clips` stay.
        let kept = write_clips_voice_allowed(&bare, false);
        let data = base64::engine::general_purpose::STANDARD
            .decode(kept)
            .unwrap();
        let clips = message(&data, CLIPS).unwrap();
        assert!(fields(clips).any(|(number, _)| number == 9));
    }

    #[test]
    fn reads_and_writes_whether_stream_previews_hide() {
        // voice_and_video { afk_timeout { value: 300 } }
        let mut voice = Vec::new();
        put_bytes(&mut voice, VOICE_AFK_TIMEOUT, &[1 << 3, 0xac, 0x02]);
        let mut settings = Vec::new();
        put_bytes(&mut settings, VOICE_AND_VIDEO, &voice);
        let current = base64::engine::general_purpose::STANDARD.encode(&settings);
        assert_eq!(stream_previews_hidden(&current), Some(false));
        assert_eq!(stream_previews_hidden(&status_only("dnd")), None);

        let hidden = write_stream_previews_hidden(&current, true);
        assert_eq!(stream_previews_hidden(&hidden), Some(true));
        assert_eq!(read(&hidden).afk_timeout, Some(300), "the rest stays");
        // Shown again, the field is left out.
        let shown = write_stream_previews_hidden(&hidden, false);
        assert_eq!(shown, current);
    }
}
