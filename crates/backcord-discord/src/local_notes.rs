//! User Notes and User Flags: a note and a short label this account keeps
//! on anyone, shown only in BACKCORD's window; Discord isn't told and the
//! note has no length limit. They're kept beside the cache, in
//! `local-notes.json` and `local-flags.json`, as objects of user ids to
//! text, read the first time one is asked for.

use std::{
    collections::HashMap,
    path::Path,
    sync::{PoisonError, RwLock},
};

/// One kept list of texts by user id.
pub struct Store {
    /// Its file's name beside the cache.
    name: &'static str,
    texts: RwLock<Option<HashMap<u64, String>>>,
    /// The file as another BACKCORD's changes were last taken in.
    seen: crate::cache::OwnSeen,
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
            seen: crate::cache::OwnSeen::new(),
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
        let read: HashMap<String, String> = crate::cache::read_own(&file)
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
    /// writes it to the file.
    pub fn set(&self, user: &str, text: &str) {
        let Ok(id) = user.parse::<u64>() else {
            return;
        };
        self.loaded();
        self.put(self.file().as_deref(), id, text.trim());
    }

    /// [`Self::set`], in `file`: this one alone, as another window on the
    /// folder may have written others.
    fn put(&self, file: Option<&Path>, id: u64, text: &str) {
        let mut texts = self.texts.write().unwrap_or_else(PoisonError::into_inner);
        let texts = texts.get_or_insert_with(HashMap::new);
        if text.is_empty() {
            texts.remove(&id);
        } else {
            texts.insert(id, text.to_owned());
        }
        // With the texts held, so reading them again doesn't miss it.
        if let Some(file) = file {
            let text = (!text.is_empty()).then(|| text.into());
            crate::cache::change_own(file, None, &id.to_string(), text);
        }
    }

    /// Takes in what another window wrote in `file`.
    fn follow(&self, file: &Path) -> bool {
        self.seen.follow(file, &self.texts, |data, _| {
            let read: HashMap<String, String> = serde_json::from_slice(data).ok()?;
            Some(
                read.into_iter()
                    .filter_map(|(user, text)| Some((user.parse().ok()?, text)))
                    .collect(),
            )
        })
    }
}

/// Takes in the notes and flags another window on this folder wrote; it
/// reads the disk.
pub(crate) fn follow() {
    for store in [&NOTES, &FLAGS] {
        if let Some(file) = store.file() {
            store.follow(&file);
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

    /// A chat window's note was erased by the main window's next one, which
    /// wrote only what it had read as it started.
    #[test]
    fn another_windows_note_stays_and_shows_here() {
        static MAIN: Store = Store::new("notes-of-two-windows.json");
        static CHAT: Store = Store::new("notes-of-two-windows.json");
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("notes-of-two-windows.json");
        let kept = || -> HashMap<String, String> {
            crate::cache::write_changes(false);
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap()
        };
        MAIN.put(Some(&file), 1, "before");
        assert_eq!(kept().len(), 1);
        CHAT.put(None, 1, "before");
        CHAT.put(Some(&file), 2, "from the chat window");
        assert_eq!(kept().len(), 2);
        MAIN.put(Some(&file), 3, "from the main one");
        assert_eq!(kept().len(), 3);
        assert_eq!(kept()["2"], "from the chat window");
        assert!(CHAT.follow(&file) && MAIN.follow(&file));
        for store in [&MAIN, &CHAT] {
            assert_eq!(store.texts.read().unwrap().as_ref().unwrap().len(), 3);
        }
        // Taken away in one, it doesn't come back from the other.
        CHAT.put(Some(&file), 1, "");
        MAIN.put(Some(&file), 3, "again");
        assert_eq!(kept().len(), 2);
        assert!(MAIN.follow(&file));
        assert!(!MAIN.follow(&file), "nothing new");
        assert_eq!(kept()["3"], "again");
    }
}
