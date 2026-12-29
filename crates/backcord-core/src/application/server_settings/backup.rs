//! Server Backup: what the page holds while a backup is saved or held
//! against the server as it is now. The work is the backend's
//! (`discord_text/server_backup.rs`); nothing is ever put back.

use std::path::PathBuf;

use super::*;
use crate::chat::{BackupChange, BackupDone, BackupWork};

/// How many changes show at first, and how many more each time.
const SHOWN: usize = 100;

/// Something done on Server Backup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BackupInput {
    /// Do this for the server, by its server id, whose page asked for the
    /// file.
    Run(String, BackupWork),
    /// Show more of the changes.
    More,
}

/// What changed since a backup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupSeen {
    pub file: PathBuf,
    /// When it was made, in Unix seconds.
    pub taken: u64,
    pub changes: Vec<BackupChange>,
    /// How many of them show.
    pub shown: usize,
}

/// A backup just saved: its file, and how many roles and channels it has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupSaved {
    pub file: PathBuf,
    pub roles: usize,
    pub channels: usize,
}

/// Server Backup, while it's open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BackupPage {
    pub busy: Option<BackupWork>,
    pub saved: Option<BackupSaved>,
    pub seen: Option<BackupSeen>,
    pub error: Option<String>,
}

impl BackupPage {
    /// No answer can come any more.
    pub(super) fn stopped(&mut self, why: String) {
        if self.busy.take().is_some() {
            self.error = Some(why);
        }
    }

    fn done(&mut self, work: BackupWork, result: Result<BackupDone, String>) {
        if self.busy.as_ref() != Some(&work) {
            return;
        }
        self.busy = None;
        let (BackupWork::Save(file) | BackupWork::Compare(file)) = work;
        match result {
            Ok(BackupDone::Saved { roles, channels }) => {
                self.saved = Some(BackupSaved {
                    file,
                    roles,
                    channels,
                });
            }
            Ok(BackupDone::Compared { taken, changes }) => {
                self.seen = Some(BackupSeen {
                    file,
                    taken,
                    changes,
                    shown: SHOWN,
                });
            }
            Err(error) => self.error = Some(error),
        }
    }
}

impl Application {
    pub(in crate::application) fn backup_input(&mut self, input: BackupInput) -> Vec<Effect> {
        let Some(settings) = self.state.server_settings.as_mut() else {
            return vec![];
        };
        let Some(Page::Backup(page)) = settings.page.as_mut() else {
            return vec![];
        };
        match input {
            BackupInput::Run(server, work) if server == settings.server && page.busy.is_none() => {
                page.busy = Some(work.clone());
                page.saved = None;
                page.seen = None;
                page.error = None;
                vec![Effect::Backend(Command::Discord(
                    DiscordCommand::ServerBackup { server, work },
                ))]
            }
            BackupInput::Run(..) => vec![],
            BackupInput::More => {
                if let Some(seen) = &mut page.seen {
                    seen.shown += SHOWN;
                }
                vec![]
            }
        }
    }

    pub(in crate::application) fn backup_done(
        &mut self,
        server: &str,
        work: BackupWork,
        result: Result<BackupDone, String>,
    ) {
        if let Some(settings) = self.state.server_settings.as_mut()
            && settings.server == server
            && let Some(Page::Backup(page)) = settings.page.as_mut()
        {
            page.done(work, result);
        }
    }
}
