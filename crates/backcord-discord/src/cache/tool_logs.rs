//! What the plug-ins keep: the message log, the send trail and the others'
//! ledgers.

use super::*;

/// What changed of the account since [`file`] was last written.
pub(super) fn account_latest_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-account-latest.json"))
}

pub(super) fn message_log_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-message-log.json"))
}

/// The entries logged since [`message_log_file`] was last written.
pub(super) fn message_log_latest_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-message-log-latest.json"))
}

/// Stalking's logs, beside the account cache: a folder for each account,
/// their entries sealed ([`entry_log`]); see `backcord_core::stalking`.
pub fn stalking_folder() -> Option<PathBuf> {
    Some(file()?.with_file_name("Stalking"))
}

pub(super) fn message_log_folder() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-message-log"))
}

/// Whether a linked login's files are read and kept now: its folder is
/// known and its key read.
pub fn keeps_files() -> bool {
    file().is_some() && current_key().is_some() && current_login().is_some()
}

/// Message Logger's log for this login, as [`keep_message_log`] kept it.
/// It reads the disk, so the async side calls it off its threads.
pub fn message_log<T: DeserializeOwned>() -> Option<T> {
    read_sealed(&message_log_file()?, "the message log")
}

/// The newest entries of Message Logger's log for this login, as
/// [`keep_message_log_latest`] kept them. It reads the disk, as
/// [`message_log`] does.
pub fn message_log_latest<T: DeserializeOwned>() -> Option<T> {
    read_sealed(
        &message_log_latest_file()?,
        "the message log's newest entries",
    )
}

/// Keeps `file` whole for this login, encrypted, and deletes `latest`, what
/// changed since it was last written, which it has; none deletes both.
/// Whether it's kept.
fn keep_whole(
    file: Option<PathBuf>,
    latest: Option<PathBuf>,
    value: Option<&impl Serialize>,
    what: &str,
) -> bool {
    let (Some(file), Some(latest)) = (file, latest) else {
        return false;
    };
    let Some(value) = value else {
        // Only a login whose files are read: without its key nothing was
        // read, and "none" would delete what it kept.
        let _ = delete_mine(&latest);
        let _ = delete_mine(&file);
        return true;
    };
    let Some(owner) = Owner::now().filter(|_| keeps_files()) else {
        return false;
    };
    if let Err(error) = write_sealed(&file, value) {
        tracing::warn!(%error, "could not keep {what}");
        return false;
    }
    // Only now, so a crash in between loses none: what reads them tells what
    // is in both. After a switch the one in place is another account's.
    let _swapping = lock(&SWAPPING);
    if owner.here() {
        let _ = delete_mine_held(&latest);
    }
    true
}

/// Keeps `file`, what changed since its whole was last written
/// ([`keep_whole`]), encrypted; none deletes it.
fn keep_latest(file: Option<PathBuf>, value: Option<&impl Serialize>, what: &str) {
    let Some(file) = file else {
        return;
    };
    let Some(value) = value else {
        let _ = delete_mine(&file);
        return;
    };
    if let Err(error) = write_sealed(&file, value) {
        tracing::warn!(%error, "could not keep {what}");
    }
}

/// How long writing the message log waits for another BACKCORD that is.
const MESSAGE_LOG_WAIT: Duration = Duration::from_secs(1);

/// Another BACKCORD is still writing the message log.
#[derive(Debug)]
pub struct MessageLogBusy;

/// Waits for the message log to be this process's to write, until the file
/// it returns is dropped: a chat window is another BACKCORD on this folder
/// and login. None when nothing is kept or the system can't say.
///
/// # Errors
///
/// When another has it for longer: a slow disk takes seconds to write.
pub fn hold_message_log() -> Result<Option<std::fs::File>, MessageLogBusy> {
    let Some(file) = message_log_file().filter(|_| keeps_files()) else {
        return Ok(None);
    };
    match hold_file(&file.with_extension("lock"), MESSAGE_LOG_WAIT) {
        Ok(held) => Ok(Some(held)),
        Err(std::fs::TryLockError::WouldBlock) => Err(MessageLogBusy),
        Err(std::fs::TryLockError::Error(_)) => Ok(None),
    }
}

/// When a file was last written and its length: another one after a write.
pub type Written = Option<(std::time::SystemTime, u64)>;

