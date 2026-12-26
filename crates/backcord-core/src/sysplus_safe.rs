//! Safe Mode and the culprit finder, the part that needs no window.
//!
//! A start that doesn't last [`STABLE`] counts as failed, in a file in the
//! data folder; after [`LIMIT`] in a row BACKCORD starts in Safe Mode:
//! every plugin and custom theme off for that run, the settings as they
//! were. `--safe-mode` asks for it too. The culprit finder ([`Culprit`])
//! turns half of the plugins that were on off at a time, asking whether the
//! problem is still there, until one is left; what it's doing is kept in a
//! file, so it goes on after a restart. The window's part is the client's
//! `sysplus_safe.rs`.

use std::{
    collections::HashSet,
    path::Path,
    sync::{
        RwLock,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    time::Duration,
};

/// How many starts in a row that didn't last start Safe Mode.
pub const LIMIT: u32 = 3;
/// How long a start runs before it counts as one that lasted.
pub const STABLE: Duration = Duration::from_secs(20);
/// Holds how many starts in a row didn't last.
const STARTS: &str = "sysplus-starts";
/// Holds what the culprit finder is doing.
const CULPRIT: &str = "sysplus-culprit.json";
/// Comes before a custom (Luau) plug-in's id in the finder's lists.
pub const CUSTOM: &str = "luau:";

static ACTIVE: AtomicBool = AtomicBool::new(false);
static NEXT_SAFE: AtomicBool = AtomicBool::new(false);
static FAILED: AtomicU32 = AtomicU32::new(0);
/// The custom plug-ins the culprit finder keeps from running for now.
static HELD: RwLock<Option<HashSet<String>>> = RwLock::new(None);

/// Whether this run is in Safe Mode.
pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

pub fn set_active(on: bool) {
    ACTIVE.store(on, Ordering::Relaxed);
}

/// How many starts in a row before this one didn't last.
pub fn failed_starts() -> u32 {
    FAILED.load(Ordering::Relaxed)
}

/// Whether the restart about to happen starts in Safe Mode.
pub fn restart_in(safe: bool) {
    NEXT_SAFE.store(safe, Ordering::Relaxed);
}

pub fn next_start_safe() -> bool {
    NEXT_SAFE.load(Ordering::Relaxed)
}

/// Keeps these custom plug-ins from running, whatever their switches say,
/// until told otherwise; their switches stay as they are.
pub fn hold(ids: HashSet<String>) {
    *HELD
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = (!ids.is_empty()).then_some(ids);
}

/// Whether a custom plug-in is kept from running: all are in Safe Mode.
pub fn held(id: &str) -> bool {
    active()
        || HELD
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_ref()
            .is_some_and(|held| held.contains(id))
}

/// The starts in a row that didn't last, as `root` keeps them.
fn read_starts(root: &Path) -> u32 {
    std::fs::read_to_string(root.join(STARTS))
        .ok()
        .and_then(|count| count.trim().parse().ok())
        .unwrap_or(0)
}

/// Counts this start of the window on `root` and says whether it's in Safe
/// Mode: asked for (`flag`), or after [`LIMIT`] starts in a row that
/// neither lasted nor ended as they should (a crash, a kill, a hang),
/// unless the culprit finder is at work, which reads those as its answer.
/// The count goes once the start has lasted [`STABLE`], or as the window
/// ends as it should ([`ended`]). A start that isn't `counted` (the
/// preview) only follows `flag`.
pub fn begin(root: &Path, flag: bool, counted: bool) -> bool {
    if !counted {
        set_active(flag);
        return flag;
    }
    let failed = count_start(root);
    FAILED.store(failed, Ordering::Relaxed);
    let finding = Culprit::read(root).is_some_and(|culprit| culprit.applied);
    let safe = starts_safe(failed, flag, finding);
    set_active(safe);
    if safe {
        tracing::warn!(failed, flag, "starting in Safe Mode");
    }
    let root = root.to_owned();
    let spawned = std::thread::Builder::new()
        .name("sysplus-stable".into())
        .spawn(move || {
            std::thread::sleep(STABLE);
            settled(&root);
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "nothing will say this start lasted");
    }
    safe
}

/// Notes that a start of the window on `root` began, and gives how many in
/// a row before it neither lasted nor ended as they should. The note stays
/// until [`settled`] or [`ended`] takes it, so only a start that crashed,
/// was killed or hung within [`STABLE`] leaves it for the next to count.
fn count_start(root: &Path) -> u32 {
    let failed = read_starts(root);
    if let Err(error) = std::fs::write(root.join(STARTS), failed.saturating_add(1).to_string()) {
        tracing::warn!(%error, "could not count this start");
    }
    failed
}

/// Whether a start is in Safe Mode: asked for, or after [`LIMIT`] failed
/// starts in a row, unless the culprit finder is at work.
fn starts_safe(failed: u32, flag: bool, finding: bool) -> bool {
    flag || (failed >= LIMIT && !finding)
}

/// This start lasted, or what comes next starts from nothing: forgets the
/// starts that didn't.
pub fn settled(root: &Path) {
    let _ = std::fs::remove_file(root.join(STARTS));
}

/// The window ended as it should, however soon: closed or quit by the
/// person, or restarting, for an update too. Such a start didn't fail, so
/// closing BACKCORD quickly a few times never starts Safe Mode.
pub fn ended(root: &Path) {
    settled(root);
}

/// What the culprit finder is doing. Its lists hold the plugins' keys as
/// the window names them, a custom plug-in's as [`CUSTOM`] and its id.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Culprit {
    /// What was on as it began, which is on again as it ends.
    pub original: Vec<String>,
    /// Those one of which breaks something.
    pub suspects: Vec<String>,
    /// The suspects off for now.
    pub off: Vec<String>,
    /// Whether `off` was turned off yet: not while the start that will do
    /// it hasn't happened.
    pub applied: bool,
    /// The one found.
    pub found: Option<String>,
    /// The problem stayed with every suspect off: no plugin does it.
    pub cleared: bool,
}

