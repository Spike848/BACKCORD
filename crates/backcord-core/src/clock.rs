//! Message times and days in the local time zone and the chosen date format.

use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};

use chrono::{DateTime, Local, TimeZone};

/// How a date's day, month and year are ordered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DateFormat {
    /// `20/10/2026`, `20 October 2026`.
    DayMonthYear,
    /// `10/20/2026`, `October 20, 2026`.
    MonthDayYear,
    /// `2026-10-20`.
    YearMonthDay,
}

impl DateFormat {
    pub const ALL: [DateFormat; 3] = [
        DateFormat::DayMonthYear,
        DateFormat::MonthDayYear,
        DateFormat::YearMonthDay,
    ];

    fn numeric(self) -> &'static str {
        match self {
            Self::DayMonthYear => "%d/%m/%Y",
            Self::MonthDayYear => "%m/%d/%Y",
            Self::YearMonthDay => "%Y-%m-%d",
        }
    }

    fn long(self) -> &'static str {
        match self {
            Self::DayMonthYear => "%-d %B %Y",
            Self::MonthDayYear => "%B %-d, %Y",
            Self::YearMonthDay => "%Y-%m-%d",
        }
    }
}

/// Custom Timestamps' format (checked by `tweaks::format_ok`), while on.
static CUSTOM_FORMAT: std::sync::RwLock<Option<String>> = std::sync::RwLock::new(None);

/// Custom Timestamps: message times in `format`, a strftime format chrono
/// writes, or as usual for none.
pub fn set_custom_format(format: Option<String>) {
    *CUSTOM_FORMAT
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = format;
}

const AUTO_FORMAT: u8 = 0;
static FORMAT: AtomicU8 = AtomicU8::new(AUTO_FORMAT);

/// Sets the date format for what follows; none follows the clock: 12-hour is
/// month first.
pub fn set_date_format(format: Option<DateFormat>) {
    let format = format.map_or(AUTO_FORMAT, |format| {
        DateFormat::ALL
            .iter()
            .position(|&f| f == format)
            .unwrap_or(0) as u8
            + 1
    });
    FORMAT.store(format, Ordering::Relaxed);
}

fn format_for(twelve_hour: bool) -> DateFormat {
    match FORMAT.load(Ordering::Relaxed) {
        AUTO_FORMAT if twelve_hour => DateFormat::MonthDayYear,
        AUTO_FORMAT => DateFormat::DayMonthYear,
        chosen => DateFormat::ALL[usize::from(chosen - 1).min(2)],
    }
}

/// Now, in Unix milliseconds.
pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

/// How long the computer has run, without the time it slept: a call it
/// slept through isn't hours together. Windows' `Instant` counts them.
#[cfg(windows)]
pub fn awake() -> std::time::Duration {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn QueryUnbiasedInterruptTime(time: *mut u64) -> i32;
    }
    let mut time = 0;
    // SAFETY: it only writes the time in `time`, which outlives the call.
    unsafe { QueryUnbiasedInterruptTime(&mut time) };
    // In tenths of a microsecond.
    std::time::Duration::from_micros(time / 10)
}

/// The time since it was first asked, without the time the computer slept:
/// elsewhere `Instant` leaves that out.
#[cfg(not(windows))]
pub fn awake() -> std::time::Duration {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed()
}

/// How long the computer has run, or since this was first asked, with the
/// time it slept: what it grew by beyond [`awake`] is a sleep.
pub fn since_boot() -> std::time::Duration {
    let pretended = PRETENDED.load(Ordering::Relaxed);
    running() + std::time::Duration::from_millis(pretended)
}

/// Linux's `Instant` leaves the sleep out; this clock counts it.
#[cfg(target_os = "linux")]
fn running() -> std::time::Duration {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: it only writes the time in `time`, which outlives the call.
    unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &raw mut time) };
    std::time::Duration::new(
        u64::try_from(time.tv_sec).unwrap_or(0),
        u32::try_from(time.tv_nsec).unwrap_or(0),
    )
}

#[cfg(not(target_os = "linux"))]
fn running() -> std::time::Duration {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed()
}

