//! Voice Stats: how long this account spends in each voice channel, kept by
//! day in a file of its own ([`crate::account_counts`]), only while the
//! plug-in is on.

use std::{
    collections::BTreeMap,
    sync::{LazyLock, Mutex},
    time::Duration,
};

use backcord_discord::cache::Counts;
use serde::{Deserialize, Serialize};

use crate::{account_counts::AccountCounts, clock::awake};

/// What's counted for the account signed in.
static COUNTS: LazyLock<AccountCounts<Kept>> = LazyLock::new(|| AccountCounts::new(Counts::Voice));

/// The call going on: its room, its name and since when.
static CURRENT: Mutex<Option<(String, String, Since)>> = Mutex::new(None);

/// When something began: by the clock on the wall, for its day, and by
/// [`awake`], for how long it lasts.
#[derive(Clone, Copy, Debug)]
struct Since {
    at: chrono::DateTime<chrono::Local>,
    awake: Duration,
}

impl Since {
    fn now() -> Self {
        Self {
            at: chrono::Local::now(),
            awake: awake(),
        }
    }

    /// The seconds from then until `now` on [`awake`]'s clock, and when on
    /// the wall's they had gone by.
    fn until(&self, now: Duration) -> (chrono::DateTime<chrono::Local>, u64) {
        let seconds = now.saturating_sub(self.awake).as_secs();
        (self.at + chrono::Duration::seconds(seconds as i64), seconds)
    }

    fn seconds(&self) -> u64 {
        self.until(awake()).1
    }
}

/// What's kept: seconds by day (`YYYY-MM-DD`) and room, and each
/// room's last name.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Kept {
    #[serde(default)]
    pub days: BTreeMap<String, BTreeMap<String, u64>>,
    #[serde(default)]
    pub names: BTreeMap<String, String>,
    /// Seconds spent in calls with each person, by user id, and their last
    /// name.
    #[serde(default)]
    pub people: BTreeMap<String, u64>,
    #[serde(default)]
    pub people_names: BTreeMap<String, String>,
}

/// Voice Stats as Settings shows them, in seconds.
#[derive(Debug, Default, PartialEq)]
pub struct Summary {
    pub today: u64,
    pub week: u64,
    pub total: u64,
    /// The rooms with the most time, most first: name and seconds.
    pub top: Vec<(String, u64)>,
    /// The people with the most time together, most first: name and seconds.
    pub people: Vec<(String, u64)>,
}

/// Those in the call with this account now: name and since when, by id.
static WITH: Mutex<BTreeMap<String, (String, Since)>> = Mutex::new(BTreeMap::new());

/// Adds `seconds` with the person `id`, last named `name`.
fn add_person(kept: &mut Kept, id: &str, name: &str, seconds: u64) {
    *kept.people.entry(id.to_owned()).or_default() += seconds;
    if !name.is_empty() {
        kept.people_names.insert(id.to_owned(), name.to_owned());
    }
}

/// The others in the call with this account now, by user id and name:
/// the time with those who went, or with everyone once the call ends
/// (none), is counted.
pub fn with_people(now: &[(String, String)]) {
    let mut with = WITH.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let gone: Vec<(String, String, u64)> = with
        .extract_if(.., |id, _| !now.iter().any(|(person, _)| person == id))
        .filter_map(|(id, (name, since))| {
            let seconds = since.seconds();
            (seconds > 0).then_some((id, name, seconds))
        })
        .collect();
    if !gone.is_empty() {
        COUNTS.count(|kept| {
            for (id, name, seconds) in &gone {
                add_person(kept, id, name, *seconds);
            }
        });
    }
    if crate::extras::voice_stats() {
        for (id, name) in now {
            with.entry(id.clone())
                .or_insert_with(|| (name.clone(), Since::now()));
        }
    } else {
        with.clear();
    }
}

/// The account `me` is signed in: its own counts are read.
pub(crate) fn signed_in(me: &str) {
    COUNTS.signed_in(me);
}

/// Off, with no call or person counted: nothing to tell it of a call.
pub fn idle() -> bool {
    !crate::extras::voice_stats()
        && CURRENT
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .is_none()
        && WITH
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .is_empty()
}

