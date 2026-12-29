//! Another BACKCORD tried in this one's place, from Settings' Updates page
//! (`backcord-iced/src/updates/other.rs`): whether the file picked is one, and,
//! once the person said yes, which version and whether it starts here. `main`
//! starts it once the window closed (`Exit::Other`), on the same data folder.
//!
//! Any file can hold the words looked for, and no release says the sums of its
//! programs where this can read them, so who made it is never known: the
//! question says so, and nothing of it runs before the yes. From the look to
//! its start it's the same file, by its SHA-256.

use std::{
    fs::File,
    io::Read,
    path::Path,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use backcord_iced::{Hold, Program, Programs};
use sha2::{Digest, Sha256};

use crate::update::{Version, go_back};

/// Words every BACKCORD with Settings Backup carries: a file without them isn't
/// asked about at all.
const MARK: &[u8] = b"This file isn't a BACKCORD settings backup.";
/// Words of one that can come back by itself.
const COMES_BACK: &[u8] = b"Starts another BACKCORD program you have in place of this one";
/// How long it may take to say its version, and to try itself out: a virus
/// scanner may read a program of hundreds of megabytes first.
const SAY_LIMIT: Duration = Duration::from_secs(30);
const TRY_LIMIT: Duration = Duration::from_secs(60);

const NOT_ONE: &str = "That file isn't a BACKCORD.";
const CHANGED: &str = "That file changed since BACKCORD looked at it, so it wasn't started.";

/// What tries another here, but for an account's own window, which isn't the
/// one whose program it is, and an AppImage, whose own path is in a mount.
pub fn programs() -> Option<Programs> {
    let own = std::env::var_os("BACKCORD_WINDOW_ACCOUNT").is_some_and(|id| !id.is_empty());
    let chat = std::env::var_os(backcord_iced::CHAT_WINDOW).is_some_and(|room| !room.is_empty());
    (!own && !chat && std::env::var_os("APPIMAGE").is_none()).then_some(Programs {
        look,
        tries,
        sum: |path| opened(path).and_then(summed).unwrap_or_default(),
        stays,
    })
}

/// Has starting at sign-in and links name this program, on `root`, where the
/// person has them on.
pub fn stays(root: &Path) {
    if crate::protocol::SUPPORTED {
        crate::protocol::refresh(root);
    }
    crate::autostart::refresh();
}

/// Opens a program's file; on Windows nobody writes, renames or deletes it while
/// it's open, though it can be read and run.
fn opened(path: &Path) -> std::io::Result<File> {
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ);
    }
    options.open(path)
}

/// The SHA-256 of the rest of `file`.
fn summed(file: File) -> std::io::Result<String> {
    let mut read = Summed::new(file);
    std::io::copy(&mut read, &mut std::io::sink())?;
    Ok(read.sum())
}

/// The SHA-256 of the file at `path`.
pub fn sum_of(path: &Path) -> std::io::Result<String> {
    opened(path).and_then(summed)
}

/// Sums what's read through it.
struct Summed<R> {
    from: R,
    hasher: Sha256,
}

impl<R> Summed<R> {
    fn new(from: R) -> Self {
        Self {
            from,
            hasher: Sha256::new(),
        }
    }

    fn sum(self) -> String {
        format!("{:x}", self.hasher.finalize())
    }
}

impl<R: Read> Read for Summed<R> {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        let read = self.from.read(into)?;
        self.hasher.update(&into[..read]);
        Ok(read)
    }
}

/// Whether `program`'s file is still what was looked at. Read again even while
/// it's held: only Windows keeps others from it.
pub fn as_looked(program: &Program) -> bool {
    sum_of(Path::new(&program.path)).is_ok_and(|sum| sum == program.sum)
}

