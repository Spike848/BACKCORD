//! Message Statistics, in Plugins: how many messages this account sends
//! each day, from any of its devices, as the gateway tells of them; today,
//! this week and this month, the days in a row with at least one, and a
//! daily goal with its own run of days. Kept on this PC, each account's in a
//! file of its own ([`crate::account_counts`]); nothing is sent.

use std::{collections::BTreeMap, sync::LazyLock};

use backcord_discord::cache::Counts;
use chrono::{Datelike, Duration, Local, NaiveDate};

use crate::account_counts::AccountCounts;

/// Messages by day (`YYYY-MM-DD`), for the account signed in.
static COUNTS: LazyLock<AccountCounts<BTreeMap<String, u32>>> =
    LazyLock::new(|| AccountCounts::new(Counts::Messages));

/// The account `me` is signed in: its own counts are read.
pub(crate) fn signed_in(me: &str) {
    COUNTS.signed_in(me);
}

/// Writes what isn't yet on disk, as BACKCORD closes.
pub(crate) fn flush() {
    COUNTS.flush();
}

/// Writes them and lets go of them, as BACKCORD leaves its account.
pub(crate) fn leave_account() {
    COUNTS.leave_account();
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
    COUNTS.count(|kept| {
        let sent = kept.entry(day.clone()).or_default();
        *sent = sent.saturating_add(1);
    });
}

/// Forgets every count of this account, in memory and on disk.
pub fn clear() {
    COUNTS.clear();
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
    COUNTS.shown(|kept| summarize(kept, today(), goal))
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
