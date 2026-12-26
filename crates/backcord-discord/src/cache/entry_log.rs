//! A log kept an entry at a time, each sealed on its own with the key the
//! other files here are ([`super::sealed`] seals whole files, which can't grow):
//! adding one writes only it, after what's there, so a write cut short loses
//! that entry alone.
//!
//! A file is [`MAGIC`] and a random id, then the entries: each its sealed
//! length, its nonce, and itself with its tag. An entry opens only in its
//! file and at its place. One that doesn't open ends what's read; nothing is
//! written after it nor over it, and the log goes on in another file beside,
//! `…-1.sealed` and on.

use std::{
    collections::HashMap,
    io::{BufReader, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};

use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{
        AeadInPlace,
        rand_core::{OsRng, RngCore},
    },
};

use super::{Key, current_key, delete_partials, hold_file, lock, open_in_folder, write_lasting};

/// How each file starts, and which version of this it is.
const MAGIC: &[u8; 4] = b"BCL1";
const ID: usize = 16;
const HEADER: usize = MAGIC.len() + ID;
const LENGTH: usize = 4;
const NONCE: usize = 24;
const TAG: usize = 16;
/// The most files one log goes on in, each after one that's damaged.
const PARTS: usize = 100;
/// How long another BACKCORD's write is waited for.
const WAIT: Duration = Duration::from_secs(1);
/// The most files whose end is remembered.
const MOST_ENDS: usize = 256;

type Id = [u8; ID];

/// A file's id, its end, and the key it was added to with.
type End = (Id, u64, LogKey);

/// The files added to in this run, each with its id, its end and the key it
/// was added to with: while it still ends there, the next entry of that key
/// goes on without reading it through.
static ENDS: Mutex<Option<HashMap<PathBuf, End>>> = Mutex::new(None);

/// The key logs are sealed with: that of the cache's other files.
#[derive(Clone, PartialEq, Eq)]
pub struct LogKey(Key);

impl From<Key> for LogKey {
    fn from(key: Key) -> Self {
        Self(key)
    }
}

impl LogKey {
    /// The linked login's, which every login here shares, so the last one is
    /// remembered once it's unlinked. None while the credential store gives
    /// none: nothing is read or kept then. It never asks the store itself.
    pub fn kept() -> Option<Self> {
        static LAST: Mutex<Option<Key>> = Mutex::new(None);
        let mut last = lock(&LAST);
        if let Some(key) = current_key() {
            *last = Some(key);
        }
        last.map(Self)
    }
}

/// `file`, then those its log goes on in.
fn parts(file: &Path) -> impl Iterator<Item = PathBuf> + use<> {
    let stem = file.with_extension("");
    std::iter::once(file.to_owned()).chain((1..PARTS).map(move |part| {
        let mut name = stem.clone().into_os_string();
        name.push(format!("-{part}.sealed"));
        name.into()
    }))
}

/// The lock `name` in the folder two above `file`, an account's; none where
/// the system can't lock.
fn held(file: &Path, name: &str) -> std::io::Result<Option<std::fs::File>> {
    let Some(folder) = file.ancestors().nth(2) else {
        return Ok(None);
    };
    match hold_file(&folder.join(name), WAIT) {
        Ok(held) => Ok(Some(held)),
        Err(std::fs::TryLockError::WouldBlock) => Err(std::io::Error::other(
            "another BACKCORD is writing the logs",
        )),
        Err(std::fs::TryLockError::Error(_)) => Ok(None),
    }
}

fn new_id() -> Id {
    let mut id = [0; ID];
    OsRng.fill_bytes(&mut id);
    id
}

/// What an entry's seal also covers: its file and its place there.
fn place(id: &Id, at: u64) -> Vec<u8> {
    [id.as_slice(), &at.to_le_bytes()].concat()
}

/// `entry` sealed, as it's written at `at` in the file `id`.
fn sealed(key: &LogKey, id: &Id, at: u64, entry: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut nonce = [0; NONCE];
    OsRng.fill_bytes(&mut nonce);
    let mut body = entry.to_vec();
    XChaCha20Poly1305::new((&key.0).into())
        .encrypt_in_place(XNonce::from_slice(&nonce), &place(id, at), &mut body)
        .map_err(|_| std::io::Error::other("could not encrypt"))?;
    let length = u32::try_from(body.len()).map_err(std::io::Error::other)?;
    Ok([length.to_le_bytes().as_slice(), &nonce, &body].concat())
}