/// The time now with and without the computer's sleep, for [`slept_through`].
pub type Look = (std::time::Duration, std::time::Duration);

pub fn look() -> Look {
    (since_boot(), awake())
}

/// How long a sleep makes a call come back muted: Discord no longer waits
/// for it by then.
const LONG_SLEEP: std::time::Duration = std::time::Duration::from_secs(60);

/// Whether the computer slept that long between two looks.
pub fn slept_through(before: Look, now: Look) -> bool {
    let (since, awake) = (
        now.0.saturating_sub(before.0),
        now.1.saturating_sub(before.1),
    );
    since.saturating_sub(awake) >= LONG_SLEEP
}

/// What a call that comes back muted after a sleep says.
pub const BACK_MUTED: &str = "The computer went to sleep. You're back in the call, muted.";

/// How long it says so, unless unmuted sooner.
pub const BACK_MUTED_SAID: std::time::Duration = std::time::Duration::from_secs(60);

/// Notices that the computer slept through a call whose connection comes
/// back on its own (a Matrix one), and what the call then says.
#[derive(Debug)]
pub struct SleepWatch {
    looked: Look,
    /// It slept, and the call hasn't said so for long enough yet.
    tells: bool,
    /// Since when the call says so.
    said: Option<std::time::Instant>,
}

impl SleepWatch {
    /// Watches from now on.
    pub fn begin() -> Self {
        Self {
            looked: look(),
            tells: false,
            said: None,
        }
    }

    /// Whether the computer slept a minute or more since last asked.
    pub fn slept(&mut self) -> bool {
        self.slept_by(look())
    }

    fn slept_by(&mut self, now: Look) -> bool {
        let slept = slept_through(std::mem::replace(&mut self.looked, now), now);
        if slept {
            self.tells = true;
            self.said = None;
        }
        slept
    }

    /// What the call says of it: that it's back, once `connected`, for as
    /// long as it's `muted` and a minute at most.
    pub fn says(&mut self, connected: bool, muted: bool) -> Option<&'static str> {
        self.says_at(connected, muted, std::time::Instant::now())
    }

    fn says_at(
        &mut self,
        connected: bool,
        muted: bool,
        now: std::time::Instant,
    ) -> Option<&'static str> {
        self.tells &= muted;
        if !self.tells || !connected {
            return None;
        }
        let since = *self.said.get_or_insert(now);
        self.tells = now.saturating_duration_since(since) < BACK_MUTED_SAID;
        self.tells.then_some(BACK_MUTED)
    }
}

/// The sleep the tests pretended, in milliseconds.
static PRETENDED: AtomicU64 = AtomicU64::new(0);

/// Held by the tests a pretended sleep of another would disturb, and by those
/// that pretend one: the clock is the whole process's.
#[cfg(test)]
pub static ALONE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Has the computer have slept `time` just now, for the tests: with the fake
/// Discord only, elsewhere it does nothing.
pub fn pretend_slept(time: std::time::Duration) {
    if cfg!(test) || backcord_discord::client::test_server().is_some() {
        let time = u64::try_from(time.as_millis()).unwrap_or(0);
        PRETENDED.fetch_add(time, Ordering::Relaxed);
    }
}

/// Minutes into the local day now, 0 to 1439.
pub fn local_minute() -> u16 {
    use chrono::Timelike;
    let now = Local::now();
    (now.hour() * 60 + now.minute()) as u16
}

/// `text` with Discord's `<t:…>` timestamps written as times; as it is
/// without Discord.
pub fn render_timestamps(text: &str) -> String {
    #[cfg(feature = "discord")]
    return backcord_discord::message::render_timestamps(text);
    #[cfg(not(feature = "discord"))]
    text.to_owned()
}

/// A Discord timestamp, `<t:SECONDS:STYLE>`, as it reads now: `R` says
/// how long from now, `F` the full date and time that shows over any.
pub fn timestamp(seconds: i64, style: char) -> String {
    #[cfg(feature = "discord")]
    return backcord_discord::message::timestamp(seconds, Some(style.encode_utf8(&mut [0; 4])));
    #[cfg(not(feature = "discord"))]
    {
        let _ = style;
        chrono::DateTime::from_timestamp(seconds, 0)
            .unwrap_or_default()
            .with_timezone(&chrono::Local)
            .format("%A, %-d %B %Y %H:%M")
            .to_string()
    }
}

