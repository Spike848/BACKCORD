//! Whose turn it is to write one of an account's logs, and what an account
//! left behind of it, still to write. BACKCORD leaves an account on the
//! window's thread, which waits for no disk: what isn't written yet goes
//! here, with the login whose files it's for, and whoever writes or reads
//! that log next, BACKCORD's end included, writes it first. One the disk
//! didn't take is tried again a few times, then let go of with a line in the
//! log.

use std::{
    collections::VecDeque,
    sync::{Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use backcord_discord::{cache::FilesOf, threads::on_its_own};

/// How long is waited before each new try of one that wasn't written.
const PAUSES: [Duration; 3] = [
    Duration::from_secs(2),
    Duration::from_secs(10),
    Duration::from_secs(60),
];

/// The turns to write one log.
pub(crate) struct Turns<P> {
    /// Held by the one writing, so an older one never lands last.
    writing: Mutex<()>,
    /// What the accounts left had still to write.
    left: Mutex<Left<P>>,
    /// Writes one of those; whether there's no more to do.
    keep: fn(&P) -> bool,
    /// Whether the second mustn't be written before the first, both the same
    /// login's.
    after: fn(&P, &P) -> bool,
    pauses: &'static [Duration],
}

struct Left<P> {
    /// The oldest first, each with its number.
    parts: VecDeque<(u64, P)>,
    /// The number given last.
    last: u64,
}

impl<P: Send + 'static> Turns<P> {
    pub const fn new(keep: fn(&P) -> bool, after: fn(&P, &P) -> bool) -> Self {
        Self::trying(keep, after, &PAUSES)
    }

    const fn trying(
        keep: fn(&P) -> bool,
        after: fn(&P, &P) -> bool,
        pauses: &'static [Duration],
    ) -> Self {
        Self {
            writing: Mutex::new(()),
            left: Mutex::new(Left {
                parts: VecDeque::new(),
                last: 0,
            }),
            keep,
            after,
            pauses,
        }
    }

    fn left(&self) -> MutexGuard<'_, Left<P>> {
        self.left.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits for the turn to write, once what the accounts left had to is
    /// written, or was tried once more. It writes to disk: never on the
    /// window's thread, but as BACKCORD closes.
    pub fn turn(&self) -> MutexGuard<'_, ()> {
        let writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let mut failed: Vec<(u64, P)> = Vec::new();
        loop {
            // Let go of before it's written: the window's thread adds to it.
            let next = self.left().parts.pop_front();
            let Some((number, part)) = next else {
                break;
            };
            let waits = failed.iter().any(|(_, first)| (self.after)(first, &part));
            if waits || !(self.keep)(&part) {
                failed.push((number, part));
            }
        }
        let mut left = self.left();
        for part in failed.into_iter().rev() {
            left.parts.push_front(part);
        }
        drop(left);
        writing
    }

    /// Has `part` written on a thread of its own, called `thread`.
    pub fn leave(&'static self, part: P, thread: &'static str) {
        let number = {
            let mut left = self.left();
            left.last += 1;
            let number = left.last;
            left.parts.push_back((number, part));
            number
        };
        // Without one, it's written as the next turn comes.
        on_its_own(thread, move || self.keep_trying(number, thread, false));
    }

    /// Has `part`, not written as its account was left meanwhile, tried again
    /// on a thread called `thread`. With the turn held: what its account had to
    /// write since is newer, and goes after it.
    pub fn put_back(&'static self, part: P, thread: &'static str) {
        let number = {
            let mut left = self.left();
            left.last += 1;
            let number = left.last;
            left.parts.push_front((number, part));
            number
        };
        on_its_own(thread, move || self.keep_trying(number, thread, true));
    }

    /// Writes the part `number`, after a pause if it was `just_tried`, until
    /// it's written or its tries are over.
    fn keep_trying(&self, number: u64, thread: &str, just_tried: bool) {
        let mut pauses = self.pauses.iter();
        if just_tried && let Some(pause) = pauses.next() {
            std::thread::sleep(*pause);
        }
        loop {
            // Looked at with the turn held: nobody else has it in hand.
            let writing = self.turn();
            if !self.left().parts.iter().any(|(known, _)| *known == number) {
                return;
            }
            let Some(pause) = pauses.next() else {
                self.left().parts.retain(|(known, _)| *known != number);
                tracing::warn!("{thread}: what an account left had to write is lost");
                return;
            };
            drop(writing);
            std::thread::sleep(*pause);
        }
    }

    /// Lets go of the parts still to write that are `gone`: emptied by the
    /// person, or older than what was just written. With the turn held.
    pub fn let_go(&self, gone: impl Fn(&P) -> bool) {
        self.left().parts.retain(|(_, part)| !gone(part));
    }
}

