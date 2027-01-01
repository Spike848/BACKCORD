//! Advanced's Settings Backup: BACKCORD's own settings written to one file
//! the person picks, and read back from one with what it would change, old
//! and new, before Apply.
//!
//! The file is JSON: `format` ([`FORMAT`]), `version` ([`VERSION`]), the
//! BACKCORD that made it, `settings` (the keys of `layout.json` that are
//! settings, as it keeps them), and the files those name: the background
//! and DM icon pictures (`pictures`) and the sound presets' files
//! (`sounds`), in base64. What `layout.json` keeps of this device's use
//! ([`LEFT_OUT`]) stays out, and so does any key named as a secret is
//! ([`secret`]), at any depth, or naming a program BACKCORD starts
//! ([`PROGRAMS`]); nothing is read from the data folder's
//! other files, where the login, cookies, keys, drafts and caches are. A
//! key this version doesn't know, or can't read, is left out of both ways.
//!
//! The file may be someone else's: [`rules`] says of every setting whether
//! it's restored, asks first or stays here. Restoring sets each safe
//! setting the file has and puts back to its default each one it doesn't;
//! what asks is listed by itself, whole, with a switch each that starts
//! off, and stays as it is here until its switch is on ([`Asked`]). It
//! writes `layout.json` and restarts BACKCORD, which reads them all as it
//! starts.
//!
//! The copies BACKCORD keeps by itself, a day's and those before a restore
//! or a Reset, are [`copies`]'s; they're listed here, each to be put back.

pub(crate) mod copies;
#[cfg(test)]
mod every_setting;
#[cfg(test)]
mod old_backups;
pub(super) mod rules;
pub(crate) mod shared;

use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use backcord_core::backcord_discord::kept_secrets::is_sealed;
use backcord_iced_kit::i18n::{t, tr};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::{
    backdrop,
    layout::{self, Layout},
};
use rules::Rule;

/// What the file says it is.
pub const FORMAT: &str = "backcord-settings";
/// The format's version; a file of a later one isn't read.
pub const VERSION: u64 = 1;
/// The largest file read: two pictures of up to 64 MiB and the sounds, in
/// base64.
pub const MOST: usize = 200 << 20;

/// The keys of `layout.json` that are this device's use or its state, not
/// settings: never in a backup, never changed by one.
pub const LEFT_OUT: &[&str] = &[
    "first_version",
    "seen_new",
    // The first steps, shown to a new person once (`first_steps.rs`).
    "first_guide",
    "open_folders",
    "collapsed",
    "last_voice",
    "lost_call",
    "hushed",
    "game_before",
    // What was already told of a boost's end.
    "boost_warned",
    "channel_tabs",
    // The conversation Side by Side keeps beside the open one.
    "split_chat_room",
    "placement",
    "video_windows",
    "channels",
    "reactions",
    "sticker_uses",
    "search_history",
    "command_uses",
    // Remember Reading Position's rooms and messages.
    "mq2_places",
    "ignored_devices",
    "headsets_told",
    // Who this person called and when.
    "call_summaries",
    // When this person streamed, and their clips' places.
    "stream_moments",
    // This computer's microphones and speakers, by their ids.
    "microphone_order",
    "speaker_order",
    "microphone_noise",
    "stage_welcomed",
    "skipped_update",
    "dismissed_update",
    "announced_update",
    // The version this computer ran before.
    "ran_before",
    // Programs on this computer, which a file must not choose.
    "compared_programs",
    // When Auto Delete was last turned on or off here.
    "auto_delete_since",
    "auto_bump_last",
    // The account Auto-bump runs for.
    "auto_bump_user",
    // Turned off by a GPU that failed on this computer.
    "gpu_rendering",
    "gpu_failures",
    // Paths in the data folder: their pictures go as `pictures`.
    "backdrop",
    "home_icon",
];

/// Words that make a key a secret's, wherever it is in the file.
const SECRET_WORDS: &[&str] = &[
    "token",
    "password",
    "passwd",
    "secret",
    "cookie",
    "credential",
    "session",
    "api_key",
    "private_key",
    "encryption_key",
    "store_key",
    // Named one by one: a bare `_key` would take `push_to_talk_key` too.
    "totp",
    "deepl_key",
    "translate_key",
    "tenor_key",
    "giphy_key",
    "jellyfin_key",
    "share_key",
    "gift_webhook",
    "bridge_webhook",
    "webhook_url",
    // VLESS Tunnel's link holds the server's id, its password.
    "vless_link",
    // No secret, but a program BACKCORD starts: a setup someone shared
    // must not choose it.
    "vless_xray",
    // Where the model's key is sent: a setup someone shared must not send
    // this computer's own key to another address.
    "llm_url",
    // No secret, but this account's status, which Lyrics in Status gives
    // back: another's must not be set here.
    "lyrics_before",
];

/// Keys, matched whole, of the programs BACKCORD starts, with what they're
/// started with: Bot Manager's bots, External Editor's command, the browser
/// links open in, and the libraries Microphone VST Plugins loads. A setup someone shared must not choose them, and
/// they stay out of a backup too.
const PROGRAMS: &[&str] = &[
    "bots",
    "editor_command",
    "links_browser",
    "links_browser_path",
    "vst_list",
];

/// The pictures a backup carries: their key in `layout.json` and their
/// file's name in the data folder, before its extension.
const PICTURES: [(&str, &str); 2] = [
    ("backdrop", backdrop::FILE),
    ("home_icon", backdrop::ICON_FILE),
];

/// Whether `name` is the key of a secret, or of a program BACKCORD starts:
/// a backup never holds one, and one found in a backup is ignored.
pub fn secret(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    // Secret Guard's own switches and lists hold no secret.
    if name.starts_with("secret_guard") {
        return false;
    }
    PROGRAMS.contains(&name.as_str()) || SECRET_WORDS.iter().any(|word| name.contains(word))
}

/// The secrets of `here` at any depth, put back into `value` where it
/// has none of its own, so a restore keeps the ones this computer has.
fn kept_secrets(value: &mut Value, here: &Value) {
    let (Value::Object(keys), Value::Object(here)) = (value, here) else {
        return;
    };
    for (key, kept) in here {
        if secret(key) {
            keys.entry(key.clone()).or_insert_with(|| kept.clone());
        } else if let Some(inner) = keys.get_mut(key) {
            kept_secrets(inner, kept);
        }
    }
}

/// `value` with only its secrets, at any depth: what a setting put back
/// to its default keeps; none when it has none.
fn only_secrets(value: &Value) -> Option<Value> {
    let Value::Object(keys) = value else {
        return None;
    };
    let kept: Map<String, Value> = keys
        .iter()
        .filter_map(|(key, inner)| {
            let inner = if secret(key) {
                inner.clone()
            } else {
                only_secrets(inner)?
            };
            Some((key.clone(), inner))
        })
        .collect();
    (!kept.is_empty()).then_some(Value::Object(kept))
}

/// `value` as the list of changes shows `key`'s: a proxy without its
/// login.
fn without_login(key: &str, value: &Value) -> Value {
    match (key, value.as_str()) {
        ("proxy", Some(proxy)) if proxy.contains('@') => {
            let (scheme, rest) = proxy.split_once("://").unwrap_or(("", proxy));
            let host = rest.rsplit_once('@').map_or(rest, |(_, host)| host);
            let scheme = if scheme.is_empty() {
                String::new()
            } else {
                format!("{scheme}://")
            };
            Value::String(format!("{scheme}…@{host}"))
        }
        // Sealed as `layout.json` keeps one with a login, or a login itself.
        (_, Some(words)) if is_sealed(words) || has_login(words) => json!("…"),
        _ => value.clone(),
    }
}

/// Whether `words` hold an address with a login in it, as
/// `socks5://name:password@host`.
fn has_login(words: &str) -> bool {
    words.split_whitespace().any(|word| {
        word.split("://").skip(1).any(|rest| {
            rest.split(['/', '?', '#'])
                .next()
                .is_some_and(|host| host.contains('@'))
        })
    })
}

/// Whether `words` name a place on a computer: a path from its root, a
/// `file:` link or a share on the network, alone, on a line of theirs,
/// between `|`s, or after two flags as a list of files has them
/// (`10 C:\x.dll`).
pub(crate) fn names_a_place(words: &str) -> bool {
    words.split(['\n', '|']).map(str::trim).any(|piece| {
        let piece = match piece.split_once(' ') {
            Some((flags, rest))
                if flags.len() == 2 && flags.bytes().all(|b| b.is_ascii_digit()) =>
            {
                rest.trim()
            }
            _ => piece,
        };
        let bytes = piece.as_bytes();
        let drive = bytes.len() > 2
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && matches!(bytes[2], b'\\' | b'/');
        let link = piece
            .get(..5)
            .is_some_and(|start| start.eq_ignore_ascii_case("file:"));
        // Windows takes either slash, mixed too, for a share's two.
        drive
            || link
            || matches!(bytes, [b'\\' | b'/', b'\\' | b'/', ..])
            || piece.starts_with("\\??\\")
            || ["/home/", "/Users/", "/root/", "~/"]
                .iter()
                .any(|start| piece.starts_with(start))
    })
}

/// The person's own writing, kept as written: a line of it may begin as a
/// path does, and nothing opens it.
const WRITING: &[&str] = &["notes_by_room", "calendar_events"];

/// `value` without what names a place on a computer, at any depth; none
/// when it's one itself.
fn placeless(value: &Value) -> Option<Value> {
    match value {
        Value::String(words) if names_a_place(words) => None,
        Value::Object(keys) => Some(Value::Object(
            keys.iter()
                .filter_map(|(key, value)| Some((key.clone(), placeless(value)?)))
                .collect(),
        )),
        Value::Array(items) => Some(Value::Array(items.iter().filter_map(placeless).collect())),
        _ => Some(value.clone()),
    }
}

