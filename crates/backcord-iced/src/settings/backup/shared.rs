//! Advanced's Settings sync: BACKCORD's settings shared with the person's
//! other computers through a folder they pick, which something else (a cloud
//! drive, Syncthing, a USB stick) carries between them. Off by default.
//!
//! Each BACKCORD writes a file of its own there and only reads the others', so
//! two never write one: `backcord-settings-ID.json`, with what
//! [`Parts`] says goes. That's less than a backup's: no secret, nothing sealed
//! or that would be, no path or address with a login, no picture or sound, and
//! not what suits one computer alone ([`LOCAL`]); a setting left out for what
//! it holds is named, so nobody takes it for one put back to its default.
//!
//! What both last agreed on is kept in the data folder ([`STATE`]), so a
//! setting changed on one side alone is known for that. Changed there, it's
//! taken, unless it's one that asks ([`Rule::Ask`]): anyone who can write in
//! the folder could turn it on. Changed on both sides, or one that asks, both
//! stay as they are, and Advanced lists the two to choose from.
//!
//! The folder is read as BACKCORD starts, only when a file there changed, and
//! as it closes: what's taken is written before the settings are read, or after
//! the window is gone, with a copy to undo it by ([`copies`]). A folder that
//! doesn't answer in time is left for the next. Nothing watches it meanwhile.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc},
    time::{Duration, UNIX_EPOCH},
};

use backcord_core::backcord_discord::kept_secrets::{has_plain, is_private, is_sealed};
use backcord_iced_kit::i18n::{t, tf, tr};
use iced::{Element, Task, widget::text};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::{
    Change, WRITING, cleaned, copies, current, inner_name, placeless, reads,
    rules::{self, Rule},
    secret, setting, setting_name, shown, whole,
};
use crate::{
    app::Message,
    controls::{Kind, action},
    form, layout,
    settings::Page,
};

/// What this BACKCORD keeps of it, in the data folder.
const STATE: &str = "settings-sync.json";
const FORMAT: &str = "backcord-settings-shared";
const VERSION: u64 = 1;
/// How a file there is named, with the BACKCORD's id between.
const NAMED: (&str, &str) = ("backcord-settings-", ".json");
/// The largest file read, and the most of them, the latest first.
const MOST: u64 = 8 << 20;
const DEVICES: usize = 16;
/// How long a start and a close wait for the folder.
const START: Duration = Duration::from_millis(1500);
const CLOSE: Duration = Duration::from_secs(3);
/// The most differences listed at once.
const LISTED: usize = 30;

/// The settings that suit one computer's screen, sound or graphics card, or
/// that name files which don't go with them.
const LOCAL: &[&str] = &[
    "sidebar_width",
    "members_width",
    "aside_width",
    "split_chat_width",
    "picker_width",
    "zoom",
    "system_title_bar",
    "microphone_volume",
    "speaker_volume",
    "input_sensitivity",
    "gpu_encoding",
    "gpu_decoding",
    "gpu_low_power",
    "sound_presets",
];

/// Settings by their name in the files: `key`, or `key/inner` in a map of
/// plugins. One that isn't there is at its default.
type Entries = BTreeMap<String, Value>;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    on: bool,
    folder: Option<PathBuf>,
    /// This BACKCORD's id, and the data folder it was made for: a copy of it
    /// gets one of its own.
    device: String,
    place: String,
    /// By the other's id: what both had at last, what of theirs wasn't wanted
    /// here, and what was chosen of theirs, until it's taken.
    agreed: BTreeMap<String, Entries>,
    refused: BTreeMap<String, Entries>,
    chosen: BTreeMap<String, Entries>,
    /// Each file as it was last read: its length and time.
    seen: BTreeMap<String, (u64, u64)>,
}

/// A file in the folder.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Shared {
    format: String,
    version: u64,
    /// The computer's name.
    name: String,
    /// When it was written, in milliseconds since 1970.
    written: u64,
    settings: Entries,
    /// Those left out for what they hold there.
    held: BTreeSet<String>,
    /// By another's id: what of its was looked at here and not wanted, so it
    /// takes this one's.
    refused: BTreeMap<String, Entries>,
}

/// The settings here, as they go in the file.
#[derive(Default)]
struct Parts {
    entries: Entries,
    held: BTreeSet<String>,
}

fn id_of(key: &str, inner: Option<&str>) -> String {
    inner.map_or_else(|| key.to_owned(), |inner| format!("{key}/{inner}"))
}

fn named(id: &str) -> (&str, Option<&str>) {
    id.split_once('/')
        .map_or((id, None), |(key, inner)| (key, Some(inner)))
}

/// Whether `key` of `layout.json` goes at all. The maps whose every text is
/// sealed don't, though a backup opens them.
fn shares(key: &str) -> bool {
    !LOCAL.contains(&key) && !is_private(key) && setting(key)
}

/// Whether `inner` of a map of plugins goes: no secret, nothing that stays on
/// one computer, no Place Sound, whose file wouldn't come with it.
fn shares_inner(key: &str, inner: &str) -> bool {
    !secret(inner)
        && rules::rule(key, Some(inner)) != Rule::Here
        && !(key == "mq7_text" && inner.starts_with(crate::sound_extras::SOUND))
}

