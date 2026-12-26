//! App Lock as the data folders keep it, for the window
//! (`backcord-iced`'s `app_lock.rs` and `account_lock.rs`) and for what runs
//! without one (`backcord cli`, `backcord --headless`): whose lock a folder is
//! under, and the wrong passwords written.
//!
//! The login is in the system's credential store, one for every data
//! folder. So a BACKCORD started on another folder (`--data-dir`) opens the
//! same account, and with no App Lock of its own goes by the usual folder's.

use std::{
    io,
    path::{Path, PathBuf},
    time::Duration,
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::layout_file::{self, LAST, LAYOUT, NOTED};

/// The folder the accounts' windows have theirs in.
pub const WINDOWS: &str = "windows";
/// The keys of App Lock in `layout.json`.
pub const ON: &str = "app_lock";
pub const AFTER: &str = "app_lock_after";
pub const HASH: &str = "app_lock_password_hash";
pub const KEYS: [&str; 3] = [ON, AFTER, HASH];
/// The wrong passwords written, in the folder whose App Lock it is.
pub const TRIES: &str = "app-lock-tries.json";
/// What the command line and Headless Mode say while it's on: neither asks
/// for the password, as a Windows program's terminal takes what's typed
/// after it for commands of its own.
pub const REFUSED: &str = "App Lock is on, and this would use the account without its password. Open BACKCORD and turn App Lock off in Settings → Security first.";

/// App Lock's settings in a folder. No `Debug`: the password's hash mustn't
/// reach a log.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Kept {
    pub on: bool,
    pub after: Option<usize>,
    pub hash: Option<String>,
}

impl Kept {
    fn of(layout: &Value) -> Self {
        Self {
            on: layout[ON].as_bool().unwrap_or(false),
            after: layout[AFTER]
                .as_u64()
                .and_then(|after| usize::try_from(after).ok()),
            hash: layout[HASH].as_str().map(str::to_owned),
        }
    }

    /// Whether it locks: it's on, with a password.
    pub fn armed(&self) -> bool {
        self.on && self.hash.is_some()
    }
}

/// The App Lock a folder is under.
pub struct Over {
    /// The folder whose it is.
    pub folder: PathBuf,
    /// Its settings; none when they can't be read, which may hide a lock:
    /// it shuts, and no password opens it until they read.
    pub set: Option<Kept>,
}

/// The folder of the BACKCORD an account's window on `root` belongs to.
pub fn main_of(root: &Path) -> Option<&Path> {
    let windows = root.parent()?;
    (windows.file_name()? == WINDOWS)
        .then(|| windows.parent())
        .flatten()
}

/// App Lock's settings in `root`. Damaged ones are read as the window there
/// will put them back, so the password still opens it: from Startup
/// Integrity Check's copy or the last start's, with what was noted since
/// over it. Only a lock is taken from there: a copy without one may be older
/// than the password.
fn kept_in(root: &Path) -> io::Result<Kept> {
    let read = layout_file::peek(root);
    // Lost, the file comes back from Startup Integrity Check's copy alone.
    let lost = read.is_ok() && matches!(root.join(LAYOUT).try_exists(), Ok(false));
    let damaged = matches!(&read, Err(error) if error.kind() == io::ErrorKind::InvalidData);
    if !lost && !damaged {
        return read.map(|layout| Kept::of(&layout));
    }
    let object = |bytes: Vec<u8>| {
        serde_json::from_slice::<Value>(&bytes)
            .ok()
            .filter(Value::is_object)
    };
    let put_back = crate::startup_integrity::verified_copy(root, LAYOUT)
        .and_then(object)
        .or_else(|| {
            let last = damaged.then(|| std::fs::read(root.join(LAST)).ok())?;
            last.and_then(object)
        })
        .map(|mut layout| {
            let noted = std::fs::read(root.join(NOTED)).ok().and_then(object);
            if let Some(Value::Object(noted)) = noted {
                for (key, value) in noted {
                    layout[key.as_str()] = value;
                }
            }
            Kept::of(&layout)
        })
        .filter(Kept::armed);
    match put_back {
        Some(kept) => Ok(kept),
        None => read.map(|layout| Kept::of(&layout)),
    }
}

/// Whether `folder`, whose settings aren't a layout, ever had a password:
/// what's left of them, or a copy, names one. Without one, a broken file
/// shuts nobody out.
fn had_a_password(folder: &Path) -> bool {
    [LAYOUT, NOTED, LAST, "layout.json.copy"]
        .into_iter()
        .any(|name| match std::fs::read(folder.join(name)) {
            Ok(bytes) => bytes
                .windows(HASH.len())
                .any(|part| part == HASH.as_bytes()),
            Err(error) => error.kind() != io::ErrorKind::NotFound,
        })
}