/// `value` without any key named as a secret's, or address with a login
/// in it, at any depth.
fn scrub(value: &mut Value) {
    match value {
        Value::Object(keys) => {
            keys.retain(|key, value| !secret(key) && !value.as_str().is_some_and(has_login));
            keys.values_mut().for_each(scrub);
        }
        Value::Array(items) => {
            items.retain(|item| !item.as_str().is_some_and(has_login));
            items.iter_mut().for_each(scrub);
        }
        _ => {}
    }
}

/// Whether this version reads `key` of `layout.json`: one it knows
/// refuses a value of a shape no setting has, which one it doesn't know
/// passes over.
fn known(key: &str) -> bool {
    let refused = |probe: Value| !reads(key, &probe);
    refused(json!("\u{0}")) || refused(json!([[["\u{0}"]]]))
}

/// Whether `value` reads as `key` of `layout.json` in this version.
fn reads(key: &str, value: &Value) -> bool {
    let one = Map::from_iter([(key.to_owned(), value.clone())]);
    Layout::deserialize(&Value::Object(one)).is_ok()
}

/// Whether `key` of `layout.json` goes in a backup.
fn setting(key: &str) -> bool {
    !LEFT_OUT.contains(&key)
        && !secret(key)
        && (rules::family(key) || rules::rule(key, None) != Rule::Here)
        && known(key)
}

/// A setting as a backup holds it, or none for one it can't: an address
/// with a login in it, the clips' folder, a path on this computer; of a map
/// of plugins, only what leaves this computer.
fn cleaned(key: &str, mut value: Value) -> Option<Value> {
    if !WRITING.contains(&key) {
        scrub(&mut value);
    }
    if rules::family(key) {
        if let Some(keys) = value.as_object_mut() {
            keys.retain(|inner, _| rules::rule(key, Some(inner)) != Rule::Here);
        }
        return Some(value);
    }
    match key {
        // One with a login is sealed in the file, with no `@` to tell it by,
        // and opens on this computer alone.
        "proxy"
            if value
                .as_str()
                .is_some_and(|proxy| proxy.contains('@') || is_sealed(proxy)) =>
        {
            None
        }
        _ if value.as_str().is_some_and(has_login) => None,
        "clips" => {
            if let Some(clips) = value.as_object_mut() {
                clips.remove("folder");
            }
            Some(value)
        }
        _ => Some(value),
    }
}

/// `layout.json` as it is now, with the changes waiting written first; none
/// yet is no settings. One that can't be read isn't: a backup without any
/// would be written over a good one, and a restore would lose the secrets here.
fn current(root: &Path) -> std::io::Result<Map<String, Value>> {
    layout::flush(root);
    // A secret just typed, which the file may not have yet.
    let held = layout::held_back(root);
    let read = match layout::bytes_on_disk(root) {
        Ok(None) => return Ok(Map::new()),
        Ok(Some(bytes)) => serde_json::from_slice(&bytes).map_err(std::io::Error::from),
        Err(error) => Err(error),
    };
    read.map(|mut layout: Map<String, Value>| {
        layout.extend(held);
        layout
    })
    .map_err(|error| {
        tracing::warn!(%error, "could not read the settings for a backup");
        std::io::Error::new(
            error.kind(),
            tr("BACKCORD couldn't read its settings file. Try again in a moment."),
        )
    })
}

/// A settings file's keys, and those left out of it as they don't open here,
/// each by its map's key and its own.
type OpenLayout = (Map<String, Value>, Vec<(String, String)>);

/// [`current`] with the words sealed only for being the person's own as they
/// read, for a file that may open on another computer; and those that don't
/// open now, left out of it, each by its map's key and its own.
fn current_open(root: &Path) -> std::io::Result<OpenLayout> {
    let mut layout = current(root)?;
    let closed = layout::open_private(root, &mut layout);
    Ok((layout, closed))
}

/// What `closed` leaves out of a backup, by the names of what keeps it.
fn missing_from(closed: &[(String, String)]) -> Vec<String> {
    let names: BTreeSet<String> = closed
        .iter()
        // What a backup never has isn't missing from one.
        .filter(|(key, inner)| {
            setting(key) && !(rules::family(key) && rules::rule(key, Some(inner)) == Rule::Here)
        })
        .map(|(key, inner)| match rules::plugin_name(key, inner) {
            Some(plugin) => tr(plugin).to_owned(),
            None => setting_name(key),
        })
        .collect();
    names.into_iter().collect()
}

/// The settings a backup of `layout` holds.
fn settings_of(layout: Map<String, Value>) -> Map<String, Value> {
    layout
        .into_iter()
        .filter(|(key, _)| setting(key))
        .filter_map(|(key, value)| Some((key.clone(), cleaned(&key, value)?)))
        .collect()
}

/// A sound's file name a backup may carry: a plain name, nothing that
/// climbs out of the sounds' folder.
fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && !name.contains(['/', '\\', ':'])
        && Path::new(name).file_name().and_then(|file| file.to_str()) == Some(name)
}

/// The files the sound presets of `settings` and its Place Sounds play.
fn sound_files(settings: &Map<String, Value>) -> Vec<String> {
    let places = settings
        .get("mq7_text")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(key, _)| key.starts_with(crate::sound_extras::SOUND))
        .filter_map(|(_, kept)| Some(kept.as_str()?.split_once('|')?.0))
        // A join sound of BACKCORD's own is no file.
        .filter(|file| !file.starts_with('='));
    let mut files: Vec<String> = settings
        .get("sound_presets")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|preset| preset.get("files")?.as_object())
        .flat_map(Map::values)
        .filter_map(|chosen| chosen.get("file")?.as_str())
        .chain(places)
        .filter(|file| plain_name(file))
        .map(str::to_owned)
        .collect();
    files.sort();
    files.dedup();
    files
}

/// The backup of the data folder `root`'s settings, as the file has it.
pub fn export(root: &Path) -> std::io::Result<Value> {
    export_telling(root).map(|(backup, _)| backup)
}

/// [`export`], and what it's without, as it can't be opened now
/// ([`missing_from`]).
fn export_telling(root: &Path) -> std::io::Result<(Value, Vec<String>)> {
    let (layout, closed) = current_open(root)?;
    let mut pictures = Map::new();
    for (key, _) in PICTURES {
        let picture = copies::picture(root, &layout, key).and_then(|path| {
            let extension = backdrop::background_extension(&path).ok()?;
            // One larger isn't taken in again.
            if std::fs::metadata(&path).ok()?.len() > backdrop::MOST_PICTURE {
                return None;
            }
            let bytes = std::fs::read(&path).ok()?;
            Some(json!({ "type": extension, "data": backdrop::base64(&bytes) }))
        });
        if let Some(picture) = picture {
            pictures.insert(key.to_owned(), picture);
        }
    }
    let settings = settings_of(layout);
    let folder = root.join(backcord_core::sounds::FOLDER);
    let sounds: Map<String, Value> = sound_files(&settings)
        .into_iter()
        .filter_map(|file| {
            let bytes = std::fs::read(folder.join(&file)).ok()?;
            Some((file, Value::String(backdrop::base64(&bytes))))
        })
        .collect();
    let backup = json!({
        "format": FORMAT,
        "version": VERSION,
        "app": crate::build().version,
        "settings": settings,
        "pictures": pictures,
        "sounds": sounds,
    });
    Ok((backup, missing_from(&closed)))
}

/// Writes the backup of `root`'s settings to `path`: whole beside it, then
/// in its place, so a full disk doesn't take the backup that was there. Tells
/// what it's without ([`missing_from`]).
pub fn export_to(root: &Path, path: &Path) -> std::io::Result<Vec<String>> {
    let mut beside = path.as_os_str().to_owned();
    beside.push(".tmp");
    let beside = std::path::PathBuf::from(beside);
    let written = write_backup(root, &beside).and_then(|missing| {
        std::fs::rename(&beside, path)?;
        Ok(missing)
    });
    if written.is_err() {
        std::fs::remove_file(&beside).ok();
    }
    written
}

fn write_backup(root: &Path, path: &Path) -> std::io::Result<Vec<String>> {
    let (backup, missing) = export_telling(root)?;
    let mut file = std::io::BufWriter::new(std::fs::File::create(path)?);
    serde_json::to_writer_pretty(&mut file, &backup).map_err(std::io::Error::other)?;
    // Dropped instead, a full disk's error on its last part would be lost.
    std::io::Write::flush(&mut file)?;
    Ok(missing)
}

/// A setting a restore changes: its name, as it is and as it would be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub setting: String,
    pub was: String,
    pub now: String,
}

/// One of the settings that ask first: its key in `layout.json`, its key in
/// that when it's a map of plugins, and what the file has for it.
#[derive(Clone, Debug)]
struct Part {
    key: String,
    inner: Option<String>,
    value: Value,
}

/// What the file would turn on or point somewhere, and only does once the
/// person says so: a plugin with its settings, or a setting with those
/// named after it.
#[derive(Clone, Debug)]
pub struct Asked {
    /// As Plugins names it.
    pub name: String,
    /// Each of its settings that changes, whole.
    pub changes: Vec<Change>,
    /// One is too long to show whole, so it can't be taken.
    pub too_long: bool,
    parts: Vec<Part>,
}

/// A picture as a backup carries it: its extension and its bytes.
type Picture = (String, Vec<u8>);

/// A backup read and checked, with what restoring it changes.
#[derive(Clone, Debug, Default)]
pub struct Restore {
    /// The settings it sets; of a map of plugins, its safe keys alone.
    settings: Map<String, Value>,
    /// The settings set here that it puts back to their defaults.
    unset: Vec<String>,
    /// Each picture it sets, by its key: its extension and bytes, or none
    /// for one it takes away; those as they are here are left out.
    pictures: Vec<(&'static str, &'static str, Option<Picture>)>,
    /// The sound presets' and Place Sounds' files, by name.
    sounds: Vec<(String, Vec<u8>)>,
    /// What changes, by setting.
    pub changes: Vec<Change>,
    /// What changes only if chosen, by name.
    pub asked: Vec<Asked>,
    /// The file's settings this version doesn't know or can't read, by name.
    pub unread: Vec<String>,
}

