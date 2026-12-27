//! A day written in words, in English or Italian, for Jump to Date: "last
//! Friday", "3 settimane fa", "5 March", "13/10/2026". Only today and days
//! past, from Discord's first.

use chrono::{Datelike, Days, Months, NaiveDate};

/// Discord's first day, as the calendar's.
const FIRST: (i32, u32, u32) = (2015, 5, 15);

/// The months, by how each is written.
const MONTHS: [&[&str]; 12] = [
    &["january", "jan", "gennaio", "gen"],
    &["february", "feb", "febbraio"],
    &["march", "mar", "marzo"],
    &["april", "apr", "aprile"],
    &["may", "maggio", "mag"],
    &["june", "jun", "giugno", "giu"],
    &["july", "jul", "luglio", "lug"],
    &["august", "aug", "agosto", "ago"],
    &["september", "sep", "sept", "settembre", "set"],
    &["october", "oct", "ottobre", "ott"],
    &["november", "nov", "novembre"],
    &["december", "dec", "dicembre", "dic"],
];

/// The days of the week, from Monday.
const WEEKDAYS: [&[&str]; 7] = [
    &["monday", "mon", "lunedi"],
    &["tuesday", "tue", "martedi"],
    &["wednesday", "wed", "mercoledi"],
    &["thursday", "thu", "giovedi"],
    &["friday", "fri", "venerdi"],
    &["saturday", "sat", "sabato"],
    &["sunday", "sun", "domenica"],
];

/// Small numbers in words.
const NUMBERS: [&[&str]; 10] = [
    &["a", "an", "one", "un", "uno", "una"],
    &["two", "due"],
    &["three", "tre"],
    &["four", "quattro"],
    &["five", "cinque"],
    &["six", "sei"],
    &["seven", "sette"],
    &["eight", "otto"],
    &["nine", "nove"],
    &["ten", "dieci"],
];

const LAST: [&str; 5] = ["last", "scorso", "scorsa", "passato", "passata"];

#[derive(Clone, Copy)]
enum Unit {
    Day,
    Week,
    Month,
    Year,
}

fn place(names: &[&[&str]], word: &str) -> Option<u32> {
    let at = names.iter().position(|names| names.contains(&word))?;
    u32::try_from(at).ok()
}

fn unit(word: &str) -> Option<Unit> {
    Some(match word {
        "day" | "days" | "giorno" | "giorni" => Unit::Day,
        "week" | "weeks" | "settimana" | "settimane" => Unit::Week,
        "month" | "months" | "mese" | "mesi" => Unit::Month,
        "year" | "years" | "anno" | "anni" => Unit::Year,
        _ => return None,
    })
}

/// A number of days or months, in figures or in words.
fn number(word: &str) -> Option<u32> {
    place(&NUMBERS, word)
        .map(|at| at + 1)
        .or_else(|| word.parse().ok())
}

/// A day of the month: `5`, `5th`, `1\u{b0}`, `primo`.
fn month_day(word: &str) -> Option<u32> {
    if matches!(word, "first" | "primo") {
        return Some(1);
    }
    let figures = word.trim_end_matches(|letter: char| !letter.is_ascii_digit());
    if !matches!(
        &word[figures.len()..],
        "" | "st" | "nd" | "rd" | "th" | "\u{b0}" | "\u{ba}"
    ) {
        return None;
    }
    figures.parse().ok().filter(|day| (1..=31).contains(day))
}

/// A year in full, or its last two figures.
fn year(word: &str) -> Option<i32> {
    let year = word.parse::<i32>().ok()?;
    match word.len() {
        4 => Some(year),
        2 => Some(2000 + year),
        _ => None,
    }
}

fn ago(today: NaiveDate, many: u32, unit: Unit) -> Option<NaiveDate> {
    match unit {
        Unit::Day => today.checked_sub_days(Days::new(many.into())),
        Unit::Week => today.checked_sub_days(Days::new(u64::from(many) * 7)),
        Unit::Month => today.checked_sub_months(Months::new(many)),
        Unit::Year => today.checked_sub_months(Months::new(many.checked_mul(12)?)),
    }
}

/// A day and month: of `year`, else the latest there was up to `today`.
fn dated(today: NaiveDate, day: u32, month: u32, year: Option<i32>) -> Option<NaiveDate> {
    match year {
        Some(year) => NaiveDate::from_ymd_opt(year, month, day),
        // Eight years hold a 29 February.
        None => (0..=8)
            .filter_map(|back| NaiveDate::from_ymd_opt(today.year() - back, month, day))
            .find(|date| *date <= today),
    }
}

