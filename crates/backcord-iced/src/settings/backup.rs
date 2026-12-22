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
//! ([`secret`]), at any depth; nothing is read from the data folder's
//! other files, where the login, cookies, keys, drafts and caches are. A
//! key this version doesn't know, or can't read, is left out of both ways.
//! Restoring sets each setting the file has and puts back to its default
//! each one it doesn't, keeping the secrets this computer has in them and
//! a proxy with a login, writes `layout.json` and restarts BACKCORD, which
//! reads them all as it starts.

use std::path::Path;

use backcord_iced_kit::i18n::{t, tr};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::{
    backdrop,
    layout::{self, Layout},
};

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
    "open_folders",
    "collapsed",
    "last_voice",
    "channel_tabs",
    "placement",
    "channels",
    "reactions",
    "sticker_uses",
    "search_history",
    "ignored_devices",
    "stage_welcomed",
    "skipped_update",
    "dismissed_update",
    "announced_update",
    "auto_bump_last",
    // Turned off by a GPU that failed on this computer.
    "gpu_rendering",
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
];

/// The pictures a backup carries: their key in `layout.json` and their
/// file's name in the data folder, before its extension.
const PICTURES: [(&str, &str); 2] = [
    ("backdrop", backdrop::FILE),
    ("home_icon", backdrop::ICON_FILE),
];

/// Whether `name` is a secret's key: a backup never holds one.
pub fn secret(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    // Secret Guard's own switches and lists hold no secret.
    if name.starts_with("secret_guard") {
        return false;
    }
    SECRET_WORDS.iter().any(|word| name.contains(word))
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
        _ => value.clone(),
    }
}

/// `value` without any key named as a secret's, at any depth.
fn scrub(value: &mut Value) {
    match value {
        Value::Object(keys) => {
            keys.retain(|key, _| !secret(key));
            keys.values_mut().for_each(scrub);
        }
        Value::Array(items) => items.iter_mut().for_each(scrub),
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
    !LEFT_OUT.contains(&key) && !secret(key) && known(key)
}

/// A setting as a backup holds it, or none for one it can't: a proxy with
/// a login in it, the clips' folder, a path on this computer.
fn cleaned(key: &str, mut value: Value) -> Option<Value> {
    scrub(&mut value);
    match key {
        "proxy" if value.as_str().is_some_and(|proxy| proxy.contains('@')) => None,
        "clips" => {
            if let Some(clips) = value.as_object_mut() {
                clips.remove("folder");
            }
            Some(value)
        }
        _ => Some(value),
    }
}

/// `layout.json` as it is now, with the changes waiting written first.
fn current(root: &Path) -> Map<String, Value> {
    layout::flush(root);
    std::fs::read(root.join(layout::LAYOUT))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|value| match value {
            Value::Object(keys) => Some(keys),
            _ => None,
        })
        .unwrap_or_default()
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

/// The files the sound presets of `settings` play.
fn sound_files(settings: &Map<String, Value>) -> Vec<String> {
    let mut files: Vec<String> = settings
        .get("sound_presets")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|preset| preset.get("files")?.as_object())
        .flat_map(Map::values)
        .filter_map(|chosen| chosen.get("file")?.as_str())
        .filter(|file| plain_name(file))
        .map(str::to_owned)
        .collect();
    files.sort();
    files.dedup();
    files
}

