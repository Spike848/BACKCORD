//! How long BACKCORD's own call work takes, as Discord's call debug panel
//! shows its control thread: for each named task, the turns it took, their
//! total, mean and longest time and how many were slow, and how late the
//! periodic timers fired, over about the last ten seconds.
//!
//! Recording takes two `Instant`s and a lock the reader holds only to copy
//! the table; a recorder that finds it held skips the turn rather than
//! wait, so an audio thread is never held up by it.

use std::{
    collections::{BTreeMap, VecDeque},
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

/// A turn this long or longer is slow: half an audio frame.
pub const SLOW: Duration = Duration::from_millis(10);
/// Each window's span; what's read covers the last one and the current.
const WINDOW: Duration = Duration::from_secs(10);

/// One task's turns, or one timer's lateness, over a window.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct Task {
    pub name: String,
    /// A timer's lateness, rather than a task's turns.
    pub timer: bool,
    pub count: u64,
    pub total_us: u64,
    pub max_us: u64,
    pub slow: u64,
    /// The median and 95th percentile turn, for a task timed with
    /// [`spread`].
    #[serde(default)]
    pub p50_us: Option<u64>,
    #[serde(default)]
    pub p95_us: Option<u64>,
}

impl Task {
    pub fn mean_us(&self) -> u64 {
        self.total_us / self.count.max(1)
    }

    fn take(&mut self, took: Duration) {
        let us = took.as_micros().min(u128::from(u64::MAX)) as u64;
        self.count += 1;
        self.total_us += us;
        self.max_us = self.max_us.max(us);
        self.slow += u64::from(took >= SLOW);
    }

    fn add(&mut self, other: &Self) {
        self.count += other.count;
        self.total_us += other.total_us;
        self.max_us = self.max_us.max(other.max_us);
        self.slow += other.slow;
    }
}

