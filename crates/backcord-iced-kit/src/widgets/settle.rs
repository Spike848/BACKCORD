//! A list's scroll reports, passed on only when they matter, and what the
//! pointer comes onto as rows pass under it, told once the list is still
//! ([`Settle`]).

use std::time::{Duration, Instant};

use iced::{
    Element,
    advanced::{Shell, mouse},
    widget::scrollable::Viewport,
    window,
};

use super::{At, Hooks, Inner, Wrap};

/// How far a list may scroll before its report goes on: well inside the
/// rows built beyond its edges (`sync::MARGIN`), so the rows it shows are
/// always built.
pub const SETTLE_STEP: f32 = 120.0;
/// How long after its last move a list is still: the last report held
/// back goes on then, and what the pointer is on.
pub const SETTLE_WAIT: Duration = Duration::from_millis(100);
/// How long a report may wait while the list goes on moving by less than
/// a step, as a slow autoscroll does.
pub const SETTLE_LONG: Duration = Duration::from_millis(400);
/// The most things the pointer is remembered to be on at once: a row, and
/// what's in it.
const MOST_TOLD: usize = 16;

/// The pointer came onto something in a list, or left it, as a message
/// says ([`Settle::with`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pointed {
    /// What it came onto or left, as one number.
    pub of: u64,
    pub entered: bool,
}

/// Its child, a scrollable, whose scroll reports (those `pick` finds among
/// what it says) go on only when they matter: a step of [`SETTLE_STEP`],
/// its end reached or left, its size or its content's changed,
/// [`SETTLE_LONG`] since the first held back, and the last once it stops.
/// Each report that goes on builds the whole view again; a scrolling list
/// says where it is on every frame it moves, and its rows built beyond its
/// edges already cover a step.
///
/// While the list moves, rows pass under a still pointer, each saying it
/// came and left: the messages `hover` names wait until the list is still,
/// and only what then differs goes on.
pub struct Settle<M> {
    pick: fn(&M) -> Option<&Viewport>,
    hover: fn(&M) -> Option<Pointed>,
    /// Within this far of the list's start every report goes on, for what
    /// fades or moves with its first pixels.
    near: f32,
    /// Offsets a report goes on as the list passes, whatever its step.
    edges: Vec<f32>,
}

impl<M: Clone + 'static> Settle<M> {
    pub fn new<'a>(
        child: impl Into<Element<'a, M>>,
        pick: fn(&M) -> Option<&Viewport>,
    ) -> Wrap<'a, Self, M> {
        Self::with(child, pick, |_| None, 0.0)
    }

    /// As [`Settle::new`], holding back what `hover` names while the list
    /// moves, and passing on every report within `near` of its start.
    pub fn with<'a>(
        child: impl Into<Element<'a, M>>,
        pick: fn(&M) -> Option<&Viewport>,
        hover: fn(&M) -> Option<Pointed>,
        near: f32,
    ) -> Wrap<'a, Self, M> {
        let edges = Vec::new();
        Wrap::new(
            child,
            Self {
                pick,
                hover,
                near,
                edges,
            },
        )
    }

    /// As [`Settle::new`], passing on a report as soon as the list passes
    /// one of `edges`, the offsets where something that must know (a video
    /// made only while it's in sight) comes into sight or leaves it.
    pub fn at_edges<'a>(
        child: impl Into<Element<'a, M>>,
        pick: fn(&M) -> Option<&Viewport>,
        edges: Vec<f32>,
    ) -> Wrap<'a, Self, M> {
        Wrap::new(
            child,
            Self {
                pick,
                hover: |_| None,
                near: 0.0,
                edges,
            },
        )
    }
}

/// What a report says that matters.
#[derive(Clone, Copy, PartialEq)]
struct Seen {
    offset: f32,
    at_end: bool,
    /// Right at an end, where a list slowing to a stop gets last.
    landed: bool,
    size: (f32, f32),
    content: (f32, f32),
}

impl Seen {
    fn of(viewport: &Viewport) -> Self {
        let offset = viewport.absolute_offset().y;
        let bounds = viewport.bounds();
        let content = viewport.content_bounds();
        // Either end: an anchored list's offset counts from its end.
        let left = offset.min(viewport.absolute_offset_reversed().y);
        Self {
            offset,
            at_end: left <= 2.0,
            landed: left <= 0.5,
            size: (bounds.width, bounds.height),
            content: (content.width, content.height),
        }
    }

    /// Whether it goes on after `last` did, every move within `near` of
    /// the list's start among them.
    fn matters(&self, last: &Self, near: f32) -> bool {
        let moved = (self.offset - last.offset).abs();
        moved >= SETTLE_STEP
            || (moved > 0.0 && self.offset.min(last.offset) < near)
            || self.at_end != last.at_end
            || self.landed != last.landed
            || self.size != last.size
            || self.content != last.content
    }
}