/// A date in figures: `2026-10-13`, `13/10/2026`, `13/10`; the day before
/// the month when `day_first`.
fn figures(today: NaiveDate, word: &str, day_first: bool) -> Option<NaiveDate> {
    let mark = ['/', '-', '.']
        .into_iter()
        .find(|mark| word.contains(*mark))?;
    let parts: Vec<&str> = word.split(mark).collect();
    if !parts
        .iter()
        .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return None;
    }
    let ordered = |one: &str, two: &str| -> Option<(u32, u32)> {
        let (one, two) = (one.parse::<u32>().ok()?, two.parse::<u32>().ok()?);
        // The other way round when only that is a date.
        Some(if (day_first || one > 12) && two <= 12 {
            (one, two)
        } else {
            (two, one)
        })
    };
    match parts[..] {
        [whole, month, day] if whole.len() == 4 => {
            NaiveDate::from_ymd_opt(whole.parse().ok()?, month.parse().ok()?, day.parse().ok()?)
        }
        [one, two, last] => {
            let (day, month) = ordered(one, two)?;
            dated(today, day, month, Some(year(last)?))
        }
        // Two numbers with a dot or a dash are something else more often.
        [one, two] if mark == '/' => {
            let (day, month) = ordered(one, two)?;
            dated(today, day, month, None)
        }
        _ => None,
    }
}

/// The day `text` names, as of `today`; none when it names none, one to come
/// or one before Discord's first.
pub fn parse(text: &str, today: NaiveDate, day_first: bool) -> Option<NaiveDate> {
    // Nothing that long is a day: a search as long as Discord takes isn't
    // looked through at each letter.
    if text.len() > 60 {
        return None;
    }
    let text: String = text
        .to_lowercase()
        .chars()
        .map(|letter| match letter {
            '\u{ec}' | '\u{ed}' => 'i',
            '\u{2019}' => '\'',
            ',' => ' ',
            letter => letter,
        })
        .collect();
    let words: Vec<&str> = text
        .split_whitespace()
        .map(|word| {
            // "l'11 marzo", "dell'anno scorso".
            word.strip_prefix("dell'")
                .or_else(|| word.strip_prefix("l'"))
                .unwrap_or(word)
        })
        .filter(|word| {
            !matches!(
                *word,
                "" | "on" | "the" | "of" | "il" | "lo" | "la" | "di" | "del"
            )
        })
        .collect();
    let day = match words[..] {
        ["today" | "oggi"] => Some(today),
        ["yesterday" | "ieri"] => ago(today, 1, Unit::Day),
        ["day", "before", "yesterday"]
        | ["altro", "ieri"]
        | ["altroieri" | "avantieri" | "avant'ieri"] => ago(today, 2, Unit::Day),
        [many, word, "ago" | "fa"] => ago(today, number(many)?, unit(word)?),
        [last, word] | [word, last] if LAST.contains(&last) => before(today, word),
        [word] => match place(&WEEKDAYS, word) {
            // The latest there was, today among them.
            Some(weekday) => {
                let back = (today.weekday().num_days_from_monday() + 7 - weekday) % 7;
                ago(today, back, Unit::Day)
            }
            None => figures(today, word, day_first),
        },
        [one, two] => match (place(&MONTHS, one), place(&MONTHS, two)) {
            (None, Some(month)) => dated(today, month_day(one)?, month + 1, None),
            (Some(month), None) => match month_day(two) {
                Some(day) => dated(today, day, month + 1, None),
                None => dated(today, 1, month + 1, Some(year(two)?)),
            },
            _ => None,
        },
        [one, two, last] => {
            let (day, month) = match (place(&MONTHS, one), place(&MONTHS, two)) {
                (None, Some(month)) => (one, month),
                (Some(month), None) => (two, month),
                _ => return None,
            };
            dated(today, month_day(day)?, month + 1, Some(year(last)?))
        }
        _ => None,
    }?;
    let first = NaiveDate::from_ymd_opt(FIRST.0, FIRST.1, FIRST.2)?;
    (first..=today).contains(&day).then_some(day)
}

