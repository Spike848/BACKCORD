//! Voice Stats: how long this account spends in each voice channel, kept by
//! day in `voice-stats.json` beside the other data, only while the plug-in
//! is on.

use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{Mutex, OnceLock},
    time::Instant,
};

use serde::{Deserialize, Serialize};

static PATH: OnceLock<PathBuf> = OnceLock::new();

/// The call going on: its room, its name and since when.
static CURRENT: Mutex<Option<(String, String, Instant)>> = Mutex::new(None);

/// What the file keeps: seconds by day (`YYYY-MM-DD`) and room, and each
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
static WITH: Mutex<BTreeMap<String, (String, Instant)>> = Mutex::new(BTreeMap::new());

/// Adds `seconds` with the person `id`, last named `name`.
fn add_person(kept: &mut Kept, id: &str, name: &str, seconds: u64) {
    *kept.people.entry(id.to_owned()).or_default() += seconds;
    if !name.is_empty() {
        kept.people_names.insert(id.to_owned(), name.to_owned());
    }
}

fn write(kept: &Kept) {
    let Some(path) = PATH.get() else {
        return;
    };
    match serde_json::to_vec(kept) {
        Ok(bytes) => {
            // Whole or not at all: a write cut short (a crash, the power
            // going) leaves the last one, never half a file.
            let fresh = path.with_extension("json.new");
            if let Err(error) =
                std::fs::write(&fresh, bytes).and_then(|()| std::fs::rename(&fresh, path))
            {
                tracing::warn!(%error, "could not keep Voice Stats");
            }
        }
        Err(error) => tracing::warn!(%error, "could not write Voice Stats"),
    }
}

/// The others in the call with this account now, by user id and name:
/// the time with those who went, or with everyone once the call ends
/// (none), goes in the file.
pub fn with_people(now: &[(String, String)]) {
    let mut with = WITH.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let gone: Vec<String> = with
        .keys()
        .filter(|id| !now.iter().any(|(person, _)| person == *id))
        .cloned()
        .collect();
    if !gone.is_empty() {
        let found = read();
        let readable = found.is_some();
        let mut kept = found.unwrap_or_default();
        let mut changed = false;
        for id in gone {
            if let Some((name, since)) = with.remove(&id) {
                let seconds = since.elapsed().as_secs();
                if seconds > 0 {
                    add_person(&mut kept, &id, &name, seconds);
                    changed = true;
                }
            }
        }
        if changed && readable {
            write(&kept);
        }
    }
    if crate::extras::voice_stats() {
        for (id, name) in now {
            with.entry(id.clone())
                .or_insert_with(|| (name.clone(), Instant::now()));
        }
    } else {
        with.clear();
    }
}

/// Keeps Voice Stats in the file at `path`.
pub fn keep_in(path: PathBuf) {
    let _ = PATH.set(path);
}

/// What the file keeps, nothing before there's one; none when it's there
/// but couldn't be read, which must not be written over.
fn read() -> Option<Kept> {
    let Some(path) = PATH.get() else {
        return Some(Kept::default());
    };
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Some(Kept::default());
        }
        Err(error) => {
            tracing::warn!(%error, "Voice Stats' file couldn't be read");
            return None;
        }
    };
    Some(serde_json::from_slice(&bytes).unwrap_or_else(|error| {
        // One that can't be read is kept aside, not written over: the
        // history in it isn't lost to the next call's save.
        tracing::warn!(%error, "Voice Stats' file can't be read; kept as voice-stats.json.broken");
        let _ = std::fs::rename(path, path.with_extension("json.broken"));
        Kept::default()
    }))
}

/// The file's times and size as [`summary`] last read it, and what it kept.
type Seen = (Option<std::time::SystemTime>, u64, Kept);

/// What the file keeps, read again only once it changed: Settings' page
/// asks at each draw.
fn read_again() -> Kept {
    static SEEN: Mutex<Option<Seen>> = Mutex::new(None);
    let Some(file) = PATH.get().and_then(|path| std::fs::metadata(path).ok()) else {
        return Kept::default();
    };
    let (modified, size) = (file.modified().ok(), file.len());
    let mut seen = SEEN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some((at, long, kept)) = &*seen
        && (*at, *long) == (modified, size)
    {
        return kept.clone();
    }
    let Some(kept) = read() else {
        return Kept::default();
    };
    *seen = Some((modified, size, kept.clone()));
    kept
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

/// Adds `seconds` in `room` up to now, each day its own share.
fn add_call(kept: &mut Kept, room: &str, name: &str, seconds: u64) {
    for (day, seconds) in by_day(&chrono::Local::now(), seconds) {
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
/// the one before goes in the file.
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
        let seconds = since.elapsed().as_secs();
        if seconds > 0
            && PATH.get().is_some()
            && let Some(mut kept) = read()
        {
            add_call(&mut kept, &room, &name, seconds);
            write(&kept);
        }
    }
    *current = now.map(|(room, name)| (room.to_owned(), name.to_owned(), Instant::now()));
}

/// Keeps the time of the call going on, which ends with no more word of
/// it: BACKCORD closes, or changes account.
pub fn finish() {
    in_call(None);
    with_people(&[]);
}

/// What's kept, with the call going on counted in.
pub fn summary() -> Summary {
    let mut kept = read_again();
    if let Some((room, name, since)) = CURRENT
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .as_ref()
    {
        add_call(&mut kept, room, name, since.elapsed().as_secs());
    }
    for (id, (name, since)) in WITH
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .iter()
    {
        add_person(&mut kept, id, name, since.elapsed().as_secs());
    }
    summarize(&kept, chrono::Local::now().date_naive())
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
