//! Plain files of BACKCORD's own, written whole or not at all, with changes
//! other windows made kept.

use super::*;

/// Writes beside `file`, readable only by this user, then swaps it in, so
/// it's never seen half written.
pub(crate) fn write_bytes(file: &Path, data: &[u8]) -> anyhow::Result<()> {
    write_with(file, |writer| Ok(writer.write_all(data)?))
}

/// The files [`read_own`] couldn't read, which [`write_own`] leaves alone.
static UNREAD_OWN: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

/// What `file` holds: one of the person's own beside the cache (notes,
/// nicknames, edits), the same for every login. None without it. One the
/// system won't read, as while an antivirus holds it, is tried twice more;
/// if it still won't, [`write_own`] writes nothing over it until it reads.
/// One that isn't JSON, as each of them is, is kept under another name
/// rather than written over.
pub(crate) fn read_own(file: &Path) -> Option<Vec<u8>> {
    if let Some(waiting) = lock(&OWN_WAITING).get(file) {
        return Some(waiting.clone());
    }
    // Before the disk: one written meanwhile is there or here.
    let changes = lock(&OWN_CHANGES).get(file).cloned();
    let kept = read_own_disk(file);
    match changes {
        Some(changes) => with_changes(kept.as_deref(), &changes).or(kept),
        None => kept,
    }
}

/// [`read_own`], of what's on disk alone.
fn read_own_disk(file: &Path) -> Option<Vec<u8>> {
    let mut waits = [50, 150].into_iter().map(Duration::from_millis);
    loop {
        match std::fs::read(file) {
            Ok(data) => {
                if serde_json::from_slice::<serde::de::IgnoredAny>(&data).is_err() {
                    if !set_damaged_aside(file) {
                        lock(&UNREAD_OWN).insert(file.to_owned());
                        return None;
                    }
                    lock(&UNREAD_OWN).remove(file);
                    return None;
                }
                lock(&UNREAD_OWN).remove(file);
                return Some(data);
            }
            Err(error) if passing(&error) => {
                if let Some(wait) = waits.next() {
                    std::thread::sleep(wait);
                    continue;
                }
                let name = file.display();
                tracing::warn!(%error, file = %name, "a kept file won't read; it stays as it is");
                lock(&UNREAD_OWN).insert(file.to_owned());
                return None;
            }
            Err(_) => {
                lock(&UNREAD_OWN).remove(file);
                return None;
            }
        }
    }
}

/// Puts one's own `file`, damaged, under another name; whether it did.
pub(super) fn set_damaged_aside(file: &Path) -> bool {
    let Some(name) = file.file_name() else {
        return false;
    };
    let mut name = name.to_owned();
    name.push(format!(".unreadable-{}", now()));
    tracing::warn!(file = %file.display(), "a kept file is damaged; it's set aside");
    move_file(file, &file.with_file_name(name))
}

/// Writes `file` as [`write_bytes`] does, but not over one [`read_own`]
/// couldn't read: what it holds would be lost.
pub(crate) fn write_own(file: &Path, data: &[u8]) -> anyhow::Result<()> {
    if lock(&UNREAD_OWN).contains(file) {
        anyhow::bail!("the one kept couldn't be read, so it stays");
    }
    write_lasting(file, true, |writer| Ok(writer.write_all(data)?))
}

/// One's own files waiting to be written, each as it's to be.
static OWN_WAITING: Mutex<BTreeMap<PathBuf, Vec<u8>>> = Mutex::new(BTreeMap::new());

/// Has `file` written with `data` soon, as [`write_own`] writes it, on a
/// thread of its own: a disk busy with another program's writes takes
/// seconds to have it, and those who change these are the window's thread
/// and the session. Of several waiting for one file the last is written;
/// [`read_own`] gives what waits, and BACKCORD's end writes it first.
pub(crate) fn keep_own(file: &Path, data: Vec<u8>) {
    lock(&OWN_WAITING).insert(file.to_owned(), data);
    wake_keeper();
}

/// What waits to be written in `file`, by [`keep_own`].
pub(crate) fn waiting_own(file: &Path) -> Option<Vec<u8>> {
    lock(&OWN_WAITING).get(file).cloned()
}

/// Takes back what waits to be written in `file`, which is about to be written
/// or deleted: none lands after this returns. One being written stays among
/// those waiting till it's done, so with none there's nobody to wait for.
pub(crate) fn forget_own(file: &Path) {
    if !lock(&OWN_WAITING).contains_key(file) {
        return;
    }
    let _writing = lock(&WRITING_WAITING);
    lock(&OWN_WAITING).remove(file);
}

