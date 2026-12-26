//! The copies of the settings BACKCORD keeps by itself in the data folder
//! ([`FOLDER`]): one a day, and one before a restore or a section's Reset, so
//! either can be undone. Settings Backup lists them.
//!
//! A copy is a file named after when and why it was made, with the settings
//! of `layout.json`. It may be read by whoever reads the folder, so it holds no
//! secret ([`super::secret`]), nothing sealed, no address with a login in it and
//! nothing of App Lock; it says where one was ([`Contents::held`]), and there a
//! restore leaves what is set now. The same is taken out of a copy as it's
//! read, so one written by hand can't bring any. The pictures, icons and
//! sounds the settings name are kept once beside the copies ([`FILES`]).
//!
//! A restore never turns on what deletes messages by itself: it could delete
//! what was written since.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
    thread::JoinHandle,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use backcord_core::{
    app_lock_file,
    backcord_discord::kept_secrets::{self, is_sealed},
    layout_file,
};
use backcord_iced_kit::i18n::tr;
use serde_json::{Map, Value, json};

use super::rules::{self, Rule};
use crate::{backdrop, layout};

/// The copies' folder, in the data folder.
pub const FOLDER: &str = "settings-copies";
/// The pictures, icons and sounds the copies name, in their folder.
const FILES: &str = "files";
const FORMAT: &str = "backcord-settings-copy";
const VERSION: u64 = 1;
/// How many are kept of the daily ones, and as many of the others.
const KEPT: usize = 7;
/// How long after a start the day's is made, out of the start's way.
const AFTER_START: Duration = Duration::from_secs(30);

/// Why a copy was made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    Daily,
    Restore,
    Reset,
    Undo,
}

impl Why {
    const ALL: [Self; 4] = [Self::Daily, Self::Restore, Self::Reset, Self::Undo];

    /// As the file's name has it.
    fn key(self) -> &'static str {
        match self {
            Self::Daily => "daily",
            Self::Restore => "restore",
            Self::Reset => "reset",
            Self::Undo => "undo",
        }
    }

    /// As the list says it.
    pub fn words(self) -> &'static str {
        match self {
            Self::Daily => "Daily copy",
            Self::Restore => "Before a restore",
            Self::Reset => "Before a reset",
            Self::Undo => "Before an undo",
        }
    }
}

/// A copy in the folder, as its name tells it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Kept {
    /// When it was made, in Unix milliseconds.
    pub at: u64,
    pub why: Why,
}

impl Kept {
    fn name(self) -> String {
        format!("{}-{}.json", self.at, self.why.key())
    }

    fn named(name: &str) -> Option<Self> {
        let (at, why) = name.strip_suffix(".json")?.split_once('-')?;
        Some(Self {
            at: at.parse().ok()?,
            why: Why::ALL.into_iter().find(|one| one.key() == why)?,
        })
    }

    fn local(self) -> Option<chrono::DateTime<chrono::Local>> {
        let at = i64::try_from(self.at).ok()?;
        Some(chrono::DateTime::from_timestamp_millis(at)?.with_timezone(&chrono::Local))
    }

    /// The day and the time it was made, here.
    pub fn when(self) -> String {
        self.local()
            .map(|at| at.format("%d/%m/%Y %H:%M").to_string())
            .unwrap_or_default()
    }
}

/// `root`'s copies, the newest first.
pub fn list(root: &Path) -> Vec<Kept> {
    let mut copies: Vec<Kept> = std::fs::read_dir(root.join(FOLDER))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| Kept::named(entry.file_name().to_str()?))
        .collect();
    copies.sort_by_key(|kept| std::cmp::Reverse(kept.at));
    copies
}

/// The copy that undoes the last restore or reset; none once that was
/// undone.
pub fn undoes(copies: &[Kept]) -> Option<Kept> {
    copies
        .iter()
        .copied()
        .find(|kept| kept.why != Why::Daily)
        .filter(|kept| kept.why != Why::Undo)
}

/// A key of `layout.json`, then those in it.
type Place = Vec<String>;

/// What a copy's file has.
#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Contents {
    format: String,
    version: u64,
    app: String,
    settings: Map<String, Value>,
    /// Where there was what a copy can't hold.
    held: Vec<Place>,
    /// The files the settings name, by their place (`backdrop`,
    /// `sounds/ring.mp3`), and theirs in [`FILES`].
    files: BTreeMap<String, String>,
}

/// Held by the one making, restoring or clearing copies.
static COPYING: Mutex<()> = Mutex::new(());

fn copying() -> MutexGuard<'static, ()> {
    COPYING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether `key` of `layout.json` is in no copy, and stays as it is in a
