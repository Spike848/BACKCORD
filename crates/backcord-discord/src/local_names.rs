//! Local Nicknames: names this account gives anyone, shown only in
//! BACKCORD's window in place of their own and their server nicknames;
//! Discord isn't told. They're kept beside the cache, in
//! `local-nicknames.json`, as an object of user ids to names.
//!
//! Mark User: someone marked keeps the name they had when marked (their
//! local nickname, if they had one), whatever they rename to and whatever
//! local nickname they're given after, until unmarked; kept in
//! `marked-users.json` the same way, and shown in red in voice.

use std::{
    collections::HashMap,
    sync::{
        PoisonError, RwLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

use crate::cache::OwnSeen;

/// The names, by user id. Each is leaked once set, so lookups can lend it
/// for as long as the names they stand in for; a person renames rarely.
static NAMES: RwLock<Option<HashMap<u64, &'static str>>> = RwLock::new(None);

/// The marked, by user id, with the name each keeps (empty when none was
/// known as they were marked).
static MARKED: RwLock<Option<HashMap<u64, &'static str>>> = RwLock::new(None);

/// Mark User, on unless turned off: while off, nobody shows as marked and
/// their names aren't held.
static MARKS_ON: AtomicBool = AtomicBool::new(true);

type Names = RwLock<Option<HashMap<u64, &'static str>>>;

fn file() -> Option<std::path::PathBuf> {
    Some(crate::cache::file()?.with_file_name("local-nicknames.json"))
}

fn marked_file() -> Option<std::path::PathBuf> {
    Some(crate::cache::file()?.with_file_name("marked-users.json"))
}

fn read(file: Option<std::path::PathBuf>, into: &Names) {
    let read: HashMap<String, String> = file
        .and_then(|file| crate::cache::read_own(&file))
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let names = read
        .into_iter()
        .filter_map(|(user, name)| Some((user.parse().ok()?, &*Box::leak(name.into_boxed_str()))))
        .collect();
    *into.write().unwrap_or_else(PoisonError::into_inner) = Some(names);
}

/// Reads the kept names and marks, once, as a session starts.
pub fn load() {
    read(file(), &NAMES);
    read(marked_file(), &MARKED);
}

/// Takes in the names and marks another window on this folder wrote,
/// whether any; it reads the disk.
pub(crate) fn follow() -> bool {
    static NAMES_SEEN: OwnSeen = OwnSeen::new();
    static MARKED_SEEN: OwnSeen = OwnSeen::new();
    let mut news = false;
    for (seen, file, names) in [
        (&NAMES_SEEN, file(), &NAMES),
        (&MARKED_SEEN, marked_file(), &MARKED),
    ] {
        if let Some(file) = file {
            news |= seen.follow(&file, names, read_again);
        }
    }
    if news {
        GENERATION.fetch_add(1, Ordering::Relaxed);
    }
    news
}

/// The names `data` keeps, those `before` has the same not leaked anew.
fn read_again(
    data: &[u8],
    before: &HashMap<u64, &'static str>,
) -> Option<HashMap<u64, &'static str>> {
    let read: HashMap<String, String> = serde_json::from_slice(data).ok()?;
    let names = read.into_iter().filter_map(|(user, name)| {
        let user = user.parse::<u64>().ok()?;
        let name = match before.get(&user) {
            Some(known) if **known == *name => *known,
            _ => &*Box::leak(name.into_boxed_str()),
        };
        Some((user, name))
    });
    Some(names.collect())
}

fn lookup(names: &Names, user: u64) -> Option<&'static str> {
    names
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()?
        .get(&user)
        .copied()
}

/// How often a name or mark changed, for what shows names to notice.
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// Changes with each name given, mark or turn of Mark User's switch; always
/// 0 in this crate's tests, which run together and compare versions.
pub fn generation() -> u64 {
    if cfg!(test) {
        0
    } else {
        GENERATION.load(Ordering::Relaxed)
    }
}