/// Hands `each` the entries of `log`, `size` bytes long, until one doesn't
/// open: the file's id, and where the last that did ends. None when it
/// isn't such a log.
fn walk(
    log: &mut impl Read,
    size: u64,
    key: &LogKey,
    mut each: impl FnMut(&[u8]),
) -> std::io::Result<Option<(Id, u64)>> {
    let mut header = [0; HEADER];
    if size < HEADER as u64 {
        return Ok(None);
    }
    log.read_exact(&mut header)?;
    let (magic, id) = header.split_at(MAGIC.len());
    if magic != MAGIC {
        return Ok(None);
    }
    let mut file_id = [0; ID];
    file_id.copy_from_slice(id);
    let cipher = XChaCha20Poly1305::new((&key.0).into());
    let mut at = HEADER as u64;
    let mut body = Vec::new();
    while size - at >= (LENGTH + NONCE + TAG) as u64 {
        let mut length = [0; LENGTH];
        let mut nonce = [0; NONCE];
        log.read_exact(&mut length)?;
        log.read_exact(&mut nonce)?;
        let length = u64::from(u32::from_le_bytes(length));
        let end = at + (LENGTH + NONCE) as u64 + length;
        if length < TAG as u64 || end > size {
            break;
        }
        body.clear();
        log.by_ref().take(length).read_to_end(&mut body)?;
        if cipher
            .decrypt_in_place(XNonce::from_slice(&nonce), &place(&file_id, at), &mut body)
            .is_err()
        {
            break;
        }
        each(&body);
        at = end;
    }
    Ok(Some((file_id, at)))
}

/// Adds `entry` to the log `file`, in an account's folder's folder: after
/// what's there, which isn't touched.
///
/// # Errors
///
/// When it can't be written; what was there stays as it was.
pub fn append(file: &Path, key: &LogKey, entry: &[u8]) -> std::io::Result<()> {
    let _held = held(file, "append.lock")?;
    for part in parts(file) {
        if append_to(&part, key, entry)? {
            return Ok(());
        }
    }
    Err(std::io::Error::other("too many damaged logs"))
}

/// Adds `entry` to the one file `part`; whether it did: not after an entry
/// that doesn't open, one cut short or another key's.
fn append_to(part: &Path, key: &LogKey, entry: &[u8]) -> std::io::Result<bool> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut log = open_in_folder(&options, part)?;
    let size = log.metadata()?.len();
    let (id, data) = if size == 0 {
        let id = new_id();
        let entry = sealed(key, &id, HEADER as u64, entry)?;
        (id, [MAGIC.as_slice(), &id, &entry].concat())
    } else {
        let known = lock(&ENDS)
            .as_ref()
            .and_then(|ends| ends.get(part))
            .filter(|(_, end, of)| *end == size && of == key)
            .map(|(id, ..)| *id);
        let id = match known {
            Some(id) if starts_as(&mut log, &id)? => id,
            _ => {
                log.seek(SeekFrom::Start(0))?;
                match walk(&mut BufReader::new(&mut log), size, key, |_| {})? {
                    Some((id, end)) if end == size => id,
                    _ => return Ok(false),
                }
            }
        };
        (id, sealed(key, &id, size, entry)?)
    };
    log.seek(SeekFrom::Start(size))?;
    if let Err(error) = log.write_all(&data) {
        // A full disk: without the piece written, the next goes on here.
        let _ = log.set_len(size);
        crate::kept_file::note(part, &error);
        return Err(error);
    }
    let mut ends = lock(&ENDS);
    let ends = ends.get_or_insert_default();
    if ends.len() >= MOST_ENDS {
        ends.clear();
    }
    ends.insert(part.to_owned(), (id, size + data.len() as u64, key.clone()));
    Ok(true)
}

/// Whether `log` still starts as the file `id`, not one put in its place.
fn starts_as(log: &mut std::fs::File, id: &Id) -> std::io::Result<bool> {
    let mut header = [0; HEADER];
    log.read_exact(&mut header)?;
    Ok(header[..MAGIC.len()] == *MAGIC && header[MAGIC.len()..] == *id)
}

/// Hands `each` the entries of the one file `part`, in order; whether it
/// opened to its end.
///
/// # Errors
///
/// When the system won't read it.
pub fn read(part: &Path, key: &LogKey, each: impl FnMut(&[u8])) -> std::io::Result<bool> {
    let log = std::fs::File::open(part)?;
    let size = log.metadata()?.len();
    let walked = walk(&mut BufReader::new(log), size, key, each)?;
    Ok(walked.is_some_and(|(_, end)| end == size))
}