/// Whether the list came to one of `edges`, or passed it, from `last` to
/// `now`.
fn passed(edges: &[f32], last: f32, now: f32) -> bool {
    let (from, to) = (last.min(now), last.max(now));
    from < to && edges.iter().any(|edge| (from..=to).contains(edge))
}

pub struct SettleState<M> {
    /// The last report passed on.
    last: Option<Seen>,
    /// The newest held back, and since when one has been.
    held: Option<(M, Instant)>,
    /// Where the list last said it was, and when it last moved.
    latest: Option<f32>,
    moved: Option<Instant>,
    /// What the pointer came onto and left while the list moved, less what
    /// it both came onto and left.
    hovers: Vec<(Pointed, M)>,
    /// What the pointer was said to be on, and not to have left since.
    told: Vec<u64>,
}

impl<M> Default for SettleState<M> {
    fn default() -> Self {
        Self {
            last: None,
            held: None,
            latest: None,
            moved: None,
            hovers: Vec::new(),
            told: Vec::new(),
        }
    }
}

impl<M> SettleState<M> {
    /// Keeps a hover for when the list is still, in place of any other of
    /// the same thing. One that undoes another takes it away: nobody hears
    /// of a row that only passed. What was told before and said again (a
    /// row's hover bar says its row is pointed at) is still left.
    fn keep(&mut self, hover: Pointed, message: M) {
        let kept = self.hovers.iter().position(|(kept, _)| kept.of == hover.of);
        let undone = kept.map(|at| self.hovers.remove(at).0.entered != hover.entered);
        if undone != Some(true) || (!hover.entered && self.told.contains(&hover.of)) {
            self.hovers.push((hover, message));
        }
    }

    /// Passes a hover on.
    fn tell(&mut self, shell: &mut Shell<'_, M>, hover: Pointed, message: M) {
        self.told.retain(|of| *of != hover.of);
        if hover.entered {
            // One whose row went without a word is forgotten in time.
            if self.told.len() >= MOST_TOLD {
                self.told.remove(0);
            }
            self.told.push(hover.of);
        }
        shell.publish(message);
    }

    /// Passes on all that's held back: the report, what the pointer left,
    /// then what it's on.
    fn release(&mut self, shell: &mut Shell<'_, M>, pick: fn(&M) -> Option<&Viewport>) {
        if let Some((message, _)) = self.held.take() {
            if let Some(viewport) = pick(&message) {
                self.last = Some(Seen::of(viewport));
            }
            shell.publish(message);
        }
        let (entered, left): (Vec<_>, Vec<_>) =
            self.hovers.drain(..).partition(|(hover, _)| hover.entered);
        for (hover, message) in left.into_iter().chain(entered) {
            self.tell(shell, hover, message);
        }
    }
}

impl<M: Clone + 'static> Hooks<M> for Settle<M> {
    type State = SettleState<M>;

    fn update(
        &mut self,
        state: &mut SettleState<M>,
        event: &iced::Event,
        _at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        // A press acts on what's under it, where the list is now.
        if let iced::Event::Mouse(mouse::Event::ButtonPressed(_)) = event {
            state.release(shell, self.pick);
            state.moved = None;
        }
        let mut said = Vec::new();
        let mut inner = Shell::new(&mut said);
        // Taken before it got here (a box let go of over the list), the rows
        // must know.
        if shell.is_event_captured() {
            inner.capture_event();
        }
        child.update(&mut inner);
        // What the child asked of the window, as its shell would carry it.
        if inner.is_event_captured() {
            shell.capture_event();
        }
        match inner.redraw_request() {
            window::RedrawRequest::NextFrame => shell.request_redraw(),
            window::RedrawRequest::At(at) => shell.request_redraw_at(at),
            window::RedrawRequest::Wait => {}
        }
        if inner.is_layout_invalid() {
            shell.invalidate_layout();
        }
        if inner.are_widgets_invalid() {
            shell.invalidate_widgets();
        }
        shell.input_method_mut().merge(inner.input_method());
        drop(inner);
        let now = match event {
            iced::Event::Window(window::Event::RedrawRequested(at)) => *at,
            _ => Instant::now(),
        };
        // A report comes after what the rows said of the same frame.
        for viewport in said.iter().filter_map(self.pick) {
            let offset = viewport.absolute_offset().y;
            // Never heard from, it began at its start.
            let was = state.latest.unwrap_or(0.0);
            if was != offset {
                if let Some(moved) = state.moved {
                    let over = now.saturating_duration_since(moved);
                    super::come::scrolled((offset - was).abs(), over, now);
                }
                state.moved = Some(now);
            }
            state.latest = Some(offset);
        }
        let still = state
            .moved
            .is_none_or(|moved| now.duration_since(moved) >= SETTLE_WAIT);
        if still {
            state.moved = None;
            state.release(shell, self.pick);
        }
        for message in said {
            if let Some(hover) = (self.hover)(&message) {
                if still {
                    state.tell(shell, hover, message);
                } else {
                    state.keep(hover, message);
                }
                continue;
            }
            let Some(seen) = (self.pick)(&message).map(Seen::of) else {
                shell.publish(message);
                continue;
            };
            let since = state.held.take().map_or(now, |(_, since)| since);
            if still
                || now.duration_since(since) >= SETTLE_LONG
                || state.last.is_none_or(|last| {
                    seen.matters(&last, self.near) || passed(&self.edges, last.offset, seen.offset)
                })
            {
                state.last = Some(seen);
                shell.publish(message);
            } else {
                state.held = Some((message, since));
            }
        }
        // Still once this long passes without a move.
        if let Some(moved) = state.moved
            && (state.held.is_some() || !state.hovers.is_empty())
        {
            shell.request_redraw_at(moved + SETTLE_WAIT);
        }
    }
}