/// The whole message log and its newest entries as they're on disk for this
/// login, which tells a writing by another BACKCORD from none.
pub fn message_log_written() -> [Written; 2] {
    [message_log_file(), message_log_latest_file()].map(|file| printed(&mine(&file?)))
}

/// Keeps Message Logger's whole log for this login, encrypted, and deletes
/// the newest entries kept apart, which it has; none deletes both. Whether
/// it's kept.
pub fn keep_message_log(log: Option<&impl Serialize>) -> bool {
    keep_whole(
        message_log_file(),
        message_log_latest_file(),
        log,
        "the message log",
    )
}

/// Keeps the entries logged since the whole log was last written
/// ([`keep_message_log`]), encrypted; none deletes them.
pub fn keep_message_log_latest(entries: Option<&impl Serialize>) {
    keep_latest(
        message_log_latest_file(),
        entries,
        "the message log's newest entries",
    );
}

pub(super) fn send_trail_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-send-trail.json"))
}

/// Backy Scanner's Send Trail for this login: the messages this account
/// sent while it recorded, as [`Halves::keep_whole`] kept them. It reads the
/// disk, so the async side calls it off its threads.
pub fn send_trail<T: DeserializeOwned>() -> Option<T> {
    read_sealed(&send_trail_file()?, "the send trail")
}

/// The records added since [`send_trail_file`] was last written.
pub(super) fn send_trail_latest_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-send-trail-latest.json"))
}

/// Send Trail's newest records, as [`Halves::keep_latest`] kept them.
pub fn send_trail_latest<T: DeserializeOwned>() -> Option<T> {
    read_sealed(
        &send_trail_latest_file()?,
        "the send trail's newest records",
    )
}

pub(super) fn alert_history_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-alert-history.json"))
}

/// Alert History for this login: the notifications raised while it was on,
/// as [`Halves::keep_whole`] kept them. It reads the disk.
pub fn alert_history<T: DeserializeOwned>() -> Option<T> {
    read_sealed(&alert_history_file()?, "the alert history")
}

/// The entries added since [`alert_history_file`] was last written.
pub(super) fn alert_history_latest_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-alert-history-latest.json"))
}

/// Alert History's newest entries, as [`Halves::keep_latest`] kept them.
pub fn alert_history_latest<T: DeserializeOwned>() -> Option<T> {
    read_sealed(
        &alert_history_latest_file()?,
        "the alert history's newest entries",
    )
}

pub(super) fn presence_lab_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-presence-lab.json"))
}

/// Backy Scanner's Presence Lab for this login, as [`Halves::keep_whole`]
/// kept it. It reads the disk, so callers read it off the async threads.
pub fn presence_lab<T: DeserializeOwned>() -> Option<T> {
    read_sealed(&presence_lab_file()?, "the presence lab")
}

/// What changed since [`presence_lab_file`] was last written.
pub(super) fn presence_lab_latest_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-presence-lab-latest.json"))
}

/// What Presence Lab changed since it was last written whole, as
/// [`Halves::keep_latest`] kept it.
pub fn presence_lab_latest<T: DeserializeOwned>() -> Option<T> {
    read_sealed(
        &presence_lab_latest_file()?,
        "the presence lab's latest changes",
    )
}

pub(super) fn badge_farm_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-badge-farm.json"))
}

/// BadgeFarmer's ledger for this login, as [`keep_badge_farm`] kept it, or
/// `Some(None)` without one; none when there may be one that can't be read
/// now, which a new one mustn't take the place of. It reads the disk, so
/// callers read it off the async threads.
pub fn read_badge_farm<T: DeserializeOwned>() -> Option<Option<T>> {
    let Some(file) = badge_farm_file() else {
        return Some(None);
    };
    if waits_for_key() {
        return None;
    }
    let read = read_sealed(&file, "BadgeFarmer's ledger");
    if read.is_none() && unread(&mine(&file)) {
        return None;
    }
    Some(read)
}

/// Keeps BadgeFarmer's ledger for this login, encrypted. Only once
/// [`read_badge_farm`] said what there was.
pub fn keep_badge_farm(ledger: &impl Serialize) {
    let Some(file) = badge_farm_file() else {
        return;
    };
    if let Err(error) = write_sealed(&file, ledger) {
        tracing::warn!(%error, "could not keep BadgeFarmer's ledger");
    }
}

