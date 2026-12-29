//! Server Backup's work: the server read from Discord (`GET /guilds/{id}`
//! and `/guilds/{id}/channels`), and its file written or read. Discord is
//! only ever read here. See "Server Backup" in
//! docs/discord/server-settings.md.

use std::path::{Path, PathBuf};

use backcord_discord::server_backup::{LARGEST, ServerBackup, changes};

use super::{commands::NOT_DISCORD, *};
use crate::chat::{BackupDone, BackupWork};

/// Does a backup's work, or gives back any other command.
pub(super) fn command(
    command: Command,
    discord: Result<&Discord, &str>,
    events: &UnboundedSender<Event>,
) -> Option<Command> {
    let Command::Discord(DiscordCommand::ServerBackup { server, work }) = command else {
        return Some(command);
    };
    let (Ok(discord), Some(guild)) = (discord, discord::parse_server(&server)) else {
        let why = discord.err().unwrap_or(NOT_DISCORD);
        let _ = events.send(Event::ServerBackupDone {
            server,
            work,
            result: Err(why.into()),
        });
        return None;
    };
    let (discord, guild, events) = (discord.clone(), guild.to_owned(), events.clone());
    tokio::spawn(async move {
        let result = done(&discord, &guild, &work).await;
        let _ = events.send(Event::ServerBackupDone {
            server,
            work,
            result,
        });
    });
    None
}

async fn done(discord: &Discord, guild: &str, work: &BackupWork) -> Result<BackupDone, String> {
    // The file first: with one that isn't this server's nothing is asked.
    let before = match work {
        BackupWork::Save(_) => None,
        BackupWork::Compare(path) => Some(off_thread(path, open).await?),
    };
    if let Some(before) = &before {
        belongs(before, guild)?;
    }
    let now = discord.server_backup(guild).await.map_err(|error| {
        tracing::warn!(error = format!("{error:#}"), "could not read the server");
        format!("Discord didn't send the server: {error}")
    })?;
    match (work, before) {
        (BackupWork::Compare(_), Some(before)) => Ok(BackupDone::Compared {
            taken: before.taken,
            changes: changes(&before, &now),
        }),
        (BackupWork::Save(path) | BackupWork::Compare(path), _) => {
            let (roles, channels) = now.counts();
            off_thread(path, move |path| save(path, &now)).await?;
            Ok(BackupDone::Saved { roles, channels })
        }
    }
}

/// Whether a backup is of this server, or the words that say whose it is.
fn belongs(backup: &ServerBackup, guild: &str) -> Result<(), String> {
    if backup.server == guild {
        Ok(())
    } else {
        Err(format!("That backup is of another server: {}", backup.name))
    }
}

/// Work on a file, off the threads that wait for the network.
async fn off_thread<T: Send + 'static>(
    path: &Path,
    work: impl FnOnce(&Path) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let path: PathBuf = path.to_owned();
    tokio::task::spawn_blocking(move || work(&path))
        .await
        .map_err(|error| error.to_string())?
}

fn open(path: &Path) -> Result<ServerBackup, String> {
    let unread = |error: std::io::Error| format!("The file can't be read: {error}");
    if std::fs::metadata(path).map_err(unread)?.len() > LARGEST {
        return Err("That file isn't a server backup.".to_owned());
    }
    let file = std::fs::read(path).map_err(unread)?;
    ServerBackup::parse(&file).map_err(|error| error.to_string())
}

/// Written beside its place first, so that a backup already there stays
/// whole when this one can't be.
fn save(path: &Path, backup: &ServerBackup) -> Result<(), String> {
    let file = backup.write().map_err(|error| error.to_string())?;
    let mut beside = path.as_os_str().to_owned();
    beside.push(".part");
    let beside = PathBuf::from(beside);
    std::fs::write(&beside, file)
        .and_then(|()| std::fs::rename(&beside, path))
        .map_err(|error| {
            let _ = std::fs::remove_file(&beside);
            format!("The file can't be written: {error}")
        })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn backup(name: &str) -> ServerBackup {
        let guild = json!({"id": "10", "name": name, "roles": []});
        ServerBackup::read(&guild, &json!([]), 5).unwrap()
    }

    #[test]
    fn a_backup_is_saved_over_the_one_before_and_opens_again() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Crew.json");
        save(&path, &backup("Before")).unwrap();
        save(&path, &backup("Crew")).unwrap();
        assert_eq!(open(&path).unwrap(), backup("Crew"));
        let files = std::fs::read_dir(folder.path()).unwrap().count();
        assert_eq!(files, 1, "nothing left beside it");
    }

    #[test]
    fn a_file_that_isnt_one_or_is_of_another_server_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("other.json");
        assert!(
            open(&path)
                .unwrap_err()
                .starts_with("The file can't be read")
        );
        std::fs::write(&path, b"[]").unwrap();
        assert_eq!(open(&path).unwrap_err(), "That file isn't a server backup.");
        assert!(belongs(&backup("Crew"), "10").is_ok());
        assert_eq!(
            belongs(&backup("Crew"), "11").unwrap_err(),
            "That backup is of another server: Crew"
        );
        // A folder that isn't there: no file, and why.
        let nowhere = folder.path().join("gone").join("a.json");
        assert!(save(&nowhere, &backup("Crew")).is_err());
    }
}
