//! A scheduled event's dates outside its card: the occurrences of a
//! recurring one, as Discord's "Events in series" lists them with the
//! changes its exceptions make, and Add to Calendar's Google Calendar and
//! Yahoo links and its ICS file, in the shapes Discord's client makes them.

use super::*;
use crate::chat::{EventException, EventRepeat, ServerEvent, occurrence_id};

/// One occurrence of a recurring event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Occurrence {
    /// Its id, the snowflake of `original`, the start the series gives it.
    pub id: String,
    pub original: i64,
    /// When it starts and ends, an exception's times where one moved it.
    pub start: i64,
    pub end: Option<i64>,
    /// Skipped: "Cancel this Event".
    pub canceled: bool,
    /// An exception changed it, so Restore puts it back.
    pub changed: bool,
}

/// The next `count` occurrences of an event from the one it shows (only
/// that one for an event that doesn't repeat), with its exceptions.
pub fn occurrences(event: &ServerEvent, count: usize) -> Vec<Occurrence> {
    let length = event.end.map(|end| end - event.start);
    starts(event.start, event.repeat, event.repeat_shift, count)
        .into_iter()
        .map(|original| {
            let id = occurrence_id(original);
            let exception = event.exceptions.iter().find(|known| known.id == id);
            let start = exception.and_then(|known| known.start).unwrap_or(original);
            Occurrence {
                original,
                start,
                end: exception
                    .and_then(|known| known.end)
                    .or_else(|| length.map(|length| start + length)),
                canceled: exception.is_some_and(|known| known.canceled),
                changed: exception.is_some(),
                id,
            }
        })
        .collect()
}

/// The starts the series gives, in Unix seconds, from `start` on, on
/// Discord's calendar (UTC), which is `shift` days ahead of the one its
/// weekdays or weekends are of.
fn starts(start: i64, repeat: EventRepeat, shift: i8, count: usize) -> Vec<i64> {
    use chrono::{Datelike, Days, Months, NaiveDate};
    let Some(first) = chrono::DateTime::from_timestamp(start, 0).map(|time| time.naive_utc())
    else {
        return vec![];
    };
    let (day, time) = (first.date(), first.time());
    let at = |date: NaiveDate| date.and_time(time).and_utc().timestamp();
    let dates: Box<dyn Iterator<Item = NaiveDate>> = match repeat {
        EventRepeat::Never => return vec![start],
        EventRepeat::Daily | EventRepeat::Weekdays | EventRepeat::Weekends => {
            Box::new(day.iter_days().filter(move |date| {
                let weekday = (date.weekday().num_days_from_monday() + 7)
                    .wrapping_add_signed(-i32::from(shift))
                    % 7;
                match repeat {
                    EventRepeat::Weekdays => weekday < 5,
                    EventRepeat::Weekends => weekday >= 5,
                    _ => true,
                }
            }))
        }
        EventRepeat::Weekly | EventRepeat::EveryOtherWeek => {
            let step = if repeat == EventRepeat::Weekly { 7 } else { 14 };
            Box::new(
                (0..).map_while(move |index: u64| day.checked_add_days(Days::new(index * step))),
            )
        }
        EventRepeat::Monthly => {
            let (weekday, nth) = (day.weekday(), u8::try_from(day.day0() / 7 + 1).unwrap_or(1));
            Box::new((0..).filter_map(move |index: u32| {
                let month = day.with_day(1)?.checked_add_months(Months::new(index))?;
                NaiveDate::from_weekday_of_month_opt(month.year(), month.month(), weekday, nth)
            }))
        }
        EventRepeat::Yearly => Box::new((0..).filter_map(move |index: i32| {
            NaiveDate::from_ymd_opt(day.year() + index, day.month(), day.day())
        })),
    };
    dates.take(count).map(at).collect()
}

/// Where Add to Calendar sends an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalendarSite {
    Google,
    Yahoo,
}

/// What a calendar is told of an event.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EventCalendar {
    pub id: String,
    pub title: String,
    /// What it says, then its link.
    pub details: String,
    /// Where it is, or for one in a channel, Discord's "Discord: {server}
    /// server, {channel}".
    pub location: String,
    /// Unix seconds; an event without an end is given an hour.
    pub start: i64,
    pub end: i64,
    pub repeat: EventRepeat,
    /// As the event's own `repeat_shift`.
    pub repeat_shift: i8,
    /// The dates of a series changed or skipped.
    pub exceptions: Vec<EventException>,
}

