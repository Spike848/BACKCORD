//! The usernames of the people seen in voice, by user id: Voice Narrator
//! reads them instead of names that may be made of symbols.

use std::{
    collections::HashMap,
    sync::{Mutex, PoisonError},
};

static USERNAMES: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

/// Remembers `username` as the username of the user `id`.
pub fn remember(id: &str, username: &str) {
    let mut known = USERNAMES.lock().unwrap_or_else(PoisonError::into_inner);
    let known = known.get_or_insert_with(HashMap::new);
    if known.get(id).map(String::as_str) != Some(username) {
        known.insert(id.to_owned(), username.to_owned());
    }
}

/// [`remember`] for many at once, under one lock: a snapshot's everyone
/// in voice.
pub fn remember_all<'a>(seen: impl IntoIterator<Item = (&'a str, &'a str)>) {
    let mut known = USERNAMES.lock().unwrap_or_else(PoisonError::into_inner);
    let known = known.get_or_insert_with(HashMap::new);
    for (id, username) in seen {
        if known.get(id).map(String::as_str) != Some(username) {
            known.insert(id.to_owned(), username.to_owned());
        }
    }
}

/// The username of the user `id`, once seen in voice.
pub fn username(id: &str) -> Option<String> {
    USERNAMES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .and_then(|known| known.get(id).cloned())
}

#[cfg(test)]
mod tests {
    #[test]
    fn remembers_usernames() {
        super::remember("42", "ada");
        assert_eq!(super::username("42").as_deref(), Some("ada"));
        assert_eq!(super::username("43"), None);
    }
}