/// restore.
fn stays(key: &str) -> bool {
    super::LEFT_OUT.contains(&key)
        || app_lock_file::KEYS.contains(&key)
        || super::secret(key)
        || (!rules::family(key) && rules::rule(key, None) == Rule::Here)
}

/// As [`stays`], for a key at any depth.
fn stays_at(place: &[String]) -> bool {
    match place {
        [key] => stays(key),
        [key, inner] if rules::family(key) => rules::rule(key, Some(inner)) == Rule::Here,
        _ => place.last().is_some_and(|key| super::secret(key)),
    }
}

/// Whether `value`, kept under `name`, holds what a copy mustn't.
fn holds_secret(name: &str, value: &Value, writing: bool) -> bool {
    match value {
        Value::String(words) => {
            is_sealed(words)
                || (!writing && super::has_login(words))
                // Without its scheme too, as Voice Relay's server.
                || (matches!(name, "proxy" | "relay_server") && words.contains('@'))
        }
        Value::Array(items) => items.iter().any(|item| holds_secret(name, item, writing)),
        Value::Object(keys) => keys
            .iter()
            .any(|(key, value)| super::secret(key) || holds_secret(key, value, writing)),
        _ => false,
    }
}

/// [`holds_secret`] of what's at `place`.
fn secret_at(place: &[String], value: &Value) -> bool {
    let writing = place
        .iter()
        .any(|key| super::WRITING.contains(&key.as_str()));
    holds_secret(place.last().map_or("", String::as_str), value, writing)
}

/// `value`, at `place`, as a copy holds it; what it can't hold is left out
/// and its place added to `held`.
fn stripped(value: &Value, place: &mut Place, held: &mut Vec<Place>) -> Option<Value> {
    if let Value::Object(keys) = value {
        let mut kept = Map::new();
        for (key, inner) in keys {
            place.push(key.clone());
            if !stays_at(place)
                && let Some(inner) = stripped(inner, place, held)
            {
                kept.insert(key.clone(), inner);
            }
            place.pop();
        }
        return Some(Value::Object(kept));
    }
    if secret_at(place, value) {
        held.push(place.clone());
        return None;
    }
    Some(value.clone())
}

/// The settings of `layout` as a copy holds them, and where one can't.
fn settings_of(layout: &Map<String, Value>) -> (Map<String, Value>, Vec<Place>) {
    let mut held = Vec::new();
    let settings = layout
        .iter()
        .filter(|(key, _)| !stays(key))
        .filter_map(|(key, value)| {
            let value = stripped(value, &mut vec![key.clone()], &mut held)?;
            Some((key.clone(), value))
        })
        .collect();
    (settings, held)
}

/// What a restore puts at `place`: the copy's, but where a copy can't tell
/// what was there or what's there now is a secret's, which stays.
fn merged(
    then: Option<&Value>,
    now: Option<&Value>,
    place: &mut Place,
    held: &[Place],
) -> Option<Value> {
    if stays_at(place) || held.contains(place) {
        return now.cloned();
    }
    let maps = match (then, now) {
        (Some(then), _) => then.is_object(),
        (None, now) => now.is_some_and(Value::is_object),
    };
    if !maps {
        return match now {
            Some(now) if secret_at(place, now) => Some(now.clone()),
            _ => then.cloned(),
        };
    }
    let (theirs, ours) = (
        then.and_then(Value::as_object),
        now.and_then(Value::as_object),
    );
    let names: BTreeSet<&String> = theirs
        .into_iter()
        .chain(ours)
        .flat_map(|keys| keys.keys())
        .collect();
    let mut keys = Map::new();
    for name in names {
        place.push(name.clone());
        let value = merged(
            theirs.and_then(|keys| keys.get(name)),
            ours.and_then(|keys| keys.get(name)),
            place,
            held,
        );
        place.pop();
        if let Some(value) = value {
            keys.insert(name.clone(), value);
        }
    }
    (then.is_some() || !keys.is_empty()).then_some(Value::Object(keys))
}

/// Settings by key, none for one put back to its default.
type Wanted = BTreeMap<String, Option<Value>>;