fn any_sealed(value: &Value) -> bool {
    match value {
        Value::String(words) => is_sealed(words),
        Value::Array(items) => items.iter().any(any_sealed),
        Value::Object(keys) => keys.values().any(any_sealed),
        _ => false,
    }
}

/// `value` as it goes in the file; none when any of it may not leave this
/// computer. Not a part of it instead: taken back, the rest would be lost.
fn sendable(key: &str, inner: Option<&str>, value: &Value) -> Option<Value> {
    let own = match inner {
        Some(inner) => json!({ inner: value }),
        None => value.clone(),
    };
    if any_sealed(value) || has_plain(&json!({ key: &own })) {
        return None;
    }
    let clean = cleaned(key, own.clone())?;
    // The clips' folder alone is left out, and put back as they're taken.
    if key != "clips" && clean != own {
        return None;
    }
    if !WRITING.contains(&inner.unwrap_or(key)) && placeless(&clean).as_ref() != Some(&clean) {
        return None;
    }
    match inner {
        Some(inner) => clean.get(inner).cloned(),
        None => Some(clean),
    }
}

impl Parts {
    fn of(layout: &Map<String, Value>) -> Self {
        let mut parts = Self::default();
        for (key, value) in layout.iter().filter(|(key, _)| shares(key)) {
            if !rules::family(key) {
                parts.put(key, None, value);
                continue;
            }
            let inner = value.as_object().into_iter().flatten();
            for (inner, value) in inner.filter(|(inner, _)| shares_inner(key, inner)) {
                parts.put(key, Some(inner), value);
            }
        }
        parts
    }

    fn put(&mut self, key: &str, inner: Option<&str>, value: &Value) {
        if value.is_null() {
            return;
        }
        let id = id_of(key, inner);
        match sendable(key, inner, value) {
            Some(value) => {
                self.entries.insert(id, value);
            }
            None => {
                self.held.insert(id);
            }
        }
    }
}

/// The rule of the setting `id` of someone's file with `value` (null for its
/// default); none for one that isn't taken from any.
fn takes(id: &str, value: &Value) -> Option<Rule> {
    let (key, inner) = named(id);
    if !shares(key)
        || rules::family(key) != inner.is_some()
        || inner.is_some_and(|inner| !shares_inner(key, inner))
    {
        return None;
    }
    if !value.is_null() {
        let own = match inner {
            Some(inner) => json!({ inner: value }),
            None => value.clone(),
        };
        if sendable(key, inner, value).as_ref() != Some(value) || !reads(key, &own) {
            return None;
        }
    }
    Some(rules::rule(key, inner)).filter(|rule| *rule != Rule::Here)
}

/// Whether two settings are one. A number may lose its last digit on its way
/// through a file.
fn same(one: &Value, other: &Value) -> bool {
    match (one, other) {
        (Value::Number(a), Value::Number(b)) => {
            a == b
                || a.as_f64()
                    .zip(b.as_f64())
                    .is_some_and(|(a, b)| (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1e-9))
        }
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(key, a)| b.get(key).is_some_and(|b| same(a, b)))
        }
        _ => one == other,
    }
}

/// What `there`, another's file, has that isn't as it is `here`: what's taken,
/// null for a setting back at its default, and the names of those to choose.
/// `agreed` and `chosen` are this BACKCORD's with that one, whose id for this
/// one is `me`.
fn compare(
    here: &Parts,
    there: &Shared,
    me: &str,
    agreed: &mut Entries,
    chosen: &mut Entries,
) -> (Entries, Vec<String>) {
    let (mut taken, mut differs) = (Entries::new(), Vec::new());
    let names: BTreeSet<String> = here
        .entries
        .keys()
        .chain(there.settings.keys())
        .chain(agreed.keys())
        .cloned()
        .collect();
    for id in names {
        if here.held.contains(&id) || there.held.contains(&id) {
            continue;
        }
        let ours = here.entries.get(&id).unwrap_or(&Value::Null);
        let theirs = there.settings.get(&id).unwrap_or(&Value::Null);
        let Some(rule) = takes(&id, theirs) else {
            continue;
        };
        if same(ours, theirs) {
            chosen.remove(&id);
            agree(agreed, &id, theirs);
            continue;
        }
        if chosen.get(&id).is_some_and(|chosen| same(chosen, theirs)) {
            taken.insert(id, theirs.clone());
            continue;
        }
        chosen.remove(&id);
        let before = agreed.get(&id).unwrap_or(&Value::Null);
        // Changed here alone: the other takes it.
        if same(theirs, before) {
            continue;
        }
        let not_wanted = || {
            let refused = there.refused.get(me).and_then(|refused| refused.get(&id));
            refused.is_some_and(|refused| same(refused, ours))
        };
        if rule == Rule::Safe && (same(ours, before) || not_wanted()) {
            taken.insert(id, theirs.clone());
        } else {
            differs.push(id);
        }
    }
    (taken, differs)
}

fn agree(agreed: &mut Entries, id: &str, value: &Value) {
    if value.is_null() {
        agreed.remove(id);
    } else {
        agreed.insert(id.to_owned(), value.clone());
    }
}

