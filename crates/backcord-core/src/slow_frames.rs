//! What made frames late in the last [`DAYS`] days, for Settings' Performance:
//! off unless turned on there (`slow_frames`). For each day and build it keeps
//! the graphics card, the screen's rate, how many frames were drawn while
//! something moved, how many came late, how many times the window was stuck
//! for [`STUCK`] ms or longer ([`crate::hang_watch`] has those of two
//! seconds), and what held it up.
//!
//! What held it up is a [`Cause`]: words of the program's own alone, as its
//! type has it, so no message, name, place or id can get in. No time of day is
//! kept either. It stays in the data folder ([`FILE`]) and goes nowhere by
//! itself; the problem report, which is shown before it's copied, has its sums.
//!
//! The window's thread only counts. A thread of its own writes the file, at
//! the first slow frame [`APART`] after the last write, and [`save`] does as
//! BACKCORD ends: no timer, and a crash loses the last minutes. The file is
//! read when it's first written or shown, not as BACKCORD starts.

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

/// The file's name in the data folder.
pub const FILE: &str = "slow-frames.json";
/// How many days are kept, today's among them.
const DAYS: i64 = 7;
/// The most days there are, one for each build used in it.
const MOST_DAYS: usize = 28;
/// The most causes a day keeps, the dearest; the rest are [`OTHERS`].
const MOST_CAUSES: usize = 20;
/// The least time between two writes.
const APART: Duration = Duration::from_secs(600);
/// A late frame's cause counts when it came later than this: on a fast screen
/// a frame can be late with nobody seeing it.
const SEEN: Duration = Duration::from_millis(33);
/// Work that takes the window this long, in milliseconds, is a time it was
/// stuck.
pub const STUCK: u64 = 100;
/// After how many frames they're added to their day, slow or not.
const FOLD: u64 = 10_000;
/// The longest word read back from the file, and the largest file.
const LONGEST: usize = 120;
const LARGEST: u64 = 1 << 20;

/// What a cause that is a kind of message begins with.
pub const MESSAGE: &str = "A message: ";
/// Time none of the window's own work explains.
pub const ELSE: &str = "Unexplained";
/// What draws the window when no graphics card does.
pub const PROCESSOR: &str = "The processor";
/// The causes past the dearest.
pub const OTHERS: &str = "Others";

/// What held a frame up, in words written in the program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    /// A part of a frame's work, or [`ELSE`].
    Part(&'static str),
    /// A message taken in, by its kind.
    Message(&'static str),
}

impl Cause {
    fn name(self) -> String {
        match self {
            Self::Part(name) => name.to_owned(),
            Self::Message(kind) => format!("{MESSAGE}{kind}"),
        }
    }
}

/// How many times something held the window up, and for how long, in
/// milliseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cost {
    pub times: u64,
    pub total: u64,
    pub worst: u64,
}

impl Cost {
    fn add(&mut self, other: Self) {
        self.times = self.times.saturating_add(other.times);
        self.total = self.total.saturating_add(other.total);
        self.worst = self.worst.max(other.worst);
    }
}

/// A day with one build.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Day {
    /// On this computer's clock: "2026-12-29".
    pub day: String,
    pub build: String,
    /// The graphics card that drew, or the processor.
    pub card: String,
    /// How many frames a second the screen shows.
    pub rate: u32,
    /// The frames drawn while something moved, and how many of them were late.
    pub frames: u64,
    pub late: u64,
    /// How many times the window was stuck.
    pub stuck: u64,
    /// The longest anything was waited for, in milliseconds.
    pub worst: u64,
    pub causes: BTreeMap<String, Cost>,
}

impl Day {
    pub fn date(&self) -> Option<NaiveDate> {
        NaiveDate::parse_from_str(&self.day, "%Y-%m-%d").ok()
    }

    /// Its noon on this computer's clock, in seconds since 1970, to show it by.
    pub fn noon(&self) -> Option<i64> {
        let noon = self.date()?.and_hms_opt(12, 0, 0)?;
        Some(
            noon.and_local_timezone(chrono::Local)
                .earliest()?
                .timestamp(),
        )
    }

