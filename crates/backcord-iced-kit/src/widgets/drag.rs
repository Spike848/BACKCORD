//! What's pressed and dragged: a bar to move through something playing
//! ([`Scrub`]), an edge that resizes ([`Splitter`]), and a row dragging
//! moves ([`Drags`]).
//!
//! What follows the pointer says where it is once a frame, at the redraw
//! that then shows it, however many moves a quick mouse makes between two
//! (a thousand a second): each message has the view built and laid out.

use std::time::Duration;

use iced::{
    Color, Element, Length, Point, Rectangle, Size, Theme,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse, renderer,
        widget::{Tree, tree},
    },
};

use super::{At, Hooks, Inner, Renderer, Wrap, moved_to};

/// Whether `event` is the window's redraw.
fn is_redraw(event: &iced::Event) -> bool {
    matches!(
        event,
        iced::Event::Window(iced::window::Event::RedrawRequested(_))
    )
}

/// Whether `event` ends what the left button holds: its going up, or the
/// window losing the focus, as the release may then go to another window.
fn is_release(event: &iced::Event) -> bool {
    matches!(
        event,
        iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | iced::Event::Window(iced::window::Event::Unfocused)
    )
}

/// Its child, across which a press says where it was pressed (from 0 at
/// its left to 1 at its right) with `seek`, and so does the pointer while
/// it's held; letting go says `released`: a voice message's waveform.
pub struct Scrub<'a, M> {
    seek: Box<dyn Fn(f32) -> M + 'a>,
    released: Option<M>,
}

impl<'a, M: Clone> Scrub<'a, M> {
    pub fn new(
        child: impl Into<Element<'a, M>>,
        seek: impl Fn(f32) -> M + 'a,
    ) -> Wrap<'a, Self, M> {
        Wrap::new(
            child,
            Self {
                seek: Box::new(seek),
                released: None,
            },
        )
    }
}

impl<M: Clone> Wrap<'_, Scrub<'_, M>, M> {
    pub fn released(mut self, released: M) -> Self {
        self.hooks.released = Some(released);
        self
    }
}

/// Whether the button went down on it and is still down, and where.
#[derive(Default)]
pub struct ScrubState {
    held: bool,
    /// Where along it the pointer took it last, so a move that stays there
    /// says nothing.
    at: f32,
    /// It isn't said yet.
    owed: bool,
}

impl<M: Clone> Hooks<M> for Scrub<'_, M> {
    type State = ScrubState;

    fn update(
        &mut self,
        state: &mut ScrubState,
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        child.update(shell);
        let bounds = at.bounds;
        let along = |x: f32| ((x - bounds.x) / bounds.width.max(1.0)).clamp(0.0, 1.0);
        if state.held
            && let Some(position) = moved_to(event, at.cursor)
            && along(position.x) != state.at
        {
            state.at = along(position.x);
            state.owed = true;
            shell.request_redraw();
        }
        if (is_redraw(event) || is_release(event)) && std::mem::take(&mut state.owed) {
            shell.publish((self.seek)(state.at));
        }
        match event {
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let Some(position) = at.cursor.position_over(bounds) {
                    state.held = true;
                    state.owed = false;
                    state.at = along(position.x);
                    shell.publish((self.seek)(state.at));
                    shell.capture_event();
                }
            }
            _ if state.held && is_release(event) => {
                state.held = false;
                if let Some(released) = &self.released {
                    shell.publish(released.clone());
                }
            }
            _ => {}
        }
    }

    fn interaction(&self, _: &ScrubState, at: At, _: mouse::Interaction) -> mouse::Interaction {
        if at.cursor.is_over(at.bounds) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }
}

// ---------------------------------------------------------------------------
// A picture dragged within its frame

/// Its child, which the pointer drags: with the button down each frame says
/// how far it went since the last, as fractions of the child's width and
/// height, with `dragged`: Emoji Studio's picture in its square.
pub struct Pan<'a, M> {
    dragged: Box<dyn Fn(f32, f32) -> M + 'a>,
}

impl<'a, M: Clone> Pan<'a, M> {
    pub fn new(
        child: impl Into<Element<'a, M>>,
        dragged: impl Fn(f32, f32) -> M + 'a,
    ) -> Wrap<'a, Self, M> {
        Wrap::new(
            child,
            Self {
                dragged: Box::new(dragged),
            },
        )
    }
}

/// Where the pointer was as last said and where it is, while the button is
/// down on it.
#[derive(Default)]
pub struct PanState {
    from: Option<Point>,
    to: Point,
}

