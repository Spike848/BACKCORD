//! The files BACKCORD keeps for itself whole, as JSON or as bytes: read once
//! or before each change, then written over. A file that's there but
//! couldn't be read is never written over, and one that doesn't read as
//! what it should is set aside as `<name>.broken`: either would lose all it
//! held at the next save.

use std::{
    collections::BTreeSet,
    io,
    path::{Path, PathBuf},
    sync::{
        Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

type Tell = Box<dyn Fn() + Send>;

/// Tells of the full disk the data folder is on, once in a run: each file
/// that finds no room after the first says nothing new.
struct Full {
    told: AtomicBool,
    /// The data folder, and whom to tell.
    tell: Mutex<Option<(PathBuf, Tell)>>,
}

impl Full {
    const fn new() -> Self {
        Self {
            told: AtomicBool::new(false),
            tell: Mutex::new(None),
        }
    }

    /// Tells of it, unless it was told already, or `path` isn't in the data
    /// folder: a USB stick picked for an export is another disk, whose error
    /// the export says. Nobody to tell yet, the next time does.
    fn found(&self, path: &Path) {
        let tell = self.tell.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((folder, tell)) = &*tell
            && path.starts_with(folder)
            && !self.told.swap(true, Ordering::Relaxed)
        {
            tell();
        }
    }
}

static FULL: Full = Full::new();

/// Has `tell` hear, once in this run, that a file of the data folder `root`
/// found no room on the disk, from whichever thread wrote it.
pub fn on_full(root: &Path, tell: impl Fn() + Send + 'static) {
    let told = (root.to_owned(), Box::new(tell) as Tell);
    *FULL.tell.lock().unwrap_or_else(PoisonError::into_inner) = Some(told);
}

fn no_room(kind: io::ErrorKind) -> bool {
    matches!(
        kind,
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded
    )
}

/// Whether `error` is, or comes from, a disk without room.
pub fn is_full(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        let of_io = cause.downcast_ref::<io::Error>().map(io::Error::kind);
        let of_json = || {
            cause
                .downcast_ref::<serde_json::Error>()
                .and_then(serde_json::Error::io_error_kind)
        };
        of_io.or_else(of_json).is_some_and(no_room)
    })
}

/// Tells of the disk if it's what `error`, of writing `path`, is about, and
/// `path` is in the data folder.
pub fn note(path: &Path, error: &io::Error) {
    if no_room(error.kind()) {
        FULL.found(path);
    }
}

/// [`note`] of an error with others around it.
pub(crate) fn note_any(path: &Path, error: &anyhow::Error) {
    if is_full(error) {
        FULL.found(path);
    }
}

/// Whether the disk `path` is on isn't there now, as a USB one pulled out:
/// what's kept there is out of reach, not gone. Only Windows' drives and
/// shares can be told so.
pub fn disk_gone(path: &Path) -> bool {
    cfg!(windows)
        && path.is_absolute()
        && path.ancestors().last().is_some_and(|disk| !disk.is_dir())
}

/// The files that couldn't be read, or set aside, the last time they were
/// wanted.
static UNREAD: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

fn unread() -> MutexGuard<'static, BTreeSet<PathBuf>> {
    UNREAD.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `path` with `ending` after its whole name.
fn beside(path: &Path, ending: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(ending);
    name.into()
}

/// What `path` holds; none without the file. Another program, as an
/// antivirus, may hold it for a moment: it's tried twice more before that's
/// an error, and then nothing is written over it until it reads.
pub fn bytes(path: &Path) -> io::Result<Option<Vec<u8>>> {
    // Not on the disk yet ([`write_soon`]): this is what it will hold.
    if let Some(waiting) = crate::cache::waiting_own(path) {
        return Ok(Some(waiting));
    }
    let mut waits = [50, 150].into_iter().map(Duration::from_millis);
    let read = loop {
        match std::fs::read(path) {
            Ok(bytes) => break Ok(Some(bytes)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                break if disk_gone(path) {
                    Err(error)
                } else {
                    Ok(None)
                };
            }
            Err(error) => match waits.next() {
                Some(wait) => std::thread::sleep(wait),
                None => break Err(error),
            },
        }
    };
    if read.is_ok() {
        unread().remove(path);
    } else {
        unread().insert(path.to_owned());
    }
    read
}