/// A setting that isn't the same on another computer, to choose from.
#[derive(Clone, Debug, PartialEq)]
pub struct Differs {
    device: String,
    id: String,
    /// The other's, null for its default.
    there: Value,
    /// The other computer's name.
    pub on: String,
    /// The setting's name, as it is here and there.
    pub change: Change,
    /// It's too long to show whole, and it's one to look at first.
    pub too_long: bool,
}

/// What was found in the folder.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub on: bool,
    pub folder: Option<PathBuf>,
    /// The other computers' names, each with when it wrote last.
    pub others: Vec<(String, u64)>,
    /// What's taken as BACKCORD closes or starts.
    pub taken: Vec<Change>,
    pub differs: Vec<Differs>,
    /// Why the folder couldn't be read, or this one's file not written.
    pub error: Option<String>,
    /// By each setting's name: what it becomes and whose it is.
    take: BTreeMap<String, (Value, String)>,
}

impl Found {
    /// The differences a button settles: the one at `at`, or all. With all of
    /// the other's, those that ask aren't: they're looked at one by one.
    fn settled(&self, at: Option<usize>, theirs: bool) -> Vec<Differs> {
        let may = |one: &Differs| {
            !theirs
                || (!one.too_long
                    && (at.is_some() || takes(&one.id, &one.there) != Some(Rule::Ask)))
        };
        self.differs
            .iter()
            .enumerate()
            .filter(|(index, one)| at.is_none_or(|at| at == *index) && may(one))
            .map(|(_, one)| one.clone())
            .collect()
    }
}

/// Held while the folder is read, so two never write [`STATE`] at once.
static SYNCING: Mutex<()> = Mutex::new(());
/// The data folder BACKCORD started on.
static ROOT: Mutex<Option<PathBuf>> = Mutex::new(None);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn load(root: &Path) -> Kept {
    std::fs::read(root.join(STATE))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn save(root: &Path, kept: &Kept) -> Result<(), String> {
    let bytes = serde_json::to_vec(kept).map_err(|error| error.to_string())?;
    crate::small_tools::write_whole(&root.join(STATE), bytes).map_err(|error| error.to_string())
}

fn computer() -> String {
    ["COMPUTERNAME", "HOSTNAME"]
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|name| !name.is_empty()))
        .unwrap_or_else(|| "BACKCORD".to_owned())
}

/// Gives this BACKCORD an id, or another one when its data folder was copied
/// from elsewhere. The portable one is the same on every computer.
fn name_itself(root: &Path, kept: &mut Kept) {
    use std::hash::{BuildHasher, RandomState};
    let portable = backcord_core::portable_directory().is_some_and(|portable| portable == root);
    let place = if portable {
        "portable".to_owned()
    } else {
        format!("{} {}", computer(), root.display())
    };
    if kept.device.is_empty() || kept.place != place {
        kept.device = format!("{:016x}", RandomState::new().hash_one(&place));
        kept.place = place;
        kept.agreed.clear();
        kept.refused.clear();
        kept.chosen.clear();
        kept.seen.clear();
    }
}

/// The id in a file's name: nothing else in the folder is opened.
fn device_of(name: &str) -> Option<&str> {
    let id = name.strip_prefix(NAMED.0)?.strip_suffix(NAMED.1)?;
    (id.len() == 16 && id.bytes().all(|b| b.is_ascii_hexdigit())).then_some(id)
}

/// The others' files in `folder`, by their ids, with their length and time.
fn listed(folder: &Path, me: &str) -> std::io::Result<BTreeMap<String, (u64, u64)>> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder)?.flatten() {
        let name = entry.file_name();
        let Some(id) = name.to_str().and_then(device_of).filter(|id| *id != me) else {
            continue;
        };
        let Ok(known) = entry.metadata() else {
            continue;
        };
        if known.is_file() && known.len() <= MOST {
            let time = known.modified().ok();
            let time = time.and_then(|time| time.duration_since(UNIX_EPOCH).ok());
            let time = time.map_or(0, |time| time.as_millis() as u64);
            found.push((id.to_owned(), (known.len(), time)));
        }
    }
    found.sort_by_key(|(_, (_, time))| std::cmp::Reverse(*time));
    found.truncate(DEVICES);
    Ok(found.into_iter().collect())
}

/// The file `id` in `folder`; none while it's half there, or isn't one.
fn read_shared(folder: &Path, id: &str) -> Option<Shared> {
    let path = folder.join(format!("{}{id}{}", NAMED.0, NAMED.1));
    let shared: Shared = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    (shared.format == FORMAT && shared.version <= VERSION).then_some(shared)
}

/// `id`'s two values as the page shows them.
fn change_of(id: &str, was: &Value, now: &Value, whole_words: bool) -> (Change, bool) {
    let (key, inner) = named(id);
    let words = |value: &Value| {
        let value = Some(value).filter(|value| !value.is_null());
        if whole_words {
            whole(value)
        } else {
            (shown(value), false)
        }
    };
    let ((was, _), (now, too_long)) = (words(was), words(now));
    let setting = inner.map_or_else(|| setting_name(key), |inner| inner_name(key, inner));
    (Change { setting, was, now }, too_long)
}

