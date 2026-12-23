//! The usernames of the people seen in voice, by user id: Voice Narrator
//! reads them instead of names that may be made of symbols.

use std::{
    collections::{HashMap, HashSet},
    sync::{Mutex, PoisonError},
};

/// The most kept: past it, only those in voice now stay. Someone in many
/// large servers sees thousands come and go in a day.
const MOST: usize = 4000;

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
    keep(known.get_or_insert_with(HashMap::new), seen, MOST);
}

/// Puts those `seen` in `known`, which past `most` lets go of the others.
fn keep<'a>(
    known: &mut HashMap<String, String>,
    seen: impl IntoIterator<Item = (&'a str, &'a str)>,
    most: usize,
) {
    let seen: Vec<_> = seen.into_iter().collect();
    for &(id, username) in &seen {
        if known.get(id).map(String::as_str) != Some(username) {
            known.insert(id.to_owned(), username.to_owned());
        }
    }
    if known.len() > most && known.len() > seen.len() {
        let here: HashSet<&str> = seen.iter().map(|(id, _)| *id).collect();
        known.retain(|id, _| here.contains(id.as_str()));
        known.shrink_to_fit();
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
    /// Those who left voice are forgotten once there are too many, never
    /// those still there.
    #[test]
    fn past_the_most_only_those_in_voice_stay() {
        let mut known = std::collections::HashMap::new();
        super::keep(&mut known, [("1", "ada"), ("2", "bob")], 2);
        assert_eq!(known.len(), 2);
        super::keep(&mut known, [("2", "bob"), ("3", "cleo")], 2);
        assert_eq!(known.len(), 2);
        assert!(known.contains_key("2") && known.contains_key("3"));
        super::keep(&mut known, [("4", "d"), ("5", "e"), ("6", "f")], 2);
        assert_eq!(known.len(), 3, "everyone in voice, however many");
    }

    #[test]
    fn remembers_usernames() {
        super::remember("42", "ada");
        assert_eq!(super::username("42").as_deref(), Some("ada"));
        assert_eq!(super::username("43"), None);
    }
}
