//! The files BACKCORD keeps for itself whole, as JSON or as bytes: read once
//! or before each change, then written over. A file that's there but
//! couldn't be read is never written over, and one that doesn't read as
//! what it should is set aside as `<name>.broken`: either would lose all it
//! held at the next save.

use std::{
    collections::BTreeSet,
    io,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
    time::Duration,
};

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
    let mut waits = [50, 150].into_iter().map(Duration::from_millis);
    let read = loop {
        match std::fs::read(path) {
            Ok(bytes) => break Ok(Some(bytes)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => break Ok(None),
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
    let fresh = beside(path, ".tmp");
    std::fs::write(&fresh, bytes)?;
    std::fs::rename(&fresh, path)
}

/// Deletes `path` because the person asked to, read or not.
pub fn forget(path: &Path) -> io::Result<()> {
    unread().remove(path);
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