/// Reads the others' files and writes this one's; what's found isn't written
/// here yet ([`take`]).
fn sync(root: &Path, kept: &mut Kept) -> Result<Found, String> {
    let gone = || {
        tr("The folder can't be read now. Check that its disk or drive is there, then sync again.")
            .to_owned()
    };
    let folder = kept.folder.clone().ok_or_else(gone)?;
    name_itself(root, kept);
    let files = listed(&folder, &kept.device).map_err(|error| {
        tracing::warn!(%error, "could not read the settings' folder");
        gone()
    })?;
    let layout = current(root).map_err(|error| error.to_string())?;
    let here = Parts::of(&layout);
    let mut others: Vec<(String, Shared)> = files
        .keys()
        .filter_map(|id| Some((id.clone(), read_shared(&folder, id)?)))
        .collect();
    // The latest last, so of two that changed one setting it has its own.
    others.sort_by_key(|(_, shared)| shared.written);
    let mut found = Found {
        on: true,
        folder: Some(folder.clone()),
        ..Found::default()
    };
    for (id, shared) in &others {
        let agreed = kept.agreed.entry(id.clone()).or_default();
        let chosen = kept.chosen.entry(id.clone()).or_default();
        let (taken, differs) = compare(&here, shared, &kept.device, agreed, chosen);
        for (setting, value) in taken {
            found.take.insert(setting, (value, id.clone()));
        }
        let on = shown(Some(&Value::String(shared.name.clone())));
        for setting in differs {
            let ours = here.entries.get(&setting).unwrap_or(&Value::Null);
            let there = shared.settings.get(&setting).unwrap_or(&Value::Null);
            let asks = takes(&setting, there) == Some(Rule::Ask);
            let (change, too_long) = change_of(&setting, ours, there, asks);
            found.differs.push(Differs {
                device: id.clone(),
                id: setting,
                there: there.clone(),
                on: on.clone(),
                change,
                too_long,
            });
        }
        // Theirs has changed since it wasn't wanted.
        if let Some(refused) = kept.refused.get_mut(id) {
            refused.retain(|setting, refused| {
                same(
                    refused,
                    shared.settings.get(setting).unwrap_or(&Value::Null),
                )
            });
        }
        found.others.push((on, shared.written));
    }
    let (take, differs) = (&found.take, &mut found.differs);
    differs.retain(|one| {
        take.get(&one.id)
            .is_none_or(|(value, _)| !same(value, &one.there))
    });
    found.taken = take
        .iter()
        .map(|(id, (value, _))| {
            let ours = here.entries.get(id).unwrap_or(&Value::Null);
            change_of(id, ours, value, false).0
        })
        .collect();
    kept.seen = files
        .into_iter()
        .filter(|(id, _)| others.iter().any(|(read, _)| read == id))
        .collect();
    save(root, kept)?;
    let mine = Shared {
        format: FORMAT.to_owned(),
        version: VERSION,
        name: computer(),
        written: backcord_core::clock::now_ms(),
        settings: here.entries,
        held: here.held,
        refused: kept.refused.clone(),
    };
    if let Err(error) = write_mine(&folder, &kept.device, mine) {
        tracing::warn!(%error, "could not write in the settings' folder");
        found.error = Some(format!(
            "{}: {error}",
            tr("This PC's settings couldn't be written in the folder")
        ));
    }
    Ok(found)
}

/// Writes this BACKCORD's file, unless it says the same already.
fn write_mine(folder: &Path, id: &str, mine: Shared) -> std::io::Result<()> {
    if let Some(there) = read_shared(folder, id) {
        let as_there = Shared {
            written: there.written,
            ..mine.clone()
        };
        if as_there == there {
            return Ok(());
        }
    }
    let bytes = serde_json::to_vec_pretty(&mine).map_err(std::io::Error::other)?;
    crate::small_tools::write_whole(&folder.join(format!("{}{id}{}", NAMED.0, NAMED.1)), bytes)
}

/// Writes what [`sync`] took in `layout.json`, once what's set now is copied.
/// Never while the window has the settings: it would write its own back.
fn take(root: &Path, kept: &mut Kept, found: &Found) -> Result<(), String> {
    if found.take.is_empty() {
        return Ok(());
    }
    copies::before_import(root)?;
    let here = current(root).map_err(|error| error.to_string())?;
    let mut maps: BTreeMap<&str, Map<String, Value>> = BTreeMap::new();
    // In Safe Mode too: the switches it holds are set as the others.
    layout::sysplus_unheld(|| {
        for (id, (value, _)) in &found.take {
            let (key, inner) = named(id);
            let had = here.get(key);
            let Some(inner) = inner else {
                let mut value = value.clone();
                // The clips stay in this computer's folder.
                if key == "clips"
                    && let Some(folder) = had.and_then(|clips| clips.get("folder"))
                {
                    if value.is_null() {
                        value = json!({});
                    }
                    if let Some(clips) = value.as_object_mut() {
                        clips.insert("folder".to_owned(), folder.clone());
                    }
                }
                if value.is_null() {
                    layout::forget(root, key);
                } else {
                    layout::store(root, key, value);
                }
                continue;
            };
            let map = maps
                .entry(key)
                .or_insert_with(|| had.and_then(Value::as_object).cloned().unwrap_or_default());
            if value.is_null() {
                map.remove(inner);
            } else {
                map.insert(inner.to_owned(), value.clone());
            }
        }
        for (key, map) in maps {
            if map.is_empty() {
                layout::forget(root, key);
            } else {
                layout::store(root, key, map);
            }
        }
    });
    layout::flush(root);
    // Only what's on the disk was agreed on: the rest is taken again.
    let now = Parts::of(&current(root).map_err(|error| error.to_string())?);
    for (id, (value, device)) in &found.take {
        if same(now.entries.get(id).unwrap_or(&Value::Null), value) {
            agree(kept.agreed.entry(device.clone()).or_default(), id, value);
            if let Some(chosen) = kept.chosen.get_mut(device) {
                chosen.remove(id);
            }
        }
    }
    tracing::info!(settings = found.take.len(), "took settings from another PC");
    save(root, kept)
}

