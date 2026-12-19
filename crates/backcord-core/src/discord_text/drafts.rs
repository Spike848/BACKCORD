//! Each Discord room's draft, kept on disk encrypted for the login
//! (`backcord_discord::cache::drafts`), so what was written and not sent
//! is there again after a restart, as Discord's client keeps it.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use tokio::sync::mpsc::UnboundedSender;

use crate::chat::Event;

/// How long typing rests before the drafts are written: one write for a
/// burst of keys.
const SAVE_AFTER: Duration = Duration::from_secs(1);

/// One write of the file at a time, so a later one never reads it before
/// an earlier one is done.
static WRITING: Mutex<()> = Mutex::new(());

/// The drafts changed since they were last written, by room; an empty one
/// was cleared.
#[derive(Default)]
pub(super) struct Drafts {
    pending: Arc<Mutex<HashMap<String, String>>>,
    /// When a key last changed one, so the write waits for typing to rest.
    typed: Arc<Mutex<Option<std::time::Instant>>>,
}

/// Writes `changed` into the drafts file, one write at a time.
fn write(changed: HashMap<String, String>) {
    if changed.is_empty() {
        return;
    }
    let _writing = lock(&WRITING);
    let mut kept = backcord_discord::cache::drafts();
    for (room, body) in changed {
        if body.trim().is_empty() {
            kept.remove(&room);
        } else {
            kept.insert(room, body);
        }
    }
    backcord_discord::cache::keep_drafts(&kept);
}

/// What was typed in the last moment before BACKCORD closes, or the account
/// changes, is written then rather than lost.
impl Drop for Drafts {
    fn drop(&mut self) {
        write(std::mem::take(&mut *lock(&self.pending)));
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Drafts {
    /// Keeps `room`'s draft, written a moment after typing rests; empty
    /// text forgets it.
    pub(super) fn save(&self, room: String, body: String) {
        let mut pending = lock(&self.pending);
        let first = pending.is_empty();
        pending.insert(room, body);
        *lock(&self.typed) = Some(std::time::Instant::now());
        if !first {
            return;
        }
        let (pending, typed) = (self.pending.clone(), self.typed.clone());
        tokio::spawn(async move {
            // Each key waits the rest anew: one write once typing rests.
            loop {
                let since = lock(&typed).map_or(SAVE_AFTER, |at| at.elapsed());
                if since >= SAVE_AFTER {
                    break;
                }
                tokio::time::sleep(SAVE_AFTER - since).await;
            }
            let _ = tokio::task::spawn_blocking(move || {
                write(std::mem::take(&mut *lock(&pending)));
            })
            .await;
        });
    }

    /// Says every kept draft, each as [`Event::Draft`], for the quick
    /// switcher's Drafts; one changed since it was last written is the
    /// core's already.
    pub(super) fn load_all(&self, events: &UnboundedSender<Event>) {
        let (pending, events) = (self.pending.clone(), events.clone());
        tokio::task::spawn_blocking(move || {
            let _writing = lock(&WRITING);
            let kept = backcord_discord::cache::drafts();
            let pending = lock(&pending);
            for (room, body) in kept {
                if !pending.contains_key(&room) {
                    let _ = events.send(Event::Draft { room, body });
                }
            }
        });
    }

    /// Says `room`'s kept draft, if it has one, as [`Event::Draft`]; one
    /// changed since it was last written is the core's already.
    pub(super) fn load(&self, room: &str, events: &UnboundedSender<Event>) {
        if lock(&self.pending).contains_key(room) {
            return;
        }
        let (room, events) = (room.to_owned(), events.clone());
        tokio::task::spawn_blocking(move || {
            let _writing = lock(&WRITING);
            if let Some(body) = backcord_discord::cache::drafts().remove(&room) {
                let _ = events.send(Event::Draft { room, body });
            }
        });
    }
}