/// Writes the `<t:…>` timestamps in Discord messages on a 12-hour clock from
/// now on, or a 24-hour one, as the app's setting says, and their dates in
/// the format [`set_date_format`] set.
pub fn set_twelve_hour_clock(on: bool) {
    #[cfg(feature = "discord")]
    {
        let dates = format_for(on);
        backcord_discord::message::set_timestamp_format(
            backcord_discord::message::TimestampFormat {
                twelve_hour: on,
                short_date: dates.numeric(),
                long_date: dates.long(),
            },
        );
    }
    #[cfg(not(feature = "discord"))]
    let _ = on;
}

/// Writes the days' and months' names in the `<t:…>` timestamps and a
/// message's full date in Italian from now on, or in English; Voice
/// Narrator speaks the same language.
pub fn set_italian_dates(on: bool) {
    crate::narrator::set_italian(on);
    #[cfg(feature = "discord")]
    backcord_discord::message::set_italian_dates(on);
}

/// The same in any other language, whose words come from the window's
/// table; none for English and Italian. Voice Narrator keeps to English.
#[cfg(feature = "discord")]
pub fn set_language_words(words: Option<backcord_discord::message::LanguageWords>) {
    backcord_discord::message::set_language_words(words);
}

/// The clock time of a Unix time, such as `14:05`.
pub fn time(seconds: u64) -> String {
    time_on(seconds, false)
}

/// The clock time of a Unix time on a 24-hour clock, such as `21:41`, or a 12-hour one,
/// such as `9:41 PM`.
pub fn time_on(seconds: u64, twelve_hour: bool) -> String {
    time_in(&Local, seconds, twelve_hour, false)
}

/// The calendar date of a Unix time, such as `3 October 2026`; empty when unknown.
pub fn day(seconds: u64) -> String {
    if seconds == 0 {
        return String::new();
    }
    day_in(&Local, seconds, format_for(false))
}

/// A profile's date as Discord's client writes it, such as `Nov 5, 2026`,
/// whatever the date format chosen; empty when unknown.
pub fn profile_day(seconds: u64) -> String {
    if seconds == 0 {
        return String::new();
    }
    profile_day_in(&Local, seconds)
}

/// A date in numbers, as Discord's client writes a short one in the date
/// format chosen: `19/11/26`, `11/19/26` or `26-11-19`; empty when unknown.
pub fn short_day(seconds: u64) -> String {
    if seconds == 0 {
        return String::new();
    }
    let format = match format_for(false) {
        DateFormat::DayMonthYear => "%d/%m/%y",
        DateFormat::MonthDayYear => "%-m/%-d/%y",
        DateFormat::YearMonthDay => "%y-%m-%d",
    };
    at(&Local, seconds).format(format).to_string()
}

/// A month as Discord's client writes when a server was made, such as
/// `Nov 2026`; empty when unknown.
pub fn month(seconds: u64) -> String {
    if seconds == 0 {
        return String::new();
    }
    month_in(&Local, seconds)
}

fn month_in<Tz: TimeZone>(zone: &Tz, seconds: u64) -> String
where
    Tz::Offset: std::fmt::Display,
{
    at(zone, seconds).format("%b %Y").to_string()
}

fn profile_day_in<Tz: TimeZone>(zone: &Tz, seconds: u64) -> String
where
    Tz::Offset: std::fmt::Display,
{
    at(zone, seconds).format("%b %-d, %Y").to_string()
}

fn time_in<Tz: TimeZone>(zone: &Tz, seconds: u64, twelve_hour: bool, with_seconds: bool) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let format = match (twelve_hour, with_seconds) {
        (true, false) => "%-I:%M %p",
        (true, true) => "%-I:%M:%S %p",
        (false, false) => "%H:%M",
        (false, true) => "%H:%M:%S",
    };
    at(zone, seconds).format(format).to_string()
}

