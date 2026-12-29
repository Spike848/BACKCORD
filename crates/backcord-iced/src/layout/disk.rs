//! `layout.json` on disk: read as the window opens, brought back from its
//! last good copy when it can't be read, and written by a thread of its own
//! once changes have stopped.

use super::*;
use backcord_core::backcord_discord::kept_file;

impl Layout {
    /// How `user`'s next call starts: unmuted, and deafened, as the account
    /// was left, in a call or by the card's toggles out of one; one never
    /// left any way starts as those toggles were last set by whoever.
    pub fn joins(&self, user: Option<&str>) -> (bool, bool) {
        match user.and_then(|user| self.hushed.get(user)) {
            Some(left) => (!left.muted, left.deafened),
            None => (self.unmute_on_join.unwrap_or(true), self.deafen_on_join),
        }
    }

    /// Reads `layout.json`; a missing or unreadable file keeps nothing. A
    /// key this client can't read (of the wrong type, or from another
    /// version) loses only itself, not every other setting.
    pub fn read(root: &Path) -> Self {
        let mut layout = Self::kept(root);
        let (id, _) = backcord_core::theme::chosen(layout.theme.as_deref(), &layout.custom_themes);
        layout.prefs.defaults = backcord_core::theme::defaults(id);
        // Kept as whole paths: the data folder may have moved since.
        for file in [&mut layout.prefs.backdrop, &mut layout.prefs.home_icon]
            .into_iter()
            .flatten()
        {
            let here = Path::new(file.as_str())
                .file_name()
                .map(|name| root.join(name))
                .filter(|here| here.is_file());
            if let Some(here) = here {
                *file = here.to_string_lossy().into_owned();
            }
        }
        layout
    }

    /// The layout as `layout.json` has it.
    fn kept(root: &Path) -> Self {
        flush(root);
        let held = held_back(root);
        let bytes = match bytes_on_disk(root) {
            Ok(bytes) => bytes,
            Err(error) => {
                tracing::warn!(%error, "layout.json couldn't be read; starting from nothing");
                return Self::default();
            }
        };
        let there = bytes.is_some();
        // Parsed here alone: what it was read from is what a start keeps.
        let whole = |bytes: Vec<u8>| Some((layout_of(&bytes)?, bytes));
        // Startup Integrity Check's copy, when the file is missing or broken.
        let read = bytes.and_then(whole).or_else(|| {
            backcord_core::startup_integrity::restore_if_broken(root, LAYOUT).and_then(whole)
        });
        let (mut value, bytes) = match read {
            Some((value, bytes)) => (value, Some(bytes)),
            None if there => match recover(root) {
                Some(value) => (value, None),
                None => return Self::default(),
            },
            None if noted_on_disk(root).is_some() => {
                (serde_json::Value::Object(Default::default()), None)
            }
            None => return Self::default(),
        };
        put_noted(root, &mut value);
        let found = bytes.map(|bytes| Found {
            bytes,
            plain: !cfg!(test) && kept_secrets::has_plain(&value),
        });
        if take_old_names(&mut value) {
            keep_new_names(root);
        }
        // The tests keep theirs in the clear, away from the credential store.
        if !cfg!(test) {
            kept_secrets::open(&mut value);
        }
        for (key, secret) in held {
            set_key(&mut value, &key, Some(secret));
        }
        let mut layout = match Self::deserialize(&value) {
            Ok(layout) => layout,
            Err(error) => {
                tracing::warn!(%error, "layout.json has keys this window can't read");
                Self::lenient(value)
            }
        };
        layout.found = found;
        layout
    }

    /// The layout of every key of `value` that reads, one at a time.
    fn lenient(value: serde_json::Value) -> Self {
        let serde_json::Value::Object(keys) = value else {
            return Self::default();
        };
        // Each alone, so a file of many keys isn't read whole for each.
        let mut kept = serde_json::Map::new();
        for (key, value) in keys {
            let mut alone = serde_json::Value::Object(serde_json::Map::from_iter([(key, value)]));
            let reads = Self::deserialize(&alone).is_ok();
            let Some(keys) = alone.as_object_mut() else {
                continue;
            };
            if reads {
                kept.append(keys);
            } else {
                let key = keys.keys().next();
                tracing::warn!(key, "a layout.json key this window can't read is left out");
            }
        }
        let kept = serde_json::Value::Object(kept);
        Self::deserialize(&kept).unwrap_or_else(|error| {
            tracing::warn!(%error, "layout.json has keys that don't read together");
            Self::one_after_another(kept)
        })
    }

    /// The layout of the keys of `value` that read with those before them:
    /// one under its old name and its new, as an alias has, keeps the first.
    fn one_after_another(value: serde_json::Value) -> Self {
        let serde_json::Value::Object(keys) = value else {
            return Self::default();
        };
        let mut kept = serde_json::Map::new();
        for (key, value) in keys {
            kept.insert(key.clone(), value);
            if Self::deserialize(&serde_json::Value::Object(kept.clone())).is_err() {
                tracing::warn!(key, "a layout.json key this window can't read is left out");
                kept.remove(&key);
            }
        }
        Self::deserialize(&serde_json::Value::Object(kept)).unwrap_or_default()
    }

    /// Keeps the layout just read from `root` for the window about to
    /// open there, whose [`Layout::open`], on this thread, takes it rather
    /// than read, parse and unseal the file again. Nothing may change the
    /// settings in between.
    pub fn hand_over(self, root: &Path) {
        HANDED.set(Some((root.to_owned(), self)));
    }

    /// Reads `layout.json` as the window opens: a fresh install keeps the
    /// version it has met, so no setting there now is NEW to it, and an
    /// older layout without one has met the release before NEW tags.
    pub fn open(root: &Path, running: &str) -> Self {
        let fresh = !root.join(LAYOUT).exists();
        let mut layout = HANDED
            .take()
            .filter(|(read, _)| read == root)
            .map_or_else(|| Self::read(root), |(_, layout)| layout);
        if layout.first_version.is_none() {
            let first = backcord_core::new_tags::first_version(fresh, running);
            if fresh {
                store(root, "first_version", &first);
            }
            layout.first_version = Some(first);
        }
        if fresh && layout.first_guide.is_none() && is_new(root) {
            let due = crate::first_steps::DUE;
            store(root, crate::first_steps::KEY, due);
            layout.first_guide = Some(due.to_owned());
        }
        let found = layout.found.take();
        // A chat window (Pop Out Chat) leaves the files to the main window.
        if !fresh && !crate::chatwin::is_child() {
            match found {
                // Read and parsed already: nothing to do it for again.
                Some(found) if !found.plain => keep_last_soon(root, found.bytes),
                _ => {
                    seal_kept(root);
                    keep_last(root);
                }
            }
        }
        if !crate::chatwin::is_child() && layout.prefs.settings_copies != Some(false) {
            crate::settings::backup::copies::each_day(root);
        }
        layout
    }
}

/// `layout.json` as [`Layout::read`] found it, a layout, for the copy
/// [`Layout::open`] keeps of it.
pub struct Found {
    bytes: Vec<u8>,
    /// Whether it had a secret in the clear.
    plain: bool,
}

/// Whether `root`, which has no `layout.json`, is a new BACKCORD's: not one
/// whose settings were lost or weren't written yet, nor a chat's or another
/// account's window, whose person knows BACKCORD already.
fn is_new(root: &Path) -> bool {
    !root.join(SET_ASIDE).exists()
        && !root.join(LAST).exists()
        && noted_on_disk(root).is_none()
        && !crate::chatwin::is_child()
        && backcord_core::app_lock_file::main_of(root).is_none()
}

thread_local! {
    /// What [`Layout::hand_over`] left for the window.
    static HANDED: std::cell::RefCell<Option<(PathBuf, Layout)>> =
        const { std::cell::RefCell::new(None) };
}

