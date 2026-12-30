//! Message Logger's log: each message deleted or edited that it caught,
//! in any channel, with what it said, its files and whether it mentioned
//! this account (a ghost ping). It lives in memory, up to [`MOST`]
//! entries, and while Settings keep it, on disk encrypted for the login
//! (`backcord_discord::cache::message_log`), with the deleted messages'
//! files beside it in the space Settings give them. The Discord side adds
//! to it (`discord_text/logger.rs`); the window's Message Log reads it
//! through [`entries`] and [`version`].

use std::{
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    sync::{
        Arc, Mutex, PoisonError, RwLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use backcord_discord::cache;
use serde::{Deserialize, Serialize};

/// The most entries kept: the oldest go first.
pub const MOST: usize = 5000;
/// The space the deleted messages' files may take, in MB, as Settings
/// offer it, and how much unless chosen.
pub const FILE_BUDGETS_MB: [u64; 5] = [100, 250, 500, 1000, 2000];
pub const DEFAULT_FILE_BUDGET_MB: u64 = 250;
/// The largest file kept, whatever the space.
pub const LARGEST_FILE: u64 = 50 * 1024 * 1024;
/// How long changes rest before the log is written: one write for a burst.
const SAVE_AFTER: Duration = Duration::from_secs(2);
/// How many times BACKCORD tries to write the log as it closes, a second
/// each, while another window is writing it.
const LAST_TRIES: usize = 5;
/// How many entries are written apart from the log before it's written
/// whole again: a busy account logs one every few seconds, and a full log is
/// megabytes. None that names a saved file is: a BACKCORD before 1.9.9 reads
/// the whole log alone, and deletes the files it doesn't name.
const LATEST: usize = 250;
/// How long a file no entry here names may be another window's, whose log
/// doesn't name it on disk yet.
const ANOTHERS: Duration = Duration::from_secs(60);

/// What became of a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Deleted,
    Edited,
}

/// A message deleted or edited, as it was.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub kind: Kind,
    /// When it was deleted or edited, in Unix milliseconds.
    pub at: u64,
    pub id: String,
    pub channel: String,
    /// Its server, none in a DM.
    pub guild: Option<String>,
    /// Where it was, as BACKCORD named it then: `#channel` or the DM.
    pub place: String,
    /// Its server's name.
    pub server: Option<String>,
    pub author_id: String,
    pub author: String,
    pub bot: bool,
    /// What it said: before the edit, for an edit.
    pub content: String,
    /// What an edited one says now.
    #[serde(default)]
    pub edited: Option<String>,
    #[serde(default)]
    pub files: Vec<LoggedFile>,
    /// Deleted after it mentioned this account.
    #[serde(default)]
    pub ghost_ping: bool,
    /// Anti Antilog: what it was edited to just before it was deleted, to
    /// hide what it said from loggers; `content` is what it said before.
    #[serde(default)]
    pub antilog: Option<String>,
}

/// A deleted message's file: on Discord, and kept on disk once saved.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoggedFile {
    pub name: String,
    pub size: Option<u64>,
    pub image: bool,
    pub url: String,
    /// Its name in the log's folder, once kept there.
    #[serde(default)]
    pub saved: Option<String>,
}

impl Entry {
    /// The room it was in, as the core names Discord's.
    pub fn room(&self) -> String {
        crate::discord::room_id(
            self.guild
                .as_deref()
                .unwrap_or(backcord_discord::ready::PRIVATE),
            &self.channel,
        )
    }

    /// Its timeline item, which a jump to it names.
    pub fn item(&self) -> String {
        format!("d:{}", self.id)
    }

    /// Whether `words`, in lower case, are in what it said, its files'
    /// names, who wrote it or where.
    pub fn matches(&self, words: &str) -> bool {
        let has = |text: &str| text.to_lowercase().contains(words);
        words.is_empty()
            || has(&self.content)
            || self.edited.as_deref().is_some_and(has)
            || has(&self.author)
            || has(&self.place)
            || self.server.as_deref().is_some_and(has)
            || self.files.iter().any(|file| has(&file.name))
            || [&self.author_id, &self.channel, &self.id]
                .iter()
                .any(|id| id.as_str() == words)
            || self.guild.as_deref() == Some(words)
    }
}

/// What Settings say of the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// Kept on disk, so it's there after a restart.
    pub keep: bool,
    /// Deleted messages' files are kept on disk.
    pub files: bool,
    /// The space they may take, in bytes.
    pub file_budget: u64,
    pub ignore_bots: bool,
    /// Those whose messages aren't logged, and where, by id.
    pub users: Vec<String>,
    pub channels: Vec<String>,
    pub servers: Vec<String>,
    /// A deleted message that mentioned this account notifies.
    pub ghost_pings: bool,
}

impl Settings {
    /// As they start, before the window says.
    pub const START: Self = Self {
        keep: true,
        files: true,
        file_budget: DEFAULT_FILE_BUDGET_MB * 1024 * 1024,
        ignore_bots: false,
        users: Vec::new(),
        channels: Vec::new(),
        servers: Vec::new(),
        ghost_pings: true,
    };

    /// Whether a message by `author` in `channel` of `guild` is left out.
    pub fn ignores(&self, guild: Option<&str>, channel: &str, author: &str, bot: bool) -> bool {
        let listed = |ids: &[String], id: &str| ids.iter().any(|each| each == id);
        (bot && self.ignore_bots)
            || listed(&self.users, author)
            || listed(&self.channels, channel)
            || guild.is_some_and(|guild| listed(&self.servers, guild))
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self::START
    }
}