    /// How many of its frames in a hundred were late.
    pub fn late_share(&self) -> f64 {
        self.late as f64 * 100.0 / self.frames.max(1) as f64
    }

    fn held_up(&mut self, cause: Cause, ms: u64) {
        let cost = Cost {
            times: 1,
            total: ms,
            worst: ms,
        };
        self.causes.entry(cause.name()).or_default().add(cost);
    }

    fn add(&mut self, other: &Self) {
        self.frames = self.frames.saturating_add(other.frames);
        self.late = self.late.saturating_add(other.late);
        self.stuck = self.stuck.saturating_add(other.stuck);
        self.worst = self.worst.max(other.worst);
        for (name, cost) in &other.causes {
            self.causes.entry(name.clone()).or_default().add(*cost);
        }
    }

    /// Its causes, the dearest first.
    pub fn dearest(&self) -> Vec<(&str, Cost)> {
        let mut all: Vec<(&str, Cost)> = self
            .causes
            .iter()
            .map(|(name, cost)| (name.as_str(), *cost))
            .collect();
        all.sort_by_key(|(_, cost)| std::cmp::Reverse(cost.total));
        all
    }

    /// Only the dearest causes stay by name.
    fn cut(&mut self) {
        if self.causes.len() <= MOST_CAUSES {
            return;
        }
        let mut others = self.causes.remove(OTHERS).unwrap_or_default();
        let past: Vec<String> = self
            .dearest()
            .into_iter()
            .skip(MOST_CAUSES - 1)
            .map(|(name, _)| name.to_owned())
            .collect();
        for name in past {
            others.add(self.causes.remove(&name).unwrap_or_default());
        }
        self.causes.insert(OTHERS.to_owned(), others);
    }

    /// Its line in a report.
    fn line(&self) -> String {
        format!(
            "{} late of {} frames, stuck {} times, the longest {} ms",
            self.late, self.frames, self.stuck, self.worst
        )
    }

    fn cause_lines(&self, most: usize) -> impl Iterator<Item = String> {
        self.dearest().into_iter().take(most).map(|(name, cost)| {
            format!(
                "  {name}: {} times, {} ms in all, the longest {} ms",
                cost.times, cost.total, cost.worst
            )
        })
    }
}

/// All of `days` together, of no day or build.
pub fn sum(days: &[Day]) -> Day {
    let mut all = Day::default();
    for day in days {
        all.add(day);
    }
    all
}

/// Each of `days` with its causes, as text to copy.
pub fn report(days: &[Day]) -> Vec<String> {
    let mut lines = Vec::new();
    for day in days {
        lines.push(format!(
            "{}, {}, {}, {} Hz: {}",
            day.day,
            day.build,
            day.card,
            day.rate,
            day.line()
        ));
        lines.extend(day.cause_lines(MOST_CAUSES));
    }
    lines
}

/// The sums of `days`, for the problem report.
pub fn summary(days: &[Day]) -> Vec<String> {
    let all = sum(days);
    let mut lines = vec![all.line()];
    lines.extend(all.cause_lines(5));
    lines
}

/// The file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Notes {
    days: Vec<Day>,
}

impl Notes {
    fn day(&mut self, day: &str, build: &str) -> &mut Day {
        let found = self
            .days
            .iter()
            .position(|one| one.day == day && one.build == build);
        let at = found.unwrap_or_else(|| {
            self.days.push(Day {
                day: day.to_owned(),
                build: build.to_owned(),
                ..Day::default()
            });
            self.days.len() - 1
        });
        &mut self.days[at]
    }

    /// Adds those of `before`, noted earlier.
    fn add(&mut self, before: &Self) {
        for old in &before.days {
            let day = self.day(&old.day, &old.build);
            if day.card.is_empty() {
                day.card.clone_from(&old.card);
            }
            if day.rate == 0 {
                day.rate = old.rate;
            }
            day.add(old);
        }
    }