/// Seals the secrets an earlier version left in the clear in `root`'s
/// `layout.json`, before a copy of it is made.
pub(crate) fn seal_kept(root: &Path) {
    if cfg!(test) || !on_disk(root).is_some_and(|layout| kept_secrets::has_plain(&layout)) {
        return;
    }
    // As BACKCORD starts or on a thread of its own: without the key, the
    // copies made next would have the secrets in the clear.
    kept_secrets::ask();
    pending()
        .entry(root.to_owned())
        .or_insert_with(|| Waiting::new(root));
    flush(root);
    // Startup Integrity Check's copy had them too.
    if backcord_core::startup_integrity::kept(root, LAYOUT)
        && let Err(error) = backcord_core::startup_integrity::back_up(root, LAYOUT)
    {
        tracing::warn!(%error, "could not copy layout.json again");
    }
}

/// The settings an earlier BACKCORD kept under another name, and their name
/// now.
const RENAMED: [(&str, &str); 2] = [
    ("gif_picker_width", "picker_width"),
    // Till 1.3.1; back since 1.7.7.
    ("flash_taskbar", "taskbar_flashing"),
];

/// Puts `layout`'s [`RENAMED`] keys under their names now, unless something
/// is there already; whether it had any.
pub(crate) fn take_old_names(layout: &mut serde_json::Value) -> bool {
    let Some(keys) = layout.as_object_mut() else {
        return false;
    };
    let mut any = false;
    for (old, now) in RENAMED {
        if let Some(kept) = keys.remove(old) {
            keys.entry(now).or_insert(kept);
            any = true;
        }
    }
    // Till 1.8.8 "Show emoji reactions" was kept as `reactions`, which is
    // also where the reactions' counts are: a switch there is that one.
    if keys
        .get("reactions")
        .is_some_and(serde_json::Value::is_boolean)
        && let Some(shown) = keys.remove("reactions")
    {
        keys.entry("show_reactions").or_insert(shown);
        any = true;
    }
    any
}

/// Has `root`'s `layout.json` written with the names of now, which [`on_disk`]
/// gives it, as after a change: left there, an old name would undo a reset,
/// and the reactions' counts would be written over the switch.
fn keep_new_names(root: &Path) {
    // A chat window (Pop Out Chat) leaves the file to the main window.
    if crate::chatwin::is_child() {
        return;
    }
    pending()
        .entry(root.to_owned())
        .or_insert_with(|| Waiting::new(root));
    writer().send(false).ok();
}

/// `bytes` as a layout: a JSON object, or none.
fn layout_of(bytes: &[u8]) -> Option<serde_json::Value> {
    serde_json::from_slice::<serde_json::Value>(bytes)
        .ok()
        .filter(serde_json::Value::is_object)
}

/// What became of a `layout.json` that wasn't a layout, or can't be written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recovered {
    /// The last start's copy is back.
    Restored,
    /// There was no copy: BACKCORD started with the defaults.
    Reset,
    /// It can't be written now ([`on_unsaved`]).
    Unsaved,
    /// Another of BACKCORD's files found no room on the disk
    /// ([`kept_file::on_full`]).
    Full,
}

impl Recovered {
    /// What its banner says.
    pub fn words(self) -> &'static str {
        match self {
            Self::Restored => {
                "Your settings couldn't be read, so BACKCORD put back the ones from its last start."
            }
            Self::Reset => "Your settings couldn't be read, so BACKCORD started with the defaults.",
            Self::Unsaved => {
                "Your settings can't be saved: the disk is full, or BACKCORD's folder can't be written to. BACKCORD keeps trying."
            }
            Self::Full => {
                "The disk is full, so BACKCORD can't keep what's new, such as drafts and pictures. Free some space."
            }
        }
    }
}

/// The data folders whose layout was recovered, until the window tells it.
static RECOVERED: Mutex<BTreeMap<PathBuf, Recovered>> = Mutex::new(BTreeMap::new());

/// What became of `root`'s layout if it was recovered, told once.
pub fn take_recovered(root: &Path) -> Option<Recovered> {
    RECOVERED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(root)
}

/// Keeps a copy of `root`'s layout as this start read it, for
/// [`recover`]; one that isn't a layout leaves the earlier copy.
fn keep_last(root: &Path) {
    if let Ok(Some(bytes)) = bytes_on_disk(root)
        && layout_of(&bytes).is_some()
    {
        lasts().insert(root.to_owned(), bytes);
        finish_last();
    }
}

/// The layouts to keep as the last start's, by data folder, until they're
/// written: one kept later takes an earlier one's place.
static LASTS: Mutex<BTreeMap<PathBuf, Vec<u8>>> = Mutex::new(BTreeMap::new());

fn lasts() -> MutexGuard<'static, BTreeMap<PathBuf, Vec<u8>>> {
    LASTS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// [`keep_last`] of `bytes`, a layout, on a thread of its own, as the window
/// opens: a busy disk doesn't hold it up. [`recover`] and App Lock's change
/// ([`copy_lock`]) wait for it, so neither reads an older copy nor has one
/// without the password land over its own.
fn keep_last_soon(root: &Path, bytes: Vec<u8>) {
    lasts().insert(root.to_owned(), bytes);
    let spawned = std::thread::Builder::new()
        .name("backcord-last-copy".into())
        .spawn(finish_last);
    if let Err(error) = spawned {
        tracing::warn!(%error, "layout.json's copy is written at once");
        finish_last();
    }
}

/// Writes the copies of `layout.json` that wait to be, and waits for one being
/// written: as BACKCORD ends, too.
pub fn finish_last() {
    /// Held by the one writing, so an older copy never lands last.
    static WRITING: Mutex<()> = Mutex::new(());
    let _writing = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    let waiting = std::mem::take(&mut *lasts());
    for (root, bytes) in waiting {
        keep_as_last(&root, &bytes);
    }
}

/// Writes `bytes`, a layout, as `root`'s last start's; [`finish_last`] alone
/// does.
fn keep_as_last(root: &Path, bytes: &[u8]) {
    let last = root.join(LAST);
    // Most starts read the same file as the one before.
    if std::fs::read(&last).is_ok_and(|kept| kept == bytes) {
        return;
    }
    let beside = root.join("layout.json.last.tmp");
    if let Err(error) =
        std::fs::write(&beside, bytes).and_then(|()| std::fs::rename(&beside, &last))
    {
        tracing::warn!(%error, "could not keep a copy of layout.json");
    }
}

/// App Lock changed: the copies [`recover`] and Startup Integrity Check put
/// back have it too from now on, or a damaged file would open BACKCORD
/// without the password just set. On a thread, as the disk may be busy.
pub fn keep_lock(root: &Path) {
    let root = root.to_owned();
    let copied = std::thread::Builder::new()
        .name("backcord-lock-copy".into())
        .spawn(move || copy_lock(&root));
    if let Err(error) = copied {
        tracing::warn!(%error, "layout.json's copies don't have App Lock's change yet");
    }
}

fn copy_lock(root: &Path) {
    if !flush(root) {
        return;
    }
    keep_last(root);
    if backcord_core::startup_integrity::kept(root, LAYOUT)
        && let Err(error) = backcord_core::startup_integrity::back_up(root, LAYOUT)
    {
        tracing::warn!(%error, "could not copy layout.json again");
    }
}

/// Sets aside `root`'s `layout.json`, which isn't a layout, and puts back
/// the last start's copy: that layout, or none without a copy.
fn recover(root: &Path) -> Option<serde_json::Value> {
    tracing::warn!("layout.json isn't a layout; keeping it as {SET_ASIDE}");
    if let Err(error) = std::fs::rename(root.join(LAYOUT), root.join(SET_ASIDE)) {
        tracing::warn!(%error, "could not set layout.json aside");
    }
    // This start's may still be on its way.
    finish_last();
    let kept = std::fs::read(root.join(LAST))
        .ok()
        .and_then(|bytes| layout_of(&bytes).map(|layout| (bytes, layout)));
    if let Some((bytes, _)) = &kept
        && let Err(error) = backcord_core::layout_file::write(root, bytes)
    {
        tracing::warn!(%error, "could not put layout.json's copy back");
    }
    let became = if kept.is_some() {
        Recovered::Restored
    } else {
        Recovered::Reset
    };
    RECOVERED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(root.to_owned(), became);
    kept.map(|(_, layout)| layout)
}

