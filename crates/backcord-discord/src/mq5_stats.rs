//! Bot Stats' numbers of the main gateway: when it last connected and how
//! long Discord takes to acknowledge a heartbeat. Two clock reads a
//! heartbeat; nothing else is kept.

use std::{
    sync::Mutex,
    time::{Duration, Instant},
};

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
