//! Each Discord room's draft, kept on disk encrypted for the login
//! (`backcord_discord::cache::drafts`), so what was written and not sent
//! is there again after a restart, as Discord's client keeps it.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError, Weak},
    time::Duration,
};

use tokio::sync::mpsc::UnboundedSender;

use crate::chat::Event;

/// How long typing rests before the drafts are written: one write for a
/// burst of keys.
const SAVE_AFTER: Duration = Duration::from_secs(1);

/// The longest they wait for it, however long somebody goes on typing.
const SAVE_WITHIN: Duration = Duration::from_secs(5);

type Pending = Mutex<HashMap<String, String>>;

/// The drafts waiting to be written, for [`flush`].
static OPEN: Mutex<Vec<Weak<Pending>>> = Mutex::new(Vec::new());

/// Writes the drafts still waiting to be, as BACKCORD ends without closing:
/// Windows signs out or shuts down.
pub fn flush() {
    let open: Vec<_> = lock(&OPEN).iter().filter_map(Weak::upgrade).collect();
    for pending in open {
        write(&pending);
    }
}

/// One write of the file at a time, so a later one never reads it before
/// an earlier one is done.
static WRITING: Mutex<()> = Mutex::new(());

/// The drafts changed since they were last written, by room; an empty one
/// was cleared.
#[derive(Default)]
pub(super) struct Drafts {
    pending: Arc<Pending>,
    /// When a key last changed one, so the write waits for typing to rest.
    typed: Arc<Mutex<Option<std::time::Instant>>>,
}

/// Writes the `pending` drafts into the drafts file, one write at a time.
/// They're taken in this write's turn, not before it: a load before that
/// would find a draft neither waiting nor written yet, and closing wouldn't
/// wait for the write that has it.
fn write(pending: &Pending) {
    let _writing = lock(&WRITING);
    let changed = std::mem::take(&mut *lock(pending));
    if changed.is_empty() {
        return;
    }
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
        write(&self.pending);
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
        {
            let mut open = lock(&OPEN);
            open.retain(|other| other.strong_count() > 0);
            let ours = Arc::downgrade(&self.pending);
            if !open.iter().any(|other| other.ptr_eq(&ours)) {
                open.push(ours);
            }
        }
        let (pending, typed) = (self.pending.clone(), self.typed.clone());
        let by = std::time::Instant::now() + SAVE_WITHIN;
        tokio::spawn(async move {
            // Each key waits the rest anew: one write once typing rests, or
            // a few seconds in, so a crash takes no more than those.
            loop {
                let since = lock(&typed).map_or(SAVE_AFTER, |at| at.elapsed());
                let left = by.saturating_duration_since(std::time::Instant::now());
                let wait = SAVE_AFTER.saturating_sub(since).min(left);
                if wait.is_zero() {
                    break;
                }
                tokio::time::sleep(wait).await;
            }
            let _ = tokio::task::spawn_blocking(move || write(&pending)).await;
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
        let pending = self.pending.clone();
        tokio::task::spawn_blocking(move || {
            let _writing = lock(&WRITING);
            // Typed over since, while an earlier write went.
            if lock(&pending).contains_key(&room) {
                return;
            }
            if let Some(body) = backcord_discord::cache::drafts().remove(&room) {
                let _ = events.send(Event::Draft { room, body });
            }
        });
    }
}
