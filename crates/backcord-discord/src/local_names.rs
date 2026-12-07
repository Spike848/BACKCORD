//! Local Nicknames: names this account gives anyone, shown only in
//! BACKCORD's window in place of their own and their server nicknames;
//! Discord isn't told. They're kept beside the cache, in
//! `local-nicknames.json`, as an object of user ids to names.

use std::{
    collections::HashMap,
    sync::{PoisonError, RwLock},
};

/// The names, by user id. Each is leaked once set, so lookups can lend it
/// for as long as the names they stand in for; a person renames rarely.
static NAMES: RwLock<Option<HashMap<u64, &'static str>>> = RwLock::new(None);

fn file() -> Option<std::path::PathBuf> {
    Some(crate::cache::file()?.with_file_name("local-nicknames.json"))
}

/// Reads the kept names, once, as a session starts.
pub fn load() {
    let read: HashMap<String, String> = file()
        .and_then(|file| std::fs::read(file).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let names = read
        .into_iter()
        .filter_map(|(user, name)| Some((user.parse().ok()?, &*Box::leak(name.into_boxed_str()))))
        .collect();
    *NAMES.write().unwrap_or_else(PoisonError::into_inner) = Some(names);
}

/// The local nickname of `user`, if one was given.
pub fn get(user: u64) -> Option<&'static str> {
    NAMES
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()?
        .get(&user)
        .copied()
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
    let name = name.trim();
    let kept: HashMap<String, String> = {
        let mut names = NAMES.write().unwrap_or_else(PoisonError::into_inner);
        let names = names.get_or_insert_with(HashMap::new);
        if name.is_empty() {
            names.remove(&id);
        } else {
            names.insert(id, Box::leak(name.to_owned().into_boxed_str()));
        }
        names
            .iter()
            .map(|(user, name)| (user.to_string(), (*name).to_owned()))
            .collect()
    };
    if let Some(file) = file()
        && let Ok(json) = serde_json::to_vec_pretty(&kept)
        && let Err(error) = crate::cache::write_bytes(&file, &json)
    {
        tracing::warn!(%error, "could not keep the local nicknames");
    }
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
}