/// `folder`'s own App Lock when it's armed, or can't be told.
fn armed_in(folder: &Path) -> Option<Over> {
    let set = match kept_in(folder) {
        Ok(set) if set.armed() => Some(set),
        Ok(_) => return None,
        Err(error) if error.kind() == io::ErrorKind::InvalidData && !had_a_password(folder) => {
            return None;
        }
        Err(error) => {
            tracing::warn!(%error, "App Lock's settings can't be read; it's taken for on");
            None
        }
    };
    Some(Over {
        folder: folder.to_owned(),
        set,
    })
}

/// The App Lock over `root`, besides its own: that of the main window an
/// account's window belongs to, or of the one that one belongs to; else
/// the first of `usual`'s ([`usual_over`]).
pub fn over(root: &Path, usual: &[PathBuf]) -> Option<Over> {
    let mut root = root;
    while let Some(main) = main_of(root) {
        match kept_in(main) {
            Ok(set) if set.armed() => {
                return Some(Over {
                    folder: main.to_owned(),
                    set: Some(set),
                });
            }
            Ok(_) => root = main,
            // Whether or not it had a password: the main window, which
            // repairs them, opens this one.
            Err(error) => {
                tracing::warn!(%error, "the main window's App Lock can't be read; this one starts locked");
                return Some(Over {
                    folder: main.to_owned(),
                    set: None,
                });
            }
        }
    }
    usual.iter().find_map(|folder| armed_in(folder))
}

/// The App Lock `root` is under: its own, or the one [`over`] it.
pub fn in_force(root: &Path, usual: &[PathBuf]) -> Option<Over> {
    armed_in(root).or_else(|| over(root, usual))
}

/// The usual data folders whose App Lock `root` goes by with none of its
/// own: the portable one and the user's own, whichever it isn't on.
#[cfg(all(feature = "discord", not(test)))]
pub fn usual_over(root: &Path) -> Vec<PathBuf> {
    // A test's server has an account of its own, never the saved login.
    if backcord_discord::client::test_server().is_some() {
        return Vec::new();
    }
    usual_beside(
        root,
        crate::portable_directory(),
        crate::system_directory().ok(),
    )
}

/// Without Discord there's no App Lock, and the tests never read the
/// settings of whoever runs them.
#[cfg(any(not(feature = "discord"), test))]
pub fn usual_over(_root: &Path) -> Vec<PathBuf> {
    Vec::new()
}

#[cfg_attr(
    not(any(feature = "discord", test)),
    allow(dead_code, reason = "no App Lock without Discord")
)]
fn usual_beside(root: &Path, portable: Option<PathBuf>, system: Option<PathBuf>) -> Vec<PathBuf> {
    let mut top = root;
    while let Some(main) = main_of(top) {
        top = main;
    }
    // The portable folder once had App Lock turned on or off: it goes by
    // that, not by the one the user's own folder was left with.
    let decided = portable
        .as_ref()
        .is_some_and(|portable| crate::same_folder(top, portable))
        && kept_decision(top);
    if decided {
        return Vec::new();
    }
    [portable, system]
        .into_iter()
        .flatten()
        .filter(|usual| !crate::same_folder(top, usual))
        .collect()
}

fn kept_decision(folder: &Path) -> bool {
    layout_file::peek(folder).is_ok_and(|layout| !layout[ON].is_null())
}

// The wrong passwords.

/// How many wrong passwords are free, and the first wait after one more,
/// which doubles with each up to the longest.
const FREE: u32 = 4;
const FIRST_WAIT: u64 = 15;
const LONGEST_WAIT: u64 = 15 * 60;

/// How long after `failures` wrong passwords the next is taken.
pub fn wait_after(failures: u32) -> Option<Duration> {
    let doubled = failures.checked_sub(FREE + 1)?;
    let seconds = FIRST_WAIT
        .saturating_mul(2_u64.saturating_pow(doubled))
        .min(LONGEST_WAIT);
    Some(Duration::from_secs(seconds))
}

/// The wrong passwords since the last right one, and when the next is
/// taken, in milliseconds since 1970.
#[derive(Clone, Copy, Default, Serialize, Deserialize)]
struct Tries {
    failures: u32,
    until: u64,
}

fn keep_tries(folder: &Path, tries: Tries) -> io::Result<()> {
    let bytes = serde_json::to_vec(&tries).map_err(io::Error::other)?;
    let beside = folder.join(format!("{TRIES}.tmp"));
    std::fs::write(&beside, bytes)?;
    std::fs::rename(&beside, folder.join(TRIES))
}