/// Whether `part` holds `entries`, all and no more.
fn holds(part: &Path, key: &LogKey, entries: &[Vec<u8>]) -> bool {
    let mut left = entries.iter();
    let mut same = true;
    let whole = read(part, key, |entry| {
        same &= left.next().is_some_and(|wanted| wanted == entry);
    });
    matches!(whole, Ok(true)) && same && left.next().is_none()
}

/// The entries of a plain log, a JSON array, each as JSON.
///
/// # Errors
///
/// When the system won't read it, or it isn't an array.
pub fn plain(file: &Path) -> std::io::Result<Vec<Vec<u8>>> {
    entries_of(&std::fs::read(file)?)
}

fn entries_of(text: &[u8]) -> std::io::Result<Vec<Vec<u8>>> {
    let entries: Vec<serde_json::Value> = serde_json::from_slice(text)?;
    Ok(entries
        .iter()
        .map(serde_json::to_vec)
        .collect::<Result<_, _>>()?)
}

/// The log a plain one is sealed as: its name with `.sealed` after it.
fn sealed_name(plain: &Path) -> PathBuf {
    let mut name = plain.as_os_str().to_owned();
    name.push(".sealed");
    name.into()
}

/// Whether `entries`, a plain log's, are sealed beside it already: BACKCORD
/// closed, or couldn't delete it, just before the plain one went.
pub fn is_sealed_already(plain: &Path, key: &LogKey, entries: &[Vec<u8>]) -> bool {
    parts(&sealed_name(plain))
        .take_while(|part| part.exists())
        .any(|part| holds(&part, key, entries))
}

