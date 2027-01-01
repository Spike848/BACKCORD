//! Calendar, in Plugins: events of one's own with a note, once or again
//! every day, week, month or year, and a reminder as each comes (or the
//! minutes before it chosen). They're kept in `layout.json` as JSON and
//! worked out here in this computer's time zone; nothing is sent.

use chrono::{Datelike, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime};
use serde::{Deserialize, Serialize};

/// How often an event comes again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Repeat {
    #[default]
    Once,
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

impl Repeat {
    /// In the order the dialog offers them.
    pub const ALL: [Repeat; 5] = [
        Repeat::Once,
        Repeat::Daily,
        Repeat::Weekly,
        Repeat::Monthly,
        Repeat::Yearly,
    ];

    /// Its name, in English for the window to translate.
    pub fn name(self) -> &'static str {
        match self {
            Repeat::Once => "Once",
            Repeat::Daily => "Every day",
            Repeat::Weekly => "Every week",
            Repeat::Monthly => "Every month",
            Repeat::Yearly => "Every year",
        }
    }
}

/// An event on the calendar.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Event {
    pub id: u64,
    pub title: String,
    #[serde(default)]
    pub note: String,
    /// Its first day and time; an event without a time is at 9:00.
    #[serde(with = "minute")]
    pub start: NaiveDateTime,
    #[serde(default)]
    pub repeat: Repeat,
}

/// A day and time kept as `YYYY-MM-DD HH:MM`.
mod minute {
    use chrono::NaiveDateTime;
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    const FORMAT: &str = "%Y-%m-%d %H:%M";

    pub fn serialize<S: Serializer>(when: &NaiveDateTime, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(&when.format(FORMAT).to_string())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<NaiveDateTime, D::Error> {
        let written = String::deserialize(from)?;
        NaiveDateTime::parse_from_str(&written, FORMAT).map_err(D::Error::custom)
    }
}

/// A day as written, `YYYY-MM-DD` (or `DD/MM/YYYY`).
pub fn parse_day(written: &str) -> Option<NaiveDate> {
    let written = written.trim();
    let day = NaiveDate::parse_from_str(written, "%Y-%m-%d")
        .or_else(|_| NaiveDate::parse_from_str(written, "%d/%m/%Y"))
        .ok()?;
    match day.year() {
        // Written with two digits.
        year @ 0..100 => day.with_year(2000 + year),
        100..1000 => None,
        _ => Some(day),
    }
}

/// A time as written, `HH:MM`; none written is 9:00.
pub fn parse_time(written: &str) -> Option<NaiveTime> {
    let written = written.trim();
    if written.is_empty() {
        return NaiveTime::from_hms_opt(9, 0, 0);
    }
    NaiveTime::parse_from_str(written, "%H:%M")
        .or_else(|_| NaiveTime::parse_from_str(written, "%H.%M"))
        .ok()
}

/// The events kept as `json`; none for what isn't.
pub fn parse(json: &str) -> Vec<Event> {
    serde_json::from_str(json).unwrap_or_default()
}

/// The events as they're kept.
pub fn to_json(events: &[Event]) -> String {
    serde_json::to_string(events).unwrap_or_else(|_| "[]".into())
}

/// The day `months` months after `day`, if it has that day of the month.
fn add_months(day: NaiveDate, months: u32) -> Option<NaiveDate> {
    let total = day.year() * 12 + day.month0() as i32 + months as i32;
    NaiveDate::from_ymd_opt(
        total.div_euclid(12),
        total.rem_euclid(12) as u32 + 1,
        day.day(),
    )
}

impl Event {
    /// Its `n`th time, from 0; none for a time that doesn't come (a 31st
    /// in a shorter month, the 29th of February in other years).
    fn nth(&self, n: u32) -> Option<NaiveDateTime> {
        let date = self.start.date();
        let time = self.start.time();
        let day = match self.repeat {
            Repeat::Once => (n == 0).then_some(date)?,
            // Past the last day there is, it doesn't come.
            Repeat::Daily => date.checked_add_signed(Duration::days(n.into()))?,
            Repeat::Weekly => date.checked_add_signed(Duration::weeks(n.into()))?,
            Repeat::Monthly => add_months(date, n)?,
            Repeat::Yearly => add_months(date, n.checked_mul(12)?)?,
        };
        Some(day.and_time(time))
    }

