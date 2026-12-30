//! Lightweight game detection on Linux, Windows and macOS. Only executable
//! identity is refreshed; no CPU, memory, I/O, environment or thread metrics.

use crate::api::Api;
use anyhow::Result;
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, hash_map::DefaultHasher},
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
use tokio::sync::watch;

mod broadcasters;
mod catalog;
pub mod custom_games;
mod steam;
pub use broadcasters::broadcasting;
use catalog::{Catalog, GameInfo};

const STEAM_INTERVAL: Duration = Duration::from_secs(60);

/// How often the running processes are looked at: every 15 seconds, or
/// every half second against the test server, where detection runs only
/// for tests that ask for it, so they don't wait out the scans.
fn interval() -> Duration {
    if crate::client::test_server().is_some() {
        Duration::from_millis(500)
    } else {
        Duration::from_secs(15)
    }
}

/// The system's build number, as Windows counts it: 26200, say. None
/// where the kernel's version isn't a number alone.
pub fn system_build() -> Option<u32> {
    System::kernel_version()?.parse().ok()
}

/// Discord's list of the games it detects, read anew, with each that has
/// a Windows executable, for BadgeFarmer.
pub(crate) async fn windows_games(api: &Api) -> Result<Vec<crate::badge_farm::FarmGame>> {
    let temp = tokio::task::spawn_blocking(tempfile::NamedTempFile::new).await??;
    let answer = tokio::time::timeout(
        Duration::from_secs(60),
        api.detectable_games(temp.reopen()?, None),
    )
    .await??;
    if !matches!(answer, crate::api::GameList::Written(_)) {
        anyhow::bail!("Discord didn't send its game list.");
    }
    let games = tokio::task::spawn_blocking(move || catalog::windows_games(temp.path())).await??;
    Ok(games
        .into_iter()
        .map(|(id, name, exe)| crate::badge_farm::FarmGame { id, name, exe })
        .collect())
}

/// What the last look at the running processes found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Scan {
    /// Every game running, by name, the one that shows first.
    pub games: Arc<[String]>,
    /// A look was had, or none is to come: until then no game found says
    /// nothing.
    pub looked: bool,
}

/// Looks for games until the receivers go: the one that shows on the
/// profile, and every one running.
pub(crate) fn start(api: Arc<Api>) -> (watch::Receiver<Option<Arc<Value>>>, watch::Receiver<Scan>) {
    let (shown, receiver) = watch::channel(None);
    let (scans, scanned) = watch::channel(Scan::default());
    tokio::spawn(async move {
        let custom = std::env::var_os("BACKCORD_DISCORD_GAMES_FILE").map(PathBuf::from);
        let isolated_cache = std::env::var_os("BACKCORD_DISCORD_GAMES_CACHE").is_some();
        let disabled = std::env::var_os("BACKCORD_DISCORD_GAME_DETECTION")
            .is_some_and(|v| v == "0")
            || (crate::client::test_server().is_some() && custom.is_none() && !isolated_cache);
        let none = Scan {
            looked: true,
            ..Scan::default()
        };
        if disabled || !sysinfo::IS_SUPPORTED_SYSTEM {
            scans.send_replace(none);
            shown.closed().await;
            return;
        }
        if let Err(error) = run(api, custom, &shown, &scans, custom_games::subscribe()).await {
            tracing::warn!(%error, "automatic game detection stopped");
        }
        scans.send_replace(none);
        shown.send_replace(None);
    });
    (receiver, scanned)
}

