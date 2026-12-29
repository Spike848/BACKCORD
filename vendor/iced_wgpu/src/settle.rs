//! BACKCORD port: one more frame for a window that then stays still.
//!
//! What a window draws no more, a closed picture's texture, an empty page of
//! small ones or a buffer a large one was uploaded through, is kept a few
//! seconds for the next frames, and let go as one of them ends. With nothing
//! moving there is no next frame, so the picture viewer closed over a still
//! window kept up to tens of MB on the card until something moved. Here a
//! frame says until when it keeps such things, and the client is asked for
//! one more by then, if none came by itself. A window that keeps nothing asks
//! for nothing: no timer, no frame.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

/// Fewer bytes than this aren't worth a frame.
pub(crate) const LEAST: u64 = 1024 * 1024;

/// The most frames asked for before one leaves nothing waiting: the first
/// lets go of what was drawn, the second of the empty textures that left.
/// Something that never went would have asked for ever.
const MOST: u8 = 2;

static WAKE: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

static WINDOWS: Mutex<Windows> = Mutex::new(Windows {
    waiting: Vec::new(),
    told: false,
});

fn windows() -> MutexGuard<'static, Windows> {
    WINDOWS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What to do when a window first keeps something it draws no more: ask
/// [`next`] when to draw it again.
pub fn on_waiting(wake: impl Fn() + Send + Sync + 'static) {
    let _ = WAKE.set(Box::new(wake));
}

/// What [`next`] says to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// Draw the windows once more.
    Now,
    /// Ask again then.
    At(Instant),
    /// Wait for [`on_waiting`]'s wake.
    Nothing,
}

/// When to draw the windows once more, asked at `now`.
pub fn next(now: Instant) -> Next {
    windows().next(now)
}

/// Until when the last of these goes, each with its bytes and since when
/// nothing used it, kept `kept_for`; none when they aren't worth a frame.
pub(crate) fn until(
    unused: impl Iterator<Item = (u64, Instant)>,
    kept_for: Duration,
) -> Option<Instant> {
    let (bytes, last) = unused.fold(
        (0_u64, None::<Instant>),
        |(bytes, last), (more, since)| {
            (bytes + more, last.max(Some(since)))
        },
    );
    last.filter(|_| bytes >= LEAST).map(|last| last + kept_for)
}

/// A window's renderer, among those waiting.
pub(crate) struct Window(u64);

impl Window {
    pub fn new() -> Self {
        static NUMBERS: AtomicU64 = AtomicU64::new(0);
        Self(NUMBERS.fetch_add(1, Ordering::Relaxed))
    }

    /// It drew a frame, and keeps things it doesn't draw until `until`.
    /// Whether this was the last frame asked for, with all of them gone.
    pub fn drew(&self, until: Option<Instant>) -> bool {
        let Drew { wake, settled } = windows().drew(self.0, until);
        if wake && let Some(wake) = WAKE.get() {
            wake();
        }
        settled
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        let _ = windows().drew(self.0, None);
    }
}

/// The windows that keep something they don't draw.
struct Windows {
    waiting: Vec<Waiting>,
    /// The client knows, and asks [`next`] until nothing waits.
    told: bool,
}

struct Waiting {
    window: u64,
    /// When to draw it once more; none once that was asked for, or it was
    /// too often.
    due: Option<Instant>,
    asked: u8,
}

struct Drew {
    wake: bool,
    settled: bool,
}

impl Windows {
    fn drew(&mut self, window: u64, until: Option<Instant>) -> Drew {
        let at = self.waiting.iter().position(|one| one.window == window);
        let Some(until) = until else {
            let gone = at.map(|at| self.waiting.swap_remove(at));
            return Drew {
                wake: false,
                settled: gone.is_some_and(|gone| gone.asked > 0),
            };
        };
        let at = at.unwrap_or_else(|| {
            self.waiting.push(Waiting {
                window,
                due: None,
                asked: 0,
            });
            self.waiting.len() - 1
        });
        let one = &mut self.waiting[at];
        one.due = (one.asked < MOST).then_some(until);
        let wake = one.due.is_some() && !self.told;
        self.told |= wake;
        Drew {
            wake,
            settled: false,
        }
    }

