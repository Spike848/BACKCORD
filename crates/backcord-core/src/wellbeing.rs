//! Wellbeing: a private count of the day, kept only on this PC, as
//! Equicord's Wellbeing does: how long BACKCORD was open and in front, the
//! messages sent, the breaks taken, and when to remind of a break. It knows
//! only what it's told: each tick, whether the window is in front, and each
//! message sent.

use serde::{Deserialize, Serialize};

/// Out of the window this long counts as a break.
pub const BREAK_SECS: u64 = 300;

/// One day's count.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Day {
    /// `YYYY-MM-DD`, on this PC's clock.
    pub date: String,
    /// Seconds open, and of them in front.
    pub open_secs: u64,
    pub active_secs: u64,
    pub sent: u32,
    pub breaks: u32,
}

/// The day so far, and the time in front since the last break.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wellbeing {
    pub today: Day,
    /// Seconds in front since the last break.
    pub since_break: u64,
    /// Seconds out of the window in a row.
    away: u64,
    /// The reminder was given for this stretch.
    reminded: bool,
}

impl Wellbeing {
    /// Starts from what was kept, if it's `date`'s.
    pub fn new(kept: Option<Day>, date: &str) -> Self {
        Self {
            today: kept.filter(|day| day.date == date).unwrap_or_else(|| Day {
                date: date.to_owned(),
                ..Day::default()
            }),
            ..Self::default()
        }
    }

    /// A new day starts the count again.
    fn on(&mut self, date: &str) {
        if self.today.date != date {
            self.today = Day {
                date: date.to_owned(),
                ..Day::default()
            };
        }
    }

    /// `secs` went by on `date`, the window in front or not. True when the
    /// break reminder is due: `remind_after` seconds in front without a break
    /// (none with 0), once a stretch.
    pub fn tick(&mut self, date: &str, secs: u64, in_front: bool, remind_after: u64) -> bool {
        self.on(date);
        self.today.open_secs += secs;
        if in_front {
            if self.away >= BREAK_SECS {
                self.today.breaks += 1;
                self.since_break = 0;
                self.reminded = false;
            }
            self.away = 0;
            self.today.active_secs += secs;
            self.since_break += secs;
        } else {
            self.away += secs;
        }
        let due = remind_after > 0 && !self.reminded && self.since_break >= remind_after;
        if due {
            self.reminded = true;
        }
        due
    }

    /// `secs` went by that no tick told of: the computer slept, or it was
    /// off. Nobody was in front, so it's time out of the window, a break
    /// when it's long enough, and not time open.
    pub fn missed(&mut self, secs: u64) {
        self.away = self.away.saturating_add(secs);
    }

    /// A message was sent on `date`.
    pub fn sent(&mut self, date: &str) {
        self.on(date);
        self.today.sent += 1;
    }
}

/// `secs` as a person reads a length of time: `2 h 05 min`, `7 min`.
pub fn duration_words(secs: u64) -> String {
    let minutes = secs / 60;
    if minutes < 60 {
        format!("{minutes} min")
    } else {
        format!("{} h {:02} min", minutes / 60, minutes % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_time_in_front_breaks_and_reminds_once() {
        let mut wellbeing = Wellbeing::new(None, "2026-12-08");
        assert!(!wellbeing.tick("2026-12-08", 1800, true, 3600));
        assert!(
            wellbeing.tick("2026-12-08", 1800, true, 3600),
            "an hour in front"
        );
        assert!(
            !wellbeing.tick("2026-12-08", 60, true, 3600),
            "once a stretch"
        );
        wellbeing.tick("2026-12-08", BREAK_SECS, false, 3600);
        wellbeing.tick("2026-12-08", 5, true, 3600);
        assert_eq!(wellbeing.today.breaks, 1);
        assert_eq!(wellbeing.since_break, 5);
        assert_eq!(wellbeing.today.active_secs, 3665);
        assert_eq!(wellbeing.today.open_secs, 3665 + BREAK_SECS);
        wellbeing.sent("2026-12-08");
        assert_eq!(wellbeing.today.sent, 1);
        // A new day starts again.
        wellbeing.sent("2026-12-09");
        assert_eq!(wellbeing.today.sent, 1);
        assert_eq!(wellbeing.today.active_secs, 0);
    }

    #[test]
    fn a_night_asleep_is_a_break() {
        let mut wellbeing = Wellbeing::new(None, "2026-12-08");
        wellbeing.tick("2026-12-08", 3300, true, 3600);
        wellbeing.missed(8 * 3600);
        assert!(
            !wellbeing.tick("2026-12-08", 600, true, 3600),
            "ten minutes in front, not over an hour"
        );
        assert_eq!(wellbeing.since_break, 600);
        assert_eq!(wellbeing.today.breaks, 1);
        assert_eq!(wellbeing.today.open_secs, 3900, "asleep isn't open");
    }

    #[test]
    fn kept_counts_last_only_their_day() {
        let kept = Day {
            date: "2026-12-07".into(),
            sent: 9,
            ..Day::default()
        };
        assert_eq!(
            Wellbeing::new(Some(kept.clone()), "2026-12-08").today.sent,
            0
        );
        assert_eq!(Wellbeing::new(Some(kept), "2026-12-07").today.sent, 9);
        assert_eq!(duration_words(420), "7 min");
        assert_eq!(duration_words(7500), "2 h 05 min");
    }
}
