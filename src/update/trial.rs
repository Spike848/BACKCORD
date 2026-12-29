//! An update that goes back by itself, for whoever turned it on in Settings'
//! Updates page (`update_goes_back`, off unless they did). The version that
//! updates keeps its own program beside the new one ([`keep`]) and notes its
//! SHA-256 ([`prepare`]); the new one is on trial until a start of it has drawn
//! its window and lasted [`PROVEN`]. After [`LIMIT`] starts in a row that did
//! neither that nor end as they should, the next puts the kept program back
//! ([`begin`]), once: the version left is remembered, isn't tried so again, and
//! isn't offered again by itself. The version that's back says what happened.
//!
//! Nothing is downloaded, so no signature is asked for: what goes back in is
//! the file that ran here, only if its sum is still the one noted. How far
//! back it may go is [`super::go_back::LOWEST`]'s to say. See
//! docs/packaging.md.

use std::{
    io,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use backcord_core::layout_file;

use super::{
    Version, go_back,
    install::{self, Prepared},
};

/// How many starts in a row must fail, as for Safe Mode.
const LIMIT: u32 = backcord_core::sysplus_safe::LIMIT;
/// How long a start of a new version runs before it's proven.
const PROVEN: Duration = Duration::from_secs(3 * 60);
/// How often a proven start is asked for its window, while it has none.
const LOOKS: Duration = Duration::from_secs(30);
/// What's noted, in the data folder. A file of its own, which no other
/// version need read.
const RECORD: &str = "update-trial.json";
/// The program kept, beside the one in use.
const KEPT: &str = if cfg!(windows) {
    ".backcord-before.exe"
} else {
    ".backcord-before"
};
/// The switch's key in `layout.json`.
const SWITCH: &str = "update_goes_back";

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Record {
    trial: Option<Trial>,
    /// The version last gone back from, by its tag.
    left: Option<String>,
    /// The person hasn't been told of that yet.
    tell: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Trial {
    /// The version that updated, by its tag, its program's name and SHA-256.
    from: String,
    name: String,
    sum: String,
    /// The version on trial, once it started.
    to: Option<String>,
    /// Its starts in a row that failed, the one running among them.
    failed: u32,
}

/// What a start does about the trial.
#[derive(Debug, PartialEq, Eq)]
enum Next {
    /// There's none.
    Usual,
    /// It's for another version, or may not go back: it's dropped.
    Over,
    /// This start is counted.
    Tried,
    Back,
}

impl Record {
    fn read(root: &Path) -> Option<Self> {
        serde_json::from_slice(&std::fs::read(root.join(RECORD)).ok()?).ok()
    }

    /// Keeps it, or removes the file when there's nothing to keep.
    fn write(&self, root: &Path) -> io::Result<()> {
        if *self == Self::default() {
            return gone(&root.join(RECORD));
        }
        let bytes = serde_json::to_vec(self).expect("the trial serializes");
        layout_file::write_as(root, RECORD, &bytes)
    }

    /// What the start of `current`, a version, does, no further back than
    /// `lowest`; counts it if it's on trial.
    fn next(&mut self, current: &str, lowest: Option<&str>) -> Next {
        let Some(trial) = &mut self.trial else {
            return Next::Usual;
        };
        let tag = tag(current);
        let (from, now) = (Version::parse(&trial.from), Version::parse(current));
        let earlier = matches!((&from, &now), (Some(from), Some(now)) if from < now);
        let allowed = lowest.is_none_or(|lowest| Version::parse(lowest) <= from);
        let this = trial.to.as_ref().is_none_or(|to| *to == tag);
        if !(earlier && allowed && this) || self.left.as_ref() == Some(&tag) {
            self.trial = None;
            return Next::Over;
        }
        if trial.failed >= LIMIT {
            return Next::Back;
        }
        trial.to = Some(tag);
        trial.failed += 1;
        Next::Tried
    }

    /// What to say of the version gone back from, once, as `current` starts:
    /// nothing from that version itself, nor from a newer one put in before
    /// the older one could say it, as that one isn't back.
    fn told(&mut self, current: &str) -> Option<String> {
        let told = std::mem::take(&mut self.tell);
        let left = self.left.as_ref()?;
        let back = Version::parse(current) < Version::parse(left);
        (told && back).then(|| {
            format!(
                "BACKCORD {left} didn't start as it should several times in a row, so {} is back. Your settings stay. That version isn't offered again.",
                tag(current)
            )
        })
    }
}

fn tag(version: &str) -> String {
    format!("v{version}")
}

/// Removes the file at `path`, if there's one.
fn gone(path: &Path) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Whether the person turned it on, as `root`'s settings say.
pub fn wanted(root: &Path) -> bool {
    layout_file::peek(root).is_ok_and(|layout| layout[SWITCH] == true)
}

/// Keeps `program` as it is beside itself: a second name for the same file,
/// which takes no room until the first goes, or a copy where the disk has no
/// such names.
pub fn keep(program: &Path) -> io::Result<()> {
    let kept = program.with_file_name(KEPT);
    gone(&kept)?;
    if std::fs::hard_link(program, &kept).is_ok() {
        return Ok(());
    }
    std::fs::copy(program, &kept).map(drop).inspect_err(|_| {
        let _ = std::fs::remove_file(&kept);
    })
}

/// Lets go of what [`keep`] kept beside `program`.
pub fn drop_kept(program: &Path) {
    if let Err(error) = gone(&program.with_file_name(KEPT)) {
        tracing::warn!(%error, "could not remove the program kept to go back to");
    }
}

/// An update is about to go in, over the version `left`: begins its trial if
/// it's `wanted`. None is left as an earlier version is gone back to by hand.
/// An AppImage's old program was kept before its file was replaced. A trial
/// that can't begin is no reason not to update.
pub fn prepare(root: &Path, prepared: &Prepared, left: Option<&str>, wanted: bool) {
    let (program, replaced) = match prepared {
        Prepared::Replaced(program) => (program, true),
        Prepared::Portable { program, .. } | Prepared::Installer { program, .. } => {
            (program, false)
        }
    };
    let noted = Record::read(root);
    let mut record = noted.clone().unwrap_or_default();
    record.trial = None;
    if let Some(left) = left.filter(|_| wanted) {
        let kept = if replaced { Ok(()) } else { keep(program) };
        let sum = kept.and_then(|()| crate::other_program::sum_of(&program.with_file_name(KEPT)));
        let name = program.file_name().and_then(|name| name.to_str());
        match (sum, name) {
            (Ok(sum), Some(name)) => {
                record.trial = Some(Trial {
                    from: left.to_owned(),
                    name: name.to_owned(),
                    sum,
                    ..Trial::default()
                });
            }
            (Err(error), _) => {
                tracing::warn!(%error, "could not keep this version to go back to");
            }
            (Ok(_), None) => tracing::warn!("the program's name can't be noted to go back to"),
        }
    }
    let changed = noted.is_some() || record.trial.is_some();
    if changed && let Err(error) = record.write(root) {
        tracing::warn!(%error, "could not note the update's trial");
        record.trial = None;
    }
    if record.trial.is_none() {
        drop_kept(program);
    }
}

/// Whether `root` has anything noted for a start to look at.
pub fn noted(root: &Path) -> bool {
    root.join(RECORD).is_file()
}

/// The start of a version on trial.
#[derive(Debug)]
struct Tried {
    root: PathBuf,
    program: PathBuf,
    background: bool,
}

impl Tried {
    /// Changes what's noted of the trial, if it's still on.
    fn note(&self, change: impl FnOnce(&mut Record)) {
        let Some(mut record) = Record::read(&self.root).filter(|record| record.trial.is_some())
        else {
            return;
        };
        change(&mut record);
        if let Err(error) = record.write(&self.root) {
            tracing::warn!(%error, "could not note how the update's trial goes");
        }
    }

    /// The version works: the trial ends, and the one before goes.
    fn proven(&self) {
        self.note(|record| record.trial = None);
        drop_kept(&self.program);
    }

    /// This start ended as it should. One that was to show a window and never
    /// `drew` it failed all the same.
    fn ended(&self, drew: bool) {
        if drew || self.background {
            self.count(|_| 0);
        }
    }

    /// This start says nothing of the version: it isn't counted.
    fn uncounted(&self) {
        self.count(|failed| failed.saturating_sub(1));
    }

    fn count(&self, count: impl FnOnce(u32) -> u32) {
        self.note(|record| {
            if let Some(trial) = &mut record.trial {
                trial.failed = count(trial.failed);
            }
        });
    }
}

/// This start's trial, until it's settled.
static TRIED: Mutex<Option<Tried>> = Mutex::new(None);

fn tried() -> MutexGuard<'static, Option<Tried>> {
    TRIED.lock().unwrap_or_else(PoisonError::into_inner)
}

fn drew() -> bool {
    backcord_core::backcord_discord::startup::drew()
}

/// The window ended as it should. One whose GPU failed goes on in a start on
/// the CPU (`on_the_cpu`), which is the one to count.
pub fn ended(on_the_cpu: bool) {
    if let Some(start) = tried().take() {
        if on_the_cpu {
            start.uncounted();
        } else {
            start.ended(drew());
        }
    }
}

/// Windows ends BACKCORD, as it shuts down: no failure of the version's.
#[cfg(windows)]
pub fn session_ends() {
    if let Some(start) = tried().take() {
        start.uncounted();
    }
}

/// What became of a start with something noted.
#[derive(Debug, PartialEq, Eq)]
pub enum Began {
    /// It goes on, and tells the person this, in English.
    Here(Option<String>),
    /// The version before is back and started: this one is to end.
    GoneBack,
}

/// This start of the window on `root`: counts it while its version is on
/// trial, or puts the version before back, which `start` starts, given this
/// program's path and that one's.
pub fn begin(
    root: &Path,
    background: bool,
    start: impl FnOnce(&Path, &Path) -> io::Result<()>,
) -> Began {
    let program = match own_program() {
        Ok(program) => program,
        Err(error) => {
            tracing::warn!(%error, "could not find this program to look after its update");
            return Began::Here(None);
        }
    };
    let current = crate::build_info::current();
    let (began, on_trial) = begin_as(root, &program, current.version(), go_back::LOWEST, start);
    if on_trial {
        *tried() = Some(Tried {
            root: root.to_owned(),
            program,
            background,
        });
        watch(background);
    }
    began
}

/// The file this BACKCORD is: the AppImage, not the program mounted from it.
fn own_program() -> io::Result<PathBuf> {
    let program = backcord_core::program_path()?;
    #[cfg(target_os = "linux")]
    if let Some(appimage) = crate::desktop_entry::appimage(&program) {
        return Ok(appimage);
    }
    Ok(program)
}

/// Ends the trial once this start lasted and drew its window; one in the tray
/// has none to draw. A thread of its own, only for a version on trial.
fn watch(background: bool) {
    let watching = std::thread::Builder::new()
        .name("backcord-update-trial".into())
        .spawn(move || {
            std::thread::sleep(PROVEN);
            while !background && !drew() {
                std::thread::sleep(LOOKS);
            }
            if let Some(start) = tried().take() {
                start.proven();
            }
        });
    if let Err(error) = watching {
        tracing::warn!(%error, "nothing will say the new version works");
    }
}

/// [`begin`] for the version `current` at `program`, and whether it's on trial.
fn begin_as(
    root: &Path,
    program: &Path,
    current: &str,
    lowest: Option<&str>,
    start: impl FnOnce(&Path, &Path) -> io::Result<()>,
) -> (Began, bool) {
    let Some(mut record) = Record::read(root) else {
        return (Began::Here(None), false);
    };
    let noted = record.clone();
    let mut next = record.next(current, lowest);
    // Turned off since: the version stays, whatever it does.
    if matches!(next, Next::Tried | Next::Back) && !wanted(root) {
        next = Next::Over;
    }
    match (next, record.trial.clone()) {
        (Next::Back, Some(trial)) => {
            tracing::warn!(from = current, to = %trial.from, "the new version keeps failing; going back");
            record = Record {
                trial: None,
                left: Some(tag(current)),
                tell: true,
            };
            let back = put_back(program, &trial, |named| {
                // Before that version starts, which reads both.
                if let Err(error) = record.write(root) {
                    tracing::warn!(%error, "could not note the version gone back from");
                }
                backcord_iced::left_behind(root, &tag(current));
                start(program, named)
            });
            match back {
                Ok(()) => {
                    // Its failed starts aren't the other's.
                    backcord_core::sysplus_safe::settled(root);
                    return (Began::GoneBack, false);
                }
                Err(why) => {
                    tracing::error!(%why, "could not go back; this version goes on");
                    record = Record::default();
                    drop_kept(program);
                }
            }
        }
        (Next::Over, _) => {
            record.trial = None;
            drop_kept(program);
        }
        _ => {}
    }
    let words = record.told(current);
    if record != noted
        && let Err(error) = record.write(root)
    {
        tracing::warn!(%error, "could not note the update's trial");
    }
    (Began::Here(words), record.trial.is_some())
}

/// Puts the program kept beside `program` back in its place, under the name it
/// had, and starts it: only the very file `trial` noted.
fn put_back(
    program: &Path,
    trial: &Trial,
    start: impl FnOnce(&Path) -> io::Result<()>,
) -> Result<(), String> {
    let kept = program.with_file_name(KEPT);
    let sum = crate::other_program::sum_of(&kept).map_err(|error| error.to_string())?;
    if sum != trial.sum {
        return Err("the program kept isn't the one that ran here".into());
    }
    // A name alone, and no other file's.
    let named = Some(Path::new(&trial.name))
        .filter(|name| name.file_name() == Some(name.as_os_str()))
        .map(|name| program.with_file_name(name))
        .filter(|named| !named.exists())
        .unwrap_or_else(|| program.to_path_buf());
    install::put_in_place(&kept, program, &named, start).map_err(|failed| failed.why)?;
    // Windows runs from it still: the next start removes it. An AppImage's
    // next start looks elsewhere.
    #[cfg(not(windows))]
    install::remove_aside(program);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const OLD: &[u8] = b"old program";
    const NEW: &[u8] = b"new program";

    /// A data folder with the switch on, and a program of its own.
    struct Pc {
        folder: tempfile::TempDir,
    }

    impl Pc {
        fn new(on: bool) -> Self {
            let folder = tempfile::tempdir().unwrap();
            std::fs::create_dir(folder.path().join("data")).unwrap();
            let pc = Self { folder };
            std::fs::write(
                pc.root().join("layout.json"),
                format!("{{\"{SWITCH}\": {on}}}"),
            )
            .unwrap();
            std::fs::write(pc.program("1.9.9"), OLD).unwrap();
            pc
        }

        fn root(&self) -> PathBuf {
            self.folder.path().join("data")
        }

        fn program(&self, version: &str) -> PathBuf {
            self.folder.path().join(format!("BACKCORD-{version}.exe"))
        }

        fn kept(&self) -> PathBuf {
            self.folder.path().join(KEPT)
        }

        /// 1.9.9 updates itself to `version`, as `main` does.
        fn update(&self, version: &str) {
            let new = self.folder.path().join("new.exe");
            std::fs::write(&new, NEW).unwrap();
            let (program, named) = (self.program("1.9.9"), self.program(version));
            let prepared = Prepared::Portable {
                new: new.clone(),
                program: program.clone(),
                named: named.clone(),
            };
            let root = self.root();
            prepare(&root, &prepared, Some("v1.9.9"), wanted(&root));
            install::put_in_place(&new, &program, &named, |_| Ok(())).unwrap();
        }

        /// A start of `version`, and the program started in its place.
        fn start(&self, version: &str, lowest: Option<&str>) -> (Began, bool, Option<PathBuf>) {
            let mut started = None;
            let (began, on_trial) = begin_as(
                &self.root(),
                &self.program(version),
                version,
                lowest,
                |_, named| {
                    started = Some(named.to_owned());
                    Ok(())
                },
            );
            (began, on_trial, started)
        }

        fn tried(&self, version: &str) -> Tried {
            Tried {
                root: self.root(),
                program: self.program(version),
                background: false,
            }
        }

        fn failed(&self) -> Option<u32> {
            Some(Record::read(&self.root())?.trial?.failed)
        }

        /// `version` starts and crashes as often as it may.
        fn fails(&self, version: &str) {
            for failed in 1..=LIMIT {
                assert_eq!(
                    self.start(version, None),
                    (Began::Here(None), true, None),
                    "start {failed}"
                );
                assert_eq!(self.failed(), Some(failed));
            }
        }
    }

    #[test]
    fn a_version_that_keeps_failing_gives_its_place_back_once() {
        let pc = Pc::new(true);
        pc.update("2.0.0");
        assert_eq!(std::fs::read(pc.program("2.0.0")).unwrap(), NEW);
        assert_eq!(std::fs::read(pc.kept()).unwrap(), OLD);
        pc.fails("2.0.0");
        // Safe Mode would come next, for the version before too.
        std::fs::write(pc.root().join("sysplus-starts"), "3").unwrap();

        let (began, _, started) = pc.start("2.0.0", None);
        assert_eq!(began, Began::GoneBack);
        assert_eq!(started, Some(pc.program("1.9.9")));
        assert_eq!(std::fs::read(pc.program("1.9.9")).unwrap(), OLD);
        assert!(!pc.program("2.0.0").exists() && !pc.kept().exists());
        assert!(!pc.root().join("sysplus-starts").exists());

        // It says so, once.
        let (Began::Here(Some(words)), false, None) = pc.start("1.9.9", None) else {
            panic!("the version before tells of it");
        };
        assert!(words.contains("v2.0.0") && words.contains("v1.9.9"));
        assert_eq!(pc.start("1.9.9", None), (Began::Here(None), false, None));

        // Put in again by the person, it stays, however it fails.
        pc.update("2.0.0");
        for _ in 0..LIMIT * 2 {
            assert_eq!(pc.start("2.0.0", None), (Began::Here(None), false, None));
        }
        assert!(!pc.kept().exists());
    }

    #[test]
    fn another_version_after_it_is_tried_too() {
        let pc = Pc::new(true);
        pc.update("2.0.0");
        pc.fails("2.0.0");
        assert_eq!(pc.start("2.0.0", None).0, Began::GoneBack);
        pc.update("2.0.1");
        pc.fails("2.0.1");
        assert_eq!(pc.start("2.0.1", None).0, Began::GoneBack);
        assert_eq!(std::fs::read(pc.program("1.9.9")).unwrap(), OLD);
    }

    #[test]
    fn a_start_that_ends_well_begins_the_count_again() {
        let pc = Pc::new(true);
        pc.update("2.0.0");
        pc.start("2.0.0", None);
        pc.start("2.0.0", None);
        pc.tried("2.0.0").ended(true);
        assert_eq!(pc.failed(), Some(0));
        // One that never showed its window failed, closed well or not.
        pc.start("2.0.0", None);
        pc.tried("2.0.0").ended(false);
        assert_eq!(pc.failed(), Some(1));
        // In the tray there's none to show.
        let tray = Tried {
            background: true,
            ..pc.tried("2.0.0")
        };
        tray.ended(false);
        assert_eq!(pc.failed(), Some(0));
        // Windows shutting down, or the GPU failing, says nothing.
        pc.start("2.0.0", None);
        pc.start("2.0.0", None);
        pc.tried("2.0.0").uncounted();
        assert_eq!(pc.failed(), Some(1));
    }

    #[test]
    fn a_version_that_works_ends_its_trial() {
        let pc = Pc::new(true);
        pc.update("2.0.0");
        pc.start("2.0.0", None);
        pc.tried("2.0.0").proven();
        assert!(!pc.kept().exists() && !noted(&pc.root()));
        for _ in 0..LIMIT * 2 {
            assert_eq!(pc.start("2.0.0", None), (Began::Here(None), false, None));
        }
    }

    #[test]
    fn nothing_is_kept_unless_its_turned_on() {
        let pc = Pc::new(false);
        pc.update("2.0.0");
        assert!(!pc.kept().exists() && !noted(&pc.root()));

        // Turned off during the trial, it ends.
        let pc = Pc::new(true);
        pc.update("2.0.0");
        pc.fails("2.0.0");
        std::fs::write(pc.root().join("layout.json"), "{}").unwrap();
        assert_eq!(pc.start("2.0.0", None), (Began::Here(None), false, None));
        assert!(!pc.kept().exists());
        assert_eq!(std::fs::read(pc.program("2.0.0")).unwrap(), NEW);
    }

    #[test]
    fn only_the_very_program_that_ran_goes_back_in() {
        for changed in [true, false] {
            let pc = Pc::new(true);
            pc.update("2.0.0");
            pc.fails("2.0.0");
            std::fs::remove_file(pc.kept()).unwrap();
            if changed {
                std::fs::write(pc.kept(), b"another program").unwrap();
            }
            assert_eq!(pc.start("2.0.0", None), (Began::Here(None), false, None));
            assert_eq!(std::fs::read(pc.program("2.0.0")).unwrap(), NEW);
            assert!(!pc.kept().exists() && !noted(&pc.root()));
        }
    }

    #[test]
    fn one_that_cant_start_leaves_the_new_version_in_place() {
        let pc = Pc::new(true);
        pc.update("2.0.0");
        pc.fails("2.0.0");
        let (began, on_trial) =
            begin_as(&pc.root(), &pc.program("2.0.0"), "2.0.0", None, |_, _| {
                Err(io::ErrorKind::PermissionDenied.into())
            });
        assert_eq!((began, on_trial), (Began::Here(None), false));
        assert_eq!(std::fs::read(pc.program("2.0.0")).unwrap(), NEW);
        assert!(!pc.program("1.9.9").exists() && !noted(&pc.root()));
    }

    #[test]
    fn it_goes_no_further_back_than_a_security_fix() {
        for (lowest, goes) in [("1.9.9", true), ("1.9.8", true), ("2.0.0", false)] {
            let pc = Pc::new(true);
            pc.update("2.0.0");
            let (_, on_trial, _) = pc.start("2.0.0", Some(lowest));
            assert_eq!(on_trial, goes, "{lowest}");
            assert_eq!(pc.kept().exists(), goes, "{lowest}");
        }
        assert!(go_back::LOWEST.is_none_or(|lowest| Version::parse(lowest).is_some()));
    }

    #[test]
    fn an_update_that_didnt_go_in_is_no_trial() {
        let pc = Pc::new(true);
        pc.update("2.0.0");
        // The old one starts again.
        assert_eq!(pc.start("1.9.9", None), (Began::Here(None), false, None));
        assert!(!pc.kept().exists() && !noted(&pc.root()));

        // Nor is a newer one put in by hand meanwhile.
        let pc = Pc::new(true);
        pc.update("2.0.0");
        pc.fails("2.0.0");
        assert_eq!(pc.start("2.0.1", None), (Began::Here(None), false, None));
    }

    #[test]
    fn going_back_by_hand_begins_no_trial() {
        let pc = Pc::new(true);
        let program = pc.program("1.9.9");
        // An AppImage's was kept before; gone back to, it isn't needed.
        keep(&program).unwrap();
        prepare(&pc.root(), &Prepared::Replaced(program), None, true);
        assert!(!pc.kept().exists() && !noted(&pc.root()));
    }

    #[test]
    fn the_names_noted_stay_in_the_programs_folder() {
        let pc = Pc::new(true);
        pc.update("2.0.0");
        let program = pc.program("2.0.0");
        let trial = Trial {
            name: "../elsewhere.exe".into(),
            sum: crate::other_program::sum_of(&pc.kept()).unwrap(),
            ..Trial::default()
        };
        let mut started = None;
        put_back(&program, &trial, |named| {
            started = Some(named.to_owned());
            Ok(())
        })
        .unwrap();
        assert_eq!(started, Some(program));
    }
}
