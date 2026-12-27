//! BACKCORD: frames in which nothing but pictures changed.
//!
//! A moving picture asks for a redraw for each of its frames, and a redraw
//! updates and draws every widget of its window. A client that knows which
//! pictures it drew can say so here ([`install`]): when nothing else asked
//! for the redraw, the runtime has it put their new frames in what the
//! renderer already holds of the window, and presents that again.
//!
//! All of it is the thread's own that runs the windows.
use crate::core::time::Instant;
use crate::core::window::Id;

use std::cell::{Cell, RefCell};

/// What a window's widgets are about to do, or that it's gone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// They hear of a redraw.
    Update,
    /// They're drawn, all of them.
    Draw,
    /// The window closed.
    Closed,
}

/// What a redraw asked for by pictures alone comes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Frame {
    /// The window must be drawn whole.
    Whole,
    /// The pictures' newest frames are with the renderer.
    Pictures {
        /// Whether any changed since the window was last presented.
        changed: bool,
        /// When the next of them changes.
        next: Option<Instant>,
    },
}

/// How a window is asked to be drawn again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    /// All of it.
    Whole,
    /// For its pictures' new frames alone.
    Pictures,
}

/// The client's part.
#[derive(Debug, Clone, Copy)]
pub struct Painter {
    /// A window begins a [`Phase`].
    pub begins: fn(Id, Phase),
    /// A redraw asked for by pictures alone, at this time.
    pub frame: fn(Id, Instant) -> Frame,
}

thread_local! {
    static PAINTER: Cell<Option<Painter>> = const { Cell::new(None) };
    static WINDOW: Cell<Option<(Id, Phase)>> = const { Cell::new(None) };
    static DUE: Cell<Option<Instant>> = const { Cell::new(None) };
    static ASKED: RefCell<Option<Ask>> = const { RefCell::new(None) };
    static ONLY: Cell<Option<Id>> = const { Cell::new(None) };
    static CHANGED: RefCell<Changed> = const { RefCell::new(Changed::none()) };
}

/// The windows that show what the messages of one round changed.
#[derive(Debug, Default)]
pub struct Changed {
    all: bool,
    windows: Vec<Id>,
}

impl Changed {
    const fn none() -> Self {
        Self {
            all: false,
            windows: Vec::new(),
        }
    }

    /// Whether `window` is one of them.
    pub fn shows(&self, window: Id) -> bool {
        self.all || self.windows.contains(&window)
    }
}

/// Says, as a message is handled, that what it changed shows in `window`
/// alone: the others keep what they last drew. A message that says nothing
/// has every window drawn again.
pub fn only(window: Id) {
    ONLY.set(Some(window));
}

/// A message was handled.
pub fn handled() {
    let only = ONLY.take();
    CHANGED.with_borrow_mut(|changed| match only {
        Some(window) => changed.windows.push(window),
        None => changed.all = true,
    });
}

/// Takes the windows that show what the messages handled since the last call
/// changed.
pub fn take_changed() -> Changed {
    CHANGED.take()
}

/// Has `painter` draw the pictures of this thread's windows.
pub fn install(painter: Painter) {
    PAINTER.set(Some(painter));
}

/// The window whose widgets hear of a redraw or are drawn right now, and
/// which of the two; none without a [`Painter`], or within [`without`].
pub fn window() -> Option<(Id, Phase)> {
    WINDOW.get()
}

/// Asks, as the window hears of a redraw, for its pictures alone to be
/// drawn again at `due`. The earliest asked for counts.
pub fn at(due: Instant) {
    DUE.set(Some(DUE.get().map_or(due, |other| other.min(due))));
}

/// The earliest [`at`] asked for since the window began to hear of this
/// redraw.
pub fn due() -> Option<Instant> {
    DUE.get()
}

/// Runs `f` as if there were no [`Painter`]: what it asks for goes through
/// its `Shell`, for a widget that holds its child's redraws back.
pub fn without<T>(f: impl FnOnce() -> T) -> T {
    let window = WINDOW.take();
    let result = f();
    WINDOW.set(window);
    result
}

/// From within a [`window::Action::Run`], asks for its window to be drawn
/// again.
///
/// [`window::Action::Run`]: crate::window::Action::Run
pub fn ask(ask: Ask) {
    ASKED.with_borrow_mut(|asked| {
        *asked = Some(match (*asked, ask) {
            (Some(Ask::Whole), _) => Ask::Whole,
            (_, ask) => ask,
        });
    });
}

/// Takes what was [`ask`]ed for.
pub fn take_ask() -> Option<Ask> {
    ASKED.take()
}

/// Runs `f`, in which the widgets of `window` go through `phase`.
pub fn during<T>(window: Id, phase: Phase, f: impl FnOnce() -> T) -> T {
    let Some(painter) = PAINTER.get() else {
        return f();
    };

    if phase == Phase::Update {
        DUE.set(None);
    }

    (painter.begins)(window, phase);
    WINDOW.set(Some((window, phase)));
    let result = f();
    WINDOW.set(None);
    result
}

/// `window` closed.
pub fn closed(window: Id) {
    if let Some(painter) = PAINTER.get() {
        (painter.begins)(window, Phase::Closed);
    }
}

/// Puts the newest frames of the pictures of `window` with its renderer, at
/// a redraw at `now` that only they asked for.
pub fn frame(window: Id, now: Instant) -> Frame {
    PAINTER
        .get()
        .map_or(Frame::Whole, |painter| (painter.frame)(window, now))
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::time::Duration;

    #[test]
    fn what_a_window_asks_for_is_its_own_redraws() {
        let id = Id::unique();
        let now = Instant::now();
        let later = now + Duration::from_millis(40);

        assert_eq!(during(id, Phase::Update, window), None, "no painter");

        install(Painter {
            begins: |_, _| {},
            frame: |_, _| Frame::Whole,
        });
        during(id, Phase::Update, || {
            assert_eq!(window(), Some((id, Phase::Update)));
            at(later);
            at(now);
            at(later);
            assert_eq!(without(window), None);
            assert_eq!(window(), Some((id, Phase::Update)));
        });
        assert_eq!((window(), due()), (None, Some(now)), "the earliest");
        during(id, Phase::Update, || {});
        assert_eq!(due(), None, "each redraw asks anew");
    }

    #[test]
    fn a_message_may_say_which_window_shows_it() {
        let (one, other) = (Id::unique(), Id::unique());
        only(one);
        handled();
        let changed = take_changed();
        assert!(changed.shows(one) && !changed.shows(other));
        // One that says nothing counts for every window.
        only(one);
        handled();
        handled();
        let changed = take_changed();
        assert!(changed.shows(one) && changed.shows(other));
        assert!(!take_changed().shows(one), "each round anew");
    }

    #[test]
    fn a_whole_redraw_is_not_taken_back() {
        ask(Ask::Whole);
        ask(Ask::Pictures);
        assert_eq!(take_ask(), Some(Ask::Whole));
        ask(Ask::Pictures);
        assert_eq!(take_ask(), Some(Ask::Pictures));
        assert_eq!(take_ask(), None);
    }
}