    /// Its first time at `from` or after.
    pub fn next(&self, from: NaiveDateTime) -> Option<NaiveDateTime> {
        if self.start >= from {
            return Some(self.start);
        }
        // Straight to about where `from` is, then on.
        let behind = (from - self.start).num_days().max(0) as u32;
        let skip = match self.repeat {
            Repeat::Once => return None,
            Repeat::Daily => behind,
            Repeat::Weekly => behind / 7,
            Repeat::Monthly => behind / 31,
            Repeat::Yearly => behind / 366,
        };
        (skip.saturating_sub(1)..skip + 2_000)
            .filter_map(|n| self.nth(n))
            .find(|when| *when >= from)
    }
}

/// The next `count` times of `events` from `from`, soonest first, with
/// the event of each.
pub fn upcoming(
    events: &[Event],
    from: NaiveDateTime,
    count: usize,
) -> Vec<(NaiveDateTime, &Event)> {
    let mut times: Vec<(NaiveDateTime, &Event)> = Vec::new();
    for event in events {
        let mut at = from;
        for _ in 0..count {
            let Some(when) = event.next(at) else {
                break;
            };
            times.push((when, event));
            let Some(after) = when.checked_add_signed(Duration::seconds(1)) else {
                break;
            };
            at = after;
        }
    }
    times.sort_by_key(|(when, event)| (*when, event.id));
    times.truncate(count);
    times
}

/// The events whose reminder, `before` minutes ahead of them, falls after
/// `since` and by `now`, with the time of each; and those still to come whose
/// reminder's time had gone by as they were added, or as BACKCORD started.
/// Those `told` of already are left out.
pub fn due<'a>(
    events: &'a [Event],
    since: NaiveDateTime,
    now: NaiveDateTime,
    before: i64,
    told: &[(u64, NaiveDateTime)],
) -> Vec<(NaiveDateTime, &'a Event)> {
    // A year at most: more would be past what a date holds.
    let ahead = Duration::minutes(before.clamp(0, 366 * 24 * 60));
    events
        .iter()
        .filter_map(|event| {
            let due = |from: NaiveDateTime| {
                let when = event.next(from + Duration::seconds(1))?;
                (when - ahead <= now && !told.contains(&(event.id, when))).then_some((when, event))
            };
            due(since + ahead).or_else(|| due(since))
        })
        .collect()
}

/// Since when reminders are still to be looked for, last looked for at
/// `last`, and what to take as last at the next look. A clock put back an
/// hour at most, as summer time ends, comes again through times already told
/// of; one put back further was wrong, and starts from now.
pub fn looked(last: Option<NaiveDateTime>, now: NaiveDateTime) -> (NaiveDateTime, NaiveDateTime) {
    let since = last.unwrap_or(now);
    if since > now && since - now <= Duration::hours(1) {
        (since, since)
    } else {
        (since, now)
    }
}

