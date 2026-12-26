//! What the person wrote and hasn't sent, their private bookmarks and
//! encrypted chats, and what Auto Delete has yet to do.

use super::*;

pub(super) fn auto_delete_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-auto-delete.json"))
}

/// The messages Auto Delete has yet to delete, for this login. It reads the
/// disk, so the async side calls it off its threads.
pub(crate) fn auto_deletes() -> Vec<crate::service::AutoDeleteWaiting> {
    auto_delete_file()
        .and_then(|file| read_sealed(&file, "the messages to delete"))
        .unwrap_or_default()
}

/// Keeps the messages Auto Delete has yet to delete, as [`auto_deletes`]
/// reads them; none deletes the file.
///
/// They're `owner`'s: once another account is switched to, they go with the
/// files set aside for it rather than into the next one's.
pub(crate) fn keep_auto_deletes(waiting: &[crate::service::AutoDeleteWaiting], owner: &Owner) {
    let Some(file) = auto_delete_file() else {
        return;
    };
    if !owner.here() {
        let Some(key) = current_key() else {
            return;
        };
        let kept = seal_beside(&file, &waiting, &key, &owner.login)
            .and_then(|written| commit(&written, &file, owner));
        if let Err(error) = kept {
            tracing::warn!(%error, "could not keep the messages to delete");
        }
        return;
    }
    if waiting.is_empty() {
        // Only a login whose files are read: without its key nothing was
        // read, and "none" would delete what it kept.
        let _ = delete_mine(&file);
        return;
    }
    if let Err(error) = write_sealed(&file, &waiting) {
        tracing::warn!(%error, "could not keep the messages to delete");
    }
}

pub(super) fn drafts_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-drafts.json"))
}

/// What was written and not sent in each room, by room id, for this
/// login, as [`keep_drafts`] kept it. It reads the disk, so the async side
/// calls it off its threads.
pub fn drafts() -> std::collections::HashMap<String, String> {
    drafts_file()
        .and_then(|file| read_sealed(&file, "the drafts"))
        .unwrap_or_default()
}

/// [`drafts`], or none when there may be some that can't be read now, so
/// what's missing isn't taken for sent or cleared.
pub fn read_drafts() -> Option<std::collections::HashMap<String, String>> {
    let file = drafts_file().filter(|_| keeps_files())?;
    let read = read_sealed(&file, "the drafts");
    if read.is_none() && unread(&mine(&file)) {
        return None;
    }
    Some(read.unwrap_or_default())
}

/// How long changing the drafts waits for another BACKCORD that is.
pub(super) const DRAFTS_WAIT: Duration = Duration::from_secs(1);

/// Changes the drafts kept for this login: read, changed and kept again
/// with no other BACKCORD on this folder doing so in between, which would
/// lose one's. Whether what's on disk is now these.
pub fn change_drafts(change: impl FnOnce(&mut std::collections::HashMap<String, String>)) -> bool {
    // Until this returns; without the lock, they're changed all the same.
    let _held = hold_drafts();
    let mut kept = drafts();
    change(&mut kept);
    keep_drafts(&kept)
}

/// Waits for the drafts to be this process's to change, until the file it
/// returns is dropped.
pub(super) fn hold_drafts() -> Option<std::fs::File> {
    hold_file(&drafts_file()?.with_extension("lock"), DRAFTS_WAIT).ok()
}

/// Takes the lock `file` for this process, waiting at most `wait` for
/// another BACKCORD that has it, until the file it returns is dropped.
pub(crate) fn hold_file(
    file: &Path,
    wait: Duration,
) -> Result<std::fs::File, std::fs::TryLockError> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let lock = open_in_folder(&options, file).map_err(std::fs::TryLockError::Error)?;
    let by = std::time::Instant::now() + wait;
    loop {
        match lock.try_lock() {
            Ok(()) => return Ok(lock),
            Err(std::fs::TryLockError::WouldBlock) if std::time::Instant::now() < by => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(error) => return Err(error),
        }
    }
}