/// How long until changes to one's own files that couldn't be written are
/// tried again: twice as long after each try, up to the longest, as a folder
/// that can't be written to may stay so all day.
const OWN_AGAIN: Duration = Duration::from_secs(5);
const OWN_AGAIN_MOST: Duration = Duration::from_secs(60);

/// Has the thread that writes one's own files write those waiting.
pub(super) fn wake_keeper() {
    static KEEPER: std::sync::OnceLock<std::sync::mpsc::Sender<()>> = std::sync::OnceLock::new();
    let keeper = KEEPER.get_or_init(|| {
        let (sender, asked) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("backcord-own".into())
            .spawn(move || {
                let mut again = OWN_AGAIN;
                loop {
                    let idle = lock(&OWN_CHANGES).is_empty()
                        && lock(&OWN_WAITING).is_empty()
                        && !kept_soon_waits();
                    let asked_to = if idle {
                        again = OWN_AGAIN;
                        asked.recv().is_ok()
                    } else {
                        let wait = again;
                        again = (again * 2).min(OWN_AGAIN_MOST);
                        !matches!(
                            asked.recv_timeout(wait),
                            Err(std::sync::mpsc::RecvTimeoutError::Disconnected)
                        )
                    };
                    if !asked_to {
                        return;
                    }
                    write_waiting();
                    write_changes(false);
                }
            });
        if let Err(error) = spawned {
            tracing::warn!(%error, "no thread to keep one's own files; they're written at once");
        }
        sender
    });
    if keeper.send(()).is_err() {
        write_waiting();
        write_changes(false);
    }
}

