//! Each Discord room's draft, kept on disk encrypted for the login
//! (`backcord_discord::cache::drafts`), so what was written and not sent
//! is there again after a restart, as Discord's client keeps it. What the
//! composer holds beside its text goes with it (`unfinished.rs`).

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError, Weak},
    time::Duration,
};

use tokio::sync::mpsc::UnboundedSender;

use super::unfinished;
use crate::chat::{Event, Unfinished};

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
        write(&pending, None, false);
    }
    unfinished::flush();
}

/// One write of the file at a time, so a later one never reads it before
/// an earlier one is done.
static WRITING: Mutex<()> = Mutex::new(());

/// The drafts changed since they were last written, by room; an empty one
/// was cleared.
#[derive(Default)]
pub(super) struct Drafts {
    pending: Arc<Pending>,
    /// The drafts on disk as this window last read or wrote them: another
    /// BACKCORD on the same login changed those that differ since.
    known: Arc<Pending>,
    /// When a key last changed one, so the write waits for typing to rest.
    typed: Arc<Mutex<Option<std::time::Instant>>>,
    /// The reply, the edit and the files beside each.
    beside: unfinished::Keeper,
}

/// What a write leaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Left {
    Nothing,
    /// Drafts typed meanwhile.
    Newer,
    /// Those it couldn't write, to be tried again.
    Unwritten,
}

/// Writes the `pending` drafts into the drafts file, one write at a time.
/// Only these change on disk, as another BACKCORD may have written others;
/// `known` then has them.
fn write(pending: &Pending, known: Option<&Pending>, last: bool) -> Left {
    use backcord_discord::cache;
    // As the account changes or BACKCORD ends, nobody waits for the answer.
    let ending = known.is_none();
    write_by(pending, known, last, |changed| {
        // Their key hasn't come: they wait for it.
        if cache::waits_for_key() && !(ending && cache::try_key()) {
            return false;
        }
        let written = cache::change_drafts(|kept| {
            for (room, body) in changed {
                if body.trim().is_empty() {
                    kept.remove(room);
                } else {
                    kept.insert(room.clone(), body.clone());
                }
            }
        });
        // Without files to keep them in, there's nothing to try again.
        written || !cache::keeps_files()
    })
}

/// [`write`], as `keep` keeps them, which says whether they need no other
/// try. They stay in `pending` until they're kept: a load meanwhile would
/// find a draft neither waiting nor written, closing wouldn't wait for the
/// write that has it, and a full disk would lose it. The `last` write leaves
/// none, kept or not: what comes after is another account's file.
fn write_by(
    pending: &Pending,
    known: Option<&Pending>,
    last: bool,
    keep: impl FnOnce(&HashMap<String, String>) -> bool,
) -> Left {
    let _writing = lock(&WRITING);
    let changed = lock(pending).clone();
    if changed.is_empty() {
        return Left::Nothing;
    }
    let written = keep(&changed);
    let left = {
        let mut pending = lock(pending);
        if last {
            pending.clear();
        } else if written {
            pending.retain(|room, body| changed.get(room) != Some(&*body));
        }
        match (pending.is_empty(), written) {
            (true, _) => Left::Nothing,
            (false, true) => Left::Newer,
            (false, false) => Left::Unwritten,
        }
    };
    if let Some(known) = known {
        let mut known = lock(known);
        for (room, body) in changed {
            // Not written, what's on disk is no news of another window's.
            if written && !body.trim().is_empty() {
                known.insert(room, body);
            } else {
                known.remove(&room);
            }
        }
    }
    left
}

/// Says `room`'s draft on disk, `body`, empty for none: as
/// [`Event::DraftElsewhere`] when another BACKCORD changed it since this
/// window knew it.
fn tell(
    known: &mut HashMap<String, String>,
    room: String,
    body: String,
    events: &UnboundedSender<Event>,
) {
    let was = if body.is_empty() {
        known.remove(&room)
    } else {
        known.insert(room.clone(), body.clone())
    };
    let event = match was {
        Some(was) if was != body => Event::DraftElsewhere { room, was, body },
        _ if body.is_empty() => return,
        _ => Event::Draft { room, body },
    };
    let _ = events.send(event);
}