/// Keeps each room's draft for this login, encrypted, as [`drafts`] reads
/// them; none deletes the file. Whether what's on disk is now these.
pub fn keep_drafts(drafts: &std::collections::HashMap<String, String>) -> bool {
    let Some(file) = drafts_file() else {
        return false;
    };
    if drafts.is_empty() {
        // Only a login whose files are read: without its key nothing was
        // read, and "none" would delete what it kept.
        return delete_mine(&file).is_ok() && keeps_files();
    }
    let kept = write_sealed(&file, drafts);
    if let Err(error) = &kept {
        tracing::warn!(%error, "could not keep the drafts");
    }
    kept.is_ok() && keeps_files()
}

pub(super) fn unfinished_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-unfinished.json"))
}

/// Takes what the composers hold beside their drafts for this process, until
/// the file it returns is dropped, as [`hold_waiting`]. None while another
/// BACKCORD on this login has them, or without a login.
pub fn hold_unfinished() -> Option<std::fs::File> {
    // The login's own, as two windows may be on two accounts.
    let login = current_login()?;
    let name = format!("discord-unfinished-{}.lock", login.get(..16)?);
    hold_file(&unfinished_file()?.with_file_name(name), Duration::ZERO).ok()
}

/// What each room's composer held beside its draft (the reply, the edit
/// under way, the paths of the files), for this login, as
/// [`keep_unfinished`] kept it: nothing when there's none, and none when
/// there may be some that can't be read now. It reads the disk, so the async
/// side calls it off its threads.
pub fn read_unfinished<T: DeserializeOwned + Default>() -> Option<T> {
    let file = unfinished_file().filter(|_| keeps_files())?;
    let read = read_sealed(&file, "what was being written");
    if read.is_none() && unread(&mine(&file)) {
        return None;
    }
    Some(read.unwrap_or_default())
}

/// Keeps what the composers hold beside their drafts for this login,
/// encrypted; none deletes the file. Whether what's on disk is now this.
pub fn keep_unfinished(rooms: Option<&impl Serialize>) -> bool {
    let Some(file) = unfinished_file().filter(|_| keeps_files()) else {
        return false;
    };
    let kept: anyhow::Result<()> = match rooms {
        None => delete_mine(&file).map_err(Into::into),
        Some(rooms) => write_sealed(&file, rooms),
    };
    if let Err(error) = &kept {
        tracing::warn!(%error, "could not keep what is being written");
    }
    kept.is_ok()
}

pub(super) fn waiting_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-waiting.json"))
}

/// The messages waiting to be sent, held for this process ([`hold_waiting`]).
pub struct WaitingHold {
    /// Let go of before the lock is.
    _here: std::sync::Arc<()>,
    _lock: std::fs::File,
}

/// Whether this process has a [`WaitingHold`].
static WAITING_HELD: Mutex<std::sync::Weak<()>> = Mutex::new(std::sync::Weak::new());

/// Whether the messages waiting to be sent are this process's.
pub(super) fn waiting_held() -> bool {
    lock(&WAITING_HELD).strong_count() > 0
}

/// Takes the messages waiting to be sent for this process, until what it
/// returns is dropped: of several BACKCORDs on one folder, one keeps and
/// shows them. None while another has them.
pub fn hold_waiting() -> Option<WaitingHold> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let file = open_in_folder(&options, &waiting_file()?.with_extension("lock")).ok()?;
    file.try_lock().ok()?;
    let here = std::sync::Arc::new(());
    *lock(&WAITING_HELD) = std::sync::Arc::downgrade(&here);
    Some(WaitingHold {
        _here: here,
        _lock: file,
    })
}

/// The messages waiting to be sent for this login, as [`keep_waiting`] kept
/// them. It reads the disk, so the async side calls it off its threads.
pub fn waiting<T: DeserializeOwned>() -> Vec<T> {
    waiting_file()
        .and_then(|file| read_sealed(&file, "the messages waiting to be sent"))
        .unwrap_or_default()
}