/// Leaves off in `wanted` what deletes messages by itself and is off `here`,
/// and as it is what's on: what was sent since must not go.
fn deletes_nothing_more(wanted: &mut Wanted, here: &Map<String, Value>) {
    let as_now = |wanted: &mut Wanted, key: &str| {
        if wanted.contains_key(key) {
            wanted.insert(key.to_owned(), here.get(key).cloned());
        }
    };
    for (on, after) in [
        ("auto_delete", "auto_delete_after"),
        ("timed_messages", "timed_after"),
    ] {
        if matches!(wanted.get(on), Some(Some(Value::Bool(true)))) {
            as_now(wanted, on);
            as_now(wanted, after);
        }
    }
    // Solo media and Solo testo: only what runs now goes on, in the chats
    // the copy has too.
    as_now(wanted, "auto_purge_text");
    if let Some(Some(Value::Object(switches))) = wanted.get_mut("auto_purge_on") {
        let now = here.get("auto_purge_on").and_then(Value::as_object);
        for (key, on) in switches.iter_mut() {
            if now.and_then(|now| now.get(key)) != Some(&json!(true)) {
                *on = json!(false);
            }
        }
    }
    if let Some(chats) = wanted.get_mut("auto_purges") {
        let then = chats
            .as_ref()
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let same = |one: &Value, other: &Value| {
            ["room", "user", "mode"]
                .into_iter()
                .all(|key| one.get(key) == other.get(key))
        };
        *chats = here
            .get("auto_purges")
            .and_then(Value::as_array)
            .map(|now| {
                now.iter()
                    .filter(|chat| then.iter().any(|then| same(then, chat)))
                    .cloned()
                    .collect()
            })
            .map(Value::Array);
    }
}

/// A file the settings name, for a copy.
struct Source {
    /// Its place, as in [`Contents::files`].
    place: String,
    /// Its name in [`FILES`].
    kept: String,
    /// Opened already, as a Reset deletes it next; none when it's kept.
    from: Option<File>,
    modified: SystemTime,
}

/// The files a layout names, and the pictures among them no copy can have.
#[derive(Default)]
struct Files {
    sources: Vec<Source>,
    held: Vec<Place>,
}

/// The name in [`FILES`] of the file `path` as it is now, and when it was
/// changed; none for one that isn't there or is larger than `most`.
fn kept_as(path: &Path, most: u64) -> Option<(String, SystemTime)> {
    let name = path.file_name()?.to_str()?;
    let about = std::fs::metadata(path).ok()?;
    if !super::plain_name(name) || !about.is_file() || about.len() > most {
        return None;
    }
    let modified = about.modified().ok()?;
    let at = modified.duration_since(UNIX_EPOCH).ok()?.as_millis();
    Some((format!("{}-{at}-{name}", about.len()), modified))
}

/// Where the picture kept under `key` is: in the data folder, though that
/// moved since.
pub(super) fn picture(root: &Path, layout: &Map<String, Value>, key: &str) -> Option<PathBuf> {
    let path = Path::new(layout.get(key)?.as_str()?);
    let here = root.join(path.file_name()?);
    Some(if here.is_file() {
        here
    } else {
        path.to_owned()
    })
}

fn files_of(root: &Path, layout: &Map<String, Value>) -> Files {
    let mut files = Files::default();
    let mut add = |place: String, path: &Path, most: u64| {
        let Some((kept, modified)) = kept_as(path, most) else {
            return false;
        };
        let from = if root.join(FOLDER).join(FILES).join(&kept).is_file() {
            None
        } else {
            match File::open(path) {
                Ok(file) => Some(file),
                Err(_) => return false,
            }
        };
        files.sources.push(Source {
            place,
            kept,
            from,
            modified,
        });
        true
    };
    let mut held = Vec::new();
    for (key, _) in super::PICTURES {
        if let Some(path) = picture(root, layout, key)
            && !(backdrop::background_extension(&path).is_ok()
                && add(key.to_owned(), &path, backdrop::MOST_PICTURE))
        {
            held.push(vec![key.to_owned()]);
        }
    }
    let sounds = root.join(backcord_core::sounds::FOLDER);
    for name in super::sound_files(layout) {
        add(
            format!("sounds/{name}"),
            &sounds.join(&name),
            backcord_core::sounds::LARGEST_FILE as u64,
        );
    }
    let icons = root.join(crate::icon_skins::FOLDER);
    let named = layout.get("custom_icons").and_then(Value::as_object);
    for name in named.into_iter().flat_map(Map::values) {
        if let Some(name) = name.as_str().filter(|name| super::plain_name(name)) {
            add(
                format!("icons/{name}"),
                &icons.join(name),
                backdrop::MOST_PICTURE,
            );
        }
    }
    files.held = held;
    files
}