/// The values of the map of plugins `key` in `layout` that `rule` holds
/// for.
fn inner_of(
    layout: &Map<String, Value>,
    key: &str,
    rule: impl Fn(Rule) -> bool,
) -> Map<String, Value> {
    layout
        .get(key)
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(inner, _)| rule(rules::rule(key, Some(inner))))
        .map(|(inner, value)| (inner.clone(), value.clone()))
        .collect()
}

/// A setting of a map of plugins as the list of changes names it: the
/// plugin's name, and which of its settings.
fn inner_name(key: &str, inner: &str) -> String {
    let Some(plugin) = rules::plugin_name(key, inner) else {
        return setting_name(inner);
    };
    if rules::subject(key, Some(inner)) == inner && !key.contains("_text") {
        return tr(plugin).to_owned();
    }
    format!("{}: {}", tr(plugin), setting_name(inner))
}

/// Adds to `asked` what the file has for a setting that asks, when it
/// isn't as it is here.
fn ask(
    asked: &mut BTreeMap<(String, String), Asked>,
    here: &Map<String, Value>,
    key: &str,
    inner: Option<&str>,
    value: Value,
) {
    let was = match inner {
        Some(inner) => here.get(key).and_then(|map| map.get(inner)),
        None => here.get(key),
    };
    let same = match (was, inner) {
        (None, Some(_)) => value == json!(false) || value == json!(""),
        (Some(was), None) => {
            cleaned(key, was.clone()).is_some_and(|was| Some(was) == cleaned(key, value.clone()))
        }
        (Some(was), Some(_)) => *was == value,
        (None, None) => false,
    };
    if same {
        return;
    }
    let subject = rules::subject(key, inner);
    let name = match inner {
        Some(inner) => rules::plugin_name(key, inner)
            .map_or_else(|| setting_name(&subject), |name| tr(name).to_owned()),
        None => setting_name(&subject),
    };
    let was = was.map(|was| match inner {
        Some(inner) => without_login(inner, was),
        None => cleaned(key, was.clone()).unwrap_or_else(|| without_login(key, was)),
    });
    let (was, _) = whole(was.as_ref());
    let (now, cut) = whole(Some(&value));
    let asked = asked
        .entry((name.clone(), subject))
        .or_insert_with(|| Asked {
            name,
            changes: Vec::new(),
            too_long: false,
            parts: Vec::new(),
        });
    asked.too_long |= cut;
    asked.changes.push(Change {
        setting: inner.map_or_else(|| setting_name(key), |inner| inner_name(key, inner)),
        was,
        now,
    });
    asked.parts.push(Part {
        key: key.to_owned(),
        inner: inner.map(str::to_owned),
        value,
    });
}

/// Reads `bytes` as a backup of settings, for the data folder `root`;
/// why not, said for the person.
pub fn read(root: &Path, bytes: &[u8]) -> Result<Restore, String> {
    let not_one = || tr("This file isn't a BACKCORD settings backup.").to_owned();
    if bytes.len() > MOST {
        return Err(tr("This file is too big to be a BACKCORD settings backup.").to_owned());
    }
    let mut file: Value = serde_json::from_slice(bytes).map_err(|_| not_one())?;
    if file.get("format").and_then(Value::as_str) != Some(FORMAT) {
        return Err(not_one());
    }
    let version = file
        .get("version")
        .and_then(Value::as_u64)
        .ok_or_else(not_one)?;
    if version > VERSION {
        return Err(
            tr("This backup was made by a newer BACKCORD. Update BACKCORD to restore it.")
                .to_owned(),
        );
    }
    // An earlier BACKCORD's file has some settings under the names of then.
    if let Some(settings) = file.get_mut("settings") {
        layout::take_old_names(settings);
    }
    let Some(given) = file.get("settings").and_then(Value::as_object) else {
        return Err(not_one());
    };
    let (here, _) = current_open(root).map_err(|error| error.to_string())?;
    let mut settings = Map::new();
    let mut asked = BTreeMap::new();
    let mut unread = Vec::new();
    for (key, value) in given {
        if !setting(key) {
            if !LEFT_OUT.contains(&key.as_str()) && !secret(key) && !known(key) {
                unread.push(setting_name(key));
            }
            continue;
        }
        if rules::family(key) {
            let mut safe = Map::new();
            let given = cleaned(key, value.clone());
            for (inner, value) in given.iter().filter_map(Value::as_object).flatten() {
                let one = Map::from_iter([(inner.clone(), value.clone())]);
                if !reads(key, &Value::Object(one)) {
                    unread.push(inner_name(key, inner));
                    continue;
                }
                if rules::rule(key, Some(inner)) == Rule::Ask {
                    ask(&mut asked, &here, key, Some(inner), value.clone());
                    continue;
                }
                let had = here.get(key).and_then(|map| map.get(inner));
                let value = if had == Some(value) || WRITING.contains(&inner.as_str()) {
                    Some(value.clone())
                } else {
                    placeless(value)
                };
                if let Some(value) = value {
                    safe.insert(inner.clone(), value);
                }
            }
            settings.insert(key.clone(), Value::Object(safe));
            continue;
        }
        if !reads(key, value) {
            unread.push(setting_name(key));
            continue;
        }
        let Some(mut value) = cleaned(key, value.clone()) else {
            continue;
        };
        // The clips stay in this computer's folder.
        if key == "clips"
            && let (Some(clips), Some(folder)) = (
                value.as_object_mut(),
                here.get("clips").and_then(|clips| clips.get("folder")),
            )
        {
            clips.insert("folder".to_owned(), folder.clone());
        }
        if rules::rule(key, None) == Rule::Ask {
            ask(&mut asked, &here, key, None, value);
            continue;
        }
        // One as it is here stays so, whatever it names.
        let had = here.get(key).and_then(|had| cleaned(key, had.clone()));
        if had.as_ref() != Some(&value) && !WRITING.contains(&key.as_str()) {
            let Some(clear) = placeless(&value).filter(|value| reads(key, value)) else {
                continue;
            };
            value = clear;
        }
        settings.insert(key.clone(), value);
    }
    // A map of plugins the file hasn't has none of the safe ones set.
    for key in here.keys() {
        if rules::family(key) && !settings.contains_key(key) {
            settings.insert(key.clone(), json!({}));
        }
    }
    // A setting a backup can't hold (one with a login) stays as it is, and
    // so does one that asks.
    let unset: Vec<String> = here
        .iter()
        .filter(|(key, value)| {
            setting(key)
                && !settings.contains_key(*key)
                && rules::rule(key, None) == Rule::Safe
                && !given.contains_key(*key)
                && cleaned(key, (*value).clone()).is_some()
        })
        .map(|(key, _)| key.clone())
        .collect();
    let mut changes: Vec<Change> = settings
        .iter()
        .filter(|(key, _)| !rules::family(key))
        .map(|(key, value)| (key, here.get(key), Some(value)))
        .chain(unset.iter().map(|key| (key, here.get(key), None)))
        // Both cleaned: the clips' folder here, kept in `now`, isn't a change.
        .filter(|(key, was, now)| match (was, now) {
            (Some(was), Some(now)) => cleaned(key, (*was).clone()) != cleaned(key, (*now).clone()),
            _ => true,
        })
        .map(|(key, was, now)| Change {
            setting: setting_name(key),
            // Cleaned as the file's: no secret of this computer on screen.
            was: shown(
                was.map(|was| cleaned(key, was.clone()).unwrap_or_else(|| without_login(key, was)))
                    .as_ref(),
            ),
            now: shown(now),
        })
        .collect();
    for (key, value) in settings.iter().filter(|(key, _)| rules::family(key)) {
        let was = inner_of(&here, key, |rule| rule == Rule::Safe);
        let empty = Map::new();
        let now = value.as_object().unwrap_or(&empty);
        let names: BTreeSet<&String> = was.keys().chain(now.keys()).collect();
        for inner in names {
            let (was, now) = (was.get(inner), now.get(inner));
            if was != now {
                changes.push(Change {
                    setting: inner_name(key, inner),
                    was: shown(was),
                    now: shown(now),
                });
            }
        }
    }
    let mut pictures = Vec::new();
    for (key, name) in PICTURES {
        let given = file
            .get("pictures")
            .and_then(|pictures| pictures.get(key))
            .and_then(picture);
        let had = copies::picture(root, &here, key).and_then(|path| std::fs::read(path).ok());
        if given.as_ref().map(|(_, bytes)| bytes) == had.as_ref() {
            continue;
        }
        // Too large for a backup to carry: it stays.
        let large = |had: &Vec<u8>| had.len() as u64 > backdrop::MOST_PICTURE;
        if given.is_none() && had.as_ref().is_some_and(large) {
            continue;
        }
        let label = if key == "backdrop" {
            tr("Background picture")
        } else {
            tr("DM icon picture")
        };
        let words = |set: bool| {
            if set {
                tr("A picture").to_owned()
            } else {
                tr("None").to_owned()
            }
        };
        changes.push(Change {
            setting: label.to_owned(),
            was: words(had.is_some()),
            now: words(given.is_some()),
        });
        pictures.push((key, name, given));
    }
    changes.sort_by(|a, b| a.setting.cmp(&b.setting));
    let given_sounds = file.get("sounds").and_then(Value::as_object);
    let sounds = sound_files(&settings)
        .into_iter()
        .filter_map(|name| {
            let bytes = backdrop::unbase64(given_sounds?.get(&name)?.as_str()?)?;
            (bytes.len() <= backcord_core::sounds::LARGEST_FILE).then_some((name, bytes))
        })
        .collect();
    Ok(Restore {
        settings,
        unset,
        pictures,
        sounds,
        changes,
        asked: asked.into_values().collect(),
        unread,
    })
}

/// A picture as a backup carries it: its extension and bytes, if it's one
/// BACKCORD reads and not too big.
fn picture(item: &Value) -> Option<Picture> {
    let extension = item.get("type")?.as_str()?.to_ascii_lowercase();
    backdrop::background_extension(Path::new(&format!("x.{extension}"))).ok()?;
    let bytes = backdrop::unbase64(item.get("data")?.as_str()?)?;
    (bytes.len() as u64 <= backdrop::MOST_PICTURE).then_some((extension, bytes))
}

