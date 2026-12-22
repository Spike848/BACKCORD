//! Three small plug-ins' parts the window shares with the core: Quick
//! Delete's switch (a key deletes this account's newest message in the
//! open channel), Send Timestamps' Discord timestamps (`<t:SECONDS:STYLE>`)
//! and the times written in a draft it turns into them on a key, and Game
//! Activity Toggle has nothing here (it flips `Action::ShowGame`).

use std::{
    cell::Cell,
    sync::atomic::{AtomicBool, Ordering},
};

use chrono::{NaiveDate, NaiveTime, TimeZone};

/// Quick Delete, off unless turned on.
static QUICK_DELETE: AtomicBool = AtomicBool::new(false);

/// Send Timestamps' key that turns the times written in the draft into
/// timestamps: on only with the plug-in and its switch.
static CONVERT_TIMES: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// A test's own switches, so tests running side by side don't turn
    /// each other's on and off: off unless the test turns them on.
    static TEST_SWITCHES: Cell<(bool, bool)> = const { Cell::new((false, false)) };
}

pub fn set_quick_delete(on: bool) {
    if cfg!(test) || cfg!(feature = "test-fixtures") {
        TEST_SWITCHES.with(|kept| kept.set((on, kept.get().1)));
    }
    QUICK_DELETE.store(on, Ordering::Relaxed);
}

pub fn quick_delete() -> bool {
    if cfg!(test) || cfg!(feature = "test-fixtures") {
        return TEST_SWITCHES.with(|kept| kept.get().0);
    }
    QUICK_DELETE.load(Ordering::Relaxed)
}

pub fn set_convert_times(on: bool) {
    if cfg!(test) || cfg!(feature = "test-fixtures") {
        TEST_SWITCHES.with(|kept| kept.set((kept.get().0, on)));
    }
    CONVERT_TIMES.store(on, Ordering::Relaxed);
}

pub fn convert_times() -> bool {
    if cfg!(test) || cfg!(feature = "test-fixtures") {
        return TEST_SWITCHES.with(|kept| kept.get().1);
    }
    CONVERT_TIMES.load(Ordering::Relaxed)
}

/// Discord's timestamp styles, in the order its picker lists them, with
/// what each shows: short and long time, short and long date, the date
/// with the time, that with the weekday, and how long from now.
pub const STYLES: [(char, &str); 7] = [
    ('t', "Short time"),
    ('T', "Long time"),
    ('d', "Short date"),
    ('D', "Long date"),
    ('f', "Short date and time"),
    ('F', "Long date and time"),
    ('R', "Relative"),
];

/// The style a new timestamp takes: the long date and time.
pub const DEFAULT_STYLE: usize = 5;

/// A Discord timestamp: `<t:SECONDS:STYLE>`.
pub fn tag(seconds: i64, style: char) -> String {
    format!("<t:{seconds}:{style}>")
}

/// A date (YYYY-MM-DD) and a time (H:MM or HH:MM) on this computer's clock
/// in Unix seconds; none if either doesn't read.
pub fn local_seconds(date: &str, time: &str) -> Option<i64> {
    seconds_in(&chrono::Local, date, time)
}

fn seconds_in<Tz: TimeZone>(zone: &Tz, date: &str, time: &str) -> Option<i64> {
    let date = NaiveDate::parse_from_str(date.trim(), "%Y-%m-%d").ok()?;
    let time = NaiveTime::parse_from_str(time.trim(), "%H:%M").ok()?;
    zone.from_local_datetime(&date.and_time(time))
        .earliest()
        .map(|at| at.timestamp())
}

/// Now on this computer's clock, as a date and a time Send Timestamps'
/// fields take.
pub fn now_fields() -> (String, String) {
    let now = chrono::Local::now();
    (
        now.format("%Y-%m-%d").to_string(),
        now.format("%H:%M").to_string(),
    )
}

/// `text` with the times written in it today (15:30, 3pm, 3:30 PM, 9 a.m.)
/// as short-time timestamps on this computer's clock, so each reader sees
/// them in their own; what's in backticks stays as written.
pub fn times_to_timestamps(text: &str) -> String {
    times_in(&chrono::Local, text, chrono::Local::now().date_naive())
}

fn times_in<Tz: TimeZone>(zone: &Tz, text: &str, day: NaiveDate) -> String {
    let mut out = String::with_capacity(text.len());
    // Outside backticks every other piece; a code span or block is left
    // alone.
    for (index, piece) in text.split('`').enumerate() {
        if index > 0 {
            out.push('`');
        }
        if index % 2 == 1 {
            out.push_str(piece);
        } else {
            convert_piece(zone, piece, day, &mut out);
        }
    }
    out
}

