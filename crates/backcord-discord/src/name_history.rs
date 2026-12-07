//! Name History: the names and usernames BACKCORD has seen each person go
//! by, oldest first, with when each was first seen. Only kept while it's
//! on; written beside the cache, in `name-history.json`, at most once a
//! minute.

use std::{
    collections::HashMap,
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// A name a person went by: shown name, username, first seen (Unix ms).
pub type Seen = (String, String, u64);

static ON: AtomicBool = AtomicBool::new(false);

struct Book {
    loaded: bool,
    names: Option<HashMap<u64, Vec<Seen>>>,
    dirty: bool,
    written: Option<Instant>,
}

static BOOK: Mutex<Book> = Mutex::new(Book {
    loaded: false,
    names: None,
    dirty: false,
    written: None,
});

/// How often the file is written at most.
const EVERY: Duration = Duration::from_secs(60);
/// The most names kept for one person.
const MOST: usize = 50;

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
    book.names.get_or_insert_with(HashMap::new);
    let read: HashMap<String, Vec<Seen>> = file()
        .and_then(|file| std::fs::read(file).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    for (user, seen) in read {
        if let Ok(user) = user.parse() {
            book.names
                .get_or_insert_with(HashMap::new)
                .insert(user, seen);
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
    book.names
        .as_ref()
        .and_then(|names| names.get(&user).cloned())
        .unwrap_or_default()
}

/// `user` was seen going by `name` and `username`.
pub(crate) fn saw(user: u64, name: Option<&str>, username: Option<&str>) {
    if !ON.load(Ordering::Relaxed) || (name.is_none() && username.is_none()) {
        return;
    }
    let mut book = BOOK.lock().unwrap_or_else(PoisonError::into_inner);
    load(&mut book);
    let seen = book
        .names
        .get_or_insert_with(HashMap::new)
        .entry(user)
        .or_default();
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
        book.written = Some(Instant::now());
        book.dirty = false;
        let kept: HashMap<String, Vec<Seen>> = book
            .names
            .iter()
            .flatten()
            .map(|(user, seen)| (user.to_string(), seen.clone()))
            .collect();
        drop(book);
        std::thread::spawn(move || {
            if let Some(file) = file()
                && let Ok(json) = serde_json::to_vec(&kept)
                && let Err(error) = crate::cache::write_bytes(&file, &json)
            {
                tracing::warn!(%error, "could not keep the name history");
            }
        });
    }
}