/// How long a change waits for the next before `layout.json` is written,
/// so changes that come together (a theme's colours, a drag's end, a
/// toggle's two keys) write it once.
const WRITE_AFTER: Duration = Duration::from_millis(1000);

/// The longest a change waits while others keep coming, which a crash
/// would lose with them.
const WRITE_BY: Duration = Duration::from_secs(5);

/// How long until changes a full disk or another program kept from being
/// written are tried again.
const WRITE_AGAIN: Duration = Duration::from_secs(10);

/// What's told of settings that can't be saved, and of those that are again.
type OnUnsaved = Box<dyn Fn(bool) + Send>;

static ON_UNSAVED: Mutex<Option<OnUnsaved>> = Mutex::new(None);

/// Has `tell` hear, from the writer's thread, `true` once the settings
/// can't be saved, and `false` once they are again.
pub fn on_unsaved(tell: impl Fn(bool) + Send + 'static) {
    *ON_UNSAVED.lock().unwrap_or_else(PoisonError::into_inner) = Some(Box::new(tell));
}

/// The writes that failed in a row. One alone isn't told: another program,
/// as an antivirus, may hold the file for a moment.
#[derive(Default)]
struct Failures(u32);

impl Failures {
    const TOLD: u32 = 2;

    /// Counts a write, and says what's to be told of it, if anything.
    fn count(&mut self, failed: bool) -> Option<bool> {
        let before = self.0;
        self.0 = if failed { before.saturating_add(1) } else { 0 };
        if self.0 == Self::TOLD {
            Some(true)
        } else {
            (!failed && before >= Self::TOLD).then_some(false)
        }
    }
}

/// Where a `layout.json` that wasn't one is kept, rather than lost under
/// the one key written next.
const SET_ASIDE: &str = "layout.json.unread";

/// Each data folder's layout with changes not yet written: the whole file
/// as it will be, or the changes alone while the file is there and can't be
/// read, and whether the folder was there (one gone since, as a test's,
/// isn't made again for it).
static PENDING: Mutex<BTreeMap<PathBuf, Waiting>> = Mutex::new(BTreeMap::new());

struct Waiting {
    /// None while the file can't be read: written then, the changes would
    /// take every other setting with them.
    layout: Option<serde_json::Value>,
    /// The changes made meanwhile, by key: a value, or none for one taken
    /// out.
    changes: BTreeMap<String, Option<serde_json::Value>>,
    folder: bool,
    /// How many changes it has had, by which the writer tells whether one
    /// came as it wrote.
    changed: u64,
    /// The keys the file was last written without, or as it had them before,
    /// for a secret in them that couldn't be sealed yet.
    held: BTreeSet<String>,
    /// What `changed` was then: nothing but `held` waits while it's the same.
    held_at: Option<u64>,
}

impl Waiting {
    fn new(root: &Path) -> Self {
        Self {
            layout: on_disk(root),
            changes: BTreeMap::new(),
            folder: root.is_dir(),
            changed: 0,
            held: BTreeSet::new(),
            held_at: None,
        }
    }

    /// The file as it's to be written, and its keys with a secret that can't
    /// be sealed yet ([`without`]); none while it can't be read.
    fn bytes(&mut self, root: &Path) -> Option<(Vec<u8>, BTreeSet<String>)> {
        if self.layout.is_none() {
            self.layout = on_disk(root);
        }
        let layout = self.layout.as_mut()?;
        for (key, value) in std::mem::take(&mut self.changes) {
            set_key(layout, &key, value);
        }
        // What keeps its secrets from a copy of the file (`kept_secrets`),
        // which never waits for the credential store here. Whether it answered
        // is seen first: an answer that comes in between has them held back
        // once more, not written in the clear.
        let early = unanswered(root);
        seal(root, layout);
        let held = if early {
            kept_secrets::plain_keys(layout)
        } else {
            BTreeSet::new()
        };
        let bytes = serde_json::to_vec(layout).expect("layout serializes");
        Some((bytes, held))
    }

    fn set(&mut self, key: &str, value: Option<serde_json::Value>) {
        self.changed += 1;
        match &mut self.layout {
            Some(layout) => set_key(layout, key, value),
            None => {
                self.changes.insert(key.to_owned(), value);
            }
        }
    }
}

/// What the credential store said, for the tests, which never ask it: none
/// while it hasn't answered, or the key. By data folder, not by thread, as the
/// writer's thread needs it too; one that isn't here answered it has none.
#[cfg(test)]
static STORES: Mutex<BTreeMap<PathBuf, Option<[u8; 32]>>> = Mutex::new(BTreeMap::new());

#[cfg(test)]
fn store_said(root: &Path) -> Option<Option<[u8; 32]>> {
    let stores = STORES.lock().unwrap_or_else(PoisonError::into_inner);
    stores.get(root).copied()
}

/// Whether the credential store hasn't said yet what seals `root`'s secrets.
#[cfg(not(test))]
fn unanswered(_root: &Path) -> bool {
    kept_secrets::unanswered()
}

#[cfg(test)]
fn unanswered(root: &Path) -> bool {
    store_said(root) == Some(None)
}

/// Seals the secrets of `layout`, of `root`, if the key is there.
#[cfg(not(test))]
fn seal(_root: &Path, layout: &mut serde_json::Value) {
    kept_secrets::seal(layout);
}

#[cfg(test)]
fn seal(root: &Path, layout: &mut serde_json::Value) {
    if let Some(Some(key)) = store_said(root) {
        kept_secrets::seal_all(&key, layout);
    }
}

/// Opens the person's own words in `layout`, of `root`, and leaves out and
/// tells those that don't open ([`kept_secrets::open_private`]).
#[cfg(not(test))]
pub(crate) fn open_private(
    _root: &Path,
    layout: &mut serde_json::Map<String, serde_json::Value>,
) -> Vec<(String, String)> {
    kept_secrets::open_private(layout)
}

#[cfg(test)]
pub(crate) fn open_private(
    root: &Path,
    layout: &mut serde_json::Map<String, serde_json::Value>,
) -> Vec<(String, String)> {
    kept_secrets::open_private_by(store_said(root).flatten().as_ref(), layout)
}

/// What's said when something isn't written over as it doesn't read
/// ([`reads`]).
pub(crate) const SEALED: &str =
    "What's kept there can't be opened on this PC now, so it isn't written over.";

/// Whether what `root`'s settings keep under `name` reads, so that it may be
/// written over, opened where it stands if it can be by now
/// ([`kept_secrets::reads`]): asked before any of the person's words, or a list
/// of secrets, is changed.
#[cfg(not(test))]
pub(crate) fn reads(_root: &Path, name: &str, kept: Option<&mut String>) -> bool {
    kept_secrets::reads(name, kept)
}

#[cfg(test)]
pub(crate) fn reads(root: &Path, name: &str, kept: Option<&mut String>) -> bool {
    kept_secrets::reads_by(|| store_said(root).flatten(), name, kept)
}

/// Every map of `prefs` that whoever edits asks [`reads`] of.
fn each_sealed(prefs: &mut Prefs, mut act: impl FnMut(&str, &mut String)) {
    let notes = prefs.notes_by_room.iter_mut();
    let maps = [
        &mut prefs.mt1_text,
        &mut prefs.ms1_text,
        &mut prefs.mq7_text,
        &mut prefs.mq11_text,
        &mut prefs.mr5_text,
    ];
    for (name, text) in notes.chain(maps.into_iter().flatten()) {
        if kept_secrets::is_sealed(text) {
            act(name, text);
        }
    }
}

/// Whether any of them is still sealed, as it is when the key wasn't there as
/// BACKCORD started.
pub(crate) fn any_sealed(prefs: &mut Prefs) -> bool {
    let mut any = false;
    each_sealed(prefs, |_, _| any = true);
    any
}

/// Opens those of them that open now, once the key came; the file has them
/// sealed, as it should.
pub(crate) fn reopen(root: &Path, prefs: &mut Prefs) {
    each_sealed(prefs, |name, text| {
        reads(root, name, Some(text));
    });
}

/// What the credential store of `root` says from now on, for a test.
#[cfg(test)]
pub(crate) fn store_says(root: &Path, key: Option<[u8; 32]>) {
    STORES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(root.to_owned(), key);
}

