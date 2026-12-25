//! Name History: the names and usernames BACKCORD has seen each person go
//! by, oldest first, with when each was first seen. Only kept while it's
//! on; written beside the cache, in `name-history.json`, at most once a
//! minute and once more as BACKCORD ends.

use std::{
    collections::HashMap,
    sync::{
        LazyLock, Mutex, PoisonError,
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

fn load(book: &mut Book) {
    if book.loaded {
        return;
    }
    book.loaded = true;
    let read: HashMap<String, Vec<Seen>> = file()
        .and_then(|file| crate::cache::read_own(&file))
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    for (user, seen) in read {
        if let Ok(user) = user.parse() {
            book.names.insert(user, seen);
        }
    }
}

/// The names `user` went by, oldest first.
pub fn of(user: &str) -> Vec<Seen> {
    let Ok(user) = user.parse::<u64>() else {
        return Vec::new();
    };
    let mut book = BOOK.lock().unwrap_or_else(PoisonError::into_inner);
    load(&mut book);
    book.names.get(&user).cloned().unwrap_or_default()
}

/// `user` was seen going by `name` and `username`.
pub(crate) fn saw(user: u64, name: Option<&str>, username: Option<&str>) {
    if !ON.load(Ordering::Relaxed) || (name.is_none() && username.is_none()) {
        return;
    }
    let mut book = BOOK.lock().unwrap_or_else(PoisonError::into_inner);
    load(&mut book);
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
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64);
    seen.push((name, username, now));
    if seen.len() > MOST {
        seen.remove(0);
    }
    book.dirty = true;
    if book.written.is_none_or(|at| at.elapsed() >= EVERY) {
        // Marked now, so nobody else starts a write; what's seen until the
        // thread reads the names goes with them.
        book.written = Some(Instant::now());
        drop(book);
        std::thread::spawn(flush);
    }
}

/// Writes the names seen since the last write: at most every [`EVERY`], and
/// as BACKCORD ends, when those seen within it were only marked.
pub fn flush() {
    let mut book = BOOK.lock().unwrap_or_else(PoisonError::into_inner);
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