pub(super) fn mutual_scanner_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-mutual-scanner.json"))
}

/// Backy Scanner's Mutual Scanner for this login, as
/// [`Halves::keep_whole`] kept it. It reads the disk, so callers read it
/// off the async threads.
pub fn mutual_scanner<T: DeserializeOwned>() -> Option<T> {
    read_sealed(&mutual_scanner_file()?, "the mutual scanner")
}

/// What changed since [`mutual_scanner_file`] was last written.
pub(super) fn mutual_scanner_latest_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-mutual-scanner-latest.json"))
}

/// What Mutual Scanner changed since it was last written whole, as
/// [`Halves::keep_latest`] kept it.
pub fn mutual_scanner_latest<T: DeserializeOwned>() -> Option<T> {
    read_sealed(
        &mutual_scanner_latest_file()?,
        "the mutual scanner's latest changes",
    )
}

pub(super) fn scheduled_messages_file() -> Option<PathBuf> {
    Some(file()?.with_file_name("discord-scheduled-messages.json"))
}

/// Scheduled Messages' queue for this login, as [`keep_scheduled_soon`]
/// kept it.
pub fn scheduled_messages<T: DeserializeOwned>() -> Option<T> {
    read_sealed(&scheduled_messages_file()?, "the scheduled messages")
}

/// Whether there's a queue to look for: a login's files are kept here. It
/// doesn't read the disk.
pub fn reads_scheduled() -> bool {
    scheduled_messages_file().is_some()
}

/// [`scheduled_messages`], none kept being an empty queue, or none when there
/// may be some that can't be read now.
pub fn read_scheduled_messages<T: DeserializeOwned + Default>() -> Option<T> {
    // Switched away from and back while it couldn't be written: what's on disk
    // is older.
    keep_unkept_scheduled(false);
    let unkept = lock(&UNKEPT);
    if let Some(unkept) = unkept.iter().find(|unkept| unkept.owner.linked()) {
        return T::deserialize(&unkept.queue).ok();
    }
    drop(unkept);
    if waits_for_key() {
        return None;
    }
    let Some(file) = scheduled_messages_file() else {
        return Some(T::default());
    };
    // Those scheduled before the queue was read, still not on disk.
    let changes = SCHEDULED_EARLY.changes_to(&file);
    if changes.is_empty() {
        let read = scheduled_messages();
        if read.is_none() && unread(&mine(&file)) {
            return None;
        }
        return Some(read.unwrap_or_default());
    }
    let read = scheduled_messages::<Vec<serde_json::Value>>();
    if read.is_none() && unread(&mine(&file)) {
        return None;
    }
    let mut queue = read.unwrap_or_default();
    for change in changes {
        change(&mut queue);
    }
    serde_json::from_value(serde_json::Value::Array(queue)).ok()
}

/// The queue's file, changed by what's scheduled before the queue could be
/// read ([`change_scheduled_soon`]).
static SCHEDULED_EARLY: Soon<Vec<serde_json::Value>> = Soon::new(
    "the scheduled messages",
    Vec::is_empty,
    false,
    NotKept::Scheduled,
);

/// Has the `messages` scheduled before this login's queue could be read, as
/// while its files have no key, join it soon: they take the place of those
/// whose `id` is one of `ids`, and the rest of the queue stays. They wait for
/// the key, a switch and BACKCORD's end as the bookmarks do. Whether a login's
/// are kept.
pub fn change_scheduled_soon(ids: Vec<u64>, messages: &[impl Serialize]) -> bool {
    let Some(file) = scheduled_messages_file() else {
        return false;
    };
    let messages = messages.iter().map(serde_json::to_value);
    let messages = match messages.collect::<serde_json::Result<Vec<_>>>() {
        Ok(messages) => messages,
        Err(error) => {
            tracing::warn!(%error, "could not keep the scheduled messages");
            return false;
        }
    };
    let change = move |queue: &mut Vec<serde_json::Value>| {
        queue.retain(|kept| !kept["id"].as_u64().is_some_and(|id| ids.contains(&id)));
        queue.extend(messages.iter().cloned());
    };
    // A whole queue still waits to be written, from before a switch away and
    // back: they join that one, which would land over them.
    let mut unkept = lock(&UNKEPT);
    if let Some(unkept) = unkept.iter_mut().find(|unkept| unkept.owner.linked())
        && let Some(queue) = unkept.queue.as_array_mut()
    {
        change(queue);
        unkept.number = next_number();
    } else {
        drop(unkept);
        return SCHEDULED_EARLY.change(file, change);
    }
    drop(unkept);
    wake_keeper();
    true
}