/// The ids written in an exclusion's field: its runs of digits.
pub fn ids(text: &str) -> Vec<String> {
    text.split(|letter: char| !letter.is_ascii_digit())
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The entries, oldest first, and what's done to them. Each is shared with
/// the windows and the write that read them: one changed here is copied then,
/// and they keep it as it was.
#[derive(Debug, Default)]
pub struct Log {
    pub entries: Vec<Arc<Entry>>,
    /// How many of them, from the oldest, the whole log on disk has.
    kept: usize,
    /// One of those changed or went, or the whole log on disk isn't this one.
    rewrite: bool,
}

/// What a write puts on disk.
#[derive(Debug, PartialEq, Eq)]
enum Part {
    Whole(Vec<Arc<Entry>>),
    /// Those the whole log on disk hasn't.
    Latest(Vec<Arc<Entry>>),
}

impl Log {
    /// The log as it was on disk: the whole one, and the entries written
    /// apart since. One in both, after a crash between the two, counts once,
    /// with the files either names.
    fn read(whole: Vec<Entry>, latest: Vec<Entry>) -> Self {
        let mut log = Self {
            kept: whole.len(),
            entries: whole.into_iter().map(Arc::new).collect(),
            rewrite: false,
        };
        for mut entry in latest {
            let known = log
                .entries
                .iter()
                .find(|known| known.id == entry.id && known.at == entry.at);
            if let Some(known) = known {
                for (file, known) in entry.files.iter_mut().zip(&known.files) {
                    if file.saved.is_none() {
                        file.saved.clone_from(&known.saved);
                    }
                }
            }
            log.put(entry);
        }
        // A BACKCORD before 1.9.9 logged after those apart, which it didn't
        // know of: the oldest go first.
        if !log.entries.is_sorted_by_key(|entry| entry.at) {
            log.entries.sort_by_key(|entry| entry.at);
            log.rewrite = true;
        }
        log
    }

    /// Has the next write be the whole log if some of it isn't there yet;
    /// whether that is so.
    fn fold(&mut self) -> bool {
        self.rewrite |= self.kept < self.entries.len();
        self.rewrite
    }

    /// What's to be written now: only the newest entries, unless there are
    /// more than [`LATEST`], one names a saved file or the others changed. A
    /// whole log counts as written from here on.
    fn part(&mut self) -> Part {
        let latest = self.entries.get(self.kept..).unwrap_or_default();
        let saved = |entry: &Arc<Entry>| entry.files.iter().any(|file| file.saved.is_some());
        if !self.rewrite && latest.len() <= LATEST && !latest.iter().any(saved) {
            return Part::Latest(latest.to_vec());
        }
        self.kept = self.entries.len();
        self.rewrite = false;
        Part::Whole(self.entries.clone())
    }

    /// Adds an entry; the oldest past [`MOST`] go.
    pub fn add(&mut self, entry: impl Into<Arc<Entry>>) {
        self.entries.push(entry.into());
        let over = self.entries.len().saturating_sub(MOST);
        self.entries.drain(..over);
        self.kept = self.kept.saturating_sub(over);
    }

    /// Adds an entry in place of the same one there.
    fn put(&mut self, entry: impl Into<Arc<Entry>>) {
        let entry: Arc<Entry> = entry.into();
        self.remove(&entry.id, entry.at);
        self.add(entry);
    }

    /// Notes that the file at `index` of the entry for message `id` at
    /// `at` was kept as `name`.
    pub fn saved(&mut self, id: &str, at: u64, index: usize, name: String) -> bool {
        let place = self
            .entries
            .iter()
            .rposition(|entry| entry.id == id && entry.at == at);
        let Some(place) = place else {
            return false;
        };
        let entry = Arc::make_mut(&mut self.entries[place]);
        let Some(file) = entry.files.get_mut(index) else {
            return false;
        };
        file.saved = Some(name);
        self.rewrite |= place < self.kept;
        true
    }

    /// Takes out the entry for message `id` at `at`.
    pub fn remove(&mut self, id: &str, at: u64) -> bool {
        let is_it = |entry: &Entry| entry.id == id && entry.at == at;
        let before = self.entries.len();
        let kept = self.entries.iter().take(self.kept);
        let kept = kept.filter(|entry| is_it(entry)).count();
        self.entries.retain(|entry| !is_it(entry));
        self.kept -= kept;
        self.rewrite |= kept > 0;
        self.entries.len() != before
    }

    /// Takes in the log `on_disk`, which another window on this account wrote
    /// since this one knew it to hold the entries `known` and to name the
    /// files `named`: what that one logged goes in, and what either took out
    /// stays out.
    fn merge(&mut self, on_disk: Self, known: &Marks, named: &HashSet<String>) {
        let ours = std::mem::replace(self, on_disk);
        self.rewrite |= ours.rewrite;
        let there = Marks::of(&self.entries);
        let (both, new): (Vec<_>, Vec<_>) =
            ours.entries.into_iter().partition(|entry| there.has(entry));
        let mut both: HashMap<u64, Arc<Entry>> = both
            .into_iter()
            .map(|entry| (mark(&entry), entry))
            .collect();
        let (kept, mut at) = (self.kept, 0);
        let (mut left, mut rewrite) = (0, false);
        self.entries.retain_mut(|entry| {
            let whole = at < kept;
            at += 1;
            let stays = match both.remove(&mark(entry)) {
                Some(mut ours) => {
                    for (index, there) in entry.files.iter().enumerate() {
                        let Some(file) = ours.files.get(index) else {
                            break;
                        };
                        let saved = match (&file.saved, &there.saved) {
                            // Kept there since, not let go of here.
                            (None, Some(name)) if !named.contains(name) => there.saved.clone(),
                            // Let go of there.
                            (Some(name), None) if named.contains(name) => None,
                            _ => continue,
                        };
                        Arc::make_mut(&mut ours).files[index].saved = saved;
                    }
                    rewrite |= whole && ours.files != entry.files;
                    *entry = ours;
                    true
                }
                // Logged there, unless it was taken out here.
                None => !known.has(entry),
            };
            rewrite |= whole && !stays;
            left += usize::from(whole && stays);
            stays
        });
        self.kept = left;
        self.rewrite |= rewrite;
        // Those known that aren't there any more were taken out there.
        for entry in new.into_iter().filter(|entry| !known.has(entry)) {
            self.add(entry);
        }
    }

    /// The names of the files kept on disk.
    pub fn file_names(&self) -> HashSet<String> {
        saved_files(&self.entries).cloned().collect()
    }

    /// Forgets the files kept but for those `left`; whether any went.
    pub fn retain_files(&mut self, left: &HashSet<String>) -> bool {
        let went = |file: &LoggedFile| file.saved.as_ref().is_some_and(|name| !left.contains(name));
        let mut gone = false;
        for (place, entry) in self.entries.iter_mut().enumerate() {
            // Only one that loses a file is copied, if it's shared.
            if !entry.files.iter().any(went) {
                continue;
            }
            for file in &mut Arc::make_mut(entry).files {
                if went(file) {
                    file.saved = None;
                }
            }
            gone = true;
            self.rewrite |= place < self.kept;
        }
        gone
    }
}

/// What an entry is told by in two windows' logs: a message is deleted once,
/// whenever each of them heard of it.
fn mark(entry: &Entry) -> u64 {
    let mut hasher = DefaultHasher::new();
    entry.id.hash(&mut hasher);
    (entry.kind == Kind::Edited)
        .then_some(entry.at)
        .hash(&mut hasher);
    hasher.finish()
}

/// The [`mark`]s of some entries, in order.
#[derive(Debug, Default)]
struct Marks(Vec<u64>);

impl Marks {
    fn of<T: std::borrow::Borrow<Entry>>(entries: &[T]) -> Self {
        let mut marks: Vec<u64> = entries.iter().map(|entry| mark(entry.borrow())).collect();
        marks.sort_unstable();
        Self(marks)
    }

    fn has(&self, entry: &Entry) -> bool {
        self.0.binary_search(&mark(entry)).is_ok()
    }
}

/// The log on disk as this window last read or wrote it: another written
/// since is another window's.
struct Disk {
    written: [cache::Written; 2],
    marks: Marks,
}

/// The log, and whose it is: the account it was read from disk for, none
/// before it was, and the cache's session it's of. After a switch the files
/// are another login's, and so is what's logged from then on ([`Self::turn`]).
struct Store {
    log: Log,
    owner: Option<String>,
    session: u64,
    /// The log of the session before, until it's known whose this one is: the
    /// same account may be linked again.
    left: Option<Left>,
    /// All that was kept was read: until it is, there are files on disk whose
    /// entries aren't here.
    whole: bool,
    /// The files the log on disk names: they stay until it's written without
    /// them.
    named: Option<HashSet<String>>,
    /// The log on disk as this window knows it; none before it was read or
    /// once it was deleted for not being kept.
    disk: Option<Disk>,
}

/// A log whose session ended, with what [`Store`] knew of it.
struct Left {
    log: Log,
    owner: String,
    whole: bool,
    named: Option<HashSet<String>>,
}

impl Store {
    const fn new() -> Self {
        Self {
            log: Log {
                entries: Vec::new(),
                kept: 0,
                rewrite: false,
            },
            owner: None,
            session: 0,
            left: None,
            whole: false,
            named: None,
            disk: None,
        }
    }

    /// Whether the files on disk are those of this log.
    fn on_disk(&self) -> bool {
        self.owner.is_some()
    }

    /// Starts a log of its own for `session`, unless it's this one's: another
    /// account's was shown, and got what the next one caught, until that
    /// one's was read. Whether it did.
    fn turn(&mut self, session: u64) -> bool {
        let before = std::mem::replace(&mut self.session, session);
        // Nothing is logged before the first session, but in tests.
        if before == session || before == 0 {
            return false;
        }
        let log = std::mem::take(&mut self.log);
        let (whole, named) = (std::mem::take(&mut self.whole), self.named.take());
        self.disk = None;
        // What was caught before its log was read is nobody's here.
        if let Some(owner) = self.owner.take() {
            self.left = Some(Left {
                log,
                owner,
                whole,
                named,
            });
        }
        true
    }

    /// Goes on with the log left, if it's all of `me`'s, linked again, with
    /// what was caught since after it; whether it was.
    fn take_back(&mut self, me: &str) -> bool {
        let ours = |left: &mut Left| left.whole && left.owner == me;
        let Some(left) = self.left.take_if(ours) else {
            return false;
        };
        let caught = std::mem::replace(&mut self.log, left.log);
        for entry in caught.entries {
            self.log.put(entry);
        }
        // Logged out of in between, its files went.
        self.log.rewrite = true;
        self.owner = Some(left.owner);
        self.whole = true;
        self.named = left.named;
        true
    }

    /// Takes in the log `kept` on disk for `me`, all of it or not, what was
    /// caught meanwhile after it.
    fn take_in(&mut self, me: &str, kept: Log, whole: bool, named: HashSet<String>) {
        let caught = std::mem::replace(&mut self.log, kept);
        let left = self.left.take().filter(|left| left.owner == me);
        let left = left.map(|left| left.log.entries).unwrap_or_default();
        for entry in left.into_iter().chain(caught.entries) {
            // One here is newer than the same as it was kept.
            self.log.put(entry);
        }
        self.whole = whole;
        self.named = Some(named);
        self.owner = Some(me.to_owned());
    }
}

static STORE: Mutex<Store> = Mutex::new(Store::new());
/// The account whose log was asked to be read, and the cache's session then.
static ASKED: Mutex<Option<(String, u64)>> = Mutex::new(None);
/// Held by the one writing or emptying the log on disk, so an older one never
/// lands last.
static WRITING: Mutex<()> = Mutex::new(());
/// Counts the log's changes, so the window reads it again only then.
static VERSION: AtomicU64 = AtomicU64::new(0);
/// A write is waiting.
static SAVING: AtomicBool = AtomicBool::new(false);
static SETTINGS: RwLock<Settings> = RwLock::new(Settings::START);

#[cfg(test)]
thread_local! {
    /// A test's own settings, so it doesn't change the others'.
    static TEST_SETTINGS: std::cell::RefCell<Settings> = const { std::cell::RefCell::new(Settings::START) };
}

/// Held while a deleted message's file is written and named in its entry,
/// and while files no entry names are deleted, so one just written doesn't
/// go before its entry names it: a purge deletes many messages at once.
static FILES: Mutex<()> = Mutex::new(());

/// The log of the cache's session now.
fn store() -> std::sync::MutexGuard<'static, Store> {
    let mut store = STORE.lock().unwrap_or_else(PoisonError::into_inner);
    if store.turn(cache::current_session()) {
        VERSION.fetch_add(1, Ordering::Relaxed);
    }
    store
}