impl Culprit {
    /// A search among the plugins `on`, the first half of them off; none
    /// when nothing is on.
    pub fn begin(on: Vec<String>) -> Option<Self> {
        let mut seen = HashSet::new();
        let original: Vec<String> = on
            .into_iter()
            .filter(|key| seen.insert(key.clone()))
            .collect();
        if original.is_empty() {
            return None;
        }
        let mut culprit = Self {
            suspects: original.clone(),
            original,
            ..Self::default()
        };
        culprit.halve();
        Some(culprit)
    }

    /// Turns the first half of the suspects off, the larger one of an odd
    /// number.
    fn halve(&mut self) {
        let half = self.suspects.len().div_ceil(2);
        self.off = self.suspects[..half].to_vec();
    }

    /// Whether it still has a question to ask.
    pub fn asking(&self) -> bool {
        self.found.is_none() && !self.cleared
    }

    /// Takes the answer to "does the problem still happen?": `still`
    /// leaves the suspects that were on, otherwise those that were off. One
    /// left that the problem went with is found; none left means no plugin
    /// does it.
    pub fn answer(&mut self, still: bool) {
        if !self.asking() {
            return;
        }
        let off: HashSet<&String> = self.off.iter().collect();
        let left: Vec<String> = self
            .suspects
            .iter()
            .filter(|key| off.contains(key) != still)
            .cloned()
            .collect();
        self.suspects = left;
        if self.suspects.is_empty() {
            self.cleared = true;
            self.off.clear();
        } else if !still && self.suspects.len() == 1 {
            self.found = self.suspects.first().cloned();
            self.off.clone_from(&self.suspects);
        } else {
            self.halve();
        }
    }

    /// Whether the plugin `key` is to be on now; none for one that wasn't
    /// on as the search began, which stays as it is.
    pub fn wanted_on(&self, key: &str) -> Option<bool> {
        self.original
            .iter()
            .any(|original| original == key)
            .then(|| !self.off.iter().any(|off| off == key))
    }

    /// The custom plug-ins off for now, by id.
    pub fn custom_off(&self) -> HashSet<String> {
        self.off
            .iter()
            .filter_map(|key| key.strip_prefix(CUSTOM))
            .map(str::to_owned)
            .collect()
    }

    /// The search `root` keeps, if one is going on.
    pub fn read(root: &Path) -> Option<Self> {
        let bytes = std::fs::read(root.join(CULPRIT)).ok()?;
        serde_json::from_slice::<Self>(&bytes)
            .ok()
            .filter(|culprit| !culprit.original.is_empty())
    }

    pub fn write(&self, root: &Path) {
        let bytes = serde_json::to_vec(self).expect("the search serializes");
        // Whole or not at all: it alone says which plugins were on.
        if let Err(error) = crate::layout_file::write_as(root, CULPRIT, &bytes) {
            tracing::warn!(%error, "could not keep the culprit finder's place");
        }
    }

