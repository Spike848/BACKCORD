//! What was in a place until what comes next there is ready ([`hold`]): a
//! conversation's messages while another's are read from the disk, the
//! member list while the next one's is on its way. Those take a frame or
//! two, in which the place would show an empty list or the shapes of rows:
//! a flash between two lists that are both whole.
//!
//! What was there last is kept as it was drawn ([`renderer::record`]), taken
//! anew as [`super::ghost`] takes its own, and drawn again while the next
//! isn't there, [`HELD`] at most: what loads for longer says so, as ever.
//! Only what the frame before showed is held, so nothing comes back from a
//! screen left a while ago. It isn't a movement: Reduce Motion keeps it.

use std::{
    cell::RefCell,
    collections::HashMap,
    time::{Duration, Instant},
};

use iced::{Element, Rectangle, Vector, advanced::Renderer as _, advanced::Shell};

use super::{
    At, Hooks, Inner, Renderer, Stateless, Wrap,
    ghost::{self, Turn, presses},
    motion::{draw_time, redraw},
};
use crate::renderer::{self, Recording};

/// How long the one before stays at most: longer than the disk takes, and
/// too short to feel as if the click did nothing.
const HELD: Duration = Duration::from_millis(120);

/// `child`, or while it `waits` for what it shows, what was drawn in this
/// `place` in the frame before it did. `key` is which one it is: another's
/// first frame is always kept. A place is in the main window alone, once.
pub fn hold<'a, M: 'a>(
    child: impl Into<Element<'a, M>>,
    place: &'static str,
    key: u64,
    waits: bool,
) -> Element<'a, M> {
    Wrap::new(child, Hold { place, key, waits }).into()
}

struct Hold {
    place: &'static str,
    key: u64,
    waits: bool,
}

/// What a place keeps.
#[derive(Default)]
struct Kept {
    key: u64,
    /// The last drawing, and where it was.
    last: Option<(Recording, Rectangle)>,
    /// When `last` is taken anew, none before the first.
    turn: Option<Turn>,
    /// The window's frame it was last drawn in.
    frame: u64,
    /// Since when it waits.
    since: Option<Instant>,
}

impl Kept {
    /// The window's next frame comes, at `now`, after its `frame`: whether
    /// the one before is held, and when to ask for another frame.
    fn next(&mut self, hold: &Hold, frame: u64, now: Instant) -> (bool, Option<Instant>) {
        if hold.waits {
            self.turn = None;
            let until = *self.since.get_or_insert(now) + HELD;
            // Another screen was there meanwhile, or it takes too long.
            if self.frame != frame || now >= until {
                self.last = None;
            }
            let held = self.last.is_some();
            return (held, held.then_some(until));
        }
        self.since = None;
        if self.key != hold.key {
            self.key = hold.key;
            self.turn = None;
        }
        (false, self.turn.as_mut().and_then(|turn| turn.frame(now)))
    }
}

thread_local! {
    /// What each place keeps. One for each thread, as the window draws on
    /// one.
    static KEPT: RefCell<HashMap<&'static str, Kept>> = RefCell::new(HashMap::new());
}

fn kept<T>(place: &'static str, with: impl FnOnce(&mut Kept) -> T) -> T {
    KEPT.with_borrow_mut(|kept| with(kept.entry(place).or_default()))
}

/// Lets go of every drawing kept, with [`ghost::forget`].
pub(super) fn forget() {
    KEPT.with_borrow_mut(HashMap::clear);
}

impl<M> Hooks<M> for Hold {
    type State = Stateless;

    fn update(
        &mut self,
        _state: &mut Stateless,
        event: &iced::Event,
        _at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        if let Some(now) = redraw(event) {
            let (held, next) = kept(self.place, |kept| kept.next(self, ghost::frames(), now));
            if let Some(next) = next {
                shell.request_redraw_at(next);
            }
            // Not drawn, its shapes of rows ask for no frame either.
            if held {
                return;
            }
        } else if presses(event) {
            kept(self.place, |kept| {
                if let Some(turn) = &mut kept.turn {
                    turn.due = true;
                }
            });
        }
        child.update(shell);
    }

    fn draw(
        &self,
        _state: &Stateless,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        let frame = ghost::frames();
        let (held, turn) = kept(self.place, |kept| {
            kept.frame = frame;
            (kept.last.take_if(|_| self.waits), kept.turn)
        });
        if let Some((last, was)) = held {
            // Its foot stays on the place's, whose top moves as a banner
            // over it comes or goes.
            let foot = |bounds: Rectangle| bounds.y + bounds.height;
            let by = Vector::new(at.bounds.x - was.x, foot(at.bounds) - foot(was));
            renderer.with_layer(at.bounds, |renderer| {
                renderer.with_translation(by, |renderer| renderer::replay(&last, renderer, 1.0));
            });
            kept(self.place, |kept| kept.last = Some((last, was)));
            return;
        }
        // In no frames of the window's (a test's), nothing is kept.
        if self.waits || frame == 0 || turn.is_some_and(|turn| !turn.due) {
            child(renderer);
            return;
        }
        let last = renderer::record(false, || child(renderer));
        let mut turn = turn.unwrap_or_else(|| Turn::new(draw_time()));
        turn.due = false;
        kept(self.place, |kept| {
            kept.last = Some((last, at.bounds));
            kept.turn = Some(turn);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawn(kept: &mut Kept, frame: u64) {
        kept.frame = frame;
        kept.last = Some((renderer::record(false, || {}), Rectangle::default()));
    }

    fn of(key: u64, waits: bool) -> Hold {
        Hold {
            place: "list",
            key,
            waits,
        }
    }

    #[test]
    fn the_one_before_stays_until_the_next_is_there_and_no_longer_than_a_moment() {
        let start = Instant::now();
        let mut kept = Kept::default();
        assert!(!kept.next(&of(1, false), 1, start).0);
        drawn(&mut kept, 2);
        let until = start + HELD;
        assert_eq!(kept.next(&of(2, true), 2, start), (true, Some(until)));
        kept.frame = 3;
        // Yet another meanwhile gets no time of its own.
        let half = start + HELD / 2;
        assert_eq!(kept.next(&of(3, true), 3, half), (true, Some(until)));
        kept.frame = 4;
        assert_eq!(kept.next(&of(3, true), 4, until), (false, None));
        assert!(kept.last.is_none(), "let go of");
        // There, it's kept from its first frame on.
        assert_eq!(kept.next(&of(3, false), 5, until), (false, None));
        assert!(kept.turn.is_none() && kept.since.is_none());
    }

    #[test]
    fn nothing_comes_back_from_a_screen_left_a_while_ago() {
        let start = Instant::now();
        let mut kept = Kept::default();
        drawn(&mut kept, 2);
        assert_eq!(kept.next(&of(2, true), 9, start), (false, None));
        assert!(kept.last.is_none());
    }
}