/// About what the log takes in memory, and its entries: a sample, evenly
/// apart, says what the others weigh, so the log isn't held for long.
pub(crate) fn held() -> (u64, usize) {
    /// The entries weighed.
    const SAMPLE: usize = 200;
    let store = store();
    let entries = &store.log.entries;
    let step = entries.len().div_ceil(SAMPLE).max(1);
    let (bytes, weighed) = entries
        .iter()
        .step_by(step)
        .fold((0, 0u64), |(bytes, weighed), entry| {
            (bytes + crate::held::weigh(&**entry), weighed + 1)
        });
    let count = entries.len();
    (bytes * count as u64 / weighed.max(1), count)
}

/// Reads what Settings say of the log.
pub fn with_settings<T>(read: impl FnOnce(&Settings) -> T) -> T {
    #[cfg(test)]
    return TEST_SETTINGS.with(|settings| read(&settings.borrow()));
    #[cfg(not(test))]
    read(&SETTINGS.read().unwrap_or_else(PoisonError::into_inner))
}

/// Settings for this test's thread alone.
#[cfg(test)]
pub(crate) fn test_settings(settings: Settings) {
    TEST_SETTINGS.with(|kept| *kept.borrow_mut() = settings);
}

/// What Settings say now: kept on disk or not, the files and their
/// space, who and where is left out, and ghost pings.
pub fn set_settings(settings: Settings) {
    let earlier = std::mem::replace(
        &mut *SETTINGS.write().unwrap_or_else(PoisonError::into_inner),
        settings.clone(),
    );
    if !cache::keeps_files() || earlier == settings {
        return;
    }
    backcord_discord::threads::on_its_own("backcord-log-settings", move || {
        if earlier.keep && !settings.keep {
            let _writing = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
            // Turned on again meanwhile, it may be written already.
            if !with_settings(|settings| settings.keep) {
                let _held = cache::hold_message_log();
                cache::keep_message_log(None::<&()>);
                let mut store = store();
                store.named = None;
                store.disk = None;
            }
        } else if settings.keep && !earlier.keep {
            store().log.rewrite = true;
            write();
        }
        if (earlier.files, earlier.file_budget) != (settings.files, settings.file_budget) {
            tidy_files();
        }
    });
}

