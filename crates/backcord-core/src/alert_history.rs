//! Alert History: while it's on, each notification BACKCORD raised, those it
//! kept quiet too, is kept with when it came, where from and what it said,
//! so the inbox's History can list them. It lives in memory, up to [`MOST`]
//! entries of at most the days chosen, and on disk encrypted for the login
//! (`backcord_discord::cache::alert_history`), with what changed since the last
//! whole write apart, as [`crate::send_trail`] keeps the messages sent;
//! unlinking the account deletes both files. Nothing of it is uploaded.
//!
//! A message deleted on Discord loses its text here, unless Message Logger
//! is on, which keeps what's deleted. A notification carries no message id,
//! so the Discord side notes it as it makes one ([`note`]) and the window
//! asks for it as it records ([`noted`]). What's deleted while BACKCORD
//! is closed, or the plug-in off, isn't learned.

use std::{
    collections::VecDeque,
    hash::{DefaultHasher, Hash, Hasher},
    sync::{
        Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use backcord_discord::{
    cache::{self, FilesOf, Halves},
    service::{Discord, Live},
};
use serde::{Deserialize, Serialize};

use crate::{left_account::Turns, shared::Shared};

/// The most entries kept: the oldest go first.
pub const MOST: usize = 5_000;
/// How many days of them are kept unless chosen.
pub const DAYS: u32 = 30;
/// How long an entry's text runs, in characters.
const TEXT: usize = 300;
/// The most entries written beside the whole history before it's written
/// again.
const LATEST: usize = 250;
/// How long changes rest before they're written: one write for a burst.
const SAVE_AFTER: Duration = Duration::from_secs(2);
/// The most messages noted for the notifications on their way, and the
/// most deletions remembered while the history is being read.
const NOTES: usize = 64;
const FORGOTTEN: usize = 1_000;
const DAY: u64 = 24 * 60 * 60 * 1000;

/// A notification, as it came.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// The message it told of, by its timeline item (`d:` and its id).
    #[serde(default)]
    pub item: Option<String>,
    pub room: String,
    pub title: String,
    pub body: String,
    /// When it came, in Unix milliseconds.
    pub at: u64,
    #[serde(default)]
    pub mention: bool,
    #[serde(default)]
    pub call: bool,
    /// Something kept it quiet: a break, a bundle, Focus Mode and the like.
    #[serde(default)]
    pub held: bool,
    /// Its message was deleted since, and its text is gone with it.
    #[serde(default)]
    pub gone: bool,
}

impl Entry {
    /// Whether both are the same notification, whatever became of its text.
    fn same(&self, other: &Self) -> bool {
        self.at == other.at && self.room == other.room && self.title == other.title
    }
}

/// The start of `body`, as long as an entry's text runs.
fn cut(body: String) -> String {
    match body.char_indices().nth(TEXT) {
        Some((end, _)) => format!("{}…", body[..end].trim_end()),
        None => body,
    }
}

/// The entries, oldest first, and what of them is on disk.
#[derive(Debug, Default)]
struct Log {
    entries: Vec<Entry>,
    /// How many of them, from the oldest, the whole history on disk has.
    kept: usize,
    /// One of those went or changed, or the whole one on disk isn't this.
    rewrite: bool,
}

/// What a write puts on disk.
#[derive(Debug, PartialEq, Eq)]
enum Part {
    Whole(Vec<Entry>),
    /// Those the whole history on disk hasn't.
    Latest(Vec<Entry>),
}

impl Part {
    /// Writes it among the files of the login `of`; whether it's kept.
    fn keep(&self, of: &FilesOf) -> bool {
        match self {
            Self::Whole(entries) => Halves::AlertHistory.keep_whole(entries, of),
            Self::Latest(entries) => {
                let latest = (!entries.is_empty()).then_some(entries);
                Halves::AlertHistory.keep_latest(latest, of)
            }
        }
    }
}

impl Log {
    const fn new() -> Self {
        Self {
            entries: Vec::new(),
            kept: 0,
            rewrite: false,
        }
    }

    /// The history as it was on disk: the whole one, and what was written
    /// apart since. One in both, after a crash between the two, counts once.
    fn read(whole: Vec<Entry>, latest: Vec<Entry>) -> Self {
        let mut log = Self {
            kept: whole.len(),
            entries: whole,
            rewrite: false,
        };
        let whole = log.kept;
        for entry in latest {
            let mut last = log.entries[..whole].iter().rev().take(LATEST);
            if !last.any(|kept| kept.same(&entry)) {
                log.entries.push(entry);
            }
        }
        log
    }

    /// Adds an entry; the oldest past [`MOST`] go.
    fn add(&mut self, entry: Entry) {
        self.entries.push(entry);
        let over = self.entries.len().saturating_sub(MOST);
        self.entries.drain(..over);
        self.kept = self.kept.saturating_sub(over);
    }

    /// Lets go of those that came before `first`, on disk too.
    fn drop_older(&mut self, first: u64) -> bool {
        let old = self
            .entries
            .iter()
            .take_while(|entry| entry.at < first)
            .count();
        self.entries.drain(..old);
        self.kept = self.kept.saturating_sub(old);
        self.rewrite |= old > 0;
        old > 0
    }

    /// Lets go of the text of the message `item`, deleted.
    fn forget(&mut self, item: &str) -> bool {
        let found = self
            .entries
            .iter()
            .rposition(|entry| !entry.gone && entry.item.as_deref() == Some(item));
        let Some(place) = found else {
            return false;
        };
        let entry = &mut self.entries[place];
        entry.body = String::new();
        entry.gone = true;
        self.rewrite |= place < self.kept;
        true
    }

    /// Has the next write be the whole history if some of it isn't there
    /// yet; whether that is so.
    fn fold(&mut self) -> bool {
        self.rewrite |= self.kept < self.entries.len();
        self.rewrite
    }

    /// What's to be written now: only the newest entries, unless there are
    /// more than [`LATEST`] or one of the others changed. A whole history
    /// counts as written from here on.
    fn part(&mut self) -> Part {
        let latest = self.entries.get(self.kept..).unwrap_or_default();
        if !self.rewrite && latest.len() <= LATEST {
            return Part::Latest(latest.to_vec());
        }
        self.kept = self.entries.len();
        self.rewrite = false;
        Part::Whole(self.entries.clone())
    }
}

/// The history, and whose it is: the account it was read from disk for.
struct Store {
    log: Log,
    owner: Option<String>,
    /// The messages deleted before it was read.
    forgotten: VecDeque<String>,
    /// The messages whose notifications are on their way.
    pending: VecDeque<Note>,
    /// How many times it was emptied: one read from disk before is gone.
    clears: u64,
}

impl Store {
    const fn new() -> Self {
        Self {
            log: Log::new(),
            owner: None,
            forgotten: VecDeque::new(),
            pending: VecDeque::new(),
            clears: 0,
        }
    }

    /// Puts `kept`, read from disk for `me` when it had been emptied so many
    /// times (`clears`), under what was recorded meanwhile.
    fn take_in(&mut self, me: &str, kept: Log, clears: u64) {
        let kept = if self.clears == clears {
            kept
        } else {
            // Emptied while it was read: written over, on disk too.
            Log {
                rewrite: true,
                ..Log::new()
            }
        };
        let caught = std::mem::replace(&mut self.log, kept);
        let forgotten = std::mem::take(&mut self.forgotten);
        if self.owner.is_none() {
            for entry in caught.entries {
                self.log.add(entry);
            }
            for item in forgotten {
                self.log.forget(&item);
            }
        }
        self.log.drop_older(since());
        self.owner = Some(me.to_owned());
    }
}

/// A message a notification is on its way for.
#[derive(Debug, PartialEq, Eq)]
struct Note {
    room: String,
    /// Its text's.
    hash: u64,
    item: String,
    /// It was deleted meanwhile.
    gone: bool,
}

#[cfg(not(any(test, feature = "test-fixtures")))]
fn store() -> MutexGuard<'static, Store> {
    static STORE: Mutex<Store> = Mutex::new(Store::new());
    lock(&STORE)
}

