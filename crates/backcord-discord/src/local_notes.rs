//! User Notes and User Flags: a note and a short label this account keeps
//! on anyone, shown only in BACKCORD's window; Discord isn't told and the
//! note has no length limit. They're kept beside the cache, in
//! `local-notes.json` and `local-flags.json`, as objects of user ids to
//! text, read the first time one is asked for.

use std::{
    collections::HashMap,
    sync::{PoisonError, RwLock},
};

/// One kept list of texts by user id.
pub struct Store {
    /// Its file's name beside the cache.
    name: &'static str,
    texts: RwLock<Option<HashMap<u64, String>>>,
}

/// User Notes' notes.
pub static NOTES: Store = Store::new("local-notes.json");
/// User Flags' labels.
pub static FLAGS: Store = Store::new("local-flags.json");

impl Store {
    const fn new(name: &'static str) -> Self {
        Self {
            name,
            texts: RwLock::new(None),
        }
    }

    fn file(&self) -> Option<std::path::PathBuf> {
        Some(crate::cache::file()?.with_file_name(self.name))
    }

    /// Reads the file the first time, once the cache has a place.
    fn loaded(&self) {
        if self
            .texts
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
        {
            return;
        }
        let Some(file) = self.file() else {
            return;
        };
        let read: HashMap<String, String> = std::fs::read(file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let mut texts = self.texts.write().unwrap_or_else(PoisonError::into_inner);
        if texts.is_none() {
            *texts = Some(
                read.into_iter()
                    .filter_map(|(user, text)| Some((user.parse().ok()?, text)))
                    .collect(),
            );
        }
    }

    /// The text kept on the user with this id, if any.
    pub fn of(&self, user: &str) -> Option<String> {
        let id: u64 = user.parse().ok()?;
        self.loaded();
        self.texts
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()?
            .get(&id)
            .cloned()
    }

    /// Keeps `text` on `user`, or forgets theirs with an empty one, and
    /// writes the file.
    pub fn set(&self, user: &str, text: &str) {
        let Ok(id) = user.parse::<u64>() else {
            return;
        };
        self.loaded();
        let text = text.trim();
        let kept: HashMap<String, String> = {
            let mut texts = self.texts.write().unwrap_or_else(PoisonError::into_inner);
            let texts = texts.get_or_insert_with(HashMap::new);
            if text.is_empty() {
                texts.remove(&id);
            } else {
                texts.insert(id, text.to_owned());
            }
            texts
                .iter()
                .map(|(user, text)| (user.to_string(), text.clone()))
                .collect()
        };
        if let Some(file) = self.file()
            && let Ok(json) = serde_json::to_vec_pretty(&kept)
            && let Err(error) = crate::cache::write_bytes(&file, &json)
        {
            tracing::warn!(%error, file = self.name, "could not keep the local notes");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_and_a_flag_are_kept_apart_and_taken_away() {
        NOTES.set("4242", "  met at the LAN party, likes trains ");
        FLAGS.set("4242", "Trusted");
        assert_eq!(
            NOTES.of("4242").as_deref(),
            Some("met at the LAN party, likes trains")
        );
        assert_eq!(FLAGS.of("4242").as_deref(), Some("Trusted"));
        let long = "x".repeat(5000);
        NOTES.set("4242", &long);
        assert_eq!(
            NOTES.of("4242").map(|note| note.len()),
            Some(5000),
            "no limit"
        );
        NOTES.set("4242", "");
        assert_eq!(NOTES.of("4242"), None);
        assert_eq!(FLAGS.of("4242").as_deref(), Some("Trusted"));
        FLAGS.set("4242", "");
        assert_eq!(FLAGS.of("not a number"), None);
    }
}
