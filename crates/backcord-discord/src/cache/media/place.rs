//! Where the kept pictures are: `discord-media/` in the data folder, or a
//! folder of their own on another disk, as Settings › Advanced moves them.
//!
//! `discord-media-place.json` ([`FILE`]) names that folder,
//! `BACKCORD-pictures-XXXXXXXX` in the one picked, and those left behind by
//! earlier moves. The folder has [`MARK`] in it: without it there (the disk
//! is out, or something else took its letter) nothing is read, written or
//! deleted there, and the pictures go in `discord-media/` until a start finds
//! it again.
//!
//! A move copies every file beside its place, checks its length, and only
//! then names the new folder: stopped at any moment, the pictures are where
//! they were. What was copied goes at the next start, as a moving picture on
//! screen may still be read from it. The previews stay encrypted.

use std::{io, sync::mpsc};

use serde::{Deserialize, Serialize};

use super::*;
use crate::cache::MEDIA;

/// Names the folder, in the data folder. A copy of the data folder leaves it
/// out (`copy_kept` in backcord-core): two would keep their pictures in one
/// place, and delete each other's.
const FILE: &str = "discord-media-place.json";
/// What says a folder is one of these.
const MARK: &str = "backcord-pictures";
const MARKED: &[u8] = b"BACKCORD keeps its pictures here.\n";
/// How such a folder's name begins.
const NAME: &str = "BACKCORD-pictures-";
/// How long a start waits for the disk to answer: one that sleeps takes
/// seconds, and the window doesn't wait for it.
const WAIT: Duration = Duration::from_millis(300);

/// [`FILE`].
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Place {
    /// The folder, when it isn't the data folder's.
    at: Option<PathBuf>,
    /// Those to delete, which a move left.
    left: Vec<PathBuf>,
}

/// The folder chosen, as the last start or move read it.
static WANTED: Mutex<Option<PathBuf>> = Mutex::new(None);
/// Held while the pictures move, or what a move left goes.
static MOVING: Mutex<()> = Mutex::new(());

/// Where the pictures are kept, for Settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Standing {
    /// In the data folder.
    Usual,
    /// In a folder of their own.
    Moved(PathBuf),
    /// In the data folder, as the one chosen isn't there now.
    Gone(PathBuf),
}

/// Why the pictures weren't moved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotMoved {
    /// The folder picked is BACKCORD's own, or in it.
    Inside,
    /// They couldn't be copied, or their place written down, for this reason.
    Copy(String),
}

impl From<io::Error> for NotMoved {
    fn from(error: io::Error) -> Self {
        Self::Copy(error.to_string())
    }
}

fn home(data: &Path) -> PathBuf {
    data.join("discord-media")
}

fn legacy(data: &Path) -> [PathBuf; 2] {
    [data.join("discord-pictures"), data.join("discord-previews")]
}