/// Each test's own, on its thread: side by side they'd read each other's,
/// or lose theirs as another leaves its account.
#[cfg(any(test, feature = "test-fixtures"))]
fn store() -> MutexGuard<'static, Store> {
    thread_local! {
        static STORE: &'static Mutex<Store> = Box::leak(Box::new(Mutex::new(Store::new())));
    }
    lock(STORE.with(|store| *store))
}

/// Whose turn it is to write the history, and what the accounts left had to.
static TURNS: Turns<(Part, FilesOf)> = Turns::new(
    |(part, of)| part.keep(of),
    |(_, first), (_, then)| first.same_login(then),
);
/// The account whose history was asked to be read.
static ASKED: Mutex<Option<String>> = Mutex::new(None);
/// Counts the history's changes, so the window reads it again only then.
static VERSION: AtomicU64 = AtomicU64::new(0);
/// A write is waiting.
static SAVING: AtomicBool = AtomicBool::new(false);
/// Alert History, as Settings say: off unless turned on; and its days.
static ON: Shared<bool> = Shared::<bool>::new(false);
static KEEP: Shared<u32> = Shared::<u32>::new(DAYS);

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether it records.
pub fn on() -> bool {
    ON.load()
}

/// Turns it on or off and says how many days it keeps, as Settings do. Off,
/// what it kept stays until it's cleared.
pub fn set(on: bool, days: u32) {
    ON.store(on);
    KEEP.store(days);
}

