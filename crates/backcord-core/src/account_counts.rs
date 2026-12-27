//! What Voice Stats and Message Statistics count, each account's apart:
//! shown and added to in memory, and written off the window's thread to a
//! file of the login's own ([`backcord_discord::cache::Counts`]).

use std::{
    sync::{
        Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use backcord_discord::{
    cache::{Counts, CountsOf, FilesOf, joined_counts},
    threads::on_its_own,
};
use serde::{Serialize, de::DeserializeOwned};

use crate::left_account::Turns;

/// While they show, they're read again this often: another window on this
/// folder may be the one counting.
const AGAIN: Duration = Duration::from_secs(10);

struct State<T> {
    /// Whose they are, once the account is known.
    whose: Option<CountsOf>,
    /// All that's known: what's on disk, once read, and what isn't yet.
    all: T,
    /// Counted and not on disk yet.
    waiting: Option<T>,
    /// When they were last asked to be read.
    asked: Option<Instant>,
}

/// What an account left had counted and not written yet.
type Left<T> = (Counts, FilesOf, T);

/// One plug-in's counts, for the account signed in.
pub(crate) struct AccountCounts<T> {
    which: Counts,
    state: Mutex<State<T>>,
    /// Whose turn it is to write, and what the accounts left had to.
    writing: Turns<Left<T>>,
    /// A write is about to begin.
    saving: AtomicBool,
}

impl<T: Clone + Default + Serialize + DeserializeOwned + Send + 'static> AccountCounts<T> {
    pub fn new(which: Counts) -> Self {
        Self {
            which,
            state: Mutex::new(State {
                whose: None,
                all: T::default(),
                waiting: None,
                asked: None,
            }),
            // Added to what's there: in any order.
            writing: Turns::new(
                |(which, of, counted)| which.add_left(of, counted),
                |_, _| false,
            ),
            saving: AtomicBool::new(false),
        }
    }

    fn state(&self) -> MutexGuard<'_, State<T>> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The account `me` is signed in: what it counted is read, once for each
    /// time it signs in, and what's counted from now on is its own.
    pub fn signed_in(&'static self, me: &str) {
        {
            let mut state = self.state();
            let same = state
                .whose
                .as_ref()
                .is_some_and(|whose| whose.account() == me);
            if same && state.whose.as_ref().is_some_and(CountsOf::here) {
                return;
            }
            let Some(whose) = CountsOf::now(me) else {
                return;
            };
            if !same && state.whose.is_some() {
                state.all = T::default();
                state.waiting = None;
            }
            state.whose = Some(whose);
        }
        self.save_soon();
    }

    /// Counts something: `change` adds it.
    pub fn count(&'static self, change: impl Fn(&mut T)) {
        {
            let mut state = self.state();
            change(&mut state.all);
            change(state.waiting.get_or_insert_with(T::default));
        }
        self.save_soon();
    }

    /// What's counted, as `show` takes it.
    pub fn shown<R>(&'static self, show: impl FnOnce(&T) -> R) -> R {
        let (shown, old) = {
            let state = self.state();
            let old = state.asked.is_none_or(|asked| asked.elapsed() > AGAIN);
            (show(&state.all), old)
        };
        if old {
            self.save_soon();
        }
        shown
    }

    /// Forgets the account's counts, on disk too.
    pub fn clear(&self) {
        let _writing = self.writing.turn();
        let mut state = self.state();
        if let Some(whose) = &state.whose {
            if let Some(of) = whose.files() {
                self.writing.let_go(|(_, left, _)| left.same_login(&of));
            }
            self.which.forget(whose);
        }
        state.all = T::default();
        state.waiting = None;
    }

    /// Reads and writes them on a thread of its own.
    fn save_soon(&'static self) {
        {
            let mut state = self.state();
            if state.whose.is_none() {
                return;
            }
            state.asked = Some(Instant::now());
        }
        if !self.saving.swap(true, Ordering::AcqRel) {
            let started = on_its_own("backcord-counts-save", move || {
                let _writing = self.writing.turn();
                self.saving.store(false, Ordering::Release);
                self.save(false);
            });
            if !started {
                self.saving.store(false, Ordering::Release);
            }
        }
    }

    /// Writes at once what isn't on disk yet, as BACKCORD closes.
    pub fn flush(&'static self) {
        let _writing = self.writing.turn();
        if self.state().waiting.is_some() {
            self.save(true);
        }
    }

    /// Lets go of them, as BACKCORD leaves its account: the next one neither
    /// sees them nor adds to them. What isn't on disk yet is written on
    /// another thread, as that account's whoever is linked by then.
    pub fn leave_account(&'static self) {
        let left = std::mem::replace(
            &mut *self.state(),
            State {
                whose: None,
                all: T::default(),
                waiting: None,
                asked: None,
            },
        );
        if let Some(counted) = left.waiting
            && let Some(of) = left.whose.as_ref().and_then(CountsOf::files)
        {
            self.writing
                .leave((self.which, of, counted), "backcord-counts-left");
        }
    }

    /// Adds what waits to what's on disk, and takes in all of it, with
    /// `writing` held.
    fn save(&'static self, last: bool) {
        let (whose, taken) = {
            let mut state = self.state();
            let Some(whose) = state.whose.clone() else {
                return;
            };
            (whose, state.waiting.take())
        };
        let of = whose.files();
        let added = self.which.add(&whose, taken.as_ref(), last);
        let written = added.as_ref().is_some_and(|added| added.kept);
        let mut state = self.state();
        if state.whose.as_ref().map(CountsOf::account) != Some(whose.account()) {
            drop(state);
            // Its account was left as they were being written: nobody has
            // them any more to try again.
            if !written
                && let (Some(taken), Some(of)) = (taken, of)
                && !self.which.add_left(&of, &taken)
            {
                self.writing
                    .put_back((self.which, of, taken), "backcord-counts-left");
            }
            return;
        }
        if let Some(added) = added {
            state.all = match state.waiting.clone() {
                Some(since) => joined_counts(added.all, since),
                None => added.all,
            };
        }
        if !written && let Some(taken) = taken {
            state.waiting = Some(match state.waiting.take() {
                Some(since) => joined_counts(taken, since),
                None => taken,
            });
        }
    }
}

/// The account `me` is signed in, whose files are in place.
pub(crate) fn signed_in(me: &str) {
    crate::voice_stats::signed_in(me);
    crate::message_stats::signed_in(me);
}

/// Writes what was counted, as BACKCORD closes.
pub fn flush() {
    crate::voice_stats::finish();
    crate::message_stats::flush();
}

/// Writes what was counted and lets go of it, as BACKCORD leaves its account.
pub(crate) fn leave_account() {
    crate::voice_stats::leave_account();
    crate::message_stats::leave_account();
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    /// What's counted shows at once, before the account's file is read, and
    /// goes with the account.
    #[test]
    fn counts_show_at_once_and_go_with_their_account() {
        let counts: &'static AccountCounts<BTreeMap<String, u32>> =
            Box::leak(Box::new(AccountCounts::new(Counts::Messages)));
        let count = || counts.count(|all| *all.entry("a".into()).or_default() += 1);
        count();
        count();
        assert_eq!(counts.shown(|all| all.get("a").copied()), Some(2));
        assert_eq!(
            counts.state().waiting,
            Some(BTreeMap::from([("a".into(), 2)]))
        );
        counts.leave_account();
        assert_eq!(counts.shown(BTreeMap::len), 0);
        assert!(counts.state().waiting.is_none());
    }
}