impl Application {
    /// What Add to Calendar tells of a server's event.
    pub fn event_calendar(&self, server: &str, event: &str) -> Option<EventCalendar> {
        let known = self.state.servers.iter().find(|known| known.id == server)?;
        let event = known.events.iter().find(|known| known.id == event)?;
        let guild = server.strip_prefix("discord:").unwrap_or(server);
        let link = format!("https://discord.com/events/{guild}/{}", event.id);
        let location = match (&event.location, &event.room) {
            (Some(location), _) => location.clone(),
            (None, Some(room)) => {
                let channel = self
                    .state
                    .rooms
                    .iter()
                    .find(|known| &known.id == room)
                    .map_or("", |known| known.name.as_str());
                format!("Discord: {} server, {channel}", known.name)
            }
            (None, None) => String::new(),
        };
        Some(EventCalendar {
            id: event.id.clone(),
            title: event.name.clone(),
            details: match &event.description {
                Some(description) => format!("{description}\n\n{link}"),
                None => link,
            },
            location,
            start: event.start,
            end: event.end.unwrap_or(event.start + 3600),
            repeat: event.repeat,
            repeat_shift: event.repeat_shift,
            exceptions: event.exceptions.clone(),
        })
    }
}

/// The page that adds an event to Google Calendar or Yahoo's.
pub fn calendar_link(site: CalendarSite, event: &EventCalendar) -> String {
    let (start, end) = (utc(event.start), utc(event.end));
    match site {
        CalendarSite::Google => {
            let mut link = format!(
                "https://calendar.google.com/calendar/render?action=TEMPLATE&text={}&dates={start}/{end}&details={}&location={}",
                encode(&event.title),
                encode(&event.details),
                encode(&event.location),
            );
            if let Some(rule) = rrule(event) {
                link.push_str("&recur=");
                link.push_str(&encode(&format!("RRULE:{rule}")));
            }
            link
        }
        CalendarSite::Yahoo => format!(
            "https://calendar.yahoo.com/?v=60&title={}&st={start}&et={end}&desc={}&in_loc={}",
            encode(&event.title),
            encode(&event.details),
            encode(&event.location),
        ),
    }
}

/// The event as an ICS file, as Discord's "Download ICS file" writes it;
/// `now` stamps it. A series' skipped dates are left out of it, and its
/// moved ones are where they moved to.
pub fn event_ics(event: &EventCalendar, now: i64) -> String {
    events_ics(std::slice::from_ref(event), now)
}

/// [`event_ics`] for several events, all in one file.
pub fn events_ics(events: &[EventCalendar], now: i64) -> String {
    let mut lines = vec![
        "BEGIN:VCALENDAR".to_owned(),
        "VERSION:2.0".into(),
        "PRODID:-//discord.com//Discord//EN".into(),
    ];
    for event in events {
        let rule = rrule(event);
        // Only a series has dates to change.
        let exceptions = match rule {
            Some(_) => event.exceptions.as_slice(),
            None => &[],
        };
        // The series starts at its next date: an earlier one isn't in it.
        let exceptions: Vec<(i64, &EventException)> = exceptions
            .iter()
            .filter_map(|known| Some((original_start(&known.id)?, known)))
            .filter(|(original, _)| *original >= event.start)
            .collect();
        let mut own: Vec<String> = rule
            .map(|rule| format!("RRULE:{rule}"))
            .into_iter()
            .collect();
        own.extend(
            exceptions
                .iter()
                .filter(|(_, known)| known.canceled)
                .map(|(original, _)| format!("EXDATE:{}", utc(*original))),
        );
        push_ics(&mut lines, event, (event.start, event.end), own, now);
        for (original, known) in exceptions.into_iter().filter(|(_, known)| !known.canceled) {
            if known.start.is_none() && known.end.is_none() {
                continue;
            }
            let start = known.start.unwrap_or(original);
            let end = known.end.unwrap_or(start + (event.end - event.start));
            let own = vec![format!("RECURRENCE-ID:{}", utc(original))];
            push_ics(&mut lines, event, (start, end), own, now);
        }
    }
    lines.push("END:VCALENDAR".into());
    let mut file = lines.join("\r\n");
    file.push_str("\r\n");
    file
}

/// One entry of an ICS file: the event from `start` to `end`, with the
/// lines of its `own` after what it says.
fn push_ics(
    lines: &mut Vec<String>,
    event: &EventCalendar,
    (start, end): (i64, i64),
    own: Vec<String>,
    now: i64,
) {
    lines.extend([
        "BEGIN:VEVENT".into(),
        format!("UID:{}@discord.com", event.id),
        format!("DTSTAMP:{}", utc(now)),
        format!("DTSTART:{}", utc(start)),
        format!("DTEND:{}", utc(end)),
        format!("SUMMARY:{}", ics_text(&event.title)),
        format!("DESCRIPTION:{}", ics_text(&event.details)),
        format!("LOCATION:{}", ics_text(&event.location)),
    ]);
    lines.extend(own);
    lines.push("END:VEVENT".into());
}