/// Lets go of what's older than the days kept, on disk too, once they were
/// changed: that of the account `me` is read for it, on a thread of its own.
pub fn trim(me: Option<&str>) {
    let me = me.map(str::to_owned);
    backcord_discord::threads::on_its_own("backcord-alerts-trim", move || {
        if let Some(me) = me {
            read(&me);
        }
        let first = since();
        let went = store().log.drop_older(first);
        if went {
            changed();
        }
    });
}

/// Counts the history's changes.
pub fn version() -> u64 {
    VERSION.load(Ordering::Relaxed)
}

/// The first moment kept, in Unix milliseconds.
fn since() -> u64 {
    crate::clock::now_ms().saturating_sub(u64::from(KEEP.load()) * DAY)
}

/// The newest `most` entries of the days kept, newest first, and how many
/// there are in all.
pub fn newest(most: usize) -> (Vec<Entry>, usize) {
    let since = since();
    let store = store();
    let kept = || {
        store
            .log
            .entries
            .iter()
            .rev()
            .filter(move |entry| entry.at >= since)
    };
    (kept().take(most).cloned().collect(), kept().count())
}

fn hash(body: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    body.hash(&mut hasher);
    hasher.finish()
}

/// The message `id` notifies in `room`, saying `body`: remembered for
/// the window, whose notification doesn't say which it is.
pub fn note(room: &str, body: &str, id: &str) {
    if !on() {
        return;
    }
    let mut store = store();
    let pending = &mut store.pending;
    if pending.len() == NOTES {
        pending.pop_front();
    }
    pending.push_back(Note {
        room: room.to_owned(),
        hash: hash(body),
        item: format!("d:{id}"),
        gone: false,
    });
}

/// The message that notified in `room` saying `body`, by its timeline
/// item, and whether it was deleted meanwhile.
pub fn noted(room: &str, body: &str) -> Option<(String, bool)> {
    let mut store = store();
    let pending = &mut store.pending;
    let hash = hash(body);
    let place = pending
        .iter()
        .rposition(|note| note.hash == hash && note.room == room)?;
    pending.remove(place).map(|note| (note.item, note.gone))
}

/// Records a notification of the account `me`.
pub fn record(me: Option<&str>, entry: Entry) {
    if let Some(me) = me {
        start_reading(me);
    }
    let since = since();
    {
        let mut store = store();
        store.log.add(Entry {
            body: if entry.gone {
                String::new()
            } else {
                cut(entry.body)
            },
            ..entry
        });
        // A day at a time, as it writes the whole history again; the list
        // leaves out what's older meanwhile.
        let oldest = store.log.entries.first().map(|entry| entry.at);
        if oldest.is_some_and(|at| at + DAY < since) {
            store.log.drop_older(since);
        }
    }
    changed();
}

/// Follows the messages deleted on Discord, whose text goes from the
/// history too.
pub(crate) fn observe(event: &Live, discord: &Discord) {
    let Live::Deleted { id, .. } = event else {
        return;
    };
    if crate::extras::message_logger() {
        return;
    }
    if on() {
        let me = discord.snapshots().borrow().user_id.clone();
        if let Some(me) = me {
            start_reading(&me);
        }
    }
    forget(id);
}

/// Lets go of the text of the message `id`, deleted on Discord.
pub fn forget(id: &str) {
    let item = format!("d:{id}");
    let found = {
        let mut store = store();
        for note in store.pending.iter_mut().filter(|note| note.item == item) {
            note.gone = true;
        }
        if store.owner.is_none() && on() {
            if store.forgotten.len() == FORGOTTEN {
                store.forgotten.pop_front();
            }
            store.forgotten.push_back(item.clone());
        }
        store.log.forget(&item)
    };
    if found {
        changed();
    }
}

/// Reads the history kept for `me` once, on a thread of its own.
fn start_reading(me: &str) {
    if !cache::keeps_files() || !ask(me) {
        return;
    }
    let me = me.to_owned();
    backcord_discord::threads::on_its_own("backcord-alerts-read", move || load(&me));
}