/// Keeps the messages waiting to be sent for this login, encrypted; none
/// deletes the file. Whether what's on disk is now these.
pub fn keep_waiting(messages: &[impl Serialize]) -> bool {
    let Some(file) = waiting_file().filter(|file| keeps_files() && !unread(file)) else {
        return false;
    };
    let kept: anyhow::Result<()> = if messages.is_empty() {
        delete_mine(&file).map_err(Into::into)
    } else {
        write_sealed(&file, &messages)
    };
    if let Err(error) = &kept {
        tracing::warn!(%error, "could not keep the messages waiting to be sent");
    }
    kept.is_ok()
}

/// A message bookmarked on this computer only, with Private Bookmarks: what
/// the inbox shows of it, kept even once it's gone from Discord.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct PrivateBookmark {
    pub room: String,
    pub item: String,
    pub saved_at: u64,
    pub id: String,
    pub author: String,
    pub author_id: String,
    pub avatar: Option<String>,
    pub at: u64,
    pub text: String,
    pub files: usize,
}

pub(super) fn private_bookmarks_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-private-bookmarks.json"))
}

/// Private Bookmarks' messages for this login, as
/// [`change_private_bookmarks_soon`] kept them.
pub fn private_bookmarks() -> Vec<PrivateBookmark> {
    private_bookmarks_file()
        .and_then(|file| read_sealed(&file, "the private bookmarks"))
        .unwrap_or_default()
}

/// Private Bookmarks' file, which the window's thread changes.
pub(super) static PRIVATE: Soon<Vec<PrivateBookmark>> = Soon::new(
    "the private bookmarks",
    Vec::is_empty,
    true,
    NotKept::Bookmarks,
);

/// [`private_bookmarks`], the changes not on disk yet among them, or none
/// when there may be some that can't be read now, so what's missing isn't
/// taken for removed.
pub fn read_private_bookmarks() -> Option<Vec<PrivateBookmark>> {
    PRIVATE.read(&private_bookmarks_file().filter(|_| keeps_files())?)
}

/// Changes the Private Bookmarks kept for this login soon, off this thread
/// ([`Soon::change`]): to what the disk has by then, which another BACKCORD
/// may have changed. Whether a login's are kept.
pub fn change_private_bookmarks_soon(
    change: impl Fn(&mut Vec<PrivateBookmark>) + Send + Sync + 'static,
) -> bool {
    private_bookmarks_file().is_some_and(|file| PRIVATE.change(file, change))
}

/// [`change_private_bookmarks_soon`] at once. Whether what's on disk is now
/// these.
#[cfg(test)]
pub(super) fn change_private_bookmarks(change: impl FnOnce(&mut Vec<PrivateBookmark>)) -> bool {
    let (Some(file), Some((owner, key))) = (private_bookmarks_file(), keeping()) else {
        return false;
    };
    let kept = PRIVATE.change_now(&file, &owner, &key, false, change);
    kept.is_ok_and(|kept| kept.is_some())
}

/// Keeps Private Bookmarks' messages for this login, encrypted; none
/// deletes the file. Whether what's on disk is now these.
#[cfg(test)]
pub(super) fn keep_private_bookmarks(bookmarks: &[PrivateBookmark]) -> bool {
    let Some(file) = private_bookmarks_file() else {
        return false;
    };
    if bookmarks.is_empty() {
        // Only a login whose files are read: without its key nothing was
        // read, and "none" would delete what it kept.
        return delete_mine(&file).is_ok() && keeps_files();
    }
    let kept = write_sealed(&file, &bookmarks);
    if let Err(error) = &kept {
        tracing::warn!(%error, "could not keep the private bookmarks");
    }
    kept.is_ok() && keeps_files()
}

pub(super) fn secret_chats_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-secret-chats.json"))
}

/// Encrypted Messages' passwords, by channel id, for this login, as
/// [`keep_secret_chats`] kept them. None when there are some the system
/// wouldn't read now: taken for no password, their chats would send in the
/// clear.
pub fn secret_chats() -> Option<std::collections::HashMap<String, crate::secret::Chat>> {
    let Some(file) = secret_chats_file() else {
        return Some(std::collections::HashMap::new());
    };
    let read = read_sealed(&file, "the encrypted chats");
    if read.is_none() && unread(&mine(&file)) {
        return None;
    }
    Some(read.unwrap_or_default())
}

