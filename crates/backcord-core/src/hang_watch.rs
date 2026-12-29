//! Notes when the window stops answering: what its thread was at when one
//! piece of work took it [`LIMIT`] or longer goes to a file of its own in the
//! data folder (`hang-YYYYMMDD-HHMMSS.txt`, the newest [`KEPT`] kept) while
//! it's still stuck, so one ended from the task manager leaves it too.
//! Settings' Performance lists them; nothing is sent anywhere.
//!
//! The window's thread says when it has work, each step of it and when it's
//! done ([`begins`], [`step`], [`ends`]). A thread beside it looks every
//! [`LOOKS`] while there's work, and sleeps without a timer while there's
//! none, so nothing wakes at rest.
//!
//! A file holds the build, the system, when, how long, the step and the kind
//! of message taken in, which is a word of the program's own: no text, name
//! or id. What isn't the window's fault isn't noted: the time the computer
//! slept or the whole process stood still, one a debugger holds, a frame of
//! a window nobody sees, a window that's only opening, until its first frame
//! was handed to the screen. Shorter ones are `slow_frames.rs`'s to count,
//! while that's on.

use std::{
    cell::Cell,
    fs,
    path::{Path, PathBuf},
    sync::{
        Mutex, MutexGuard, OnceLock, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::{self, Thread},
    time::Duration,
};

use crate::slow_frames::{self, Cause};

/// How long the window goes without answering before it's noted, in
/// milliseconds.
const LIMIT: u64 = 2_000;
/// How often the watcher looks while there's work.
const LOOKS: Duration = Duration::from_millis(if cfg!(test) { 20 } else { 2_000 });
/// How many files the data folder keeps, the newest.
const KEPT: usize = 5;
/// The start of a file's name; the rest is when, and `.txt`.
pub const PREFIX: &str = "hang-";
/// The longest kind of message read back from a file.
const LONGEST: usize = 40;

/// What the window's thread is at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Step {
    /// Between the others.
    #[default]
    Other,
    /// The widgets hear of events.
    Event,
    /// A message is taken in.
    Message,
    /// What the window listens to is worked out.
    Subscriptions,
    /// The view is built.
    View,
    /// It's laid out.
    Layout,
    /// It's drawn.
    Draw,
    /// It's handed to the screen.
    Present,
    /// Something is asked of the system: the clipboard, a window's size.
    Action,
    /// A window opens, or hasn't shown a frame yet: nobody waits for an
    /// answer of it. The rest of that piece of work is this too.
    Window,
}

impl Step {
    pub const ALL: [Self; 10] = [
        Self::Other,
        Self::Event,
        Self::Message,
        Self::Subscriptions,
        Self::View,
        Self::Layout,
        Self::Draw,
        Self::Present,
        Self::Action,
        Self::Window,
    ];

    /// What a file calls it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Other => "Other work",
            Self::Event => "Clicks and keys",
            Self::Message => "A message",
            Self::Subscriptions => "Timers and listeners",
            Self::View => "Building the view",
            Self::Layout => "Laying out",
            Self::Draw => "Drawing",
            Self::Present => "Showing a frame",
            Self::Action => "Asking the system",
            Self::Window => "Opening a window",
        }
    }

    fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|step| step.name() == name)
    }
}

/// A stretch of work: how long it took, in milliseconds, and what it was.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Stretch {
    ms: u64,
    step: Step,
    /// The kind of message, or nothing.
    what: &'static str,
}

impl Stretch {
    fn cause(self) -> Cause {
        if self.what.is_empty() {
            Cause::Part(self.step.name())
        } else {
            Cause::Message(self.what)
        }
    }
}

/// The work in hand, as the window's thread keeps it.
#[derive(Clone, Copy, Debug)]
struct Hand {
    began: u64,
    since: u64,
    step: Step,
    what: &'static str,
    /// The step that took longest until now.
    longest: Stretch,
}

impl Hand {
    fn new(now: u64) -> Self {
        Self {
            began: now,
            since: now,
            step: Step::Other,
            what: "",
            longest: Stretch::default(),
        }
    }

    /// The step in hand is over, and the next begins.
    fn goes_on(&mut self, now: u64, step: Step, what: &'static str) {
        let ms = now.saturating_sub(self.since);
        if ms > self.longest.ms {
            self.longest = Stretch {
                ms,
                step: self.step,
                what: self.what,
            };
        }
        self.since = now;
        self.step = step;
        self.what = what;
    }