/// [`sync`] and [`take`] while `waited` for, then what was taken goes in this
/// one's file, so the others know. What was found at first.
fn round(root: &Path, kept: &mut Kept, waited: &Mutex<bool>) -> Result<Found, String> {
    let found = sync(root, kept)?;
    if !found.take.is_empty() {
        let waited = lock(waited);
        if *waited {
            take(root, kept, &found)?;
            drop(waited);
            sync(root, kept)?;
        }
    }
    Ok(found)
}

/// [`round`] away from this thread, which waits no longer than
/// `wait`: then nothing is taken. With `changed` only when a file there isn't
/// as it was.
fn within(root: &Path, wait: Duration, changed: bool) {
    let waits = Arc::new(Mutex::new(true));
    let (tell, told) = mpsc::channel::<()>();
    let (root, waited) = (root.to_owned(), waits.clone());
    let started = std::thread::Builder::new()
        .name("backcord-settings-sync".into())
        .spawn(move || {
            let _syncing = lock(&SYNCING);
            let mut kept = load(&root);
            if changed {
                let folder = kept.folder.as_deref().unwrap_or(Path::new(""));
                let chosen = kept.chosen.values().any(|chosen| !chosen.is_empty());
                if !chosen && listed(folder, &kept.device).is_ok_and(|files| files == kept.seen) {
                    tell.send(()).ok();
                    return;
                }
            }
            if let Err(error) = round(&root, &mut kept, &waited) {
                tracing::warn!(%error, "could not sync the settings");
            }
            tell.send(()).ok();
        });
    if started.is_ok() {
        told.recv_timeout(wait).ok();
        // One being written now is waited for: it's on this computer's disk.
        *lock(&waits) = false;
    }
}

/// As BACKCORD starts on `root`, before its settings are read.
pub(crate) fn before_start(root: &Path) {
    // A chat window (Pop Out Chat) writes no settings.
    if crate::chatwin::is_child() {
        return;
    }
    *lock(&ROOT) = Some(root.to_owned());
    if load(root).on {
        within(root, START, true);
        backcord_core::backcord_discord::startup::settings_synced();
    }
}

/// As BACKCORD closes, its window gone and its settings written.
pub(crate) fn finish() {
    let root = lock(&ROOT).clone();
    if let Some(root) = root.filter(|root| load(root).on) {
        within(&root, CLOSE, false);
    }
}

// ---------------------------------------------------------------------------
// The page

/// Settings sync while Settings show.
#[derive(Default)]
pub struct State {
    /// None until it was read.
    found: Option<Arc<Found>>,
    busy: bool,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// On or off; the first time on asks for the folder.
    Turn,
    Pick,
    Picked(Option<PathBuf>),
    Now,
    /// One of the differences, or all of them, settled: with the other
    /// computer's, or as it is here.
    Settle(Option<usize>, bool),
    Done(Arc<Found>),
}

fn message(event: Event) -> Message {
    super::message(super::Event::Shared(event))
}

/// What's done to [`Kept`] before the folder is read.
enum Step {
    Nothing,
    Turn(bool),
    Folder(PathBuf),
    Settle(Vec<Differs>, bool),
}

impl Step {
    fn done(self, kept: &mut Kept) {
        match self {
            Self::Nothing => {}
            Self::Turn(on) => kept.on = on,
            Self::Folder(folder) => {
                kept.on = true;
                if kept.folder.as_ref() != Some(&folder) {
                    kept.seen.clear();
                }
                kept.folder = Some(folder);
            }
            Self::Settle(settled, theirs) => {
                for one in settled {
                    let of = |all: &mut BTreeMap<String, Entries>| {
                        let entries = all.entry(one.device.clone()).or_default();
                        entries.insert(one.id.clone(), one.there.clone());
                    };
                    if theirs {
                        of(&mut kept.chosen);
                    } else {
                        of(&mut kept.refused);
                        let agreed = kept.agreed.entry(one.device.clone()).or_default();
                        agree(agreed, &one.id, &one.there);
                    }
                }
            }
        }
    }
}