/// Whether a ghost ping notifies.
pub fn ghost_pings() -> bool {
    with_settings(|settings| settings.ghost_pings)
}

/// Whether Message Logger keeps a message by `author` in a loaded
/// channel of `guild` (`@me` for DMs), marked: it logs that author's, and
/// Settings leave out none of it.
pub fn keeps_in_chat(guild: &str, channel: &str, author: &str, bot: bool) -> bool {
    let guild = Some(guild).filter(|guild| *guild != backcord_discord::ready::PRIVATE);
    crate::extras::logs(author)
        && !with_settings(|settings| settings.ignores(guild, channel, author, bot))
}

/// Counts the log's changes, a switch to another account's among them.
pub fn version() -> u64 {
    drop(store());
    VERSION.load(Ordering::Relaxed)
}

/// The entries, oldest first, shared with the log: reading them copies none.
pub fn entries() -> Vec<Arc<Entry>> {
    store().log.entries.clone()
}

/// The text files saved of deleted messages, each with its message's id, its
/// place among its files and its name in the log's folder.
pub(crate) fn saved_texts() -> Vec<(String, usize, String)> {
    texts_of(&store().log.entries)
}

fn texts_of(entries: &[Arc<Entry>]) -> Vec<(String, usize, String)> {
    let mut texts = Vec::new();
    for entry in entries {
        for (index, file) in entry.files.iter().enumerate() {
            if let Some(saved) = &file.saved
                && crate::chat::is_text_file(&file.name)
            {
                texts.push((entry.id.clone(), index, saved.clone()));
            }
        }
    }
    texts
}

/// Whether the log was read for the account `me`.
pub fn read_for(me: &str) -> bool {
    store().owner.as_deref() == Some(me)
}

/// Reads the log kept for `me` once, on a thread of its own: as the first
/// message comes, or as the window opens, logging or not.
pub fn start_reading(me: &str) {
    if !cache::keeps_files() {
        return;
    }
    let now = (me.to_owned(), cache::current_session());
    let mut asked = ASKED.lock().unwrap_or_else(PoisonError::into_inner);
    if asked.as_ref() == Some(&now) {
        return;
    }
    *asked = Some(now);
    let me = me.to_owned();
    backcord_discord::threads::on_its_own("backcord-log-read", move || load(&me));
}

/// Reads the log kept for the account `me`, unless it was; those caught
/// meanwhile go after it. It reads the disk, so nobody waits for it.
fn load(me: &str) {
    if read_for(me) || !cache::keeps_files() {
        return;
    }
    let session = cache::current_session();
    // The same account's, linked again. What couldn't be read the last time
    // may be now.
    let back = store().take_back(me);
    if back {
        VERSION.fetch_add(1, Ordering::Relaxed);
        write();
        // Logged out of in between, the files it names are gone.
        tidy_files();
        return;
    }
    // Looked at first: one written while it's read is read again.
    let mut written = [None; 2];
    let (kept, named, whole) = if with_settings(|settings| settings.keep) {
        written = cache::message_log_written();
        read_kept()
    } else {
        cache::keep_message_log(None::<&()>);
        let whole = cache::Halves::MessageLog.all_read([false; 2]);
        (Log::default(), HashSet::new(), whole)
    };
    let disk = Disk {
        written,
        marks: Marks::of(&kept.entries),
    };
    {
        let mut store = store();
        // Read already, or switched away from while it was: what was read may
        // be either account's.
        if store.owner.is_some() || store.session != session {
            return;
        }
        store.take_in(me, kept, whole, named);
        store.disk = Some(disk);
    }
    VERSION.fetch_add(1, Ordering::Relaxed);
    // BACKCORD ended without closing: what was written apart goes in the whole
    // log at once.
    if whole && !save(true, false, false) {
        store().log.fold();
        write_later();
    }
    tidy_files();
}

/// The log on disk, the files it names, and whether all of it was read.
fn read_kept() -> (Log, HashSet<String>, bool) {
    let whole: Option<Vec<Entry>> = cache::message_log();
    let latest: Option<Vec<Entry>> = cache::message_log_latest();
    let all = cache::Halves::MessageLog.all_read([whole.is_some(), latest.is_some()]);
    let (whole, latest) = (whole.unwrap_or_default(), latest.unwrap_or_default());
    let named = saved_files(&whole)
        .chain(saved_files(&latest))
        .cloned()
        .collect();
    (Log::read(whole, latest), named, all)
}

/// Takes in what another window on this account, as a chat window is, wrote
/// of the log since this one read or wrote it: written over, what was
/// cleared or removed there came back, and the files it named went. With
/// [`WRITING`] and the log's lock held.
fn take_theirs() {
    if !with_settings(|settings| settings.keep) || !cache::keeps_files() {
        return;
    }
    let written = cache::message_log_written();
    let session = {
        let mut store = store();
        // Gone, as a window that no longer keeps it leaves it: this one's goes
        // there whole.
        if written[0].is_none() {
            store.log.rewrite |= store.log.kept > 0;
        }
        let known = store.disk.as_ref().map(|disk| disk.written);
        if !store.on_disk() || known == Some(written) || written == [None; 2] {
            return;
        }
        store.session
    };
    let (kept, named, all) = read_kept();
    // What's missing may be there and not read now.
    if !all {
        return;
    }
    let marks = Marks::of(&kept.entries);
    {
        let mut store = store();
        if !store.on_disk() || store.session != session {
            return;
        }
        let known = store.disk.take().map(|disk| disk.marks);
        let before = store.named.replace(named).unwrap_or_default();
        store.log.merge(kept, &known.unwrap_or_default(), &before);
        store.disk = Some(Disk { written, marks });
    }
    VERSION.fetch_add(1, Ordering::Relaxed);
}