    /// All of it, called by the step that took longest.
    fn over(mut self, now: u64) -> Stretch {
        self.goes_on(now, Step::Other, "");
        Stretch {
            ms: now.saturating_sub(self.began),
            ..self.longest
        }
    }
}

/// Work that's over and took [`LIMIT`] or longer, by its number.
#[derive(Clone, Copy, Debug)]
struct Over {
    work: u64,
    took: Stretch,
}

/// When the work in hand began, by [`crate::clock::awake`]; 0 for none.
static BEGAN: AtomicU64 = AtomicU64::new(0);
/// How many pieces of work there were.
static WORKS: AtomicU64 = AtomicU64::new(0);
/// The watcher sleeps until it's woken.
static RESTS: AtomicBool = AtomicBool::new(false);
/// No window shows.
static UNSEEN: AtomicBool = AtomicBool::new(false);
/// The step in hand.
static STEP: Mutex<(Step, &'static str)> = Mutex::new((Step::Other, ""));
static OVER: Mutex<Option<Over>> = Mutex::new(None);
static WATCHER: OnceLock<Thread> = OnceLock::new();

thread_local! {
    static HAND: Cell<Option<Hand>> = const { Cell::new(None) };
}

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Milliseconds the computer was awake: never 0, which stands for no work.
fn now() -> u64 {
    u64::try_from(crate::clock::awake().as_millis())
        .unwrap_or(u64::MAX)
        .max(1)
}

/// Starts the watcher, whose files go to `folder` and name `build`; false
/// when it couldn't, and then nothing needs to be told to it.
pub fn install(folder: &Path, build: String) -> bool {
    if WATCHER.get().is_some() {
        return true;
    }
    let folder = folder.to_owned();
    let started = thread::Builder::new()
        .name("backcord-hang-watch".into())
        .stack_size(256 << 10)
        .spawn(move || watch(&folder, &build));
    match started {
        Ok(watcher) => WATCHER.set(watcher.thread().clone()).is_ok(),
        Err(error) => {
            tracing::warn!(%error, "could not watch for the window to stop answering");
            false
        }
    }
}

/// Work begins at `now`, and the watcher wakes if it rests.
fn starts(now: u64) {
    *lock(&STEP) = (Step::Other, "");
    HAND.set(Some(Hand::new(now)));
    WORKS.fetch_add(1, Ordering::SeqCst);
    BEGAN.store(now, Ordering::SeqCst);
    // One of the two sees the other: it stores that it rests before it looks
    // for work, as here the work is stored first.
    if RESTS.load(Ordering::SeqCst) {
        RESTS.store(false, Ordering::SeqCst);
        if let Some(watcher) = WATCHER.get() {
            watcher.unpark();
        }
    }
}

/// The window's thread has work.
pub fn begins() {
    if WATCHER.get().is_some() {
        starts(now());
    }
}

/// The window's thread is at `step` from now on; for a message, with its
/// kind in `what`.
pub fn step(step: Step, what: &'static str) {
    let Some(mut hand) = HAND.get() else {
        return;
    };
    // The rest of the work that opens a window, its first view or its first
    // frame, is the opening too.
    if hand.step == Step::Window {
        return;
    }
    if step == Step::Window {
        BEGAN.store(0, Ordering::SeqCst);
    }
    hand.goes_on(now(), step, what);
    HAND.set(Some(hand));
    *lock(&STEP) = (step, what);
}

/// The window's thread has nothing more to do.
pub fn ends() {
    let Some(hand) = HAND.take() else {
        return;
    };
    if hand.step != Step::Window {
        let took = hand.over(now());
        if took.ms >= LIMIT {
            let work = WORKS.load(Ordering::SeqCst);
            *lock(&OVER) = Some(Over { work, took });
            if let Some(watcher) = WATCHER.get() {
                watcher.unpark();
            }
        } else if took.ms >= slow_frames::STUCK && !UNSEEN.load(Ordering::Relaxed) {
            slow_frames::stuck(took.ms, took.cause());
        }
    }
    BEGAN.store(0, Ordering::SeqCst);
}

/// Whether no window shows: a frame it isn't there to show can wait for the
/// screen as long as it likes.
pub fn set_unseen(unseen: bool) {
    UNSEEN.store(unseen, Ordering::Relaxed);
}

/// What the watcher sees at one look.
#[derive(Clone, Copy, Debug, Default)]
struct Look {
    /// How much longer than asked for it slept: the process stood still.
    overslept: u64,
    debugged: bool,
    unseen: bool,
    works: u64,
    over: Option<Over>,
    /// The work in hand, and how long it has gone on.
    hand: Option<Over>,
}

impl Look {
    fn now(overslept: u64) -> Self {
        // What's over first: work that ends in between is then in neither,
        // and its end wakes the watcher again.
        let over = lock(&OVER).take();
        let began = BEGAN.load(Ordering::SeqCst);
        let works = WORKS.load(Ordering::SeqCst);
        let (step, what) = *lock(&STEP);
        Self {
            overslept,
            debugged: debugged(),
            unseen: UNSEEN.load(Ordering::Relaxed),
            works,
            over,
            hand: (began != 0).then(|| Over {
                work: works,
                took: Stretch {
                    ms: now().saturating_sub(began),
                    step,
                    what,
                },
            }),
        }
    }
}

/// What the watcher knows from one look to the next.
#[derive(Debug, Default)]
struct Eye {
    /// The pieces of work there were at the last look.
    seen: u64,
    /// How long the process stood still during a piece of work, by its
    /// number.
    still: (u64, u64),
    /// The piece of work noted last, and the one that isn't to be.
    told: Option<u64>,
    spared: Option<u64>,
}

impl Eye {
    /// What to note, and whether that's all of it.
    fn look(&mut self, look: &Look) -> Option<(Stretch, bool)> {
        self.seen = look.works;
        let Over { work, mut took } = look.over.or(look.hand)?;
        if self.still.0 != work {
            self.still = (work, 0);
        }
        self.still.1 += look.overslept;
        if look.debugged {
            self.spared = Some(work);
        }
        took.ms = took.ms.saturating_sub(self.still.1);
        let hangs = took.ms >= LIMIT
            && self.spared != Some(work)
            && !(look.unseen && took.step == Step::Present);
        if !hangs && self.told != Some(work) {
            return None;
        }
        self.told = Some(work);
        Some((took, look.over.is_some()))
    }

    /// Whether nothing happened since the last look, as `look` finds it: it
    /// can sleep until it's woken.
    fn rests(&self, look: &Look) -> bool {
        look.hand.is_none() && look.works == self.seen
    }
}

/// The watcher's thread.
fn watch(folder: &Path, build: &str) {
    let mut eye = Eye::default();
    let mut rests = true;
    // The file of the hang noted last, until that's over.
    let mut file: Option<PathBuf> = None;
    loop {
        let overslept = if rests {
            RESTS.store(true, Ordering::SeqCst);
            if BEGAN.load(Ordering::SeqCst) == 0 {
                thread::park();
            }
            RESTS.store(false, Ordering::SeqCst);
            0
        } else {
            let before = now();
            thread::park_timeout(LOOKS);
            let asked = u64::try_from(LOOKS.as_millis()).unwrap_or(u64::MAX);
            now().saturating_sub(before).saturating_sub(asked)
        };
        let look = Look::now(overslept);
        rests = eye.rests(&look);
        let Some((took, over)) = eye.look(&look) else {
            continue;
        };
        if file.is_none() || over {
            tracing::warn!(
                ms = took.ms,
                over,
                step = took.step.name(),
                kind = took.what,
                "the window stopped answering"
            );
        }
        let path = file.take().unwrap_or_else(|| place(folder));
        match fs::write(&path, words(build, chrono::Local::now(), took, over)) {
            Ok(()) => keep_newest(folder),
            Err(error) => tracing::warn!(%error, "could not note that the window hung"),
        }
        if !over {
            file = Some(path);
        }
    }
}

/// Whether a debugger holds the process.
#[cfg(windows)]
fn debugged() -> bool {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn IsDebuggerPresent() -> i32;
    }
    // SAFETY: it takes nothing and only reads the process's own block.
    unsafe { IsDebuggerPresent() != 0 }
}

