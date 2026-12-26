//! Bot Stats' numbers of the main gateway: when it last connected and how
//! long Discord takes to acknowledge a heartbeat. Two clock reads a
//! heartbeat; nothing else is kept. And what Settings › Advanced says of the
//! connection: its last drop and why, when it last resumed or began a new
//! session, and how many began within the hour. None of it names the account.

use std::{
    collections::VecDeque,
    sync::Mutex,
    time::{Duration, Instant},
};

use crate::gateway::{Closed, IDENTIFY_LIMIT, IDENTIFY_WINDOW, Invalidated, TooManyIdentifies};

/// The most new sessions BACKCORD begins within an hour.
pub const MOST_SESSIONS: usize = IDENTIFY_LIMIT;

/// Why the gateway's connection was lost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drop {
    /// Discord closed it, with this code.
    Closed(u16),
    /// Discord ended its session.
    Ended,
    /// BACKCORD began as many sessions as it does within an hour.
    Limit,
    /// It broke, or never opened. An error's own words may carry a proxy's
    /// address and password, so they aren't kept.
    Broken,
}

impl Drop {
    fn of(error: &anyhow::Error) -> Self {
        if let Some(closed) = error.downcast_ref::<Closed>() {
            Self::Closed(closed.code)
        } else if error.downcast_ref::<Invalidated>().is_some() {
            Self::Ended
        } else if error.downcast_ref::<TooManyIdentifies>().is_some() {
            Self::Limit
        } else {
            Self::Broken
        }
    }
}

#[derive(Clone, Copy)]
struct Marks {
    dropped: Option<(Instant, Drop)>,
    resumed: Option<Instant>,
    next: Option<Instant>,
}

static MARKS: Mutex<Marks> = Mutex::new(Marks {
    dropped: None,
    resumed: None,
    next: None,
});

/// The same of one account's gateway alone, for what must know its own: Alt
/// Viewer's second account has a gateway too, whose drops and sessions the
/// numbers above count as well.
#[derive(Clone, Default)]
pub(crate) struct Own(std::sync::Arc<Mutex<OwnMarks>>);

#[derive(Clone, Copy, Default)]
struct OwnMarks {
    dropped: Option<(Instant, Drop)>,
    resumed: Option<Instant>,
    began: Option<Instant>,
}

impl Own {
    fn marks(&self) -> std::sync::MutexGuard<'_, OwnMarks> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// As [`dropped`], which it tells too.
    pub(crate) fn dropped(&self, error: &anyhow::Error) {
        dropped(error);
        self.marks().dropped = Some((Instant::now(), Drop::of(error)));
    }

    /// As [`resumed`], which it tells too.
    pub(crate) fn resumed(&self) {
        resumed();
        self.marks().resumed = Some(Instant::now());
    }

    /// As [`identified`], which it tells too.
    pub(crate) fn identified(&self) {
        identified();
        self.marks().began = Some(Instant::now());
    }

    /// When this gateway last dropped, resumed and began a session; the rest
    /// of [`Health`] isn't kept for one alone.
    pub(crate) fn health(&self) -> Health {
        let marks = *self.marks();
        Health {
            dropped: marks.dropped.map(|(at, why)| (at.elapsed(), why)),
            resumed: marks.resumed.map(|at| at.elapsed()),
            began: marks.began.map(|at| at.elapsed()),
            ..Health::default()
        }
    }
}

/// When the sessions of the last hour began, the oldest first.
static SESSIONS: Mutex<VecDeque<Instant>> = Mutex::new(VecDeque::new());

fn marks() -> std::sync::MutexGuard<'static, Marks> {
    MARKS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The connection was lost, or didn't open.
pub(crate) fn dropped(error: &anyhow::Error) {
    marks().dropped = Some((Instant::now(), Drop::of(error)));
}

/// The session goes on where it left off.
pub(crate) fn resumed() {
    marks().resumed = Some(Instant::now());
}

/// BACKCORD connects again after `wait`.
pub(crate) fn tries_after(wait: Duration) {
    marks().next = Some(Instant::now() + wait);
}