/// What the file at `path` is, without running it, or why it isn't one to try,
/// in English: the window has the Italian.
fn look(path: &Path) -> Result<Program, String> {
    let gone = || "That file isn't there any more.".to_owned();
    // As the program itself will find its own path.
    let path = if cfg!(windows) {
        std::path::absolute(path)
    } else {
        path.canonicalize()
    }
    .map_err(|_| gone())?;
    if !path.is_file() {
        return Err(gone());
    }
    let same = |own: std::path::PathBuf| own.canonicalize().ok() == path.canonicalize().ok();
    if backcord_core::program_path().is_ok_and(same) {
        return Err("That's the BACKCORD open now.".to_owned());
    }
    let said = |error: std::io::Error| error.to_string();
    let file = opened(&path).map_err(said)?;
    let mut read = Summed::new(&file);
    let [ours, comes_back] = has(&mut read, [MARK, COMES_BACK]).map_err(said)?;
    if !ours {
        return Err(NOT_ONE.to_owned());
    }
    // It stopped at the last of the words: the sum is the whole file's.
    std::io::copy(&mut read, &mut std::io::sink()).map_err(said)?;
    let sum = read.sum();
    Ok(Program {
        path: path.to_str().ok_or_else(gone)?.to_owned(),
        said: String::new(),
        sum,
        downloaded: backcord_core::saved_files::is_marked(&path),
        unread: Vec::new(),
        comes_back,
        hold: Hold::new(file),
    })
}

/// Runs `program`, which the person said yes to, for its version and its own
/// start-up check, as an update's. One that runs out of time at the second says
/// nothing against it: the disk may be slow.
fn tries(program: &Program) -> Result<Program, String> {
    if !as_looked(program) {
        return Err(CHANGED.to_owned());
    }
    let path = Path::new(&program.path);
    let said = run(path, "--version", SAY_LIMIT).filter(|(passed, _)| *passed);
    let (said, version) = said
        .and_then(|(_, said)| version_in(&said))
        .ok_or_else(|| NOT_ONE.to_owned())?;
    if let Some((false, _)) = run(path, "--smoke-test", TRY_LIMIT) {
        let why = "That BACKCORD doesn't start on this computer, so nothing was changed.";
        return Err(why.to_owned());
    }
    Ok(Program {
        said,
        unread: go_back::unread_by(&version),
        ..program.clone()
    })
}

/// Which of `marks` are in `file`, read a part at a time.
fn has<const N: usize>(mut file: impl Read, marks: [&[u8]; N]) -> std::io::Result<[bool; N]> {
    let longest = marks.iter().map(|mark| mark.len()).max().unwrap_or(0);
    let mut found = [false; N];
    let mut part = vec![0; (1 << 20) + longest];
    // What a mark across two parts may have begun with.
    let mut held = 0;
    loop {
        let read = match file.read(&mut part[held..]) {
            Ok(0) => return Ok(found),
            Ok(read) => read,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        let end = held + read;
        for (found, mark) in found.iter_mut().zip(marks) {
            *found = *found
                || part[..end]
                    .windows(mark.len())
                    .any(|here| here[0] == mark[0] && here == mark);
        }
        if found.iter().all(|found| *found) {
            return Ok(found);
        }
        held = end.min(longest);
        part.copy_within(end - held..end, 0);
    }
}

/// Runs `program` with `argument` alone: whether it passed, and what it said.
/// One that doesn't start didn't pass; none when it's stopped after `limit`.
fn run(program: &Path, argument: &str, limit: Duration) -> Option<(bool, String)> {
    let started = Command::new(program)
        .arg(argument)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let mut child = match started {
        Ok(child) => child,
        Err(error) => {
            tracing::warn!(%error, "the BACKCORD to try didn't start");
            return Some((false, String::new()));
        }
    };
    // Read beside the wait: a full pipe would hold it up.
    let output = child.stdout.take();
    let said = std::thread::spawn(move || {
        let mut said = Vec::new();
        if let Some(output) = output {
            output.take(1 << 20).read_to_end(&mut said).ok();
        }
        String::from_utf8_lossy(&said).into_owned()
    });
    let since = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                return Some((status.success(), said.join().unwrap_or_default()));
            }
            Ok(None) if since.elapsed() < limit => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Ok(None) | Err(_) => {
                child.kill().ok();
                child.wait().ok();
                return None;
            }
        }
    }
}

/// The line of `said` that names a BACKCORD, and its version.
fn version_in(said: &str) -> Option<(String, Version)> {
    said.lines().find_map(|line| {
        let line = line.trim();
        let version = line.strip_prefix("BACKCORD ")?.split_whitespace().next()?;
        Some((line.to_owned(), Version::parse(version)?))
    })
}