/// `seconds` of a call that ends at `end`, split at midnights: each
/// day's share, first day first.
fn by_day<Tz: chrono::TimeZone>(
    end: &chrono::DateTime<Tz>,
    seconds: u64,
) -> Vec<(chrono::NaiveDate, u64)> {
    let mut parts = Vec::new();
    let mut at = end.clone() - chrono::Duration::seconds(seconds as i64);
    let mut left = seconds;
    while left > 0 {
        let day = at.date_naive();
        let midnight = day
            .succ_opt()
            .and_then(|next| next.and_hms_opt(0, 0, 0))
            .and_then(|next| next.and_local_timezone(end.timezone()).earliest());
        let to_midnight = midnight.map_or(left, |midnight| {
            midnight
                .signed_duration_since(at.clone())
                .num_seconds()
                .max(1) as u64
        });
        let taken = to_midnight.min(left);
        parts.push((day, taken));
        left -= taken;
        at += chrono::Duration::seconds(taken as i64);
    }
    parts
}

/// Adds the `seconds` in `room` up to `end`, each day its own share.
fn add_call(
    kept: &mut Kept,
    room: &str,
    name: &str,
    (end, seconds): (chrono::DateTime<chrono::Local>, u64),
) {
    for (day, seconds) in by_day(&end, seconds) {
        add(
            kept,
            &day.format("%Y-%m-%d").to_string(),
            room,
            name,
            seconds,
        );
    }
}

/// Adds `seconds` in `room` on `day`.
fn add(kept: &mut Kept, day: &str, room: &str, name: &str, seconds: u64) {
    *kept
        .days
        .entry(day.to_owned())
        .or_default()
        .entry(room.to_owned())
        .or_default() += seconds;
    if !name.is_empty() {
        kept.names.insert(room.to_owned(), name.to_owned());
    }
}

/// The call this account is in now (room and name), or none: the time of
/// the one before is counted.
pub fn in_call(now: Option<(&str, &str)>) {
    let mut current = CURRENT
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    // Turned off: the call going on isn't kept, as with_people forgets
    // those in it.
    if !crate::extras::voice_stats() {
        *current = None;
        return;
    }
    if current.as_ref().map(|(room, ..)| room.as_str()) == now.map(|(room, _)| room) {
        return;
    }
    if let Some((room, name, since)) = current.take() {
        let time = since.until(awake());
        if time.1 > 0 {
            COUNTS.count(|kept| add_call(kept, &room, &name, time));
        }
    }
    *current = now.map(|(room, name)| (room.to_owned(), name.to_owned(), Since::now()));
}

/// Keeps the time of the call going on, which ends with no more word of
/// it: BACKCORD closes, or changes account.
pub fn finish() {
    in_call(None);
    with_people(&[]);
    COUNTS.flush();
}

/// Counts the call going on as [`finish`] does, and lets go of the account's
/// counts, written on another thread: the next one's are its own.
pub(crate) fn leave_account() {
    in_call(None);
    with_people(&[]);
    COUNTS.leave_account();
}

/// What's kept, with the call going on counted in.
pub fn summary() -> Summary {
    let mut kept = COUNTS.shown(Kept::clone);
    if let Some((room, name, since)) = CURRENT
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .as_ref()
    {
        add_call(&mut kept, room, name, since.until(awake()));
    }
    for (id, (name, since)) in WITH
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .iter()
    {
        add_person(&mut kept, id, name, since.seconds());
    }
    summarize(&kept, chrono::Local::now().date_naive())
}

/// The last day this account was in each voice channel, by its room, as that
/// day's noon here in Unix milliseconds: only while Voice Stats was on.
pub fn last_days() -> BTreeMap<String, u64> {
    COUNTS.shown(last_days_of)
}

fn last_days_of(kept: &Kept) -> BTreeMap<String, u64> {
    let noon = |day: &str| {
        let day = chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()?;
        let noon = day.and_hms_opt(12, 0, 0)?;
        let noon = noon.and_local_timezone(chrono::Local).earliest()?;
        u64::try_from(noon.timestamp_millis()).ok()
    };
    let mut last = BTreeMap::new();
    // The newest day first: a room's first is its last.
    for (day, rooms) in kept.days.iter().rev() {
        let Some(at) = noon(day) else {
            continue;
        };
        for room in rooms.keys() {
            last.entry(room.clone()).or_insert(at);
        }
    }
    last
}

fn summarize(kept: &Kept, today: chrono::NaiveDate) -> Summary {
    let week_start = today - chrono::Days::new(6);
    let mut summary = Summary::default();
    let mut rooms: BTreeMap<&str, u64> = BTreeMap::new();
    for (day, by_room) in &kept.days {
        let date = chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").ok();
        let seconds: u64 = by_room.values().sum();
        summary.total += seconds;
        if date == Some(today) {
            summary.today += seconds;
        }
        if date.is_some_and(|date| date >= week_start && date <= today) {
            summary.week += seconds;
        }
        for (room, seconds) in by_room {
            *rooms.entry(room).or_default() += seconds;
        }
    }
    let mut top: Vec<(String, u64)> = rooms
        .into_iter()
        .map(|(room, seconds)| {
            let name = kept
                .names
                .get(room)
                .cloned()
                .unwrap_or_else(|| room.to_owned());
            (name, seconds)
        })
        .collect();
    top.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    top.truncate(10);
    summary.top = top;
    let mut people: Vec<(String, u64)> = kept
        .people
        .iter()
        .filter(|(_, seconds)| **seconds > 0)
        .map(|(id, seconds)| {
            let name = kept
                .people_names
                .get(id)
                .cloned()
                .unwrap_or_else(|| id.clone());
            (name, *seconds)
        })
        .collect();
    people.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    people.truncate(10);
    summary.people = people;
    summary
}