#[derive(Default)]
struct Windows {
    started: Option<Instant>,
    current: BTreeMap<(bool, &'static str), Task>,
    last: BTreeMap<(bool, &'static str), Task>,
}

impl Windows {
    fn take(&mut self, now: Instant, timer: bool, name: &'static str, took: Duration) {
        let started = *self.started.get_or_insert(now);
        let since = now.duration_since(started);
        if since >= WINDOW {
            // After a pause, the window before is older than the last one.
            let current = std::mem::take(&mut self.current);
            self.last = if since < WINDOW * 2 {
                current
            } else {
                BTreeMap::new()
            };
            self.started = Some(now);
        }
        self.current
            .entry((timer, name))
            .or_insert_with(|| Task {
                name: name.to_owned(),
                timer,
                ..Task::default()
            })
            .take(took);
    }

    fn read(&self, now: Instant) -> Vec<Task> {
        // A window gone stale with nothing since says nothing.
        let fresh = self
            .started
            .is_some_and(|started| now.duration_since(started) < WINDOW * 2);
        if !fresh {
            return Vec::new();
        }
        let mut merged = self.last.clone();
        for (key, task) in &self.current {
            merged
                .entry(*key)
                .or_insert_with(|| Task {
                    name: task.name.clone(),
                    timer: task.timer,
                    ..Task::default()
                })
                .add(task);
        }
        merged.into_values().collect()
    }
}

static WINDOWS: LazyLock<Mutex<Windows>> = LazyLock::new(Mutex::default);

/// The turns of tasks timed with [`spread`], by task, oldest first, as
/// when and how many microseconds.
type Samples = BTreeMap<&'static str, VecDeque<(Instant, u32)>>;
static SPREADS: LazyLock<Mutex<Samples>> = LazyLock::new(Mutex::default);
/// The most turns kept of a task for its percentiles.
const SAMPLES: usize = 2048;

/// The median and 95th percentile of `samples`, which it sorts.
fn percentiles(samples: &mut [u32]) -> Option<(u64, u64)> {
    if samples.is_empty() {
        return None;
    }
    samples.sort_unstable();
    let at = |share: usize| u64::from(samples[(samples.len() - 1) * share / 100]);
    Some((at(50), at(95)))
}

/// A turn of task `name` that took `took`, kept for its median and 95th
/// percentile as well.
pub fn spread(name: &'static str, took: Duration) {
    record(name, took);
    if let Ok(mut spreads) = SPREADS.try_lock() {
        let now = Instant::now();
        let samples = spreads.entry(name).or_default();
        samples.push_back((now, took.as_micros().min(u128::from(u32::MAX)) as u32));
        while samples.len() > SAMPLES
            || samples
                .front()
                .is_some_and(|(at, _)| now.duration_since(*at) > WINDOW * 2)
        {
            samples.pop_front();
        }
    }
}

fn note(timer: bool, name: &'static str, took: Duration) {
    if let Ok(mut windows) = WINDOWS.try_lock() {
        windows.take(Instant::now(), timer, name, took);
    }
}

/// A turn of task `name` that took `took`.
pub fn record(name: &'static str, took: Duration) {
    note(false, name, took);
}

/// Runs `work` as a turn of task `name`.
pub fn time<T>(name: &'static str, work: impl FnOnce() -> T) -> T {
    let started = Instant::now();
    let done = work();
    record(name, started.elapsed());
    done
}

/// Timer `name` fired `late` after it was due.
pub fn late(name: &'static str, late: Duration) {
    note(true, name, late);
}

/// The tasks and timers of the last ten seconds or so, tasks first, each by
/// name.
pub fn read() -> Vec<Task> {
    let now = Instant::now();
    let mut tasks = WINDOWS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .read(now);
    let spreads = SPREADS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    for task in tasks.iter_mut().filter(|task| !task.timer) {
        let Some(samples) = spreads.get(task.name.as_str()) else {
            continue;
        };
        let mut recent: Vec<u32> = samples
            .iter()
            .filter(|(at, _)| now.duration_since(*at) < WINDOW * 2)
            .map(|&(_, us)| us)
            .collect();
        if let Some((p50, p95)) = percentiles(&mut recent) {
            (task.p50_us, task.p95_us) = (Some(p50), Some(p95));
        }
    }
    tasks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_adds_up_its_turns() {
        let mut windows = Windows::default();
        let start = Instant::now();
        windows.take(start, false, "tick", Duration::from_millis(2));
        windows.take(start, false, "tick", Duration::from_millis(12));
        windows.take(start, true, "tick", Duration::from_millis(1));
        let read = windows.read(start);
        assert_eq!(read.len(), 2, "a task and a timer of the same name");
        let tick = &read[0];
        assert!(!tick.timer);
        assert_eq!((tick.count, tick.max_us, tick.slow), (2, 12_000, 1));
        assert_eq!(tick.mean_us(), 7_000);
        assert!(read[1].timer);
    }

    #[test]
    fn windows_roll_over_and_go_stale() {
        let mut windows = Windows::default();
        let start = Instant::now();
        windows.take(start, false, "a", Duration::from_millis(1));
        windows.take(start + WINDOW, false, "a", Duration::from_millis(3));
        // The last window and the current, together.
        let read = windows.read(start + WINDOW);
        assert_eq!((read[0].count, read[0].total_us), (2, 4_000));
        windows.take(start + WINDOW * 2, false, "b", Duration::from_millis(1));
        let read = windows.read(start + WINDOW * 2);
        assert_eq!(
            read.iter().find(|task| task.name == "a").map(|a| a.count),
            Some(1)
        );
        assert!(
            windows.read(start + WINDOW * 5).is_empty(),
            "nothing lately"
        );
        // After a pause, what came before it is old.
        windows.take(start + WINDOW * 5, false, "c", Duration::from_millis(1));
        let read = windows.read(start + WINDOW * 5);
        assert_eq!(
            read.iter()
                .map(|task| task.name.as_str())
                .collect::<Vec<_>>(),
            ["c"]
        );
    }

    #[test]
    fn percentiles_pick_the_middle_and_the_tail() {
        assert_eq!(percentiles(&mut []), None);
        let mut samples: Vec<u32> = (1..=100).rev().collect();
        assert_eq!(percentiles(&mut samples), Some((50, 95)));
        assert_eq!(percentiles(&mut [7]), Some((7, 7)));
        // A turn is let go while another test's is being written.
        let task = std::iter::repeat_with(|| {
            spread("timing-spread-test", Duration::from_millis(4));
            read()
                .into_iter()
                .find(|task| task.name == "timing-spread-test" && task.p50_us.is_some())
        })
        .take(1000)
        .flatten()
        .next()
        .expect("recorded");
        assert_eq!((task.p50_us, task.p95_us), (Some(4_000), Some(4_000)));
    }

    #[test]
    fn timing_a_turn_records_it() {
        // A turn is let go while another test's is being written.
        assert!((0..1000).any(|_| {
            assert_eq!(time("timing-test", || 7), 7);
            read().iter().any(|task| task.name == "timing-test")
        }));
    }
}