/// Whether the log on disk isn't as this window last read or wrote it.
fn theirs_differ() -> bool {
    let written = cache::message_log_written();
    let store = store();
    let known = store.disk.as_ref().map(|disk| disk.written);
    store.on_disk() && known != Some(written)
}

/// Looks whether another window on this account changed the log on disk, on
/// a thread of its own, one at a time, while the window shows it.
pub fn look_again() {
    static LOOKING: AtomicBool = AtomicBool::new(false);
    if cache::keeps_files() && !LOOKING.swap(true, Ordering::AcqRel) {
        let started = backcord_discord::threads::on_its_own("backcord-log-look", || {
            if theirs_differ() {
                let _writing = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
                // One still writing it is looked at again the next time.
                if let Ok(_held) = cache::hold_message_log() {
                    take_theirs();
                }
            }
            LOOKING.store(false, Ordering::Release);
        });
        if !started {
            LOOKING.store(false, Ordering::Release);
        }
    }
}

/// Adds an entry.
pub fn record(entry: Entry) {
    store().log.add(entry);
    changed();
}

/// Keeps a deleted message's file on disk, named after `name`, and notes it
/// in the message's entry.
pub fn keep_file(id: &str, at: u64, index: usize, name: &str, data: &[u8]) {
    let one = FILES.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(name) = cache::keep_logged_file(name, data) else {
        return;
    };
    if store().log.saved(id, at, index, name.clone()) {
        changed();
    } else {
        // Its entry was taken out while it downloaded.
        drop(one);
        tidy(&HashSet::from([name]));
    }
}

/// Takes an entry out, and its files.
pub fn remove(id: &str, at: u64) {
    let gone = {
        let mut store = store();
        let mut entries = store.log.entries.iter();
        let entry = entries.rfind(|entry| entry.id == id && entry.at == at);
        let Some(entry) = entry else {
            return;
        };
        let gone: HashSet<String> = saved_files(std::slice::from_ref(entry)).cloned().collect();
        store.log.remove(id, at);
        gone
    };
    changed();
    if cache::keeps_files() {
        backcord_discord::threads::on_its_own("backcord-log-files", move || tidy(&gone));
    }
}

/// Empties the log, on disk too, with its files.
pub fn clear() {
    let session = {
        let mut store = store();
        store.left = None;
        store.log = Log {
            rewrite: true,
            ..Log::default()
        };
        store.session
    };
    VERSION.fetch_add(1, Ordering::Relaxed);
    if cache::keeps_files() {
        backcord_discord::threads::on_its_own("backcord-log-clear", move || {
            // While another window writes it, it's tried again, others let
            // write in between: what they write is without what was cleared.
            while !empty(session) {
                std::thread::sleep(SAVE_AFTER);
            }
            // Those logged meanwhile go there again, and an empty one where
            // it couldn't be written.
            changed();
        });
    }
}

/// Empties the log on disk, if `session` is still the cache's; false while another
/// window is writing it.
fn empty(session: u64) -> bool {
    let _writing = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    let Ok(_held) = cache::hold_message_log() else {
        return false;
    };
    // Switched to another account meanwhile, it would be that one's log.
    if cache::current_session() != session {
        return true;
    }
    let emptied = cache::clear_message_log();
    {
        let mut store = store();
        store.named = None;
        // Those logged meanwhile may have been written, and gone.
        store.log.kept = 0;
        store.log.rewrite = !emptied || !store.log.entries.is_empty();
    }
    if emptied {
        wrote(session, Marks::default());
    }
    true
}

/// A deleted message's file as it was kept, by its name in the folder.
pub fn file_data(name: &str) -> Option<Vec<u8>> {
    cache::logged_file(name)
}

/// Deletes the files no entry names, then the oldest past the space
/// Settings give them, all of them while they aren't kept; the entries
/// forget those that went. Not before the log was read, when it names none
/// of them, nor while some of it couldn't be, when it doesn't name them all.
/// Those of an entry taken out wait until the log on disk is without it,
/// which tidies again ([`save`]), and so does one written lately that this
/// window doesn't know: another's log may not name it yet.
pub fn tidy_files() {
    tidy(&HashSet::new());
}

/// [`tidy_files`], the files `gone` with their entries here being nobody's.
fn tidy(gone: &HashSet<String>) {
    let _one = FILES.lock().unwrap_or_else(PoisonError::into_inner);
    {
        let _writing = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
        let _held = cache::hold_message_log();
        take_theirs();
    }
    let new = cache::new_logged_files(ANOTHERS);
    let (names, waiting) = {
        let store = store();
        if !store.on_disk() || !store.whole {
            return;
        }
        let names = store.log.file_names();
        let named = store.named.iter().flatten();
        let waiting: HashSet<String> = named
            .chain(new.iter().filter(|name| !gone.contains(*name)))
            .filter(|name| !names.contains(*name))
            .cloned()
            .collect();
        (names, waiting)
    };
    let budget = with_settings(|settings| {
        if settings.files {
            settings.file_budget
        } else {
            0
        }
    });
    let Some(left) = cache::retain_logged_files(&names, &waiting, budget) else {
        return;
    };
    let left: HashSet<String> = left.into_iter().collect();
    if store().log.retain_files(&left) {
        changed();
    }
}

fn changed() {
    VERSION.fetch_add(1, Ordering::Relaxed);
    if !with_settings(|settings| settings.keep) || !cache::keeps_files() {
        return;
    }
    write_later();
}

/// Writes the log in a while, once for the changes until then.
fn write_later() {
    if !SAVING.swap(true, Ordering::AcqRel) {
        let started = backcord_discord::threads::on_its_own("backcord-log-save", || {
            std::thread::sleep(SAVE_AFTER);
            SAVING.store(false, Ordering::Release);
            write();
        });
        if !started {
            SAVING.store(false, Ordering::Release);
        }
    }
}

/// Writes the changes still waiting to be, as BACKCORD closes, all in the whole
/// log: the next BACKCORD may be one that reads nothing else.
pub fn flush() {
    let waiting = SAVING.swap(false, Ordering::AcqRel);
    for left in (0..LAST_TRIES).rev() {
        if save(true, waiting, left == 0) {
            return;
        }
    }
}

/// Writes what changed of the log, later if another window is writing it.
fn write() {
    if !save(false, true, false) {
        write_later();
    }
}