/// A queue of scheduled messages not written yet, and whose it is: the thread
/// of one's own files writes it, and tries again when it couldn't, and
/// BACKCORD's end does.
#[derive(Clone)]
struct Unkept {
    number: u64,
    file: PathBuf,
    owner: Owner,
    key: Key,
    /// An empty list for one whose file is to go.
    queue: serde_json::Value,
    /// The window heard that it couldn't be kept.
    told: bool,
}

/// One for each login, at most. Not held while one is written: the window's
/// thread changes them.
static UNKEPT: Mutex<Vec<Unkept>> = Mutex::new(Vec::new());

/// Held while the queues are written, so an older one never lands last. Taken
/// before [`SWAPPING`].
pub(super) static WRITING_SCHEDULED: Mutex<()> = Mutex::new(());

impl Unkept {
    fn empty(&self) -> bool {
        self.queue.as_array().is_some_and(Vec::is_empty)
    }
}

/// Whether scheduled messages wait to be written.
pub(super) fn scheduled_unkept() -> bool {
    !lock(&UNKEPT).is_empty() || SCHEDULED_EARLY.waits()
}

/// Takes back the queues that wait but those of who's `kept`.
pub(super) fn forget_scheduled(kept: impl Fn(&Owner) -> bool) {
    SCHEDULED_EARLY.forget(&kept);
    lock(&UNKEPT).retain(|unkept| kept(&unkept.owner));
}

/// Writes the scheduled messages that wait to be. One that can't be stays for
/// the next try, and the window hears of it once. The `last` time there is,
/// another BACKCORD changing the file isn't waited for ([`Soon::write`]).
pub(super) fn keep_unkept_scheduled(last: bool) {
    let _writing = lock(&WRITING_SCHEDULED);
    // Never beside a whole queue of the same login's ([`scheduled_waits`]),
    // but for one queued since these began, which is written after them.
    SCHEDULED_EARLY.write(last);
    let waiting = lock(&UNKEPT).clone();
    for unkept in waiting {
        let Unkept {
            file, queue, key, ..
        } = &unkept;
        let written = keep_for(file, queue, unkept.empty(), key, &unkept.owner);
        let mut waiting = lock(&UNKEPT);
        // Another may be in its place by now, which waits for its own turn.
        let Some(at) = waiting.iter().position(|one| one.number == unkept.number) else {
            continue;
        };
        let error = match written {
            Ok(kept) => {
                waiting.remove(at);
                drop(waiting);
                if !kept {
                    lost("the scheduled messages");
                }
                continue;
            }
            Err(error) => error,
        };
        tracing::warn!(%error, "could not keep the scheduled messages yet");
        let told = std::mem::replace(&mut waiting[at].told, true);
        drop(waiting);
        if !told {
            tell_not_kept(if unkept.empty() {
                NotKept::Unscheduled
            } else {
                NotKept::Scheduled
            });
        }
    }
}

/// Keeps Scheduled Messages' queue for this login soon, encrypted, off this
/// thread; none deletes the file. It's the login's and under the key of now,
/// however late it's written: until then what's on disk is the one before,
/// and [`read_scheduled_messages`] gives this one.
pub fn keep_scheduled_soon(queue: Option<&impl Serialize>) {
    if scheduled_waits(queue).is_some() {
        wake_keeper();
    }
}