/// When a Unix time is from `now`, as Discord's client words an audit log
/// entry's: `Today at 21:41`, `Yesterday at …`, `Last Monday at …` within
/// the week before, `Tomorrow at …` or the weekday within the week after,
/// and its [`day`] beyond.
pub fn calendar(seconds: u64, now: u64, twelve_hour: bool) -> String {
    calendar_in(&Local, seconds, now, twelve_hour, format_for(twelve_hour))
}

fn calendar_in<Tz: TimeZone>(
    zone: &Tz,
    seconds: u64,
    now: u64,
    twelve_hour: bool,
    dates: DateFormat,
) -> String
where
    Tz::Offset: std::fmt::Display,
{
    near_in(zone, seconds, now, twelve_hour).unwrap_or_else(|| day_in(zone, seconds, dates))
}

/// [`calendar`]'s words within a week of `now`; none beyond.
fn near_in<Tz: TimeZone>(zone: &Tz, seconds: u64, now: u64, twelve_hour: bool) -> Option<String>
where
    Tz::Offset: std::fmt::Display,
{
    let then = at(zone, seconds);
    let days = (then.date_naive() - at(zone, now).date_naive()).num_days();
    let time = time_in(zone, seconds, twelve_hour, false);
    Some(match days {
        0 => format!("Today at {time}"),
        -1 => format!("Yesterday at {time}"),
        1 => format!("Tomorrow at {time}"),
        -6..=-2 => format!("Last {} at {time}", then.format("%A")),
        2..=6 => format!("{} at {time}", then.format("%A")),
        _ => return None,
    })
}

/// When a scheduled event runs, from `now`: its start as [`calendar`]
/// words it, but with the time on any day, such as `14 November 2026 at
/// 21:00`, and its end after a dash, as a time on the same day or a
/// day and time on another.
pub fn event(starts: u64, ends: Option<u64>, now: u64, twelve_hour: bool) -> String {
    event_in(
        &Local,
        starts,
        ends,
        now,
        twelve_hour,
        format_for(twelve_hour),
    )
}

fn event_in<Tz: TimeZone>(
    zone: &Tz,
    starts: u64,
    ends: Option<u64>,
    now: u64,
    twelve_hour: bool,
    dates: DateFormat,
) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let when = |seconds: u64| {
        near_in(zone, seconds, now, twelve_hour).unwrap_or_else(|| {
            let time = time_in(zone, seconds, twelve_hour, false);
            format!("{} at {time}", day_in(zone, seconds, dates))
        })
    };
    let start = when(starts);
    match ends.filter(|&ends| ends > starts) {
        Some(ends) if at(zone, ends).date_naive() == at(zone, starts).date_naive() => {
            format!("{start} – {}", time_in(zone, ends, twelve_hour, false))
        }
        Some(ends) => format!("{start} – {}", when(ends)),
        None => start,
    }
}

/// When a message was sent, as Discord's client stamps it from `now`: its
/// time today, such as `21:41`, `Yesterday at …` or `Tomorrow at …`, and
/// the date before the time on other days, `20/10/2026 21:41` on a 24-hour
/// clock and `10/20/2026 9:41 PM` on a 12-hour one, as British and American
/// English write it, unless a date format is chosen.
pub fn sent(seconds: u64, now: u64, twelve_hour: bool, with_seconds: bool) -> String {
    // Custom Timestamps: the person's own format, on every day.
    if let Some(format) = CUSTOM_FORMAT
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_deref()
    {
        return at(&Local, seconds).format(format).to_string();
    }
    sent_in(
        &Local,
        seconds,
        now,
        twelve_hour,
        with_seconds,
        format_for(twelve_hour),
    )
}

fn sent_in<Tz: TimeZone>(
    zone: &Tz,
    seconds: u64,
    now: u64,
    twelve_hour: bool,
    with_seconds: bool,
    dates: DateFormat,
) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let then = at(zone, seconds);
    let days = (then.date_naive() - at(zone, now).date_naive()).num_days();
    let time = time_in(zone, seconds, twelve_hour, with_seconds);
    match days {
        0 => time,
        -1 => format!("Yesterday at {time}"),
        1 => format!("Tomorrow at {time}"),
        _ => format!("{} {time}", then.format(dates.numeric())),
    }
}