    /// The search is over.
    pub fn forget(root: &Path) {
        let _ = std::fs::remove_file(root.join(CULPRIT));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(count: usize) -> Vec<String> {
        (0..count).map(|index| format!("plugin-{index}")).collect()
    }

    /// Answers as if `culprit` broke things, and gives what's found and
    /// how many questions it took.
    fn search(count: usize, culprit: Option<usize>) -> (Culprit, u32) {
        let guilty = culprit.map(|index| format!("plugin-{index}"));
        let mut search = Culprit::begin(keys(count)).expect("plugins are on");
        let mut asked = 0;
        while search.asking() {
            let still = guilty
                .as_ref()
                .is_none_or(|guilty| !search.off.contains(guilty));
            search.answer(still);
            asked += 1;
            assert!(asked < 64, "the search ends");
        }
        (search, asked)
    }

    #[test]
    fn finds_each_plugin_in_about_log2_questions() {
        for count in [1, 2, 3, 7, 8, 100, 129] {
            let most = usize::BITS - (count - 1_usize).leading_zeros() + 1;
            for guilty in 0..count {
                let (search, asked) = search(count, Some(guilty));
                assert_eq!(search.found, Some(format!("plugin-{guilty}")), "{count}");
                assert!(!search.cleared);
                assert!(asked <= most, "{asked} questions for {count} plugins");
                // Only the one found is off as it ends.
                assert_eq!(search.off, [format!("plugin-{guilty}")]);
                assert_eq!(search.wanted_on(&format!("plugin-{guilty}")), Some(false));
            }
        }
    }

    #[test]
    fn a_problem_no_plugin_makes_clears_them_all() {
        for count in [1, 2, 5, 64] {
            let (search, _) = search(count, None);
            assert!(search.cleared, "{count}");
            assert_eq!(search.found, None);
            assert!(search.off.is_empty(), "everything is on again");
        }
    }

    #[test]
    fn half_are_off_and_the_rest_stay_as_they_were() {
        let search = Culprit::begin(keys(5)).expect("plugins are on");
        assert_eq!(search.off, keys(3));
        assert_eq!(search.wanted_on("plugin-0"), Some(false));
        assert_eq!(search.wanted_on("plugin-4"), Some(true));
        assert_eq!(search.wanted_on("another"), None, "never touched");
        assert!(
            Culprit::begin(Vec::new()).is_none(),
            "nothing to look among"
        );
        let twice = Culprit::begin(vec!["a".into(), "a".into(), "luau:b".into()]).expect("on");
        assert_eq!(twice.original, ["a", "luau:b"]);
        assert_eq!(twice.custom_off(), HashSet::new());
    }

    #[test]
    fn the_search_is_kept_in_the_folder() {
        let folder = tempfile::tempdir().expect("a folder");
        assert_eq!(Culprit::read(folder.path()), None);
        let mut search = Culprit::begin(keys(4)).expect("plugins are on");
        search.answer(true);
        search.write(folder.path());
        assert_eq!(Culprit::read(folder.path()), Some(search));
        Culprit::forget(folder.path());
        assert_eq!(Culprit::read(folder.path()), None);
    }

    #[test]
    fn starts_that_didnt_last_are_counted_until_one_does() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        assert_eq!(read_starts(root), 0);
        for failed in 0..LIMIT {
            assert_eq!(read_starts(root), failed);
            std::fs::write(root.join(STARTS), (failed + 1).to_string()).expect("the count");
        }
        assert_eq!(read_starts(root), LIMIT);
        settled(root);
        assert_eq!(read_starts(root), 0);
        std::fs::write(root.join(STARTS), "not a number").expect("the count");
        assert_eq!(read_starts(root), 0);
    }

    #[test]
    fn only_starts_that_ended_badly_lead_to_safe_mode() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        // Closed by the person within seconds, as often as they like.
        for _ in 0..LIMIT * 3 {
            let failed = count_start(root);
            assert_eq!(failed, 0, "a start that ended as it should isn't counted");
            assert!(!starts_safe(failed, false, false));
            ended(root);
        }
        // Crashed or killed: nothing takes the note away.
        for crashed in 0..LIMIT {
            let failed = count_start(root);
            assert_eq!(failed, crashed);
            assert!(!starts_safe(failed, false, false), "{crashed} so far");
        }
        let failed = count_start(root);
        assert_eq!(failed, LIMIT);
        assert!(
            starts_safe(failed, false, false),
            "the next is in Safe Mode"
        );
        assert!(
            !starts_safe(failed, false, true),
            "not under the culprit finder"
        );
        // Safe Mode closed as it should, or one that lasted: usual again.
        ended(root);
        assert_eq!(count_start(root), 0);
        // A crash between starts that ended well doesn't add up.
        assert_eq!(count_start(root), 1);
        ended(root);
        assert_eq!(count_start(root), 0);
        settled(root);
        assert!(starts_safe(0, true, false), "asked for with --safe-mode");
    }
}