/// Puts `source` in `folder`, whole or not at all.
fn keep_file(folder: &Path, source: Source) -> io::Result<()> {
    let target = folder.join(&source.kept);
    let Some(mut from) = source.from.filter(|_| !target.is_file()) else {
        return Ok(());
    };
    std::fs::create_dir_all(folder)?;
    let beside = folder.join(format!("{}.tmp", source.kept));
    let kept = File::create(&beside)
        .and_then(|mut to| {
            io::copy(&mut from, &mut to)?;
            // By which it's known again once restored.
            to.set_modified(source.modified)?;
            to.sync_all()
        })
        .and_then(|()| std::fs::rename(&beside, target));
    if let Err(error) = &kept {
        // Up to a background's size, on a disk that may be full.
        std::fs::remove_file(&beside).ok();
        backcord_core::backcord_discord::kept_file::note(&beside, error);
    }
    kept
}

/// Keeps a copy of `layout`, of `root`, and lets go the oldest but `spare`. A
/// day's or a reset's like the last one isn't kept twice. With [`copying`].
fn keep(
    root: &Path,
    layout: Map<String, Value>,
    files: Files,
    why: Why,
    spare: Option<Kept>,
) -> io::Result<Contents> {
    // A folder gone since isn't made again.
    if !root.is_dir() {
        return Err(io::ErrorKind::NotFound.into());
    }
    let mut layout = Value::Object(layout);
    // By its name each secret is left out; sealed, one is known anywhere.
    if !cfg!(test) {
        kept_secrets::seal(&mut layout);
    }
    let (settings, mut held) = settings_of(layout.as_object().unwrap_or(&Map::new()));
    held.extend(files.held);
    let contents = Contents {
        format: FORMAT.to_owned(),
        version: VERSION,
        app: crate::build().version,
        settings,
        held,
        files: files
            .sources
            .iter()
            .map(|source| (source.place.clone(), source.kept.clone()))
            .collect(),
    };
    let copies = list(root);
    let last = copies
        .first()
        .filter(|last| why == Why::Daily || (why == Why::Reset && last.why == why));
    if let Some(last) = last.and_then(|last| read(root, *last).ok())
        && last.settings == contents.settings
        && last.held == contents.held
        && last.files == contents.files
    {
        return Ok(contents);
    }
    let folder = root.join(FOLDER);
    for source in files.sources {
        keep_file(&folder.join(FILES), source)?;
    }
    // Never two of one name, nor one before the last, though the clock was
    // turned back.
    let newest = copies.first().map_or(0, |last| last.at + 1);
    let made = Kept {
        at: backcord_core::clock::now_ms().max(newest),
        why,
    };
    layout_file::write_as(&folder, &made.name(), &serde_json::to_vec(&contents)?)?;
    clear_old(root, spare);
    Ok(contents)
}

/// Lets the oldest copies go but `spare`, and the files no copy names.
fn clear_old(root: &Path, spare: Option<Kept>) {
    let folder = root.join(FOLDER);
    let (daily, others): (Vec<Kept>, Vec<Kept>) = list(root)
        .into_iter()
        .partition(|kept| kept.why == Why::Daily);
    let mut cleared = false;
    for kept in daily.iter().skip(KEPT).chain(others.iter().skip(KEPT)) {
        if Some(*kept) == spare {
            continue;
        }
        match std::fs::remove_file(folder.join(kept.name())) {
            Ok(()) => cleared = true,
            Err(error) => tracing::warn!(%error, "could not remove an old copy of the settings"),
        }
    }
    if !cleared {
        return;
    }
    let mut named = BTreeSet::new();
    for kept in list(root) {
        // One that doesn't read may name any.
        let Ok(contents) = read(root, kept) else {
            return;
        };
        named.extend(contents.files.into_values());
    }
    for entry in std::fs::read_dir(folder.join(FILES))
        .into_iter()
        .flatten()
        .flatten()
    {
        let used = entry
            .file_name()
            .to_str()
            .is_some_and(|name| named.contains(name));
        if !used && let Err(error) = std::fs::remove_file(entry.path()) {
            tracing::debug!(%error, "could not remove a file of an old copy");
        }
    }
}

/// The copy `kept`, with nothing a copy mustn't hold; why not, said for the
/// person.
fn read(root: &Path, kept: Kept) -> Result<Contents, String> {
    let unread = || tr("This copy can't be read.").to_owned();
    let path = root.join(FOLDER).join(kept.name());
    let large = std::fs::metadata(&path).map_err(|_| unread())?.len() > super::MOST as u64;
    if large {
        return Err(unread());
    }
    let bytes = std::fs::read(&path).map_err(|_| unread())?;
    let mut contents: Contents = serde_json::from_slice(&bytes).map_err(|_| unread())?;
    if contents.format != FORMAT {
        return Err(unread());
    }
    if contents.version > VERSION {
        return Err(
            tr("This backup was made by a newer BACKCORD. Update BACKCORD to restore it.")
                .to_owned(),
        );
    }
    let (settings, held) = settings_of(&contents.settings);
    contents.settings = settings;
    contents.held.extend(held);
    Ok(contents)
}

