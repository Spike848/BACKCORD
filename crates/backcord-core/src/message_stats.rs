//! Message Statistics, in Plugins: how many messages this account sends
//! each day, from any of its devices, as the gateway tells of them; today,
//! this week and this month, the days in a row with at least one, and a
//! daily goal with its own run of days. Kept on this PC in
//! `message-stats.json`; nothing is sent.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

use backcord_discord::kept_file;
use chrono::{Datelike, Duration, Local, NaiveDate};

static PATH: OnceLock<PathBuf> = OnceLock::new();
/// What the file keeps: messages by day (`YYYY-MM-DD`), read once.
static KEPT: Mutex<Option<BTreeMap<String, u32>>> = Mutex::new(None);

/// Keeps Message Statistics in the file at `path`.
pub fn keep_in(path: PathBuf) {
    let _ = PATH.set(path);
}

fn read() -> BTreeMap<String, u32> {
    PATH.get()
        .map(|path| kept_file::read(path))
        .unwrap_or_default()
}

/// Writes the counts, unless the file is there and couldn't be read.
fn write(path: &Path, kept: &BTreeMap<String, u32>) {
    if let Ok(bytes) = serde_json::to_vec(kept)
        && let Err(error) = kept_file::write(path, bytes)
    {
        tracing::warn!(%error, "could not keep Message Statistics");
    }
}

fn with<T>(change: impl FnOnce(&mut BTreeMap<String, u32>) -> T) -> T {
    let mut kept = KEPT.lock().unwrap_or_else(|p| p.into_inner());
    change(kept.get_or_insert_with(read))
}

fn today() -> NaiveDate {
    Local::now().date_naive()
}

fn day_key(day: NaiveDate) -> String {
    day.format("%Y-%m-%d").to_string()
}

/// A message this account sent, counted today.
pub fn sent() {
    let day = day_key(today());
    with(|kept| {
        *kept.entry(day).or_default() += 1;
        if let Some(path) = PATH.get() {
            write(path, kept);
        }
    });
}

/// Forgets every count, in memory and in the file.
pub fn clear() {
    with(BTreeMap::clear);
    if let Some(path) = PATH.get()
        && let Err(error) = kept_file::forget(path)
    {
        tracing::warn!(%error, "could not delete Message Statistics");
    }
}

/// What the statistics show.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub today: u32,
    /// Since Monday, and since the 1st.
    pub week: u32,
    pub month: u32,
    pub total: u32,
    /// Days in a row with a message, up to today (or yesterday, while
    /// today has none yet).
    pub streak: u32,
    /// The same with the goal met; none without a goal.
    pub goal_streak: u32,
    /// The busiest day and its count.
    pub best: Option<(String, u32)>,
    /// The last seven days, oldest first.
    pub last_days: Vec<(String, u32)>,
}

/// The statistics now, with a daily `goal` (0 for none).
pub fn summary(goal: u32) -> Summary {
    with(|kept| summarize(kept, today(), goal))
}

fn summarize(kept: &BTreeMap<String, u32>, today: NaiveDate, goal: u32) -> Summary {
    let count = |day: NaiveDate| kept.get(&day_key(day)).copied().unwrap_or(0);
    let since = |first: NaiveDate| {
        first
            .iter_days()
            .take_while(|day| *day <= today)
            .map(count)
            .sum::<u32>()
    };
    let monday = today - Duration::days(today.weekday().num_days_from_monday().into());
    let first = today.with_day(1).unwrap_or(today);
    let run = |enough: u32| {
        let mut day = today;
        if count(day) < enough {
            day -= Duration::days(1);
        }
        let mut days = 0;
        while count(day) >= enough && days < 100_000 {
            days += 1;
            day -= Duration::days(1);
        }
        days
    };
    Summary {
        today: count(today),
        week: since(monday),
        month: since(first),
        total: kept.values().sum(),
        streak: run(1),
        goal_streak: if goal == 0 { 0 } else { run(goal) },
        best: kept
            .iter()
            .max_by_key(|(day, sent)| (**sent, std::cmp::Reverse((*day).clone())))
            .map(|(day, sent)| (day.clone(), *sent)),
        last_days: (0..7)
            .rev()
            .map(|back| {
                let day = today - Duration::days(back);
                (day.format("%m-%d").to_string(), count(day))
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Counts that couldn't be read, or don't read as counts, aren't lost to
    /// the next message.
    #[test]
    fn counts_that_wont_read_are_not_written_over() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("message-stats.json");
        let today = BTreeMap::from([("2026-12-09".to_owned(), 1)]);
        // A folder in the file's place is an error, not no file.
        std::fs::create_dir(&file).unwrap();
        assert!(kept_file::read::<BTreeMap<String, u32>>(&file).is_empty());
        std::fs::remove_dir(&file).unwrap();
        std::fs::write(&file, b"{\"2026-12").unwrap();
        write(&file, &today);
        assert_eq!(std::fs::read(&file).unwrap(), b"{\"2026-12");

        assert!(kept_file::read::<BTreeMap<String, u32>>(&file).is_empty());
        let aside = std::fs::read(file.with_extension("json.broken")).unwrap();
        assert_eq!(aside, b"{\"2026-12");
        write(&file, &today);
        assert_eq!(kept_file::read::<BTreeMap<String, u32>>(&file), today);
    }

    #[test]
    fn sums_the_week_the_month_and_the_runs() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 9).unwrap(); // a Wednesday
        let kept: BTreeMap<String, u32> = [
            ("2026-11-30", 50), // last month, and last week
            ("2026-12-01", 2),
            ("2026-12-07", 5),
            ("2026-12-08", 3),
            ("2026-12-09", 1),
        ]
        .into_iter()
        .map(|(day, sent)| (day.to_owned(), sent))
        .collect();
        let summary = summarize(&kept, today, 3);
        assert_eq!(summary.today, 1);
        assert_eq!(summary.week, 9, "since Monday the 7th");
        assert_eq!(summary.month, 11);
        assert_eq!(summary.total, 61);
        assert_eq!(summary.streak, 3);
        assert_eq!(
            summary.goal_streak, 2,
            "today is short of it, so from yesterday"
        );
        assert_eq!(summary.best, Some(("2026-11-30".to_owned(), 50)));
        assert_eq!(summary.last_days.len(), 7);
        assert_eq!(summary.last_days[6], ("12-09".to_owned(), 1));
        assert_eq!(summarize(&kept, today, 0).goal_streak, 0);
    }
}