#[cfg(test)]
mod tests {
    use iced::{
        Event, Length, Point, Settings, Size,
        widget::{Space, mouse_area},
    };
    use iced_test::Simulator;

    use super::*;
    use crate::{
        testing::Message,
        widgets::{Rows, flick::WHEEL_NOTCH, scroll_view},
    };

    const ROW: f32 = 20.0;

    #[test]
    fn a_report_matters_after_a_step_an_end_or_a_new_size() {
        let last = Seen {
            offset: 500.0,
            at_end: false,
            landed: false,
            size: (800.0, 600.0),
            content: (800.0, 4000.0),
        };
        let moved = |offset| Seen { offset, ..last };
        assert!(!moved(500.0 + SETTLE_STEP - 1.0).matters(&last, 0.0));
        assert!(!moved(500.0 - SETTLE_STEP + 1.0).matters(&last, 0.0));
        assert!(moved(500.0 + SETTLE_STEP).matters(&last, 0.0));
        assert!(moved(500.0 - SETTLE_STEP).matters(&last, 0.0));
        assert!(
            Seen {
                at_end: true,
                ..moved(501.0)
            }
            .matters(&last, 0.0)
        );
        assert!(
            Seen {
                landed: true,
                ..moved(501.0)
            }
            .matters(&last, 0.0)
        );
        assert!(
            Seen {
                size: (800.0, 500.0),
                ..last
            }
            .matters(&last, 0.0)
        );
        assert!(
            Seen {
                content: (800.0, 4200.0),
                ..last
            }
            .matters(&last, 0.0)
        );
        // Near the start each move does, on the way in too.
        assert!(moved(501.0).matters(&last, 510.0));
        assert!(moved(499.0).matters(&last, 500.0));
        assert!(!moved(501.0).matters(&last, 81.0));
        assert!(!last.matters(&last, 510.0), "it didn't move");
    }

    /// A list of a hundred rows that say when the pointer is on them.
    fn list<'a>() -> Element<'a, Message> {
        let mut rows = Rows::new(100.0 * ROW);
        for index in 0..100_u64 {
            let row = Space::new().width(Length::Fill).height(Length::Fill);
            rows.push(
                index,
                index as f32 * ROW,
                ROW,
                mouse_area(row)
                    .on_enter(Message::Pointed(index, true))
                    .on_exit(Message::Pointed(index, false)),
            );
        }
        Settle::with(
            scroll_view(rows)
                .on_scroll(Message::Scrolled)
                .width(300)
                .height(400),
            |message| match message {
                Message::Scrolled(viewport) => Some(viewport),
                _ => None,
            },
            |message| match message {
                Message::Pointed(of, entered) => Some(Pointed {
                    of: *of,
                    entered: *entered,
                }),
                _ => None,
            },
            0.0,
        )
        .into()
    }

    fn frame(at: Instant) -> Event {
        Event::Window(window::Event::RedrawRequested(at))
    }

    fn notch() -> Event {
        Event::Mouse(mouse::Event::WheelScrolled {
            delta: mouse::ScrollDelta::Lines { x: 0.0, y: -1.0 },
        })
    }

    /// The offsets reported, and what was said of the pointer.
    fn heard(ui: Simulator<'_, Message>) -> (Vec<f32>, Vec<(u64, bool)>) {
        let (mut offsets, mut pointed) = (Vec::new(), Vec::new());
        for message in ui.into_messages() {
            match message {
                Message::Scrolled(viewport) => offsets.push(viewport.absolute_offset().y),
                Message::Pointed(of, entered) => pointed.push((of, entered)),
                _ => {}
            }
        }
        (offsets, pointed)
    }