/// Whether a debugger holds the process: another traces it.
#[cfg(not(windows))]
fn debugged() -> bool {
    fs::read_to_string("/proc/self/status").is_ok_and(|status| {
        status
            .lines()
            .find_map(|line| line.strip_prefix("TracerPid:"))
            .is_some_and(|tracer| tracer.trim() != "0")
    })
}

/// Where a new file goes in `folder`.
fn place(folder: &Path) -> PathBuf {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let first = folder.join(format!("{PREFIX}{stamp}.txt"));
    if !first.exists() {
        return first;
    }
    (2..10)
        .map(|count| folder.join(format!("{PREFIX}{stamp}-{count}.txt")))
        .find(|path| !path.exists())
        .unwrap_or(first)
}

/// How a file says when it was written.
const WHEN: &str = "%Y-%m-%d %H:%M:%S %:z";

/// A file's words. It began before `now` by what it `took`.
fn words(build: &str, now: chrono::DateTime<chrono::Local>, took: Stretch, over: bool) -> String {
    let began = i64::try_from(took.ms)
        .ok()
        .and_then(chrono::TimeDelta::try_milliseconds)
        .and_then(|ms| now.checked_sub_signed(ms))
        .unwrap_or(now);
    format!(
        "BACKCORD's window stopped answering.\n\n\
         Build: {build}\n\
         System: {} {}\n\
         When: {}\n\
         Milliseconds: {}\n\
         Over: {}\n\
         During: {}\n\
         Kind: {}\n",
        std::env::consts::OS,
        std::env::consts::ARCH,
        began.format(WHEN),
        took.ms,
        if over { "yes" } else { "no" },
        took.step.name(),
        took.what,
    )
}