/// A number no other queue in [`UNKEPT`] has.
fn next_number() -> u64 {
    static NUMBERS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    NUMBERS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// Puts the queue among those to write, in place of this login's before it;
/// its number. None without a login whose files are read: without its key
/// nothing was read, and "none" would delete what it kept.
fn scheduled_waits(queue: Option<&impl Serialize>) -> Option<u64> {
    let file = scheduled_messages_file()?;
    let (owner, key) = keeping()?;
    let queue = match queue {
        Some(queue) => serde_json::to_value(queue)
            .inspect_err(|error| tracing::warn!(%error, "could not keep the scheduled messages"))
            .ok()?,
        None => serde_json::Value::Array(Vec::new()),
    };
    let number = next_number();
    let mut unkept = lock(&UNKEPT);
    // It has what was scheduled before it was read, as it is by now.
    SCHEDULED_EARLY.forget(|owner| !owner.linked());
    unkept.retain(|unkept| !unkept.owner.linked());
    unkept.push(Unkept {
        number,
        file,
        owner,
        key,
        queue,
        told: false,
    });
    Some(number)
}

/// [`keep_scheduled_soon`] at once. False when it couldn't be written: it's
/// tried again until it is.
#[cfg(test)]
pub(super) fn keep_scheduled_messages(queue: Option<&impl Serialize>) -> bool {
    let Some(number) = scheduled_waits(queue) else {
        return true;
    };
    keep_unkept_scheduled(false);
    !lock(&UNKEPT).iter().any(|unkept| unkept.number == number)
}

/// Who has the scheduled messages of an account ([`hold_scheduled`]), or a
/// big deletion of its own ([`crate::wipe_queue`]).
#[derive(Debug)]
pub enum ScheduledHold {
    /// This process, until the file is dropped; none where the system
    /// can't say, and then nobody is known to have them.
    Here(Option<std::fs::File>),
    /// Another BACKCORD on this folder.
    Elsewhere,
}

/// Takes the scheduled messages of the account `user` for this process: of
/// several BACKCORDs on one folder, one keeps and sends them.
pub fn hold_scheduled(user: &str) -> ScheduledHold {
    // The account's own, as two windows may be on two accounts.
    match file()
        .map(|file| file.with_file_name(format!("discord-scheduled-{}.lock", &hash(user)[..16])))
    {
        Some(file) => hold_now(&file),
        None => ScheduledHold::Here(None),
    }
}

/// Takes the lock `file` for this process if no other BACKCORD has it.
pub(crate) fn hold_now(file: &Path) -> ScheduledHold {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let Ok(lock) = open_in_folder(&options, file) else {
        return ScheduledHold::Here(None);
    };
    match lock.try_lock() {
        Ok(()) => ScheduledHold::Here(Some(lock)),
        Err(std::fs::TryLockError::WouldBlock) => ScheduledHold::Elsewhere,
        Err(std::fs::TryLockError::Error(error)) => {
            tracing::warn!(%error, "could not tell whether another BACKCORD has a file");
            ScheduledHold::Here(None)
        }
    }
}

/// Keeps a file of a message Message Logger logged, encrypted, as `name`
/// (digits and `-` alone) in its folder, or, where another account kept its
/// own of the same message, with a number after it; the name it was kept as.
pub fn keep_logged_file(name: &str, data: &[u8]) -> Option<String> {
    /// The most names tried: one for each account here that logged it.
    const NAMES: usize = 100;
    let folder = message_log_folder().filter(|_| logged_name(name) && keeps_files())?;
    let name = std::iter::once(name.to_owned())
        .chain((1..NAMES).map(|more| format!("{name}-{more}")))
        .find(|name| {
            let file = folder.join(name);
            !file.exists() || this_logins(&file)
        })?;
    let kept = write_sealed_with(&folder.join(&name), false, |sealing| {
        sealing.write_all(data)?;
        Ok(())
    });
    if let Err(error) = kept {
        tracing::warn!(%error, "could not keep a logged message's file");
        return None;
    }
    Some(name)
}

/// A file [`keep_logged_file`] kept, as it was.
pub fn logged_file(name: &str) -> Option<Vec<u8>> {
    let folder = message_log_folder().filter(|_| logged_name(name))?;
    let mut data = Vec::new();
    open_sealed(&folder.join(name))
        .ok()?
        .read_to_end(&mut data)
        .ok()?;
    Some(data)
}

/// The first `most` bytes of a file [`keep_logged_file`] kept.
pub(super) fn logged_file_start(name: &str, most: usize) -> Option<Vec<u8>> {
    let folder = message_log_folder().filter(|_| logged_name(name))?;
    let mut data = Vec::new();
    open_sealed(&folder.join(name))
        .ok()?
        .take(most as u64)
        .read_to_end(&mut data)
        .ok()?;
    Some(data)
}

/// The names of the logged files written less than `within` ago, whoever's:
/// another BACKCORD on this folder may not have named them in the log yet.
pub fn new_logged_files(within: Duration) -> Vec<String> {
    let Some(folder) = message_log_folder().filter(|_| keeps_files()) else {
        return Vec::new();
    };
    std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| {
            let written = entry.metadata().and_then(|kept| kept.modified());
            written.is_ok_and(|at| at.elapsed().is_ok_and(|age| age < within))
        })
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect()
}