async fn run(
    api: Arc<Api>,
    custom: Option<PathBuf>,
    shown: &watch::Sender<Option<Arc<Value>>>,
    scans: &watch::Sender<Scan>,
    mut custom_games: watch::Receiver<Vec<custom_games::CustomGame>>,
) -> Result<()> {
    let cache = std::env::var_os("BACKCORD_DISCORD_GAMES_CACHE")
        .map(PathBuf::from)
        .or_else(crate::cache::games_file);
    let path = custom.clone().or_else(|| cache.clone());
    let (initial, age) = tokio::task::spawn_blocking(move || {
        let age = path.as_deref().and_then(catalog::age);
        let catalog = path.as_ref().and_then(|p| match Catalog::read(p) {
            Ok(catalog) => Some(catalog),
            Err(error) => {
                tracing::debug!(%error, "no cached game catalogue");
                None
            }
        });
        let age = age.filter(|_| catalog.is_some());
        (catalog.unwrap_or_default(), age)
    })
    .await?;
    let mut detector = Detector::new(initial, steam::roots());
    detector.set_executables(&custom_games.borrow_and_update());
    let mut ticks = tokio::time::interval(interval());
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    // A list from the cache is asked for again once it's a day old, and
    // comes again only if it changed.
    let mut cached = age.is_some();
    let mut due = custom.is_none() && age.is_none_or(|age| age >= catalog::MAX_AGE);
    let mut refresh = Box::pin(catalog::refresh(&api, cache.clone(), cached));
    let mut next_refresh =
        Instant::now() + age.map_or(catalog::MAX_AGE, |age| catalog::MAX_AGE.saturating_sub(age));
    loop {
        tokio::select! {
            biased;
            () = shown.closed() => return Ok(()),
            result = custom_games.changed() => {
                if result.is_err() { return Ok(()); }
                detector.set_executables(&custom_games.borrow_and_update());
                ticks.reset_immediately();
            }
            result = &mut refresh, if due => {
                let success = result.is_ok();
                match result {
                    Ok(catalog::Refreshed::New(catalog)) => {
                        detector.replace_catalog(catalog);
                        cached = true;
                    }
                    Ok(catalog::Refreshed::Unchanged) => {}
                    Err(error) => tracing::warn!(%error, "could not refresh game catalogue; using cache"),
                }
                due = false;
                next_refresh = Instant::now() + if success { catalog::MAX_AGE } else { Duration::from_secs(3600) };
            }
            _ = ticks.tick() => {
                if custom.is_none() && !due && Instant::now() >= next_refresh {
                    refresh = Box::pin(catalog::refresh(&api, cache.clone(), cached));
                    due = true;
                }
                let scanned = tokio::task::spawn_blocking(move || {
                    let activity = detector.scan(crate::service::now_ms());
                    (detector, activity)
                }).await?;
                detector = scanned.0;
                scans.send_if_modified(|last| {
                    let changed = !last.looked || last.games != detector.running;
                    if changed {
                        *last = Scan { games: detector.running.clone(), looked: true };
                    }
                    changed
                });
                shown.send_if_modified(|previous| {
                    if *previous == scanned.1 { false } else { *previous = scanned.1; true }
                });
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Identity {
    pid: u32,
    started: u64,
}

/// How long a process is asked for its path and its user at each scan, in
/// seconds, while it doesn't tell both, and how often after: it's likely a
/// protected one, which never does.
const SETTLE: u64 = 60;

/// Whether a process is asked for its path and its user once, not at each
/// scan: on Windows, where one keeps its program while it runs. Elsewhere
/// exec() gives the same process another.
const ASKED_ONCE: bool = cfg!(target_os = "windows");

/// A process whose path and user are known, or likely never will be: while
/// the same one runs, it isn't asked for them again before `until`.
struct Settled {
    started: u64,
    name: u64,
    /// In Unix seconds.
    until: u64,
}

impl Settled {
    fn is(&self, process: &sysinfo::Process) -> bool {
        self.started == process.start_time() && self.name == name_hash(process)
    }
}

fn name_hash(process: &sysinfo::Process) -> u64 {
    let mut hash = DefaultHasher::new();
    process.name().hash(&mut hash);
    hash.finish()
}

/// Until when a process started at `started`, asked for its `path` and its
/// user at `now`, isn't asked again, all in seconds; none for the next scan,
/// as one just started may not have a path yet.
fn settled_until(path: Option<&Path>, user_known: bool, started: u64, now: u64) -> Option<u64> {
    if user_known && path.is_some_and(|path| !path.as_os_str().is_empty()) {
        return Some(u64::MAX);
    }
    (now.saturating_sub(started) >= SETTLE).then_some(now + SETTLE)
}

struct Known {
    started: u64,
    fingerprint: u64,
    game: Option<Arc<GameInfo>>,
    generation: u64,
}

#[derive(Clone)]
struct Found {
    identity: Identity,
    game: Arc<GameInfo>,
}

struct Active {
    found: Found,
    missed: u8,
    activity: Arc<Value>,
}

#[derive(Default)]
struct Selection {
    active: Option<Active>,
}

impl Selection {
    fn update(
        &mut self,
        candidates: impl IntoIterator<Item = Found>,
        now_ms: u64,
    ) -> Option<Arc<Value>> {
        let mut current_found = false;
        let next = candidates
            .into_iter()
            .inspect(|found| {
                current_found |= self.active.as_ref().is_some_and(|active| {
                    found.identity == active.found.identity && found.game == active.found.game
                });
            })
            .max_by_key(|f| (f.identity.started, f.identity.pid));
        if let Some(active) = &mut self.active {
            if current_found {
                active.missed = 0;
                return Some(active.activity.clone());
            }
            active.missed += 1;
            if active.missed < 2 {
                return Some(active.activity.clone());
            }
        }
        self.active = next.map(|found| {
            let started = found
                .identity
                .started
                .checked_mul(1000)
                .filter(|t| *t > 0 && *t <= now_ms)
                .unwrap_or(now_ms);
            let mut value = json!({"type":0,"name":found.game.name,"timestamps":{"start":started}});
            if let Some(id) = &found.game.id {
                value["application_id"] = json!(id.to_string());
            }
            Active {
                found,
                missed: 0,
                activity: Arc::new(value),
            }
        });
        self.active.as_ref().map(|active| active.activity.clone())
    }
}

/// Every game running, each kept through one scan that misses it as
/// [`Selection`] keeps the one that shows.
#[derive(Default)]
struct Present {
    /// Each, and whether the last scan missed it.
    games: Vec<(Found, bool)>,
}

impl Present {
    fn update(&mut self, seen: &[Found]) {
        let same = |a: &Found, b: &Found| a.identity == b.identity && a.game == b.game;
        self.games.retain_mut(|(found, missed)| {
            let gone = !seen.iter().any(|now| same(now, found));
            let kept = !(gone && *missed);
            *missed = gone;
            kept
        });
        for now in seen {
            if !self.games.iter().any(|(found, _)| same(found, now)) {
                self.games.push((now.clone(), false));
            }
        }
        // The one started last first, as the one that shows is chosen.
        self.games.sort_by_key(|(found, _)| {
            std::cmp::Reverse((found.identity.started, found.identity.pid))
        });
    }

    /// Their names, each once, `shown` before the others.
    fn names(&self, shown: Option<&str>) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        let all = self.games.iter().map(|(found, _)| &*found.game.name);
        for name in shown.into_iter().chain(all) {
            if !names
                .iter()
                .any(|known| crate::own_activity::same_name(known, name))
            {
                names.push(name.to_owned());
            }
        }
        names
    }
}

struct Detector {
    /// How many processes the last scan saw.
    seen: usize,
    catalog: Catalog,
    steam: steam::Steam,
    steam_roots: Vec<PathBuf>,
    /// What Steam's manifests said when last read.
    manifests: steam::Manifests,
    next_steam: Instant,
    known: HashMap<u32, Known>,
    /// The processes, this user's and others', not asked again
    /// ([`ASKED_ONCE`]), and the generation they were asked in: what's to
    /// be recognised anew needs its path again.
    settled: HashMap<u32, Settled>,
    settled_in: u64,
    /// This user, as BACKCORD's own process says.
    me: Option<sysinfo::Uid>,
    selection: Selection,
    present: Present,
    /// The names of every game running, as the last scan left them.
    running: Arc<[String]>,
    generation: u64,
    executables: Vec<(String, Arc<GameInfo>)>,
}

/// A custom game's executable as a running process names it: a path,
/// through a junction or a symbolic link, the file it reaches, as the
/// system gives a process's path; a bare file name as it is, as is a path
/// to nothing there now.
fn resolved(executable: &str) -> String {
    if !executable.contains(['/', '\\']) {
        return executable.to_owned();
    }
    std::fs::canonicalize(executable).map_or_else(
        |_| executable.to_owned(),
        |path| path.to_string_lossy().into_owned(),
    )
}

fn custom_match(
    entries: &[(String, Arc<GameInfo>)],
    path: &str,
    windows: bool,
) -> Option<Arc<GameInfo>> {
    if entries.is_empty() {
        return None;
    }
    let normalize = |s: &str| {
        let mut path = s.replace('\\', "/").to_lowercase();
        if path.starts_with("//?/unc/") {
            path.replace_range(..8, "//");
        } else if path.starts_with("//?/") {
            path.drain(..4);
        }
        path
    };
    let actual = if windows {
        std::borrow::Cow::Owned(normalize(path))
    } else {
        std::borrow::Cow::Borrowed(path)
    };
    entries.iter().find_map(|(executable, game)| {
        let expected = if windows {
            std::borrow::Cow::Owned(normalize(executable))
        } else {
            std::borrow::Cow::Borrowed(executable.as_str())
        };
        let matches = if expected.contains('/') {
            expected == actual
        } else {
            actual.rsplit('/').next() == Some(expected.as_ref())
        };
        matches.then(|| game.clone())
    })
}

fn fingerprint(process: &sysinfo::Process) -> u64 {
    let mut hash = DefaultHasher::new();
    process.name().hash(&mut hash);
    process.exe().hash(&mut hash);
    hash.finish()
}

fn is_wine(process: &sysinfo::Process) -> bool {
    if !cfg!(target_os = "linux") {
        return false;
    }
    let name = process
        .exe()
        .and_then(|path| path.file_name())
        .unwrap_or_else(|| process.name())
        .to_string_lossy();
    name.starts_with("wine")
        || process
            .name()
            .to_string_lossy()
            .to_ascii_lowercase()
            .ends_with(".exe")
}

fn ignored(path: &str) -> bool {
    let file = path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
        .to_ascii_lowercase();
    matches!(
        file.as_str(),
        "steam"
            | "steam.exe"
            | "steamwebhelper"
            | "steamwebhelper.exe"
            | "wine"
            | "wine64"
            | "wine-preloader"
            | "wine64-preloader"
            | "wineserver"
            | "crashpad_handler"
            | "crashpad_handler.exe"
            | "unitycrashhandler64.exe"
            | "unitycrashhandler32.exe"
            | "explorer.exe"
            | "services.exe"
            | "winedevice.exe"
            | "rundll32.exe"
            | "conhost.exe"
            | "start.exe"
    ) || file.starts_with("easyanticheat")
        || file.starts_with("eac_launcher")
        || file.starts_with("battleye")
        || file.starts_with("beservice")
}

fn wine_executable(args: &[std::ffi::OsString]) -> Option<String> {
    args.iter()
        .map(|arg| arg.to_string_lossy())
        .find_map(|arg| {
            let path = arg.trim_matches('"');
            (!path.starts_with('-') && path.to_ascii_lowercase().ends_with(".exe"))
                .then(|| path.to_owned())
        })
}

impl Detector {
    fn new(catalog: Catalog, steam_roots: Vec<PathBuf>) -> Self {
        // sysinfo normally caches an open /proc/<pid>/stat fd for each process.
        // Detection runs infrequently, so keep no such per-process file handles.
        #[cfg(target_os = "linux")]
        sysinfo::set_open_files_limit(0);
        Self {
            seen: 0,
            catalog,
            steam: steam::Steam::default(),
            steam_roots,
            manifests: steam::Manifests::default(),
            next_steam: Instant::now(),
            known: HashMap::new(),
            settled: HashMap::new(),
            settled_in: 0,
            me: None,
            selection: Selection::default(),
            present: Present::default(),
            running: Arc::default(),
            generation: 0,
            executables: Vec::new(),
        }
    }

    fn replace_catalog(&mut self, catalog: Catalog) {
        self.catalog = catalog;
        self.generation = self.generation.wrapping_add(1);
        // Steam's games are looked up again in the new catalogue.
        self.steam = steam::Steam::default();
        self.next_steam = Instant::now();
    }

    fn set_executables(&mut self, entries: &[custom_games::CustomGame]) {
        self.executables = entries
            .iter()
            .filter(|game| !game.executable.trim().is_empty() && !game.name.trim().is_empty())
            .map(|game| {
                (
                    resolved(game.executable.trim()),
                    Arc::new(GameInfo {
                        id: None,
                        name: game.name.trim().into(),
                    }),
                )
            })
            .collect();
        self.generation = self.generation.wrapping_add(1);
        self.selection = Selection::default();
        self.present = Present::default();
    }

    /// Lists the processes into `system`, each with its path and its user
    /// but for the settled ([`Self::settled`]) at `now`, in Unix seconds;
    /// returns those just asked.
    fn list(&mut self, system: &mut System, now: u64) -> Vec<sysinfo::Pid> {
        let names = ProcessRefreshKind::nothing().without_tasks();
        let whole = names
            // A launcher can exec() a game with the same PID/start time.
            // One executable lookup per scan avoids stale sysinfo paths.
            .with_exe(UpdateKind::Always)
            .with_user(UpdateKind::OnlyIfNotSet);
        if !ASKED_ONCE {
            system.refresh_processes_specifics(ProcessesToUpdate::All, true, whole);
            return Vec::new();
        }
        system.refresh_processes_specifics(ProcessesToUpdate::All, true, names);
        if self.settled_in != self.generation {
            self.settled.clear();
            self.settled_in = self.generation;
        }
        self.settled.retain(|pid, settled| {
            now < settled.until
                && system
                    .process(sysinfo::Pid::from_u32(*pid))
                    .is_some_and(|process| settled.is(process))
        });
        let ask: Vec<sysinfo::Pid> = system
            .processes()
            .keys()
            .filter(|pid| !self.settled.contains_key(&pid.as_u32()))
            .copied()
            .collect();
        if !ask.is_empty() {
            system.refresh_processes_specifics(ProcessesToUpdate::Some(&ask), false, whole);
        }
        ask
    }

    fn scan(&mut self, now_ms: u64) -> Option<Arc<Value>> {
        if Instant::now() >= self.next_steam {
            if let Some(steam) = steam::Steam::load(
                &self.steam_roots,
                &self.catalog,
                &self.steam,
                &mut self.manifests,
            ) {
                self.steam = steam;
                self.generation = self.generation.wrapping_add(1);
            }
            self.next_steam = Instant::now() + STEAM_INTERVAL;
        }
        // A table of every process for this scan only: what lasts between
        // scans is what BACKCORD learned of each, in `known`.
        let mut system = System::new();
        let asked = self.list(&mut system, now_ms / 1000);
        broadcasters::note(&system);
        if self.me.is_none() {
            self.me = sysinfo::get_current_pid()
                .ok()
                .and_then(|pid| system.process(pid))
                .and_then(|p| p.user_id())
                .cloned();
        }
        let me = self.me.clone();
        // Fetch command lines only for new Wine processes or catalogue rules
        // that explicitly require arguments. Never read process environments.
        let arguments: Vec<_> = system
            .processes()
            .iter()
            .filter_map(|(pid, process)| {
                if self.settled.contains_key(&pid.as_u32())
                    || me
                        .as_ref()
                        .zip(process.user_id())
                        .is_some_and(|(me, other)| me != other)
                {
                    return None;
                }
                let known = self.known.get(&pid.as_u32());
                let changed = known.is_none_or(|known| {
                    known.started != process.start_time()
                        || known.fingerprint != fingerprint(process)
                });
                // Warm scans do no name normalization or catalogue lookup for
                // unchanged processes. A new catalogue can introduce an
                // argument-dependent rule for an already running executable.
                if !changed && known.is_some_and(|known| known.generation == self.generation) {
                    return None;
                }
                let needs = is_wine(process)
                    || process
                        .exe()
                        .is_some_and(|path| self.catalog.needs_arguments(&path.to_string_lossy()));
                needs.then_some(*pid)
            })
            .collect();
        if !arguments.is_empty() {
            system.refresh_processes_specifics(
                ProcessesToUpdate::Some(&arguments),
                false,
                ProcessRefreshKind::nothing()
                    .without_tasks()
                    .with_cmd(UpdateKind::Always)
                    .with_cwd(UpdateKind::Always),
            );
        }
        self.known.retain(|pid, _| {
            system
                .process(sysinfo::Pid::from_u32(*pid))
                .is_some_and(|process| {
                    me.as_ref()
                        .zip(process.user_id())
                        .is_none_or(|(me, other)| me == other)
                })
        });
        // The processes new or changed since the last scan, and what each
        // runs: for Wine, the Windows program in its command line.
        let mut due = Vec::new();
        self.seen = system.processes().len();
        for (pid, process) in system.processes() {
            // A settled one is as `known` has it, or another user's.
            if self.settled.contains_key(&pid.as_u32())
                || me
                    .as_ref()
                    .zip(process.user_id())
                    .is_some_and(|(me, other)| me != other)
            {
                continue;
            }
            let started = process.start_time();
            let fingerprint = fingerprint(process);
            let unchanged = self.known.get(&pid.as_u32()).is_some_and(|known| {
                known.started == started
                    && known.fingerprint == fingerprint
                    && known.generation == self.generation
            });
            if unchanged {
                continue;
            }
            let wine = is_wine(process);
            let path = if wine {
                wine_executable(process.cmd())
            } else {
                process.exe().map(|p| p.to_string_lossy().into_owned())
            };
            due.push((*pid, started, fingerprint, wine, path));
        }
        // One read of the catalogue for all the names it has rules for.
        let windows = cfg!(target_os = "windows");
        self.catalog
            .prepare(due.iter().filter_map(|(_, _, _, wine, path)| {
                path.as_deref()
                    .filter(|path| !ignored(path))
                    .map(|path| (path, *wine || windows))
            }));
        for (pid, started, fingerprint, wine, path) in due {
            let Some(process) = system.process(pid) else {
                continue;
            };
            let game = path.and_then(|path| {
                custom_match(&self.executables, &path, wine || windows).or_else(|| {
                    if ignored(&path) {
                        return None;
                    }
                    self.catalog
                        .matches(&path, process.cmd(), wine || windows)
                        .or_else(|| self.steam.matches(&path))
                        .or_else(|| {
                            let cwd = process.cwd().filter(|_| wine)?;
                            self.steam.matches(&cwd.to_string_lossy())
                        })
                })
            });
            self.known.insert(
                pid.as_u32(),
                Known {
                    started,
                    fingerprint,
                    game,
                    generation: self.generation,
                },
            );
        }
        for pid in asked {
            if let Some(process) = system.process(pid)
                && let Some(until) = settled_until(
                    process.exe(),
                    process.user_id().is_some(),
                    process.start_time(),
                    now_ms / 1000,
                )
            {
                let settled = Settled {
                    started: process.start_time(),
                    name: name_hash(process),
                    until,
                };
                self.settled.insert(pid.as_u32(), settled);
            }
        }
        let found: Vec<Found> = self
            .known
            .iter()
            .filter_map(|(&pid, known)| {
                known.game.as_ref().map(|game| Found {
                    identity: Identity {
                        pid,
                        started: known.started,
                    },
                    game: game.clone(),
                })
            })
            .collect();
        self.present.update(&found);
        let shown = self.selection.update(found, now_ms);
        let names = self
            .present
            .names(shown.as_ref().and_then(|shown| shown["name"].as_str()));
        if *self.running != *names {
            self.running = names.into();
        }
        shown
    }
}

/// A standalone diagnostic used to measure real scans, without a Discord
/// connection, CPU sampling, background sleeps or printing the process list.
#[derive(Serialize)]
pub struct Measurement {
    pub rules: usize,
    pub processes: usize,
    pub samples: usize,
    pub cold_scan_ms: f64,
    pub warm_mean_ms: f64,
    pub warm_p95_ms: f64,
    /// The heap in use before the catalogue loads and after the scans, as
    /// glibc counts it.
    pub heap_before_kib: Option<u64>,
    pub heap_after_kib: Option<u64>,
}

fn heap_kib() -> Option<u64> {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        // SAFETY: mallinfo2 only reads the allocator's counters.
        let info = unsafe { libc::mallinfo2() };
        Some(((info.uordblks + info.hblkhd) / 1024) as u64)
    }
    #[cfg(not(all(target_os = "linux", target_env = "gnu")))]
    {
        None
    }
}

pub fn measure(path: &Path, samples: usize) -> Result<Measurement> {
    anyhow::ensure!(
        (1..=1000).contains(&samples),
        "samples must be between 1 and 1000"
    );
    let heap_before_kib = heap_kib();
    let catalog = Catalog::read(path)?;
    let rules = catalog.rule_count();
    let mut detector = Detector::new(catalog, steam::roots());
    let started = Instant::now();
    detector.scan(crate::service::now_ms());
    let cold_scan_ms = started.elapsed().as_secs_f64() * 1000.;
    let mut timings = Vec::with_capacity(samples);
    for _ in 0..samples {
        let started = Instant::now();
        detector.scan(crate::service::now_ms());
        timings.push(started.elapsed().as_secs_f64() * 1000.);
    }
    timings.sort_by(f64::total_cmp);
    Ok(Measurement {
        rules,
        processes: detector.seen,
        samples,
        cold_scan_ms,
        warm_mean_ms: timings.iter().sum::<f64>() / samples as f64,
        warm_p95_ms: timings[(samples * 95 / 100).min(samples - 1)],
        heap_before_kib,
        heap_after_kib: heap_kib(),
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn custom_executables_match_names_or_exact_paths() {
        let title = Arc::new(GameInfo {
            id: None,
            name: "Custom".into(),
        });
        let names = vec![("Game.exe".into(), title.clone())];
        assert!(custom_match(&names, "C:\\Games\\GAME.EXE", true).is_some());
        assert!(custom_match(&names, "/games/game.exe", false).is_none());
        assert!(custom_match(&names, "/games/OtherGame.exe", true).is_none());
        let paths = vec![("C:\\Games\\Game.exe".into(), title.clone())];
        assert!(custom_match(&paths, "\\\\?\\C:\\Games\\GAME.exe", true).is_some());
        assert!(custom_match(&paths, "C:\\Other\\Game.exe", true).is_none());
        let unc = vec![("\\\\server\\games\\game.exe".into(), title.clone())];
        assert!(custom_match(&unc, "\\\\?\\UNC\\SERVER\\games\\GAME.exe", true).is_some());
        let unix = vec![("/games/game".into(), title)];
        assert!(custom_match(&unix, "/games/game", false).is_some());
        assert!(custom_match(&unix, "/other/games/game", false).is_none());
    }

    fn found(pid: u32, started: u64, name: &str) -> Found {
        Found {
            identity: Identity { pid, started },
            game: Arc::new(GameInfo {
                id: Some(42),
                name: name.into(),
            }),
        }
    }

    #[test]
    fn detection_is_stable_tolerates_one_miss_and_distinguishes_reused_pids() {
        let mut state = Selection::default();
        let first = state.update(vec![found(10, 100, "Game")], 300_000).unwrap();
        assert_eq!(first["timestamps"]["start"], 100_000);
        let unchanged = state
            .update(
                vec![found(10, 100, "Game"), found(20, 200, "Other")],
                300_000,
            )
            .unwrap();
        assert!(
            Arc::ptr_eq(&first, &unchanged),
            "no new JSON while the game is unchanged"
        );
        assert_eq!(state.update(vec![], 300_000), Some(first.clone()));
        assert_eq!(
            state.update(vec![found(10, 100, "Game")], 300_000),
            Some(first.clone())
        );
        assert_eq!(
            state.update(vec![found(10, 200, "Game")], 300_000),
            Some(first)
        );
        let restarted = state.update(vec![found(10, 200, "Game")], 300_000).unwrap();
        assert_eq!(restarted["timestamps"]["start"], 200_000);
        assert!(state.update(vec![], 300_000).is_some());
        assert!(state.update(vec![], 300_000).is_none());
    }

    #[test]
    fn ignores_runtime_helpers_launchers_and_anti_cheat() {
        for path in [
            "/usr/bin/wine64",
            "C:\\Windows\\explorer.exe",
            "/games/game/EasyAntiCheat_EOS.exe",
            "/games/game/UnityCrashHandler64.exe",
        ] {
            assert!(ignored(path), "{path}");
        }
        assert!(!ignored("/games/Game/game.exe"));
        assert!(!ignored("/games/Factorio/bin/x64/factorio"));
    }

    #[test]
    fn wine_uses_the_game_executable_and_preserves_spaces() {
        let args = [
            "/usr/bin/wine64",
            "--debug=helper.exe",
            "\"C:\\Program Files\\Game\\Game.EXE\"",
            "--fullscreen",
        ]
        .map(std::ffi::OsString::from);
        assert_eq!(
            wine_executable(&args).as_deref(),
            Some("C:\\Program Files\\Game\\Game.EXE")
        );
        assert!(wine_executable(&[std::ffi::OsString::from("/usr/bin/wineserver")]).is_none());
    }

    #[test]
    fn fixture_process() {
        if std::env::var_os("BACKCORD_TEST_GAME_FIXTURE").is_none() {
            return;
        }
        use std::io::Read;
        let _ = std::io::stdin().read_exact(&mut [0_u8]);
    }

    struct Child(std::process::Child);
    impl Drop for Child {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    fn custom(executable: &str, name: &str) -> custom_games::CustomGame {
        custom_games::CustomGame {
            executable: executable.into(),
            name: name.into(),
        }
    }

    /// Real processes under a game's name each, and the detection that
    /// finds them.
    pub(crate) struct Games {
        detector: Detector,
        children: Vec<Child>,
        _folder: tempfile::TempDir,
    }

    impl Games {
        /// Starts one process for each of `titles`.
        pub(crate) fn start(titles: &[&str]) -> Self {
            let executable = std::env::current_exe().unwrap();
            let folder = tempfile::tempdir_in(executable.parent().unwrap()).unwrap();
            let mut detector = Detector::new(Catalog::default(), Vec::new());
            let (mut children, mut named) = (Vec::new(), Vec::new());
            for (at, title) in titles.iter().enumerate() {
                let file = format!("backcord_game_{at}{}", std::env::consts::EXE_SUFFIX);
                let game = folder.path().join(file);
                std::fs::hard_link(&executable, &game).unwrap();
                children.push(Child(
                    std::process::Command::new(&game)
                        .args(["--exact", "game_detection::tests::fixture_process"])
                        .env("BACKCORD_TEST_GAME_FIXTURE", "1")
                        .stdin(std::process::Stdio::piped())
                        .stdout(std::process::Stdio::null())
                        .spawn()
                        .unwrap(),
                ));
                named.push(custom(&game.to_string_lossy(), title));
            }
            detector.set_executables(&named);
            Self {
                detector,
                children,
                _folder: folder,
            }
        }

        /// A look at the processes, as detection has it.
        pub(crate) fn scan(&mut self) -> Scan {
            self.detector.scan(crate::service::now_ms());
            Scan {
                games: self.detector.running.clone(),
                looked: true,
            }
        }

        /// Ends the process of the title at `at`.
        pub(crate) fn end(&mut self, at: usize) {
            self.children[at].0.kill().unwrap();
            self.children[at].0.wait().unwrap();
        }
    }

    #[test]
    fn every_game_running_is_named_while_one_shows() {
        let mut games = Games::start(&["First", "Second"]);
        let scan = games.scan();
        let shown = games.detector.scan(crate::service::now_ms()).unwrap();
        assert_eq!(scan.games.len(), 2, "{scan:?}");
        assert_eq!(shown["name"], scan.games[0].as_str(), "the one shown first");
        let second = usize::from(scan.games[0] == "First");
        // The one that doesn't show closes: gone after two scans.
        games.end(second);
        assert_eq!(games.scan().games.len(), 2, "one scan may miss it");
        let left = games.scan();
        assert_eq!(*left.games, [scan.games[0].clone()]);
        games.end(1 - second);
        games.scan();
        assert!(games.scan().games.is_empty());
    }

    #[test]
    fn a_process_settles_once_its_path_and_user_are_known() {
        let path = Path::new("C:\\Games\\Game.exe");
        assert_eq!(settled_until(Some(path), true, 100, 101), Some(u64::MAX));
        // Just started: Windows has no path for it yet, or none of its user.
        assert_eq!(settled_until(Some(Path::new("")), true, 100, 101), None);
        assert_eq!(settled_until(None, true, 100, 101), None);
        assert_eq!(settled_until(Some(path), false, 100, 101), None);
        // Protected ones, some without even a start, are asked now and then.
        let old = 100 + SETTLE;
        assert_eq!(settled_until(None, false, 100, old), Some(old + SETTLE));
        assert_eq!(settled_until(None, false, 0, old), Some(old + SETTLE));
    }

    /// Asking each process once finds what asking all of them at each scan
    /// does, as games start, change name and end.
    #[test]
    #[cfg(target_os = "windows")]
    fn processes_asked_once_are_recognised_as_when_asked_each_time() {
        let mut games = Games::start(&["First", "Second"]);
        let anew = |games: &Games| {
            let mut detector = Detector::new(Catalog::default(), Vec::new());
            detector.executables = games.detector.executables.clone();
            detector.scan(crate::service::now_ms());
            detector.running.clone()
        };
        // The one started last leads, and both may have the same second.
        let sorted = |names: &[String]| {
            let mut names = names.to_vec();
            names.sort();
            names
        };
        for _ in 0..3 {
            assert_eq!(sorted(&games.scan().games), ["First", "Second"]);
            assert_eq!(sorted(&anew(&games)), ["First", "Second"]);
        }
        let first = games.children[0].0.id();
        assert!(games.detector.settled.contains_key(&first), "asked no more");
        // A custom game named anew: its settled process is asked again.
        let named = games.detector.executables.clone();
        let entries: Vec<custom_games::CustomGame> = named
            .iter()
            .map(|(path, game)| custom(path, &format!("New {}", game.name)))
            .collect();
        games.detector.set_executables(&entries);
        assert_eq!(sorted(&games.scan().games), ["New First", "New Second"]);
        // Ended, it's forgotten, and the other stays.
        games.end(0);
        games.scan();
        assert!(!games.detector.settled.contains_key(&first));
        assert_eq!(*games.scan().games, ["New Second".to_owned()]);
        assert_eq!(*anew(&games), ["New Second".to_owned()]);
    }

    /// A scan's questions to Windows: every process asked for its path and
    /// its user, as it was, and none, as when no process is new.
    #[test]
    #[cfg(target_os = "windows")]
    #[ignore = "measures what listing the processes costs; run it by name with --ignored --nocapture"]
    fn process_list_cost() {
        let names = ProcessRefreshKind::nothing().without_tasks();
        let whole = names
            .with_exe(UpdateKind::Always)
            .with_user(UpdateKind::OnlyIfNotSet);
        let mut times = [Vec::new(), Vec::new()];
        let mut processes = 0;
        for _ in 0..50 {
            for (times, kind) in times.iter_mut().zip([whole, names]) {
                let started = Instant::now();
                let mut system = System::new();
                system.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
                processes = system.processes().len();
                times.push(started.elapsed());
            }
        }
        let [before, now] = times.map(|mut times| {
            times.sort();
            times[times.len() / 2]
        });
        eprintln!("{processes} processes listed (median): {before:?} before, {now:?} now");
    }

    #[test]
    fn scans_an_actual_game_process() {
        // Hard-link the test binary so no shell, external game or duplicate
        // large executable is needed. The fixture waits on its stdin pipe.
        let executable = std::env::current_exe().unwrap();
        let directory = tempfile::tempdir_in(executable.parent().unwrap()).unwrap();
        let name = if cfg!(target_os = "windows") {
            "backcord_fixture_game.exe"
        } else {
            "backcord_fixture_game"
        };
        let game = directory.path().join(name);
        std::fs::hard_link(&executable, &game).unwrap();
        let mut child = Child(
            std::process::Command::new(&game)
                .args(["--exact", "game_detection::tests::fixture_process"])
                .env("BACKCORD_TEST_GAME_FIXTURE", "1")
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap(),
        );
        let rules = directory.path().join("rules.json");
        std::fs::write(
            &rules,
            serde_json::to_vec(&json!([{"id":"42", "name":"Native Fixture",
            "executables":[{"os":catalog::host_os(),"name":name,"arguments":"--exact"}]}]))
            .unwrap(),
        )
        .unwrap();
        let mut detector = Detector::new(Catalog::default(), Vec::new());
        assert!(detector.scan(crate::service::now_ms()).is_none());
        // A weekly catalogue update can add argument-dependent rules for a
        // process that was already cached before its game became recognizable.
        detector.replace_catalog(Catalog::read(&rules).unwrap());
        let shown = detector.scan(crate::service::now_ms()).unwrap();
        assert_eq!(shown["name"], "Native Fixture");
        assert_eq!(shown["application_id"], "42");
        detector.set_executables(&[custom(name, "My custom title")]);
        let shown = detector.scan(crate::service::now_ms()).unwrap();
        assert_eq!(shown["name"], "My custom title");
        assert!(shown.get("application_id").is_none());
        detector.set_executables(&[custom(&game.to_string_lossy(), "Renamed live")]);
        assert_eq!(
            detector.scan(crate::service::now_ms()).unwrap()["name"],
            "Renamed live"
        );
        detector.set_executables(&[]);
        assert_eq!(
            detector.scan(crate::service::now_ms()).unwrap()["name"],
            "Native Fixture"
        );
        child.0.kill().unwrap();
        child.0.wait().unwrap();
        assert!(detector.scan(crate::service::now_ms()).is_some());
        assert!(detector.scan(crate::service::now_ms()).is_none());
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn recognizes_a_launcher_execing_a_game_without_changing_pid() {
        use std::io::Write;
        let executable = std::env::current_exe().unwrap();
        let directory = tempfile::tempdir_in(executable.parent().unwrap()).unwrap();
        let game = directory.path().join("yf_exec_game");
        std::fs::hard_link(&executable, &game).unwrap();
        let mut child = Child(
            // exec from a single-threaded shell, as real launch scripts do.
            // proot crashes when libtest's worker thread execs a new image.
            std::process::Command::new("sh")
                .args([
                    "-c",
                    "read -r ready; exec \"$1\" --exact game_detection::tests::fixture_process",
                    "backcord-test-launcher",
                ])
                .arg(&game)
                .env("BACKCORD_TEST_GAME_FIXTURE", "1")
                .stdin(std::process::Stdio::piped())
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap(),
        );
        let rules = directory.path().join("rules.json");
        std::fs::write(
            &rules,
            r#"[{"name":"Exec Game","executables":[{"os":"linux","name":"yf_exec_game"}]}]"#,
        )
        .unwrap();
        let mut detector = Detector::new(Catalog::read(&rules).unwrap(), Vec::new());
        assert!(detector.scan(crate::service::now_ms()).is_none());
        child
            .0
            .stdin
            .as_mut()
            .unwrap()
            .write_all(b"ready\n")
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(activity) = detector.scan(crate::service::now_ms()) {
                assert_eq!(activity["name"], "Exec Game");
                break;
            }
            assert!(
                Instant::now() < deadline,
                "did not refresh after exec(): child={:?}, kernel_exe={:?}, cmdline={:?}",
                child.0.try_wait(),
                std::fs::read_link(format!("/proc/{}/exe", child.0.id())),
                std::fs::read(format!("/proc/{}/cmdline", child.0.id()))
                    .map(|s| String::from_utf8_lossy(&s).into_owned())
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