/// The files in `folder`, oldest first, as their names sort.
fn files(folder: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(PREFIX) && name.ends_with(".txt"))
        })
        .collect();
    found.sort();
    found
}

fn keep_newest(folder: &Path) {
    let found = files(folder);
    let past = found.len().saturating_sub(KEPT);
    for old in &found[..past] {
        let _ = fs::remove_file(old);
    }
}

/// A time the window stopped answering, as its file has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hang {
    pub path: PathBuf,
    /// When it began, in Unix seconds.
    pub began: i64,
    pub ms: u64,
    /// Whether it answered again; else BACKCORD ended, or is still stuck.
    pub over: bool,
    pub step: Step,
    /// The kind of message it was taking in, or nothing.
    pub kind: String,
}

impl Hang {
    fn read(path: PathBuf) -> Option<Self> {
        let words = fs::read_to_string(&path).ok()?;
        let after = |name: &str| {
            words
                .lines()
                .find_map(|line| line.strip_prefix(name))
                .map(str::trim)
        };
        let began = chrono::DateTime::parse_from_str(after("When:")?, WHEN).ok()?;
        Some(Self {
            began: began.timestamp(),
            ms: after("Milliseconds:")?.parse().ok()?,
            over: after("Over:") == Some("yes"),
            step: after("During:").and_then(Step::named).unwrap_or_default(),
            // A word, whatever was made of the file since.
            kind: after("Kind:")
                .unwrap_or_default()
                .chars()
                .take_while(char::is_ascii_alphanumeric)
                .take(LONGEST)
                .collect(),
            path,
        })
    }

    /// How long it lasted, as `4.1` seconds.
    pub fn seconds(&self) -> String {
        format!("{}.{}", self.ms / 1_000, self.ms % 1_000 / 100)
    }

    /// Its line in the problem report.
    pub fn line(&self) -> String {
        let when = chrono::DateTime::from_timestamp(self.began, 0)
            .map(|when| when.format("%Y-%m-%d %H:%M UTC").to_string())
            .unwrap_or_default();
        let kind = if self.kind.is_empty() {
            String::new()
        } else {
            format!(" ({})", self.kind)
        };
        let end = if self.over { "" } else { ", never seen to end" };
        format!(
            "{when}: {} s, {}{kind}{end}",
            self.seconds(),
            self.step.name()
        )
    }
}

/// The times the window stopped answering that `folder` keeps, the newest
/// first. It reads files: not for the window's thread.
pub fn kept(folder: &Path) -> Vec<Hang> {
    files(folder)
        .into_iter()
        .rev()
        .filter_map(Hang::read)
        .collect()
}

#[cfg(test)]
mod tests;