impl<M: Clone> Hooks<M> for Pan<'_, M> {
    type State = PanState;

    fn update(
        &mut self,
        state: &mut PanState,
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        child.update(shell);
        let bounds = at.bounds;
        if state.from.is_some()
            && let Some(position) = moved_to(event, at.cursor)
        {
            state.to = position;
            shell.request_redraw();
        }
        if let Some(from) = state.from
            && (is_redraw(event) || is_release(event))
        {
            let by = state.to - from;
            if by.x != 0.0 || by.y != 0.0 {
                state.from = Some(state.to);
                shell.publish((self.dragged)(
                    by.x / bounds.width.max(1.0),
                    by.y / bounds.height.max(1.0),
                ));
            }
        }
        match event {
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let Some(position) = at.cursor.position_over(bounds) {
                    (state.from, state.to) = (Some(position), position);
                    shell.capture_event();
                }
            }
            _ if is_release(event) => state.from = None,
            _ => {}
        }
    }

    fn interaction(&self, state: &PanState, at: At, _: mouse::Interaction) -> mouse::Interaction {
        if state.from.is_some() {
            mouse::Interaction::Grabbing
        } else if at.cursor.is_over(at.bounds) {
            mouse::Interaction::Grab
        } else {
            mouse::Interaction::default()
        }
    }
}

// ---------------------------------------------------------------------------
// An edge dragged to resize

/// The edge between two panels, which a drag moves: 2 px wide, drawn as a
/// line of `edge` down its first, it takes the pointer `REACH` px either
/// side, and fills both under the pointer (`lit`, or `held` while dragged), says how far the
/// pointer has moved since the press with `dragged`, `released` as it's
/// let go, and `reset` on a double click: the thread beside's. Between a panel
/// and one under it ([`Splitter::across`]) it's the same lying down, and
/// says how far down the pointer has moved.
pub struct Splitter<'a, M> {
    edge: Color,
    lit: Color,
    held: Color,
    dragged: Box<dyn Fn(f32) -> M + 'a>,
    released: M,
    reset: M,
    across: bool,
}

/// How far either side of the edge it takes the pointer.
const REACH: f32 = 3.0;
/// Its width: the edge's line and the lit line's.
const EDGE: f32 = 2.0;
/// The most time between a double click's clicks.
const DOUBLE_CLICK: Duration = Duration::from_millis(400);

#[derive(Default)]
struct SplitterState {
    /// Where the button went down, while it's held.
    from: Option<f32>,
    /// How far the pointer has moved it, while that isn't said yet.
    owed: Option<f32>,
    pointed: bool,
    last_click: Option<std::time::Instant>,
}

impl<'a, M: Clone> Splitter<'a, M> {
    pub fn new(
        edge: Color,
        lit: Color,
        held: Color,
        dragged: impl Fn(f32) -> M + 'a,
        released: M,
        reset: M,
    ) -> Self {
        Self {
            edge,
            lit,
            held,
            dragged: Box::new(dragged),
            released,
            reset,
            across: false,
        }
    }

    /// Lying between a panel and the one under it, if `across`.
    pub fn across(mut self, across: bool) -> Self {
        self.across = across;
        self
    }

    fn reach(&self, bounds: Rectangle) -> Rectangle {
        if self.across {
            Rectangle {
                y: bounds.y - REACH,
                height: bounds.height + 2.0 * REACH,
                ..bounds
            }
        } else {
            Rectangle {
                x: bounds.x - REACH,
                width: bounds.width + 2.0 * REACH,
                ..bounds
            }
        }
    }

    /// Where `position` is along the way it moves.
    fn along(&self, position: Point) -> f32 {
        if self.across { position.y } else { position.x }
    }
}