fn tries(folder: &Path) -> Tries {
    std::fs::read(folder.join(TRIES))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// How long until `folder`'s App Lock takes a password again, if it waits:
/// never longer than its wait, whatever became of the clock. Where the clock
/// was set back since, that wait begins now and is kept so, or it would
/// begin again at every look and the right password never be taken.
pub fn wait_left(folder: &Path) -> Option<Duration> {
    let tries = tries(folder);
    let now = crate::clock::now_ms();
    let left = Duration::from_millis(tries.until.checked_sub(now)?);
    let longest = wait_after(tries.failures)?;
    if left > longest {
        let until = now.saturating_add(u64::try_from(longest.as_millis()).unwrap_or(u64::MAX));
        if let Err(error) = keep_tries(folder, Tries { until, ..tries }) {
            tracing::warn!(%error, "App Lock's wait can't be set right by the clock");
            // It can't be waited out, so the right password is taken now.
            return None;
        }
    }
    Some(left.min(longest)).filter(|left| !left.is_zero())
}

/// Counts a wrong password for `folder`'s App Lock, on top of those it has
/// or the `known` ones, where they can't be kept. It's counted before it's
/// looked at, so ending BACKCORD meanwhile takes none away; [`forget_tries`]
/// once it was right.
pub fn count_try(folder: &Path, known: u32) -> u32 {
    let failures = tries(folder).failures.max(known).saturating_add(1);
    let wait = wait_after(failures).unwrap_or_default();
    let until =
        crate::clock::now_ms().saturating_add(u64::try_from(wait.as_millis()).unwrap_or(u64::MAX));
    if let Err(error) = keep_tries(folder, Tries { failures, until }) {
        tracing::warn!(%error, "a wrong App Lock password is counted only until BACKCORD ends");
    }
    failures
}

/// The right password was written.
pub fn forget_tries(folder: &Path) {
    if let Err(error) = std::fs::remove_file(folder.join(TRIES))
        && error.kind() != io::ErrorKind::NotFound
    {
        tracing::warn!(%error, "the wrong App Lock passwords stay counted");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOCKED: &str = r#"{"app_lock":true,"app_lock_password_hash":"a"}"#;

    fn keep(folder: &Path, layout: &str) {
        std::fs::create_dir_all(folder).expect("a folder");
        std::fs::write(folder.join(LAYOUT), layout).expect("written");
    }

    fn hash(over: Option<Over>) -> Option<String> {
        over.and_then(|over| over.set).and_then(|set| set.hash)
    }

    /// `--data-dir` on a new folder opened the same account with no lock.
    #[test]
    fn another_folder_goes_by_the_usual_ones_lock() {
        let folder = tempfile::tempdir().expect("a folder");
        let usual = [folder.path().join("usual")];
        let other = folder.path().join("other");
        let nested = other.join(WINDOWS).join("7");
        assert!(over(&other, &usual).is_none(), "none was ever set");
        keep(&usual[0], "{}");
        assert!(in_force(&other, &usual).is_none());
        keep(&usual[0], LOCKED);
        for root in [&other, &nested] {
            let over = over(root, &usual).expect("a lock");
            assert_eq!(over.folder, usual[0]);
            assert_eq!(hash(Some(over)).as_deref(), Some("a"));
        }
        // Its own comes first.
        keep(
            &other,
            r#"{"app_lock":true,"app_lock_password_hash":"own"}"#,
        );
        assert_eq!(hash(in_force(&other, &usual)).as_deref(), Some("own"));
        assert_eq!(hash(over(&nested, &usual)).as_deref(), Some("own"));
        // Turned off, it's no lock.
        keep(
            &usual[0],
            r#"{"app_lock":false,"app_lock_password_hash":"a"}"#,
        );
        keep(&other, "{}");
        assert!(in_force(&other, &usual).is_none());
    }

    /// Broken settings shut it when they had a password, and only then.
    #[test]
    fn settings_that_cant_be_read_shut_it_only_where_a_password_was() {
        let folder = tempfile::tempdir().expect("a folder");
        let usual = [folder.path().join("usual")];
        let other = folder.path().join("other");
        keep(&usual[0], "{broken");
        assert!(over(&other, &usual).is_none(), "never set");
        std::fs::write(usual[0].join(LAST), LOCKED).expect("written");
        assert_eq!(
            hash(over(&other, &usual)).as_deref(),
            Some("a"),
            "the last copy's password opens it"
        );
        std::fs::write(usual[0].join(LAST), r#"{"app_lock":false}"#).expect("written");
        assert!(over(&other, &usual).is_none(), "turned off");
        // Set, or set anew, since that copy.
        std::fs::write(usual[0].join(NOTED), LOCKED).expect("written");
        assert_eq!(hash(over(&other, &usual)).as_deref(), Some("a"));
        std::fs::remove_file(usual[0].join(NOTED)).expect("gone");
        keep(&usual[0], r#"{"app_lock_password_hash":"a","#);
        assert!(
            over(&other, &usual).expect("shut").set.is_none(),
            "an older copy without a lock opens nothing"
        );
        std::fs::remove_file(usual[0].join(LAST)).expect("gone");
        assert!(over(&other, &usual).expect("shut").set.is_none());
        // There, but not a file that reads.
        std::fs::remove_file(usual[0].join(LAYOUT)).expect("gone");
        std::fs::create_dir(usual[0].join(LAYOUT)).expect("in its place");
        assert!(over(&other, &usual).expect("shut").set.is_none());
    }

    /// The window puts the integrity check's copy back over a lost file, and
    /// locks: so must what goes by its lock.
    #[test]
    fn a_lost_file_goes_by_the_integrity_checks_copy() {
        let folder = tempfile::tempdir().expect("a folder");
        let usual = [folder.path().join("usual")];
        let other = folder.path().join("other");
        keep(&usual[0], LOCKED);
        crate::startup_integrity::back_up(&usual[0], LAYOUT).expect("copied");
        std::fs::remove_file(usual[0].join(LAYOUT)).expect("gone");
        assert_eq!(hash(over(&other, &usual)).as_deref(), Some("a"));
        crate::startup_integrity::forget(&usual[0], LAYOUT);
        assert!(over(&other, &usual).is_none(), "a new folder's");
    }

    #[test]
    fn a_password_just_set_counts_before_the_file_has_it() {
        let folder = tempfile::tempdir().expect("a folder");
        let usual = [folder.path().to_owned()];
        std::fs::write(folder.path().join(NOTED), LOCKED).expect("written");
        assert_eq!(
            hash(over(Path::new("elsewhere"), &usual)).as_deref(),
            Some("a")
        );
    }

    #[test]
    fn the_usual_folders_go_by_no_lock_they_turned_off() {
        let folder = tempfile::tempdir().expect("a folder");
        let portable = folder.path().join("portable");
        let system = folder.path().join("system");
        let beside = |root: &Path| usual_beside(root, Some(portable.clone()), Some(system.clone()));
        let other = folder.path().join("other");
        assert_eq!(beside(&other), [portable.clone(), system.clone()]);
        assert_eq!(
            beside(&system.join(WINDOWS).join("7")),
            std::slice::from_ref(&portable)
        );
        assert_eq!(
            beside(&portable),
            std::slice::from_ref(&system),
            "never set there"
        );
        keep(&portable, r#"{"app_lock":false}"#);
        assert!(beside(&portable).is_empty(), "turned off there");
        assert!(usual_beside(&system, None, Some(system.clone())).is_empty());
    }

    #[test]
    fn each_wrong_password_past_the_free_ones_waits_longer() {
        assert_eq!(wait_after(0), None);
        assert_eq!(wait_after(FREE), None);
        assert_eq!(wait_after(FREE + 1), Some(Duration::from_secs(15)));
        assert_eq!(wait_after(FREE + 2), Some(Duration::from_secs(30)));
        assert_eq!(
            wait_after(u32::MAX),
            Some(Duration::from_secs(LONGEST_WAIT))
        );
    }

    #[test]
    fn wrong_passwords_stay_counted_until_a_right_one() {
        let folder = tempfile::tempdir().expect("a folder");
        let folder = folder.path();
        for failures in 1..=FREE {
            assert_eq!(count_try(folder, 0), failures);
            assert_eq!(wait_left(folder), None);
        }
        assert_eq!(count_try(folder, 0), FREE + 1);
        let left = wait_left(folder).expect("it waits");
        assert!(left <= Duration::from_secs(15) && left > Duration::from_secs(5));
        // The clock set back doesn't make it longer than its wait.
        std::fs::write(
            folder.join(TRIES),
            format!(r#"{{"failures":5,"until":{}}}"#, u64::MAX),
        )
        .expect("written");
        assert_eq!(wait_left(folder), Some(Duration::from_secs(15)));
        // And that wait runs out: it isn't begun again at each look.
        std::thread::sleep(Duration::from_millis(20));
        assert!(wait_left(folder).is_some_and(|left| left < Duration::from_secs(15)));
        forget_tries(folder);
        assert_eq!(wait_left(folder), None);
        assert_eq!(count_try(folder, 0), 1);
    }
}