/// Notes that `me`'s is wanted; whether it wasn't yet.
fn ask(me: &str) -> bool {
    let mut asked = lock(&ASKED);
    if asked.as_deref() == Some(me) {
        return false;
    }
    *asked = Some(me.to_owned());
    true
}

/// Reads the history kept for `me` unless it was, for the inbox to show. It
/// reads the disk: the window calls it off its thread.
pub fn read(me: &str) {
    if cache::keeps_files() {
        ask(me);
        load(me);
    }
}

/// Whether the history shown is all there is of the account `me`.
pub fn read_for(me: &str) -> bool {
    !cache::keeps_files() || store().owner.as_deref() == Some(me)
}

/// Reads the history kept for the account `me`, unless it was; what's
/// recorded meanwhile goes after it.
fn load(me: &str) {
    let session = cache::current_session();
    if read_for(me) {
        return;
    }
    // Left and signed in again: what was still to write is read too.
    drop(TURNS.turn());
    let clears = store().clears;
    let (whole, latest) = (cache::alert_history(), cache::alert_history_latest());
    let all = Halves::AlertHistory.all_read([whole.is_some(), latest.is_some()]);
    let kept = Log::read(whole.unwrap_or_default(), latest.unwrap_or_default());
    {
        let mut asked = lock(&ASKED);
        let now = cache::current_session();
        if !crate::send_trail::still_asked(&mut asked, me, session, now) {
            return;
        }
        let mut store = store();
        if store.owner.as_deref() == Some(me) {
            return;
        }
        store.take_in(me, kept, clears);
    }
    VERSION.fetch_add(1, Ordering::Relaxed);
    // BACKCORD ended without closing: what was written apart goes in the
    // whole history at once.
    if all {
        save(true, false);
    }
}

/// Empties the history, on disk too.
pub fn clear() {
    {
        let mut store = store();
        store.log = Log {
            rewrite: true,
            ..Log::new()
        };
        store.forgotten.clear();
        store.clears += 1;
    }
    VERSION.fetch_add(1, Ordering::Relaxed);
    if let Some(of) = FilesOf::now() {
        backcord_discord::threads::on_its_own("backcord-alerts-clear", move || {
            {
                let _writing = TURNS.turn();
                TURNS.let_go_of(&of);
                Halves::AlertHistory.delete(&of);
                // Those recorded meanwhile may have been written, and gone.
                store().log.rewrite = true;
            }
            // Written over, should the file not have let itself be deleted.
            changed();
        });
    }
}

/// Writes the history and lets go of it, as BACKCORD leaves its account.
/// It's written on another thread, as that account's whoever is linked by
/// then, and not at all once it was unlinked, which deletes the files.
pub(crate) fn leave_account() {
    // First, so one still being read isn't put here after.
    *lock(&ASKED) = None;
    let left = {
        let mut store = store();
        let log = std::mem::replace(&mut store.log, Log::new());
        store.forgotten.clear();
        store.pending.clear();
        store.owner.take().map(|_| log)
    };
    if let Some(mut log) = left
        && let Some(of) = FilesOf::now()
    {
        log.fold();
        TURNS.leave((log.part(), of), "backcord-alerts-left");
    }
    VERSION.fetch_add(1, Ordering::Relaxed);
}

fn changed() {
    VERSION.fetch_add(1, Ordering::Relaxed);
    if !cache::keeps_files() {
        return;
    }
    if !SAVING.swap(true, Ordering::AcqRel) {
        let started = backcord_discord::threads::on_its_own("backcord-alerts-save", || {
            std::thread::sleep(SAVE_AFTER);
            SAVING.store(false, Ordering::Release);
            save(false, true);
        });
        if !started {
            SAVING.store(false, Ordering::Release);
        }
    }
}

/// Writes what isn't in the whole history there at once, as BACKCORD closes.
pub fn flush() {
    save(true, SAVING.swap(false, Ordering::AcqRel));
}