/// `bytes`, `root`'s layout to be written, with its keys `held` as the file
/// has them now, or left out: whole, as a list's secrets have no name to be
/// told apart by. None while the file can't be read.
fn without(root: &Path, bytes: &[u8], held: &BTreeSet<String>) -> Option<Vec<u8>> {
    let mut layout = layout_of(bytes)?;
    let before = on_disk(root)?;
    for key in held {
        set_key(&mut layout, key, before.get(key).cloned());
    }
    Some(serde_json::to_vec(&layout).expect("layout serializes"))
}

/// The keys of `root`'s settings that `layout.json` is still without, for a
/// secret in them that couldn't be sealed yet, for who reads the file: taken
/// before it's read, so what's written meanwhile isn't missed.
pub(crate) fn held_back(root: &Path) -> Vec<(String, serde_json::Value)> {
    let pending = pending();
    let Some(waiting) = pending.get(root) else {
        return Vec::new();
    };
    let value = |key: &String| Some((key.clone(), waiting.layout.as_ref()?.get(key)?.clone()));
    waiting.held.iter().filter_map(value).collect()
}

/// Has `to`, a copy just made of a data folder, get what that folder's
/// `file` was still without as the copy began ([`held_back`]). One with
/// another `layout.json` has them already, or was there before and keeps its
/// own settings.
pub(crate) fn carry_held(to: &Path, held: Vec<(String, serde_json::Value)>, file: Option<&[u8]>) {
    if held.is_empty() {
        return;
    }
    if !bytes_on_disk(to).is_ok_and(|copied| copied.as_deref() == file) {
        return;
    }
    for (key, value) in held {
        store(to, &key, value);
    }
}

/// Puts `value` under `key` of `layout`, or takes the key out.
fn set_key(layout: &mut serde_json::Value, key: &str, value: Option<serde_json::Value>) {
    match value {
        Some(value) => layout[key] = value,
        None => {
            if let Some(keys) = layout.as_object_mut() {
                keys.remove(key);
            }
        }
    }
}

fn pending() -> MutexGuard<'static, BTreeMap<PathBuf, Waiting>> {
    PENDING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Keeps `value` under `key` in `layout.json`, leaving the rest as it is:
/// written a second after the changes stop.
pub fn store(root: &Path, key: &str, value: impl serde::Serialize) {
    keep(root, key, value, false);
}

/// As [`store`], written at once, by the writer's thread: what a crash or a
/// kill straight after mustn't lose. A disk busy with other programs' writes
/// takes seconds to have `layout.json`, and a kill meanwhile lost it: it's noted
/// in [`NOTED`] first, without waiting for the disk.
pub fn store_now(root: &Path, key: &str, value: impl serde::Serialize) {
    keep(root, key, value, true);
}

/// What the thread that notes is to do.
enum Note {
    Keep(PathBuf, String, serde_json::Value),
    /// `layout.json` has all that was noted.
    Written(PathBuf),
    /// Answers once those before are done ([`finish_notes`]).
    Done(mpsc::Sender<()>),
}

/// The thread that notes what [`store_now`] keeps: the window's never waits
/// for a disk, and the writer's may be waiting for it.
fn noter() -> &'static mpsc::Sender<Note> {
    static NOTER: OnceLock<mpsc::Sender<Note>> = OnceLock::new();
    NOTER.get_or_init(|| {
        let (sender, notes) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("backcord-layout-now".into())
            .spawn(move || {
                while let Ok(note) = notes.recv() {
                    let noted = match note {
                        Note::Keep(root, key, value) => note_down(&root, &key, value),
                        Note::Written(root) => std::fs::remove_file(root.join(NOTED)),
                        Note::Done(done) => {
                            done.send(()).ok();
                            Ok(())
                        }
                    };
                    if let Err(error) = noted
                        && error.kind() != std::io::ErrorKind::NotFound
                    {
                        tracing::warn!(%error, "could not note a change of layout.json");
                    }
                }
            });
        if let Err(error) = spawned {
            tracing::warn!(%error, "no thread to note changes; layout.json alone has them");
        }
        sender
    })
}

/// Waits, not for ever, for the thread that notes to be done, as BACKCORD
/// ends: a note left beside a newer `layout.json` would be put over it at
/// the next start.
pub fn finish_notes() {
    const LONGEST: std::time::Duration = std::time::Duration::from_secs(1);
    let (sender, done) = mpsc::channel();
    if noter().send(Note::Done(sender)).is_ok() && done.recv_timeout(LONGEST).is_err() {
        tracing::warn!("the last changes of layout.json are still being noted");
    }
}

/// Puts `key` in [`NOTED`], whole and in its place at once.
fn note_down(root: &Path, key: &str, value: serde_json::Value) -> std::io::Result<()> {
    let mut noted = serde_json::Map::new();
    if let Some(serde_json::Value::Object(before)) = noted_on_disk(root) {
        noted = before;
    }
    noted.insert(key.to_owned(), value);
    let beside = root.join("layout.json.now.tmp");
    std::fs::write(&beside, serde_json::to_vec(&noted)?)?;
    std::fs::rename(&beside, root.join(NOTED))
}

fn noted_on_disk(root: &Path) -> Option<serde_json::Value> {
    layout_of(&std::fs::read(root.join(NOTED)).ok()?)
}

/// The data folders whose `layout.json` was written with all that was noted:
/// a note still there is older, from a thread behind on a busy disk, and put
/// back it undid a mute.
static OUTDATED: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

fn outdated() -> MutexGuard<'static, BTreeSet<PathBuf>> {
    OUTDATED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Puts what was noted, and `layout.json` may not have, in `layout`.
fn put_noted(root: &Path, layout: &mut serde_json::Value) {
    if outdated().contains(root) {
        return;
    }
    if let Some(serde_json::Value::Object(noted)) = noted_on_disk(root) {
        for (key, value) in noted {
            set_key(layout, &key, Some(value));
        }
    }
}

fn keep(root: &Path, key: &str, value: impl serde::Serialize, now: bool) {
    // A chat window (Pop Out Chat) leaves the file to the main window.
    if sysplus_held(key) || crate::chatwin::is_child() {
        return;
    }
    let value = serde_json::to_value(value).expect("layout values serialize");
    let mut pending = pending();
    // With the changes held: written meanwhile, one noted after would stay.
    if now {
        noter()
            .send(Note::Keep(root.to_owned(), key.to_owned(), value.clone()))
            .ok();
    }
    pending
        .entry(root.to_owned())
        .or_insert_with(|| Waiting::new(root))
        .set(key, Some(value));
    // After the file was read just above, without an older note.
    if now {
        outdated().remove(root);
    }
    drop(pending);
    writer().send(now).ok();
}

/// Keeps `value` under `inner` of the map kept under `key`, leaving the
/// map's others as they are, for one who hasn't the map at hand as BACKCORD
/// closes. A file that can't be read now is left alone.
pub fn store_in(root: &Path, key: &str, inner: &str, value: impl serde::Serialize) {
    if sysplus_held(key) || crate::chatwin::is_child() {
        return;
    }
    let value = serde_json::to_value(value).expect("layout values serialize");
    let mut pending = pending();
    let waiting = pending
        .entry(root.to_owned())
        .or_insert_with(|| Waiting::new(root));
    let mut map = waiting
        .layout
        .as_ref()
        .and_then(|layout| layout.get(key))
        .cloned()
        .unwrap_or_else(|| serde_json::Value::Object(Default::default()));
    if waiting.layout.is_none() || !map.is_object() {
        return;
    }
    map[inner] = value;
    waiting.set(key, Some(map));
    drop(pending);
    writer().send(false).ok();
}

/// Takes `key` out of `layout.json`, so it reads as its default: written
/// a second after the changes stop, as [`store`]'s.
pub fn forget(root: &Path, key: &str) {
    if sysplus_held(key) || crate::chatwin::is_child() {
        return;
    }
    pending()
        .entry(root.to_owned())
        .or_insert_with(|| Waiting::new(root))
        .set(key, None);
    writer().send(false).ok();
}