/// `path`'s JSON: the default without the file, or with a broken one, which
/// is set aside. An error when it couldn't be read, or set aside.
pub fn try_read<T: serde::de::DeserializeOwned + Default>(path: &Path) -> io::Result<T> {
    let Some(bytes) = bytes(path)? else {
        return Ok(T::default());
    };
    match serde_json::from_slice(&bytes) {
        Ok(kept) => Ok(kept),
        Err(error) => {
            let file = path.display();
            tracing::warn!(%error, %file, "a kept file is broken; it's set aside");
            if let Err(error) = std::fs::rename(path, beside(path, ".broken")) {
                unread().insert(path.to_owned());
                return Err(error);
            }
            Ok(T::default())
        }
    }
}

/// As [`try_read`], the default too when it couldn't be read: [`write`]
/// then leaves the file as it is.
pub fn read<T: serde::de::DeserializeOwned + Default>(path: &Path) -> T {
    try_read(path).unwrap_or_else(|error| {
        let file = path.display();
        tracing::warn!(%error, %file, "a kept file can't be read; it stays as it is");
        T::default()
    })
}

/// An error while `path` is a file that couldn't be read: writing over it
/// would lose what it holds.
pub fn may_write(path: &Path) -> io::Result<()> {
    if unread().contains(path) {
        return Err(io::Error::other(
            "the one kept couldn't be read, so it stays",
        ));
    }
    Ok(())
}

/// Writes `bytes` as `path`, beside it and then over it, so a crash or a
/// full disk midway leaves the old one whole; but not over one that
/// couldn't be read.
pub fn write(path: &Path, bytes: impl AsRef<[u8]>) -> io::Result<()> {
    may_write(path)?;
    crate::cache::forget_own(path);
    replace(path, bytes)
}

/// [`write`] on a thread of its own, for the window's: a disk that's slow, or
/// asleep, holds nothing up. Of several waiting for one file the last is
/// written, [`bytes`] gives what waits, one that couldn't be written is tried
/// again, and BACKCORD's end writes it first.
pub fn write_soon(path: &Path, bytes: Vec<u8>) -> io::Result<()> {
    may_write(path)?;
    crate::cache::keep_own(path, bytes);
    Ok(())
}

/// Writes `bytes` as `path` whole or not at all: beside it, then over it. One
/// that can't be written leaves what was there, and nothing beside it, which
/// would take room from a full disk.
pub fn replace(path: &Path, bytes: impl AsRef<[u8]>) -> io::Result<()> {
    replace_with(path, |file| io::Write::write_all(file, bytes.as_ref()))
}

/// [`replace`], with what `fill` writes in the file.
pub fn replace_with(
    path: &Path,
    fill: impl FnOnce(&mut std::fs::File) -> io::Result<()>,
) -> io::Result<()> {
    let fresh = beside(path, ".tmp");
    // Closed before it's renamed or deleted, which Windows asks for.
    let written = std::fs::File::create(&fresh)
        // On the disk before it takes the old one's place: a power cut right
        // after could leave it empty.
        .and_then(|mut file| fill(&mut file).and_then(|()| file.sync_all()))
        .and_then(|()| std::fs::rename(&fresh, path));
    if let Err(error) = &written {
        let _ = std::fs::remove_file(&fresh);
        note(path, error);
    }
    written
}

/// Takes the lock `file` for this BACKCORD, waiting at most `wait` for another
/// on the folder that has it, until what it returns is dropped: for a file
/// read, changed and written by several.
pub fn hold(file: &Path, wait: Duration) -> Result<std::fs::File, std::fs::TryLockError> {
    crate::cache::hold_file(file, wait)
}