/// How long something that started at `started` has gone on at `now`, both
/// in Unix seconds, to the minute, as a busy voice channel's row shows it:
/// `<1m`, `42m`, `1h 05m`, `2d 3h`. A start after `now`, from a clock that's
/// a little behind Discord's, has only begun.
pub fn lasted(started: u64, now: u64) -> String {
    let minutes = now.saturating_sub(started) / 60;
    let (days, hours, minutes) = (minutes / (24 * 60), minutes / 60 % 24, minutes % 60);
    match (days, hours, minutes) {
        (0, 0, 0) => "<1m".to_owned(),
        (0, 0, minutes) => format!("{minutes}m"),
        (0, hours, minutes) => format!("{hours}h {minutes:02}m"),
        (days, hours, _) => format!("{days}d {hours}h"),
    }
}

/// The local calendar date of a Unix time, which [`day`] names; none when unknown.
pub fn date(seconds: u64) -> Option<chrono::NaiveDate> {
    (seconds != 0).then(|| at(&Local, seconds).date_naive())
}

fn day_in<Tz: TimeZone>(zone: &Tz, seconds: u64, dates: DateFormat) -> String
where
    Tz::Offset: std::fmt::Display,
{
    at(zone, seconds).format(dates.long()).to_string()
}

fn at<Tz: TimeZone>(zone: &Tz, seconds: u64) -> DateTime<Tz> {
    let utc =
        DateTime::from_timestamp(i64::try_from(seconds).unwrap_or(i64::MAX), 0).unwrap_or_default();
    utc.with_timezone(zone)
}

#[cfg(test)]
mod tests {
    use chrono::FixedOffset;

    use super::*;

    #[test]
    fn the_clock_of_time_awake_runs() {
        let before = awake();
        std::thread::sleep(std::time::Duration::from_millis(60));
        let passed = awake() - before;
        // Windows moves it on in steps of up to 16 ms.
        assert!(passed.as_millis() >= 30, "{passed:?}");
        assert!(passed.as_secs() < 30, "{passed:?}");
    }

    /// A nap, or long looks awake, aren't a sleep to come back muted from.
    #[test]
    fn only_a_long_sleep_counts() {
        let seconds = std::time::Duration::from_secs;
        let before = (seconds(100), seconds(50));
        let after = |since: u64, awake: u64| {
            slept_through(before, (seconds(100 + since), seconds(50 + awake)))
        };
        assert!(after(3600, 1) && after(60, 0));
        assert!(!after(3600, 3600) && !after(20, 1) && !after(0, 1));
    }

    #[test]
    fn a_call_slept_through_says_its_back_muted_once_connected_for_a_minute() {
        let seconds = std::time::Duration::from_secs;
        let mut watch = SleepWatch {
            looked: (seconds(100), seconds(50)),
            tells: false,
            said: None,
        };
        let now = std::time::Instant::now();
        assert!(!watch.slept_by((seconds(110), seconds(60))), "awake");
        assert_eq!(watch.says_at(true, true, now), None);
        assert!(watch.slept_by((seconds(3710), seconds(61))));
        assert!(!watch.slept_by((seconds(3715), seconds(66))), "said once");
        assert_eq!(watch.says_at(false, true, now), None, "not back yet");
        let back = now + seconds(20);
        assert_eq!(watch.says_at(true, true, back), Some(BACK_MUTED));
        assert_eq!(
            watch.says_at(true, true, back + seconds(59)),
            Some(BACK_MUTED)
        );
        assert_eq!(watch.says_at(true, true, back + seconds(60)), None);
        assert_eq!(watch.says_at(true, true, back + seconds(61)), None);
        // Unmuted, it's no longer so, nor muted again.
        assert!(watch.slept_by((seconds(9000), seconds(70))));
        assert_eq!(watch.says_at(true, true, back), Some(BACK_MUTED));
        assert_eq!(watch.says_at(true, false, back), None);
        assert_eq!(watch.says_at(true, true, back), None);
    }

    #[test]
    fn a_pretended_sleep_counts_only_with_the_time_asleep() {
        let before = (since_boot(), awake());
        pretend_slept(std::time::Duration::from_secs(300));
        assert!((since_boot() - before.0).as_secs() >= 300);
        assert!((awake() - before.1).as_secs() < 200);
    }