/// Changes to one of one's own files, a JSON object: by the object in it
/// they're in (none for the file itself) and the key, what's there now, or
/// none for one taken away.
type OwnChanges = BTreeMap<(Option<&'static str>, String), Option<serde_json::Value>>;

/// The changes waiting to be written, by file.
static OWN_CHANGES: Mutex<BTreeMap<PathBuf, OwnChanges>> = Mutex::new(BTreeMap::new());

/// Has one entry of `file` changed soon, on the thread [`keep_own`] writes
/// on: `key`, in the object `part` or in the file itself, is `value` now, or
/// goes with none. The rest stays as the disk has it, which another BACKCORD
/// on this folder (a chat window) may have changed since it was read here.
pub(crate) fn change_own(
    file: &Path,
    part: Option<&'static str>,
    key: &str,
    value: Option<serde_json::Value>,
) {
    lock(&OWN_CHANGES)
        .entry(file.to_owned())
        .or_default()
        .insert((part, key.to_owned()), value);
    wake_keeper();
}

/// `data`, one's own file as it's kept (none without one), with `changes`
/// made. None when it isn't the object it should be.
fn with_changes(data: Option<&[u8]>, changes: &OwnChanges) -> Option<Vec<u8>> {
    use serde_json::{Map, Value};
    let mut kept: Map<String, Value> = match data {
        Some(data) => serde_json::from_slice(data).ok()?,
        None => Map::new(),
    };
    for ((part, key), value) in changes {
        let entries = match part {
            None => &mut kept,
            Some(part) => kept
                .entry(*part)
                .or_insert_with(|| Value::Object(Map::new()))
                .as_object_mut()?,
        };
        match value {
            Some(value) => {
                entries.insert(key.clone(), value.clone());
            }
            None => {
                entries.remove(key);
            }
        }
    }
    serde_json::to_vec_pretty(&kept).ok()
}

/// Writes every change [`change_own`] was given that isn't written yet. One
/// that can't be stays for the next try; the `last`, as BACKCORD ends, is
/// written without waiting further for another BACKCORD.
pub(crate) fn write_changes(last: bool) {
    /// Held by the one writing, so an older one never lands last.
    static WRITING: Mutex<()> = Mutex::new(());
    let _writing = lock(&WRITING);
    let waiting = lock(&OWN_CHANGES).clone();
    for (file, changes) in waiting {
        if let Err(error) = write_changed(&file, &changes, last) {
            tracing::warn!(%error, file = %file.display(), "could not change one's own file yet");
            continue;
        }
        // One that came meanwhile waits for its own turn.
        let mut waiting = lock(&OWN_CHANGES);
        if let Some(left) = waiting.get_mut(&file) {
            left.retain(|key, value| changes.get(key) != Some(&*value));
            if left.is_empty() {
                waiting.remove(&file);
            }
        }
    }
}

/// Makes `changes` in `file` as it's on disk now, with no other BACKCORD on
/// this folder changing it in between.
fn write_changed(file: &Path, changes: &OwnChanges, last: bool) -> anyhow::Result<()> {
    let held = hold_file(&file.with_file_name("own-files.lock"), DRAFTS_WAIT);
    // A folder that can't be locked is written all the same.
    if !last && matches!(held, Err(std::fs::TryLockError::WouldBlock)) {
        anyhow::bail!("another BACKCORD is changing one");
    }
    let kept = read_own_disk(file);
    let unread = || anyhow::anyhow!("the one kept couldn't be read, so it stays");
    if lock(&UNREAD_OWN).contains(file) {
        return Err(unread());
    }
    let data = match with_changes(kept.as_deref(), changes) {
        Some(data) => data,
        // JSON, but not what's kept there.
        None if set_damaged_aside(file) => with_changes(None, changes).ok_or_else(unread)?,
        None => return Err(unread()),
    };
    write_own(file, &data)
}

/// One of one's own files as it was last read again, by its time and size,
/// to take in what another BACKCORD on this folder changed.
pub(crate) struct OwnSeen(Mutex<Option<(Option<std::time::SystemTime>, u64)>>);

impl OwnSeen {
    pub(crate) const fn new() -> Self {
        Self(Mutex::new(None))
    }

    /// Puts in `held` what `file` keeps now, as `parse` reads it given what's
    /// held, if the file changed since the last time; whether that's
    /// something else. What was never read stays so until it's asked for,
    /// and a file that can't be read now is no news. It reads the disk.
    pub(crate) fn follow<T: PartialEq>(
        &self,
        file: &Path,
        held: &RwLock<Option<T>>,
        parse: impl FnOnce(&[u8], &T) -> Option<T>,
    ) -> bool {
        let look = || {
            let found = std::fs::metadata(file).ok()?;
            Some((found.modified().ok(), found.len()))
        };
        let stamp = look();
        if stamp.is_none() || *lock(&self.0) == stamp {
            return false;
        }
        // Read before it's held: the window draws from what's held, and a
        // busy disk takes its time.
        let Ok(data) = std::fs::read(file) else {
            return false;
        };
        let mut held = held
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(before) = held.as_ref() else {
            return false;
        };
        // A change made here meanwhile waits among these, or was written
        // since, and the file is read again the next time.
        let changes = lock(&OWN_CHANGES).get(file).cloned().unwrap_or_default();
        if look() != stamp {
            return false;
        }
        let read = with_changes(Some(&data), &changes).and_then(|data| parse(&data, before));
        let Some(now) = read else {
            return false;
        };
        *lock(&self.0) = stamp;
        if now == *before {
            return false;
        }
        *held = Some(now);
        true
    }
}

/// Held by the one writing what waits, so an older one never lands last.
static WRITING_WAITING: Mutex<()> = Mutex::new(());

/// Writes every file [`keep_own`] was given that isn't written yet, and what
/// one login keeps soon ([`write_kept_soon`]). One that can't be stays for the
/// next try.
pub(super) fn write_waiting() {
    write_waiting_as(false);
}

/// [`write_waiting`], the `last` time as BACKCORD ends or not.
pub(super) fn write_waiting_as(last: bool) {
    let _writing = lock(&WRITING_WAITING);
    write_kept_soon(last);
    let waiting = lock(&OWN_WAITING).clone();
    for (file, data) in waiting {
        if let Err(error) = write_own(&file, &data) {
            tracing::warn!(%error, file = %file.display(), "could not keep one's own file");
            // A full disk may have room later. Over one that couldn't be read
            // it's never written, and what's there is wanted again.
            if !lock(&UNREAD_OWN).contains(&file) {
                continue;
            }
        }
        // One that came meanwhile waits for its own turn.
        let mut waiting = lock(&OWN_WAITING);
        if waiting.get(&file) == Some(&data) {
            waiting.remove(&file);
        }
    }
}

/// Writes what `fill` puts in the writer as [`write_bytes`] does.
pub(super) fn write_with(
    file: &Path,
    fill: impl FnOnce(&mut std::io::BufWriter<std::fs::File>) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    write_lasting(file, false, fill)
}

/// [`write_with`]; a `lasting` one waits for the disk to have it before it
/// takes the last one's place, which a power cut otherwise leaves empty.
pub(super) fn write_lasting(
    file: &Path,
    lasting: bool,
    fill: impl FnOnce(&mut std::io::BufWriter<std::fs::File>) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let written = write_partial(file, lasting, fill)?;
    Ok(std::fs::rename(&written.0, file)?)
}

/// What's written of a file, beside it. Dropped before it takes the file's
/// place, it's deleted: its name is its write's alone, so nothing else would.
pub(super) struct Partial(pub(super) PathBuf);

impl Drop for Partial {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Writes what `fill` puts in the writer beside `file`, for [`write_lasting`].
pub(super) fn write_partial(
    file: &Path,
    lasting: bool,
    fill: impl FnOnce(&mut std::io::BufWriter<std::fs::File>) -> anyhow::Result<()>,
) -> anyhow::Result<Partial> {
    // Each write its own: two saves at once (the account's, by the service
    // ending and the one starting after Switch Accounts) took each other's.
    static WRITES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let write = WRITES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let partial = file.with_extension(format!("partial-{}-{write}", std::process::id()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let opened =
        open_in_folder(&options, &partial).inspect_err(|error| crate::kept_file::note(file, error));
    let mut writer = std::io::BufWriter::new(opened?);
    let partial = Partial(partial);
    let filled = fill(&mut writer).and_then(|()| {
        writer.flush()?;
        if lasting {
            writer.get_ref().sync_all()?;
        }
        Ok(())
    });
    // Closed first: Windows neither renames nor deletes an open file.
    drop(writer);
    if let Err(error) = &filled {
        crate::kept_file::note_any(file, error);
    }
    filled.map(|()| partial)
}

/// Opens `file` with `options`, making its folder first if it's gone: one
/// made at the start, or the whole data folder, can be deleted while BACKCORD
/// runs, by a cleaner, and every save after would fail.
pub(crate) fn open_in_folder(
    options: &std::fs::OpenOptions,
    file: &Path,
) -> std::io::Result<std::fs::File> {
    match options.open(file) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            if let Some(folder) = file.parent() {
                std::fs::create_dir_all(folder)?;
            }
            options.open(file)
        }
        opened => opened,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_file_kept_soon_reads_at_once_and_its_last_is_written() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("own.json");
        for step in 1..=50 {
            keep_own(&file, step.to_string().into_bytes());
        }
        assert_eq!(read_own(&file).as_deref(), Some(&b"50"[..]));
        write_waiting();
        assert_eq!(std::fs::read(&file).unwrap(), b"50");
        assert!(!lock(&OWN_WAITING).contains_key(&file), "written");
        // One that can't be written, as on a full disk, waits for room rather
        // than be lost: here a folder is in its place.
        let taken = folder.path().join("taken.json");
        std::fs::create_dir_all(taken.join("inside")).unwrap();
        keep_own(&taken, b"51".to_vec());
        write_waiting();
        assert_eq!(read_own(&taken).as_deref(), Some(&b"51"[..]));
        std::fs::remove_dir_all(&taken).unwrap();
        write_waiting();
        assert_eq!(std::fs::read(&taken).unwrap(), b"51");
    }

    /// While the disk takes its time over a write, changing a file kept and
    /// reading it wait for nothing; the last change is what's written.
    #[test]
    fn a_very_slow_disk_holds_up_nobody() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("drafts.json");
        std::fs::write(&file, b"0").unwrap();
        // Held by a write under way, for as long as the disk takes.
        let writing = lock(&WRITING_WAITING);
        let (done, waited) = std::sync::mpsc::channel();
        let theirs = file.clone();
        std::thread::spawn(move || {
            for step in 1..=50 {
                keep_own(&theirs, step.to_string().into_bytes());
            }
            done.send(read_own(&theirs)).unwrap();
        });
        let read = waited.recv_timeout(Duration::from_secs(10));
        assert_eq!(read.expect("held up").as_deref(), Some(&b"50"[..]));
        assert_eq!(std::fs::read(&file).unwrap(), b"0", "whole meanwhile");
        drop(writing);
        write_waiting();
        assert_eq!(std::fs::read(&file).unwrap(), b"50");
    }

    /// In a folder that can't be written to, what's kept stays whole, the
    /// change waits, reads back, and is written once it can be.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_read_only_folder_loses_no_draft() {
        use std::os::unix::fs::PermissionsExt as _;
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("drafts.json");
        std::fs::write(&file, b"1").unwrap();
        let mode = |mode| {
            let mode = std::fs::Permissions::from_mode(mode);
            std::fs::set_permissions(folder.path(), mode).unwrap();
        };
        mode(0o555);
        // Root writes anywhere: nothing to test as it.
        if std::fs::write(folder.path().join("probe"), "").is_err() {
            keep_own(&file, b"2".to_vec());
            write_waiting();
            assert_eq!(std::fs::read(&file).unwrap(), b"1");
            assert_eq!(read_own(&file).as_deref(), Some(&b"2"[..]));
        }
        mode(0o755);
        keep_own(&file, b"3".to_vec());
        write_waiting();
        assert_eq!(std::fs::read(&file).unwrap(), b"3");
    }

    /// A chat window and the main one each wrote their whole copy, erasing
    /// what the other had kept since.
    #[test]
    fn a_change_to_ones_own_file_keeps_what_another_window_wrote() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("edits.json");
        let read = || -> serde_json::Value {
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap()
        };
        change_own(&file, Some("servers"), "1", Some(json!({"name": "Mine"})));
        assert!(read_own(&file).is_some(), "it reads at once");
        write_changes(false);
        // Another window's, written since this one read the file.
        std::fs::write(
            &file,
            br#"{"servers": {"1": {"name": "Mine"}, "2": {"name": "Theirs"}}, "roles": {"3": {}}}"#,
        )
        .unwrap();
        change_own(&file, Some("servers"), "1", None);
        change_own(&file, Some("channels"), "4", Some(json!({"emoji": "x"})));
        write_changes(false);
        let both = json!({
            "servers": {"2": {"name": "Theirs"}},
            "channels": {"4": {"emoji": "x"}},
            "roles": {"3": {}},
        });
        assert_eq!(read(), both);
        // While another window writes one, it waits, and isn't lost.
        let held =
            hold_file(&folder.path().join("own-files.lock"), DRAFTS_WAIT).expect("nobody has it");
        change_own(&file, Some("roles"), "3", None);
        write_changes(false);
        assert_eq!(read(), both);
        drop(held);
        write_changes(false);
        assert_eq!(read()["roles"], json!({}));
        assert!(!lock(&OWN_CHANGES).contains_key(&file), "written");
        // One that won't read, here a folder in its place, isn't taken for
        // empty: the change waits until it does.
        let aside = folder.path().join("aside");
        std::fs::rename(&file, &aside).unwrap();
        std::fs::create_dir(&file).unwrap();
        change_own(&file, Some("roles"), "5", Some(json!({})));
        write_changes(true);
        // Not between the two, which would find no file.
        let held =
            hold_file(&folder.path().join("own-files.lock"), DRAFTS_WAIT).expect("nobody has it");
        std::fs::remove_dir(&file).unwrap();
        std::fs::rename(&aside, &file).unwrap();
        drop(held);
        write_changes(true);
        assert_eq!(read()["servers"], both["servers"]);
        assert_eq!(read()["roles"], json!({"5": {}}));
    }

    #[test]
    fn a_kept_file_that_wont_read_isnt_written_over() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("notes.json");
        assert_eq!(read_own(&file), None);
        write_own(&file, b"[1]").unwrap();
        assert_eq!(read_own(&file).as_deref(), Some(&b"[1]"[..]));
        // A folder in its place is an error of the system's, not no file.
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        assert_eq!(read_own(&file), None);
        std::fs::remove_dir(&file).unwrap();
        assert!(write_own(&file, b"two").is_err());
        assert!(!file.exists());
        // Once it's seen again, it's written again.
        assert_eq!(read_own(&file), None);
        write_own(&file, b"[2]").unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"[2]");
        // A damaged one, as after a power cut, is kept under another name.
        std::fs::write(&file, [0; 8]).unwrap();
        assert_eq!(read_own(&file), None);
        write_own(&file, b"[3]").unwrap();
        let kept = std::fs::read_dir(folder.path()).unwrap().flatten();
        let damaged = kept
            .filter(|entry| entry.file_name().to_string_lossy().contains(".unreadable-"))
            .count();
        assert_eq!(damaged, 1);
    }

    #[test]
    fn a_failed_write_leaves_nothing_and_an_unfinished_one_goes_later() {
        let folder = tempfile::tempdir().unwrap();
        let left = || std::fs::read_dir(folder.path()).unwrap().count();
        let file = folder.path().join("kept.json");
        write_bytes(&file, b"good").unwrap();
        assert!(write_with(&file, |_| Err(anyhow::anyhow!("no room"))).is_err());
        assert_eq!(
            (left(), std::fs::read(&file).unwrap()),
            (1, b"good".to_vec())
        );
        // Nor one that can't take its place.
        let taken = folder.path().join("taken");
        std::fs::create_dir_all(taken.join("inside")).unwrap();
        assert!(write_bytes(&taken, b"new").is_err());
        assert_eq!(left(), 2);

        let partial = folder.path().join("kept.partial-12-3");
        std::fs::write(&partial, b"half").unwrap();
        delete_partials(folder.path(), PARTIAL_AGE);
        assert!(partial.exists(), "it may still be being written");
        delete_partials(folder.path(), Duration::ZERO);
        assert!(!partial.exists() && file.exists() && taken.exists());
        assert!(!is_partial(Path::new("a.partial")) && !is_partial(Path::new("a.partial-1-x")));
    }
}
