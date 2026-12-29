//! Waiting for a moment, or for news, rather than looking each second
//! whether it came.
//!
//! A moment is slept to in steps of a minute at most, by the clock: on Windows
//! a sleep doesn't count the time the PC itself slept, so one in a single piece
//! would come that much later. News is what another thread keeps for the
//! window and tells of as it comes.

use std::time::{Duration, Instant};

use iced::{
    Subscription,
    futures::{Stream, stream},
};

const SECOND: Duration = Duration::from_secs(1);
/// The longest slept at once.
const STEP: Duration = Duration::from_secs(60);

/// When something is due.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Moment {
    /// By the clock, in Unix milliseconds.
    Clock(u64),
    /// Counted from when it began.
    Counted(Instant),
}

impl Moment {
    fn left(self) -> Duration {
        match self {
            Self::Clock(at) => {
                Duration::from_millis(at.saturating_sub(backcord_core::clock::now_ms()))
            }
            Self::Counted(at) => at.saturating_duration_since(Instant::now()),
        }
    }
}

/// How long to sleep at once with `left` to go; none once it came.
fn step(left: Duration) -> Option<Duration> {
    (!left.is_zero()).then(|| left.min(STEP))
}

/// Returns at `moment`, at once when it's past.
pub async fn sleep_until(moment: Moment) {
    while let Some(step) = step(moment.left()) {
        tokio::time::sleep(step).await;
    }
}

/// A tick at `moment`, no sooner than `least` from now, then one each second
/// for as long as it's asked for: whoever hears of it may not be done with it.
pub fn from_then_on(moment: Moment, least: Duration) -> Subscription<()> {
    Subscription::run_with((moment, least), |&(moment, least)| {
        stream::unfold(false, move |came| async move {
            tokio::time::sleep(if came { SECOND } else { least }).await;
            sleep_until(moment).await;
            Some(((), true))
        })
    })
}

/// A tick as soon as there's news, some left from before among it: `waiting`
/// says whether there is, and `comes` returns once more may have. At most one
/// a second, which takes what came meanwhile with it.
pub fn news<F: Future<Output = ()> + Send>(
    waiting: fn() -> bool,
    comes: fn() -> F,
) -> impl Stream<Item = ()> {
    stream::unfold(false, move |told| async move {
        if told {
            tokio::time::sleep(SECOND).await;
        }
        while !waiting() {
            comes().await;
        }
        Some(((), true))
    })
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use iced::futures::StreamExt;
    use tokio::{
        sync::Notify,
        time::{Instant as Now, timeout},
    };

    use super::*;

    fn block_on<T>(future: impl Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("a runtime")
            .block_on(future)
    }

    #[test]
    fn a_far_moment_is_slept_to_in_steps() {
        assert_eq!(step(Duration::ZERO), None);
        assert_eq!(
            step(Duration::from_millis(3)),
            Some(Duration::from_millis(3))
        );
        assert_eq!(step(Duration::from_secs(3600)), Some(STEP));
        // As `lyrics_status::rests_until` says "never".
        assert_eq!(step(Moment::Clock(u64::MAX).left()), Some(STEP));
        let now = Instant::now();
        assert_eq!(step(Moment::Counted(now).left()), None);
        assert_eq!(step(Moment::Clock(0).left()), None);
    }

    /// Looked at each second, it would be asked twice while nothing comes.
    #[test]
    fn news_is_looked_for_only_as_it_comes() {
        static HAS: AtomicBool = AtomicBool::new(true);
        static LOOKS: AtomicUsize = AtomicUsize::new(0);
        static COMES: Notify = Notify::const_new();
        fn waiting() -> bool {
            LOOKS.fetch_add(1, Ordering::Relaxed);
            HAS.load(Ordering::Relaxed)
        }
        block_on(async {
            let mut news = std::pin::pin!(news(waiting, || COMES.notified()));
            let soon = Duration::from_millis(500);
            assert!(timeout(soon, news.next()).await.is_ok(), "left from before");
            HAS.store(false, Ordering::Relaxed);
            LOOKS.store(0, Ordering::Relaxed);
            let quiet = Duration::from_millis(2500);
            assert!(timeout(quiet, news.next()).await.is_err(), "none");
            assert_eq!(LOOKS.load(Ordering::Relaxed), 1);
            HAS.store(true, Ordering::Relaxed);
            COMES.notify_one();
            assert!(timeout(soon, news.next()).await.is_ok(), "at once");
            let told = Now::now();
            COMES.notify_one();
            assert!(news.next().await.is_some());
            assert!(told.elapsed() >= Duration::from_millis(900), "gathered");
        });
    }
}