    #[test]
    fn says_how_long_a_voice_session_has_gone_on() {
        let start = 1_767_225_600;
        assert_eq!(lasted(start, start), "<1m");
        assert_eq!(lasted(start, start + 59), "<1m");
        assert_eq!(lasted(start, start + 60), "1m");
        assert_eq!(lasted(start, start + 42 * 60 + 30), "42m");
        assert_eq!(lasted(start, start + 3600 + 5 * 60), "1h 05m");
        assert_eq!(lasted(start, start + 23 * 3600 + 59 * 60 + 59), "23h 59m");
        assert_eq!(
            lasted(start, start + 2 * 86_400 + 3 * 3600 + 7 * 60),
            "2d 3h"
        );
        assert_eq!(lasted(start, start - 5), "<1m", "a clock behind Discord's");
    }

    #[test]
    fn a_profiles_dates_read_as_discords() {
        // 2026-11-05 12:00 UTC.
        let utc = FixedOffset::east_opt(0).unwrap();
        assert_eq!(profile_day_in(&utc, 1_793_880_000), "Nov 5, 2026");
        assert_eq!(profile_day(0), "");
        assert_eq!(month_in(&utc, 1_793_880_000), "Nov 2026");
        assert_eq!(month(0), "");
    }

    #[test]
    fn times_and_days_follow_the_time_zone() {
        // 2026-10-06 23:30 UTC.
        let seconds = 1_791_329_400;
        let utc = FixedOffset::east_opt(0).unwrap();
        let plus_two = FixedOffset::east_opt(2 * 3600).unwrap();
        assert_eq!(time_in(&utc, seconds, false, false), "23:30");
        assert_eq!(time_in(&utc, seconds, true, false), "11:30 PM");
        assert_eq!(time_in(&utc, seconds + 5, false, true), "23:30:05");
        assert_eq!(time_in(&utc, seconds + 5, true, true), "11:30:05 PM");
        assert_eq!(
            day_in(&utc, seconds, DateFormat::DayMonthYear),
            "6 October 2026"
        );
        assert_eq!(time_in(&plus_two, seconds, false, false), "01:30");
        assert_eq!(time_in(&plus_two, seconds, true, false), "1:30 AM");
        assert_eq!(
            day_in(&plus_two, seconds, DateFormat::DayMonthYear),
            "7 October 2026"
        );
        assert_eq!(day(0), "");
    }

    #[test]
    fn calendar_times_count_days_as_discords_client_does() {
        // Tuesday 2026-10-06 23:30 UTC.
        let now = 1_791_329_400;
        let utc = FixedOffset::east_opt(0).unwrap();
        let day = 86_400;
        assert_eq!(
            calendar_in(&utc, now - 60, now, false, DateFormat::DayMonthYear),
            "Today at 23:29"
        );
        assert_eq!(
            calendar_in(&utc, now - day, now, true, DateFormat::DayMonthYear),
            "Yesterday at 11:30 PM"
        );
        assert_eq!(
            calendar_in(&utc, now - 6 * day, now, false, DateFormat::DayMonthYear),
            "Last Wednesday at 23:30"
        );
        assert_eq!(
            calendar_in(&utc, now - 7 * day, now, false, DateFormat::DayMonthYear),
            "29 September 2026"
        );
        assert_eq!(
            calendar_in(&utc, now + day, now, false, DateFormat::DayMonthYear),
            "Tomorrow at 23:30"
        );
        assert_eq!(
            calendar_in(&utc, now + 4 * day, now, false, DateFormat::DayMonthYear),
            "Saturday at 23:30"
        );
    }