fn work(root: &Path, change: Step) -> Found {
    let _syncing = lock(&SYNCING);
    let mut kept = load(root);
    let changes = !matches!(change, Step::Nothing);
    change.done(&mut kept);
    let saved = if changes { save(root, &kept) } else { Ok(()) };
    let done = saved.and_then(|()| {
        if kept.on {
            sync(root, &mut kept)
        } else {
            Ok(Found::default())
        }
    });
    let mut found = done.unwrap_or_else(|error| Found {
        error: Some(error),
        ..Found::default()
    });
    (found.on, found.folder) = (kept.on, kept.folder);
    found
}

fn task(root: PathBuf, change: Step) -> Task<Message> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || Arc::new(work(&root, change)))
                .await
                .unwrap_or_default()
        },
        |found| message(Event::Done(found)),
    )
}

/// As Advanced opens.
pub(in crate::settings) fn open(root: PathBuf) -> Task<Message> {
    task(root, Step::Nothing)
}

impl State {
    pub(super) fn update(&mut self, event: Event, root: PathBuf) -> Task<Message> {
        let found = self.found.clone().unwrap_or_default();
        let change = match event {
            Event::Done(found) => {
                self.busy = false;
                self.found = Some(found);
                return Task::none();
            }
            Event::Picked(None) => return Task::none(),
            _ if self.busy => return Task::none(),
            Event::Pick => return pick(),
            Event::Turn if !found.on && found.folder.is_none() => return pick(),
            Event::Turn => Step::Turn(!found.on),
            Event::Picked(Some(folder)) => Step::Folder(folder),
            Event::Now => Step::Nothing,
            Event::Settle(at, theirs) => Step::Settle(found.settled(at, theirs), theirs),
        };
        self.busy = true;
        task(root, change)
    }
}

fn pick() -> Task<Message> {
    Task::perform(
        async {
            crate::file_dialog::new()
                .set_title(tr("The folder your PCs share"))
                .pick_folder()
                .await
                .map(|folder| folder.path().to_owned())
        },
        |folder| message(Event::Picked(folder)),
    )
}

impl<'a> Page<'a> {
    /// Settings sync: its switch, the folder, what comes from the other
    /// computers and what to choose.
    pub(in crate::settings) fn settings_sync(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let state = &self.s.backup.shared;
        let empty = Found::default();
        let found = state.found.as_deref().unwrap_or(&empty);
        let press = |event: Event| (!state.busy).then(|| message(event));
        let button = |label: &'static str, kind: Kind, event: Event| -> Element<'a, Message> {
            action(theme, label, kind, press(event)).small().into()
        };
        let words = |words: String| -> Element<'a, Message> {
            text(words)
                .size(14)
                .color(theme.text)
                .wrapping(text::Wrapping::WordOrGlyph)
                .into()
        };
        let mut parts = vec![
            form::heading(theme, tr("SETTINGS SYNC")),
            form::switch(
                tr("Share the settings with your other PCs"),
                found.on,
                press(Event::Turn),
            )
            .description(tr(
                "Through a folder you choose, such as one a cloud drive or Syncthing keeps on each PC. Logins, passwords, keys, message logs and anything BACKCORD encrypts never go there, nor do pictures, sounds, folders and what suits one PC alone, such as window sizes, volumes and the graphics card. The files can be read by anyone who can open that folder.",
            ))
            .view(self.cx.look),
        ];
        if let Some(folder) = &found.folder {
            parts.push(words(folder.display().to_string()));
        }
        if found.on {
            parts.push(form::buttons([
                button(tr("Sync now"), Kind::Plain, Event::Now),
                button(tr("Change folder"), Kind::Plain, Event::Pick),
            ]));
        }
        if let Some(error) = &found.error {
            parts.push(words(error.clone()));
        }
        if !found.on {
            return form::group(parts);
        }
        if found.others.is_empty() {
            parts.push(form::note(
                theme,
                tr("No other PC has written here yet. Turn this on there too, with the same folder."),
            ));
        }
        for (name, written) in &found.others {
            let when = i64::try_from(*written)
                .ok()
                .and_then(chrono::DateTime::from_timestamp_millis)
                .map(|at| at.with_timezone(&chrono::Local))
                .map(|at| at.format("%d/%m/%Y %H:%M").to_string())
                .unwrap_or_default();
            parts.push(form::note(
                theme,
                tf("{0}, last written {1}", &[name.clone(), when]),
            ));
        }
        if !found.taken.is_empty() {
            parts.push(words(t(format!(
                "{} settings from your other PCs come when BACKCORD restarts:",
                found.taken.len()
            ))));
            for change in found.taken.iter().take(LISTED) {
                parts.push(form::note(
                    theme,
                    format!("{}: {} → {}", change.setting, change.was, change.now),
                ));
            }
            parts.push(form::buttons([action(
                theme,
                tr(crate::updates::restart_backcord(self.cx.state)),
                Kind::Plain,
                Some(Message::Settings(crate::settings::Event::Restart)),
            )
            .small()
            .into()]));
        }
        if !found.differs.is_empty() {
            parts.push(words(t(format!(
                "{} settings to choose. Both stay as they are until you do:",
                found.differs.len()
            ))));
            parts.push(form::buttons([
                button(
                    tr("Keep all of this PC's"),
                    Kind::Plain,
                    Event::Settle(None, false),
                ),
                button(
                    tr("Use all of the other's"),
                    Kind::Plain,
                    Event::Settle(None, true),
                ),
            ]));
            parts.push(form::note(
                theme,
                tr("Settings that act on their own or lower a protection are only taken one by one."),
            ));
        }
        for (index, one) in found.differs.iter().take(LISTED).enumerate() {
            let change = &one.change;
            parts.push(words(tf(
                "{0}: {1} here, {2} on {3}",
                &[
                    change.setting.clone(),
                    change.was.clone(),
                    change.now.clone(),
                    one.on.clone(),
                ],
            )));
            let mut buttons = vec![button(
                tr("Keep this PC's"),
                Kind::Plain,
                Event::Settle(Some(index), false),
            )];
            if one.too_long {
                parts.push(form::note(
                    theme,
                    tr("It's too long to show whole, so it stays as you have it."),
                ));
            } else {
                buttons.push(button(
                    tr("Use the other's"),
                    Kind::Plain,
                    Event::Settle(Some(index), true),
                ));
            }
            parts.push(form::buttons(buttons));
        }
        if found.differs.len() > LISTED {
            parts.push(form::note(theme, tr("More show once these are settled.")));
        }
        form::group(parts)
    }
}