/// Why nothing is restored when what's set now can't be copied first.
fn not_copied(error: &io::Error) -> String {
    tracing::warn!(%error, "could not copy the settings");
    tr("The settings you have now couldn't be copied, so nothing was changed.").to_owned()
}

/// Keeps a copy of `root`'s settings before a file's are applied; unless it
/// could, nothing should be.
pub(super) fn before_import(root: &Path) -> Result<(), String> {
    // A chat window (Pop Out Chat) writes no settings: nothing would change.
    if crate::chatwin::is_child() {
        return Err(tr("Restore the settings from BACKCORD's main window.").to_owned());
    }
    let _copying = copying();
    let here = super::current(root).map_err(|error| error.to_string())?;
    let files = files_of(root, &here);
    keep(root, here, files, Why::Restore, None)
        .map(drop)
        .map_err(|error| not_copied(&error))
}

/// Puts back `root`'s settings as the copy `kept` has them, once those it has
/// now are copied, as `why`. BACKCORD must start again after it.
pub fn restore(root: &Path, kept: Kept, why: Why) -> Result<(), String> {
    // A chat window (Pop Out Chat) leaves the file to the main window.
    if crate::chatwin::is_child() {
        return Err(tr("Restore the settings from BACKCORD's main window.").to_owned());
    }
    let _copying = copying();
    let copy = read(root, kept)?;
    let here = super::current(root).map_err(|error| error.to_string())?;
    let before = keep(root, here.clone(), files_of(root, &here), why, Some(kept))
        .map_err(|error| not_copied(&error))?;

    let names: BTreeSet<&String> = copy
        .settings
        .keys()
        .chain(here.keys())
        .filter(|key| !stays(key))
        .collect();
    let mut wanted: Wanted = names
        .into_iter()
        .map(|key| {
            let (then, now) = (copy.settings.get(key), here.get(key));
            let value = merged(then, now, &mut vec![key.clone()], &copy.held);
            (key.clone(), value)
        })
        // One this version doesn't read stays as it is.
        .filter(|(key, value)| value.as_ref().is_none_or(|value| super::reads(key, value)))
        .collect();
    deletes_nothing_more(&mut wanted, &here);

    let files = root.join(FOLDER).join(FILES);
    for (place, kept) in &copy.files {
        let folder = match place.split_once('/') {
            Some(("sounds", _)) => backcord_core::sounds::FOLDER,
            Some(("icons", _)) => crate::icon_skins::FOLDER,
            _ => continue,
        };
        let name = place.split_once('/').map_or("", |(_, name)| name);
        if super::plain_name(name) && super::plain_name(kept) {
            put_back(&files.join(kept), &root.join(folder), name)?;
        }
    }
    for (key, name) in super::PICTURES {
        // One no copy can have, then or now, stays.
        let held = |held: &[Place]| held.iter().any(|place| place.as_slice() == [key]);
        if held(&copy.held) || held(&before.held) {
            continue;
        }
        let (then, now) = (copy.files.get(key), before.files.get(key));
        if then == now {
            continue;
        }
        let Some(kept) = then else {
            layout::forget(root, key);
            continue;
        };
        if !super::plain_name(kept) {
            continue;
        }
        let path = files.join(kept);
        let Ok(extension) = backdrop::background_extension(&path) else {
            continue;
        };
        match std::fs::read(&path) {
            Ok(bytes) => {
                let target = backdrop::put_as(root, name, &extension, &bytes)?;
                layout::store(root, key, target);
            }
            Err(error) => tracing::warn!(%error, "a picture of a copy is gone; it stays as it is"),
        }
    }
    // In Safe Mode too: the switches it holds are restored as the others.
    layout::sysplus_unheld(|| {
        for (key, value) in &wanted {
            if here.get(key) == value.as_ref() {
                continue;
            }
            match value {
                Some(value) => layout::store(root, key, value),
                None => layout::forget(root, key),
            }
        }
    });
    if !layout::flush(root) {
        return Err(tr(
            "BACKCORD couldn't write its settings file yet. Check that the disk has room: it tries again by itself, so the change may still come.",
        )
        .to_owned());
    }
    Ok(())
}

