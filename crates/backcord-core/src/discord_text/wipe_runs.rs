//! What Delete all DMs and Delete my messages in servers share: how their
//! runs start one after another, stop, and keep what they have left.
//!
//! One BACKCORD at a time runs an account's job, and a Stop in any window
//! ends it: it deletes the run's file and leaves a mark, which the run looks
//! for every [`LOOK`] (`backcord_discord::wipe_queue`). The core calls
//! [`Runs::stop`] itself, beside the command it sends, as a command waits
//! while the backend starts again.

use std::{
    fs::File,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use backcord_discord::{cache::ScheduledHold, wipe_queue::Files};
use serde::Serialize;

/// How often a run looks whether another window stopped it.
const LOOK: Duration = Duration::from_secs(2);

/// What stops a run.
#[derive(Default)]
pub(super) struct Stop {
    /// Ends it after the deletion going on, whoever asks: the run too, when
    /// it can't go on.
    pub(super) now: Arc<AtomicBool>,
    /// Someone asked, or a newer run took over: it saves nothing more.
    told: AtomicBool,
    /// What it has left is on disk.
    kept: AtomicBool,
}

impl Stop {
    pub(super) fn asked(&self) -> bool {
        self.now.load(Ordering::Relaxed)
    }

    /// Whether it was told to, rather than failing.
    pub(super) fn told(&self) -> bool {
        self.told.load(Ordering::Relaxed)
    }

    fn tell(&self) {
        self.told.store(true, Ordering::Relaxed);
        self.now.store(true, Ordering::Relaxed);
    }
}

/// What a run's turn came to.
pub(super) enum Turn {
    /// It may go, for as long as this is held; none where the system can't
    /// say who else has it.
    Here(Option<File>),
    /// Another BACKCORD is at it.
    Elsewhere,
    Stopped,
}

/// A job's runs.
pub(super) struct Runs {
    files: Files,
    /// The first going on and the others waiting for it to end: one told to
    /// stop, as an account goes, ends only after its deletion.
    list: Mutex<Vec<Arc<Stop>>>,
    /// Held while a run saves or is stopped, so none saves after its stop.
    saving: Mutex<()>,
}

impl Runs {
    pub(super) const fn new(files: Files) -> Self {
        Self {
            files,
            list: Mutex::new(Vec::new()),
            saving: Mutex::new(()),
        }
    }

    fn list(&self) -> MutexGuard<'_, Vec<Arc<Stop>>> {
        self.list.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn saving(&self) -> MutexGuard<'_, ()> {
        self.saving.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Stops the runs, and unless `keep` forgets what `user`'s has left at
    /// once: a run ends only after the wait it's in, and BACKCORD closed
    /// meanwhile would go on with it at its start.
    pub(super) fn stop(&self, user: &str, keep: bool) {
        let _saving = self.saving();
        for run in self.list().iter() {
            run.tell();
        }
        if !keep {
            self.files.clear(user);
            // One going on in another window hears of it, also when its
            // file couldn't be written.
            if self.list().is_empty() {
                self.files.tell_stop(user);
            }
        }
    }

    /// Notes a run. One still going on is one the window lost sight of, as
    /// when the backend started again: this one takes over.
    pub(super) fn join(&self) -> Arc<Stop> {
        let stop = Arc::new(Stop::default());
        let mut list = self.list();
        for run in list.iter() {
            run.tell();
        }
        list.push(stop.clone());
        stop
    }

    /// Waits for the runs before this one to end, then takes the job.
    pub(super) async fn turn(&self, user: &str, stop: &Arc<Stop>) -> Turn {
        while !stop.asked()
            && !self
                .list()
                .first()
                .is_some_and(|run| Arc::ptr_eq(run, stop))
        {
            tokio::time::sleep(LOOK / 4).await;
        }
        if stop.asked() {
            return Turn::Stopped;
        }
        match self.files.hold(user) {
            ScheduledHold::Here(held) => Turn::Here(held),
            ScheduledHold::Elsewhere => Turn::Elsewhere,
        }
    }

    /// Saves what a run that has its turn is to do. A `resumed` one is on
    /// disk already, and was stopped meanwhile if it isn't any more.
    pub(super) fn begin(&self, user: &str, queue: &impl Serialize, resumed: bool, stop: &Stop) {
        stop.kept.store(resumed, Ordering::Relaxed);
        self.files.forget_stop(user);
        self.save(user, Some(queue), stop);
    }

    /// Keeps a run that can't start for now, to go on with later.
    pub(super) fn postpone(&self, user: &str, queue: &impl Serialize, resumed: bool) {
        let held = self.files.hold(user);
        if !resumed && matches!(held, ScheduledHold::Here(_)) {
            self.save(user, Some(queue), &Stop::default());
        }
    }

    /// Saves what a run has `left`, or forgets it when that's nothing. Not
    /// once it was told to stop, nor when another window did: that it hears
    /// of here.
    pub(super) fn save(&self, user: &str, left: Option<&impl Serialize>, stop: &Stop) {
        let _saving = self.saving();
        if stop.told() {
            return;
        }
        let Some(left) = left else {
            stop.kept.store(false, Ordering::Relaxed);
            self.files.clear(user);
            return;
        };
        let Ok(left) = serde_json::to_vec(left) else {
            return;
        };
        if !stop.kept.load(Ordering::Relaxed) {
            stop.kept
                .store(self.files.begin(user, &left), Ordering::Relaxed);
        } else if !self.files.update(user, &left) {
            stop.tell();
        }
    }

    /// Stops the run if another window deleted its file, or says so.
    pub(super) fn look(&self, user: &str, stop: &Stop) {
        let _saving = self.saving();
        let gone = stop.kept.load(Ordering::Relaxed) && !self.files.kept(user);
        if gone || self.files.told_stop(user) {
            stop.tell();
            self.files.forget_stop(user);
        }
    }

    /// Looks again and again, until the run is told to stop.
    pub(super) async fn watch(&self, user: String, stop: Arc<Stop>) {
        while !stop.told() {
            tokio::time::sleep(LOOK).await;
            self.look(&user, &stop);
        }
    }

    /// The run has ended, and saved what it has left: the next may go.
    pub(super) fn leave(&self, stop: &Arc<Stop>) {
        self.list().retain(|run| !Arc::ptr_eq(run, stop));
    }
}

#[cfg(test)]
mod tests {
    use backcord_discord::wipe_queue::Job;

    use super::*;

    fn runs(folder: &tempfile::TempDir) -> (Runs, Files) {
        let files = Files::within(Job::Dms, folder.path().into());
        (Runs::new(files.clone()), files)
    }

    #[test]
    fn a_stopped_run_never_saves_again() {
        let folder = tempfile::tempdir().unwrap();
        let (runs, files) = runs(&folder);
        let stop = runs.join();
        runs.begin("1", &[1, 2], false, &stop);
        assert_eq!(files.read("1").as_deref(), Some(b"[1,2]".as_slice()));
        runs.save("1", Some(&[2]), &stop);
        assert_eq!(files.read("1").as_deref(), Some(b"[2]".as_slice()));
        runs.stop("1", false);
        runs.save("1", Some(&[2]), &stop);
        assert!(stop.asked() && files.read("1").is_none());
        runs.leave(&stop);

        // Kept as the account goes, it stays as it was last saved, and one
        // that takes over isn't written over by the one before.
        let old = runs.join();
        runs.begin("1", &[1, 2], false, &old);
        let new = runs.join();
        assert!(old.told() && !new.told());
        runs.save("1", Some(&[9]), &old);
        assert_eq!(files.read("1").as_deref(), Some(b"[1,2]".as_slice()));
        // One that failed isn't told, and saves.
        runs.begin("1", &[1, 2], true, &new);
        new.now.store(true, Ordering::Relaxed);
        runs.save("1", Some(&[3]), &new);
        assert_eq!(files.read("1").as_deref(), Some(b"[3]".as_slice()));
    }

    #[tokio::test]
    async fn another_windows_stop_ends_the_run() {
        let folder = tempfile::tempdir().unwrap();
        let (here, _) = runs(&folder);
        let (there, _) = runs(&folder);
        let stop = here.join();
        let Turn::Here(held) = here.turn("1", &stop).await else {
            panic!("nobody else runs");
        };
        here.begin("1", &[1], false, &stop);

        let second = there.join();
        assert!(matches!(there.turn("1", &second).await, Turn::Elsewhere));
        there.postpone("1", &[7], false);
        here.look("1", &stop);
        assert!(!stop.asked(), "nobody stopped it");
        there.stop("1", false);
        here.look("1", &stop);
        assert!(stop.asked() && stop.told());
        drop(held);

        // One read just before that Stop doesn't start again.
        let late = Stop::default();
        there.begin("1", &[1], true, &late);
        assert!(late.told());
    }

    /// With a full disk the run has no file: another window's Stop reaches
    /// it all the same, and doesn't touch the next one.
    #[test]
    fn a_run_that_could_not_be_kept_hears_another_windows_stop() {
        let folder = tempfile::tempdir().unwrap();
        let (here, _) = runs(&folder);
        let (there, _) = runs(&folder);
        let stop = here.join();
        there.stop("1", false);
        here.begin("1", &[1], false, &stop);
        here.look("1", &stop);
        assert!(!stop.told(), "an old stop isn't for it");
        stop.kept.store(false, Ordering::Relaxed);
        there.stop("1", false);
        here.look("1", &stop);
        assert!(stop.told());
        here.leave(&stop);
        let next = here.join();
        here.begin("1", &[1], false, &next);
        here.look("1", &next);
        assert!(!next.told());
    }

    #[test]
    fn a_run_that_ends_is_not_taken_for_a_stopped_one() {
        let folder = tempfile::tempdir().unwrap();
        let (runs, files) = runs(&folder);
        let stop = runs.join();
        runs.begin("1", &[1], false, &stop);
        runs.save("1", None::<&[u8; 1]>, &stop);
        runs.look("1", &stop);
        assert!(!stop.told() && !files.kept("1"));
    }
}