thread_local! {
    /// Safe Mode's hold on `layout.json`: whether it's noting the keys
    /// changed now, and the keys noted, whose changes aren't written.
    static SYSPLUS_HELD: std::cell::RefCell<(bool, BTreeSet<String>)> =
        const { std::cell::RefCell::new((false, BTreeSet::new())) };
}

/// Safe Mode turns the plugins off for the run without keeping that: while
/// `noting`, the keys the window's thread stores or forgets are noted and
/// not written, and afterwards those keys stay unwritten on that thread,
/// so the file keeps the switches it turned off as they were. The other
/// keys are written as ever.
pub fn sysplus_hold(noting: bool) {
    SYSPLUS_HELD.with_borrow_mut(|held| held.0 = noting);
}

/// Runs `change` with nothing held ([`sysplus_hold`]): what it stores is
/// written, and the keys held stay so afterwards.
pub fn sysplus_unheld(change: impl FnOnce()) {
    let held = SYSPLUS_HELD.take();
    change();
    SYSPLUS_HELD.set(held);
}

/// Whether a change to `key` is left out of the file ([`sysplus_hold`]).
fn sysplus_held(key: &str) -> bool {
    SYSPLUS_HELD.with_borrow_mut(|(noting, keys)| {
        if *noting {
            keys.insert(key.to_owned());
        }
        *noting || keys.contains(key)
    })
}

/// `root`'s settings as they are now, with the changes not written yet, for
/// a copy of them (`settings/backup/copies.rs`); none while they can't be
/// read, or in a chat window, which leaves them to the main one.
pub(crate) fn snapshot(root: &Path) -> Option<serde_json::Value> {
    if crate::chatwin::is_child() {
        return None;
    }
    let now = pending()
        .entry(root.to_owned())
        .or_insert_with(|| Waiting::new(root))
        .layout
        .clone();
    writer().send(false).ok();
    now
}

/// The file as it is, its old names aside ([`take_old_names`]), so every
/// write has those of now: an empty layout for a missing one, one that isn't a
/// layout set aside for its last copy, and none for one that's there and can't be read.
fn on_disk(root: &Path) -> Option<serde_json::Value> {
    let empty = || serde_json::Value::Object(Default::default());
    let bytes = match bytes_on_disk(root) {
        Ok(Some(bytes)) => bytes,
        // Its disk was pulled out: taken for a missing file, the change alone
        // would be written over every other setting once it's back.
        Ok(None) if kept_file::disk_gone(root) => {
            tracing::warn!("layout.json's disk isn't there; its changes wait");
            return None;
        }
        Ok(None) => b"{}".to_vec(),
        Err(error) => {
            tracing::warn!(%error, "layout.json can't be read; its changes wait");
            return None;
        }
    };
    let mut layout = layout_of(&bytes)
        .or_else(|| recover(root))
        .unwrap_or_else(empty);
    put_noted(root, &mut layout);
    take_old_names(&mut layout);
    Some(layout)
}

/// The thread that writes the layouts a while after their last change, or
/// at once when told so.
fn writer() -> &'static mpsc::Sender<bool> {
    static WRITER: OnceLock<mpsc::Sender<bool>> = OnceLock::new();
    WRITER.get_or_init(|| {
        let (sender, changes) = mpsc::channel::<bool>();
        let spawned = std::thread::Builder::new()
            .name("backcord-layout".into())
            .spawn(move || {
                let mut failures = Failures::default();
                loop {
                    // Those that couldn't be written are tried again even
                    // with no other change.
                    let next = if failures.0 == 0 {
                        changes.recv().map(Some).map_err(Into::into)
                    } else {
                        changes.recv_timeout(WRITE_AGAIN).map(Some)
                    };
                    let mut now = match next {
                        Ok(now) => now,
                        Err(mpsc::RecvTimeoutError::Timeout) => None,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    };
                    let changed = now.is_some();
                    // Each change waits out the next, up to a point.
                    let first = std::time::Instant::now();
                    while now == Some(false)
                        && first.elapsed() < WRITE_BY
                        && let Ok(next) = changes.recv_timeout(WRITE_AFTER)
                    {
                        now = Some(next);
                    }
                    ask_for_key();
                    if let Some(unsaved) = failures.count(write_waiting(None))
                        && let Some(tell) =
                            &*ON_UNSAVED.lock().unwrap_or_else(PoisonError::into_inner)
                    {
                        tell(unsaved);
                    }
                    if changed {
                        crate::settings::backup::copies::written();
                    }
                }
            });
        if let Err(error) = spawned {
            tracing::warn!(%error, "no layout writer; changes are written as they're read");
        }
        sender
    })
}

/// Writes `root`'s waiting changes now; whether none is left waiting, as
/// a full disk leaves them. A secret that waits for the credential store's
/// first answer isn't counted: the writer writes it once that's there.
pub fn flush(root: &Path) -> bool {
    // One being written stays among those waiting until it's in its place.
    if pending().contains_key(root) {
        write_waiting(Some(root));
    }
    pending()
        .get(root)
        .is_none_or(|waiting| waiting.held_at == Some(waiting.changed))
}

/// Writes every waiting change now, as the window ends.
pub fn flush_all() {
    ask_for_key();
    write_waiting(None);
}

/// Asks the credential store for the key a change waiting to be written is to
/// be sealed with, before anything is held: it takes seconds where it fails,
/// and asked as the changes were held, it froze the window at its next one.
/// Not on the window's thread, but as it ends.
fn ask_for_key() {
    if cfg!(test) || !kept_secrets::waits() {
        return;
    }
    let secret = pending()
        .values()
        .any(|waiting| waiting.layout.as_ref().is_none_or(kept_secrets::has_plain));
    if secret {
        kept_secrets::ask();
    }
}

/// Held by the one writing `layout.json`, so two don't write one file at once.
static WRITING: Mutex<()> = Mutex::new(());

/// Writes `only`'s waiting changes, or everyone's. The window's thread
/// keeps changes meanwhile without waiting: a disk busy with another
/// program's writes takes seconds to have the file, so nothing it needs is
/// held then. What changed meanwhile, and what a full disk or a scanner
/// holding the file kept from being written, or read first, waits for the
/// next change, the writer's next try, or the end. Whether anything was
/// kept so. A secret typed before the credential store's first answer isn't
/// written in the clear: its key stays as the file had it, and it waits for
/// the writer, which asks.
fn write_waiting(only: Option<&Path>) -> bool {
    let _writing = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    let mut ready = Vec::new();
    let mut failed = false;
    pending().retain(|root, waiting| {
        if only.is_some_and(|only| only != root) {
            return true;
        }
        if waiting.folder && !root.is_dir() {
            // On a disk pulled out, it may be back: the changes wait for it.
            let away = kept_file::disk_gone(root);
            failed |= away;
            return away;
        }
        // The file has all but what waits for that answer.
        if waiting.held_at == Some(waiting.changed) && unanswered(root) {
            return true;
        }
        waiting.held_at = None;
        if let Some((bytes, held)) = waiting.bytes(root) {
            ready.push((root.clone(), bytes, held, waiting.changed));
        } else {
            failed = true;
        }
        true
    });
    for (root, bytes, held, changed) in ready {
        let bytes = if held.is_empty() {
            bytes
        } else if let Some(bytes) = without(&root, &bytes, &held) {
            bytes
        } else {
            failed = true;
            continue;
        };
        if let Err(error) = backcord_core::layout_file::write(&root, &bytes) {
            tracing::warn!(%error, "could not keep the window's layout");
            failed = true;
            continue;
        }
        let mut pending = pending();
        let Some(waiting) = pending.get_mut(&root) else {
            continue;
        };
        let whole = held.is_empty();
        let last = waiting.changed == changed;
        waiting.held_at = (last && !whole).then_some(changed);
        waiting.held = held;
        if !whole {
            // It asks for the key first, and waits for it.
            writer().send(false).ok();
        }
        if last {
            if whole {
                pending.remove(&root);
            }
            outdated().insert(root.clone());
            noter().send(Note::Written(root)).ok();
        }
    }
    failed
}

#[cfg(test)]
mod writing {
    use super::*;