/// Deletes `path` because the person asked to, read or not.
pub fn forget(path: &Path) -> io::Result<()> {
    unread().remove(path);
    crate::cache::forget_own(path);
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Write as _, sync::Arc, sync::atomic::AtomicUsize};

    #[test]
    fn a_write_that_fails_halfway_leaves_the_old_file_and_nothing_beside_it() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("kept.json");
        replace(&file, b"the old one").unwrap();
        let failed = replace_with(&file, |fresh| {
            fresh.write_all(b"the ne")?;
            Err(io::ErrorKind::StorageFull.into())
        });
        assert_eq!(failed.unwrap_err().kind(), io::ErrorKind::StorageFull);
        assert_eq!(std::fs::read(&file).unwrap(), b"the old one");
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_place_that_refuses_the_file_leaves_nothing_beside_it() {
        let folder = tempfile::tempdir().unwrap();
        // A folder with something in it can't be replaced by a file.
        let taken = folder.path().join("taken");
        std::fs::create_dir(&taken).unwrap();
        std::fs::write(taken.join("in it"), b"").unwrap();
        assert!(replace(&taken, b"new").is_err());
        assert!(taken.join("in it").is_file());
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1);
        assert!(replace(&folder.path().join("gone").join("file"), b"new").is_err());
    }

    #[test]
    fn a_full_disk_is_told_of_once() {
        let full = Full::new();
        let data = Path::new("data");
        full.found(&data.join("kept.json"));
        let times = Arc::new(AtomicUsize::new(0));
        let count = times.clone();
        let tell: Tell = Box::new(move || {
            count.fetch_add(1, Ordering::Relaxed);
        });
        *full.tell.lock().unwrap() = Some((data.to_owned(), tell));
        // An export's stick is full: that's not BACKCORD's disk, and what's
        // said of its own is still to come.
        full.found(Path::new("stick/export.json"));
        assert_eq!(times.load(Ordering::Relaxed), 0);
        full.found(&data.join("kept.json"));
        full.found(&data.join("sounds").join("a.ogg"));
        assert_eq!(times.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn a_full_disk_is_known_under_other_errors() {
        let full = || io::Error::from(io::ErrorKind::StorageFull);
        assert!(is_full(
            &anyhow::Error::from(full()).context("could not save")
        ));
        struct NoRoom;
        impl io::Write for NoRoom {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::ErrorKind::StorageFull.into())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let written = serde_json::to_writer(NoRoom, &[1]);
        assert!(is_full(&written.unwrap_err().into()));
        assert!(!is_full(&io::Error::from(io::ErrorKind::NotFound).into()));
        assert!(!is_full(&anyhow::anyhow!("The disk is full")));
    }

    #[test]
    fn what_waits_to_be_written_reads_back_at_once() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("kept.json");
        write_soon(&file, b"[1]".to_vec()).unwrap();
        assert_eq!(read::<Vec<u32>>(&file), [1]);
        // Written at once, an older one that waited doesn't come after.
        write(&file, b"[2]").unwrap();
        assert_eq!(read::<Vec<u32>>(&file), [2]);
        forget(&file).unwrap();
        assert_eq!(read::<Vec<u32>>(&file), [0_u32; 0]);
    }

    /// The settings of a disk pulled out aren't taken for none, to be written
    /// over once it's back.
    #[cfg(windows)]
    #[test]
    fn a_disk_that_isnt_there_is_no_missing_file() {
        let here = tempfile::tempdir().unwrap();
        assert!(!disk_gone(&here.path().join("none.json")));
        let Some(gone) = ('D'..='Z')
            .map(|letter| PathBuf::from(format!("{letter}:\\")))
            .find(|disk| !disk.is_dir())
        else {
            return;
        };
        let file = gone.join("BACKCORD").join("kept.json");
        assert!(disk_gone(&file));
        assert!(bytes(&file).is_err());
        assert!(may_write(&file).is_err());
    }

    #[test]
    fn a_broken_file_is_set_aside_and_a_new_one_begins() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("kept.json");
        assert_eq!(read::<Vec<u32>>(&file), [0_u32; 0], "none yet");
        write(&file, b"[1]").unwrap();
        assert_eq!(read::<Vec<u32>>(&file), [1]);
        // Good JSON of another kind is as broken as half a file.
        for broken in [&b"[1"[..], b"{}", b""] {
            std::fs::write(&file, broken).unwrap();
            assert_eq!(read::<Vec<u32>>(&file), [0_u32; 0]);
            assert!(!file.exists());
            let aside = std::fs::read(folder.path().join("kept.json.broken")).unwrap();
            assert_eq!(aside, broken);
        }
        write(&file, b"[2]").unwrap();
        assert_eq!(read::<Vec<u32>>(&file), [2]);
        assert!(!folder.path().join("kept.json.tmp").exists());
    }

    #[test]
    fn a_file_that_couldnt_be_read_isnt_written_over_until_it_reads() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("kept.json");
        // A folder in its place is an error of the system's, not no file.
        std::fs::create_dir(&file).unwrap();
        assert!(try_read::<Vec<u32>>(&file).is_err());
        assert_eq!(read::<Vec<u32>>(&file), [0_u32; 0]);
        std::fs::remove_dir(&file).unwrap();
        std::fs::write(&file, b"[1, 2]").unwrap();
        assert!(write(&file, b"[]").is_err());
        assert_eq!(std::fs::read(&file).unwrap(), b"[1, 2]");
        // Once it reads, it's written again.
        assert_eq!(read::<Vec<u32>>(&file), [1, 2]);
        write(&file, b"[3]").unwrap();
        assert_eq!(read::<Vec<u32>>(&file), [3]);
        forget(&file).unwrap();
        forget(&file).unwrap();
        assert!(!file.exists());
    }
}