/// Seconds as `2 h 05 min` or `7 min`.
pub fn duration(seconds: u64) -> String {
    let (hours, minutes) = (seconds / 3600, seconds % 3600 / 60);
    if hours > 0 {
        format!("{hours} h {minutes:02} min")
    } else {
        format!("{minutes} min")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_over_midnight_counts_on_both_days() {
        use chrono::TimeZone;
        let end = chrono::Utc.with_ymd_and_hms(2026, 3, 2, 0, 30, 0).unwrap();
        let day = |d| chrono::NaiveDate::from_ymd_opt(2026, 3, d).unwrap();
        assert_eq!(by_day(&end, 3600), vec![(day(1), 1800), (day(2), 1800)]);
        assert_eq!(by_day(&end, 600), vec![(day(2), 600)]);
        let february = chrono::NaiveDate::from_ymd_opt(2026, 2, 28).unwrap();
        assert_eq!(
            by_day(&end, 86_400 + 3600),
            vec![(february, 1800), (day(1), 86_400), (day(2), 1800)]
        );
    }

    #[test]
    fn a_rooms_last_day_is_the_newest_it_was_in() {
        let rooms = |rooms: &[&str]| -> BTreeMap<String, u64> {
            let rooms = rooms.iter().map(|room| ((*room).to_owned(), 60));
            rooms.collect()
        };
        let kept = Kept {
            days: BTreeMap::from([
                ("2026-03-01".to_owned(), rooms(&["den", "hall"])),
                ("2026-03-04".to_owned(), rooms(&["den"])),
                ("not a day".to_owned(), rooms(&["attic"])),
            ]),
            ..Default::default()
        };
        let last = last_days_of(&kept);
        let day = |room: &str| {
            let date = crate::clock::date(last[room] / 1000).expect("a day");
            date.to_string()
        };
        assert_eq!([day("den"), day("hall")], ["2026-03-04", "2026-03-01"]);
        assert_eq!(last.len(), 2);
    }

    /// A call an hour long that the computer then slept through until
    /// morning is an hour, on the evening it was.
    #[test]
    fn the_time_asleep_isnt_time_in_the_call() {
        use chrono::TimeZone;
        let evening = chrono::Local
            .with_ymd_and_hms(2026, 3, 1, 20, 0, 0)
            .unwrap();
        let since = Since {
            at: evening,
            awake: Duration::from_secs(500),
        };
        let (end, seconds) = since.until(Duration::from_secs(500 + 3600));
        assert_eq!(seconds, 3600);
        assert_eq!(
            by_day(&end, seconds),
            vec![(chrono::NaiveDate::from_ymd_opt(2026, 3, 1).unwrap(), 3600)]
        );
    }

    #[test]
    fn sums_today_the_week_and_the_rooms() {
        let mut kept = Kept::default();
        add(&mut kept, "2026-12-06", "a", "Generale", 600);
        add(&mut kept, "2026-12-03", "b", "Giochi", 3600);
        add(&mut kept, "2026-11-01", "a", "Generale", 60);
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 6).expect("date");
        let summary = summarize(&kept, today);
        assert_eq!(summary.today, 600);
        assert_eq!(summary.week, 4200);
        assert_eq!(summary.total, 4260);
        assert_eq!(
            summary.top,
            vec![("Giochi".to_owned(), 3600), ("Generale".to_owned(), 660)]
        );
    }

    #[test]
    fn sums_the_time_with_each_person() {
        let mut kept = Kept::default();
        add_person(&mut kept, "1", "Sam", 120);
        add_person(&mut kept, "2", "Ada", 600);
        add_person(&mut kept, "1", "Sammy", 60);
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 6).expect("date");
        let summary = summarize(&kept, today);
        assert_eq!(
            summary.people,
            vec![("Ada".to_owned(), 600), ("Sammy".to_owned(), 180)]
        );
    }

    #[test]
    fn shows_durations() {
        assert_eq!(duration(420), "7 min");
        assert_eq!(duration(7500), "2 h 05 min");
    }
}