/// Restores `restore` in the data folder `root`, with those of its
/// [`Restore::asked`] whose places are `chosen`: the files first, then
/// `layout.json`, written at once, keeping the secrets it has now, and the
/// person's own words that don't open now where the file has none: neither
/// this nor the list of changes could tell them.
pub fn apply(root: &Path, restore: &Restore, chosen: &BTreeSet<usize>) -> Result<(), String> {
    // Before anything is written: unread, nothing changes.
    let here = current(root).map_err(|error| error.to_string())?;
    let closed = layout::open_private(root, &mut here.clone());
    if !restore.sounds.is_empty() {
        let folder = root.join(backcord_core::sounds::FOLDER);
        std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
        for (name, bytes) in &restore.sounds {
            crate::small_tools::write_whole(&folder.join(name), bytes)
                .map_err(|error| error.to_string())?;
        }
    }
    for (key, name, given) in &restore.pictures {
        match given {
            Some((extension, bytes)) => {
                let target = backdrop::put_as(root, name, extension, bytes)?;
                layout::store(root, key, target);
            }
            None => layout::forget(root, key),
        }
    }
    let taken: Vec<&Part> = restore
        .asked
        .iter()
        .enumerate()
        .filter(|(index, asked)| chosen.contains(index) && !asked.too_long)
        .flat_map(|(_, asked)| &asked.parts)
        .collect();
    // In Safe Mode too: the switches it holds are restored as the others.
    layout::sysplus_unheld(|| {
        for part in taken.iter().filter(|part| part.inner.is_none()) {
            let mut value = part.value.clone();
            if let Some(kept) = here.get(&part.key) {
                kept_secrets(&mut value, kept);
            }
            layout::store(root, &part.key, value);
        }
        for (key, value) in &restore.settings {
            if rules::family(key) {
                // What asks and what stays here is as it was, but for what
                // was chosen.
                let mut map = inner_of(&here, key, |rule| rule != Rule::Safe);
                map.extend(value.as_object().cloned().unwrap_or_default());
                for part in taken.iter().filter(|part| part.key == *key) {
                    if let Some(inner) = &part.inner {
                        map.insert(inner.clone(), part.value.clone());
                    }
                }
                if map.is_empty() {
                    layout::forget(root, key);
                } else {
                    layout::store(root, key, map);
                }
                continue;
            }
            let mut value = value.clone();
            if let Some(kept) = here.get(key) {
                kept_secrets(&mut value, kept);
            }
            layout::store(root, key, value);
        }
        for key in &restore.unset {
            match here.get(key).and_then(only_secrets) {
                Some(secrets) if reads(key, &secrets) => layout::store(root, key, secrets),
                _ => layout::forget(root, key),
            }
        }
        let after = layout::snapshot(root).unwrap_or_default();
        for (key, inner) in &closed {
            let sealed = here.get(key).and_then(|map| map.get(inner));
            if let Some(sealed) = sealed.filter(|_| after[key.as_str()].get(inner).is_none()) {
                layout::store_in(root, key, inner, sealed);
            }
        }
    });
    // Said now: the restart that follows would only show the old settings.
    if !layout::flush(root) {
        return Err(tr(
            "BACKCORD couldn't write its settings file yet. Check that the disk has room: it tries again by itself, so the change may still come.",
        )
        .to_owned());
    }
    Ok(())
}

/// A key of `layout.json` as the list of changes names it: "Twelve hour
/// clock".
fn setting_name(key: &str) -> String {
    let words = key.replace('_', " ");
    let mut letters = words.chars();
    letters
        .next()
        .map(|first| first.to_uppercase().chain(letters).collect())
        .unwrap_or_default()
}

/// The names of settings on one line, the first few of many. A file someone
/// else made may have any.
fn names_of(settings: &[String]) -> String {
    const MOST: usize = 10;
    let first = settings.iter().take(MOST);
    let mut names: Vec<String> = first
        .map(|name| shown(Some(&Value::String(name.clone()))))
        .collect();
    if settings.len() > MOST {
        names.push("…".to_owned());
    }
    names.join(", ")
}

/// A setting's value as the list of changes shows it, cut short.
fn shown(value: Option<&Value>) -> String {
    const LONGEST: usize = 60;
    let words = match value {
        None | Some(Value::Null) => return tr("Default").to_owned(),
        Some(Value::Bool(true)) => return tr("On").to_owned(),
        Some(Value::Bool(false)) => return tr("Off").to_owned(),
        Some(Value::String(words)) => words.clone(),
        Some(other) => other.to_string(),
    };
    if words.chars().count() <= LONGEST {
        return words;
    }
    if let Some(Value::Array(items)) = value {
        return t(format!("{} items", items.len()));
    }
    let mut cut: String = words.chars().take(LONGEST - 1).collect();
    cut.push('…');
    cut
}

/// A setting's value as one that asks shows it: whole, each line's end and
/// each character that could hide or turn words round marked, and whether
/// it was too long for that.
fn whole(value: Option<&Value>) -> (String, bool) {
    const LONGEST: usize = 20_000;
    let words = match value {
        Some(Value::String(words)) if words.is_empty() => tr("None").to_owned(),
        Some(Value::String(words)) => words.clone(),
        Some(other @ (Value::Array(_) | Value::Object(_) | Value::Number(_))) => other.to_string(),
        other => return (shown(other), false),
    };
    let mark = |letter: char| match letter {
        '\n' => '⏎',
        '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' => '\u{fffd}',
        letter if letter.is_control() => '\u{fffd}',
        letter => letter,
    };
    let mut letters = words.chars();
    let mut said: String = letters.by_ref().take(LONGEST).map(mark).collect();
    let cut = letters.next().is_some();
    if cut {
        said.push('…');
    }
    (said, cut)
}

/// Settings Backup's state while Settings show: how the last export or
/// import went, and a backup read, waiting for Apply or Cancel.
#[derive(Default)]
pub struct State {
    pub note: Option<String>,
    pub restore: Option<std::sync::Arc<Restore>>,
    /// The places in [`Restore::asked`] of what was turned on to be taken.
    pub chosen: BTreeSet<usize>,
    /// The copies kept here, the newest first.
    pub copies: Vec<copies::Kept>,
    /// The one asked about, and why what's set now is copied first: to
    /// restore it, or to undo the last change.
    pub asked: Option<(copies::Kept, copies::Why)>,
    /// One is being put back.
    pub restoring: bool,
    /// Settings sync, through a folder the person's PCs share.
    pub shared: shared::State,
    /// They're being opened to see that they can be.
    pub checking: bool,
    /// What was found in each, once they were.
    pub checks: copies::Checks,
}

/// What's done in Settings Backup.
#[derive(Clone, Debug)]
pub enum Event {
    /// Settings sync's.
    Shared(shared::Event),
    /// Export settings: where to, then the file written.
    Export,
    Exported(Option<String>),
    /// Import settings: which file, then it read (none: nothing chosen).
    Import,
    Read(Option<Result<std::sync::Arc<Restore>, String>>),
    /// One of what asks taken, or left again, by its place.
    Take(usize),
    Apply,
    Cancel,
    /// The copies kept here, listed.
    Listed(Vec<copies::Kept>),
    /// Each copy opened to see that it can be, then what was found.
    Check,
    Checked(copies::Checks),
    /// A copy to put back, asked first (none: not after all).
    Ask(Option<(copies::Kept, copies::Why)>),
    /// The copy asked about put back, then how that went.
    PutBack,
    Restored(Result<(), String>),
}

fn message(event: Event) -> crate::app::Message {
    crate::app::Message::Settings(super::Event::Backup(event))
}

impl super::Settings {
    pub(super) fn backup_event(
        &mut self,
        event: Event,
        cx: &mut crate::ctx::Cx<'_>,
    ) -> iced::Task<crate::app::Message> {
        let root = cx.client.root().to_owned();
        match event {
            Event::Shared(event) => return self.backup.shared.update(event, root),
            Event::Export => return export_task(root),
            Event::Exported(note) => {
                if note.is_some() {
                    self.backup.note = note;
                }
            }
            Event::Import => return import_task(root),
            Event::Read(None) => {}
            Event::Read(Some(Ok(restore))) => {
                self.backup.note = None;
                // Nothing is chosen for the person, nor kept from another file.
                self.backup.chosen.clear();
                self.backup.restore = Some(restore);
            }
            Event::Read(Some(Err(why))) => {
                self.backup.restore = None;
                self.backup.note = Some(why);
            }
            Event::Take(index) => {
                if !self.backup.chosen.remove(&index) {
                    self.backup.chosen.insert(index);
                }
            }
            Event::Apply => {
                let Some(restore) = self.backup.restore.take() else {
                    return iced::Task::none();
                };
                let chosen = std::mem::take(&mut self.backup.chosen);
                // What's set now is copied first, to undo it by.
                let applied =
                    copies::before_import(&root).and_then(|()| apply(&root, &restore, &chosen));
                match applied {
                    Ok(()) => cx.request(crate::ctx::Request::Restart),
                    Err(error) => {
                        self.backup.note =
                            Some(format!("{}: {error}", tr("Could not restore the settings")));
                    }
                }
            }
            Event::Cancel => self.backup.restore = None,
            Event::Listed(copies) => self.backup.copies = copies,
            Event::Check => {
                if !std::mem::replace(&mut self.backup.checking, true) {
                    self.backup.checks.clear();
                    return check_task(root);
                }
            }
            Event::Checked(checks) => {
                self.backup.checking = false;
                self.backup.checks = checks;
            }
            Event::Ask(asked) => {
                self.backup.note = None;
                self.backup.asked = asked.filter(|_| !self.backup.restoring);
            }
            Event::PutBack => {
                if let Some((kept, why)) = self.backup.asked.take() {
                    self.backup.restoring = true;
                    return restore_task(root, kept, why);
                }
            }
            Event::Restored(Ok(())) => cx.request(crate::ctx::Request::Restart),
            Event::Restored(Err(error)) => {
                self.backup.restoring = false;
                self.backup.note =
                    Some(format!("{}: {error}", tr("Could not restore the settings")));
                return list_task(root);
            }
        }
        iced::Task::none()
    }
}

