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
#[derive(Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Kept {
    #[serde(default)]
    pub days: BTreeMap<String, BTreeMap<String, u64>>,
    #[serde(default)]
    pub names: BTreeMap<String, String>,
}

/// Voice Stats as Settings shows them, in seconds.
#[derive(Debug, Default, PartialEq)]
pub struct Summary {
    pub today: u64,
    pub week: u64,
    pub total: u64,
    /// The rooms with the most time, most first: name and seconds.
    pub top: Vec<(String, u64)>,
}

/// Keeps Voice Stats in the file at `path`.
pub fn keep_in(path: PathBuf) {
    let _ = PATH.set(path);
}

fn read() -> Kept {
    PATH.get()
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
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
    if current.as_ref().map(|(room, ..)| room.as_str()) == now.map(|(room, _)| room) {
        return;
    }
    if let Some((room, name, since)) = current.take() {
        let seconds = since.elapsed().as_secs();
        if seconds > 0
            && let Some(path) = PATH.get()
        {
            let mut kept = read();
            add(&mut kept, &today(), &room, &name, seconds);
            match serde_json::to_vec(&kept) {
                Ok(bytes) => {
                    if let Err(error) = std::fs::write(path, bytes) {
                        tracing::warn!(%error, "could not keep Voice Stats");
                    }
                }
                Err(error) => tracing::warn!(%error, "could not write Voice Stats"),
            }
        }
    }
    if crate::extras::voice_stats() {
        *current = now.map(|(room, name)| (room.to_owned(), name.to_owned(), Instant::now()));
    }
}

/// What's kept, with the call going on counted in.
pub fn summary() -> Summary {
    let mut kept = read();
    if let Some((room, name, since)) = CURRENT
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .as_ref()
    {
        add(&mut kept, &today(), room, name, since.elapsed().as_secs());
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
    fn shows_durations() {
        assert_eq!(duration(420), "7 min");
        assert_eq!(duration(7500), "2 h 05 min");
    }
}