/// The page with all it can say: another PC, what comes from it and what to
/// choose.
#[cfg(test)]
pub(crate) fn sample() -> Event {
    let change = || Change {
        setting: "Theme switcher dark theme".to_owned(),
        was: "Default".to_owned(),
        now: "midnight".to_owned(),
    };
    let differs = |too_long| Differs {
        device: "0123456789abcdef".to_owned(),
        id: "theme".to_owned(),
        there: json!("midnight"),
        on: "LIVING-ROOM-PC".to_owned(),
        change: change(),
        too_long,
    };
    Event::Done(Arc::new(Found {
        on: true,
        folder: Some(PathBuf::from(
            "D:/Cloud/Shared between my computers/BACKCORD",
        )),
        others: vec![("LIVING-ROOM-PC".to_owned(), 1_767_262_272_000)],
        taken: vec![change(), change()],
        differs: vec![differs(false), differs(true)],
        error: Some("The folder can't be read now.".to_owned()),
        take: BTreeMap::new(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A BACKCORD of one computer, sharing `folder`.
    struct Pc(tempfile::TempDir);

    impl Pc {
        fn new(folder: &Path, layout: Value) -> Self {
            let root = tempfile::tempdir().expect("a folder");
            std::fs::write(root.path().join("layout.json"), layout.to_string()).expect("a layout");
            work(root.path(), Step::Folder(folder.to_owned()));
            Self(root)
        }

        fn set(&self, key: &str, value: Value) {
            layout::store(self.0.path(), key, value);
            assert!(layout::flush(self.0.path()));
        }

        fn has(&self, key: &str) -> Value {
            let layout = current(self.0.path()).expect("read");
            layout.get(key).cloned().unwrap_or_default()
        }

        /// It closes: what's taken is written.
        fn closes(&self) -> Found {
            let _syncing = lock(&SYNCING);
            let root = self.0.path();
            let mut kept = load(root);
            round(root, &mut kept, &Mutex::new(true)).expect("synced")
        }

        fn settles(&self, theirs: bool) {
            let found = work(self.0.path(), Step::Nothing);
            assert!(!found.differs.is_empty());
            work(self.0.path(), Step::Settle(found.differs, theirs));
        }

        fn differs(&self) -> Vec<String> {
            let found = work(self.0.path(), Step::Nothing);
            found.differs.into_iter().map(|one| one.id).collect()
        }
    }

    #[test]
    fn a_change_on_one_pc_comes_to_the_other_and_back() {
        let folder = tempfile::tempdir().expect("a folder");
        let one = Pc::new(folder.path(), json!({ "compact": true, "zoom": 1.5 }));
        let two = Pc::new(folder.path(), json!({ "hide_blocked": true }));
        two.closes();
        one.closes();
        assert_eq!(two.has("compact"), json!(true));
        assert_eq!(two.has("zoom"), Value::Null, "each screen has its own");
        assert_eq!(one.has("hide_blocked"), json!(true));
        assert!(two.closes().take.is_empty() && one.closes().take.is_empty());
        // Turned off there, though the first still has it on.
        two.set("compact", json!(false));
        two.closes();
        assert_eq!(two.has("compact"), json!(false), "not taken back");
        assert_eq!(one.closes().take.len(), 1);
        assert_eq!(one.has("compact"), json!(false));
        assert!(copies::undoes(&copies::list(one.0.path())).is_some());
    }

    #[test]
    fn what_both_changed_stays_on_both_until_chosen() {
        let folder = tempfile::tempdir().expect("a folder");
        let one = Pc::new(
            folder.path(),
            json!({ "deafen_on_join": true, "compact": true }),
        );
        let two = Pc::new(
            folder.path(),
            json!({ "deafen_on_join": true, "compact": true }),
        );
        one.closes();
        two.closes();
        one.closes();
        let theme = |id: &str| json!(id);
        one.set("theme", theme("one"));
        two.set("theme", theme("two"));
        one.closes();
        two.closes();
        one.closes();
        assert_eq!(
            (one.has("theme"), two.has("theme")),
            (theme("one"), theme("two"))
        );
        assert_eq!(
            (one.differs(), two.differs()),
            (vec!["theme".to_owned()], vec!["theme".to_owned()])
        );
        // Kept here: the other takes it without being asked too.
        one.settles(false);
        assert!(one.differs().is_empty());
        two.closes();
        assert_eq!(
            (one.has("theme"), two.has("theme")),
            (theme("one"), theme("one"))
        );
        // And the other way: the other's is used here.
        one.closes();
        one.set("theme", theme("three"));
        two.set("theme", theme("four"));
        two.closes();
        one.settles(true);
        assert_eq!(one.has("theme"), theme("three"), "until it closes");
        one.closes();
        assert_eq!(one.has("theme"), theme("four"));
        assert!(two.differs().is_empty() && two.closes().take.is_empty());
    }

    #[test]
    fn no_secret_path_or_sealed_text_goes_in_the_folder() {
        let folder = tempfile::tempdir().expect("a folder");
        Pc::new(
            folder.path(),
            json!({
                "compact": true,
                "deepl_key": "hush-1",
                "app_lock": true,
                "app_lock_password_hash": "hush-2",
                "proxy": "socks5://me:hush-3@host",
                "mt1_text": { "a": "hush-4" },
                "signature": "bck-sealed-1:hush5",
                "custom_icon": "C:\\hush-6\\me.png",
                "tools_text": { "obs_password": "hush-7", "webhook_username": "me" },
                "search_history": ["hush-8"],
            }),
        );
        let files: Vec<_> = std::fs::read_dir(folder.path())
            .expect("the folder")
            .flatten()
            .collect();
        assert_eq!(files.len(), 1);
        let said = std::fs::read_to_string(files[0].path()).expect("read");
        assert!(
            !said.contains("hush") && !said.contains("app_lock"),
            "{said}"
        );
        let shared: Shared = serde_json::from_str(&said).expect("one of these");
        assert_eq!(shared.settings["compact"], json!(true));
        assert_eq!(shared.settings["tools_text/webhook_username"], json!("me"));
        assert!(shared.held.contains("proxy") && shared.held.contains("signature"));
    }

    #[test]
    fn what_acts_by_itself_is_never_taken_unasked() {
        let folder = tempfile::tempdir().expect("a folder");
        let one = Pc::new(
            folder.path(),
            json!({ "auto_delete": true, "unlock_embeds": true }),
        );
        let two = Pc::new(folder.path(), json!({}));
        assert!(two.closes().take.is_empty());
        assert_eq!(two.differs(), ["auto_delete", "unlock_embeds"]);
        assert_eq!(two.has("auto_delete"), Value::Null);
        // Nor with all of the other's at once.
        let found = work(two.0.path(), Step::Nothing);
        assert!(found.settled(None, true).is_empty());
        assert_eq!(found.settled(None, false).len(), 2);
        assert_eq!(found.settled(Some(1), true).len(), 1);
        two.settles(true);
        two.closes();
        assert_eq!(two.has("auto_delete"), json!(true));
        drop(one);
    }

    #[test]
    fn a_folder_gone_or_a_broken_file_changes_nothing() {
        let folder = tempfile::tempdir().expect("a folder");
        let one = Pc::new(folder.path(), json!({ "compact": true }));
        let broken = format!("{}0123456789abcdef{}", NAMED.0, NAMED.1);
        std::fs::write(folder.path().join(broken), "{ half").expect("written");
        std::fs::write(folder.path().join("holiday.json"), "{}").expect("written");
        let found = one.closes();
        assert!(found.others.is_empty() && found.take.is_empty());
        drop(folder);
        let found = work(one.0.path(), Step::Nothing);
        assert!(found.on && found.error.is_some());
        assert_eq!(one.has("compact"), json!(true));
        // Off, nothing is read or written.
        assert!(!work(one.0.path(), Step::Turn(false)).on);
        assert_eq!(work(one.0.path(), Step::Nothing).error, None);
    }

    #[test]
    fn a_setting_held_back_there_isnt_put_back_to_its_default_here() {
        let here = Parts::of(&Map::from_iter([("compact".to_owned(), json!(true))]));
        let mut agreed = here.entries.clone();
        let mut there = Shared {
            held: BTreeSet::from(["compact".to_owned()]),
            ..Shared::default()
        };
        let mut compared =
            |there: &Shared| compare(&here, there, "me", &mut agreed, &mut Entries::new()).0;
        assert!(compared(&there).is_empty());
        there.held.clear();
        assert_eq!(compared(&there)["compact"], Value::Null, "that one was");
    }

    #[test]
    fn the_settings_of_one_screen_are_settings() {
        for key in LOCAL {
            assert!(setting(key), "{key}");
        }
        assert_eq!(
            device_of("backcord-settings-0123456789abcdef.json"),
            Some("0123456789abcdef")
        );
        assert_eq!(
            device_of("backcord-settings-0123456789abcdef (1).json"),
            None
        );
        assert!(same(
            &json!([0.1, "a"]),
            &json!([0.100_000_000_000_000_02, "a"])
        ));
        assert!(!same(&json!(1), &json!(2)));
    }
}
