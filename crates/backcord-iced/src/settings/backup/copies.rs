//! The copies of the settings BACKCORD keeps by itself in the data folder
//! ([`FOLDER`]): one a day, and one before a restore or a section's Reset, so
//! either can be undone. Settings Backup lists them.
//!
//! A copy is a file named after when and why it was made, with the settings
//! of `layout.json`. It may be read by whoever reads the folder, so it holds no
//! secret ([`super::secret`]), nothing sealed but the person's own words
//! (`kept_secrets::is_private`), no address with a login in it and nothing of
//! App Lock; it says where one was ([`Contents::held`]), and there a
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
use serde::Deserialize as _;
use serde_json::{Map, Value, json};

use super::rules::{self, Rule};
use crate::{
    backdrop,
    layout::{self, Layout},
};

/// The copies' folder, in the data folder.
pub const FOLDER: &str = "settings-copies";
/// The pictures, icons and sounds the copies name, in their folder.
const FILES: &str = "files";
const FORMAT: &str = "backcord-settings-copy";
const VERSION: u64 = 1;
/// How many are kept of the daily ones, and as many of the others.
const KEPT: usize = 7;
/// How many of those made before trying another BACKCORD, one each way, beside
/// the first of them ([`Contents::trying`]).
const KEPT_TRYING: usize = 2;
/// How long after a start the day's is made, out of the start's way.
const AFTER_START: Duration = Duration::from_secs(30);

/// Why a copy was made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    Daily,
    Restore,
    Reset,
    Undo,
    /// Another BACKCORD, which reads them its own way, is about to run. Its
    /// file is named as one before a restore, which older BACKCORDs know: with
    /// a copy they don't, they'd clear the pictures only it names.
    Trying,
}

impl Why {
    const ALL: [Self; 5] = [
        Self::Daily,
        Self::Restore,
        Self::Reset,
        Self::Undo,
        Self::Trying,
    ];

    /// As the file's name has it.
    fn key(self) -> &'static str {
        match self {
            Self::Daily => "daily",
            Self::Restore => "restore",
            Self::Reset => "reset",
            Self::Undo => "undo",
            Self::Trying => "trying",
        }
    }

    /// As the list says it.
    pub fn words(self) -> &'static str {
        match self {
            Self::Daily => "Daily copy",
            Self::Restore => "Before a restore",
            Self::Reset => "Before a reset",
            Self::Undo => "Before an undo",
            Self::Trying => "Before trying another BACKCORD",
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
        let why = match self.why {
            Why::Trying => Why::Restore,
            why => why,
        };
        format!("{}-{}.json", self.at, why.key())
    }

    /// Its file, in the copies' `folder`. One made before trying another
    /// BACKCORD had a name of its own at first.
    fn file(self, folder: &Path) -> PathBuf {
        let first = folder.join(format!("{}-{}.json", self.at, self.why.key()));
        if self.why == Why::Trying && first.is_file() {
            first
        } else {
            folder.join(self.name())
        }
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
        .filter_map(|entry| {
            let mut kept = Kept::named(entry.file_name().to_str()?)?;
            if kept.why == Why::Restore && tried(&entry.path()).is_some() {
                kept.why = Why::Trying;
            }
            Some(kept)
        })
        .collect();
    copies.sort_by_key(|kept| std::cmp::Reverse(kept.at));
    copies
}

/// What the copy `file` says of trying another BACKCORD; none if it was made for
/// something else.
fn tried(file: &Path) -> Option<Tried> {
    #[derive(serde::Deserialize)]
    struct Marked {
        #[serde(default)]
        trying: Option<Tried>,
    }
    if std::fs::metadata(file).ok()?.len() > super::MOST as u64 {
        return None;
    }
    let bytes = std::fs::read(file).ok()?;
    serde_json::from_slice::<Marked>(&bytes).ok()?.trying
}

/// The copy that undoes the last restore or reset; none once that was
/// undone.
pub fn undoes(copies: &[Kept]) -> Option<Kept> {
    copies
        .iter()
        .copied()
        .find(|kept| !matches!(kept.why, Why::Daily | Why::Trying))
        .filter(|kept| kept.why != Why::Undo)
}

/// A key of `layout.json`, then those in it.
type Place = Vec<String>;

/// A copy made before trying another BACKCORD.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum Tried {
    /// From the one the person has, before any other ran: the settings as only
    /// that one wrote them. It stays until the next such.
    First,
    /// Going from one to another since.
    Again,
}