/// A name [`keep_logged_file`] gives: no path in it.
fn logged_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b'-')
}

/// Whether `file` is sealed as the linked login's. One that can't be read
/// now isn't known to be.
fn this_logins(file: &Path) -> bool {
    current_login().is_some_and(|login| sealed::owner(file).is_ok_and(|owner| owner == login))
}

/// Deletes this login's logged files not named in `kept`, then the oldest
/// until those left take at most `size` bytes; the names of those left, or
/// none when that can't be told now. One that can't be read now, as while an
/// antivirus holds it, is left, or its entry would forget it and the next
/// look delete it. Those `waiting` neither go nor count: the log on disk still
/// names them.
pub fn retain_logged_files(
    kept: &std::collections::HashSet<String>,
    waiting: &std::collections::HashSet<String>,
    size: u64,
) -> Option<Vec<String>> {
    let folder = message_log_folder().filter(|_| keeps_files())?;
    let entries = match std::fs::read_dir(&folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Some(vec![]),
        Err(error) => {
            tracing::warn!(%error, "could not look at the logged messages' files");
            return None;
        }
    };
    let login = current_login()?;
    let mut held = Vec::new();
    let mut left = Vec::new();
    for entry in entries {
        // The rest of the folder isn't known.
        let entry = entry.ok()?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if waiting.contains(&name) {
            continue;
        }
        let path = entry.path();
        match sealed::owner(&path) {
            Ok(owner) if owner == login => {}
            Err(error) if passing(&error) => {
                if kept.contains(&name) {
                    held.push(name);
                }
                continue;
            }
            // Another account's, kept with its log until it's switched back
            // to, or damaged.
            _ => continue,
        }
        if !kept.contains(&name) {
            let _ = std::fs::remove_file(&path);
            continue;
        }
        match entry
            .metadata()
            .and_then(|metadata| Ok((metadata.modified()?, metadata.len())))
        {
            Ok((modified, length)) => left.push((modified, length, name, path)),
            Err(_) => held.push(name),
        }
    }
    let mut total: u64 = left.iter().map(|(_, length, ..)| length).sum();
    left.sort();
    let mut at = 0;
    while total > size && at < left.len() {
        if std::fs::remove_file(&left[at].3).is_ok() {
            total -= left[at].1;
        }
        at += 1;
    }
    left.drain(..at);
    let left = left.into_iter().map(|(_, _, name, _)| name);
    Some(left.chain(held).collect())
}

/// Empties Message Logger's log for this login, and deletes what waits to go
/// back into it ([`take_back`]) and its files: the person emptied it. Whether an
/// empty one is in its place: with none there, another window on this log
/// writes its own whole again, what was cleared with it. One that couldn't be
/// written over is deleted.
pub fn clear_message_log() -> bool {
    if !keeps_files() {
        return false;
    }
    let emptied = keep_message_log(Some(&[(); 0]));
    {
        let _swapping = lock(&SWAPPING);
        let latest = message_log_latest_file().map(|file| (file, true));
        let whole = message_log_file().map(|file| (file, !emptied));
        for (file, gone) in [whole, latest].into_iter().flatten() {
            let kept = gone.then(|| mine(&file));
            for kept in beside(&file).into_iter().chain(kept) {
                if this_logins(&kept) {
                    delete_kept(&kept);
                    lock(&UNREAD).remove(&kept);
                }
            }
        }
    }
    let none = std::collections::HashSet::new();
    retain_logged_files(&none, &none, 0);
    emptied
}

/// The login linked as something is taken to be written, and the key of its
/// files: it's written among them however late, whoever is linked by then.
/// Not `Debug`, for the key.
#[derive(Clone)]
pub struct FilesOf {
    pub(super) owner: Owner,
    pub(super) key: Key,
}

impl FilesOf {
    /// The login now; none while its files aren't kept.
    pub fn now() -> Option<Self> {
        file()?;
        let (owner, key) = keeping()?;
        Some(Self { owner, key })
    }