    #[test]
    fn event_times_give_the_time_on_any_day_and_the_end() {
        // Tuesday 2026-10-06 23:30 UTC.
        let now = 1_791_329_400;
        let utc = FixedOffset::east_opt(0).unwrap();
        let (hour, day) = (3_600, 86_400);
        assert_eq!(
            event_in(&utc, now + day, None, now, false, DateFormat::DayMonthYear),
            "Tomorrow at 23:30"
        );
        assert_eq!(
            event_in(
                &utc,
                now + 10 * day,
                None,
                now,
                true,
                DateFormat::DayMonthYear
            ),
            "16 October 2026 at 11:30 PM",
            "a week away or more still says when"
        );
        let starts = now + 10 * day - 2 * hour;
        assert_eq!(
            event_in(
                &utc,
                starts,
                Some(starts + hour),
                now,
                false,
                DateFormat::DayMonthYear
            ),
            "16 October 2026 at 21:30 – 22:30"
        );
        assert_eq!(
            event_in(
                &utc,
                now + day,
                Some(now + day + hour),
                now,
                false,
                DateFormat::DayMonthYear
            ),
            "Tomorrow at 23:30 – Thursday at 00:30",
            "an end on another day says which"
        );
        assert_eq!(
            event_in(
                &utc,
                now + day,
                Some(now + day),
                now,
                false,
                DateFormat::DayMonthYear
            ),
            "Tomorrow at 23:30"
        );
    }

    #[test]
    fn sent_times_show_the_date_on_other_days_as_discords_client_does() {
        // Tuesday 2026-10-06 23:30 UTC.
        let now = 1_791_329_400;
        let utc = FixedOffset::east_opt(0).unwrap();
        let day = 86_400;
        assert_eq!(
            sent_in(&utc, now - 60, now, false, false, DateFormat::DayMonthYear),
            "23:29"
        );
        assert_eq!(
            sent_in(&utc, now - 55, now, true, true, DateFormat::MonthDayYear),
            "11:29:05 PM"
        );
        assert_eq!(
            sent_in(&utc, now - day, now, true, false, DateFormat::MonthDayYear),
            "Yesterday at 11:30 PM"
        );
        assert_eq!(
            sent_in(
                &utc,
                now - 2 * day,
                now,
                false,
                false,
                DateFormat::DayMonthYear
            ),
            "04/10/2026 23:30"
        );
        assert_eq!(
            sent_in(
                &utc,
                now - 2 * day,
                now,
                true,
                false,
                DateFormat::MonthDayYear
            ),
            "10/04/2026 11:30 PM"
        );
        assert_eq!(
            sent_in(&utc, now + day, now, false, false, DateFormat::DayMonthYear),
            "Tomorrow at 23:30"
        );
        // Days turn at local midnight: two hours east, two hours ago was yesterday.
        let plus_two = FixedOffset::east_opt(2 * 3600).unwrap();
        assert_eq!(
            sent_in(
                &utc,
                now - 7200,
                now,
                false,
                false,
                DateFormat::DayMonthYear
            ),
            "21:30"
        );
        assert_eq!(
            sent_in(
                &plus_two,
                now - 7200,
                now,
                false,
                false,
                DateFormat::DayMonthYear
            ),
            "Yesterday at 23:30"
        );
    }

    #[test]
    fn dates_follow_the_chosen_format() {
        // Tuesday 2026-10-06 23:30 UTC.
        let now = 1_791_329_400;
        let then = now - 2 * 86_400;
        let utc = FixedOffset::east_opt(0).unwrap();
        let sent = |dates| sent_in(&utc, then, now, false, false, dates);
        assert_eq!(sent(DateFormat::DayMonthYear), "04/10/2026 23:30");
        assert_eq!(sent(DateFormat::MonthDayYear), "10/04/2026 23:30");
        assert_eq!(sent(DateFormat::YearMonthDay), "2026-10-04 23:30");
        assert_eq!(
            day_in(&utc, then, DateFormat::MonthDayYear),
            "October 4, 2026"
        );
        assert_eq!(day_in(&utc, then, DateFormat::YearMonthDay), "2026-10-04");
        assert_eq!(
            calendar_in(&utc, now - 9 * 86_400, now, false, DateFormat::YearMonthDay),
            "2026-09-27"
        );
        // Five and a half hours east, the half hour carries into the next day.
        let india = FixedOffset::east_opt(330 * 60).unwrap();
        assert_eq!(
            sent_in(&india, then, now, false, false, DateFormat::YearMonthDay),
            "2026-10-05 05:00"
        );
    }
}
