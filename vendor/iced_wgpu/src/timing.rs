//! BACKCORD port: how long each part of drawing a frame took, for the
//! application's own log of what made one late.

use std::cell::RefCell;
use std::time::{Duration, Instant};

/// One part of drawing: its name, how long it took and when it ended.
pub type Part = (&'static str, Duration, Instant);

thread_local! {
    static PARTS: RefCell<Vec<Part>> = const { RefCell::new(Vec::new()) };
}

/// `what` was done since `start`: added to what this frame spent on it.
pub(crate) fn add(what: &'static str, start: Instant) {
    let (now, took) = (Instant::now(), start.elapsed());
    PARTS.with_borrow_mut(|parts| {
        match parts.iter_mut().find(|part| part.0 == what) {
            Some(part) => {
                part.1 += took;
                part.2 = now;
            }
            None => parts.push((what, took, now)),
        }
    });
}

/// What was drawn on this thread since this was last asked, by its parts.
pub fn take() -> Vec<Part> {
    PARTS.take()
}
