//! Friends' birthdays, typed by this account: Discord has none. They are
//! kept on this computer beside the bookmarks' folders, encrypted
//! ([`Shelf`]), and Discord isn't told. When one is due its reminder shows
//! once, on the day and, if asked, the day or the week before.

use chrono::{Datelike, Days, NaiveDate};

use super::{Shelf, ShelfInput, bookmark_shelf::Change};

/// How many days before a birthday a reminder can also come.
pub const AHEAD: [u8; 2] = [1, 7];
/// The most birthdays kept.
pub(super) const MOST: usize = 2000;
/// What the dialog says of a date it can't read.
pub(super) const NO_DATE: &str = "Write the day as DD/MM or DD/MM/YYYY.";
/// Said rather than showing none, which would forget the one kept.
pub(super) const NOT_READ: &str =
    "BACKCORD hasn't read the birthdays you wrote yet. Try again in a moment.";

/// A day of the year, and the year when it's known.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Birthday {
    day: u32,
    month: u32,
    year: Option<i32>,
}

/// One whose reminder is due: whose, in how many days it is, and how old
/// they turn when the year is known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DueBirthday {
    pub user: String,
    pub days: u8,
    pub turns: Option<i32>,
}

impl Birthday {
    /// `04/05`, `4.5.1998` or `4-5-1998`: the day, the month and, if
    /// known, the year. None for what is no day.
    pub fn parse(written: &str) -> Option<Self> {
        let mut parts = written.trim().split(['/', '-', '.']).map(str::trim);
        let day = parts.next()?.parse().ok()?;
        let month = parts.next()?.parse().ok()?;
        let year = match parts.next() {
            Some(year) => Some(
                year.parse::<i32>()
                    .ok()
                    .filter(|year| (1900..=2200).contains(year))?,
            ),
            None => None,
        };
        // Without a year the 29th of February is a day too.
        NaiveDate::from_ymd_opt(year.unwrap_or(2000), month, day)?;
        parts.next().is_none().then_some(Self { day, month, year })
    }

    /// As [`Self::parse`] reads it: `04/05` or `04/05/1998`.
    pub fn written(self) -> String {
        match self.year {
            Some(year) => format!("{:02}/{:02}/{year:04}", self.day, self.month),
            None => format!("{:02}/{:02}", self.day, self.month),
        }
    }

    /// Its day in `year`: the 28th of February for the 29th in a year
    /// without one.
    fn in_year(self, year: i32) -> Option<NaiveDate> {
        NaiveDate::from_ymd_opt(year, self.month, self.day)
            .or_else(|| NaiveDate::from_ymd_opt(year, self.month, self.day.checked_sub(1)?))
    }

    /// The next one, `from` included.
    pub fn next(self, from: NaiveDate) -> Option<NaiveDate> {
        self.in_year(from.year())
            .filter(|day| *day >= from)
            .or_else(|| self.in_year(from.year() + 1))
    }

    /// How old they turn on `day`, one of theirs.
    pub fn turns(self, day: NaiveDate) -> Option<i32> {
        self.year
            .map(|year| day.year() - year)
            .filter(|age| *age > 0)
    }
}

/// Noon of `day` here, in Unix seconds, for the clock to write its date.
pub fn noon(day: NaiveDate) -> u64 {
    day.and_hms_opt(12, 0, 0)
        .and_then(|noon| noon.and_local_timezone(chrono::Local).earliest())
        .and_then(|noon| u64::try_from(noon.timestamp()).ok())
        .unwrap_or_default()
}

impl Shelf {
    /// Someone's birthday, as this account wrote it.
    pub fn birthday(&self, user: &str) -> Option<Birthday> {
        self.birthdays
            .iter()
            .rev()
            .find(|(known, _)| known == user)
            .map(|(_, birthday)| *birthday)
    }

    /// Every birthday kept with its next day from `today`, the soonest
    /// first.
    pub fn coming_birthdays(&self, today: NaiveDate) -> Vec<(&str, Birthday, NaiveDate)> {
        let mut coming: Vec<_> = self
            .birthdays
            .iter()
            .filter_map(|(user, birthday)| Some((user.as_str(), *birthday, birthday.next(today)?)))
            .collect();
        coming.sort_by_key(|(user, _, next)| (*next, *user));
        coming
    }

    /// Whether reminders also come `days` before.
    pub fn birthday_ahead(&self, days: u8) -> bool {
        self.birthdays_ahead.contains(&days)
    }

