//! Attenuation, as Discord's: while people talk in a Discord call, or this
//! account does, the other applications' sound ([`APPS`], Windows) and the
//! streams watched play lower, by the shares Settings chose ([`set`]), and
//! come back once nobody has talked for a moment.
//!
//! The call's audio threads say who talks ([`spoke`]), which only stores a
//! time. A watched stream's player fades its own sound ([`Fade`]), in its
//! worker's process, which hears none of the call: the call tells it how far
//! down to go ([`streams_down`]). The applications' volumes, in Windows'
//! mixer, are moved by a thread started the first time it's needed in a
//! call; it sleeps while nobody talks, and ends with the call or after a
//! quiet minute. Windows keeps an
//! application's volume, so those lowered are written to a file, from which
//! the next start puts them back if BACKCORD was killed meanwhile; one that
//! ended while it was low is put back once it plays again.

use std::{
    path::Path,
    sync::{
        LazyLock, PoisonError, RwLock,
        atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

/// Whether other applications can be turned down here.
pub const APPS: bool = cfg!(windows);

/// Someone counts as talking this long after their last loud frame, so the
/// sound doesn't come up between their words.
const HOLD: Duration = Duration::from_millis(500);
/// How long the sound takes to go from full to silent, and back.
const DOWN: Duration = Duration::from_millis(150);
const UP: Duration = Duration::from_millis(800);

/// How far applications and streams go down, in percent; 0 is off.
static APPS_BY: AtomicU8 = AtomicU8::new(0);
static STREAMS_BY: AtomicU8 = AtomicU8::new(0);
/// Whose talking turns them down.
static MINE: AtomicBool = AtomicBool::new(false);
static OTHERS: AtomicBool = AtomicBool::new(true);

/// The applications that never go down, by program name in lower case.
static SPARED: LazyLock<RwLock<Vec<String>>> = LazyLock::new(RwLock::default);

/// Leaves `apps`, by program name, as they play; one that's down comes
/// back within a second.
pub fn spare(apps: &[String]) {
    let apps = apps.iter().map(|app| app.to_lowercase()).collect();
    *SPARED.write().unwrap_or_else(PoisonError::into_inner) = apps;
}

/// Whether the program named `app` never goes down.
#[cfg(any(windows, test))]
pub(crate) fn spares(app: &str) -> bool {
    SPARED
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .contains(&app.to_lowercase())
}

static START: LazyLock<Instant> = LazyLock::new(Instant::now);
/// When someone who counts last talked, in milliseconds since [`START`]
/// plus one; 0 for never.
static SPOKE: AtomicU64 = AtomicU64::new(0);

/// Turns other applications down by `apps` percent and watched streams by
/// `streams`, while this account talks (`mine`) or the others do (`others`).
pub fn set(apps: u8, streams: u8, mine: bool, others: bool) {
    APPS_BY.store(apps.min(100), Ordering::Relaxed);
    STREAMS_BY.store(streams.min(100), Ordering::Relaxed);
    MINE.store(mine, Ordering::Relaxed);
    OTHERS.store(others, Ordering::Relaxed);
}

/// Whether anything goes down as this account talks (`mine`), or as the
/// others do.
pub(crate) fn follows(mine: bool) -> bool {
    let apps = APPS && APPS_BY.load(Ordering::Relaxed) > 0;
    let counts = if mine { &MINE } else { &OTHERS };
    (apps || STREAMS_BY.load(Ordering::Relaxed) > 0) && counts.load(Ordering::Relaxed)
}

/// This account (`mine`), or someone heard in the call, talks now.
pub(crate) fn spoke(mine: bool) {
    if !follows(mine) {
        return;
    }
    SPOKE.store(START.elapsed().as_millis() as u64 + 1, Ordering::Relaxed);
    #[cfg(windows)]
    if APPS_BY.load(Ordering::Relaxed) > 0 {
        apps::wake();
    }
}

#[cfg(windows)]
fn talking() -> bool {
    within_hold(
        SPOKE.load(Ordering::Relaxed),
        START.elapsed().as_millis() as u64,
    )
}

/// Whether `spoke`, as [`SPOKE`] has it, still counts at `now`.
fn within_hold(spoke: u64, now: u64) -> bool {
    spoke != 0 && now.saturating_sub(spoke - 1) < HOLD.as_millis() as u64
}

/// How far down the streams watched play now, in percent: 0 once nobody has
/// talked for a moment.
pub(crate) fn streams_down() -> u8 {
    down_now(
        STREAMS_BY.load(Ordering::Relaxed),
        SPOKE.load(Ordering::Relaxed),
        START.elapsed().as_millis() as u64,
    )
}

/// `by` while `spoke`, as [`SPOKE`] has it, still counts at `now`, else 0.
fn down_now(by: u8, spoke: u64, now: u64) -> u8 {
    if within_hold(spoke, now) { by } else { 0 }
}

/// The gain to play at, `by` percent down while someone talks.
fn target(by: u8, talking: bool) -> f32 {
    if talking {
        1.0 - f32::from(by.min(100)) / 100.0
    } else {
        1.0
    }
}

/// A gain on its way down as someone talks, or back up.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Fade(f32);

impl Default for Fade {
    fn default() -> Self {
        Self(1.0)
    }
}

impl Fade {
    pub(crate) fn gain(self) -> f32 {
        self.0
    }

    /// Moves on by `elapsed` towards `target`: down fast, up slowly.
    fn toward(&mut self, target: f32, elapsed: Duration) -> f32 {
        let seconds = elapsed.as_secs_f32();
        self.0 = if target < self.0 {
            (self.0 - seconds / DOWN.as_secs_f32()).max(target)
        } else {
            (self.0 + seconds / UP.as_secs_f32()).min(target)
        };
        self.0
    }

    /// Moves a watched stream's gain on by `elapsed` towards `by` percent
    /// down, and returns it.
    pub(crate) fn stream(&mut self, by: u8, elapsed: Duration) -> f32 {
        self.toward(target(by, true), elapsed)
    }
}

/// Keeps the volumes lowered in a file in `folder`, the data folder, and
/// puts back those a run that was killed left low.
pub fn keep_in(folder: &Path) {
    #[cfg(windows)]
    apps::keep_in(folder);
    #[cfg(not(windows))]
    let _ = folder;
}

/// Turns down the applications playing on `speaker`, a device id, besides
/// those on the default one.
pub(crate) fn plays_on(speaker: Option<&str>) {
    #[cfg(windows)]
    apps::plays_on(speaker);
    #[cfg(not(windows))]
    let _ = speaker;
}

/// The call ended: the applications play as they did, before this returns.
pub(crate) fn end() {
    SPOKE.store(0, Ordering::Relaxed);
    #[cfg(windows)]
    apps::end();
}

/// An application's volume as it was before it was lowered, by its
/// session's name in Windows' mixer, and how low it was to go.
#[cfg(any(windows, test))]
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Lowered {
    pub(crate) session: String,
    pub(crate) original: f32,
    pub(crate) lowest: f32,
}

#[cfg(any(windows, test))]
impl Lowered {
    /// The volume to put back for a session playing at `now`: none where it
    /// isn't as low as BACKCORD left it, so someone moved it since.
    pub(crate) fn left_at(&self, now: f32) -> Option<f32> {
        (now < self.original - 0.01 && now >= self.lowest - 0.02).then_some(self.original)
    }
}

/// The most applications remembered that ended while they were low.
#[cfg(any(windows, test))]
const MOST_LEFT: usize = 64;

/// Notes an application that ended while it was low: Windows keeps the low
/// volume for its next start, which [`found`] then tells from its own.
#[cfg(any(windows, test))]
pub(crate) fn note_left(left: &mut Vec<Lowered>, gone: Lowered) {
    left.retain(|one| one.session != gone.session);
    left.push(gone);
    if left.len() > MOST_LEFT {
        left.remove(0);
    }
}

/// An application playing at `now` whose session is new: what its low
/// volume was from, when it's one of `left`, which it leaves.
#[cfg(any(windows, test))]
pub(crate) fn found(left: &mut Vec<Lowered>, session: &str, now: f32) -> Option<Lowered> {
    let at = left.iter().position(|one| one.session == session)?;
    let lowered = left.remove(at);
    lowered.left_at(now).is_some().then_some(lowered)
}

/// An application's own volume once someone moved it to `now` while it
/// played at `gain`, and whether it's left where they put it: louder than
/// it can be lowered to, it would otherwise go down again at once.
#[cfg(any(windows, test))]
pub(crate) fn moved(now: f32, gain: f32) -> (f32, bool) {
    if gain > 0.05 && now <= gain {
        (now / gain, false)
    } else {
        (now, true)
    }
}

/// The file of the BACKCORD that runs as `process`: another one running
/// beside it, such as a chat popped out, keeps its own.
#[cfg(any(windows, test))]
fn file_name(process: u32) -> String {
    format!("attenuated-{process}.json")
}

/// Whose file `name` is, as [`file_name`] made it.
#[cfg(any(windows, test))]
fn file_owner(name: &str) -> Option<u32> {
    name.strip_prefix("attenuated-")?
        .strip_suffix(".json")?
        .parse()
        .ok()
}

#[cfg(windows)]
mod apps {
    use std::{
        path::PathBuf,
        sync::{Condvar, Mutex, MutexGuard, TryLockError},
    };

    use super::*;
    use crate::audio_io::AppVolumes;

    /// How often the volumes move while they fade.
    const STEP: Duration = Duration::from_millis(30);
    /// How often applications that started playing, and those moved by hand,
    /// are looked for while the others are down.
    const LOOK: Duration = Duration::from_secs(1);
    /// The thread ends after this long without anyone talking.
    const QUIET: Duration = Duration::from_secs(60);
    /// The longest a call's end waits for the volumes to be put back.
    const END: Duration = Duration::from_millis(500);

    struct Worker {
        running: bool,
        /// Asked to put the volumes back and end.
        ending: bool,
        folder: Option<PathBuf>,
        speaker: Option<String>,
        /// Those that ended while they were low, to put back once they play
        /// again.
        left: Vec<Lowered>,
    }

    static WORKER: Mutex<Worker> = Mutex::new(Worker {
        running: false,
        ending: false,
        folder: None,
        speaker: None,
        left: Vec::new(),
    });
    static CHANGED: Condvar = Condvar::new();
    /// The thread runs; and it sleeps until someone talks. Read by the
    /// call's audio threads, which take the lock only to start or wake it.
    static RUNNING: AtomicBool = AtomicBool::new(false);
    static SLEEPING: AtomicBool = AtomicBool::new(false);

    fn worker() -> MutexGuard<'static, Worker> {
        WORKER.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Called by the call's audio threads, which never wait: with the lock
    /// taken, the next frame, 20 ms later, asks again.
    pub(super) fn wake() {
        let running = RUNNING.load(Ordering::Relaxed);
        if running && !SLEEPING.load(Ordering::Relaxed) {
            return;
        }
        let mut state = match WORKER.try_lock() {
            Ok(state) => state,
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(TryLockError::WouldBlock) => return,
        };
        if state.running {
            // Locked, so a thread about to wait hears it.
            SLEEPING.store(false, Ordering::Relaxed);
            CHANGED.notify_all();
            return;
        }
        if !crate::audio_io::devices() {
            return;
        }
        let started = std::thread::Builder::new()
            .name("backcord-attenuation".into())
            .spawn(run);
        match started {
            Ok(_) => {
                state.running = true;
                state.ending = false;
                RUNNING.store(true, Ordering::Relaxed);
            }
            Err(error) => tracing::warn!(%error, "could not start turning applications down"),
        }
    }

    pub(super) fn plays_on(speaker: Option<&str>) {
        worker().speaker = speaker.map(str::to_owned);
    }

    pub(super) fn end() {
        let mut state = worker();
        if !state.running {
            return;
        }
        state.ending = true;
        SLEEPING.store(false, Ordering::Relaxed);
        CHANGED.notify_all();
        let waited = CHANGED.wait_timeout_while(state, END, |state| state.running);
        drop(waited);
    }

    fn run() {
        let mut fade = Fade::default();
        let mut volumes: Option<AppVolumes> = None;
        let mut looked = Instant::now();
        // What the file holds, so it's written only as that changes.
        let mut kept: Vec<Lowered> = Vec::new();
        loop {
            let by = APPS_BY.load(Ordering::Relaxed);
            let gain = fade.toward(target(by, talking()), STEP);
            let ending = worker().ending;
            if gain < 1.0 && !ending {
                let new = volumes.is_none();
                let lowered = volumes.get_or_insert_with(|| {
                    let mut state = worker();
                    let left = std::mem::take(&mut state.left);
                    AppVolumes::new(state.speaker.clone(), left)
                });
                let look = new || looked.elapsed() >= LOOK;
                if look {
                    lowered.look();
                    looked = Instant::now();
                    let now = lowered.lowered(target(by, true));
                    if now != kept {
                        // Before any goes down.
                        keep(&now);
                        kept = now;
                    }
                }
                // Down and staying there, nothing's asked of Windows.
                if look || gain != lowered.gain() {
                    lowered.set(gain);
                }
                std::thread::sleep(STEP);
                continue;
            }
            // They play as they did.
            if let Some(volumes) = volumes.take() {
                let left = volumes.finish();
                let mut state = worker();
                for gone in left {
                    note_left(&mut state.left, gone);
                }
            }
            let mut state = worker();
            if !state.ending {
                SLEEPING.store(true, Ordering::Relaxed);
                state = CHANGED
                    .wait_timeout_while(state, QUIET, |state| {
                        !state.ending && SLEEPING.load(Ordering::Relaxed)
                    })
                    .unwrap_or_else(PoisonError::into_inner)
                    .0;
                if !state.ending && !SLEEPING.load(Ordering::Relaxed) {
                    continue;
                }
            }
            // Ended by the call, or after a quiet minute. The file goes with
            // the lock let go of; no other thread starts before this says
            // it's done.
            drop(state);
            if !kept.is_empty() {
                keep(&[]);
            }
            let mut state = worker();
            state.running = false;
            state.ending = false;
            SLEEPING.store(false, Ordering::Relaxed);
            RUNNING.store(false, Ordering::Relaxed);
            CHANGED.notify_all();
            return;
        }
    }

    /// Writes the volumes lowered, and those still to put back, for the next
    /// start if this run is killed; no file is left when there are none.
    fn keep(lowered: &[Lowered]) {
        let (folder, all) = {
            let state = worker();
            let Some(folder) = state.folder.clone() else {
                return;
            };
            let all: Vec<Lowered> = lowered.iter().chain(&state.left).cloned().collect();
            (folder, all)
        };
        let path = folder.join(file_name(std::process::id()));
        if all.is_empty() {
            std::fs::remove_file(path).ok();
            return;
        }
        // Beside it, then over it: killed meanwhile, the old one is whole.
        let beside = path.with_extension("tmp");
        let written = serde_json::to_vec(&all)
            .map_err(std::io::Error::from)
            .and_then(|json| std::fs::write(&beside, json))
            .and_then(|()| std::fs::rename(&beside, &path));
        if let Err(error) = written {
            tracing::warn!(%error, "could not note the applications turned down");
        }
    }

    /// The files runs before this one left. One another BACKCORD running
    /// now keeps is its own: its call is going on.
    fn files_left(folder: &Path) -> Vec<PathBuf> {
        let files: Vec<(u32, PathBuf)> = std::fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|file| Some((file_owner(file.file_name().to_str()?)?, file.path())))
            .collect();
        if files.is_empty() {
            return Vec::new();
        }
        let running = AppVolumes::backcords();
        files
            .into_iter()
            .filter(|(owner, _)| *owner == std::process::id() || !running.contains(owner))
            .map(|(_, path)| path)
            .collect()
    }

    pub(super) fn keep_in(folder: &Path) {
        worker().folder = Some(folder.to_owned());
        if !crate::audio_io::devices() {
            return;
        }
        let folder = folder.to_owned();
        let started = std::thread::Builder::new()
            .name("backcord-attenuation-back".into())
            .spawn(move || {
                let files = files_left(&folder);
                if files.is_empty() {
                    return;
                }
                let left: Vec<Lowered> = files
                    .iter()
                    .filter_map(|path| std::fs::read(path).ok())
                    .filter_map(|json| serde_json::from_slice::<Vec<Lowered>>(&json).ok())
                    .flatten()
                    .collect();
                let (back, waiting) = AppVolumes::put_back(&left);
                tracing::info!(
                    left = left.len(),
                    back,
                    waiting = waiting.len(),
                    "put back the applications a run before left turned down"
                );
                // Those that don't play now wait for when they do.
                let running = {
                    let mut state = worker();
                    for gone in waiting {
                        note_left(&mut state.left, gone);
                    }
                    state.running
                };
                // A call going on already writes them with its own.
                if !running {
                    keep(&[]);
                }
                let own = folder.join(file_name(std::process::id()));
                for path in files.iter().filter(|path| **path != own) {
                    std::fs::remove_file(path).ok();
                }
            });
        if let Err(error) = started {
            tracing::warn!(%error, "could not put the applications' volumes back");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_goes_down_fast_and_comes_back_slowly() {
        let mut fade = Fade::default();
        let step = Duration::from_millis(30);
        assert!((fade.toward(0.4, step) - 0.8).abs() < 1e-5);
        for _ in 0..5 {
            fade.toward(0.4, step);
        }
        assert_eq!(fade.gain(), 0.4, "no lower than asked");
        let up = fade.toward(1.0, step);
        assert!(up > 0.4 && up < 0.45, "{up}");
        for _ in 0..30 {
            fade.toward(1.0, step);
        }
        assert_eq!(fade.gain(), 1.0);
    }

    #[test]
    fn it_holds_between_words() {
        assert!(!within_hold(0, 10), "nobody has talked yet");
        assert!(within_hold(1, 0), "talked as it started");
        assert!(within_hold(1001, 1400));
        assert!(!within_hold(1001, 1500));
        assert_eq!(target(60, false), 1.0);
        assert!((target(60, true) - 0.4).abs() < 1e-6);
        assert_eq!(target(100, true), 0.0);
        assert_eq!(down_now(60, 1001, 1400), 60);
        assert_eq!(down_now(60, 1001, 1500), 0, "the streams come back");
    }

    #[test]
    fn a_volume_moved_by_hand_since_isnt_put_back() {
        let lowered = Lowered {
            session: "game".into(),
            original: 0.8,
            lowest: 0.4,
        };
        assert_eq!(lowered.left_at(0.4), Some(0.8));
        assert_eq!(lowered.left_at(0.6), Some(0.8), "killed as it faded");
        assert_eq!(lowered.left_at(0.8), None, "already back");
        assert_eq!(lowered.left_at(0.2), None, "someone's own choice");
        assert_eq!(lowered.left_at(1.0), None);
    }

    #[test]
    fn one_moved_by_hand_while_low_isnt_pushed_down_again() {
        // Within what it can be lowered to: its own volume follows.
        let (original, by_hand) = moved(0.2, 0.4);
        assert!((original - 0.5).abs() < 1e-6 && !by_hand);
        // Above it, it stays where it was put, and isn't taken for full.
        assert_eq!(moved(0.6, 0.4), (0.6, true));
        assert_eq!(moved(0.8, 0.4), (0.8, true));
        // Silenced, it says nothing of what it was.
        assert_eq!(moved(0.3, 0.0), (0.3, true));
        assert_eq!(moved(0.7, 1.0), (0.7, false), "before it goes down");
    }

    #[test]
    fn an_application_that_ended_low_comes_back_as_it_was() {
        let game = Lowered {
            session: "game".into(),
            original: 0.8,
            lowest: 0.32,
        };
        let mut left = Vec::new();
        note_left(&mut left, game.clone());
        note_left(&mut left, game.clone());
        assert_eq!(left.len(), 1);
        assert_eq!(found(&mut left, "music", 0.32), None);
        assert_eq!(found(&mut left, "game", 0.32), Some(game.clone()));
        assert!(left.is_empty(), "put back once");
        // Windows had its volume right after all, or someone moved it.
        note_left(&mut left, game);
        assert_eq!(found(&mut left, "game", 0.8), None);
        assert!(left.is_empty());
        for index in 0..MOST_LEFT + 5 {
            note_left(
                &mut left,
                Lowered {
                    session: index.to_string(),
                    original: 1.0,
                    lowest: 0.5,
                },
            );
        }
        assert_eq!(left.len(), MOST_LEFT);
        assert_eq!(left[0].session, "5", "the oldest go");
    }

    #[test]
    fn an_application_left_alone_is_known_in_any_case() {
        spare(&["Spotify".into()]);
        assert!(spares("spotify") && spares("Spotify"));
        assert!(!spares("chrome"));
        spare(&[]);
        assert!(!spares("spotify"));
    }

    #[test]
    fn each_backcord_keeps_a_file_of_its_own() {
        assert_eq!(file_owner(&file_name(4242)), Some(4242));
        assert_ne!(file_name(1), file_name(2));
        for other in ["attenuated.json", "attenuated-1.tmp", "layout.json"] {
            assert_eq!(file_owner(other), None);
        }
    }
}