/// Writes what changed of the log, unless it isn't kept, wasn't read yet, or
/// is the account's before a switch. To `fold` is to write all of it when
/// some is only written apart, and nothing otherwise, but for a change
/// `waiting`. False when another window is still writing the log and this isn't
/// the `last` try, with nothing written: over that one's, what it took out came
/// back.
fn save(fold: bool, waiting: bool, last: bool) -> bool {
    let writing = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    if !with_settings(|settings| settings.keep) {
        return true;
    }
    let held = match cache::hold_message_log() {
        Ok(held) => held,
        Err(cache::MessageLogBusy) if !last => return false,
        Err(cache::MessageLogBusy) => None,
    };
    take_theirs();
    let (part, session, marks) = {
        let mut store = store();
        if !store.on_disk() || (fold && !store.log.fold() && !waiting) {
            return true;
        }
        let marks = Marks::of(&store.log.entries);
        (store.log.part(), store.session, marks)
    };
    let entries = match part {
        Part::Whole(entries) => entries,
        Part::Latest(entries) => {
            let entries = plain(&entries);
            cache::keep_message_log_latest((!entries.is_empty()).then_some(&entries));
            wrote(session, marks);
            return true;
        }
    };
    let kept = cache::keep_message_log(Some(&plain(&entries)));
    let gone: HashSet<String> = {
        let mut store = store();
        if !kept {
            store.log.rewrite = true;
            HashSet::new()
        } else if store.session == session {
            let now: HashSet<String> = saved_files(&entries).cloned().collect();
            let before = store.named.replace(now.clone()).unwrap_or_default();
            before.difference(&now).cloned().collect()
        } else {
            HashSet::new()
        }
    };
    if kept {
        wrote(session, marks);
    }
    drop(held);
    drop(writing);
    if !gone.is_empty() {
        tidy(&gone);
    }
    true
}

/// Notes the log on disk as this window just wrote it, with the entries
/// `marks`. One it couldn't write is still the one before.
fn wrote(session: u64, marks: Marks) {
    let written = cache::message_log_written();
    let mut store = store();
    let known = store.disk.as_ref().map(|disk| disk.written);
    if store.session == session && known != Some(written) {
        store.disk = Some(Disk { written, marks });
    }
}

/// The entries as they're written: the log on disk is a plain list of them.
fn plain(entries: &[Arc<Entry>]) -> Vec<&Entry> {
    entries.iter().map(|entry| &**entry).collect()
}