    fn next(&mut self, now: Instant) -> Next {
        let Some(due) = self.waiting.iter().filter_map(|one| one.due).min()
        else {
            self.told = false;
            return Next::Nothing;
        };
        if due > now {
            return Next::At(due);
        }
        for one in &mut self.waiting {
            if one.due.is_some_and(|due| due <= now) {
                one.due = None;
                one.asked += 1;
            }
        }
        Next::Now
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    fn none() -> Windows {
        Windows {
            waiting: Vec::new(),
            told: false,
        }
    }

    /// A window that keeps nothing has the client do nothing at all.
    #[test]
    fn a_still_window_that_keeps_nothing_asks_for_no_frame() {
        let mut windows = none();
        for _ in 0..100 {
            let drew = windows.drew(1, None);
            assert!(!drew.wake && !drew.settled);
        }
        assert_eq!(windows.next(Instant::now()), Next::Nothing);
    }

    /// The viewer closed over a still window: one wake, a frame that lets go
    /// of the picture, one that lets go of its empty texture, no third.
    #[test]
    fn what_waits_goes_in_the_frames_asked_for_and_no_more_are() {
        let mut windows = none();
        let start = Instant::now();
        assert!(windows.drew(1, Some(start + SECOND * 2)).wake);
        assert_eq!(windows.next(start), Next::At(start + SECOND * 2));
        let now = start + SECOND * 2;
        assert_eq!(windows.next(now), Next::Now);
        assert_eq!(windows.next(now), Next::Nothing, "asked for once");
        assert!(windows.drew(1, Some(now + SECOND * 2)).wake);
        let now = now + SECOND * 2;
        assert_eq!(windows.next(now), Next::Now);
        let last = windows.drew(1, None);
        assert!(last.settled && !last.wake);
        assert_eq!(windows.next(now + SECOND * 60), Next::Nothing);
    }

    /// Frames that come by themselves do it: none is asked for, and the
    /// client is woken once however many there are.
    #[test]
    fn a_window_that_moves_is_asked_for_no_frame() {
        let mut windows = none();
        let start = Instant::now();
        let mut wakes = 0;
        for frame in 0..600 {
            let now = start + SECOND * frame / 60;
            let drew = windows.drew(1, Some(now + SECOND * 2));
            wakes += u32::from(drew.wake);
            assert!(matches!(windows.next(now), Next::At(_)));
        }
        assert_eq!(wakes, 1);
        assert!(!windows.drew(1, None).settled, "nothing was asked for");
        assert_eq!(windows.next(start + SECOND * 60), Next::Nothing);
    }

    /// Something that never goes doesn't keep a still window drawing.
    #[test]
    fn what_never_goes_stops_asking() {
        let mut windows = none();
        let mut now = Instant::now();
        let mut frames = 0;
        for _ in 0..100 {
            let _ = windows.drew(1, Some(now + SECOND));
            now += SECOND;
            frames += u32::from(windows.next(now) == Next::Now);
        }
        assert_eq!(frames, u32::from(MOST));
        // Once it went, the next thing is waited for again.
        let _ = windows.drew(1, None);
        assert!(windows.drew(1, Some(now)).wake);
    }

    /// Each window has its own time, and a closed one none.
    #[test]
    fn the_soonest_window_is_drawn_first() {
        let mut windows = none();
        let start = Instant::now();
        assert!(windows.drew(1, Some(start + SECOND * 5)).wake);
        assert!(!windows.drew(2, Some(start + SECOND * 2)).wake, "told");
        assert_eq!(windows.next(start), Next::At(start + SECOND * 2));
        assert_eq!(windows.next(start + SECOND * 2), Next::Now);
        assert_eq!(
            windows.next(start + SECOND * 2),
            Next::At(start + SECOND * 5)
        );
        let _ = windows.drew(1, None);
        assert_eq!(windows.next(start + SECOND * 9), Next::Nothing);
    }

    #[test]
    fn a_few_small_things_are_not_worth_a_frame() {
        let start = Instant::now();
        let later = start + SECOND;
        let kept = |bytes: u64| {
            until([(bytes, later), (bytes, start)].into_iter(), SECOND)
        };
        assert_eq!(kept(LEAST / 2 - 1), None);
        assert_eq!(kept(LEAST / 2), Some(later + SECOND), "the last's");
        assert_eq!(until(std::iter::empty(), SECOND), None);
    }
}