/// The time now, on this computer's clock.
pub fn now() -> NaiveDateTime {
    Local::now().naive_local()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(day: &str, time: &str) -> NaiveDateTime {
        parse_day(day).unwrap().and_time(parse_time(time).unwrap())
    }

    fn event(id: u64, start: NaiveDateTime, repeat: Repeat) -> Event {
        Event {
            id,
            title: format!("event {id}"),
            note: String::new(),
            start,
            repeat,
        }
    }

    #[test]
    fn days_and_times_read_as_written() {
        assert_eq!(
            parse_day("2026-12-08"),
            NaiveDate::from_ymd_opt(2026, 12, 8)
        );
        assert_eq!(
            parse_day("08/12/2026"),
            NaiveDate::from_ymd_opt(2026, 12, 8)
        );
        assert_eq!(parse_day("tomorrow"), None);
        assert_eq!(parse_time(""), NaiveTime::from_hms_opt(9, 0, 0));
        assert_eq!(parse_time("18:30"), NaiveTime::from_hms_opt(18, 30, 0));
        assert_eq!(parse_time("25:00"), None);
    }

    #[test]
    fn repeating_events_come_again() {
        let weekly = event(1, at("2026-12-01", "10:00"), Repeat::Weekly);
        assert_eq!(
            weekly.next(at("2026-12-08", "09:00")),
            Some(at("2026-12-08", "10:00"))
        );
        assert_eq!(
            weekly.next(at("2026-12-08", "10:01")),
            Some(at("2026-12-15", "10:00"))
        );
        let monthly = event(2, at("2026-01-31", "08:00"), Repeat::Monthly);
        assert_eq!(
            monthly.next(at("2026-02-01", "00:00")),
            Some(at("2026-03-31", "08:00"))
        );
        let leap = event(3, at("2024-02-29", "12:00"), Repeat::Yearly);
        assert_eq!(
            leap.next(at("2024-03-01", "00:00")),
            Some(at("2028-02-29", "12:00"))
        );
        let once = event(4, at("2026-01-01", "12:00"), Repeat::Once);
        assert_eq!(once.next(at("2026-06-01", "00:00")), None);
        let daily = event(5, at("2020-01-01", "07:00"), Repeat::Daily);
        assert_eq!(
            daily.next(at("2026-12-08", "08:00")),
            Some(at("2026-12-09", "07:00"))
        );
    }

    #[test]
    fn reminders_fall_due_once() {
        let events = vec![event(1, at("2026-12-08", "10:00"), Repeat::Daily)];
        let before = at("2026-12-08", "09:49");
        let tick = at("2026-12-08", "09:50");
        assert_eq!(
            due(&events, before, tick, 10, &[]).len(),
            1,
            "ten minutes ahead"
        );
        let told = [(1, at("2026-12-08", "10:00"))];
        assert!(due(&events, tick, at("2026-12-08", "09:51"), 10, &told).is_empty());
        assert_eq!(
            due(&events, tick, at("2026-12-08", "10:00"), 0, &[]).len(),
            1
        );
        // However far ahead is asked, the dates hold.
        let _ = due(&events, before, tick, i64::MAX, &[]);
    }

    /// As summer time ends the hour before three comes twice: its reminder
    /// comes once.
    #[test]
    fn an_hour_that_comes_twice_reminds_once() {
        let events = vec![event(1, at("2026-10-25", "02:30"), Repeat::Daily)];
        let mut last = None;
        let mut told = 0;
        for time in [
            "02:00", "02:30", "02:59", "02:00", "02:30", "02:59", "03:10",
        ] {
            let now = at("2026-10-25", time);
            let (since, next) = looked(last, now);
            told += due(&events, since, now, 0, &[]).len();
            last = Some(next);
        }
        assert_eq!(told, 1);
        // A clock that was a day ahead doesn't hold back the day's.
        let (since, now) = (at("2026-10-26", "12:00"), at("2026-10-25", "12:00"));
        assert_eq!(looked(Some(since), now).1, now);
    }

    /// An event on the last day there is, as a setup from someone else may
    /// hold, took the window down as the calendar showed.
    #[test]
    fn an_event_on_the_last_day_there_is_doesnt_panic() {
        let last = NaiveDate::MAX.and_time(NaiveTime::from_hms_opt(23, 59, 59).unwrap());
        for repeat in Repeat::ALL {
            let events = vec![event(1, last, repeat)];
            assert_eq!(upcoming(&events, at("2026-12-08", "00:00"), 4).len(), 1);
        }
    }

    #[test]
    fn upcoming_lists_the_soonest_first() {
        let events = vec![
            event(1, at("2026-12-10", "10:00"), Repeat::Once),
            event(2, at("2026-12-08", "12:00"), Repeat::Daily),
        ];
        let listed = upcoming(&events, at("2026-12-08", "00:00"), 4);
        let ids: Vec<u64> = listed.iter().map(|(_, event)| event.id).collect();
        assert_eq!(ids, [2, 2, 1, 2]);
        assert_eq!(parse(&to_json(&events)), events);
    }

    #[test]
    fn a_year_of_two_digits_is_this_centurys() {
        let day = NaiveDate::from_ymd_opt(2027, 12, 8);
        assert_eq!(parse_day("08/12/27"), day);
        assert_eq!(parse_day("27-12-08"), day);
        assert_eq!(parse_day("08/12/270"), None);
    }
}