/// Seals the plain log `file` beside it, and deletes it once what was written
/// is on disk for good and reads back the same.
///
/// # Errors
///
/// When any of it can't be done: the plain one stays then.
pub fn seal_plain(file: &Path, key: &LogKey) -> anyhow::Result<()> {
    let _held = held(file, "sealing.lock")?;
    if let Some(folder) = file.parent() {
        delete_partials(folder, super::PARTIAL_AGE);
    }
    let text = std::fs::read(file)?;
    let entries = entries_of(&text)?;
    if !is_sealed_already(file, key, &entries) {
        let mut free = None;
        for part in parts(&sealed_name(file)) {
            if !part.try_exists()? {
                free = Some(part);
                break;
            }
        }
        let Some(part) = free else {
            anyhow::bail!("too many sealed logs beside it");
        };
        write_lasting(&part, true, |writer| {
            let id = new_id();
            writer.write_all(MAGIC)?;
            writer.write_all(&id)?;
            let mut at = HEADER as u64;
            for entry in &entries {
                let entry = sealed(key, &id, at, entry)?;
                writer.write_all(&entry)?;
                at += entry.len() as u64;
            }
            Ok(())
        })?;
        // Its name too is on disk for good before the plain one goes.
        #[cfg(unix)]
        if let Some(folder) = part.parent() {
            std::fs::File::open(folder)?.sync_all()?;
        }
        if !holds(&part, key, &entries) {
            let _ = std::fs::remove_file(&part);
            anyhow::bail!("the sealed log doesn't read back the same");
        }
    }
    if std::fs::read(file)? != text {
        anyhow::bail!("the plain log changed meanwhile");
    }
    std::fs::remove_file(file)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(byte: u8) -> LogKey {
        LogKey::from([byte; 32])
    }

    /// The entries of `part`, and whether it opened to its end.
    fn entries(part: &Path, key: &LogKey) -> (Vec<String>, bool) {
        let mut found = Vec::new();
        let whole = read(part, key, |entry| {
            found.push(String::from_utf8(entry.to_vec()).unwrap());
        });
        (found, whole.unwrap())
    }

    /// A log's file, in an account's folder's folder.
    fn log_in(folder: &Path) -> PathBuf {
        folder.join("1").join("@gus_6").join("day.sealed")
    }

    fn forget_ends() {
        *lock(&ENDS) = None;
    }

    #[test]
    fn entries_are_added_sealed_and_only_their_key_reads_them() {
        let folder = tempfile::tempdir().unwrap();
        let log = log_in(folder.path());
        append(&log, &key(1), b"first words").unwrap();
        let before = std::fs::read(&log).unwrap();
        append(&log, &key(1), b"second words").unwrap();
        let after = std::fs::read(&log).unwrap();
        assert!(after.starts_with(&before), "what was there isn't rewritten");
        assert!(!after.windows(5).any(|window| window == b"words"));
        // As after a start, when nothing of the file is remembered.
        forget_ends();
        append(&log, &key(1), b"third").unwrap();
        let all = vec![
            "first words".to_owned(),
            "second words".to_owned(),
            "third".to_owned(),
        ];
        assert_eq!(entries(&log, &key(1)), (all.clone(), true));
        assert_eq!(entries(&log, &key(2)), (vec![], false));
        // Another key's entry goes beside, and takes nothing away, also when
        // the key changed in this run.
        append(&log, &key(2), b"other").unwrap();
        assert_eq!(entries(&log, &key(1)), (all, true));
        let beside = log.with_file_name("day-1.sealed");
        assert_eq!(entries(&beside, &key(2)), (vec!["other".to_owned()], true));
    }

    #[test]
    fn a_write_cut_short_loses_its_entry_alone() {
        let folder = tempfile::tempdir().unwrap();
        let log = log_in(folder.path());
        append(&log, &key(1), b"one").unwrap();
        let first = std::fs::metadata(&log).unwrap().len();
        append(&log, &key(1), b"two").unwrap();
        let whole = std::fs::read(&log).unwrap();
        for cut in [first as usize + 2, whole.len() - 1] {
            std::fs::write(&log, &whole[..cut]).unwrap();
            assert_eq!(entries(&log, &key(1)), (vec!["one".to_owned()], false));
        }
        // The next go on beside it, one after the other.
        append(&log, &key(1), b"three").unwrap();
        append(&log, &key(1), b"four").unwrap();
        assert_eq!(entries(&log, &key(1)).0, ["one"]);
        let beside = log.with_file_name("day-1.sealed");
        assert_eq!(
            entries(&beside, &key(1)),
            (vec!["three".to_owned(), "four".to_owned()], true)
        );
    }

    #[test]
    fn a_plain_log_goes_only_once_it_is_sealed_whole() {
        let folder = tempfile::tempdir().unwrap();
        let plain = log_in(folder.path()).with_file_name("day.json");
        std::fs::create_dir_all(plain.parent().unwrap()).unwrap();
        let text = r#"[{"a":"one"},{"a":"two","more":[1]}]"#;
        std::fs::write(&plain, text).unwrap();
        seal_plain(&plain, &key(1)).unwrap();
        assert!(!plain.exists());
        let sealed = plain.with_file_name("day.json.sealed");
        let all = vec![
            r#"{"a":"one"}"#.to_owned(),
            r#"{"a":"two","more":[1]}"#.to_owned(),
        ];
        assert_eq!(entries(&sealed, &key(1)), (all.clone(), true));

        // Closed before the plain one went: it goes, and isn't sealed twice.
        std::fs::write(&plain, text).unwrap();
        let same = super::plain(&plain).unwrap();
        assert!(is_sealed_already(&plain, &key(1), &same));
        seal_plain(&plain, &key(1)).unwrap();
        assert!(!plain.exists());
        let second = plain.with_file_name("day.json-1.sealed");
        assert!(!second.exists());

        // Another plain one of that day goes beside, over nothing.
        std::fs::write(&plain, r#"[{"a":"three"}]"#).unwrap();
        seal_plain(&plain, &key(1)).unwrap();
        assert_eq!(entries(&sealed, &key(1)), (all, true));
        assert_eq!(entries(&second, &key(1)).0, [r#"{"a":"three"}"#]);

        // One that isn't a log stays as it is.
        std::fs::write(&plain, "[{\"a\":").unwrap();
        assert!(seal_plain(&plain, &key(1)).is_err());
        assert_eq!(std::fs::read_to_string(&plain).unwrap(), "[{\"a\":");
    }
}

/// Broken data for the encrypted logs. See broken.rs.
#[cfg(test)]
mod broken_data {
    use super::*;
    use crate::broken::{MIB, throw};

    /// The entries up to the damage read, and nothing that wasn't written.
    #[test]
    fn broken_data_logs_read_up_to_the_damage() {
        let folder = tempfile::tempdir().unwrap();
        let log = folder.path().join("1").join("@gus_6").join("day.sealed");
        for entry in ["first", "second", "third"] {
            append(&log, &LogKey::from([1; 32]), entry.as_bytes()).unwrap();
        }
        let samples = vec![std::fs::read(&log).unwrap()];
        let broken = folder.path().join("broken");
        throw("entry logs", samples, 4 * MIB, move |data| {
            std::fs::write(&broken, data).unwrap();
            let mut entries = Vec::new();
            let _ = read(&broken, &LogKey::from([1; 32]), |entry| {
                entries.push(entry.to_vec());
            });
            let whole = [&b"first"[..], b"second", b"third"];
            assert!(entries.iter().zip(whole).all(|(read, whole)| read == whole));
            assert!(entries.len() <= whole.len());
            let _ = entries_of(data);
        });
    }
}