/// What was typed in the last moment before BACKCORD closes, or the account
/// changes, is written then rather than lost.
impl Drop for Drafts {
    fn drop(&mut self) {
        write(&self.pending, None, true);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Drafts {
    /// Keeps what `room`'s composer holds beside its draft.
    pub(super) fn save_beside(&self, room: String, what: Unfinished) {
        self.beside.save(room, what);
    }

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
        let known = self.known.clone();
        tokio::spawn(async move {
            // Until none waits: `save` starts another only then. Dropped, as
            // the account changes, they leave none, which ends this.
            loop {
                let by = std::time::Instant::now() + SAVE_WITHIN;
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
                let (pending, known) = (pending.clone(), known.clone());
                let written =
                    tokio::task::spawn_blocking(move || write(&pending, Some(&known), false));
                match written.await {
                    Ok(Left::Newer) => {}
                    Ok(Left::Unwritten) | Err(_) => tokio::time::sleep(SAVE_WITHIN).await,
                    Ok(Left::Nothing) => return,
                }
            }
        });
    }

    /// Says every kept draft, each as [`Event::Draft`], for the quick
    /// switcher's Drafts; one changed since it was last written is the
    /// core's already.
    pub(super) fn load_all(&self, events: &UnboundedSender<Event>) {
        let (pending, events) = (self.pending.clone(), events.clone());
        let known = self.known.clone();
        tokio::task::spawn_blocking(move || {
            let _writing = lock(&WRITING);
            let Some(kept) = backcord_discord::cache::read_drafts() else {
                return;
            };
            let pending = lock(&pending);
            let mut known = lock(&known);
            for (room, body) in kept {
                if !pending.contains_key(&room) {
                    tell(&mut known, room, body, &events);
                }
            }
        });
    }

    /// Says `room`'s kept draft, if it has one, as [`Event::Draft`], or that
    /// another BACKCORD changed or sent it since; one changed here since it
    /// was last written is the core's already. The first time, what its
    /// composer held beside it follows: a reply there first would keep the
    /// draft out.
    pub(super) fn load(&self, room: &str, events: &UnboundedSender<Event>) {
        let beside = self.beside.first(room, events);
        if beside.is_none() && lock(&self.pending).contains_key(room) {
            return;
        }
        let (room, events) = (room.to_owned(), events.clone());
        let (pending, known) = (self.pending.clone(), self.known.clone());
        tokio::task::spawn_blocking(move || {
            {
                let _writing = lock(&WRITING);
                // Not one typed over since, while an earlier write went.
                if !lock(&pending).contains_key(&room)
                    && let Some(mut kept) = backcord_discord::cache::read_drafts()
                {
                    let body = kept.remove(&room).unwrap_or_default();
                    tell(&mut lock(&known), room.clone(), body, &events);
                }
            }
            if let Some(beside) = beside {
                beside.load(&room);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A full disk lost what was typed: it was taken out before the write,
    /// and never written again.
    #[test]
    fn a_draft_that_isnt_written_waits_for_the_next_try() {
        let draft = |room: &str, body: &str| (room.to_owned(), body.to_owned());
        let pending = Pending::default();
        lock(&pending).extend([draft("1", "hi"), draft("2", "there")]);
        // Typed over while the failed write goes: the newer stays.
        let left = write_by(&pending, None, false, |_| {
            lock(&pending).extend([draft("2", "there!")]);
            false
        });
        assert_eq!(left, Left::Unwritten);
        let both = HashMap::from([draft("1", "hi"), draft("2", "there!")]);
        assert_eq!(*lock(&pending), both);
        let left = write_by(&pending, None, false, |changed| {
            assert_eq!(*changed, both);
            lock(&pending).extend([draft("1", "hi again")]);
            true
        });
        assert_eq!(left, Left::Newer);
        assert_eq!(*lock(&pending), HashMap::from([draft("1", "hi again")]));
        // As the account changes, none stays to go in the next one's file.
        let left = write_by(&pending, None, true, |_| false);
        assert_eq!(left, Left::Nothing);
        assert!(lock(&pending).is_empty());
        write_by(&pending, None, false, |_| unreachable!("nothing waits"));
    }

    #[test]
    fn a_draft_changed_by_another_window_is_told_apart() {
        let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
        let mut known = HashMap::new();
        let mut on_disk = |body: &str| {
            tell(&mut known, "discord:10:11".into(), body.into(), &events);
            received.try_recv().ok()
        };
        assert!(on_disk("").is_none(), "none kept");
        assert!(matches!(on_disk("hi"), Some(Event::Draft { body, .. }) if body == "hi"));
        assert!(matches!(on_disk("hi"), Some(Event::Draft { .. })));
        assert!(matches!(
            on_disk("hi there"),
            Some(Event::DraftElsewhere { was, body, .. }) if was == "hi" && body == "hi there"
        ));
        assert!(matches!(
            on_disk(""),
            Some(Event::DraftElsewhere { was, body, .. }) if was == "hi there" && body.is_empty()
        ));
        assert!(on_disk("").is_none());
    }
}