/// Puts the kept file `from` in `folder` as `name`, unless it's there as it
/// was; one that's gone leaves what is there.
fn put_back(from: &Path, folder: &Path, name: &str) -> Result<(), String> {
    let target = folder.join(name);
    let there = kept_as(&target, u64::MAX).map(|(kept, _)| kept);
    if !from.is_file() || there.as_deref() == from.file_name().and_then(|name| name.to_str()) {
        return Ok(());
    }
    let beside = folder.join(format!("{name}.tmp"));
    std::fs::create_dir_all(folder)
        .and_then(|()| std::fs::copy(from, &beside))
        .and_then(|_| std::fs::rename(&beside, &target))
        .map_err(|error| {
            std::fs::remove_file(&beside).ok();
            error.to_string()
        })
}

/// The threads making a copy before a reset, until they're done.
static STARTED: Mutex<Vec<JoinHandle<()>>> = Mutex::new(Vec::new());

fn started() -> MutexGuard<'static, Vec<JoinHandle<()>>> {
    STARTED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Keeps a copy of `root`'s settings as they are now, before a Reset. Called
/// before anything is put back: the settings are taken, and the files they
/// name opened, here; the rest is a thread's.
pub(crate) fn before_reset(root: &Path) {
    let Some(Value::Object(layout)) = layout::snapshot(root) else {
        return;
    };
    let files = files_of(root, &layout);
    let root = root.to_owned();
    let made = std::thread::Builder::new()
        .name("backcord-copies".into())
        .spawn(move || {
            let _copying = copying();
            if let Err(error) = keep(&root, layout, files, Why::Reset, None) {
                tracing::warn!(%error, "could not copy the settings before a reset");
            }
        });
    match made {
        Ok(thread) => {
            let mut started = started();
            started.retain(|thread| !thread.is_finished());
            started.push(thread);
        }
        Err(error) => tracing::warn!(%error, "could not copy the settings before a reset"),
    }
}

/// Waits for the copies being made, as BACKCORD ends, so they're whole.
pub(crate) fn finish() {
    // Held meanwhile, so another's end waits too.
    for thread in started().drain(..) {
        thread.join().ok();
    }
    drop(copying());
}

/// The data folder whose settings are copied each day, and the day last
/// looked at.
static WATCHED: Mutex<Option<(PathBuf, chrono::NaiveDate)>> = Mutex::new(None);

fn watched() -> MutexGuard<'static, Option<(PathBuf, chrono::NaiveDate)>> {
    WATCHED.lock().unwrap_or_else(PoisonError::into_inner)
}

fn today() -> chrono::NaiveDate {
    chrono::Local::now().date_naive()
}

/// Copies `root`'s settings each day from now on: today's in a moment, unless
/// it's there.
pub(crate) fn each_day(root: &Path) {
    // The tests' folders come and go: theirs call [`daily`].
    if cfg!(test) {
        return;
    }
    *watched() = Some((root.to_owned(), today()));
    start_daily(root.to_owned(), AFTER_START);
}

/// Copies them no more.
pub(crate) fn no_day() {
    *watched() = None;
}

/// Some settings were written: the first of another day are copied, for a
/// BACKCORD left running.
pub(crate) fn written() {
    let mut watched = watched();
    if let Some((root, day)) = watched.as_mut()
        && *day != today()
    {
        *day = today();
        start_daily(root.clone(), Duration::ZERO);
    }
}

fn start_daily(root: PathBuf, after: Duration) {
    let made = std::thread::Builder::new()
        .name("backcord-daily-copy".into())
        .spawn(move || {
            std::thread::sleep(after);
            if let Err(error) = daily(&root) {
                tracing::warn!(%error, "could not make the settings' daily copy");
            }
        });
    if let Err(error) = made {
        tracing::warn!(%error, "could not make the settings' daily copy");
    }
}