/// A new session begins.
pub(crate) fn identified() {
    let mut sessions = SESSIONS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let now = Instant::now();
    within_the_hour(&mut sessions, now);
    sessions.push_back(now);
}

fn within_the_hour(sessions: &mut VecDeque<Instant>, now: Instant) {
    sessions.retain(|began| now.duration_since(*began) < IDENTIFY_WINDOW);
}

/// How the gateway's connection has gone, each time as long ago as it was.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Health {
    pub dropped: Option<(Duration, Drop)>,
    pub resumed: Option<Duration>,
    /// The last session's beginning, if within the hour.
    pub began: Option<Duration>,
    /// How many began within the hour.
    pub sessions: usize,
    /// How long until BACKCORD connects again, while it waits to.
    pub next: Option<Duration>,
}

pub fn health() -> Health {
    let marks = *marks();
    let mut sessions = SESSIONS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    within_the_hour(&mut sessions, Instant::now());
    Health {
        dropped: marks.dropped.map(|(at, why)| (at.elapsed(), why)),
        resumed: marks.resumed.map(|at| at.elapsed()),
        began: sessions.back().map(Instant::elapsed),
        sessions: sessions.len(),
        next: marks
            .next
            .map(|at| at.saturating_duration_since(Instant::now()))
            .filter(|wait| !wait.is_zero()),
    }
}

#[derive(Clone, Copy, Default)]
struct Kept {
    connected: Option<Instant>,
    beat: Option<Instant>,
    ping: Option<Duration>,
}

static KEPT: Mutex<Kept> = Mutex::new(Kept {
    connected: None,
    beat: None,
    ping: None,
});

fn kept() -> std::sync::MutexGuard<'static, Kept> {
    KEPT.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The gateway greeted: a connection begins.
pub(crate) fn connected() {
    marks().next = None;
    let mut kept = kept();
    kept.connected = Some(Instant::now());
    kept.beat = None;
}

/// A heartbeat went.
pub(crate) fn beat() {
    kept().beat = Some(Instant::now());
}

/// A heartbeat was acknowledged.
pub(crate) fn acked() {
    let mut kept = kept();
    if let Some(beat) = kept.beat.take() {
        kept.ping = Some(beat.elapsed());
    }
}

/// How long the gateway has been connected, and the last heartbeat's
/// round trip.
pub fn now() -> (Option<Duration>, Option<Duration>) {
    let kept = kept();
    (kept.connected.map(|at| at.elapsed()), kept.ping)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drop_says_why_without_the_errors_words() {
        let closed = Closed {
            code: 4009,
            reason: String::new(),
        };
        assert_eq!(Drop::of(&closed.into()), Drop::Closed(4009));
        assert_eq!(Drop::of(&Invalidated.into()), Drop::Ended);
        assert_eq!(Drop::of(&TooManyIdentifies.into()), Drop::Limit);
        let proxy = anyhow::anyhow!("no answer from socks5://name:password@host");
        assert_eq!(Drop::of(&proxy), Drop::Broken);
    }

    /// Alt Viewer's gateway dropping as the computer woke could keep the main
    /// account's call from coming back.
    #[test]
    fn one_gateways_drop_isnt_anothers() {
        let (main, alt) = (Own::default(), Own::default());
        alt.dropped(&Invalidated.into());
        alt.identified();
        assert_eq!(main.health(), Health::default());
        let health = alt.health();
        assert_eq!(health.dropped.map(|(_, why)| why), Some(Drop::Ended));
        assert!(health.began.is_some() && health.resumed.is_none());
        let same = main.clone();
        same.resumed();
        assert!(main.health().resumed.is_some(), "a clone is the same one");
    }

    #[test]
    fn sessions_count_for_an_hour() {
        let began = Instant::now();
        let mut sessions = VecDeque::from([began, began + Duration::from_secs(60)]);
        within_the_hour(&mut sessions, began + IDENTIFY_WINDOW);
        assert_eq!(sessions.len(), 1);
    }
}