    #[test]
    fn a_notch_inside_the_rows_built_reports_once_as_the_list_stops() {
        let mut ui = Simulator::with_size(Settings::default(), Size::new(300.0, 400.0), list());
        ui.point_at(Point::new(150.0, 207.0));
        let start = Instant::now();
        ui.simulate([frame(start), notch()]);
        for at in 1..=40 {
            ui.simulate([frame(start + Duration::from_millis(16 * at))]);
        }
        let (offsets, _) = heard(ui);
        // Where it starts, that it left it, and where it stopped, of the
        // dozen frames it moved on.
        assert!(offsets.len() <= 3, "{offsets:?}");
        let end = *offsets.last().expect("reports");
        assert!((end - WHEEL_NOTCH).abs() < 0.5, "{offsets:?}");
    }

    #[test]
    fn an_edge_is_passed_from_either_side_and_as_its_reached() {
        let edges = [100.0, 250.0];
        assert!(passed(&edges, 90.0, 110.0) && passed(&edges, 110.0, 90.0));
        assert!(passed(&edges, 90.0, 100.0) && passed(&edges, 100.0, 101.0));
        assert!(!passed(&edges, 101.0, 249.0));
        assert!(!passed(&edges, 100.0, 100.0), "it didn't move");
        assert!(!passed(&[], 0.0, 1000.0));
    }

    /// Something that comes into sight at an edge is told as it does, not
    /// once the list stops.
    #[test]
    fn a_notch_over_an_edge_reports_there() {
        let edge = WHEEL_NOTCH / 2.0;
        let list = Settle::at_edges(
            scroll_view(Space::new().width(300).height(2000))
                .on_scroll(Message::Scrolled)
                .width(300)
                .height(400),
            |message| match message {
                Message::Scrolled(viewport) => Some(viewport),
                _ => None,
            },
            vec![edge],
        );
        let mut ui = Simulator::with_size(Settings::default(), Size::new(300.0, 400.0), list);
        ui.point_at(Point::new(150.0, 207.0));
        let start = Instant::now();
        ui.simulate([frame(start), notch()]);
        for at in 1..=40 {
            ui.simulate([frame(start + Duration::from_millis(16 * at))]);
        }
        let (offsets, _) = heard(ui);
        assert!(offsets.len() <= 5, "{offsets:?}");
        let first = offsets.iter().position(|offset| *offset >= edge);
        let first = first.expect("past the edge");
        assert!(
            offsets[first] < WHEEL_NOTCH - 0.5,
            "told on its way past, not at its end: {offsets:?}"
        );
    }

    #[test]
    fn rows_that_pass_under_the_pointer_say_nothing_until_the_list_is_still() {
        let mut ui = Simulator::with_size(Settings::default(), Size::new(300.0, 400.0), list());
        ui.point_at(Point::new(150.0, 207.0));
        let start = Instant::now();
        ui.simulate([frame(start)]);
        ui.simulate([notch(), notch(), notch()]);
        for at in 1..=40 {
            ui.simulate([frame(start + Duration::from_millis(16 * at))]);
        }
        let (offsets, pointed) = heard(ui);
        let end = *offsets.last().expect("reports");
        assert!(end >= 3.0 * WHEEL_NOTCH - 0.5, "{offsets:?}");
        assert_eq!(pointed.len(), 3, "{pointed:?}");
        assert_eq!(pointed[..2], [(10, true), (10, false)]);
        let (on, entered) = pointed[2];
        let top = on as f32 * ROW - end;
        assert!(
            entered && top <= 207.0 && top + ROW >= 207.0,
            "the row now under the pointer: {pointed:?} at {end}"
        );
    }

    #[test]
    fn a_hover_undone_while_the_list_moves_is_dropped() {
        let mut state = SettleState::default();
        let hover = |of, entered| Pointed { of, entered };
        // The next row's coming may be said before the last one's leaving.
        state.keep(hover(1, false), "left 1");
        state.keep(hover(3, true), "on 3");
        state.keep(hover(2, true), "on 2");
        state.keep(hover(3, false), "left 3");
        let kept: Vec<_> = state.hovers.iter().map(|(_, message)| *message).collect();
        assert_eq!(kept, ["left 1", "on 2"]);
        // Back where it was: nothing to tell.
        state.keep(hover(2, false), "left 2");
        state.keep(hover(1, true), "on 1");
        assert!(state.hovers.is_empty());
        // Told already and said again, by its hover bar: it's left still.
        state.told.push(1);
        state.keep(hover(1, true), "on 1");
        state.keep(hover(1, false), "left 1");
        let kept: Vec<_> = state.hovers.iter().map(|(_, message)| *message).collect();
        assert_eq!(kept, ["left 1"]);
    }
}
