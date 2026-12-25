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

use backcord_discord::cache::{Counts, CountsOf, joined_counts};
use serde::{Serialize, de::DeserializeOwned};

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

/// One plug-in's counts, for the account signed in.
pub(crate) struct AccountCounts<T> {
    which: Counts,
    state: Mutex<State<T>>,
    /// Held by the one writing, so an older one never lands last.
    writing: Mutex<()>,
    /// A write is about to begin.
    saving: AtomicBool,
}

impl<T: Clone + Default + Serialize + DeserializeOwned + Send> AccountCounts<T> {
    pub fn new(which: Counts) -> Self {
        Self {
            which,
            state: Mutex::new(State {
                whose: None,
                all: T::default(),
                waiting: None,
                asked: None,
            }),
            writing: Mutex::new(()),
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
        let _writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let mut state = self.state();
        if let Some(whose) = &state.whose {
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
            std::thread::spawn(move || {
                let _writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
                self.saving.store(false, Ordering::Release);
                self.save(false);
            });
        }
    }

    /// Writes at once what isn't on disk yet, as BACKCORD closes.
    pub fn flush(&self) {
        let _writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        if self.state().waiting.is_some() {
            self.save(true);
        }
    }

    /// Writes them and lets go of them, as BACKCORD leaves its account: the
    /// next one neither sees them nor adds to them.
    pub fn leave_account(&self) {
        let _writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        if self.state().waiting.is_some() {
            self.save(true);
        }
        *self.state() = State {
            whose: None,
            all: T::default(),
            waiting: None,
            asked: None,
        };
    }

    /// Adds what waits to what's on disk, and takes in all of it, with
    /// `writing` held.
    fn save(&self, last: bool) {
        let (whose, taken) = {
            let mut state = self.state();
            let Some(whose) = state.whose.clone() else {
                return;
            };
            (whose, state.waiting.take())
        };
        let added = self.which.add(&whose, taken.as_ref(), last);
        let mut state = self.state();
        if state.whose.as_ref().map(CountsOf::account) != Some(whose.account()) {
            return;
        }
        let written = added.as_ref().is_some_and(|added| added.kept);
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