    /// Keeps the last [`DAYS`] up to `today`, in order. A day ahead by more
    /// than one is of a clock that was wrong.
    fn cut(&mut self, today: NaiveDate) {
        self.days.retain(|day| {
            let some = day.frames > 0 || day.late > 0 || day.stuck > 0;
            some && day
                .date()
                .is_some_and(|date| (-1..DAYS).contains(&(today - date).num_days()))
        });
        self.days.sort_by(|a, b| a.day.cmp(&b.day));
        let past = self.days.len().saturating_sub(MOST_DAYS);
        self.days.drain(..past);
        for day in &mut self.days {
            day.cut();
        }
    }

    /// What `folder` keeps; nothing for a damaged file. Whatever was made of
    /// it since, its words stay short and plain.
    fn read(folder: &Path) -> Self {
        let path = folder.join(FILE);
        if fs::metadata(&path).is_ok_and(|file| file.len() > LARGEST) {
            return Self::default();
        }
        let mut notes: Self = fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        for day in &mut notes.days {
            day.build = plain(&day.build);
            day.card = plain(&day.card);
            let mut causes = BTreeMap::new();
            for (name, cost) in std::mem::take(&mut day.causes) {
                let kept: &mut Cost = causes.entry(plain(&name)).or_default();
                kept.add(cost);
            }
            day.causes = causes;
        }
        notes
    }
}

fn plain(words: &str) -> String {
    words
        .chars()
        .filter(|letter| letter.is_ascii_graphic() || *letter == ' ')
        .take(LONGEST)
        .collect()
}

/// What's noted as BACKCORD runs.
struct Keeper {
    folder: PathBuf,
    build: String,
    card: fn() -> String,
    notes: Notes,
    /// What the file had is among them.
    read: bool,
    /// Some of them aren't in the file.
    unsaved: bool,
    written: Instant,
}

impl Keeper {
    /// Adds the frames drawn since the last time to today.
    fn today(&mut self) -> &mut Day {
        let day = chrono::Local::now().format("%Y-%m-%d").to_string();
        let day = self.notes.day(&day, &self.build);
        day.frames += FRAMES.swap(0, Ordering::Relaxed);
        day
    }
}

static ON: AtomicBool = AtomicBool::new(false);
/// The frames drawn while something moved that no day has yet.
static FRAMES: AtomicU64 = AtomicU64::new(0);
/// When the window was last stuck, by [`crate::clock::awake`]; 0 for never.
static STUCK_AT: AtomicU64 = AtomicU64::new(0);
static KEEPER: Mutex<Option<Keeper>> = Mutex::new(None);
/// Held while the file is read, written or deleted, always before [`KEEPER`],
/// which the window's thread takes and nobody holds for long.
static WRITING: Mutex<()> = Mutex::new(());

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

fn awake() -> u64 {
    u64::try_from(crate::clock::awake().as_millis()).unwrap_or(u64::MAX)
}

fn millis(time: Duration) -> u64 {
    u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
}

/// What's noted from now on, once it's on, goes to `folder` as of `build`;
/// `card` says what draws the window. Without this nothing is ever noted.
pub fn start(folder: &Path, build: String, card: fn() -> String) {
    *lock(&KEEPER) = Some(Keeper {
        folder: folder.to_owned(),
        build: plain(&build),
        card,
        notes: Notes::default(),
        read: false,
        unsaved: false,
        written: Instant::now(),
    });
}

/// Turns it on or off. What was kept stays until [`clear`].
pub fn set_on(on: bool) {
    let was = ON.swap(on && lock(&KEEPER).is_some(), Ordering::Relaxed);
    if was && !on {
        save_beside();
    }
}

pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// A frame of something that moves was drawn on a screen of `rate` frames a
/// second: `late` is how long after it was due, and why, for one that was.
pub fn frame(late: Option<(Duration, Cause)>, rate: u32) {
    if !on() {
        return;
    }
    let frames = FRAMES.fetch_add(1, Ordering::Relaxed) + 1;
    let Some((waited, cause)) = late else {
        if frames >= FOLD {
            note(|day| day.rate = rate);
        }
        return;
    };
    let ms = millis(waited);
    // A time it was stuck has its cause already.
    let stuck = STUCK_AT.load(Ordering::Relaxed);
    let told = stuck != 0 && awake().saturating_sub(stuck) <= ms;
    note(|day| {
        day.rate = rate;
        day.late += 1;
        day.worst = day.worst.max(ms);
        if waited > SEEN && !told {
            day.held_up(cause, ms);
        }
    });
}

/// The window was stuck for `ms`, mostly at `cause`.
pub fn stuck(ms: u64, cause: Cause) {
    if !on() {
        return;
    }
    STUCK_AT.store(awake().max(1), Ordering::Relaxed);
    note(|day| {
        day.stuck += 1;
        day.worst = day.worst.max(ms);
        day.held_up(cause, ms);
    });
}

fn note(with: impl FnOnce(&mut Day)) {
    let mut keeper = lock(&KEEPER);
    let Some(keeper) = keeper.as_mut() else {
        return;
    };
    with(keeper.today());
    keeper.unsaved = true;
    if keeper.written.elapsed() >= APART {
        keeper.written = Instant::now();
        save_beside();
    }
}

/// [`save`] on a thread of its own.
fn save_beside() {
    let started = std::thread::Builder::new()
        .name("backcord-slow-frames".into())
        .spawn(save);
    if let Err(error) = started {
        tracing::debug!(%error, "slow frames are written later");
    }
}

/// Writes what the file doesn't have yet. It waits for the disk.
pub fn save() {
    let _writing = lock(&WRITING);
    let (folder, read) = match lock(&KEEPER).as_ref() {
        Some(keeper) if keeper.unsaved || FRAMES.load(Ordering::Relaxed) > 0 => {
            (keeper.folder.clone(), keeper.read)
        }
        _ => return,
    };
    // Not under the lock the window's thread takes.
    let before = (!read).then(|| Notes::read(&folder));
    let bytes = {
        let mut keeper = lock(&KEEPER);
        let Some(keeper) = keeper.as_mut() else {
            return;
        };
        if let Some(before) = &before {
            keeper.notes.add(before);
            keeper.read = true;
        }
        let card = plain(&(keeper.card)());
        keeper.today().card = card;
        keeper.notes.cut(chrono::Local::now().date_naive());
        keeper.unsaved = false;
        keeper.written = Instant::now();
        serde_json::to_vec(&keeper.notes)
    };
    let written = bytes
        .map_err(io::Error::from)
        .and_then(|bytes| crate::layout_file::write_as(&folder, FILE, &bytes));
    if let Err(error) = written {
        tracing::warn!(%error, "could not keep the slow frames");
        if let Some(keeper) = lock(&KEEPER).as_mut() {
            keeper.unsaved = true;
        }
    }
}

/// The days `folder` keeps, today's until now among them, oldest first. It
/// waits for the disk: not for the window's thread.
pub fn kept(folder: &Path) -> Vec<Day> {
    save();
    let _writing = lock(&WRITING);
    let mut notes = Notes::read(folder);
    notes.cut(chrono::Local::now().date_naive());
    notes.days
}

/// Forgets all of it, and deletes `folder`'s file: false when it stays.
pub fn clear(folder: &Path) -> bool {
    let _writing = lock(&WRITING);
    if let Some(keeper) = lock(&KEEPER).as_mut()
        && keeper.folder == folder
    {
        FRAMES.store(0, Ordering::Relaxed);
        keeper.notes = Notes::default();
        keeper.read = true;
        keeper.unsaved = false;
    }
    match fs::remove_file(folder.join(FILE)) {
        Ok(()) => true,
        Err(error) => error.kind() == io::ErrorKind::NotFound,
    }
}

#[cfg(test)]
mod tests;
