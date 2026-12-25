//! Bytes too many to stay in memory, in a file of their own ([`Spill`]): what
//! a moving background's pictures ([`crate::boomerang`]) and a long GIF's
//! frames as drawn (the window's `pictures/tape.rs`) go to past their first
//! few. The system deletes the file as it's closed, BACKCORD's crash
//! included, and reads it back through its own cache, which it takes from as
//! soon as another program wants the memory.
//!
//! What comes from Discord is sealed ([`Spill::sealed`]), as the pictures
//! kept on disk are: with a key made for the file, which is never written.
//! It's AES-256-GCM, by the library BACKCORD's TLS uses: a GIF's frames open
//! some thirty times a second, and a processor's own AES takes a quarter of
//! the time the cache's cipher does.

use std::{
    fs::File,
    io::{Error, Read as _, Result, Seek as _, SeekFrom, Write as _},
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, Once, PoisonError},
};

use aws_lc_rs::aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey};

/// How the files begin, where they have a name.
const NAME: &str = "backcord-spill-";
/// A disk with less free than this gets no such file.
const LEAST_FREE: u64 = 2 * 1024 * 1024 * 1024;

/// Where bytes are in a [`Spill`].
#[derive(Clone, Copy, Debug)]
pub struct Place {
    at: u64,
    /// As they are in the file, sealed or not.
    length: usize,
    /// Which of the file's writes it was, which its seal goes by.
    turn: u64,
}

pub struct Spill {
    written: Mutex<Written>,
    seal: Option<LessSafeKey>,
}

struct Written {
    file: File,
    end: u64,
    turns: u64,
}

impl Spill {
    /// A file for bytes that were never a secret.
    pub fn plain() -> Result<Self> {
        Self::within(&folder(), None)
    }

    /// One nobody else can read, nor change unnoticed.
    pub fn sealed() -> Result<Self> {
        let refused = |_| Error::other("no key to seal with");
        let mut key = [0; 32];
        aws_lc_rs::rand::fill(&mut key).map_err(refused)?;
        let key = UnboundKey::new(&AES_256_GCM, &key).map_err(refused)?;
        Self::within(&folder(), Some(LessSafeKey::new(key)))
    }

    fn within(folder: &Path, seal: Option<LessSafeKey>) -> Result<Self> {
        static TIDIED: Once = Once::new();
        TIDIED.call_once(|| tidy(folder));
        if free(folder).is_some_and(|free| free < LEAST_FREE) {
            return Err(Error::other("the disk is nearly full"));
        }
        Ok(Self {
            written: Mutex::new(Written {
                file: unnamed(folder)?,
                end: 0,
                turns: 0,
            }),
            seal,
        })
    }

    fn written(&self) -> MutexGuard<'_, Written> {
        self.written.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Writes `bytes` after the others.
    pub fn write(&self, mut bytes: Vec<u8>) -> Result<Place> {
        let mut written = self.written();
        // Counted before it's written: what's written over one cut short
        // isn't sealed as that was.
        let turn = written.turns;
        written.turns += 1;
        if let Some(seal) = &self.seal {
            seal.seal_in_place_append_tag(nonce(turn), Aad::empty(), &mut bytes)
                .map_err(|_| Error::other("could not seal"))?;
        }
        let at = written.end;
        written.file.seek(SeekFrom::Start(at))?;
        written.file.write_all(&bytes)?;
        written.end += bytes.len() as u64;
        Ok(Place {
            at,
            length: bytes.len(),
            turn,
        })
    }

    /// Loses all it holds, as a disk pulled out would.
    #[cfg(any(test, feature = "test-fixtures"))]
    pub fn lose(&self) {
        if let Err(error) = self.written().file.set_len(0) {
            tracing::warn!(%error, "the file stays");
        }
    }

    /// Reads those at `place` into `bytes`, in place of what it held.
    pub fn read(&self, place: Place, bytes: &mut Vec<u8>) -> Result<()> {
        // What it held stays where it's as long, rather than being cleared
        // only to be written over. It takes no more than it must: a GIF's
        // frame is often a megabyte.
        bytes.reserve_exact(place.length.saturating_sub(bytes.len()));
        bytes.resize(place.length, 0);
        let mut written = self.written();
        written.file.seek(SeekFrom::Start(place.at))?;
        written.file.read_exact(bytes)?;
        drop(written);
        if let Some(seal) = &self.seal {
            let opened = seal
                .open_in_place(nonce(place.turn), Aad::empty(), bytes)
                .map_err(|_| Error::other("changed since it was written"))?;
            let length = opened.len();
            bytes.truncate(length);
        }
        Ok(())
    }
}

/// Each write's own, under a key of the file's own.
fn nonce(turn: u64) -> Nonce {
    let mut nonce = [0; 12];
    nonce[4..].copy_from_slice(&turn.to_le_bytes());
    Nonce::assume_unique_for_key(nonce)
}

/// Where the files go: the system's temporary folder, or on Linux the one
/// for larger files, as the first is often in memory.
fn folder() -> PathBuf {
    let large = Path::new("/var/tmp");
    if cfg!(target_os = "linux") && std::env::var_os("TMPDIR").is_none() && large.is_dir() {
        large.to_owned()
    } else {
        std::env::temp_dir()
    }
}

/// A file in `folder` that goes as it's closed. Windows keeps its bytes in
/// memory it can spare rather than write them to the disk at once.
#[cfg(windows)]
fn unnamed(folder: &Path) -> Result<File> {
    use std::os::windows::fs::OpenOptionsExt as _;
    const ATTRIBUTE_TEMPORARY: u32 = 0x100;
    const FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
    let name = format!("{NAME}{:032x}", rand::random::<u128>());
    File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .share_mode(0)
        .attributes(ATTRIBUTE_TEMPORARY)
        .custom_flags(FLAG_DELETE_ON_CLOSE)
        .open(folder.join(name))
}