/// The names of the files `entries` kept on disk.
fn saved_files<T: std::borrow::Borrow<Entry>>(entries: &[T]) -> impl Iterator<Item = &String> {
    entries
        .iter()
        .flat_map(|entry| &entry.borrow().files)
        .filter_map(|file| file.saved.as_ref())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, at: u64) -> Entry {
        Entry {
            kind: Kind::Deleted,
            at,
            id: id.into(),
            channel: "11".into(),
            guild: Some("10".into()),
            place: "#general".into(),
            server: Some("Fake Server".into()),
            author_id: "20".into(),
            author: "Bob".into(),
            bot: false,
            content: "Hello there".into(),
            edited: None,
            files: vec![LoggedFile {
                name: "cat.png".into(),
                size: Some(10),
                image: true,
                url: "https://cdn.discordapp.com/attachments/11/1/cat.png".into(),
                saved: None,
            }],
            ghost_ping: false,
            antilog: None,
        }
    }

    /// Copies of `entries`, as they're read back from disk.
    fn copies(entries: &[Arc<Entry>]) -> Vec<Entry> {
        entries.iter().map(|entry| (**entry).clone()).collect()
    }

    /// What reads the log shares its entries and keeps them as they were: only
    /// one that changes meanwhile is copied.
    #[test]
    fn a_reader_shares_the_entries_and_keeps_them_as_they_were() {
        let mut log = Log::default();
        for at in 1..=3 {
            log.add(entry(&at.to_string(), at));
        }
        let read = log.entries.clone();
        let shared = |log: &Log| -> Vec<bool> {
            let pairs = log.entries.iter().zip(&read);
            pairs
                .map(|(ours, theirs)| Arc::ptr_eq(ours, theirs))
                .collect()
        };
        assert_eq!(shared(&log), [true; 3]);
        assert!(!log.retain_files(&HashSet::new()), "none was kept");
        assert_eq!(shared(&log), [true; 3], "and none was copied");
        assert!(log.saved("2", 2, 0, "2-0".into()));
        assert_eq!(shared(&log), [true, false, true]);
        assert_eq!(read[1].files[0].saved, None, "as it was read");
        assert_eq!(log.file_names(), HashSet::from(["2-0".to_owned()]));
        // Another window's log taken in changes only what that one changed.
        let known = Marks::of(&log.entries);
        let on_disk = Log::read(copies(&log.entries), vec![]);
        log.merge(on_disk, &known, &log.file_names());
        assert_eq!(shared(&log), [true, false, true]);
        assert!(log.remove("1", 1));
        assert_eq!(read.len(), 3);
        assert_eq!(read[0].id, "1");
    }

    /// The log on disk reads as it always did.
    #[test]
    fn the_log_is_written_as_a_plain_list() {
        let whole = vec![entry("1", 1), entry("2", 2)];
        let log = Log::read(whole.clone(), vec![]);
        assert_eq!(
            serde_json::to_string(&plain(&log.entries)).unwrap(),
            serde_json::to_string(&whole).unwrap()
        );
    }

    #[test]
    fn only_the_text_files_saved_are_there_to_search() {
        let mut logged = entry("5", 1);
        let file = |name: &str, saved: Option<&str>| LoggedFile {
            name: name.into(),
            saved: saved.map(Into::into),
            ..logged.files[0].clone()
        };
        logged.files = vec![
            file("cat.png", Some("5-0")),
            file("notes.txt", Some("5-1")),
            file("later.csv", None),
        ];
        let texts = vec![("5".to_owned(), 1, "5-1".to_owned())];
        assert_eq!(texts_of(&[Arc::new(logged)]), texts);
    }

    #[test]
    fn keeps_the_newest_entries_and_their_saved_files() {
        let mut log = Log::default();
        for at in 0..(MOST as u64 + 3) {
            log.add(entry(&at.to_string(), at));
        }
        assert_eq!(log.entries.len(), MOST);
        assert_eq!(log.entries[0].id, "3", "the oldest went first");
        assert!(log.saved("4", 4, 0, "4-0".into()));
        assert!(
            !log.saved("4", 5, 0, "4-0".into()),
            "another time is another entry"
        );
        assert!(!log.saved("4", 4, 1, "4-1".into()), "it has one file");
        assert_eq!(log.file_names(), HashSet::from(["4-0".to_owned()]));
        // The file pruned for space is forgotten.
        assert!(log.retain_files(&HashSet::new()));
        assert!(log.file_names().is_empty());
        assert!(log.remove("4", 4));
        assert!(!log.remove("4", 4));
    }

    /// How many entries a write puts on disk, and whether it's all of them.
    fn written(log: &mut Log) -> (usize, bool) {
        match log.part() {
            Part::Whole(entries) => (entries.len(), true),
            Part::Latest(entries) => (entries.len(), false),
        }
    }

    #[test]
    fn a_new_entry_doesnt_write_the_whole_log_again() {
        let whole: Vec<Entry> = (0..MOST as u64)
            .map(|at| entry(&at.to_string(), at))
            .collect();
        let mut log = Log::read(whole.clone(), vec![]);
        for at in 0..LATEST as u64 {
            log.add(entry("new", MOST as u64 + at));
            assert_eq!(written(&mut log), (at as usize + 1, false));
        }
        // One of the new ones taken out is still only the newest entries'.
        assert!(log.remove("new", MOST as u64 + 1));
        assert_eq!(written(&mut log), (LATEST - 1, false));
        // Read again, it's the same log.
        let Part::Latest(latest) = log.part() else {
            panic!("only the newest");
        };
        let again = Log::read(whole, copies(&latest));
        assert_eq!(again.entries.last(), log.entries.last());
        assert_eq!(again.entries.len(), MOST);
        assert_eq!(again.file_names(), log.file_names());
        // Too many apart: the whole log, once.
        log.add(entry("new", 2 * MOST as u64));
        log.add(entry("new", 2 * MOST as u64 + 1));
        assert_eq!(written(&mut log), (log.entries.len(), true));
        assert_eq!(written(&mut log), (0, false));
    }

    /// BACKCORD 1.9.8 reads the whole log alone, and deletes every saved file
    /// it doesn't name.
    #[test]
    fn a_saved_file_is_always_named_in_the_whole_log() {
        let mut log = Log::read(vec![entry("1", 1)], vec![]);
        log.add(entry("2", 2));
        assert_eq!(written(&mut log), (1, false));
        assert!(log.saved("2", 2, 0, "2-0".into()));
        let Part::Whole(whole) = log.part() else {
            panic!("it names a file");
        };
        assert!(saved_files(&whole).eq(["2-0"]));
        log.add(entry("3", 3));
        assert_eq!(written(&mut log), (1, false), "that one names none");
        // Taken out, or its file gone for space, it's written whole again.
        assert!(log.retain_files(&HashSet::new()));
        assert_eq!(written(&mut log), (3, true));
        // Written apart by an earlier BACKCORD, it goes in the whole log.
        let mut named = entry("4", 4);
        named.files[0].saved = Some("4-0".into());
        let mut read = Log::read(vec![entry("1", 1)], vec![named.clone()]);
        assert!(read.fold());
        assert_eq!(written(&mut read), (2, true));
        assert!(!read.fold(), "all of it is there");
        // In both after a crash, it keeps the file only one names.
        let read = Log::read(vec![named], vec![entry("4", 4)]);
        assert_eq!(read.file_names(), HashSet::from(["4-0".to_owned()]));
    }

    /// What the log's folder holds, as BACKCORD 1.9.8 and this one leave it.
    #[derive(Default)]
    struct Folder {
        whole: Vec<Entry>,
        latest: Vec<Entry>,
        files: HashSet<String>,
    }

    impl Folder {
        /// BACKCORD 1.9.8 opened on it, logging `new`: it reads and writes the
        /// whole log alone, and deletes the files that doesn't name.
        fn older(&mut self, new: Entry) {
            // Its log is a plain list, which reads there and here alike.
            let json = serde_json::to_string(&self.whole).unwrap();
            self.whole = serde_json::from_str(&json).unwrap();
            let named: HashSet<String> = saved_files(&self.whole).cloned().collect();
            self.files.retain(|file| named.contains(file));
            self.files
                .extend(saved_files(std::slice::from_ref(&new)).cloned());
            self.whole.push(new);
        }

        fn write(&mut self, log: &mut Log) {
            match log.part() {
                Part::Whole(entries) => {
                    (self.whole, self.latest) = (copies(&entries), Vec::new());
                }
                Part::Latest(entries) => self.latest = copies(&entries),
            }
        }

        fn read(&self) -> Log {
            Log::read(self.whole.clone(), self.latest.clone())
        }
    }

    /// An older BACKCORD on the folder after this one ended without closing,
    /// then this one again: no entry nor file is lost or doubled.
    #[test]
    fn a_folder_shared_with_1_9_8_loses_nothing() {
        let with_file = |id: &str, at| {
            let mut entry = entry(id, at);
            entry.files[0].saved = Some(format!("{id}-0"));
            entry
        };
        let mut folder = Folder::default();
        folder.older(with_file("1", 1));
        let mut log = folder.read();
        log.add(entry("2", 2));
        folder.files.insert("2-0".into());
        assert!(log.saved("2", 2, 0, "2-0".into()));
        folder.write(&mut log);
        // This one only in what's apart, as BACKCORD is killed.
        log.add(entry("3", 3));
        folder.write(&mut log);
        assert_eq!(folder.latest.len(), 1);
        for (id, at) in [("4", 4), ("5", 5)] {
            folder.older(with_file(id, at));
        }
        let mut log = folder.read();
        assert!(log.fold());
        folder.write(&mut log);
        let ids: Vec<&str> = folder.whole.iter().map(|entry| &*entry.id).collect();
        assert_eq!(ids, ["1", "2", "3", "4", "5"]);
        assert!(folder.latest.is_empty());
        assert_eq!(folder.files, log.file_names());
        assert_eq!(folder.files.len(), 4);
        // Closed as it should, the older one has all of it.
        folder.older(entry("6", 6));
        assert_eq!((folder.whole.len(), folder.files.len()), (6, 4));
    }

    #[test]
    fn another_account_never_gets_the_log_before_its_own() {
        let ids = |store: &Store| -> Vec<String> {
            let entries = store.log.entries.iter();
            entries.map(|entry| entry.id.clone()).collect()
        };
        let none = HashSet::new;
        let mut store = Store::new();
        assert!(!store.turn(1));
        store.take_in("ann", Log::read(vec![entry("1", 1)], vec![]), true, none());
        store.log.add(entry("2", 2));
        assert!(!store.turn(1), "the same session");
        // Switched to Bob: Ann's log neither shows nor takes what he catches
        // before his is read.
        assert!(store.turn(2));
        assert!(ids(&store).is_empty() && !store.on_disk());
        store.log.add(entry("8", 8));
        assert!(!store.take_back("bob"));
        store.take_in("bob", Log::read(vec![entry("7", 7)], vec![]), true, none());
        assert_eq!(ids(&store), ["7", "8"]);
        assert!(store.left.is_none(), "Ann's is read from disk again");
        // Bob linked again: his goes on, and is written whole.
        assert!(store.turn(3));
        store.log.add(entry("9", 9));
        assert!(store.take_back("bob"));
        assert_eq!(ids(&store), ["7", "8", "9"]);
        assert_eq!(written(&mut store.log), (3, true));
        // One that wasn't all read is read again, under what it caught.
        store.whole = false;
        store.log = Log::default();
        store.log.add(entry("10", 10));
        assert!(store.turn(4));
        assert!(!store.take_back("bob"));
        store.take_in("bob", Log::read(vec![entry("7", 7)], vec![]), true, none());
        assert_eq!(ids(&store), ["7", "10"]);
    }

    /// A chat window is another BACKCORD on the same log: what it removed or
    /// cleared came back as the main one wrote its own over it, and what the
    /// main one had logged since went with its files.
    #[test]
    fn two_windows_on_one_account_keep_what_each_did() {
        let saved = |id: &str, at| {
            let mut entry = entry(id, at);
            entry.files[0].saved = Some(format!("{id}-0"));
            entry
        };
        let ids = |log: &Log| -> Vec<String> {
            let entries = log.entries.iter();
            entries.map(|entry| entry.id.clone()).collect()
        };
        let start = vec![saved("1", 1), saved("2", 2), entry("3", 3)];
        let (known, named) = (Marks::of(&start), HashSet::from(["1-0", "2-0"]));
        let named: HashSet<String> = named.into_iter().map(str::to_owned).collect();
        let mut main = Log::read(start.clone(), vec![]);
        let mut chat = Log::read(start, vec![]);
        // The main one logs a message with its file, and writes.
        main.add(saved("4", 4));
        let mut folder = Folder::default();
        folder.write(&mut main);
        // Removed in the chat window, which hadn't heard of it.
        assert!(chat.remove("1", 1));
        chat.merge(folder.read(), &known, &named);
        assert_eq!(ids(&chat), ["2", "3", "4"]);
        assert!(chat.file_names().contains("4-0"), "its file stays named");
        let main_knew = Marks::of(&main.entries);
        folder.write(&mut chat);
        assert_eq!(ids(&folder.read()), ["2", "3", "4"]);
        // The main one logs on, and lets a file go for space meanwhile.
        main.add(entry("5", 5));
        let named = main.file_names();
        let left = HashSet::from(["1-0".to_owned(), "4-0".to_owned()]);
        assert!(main.retain_files(&left));
        main.merge(folder.read(), &main_knew, &named);
        assert_eq!(ids(&main), ["2", "3", "4", "5"], "removed there");
        assert_eq!(main.file_names(), HashSet::from(["4-0".to_owned()]));
        assert_eq!(written(&mut main), (4, true));
        assert_eq!(written(&mut main), (0, false));
        // One deletion both heard of, a moment apart, is one entry.
        let on_disk = Log::read(copies(&main.entries), vec![entry("6", 60)]);
        let known = Marks::of(&main.entries);
        main.add(entry("6", 61));
        main.merge(on_disk, &known, &HashSet::new());
        assert_eq!(ids(&main), ["2", "3", "4", "5", "6"]);
        // Cleared in the other: only what's new here is left.
        let known = Marks::of(&main.entries);
        main.add(entry("7", 70));
        main.merge(Log::default(), &known, &HashSet::new());
        assert_eq!(ids(&main), ["7"]);
        assert_eq!(written(&mut main), (1, false));
    }

    #[test]
    fn as_backcord_closes_the_whole_log_has_every_entry() {
        let mut log = Log::default();
        assert!(!log.fold(), "nothing to write");
        log.add(entry("1", 1));
        assert_eq!(written(&mut log), (1, false));
        assert!(log.fold());
        assert_eq!(written(&mut log), (1, true));
        assert_eq!(written(&mut log), (0, false), "and none apart");
        // What an earlier BACKCORD logged after those apart stays in order.
        let read = Log::read(vec![entry("1", 1), entry("3", 3)], vec![entry("2", 2)]);
        let order: Vec<u64> = read.entries.iter().map(|entry| entry.at).collect();
        assert_eq!(order, [1, 2, 3]);
    }

    #[test]
    fn an_emptied_log_is_written_whole() {
        let mut log = Log {
            rewrite: true,
            ..Log::default()
        };
        log.add(entry("1", 1));
        assert_eq!(written(&mut log), (1, true));
    }

    #[test]
    fn an_older_entry_changed_writes_the_whole_log() {
        let read = || {
            let mut older = entry("1", 1);
            older.files[0].saved = Some("1-0".into());
            Log::read(vec![older, entry("2", 2)], vec![entry("3", 3)])
        };
        assert_eq!(written(&mut read()), (1, false));
        let mut log = read();
        assert!(log.remove("1", 1));
        assert_eq!(written(&mut log), (2, true));
        let mut log = read();
        assert!(log.saved("2", 2, 0, "2-0".into()));
        assert_eq!(written(&mut log), (3, true));
        let mut log = read();
        assert!(log.retain_files(&HashSet::new()));
        assert_eq!(written(&mut log), (3, true));
        // In both files, after a crash between the two writes: once.
        let log = Log::read(vec![entry("1", 1), entry("2", 2)], vec![entry("2", 2)]);
        assert_eq!(copies(&log.entries), [entry("1", 1), entry("2", 2)]);
    }

    #[test]
    fn finds_entries_by_words_people_and_places() {
        let found = entry("1", 1);
        for words in [
            "hello",
            "bob",
            "#gen",
            "fake server",
            "cat.png",
            "20",
            "11",
            "10",
            "",
        ] {
            assert!(found.matches(words), "{words}");
        }
        assert!(!found.matches("goodbye"));
        assert_eq!(found.room(), "discord:10:11");
        assert_eq!(found.item(), "d:1");
    }

    #[test]
    fn leaves_out_bots_people_channels_and_servers_as_set() {
        let settings = Settings {
            ignore_bots: true,
            users: ids("30, 31"),
            channels: ids("12"),
            servers: ids("13"),
            ..Settings::START
        };
        assert_eq!(settings.users, ["30", "31"]);
        assert!(!settings.ignores(Some("10"), "11", "20", false));
        assert!(settings.ignores(Some("10"), "11", "20", true));
        assert!(settings.ignores(Some("10"), "11", "31", false));
        assert!(settings.ignores(Some("10"), "12", "20", false));
        assert!(settings.ignores(Some("13"), "11", "20", false));
        assert!(!settings.ignores(None, "11", "20", false));
    }
}