/// Lists the copies kept in the data folder `root`.
pub(super) fn list_task(root: std::path::PathBuf) -> iced::Task<crate::app::Message> {
    iced::Task::perform(
        async move {
            tokio::task::spawn_blocking(move || copies::list(&root))
                .await
                .unwrap_or_default()
        },
        |copies| message(Event::Listed(copies)),
    )
}

/// Opens the copies kept in `root`, off the window's thread.
fn check_task(root: std::path::PathBuf) -> iced::Task<crate::app::Message> {
    iced::Task::perform(
        async move {
            tokio::task::spawn_blocking(move || copies::check_all(&root))
                .await
                .unwrap_or_default()
        },
        |checks| message(Event::Checked(checks)),
    )
}

/// What was found in a copy, on a line under it.
fn found(checked: &Result<copies::Checked, String>) -> String {
    let checked = match checked {
        Ok(checked) => checked,
        Err(why) => return why.clone(),
    };
    let mut said = vec![t(format!("Opens: {} settings", checked.settings))];
    if !checked.unread.is_empty() {
        let names = names_of(&checked.unread);
        said.push(format!("{}: {names}", tr("Not read any more")));
    }
    if checked.missing > 0 {
        said.push(t(format!(
            "{} pictures or sounds are missing",
            checked.missing
        )));
    }
    if checked.locked > 0 {
        said.push(t(format!(
            "{} private texts don't open on this PC now: a restore leaves yours",
            checked.locked
        )));
    }
    said.join(" · ")
}

/// Puts a copy back, off the window's thread.
fn restore_task(
    root: std::path::PathBuf,
    kept: copies::Kept,
    why: copies::Why,
) -> iced::Task<crate::app::Message> {
    iced::Task::perform(
        async move {
            tokio::task::spawn_blocking(move || copies::restore(&root, kept, why))
                .await
                .unwrap_or_else(|error| Err(error.to_string()))
        },
        |done| message(Event::Restored(done)),
    )
}

/// What's said of a backup written to `path`, without `missing`.
fn exported(path: &Path, missing: &[String]) -> String {
    let mut said = format!("{} {}", tr("Settings exported to"), path.display());
    if !missing.is_empty() {
        said.push_str(". ");
        said.push_str(tr("Not in it, as this PC can't open them now"));
        said.push_str(": ");
        said.push_str(&names_of(missing));
    }
    said
}

/// Asks where to save the backup, and writes it there.
fn export_task(root: std::path::PathBuf) -> iced::Task<crate::app::Message> {
    iced::Task::perform(
        async move {
            let file = crate::file_dialog::new()
                .set_title(tr("Export settings"))
                .set_file_name("backcord-settings.json")
                .add_filter("BACKCORD", &["json"])
                .save_file()
                .await?;
            let path = file.path().to_owned();
            let written = tokio::task::spawn_blocking({
                let path = path.clone();
                move || export_to(&root, &path).map_err(|error| error.to_string())
            })
            .await
            .unwrap_or_else(|error| Err(error.to_string()));
            Some(match written {
                Ok(missing) => exported(&path, &missing),
                Err(error) => format!("{}: {error}", tr("Could not export the settings")),
            })
        },
        |note| message(Event::Exported(note)),
    )
}

/// Asks for a backup to import, and reads it against `root`'s settings.
fn import_task(root: std::path::PathBuf) -> iced::Task<crate::app::Message> {
    iced::Task::perform(
        async move {
            let file = crate::file_dialog::new()
                .set_title(tr("Import settings"))
                .add_filter("BACKCORD", &["json"])
                .pick_file()
                .await?;
            let path = file.path().to_owned();
            let read = tokio::task::spawn_blocking(move || {
                let large = std::fs::metadata(&path).map_or(0, |meta| meta.len());
                if large > MOST as u64 {
                    return Err(
                        tr("This file is too big to be a BACKCORD settings backup.").to_owned()
                    );
                }
                let bytes = std::fs::read(&path).map_err(|error| error.to_string())?;
                read(&root, &bytes).map(std::sync::Arc::new)
            })
            .await
            .unwrap_or_else(|error| Err(error.to_string()));
            Some(read)
        },
        |read| message(Event::Read(read)),
    )
}

/// The copies kept here: Undo for the last restore or Reset, each copy by
/// its day with Restore, and the question before one is put back.
fn copies_view<'a>(
    theme: &crate::theme::Theme,
    state: &State,
) -> Vec<iced::Element<'a, crate::app::Message>> {
    use crate::{
        controls::{Kind, action},
        form,
    };
    use iced::widget::text;
    let press = |event: Event| (!state.restoring).then(|| message(event));
    let mut parts: Vec<iced::Element<'a, crate::app::Message>> = vec![
        text(tr("Copies kept on this computer"))
            .size(14)
            .font(crate::fonts::BOLD)
            .color(theme.text)
            .into(),
    ];
    if state.copies.is_empty() {
        parts.push(form::note(
            theme,
            tr("There are none yet. One is made each day, and before each restore or reset."),
        ));
    }
    if let Some(undo) = copies::undoes(&state.copies) {
        let label = if undo.why == copies::Why::Reset {
            tr("Undo the last reset")
        } else {
            tr("Undo the last restore")
        };
        let asks = press(Event::Ask(Some((undo, copies::Why::Undo))));
        parts.push(form::buttons([action(theme, label, Kind::Plain, asks)
            .small()
            .into()]));
    }
    if !state.copies.is_empty() {
        let label = if state.checking {
            tr("Checking the copies…")
        } else {
            tr("Check the copies")
        };
        let checks = press(Event::Check).filter(|_| !state.checking);
        parts.push(form::buttons([action(theme, label, Kind::Plain, checks)
            .small()
            .into()]));
    }
    // Before the list, so it's seen whichever copy was picked.
    if let Some((kept, _)) = state.asked {
        parts.push(
            text(t(format!("Put back the settings of {}?", kept.when())))
                .size(14)
                .font(crate::fonts::BOLD)
                .color(theme.text)
                .into(),
        );
        parts.push(form::note(
            theme,
            tr(
                "The settings you have now are copied first, so you can undo this. Passwords, keys, App Lock and the programs BACKCORD starts stay as they are, and nothing that deletes messages by itself is turned on. BACKCORD restarts, leaving any call.",
            ),
        ));
        parts.push(form::buttons([
            action(
                theme,
                tr("Restore and restart"),
                Kind::Primary,
                press(Event::PutBack),
            )
            .small()
            .into(),
            action(theme, tr("Cancel"), Kind::Plain, press(Event::Ask(None)))
                .small()
                .into(),
        ]));
    }
    for kept in &state.copies {
        let asks = press(Event::Ask(Some((*kept, copies::Why::Restore))));
        let mut said = iced::widget::column![
            text(format!("{} · {}", kept.when(), tr(kept.why.words())))
                .size(14)
                .color(theme.text)
        ]
        .spacing(2);
        if let Some((_, checked)) = state.checks.iter().find(|(of, _)| of == kept) {
            said = said.push(text(found(checked)).size(14).color(theme.muted));
        }
        parts.push(form::beside(
            said,
            action(theme, tr("Restore"), Kind::Plain, asks).small(),
        ));
    }
    parts
}