#[cfg(not(windows))]
fn unnamed(folder: &Path) -> Result<File> {
    tempfile::tempfile_in(folder)
}

/// Removes the files an earlier run left in `folder`, as the computer
/// stopped at once: nothing can read them any more. Another BACKCORD's, open
/// now, stay: Windows deletes no file that's open, and elsewhere they have no
/// name.
fn tidy(folder: &Path) {
    for file in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = file.file_name();
        if name.to_str().is_some_and(|name| name.starts_with(NAME)) {
            let _ = std::fs::remove_file(file.path());
        }
    }
}

/// The bytes free on the disk `folder` is on, when the system says.
#[cfg(windows)]
fn free(folder: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt as _;
    let folder: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0;
    // SAFETY: a path that ends in a zero, and one number to fill.
    let said = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
            folder.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (said != 0).then_some(free)
}

#[cfg(target_os = "linux")]
fn free(folder: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt as _;
    let folder = std::ffi::CString::new(folder.as_os_str().as_bytes()).ok()?;
    // SAFETY: plain numbers, for which all zeros will do.
    let mut disk: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: a path that ends in a zero, and a `statvfs` to fill.
    let said = unsafe { libc::statvfs(folder.as_ptr(), &mut disk) };
    (said == 0).then(|| disk.f_bavail * disk.f_frsize)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn free(_folder: &Path) -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// All that `spill`'s file holds.
    fn whole(spill: &Spill) -> Vec<u8> {
        let mut written = spill.written();
        let mut bytes = Vec::new();
        written.file.seek(SeekFrom::Start(0)).expect("sought");
        written.file.read_to_end(&mut bytes).expect("read");
        bytes
    }

    #[test]
    fn whats_written_reads_back_from_any_place() {
        for spill in [Spill::plain(), Spill::sealed()] {
            let spill = spill.expect("a file");
            let pieces = [vec![7; 1000], Vec::new(), (0..=255).collect::<Vec<u8>>()];
            let places = pieces
                .clone()
                .map(|piece| spill.write(piece).expect("written"));
            let mut bytes = vec![1; 5];
            for at in [2, 0, 1, 0] {
                spill.read(places[at], &mut bytes).expect("read");
                assert!(bytes == pieces[at], "piece {at}");
            }
        }
    }

    /// What it's read into takes no more than the longest piece did: pieces
    /// a little longer each time don't double it.
    #[test]
    fn what_its_read_into_stays_as_small_as_it_can() {
        let spill = Spill::plain().expect("a file");
        let mut bytes = Vec::new();
        for length in [100_000, 101_000, 102_000] {
            let place = spill.write(vec![3; length]).expect("written");
            spill.read(place, &mut bytes).expect("read");
            assert!(bytes.capacity() < 110_000, "{}", bytes.capacity());
        }
    }

    /// Nothing of what's sealed is in the file, the same bytes twice don't
    /// look the same, and one changed there doesn't read.
    #[test]
    fn whats_sealed_shows_nothing_and_cant_be_changed() {
        let spill = Spill::sealed().expect("a file");
        let secret = b"what somebody sent".repeat(20);
        let first = spill.write(secret.clone()).expect("written");
        let second = spill.write(secret.clone()).expect("written");
        let kept = whole(&spill);
        assert!(!kept.windows(8).any(|part| part == &secret[..8]));
        assert!(kept[..first.length] != kept[first.length..]);
        // One in the other's place, or a byte of it changed.
        let moved = Place {
            turn: second.turn,
            ..first
        };
        let mut bytes = Vec::new();
        assert!(spill.read(moved, &mut bytes).is_err());
        {
            let mut written = spill.written();
            written.file.seek(SeekFrom::Start(3)).expect("sought");
            written.file.write_all(&[!kept[3]]).expect("written");
        }
        assert!(spill.read(first, &mut bytes).is_err());
        spill
            .read(second, &mut bytes)
            .expect("the other still reads");
        assert!(bytes == secret);
    }

    #[test]
    fn a_file_cut_short_doesnt_read() {
        let spill = Spill::plain().expect("a file");
        let place = spill.write(vec![1; 100]).expect("written");
        spill.written().file.set_len(50).expect("cut");
        assert!(spill.read(place, &mut Vec::new()).is_err());
        spill.lose();
        assert!(spill.read(place, &mut Vec::new()).is_err());
    }

    #[test]
    fn a_run_that_left_its_files_has_them_removed() {
        let folder = tempfile::tempdir().expect("a folder");
        let left = folder.path().join(format!("{NAME}1"));
        let other = folder.path().join("other");
        std::fs::write(&left, "left").expect("written");
        std::fs::write(&other, "other").expect("written");
        tidy(folder.path());
        assert!(!left.exists() && other.exists());
    }

    /// The file has no name anyone finds once it's closed, and the system
    /// says how much room there is.
    #[test]
    fn nothing_stays_of_a_file_once_its_closed() {
        let folder = tempfile::tempdir().expect("a folder");
        let mut file = unnamed(folder.path()).expect("a file");
        file.write_all(b"here").expect("written");
        drop(file);
        assert_eq!(std::fs::read_dir(folder.path()).expect("read").count(), 0);
        if cfg!(any(windows, target_os = "linux")) {
            assert!(free(folder.path()).is_some());
        }
    }
}