/// The local nickname `user` was given, whatever name a mark holds.
pub fn given(user: &str) -> Option<&'static str> {
    lookup(&NAMES, user.parse().ok()?)
}

/// The name held for `user` since they were marked, with Mark User on.
pub fn held(user: &str) -> Option<&'static str> {
    marked(user)
        .then(|| lookup(&MARKED, user.parse().ok()?))
        .flatten()
        .filter(|held| !held.is_empty())
}

/// The name `user` shows by here: the one held since they were marked,
/// else their local nickname, if either.
pub fn get(user: u64) -> Option<&'static str> {
    if MARKS_ON.load(Ordering::Relaxed)
        && let Some(held) = lookup(&MARKED, user).filter(|held| !held.is_empty())
    {
        return Some(held);
    }
    lookup(&NAMES, user)
}

/// Turns Mark User on or off.
pub fn set_marks_on(on: bool) {
    if MARKS_ON.swap(on, Ordering::Relaxed) != on {
        GENERATION.fetch_add(1, Ordering::Relaxed);
    }
}

/// Whether `user`, as their id's text, is marked, with Mark User on.
pub fn marked(user: &str) -> bool {
    MARKS_ON.load(Ordering::Relaxed)
        && user
            .parse::<u64>()
            .is_ok_and(|user| lookup(&MARKED, user).is_some())
}

/// Marks `user`, holding `name` as theirs, or unmarks them with None.
pub fn mark(user: &str, name: Option<&str>) {
    let Ok(id) = user.parse::<u64>() else {
        return;
    };
    change(&MARKED, marked_file(), id, name.map(str::trim));
}

/// The local nickname of the user with this id, as text.
pub fn of(user: &str) -> Option<&'static str> {
    get(user.parse().ok()?)
}

/// Gives `user` a local nickname, or takes it away with an empty one, and
/// keeps the names.
pub fn set(user: &str, name: &str) {
    let Ok(id) = user.parse::<u64>() else {
        return;
    };
    let name = Some(name.trim()).filter(|name| !name.is_empty());
    change(&NAMES, file(), id, name);
}

/// Sets or removes `id`'s entry in `names` and in `file`: that one alone, as
/// another window on the folder may have written others.
fn change(names: &Names, file: Option<std::path::PathBuf>, id: u64, name: Option<&str>) {
    {
        let mut names = names.write().unwrap_or_else(PoisonError::into_inner);
        let names = names.get_or_insert_with(HashMap::new);
        match name {
            None => names.remove(&id),
            Some(name) => names.insert(id, Box::leak(name.to_owned().into_boxed_str())),
        };
        // With the names held, so reading them again doesn't miss it.
        if let Some(file) = file {
            crate::cache::change_own(&file, None, &id.to_string(), name.map(Into::into));
        }
    }
    GENERATION.fetch_add(1, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_name_is_given_and_taken_away() {
        super::set("77", "  Bestie ");
        assert_eq!(super::of("77"), Some("Bestie"));
        super::set("77", "");
        assert_eq!(super::of("77"), None);
        assert_eq!(super::of("not a number"), None);
    }

    /// Someone marked keeps the name they were marked with, over a new
    /// local nickname too, until unmarked, and only while Mark User is on.
    #[test]
    fn a_marked_name_is_held() {
        super::set("78", "Before");
        super::mark("78", Some("Before"));
        assert!(super::marked("78"));
        super::set("78", "After");
        assert_eq!(super::of("78"), Some("Before"));
        assert_eq!(super::held("78"), Some("Before"));
        assert_eq!(super::given("78"), Some("After"));
        super::set_marks_on(false);
        assert_eq!(super::held("78"), None);
        assert!(!super::marked("78"));
        assert_eq!(super::of("78"), Some("After"));
        super::set_marks_on(true);
        super::mark("78", None);
        assert!(!super::marked("78"));
        assert_eq!(super::of("78"), Some("After"));
        super::set("78", "");
    }
}