/// What a copy's file has.
#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Contents {
    format: String,
    version: u64,
    app: String,
    /// It's one before trying another BACKCORD, though its name says a restore.
    #[serde(skip_serializing_if = "Option::is_none")]
    trying: Option<Tried>,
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
    // The person's own words are sealed, and a copy stays on this computer,
    // where they open.
    if value.as_str().is_some_and(is_sealed)
        && place
            .first()
            .is_some_and(|map| kept_secrets::is_private(map))
    {
        return false;
    }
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
    let trying = (why == Why::Trying).then_some(Tried::Again);
    keep_tried(root, layout, files, (why, trying), spare)
}

/// [`keep`], and which of those made before trying another BACKCORD it is.
fn keep_tried(
    root: &Path,
    layout: Map<String, Value>,
    files: Files,
    (why, trying): (Why, Option<Tried>),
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
        trying,
        settings,
        held,
        files: files
            .sources
            .iter()
            .map(|source| (source.place.clone(), source.kept.clone()))
            .collect(),
    };
    let copies = list(root);
    let last = copies.first().filter(|last| match why {
        Why::Daily | Why::Trying => true,
        Why::Reset => last.why == why,
        Why::Restore | Why::Undo => false,
    });
    if let Some(last) = last.and_then(|last| read(root, *last).ok())
        && (trying != Some(Tried::First) || last.trying == trying)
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
    let (trying, others): (Vec<Kept>, Vec<Kept>) =
        others.into_iter().partition(|kept| kept.why == Why::Trying);
    let first = trying
        .iter()
        .position(|kept| tried(&kept.file(&folder)) == Some(Tried::First));
    let trying = trying.iter().enumerate().skip(KEPT_TRYING);
    let trying = trying.filter(|(at, _)| Some(*at) != first);
    let old = daily.iter().skip(KEPT);
    let old = old.chain(others.iter().skip(KEPT));
    let mut cleared = false;
    for kept in old.chain(trying.map(|(_, kept)| kept)) {
        if Some(*kept) == spare {
            continue;
        }
        match std::fs::remove_file(kept.file(&folder)) {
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

/// The copy `kept` as its file has it, but for the names an earlier BACKCORD
/// kept its settings under, which are those of now; why not, said for the
/// person.
fn opened(root: &Path, kept: Kept) -> Result<Contents, String> {
    let unread = || tr("This copy can't be read.").to_owned();
    let path = kept.file(&root.join(FOLDER));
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
    // Left under its old name, a setting would go back to its default.
    let mut settings = Value::Object(std::mem::take(&mut contents.settings));
    layout::take_old_names(&mut settings);
    if let Value::Object(settings) = settings {
        contents.settings = settings;
    }
    for place in &mut contents.held {
        if let Some(key) = place.first_mut() {
            named_now(key);
        }
    }
    Ok(contents)
}

/// Puts `key` of `layout.json` under its name now.
fn named_now(key: &mut String) {
    let mut one = Value::Object(Map::from_iter([(key.clone(), Value::Null)]));
    if layout::take_old_names(&mut one)
        && let Some(now) = one.as_object().and_then(|keys| keys.keys().next())
    {
        key.clone_from(now);
    }
}

/// The copy `kept`, with nothing a copy mustn't hold; why not, said for the
/// person.
fn read(root: &Path, kept: Kept) -> Result<Contents, String> {
    opened(root, kept).map(cleaned)
}

/// `contents` with nothing a copy mustn't hold.
fn cleaned(mut contents: Contents) -> Contents {
    let (settings, held) = settings_of(&contents.settings);
    contents.settings = settings;
    contents.held.extend(held);
    contents
}

/// Opens the person's own words in `copy`, one of `root`'s; those sealed with
/// another key, or with none there now, go among what a copy can't tell: put
/// back, they'd be unreadable in the place of what's there. How many.
fn hold_closed(root: &Path, copy: &mut Contents) -> usize {
    let closed = layout::open_private(root, &mut copy.settings);
    let locked = closed.len();
    let places = closed.into_iter().map(|(map, key)| vec![map, key]);
    copy.held.extend(places);
    locked
}

/// What [`check`] found in a copy that opens.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Checked {
    /// How many settings came back.
    pub settings: usize,
    /// Those this version doesn't read, by name.
    pub unread: Vec<String>,
    /// How many of its pictures, icons and sounds aren't there whole.
    pub missing: usize,
    /// How many of the person's own words don't open here now
    /// ([`hold_closed`]).
    pub locked: usize,
}

/// The copies looked at, each with what was found or why it doesn't open.
pub type Checks = Vec<(Kept, Result<Checked, String>)>;

/// Opens every copy of `root` ([`check`]).
pub fn check_all(root: &Path) -> Checks {
    let _copying = copying();
    list(root)
        .into_iter()
        .map(|kept| (kept, check(root, kept)))
        .collect()
}

/// Opens the copy `kept` for real: restores its settings in an empty folder,
/// gone at the end, as [`restore`] does here, and reads them from there. Its
/// files, up to a background's size, are only looked for. Nothing of
/// `root` changes. With [`copying`].
fn check(root: &Path, kept: Kept) -> Result<Checked, String> {
    // A chat window (Pop Out Chat) writes no settings, there neither.
    if crate::chatwin::is_child() {
        return Err(tr("Restore the settings from BACKCORD's main window.").to_owned());
    }
    let copy = opened(root, kept)?;
    let mut unread = Vec::new();
    for (key, value) in &copy.settings {
        // What stays here was in no copy: that it does now is a setting gone.
        if stays(key) || !super::reads(key, value) {
            unread.push(super::setting_name(key));
        } else if rules::family(key) {
            let gone = value.as_object().into_iter().flat_map(Map::keys);
            let gone = gone.filter(|inner| rules::rule(key, Some(inner)) == Rule::Here);
            unread.extend(gone.map(|inner| super::inner_name(key, inner)));
        }
    }
    let files = root.join(FOLDER).join(FILES);
    let missing = copy.files.values();
    let missing = missing.filter(|name| !is_whole(&files, name)).count();
    let mut copy = cleaned(copy);
    let locked = hold_closed(root, &mut copy);

    let folder = Opening::new(root).map_err(|error| error.to_string())?;
    put_settings(&folder.0, &copy, &Map::new())?;
    let back = super::current(&folder.0).map_err(|error| error.to_string())?;
    // Each reads; together too, as a start reads them.
    if let Err(error) = Layout::deserialize(&Value::Object(back.clone())) {
        tracing::warn!(%error, "a copy of the settings doesn't read as a whole");
        return Err(tr("This copy can't be read.").to_owned());
    }
    Ok(Checked {
        settings: back.len(),
        unread,
        missing,
        locked,
    })
}

/// The empty folder a copy is opened in, among the copies: gone once dropped.
struct Opening(PathBuf);

impl Opening {
    fn new(root: &Path) -> io::Result<Self> {
        let folder = root.join(FOLDER).join("check");
        // One a crash left there.
        std::fs::remove_dir_all(&folder).ok();
        std::fs::create_dir_all(&folder)?;
        Ok(Self(folder))
    }
}

impl Drop for Opening {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.0) {
            tracing::warn!(%error, "could not remove the folder a copy was tried in");
        }
    }
}

