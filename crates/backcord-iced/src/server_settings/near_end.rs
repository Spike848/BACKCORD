//! Which part of a long list is in view, told to the settings once it nears
//! the end of the rows built, and not at every step of a scroll: each
//! message makes the whole page again.

use super::Event;
use crate::{
    app::Message,
    sync::{MARGIN, Scroll},
    widgets::{At, Hooks, Inner},
};

/// How near its end a list scrolled down asks for what follows, as the audit
/// list for older entries.
const NEAR_END: f32 = 8.0;

/// Round a list's rows, or what a list holds: sends where the part in view
/// is once that nears the end of the part `built`, and `ask` once it's
/// scrolled down to its end. Told by the list's own place in what scrolls,
/// so it may lie under other things on its page.
pub(super) struct NearEnd {
    built: Scroll,
    slack: f32,
    seen: fn(Scroll) -> Event,
    ask: Option<Message>,
}

impl NearEnd {
    /// Of rows built for `built` and [`MARGIN`] beyond it either way; `seen`
    /// says the part to build them for instead.
    pub(super) fn new(built: Scroll, seen: fn(Scroll) -> Event) -> Self {
        Self {
            built,
            slack: MARGIN / 2.0,
            seen,
            ask: None,
        }
    }

    /// How far past `built` the list may be scrolled before it's told, less
    /// than what's built beyond it.
    pub(super) fn slack(mut self, slack: f32) -> Self {
        self.slack = slack;
        self
    }

    /// What asks for more of the list at its end.
    pub(super) fn ask(mut self, ask: Option<Message>) -> Self {
        self.ask = ask;
        self
    }

    /// The part in view, of a list scrolled down by `from` (less than none
    /// while it starts further down) in a view `height` tall, if it's too
    /// far from the part built.
    fn passed(&self, from: f32, height: f32) -> Option<Scroll> {
        let offset = from.max(0.0);
        let (over, under) = (self.built.offset, self.built.offset + self.built.height);
        (height > 0.0 && (offset < over - self.slack || from + height > under + self.slack))
            .then_some(Scroll { offset, height })
    }
}

/// How far down the list was at the last event.
#[derive(Default)]
pub(super) struct Reached(Option<f32>);

impl Hooks<Message> for NearEnd {
    type State = Reached;

    fn update(
        &mut self,
        state: &mut Reached,
        _: &iced::Event,
        at: At,
        shell: &mut iced::advanced::Shell<'_, Message>,
        child: &mut Inner<'_, '_, Message>,
    ) {
        child.update(shell);
        let from = at.viewport.y - at.bounds.y;
        let down = state.0.replace(from).is_some_and(|before| from > before);
        let height = at.viewport.height;
        if let Some(part) = self.passed(from, height) {
            // Said once until the rows are built anew.
            self.built = part;
            shell.publish(super::message((self.seen)(part)));
        }
        let end = at.bounds.height - height;
        if down
            && from >= end - NEAR_END
            && let Some(ask) = self.ask.take()
        {
            shell.publish(ask);
        }
    }
}

/// The places of the rows to build of `count`: those from `first` to before
/// `last`, and those in `also`, wherever they are, as one whose menu is open
/// or that's being dragged.
pub(super) fn places(
    count: usize,
    (first, last): (usize, usize),
    also: impl IntoIterator<Item = usize>,
) -> Vec<usize> {
    let mut places: Vec<usize> = (first..last.min(count)).collect();
    for place in also {
        if place < count
            && let Err(at) = places.binary_search(&place)
        {
            places.insert(at, place);
        }
    }
    places
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(offset: f32) -> NearEnd {
        let built = Scroll {
            offset,
            height: 600.0,
        };
        NearEnd::new(built, Event::BansScrolled)
    }

    fn told(list: &NearEnd, from: f32, height: f32) -> Option<(f32, f32)> {
        list.passed(from, height)
            .map(|part| (part.offset, part.height))
    }

    #[test]
    fn a_scroll_is_told_only_near_the_end_of_what_is_built() {
        let top = list(0.0);
        assert_eq!(told(&top, 0.0, 600.0), None);
        assert_eq!(told(&top, 149.0, 600.0), None, "its rows are built");
        assert_eq!(told(&top, 151.0, 600.0), Some((151.0, 600.0)));
        let further = list(1000.0);
        assert_eq!(told(&further, 900.0, 600.0), None);
        assert_eq!(told(&further, 700.0, 600.0), Some((700.0, 600.0)));
        assert_eq!(told(&further, 700.0, 0.0), None, "nothing in view");
        assert_eq!(told(&list(0.0).slack(300.0), 299.0, 600.0), None);
    }

    /// Whatever is told, the rows then built reach past the part in view.
    #[test]
    fn the_rows_built_always_cover_the_part_in_view() {
        const ROW: f32 = 34.0;
        let count = 500;
        let mut built = Scroll::new(600.0);
        for step in 0..2000 {
            // Down, and back up in larger steps, with 200 px over the list.
            let from = if step < 1500 {
                step as f32 * 11.0 - 200.0
            } else {
                16_290.0 - (step - 1499) as f32 * 97.0
            };
            let from = from.clamp(-200.0, count as f32 * ROW - 600.0);
            if let Some(part) = NearEnd::new(built, Event::BansScrolled).passed(from, 600.0) {
                built = part;
            }
            let (first, last) = built.range(count, ROW, 0.0);
            assert!(first as f32 * ROW <= from.max(0.0), "{from}: from {first}");
            let bottom = (from + 600.0).min(count as f32 * ROW);
            assert!(last as f32 * ROW >= bottom, "{from}: to {last}");
            assert!(last - first < 42, "{from}: {first} to {last}");
        }
    }

    #[test]
    fn a_row_wanted_wherever_it_is_keeps_its_place_in_the_order() {
        assert_eq!(places(9, (3, 6), []), [3, 4, 5]);
        assert_eq!(places(9, (3, 6), [7, 1, 4]), [1, 3, 4, 5, 7]);
        assert_eq!(places(9, (3, 6), [9]), [3, 4, 5], "gone meanwhile");
        assert_eq!(places(2, (0, 6), []), [0, 1]);
    }
}