    #[test]
    fn changes_together_write_once_and_reading_writes_them_first() {
        const OLD: &str = r#"{"theme": "sakura"}"#;
        // The writer is every test's: one whose own changes waited long
        // enough has it write these at once too, so not each try counts.
        let folder = (0..20)
            .find_map(|_| {
                let folder = tempfile::tempdir().expect("a folder");
                let root = folder.path();
                std::fs::write(root.join(LAYOUT), OLD).expect("the layout");
                store(root, "members_hidden", true);
                store(root, "zoom", 1.25);
                let on_disk = std::fs::read_to_string(root.join(LAYOUT)).expect("the file");
                (on_disk == OLD).then_some(folder)
            })
            .expect("changes wait before they're written");
        let root = folder.path();
        let layout = Layout::read(root);
        assert!(layout.members_hidden);
        assert_eq!(layout.zoom, Some(1.25));
        assert_eq!(layout.theme.as_deref(), Some("sakura"), "the rest kept");
    }

    #[test]
    fn a_secret_typed_before_the_store_answers_is_never_written_in_the_clear() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        let said = |answer: Option<[u8; 32]>| {
            STORES
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(root.to_owned(), answer);
        };
        let file = || std::fs::read_to_string(root.join(LAYOUT)).expect("the file");
        let kept = || layout_of(file().as_bytes()).expect("a layout");
        let key = [3; 32];
        let mut before = serde_json::json!({"theme": "sakura", "tenor_key": "PLACEHOLDER-OLD"});
        kept_secrets::seal_all(&key, &mut before);
        std::fs::write(root.join(LAYOUT), before.to_string()).expect("the layout");

        said(None);
        store(root, "zoom", 1.25);
        store(root, "tenor_key", "PLACEHOLDER-NEW");
        store(root, "deepl_key", "PLACEHOLDER-NEW");
        assert!(flush(root), "the disk kept nothing from being written");
        assert!(!file().contains("PLACEHOLDER"), "{}", file());
        let now = kept();
        assert_eq!(now["zoom"], 1.25, "the rest is written");
        assert_eq!(now["tenor_key"], before["tenor_key"], "as it was");
        assert_eq!(now.get("deepl_key"), None, "left out");
        assert!(pending().contains_key(root), "still to be written");
        let held = held_back(root);
        assert_eq!(held.len(), 2, "who reads the file has them");
        assert!(held.iter().all(|(_, value)| value == "PLACEHOLDER-NEW"));
        let read = Layout::read(root).prefs.deepl_key;
        assert_eq!(read.as_deref(), Some("PLACEHOLDER-NEW"));
        // A copy of the folder (Make Portable) gets them, one of its own not.
        let (copy, other) = (tempfile::tempdir(), tempfile::tempdir());
        let (copy, other) = (copy.expect("a folder"), other.expect("a folder"));
        let as_was = file();
        std::fs::write(copy.path().join(LAYOUT), &as_was).expect("the copy");
        std::fs::write(other.path().join(LAYOUT), "{}").expect("the layout");
        for to in [copy.path(), other.path()] {
            STORES
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(to.to_owned(), Some(key));
            carry_held(to, held.clone(), Some(as_was.as_bytes()));
            assert!(flush(to));
        }
        let copied = std::fs::read(copy.path().join(LAYOUT)).expect("the copy");
        let copied = layout_of(&copied).expect("a layout");
        assert!(
            copied["deepl_key"]
                .as_str()
                .is_some_and(kept_secrets::is_sealed)
        );
        let own = std::fs::read_to_string(other.path().join(LAYOUT)).expect("the layout");
        assert_eq!(own, "{}");

        said(Some(key));
        assert!(flush(root));
        assert!(!file().contains("PLACEHOLDER"), "{}", file());
        let now = kept();
        for name in ["tenor_key", "deepl_key"] {
            assert!(now[name].as_str().is_some_and(kept_secrets::is_sealed));
        }
        assert_ne!(now["tenor_key"], before["tenor_key"], "the new one");
        assert!(!pending().contains_key(root), "nothing left");
        assert!(held_back(root).is_empty());