impl<M: Clone> Widget<M, Theme, Renderer> for Splitter<'_, M> {
    fn size(&self) -> Size<Length> {
        if self.across {
            Size::new(Length::Fill, Length::Fixed(EDGE))
        } else {
            Size::new(Length::Fixed(EDGE), Length::Fill)
        }
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<SplitterState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(SplitterState::default())
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        let (width, height) = if self.across {
            (Length::Fill, Length::Fixed(EDGE))
        } else {
            (Length::Fixed(EDGE), Length::Fill)
        };
        layout::Node::new(limits.resolve(width, height, Size::ZERO))
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &iced::Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<SplitterState>();
        let reach = self.reach(layout.bounds());
        // A drag whose release never came (the window lost the focus, or
        // it was let go outside it): the focus going or the next press
        // ends it, so the pane stops following the pointer.
        let lost = matches!(
            event,
            iced::Event::Mouse(mouse::Event::ButtonPressed(_))
                | iced::Event::Window(iced::window::Event::Unfocused)
        );
        if (lost || is_redraw(event) || is_release(event))
            && let Some(by) = state.owed.take()
        {
            shell.publish((self.dragged)(by));
        }
        if lost && state.from.take().is_some() {
            shell.publish(self.released.clone());
            shell.request_redraw();
        }
        match event {
            iced::Event::Mouse(mouse::Event::CursorMoved { .. } | mouse::Event::CursorLeft) => {
                // Under something that covers it, or with the pointer out
                // of the window, it isn't lit.
                let pointed = cursor.is_over(reach);
                if pointed != state.pointed {
                    state.pointed = pointed;
                    shell.request_redraw();
                }
                if let (Some(from), Some(position)) = (state.from, moved_to(event, cursor)) {
                    state.owed = Some(self.along(position) - from);
                    shell.request_redraw();
                }
            }
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let Some(at) = cursor.position_over(reach) else {
                    return;
                };
                let now = std::time::Instant::now();
                if state
                    .last_click
                    .is_some_and(|last| now.duration_since(last) < DOUBLE_CLICK)
                {
                    state.last_click = None;
                    shell.publish(self.reset.clone());
                } else {
                    state.last_click = Some(now);
                    state.from = Some(self.along(at));
                }
                shell.capture_event();
                shell.request_redraw();
            }
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                if state.from.take().is_some() =>
            {
                shell.publish(self.released.clone());
                shell.request_redraw();
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        let state = tree.state.downcast_ref::<SplitterState>();
        if state.from.is_some() || cursor.is_over(self.reach(layout.bounds())) {
            if self.across {
                mouse::Interaction::ResizingVertically
            } else {
                mouse::Interaction::ResizingHorizontally
            }
        } else {
            mouse::Interaction::None
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        let state = tree.state.downcast_ref::<SplitterState>();
        let bounds = layout.bounds();
        let held = state.from.is_some();
        let (ink, width) = if held {
            (self.held, EDGE)
        } else if state.pointed {
            (self.lit, EDGE)
        } else {
            (self.edge, 1.0)
        };
        renderer.fill_quad(
            renderer::Quad {
                bounds: if self.across {
                    Rectangle {
                        height: width,
                        ..bounds
                    }
                } else {
                    Rectangle { width, ..bounds }
                },
                ..Default::default()
            },
            ink,
        );
    }
}

impl<'a, M: Clone + 'a> From<Splitter<'a, M>> for Element<'a, M> {
    fn from(splitter: Splitter<'a, M>) -> Self {
        Element::new(splitter)
    }
}

// ---------------------------------------------------------------------------
// A row that dragging moves

/// How far the pointer goes with the button down before a press becomes a
/// drag.
const DRAG_START: f32 = 4.0;

/// Its child, which a press and a move of [`DRAG_START`] px any way
/// starts dragging (`drag`, with how far down the row it was pressed),
/// and a press let go on it without a drag clicks (`click`): a channel's
/// or a category's row in the sidebar. While a drag is on (`tracking`), it
/// says when the pointer comes onto it and leaves (`over`), and a release
/// on it clicks nothing; the drag itself
/// follows the pointer through the window's events, not through it.
pub struct Drags<'a, M> {
    click: Option<M>,
    drag: Option<Box<dyn Fn(f32) -> M + 'a>>,
    over: Option<Box<dyn Fn(bool) -> M + 'a>>,
    /// Sent as the button goes up after a drag started on it: the drag's
    /// end even when the window's own watch on the button isn't on yet.
    dropped: Option<M>,
    tracking: bool,
    head: Option<f32>,
}

impl<'a, M: Clone> Drags<'a, M> {
    pub fn new(child: impl Into<Element<'a, M>>) -> Wrap<'a, Self, M> {
        Wrap::new(
            child,
            Self {
                click: None,
                drag: None,
                over: None,
                dropped: None,
                tracking: false,
                head: None,
            },
        )
    }
}

impl<'a, M: Clone> Wrap<'a, Drags<'a, M>, M> {
    /// Only a press on its top `height` px clicks or drags: a voice
    /// channel's own row, not who is listed under it.
    pub fn head(mut self, height: f32) -> Self {
        self.hooks.head = Some(height);
        self
    }

    pub fn click(mut self, click: M) -> Self {
        self.hooks.click = Some(click);
        self
    }

    pub fn drag(mut self, drag: impl Fn(f32) -> M + 'a) -> Self {
        self.hooks.drag = Some(Box::new(drag));
        self
    }

    /// What letting go after a drag sends.
    pub fn dropped(mut self, dropped: M) -> Self {
        self.hooks.dropped = Some(dropped);
        self
    }