/// The backup of the data folder `root`'s settings, as the file has it.
pub fn export(root: &Path) -> Value {
    let layout = current(root);
    let mut pictures = Map::new();
    for (key, _) in PICTURES {
        let picture = layout.get(key).and_then(Value::as_str).and_then(|file| {
            let path = Path::new(file);
            let extension = backdrop::picture_extension(path).ok()?;
            let bytes = std::fs::read(path).ok()?;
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
    json!({
        "format": FORMAT,
        "version": VERSION,
        "app": crate::build().version,
        "settings": settings,
        "pictures": pictures,
        "sounds": sounds,
    })
}

/// Writes the backup of `root`'s settings to `path`.
pub fn export_to(root: &Path, path: &Path) -> std::io::Result<()> {
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    serde_json::to_writer_pretty(file, &export(root)).map_err(std::io::Error::other)
}

/// A setting a restore changes: its name, as it is and as it would be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub setting: String,
    pub was: String,
    pub now: String,
}

/// A picture as a backup carries it: its extension and its bytes.
type Picture = (String, Vec<u8>);

/// A backup read and checked, with what restoring it changes.
#[derive(Clone, Debug, Default)]
pub struct Restore {
    /// The settings it sets.
    settings: Map<String, Value>,
    /// The settings set here that it puts back to their defaults.
    unset: Vec<String>,
    /// Each picture it sets, by its key: its extension and bytes, or none
    /// for one it takes away; those as they are here are left out.
    pictures: Vec<(&'static str, &'static str, Option<Picture>)>,
    /// The sound presets' files, by name.
    sounds: Vec<(String, Vec<u8>)>,
    /// What changes, by setting.
    pub changes: Vec<Change>,
}

/// Reads `bytes` as a backup of settings, for the data folder `root`;
/// why not, said for the person.
pub fn read(root: &Path, bytes: &[u8]) -> Result<Restore, String> {
    let not_one = || tr("This file isn't a BACKCORD settings backup.").to_owned();
    if bytes.len() > MOST {
        return Err(tr("This file is too big to be a BACKCORD settings backup.").to_owned());
    }
    let file: Value = serde_json::from_slice(bytes).map_err(|_| not_one())?;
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
    let Some(given) = file.get("settings").and_then(Value::as_object) else {
        return Err(not_one());
    };
    let here = current(root);
    let mut settings = Map::new();
    for (key, value) in given {
        if !setting(key) || !reads(key, value) {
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
        settings.insert(key.clone(), value);
    }
    // A setting a backup can't hold (a proxy with a login) stays as it is.
    let unset: Vec<String> = here
        .iter()
        .filter(|(key, value)| {
            setting(key) && !settings.contains_key(*key) && cleaned(key, (*value).clone()).is_some()
        })
        .map(|(key, _)| key.clone())
        .collect();
    let mut changes: Vec<Change> = settings
        .iter()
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
    let mut pictures = Vec::new();
    for (key, name) in PICTURES {
        let given = file
            .get("pictures")
            .and_then(|pictures| pictures.get(key))
            .and_then(picture);
        let had = here
            .get(key)
            .and_then(Value::as_str)
            .and_then(|path| std::fs::read(path).ok());
        if given.as_ref().map(|(_, bytes)| bytes) == had.as_ref() {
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
    })
}

/// A picture as a backup carries it: its extension and bytes, if it's one
/// BACKCORD reads and not too big.
fn picture(item: &Value) -> Option<Picture> {
    let extension = item.get("type")?.as_str()?.to_ascii_lowercase();
    backdrop::picture_extension(Path::new(&format!("x.{extension}"))).ok()?;
    let bytes = backdrop::unbase64(item.get("data")?.as_str()?)?;
    (bytes.len() as u64 <= backdrop::MOST_PICTURE).then_some((extension, bytes))
}

/// Restores `restore` in the data folder `root`: the files first, then
/// `layout.json`, written at once, keeping the secrets it has now.
pub fn apply(root: &Path, restore: &Restore) -> Result<(), String> {
    if !restore.sounds.is_empty() {
        let folder = root.join(backcord_core::sounds::FOLDER);
        std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
        for (name, bytes) in &restore.sounds {
            std::fs::write(folder.join(name), bytes).map_err(|error| error.to_string())?;
        }
    }
    for (key, name, given) in &restore.pictures {
        match given {
            Some((extension, bytes)) => {
                let target = backdrop::clear_as(root, name, extension);
                std::fs::write(&target, bytes).map_err(|error| error.to_string())?;
                layout::store(root, key, target.to_string_lossy());
            }
            None => layout::forget(root, key),
        }
    }
    let here = current(root);
    for (key, value) in &restore.settings {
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
    layout::flush(root);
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

/// Settings Backup's state while Settings show: how the last export or
/// import went, and a backup read, waiting for Apply or Cancel.
#[derive(Default)]
pub struct State {
    pub note: Option<String>,
    pub restore: Option<std::sync::Arc<Restore>>,
}

/// What's done in Settings Backup.
#[derive(Clone, Debug)]
pub enum Event {
    /// Export settings: where to, then the file written.
    Export,
    Exported(Option<String>),
    /// Import settings: which file, then it read (none: nothing chosen).
    Import,
    Read(Option<Result<std::sync::Arc<Restore>, String>>),
    Apply,
    Cancel,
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
                self.backup.restore = Some(restore);
            }
            Event::Read(Some(Err(why))) => {
                self.backup.restore = None;
                self.backup.note = Some(why);
            }
            Event::Apply => {
                let Some(restore) = self.backup.restore.take() else {
                    return iced::Task::none();
                };
                match apply(&root, &restore) {
                    Ok(()) => cx.request(crate::ctx::Request::Restart),
                    Err(error) => {
                        self.backup.note =
                            Some(format!("{}: {error}", tr("Could not restore the settings")));
                    }
                }
            }
            Event::Cancel => self.backup.restore = None,
        }
        iced::Task::none()
    }
}

/// Asks where to save the backup, and writes it there.
fn export_task(root: std::path::PathBuf) -> iced::Task<crate::app::Message> {
    iced::Task::perform(
        async move {
            let file = rfd::AsyncFileDialog::new()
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
                Ok(()) => format!("{} {}", tr("Settings exported to"), path.display()),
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
            let file = rfd::AsyncFileDialog::new()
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

/// Settings Backup on Advanced: Export and Import, and a backup read with
/// what it changes, Apply and Cancel.
pub fn view<'a>(
    theme: &crate::theme::Theme,
    state: &'a State,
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
        if restore.changes.is_empty() {
            parts.push(form::note(
                theme,
                tr("This backup has the settings you have now: nothing would change."),
            ));
            parts.push(form::buttons([cancel]));
        } else {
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
            let rows = restore.changes.iter().map(|change| {
                text(format!(
                    "{}: {} → {}",
                    change.setting, change.was, change.now
                ))
                .size(14)
                .color(theme.text)
                .into()
            });
            parts.push(column(rows).spacing(4).into());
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
        apply(other.path(), &restore).expect("applied");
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
        let text = export(from.path()).to_string();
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
        apply(to.path(), &restore).expect("applied");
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
        let text = export(from.path()).to_string();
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
        apply(to.path(), &restore).expect("applied");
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

    /// The background and a sound preset's file go with the settings, and
    /// a sound's name can't climb out of the sounds' folder.
    #[test]
    fn pictures_and_sounds_go_with_them() {
        let from = tempfile::tempdir().expect("a folder");
        let picture = from.path().join("backdrop.png");
        std::fs::write(&picture, b"a picture").expect("a picture");
        let sounds = from.path().join(backcord_core::sounds::FOLDER);
        std::fs::create_dir_all(&sounds).expect("sounds");
        std::fs::write(sounds.join("chosen-1.mp3"), b"a sound").expect("a sound");
        layout_in(
            from.path(),
            &json!({
                "backdrop": picture.to_string_lossy(),
                "sound_presets": [{ "name": "Mine", "files": {
                    "message": { "file": "chosen-1.mp3", "name": "ding.mp3" },
                    "mention": { "file": "../outside.mp3", "name": "x.mp3" },
                } }],
            }),
        );
        let backup = export(from.path());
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
        apply(to.path(), &restore).expect("applied");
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
        assert!(!to.path().join("outside.mp3").exists());
    }
}