impl<P: Send + 'static> Turns<(P, FilesOf)> {
    /// Lets go of what the login `of` still had to write, as its files were
    /// just written or emptied: written later, the older would take their
    /// place.
    pub fn let_go_of(&self, of: &FilesOf) {
        self.let_go(|(_, left)| left.same_login(of));
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{
            atomic::{AtomicU32, Ordering},
            mpsc,
        },
        time::Instant,
    };

    use super::*;

    const SOON: [Duration; 3] = [Duration::from_millis(5); 3];

    /// Whether `turns` have nothing left to write within a while.
    fn emptied<P: Send + 'static>(turns: &Turns<P>) -> bool {
        let since = Instant::now();
        while since.elapsed() < Duration::from_secs(10) {
            {
                let _writing = turns.writing.lock().unwrap();
                if turns.left().parts.is_empty() {
                    return true;
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }

    /// The window waited for a write going on, and wrote on its own thread.
    #[test]
    fn leaving_an_account_waits_for_no_write_and_loses_nothing() {
        static WRITTEN: Mutex<Vec<u32>> = Mutex::new(Vec::new());
        static TURNS: Turns<u32> = Turns::new(
            |part| {
                WRITTEN.lock().unwrap().push(*part);
                true
            },
            |_, _| true,
        );
        let busy = TURNS.turn();
        let (left, done) = mpsc::channel();
        std::thread::spawn(move || {
            TURNS.leave(1, "backcord-test");
            TURNS.leave(2, "backcord-test");
            left.send(()).unwrap();
        });
        done.recv_timeout(Duration::from_secs(10))
            .expect("the window doesn't wait");
        assert!(WRITTEN.lock().unwrap().is_empty(), "another is writing");
        drop(busy);
        // The next account's log is read, or BACKCORD closes: whatever the
        // threads did by now, all of it is written first, in order.
        drop(TURNS.turn());
        assert_eq!(*WRITTEN.lock().unwrap(), [1, 2]);
    }

    /// One failed write lost what the account left had.
    #[test]
    fn a_failed_write_is_tried_again_in_order_and_once_kept_no_more() {
        static FAILS: AtomicU32 = AtomicU32::new(2);
        static WRITTEN: Mutex<Vec<u32>> = Mutex::new(Vec::new());
        static TURNS: Turns<u32> = Turns::trying(
            |part| {
                let fails = FAILS.load(Ordering::Relaxed);
                if fails > 0 {
                    FAILS.store(fails - 1, Ordering::Relaxed);
                    return false;
                }
                WRITTEN.lock().unwrap().push(*part);
                true
            },
            |_, _| true,
            &SOON,
        );
        let busy = TURNS.turn();
        TURNS.leave(2, "backcord-test");
        TURNS.leave(3, "backcord-test");
        // Failed with the turn held, as its account was left.
        TURNS.put_back(1, "backcord-test");
        drop(busy);
        assert!(emptied(&TURNS));
        drop(TURNS.turn());
        assert_eq!(*WRITTEN.lock().unwrap(), [1, 2, 3]);
    }

    #[test]
    fn one_the_disk_never_takes_is_let_go_of_and_holds_no_other_login_back() {
        static WRITTEN: Mutex<Vec<(u8, u8)>> = Mutex::new(Vec::new());
        // A login and its part: the first login's are never taken.
        static TURNS: Turns<(u8, u8)> = Turns::trying(
            |part| {
                if part.0 == 1 {
                    return false;
                }
                WRITTEN.lock().unwrap().push(*part);
                true
            },
            |first, then| first.0 == then.0,
            &SOON,
        );
        let busy = TURNS.turn();
        TURNS.leave((1, 1), "backcord-test");
        TURNS.leave((1, 2), "backcord-test");
        TURNS.leave((2, 1), "backcord-test");
        drop(busy);
        // It ends though one is never written.
        drop(TURNS.turn());
        assert_eq!(*WRITTEN.lock().unwrap(), [(2, 1)]);
        assert!(emptied(&TURNS));
        assert_eq!(*WRITTEN.lock().unwrap(), [(2, 1)]);
    }

    #[test]
    fn what_newer_files_replace_is_not_written_after_them() {
        static WRITTEN: Mutex<Vec<(u8, u8)>> = Mutex::new(Vec::new());
        static TURNS: Turns<(u8, u8)> = Turns::new(
            |part| {
                WRITTEN.lock().unwrap().push(*part);
                true
            },
            |first, then| first.0 == then.0,
        );
        let busy = TURNS.turn();
        TURNS.leave((1, 1), "backcord-test");
        TURNS.leave((2, 1), "backcord-test");
        TURNS.let_go(|part| part.0 == 1);
        drop(busy);
        drop(TURNS.turn());
        assert_eq!(*WRITTEN.lock().unwrap(), [(2, 1)]);
    }
}