/// Makes today's copy of `root`'s settings, unless it's there, they're as the
/// last copy has them, or the person turned it off.
fn daily(root: &Path) -> io::Result<()> {
    let _copying = copying();
    let of_today = |kept: &Kept| {
        kept.why == Why::Daily && kept.local().is_some_and(|at| at.date_naive() == today())
    };
    if list(root).iter().any(of_today) {
        return Ok(());
    }
    let here = super::current(root)?;
    if here.is_empty() || here.get("settings_copies") == Some(&json!(false)) {
        return Ok(());
    }
    let files = files_of(root, &here);
    keep(root, here, files, Why::Daily, None).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(root: &Path, layout: &Value) {
        layout::flush(root);
        std::fs::write(root.join(layout::LAYOUT), layout.to_string()).expect("the layout");
    }

    fn now(root: &Path) -> Value {
        Value::Object(super::super::current(root).expect("the settings"))
    }

    fn copy(root: &Path, why: Why) -> Kept {
        let _copying = copying();
        let here = super::super::current(root).expect("the settings");
        let files = files_of(root, &here);
        keep(root, here, files, why, None).expect("copied");
        list(root)[0]
    }

    fn text(root: &Path, kept: Kept) -> String {
        std::fs::read_to_string(root.join(FOLDER).join(kept.name())).expect("the copy")
    }

    #[test]
    fn a_copy_holds_no_secret_and_nothing_of_app_lock() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        put(
            root,
            &json!({
                "compact": true,
                "app_lock": true,
                "app_lock_after": 5,
                "app_lock_password_hash": "SECRET-1",
                "discord_token": "SECRET-2",
                "deepl_key": "bck-sealed-1:SECRET-3",
                "proxy": "me:SECRET-4@host:1080",
                "presence_text": { "jellyfin_key": "SECRET-5", "plex_token": "SECRET-6" },
                "mr1_text": { "relay_server": "socks5://me:SECRET-7@host" },
                "mr5_text": { "bots": "SECRET-8" },
                "mp5_text": { "invidious_instance": "https://me:SECRET-9@host" },
                "custom_themes": [{ "id": "custom:1", "accessToken": "SECRET-10" }],
            }),
        );
        std::fs::write(root.join("discord-account.json"), "SECRET-11").expect("a login");
        let kept = copy(root, Why::Daily);
        let text = text(root, kept);
        assert!(
            !text.contains("SECRET") && !text.contains("bck-sealed"),
            "{text}"
        );
        assert!(!text.contains("app_lock"), "{text}");
        assert!(text.contains("compact"));
    }

    #[test]
    fn a_restore_puts_the_settings_back_and_keeps_secrets_and_the_lock() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        put(
            root,
            &json!({ "compact": true, "zoom": 1.25, "presence_text": {} }),
        );
        let kept = copy(root, Why::Daily);
        let after = json!({
            "zoom": 2.0,
            "focus_view": true,
            "app_lock": true,
            "app_lock_password_hash": "mine",
            "deepl_key": "mine",
            "proxy": "http://me:pass@host",
            "presence_text": { "jellyfin_key": "mine" },
            "first_version": "1.0.0",
        });
        put(root, &after);
        restore(root, kept, Why::Restore).expect("restored");
        assert_eq!(
            now(root),
            json!({
                "compact": true,
                "zoom": 1.25,
                "app_lock": true,
                "app_lock_password_hash": "mine",
                "deepl_key": "mine",
                "proxy": "http://me:pass@host",
                "presence_text": { "jellyfin_key": "mine" },
                "first_version": "1.0.0",
            })
        );
        // Undone: as it was before the restore, once.
        let undo = undoes(&list(root)).expect("it can be undone");
        assert_eq!(undo.why, Why::Restore);
        restore(root, undo, Why::Undo).expect("undone");
        assert_eq!(now(root), after);
        assert_eq!(undoes(&list(root)), None);
    }

    /// A copy with a login says one was there: a proxy set since without one
    /// isn't taken away, which would let the traffic out beside it.
    #[test]
    fn what_a_copy_couldnt_hold_stays_as_it_is() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        put(
            root,
            &json!({ "proxy_on": true, "proxy": "http://me:pass@host" }),
        );
        let kept = copy(root, Why::Daily);
        let plain = json!({ "proxy_on": true, "proxy": "http://host" });
        put(root, &plain);
        restore(root, kept, Why::Restore).expect("restored");
        assert_eq!(now(root), plain);
    }

    #[test]
    fn a_copy_written_by_hand_opens_no_lock_and_brings_no_secret() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        let here = json!({
            "app_lock": true, "app_lock_after": 1, "app_lock_password_hash": "mine",
            "deepl_key": "mine", "proxy": "http://me:pass@host",
        });
        put(root, &here);
        let kept = Kept {
            at: 1,
            why: Why::Daily,
        };
        let forged = json!({
            "format": FORMAT,
            "version": VERSION,
            "settings": {
                "app_lock": false, "app_lock_after": 60, "app_lock_password_hash": "theirs",
                "deepl_key": "theirs", "proxy": "http://a:b@theirs",
                "links_browser_path": "theirs", "backdrop": "theirs",
            },
            "files": { "backdrop": "../theirs.png", "sounds/../../theirs": "x" },
        });
        std::fs::create_dir_all(root.join(FOLDER)).expect("the folder");
        std::fs::write(root.join(FOLDER).join(kept.name()), forged.to_string()).expect("a copy");
        restore(root, kept, Why::Restore).expect("restored");
        assert_eq!(now(root), here);
    }

    #[test]
    fn a_restore_turns_on_nothing_that_deletes_messages() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        let chat = |room: &str| json!({ "room": room, "mode": "media_only", "every_min": 5 });
        put(
            root,
            &json!({
                "auto_delete": true, "auto_delete_after": 0, "timed_messages": true,
                "auto_purge_on": { "media_only": true, "text_only": true },
                "auto_purges": [chat("1"), chat("2")],
            }),
        );
        let kept = copy(root, Why::Daily);
        put(
            root,
            &json!({
                "auto_delete_after": 3,
                "auto_purge_on": { "media_only": true },
                "auto_purges": [chat("2"), chat("3")],
            }),
        );
        restore(root, kept, Why::Restore).expect("restored");
        let after = now(root);
        assert_eq!(after.get("auto_delete"), None);
        assert_eq!(after["auto_delete_after"], json!(3));
        assert_eq!(after.get("timed_messages"), None);
        let on = &after["auto_purge_on"];
        assert_eq!(*on, json!({ "media_only": true, "text_only": false }));
        assert_eq!(after["auto_purges"], json!([chat("2")]));
    }

    #[test]
    fn a_picture_deleted_by_a_reset_comes_back_with_the_undo() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        let picture = root.join("backdrop.png");
        std::fs::write(&picture, b"a picture").expect("the picture");
        put(root, &json!({ "backdrop": picture, "zoom": 1.25 }));
        before_reset(root);
        std::fs::remove_file(&picture).expect("deleted");
        layout::forget(root, "backdrop");
        layout::forget(root, "zoom");
        finish();
        let undo = undoes(&list(root)).expect("it can be undone");
        assert_eq!(undo.why, Why::Reset);
        restore(root, undo, Why::Undo).expect("undone");
        assert_eq!(std::fs::read(&picture).expect("back"), b"a picture");
        assert_eq!(now(root)["zoom"], json!(1.25));
        assert_eq!(now(root)["backdrop"], json!(picture));
    }

    #[test]
    fn the_last_seven_are_kept_and_no_file_without_a_copy() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        let picture = root.join("backdrop.png");
        std::fs::write(&picture, b"old").expect("the picture");
        put(root, &json!({ "backdrop": picture, "zoom": 0.0 }));
        let first = copy(root, Why::Daily);
        std::fs::write(&picture, b"newer").expect("the picture");
        for zoom in 1..=KEPT {
            put(root, &json!({ "backdrop": picture, "zoom": zoom }));
            copy(root, Why::Daily);
        }
        let copies = list(root);
        assert_eq!(copies.len(), KEPT);
        assert!(!copies.contains(&first));
        let files = std::fs::read_dir(root.join(FOLDER).join(FILES)).expect("the files");
        assert_eq!(files.count(), 1);
        // Those before a restore are counted apart.
        copy(root, Why::Restore);
        assert_eq!(list(root).len(), KEPT + 1);
    }

    #[test]
    fn a_day_has_one_copy_unless_turned_off() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        daily(root).expect("nothing to copy");
        assert!(list(root).is_empty());
        put(root, &json!({ "settings_copies": false, "zoom": 1.0 }));
        daily(root).expect("off");
        assert!(list(root).is_empty());
        put(root, &json!({ "zoom": 1.0 }));
        daily(root).expect("copied");
        put(root, &json!({ "zoom": 2.0 }));
        daily(root).expect("there already");
        assert_eq!(list(root).len(), 1);
    }

    #[test]
    fn a_chat_window_imports_nothing_and_says_where_to() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        put(root, &json!({ "zoom": 1.0 }));
        crate::chatwin::set_child(Some("discord:1:5"));
        let imported = before_import(root);
        crate::chatwin::set_child(None);
        assert!(imported.is_err());
        assert!(list(root).is_empty(), "nor copied for nothing");
        assert!(before_import(root).is_ok());
    }

    #[test]
    fn nothing_is_restored_without_a_copy_of_now_or_from_a_broken_one() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        put(root, &json!({ "zoom": 1.0 }));
        let kept = copy(root, Why::Daily);
        put(root, &json!({ "zoom": 2.0 }));
        std::fs::write(root.join(FOLDER).join(kept.name()), "{").expect("broken");
        assert!(restore(root, kept, Why::Restore).is_err());
        assert_eq!(list(root).len(), 1, "nor copied for nothing");
        assert_eq!(now(root), json!({ "zoom": 2.0 }));
        std::fs::remove_dir_all(root.join(FOLDER)).expect("gone");
        std::fs::write(root.join(FOLDER), "in the way").expect("a file");
        assert!(before_import(root).is_err());
    }
}