    /// A drag it doesn't follow itself is on: it takes no click.
    pub fn busy(mut self, busy: bool) -> Self {
        self.hooks.tracking = busy;
        self
    }

    pub fn tracking(mut self, tracking: bool, over: impl Fn(bool) -> M + 'a) -> Self {
        self.hooks.tracking = tracking;
        self.hooks.over = Some(Box::new(over));
        self
    }
}

#[derive(Default)]
pub struct DragsState {
    /// Where the button went down on it, while it's down.
    pressed: Option<Point>,
    /// The press moved far enough to be a drag.
    moved: bool,
    /// The pointer is over it while a drag is on.
    over: bool,
}

impl<M: Clone> Hooks<M> for Drags<'_, M> {
    type State = DragsState;

    fn update(
        &mut self,
        state: &mut DragsState,
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        let bounds = at.bounds;
        let released = matches!(
            event,
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
        );
        // A drag's end isn't the child's: a button under it would click.
        if !(released && self.tracking) {
            child.update(shell);
        }
        if let (Some(from), Some(position), Some(drag)) =
            (state.pressed, moved_to(event, at.cursor), &self.drag)
            && !state.moved
            // Any way, as a selection box over the list counts it: a press
            // moved sideways first is the row's drag, not a box's start.
            && (position.x - from.x).abs().max((position.y - from.y).abs()) > DRAG_START
        {
            state.moved = true;
            shell.publish(drag(from.y - bounds.y));
            // The move is the drag's: a selection box over the list
            // doesn't start from it too.
            shell.capture_event();
        }
        match event {
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                // Not a press a button inside took.
                let head = Rectangle {
                    height: self.head.unwrap_or(bounds.height),
                    ..bounds
                };
                state.pressed = at
                    .cursor
                    .position_over(head)
                    .filter(|_| !shell.is_event_captured());
                state.moved = false;
            }
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                let pressed = state.pressed.take();
                if pressed.is_some()
                    && state.moved
                    && let Some(dropped) = &self.dropped
                {
                    shell.publish(dropped.clone());
                }
                if pressed.is_some()
                    && !state.moved
                    && !self.tracking
                    && !shell.is_event_captured()
                    && at.cursor.is_over(bounds)
                    && let Some(click) = &self.click
                {
                    shell.publish(click.clone());
                    shell.capture_event();
                }
                state.moved = false;
            }
            // The release may go to another window: the press starts no drag
            // once the pointer is back. One started is its owner's to end.
            iced::Event::Window(iced::window::Event::Unfocused) if !state.moved => {
                state.pressed = None;
            }
            _ => {}
        }
        // Over it while a drag is on; checked on each frame too, as the
        // list scrolling under a still pointer moves it.
        let over = self.tracking && at.cursor.is_over(bounds);
        if over != state.over {
            state.over = over;
            if let Some(on) = &self.over {
                shell.publish(on(over));
            }
        }
    }

    fn interaction(&self, _: &DragsState, at: At, child: mouse::Interaction) -> mouse::Interaction {
        if self.tracking {
            mouse::Interaction::Grabbing
        } else if child == mouse::Interaction::default() && at.cursor.is_over(at.bounds) {
            mouse::Interaction::Pointer
        } else {
            child
        }
    }

    /// No card beside a row while one is dragged.
    fn overlays(&self) -> bool {
        !self.tracking
    }
}

#[cfg(test)]
mod tests {
    use iced::widget::Space;
    use iced_test::Simulator;

    use super::*;

    #[derive(Clone, Debug, PartialEq)]
    enum Said {
        At(f32),
        By(f32, f32),
        Done,
    }