/// The start a series gives the occurrence `id`, in Unix seconds: what
/// [`occurrence_id`] made it from.
fn original_start(id: &str) -> Option<i64> {
    /// Discord's epoch, the first second of 2015, in Unix seconds.
    const DISCORD_EPOCH: i64 = 1_420_070_400;
    let seconds = i64::try_from((id.parse::<u64>().ok()? >> 22) / 1000).ok()?;
    Some(DISCORD_EPOCH + seconds)
}

/// How the event repeats, as a calendar's RRULE.
fn rrule(event: &EventCalendar) -> Option<String> {
    use chrono::Datelike;
    let day = chrono::DateTime::from_timestamp(event.start, 0)?;
    const DAYS: [&str; 7] = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];
    let weekday = DAYS[day.weekday().num_days_from_monday() as usize];
    let shifted = |days: std::ops::Range<usize>| {
        days.map(|day| DAYS[(day + 7).wrapping_add_signed(isize::from(event.repeat_shift)) % 7])
            .collect::<Vec<_>>()
            .join(",")
    };
    Some(match event.repeat {
        EventRepeat::Never => return None,
        EventRepeat::Weekly => format!("FREQ=WEEKLY;BYDAY={weekday}"),
        EventRepeat::EveryOtherWeek => format!("FREQ=WEEKLY;INTERVAL=2;BYDAY={weekday}"),
        EventRepeat::Monthly => format!("FREQ=MONTHLY;BYDAY={}{weekday}", day.day0() / 7 + 1),
        EventRepeat::Yearly => "FREQ=YEARLY".into(),
        EventRepeat::Daily => "FREQ=DAILY".into(),
        EventRepeat::Weekdays => format!("FREQ=DAILY;BYDAY={}", shifted(0..5)),
        EventRepeat::Weekends => format!("FREQ=DAILY;BYDAY={}", shifted(5..7)),
    })
}

/// Unix seconds as a calendar's UTC time, `20300101T100000Z`.
fn utc(seconds: i64) -> String {
    chrono::DateTime::from_timestamp(seconds, 0)
        .unwrap_or_default()
        .format("%Y%m%dT%H%M%SZ")
        .to_string()
}

/// Text in an ICS line, its backslashes, semicolons, commas and new lines
/// escaped. A carriage return would end the line.
fn ics_text(text: &str) -> String {
    text.replace('\r', "")
        .replace('\\', "\\\\")
        .replace(';', "\\;")
        .replace(',', "\\,")
        .replace('\n', "\\n")
}

