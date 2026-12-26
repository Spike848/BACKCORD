//! Who wrote the message a conversation last notified of, by Discord
//! user id: Place Sounds plays a person's own sound for it. Kept apart
//! from the notification itself, which carries the author's name only.

use std::{
    collections::HashMap,
    sync::{Mutex, PoisonError},
};

/// The author of each conversation's last notification, by its id.
static AUTHORS: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

/// A message by `author` notifies in `room`.
pub fn note(room: &str, author: &str) {
    let mut authors = AUTHORS.lock().unwrap_or_else(PoisonError::into_inner);
    let authors = authors.get_or_insert_default();
    match authors.get_mut(room) {
        Some(known) if known == author => {}
        Some(known) => author.clone_into(known),
        None => {
            authors.insert(room.to_owned(), author.to_owned());
        }
    }
}

/// Who wrote what `room` last notified of.
pub fn author(room: &str) -> Option<String> {
    AUTHORS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()?
        .get(room)
        .cloned()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_conversations_last_author_is_kept() {
        assert_eq!(super::author("mq7-test-room"), None);
        super::note("mq7-test-room", "1");
        super::note("mq7-test-room", "2");
        assert_eq!(super::author("mq7-test-room").as_deref(), Some("2"));
    }
}