fn read(data: &Path) -> Place {
    std::fs::read(data.join(FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn write(data: &Path, place: &Place) -> Result<(), NotMoved> {
    let bytes = serde_json::to_vec(place).map_err(|error| NotMoved::Copy(error.to_string()))?;
    super::super::write_bytes(&data.join(FILE), &bytes)
        .map_err(|error| NotMoved::Copy(error.to_string()))
}

/// Whether `folder` is one a move made, and is there now.
fn is_ours(folder: &Path) -> bool {
    folder
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with(NAME))
        && folder.join(MARK).is_file()
}

/// Says again that `folder` is one of these, once it was emptied.
pub(super) fn mark(folder: &Path) {
    let ours = folder.file_name().and_then(|name| name.to_str());
    if ours.is_some_and(|name| name.starts_with(NAME)) {
        let marked = std::fs::create_dir_all(folder)
            .and_then(|()| std::fs::write(folder.join(MARK), MARKED));
        if let Err(error) = marked {
            tracing::warn!(%error, "could not mark the pictures' own folder");
        }
    }
}

/// The pictures of the data folder `data`, where they were moved to if that
/// answers in time. One that answers later takes their place then.
pub(crate) fn open(data: &Path) -> Arc<Media> {
    open_within(data, WAIT)
}

/// [`open`], waiting for as long as `wait`.
fn open_within(data: &Path, wait: Duration) -> Arc<Media> {
    let at = read(data).at;
    lock(&WANTED).clone_from(&at);
    let usual = || Media::open(home(data), legacy(data));
    let Some(at) = at else {
        return usual();
    };
    // Handed over in person, so the thread knows whether the start waited.
    let (tell, told) = mpsc::sync_channel(0);
    let (looked, kept_before) = (at.clone(), legacy(data));
    crate::threads::on_its_own("backcord-picture-place", move || {
        let there = is_ours(&looked);
        if tell.send(there).is_err() && there {
            let media = Media::open(looked, kept_before);
            media.scan();
            take_over(media);
        }
    });
    if told.recv_timeout(wait).unwrap_or(false) {
        Media::open(at, legacy(data))
    } else {
        tracing::warn!("the pictures' own folder isn't there; they're kept in the data folder");
        usual()
    }
}

/// Has `media` be where pictures are kept from now on, for the same login.
fn take_over(media: Arc<Media>) {
    let before = lock(&MEDIA).replace(media.clone());
    let login = before.and_then(|before| lock(&before.login).clone());
    if let Some(login) = login {
        media.set_login(&login);
    }
}

/// A picture couldn't be read or written in `media`: when its disk is gone,
/// the data folder has the next ones. It looks at the disk.
pub(crate) fn failed(media: &Arc<Media>) {
    let Some(data) = crate::cache::file().and_then(|file| Some(file.parent()?.to_owned())) else {
        return;
    };
    if media.root == home(&data) || is_ours(&media.root) {
        return;
    }
    let now = crate::cache::pictures::media();
    if !now.is_some_and(|now| Arc::ptr_eq(&now, media)) {
        return;
    }
    tracing::warn!("the pictures' own folder is gone; they're kept in the data folder");
    let usual = Media::open(home(&data), legacy(&data));
    usual.scan();
    take_over(usual);
}

/// Where the pictures are kept now. It doesn't read the disk.
pub fn standing() -> Standing {
    let Some(wanted) = lock(&WANTED).clone() else {
        return Standing::Usual;
    };
    match crate::cache::pictures::media() {
        Some(media) if media.root == wanted => Standing::Moved(wanted),
        _ => Standing::Gone(wanted),
    }
}

/// Moves the pictures to a folder of their own in `parent`, or back to the
/// data folder. It copies them all: never on the window's thread.
///
/// # Errors
///
/// When they can't: they're where they were then.
pub fn move_to(parent: Option<&Path>) -> Result<(), NotMoved> {
    let _moving = lock(&MOVING);
    let data = crate::cache::file().and_then(|file| Some(file.parent()?.to_owned()));
    let (Some(data), Some(media)) = (data, crate::cache::pictures::media()) else {
        return Err(NotMoved::Copy("no data folder".to_owned()));
    };
    // What a clear is deleting isn't copied.
    drop(lock(&media.clearing));
    let target = match parent {
        Some(parent) => {
            let parent = parent.canonicalize()?;
            let own = data.canonicalize()?;
            if parent.starts_with(&own) || is_ours(&parent) {
                return Err(NotMoved::Inside);
            }
            // A name of its own: another BACKCORD's may be on that disk.
            plainly(&parent).join(format!("{NAME}{:08x}", rand::random::<u32>()))
        }
        None => home(&data),
    };
    let mut place = read(&data);
    let moved = parent.is_some().then(|| target.clone());
    // One the disk was pulled out with is deleted once it's back.
    let before = std::mem::replace(&mut place.at, moved.clone());
    place.left.extend(before);
    place.left.dedup();
    if target == media.root {
        write(&data, &place)?;
        *lock(&WANTED) = None;
        return Ok(());
    }
    let part = target.with_extension("part");
    let copied = copy(&media.root, &part)
        .and_then(|()| {
            // An earlier one, from while the other folder wasn't there.
            if target.exists() {
                std::fs::remove_dir_all(&target)?;
            }
            std::fs::rename(&part, &target)
        })
        .map_err(NotMoved::from)
        .and_then(|()| write(&data, &place));
    if let Err(error) = copied {
        for folder in [&part, &target] {
            let _ = std::fs::remove_dir_all(folder);
        }
        return Err(error);
    }
    *lock(&WANTED) = moved;
    let media = Media::open(target, legacy(&data));
    media.scan();
    take_over(media);
    Ok(())
}

/// `path` without the `\\?\` Windows begins a whole one with, which people
/// are shown, and other programs don't all open. A share's stays.
fn plainly(path: &Path) -> PathBuf {
    path.to_str()
        .and_then(|path| path.strip_prefix(r"\\?\"))
        .filter(|path| !path.starts_with("UNC"))
        .map_or_else(|| path.to_owned(), PathBuf::from)
}

/// Copies the pictures under `from` to `to`, a new folder, each checked.
fn copy(from: &Path, to: &Path) -> io::Result<()> {
    if to.exists() {
        std::fs::remove_dir_all(to)?;
    }
    std::fs::create_dir_all(to)?;
    std::fs::write(to.join(MARK), MARKED)?;
    for name in ["budget", "legacy-since"] {
        copy_file(&from.join(name), &to.join(name))?;
    }
    let mut folders = vec![PathBuf::new()];
    if let Ok(accounts) = std::fs::read_dir(from.join("accounts")) {
        let names = accounts
            .filter_map(Result::ok)
            .map(|entry| entry.file_name());
        folders.extend(names.map(|name| Path::new("accounts").join(name)));
    }
    for tier in folders
        .iter()
        .flat_map(|folder| Tier::ALL.map(|tier| folder.join(tier.folder())))
    {
        let entries = match std::fs::read_dir(from.join(&tier)) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error),
        };
        std::fs::create_dir_all(to.join(&tier))?;
        for entry in entries {
            let name = entry?.file_name();
            // Not one still being written.
            if name.to_str().and_then(parse).is_some() {
                let file = tier.join(name);
                copy_file(&from.join(&file), &to.join(&file))?;
            }
        }
    }
    Ok(())
}

/// Copies one file with its time, which says when it was last shown. One
/// pruned meanwhile isn't missed.
fn copy_file(from: &Path, to: &Path) -> io::Result<()> {
    let known = match std::fs::metadata(from) {
        Ok(known) => known,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let copied = match std::fs::copy(from, to) {
        Ok(copied) => copied,
        Err(error) if error.kind() == io::ErrorKind::NotFound && !from.exists() => return Ok(()),
        Err(error) => return Err(error),
    };
    if copied != std::fs::metadata(to)?.len() {
        return Err(io::Error::other("a picture wasn't copied whole"));
    }
    if let Ok(shown) = known.modified() {
        std::fs::File::options()
            .write(true)
            .open(to)?
            .set_modified(shown)?;
    }
    Ok(())
}

/// Deletes what moves left, now that `media` has the pictures: the data
/// folder's too once they're elsewhere. One whose disk is out waits.
pub(crate) fn tidy(data: &Path, media: &Media) {
    let _moving = lock(&MOVING);
    let mut place = read(data);
    let home = home(data);
    if place.at.as_ref() == Some(&media.root) && media.root != home {
        let _ = std::fs::remove_dir_all(&home);
    }
    if place.left.is_empty() {
        return;
    }
    let at = place.at.clone();
    let had = place.left.len();
    place.left.retain(|old| {
        if Some(old) == at.as_ref() || *old == media.root {
            return false;
        }
        if is_ours(old) {
            return std::fs::remove_dir_all(old).is_err();
        }
        // Gone by hand, unless its whole disk is.
        !old.parent().is_some_and(Path::is_dir)
    });
    if place.left.len() != had
        && let Err(error) = write(data, &place)
    {
        tracing::warn!(?error, "could not write where the pictures are");
    }
}

/// Deletes the folders of its own the data folder `data` had pictures moved
/// to, as a reset empties it.
pub fn forget(data: &Path) {
    let place = read(data);
    for folder in place.left.iter().chain(&place.at) {
        if is_ours(folder) {
            let _ = std::fs::remove_dir_all(folder);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMED: &str = "00000000000000aa-64";

    fn kept(root: &Path, bytes: &[u8]) {
        let folder = root.join("small");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(NAMED), bytes).unwrap();
    }

    fn moved(folder: &Path) -> PathBuf {
        folder.join(format!("{NAME}00000001"))
    }

    #[test]
    fn a_copy_has_every_picture_whole_and_no_half_written_one() {
        let folder = tempfile::tempdir().unwrap();
        let (from, to) = (folder.path().join("from"), folder.path().join("to"));
        kept(&from, b"picture");
        std::fs::write(from.join("small").join("x.partial-1-1"), b"half").unwrap();
        std::fs::write(from.join("budget"), b"1\n").unwrap();
        let sealed = Path::new("accounts").join("abc").join("large");
        std::fs::create_dir_all(from.join(&sealed)).unwrap();
        std::fs::write(from.join(&sealed).join(NAMED), b"sealed").unwrap();
        let old = SystemTime::now() - Duration::from_secs(3 * 24 * 60 * 60);
        std::fs::File::options()
            .write(true)
            .open(from.join("small").join(NAMED))
            .unwrap()
            .set_modified(old)
            .unwrap();
        copy(&from, &to).unwrap();
        assert_eq!(
            std::fs::read(to.join("small").join(NAMED)).unwrap(),
            b"picture"
        );
        assert_eq!(
            std::fs::read(to.join(sealed).join(NAMED)).unwrap(),
            b"sealed"
        );
        assert!(to.join("budget").is_file() && to.join(MARK).is_file());
        assert!(!to.join("small").join("x.partial-1-1").exists());
        let time = std::fs::metadata(to.join("small").join(NAMED)).unwrap();
        assert_eq!(
            seconds(time.modified().unwrap()),
            seconds(old),
            "when it was shown"
        );
        assert!(from.join("small").join(NAMED).exists(), "nothing goes yet");
    }

    #[test]
    fn a_start_reads_the_folder_chosen_and_the_usual_one_without_it() {
        let folder = tempfile::tempdir().unwrap();
        let data = folder.path().join("data");
        let at = moved(folder.path());
        kept(&home(&data), b"old");
        let place = Place {
            at: Some(at.clone()),
            left: Vec::new(),
        };
        write(&data, &place).unwrap();
        // Its disk is out.
        let long = Duration::from_secs(60);
        let media = open_within(&data, long);
        assert_eq!(media.root, home(&data));
        tidy(&data, &media);
        assert!(home(&data).exists(), "in use");
        // Another folder of that name, not one of these.
        kept(&at, b"new");
        assert_eq!(open_within(&data, long).root, home(&data));
        std::fs::write(at.join(MARK), b"").unwrap();
        let media = open_within(&data, long);
        assert_eq!(media.root, at);
        // Cleared, it's still known for one of these.
        media.clear().wait();
        assert!(is_ours(&at));
        kept(&at, b"new");
        tidy(&data, &media);
        assert!(!home(&data).exists(), "copied: it goes at the next start");
        assert!(at.join("small").join(NAMED).exists());
        *lock(&WANTED) = None;
    }

    #[test]
    fn what_a_move_left_goes_unless_its_disk_is_out_or_its_not_ours() {
        let folder = tempfile::tempdir().unwrap();
        let data = folder.path().join("data");
        let old = moved(folder.path());
        kept(&old, b"old");
        std::fs::write(old.join(MARK), b"").unwrap();
        let out = moved(&folder.path().join("a disk that is out"));
        let theirs = folder.path().join("Holiday");
        kept(&theirs, b"theirs");
        std::fs::write(theirs.join(MARK), b"").unwrap();
        let place = Place {
            at: None,
            left: vec![old.clone(), out.clone(), theirs.clone()],
        };
        write(&data, &place).unwrap();
        tidy(&data, &Media::open(home(&data), legacy(&data)));
        assert!(!old.exists());
        assert!(theirs.join("small").join(NAMED).exists(), "never another's");
        assert_eq!(read(&data).left, [out]);
        forget(&data);
        assert!(theirs.exists());
    }
}
