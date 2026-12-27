//! BACKCORD: what the thread that runs the windows is at.
//!
//! A client that wants to know when a window stops answering says so here
//! ([`install`]): it's told as the event loop has work for that thread, each
//! step of it, and when it's done. Without one this costs a look at a cell.
//!
//! It also keeps when each window's widgets were last drawn in a frame that was
//! handed to the screen ([`presented_at`]), for a client that has to know that
//! what it hid is gone from there.
//!
//! All of it is the thread's own that runs the windows.
use std::cell::{Cell, RefCell};

use crate::core::time::Instant;
use crate::core::window::Id;

/// A step of the work an event of the system's brings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// The widgets hear of events.
    Event,
    /// The program takes in a message.
    Message,
    /// The program says what it listens to.
    Subscriptions,
    /// The program builds its view.
    View,
    /// The view is laid out.
    Layout,
    /// The widgets are drawn.
    Draw,
    /// The renderer presents a window.
    Present,
    /// Something the program asked of the runtime.
    Action,
    /// A window opens, with the renderer's start when it's the first, or
    /// draws its first frame. The rest of that event's work is the opening's
    /// too, whatever steps are said after it.
    Window,
}

/// The client's part.
#[derive(Debug, Clone, Copy)]
pub struct Watch {
    /// The thread has work.
    pub begins: fn(),
    /// It's at this step of it from now on.
    pub step: fn(Step),
    /// It waits for the system again.
    pub ends: fn(),
}

thread_local! {
    static WATCH: Cell<Option<Watch>> = const { Cell::new(None) };
    static FIRST: Cell<Option<fn()>> = const { Cell::new(None) };
    /// An entry for each window there was: a few bytes each.
    static PRESENTED: RefCell<Vec<(Id, Instant)>> =
        const { RefCell::new(Vec::new()) };
}

/// Has `then` called once, as this thread's next frame was handed to the
/// screen: a client's first, to time its start.
pub fn on_presented(then: fn()) {
    FIRST.set(Some(then));
}

/// The `window`'s widgets, as they were at `drawn`, were handed to the
/// screen. Not said of a frame the renderer dropped.
pub fn presented(window: Id, drawn: Instant) {
    if let Some(first) = FIRST.take() {
        first();
    }
    PRESENTED.with_borrow_mut(|all| {
        match all.iter_mut().find(|(id, _)| *id == window) {
            Some((_, last)) => *last = drawn,
            None => all.push((window, drawn)),
        }
    });
}

/// When what the `window` last presented was drawn, moving pictures aside.
pub fn presented_at(window: Id) -> Option<Instant> {
    PRESENTED.with_borrow(|all| {
        all.iter()
            .find(|(id, _)| *id == window)
            .map(|(_, drawn)| *drawn)
    })
}

/// Has `watch` told of this thread's work.
pub fn install(watch: Watch) {
    WATCH.set(Some(watch));
}

/// Runs `f`, the work of one event.
pub fn during<T>(f: impl FnOnce() -> T) -> T {
    let Some(watch) = WATCH.get() else {
        return f();
    };

    (watch.begins)();
    let result = f();
    (watch.ends)();
    result
}

/// The work is at `step` from now on.
pub fn step(step: Step) {
    if let Some(watch) = WATCH.get() {
        (watch.step)(step);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::cell::RefCell;

    thread_local! {
        static TOLD: RefCell<Vec<Option<Step>>> =
            const { RefCell::new(Vec::new()) };
    }

    #[test]
    fn each_window_keeps_when_it_was_last_presented() {
        let (one, other) = (Id::unique(), Id::unique());
        let first = Instant::now();
        presented(one, first);
        assert_eq!(presented_at(one), Some(first));
        assert_eq!(presented_at(other), None);
        let second = first + std::time::Duration::from_secs(1);
        presented(one, second);
        assert_eq!(presented_at(one), Some(second));
    }

    #[test]
    fn the_next_frame_presented_is_told_once() {
        thread_local! {
            static CALLED: Cell<u32> = const { Cell::new(0) };
        }
        on_presented(|| CALLED.set(CALLED.get() + 1));
        assert_eq!(CALLED.get(), 0, "nothing presented yet");
        for _ in 0..2 {
            presented(Id::unique(), Instant::now());
        }
        assert_eq!(CALLED.get(), 1);
    }

    #[test]
    fn a_watch_hears_of_the_work_and_its_steps() {
        let work = || {
            during(|| {
                step(Step::View);
                step(Step::Draw);
                5
            })
        };
        assert_eq!(work(), 5, "without one");
        install(Watch {
            begins: || TOLD.with_borrow_mut(|told| told.push(None)),
            step: |step| TOLD.with_borrow_mut(|told| told.push(Some(step))),
            ends: || TOLD.with_borrow_mut(|told| told.push(None)),
        });
        assert_eq!(work(), 5);
        assert_eq!(
            TOLD.take(),
            [None, Some(Step::View), Some(Step::Draw), None]
        );
    }
}