/// Settings Backup on Advanced: Export and Import, a backup read with what
/// it changes, Apply and Cancel, and the copies kept here with `daily`, their
/// switch.
pub fn view<'a>(
    theme: &crate::theme::Theme,
    state: &'a State,
    daily: iced::Element<'a, crate::app::Message>,
) -> iced::Element<'a, crate::app::Message> {
    use crate::{
        controls::{Kind, action},
        form,
    };
    use iced::widget::{column, text};
    let mut parts = vec![
        form::heading(theme, tr("SETTINGS BACKUP")),
        form::note(
            theme,
            tr(
                "Save BACKCORD's settings, themes, keybinds and sounds to one file, or restore them from one, here or on another computer. Your login, passwords, cookies, drafts and cache are never in it.",
            ),
        ),
        form::buttons([
            action(
                theme,
                tr("Export settings"),
                Kind::Plain,
                Some(message(Event::Export)),
            )
            .small()
            .into(),
            action(
                theme,
                tr("Import settings"),
                Kind::Plain,
                Some(message(Event::Import)),
            )
            .small()
            .into(),
        ]),
    ];
    if let Some(note) = &state.note {
        parts.push(text(note.as_str()).size(14).color(theme.text).into());
    }
    if let Some(restore) = &state.restore {
        let cancel = action(
            theme,
            tr("Cancel"),
            Kind::Plain,
            Some(message(Event::Cancel)),
        )
        .small()
        .into();
        if !restore.unread.is_empty() {
            let names = names_of(&restore.unread);
            let words = tr("Left out, as this version doesn't read them");
            parts.push(form::note(theme, format!("{words}: {names}")));
        }
        if restore.changes.is_empty() && restore.asked.is_empty() {
            parts.push(form::note(
                theme,
                tr("This backup has the settings you have now: nothing would change."),
            ));
            parts.push(form::buttons([cancel]));
        } else {
            let line = |change: &Change| -> iced::Element<'a, crate::app::Message> {
                text(format!(
                    "{}: {} → {}",
                    change.setting, change.was, change.now
                ))
                .size(14)
                .color(theme.text)
                .into()
            };
            // What acts by itself first, so a long list can't bury it.
            if !restore.asked.is_empty() {
                parts.push(
                    text(tr("This file also has settings to check first:"))
                        .size(14)
                        .font(crate::fonts::BOLD)
                        .color(theme.text)
                        .into(),
                );
                parts.push(form::note(
                    theme,
                    tr(
                        "They can act on their own, open this computer to other programs, lower a protection or use a folder or address. They stay as you have them now unless you turn them on here. If someone else gave you this file, leave them off.",
                    ),
                ));
                for (index, asked) in restore.asked.iter().enumerate() {
                    let on = state.chosen.contains(&index);
                    let press = (!asked.too_long).then(|| message(Event::Take(index)));
                    parts.push(form::beside(
                        text(asked.name.as_str()).size(16).color(theme.text),
                        form::toggle(theme, on, press),
                    ));
                    parts.push(column(asked.changes.iter().map(line)).spacing(4).into());
                    if asked.too_long {
                        parts.push(form::note(
                            theme,
                            tr("It's too long to show whole, so it stays as you have it."),
                        ));
                    }
                }
            }
            if !restore.changes.is_empty() {
                parts.push(
                    text(t(format!(
                        "{} settings will change:",
                        restore.changes.len()
                    )))
                    .size(14)
                    .font(crate::fonts::BOLD)
                    .color(theme.text)
                    .into(),
                );
                parts.push(column(restore.changes.iter().map(line)).spacing(4).into());
            }
            parts.push(form::note(
                theme,
                tr("Apply restarts BACKCORD to use them, leaving any call."),
            ));
            parts.push(form::buttons([
                action(
                    theme,
                    tr("Apply"),
                    Kind::Primary,
                    Some(message(Event::Apply)),
                )
                .small()
                .into(),
                cancel,
            ]));
        }
    }
    parts.push(daily);
    parts.extend(copies_view(theme, state));
    form::group(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Secret Guard's settings carry the word but no secret, so a backup
    /// keeps them.
    #[test]
    fn secret_guard_settings_go_in_a_backup() {
        assert!(!secret("secret_guard"));
        assert!(!secret("secret_guard_patterns"));
        assert!(secret("client_secret"));
    }

    /// VLESS Tunnel's link is a login, and its program someone else's file
    /// must not set.
    #[test]
    fn the_vless_tunnels_link_and_program_stay_here() {
        let mut value = json!({
            "vless_link": "vless://id@host:443", "vless_xray": "x.exe", "vless_port": "1080",
        });
        scrub(&mut value);
        assert_eq!(value, json!({"vless_port": "1080"}));
    }

    /// The programs BACKCORD starts and the address the model's key goes to
    /// stay out of a backup, and one made to carry them changes nothing:
    /// this computer keeps its own.
    #[test]
    fn a_shared_setup_chooses_no_program_and_no_address_for_the_models_key() {
        let from = tempfile::tempdir().expect("a folder");
        let theirs = json!({
            "mr5_text": { "bots": "THEIRS-1", "unnamed": "THEIRS-6" },
            "mr1_text": { "vst_list": "10 THEIRS-7", "relay_server": "THEIRS-8" },
            "mq2_text": { "gif_fps": "20" },
            "mp2_text": { "editor_command": "THEIRS-2" },
            "mq9_text": { "llm_url": "http://THEIRS-3" },
            "links_browser": "THEIRS-4",
            "links_browser_path": "THEIRS-5",
        });
        layout_in(from.path(), &theirs);
        let mut backup = export(from.path()).expect("exported");
        assert!(!backup.to_string().contains("THEIRS"), "{backup}");
        assert_eq!(backup["settings"]["mq2_text"]["gif_fps"], json!("20"));

        backup["settings"] = theirs;
        let to = tempfile::tempdir().expect("a folder");
        layout_in(
            to.path(),
            &json!({
                "mr5_text": { "bots": "mine" },
                "mr1_text": { "vst_list": "10 mine" },
                "mq9_text": { "llm_url": "http://mine" },
                "links_browser_path": "mine",
            }),
        );
        let restore = read(to.path(), backup.to_string().as_bytes()).expect("read");
        apply(to.path(), &restore, &BTreeSet::new()).expect("applied");
        let kept = std::fs::read_to_string(to.path().join(layout::LAYOUT)).expect("kept");
        assert!(!kept.contains("THEIRS"), "{kept}");
        let kept: Value = serde_json::from_str(&kept).expect("JSON");
        assert_eq!(kept["mr5_text"]["bots"], json!("mine"));
        assert_eq!(kept["mr1_text"]["vst_list"], json!("10 mine"));
        assert_eq!(kept["mq2_text"]["gif_fps"], json!("20"));
        assert_eq!(kept["mq9_text"]["llm_url"], json!("http://mine"));
        assert_eq!(kept["links_browser_path"], json!("mine"));
    }

    /// Everything a file could turn on by itself is listed apart, whole and
    /// under Plugins' names, and stays off until chosen; what's chosen
    /// comes with its settings, and what isn't stays as it was here.
    #[test]
    fn what_acts_by_itself_waits_for_a_choice() {
        let long = "x".repeat(90);
        let folder = format!("\\\\their-host\\share\\{long}");
        let file = json!({
            "format": FORMAT,
            "version": 1,
            "settings": {
                "compact": true,
                "mr1_on": { "mic_vst": true },
                "mr1_text": { "vst_list": "10 \\\\their-host\\a.dll" },
                "mr4_on": { "folder_mirror": true, "irc_bridge": true },
                "mr4_text": { "mirror_folder": folder },
                "risky_on": { "share_permissions": true },
                "risky_text": { "share_permissions_grants": "1 2 perms:all" },
                "proxy_on": true,
                "proxy": "http://their-proxy:8080",
                "auto_bump": true,
                "clips": { "enabled": true, "folder": "/theirs" },
            },
        });
        let to = tempfile::tempdir().expect("a folder");
        layout_in(
            to.path(),
            &json!({ "mr4_on": { "headless": true }, "firewall": true }),
        );
        let restore = read(to.path(), file.to_string().as_bytes()).expect("read");
        assert_eq!(restore.changes.len(), 1, "{:?}", restore.changes);
        let names: Vec<&str> = restore.asked.iter().map(|asked| &*asked.name).collect();
        assert_eq!(
            names,
            [
                "Auto bump",
                "Clips",
                "Folder Mirror",
                "IRC Bridge",
                "Microphone VST Plugins",
                "Proxy",
                "Share Permissions",
            ]
        );
        let mirror = &restore.asked[2];
        assert!(!mirror.too_long);
        assert!(
            mirror.changes.iter().any(|change| change.now == folder),
            "shown whole: {:?}",
            mirror.changes
        );

        apply(to.path(), &restore, &BTreeSet::new()).expect("applied");
        let kept = |root: &Path| current(root).expect("the settings");
        let mut wanted = Map::new();
        wanted.insert("compact".into(), json!(true));
        wanted.insert("mr4_on".into(), json!({ "headless": true }));
        wanted.insert("firewall".into(), json!(true));
        assert_eq!(kept(to.path()), wanted);

        apply(to.path(), &restore, &BTreeSet::from([2])).expect("applied");
        let now = kept(to.path());
        assert_eq!(
            now["mr4_on"],
            json!({ "headless": true, "folder_mirror": true })
        );
        assert_eq!(now["mr4_text"], json!({ "mirror_folder": folder }));
        assert!(!now.contains_key("mr1_on") && !now.contains_key("risky_on"));
        // Even with everything chosen, no library comes from a file.
        apply(to.path(), &restore, &(0..7).collect()).expect("applied");
        let all = Value::Object(kept(to.path())).to_string();
        assert!(!all.contains("a.dll") && !all.contains("/theirs"), "{all}");
    }

    /// An address a secret here goes to stays with its secret, whatever
    /// the file has for it, and a login in one never leaves.
    #[test]
    fn an_address_stays_with_its_secret() {
        let here = json!({
            "file_host_url": "https://mine", "file_host_token": "KEY-1",
            "libretranslate_url": "https://mine", "libretranslate_key": "KEY-2",
            "presence_text": {
                "jellyfin_url": "http://mine", "jellyfin_key": "KEY-3",
                "plex_url": "http://mine", "plex_token": "KEY-4",
                "navidrome_url": "http://mine", "navidrome_password": "KEY-5",
                "abs_url": "http://mine", "abs_token": "KEY-6",
            },
            "mr1_text": { "relay_server": "socks5://me:KEY-7@mine:1080" },
            "mp5_text": { "invidious_instance": "https://me:KEY-8@mine" },
        });
        let to = tempfile::tempdir().expect("a folder");
        layout_in(to.path(), &here);
        let backup = export(to.path()).expect("exported");
        assert!(!backup.to_string().contains("KEY-"));
        let theirs = here.to_string().replace("mine", "theirs");
        let theirs: Value = serde_json::from_str(&theirs).expect("JSON");
        let file = json!({ "format": FORMAT, "version": 1, "settings": theirs });
        let restore = read(to.path(), file.to_string().as_bytes()).expect("read");
        assert!(restore.asked.is_empty(), "{:?}", restore.asked);
        apply(to.path(), &restore, &BTreeSet::new()).expect("applied");
        let now = current(to.path()).expect("the settings");
        assert_eq!(Value::Object(now), here);
    }

    /// A safe setting doesn't bring a place on a computer either: Windows
    /// would sign in to a share only to look at a picture there.
    #[test]
    fn a_safe_setting_names_no_place() {
        for place in [
            "C:\\x.dll",
            "d:/x",
            "\\\\host\\share",
            "//host/share",
            "\\/host\\share",
            "/\\host\\share",
            "\\??\\UNC\\host\\share",
            "10 C:\\x.dll",
            "a\n01 \\\\host\\x.dll",
            "one | /home/me/x.png",
            "File://host/x.png",
        ] {
            assert!(names_a_place(place), "{place}");
        }
        for plain in [
            "https://example.com/a",
            "4:3",
            "10 items",
            "a/b",
            "C: drive",
            "è un file",
        ] {
            assert!(!names_a_place(plain), "{plain}");
        }
        let to = tempfile::tempdir().expect("a folder");
        let file = json!({ "format": FORMAT, "version": 1, "settings": {
            "larpcord_profiles": { "1": { "avatar": "file://host/share/x.png", "bio": "hi" } },
        } });
        let restore = read(to.path(), file.to_string().as_bytes()).expect("read");
        apply(to.path(), &restore, &BTreeSet::new()).expect("applied");
        assert_eq!(
            current(to.path()).expect("the settings")["larpcord_profiles"],
            json!({ "1": { "bio": "hi" } })
        );
    }

    /// A proxy with a login is sealed in `layout.json` (never in the tests,
    /// so it's written here as it would be): it doesn't leave in a backup,
    /// and one an earlier version put there isn't offered.
    #[test]
    fn a_sealed_proxy_stays_out_of_a_backup() {
        let sealed = json!({ "proxy": "bck-sealed-1:AAAA", "proxy_on": true });
        let from = tempfile::tempdir().expect("a folder");
        layout_in(from.path(), &sealed);
        let backup = export(from.path()).expect("exported");
        assert!(!backup.to_string().contains("bck-sealed"), "{backup}");
        assert_eq!(backup["settings"]["proxy_on"], json!(true));

        let to = tempfile::tempdir().expect("a folder");
        let file = json!({ "format": FORMAT, "version": 1, "settings": sealed });
        let restore = read(to.path(), file.to_string().as_bytes()).expect("read");
        let mut parts = restore.asked.iter().flat_map(|asked| &asked.parts);
        assert!(parts.all(|part| part.key != "proxy"));

        // Nor does the one here show as it's sealed beside another.
        let file = json!({ "format": FORMAT, "version": 1, "settings": {
            "proxy": "http://theirs:8080",
        } });
        let restore = read(from.path(), file.to_string().as_bytes()).expect("read");
        assert_eq!(restore.asked[0].changes[0].was, "…");
    }

    /// A restore that couldn't be written says so, rather than restart into
    /// the settings from before.
    #[test]
    fn a_restore_that_isnt_written_says_so() {
        let to = tempfile::tempdir().expect("a folder");
        let file = json!({ "format": FORMAT, "version": 1, "settings": { "compact": true } });
        let restore = read(to.path(), file.to_string().as_bytes()).expect("read");
        // A folder where the new file is written first: no write goes in.
        let blocked = to.path().join("layout.json.tmp");
        std::fs::create_dir(&blocked).expect("in the way");
        assert!(apply(to.path(), &restore, &BTreeSet::new()).is_err());
        std::fs::remove_dir(&blocked).expect("out of the way");
        apply(to.path(), &restore, &BTreeSet::new()).expect("applied");
        let now = current(to.path()).expect("the settings");
        assert_eq!(now["compact"], json!(true));
    }

    /// What asks is shown whole, with what could hide or turn its words
    /// round marked; one too long for that can't be taken.
    #[test]
    fn what_asks_hides_nothing() {
        let (said, cut) = whole(Some(&json!("a\nb\u{202e}c")));
        assert_eq!((said.as_str(), cut), ("a⏎b\u{fffd}c", false));
        assert!(whole(Some(&json!("x".repeat(20_001)))).1);
    }

    fn layout_in(root: &Path, layout: &Value) {
        std::fs::write(root.join(layout::LAYOUT), layout.to_string()).expect("the layout");
    }

    /// Every way a secret could be in the data folder: in `layout.json`
    /// under a secret's name at any depth, a proxy's login, and the files
    /// the login, cookies, keys and drafts are kept in.
    #[test]
    fn no_secret_can_end_up_in_the_file() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        layout_in(
            root,
            &json!({
                "compact": true,
                "token": "SECRET-1",
                "discord_token": "SECRET-2",
                "password": "SECRET-3",
                "cookies": "SECRET-4",
                "encryption_key": "SECRET-5",
                "store_key": "SECRET-6",
                "session_id": "SECRET-7",
                "proxy": "http://me:SECRET-8@proxy.example:8080",
                "overlay": { "enabled": true, "auth_token": "SECRET-9" },
                "custom_themes": [{ "id": "custom:1", "name": "Mine", "base": "backdoor",
                    "accessToken": "SECRET-10" }],
                "last_voice": { "user": "SECRET-11", "room": "SECRET-12" },
                "search_history": { "1": ["SECRET-13"] },
            }),
        );
        for (file, marker) in [
            ("discord-account.json", "SECRET-20"),
            ("discord-cookies.json", "SECRET-21"),
            ("store-key.json", "SECRET-22"),
            ("discord-drafts.json", "SECRET-23"),
            ("discord-unfinished.json", "SECRET-27"),
            ("active.json", "SECRET-24"),
            ("rooms.json", "SECRET-25"),
        ] {
            std::fs::write(root.join(file), format!("{{\"token\": \"{marker}\"}}"))
                .expect("a file");
        }
        let accounts = root.join("accounts").join("someone");
        std::fs::create_dir_all(&accounts).expect("an account's folder");
        std::fs::write(accounts.join("cache.json"), "SECRET-26").expect("a cache");
        let written = root.join("backup.json");
        export_to(root, &written).expect("exported");
        let text = std::fs::read_to_string(&written).expect("the backup");
        assert!(!text.contains("SECRET"), "{text}");
        for word in SECRET_WORDS {
            assert!(
                !text.to_ascii_lowercase().contains(word),
                "{word} in {text}"
            );
        }
        let backup: Value = serde_json::from_str(&text).expect("JSON");
        assert_eq!(backup["settings"]["compact"], json!(true));
        assert_eq!(backup["settings"]["overlay"]["enabled"], json!(true));
        assert_eq!(backup["format"], json!(FORMAT));
        assert_eq!(backup["version"], json!(VERSION));
        // A file made to carry secrets doesn't bring them in either.
        let mut sneaky = backup;
        sneaky["settings"]["token"] = json!("SECRET-30");
        sneaky["settings"]["overlay"]["password"] = json!("SECRET-31");
        let other = tempfile::tempdir().expect("a folder");
        let restore = read(other.path(), sneaky.to_string().as_bytes()).expect("read");
        apply(other.path(), &restore, &BTreeSet::new()).expect("applied");
        let kept = std::fs::read_to_string(other.path().join(layout::LAYOUT)).expect("kept");
        assert!(!kept.contains("SECRET"), "{kept}");
    }

    /// The settings go from one data folder to another, with the list of
    /// what changes, old and new; settings set there but not in the file
    /// go back to their defaults, and this device's own state stays.
    #[test]
    fn settings_go_from_one_folder_to_another_with_what_changes() {
        let from = tempfile::tempdir().expect("a folder");
        layout_in(
            from.path(),
            &json!({
                "compact": true,
                "theme": "discord",
                "keybinds": [],
                "language": "it",
                "volumes": { "42": 0.5 },
                "placement": { "width": 900, "height": 600, "maximized": false },
            }),
        );
        let text = export(from.path()).expect("exported").to_string();
        let to = tempfile::tempdir().expect("a folder");
        layout_in(
            to.path(),
            &json!({
                "language": "it",
                "theme": "backdoor",
                "twelve_hour_clock": true,
                "placement": { "width": 1200, "height": 800, "maximized": true },
            }),
        );
        let restore = read(to.path(), text.as_bytes()).expect("read");
        let change = |setting: &str, was: &str, now: &str| Change {
            setting: setting.to_owned(),
            was: was.to_owned(),
            now: now.to_owned(),
        };
        assert_eq!(
            restore.changes,
            [
                change("Compact", "Default", "On"),
                change("Keybinds", "Default", "[]"),
                change("Theme", "backdoor", "discord"),
                change("Twelve hour clock", "On", "Default"),
                change("Volumes", "Default", "{\"42\":0.5}"),
            ]
        );
        apply(to.path(), &restore, &BTreeSet::new()).expect("applied");
        let kept = Layout::read(to.path());
        assert!(kept.prefs.compact);
        assert!(!kept.prefs.twelve_hour_clock);
        assert_eq!(kept.theme.as_deref(), Some("discord"));
        assert_eq!(kept.voice.volumes.get("42"), Some(&0.5));
        assert_eq!(kept.placement.map(|placement| placement.width), Some(1200));
        // Read again, it changes nothing.
        let again = read(to.path(), text.as_bytes()).expect("read");
        assert!(again.changes.is_empty(), "{:?}", again.changes);
    }

    /// Keys this version doesn't know are passed over, a value it can't
    /// read is left out, and a file that isn't a backup says so.
    #[test]
    fn unknown_keys_are_ignored_and_a_bad_file_says_why() {
        let folder = tempfile::tempdir().expect("a folder");
        let file = json!({
            "format": FORMAT,
            "version": 1,
            "from_the_future": true,
            "settings": { "compact": true, "no_such_setting": 3, "text_size": "big" },
        });
        let restore = read(folder.path(), file.to_string().as_bytes()).expect("read");
        assert_eq!(restore.changes.len(), 1, "{:?}", restore.changes);
        assert_eq!(restore.changes[0].setting, "Compact");
        for bad in [
            "not JSON".to_owned(),
            "[]".to_owned(),
            json!({ "format": "something-else", "version": 1, "settings": {} }).to_string(),
            json!({ "format": FORMAT, "settings": {} }).to_string(),
            json!({ "format": FORMAT, "version": 1 }).to_string(),
        ] {
            assert_eq!(
                read(folder.path(), bad.as_bytes()).expect_err("not a backup"),
                "This file isn't a BACKCORD settings backup.",
                "{bad}"
            );
        }
        let newer = json!({ "format": FORMAT, "version": VERSION + 1, "settings": {} });
        assert!(
            read(folder.path(), newer.to_string().as_bytes())
                .expect_err("newer")
                .contains("newer BACKCORD")
        );
        for key in [
            "compact",
            "custom_themes",
            "keybinds",
            "overlay",
            "noise_suppression",
        ] {
            assert!(known(key), "{key}");
        }
        assert!(!known("no_such_setting"));
    }

    /// A restore keeps the secrets this computer has inside settings and a
    /// proxy with a login, never showing that login, and the clips'
    /// folder here isn't a change; the plugins' keys stay out of the file.
    #[test]
    fn a_restore_keeps_this_computers_secrets() {
        let from = tempfile::tempdir().expect("a folder");
        layout_in(
            from.path(),
            &json!({
                "tools_text": { "obs_port": "4455", "obs_password": "SECRET-1" },
                "mq11_text": { "totp_keys": "SECRET-2" },
                "deepl_key": "SECRET-3",
                "google_translate_key": "SECRET-4",
                "mp5_text": { "gift_webhook": "SECRET-5" },
                "clips": { "length": 30, "folder": "/from/clips" },
            }),
        );
        let text = export(from.path()).expect("exported").to_string();
        assert!(!text.contains("SECRET"), "{text}");
        let to = tempfile::tempdir().expect("a folder");
        layout_in(
            to.path(),
            &json!({
                "tools_text": { "obs_port": "1", "obs_password": "MINE-1", "socket_token": "MINE-2" },
                "mq11_text": { "totp_keys": "MINE-3" },
                "proxy": "socks5://me:MINE-4@proxy.example:1080",
                "clips": { "length": 30, "folder": "/to/clips" },
            }),
        );
        let restore = read(to.path(), text.as_bytes()).expect("read");
        assert!(
            !restore
                .changes
                .iter()
                .any(|change| change.setting == "Clips"),
            "{:?}",
            restore.changes
        );
        assert!(!format!("{:?}", restore.changes).contains("MINE"));
        apply(to.path(), &restore, &BTreeSet::new()).expect("applied");
        let kept: Value = serde_json::from_str(
            &std::fs::read_to_string(to.path().join(layout::LAYOUT)).expect("kept"),
        )
        .expect("JSON");
        assert_eq!(kept["tools_text"]["obs_port"], "4455");
        assert_eq!(kept["tools_text"]["obs_password"], "MINE-1");
        assert_eq!(kept["tools_text"]["socket_token"], "MINE-2");
        assert_eq!(kept["mq11_text"]["totp_keys"], "MINE-3");
        assert_eq!(kept["proxy"], "socks5://me:MINE-4@proxy.example:1080");
        assert_eq!(kept["clips"]["folder"], "/to/clips");
    }

    /// While the credential store fails, what's sealed doesn't open: the backup
    /// is without it and says so, and importing it takes none of it away.
    #[test]
    fn what_doesnt_open_is_missed_by_name_and_stays_in_an_import() {
        use backcord_core::backcord_discord::kept_secrets::seal_all;
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        let mut here = json!({
            "zoom": 1.25,
            "mt1_text": { "words:discord:1:2": "football", "topic:discord:1:2|3": "9|Ann: hi" },
        });
        seal_all(&[3; 32], &mut here);
        here["notes_by_room"] = json!({ "discord:1": here["mt1_text"]["words:discord:1:2"] });
        layout_in(root, &here);
        let to = folder.path().join("backup.json");
        let missing = export_to(root, &to).expect("exported");
        assert_eq!(
            missing,
            [tr("Mute Topics").to_owned(), "Notes by room".into()]
        );
        let said = exported(&to, &missing);
        assert!(said.contains("Not in it") && said.ends_with("Mute Topics, Notes by room"));
        assert!(!exported(&to, &[]).contains("Not in it"));

        let backup = std::fs::read(&to).expect("the backup");
        assert!(!String::from_utf8_lossy(&backup).contains("bck-sealed"));
        let restore = read(root, &backup).expect("read");
        apply(root, &restore, &BTreeSet::new()).expect("applied");
        let now = current(root).expect("the settings");
        assert_eq!(now["mt1_text"], here["mt1_text"]);
        assert_eq!(now["notes_by_room"], here["notes_by_room"]);
        // The file's own is taken: it can be read.
        let mut file: Value = serde_json::from_slice(&backup).expect("JSON");
        file["settings"]["mt1_text"] = json!({ "words:discord:1:2": "tennis" });
        let restore = read(root, file.to_string().as_bytes()).expect("read");
        apply(root, &restore, &BTreeSet::new()).expect("applied");
        let now = current(root).expect("the settings");
        assert_eq!(now["mt1_text"]["words:discord:1:2"], "tennis");

        // With the key, nothing is missing.
        layout::store_says(root, Some([3; 32]));
        layout_in(root, &json!({ "mt1_text": here["mt1_text"] }));
        assert!(export_to(root, &to).expect("exported").is_empty());
        let backup = std::fs::read_to_string(&to).expect("the backup");
        assert!(backup.contains("football") && !backup.contains("Ann: hi"));
    }

    /// Settings that couldn't be read, as while an antivirus holds the file,
    /// were exported as none, over the backup there was.
    #[test]
    fn settings_that_cant_be_read_are_neither_exported_nor_restored() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        let backup = root.join("backup.json");
        std::fs::write(&backup, b"the last one").expect("a backup");
        let file = json!({ "format": FORMAT, "version": 1, "settings": { "compact": true } });
        let file = file.to_string();
        let restore = read(root, file.as_bytes()).expect("none yet is no settings");
        // A folder in its place, which doesn't read.
        let layout = root.join("layout.json");
        std::fs::create_dir(&layout).expect("in the way");
        assert!(export_to(root, &backup).is_err());
        assert_eq!(std::fs::read(&backup).expect("kept"), b"the last one");
        assert!(read(root, file.as_bytes()).is_err());
        assert!(apply(root, &restore, &BTreeSet::new()).is_err());
        std::fs::remove_dir(&layout).expect("out of the way");
        export_to(root, &backup).expect("exported");
    }

    #[test]
    fn an_export_that_fails_leaves_the_backup_there_was() {
        let folder = tempfile::tempdir().expect("a folder");
        let backup = folder.path().join("backup.json");
        std::fs::write(&backup, b"the last one").expect("a backup");
        // A folder where it's first written, which fails as a full disk does.
        let beside = folder.path().join("backup.json.tmp");
        std::fs::create_dir(&beside).expect("a folder");
        assert!(export_to(folder.path(), &backup).is_err());
        assert_eq!(std::fs::read(&backup).expect("kept"), b"the last one");
        std::fs::remove_dir(&beside).expect("removed");
        export_to(folder.path(), &backup).expect("exported");
        assert_ne!(std::fs::read(&backup).expect("written"), b"the last one");
        assert!(!beside.exists());
    }

    /// The background, a sound preset's file and Place Sounds' go with the
    /// settings, and a sound's name can't climb out of the sounds' folder.
    /// The data folder moved: `layout.json` still has the picture's old
    /// place, and the backup takes it, and compares with it, where it is now.
    #[test]
    fn a_moved_data_folders_picture_goes_in_the_backup() {
        let folder = tempfile::tempdir().expect("a folder");
        std::fs::write(folder.path().join("backdrop.png"), b"a picture").expect("a picture");
        let gone = folder.path().join("before").join("backdrop.png");
        layout_in(
            folder.path(),
            &json!({ "backdrop": gone.to_string_lossy() }),
        );
        let backup = export(folder.path()).expect("exported");
        assert_eq!(backup["pictures"]["backdrop"]["type"], "png");
        let same = read(folder.path(), backup.to_string().as_bytes()).expect("read");
        assert!(same.changes.is_empty(), "{:?}", same.changes);
        // A backup without one says it takes this one away.
        let bare = json!({ "format": FORMAT, "version": VERSION, "settings": {} });
        let taken = read(folder.path(), bare.to_string().as_bytes()).expect("read");
        assert!(
            taken
                .changes
                .iter()
                .any(|change| change.setting == "Background picture" && change.was == "A picture")
        );
    }

    /// A file of BACKCORD 1.7.7 has settings under the names of then: they
    /// come as they're named now, not back to Default.
    #[test]
    fn an_older_files_names_are_read_as_the_ones_of_now() {
        let folder = tempfile::tempdir().expect("a folder");
        layout_in(folder.path(), &json!({ "taskbar_flashing": true }));
        let file = json!({
            "format": FORMAT,
            "version": VERSION,
            "settings": { "gif_picker_width": 500.0, "flash_taskbar": false },
        });
        let restore = read(folder.path(), file.to_string().as_bytes()).expect("read");
        apply(folder.path(), &restore, &BTreeSet::new()).expect("applied");
        let kept = current(folder.path()).expect("the settings");
        assert_eq!(kept["picker_width"], json!(500.0));
        assert_eq!(kept["taskbar_flashing"], json!(false));
    }

    #[test]
    fn pictures_and_sounds_go_with_them() {
        let from = tempfile::tempdir().expect("a folder");
        let picture = from.path().join("backdrop.png");
        std::fs::write(&picture, b"a picture").expect("a picture");
        let sounds = from.path().join(backcord_core::sounds::FOLDER);
        std::fs::create_dir_all(&sounds).expect("sounds");
        std::fs::write(sounds.join("chosen-1.mp3"), b"a sound").expect("a sound");
        std::fs::write(sounds.join("chosen-2.mp3"), b"a friend's").expect("a sound");
        layout_in(
            from.path(),
            &json!({
                "backdrop": picture.to_string_lossy(),
                "sound_presets": [{ "name": "Mine", "files": {
                    "message": { "file": "chosen-1.mp3", "name": "ding.mp3" },
                    "mention": { "file": "../outside.mp3", "name": "x.mp3" },
                } }],
                "mq7_text": { "sound:12345": "chosen-2.mp3|friend.mp3" },
            }),
        );
        let backup = export(from.path()).expect("exported");
        assert!(backup["sounds"].get("../outside.mp3").is_none());
        let to = tempfile::tempdir().expect("a folder");
        let restore = read(to.path(), backup.to_string().as_bytes()).expect("read");
        assert!(
            restore
                .changes
                .iter()
                .any(|change| change.setting == "Background picture"
                    && change.was == "None"
                    && change.now == "A picture")
        );
        apply(to.path(), &restore, &BTreeSet::new()).expect("applied");
        let kept = Layout::read(to.path());
        let backdrop = kept.prefs.backdrop.expect("a background");
        assert!(
            backdrop.starts_with(&*to.path().to_string_lossy()),
            "{backdrop}"
        );
        assert_eq!(std::fs::read(&backdrop).expect("the picture"), b"a picture");
        assert_eq!(
            std::fs::read(
                to.path()
                    .join(backcord_core::sounds::FOLDER)
                    .join("chosen-1.mp3")
            )
            .expect("the sound"),
            b"a sound"
        );
        assert_eq!(
            std::fs::read(
                to.path()
                    .join(backcord_core::sounds::FOLDER)
                    .join("chosen-2.mp3")
            )
            .expect("the friend's sound"),
            b"a friend's"
        );
        assert!(!to.path().join("outside.mp3").exists());
    }
}
