//! What Server Backup asks and what comes back: a server saved to a file of
//! this computer's, or such a file held against the server as it is now.

use std::path::PathBuf;

pub use backcord_discord::server_backup::{
    BackupChange, BackupChanged, BackupDifference, BackupItem, BackupValue, BackupWho,
};

/// What to do with a server's settings, roles and channels, once read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BackupWork {
    /// Save them to this file.
    Save(PathBuf),
    /// Say what changed since this file, a backup made before.
    Compare(PathBuf),
}

/// How it went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BackupDone {
    /// Saved, with this many roles and channels.
    Saved { roles: usize, channels: usize },
    /// What's different since the backup, made then, in Unix seconds.
    Compared {
        taken: u64,
        changes: Vec<BackupChange>,
    },
}