    /// `dragged` in a window 100 px square, pressed at `from` and moved
    /// down and right: three frames of eight moves of a pixel, one with
    /// none, then three moves and let go. What it says.
    fn drag(dragged: Element<'_, Said>, from: Point) -> Vec<Said> {
        let mut ui =
            Simulator::with_size(iced::Settings::default(), Size::new(100.0, 100.0), dragged);
        let frame = || {
            iced::Event::Window(iced::window::Event::RedrawRequested(
                std::time::Instant::now(),
            ))
        };
        ui.point_at(from);
        ui.simulate([iced::Event::Mouse(mouse::Event::ButtonPressed(
            mouse::Button::Left,
        ))]);
        let mut to = from;
        for moves in [8, 8, 8, 0, 3] {
            for _ in 0..moves {
                to = Point::new(to.x + 1.0, to.y + 1.0);
                ui.point_at(to);
                ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved {
                    position: to,
                })]);
            }
            if moves != 3 {
                ui.simulate([frame()]);
            }
        }
        ui.simulate([iced::Event::Mouse(mouse::Event::ButtonReleased(
            mouse::Button::Left,
        ))]);
        ui.simulate([frame()]);
        ui.into_messages().collect()
    }

    fn room() -> Space {
        Space::new().width(100).height(100)
    }

    #[test]
    fn a_scrub_seeks_once_a_frame_and_to_where_its_let_go() {
        let scrub = Scrub::new(room(), Said::At).released(Said::Done);
        let said = drag(scrub.into(), Point::new(0.0, 0.0));
        assert_eq!(
            said,
            [
                Said::At(0.0),
                Said::At(0.08),
                Said::At(0.16),
                Said::At(0.24),
                Said::At(0.27),
                Said::Done,
            ]
        );
    }

    #[test]
    fn a_picture_dragged_says_once_a_frame_all_it_moved() {
        let said = drag(Pan::new(room(), Said::By).into(), Point::new(0.0, 0.0));
        assert_eq!(
            said,
            [
                Said::By(0.08, 0.08),
                Said::By(0.08, 0.08),
                Said::By(0.08, 0.08),
                Said::By(0.03, 0.03),
            ]
        );
    }

    /// `dragged` pressed, the pointer moved `before` the window loses the
    /// focus, and moved on once it's back, the release never told. What it
    /// says.
    fn left(dragged: Element<'_, Said>, before: Option<Point>) -> Vec<Said> {
        let mut ui =
            Simulator::with_size(iced::Settings::default(), Size::new(100.0, 100.0), dragged);
        ui.point_at(Point::new(10.0, 10.0));
        ui.simulate([iced::Event::Mouse(mouse::Event::ButtonPressed(
            mouse::Button::Left,
        ))]);
        if let Some(position) = before {
            ui.point_at(position);
            ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved { position })]);
        }
        ui.simulate([iced::Event::Window(iced::window::Event::Unfocused)]);
        let position = Point::new(80.0, 80.0);
        ui.point_at(position);
        ui.simulate([
            iced::Event::Mouse(mouse::Event::CursorMoved { position }),
            iced::Event::Window(iced::window::Event::RedrawRequested(
                std::time::Instant::now(),
            )),
        ]);
        ui.into_messages().collect()
    }

    #[test]
    fn what_was_held_as_the_window_lost_the_focus_is_let_go() {
        let scrub = || Scrub::new(room(), Said::At).released(Said::Done);
        assert_eq!(left(scrub().into(), None), [Said::At(0.1), Said::Done]);
        let moved = Some(Point::new(50.0, 50.0));
        assert_eq!(
            left(scrub().into(), moved),
            [Said::At(0.1), Said::At(0.5), Said::Done]
        );
        let pan = Pan::new(room(), Said::By);
        assert!(left(pan.into(), None).is_empty());
    }

    #[test]
    fn a_row_pressed_as_the_window_lost_the_focus_starts_no_drag() {
        let row = || Drags::new(room()).drag(Said::At).dropped(Said::Done);
        assert!(left(row().into(), None).is_empty());
        // One started says so once, and leaves its end to its owner.
        let moved = Some(Point::new(50.0, 50.0));
        assert_eq!(left(row().into(), moved), [Said::At(10.0)]);
    }

    #[test]
    fn an_edge_lying_down_is_dragged_up_and_down_alone() {
        let clear = Color::TRANSPARENT;
        let edge = || Splitter::new(clear, clear, clear, Said::At, Said::Done, Said::Done);
        let whole = Rectangle::new(Point::new(0.0, 50.0), Size::new(100.0, EDGE));
        let lying = edge().across(true);
        assert_eq!(lying.along(Point::new(7.0, 9.0)), 9.0);
        assert_eq!(edge().along(Point::new(7.0, 9.0)), 7.0);
        let reach = lying.reach(whole);
        assert_eq!((reach.y, reach.height), (50.0 - REACH, EDGE + 2.0 * REACH));
        assert_eq!((reach.x, reach.width), (0.0, 100.0));
    }

    #[test]
    fn an_edge_dragged_resizes_once_a_frame_and_as_its_let_go() {
        let clear = Color::TRANSPARENT;
        let edge = Splitter::new(clear, clear, clear, Said::At, Said::Done, Said::Done);
        let said = drag(edge.into(), Point::new(1.0, 0.0));
        assert_eq!(
            said,
            [
                Said::At(8.0),
                Said::At(16.0),
                Said::At(24.0),
                Said::At(27.0),
                Said::Done,
            ]
        );
    }
}
