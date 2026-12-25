//! Message Logger's log: each message deleted or edited that it caught,
//! in any channel, with what it said, its files and whether it mentioned
//! this account (a ghost ping). It lives in memory, up to [`MOST`]
//! entries, and while Settings keep it, on disk encrypted for the login
//! (`backcord_discord::cache::message_log`), with the deleted messages'
//! files beside it in the space Settings give them. The Discord side adds
//! to it (`discord_text/logger.rs`); the window's Message Log reads it
//! through [`entries`] and [`version`].

use std::{
    collections::HashSet,
    sync::{
        Mutex, PoisonError, RwLock,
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
/// How many entries are written apart from the log before it's written
/// whole again: a busy account logs one every few seconds, and a full log is
/// megabytes. None that names a saved file is: a BACKCORD before 1.9.9 reads
/// the whole log alone, and deletes the files it doesn't name.
const LATEST: usize = 250;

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

/// The entries, oldest first, and what's done to them.
#[derive(Debug, Default)]
pub struct Log {
    pub entries: Vec<Entry>,
    /// How many of them, from the oldest, the whole log on disk has.
    kept: usize,
    /// One of those changed or went, or the whole log on disk isn't this one.
    rewrite: bool,
}

/// What a write puts on disk.
#[derive(Debug, PartialEq, Eq)]
enum Part {
    Whole(Vec<Entry>),
    /// Those the whole log on disk hasn't.
    Latest(Vec<Entry>),
}

impl Log {
    /// The log as it was on disk: the whole one, and the entries written
    /// apart since. One in both, after a crash between the two, counts once,
    /// with the files either names.
    fn read(whole: Vec<Entry>, latest: Vec<Entry>) -> Self {
        let mut log = Self {
            kept: whole.len(),
            entries: whole,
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
        let saved = |entry: &Entry| entry.files.iter().any(|file| file.saved.is_some());
        if !self.rewrite && latest.len() <= LATEST && !latest.iter().any(saved) {
            return Part::Latest(latest.to_vec());
        }
        self.kept = self.entries.len();
        self.rewrite = false;
        Part::Whole(self.entries.clone())
    }

    /// Adds an entry; the oldest past [`MOST`] go.
    pub fn add(&mut self, entry: Entry) {
        self.entries.push(entry);
        let over = self.entries.len().saturating_sub(MOST);
        self.entries.drain(..over);
        self.kept = self.kept.saturating_sub(over);
    }

    /// Adds an entry in place of the same one there.
    fn put(&mut self, entry: Entry) {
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
        let Some(file) = self.entries[place].files.get_mut(index) else {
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

    /// The names of the files kept on disk.
    pub fn file_names(&self) -> HashSet<String> {
        saved_files(&self.entries).cloned().collect()
    }

    /// Forgets the files kept but for those `left`; whether any went.
    pub fn retain_files(&mut self, left: &HashSet<String>) -> bool {
        let mut gone = false;
        for (place, entry) in self.entries.iter_mut().enumerate() {
            for file in &mut entry.files {
                if file.saved.as_ref().is_some_and(|name| !left.contains(name)) {
                    file.saved = None;
                    gone = true;
                    self.rewrite |= place < self.kept;
                }
            }
        }
        gone
    }
}

/// The log, and whose it is: the account it was read from disk for, and
/// the cache's session then. After a switch the files are another login's.
struct Store {
    log: Log,
    owner: Option<String>,
    session: u64,
    /// All that was kept was read: until it is, there are files on disk whose
    /// entries aren't here.
    whole: bool,
    /// The files the log on disk names: they stay until it's written without
    /// them.
    named: Option<HashSet<String>>,
}

impl Store {
    /// Whether the files on disk are those of this log.
    fn on_disk(&self) -> bool {
        self.owner.is_some() && self.session == cache::current_session()
    }
}

static STORE: Mutex<Store> = Mutex::new(Store {
    log: Log {
        entries: Vec::new(),
        kept: 0,
        rewrite: false,
    },
    owner: None,
    session: 0,
    whole: false,
    named: None,
});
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

fn store() -> std::sync::MutexGuard<'static, Store> {
    STORE.lock().unwrap_or_else(PoisonError::into_inner)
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
            (bytes + crate::held::weigh(entry), weighed + 1)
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
    std::thread::spawn(move || {
        if earlier.keep && !settings.keep {
            let _writing = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
            // Turned on again meanwhile, it may be written already.
            if !with_settings(|settings| settings.keep) {
                cache::keep_message_log(None::<&()>);
                store().named = None;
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

/// Counts the log's changes.
pub fn version() -> u64 {
    VERSION.load(Ordering::Relaxed)
}

/// The entries, oldest first.
pub fn entries() -> Vec<Entry> {
    store().log.entries.clone()
}

/// Whether the log was read for the account `me`.
pub fn read_for(me: &str) -> bool {
    let store = store();
    store.owner.as_deref() == Some(me) && store.on_disk()
}

/// Reads the log kept for the account `me`, unless it was; those caught
/// meanwhile go after it. Another account's go. It reads the disk, so the
/// async side calls it off its threads.
pub fn load(me: &str) {
    if read_for(me) || !cache::keeps_files() {
        return;
    }
    let session = cache::current_session();
    {
        // The same account's, linked again. What couldn't be read the last
        // time may be now.
        let mut store = store();
        if store.owner.as_deref() == Some(me) && store.whole {
            store.session = session;
            // Logged out of in between, its files went.
            store.log.rewrite = true;
            drop(store);
            write();
            return;
        }
    }
    let mut named = HashSet::new();
    let (kept, read) = if with_settings(|settings| settings.keep) {
        let whole: Option<Vec<Entry>> = cache::message_log();
        let latest: Option<Vec<Entry>> = cache::message_log_latest();
        let read = [whole.is_some(), latest.is_some()];
        let (whole, latest) = (whole.unwrap_or_default(), latest.unwrap_or_default());
        named.extend(saved_files(&whole).chain(saved_files(&latest)).cloned());
        (Log::read(whole, latest), read)
    } else {
        cache::keep_message_log(None::<&()>);
        (Log::default(), [false; 2])
    };
    let whole = cache::Halves::MessageLog.all_read(read);
    {
        let mut store = store();
        let ours = store.owner.as_deref() == Some(me);
        if ours && store.session == session {
            return;
        }
        let caught = std::mem::replace(&mut store.log, kept);
        if store.owner.is_none() || ours {
            for entry in caught.entries {
                // One here is newer than the same as it was kept.
                store.log.put(entry);
            }
        }
        store.whole = whole;
        store.named = Some(named);
        store.owner = Some(me.to_owned());
        store.session = session;
    }
    VERSION.fetch_add(1, Ordering::Relaxed);
    // BACKCORD ended without closing: what was written apart goes in the whole
    // log at once.
    if whole {
        save(true, false);
    }
    tidy_files();
}

/// Adds an entry.
pub fn record(entry: Entry) {
    store().log.add(entry);
    changed();
}

/// Keeps a deleted message's file on disk as `name`, and notes it in the
/// message's entry.
pub fn keep_file(id: &str, at: u64, index: usize, name: String, data: &[u8]) {
    let _one = FILES.lock().unwrap_or_else(PoisonError::into_inner);
    if cache::keep_logged_file(&name, data) && store().log.saved(id, at, index, name) {
        changed();
    }
}

/// Takes an entry out, and its files.
pub fn remove(id: &str, at: u64) {
    if store().log.remove(id, at) {
        changed();
        if cache::keeps_files() {
            std::thread::spawn(tidy_files);
        }
    }
}

/// Empties the log, on disk too, with its files.
pub fn clear() {
    store().log = Log {
        rewrite: true,
        ..Log::default()
    };
    VERSION.fetch_add(1, Ordering::Relaxed);
    if cache::keeps_files() {
        std::thread::spawn(|| {
            {
                let _writing = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
                cache::clear_message_log();
                let mut store = store();
                store.named = None;
                // Those logged meanwhile may have been written, and gone.
                store.log.rewrite = true;
            }
            // Written over, should the file not have let itself be deleted.
            changed();
        });
    }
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
/// which tidies again ([`save`]).
pub fn tidy_files() {
    let _one = FILES.lock().unwrap_or_else(PoisonError::into_inner);
    let (names, waiting) = {
        let store = store();
        if !store.on_disk() || !store.whole {
            return;
        }
        let names = store.log.file_names();
        let named = store.named.iter().flatten();
        let waiting: HashSet<String> = named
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
    let left: HashSet<String> = cache::retain_logged_files(&names, &waiting, budget)
        .into_iter()
        .collect();
    if store().log.retain_files(&left) {
        changed();
    }
}

fn changed() {
    VERSION.fetch_add(1, Ordering::Relaxed);
    if !with_settings(|settings| settings.keep) || !cache::keeps_files() {
        return;
    }
    if !SAVING.swap(true, Ordering::AcqRel) {
        std::thread::spawn(|| {
            std::thread::sleep(SAVE_AFTER);
            SAVING.store(false, Ordering::Release);
            write();
        });
    }
}

/// Writes the changes still waiting to be, as BACKCORD closes, all in the whole
/// log: the next BACKCORD may be one that reads nothing else.
pub fn flush() {
    save(true, SAVING.swap(false, Ordering::AcqRel));
}

/// Writes what changed of the log.
fn write() {
    save(false, true);
}

/// Writes what changed of the log, unless it isn't kept, wasn't read yet, or
/// is the account's before a switch. To `fold` is to write all of it when
/// some is only written apart, and nothing otherwise, but for a change
/// `waiting`.
fn save(fold: bool, waiting: bool) {
    let writing = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    if !with_settings(|settings| settings.keep) {
        return;
    }
    let (part, session) = {
        let mut store = store();
        if !store.on_disk() || (fold && !store.log.fold() && !waiting) {
            return;
        }
        (store.log.part(), store.session)
    };
    let entries = match part {
        Part::Whole(entries) => entries,
        Part::Latest(entries) => {
            cache::keep_message_log_latest((!entries.is_empty()).then_some(&entries));
            return;
        }
    };
    let kept = cache::keep_message_log(Some(&entries));
    let gone = {
        let mut store = store();
        if !kept {
            store.log.rewrite = true;
            false
        } else if store.session == session {
            let now: HashSet<String> = saved_files(&entries).cloned().collect();
            let before = store.named.replace(now.clone()).unwrap_or_default();
            !before.is_subset(&now)
        } else {
            false
        }
    };
    drop(writing);
    if gone {
        tidy_files();
    }
}

/// The names of the files `entries` kept on disk.
fn saved_files(entries: &[Entry]) -> impl Iterator<Item = &String> {
    entries
        .iter()
        .flat_map(|entry| &entry.files)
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
        let again = Log::read(whole, latest);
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
        assert_eq!(log.entries, [entry("1", 1), entry("2", 2)]);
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