/// Text in a link's query, each byte but the unreserved ones as `%XX`.
fn encode(text: &str) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_series_lists_its_occurrences_with_their_exceptions() {
        // Tuesday the 1st of January 2030, 10:00 UTC, for an hour.
        let start = 1_893_492_000;
        let mut event = ServerEvent {
            start,
            end: Some(start + 3600),
            repeat: EventRepeat::Weekly,
            ..ServerEvent::default()
        };
        let week = 7 * 86_400;
        event.exceptions = vec![
            EventException {
                id: occurrence_id(start + week),
                canceled: true,
                ..EventException::default()
            },
            EventException {
                id: occurrence_id(start + 2 * week),
                start: Some(start + 2 * week + 3600),
                ..EventException::default()
            },
        ];
        let listed = occurrences(&event, 3);
        assert_eq!(listed.len(), 3);
        assert!(!listed[0].changed && listed[1].canceled);
        assert_eq!(listed[2].original, start + 2 * week);
        assert_eq!(
            (listed[2].start, listed[2].end),
            (start + 2 * week + 3600, Some(start + 2 * week + 7200))
        );
        let days = |repeat| {
            starts(start, repeat, 0, 3)
                .into_iter()
                .map(|time| (time - start) / 86_400)
                .collect::<Vec<_>>()
        };
        assert_eq!(days(EventRepeat::Never), [0]);
        assert_eq!(days(EventRepeat::EveryOtherWeek), [0, 14, 28]);
        // From Tuesday: the weekdays skip the weekend, the weekends wait.
        assert_eq!(days(EventRepeat::Weekdays), [0, 1, 2]);
        assert_eq!(days(EventRepeat::Weekends), [4, 5, 11]);
        // The first Tuesday of February and March 2030.
        assert_eq!(days(EventRepeat::Monthly), [0, 35, 63]);
        assert_eq!(days(EventRepeat::Yearly), [0, 365, 730]);
        // Made where it is already the next day: Monday to Friday there are
        // Sunday to Thursday here, so Friday the 4th is skipped.
        let shifted: Vec<i64> = starts(start, EventRepeat::Weekdays, -1, 4)
            .into_iter()
            .map(|time| (time - start) / 86_400)
            .collect();
        assert_eq!(shifted, [0, 1, 2, 5]);
    }

    #[test]
    fn add_to_calendar_links_and_files_say_what_the_event_is() {
        let event = EventCalendar {
            id: "9".into(),
            title: "Quiz night".into(),
            details: "Bring a pen, please; thanks\n\nhttps://discord.com/events/1/9".into(),
            location: "Discord: Test server, Lounge".into(),
            start: 1_893_492_000,
            end: 1_893_495_600,
            repeat: EventRepeat::EveryOtherWeek,
            repeat_shift: 0,
            exceptions: vec![],
        };
        let google = calendar_link(CalendarSite::Google, &event);
        assert!(google.starts_with("https://calendar.google.com/calendar/render?action=TEMPLATE&text=Quiz%20night&dates=20300101T100000Z/20300101T110000Z"), "{google}");
        assert!(
            google.ends_with("&recur=RRULE%3AFREQ%3DWEEKLY%3BINTERVAL%3D2%3BBYDAY%3DTU"),
            "{google}"
        );
        let yahoo = calendar_link(CalendarSite::Yahoo, &event);
        assert!(yahoo.contains("v=60&title=Quiz%20night&st=20300101T100000Z&et=20300101T110000Z"));
        assert!(yahoo.contains("&in_loc=Discord%3A%20Test%20server%2C%20Lounge"));
        let file = event_ics(&event, 1_893_400_000);
        assert!(file.starts_with(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//discord.com//Discord//EN\r\n"
        ));
        assert!(file.contains("\r\nDTSTART:20300101T100000Z\r\nDTEND:20300101T110000Z\r\n"));
        assert!(file.contains("DESCRIPTION:Bring a pen\\, please\\; thanks\\n\\nhttps://"));
        assert!(file.contains("RRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=TU"));
        assert!(file.ends_with("END:VEVENT\r\nEND:VCALENDAR\r\n"));
        let weekdays = |repeat, repeat_shift| {
            rrule(&EventCalendar {
                repeat,
                repeat_shift,
                ..event.clone()
            })
        };
        assert_eq!(
            weekdays(EventRepeat::Weekdays, 0).as_deref(),
            Some("FREQ=DAILY;BYDAY=MO,TU,WE,TH,FR")
        );
        assert_eq!(
            weekdays(EventRepeat::Weekends, -1).as_deref(),
            Some("FREQ=DAILY;BYDAY=FR,SA")
        );
    }

    /// A series' file kept every date at its usual time: a skipped one is
    /// out of it, a moved one is where it moved, and several events go in
    /// one file.
    #[test]
    fn a_calendar_file_takes_several_events_and_a_series_changed_dates() {
        let start = 1_893_492_000;
        let week = 7 * 86_400;
        let changed = |weeks: i64| EventException {
            id: occurrence_id(start + weeks * week),
            ..EventException::default()
        };
        let series = EventCalendar {
            id: "9".into(),
            title: "Quiz".into(),
            start,
            end: start + 3600,
            repeat: EventRepeat::Weekly,
            exceptions: vec![
                EventException {
                    canceled: true,
                    ..changed(1)
                },
                EventException {
                    start: Some(start + 2 * week + 7200),
                    ..changed(2)
                },
                // Neither skipped nor moved: as the series has it.
                changed(3),
                // Before the date the series starts at now.
                EventException {
                    canceled: true,
                    ..changed(-1)
                },
                EventException {
                    start: Some(start - 2 * week + 7200),
                    ..changed(-2)
                },
            ],
            ..EventCalendar::default()
        };
        let once = EventCalendar {
            id: "10".into(),
            title: "Picnic".into(),
            repeat: EventRepeat::Never,
            ..series.clone()
        };
        let file = events_ics(&[series, once.clone()], start);
        assert_eq!(file.matches("BEGIN:VCALENDAR").count(), 1);
        assert_eq!(file.matches("BEGIN:VEVENT").count(), 3, "{file}");
        assert_eq!(file.matches("END:VEVENT").count(), 3);
        assert_eq!(file.matches("UID:9@discord.com").count(), 2);
        assert!(file.contains("BYDAY=TU\r\nEXDATE:20300108T100000Z\r\nEND:VEVENT"));
        assert!(file.contains("\r\nDTSTART:20300115T120000Z\r\nDTEND:20300115T130000Z\r\n"));
        assert!(file.contains("\r\nRECURRENCE-ID:20300115T100000Z\r\nEND:VEVENT"));
        assert!(file.ends_with("END:VEVENT\r\nEND:VCALENDAR\r\n"));
        // One that doesn't repeat has no dates to change.
        let alone = event_ics(&once, start);
        assert!(!alone.contains("EXDATE") && !alone.contains("RECURRENCE-ID"));
        assert_eq!(original_start(&occurrence_id(start)), Some(start));
        assert_eq!(original_start("no number"), None);
        assert_eq!(ics_text("one\r\ntwo\rthree"), "one\\ntwothree");
    }
}