/// Encrypted Messages' passwords as the login of `token` kept them in the
/// data folder `root`, in place or set aside, for a program that keeps none
/// of these files itself (`backcord cli`, headless mode). It only reads. An
/// error when there are some it can't read.
pub fn secret_chats_in(
    root: &Path,
    token: &str,
) -> anyhow::Result<std::collections::HashMap<String, crate::secret::Chat>> {
    const NAME: &str = "discord-secret-chats.json";
    let login = hash(token);
    let short: String = login.chars().take(16).collect();
    for file in [
        root.join(NAME),
        root.join("discord-logins").join(short).join(NAME),
    ] {
        match sealed::owner(&file) {
            Ok(owner) if owner == login => {}
            Err(error) if passing(&error) => return Err(error.into()),
            // Another login's, or none.
            _ => continue,
        }
        // Asked for only now: with no key there, it would make one.
        let (_, opening) = sealed::open(&file, &crate::token::cache_key()?)?;
        let length = opening.length();
        return Ok(serde_json::from_slice(&packed::read(opening, length)?)?);
    }
    Ok(std::collections::HashMap::new())
}

/// Whether a login's files were asked for yet, so what isn't known of them
/// isn't there.
pub fn login_known() -> bool {
    current_login().is_some()
}

/// Whether this login kept Encrypted Messages' passwords and they can't be
/// read, as the key they're encrypted with isn't there.
pub fn secret_chats_locked() -> bool {
    let (Some(file), Some(login)) = (secret_chats_file(), current_login()) else {
        return false;
    };
    current_key().is_none() && sealed::owner(&mine(&file)).is_ok_and(|owner| owner == login)
}

/// Keeps Encrypted Messages' passwords for this login, encrypted; none
/// deletes the file.
pub fn keep_secret_chats(chats: &std::collections::HashMap<String, crate::secret::Chat>) {
    let Some(file) = secret_chats_file() else {
        return;
    };
    if chats.is_empty() {
        // Only a login whose files are read: without its key nothing was
        // read, and "none" would delete what it kept.
        let _ = delete_mine(&file);
        return;
    }
    if let Err(error) = write_sealed(&file, chats) {
        tracing::warn!(%error, "could not keep the encrypted chats");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `backcord cli` and headless mode knew no chat's password, so they sent
    /// in the clear where the window sends encrypted.
    #[test]
    fn the_encrypted_chats_are_read_from_a_folder_without_a_window() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let chat = crate::secret::Chat {
            password: "pw".into(),
            send: true,
        };
        let chats = std::collections::HashMap::from([("1".to_owned(), chat)]);
        let login = hash("one");
        let write = |file: &Path, key: &Key| {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            let mut sealing = sealed::seal(Vec::new(), key, &login).unwrap();
            sealing
                .write_all(&serde_json::to_vec(&chats).unwrap())
                .unwrap();
            std::fs::write(file, sealing.finish().unwrap()).unwrap();
        };
        let key = crate::token::cache_key().unwrap();
        let none = std::collections::HashMap::new();
        assert_eq!(secret_chats_in(root, "one").unwrap(), none);
        let kept = root.join("discord-secret-chats.json");
        write(&kept, &key);
        assert_eq!(secret_chats_in(root, "one").unwrap(), chats);
        assert_eq!(secret_chats_in(root, "two").unwrap(), none, "not theirs");
        // Another key's can't be read, which isn't none.
        write(&kept, &[1; 32]);
        assert!(secret_chats_in(root, "one").is_err());
        // Set aside while another account is the window's.
        std::fs::remove_file(&kept).unwrap();
        let aside = root.join("discord-logins").join(&login[..16]);
        write(&aside.join("discord-secret-chats.json"), &key);
        assert_eq!(secret_chats_in(root, "one").unwrap(), chats);
    }
}
