//! What two plug-ins in Plugins follow as the window is used, kept only in
//! memory: Message Fetch Timer's time each channel's messages took to come
//! when it was opened, and Recent DM Switcher's conversations, the most
//! recently opened first.

use std::{
    collections::{HashMap, VecDeque},
    sync::Mutex,
};

/// The conversations remembered.
const RECENT: usize = 50;

static FETCHED: Mutex<Option<HashMap<String, Fetch>>> = Mutex::new(None);
static RECENT_ROOMS: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());

/// How long a channel's messages took to come, in milliseconds: those
/// kept on disk, and Discord's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Fetch {
    pub first: u64,
    pub discord: Option<u64>,
}

/// The `came`th timeline for `room` came `ms` after it was asked for.
pub fn fetched(room: &str, ms: u64, came: u8) {
    let mut kept = FETCHED.lock().unwrap_or_else(|p| p.into_inner());
    let kept = kept.get_or_insert_with(HashMap::new);
    if came <= 1 {
        kept.insert(
            room.to_owned(),
            Fetch {
                first: ms,
                discord: None,
            },
        );
    } else if let Some(fetch) = kept.get_mut(room) {
        fetch.discord = Some(ms);
    }
}

/// How long `room`'s messages took to come when it was last opened.
pub fn fetch_time(room: &str) -> Option<Fetch> {
    FETCHED
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .as_ref()?
        .get(room)
        .copied()
}

/// `room` was opened.
pub fn visited(room: &str) {
    let mut recent = RECENT_ROOMS.lock().unwrap_or_else(|p| p.into_inner());
    recent.retain(|one| one != room);
    recent.push_front(room.to_owned());
    recent.truncate(RECENT);
}

/// The conversations opened, the most recent first.
pub fn recent() -> Vec<String> {
    RECENT_ROOMS
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .iter()
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_most_recent_comes_first_once() {
        visited("test:a");
        visited("test:b");
        visited("test:a");
        let recent: Vec<String> = recent()
            .into_iter()
            .filter(|room| room.starts_with("test:"))
            .collect();
        assert_eq!(recent, ["test:a", "test:b"]);
    }

    #[test]
    fn the_disks_time_then_discords() {
        fetched("test:room", 12, 1);
        fetched("test:room", 340, 2);
        assert_eq!(
            fetch_time("test:room"),
            Some(Fetch {
                first: 12,
                discord: Some(340)
            })
        );
    }
}