/// The last `word` there was before `today`: a weekday, or the first day of
/// the last week (from Monday), month, year, or month of that name.
fn before(today: NaiveDate, word: &str) -> Option<NaiveDate> {
    let from_monday = today.weekday().num_days_from_monday();
    if let Some(weekday) = place(&WEEKDAYS, word) {
        let back = (from_monday + 7 - weekday) % 7;
        return ago(today, if back == 0 { 7 } else { back }, Unit::Day);
    }
    let month = today.with_day(1)?;
    if let Some(named) = place(&MONTHS, word) {
        return dated(month.pred_opt()?, 1, named + 1, None);
    }
    match unit(word)? {
        Unit::Day => None,
        Unit::Week => ago(today, from_monday + 7, Unit::Day),
        Unit::Month => ago(month, 1, Unit::Month),
        Unit::Year => NaiveDate::from_ymd_opt(today.year() - 1, 1, 1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).expect("a day")
    }

    /// 27 December 2026 is a Sunday.
    fn read(text: &str) -> Option<NaiveDate> {
        parse(text, day(2026, 12, 27), true)
    }

    #[test]
    fn days_are_read_in_english_and_italian() {
        for (text, wanted) in [
            ("today", day(2026, 12, 27)),
            ("Oggi", day(2026, 12, 27)),
            ("yesterday", day(2026, 12, 26)),
            ("ieri", day(2026, 12, 26)),
            ("the day before yesterday", day(2026, 12, 25)),
            ("l\u{2019}altro ieri", day(2026, 12, 25)),
            ("l'altroieri", day(2026, 12, 25)),
            ("l'anno scorso", day(2025, 1, 1)),
            ("l\u{2019}anno scorso", day(2025, 1, 1)),
            ("l'11 marzo", day(2026, 3, 11)),
            ("dell\u{2019}11 marzo 2025", day(2025, 3, 11)),
            ("primo gennaio", day(2026, 1, 1)),
            ("il primo maggio 2024", day(2024, 5, 1)),
            ("first of January", day(2026, 1, 1)),
            ("January first, 2025", day(2025, 1, 1)),
            ("3 days ago", day(2026, 12, 24)),
            ("tre giorni fa", day(2026, 12, 24)),
            ("2 settimane fa", day(2026, 12, 13)),
            ("a month ago", day(2026, 11, 27)),
            ("un anno fa", day(2025, 12, 27)),
            ("last Friday", day(2026, 12, 25)),
            ("venerd\u{ec} scorso", day(2026, 12, 25)),
            ("lo scorso venerdi", day(2026, 12, 25)),
            ("friday", day(2026, 12, 25)),
            ("sunday", day(2026, 12, 27)),
            ("last sunday", day(2026, 12, 20)),
            ("last week", day(2026, 12, 14)),
            ("la settimana scorsa", day(2026, 12, 14)),
            ("il mese scorso", day(2026, 11, 1)),
            ("last year", day(2025, 1, 1)),
            ("last december", day(2025, 12, 1)),
            ("5 March", day(2026, 3, 5)),
            ("March 5th, 2025", day(2025, 3, 5)),
            ("il 5 marzo 2025", day(2025, 3, 5)),
            ("marzo 2025", day(2025, 3, 1)),
            ("30 dicembre", day(2025, 12, 30)),
            ("29 febbraio", day(2024, 2, 29)),
            ("2026-10-13", day(2026, 10, 13)),
            ("13/10/2026", day(2026, 10, 13)),
            ("13.10.26", day(2026, 10, 13)),
            ("3/4", day(2026, 4, 3)),
        ] {
            assert_eq!(read(text), Some(wanted), "{text}");
        }
    }

    #[test]
    fn what_is_no_past_day_is_none() {
        for text in [
            "",
            "march",
            "2025",
            "last",
            "last one",
            "first",
            "l'",
            "31 febbraio 2025",
            "28 december 2026",
            "2027-01-01",
            "2015-05-14",
            "99999999999 days ago",
            "4000000000 years ago",
            "3.5",
            "10-12",
            "hello there",
            "see you friday",
            "5 march 2025 at noon",
        ] {
            assert_eq!(read(text), None, "{text}");
        }
    }

    #[test]
    fn figures_follow_the_languages_order() {
        let today = day(2026, 12, 27);
        assert_eq!(parse("3/4/2026", today, true), Some(day(2026, 4, 3)));
        assert_eq!(parse("3/4/2026", today, false), Some(day(2026, 3, 4)));
        // Only one way is a date.
        assert_eq!(parse("13/10/2026", today, false), Some(day(2026, 10, 13)));
        assert_eq!(parse("10/13/2026", today, true), Some(day(2026, 10, 13)));
    }

    #[test]
    fn the_end_of_a_month_and_of_a_year_are_crossed() {
        assert_eq!(
            parse("a month ago", day(2026, 3, 31), true),
            Some(day(2026, 2, 28))
        );
        assert_eq!(
            parse("yesterday", day(2026, 1, 1), true),
            Some(day(2025, 12, 31))
        );
        assert_eq!(
            parse("last month", day(2026, 1, 15), true),
            Some(day(2025, 12, 1))
        );
    }
}
