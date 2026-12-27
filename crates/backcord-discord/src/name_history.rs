//! Name History: the names and usernames BACKCORD has seen each person go
//! by, oldest first, with when each was first seen. Only kept while it's
//! on; written beside the cache, in `name-history.json`, at most once a
//! minute and once more as BACKCORD ends. Names are seen while the window
//! waits to read others ([`saw`]), so seeing one never waits here: neither
//! for the disk nor for the file being made.

use std::{
    collections::HashMap,
    sync::{
        LazyLock, Mutex, MutexGuard, PoisonError, TryLockError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// A name a person went by: shown name, username, first seen (Unix ms).
pub type Seen = (String, String, u64);

static ON: AtomicBool = AtomicBool::new(false);

struct Book {
    loaded: bool,
    names: HashMap<u64, Vec<Seen>>,
    dirty: bool,
    written: Option<Instant>,
    /// Counts the times it's made into its file, so an older one never lands
    /// last.
    copies: u64,
}

static BOOK: LazyLock<Mutex<Book>> = LazyLock::new(|| {
    Mutex::new(Book {
        loaded: false,
        names: HashMap::new(),
        dirty: false,
        written: None,
        copies: 0,
    })
});

/// A person seen while the book was busy or not read yet: who, their shown
/// name, username, and when (Unix ms).
type Heard = (u64, Option<String>, Option<String>, u64);

/// Those, until the next who has the book puts them in. Taken after [`BOOK`],
/// and never held while waiting for it.
static HEARD: Mutex<Vec<Heard>> = Mutex::new(Vec::new());
/// The most that wait; the rest are seen again later.
const MOST_HEARD: usize = MOST_PEOPLE;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The copy written last, held while one is written.
static WRITTEN: Mutex<u64> = Mutex::new(0);

/// How often the file is written at most.
const EVERY: Duration = Duration::from_secs(60);
/// The most names kept for one person.
const MOST: usize = 50;
/// The most people kept; past it, a quarter of those seen by one name only
/// go, the first seen first. Whoever changed names stays.
const MOST_PEOPLE: usize = 20_000;

fn forget(names: &mut HashMap<u64, Vec<Seen>>) {
    let mut single: Vec<(u64, u64)> = names
        .iter()
        .filter(|(_, seen)| seen.len() < 2)
        .map(|(user, seen)| (seen.first().map_or(0, |seen| seen.2), *user))
        .collect();
    single.sort_unstable();
    for (_, user) in single.iter().take(single.len().div_ceil(4)) {
        names.remove(user);
    }
}

fn file() -> Option<std::path::PathBuf> {
    Some(crate::cache::file()?.with_file_name("name-history.json"))
}

/// Whether names are kept.
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Keeps names from now on, or stops.
pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

/// Reads the file, once: before the book is taken, as a slow disk or an
/// antivirus may hold it a while. Without a place for it yet, a later call
/// reads it.
fn load() {
    /// Held by the one reading, which the others wait for.
    static READING: Mutex<()> = Mutex::new(());
    let _reading = lock(&READING);
    if lock(&BOOK).loaded {
        return;
    }
    let Some(file) = file() else {
        return;
    };
    let read = crate::cache::read_own(&file)
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let mut book = lock(&BOOK);
    take_read(&mut book, read);
    take_heard(&mut book, &HEARD);
}

/// Puts what the file had in `book`, before what was seen meanwhile.
fn take_read(book: &mut Book, read: HashMap<String, Vec<Seen>>) {
    book.loaded = true;
    for (user, seen) in read {
        let Ok(user) = user.parse() else {
            continue;
        };
        for (name, username, at) in book.names.insert(user, seen).unwrap_or_default() {
            note(book, user, Some(&name), Some(&username), at);
        }
    }
}

/// Puts those seen while the book was busy in it.
fn take_heard(book: &mut Book, heard: &Mutex<Vec<Heard>>) {
    let heard = std::mem::take(&mut *lock(heard));
    for (user, name, username, at) in heard {
        note(book, user, name.as_deref(), username.as_deref(), at);
    }
}

/// The names `user` went by, oldest first.
pub fn of(user: &str) -> Vec<Seen> {
    let Ok(user) = user.parse::<u64>() else {
        return Vec::new();
    };
    load();
    let mut book = lock(&BOOK);
    take_heard(&mut book, &HEARD);
    book.names.get(&user).cloned().unwrap_or_default()
}

/// What's to be done after a person was seen, on a thread of its own.
#[derive(Debug, PartialEq, Eq)]
enum After {
    Nothing,
    /// The file wasn't read yet.
    Read,
    /// The file is due.
    Write,
}

/// `user` was seen going by `name` and `username`. It's called with the
/// names the window reads locked, so it waits for nothing.
pub(crate) fn saw(user: u64, name: Option<&str>, username: Option<&str>) {
    if !ON.load(Ordering::Relaxed) || (name.is_none() && username.is_none()) {
        return;
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64);
    match hear(&BOOK, &HEARD, (user, name, username, now)) {
        After::Nothing => {}
        After::Read => read_soon(),
        After::Write => {
            spawn(flush);
        }
    }
}

/// Puts a person seen in `book`, or among those `heard` while it's busy or
/// unread.
fn hear(
    book: &Mutex<Book>,
    heard: &Mutex<Vec<Heard>>,
    (user, name, username, at): (u64, Option<&str>, Option<&str>, u64),
) -> After {
    let mut held = match book.try_lock() {
        Ok(book) => Some(book),
        Err(TryLockError::Poisoned(poisoned)) => Some(poisoned.into_inner()),
        Err(TryLockError::WouldBlock) => None,
    };
    if let Some(book) = held.as_mut().filter(|book| book.loaded) {
        take_heard(book, heard);
        note(book, user, name, username, at);
        if book.dirty && book.written.is_none_or(|at| at.elapsed() >= EVERY) {
            // Marked now, so nobody else starts a write; what's seen until
            // the thread reads the names goes with them.
            book.written = Some(Instant::now());
            return After::Write;
        }
        return After::Nothing;
    }
    let unread = held.is_some();
    drop(held);
    let mut heard = lock(heard);
    if heard.len() < MOST_HEARD {
        heard.push((
            user,
            name.map(str::to_owned),
            username.map(str::to_owned),
            at,
        ));
    }
    if unread { After::Read } else { After::Nothing }
}

/// Reads the file on a thread of its own, one at a time.
fn read_soon() {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if crate::cache::file().is_none() || STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    let started = spawn(|| {
        load();
        STARTED.store(false, Ordering::Release);
    });
    if !started {
        STARTED.store(false, Ordering::Release);
    }
}

/// Whether `work` runs, on a thread of its own.
fn spawn(work: fn()) -> bool {
    let started = std::thread::Builder::new()
        .name("backcord-names".into())
        .spawn(work);
    if let Err(error) = &started {
        tracing::warn!(%error, "could not start the name history's thread");
    }
    started.is_ok()
}

/// Puts a name in `book`, unless it's the one `user` goes by already.
fn note(book: &mut Book, user: u64, name: Option<&str>, username: Option<&str>, now: u64) {
    if book.names.len() >= MOST_PEOPLE && !book.names.contains_key(&user) {
        forget(&mut book.names);
    }
    let seen = book.names.entry(user).or_default();
    let last = seen.last().cloned();
    // A partial user object may leave one out: the last one stands.
    let name = name
        .map(str::to_owned)
        .or_else(|| last.as_ref().map(|last| last.0.clone()))
        .unwrap_or_default();
    let username = username
        .map(str::to_owned)
        .or_else(|| last.as_ref().map(|last| last.1.clone()))
        .unwrap_or_default();
    if last
        .as_ref()
        .is_some_and(|last| last.0 == name && last.1 == username)
    {
        return;
    }
    seen.push((name, username, now));
    if seen.len() > MOST {
        seen.remove(0);
    }
    book.dirty = true;
}

/// Writes the names seen since the last write: at most every [`EVERY`], and
/// as BACKCORD ends, when those seen within it were only marked.
pub fn flush() {
    if !lock(&HEARD).is_empty() {
        load();
    }
    let mut book = lock(&BOOK);
    // Not read yet, it would be written over with what was seen since.
    if !book.loaded {
        return;
    }
    take_heard(&mut book, &HEARD);
    if !book.dirty {
        return;
    }
    let (copy, json) = take_dirty(&mut book);
    drop(book);
    if let Some(json) = json {
        write(copy, &json);
    }
}

/// The file's bytes, and which copy they are, marking it written now. Made
/// from the names where they are: a copy of 20,000 people's first took
/// several times the file, each minute.
fn take_dirty(book: &mut Book) -> (u64, Option<Vec<u8>>) {
    book.written = Some(Instant::now());
    book.dirty = false;
    book.copies += 1;
    // JSON's keys are text, as which it writes the ids.
    (book.copies, serde_json::to_vec(&book.names).ok())
}

/// Writes `json`, unless a newer copy was written already.
fn write(copy: u64, json: &[u8]) {
    let mut written = WRITTEN.lock().unwrap_or_else(PoisonError::into_inner);
    if copy <= *written {
        return;
    }
    *written = copy;
    if let Some(file) = file()
        && let Err(error) = crate::cache::write_own(&file, json)
    {
        tracing::warn!(%error, "could not keep the name history");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The file is made from the names themselves, not a copy keyed by text:
    /// it has to read as it always did.
    #[test]
    fn the_file_keeps_its_form() {
        let seen: Seen = ("Bob".into(), "bob".into(), 5);
        let mut book = Book {
            loaded: true,
            names: HashMap::from([(9, vec![seen.clone()])]),
            dirty: true,
            written: None,
            copies: 0,
        };
        let (copy, json) = take_dirty(&mut book);
        let json = json.unwrap();
        assert_eq!((copy, book.dirty), (1, false));
        assert_eq!(json, br#"{"9":[["Bob","bob",5]]}"#);
        let read: HashMap<String, Vec<Seen>> = serde_json::from_slice(&json).unwrap();
        assert_eq!(read["9"], [seen]);
    }

    fn empty(loaded: bool) -> Book {
        Book {
            loaded,
            names: HashMap::new(),
            dirty: false,
            written: None,
            copies: 0,
        }
    }

    /// Whoever sees a name holds the names the window draws with: it waited
    /// while the file was made of 20,000 people, each minute, and the window
    /// stood still with it.
    #[test]
    fn a_name_seen_while_the_book_is_busy_waits_for_nobody() {
        let (book, heard) = (Mutex::new(empty(true)), Mutex::new(Vec::new()));
        let busy = book.lock().unwrap();
        let after = hear(&book, &heard, (9, Some("Bob"), Some("bob"), 5));
        assert_eq!(after, After::Nothing);
        assert_eq!(heard.lock().unwrap().len(), 1, "it's not lost");
        drop(busy);
        let after = hear(&book, &heard, (9, Some("Rob"), None, 6));
        assert_eq!(after, After::Write);
        assert!(heard.lock().unwrap().is_empty());
        let seen = |name: &str, at: u64| (name.to_owned(), "bob".to_owned(), at);
        assert_eq!(
            book.lock().unwrap().names[&9],
            [seen("Bob", 5), seen("Rob", 6)]
        );
    }

    /// The first name seen read the file there and then, with the window
    /// waiting for the disk. What's seen before it's read goes after it.
    #[test]
    fn names_seen_before_the_file_is_read_go_after_it() {
        let (book, heard) = (Mutex::new(empty(false)), Mutex::new(Vec::new()));
        for (name, at) in [("Bob", 5), ("Rob", 6)] {
            let after = hear(&book, &heard, (9, Some(name), Some("bob"), at));
            assert_eq!(after, After::Read);
        }
        let mut book = book.into_inner().unwrap();
        assert!(book.names.is_empty() && !book.dirty);
        let seen = |name: &str, at: u64| (name.to_owned(), "bob".to_owned(), at);
        take_read(
            &mut book,
            HashMap::from([("9".to_owned(), vec![seen("Bobby", 1), seen("Bob", 2)])]),
        );
        take_heard(&mut book, &heard);
        assert_eq!(
            book.names[&9],
            [seen("Bobby", 1), seen("Bob", 2), seen("Rob", 6)]
        );
        assert!(book.loaded && book.dirty);
    }

    /// Everyone met was kept for good, and the file grew with them. Whoever
    /// changed names isn't what goes to make room.
    #[test]
    fn a_full_history_forgets_the_oldest_who_never_changed_names() {
        let seen = |name: &str, at: u64| (name.to_owned(), name.to_owned(), at);
        let mut names: HashMap<u64, Vec<Seen>> = (1..=8)
            .map(|user| (user, vec![seen("one", user * 10)]))
            .collect();
        names.insert(9, vec![seen("old", 1), seen("new", 2)]);
        forget(&mut names);
        let mut left: Vec<u64> = names.keys().copied().collect();
        left.sort_unstable();
        assert_eq!(left, [3, 4, 5, 6, 7, 8, 9]);
        assert_eq!(names[&9].len(), 2);
    }
}