/// Writes what changed of the history, unless it wasn't read yet. To `fold`
/// is to write all of it when some is only written apart, and nothing
/// otherwise, but for a change `waiting`.
fn save(fold: bool, waiting: bool) {
    let _writing = TURNS.turn();
    let (part, of, owner) = {
        let mut store = store();
        if store.owner.is_none() || (fold && !store.log.fold() && !waiting) {
            return;
        }
        // Whose it is, while it's the store's: left from here on, it's still
        // written as that login's.
        let Some(of) = FilesOf::now() else {
            return;
        };
        (store.log.part(), of, store.owner.clone())
    };
    if part.keep(&of) {
        TURNS.let_go_of(&of);
        return;
    }
    let mut store = store();
    if store.owner == owner {
        store.log.rewrite = true;
    } else {
        // Left meanwhile, nobody else has it any more.
        TURNS.put_back((part, of), "backcord-alerts-left");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: u64) -> Entry {
        Entry {
            item: Some(format!("d:{id}")),
            room: "discord:10:11".into(),
            title: "Sam in #general (Test)".into(),
            body: format!("message {id}"),
            at: id,
            ..Entry::default()
        }
    }

    fn entries(from: u64, to: u64) -> Vec<Entry> {
        (from..to).map(entry).collect()
    }

    /// Only the newest are written beside the whole history, until there
    /// are many or an older one changes.
    #[test]
    fn what_is_new_is_written_apart() {
        let mut log = Log::read(entries(0, 3), Vec::new());
        log.add(entry(3));
        assert_eq!(log.part(), Part::Latest(entries(3, 4)));
        assert_eq!(log.part(), Part::Latest(entries(3, 4)), "still apart");
        // One of the latest deleted is written apart again, without it.
        assert!(log.forget("d:3"));
        let Part::Latest(latest) = log.part() else {
            panic!("the whole one has none of it");
        };
        assert!(latest[0].gone && latest[0].body.is_empty());
        // One of the whole's has it written again.
        assert!(log.forget("d:1"));
        let Part::Whole(whole) = log.part() else {
            panic!("the text stayed on disk");
        };
        assert_eq!(whole.len(), 4);
        assert!(whole[1].gone && whole[1].body.is_empty());
        assert_eq!(whole[1].title, "Sam in #general (Test)");
        assert_eq!(whole[2].body, "message 2", "the others stay");
        assert_eq!(log.part(), Part::Latest(Vec::new()));
        assert!(!log.forget("d:1"), "once");
        assert!(!log.forget("d:99"));
    }

    /// Written whole, then ended before the part apart was deleted.
    #[test]
    fn one_in_both_files_counts_once() {
        let mut gone = entry(2);
        gone.gone = true;
        gone.body.clear();
        let log = Log::read(vec![entry(1), gone], vec![entry(2), entry(3)]);
        assert_eq!(log.entries.len(), 3);
        assert!(log.entries[1].gone, "the whole one is the later");
        assert_eq!(log.kept, 2);
    }

    #[test]
    fn the_oldest_go() {
        let mut log = Log::read(entries(0, 4), Vec::new());
        assert!(log.drop_older(2));
        assert_eq!(log.entries, entries(2, 4));
        assert!(log.rewrite, "from the disk too");
        assert!(!log.drop_older(2));
        let mut log = Log::read(entries(0, MOST as u64), Vec::new());
        log.add(entry(MOST as u64));
        assert_eq!(log.entries.len(), MOST);
        assert_eq!(log.entries[0].at, 1);
    }

    /// Emptied while it was being read, only what came after is there.
    #[test]
    fn a_history_emptied_while_it_was_read_stays_so() {
        let now = crate::clock::now_ms();
        let read = || Log::read(vec![entry(now)], Vec::new());
        let mut store = Store::new();
        store.take_in("1", read(), 0);
        assert_eq!(store.log.entries, [entry(now)]);
        assert!(!store.log.rewrite);
        let mut store = Store::new();
        store.clears = 1;
        store.log.add(entry(now + 1));
        store.take_in("1", read(), 0);
        assert_eq!(store.log.entries, [entry(now + 1)]);
        assert!(store.log.rewrite, "on disk too");
    }

    #[test]
    fn a_long_text_is_cut() {
        assert_eq!(cut("short".into()), "short");
        let long = cut("è".repeat(TEXT + 5));
        assert_eq!(long.chars().count(), TEXT + 1);
        assert!(long.ends_with('…'));
    }

    /// The message is told by its conversation and its text, the last one
    /// first, and once; nothing is noted while it's off.
    #[test]
    fn a_notification_finds_its_message() {
        const ROOM: &str = "alert-history-notes";
        set(false, DAYS);
        note(ROOM, "hi", "1");
        assert_eq!(noted(ROOM, "hi"), None, "off");
        set(true, DAYS);
        note(ROOM, "hi", "1");
        note(ROOM, "hi", "2");
        note(ROOM, "deleted", "3");
        forget("3");
        assert_eq!(noted("alert-history-other", "hi"), None);
        assert_eq!(noted(ROOM, "hi"), Some(("d:2".into(), false)));
        assert_eq!(noted(ROOM, "hi"), Some(("d:1".into(), false)));
        assert_eq!(noted(ROOM, "hi"), None);
        assert_eq!(noted(ROOM, "deleted"), Some(("d:3".into(), true)));
        set(false, DAYS);
    }
}
