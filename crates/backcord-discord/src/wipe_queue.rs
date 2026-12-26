//! What the big deletions have left, kept beside the cache, a file for each
//! account and job, so a run goes on after BACKCORD closes: Delete all DMs'
//! chats, and Delete my messages in servers' servers and what it looks for,
//! which is encrypted since it holds the person's own words. What's in them
//! is the core's (`application::WipeQueue` and `application::ServerQueue`).
//!
//! Several BACKCORDs may share the folder: one at a time runs an account's
//! job ([`Files::hold`]), and any of them stops it by deleting its file
//! ([`Files::clear`]), which the run looks for ([`Files::kept`]).

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use crate::cache::{self, ScheduledHold};

/// How long a change waits for another BACKCORD's.
const WAIT: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Job {
    /// Delete all DMs.
    Dms,
    /// Delete my messages in servers.
    Servers,
}

/// A job's files, beside the cache.
#[derive(Clone, Debug)]
pub struct Files {
    job: Job,
    /// Another folder, for tests.
    folder: Option<PathBuf>,
}

impl Files {
    pub const fn of(job: Job) -> Self {
        Self { job, folder: None }
    }

    /// Those in `folder`, for tests.
    pub const fn within(job: Job, folder: PathBuf) -> Self {
        Self {
            job,
            folder: Some(folder),
        }
    }

    /// `user`'s; none when that's no id, or nothing is kept here.
    fn file(&self, user: &str) -> Option<PathBuf> {
        if user.is_empty() || !user.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let name = match self.job {
            Job::Dms => format!("delete-all-dms-{user}.json"),
            Job::Servers => format!("delete-in-servers-{user}.sealed"),
        };
        match &self.folder {
            Some(folder) => Some(folder.join(name)),
            None => Some(cache::file()?.with_file_name(name)),
        }
    }

    /// Held while a file changes, so a save under way in one BACKCORD
    /// doesn't bring back what another just deleted.
    fn changing(file: &Path) -> Option<std::fs::File> {
        cache::hold_file(&file.with_extension("lock"), WAIT).ok()
    }

    /// What `user`'s last run left, if it didn't end.
    pub fn read(&self, user: &str) -> Option<Vec<u8>> {
        let file = self.file(user)?;
        match self.job {
            Job::Dms => std::fs::read(file).ok(),
            Job::Servers => cache::read_owned(&file, user),
        }
    }

    /// Whether `queue` is on disk now. The servers' isn't where the system
    /// keeps no key for BACKCORD: that run doesn't outlive this BACKCORD.
    fn put(&self, file: &Path, user: &str, queue: &[u8]) -> bool {
        let kept = match self.job {
            Job::Dms => cache::write_bytes(file, queue),
            Job::Servers => cache::write_owned(file, user, queue),
        };
        if let Err(error) = &kept {
            tracing::warn!(%error, "could not keep what a deletion has left");
        }
        kept.is_ok()
    }

    /// Keeps what a new run has to do; whether it's on disk.
    pub fn begin(&self, user: &str, queue: &[u8]) -> bool {
        self.file(user).is_some_and(|file| {
            let _changing = Self::changing(&file);
            self.put(&file, user, queue)
        })
    }

    /// Keeps what a run going on has left, over what it kept before: false,
    /// and nothing written, once that was deleted, as Stop does in any
    /// window.
    pub fn update(&self, user: &str, queue: &[u8]) -> bool {
        let Some(file) = self.file(user) else {
            return false;
        };
        let changing = Self::changing(&file);
        if !file.try_exists().unwrap_or(true) {
            return false;
        }
        // Without the lock it could be deleted before the write, which
        // would bring it back: what's there stays, and the next save goes.
        if changing.is_some() {
            self.put(&file, user, queue);
        }
        true
    }

    /// Whether a run's file is still there; so it is when the system can't
    /// say.
    pub fn kept(&self, user: &str) -> bool {
        self.file(user)
            .is_some_and(|file| file.try_exists().unwrap_or(true))
    }

    /// Forgets `user`'s run, whichever BACKCORD's: it ended, or was stopped.
    pub fn clear(&self, user: &str) {
        if let Some(file) = self.file(user) {
            let _changing = Self::changing(&file);
            if let Err(error) = std::fs::remove_file(file)
                && error.kind() != std::io::ErrorKind::NotFound
            {
                tracing::warn!(%error, "could not forget what a deletion had left");
            }
        }
    }

    /// Takes `user`'s runs for this process, until what it returns is
    /// dropped: two at once would each delete what the other has left.
    pub fn hold(&self, user: &str) -> ScheduledHold {
        match self.file(user) {
            Some(file) => cache::hold_now(&file.with_extension("run-lock")),
            None => ScheduledHold::Here(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_job_and_account_has_its_own_file() {
        let folder = PathBuf::from("folder");
        let mut all: Vec<PathBuf> = [Job::Dms, Job::Servers]
            .into_iter()
            .flat_map(|job| {
                let files = Files::within(job, folder.clone());
                ["1", "2"].map(|user| files.file(user).unwrap())
            })
            .collect();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), 4);
        // Nothing that could lead out of the folder.
        let files = Files::within(Job::Dms, folder);
        assert!(files.file("").is_none() && files.file("../1").is_none());
    }

    /// Stop deletes the file, in any window, and a save that comes after,
    /// from the run it stops, doesn't bring it back.
    #[test]
    fn a_save_after_stop_does_not_bring_the_run_back() {
        let folder = tempfile::tempdir().unwrap();
        let here = Files::within(Job::Dms, folder.path().into());
        let there = here.clone();
        assert!(!here.update("1", b"early"), "it hasn't begun");
        assert!(here.begin("1", b"two"));
        assert!(here.update("1", b"one") && there.kept("1"));
        assert_eq!(there.read("1").as_deref(), Some(b"one".as_slice()));
        there.clear("1");
        assert!(!here.kept("1"));
        assert!(!here.update("1", b"none"));
        assert_eq!(here.read("1"), None);
    }

    #[test]
    fn one_backcord_at_a_time_runs_an_accounts_job() {
        let folder = tempfile::tempdir().unwrap();
        let files = Files::within(Job::Dms, folder.path().into());
        let ScheduledHold::Here(Some(held)) = files.hold("1") else {
            panic!("nobody has it");
        };
        assert!(matches!(files.hold("1"), ScheduledHold::Elsewhere));
        assert!(matches!(files.hold("2"), ScheduledHold::Here(Some(_))));
        drop(held);
        assert!(matches!(files.hold("1"), ScheduledHold::Here(Some(_))));
    }

    #[test]
    fn the_words_looked_for_are_not_readable_on_disk() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("delete-in-servers-1.sealed");
        let queue = br#"{"words":["surprise party"]}"#;
        cache::seal_owned(&file, &[7; 32], "1", queue).unwrap();
        let kept = std::fs::read(&file).unwrap();
        assert!(!kept.windows(8).any(|part| part == b"surprise"));
        assert_eq!(
            cache::open_owned(&file, &[7; 32], "1").as_deref(),
            Some(queue.as_slice())
        );
        // Not with another key, nor as another account's.
        assert!(cache::open_owned(&file, &[8; 32], "1").is_none());
        assert!(cache::open_owned(&file, &[7; 32], "2").is_none());
    }
}