/// A time written at the start of `rest`: how long it is, its hour and
/// its minute.
fn time_at(rest: &str) -> Option<(usize, u32, u32)> {
    let bytes = rest.as_bytes();
    let digits = bytes
        .iter()
        .take(2)
        .take_while(|b| b.is_ascii_digit())
        .count();
    if digits == 0 {
        return None;
    }
    let mut hour: u32 = rest[..digits].parse().ok()?;
    let mut at = digits;
    let mut minute = None;
    if bytes.get(at) == Some(&b':')
        && bytes.get(at + 1).is_some_and(u8::is_ascii_digit)
        && bytes.get(at + 2).is_some_and(u8::is_ascii_digit)
    {
        minute = Some(rest[at + 1..at + 3].parse::<u32>().ok()?);
        at += 3;
    }
    // am or pm, after a space or not, with or without dots.
    let mut half = None;
    let after = rest[at..].strip_prefix(' ').map_or(at, |_| at + 1);
    let lower = rest[after..]
        .get(..4)
        .unwrap_or(&rest[after..])
        .to_ascii_lowercase();
    for (written, pm) in [("a.m.", false), ("p.m.", true), ("am", false), ("pm", true)] {
        // Not the start of a longer word: "15:30 amici" is a time.
        if lower.starts_with(written)
            && !rest[after + written.len()..].starts_with(char::is_alphanumeric)
        {
            half = Some(pm);
            at = after + written.len();
            break;
        }
    }
    // It ends where a word would: not in a longer number, word or time.
    if let Some(next) = rest[at..].chars().next()
        && (next.is_alphanumeric()
            || next == ':'
            || (next == '.'
                && half.is_none()
                && rest[at + 1..].starts_with(|c: char| c.is_ascii_digit())))
    {
        return None;
    }
    let minute = minute.unwrap_or(0);
    if minute > 59 {
        return None;
    }
    match half {
        Some(pm) => {
            if !(1..=12).contains(&hour) {
                return None;
            }
            hour = match (hour, pm) {
                (12, false) => 0,
                (12, true) => 12,
                (hour, true) => hour + 12,
                (hour, false) => hour,
            };
        }
        // A bare number is no time; one with minutes is, on a 24-hour clock.
        None if at == digits => return None,
        None if hour > 23 => return None,
        None => {}
    }
    Some((at, hour, minute))
}

fn convert_piece<Tz: TimeZone>(zone: &Tz, piece: &str, day: NaiveDate, out: &mut String) {
    let mut copied = 0;
    let mut index = 0;
    while index < piece.len() {
        let rest = &piece[index..];
        let starts = rest.starts_with(|c: char| c.is_ascii_digit())
            && !piece[..index].chars().next_back().is_some_and(|before| {
                before.is_alphanumeric() || matches!(before, ':' | '.' | '/' | '<' | '-' | '_')
            });
        if starts
            && let Some((length, hour, minute)) = time_at(rest)
            && let Some(time) = NaiveTime::from_hms_opt(hour, minute, 0)
            && let Some(at) = zone.from_local_datetime(&day.and_time(time)).earliest()
        {
            out.push_str(&piece[copied..index]);
            out.push_str(&tag(at.timestamp(), 't'));
            index += length;
            copied = index;
            continue;
        }
        // On to the next character, past a number's digits at once.
        let step = rest
            .char_indices()
            .skip(1)
            .find(|(_, c)| !(c.is_ascii_digit() && starts))
            .map_or(rest.len(), |(at, _)| at);
        index += step;
    }
    out.push_str(&piece[copied..]);
}

#[cfg(test)]
mod tests {
    use chrono::{NaiveDate, Utc};

    use super::{STYLES, seconds_in, tag, times_in};

    fn day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, 7).expect("a day")
    }

    /// 2026-12-07 at `hour`:`minute` UTC, as its timestamp says it.
    fn at(hour: u32, minute: u32) -> String {
        let seconds = day()
            .and_hms_opt(hour, minute, 0)
            .expect("a time")
            .and_utc()
            .timestamp();
        tag(seconds, 't')
    }

    #[test]
    fn a_date_and_a_time_read_as_seconds() {
        assert_eq!(seconds_in(&Utc, "2026-12-07", "15:30"), Some(1_796_657_400));
        assert_eq!(seconds_in(&Utc, "2026-12-07", "9:05"), Some(1_796_634_300));
        assert_eq!(seconds_in(&Utc, "07/12/2026", "15:30"), None);
        assert_eq!(seconds_in(&Utc, "2026-12-07", "25:00"), None);
        assert_eq!(tag(1_796_657_400, 'F'), "<t:1796657400:F>");
        assert_eq!(STYLES.len(), 7);
    }

    #[test]
    fn times_written_turn_into_timestamps() {
        let convert = |text: &str| times_in(&Utc, text, day());
        assert_eq!(
            convert("see you alle 15:30 ok"),
            format!("see you alle {} ok", at(15, 30))
        );
        assert_eq!(convert("at 3pm!"), format!("at {}!", at(15, 0)));
        assert_eq!(convert("at 3:30 PM."), format!("at {}.", at(15, 30)));
        assert_eq!(convert("9 a.m. then"), format!("{} then", at(9, 0)));
        assert_eq!(convert("12am"), at(0, 0));
        assert_eq!(convert("12pm"), at(12, 0));
        assert_eq!(convert("08:05"), at(8, 5));
        assert_eq!(convert("15:30 amici"), format!("{} amici", at(15, 30)));
    }

    #[test]
    fn what_isnt_a_time_stays() {
        let convert = |text: &str| times_in(&Utc, text, day());
        for text in [
            "I have 3 cats",
            "siamo 3 amici",
            "version 1.2:30",
            "12:30:45",
            "24:00",
            "13pm",
            "9:75",
            "3pmx",
            "port :8080 and 10:300",
            "<t:1796657400:t>",
            "`at 15:30`",
            "```\nalle 15:30\n```",
            "http://host/12:30",
            "100:30",
        ] {
            assert_eq!(convert(text), text, "{text}");
        }
        assert_eq!(
            convert("`15:30` and 15:30"),
            format!("`15:30` and {}", at(15, 30))
        );
    }
}
