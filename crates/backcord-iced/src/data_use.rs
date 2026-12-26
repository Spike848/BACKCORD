//! What BACKCORD downloaded this month, for Settings' Performance to show
//! beside this session's (`backcord_discord::data_use`): counted on this
//! computer alone, kept in `layout.json` as `data_month`, and written each
//! [`KEPT_EACH`] more and as BACKCORD ends, with no timer. A chat window of
//! its own counts for itself and keeps nothing.

use std::{
    path::{Path, PathBuf},
    sync::{
        Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
};

use backcord_core::backcord_discord::data_use::session;

/// How much more comes before the month's sum is written again: what a crash
/// may leave out of it.
const KEPT_EACH: u64 = 50 * 1024 * 1024;

/// A month's sum, as `layout.json` keeps it.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Month {
    /// The year and month, on this computer's clock: "2026-12".
    pub month: String,
    pub bytes: u64,
}

struct Counting {
    root: PathBuf,
    month: Month,
    /// How much of the session is in the month's sum.
    counted: u64,
}

impl Counting {
    /// Takes in that `came` bytes came this session, by the month `now`: a
    /// new month starts from none.
    fn count(&mut self, came: u64, now: &str) -> &Month {
        if self.month.month != now {
            self.month = Month {
                month: now.to_owned(),
                bytes: 0,
            };
        }
        let more = came.saturating_sub(self.counted);
        self.counted = came;
        self.month.bytes = self.month.bytes.saturating_add(more);
        &self.month
    }
}

static COUNTING: Mutex<Option<Counting>> = Mutex::new(None);
/// The session's bytes at which the sum is written next.
static NEXT: AtomicU64 = AtomicU64::new(u64::MAX);

fn counting() -> MutexGuard<'static, Option<Counting>> {
    COUNTING.lock().unwrap_or_else(PoisonError::into_inner)
}

fn this_month() -> String {
    chrono::Local::now().format("%Y-%m").to_string()
}

/// Counts from now on, on top of what `layout.json` in `root` kept. Not in
/// the tests, which make many windows in one process.
pub fn start(root: &Path, kept: Option<Month>) {
    if cfg!(test) {
        return;
    }
    *counting() = Some(Counting {
        root: root.to_owned(),
        month: kept.unwrap_or_default(),
        counted: 0,
    });
    NEXT.store(KEPT_EACH, Ordering::Relaxed);
}

/// After each change in the window: writes the sum when enough more came.
pub fn follow() {
    if session() >= NEXT.load(Ordering::Relaxed) {
        keep();
    }
}

/// Writes the month's sum, as BACKCORD ends too.
pub fn keep() {
    let came = session();
    let mut counting = counting();
    let Some(counting) = counting.as_mut() else {
        return;
    };
    NEXT.store(came.saturating_add(KEPT_EACH), Ordering::Relaxed);
    counting.count(came, &this_month());
    crate::layout::store(&counting.root, "data_month", &counting.month);
}

/// The bytes that came this session and this month.
pub fn shown() -> (u64, u64) {
    let came = session();
    let month = counting()
        .as_mut()
        .map_or(came, |counting| counting.count(came, &this_month()).bytes);
    (came, month)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_month_adds_up_over_sessions_and_a_new_one_starts_from_none() {
        let mut counting = Counting {
            root: PathBuf::new(),
            month: Month {
                month: "2026-12".into(),
                bytes: 1000,
            },
            counted: 0,
        };
        assert_eq!(counting.count(10, "2026-12").bytes, 1010);
        assert_eq!(counting.count(10, "2026-12").bytes, 1010, "counted once");
        assert_eq!(counting.count(25, "2026-12").bytes, 1025);
        let next = counting.count(30, "2027-01").clone();
        assert_eq!((next.month.as_str(), next.bytes), ("2027-01", 5));
        let kept = serde_json::to_value(&next).unwrap();
        assert_eq!(serde_json::from_value::<Month>(kept).unwrap(), next);
    }
}