/// Whether this program is one being tried on `root`: starting at sign-in and
/// links go on naming the one the person had, until they keep this one.
pub fn on_trial(root: &Path) -> bool {
    let Ok(own) = backcord_core::program_path() else {
        return false;
    };
    std::fs::read(root.join("layout.json"))
        .is_ok_and(|layout| tried_in(&layout, &own.to_string_lossy()))
}

/// Whether `layout` has `own` among the programs tried, the first of which is
/// the one the person had.
fn tried_in(layout: &[u8], own: &str) -> bool {
    #[derive(serde::Deserialize)]
    struct Tried {
        path: String,
    }
    #[derive(serde::Deserialize)]
    struct Kept {
        #[serde(default)]
        compared_programs: Vec<Tried>,
    }
    serde_json::from_slice::<Kept>(layout).is_ok_and(|kept| {
        let mut tried = kept.compared_programs.iter().skip(1);
        tried.any(|one| one.path == own)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Gives a few bytes at a time, so a mark falls across two reads.
    struct Slow<'a>(&'a [u8]);

    impl Read for Slow<'_> {
        fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
            let most = into.len().min(7);
            self.0.read(&mut into[..most])
        }
    }

    #[test]
    fn a_mark_is_found_wherever_it_falls() {
        let mut file = vec![b'T'; 100];
        file.extend(MARK);
        file.extend([0; 30]);
        let marks = [MARK, COMES_BACK];
        assert_eq!(has(Slow(&file), marks).unwrap(), [true, false]);
        assert_eq!(has(file.as_slice(), marks).unwrap(), [true, false]);
        file.extend(COMES_BACK);
        assert_eq!(has(Slow(&file), marks).unwrap(), [true, true]);
        assert_eq!(has(Slow(b"another program"), marks).unwrap(), [false; 2]);
        let mut long = vec![0; (1 << 20) + 40];
        long.extend(MARK);
        assert_eq!(has(long.as_slice(), marks).unwrap(), [true, false]);
    }

    /// Whatever has the words is taken, unrun: what it is shows in the question.
    #[test]
    fn a_file_is_looked_at_without_running_it_and_known_again() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("other.exe");
        let mut bytes = MARK.to_vec();
        bytes.extend(b" and more after it");
        std::fs::write(&file, &bytes).unwrap();
        let program = look(&file).unwrap();
        assert!(program.said.is_empty() && program.unread.is_empty());
        assert!(!program.comes_back && !program.downloaded);
        assert_eq!(program.sum, format!("{:x}", Sha256::digest(&bytes)));
        assert!(as_looked(&program));
        #[cfg(windows)]
        assert!(std::fs::write(&file, b"swapped").is_err(), "it's held");
        // Once it's let go, another file under its name isn't it.
        let known = Program {
            hold: Hold::default(),
            ..program.clone()
        };
        drop(program);
        bytes.push(b'!');
        std::fs::write(&file, &bytes).unwrap();
        assert!(!as_looked(&known));
        assert_eq!(tries(&known).unwrap_err(), CHANGED);
    }

    /// What isn't a BACKCORD is told so without being run.
    #[test]
    fn only_another_backcord_is_taken() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("other.exe");
        assert!(look(&file).is_err(), "not there");
        std::fs::write(&file, b"another program").unwrap();
        assert_eq!(look(&file).unwrap_err(), NOT_ONE);
        let own = backcord_core::program_path().unwrap();
        assert_eq!(look(&own).unwrap_err(), "That's the BACKCORD open now.");
    }

    #[test]
    fn its_version_is_read_from_what_it_says() {
        let summary = crate::build_info::current().summary();
        let (said, version) = version_in(&format!("{summary}\r\n")).unwrap();
        assert_eq!(said, summary);
        let own = crate::build_info::current();
        assert_eq!(Some(version), Version::parse(own.version()));
        assert!(version_in("another 1.0.0").is_none());
        assert!(version_in("").is_none());
    }

    #[test]
    fn only_the_ones_after_the_first_are_on_trial() {
        let layout = br#"{"zoom": 1.0, "compared_programs": [{"path": "a"}, {"path": "b"}]}"#;
        assert!(!tried_in(layout, "a"));
        assert!(tried_in(layout, "b"));
        assert!(!tried_in(layout, "c"));
        assert!(!tried_in(b"{}", "b"));
        assert!(!tried_in(b"broken", "b"));
    }
}