    /// Whether both are the same login's files.
    pub fn same_login(&self, other: &Self) -> bool {
        self.owner.same_login(&other.owner)
    }
}

/// What's kept whole in one file and, as it changes, only what changed since
/// in another ([`keep_whole`], [`keep_latest`]). A BACKCORD before 1.9.9 knows
/// the first alone, so the changes go into it as BACKCORD closes or leaves the
/// account, and at the next start when it couldn't.
#[derive(Clone, Copy, Debug)]
pub enum Halves {
    MessageLog,
    SendTrail,
    AlertHistory,
    PresenceLab,
    MutualScanner,
}

impl Halves {
    /// The whole one's file and the changes'.
    fn files(self) -> Option<[PathBuf; 2]> {
        let (whole, latest) = match self {
            Self::MessageLog => (message_log_file(), message_log_latest_file()),
            Self::SendTrail => (send_trail_file(), send_trail_latest_file()),
            Self::AlertHistory => (alert_history_file(), alert_history_latest_file()),
            Self::PresenceLab => (presence_lab_file(), presence_lab_latest_file()),
            Self::MutualScanner => (mutual_scanner_file(), mutual_scanner_latest_file()),
        };
        Some([whole?, latest?])
    }

    /// What the log calls it.
    fn what(self) -> &'static str {
        match self {
            Self::MessageLog => "the message log",
            Self::SendTrail => "the send trail",
            Self::AlertHistory => "the alert history",
            Self::PresenceLab => "the presence lab",
            Self::MutualScanner => "the mutual scanner",
        }
    }

    /// Keeps the `whole` one of the login `of`, encrypted, and deletes its
    /// changes kept apart, which it has. Whether there's no more to do: nothing
    /// is written of a login signed out of.
    pub fn keep_whole(self, whole: &impl Serialize, of: &FilesOf) -> bool {
        let Some([file, latest]) = self.files() else {
            return false;
        };
        if let Err(error) = keep_for(&file, whole, false, &of.key, &of.owner) {
            tracing::warn!(%error, "could not keep {}", self.what());
            return false;
        }
        // Only now, so a crash in between loses none: what reads them tells
        // what is in both.
        delete_for(&latest, &of.owner);
        true
    }

    /// Keeps the changes of the login `of` since its whole one was last
    /// written, encrypted; none deletes them. Whether there's no more to do,
    /// as [`Self::keep_whole`] says it.
    pub fn keep_latest(self, latest: Option<&impl Serialize>, of: &FilesOf) -> bool {
        let Some([_, file]) = self.files() else {
            return false;
        };
        let Some(latest) = latest else {
            delete_for(&file, &of.owner);
            return true;
        };
        if let Err(error) = keep_for(&file, latest, false, &of.key, &of.owner) {
            tracing::warn!(%error, "could not keep {}'s latest changes", self.what());
            return false;
        }
        true
    }

    /// Deletes both of the login `of`, as the person empties it.
    pub fn delete(self, of: &FilesOf) {
        let Some([whole, latest]) = self.files() else {
            return;
        };
        delete_for(&latest, &of.owner);
        delete_for(&whole, &of.owner);
    }

    /// Whether all this login kept in them is there as they were read, the
    /// whole one and the changes, each of which gave something or not
    /// (`read`): not when one is there and didn't read, whatever the reason,
    /// nor while part waits beside to go back in ([`take_back`]).
    pub fn all_read(self, read: [bool; 2]) -> bool {
        self.files().is_none_or(|files| {
            files.into_iter().zip(read).all(|(file, read)| {
                let kept = mine(&file);
                let known = read
                    || match sealed::owner(&kept) {
                        Ok(owner) => current_login().is_some_and(|login| login != owner),
                        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
                    };
                known && !unread(&kept) && !beside(&file).iter().any(|waiting| this_logins(waiting))
            })
        })
    }

    /// Whether the whole one was written after the changes, which go as it's
    /// written: by a BACKCORD that doesn't know them, then.
    pub fn whole_is_newer(self) -> bool {
        let Some([whole, latest]) = self.files() else {
            return false;
        };
        match (printed(&mine(&whole)), printed(&mine(&latest))) {
            (Some((whole, _)), Some((latest, _))) => whole > latest,
            _ => false,
        }
    }
}