        // A store that answered it has none: as written, as ever.
        STORES
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(root);
        store(root, "deepl_key", "PLACEHOLDER-NEW");
        assert!(flush(root));
        assert_eq!(kept()["deepl_key"], "PLACEHOLDER-NEW");
    }

    #[test]
    fn a_lock_just_set_outlives_a_damaged_file() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        std::fs::write(root.join(LAST), "{}").expect("the last start's");
        store_now(root, "app_lock_password_hash", "a");
        copy_lock(root);
        finish_notes();
        std::fs::write(root.join(LAYOUT), [0; 64]).expect("a power cut");
        let layout = Layout::read(root);
        assert_eq!(layout.prefs.app_lock_password_hash.as_deref(), Some("a"));
    }

    /// The copy a start keeps is written off the window's thread: a lock set
    /// meanwhile is in the copy left, and a file damaged meanwhile has it.
    #[test]
    fn the_copy_of_a_start_never_lands_over_a_newer_one() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        let before = br#"{"theme":"sakura"}"#;
        std::fs::write(root.join(LAYOUT), before).expect("the layout");
        // On its way still, as on a busy disk.
        lasts().insert(root.to_owned(), before.to_vec());
        store_now(root, "app_lock_password_hash", "a");
        copy_lock(root);
        finish_last();
        let last = std::fs::read_to_string(root.join(LAST)).expect("the copy");
        assert!(last.contains("app_lock_password_hash"), "{last}");
        // Another on its way as the file is damaged: it's what comes back.
        finish_notes();
        lasts().insert(
            root.to_owned(),
            br#"{"theme":"discord","app_lock_password_hash":"b"}"#.to_vec(),
        );
        std::fs::write(root.join(LAYOUT), [0; 64]).expect("a power cut");
        let layout = Layout::read(root);
        assert_eq!(layout.theme.as_deref(), Some("discord"));
        assert_eq!(layout.prefs.app_lock_password_hash.as_deref(), Some("b"));
    }

    #[test]
    fn no_note_outlives_the_end() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        for zoom in 0..20 {
            store_now(root, "zoom", zoom);
        }
        flush(root);
        finish_notes();
        assert!(root.join(LAYOUT).exists() && !root.join(NOTED).exists());
    }

    /// Muted in a call and killed while the disk was busy, BACKCORD started
    /// again with the microphone open.
    #[test]
    fn a_kill_while_the_disk_is_busy_keeps_what_was_stored_now() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        std::fs::write(root.join(LAYOUT), r#"{"theme": "sakura"}"#).expect("the layout");
        let hushed = |muted| {
            let left = Hushed {
                muted,
                deafened: false,
            };
            BTreeMap::from([("20".to_owned(), left)])
        };
        let there = |name: &str, muted: bool| {
            let has = format!(r#""muted":{muted}"#);
            std::fs::read_to_string(root.join(name)).is_ok_and(|file| file.contains(&has))
        };
        let until = |done: &dyn Fn() -> bool| {
            for _ in 0..500 {
                if done() {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            false
        };
        // The disk is busy: nothing gets to write layout.json.
        let busy = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
        store_now(root, "hushed", hushed(false));
        store_now(root, "hushed", hushed(true));
        assert!(until(&|| there(NOTED, true)));
        assert!(!there(LAYOUT, true));
        // Killed here: the next start has what's in the folder.
        let next = tempfile::tempdir().expect("a folder");
        for name in [LAYOUT, NOTED] {
            std::fs::copy(root.join(name), next.path().join(name)).expect("copied");
        }
        drop(busy);
        let layout = Layout::read(next.path());
        assert_eq!(layout.joins(Some("20")), (false, false), "it joins muted");
        assert_eq!(layout.theme.as_deref(), Some("sakura"), "the rest kept");
        // The next change writes it with the others, and the note goes.
        store(next.path(), "members_hidden", true);
        assert!(flush(next.path()));
        assert!(until(&|| !next.path().join(NOTED).exists()));
        assert_eq!(Layout::read(next.path()).joins(Some("20")), (false, false));
        assert!(until(&|| there(LAYOUT, true) && !root.join(NOTED).exists()));
    }

    /// The thread that notes was behind: an older mute came back over the
    /// one written since, and the next change kept it.
    #[test]
    fn an_older_note_never_comes_back_over_what_was_written() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        let hushed = |muted| {
            let left = Hushed {
                muted,
                deafened: false,
            };
            BTreeMap::from([("20".to_owned(), left)])
        };
        store_now(root, "hushed", hushed(false));
        assert!(flush(root));
        for _ in 0..500 {
            if !root.join(NOTED).exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let late = serde_json::json!({ "hushed": hushed(true) });
        std::fs::write(root.join(NOTED), late.to_string()).expect("the late note");
        let left = |layout: Layout| layout.hushed.get("20").map(|left| left.muted);
        assert_eq!(left(Layout::read(root)), Some(false));
        store(root, "members_hidden", true);
        assert_eq!(left(Layout::read(root)), Some(false), "nor kept");
    }

    /// The data folder moved (made portable, say): the pictures kept by
    /// their whole paths are found in it; one that isn't there stays as it
    /// was written.
    #[test]
    fn pictures_are_found_in_a_data_folder_that_moved() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        let old = |name: &str| {
            let path = root.join("before").join(name);
            path.to_string_lossy().into_owned()
        };
        let layout = serde_json::json!({
            "backdrop": old("backdrop.png"),
            "home_icon": old("home-icon.webp"),
        });
        std::fs::write(root.join(LAYOUT), layout.to_string()).expect("the layout");
        std::fs::write(root.join("backdrop.png"), b"picture").expect("the picture");
        let prefs = Layout::read(root).prefs;
        let here = root.join("backdrop.png").to_string_lossy().into_owned();
        assert_eq!(prefs.backdrop, Some(here));
        assert_eq!(prefs.home_icon, Some(old("home-icon.webp")));
    }

    /// Changes made from many threads while others write: the last of each
    /// key is on the disk in the end, none lost to a write under way.
    #[test]
    fn a_change_during_a_write_is_kept() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        std::thread::scope(|threads| {
            threads.spawn(|| {
                for _ in 0..60 {
                    flush(root);
                }
            });
            for step in 1..=200 {
                store(root, "zoom", f64::from(step));
            }
        });
        flush(root);
        assert!(!pending().contains_key(root), "all written");
        let kept = std::fs::read(root.join(LAYOUT)).expect("the file");
        let kept: serde_json::Value = serde_json::from_slice(&kept).expect("a layout");
        assert_eq!(kept["zoom"], 200.0);
    }

    #[test]
    fn a_file_that_isnt_a_layout_is_set_aside_not_overwritten() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        std::fs::write(root.join(LAYOUT), b"{\"theme\": \"sak").expect("the layout");
        store(root, "zoom", 1.25);
        flush(root);
        let aside = std::fs::read(root.join(SET_ASIDE)).expect("set aside");
        assert_eq!(aside, b"{\"theme\": \"sak");
        assert_eq!(Layout::read(root).zoom, Some(1.25));
    }

    #[test]
    fn a_broken_file_comes_back_as_the_last_start_read_it() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        let good = r#"{"theme": "sakura", "first_version": "1.0.0"}"#;
        std::fs::write(root.join(LAYOUT), good).expect("the layout");
        Layout::open(root, "1.0.0");
        assert_eq!(take_recovered(root), None);

        // As a power cut can leave it.
        std::fs::write(root.join(LAYOUT), [0_u8; 64]).expect("the layout");
        let layout = Layout::open(root, "1.0.0");
        assert_eq!(layout.theme.as_deref(), Some("sakura"));
        assert_eq!(
            std::fs::read(root.join(SET_ASIDE)).expect("aside"),
            [0_u8; 64]
        );
        assert_eq!(
            std::fs::read_to_string(root.join(LAYOUT)).expect("back"),
            good
        );
        assert_eq!(take_recovered(root), Some(Recovered::Restored));
        assert_eq!(take_recovered(root), None, "told once");
    }

    #[test]
    fn a_start_reads_its_settings_once() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        let first = r#"{"theme": "sakura", "first_version": "1.0.0"}"#;
        std::fs::write(root.join(LAYOUT), first).expect("the layout");
        Layout::read(root).hand_over(root);
        // Another file, to tell the layout read first from one read again.
        let other = r#"{"theme": "discord", "first_version": "1.0.0"}"#;
        std::fs::write(root.join(LAYOUT), other).expect("the layout");
        let theme = |root: &Path| Layout::open(root, "1.0.0").theme;
        assert_eq!(theme(root).as_deref(), Some("sakura"));
        assert_eq!(theme(root).as_deref(), Some("discord"), "taken once");
        // One read from another folder is no window's here.
        let elsewhere = tempfile::tempdir().expect("a folder");
        Layout::read(elsewhere.path()).hand_over(elsewhere.path());
        assert_eq!(theme(root).as_deref(), Some("discord"));
    }

    /// What a start keeps for the next is what it read and parsed, not the
    /// file read again: one damaged in between doesn't take the good copy's
    /// place, and one damaged at the start still comes back.
    #[test]
    fn a_start_keeps_the_layout_it_read() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        let good = r#"{"theme": "sakura", "first_version": "1.0.0"}"#;
        std::fs::write(root.join(LAYOUT), good).expect("the layout");
        Layout::read(root).hand_over(root);
        std::fs::write(root.join(LAYOUT), b"").expect("damaged");
        let layout = Layout::open(root, "1.0.0");
        assert!(layout.found.is_none(), "let go");
        let last = || {
            finish_last();
            std::fs::read_to_string(root.join(LAST)).expect("the copy")
        };
        assert_eq!(last(), good);
        assert_eq!(Layout::open(root, "1.0.0").theme.as_deref(), Some("sakura"));
        assert_eq!(last(), good);
    }

    #[test]
    fn a_snapshot_has_the_changes_not_written_yet() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        std::fs::write(root.join(LAYOUT), r#"{"theme": "sakura"}"#).expect("the layout");
        store(root, "zoom", 1.25);
        let now = snapshot(root).expect("the settings");
        assert_eq!(now, serde_json::json!({ "theme": "sakura", "zoom": 1.25 }));
    }

    #[test]
    fn a_broken_file_without_a_copy_starts_with_the_defaults_and_says_so() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        std::fs::write(root.join(LAYOUT), b"").expect("the layout");
        assert_eq!(Layout::read(root).theme, None);
        assert!(root.join(SET_ASIDE).exists(), "kept");
        assert_eq!(take_recovered(root), Some(Recovered::Reset));
    }

    #[test]
    fn a_change_that_couldnt_be_written_is_written_later() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        // A folder in the file's place: nothing can be written there.
        std::fs::create_dir(root.join(LAYOUT)).expect("in the way");
        store(root, "zoom", 1.25);
        flush(root);
        std::fs::remove_dir(root.join(LAYOUT)).expect("out of the way");
        assert_eq!(Layout::read(root).zoom, Some(1.25));
    }

    /// A file that's there and can't be read isn't taken for an empty one:
    /// the changes wait, and go into what it holds once it reads.
    #[test]
    fn a_change_while_the_file_cant_be_read_keeps_the_other_settings() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        // A folder in the file's place reads as nothing does.
        std::fs::create_dir(root.join(LAYOUT)).expect("in the way");
        store(root, "zoom", 1.25);
        forget(root, "compact");
        flush(root);
        // The writer, every test's, mustn't look between the two: with no
        // file at all it rightly begins a new one.
        let writing = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
        std::fs::remove_dir(root.join(LAYOUT)).expect("out of the way");
        std::fs::write(
            root.join(LAYOUT),
            r#"{"theme": "sakura", "compact": true, "zoom": 2.0}"#,
        )
        .expect("the layout");
        drop(writing);
        let layout = Layout::read(root);
        assert_eq!(layout.theme.as_deref(), Some("sakura"), "not erased");
        assert_eq!(layout.zoom, Some(1.25));
        assert!(!layout.prefs.compact);
    }

    /// A folder that can't be written to, and a disk without room: the old
    /// file stays whole, the change waits, and is written once it can be.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_read_only_folder_or_a_full_disk_loses_nothing() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        let old = r#"{"theme":"sakura"}"#;
        std::fs::write(root.join(LAYOUT), old).expect("the layout");
        let on_disk = || std::fs::read_to_string(root.join(LAYOUT)).expect("the layout");
        let beside = root.join("layout.json.tmp");
        let mode = |mode| {
            std::fs::set_permissions(root, std::fs::Permissions::from_mode(mode)).expect("a mode");
        };

        mode(0o555);
        // Root writes anywhere: nothing to test as it.
        if std::fs::write(&beside, "").is_err() {
            store_now(root, "zoom", 1.25);
            assert!(!flush(root), "it waits");
            assert_eq!(on_disk(), old);
        }
        mode(0o755);
        assert!(flush(root) || !pending().contains_key(root));

        // The writer's own thread, woken by the first half, may be the one
        // that meets the full disk, and takes it away with its failed write.
        let failed = (0..20).any(|_| {
            std::fs::write(root.join(LAYOUT), old).expect("the layout");
            std::fs::remove_file(&beside).ok();
            // Every write there says the disk is full.
            symlink("/dev/full", &beside).expect("a full disk");
            store(root, "zoom", 1.5);
            write_waiting(Some(root))
        });
        assert!(failed, "told as failed");
        assert_eq!(on_disk(), old);
        // Gone with the write that failed.
        std::fs::remove_file(&beside).ok();
        assert!(flush(root));
        let layout = Layout::read(root);
        assert_eq!(layout.zoom, Some(1.5));
        assert_eq!(layout.theme.as_deref(), Some("sakura"));
    }

    /// A disk that takes seconds over a write, here a pipe nobody empties:
    /// settings go on changing without waiting for it, the file there stays
    /// whole, and the last change is written once the disk is back.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_very_slow_disk_holds_up_no_change() {
        use std::os::unix::fs::OpenOptionsExt as _;
        const O_NONBLOCK: i32 = 0o4000;
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        let old = r#"{"theme":"sakura"}"#;
        std::fs::write(root.join(LAYOUT), old).expect("the layout");
        let beside = root.join("layout.json.tmp");
        let made = std::process::Command::new("mkfifo").arg(&beside).status();
        assert!(made.expect("mkfifo runs").success());
        store(root, "zoom", 1.25);
        let theirs = root.to_owned();
        let writing = std::thread::spawn(move || flush(&theirs));
        std::thread::sleep(Duration::from_millis(300));
        assert!(!writing.is_finished(), "the disk holds the write");

        let (done, waited) = std::sync::mpsc::channel();
        let theirs = root.to_owned();
        std::thread::spawn(move || {
            for zoom in [1.0, 1.1, 1.25, 1.5] {
                store(&theirs, "zoom", zoom);
            }
            done.send(()).ok();
        });
        let changed = waited.recv_timeout(Duration::from_secs(10));
        assert!(changed.is_ok(), "a change waited for the disk");
        let on_disk = std::fs::read_to_string(root.join(LAYOUT)).expect("the layout");
        assert_eq!(on_disk, old);

        // The disk is back; the write it held fails, its file moved away.
        let pipe = root.join("pipe");
        std::fs::rename(&beside, &pipe).expect("the pipe");
        let _emptied = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(O_NONBLOCK)
            .open(&pipe)
            .expect("the pipe");
        writing.join().expect("the write ends");
        assert!(flush(root) || !pending().contains_key(root));
        let layout = Layout::read(root);
        assert_eq!(layout.zoom, Some(1.5));
        assert_eq!(layout.theme.as_deref(), Some("sakura"));
    }

    /// BACKCORD's folder on a disk pulled out: the change waits, and isn't
    /// taken for all there is to write.
    #[cfg(windows)]
    #[test]
    fn a_change_on_a_disk_pulled_out_waits_for_it() {
        let Some(gone) = ('D'..='Z')
            .map(|letter| PathBuf::from(format!("{letter}:\\")))
            .find(|disk| !disk.is_dir())
        else {
            return;
        };
        let root = gone.join("BACKCORD-test");
        store(&root, "zoom", 1.25);
        assert!(!flush(&root), "it waits");
        let waits = |waiting: &Waiting| {
            waiting.layout.is_none()
                && waiting.changes.get("zoom") == Some(&Some(serde_json::json!(1.25)))
        };
        assert!(pending().get(&root).is_some_and(waits));
        // One read before the disk went waits as well.
        if let Some(waiting) = pending().get_mut(&root) {
            waiting.folder = true;
        }
        assert!(!flush(&root), "it still waits");
        pending().remove(&root);
    }

    #[test]
    fn settings_that_cant_be_saved_are_told_once_and_so_is_their_return() {
        let mut failures = Failures::default();
        let told =
            [true, false, true, true, true, false, false].map(|failed| failures.count(failed));
        let (none, unsaved, saved) = (None, Some(true), Some(false));
        assert_eq!(told, [none, none, none, unsaved, none, saved, none]);
    }

    /// One key of the wrong kind among thousands of others: only it goes,
    /// without reading the whole file again for each.
    #[test]
    fn a_layout_of_many_keys_with_a_wrong_one_reads_at_once() {
        let mut keys: serde_json::Map<String, serde_json::Value> = (0..20_000)
            .map(|key| (format!("unknown {key}"), serde_json::json!([key])))
            .collect();
        keys.insert("zoom".into(), "not a number".into());
        keys.insert("theme".into(), "sakura".into());
        let started = std::time::Instant::now();
        let layout = Layout::lenient(serde_json::Value::Object(keys));
        assert_eq!(
            (layout.theme.as_deref(), layout.zoom),
            (Some("sakura"), None)
        );
        let took = started.elapsed();
        assert!(took < Duration::from_secs(20), "{took:?}");
    }

    /// A damaged `layout.json`, as text and as values of the wrong kind:
    /// the window still starts, and what was there is set aside or stays.
    /// See backcord-discord's broken.rs.
    #[test]
    fn broken_data_layouts_still_open_the_window() {
        use crate::broken::{MIB, throw, throw_json};
        let layout = serde_json::json!({
            "theme": "sakura", "zoom": 1.25, "compact": true, "picker_width": 500.0,
            "first_version": "1.0.0", "reactions": {"👍": 3}, "show_reactions": false,
        });
        let folder = tempfile::tempdir().expect("a folder");
        let text = serde_json::to_vec(&layout).expect("json");
        throw("layout files", vec![text], 32 * MIB, move |data| {
            let root = folder.path();
            std::fs::write(root.join(LAYOUT), data).expect("the layout");
            std::fs::remove_file(root.join(SET_ASIDE)).ok();
            Layout::read(root);
            take_recovered(root);
            let kept = [LAYOUT, SET_ASIDE]
                .iter()
                .any(|name| std::fs::read(root.join(name)).is_ok_and(|kept| kept == data));
            assert!(kept, "what couldn't be read isn't lost");
        });
        throw_json("layout values", vec![layout], 32 * MIB, |value| {
            Layout::lenient(value.clone());
        });
    }

    #[test]
    fn a_new_picker_width_wins_over_the_old_key() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        std::fs::write(root.join(LAYOUT), br#"{"gif_picker_width":500.0}"#).expect("the layout");
        assert_eq!(Layout::read(root).picker_width, Some(500.0));
        store(root, "picker_width", 700.0);
        assert_eq!(Layout::read(root).picker_width, Some(700.0));
    }

    #[test]
    fn show_reactions_and_the_reaction_counts_keep_their_own_keys() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        store(root, "reactions", HashMap::from([("👍".to_owned(), 3_u32)]));
        store(root, "show_reactions", false);
        let layout = Layout::read(root);
        assert_eq!(layout.reactions.get("👍"), Some(&3));
        assert_eq!(layout.prefs.reactions, Some(false));
    }

    #[test]
    fn the_writer_writes_a_while_after_the_last_change() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        store(root, "zoom", 1.25);
        // Other tests' changes wait out theirs too, and go to a disk that
        // may be busy.
        let written = (0..1200).any(|_| {
            std::thread::sleep(WRITE_AFTER / 10);
            std::fs::read_to_string(root.join(LAYOUT)).is_ok_and(|file| file.contains("1.25"))
        });
        assert!(written);
    }
}