/// Whether the file `name` of a copy is in `files`, as long as its name says
/// ([`kept_as`]).
fn is_whole(files: &Path, name: &str) -> bool {
    let long = name
        .split_once('-')
        .and_then(|(long, _)| long.parse::<u64>().ok());
    super::plain_name(name)
        && std::fs::metadata(files.join(name))
            .is_ok_and(|about| about.is_file() && Some(about.len()) == long)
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

/// Keeps a copy of `root`'s settings before another BACKCORD takes this one's
/// place on them; unless it could, none should. The `first` is the one from
/// before any other ran.
pub(crate) fn before_trying(root: &Path, first: bool) -> Result<(), String> {
    let _copying = copying();
    let here = super::current(root).map_err(|error| error.to_string())?;
    let files = files_of(root, &here);
    let tried = if first { Tried::First } else { Tried::Again };
    keep_tried(root, here, files, (Why::Trying, Some(tried)), None)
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
    let mut copy = read(root, kept)?;
    if hold_closed(root, &mut copy) > 0 {
        tracing::warn!("some of a copy's private texts don't open; those there now stay");
    }
    let here = super::current(root).map_err(|error| error.to_string())?;
    let before = keep(root, here.clone(), files_of(root, &here), why, Some(kept))
        .map_err(|error| not_copied(&error))?;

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
    put_settings(root, &copy, &here)
}

/// Puts `copy`'s settings in `root`, which has `here` now, and writes them.
fn put_settings(root: &Path, copy: &Contents, here: &Map<String, Value>) -> Result<(), String> {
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
    deletes_nothing_more(&mut wanted, here);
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

    /// Left out as secrets are, muted words would come back as they are now.
    /// The conversations muted for some hours do stay (`topic:*`).
    #[test]
    fn a_copy_holds_notes_and_sealed_words_and_a_restore_puts_them_back() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        let key = [3; 32];
        layout::store_says(root, Some(key));
        let before = json!({
            "notes_by_room": { "discord:1": "NOTE" },
            "ms1_text": { "workspace_lit": "2" },
            "mt1_text": { "words:discord:1:2": "WORDS", "topic:discord:1:2|3": "9|TOPIC" },
        });
        let mut sealed = before.clone();
        kept_secrets::seal_all(&key, &mut sealed);
        put(root, &sealed);
        let kept = copy(root, Why::Daily);
        let copied = text(root, kept);
        assert!(copied.contains("bck-sealed-1:") && !copied.contains("WORDS"));
        assert!(!copied.contains("TOPIC") && !copied.contains("topic:"));
        let muted = json!({ "topic:discord:1:2|4": "9|NOW" });
        put(
            root,
            &json!({ "notes_by_room": {}, "ms1_text": {}, "mt1_text": muted }),
        );
        restore(root, kept, Why::Restore).expect("restored");
        let mut after = super::super::current(root).expect("the settings");
        assert!(kept_secrets::is_sealed(
            after["mt1_text"]["words:discord:1:2"]
                .as_str()
                .expect("the words")
        ));
        assert!(layout::open_private(root, &mut after).is_empty());
        let mut expected = before;
        expected["mt1_text"] =
            json!({ "words:discord:1:2": "WORDS", "topic:discord:1:2|4": "9|NOW" });
        assert_eq!(Value::Object(after), expected);
    }

    /// Sealed with another key, they'd take the place of what reads.
    #[test]
    fn what_a_copy_has_sealed_with_another_key_replaces_nothing() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        let mut old = json!({
            "zoom": 1.25,
            "mt1_text": { "words:discord:1:2": "THEN", "words:discord:1:3": "THEN" },
        });
        kept_secrets::seal_all(&[9; 32], &mut old);
        put(root, &old);
        let kept = copy(root, Why::Daily);
        let here = json!({ "zoom": 2.0, "mt1_text": { "words:discord:1:2": "NOW" } });
        put(root, &here);
        let checks = check_all(root);
        assert_eq!(checks[0].1.as_ref().expect("it opens").locked, 2);
        restore(root, kept, Why::Restore).expect("restored");
        let after = now(root);
        assert_eq!(after["zoom"], json!(1.25));
        assert_eq!(after["mt1_text"], here["mt1_text"]);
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
            "members_hidden": true,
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

    /// Going from one BACKCORD to another and back lets no other copy go, and
    /// isn't taken for a restore to undo. The one from before the first stays.
    #[test]
    fn trying_another_backcord_keeps_two_copies_of_its_own_and_the_first() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        put(root, &json!({ "zoom": 0.5 }));
        let restored = copy(root, Why::Restore);
        let zooms = |root: &Path| -> Vec<Value> {
            let trying = list(root)
                .into_iter()
                .filter(|kept| kept.why == Why::Trying);
            trying
                .map(|kept| read(root, kept).expect("a copy").settings["zoom"].clone())
                .collect()
        };
        for zoom in 1..=5 {
            put(root, &json!({ "zoom": zoom }));
            before_trying(root, zoom == 1).expect("copied");
            before_trying(root, zoom == 1).expect("as it was");
        }
        assert_eq!(zooms(root), [5, 4, 1]);
        assert_eq!(undoes(&list(root)), Some(restored));
        // The next first takes its place, though the settings are the same.
        before_trying(root, true).expect("copied");
        assert_eq!(zooms(root), [5, 5]);
    }

    /// An older BACKCORD takes one for a copy before a restore: it knows no
    /// other name, and clears the pictures only a copy it can't name has.
    #[test]
    fn older_backcords_know_the_copies_made_before_trying_another() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        put(root, &json!({ "zoom": 1.0 }));
        before_trying(root, true).expect("copied");
        let made = list(root)[0];
        assert_eq!(made.why, Why::Trying);
        assert!(made.name().ends_with("-restore.json"));
        assert!(root.join(FOLDER).join(made.name()).is_file());
        // The name they had at first still opens.
        let old = Kept {
            at: 1,
            why: Why::Trying,
        };
        write_copy(root, BY_HAND, VERSION, json!({ "zoom": 2.0 }), json!({}));
        let copies = root.join(FOLDER);
        std::fs::rename(copies.join(BY_HAND.name()), copies.join("1-trying.json")).expect("named");
        assert_eq!(list(root), [made, old]);
        assert_eq!(read(root, old).expect("opens").settings["zoom"], json!(2.0));
    }

    /// Writes the copy `kept` with `settings` and `files`, as another version
    /// would have.
    fn write_copy(root: &Path, kept: Kept, version: u64, settings: Value, files: Value) {
        let contents = json!({
            "format": FORMAT, "version": version, "app": "1.0.0",
            "settings": settings, "files": files,
        });
        std::fs::create_dir_all(root.join(FOLDER).join(FILES)).expect("the folder");
        std::fs::write(root.join(FOLDER).join(kept.name()), contents.to_string()).expect("a copy");
    }

    const BY_HAND: Kept = Kept {
        at: 1,
        why: Why::Daily,
    };

    /// Left under its old name, each went back to its default.
    #[test]
    fn a_setting_under_its_old_name_is_restored() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        put(
            root,
            &json!({ "taskbar_flashing": true, "picker_width": 300.0 }),
        );
        let old = json!({ "gif_picker_width": 500.0, "flash_taskbar": false });
        write_copy(root, BY_HAND, VERSION, old, json!({}));
        restore(root, BY_HAND, Why::Restore).expect("restored");
        let expected = json!({ "taskbar_flashing": false, "picker_width": 500.0 });
        assert_eq!(now(root), expected);
        let mut key = "flash_taskbar".to_owned();
        named_now(&mut key);
        assert_eq!(key, "taskbar_flashing");
        let mut key = "zoom".to_owned();
        named_now(&mut key);
        assert_eq!(key, "zoom");
    }

    #[test]
    fn a_check_says_what_a_copy_brings_back_and_changes_nothing() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        put(root, &json!({ "zoom": 2.0 }));
        let before = std::fs::read(root.join(layout::LAYOUT)).expect("the layout");
        // A setting gone since, and two sounds, one of them cut short.
        let settings = json!({ "compact": true, "zoom": 1.25, "adjust_each_sound": true });
        let files = json!({ "sounds/a.mp3": "3-1-a.mp3", "sounds/b.mp3": "3-1-b.mp3" });
        write_copy(root, BY_HAND, VERSION, settings, files);
        let kept = root.join(FOLDER).join(FILES);
        std::fs::write(kept.join("3-1-a.mp3"), b"abc").expect("a sound");
        std::fs::write(kept.join("3-1-b.mp3"), b"ab").expect("a sound");
        let newer = Kept { at: 2, ..BY_HAND };
        write_copy(root, newer, VERSION + 1, json!({}), json!({}));
        let broken = Kept { at: 3, ..BY_HAND };
        std::fs::write(root.join(FOLDER).join(broken.name()), "{").expect("broken");

        let checks = check_all(root);
        assert_eq!(checks.len(), 3);
        assert_eq!(checks[0], (broken, Err("This copy can't be read.".into())));
        assert!(checks[1].1.is_err(), "made by a newer one");
        let found = Checked {
            settings: 2,
            unread: vec!["Adjust each sound".into()],
            missing: 1,
            locked: 0,
        };
        assert_eq!(checks[2], (BY_HAND, Ok(found)));

        assert_eq!(std::fs::read(root.join(layout::LAYOUT)).unwrap(), before);
        assert!(!root.join(FOLDER).join("check").exists());
        assert_eq!(list(root).len(), 3, "and no copy more");
    }

    /// The settings of an earlier release, every one it had, as its copy.
    #[test]
    fn a_copy_of_every_setting_opens() {
        for (release, old) in [
            ("1.8.8", include_str!("../../tests/old_layouts/1.8.8.json")),
            ("1.9.8", include_str!("../../tests/old_layouts/1.9.8.json")),
        ] {
            let folder = tempfile::tempdir().expect("a folder");
            let root = folder.path();
            let mut old: Value = serde_json::from_str(old).expect("JSON");
            layout::take_old_names(&mut old);
            let (settings, _) = settings_of(old.as_object().expect("a layout"));
            let given = settings.len();
            write_copy(root, BY_HAND, VERSION, Value::Object(settings), json!({}));
            let found = check(root, BY_HAND).expect("it opens");
            assert_eq!(found.unread, Vec::<String>::new(), "{release}");
            // All but what deletes messages by itself.
            assert!(
                found.settings + 8 >= given,
                "{release}: {found:?} of {given}"
            );
        }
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