    /// Whether `today`'s reminder of `user`'s, `lead` days before, was
    /// shown, or a later day's were, as with a clock set right again: not
    /// one further ahead than that explains, or none would show until then.
    fn told(&self, today: NaiveDate, user: &str, lead: u8) -> bool {
        self.birthdays_told.is_some_and(|told| {
            if told == today {
                let mut of = self.birthdays_told_of.iter();
                return of.any(|(known, days)| known == user && *days == lead);
            }
            told > today
                && today
                    .checked_add_days(Days::new(2))
                    .is_none_or(|far| told <= far)
        })
    }

    /// How many days before a birthday its reminders come.
    fn leads(&self) -> impl Iterator<Item = u8> + '_ {
        std::iter::once(0).chain(
            AHEAD
                .into_iter()
                .filter(|days| self.birthdays_ahead.contains(days)),
        )
    }

    /// The first day from `today` with a reminder still to show; none
    /// until the birthdays came from disk.
    pub fn next_birthday_reminder(&self, today: NaiveDate) -> Option<NaiveDate> {
        if self.birthdays.is_empty() || !self.came() {
            return None;
        }
        self.birthdays
            .iter()
            .flat_map(|(user, birthday)| {
                self.leads().filter_map(move |lead| {
                    let from = if self.told(today, user, lead) {
                        today.succ_opt()?
                    } else {
                        today
                    };
                    let lead = Days::new(lead.into());
                    birthday
                        .next(from.checked_add_days(lead)?)?
                        .checked_sub_days(lead)
                })
            })
            .min()
    }

    /// The reminders `today` has to show, each once: none that
    /// [`ShelfInput::BirthdaysTold`] said were.
    pub fn birthdays_due(&self, today: NaiveDate) -> Vec<DueBirthday> {
        let mut due = Vec::new();
        for days in self.leads() {
            let Some(day) = today.checked_add_days(Days::new(days.into())) else {
                continue;
            };
            due.extend(
                self.birthdays
                    .iter()
                    .filter(|(_, birthday)| birthday.next(day) == Some(day))
                    .filter(|(user, _)| !self.told(today, user, days))
                    .map(|(user, birthday)| DueBirthday {
                        user: user.clone(),
                        days,
                        turns: birthday.turns(day),
                    }),
            );
        }
        due
    }
}

/// What the shelf changes for one of the birthdays' inputs; none for the
/// others.
pub(super) fn change(input: &ShelfInput) -> Option<Change> {
    match input {
        ShelfInput::Birthday { user, day } => Some(Change::Birthday(user.clone(), *day)),
        ShelfInput::BirthdayAhead { days, on } => Some(Change::BirthdayAhead(*days, *on)),
        ShelfInput::BirthdaysTold { day, of } => Some(Change::BirthdaysTold(*day, of.clone())),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).expect("a day")
    }

    fn born(written: &str) -> Birthday {
        Birthday::parse(written).expect("a birthday")
    }

    #[test]
    fn a_birthday_is_read_as_people_write_it() {
        for written in ["04/05/1998", "4/5/1998", " 4.5.1998 ", "4-5-1998"] {
            assert_eq!(born(written).written(), "04/05/1998", "{written}");
        }
        assert_eq!(born("29/2").written(), "29/02");
        for written in [
            "",
            "4",
            "31/4",
            "0/5",
            "4/13",
            "29/02/2001",
            "4/5/98",
            "4/5/1998/1",
            "may 4",
        ] {
            assert_eq!(Birthday::parse(written), None, "{written}");
        }
    }

    #[test]
    fn the_next_one_is_today_or_after_and_leap_days_have_one_each_year() {
        let may = born("04/05/1998");
        assert_eq!(may.next(day(2027, 5, 4)), Some(day(2027, 5, 4)));
        assert_eq!(may.next(day(2027, 5, 5)), Some(day(2028, 5, 4)));
        assert_eq!(may.turns(day(2028, 5, 4)), Some(30));
        assert_eq!(born("04/05").turns(day(2028, 5, 4)), None);
        let leap = born("29/02");
        assert_eq!(leap.next(day(2027, 1, 1)), Some(day(2027, 2, 28)));
        assert_eq!(leap.next(day(2027, 3, 1)), Some(day(2028, 2, 29)));
        assert_eq!(leap.next(day(2028, 2, 28)), Some(day(2028, 2, 29)));
    }
}
