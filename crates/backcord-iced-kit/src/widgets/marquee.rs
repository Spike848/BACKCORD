//! A selection box dragged over a list: pressed where nothing under the
//! pointer takes the press (a list's blank space or its margins), it grows
//! with the pointer, drawn see-through in the accent, and says where it is
//! as it changes, once a frame, and once more as it's let go, in the terms of what the list
//! holds (its top left 0, 0, however far it's scrolled). Held near the
//! list's top or bottom edge, or past it, the pointer scrolls the list, the
//! faster the further it goes, and the box keeps its start where it was
//! pressed among the rows, so it reaches rows that weren't in view. It
//! goes on each frame while the button is held, whether the pointer moves
//! or not, off the list and out of the window too, until it's let go.

use iced::{
    Border, Color, Element, Length, Point, Rectangle, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer,
        widget::{Operation, Tree, operation, tree},
    },
};
use std::time::Instant;

use super::{
    At, Hooks, Inner, Renderer, Wrap,
    motion::{next_frame, redraw},
};

/// How far the pointer moves before a press becomes a box.
const SLOP: f32 = 4.0;
/// How close to the list's top or bottom edge the pointer starts it
/// scrolling.
const EDGE: f32 = 36.0;
/// How fast it scrolls, in pixels a second: as the pointer comes onto the
/// edge, and at the most, which it reaches [`EDGE_RAMP`] px past the
/// edge's start (outside the list, as a quick pointer is).
const EDGE_SLOWEST: f32 = 120.0;
const EDGE_FASTEST: f32 = 2400.0;
const EDGE_RAMP: f32 = 160.0;
/// How long the scrolling takes to come up to the speed the pointer asks
/// for, in seconds: it starts and speeds up softly.
const EDGE_EASE: f32 = 0.08;

/// `content` with a selection box over it.
pub struct Marquee<'a, M> {
    content: Element<'a, M, Theme, Renderer>,
    on_change: Box<dyn Fn(Rectangle, bool) -> M + 'a>,
    ink: Color,
    /// A press starts a box even where the list took it (Ctrl held over
    /// rows that pick on a press).
    forced: bool,
    /// A move the list took ends a press even a forced one's box hasn't
    /// started from.
    yielding: bool,
    /// Whether a press may start a box at all; a box already started goes
    /// on until it's let go.
    enabled: bool,
    /// The list is held to its foot, so its scrollable counts its offset
    /// up from there.
    held_down: bool,
    /// Hears where a box starts among what the list holds, once it's one.
    on_start: Option<Box<dyn Fn(Point) -> M + 'a>>,
    /// Where the box's start is now among what the list holds, as the
    /// list's owner keeps it on the row it was pressed on (rows came above
    /// it): over where the press was.
    start: Option<f32>,
}

impl<'a, M> Marquee<'a, M> {
    /// `on_change` hears the box, and whether it was let go of.
    pub fn new(
        content: impl Into<Element<'a, M, Theme, Renderer>>,
        ink: Color,
        on_change: impl Fn(Rectangle, bool) -> M + 'a,
    ) -> Self {
        Self {
            content: content.into(),
            on_change: Box::new(on_change),
            ink,
            forced: false,
            yielding: false,
            enabled: true,
            held_down: false,
            on_start: None,
            start: None,
        }
    }

    /// `on_start` hears where a box starts among what the list holds, as
    /// the press becomes one, before `on_change` hears it.
    #[must_use]
    pub fn on_start(mut self, on_start: impl Fn(Point) -> M + 'a) -> Self {
        self.on_start = Some(Box::new(on_start));
        self
    }

    /// Where the box's start is now among what the list holds, its top
    /// down, when the list's owner keeps it on its row
    /// ([`Marquee::on_start`]): rows that come above move it.
    #[must_use]
    pub fn start(mut self, start: Option<f32>) -> Self {
        self.start = start;
        self
    }

    /// The list it's over is held to its foot (anchored to its bottom).
    #[must_use]
    pub fn held_down(mut self, held_down: bool) -> Self {
        self.held_down = held_down;
        self
    }

    /// Whether a press the list took starts a box too.
    #[must_use]
    pub fn forced(mut self, forced: bool) -> Self {
        self.forced = forced;
        self
    }

    /// Whether a row that takes the pointer's move (one dragged) keeps a
    /// forced press from becoming a box, as it does any other.
    #[must_use]
    pub fn yielding(mut self, yielding: bool) -> Self {
        self.yielding = yielding;
        self
    }

    /// Whether a press may start a box (only with Ctrl held, say), the
    /// list's own drags taking the presses otherwise.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

impl<M> Marquee<'_, M> {
    /// A frame while a box is drawn: near or past the list's top or bottom
    /// edge, the list scrolls on by the time since the last, eased up to
    /// the speed the pointer asks for, and the box with it. Frames go on
    /// while the pointer is there, even at the list's end, where more
    /// rows may come.
    fn edge_frame(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        shell: &mut Shell<'_, M>,
        event: &iced::Event,
        now: Instant,
    ) {
        let height = layout.bounds().height;
        let held = tree.state.downcast_mut::<Held>();
        let (Some(from), true) = (held.from, held.dragging) else {
            return;
        };
        let wanted = edge_speed(held.to.y, height);
        if wanted == 0.0 {
            held.frame = None;
            held.speed = 0.0;
            return;
        }
        let since = held.frame.map_or(1.0 / 60.0, |last| {
            now.saturating_duration_since(last).as_secs_f32().min(0.05)
        });
        held.frame = Some(now);
        held.speed += (wanted - held.speed) * (1.0 - (-since / EDGE_EASE).exp());
        let (to, before, by) = (held.to, held.scrolled, held.speed * since);
        // Where it is then as it says it, in whole pixels, as every
        // event finds it.
        self.scroll(tree, layout, renderer, by);
        let after = self.scroll(tree, layout, renderer, 0.0);
        let held = tree.state.downcast_mut::<Held>();
        held.scrolled = after;
        if after != before {
            held.owed = false;
            shell.publish((self.on_change)(boxed(from, to + after), false));
        }
        next_frame(shell, event);
    }

    /// Says where the box is, if it moved since it last did.
    fn tell(&self, held: &mut Held, from: Point, shell: &mut Shell<'_, M>) {
        if std::mem::take(&mut held.owed) {
            shell.publish((self.on_change)(
                boxed(from, held.to + held.scrolled),
                false,
            ));
        }
    }

    /// How far the list under the box is scrolled, after moving it by `by`
    /// (down positive).
    fn scroll(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        by: f32,
    ) -> Vector {
        let Some(inner) = layout.children().next() else {
            return Vector::ZERO;
        };
        let mut scroll = Scroll {
            by,
            held_down: self.held_down,
            found: None,
        };
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], inner, renderer, &mut scroll);
        scroll.found.unwrap_or(Vector::ZERO)
    }
}

/// Where a press started, among what the list holds, and the pointer
/// since, in the list's view, while one is held.
#[derive(Default)]
struct Held {
    from: Option<Point>,
    to: Point,
    dragging: bool,
    /// The pointer moved it since it last said where it is: said at the next
    /// frame, once however many moves came, as each has the view built.
    owed: bool,
    /// How far the list was scrolled when last looked at.
    scrolled: Vector,
    /// The last frame that scrolled the list from its edge.
    frame: Option<Instant>,
    /// How fast it's scrolling, up negative, in pixels a second.
    speed: f32,
}

/// How fast the pointer at `y` in a view `height` tall scrolls it: up
/// negative, in pixels a second.
fn edge_speed(y: f32, height: f32) -> f32 {
    let edge = EDGE.min(height / 4.0);
    let past = if y < edge {
        y - edge
    } else if y > height - edge {
        y - (height - edge)
    } else {
        return 0.0;
    };
    let reach = (past.abs() / EDGE_RAMP).min(1.0);
    (EDGE_SLOWEST + (EDGE_FASTEST - EDGE_SLOWEST) * reach * reach).copysign(past)
}

/// The first scrollable under the box: how far it's scrolled, and moved by
/// `by` (down positive) first if that isn't nothing.
struct Scroll {
    by: f32,
    held_down: bool,
    found: Option<Vector>,
}

impl Operation for Scroll {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        if self.found.is_none() {
            operate(self);
        }
    }

    fn scrollable(
        &mut self,
        _id: Option<&iced::widget::Id>,
        bounds: Rectangle,
        content: Rectangle,
        translation: Vector,
        state: &mut dyn operation::Scrollable,
    ) {
        if self.found.is_some() {
            return;
        }
        let mut translation = translation;
        if self.by != 0.0 {
            let room = (content.height - bounds.height).max(0.0);
            let to = (translation.y + self.by).clamp(0.0, room);
            let by = to - translation.y;
            if by != 0.0 {
                let y = if self.held_down { -by } else { by };
                state.scroll_by(
                    operation::scrollable::AbsoluteOffset { x: 0.0, y },
                    bounds,
                    content,
                );
                translation.y = to;
            }
        }
        self.found = Some(translation);
    }
}

/// How far out of the list's sides a pointer that carries something still
/// scrolls it.
const EDGE_SIDE: f32 = 28.0;

/// `list`, which scrolls while `on` as the pointer nears its top or bottom
/// edge, at a box's speeds: something in it is being carried.
pub fn edge_scroll<'a, M: 'a>(
    list: impl Into<Element<'a, M, Theme, Renderer>>,
    on: bool,
) -> Element<'a, M, Theme, Renderer> {
    Wrap::new(list, EdgeScroll { on }).into()
}

struct EdgeScroll {
    on: bool,
}

/// How fast it scrolls now, and when it last did.
#[derive(Debug, Default)]
struct EdgeState {
    speed: f32,
    last: Option<Instant>,
}

impl EdgeState {
    /// How far to scroll at `now`, towards the speed `wanted`.
    fn step(&mut self, wanted: f32, now: Instant) -> f32 {
        let since = self.last.map_or(0.0, |last| {
            now.saturating_duration_since(last).as_secs_f32().min(0.05)
        });
        self.last = Some(now);
        self.speed += (wanted - self.speed) * (1.0 - (-since / EDGE_EASE).exp());
        self.speed * since
    }
}

impl<M> Hooks<M> for EdgeScroll {
    type State = EdgeState;

    fn update(
        &mut self,
        state: &mut EdgeState,
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        child.update(shell);
        if !self.on {
            *state = EdgeState::default();
            return;
        }
        let now = redraw(event);
        let moved = matches!(event, iced::Event::Mouse(mouse::Event::CursorMoved { .. }));
        if now.is_none() && !moved {
            return;
        }
        let bounds = at.bounds;
        let wanted = at
            .cursor
            .land()
            .position()
            .filter(|spot| {
                spot.x >= bounds.x - EDGE_SIDE && spot.x <= bounds.x + bounds.width + EDGE_SIDE
            })
            .map_or(0.0, |spot| edge_speed(spot.y - bounds.y, bounds.height));
        let Some(now) = now else {
            // The frame that sets it going.
            if wanted != 0.0 {
                shell.request_redraw();
            }
            return;
        };
        if wanted == 0.0 {
            *state = EdgeState::default();
            return;
        }
        let by = state.step(wanted, now);
        child.operate(&mut Scroll {
            by,
            held_down: false,
            found: None,
        });
        next_frame(shell, event);
    }
}

fn boxed(from: Point, to: Point) -> Rectangle {
    let (x, y) = (from.x.min(to.x), from.y.min(to.y));
    Rectangle::new(
        Point::new(x, y),
        Size::new((from.x - to.x).abs(), (from.y - to.y).abs()),
    )
}

impl<M> Widget<M, Theme, Renderer> for Marquee<'_, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Held>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Held::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let inner = self
            .content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits);
        layout::Node::with_children(inner.size(), vec![inner])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        if let Some(inner) = layout.children().next() {
            self.content
                .as_widget_mut()
                .operate(&mut tree.children[0], inner, renderer, operation);
        }
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &iced::Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let local = |point: Point| Point::new(point.x - bounds.x, point.y - bounds.y);
        // How far the list is scrolled, for a box started or held.
        let scrolled = if tree.state.downcast_ref::<Held>().from.is_some()
            || matches!(
                event,
                iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            ) {
            self.scroll(tree, layout, renderer, 0.0)
        } else {
            Vector::ZERO
        };
        let held = tree.state.downcast_mut::<Held>();
        if held.from.is_some() {
            held.scrolled = scrolled;
        }
        // Rows that came above the box's start move it with them, as its
        // owner says.
        if held.dragging
            && let (Some(from), Some(start)) = (held.from, self.start)
        {
            held.from = Some(Point::new(from.x, start));
        }
        // A box whose release never came (the window lost the focus): the
        // next press or the focus going ends it, so it never sticks to the
        // pointer. The pointer leaving the window doesn't: the button held
        // keeps it, and its release still comes.
        let lost = matches!(
            event,
            iced::Event::Mouse(mouse::Event::ButtonPressed(_))
                | iced::Event::Window(iced::window::Event::Unfocused)
        );
        if lost && let Some(from) = held.from.take() {
            if held.dragging {
                self.tell(held, from, shell);
                shell.publish((self.on_change)(boxed(from, held.to + held.scrolled), true));
            }
            held.dragging = false;
            held.frame = None;
            held.speed = 0.0;
            shell.request_redraw();
        }
        let released = matches!(
            event,
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
        );
        // Let go of a box: it's done, and the list hears the release as
        // taken, so what was under the press neither clicks nor goes on
        // thinking it's held.
        if released && let Some(from) = held.from.take() {
            if held.dragging {
                self.tell(held, from, shell);
                shell.publish((self.on_change)(boxed(from, held.to + held.scrolled), true));
                shell.request_redraw();
                shell.capture_event();
            }
            held.dragging = false;
            held.frame = None;
            held.speed = 0.0;
        }
        // Near or past the top or bottom edge, each frame scrolls the list
        // on, the pointer moving or not, and the box grows over the rows
        // that come. Before the list hears the frame, so it says where it
        // is on this one.
        if let Some(now) = redraw(event) {
            self.edge_frame(tree, layout, renderer, shell, event, now);
            let held = tree.state.downcast_mut::<Held>();
            if let (Some(from), true) = (held.from, held.dragging) {
                self.tell(held, from, shell);
            }
        }
        // While a box is being drawn, the list under it hears nothing of
        // the pointer but the button's release; the window's events it
        // does, so it says where it's scrolled and what it shows moves on.
        let held = tree.state.downcast_mut::<Held>();
        if (!held.dragging || released || matches!(event, iced::Event::Window(_)))
            && let Some(inner) = layout.children().next()
        {
            self.content.as_widget_mut().update(
                &mut tree.children[0],
                event,
                inner,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
        }
        let held = tree.state.downcast_mut::<Held>();
        match event {
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                *held = Held::default();
                if self.enabled
                    && (self.forced || !shell.is_event_captured())
                    && let Some(at) = cursor.position_over(bounds)
                {
                    *held = Held {
                        from: Some(local(at) + scrolled),
                        to: local(at),
                        scrolled,
                        ..Held::default()
                    };
                }
            }
            iced::Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                // Where the pointer is in the space this sees, as the press
                // took it, not the window's: a title bar above moves it.
                // Off the list and out of the window too, while held.
                if let Some(from) = held.from
                    && let Some(position) = cursor.land().position()
                {
                    // The list took the move first (a row dragged): no box.
                    if !held.dragging
                        && shell.is_event_captured()
                        && (!self.forced || self.yielding)
                    {
                        held.from = None;
                        return;
                    }
                    held.to = local(position);
                    let moved = (held.to + held.scrolled) - from;
                    if !held.dragging && moved.x.abs().max(moved.y.abs()) > SLOP {
                        held.dragging = true;
                        if let Some(on_start) = &self.on_start {
                            shell.publish(on_start(from));
                        }
                    }
                    if held.dragging {
                        held.owed = true;
                        // The frame that says it, and those that scroll it
                        // at the edge.
                        shell.request_redraw();
                        shell.capture_event();
                    }
                }
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        if tree.state.downcast_ref::<Held>().dragging {
            return mouse::Interaction::Crosshair;
        }
        layout
            .children()
            .next()
            .map_or(mouse::Interaction::None, |inner| {
                self.content.as_widget().mouse_interaction(
                    &tree.children[0],
                    inner,
                    cursor,
                    viewport,
                    renderer,
                )
            })
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        if let Some(inner) = layout.children().next() {
            self.content.as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                inner,
                cursor,
                viewport,
            );
        }
        let held = tree.state.downcast_ref::<Held>();
        let (Some(from), true) = (held.from, held.dragging) else {
            return;
        };
        let bounds = layout.bounds();
        let from = Point::new(from.x, self.start.unwrap_or(from.y));
        let shown = boxed(from - held.scrolled, held.to) + Vector::new(bounds.x, bounds.y);
        let Some(shown) = shown.intersection(&bounds) else {
            return;
        };
        let ink = self.ink;
        let Some(within) = bounds.intersection(viewport) else {
            return;
        };
        renderer.with_layer(within, |renderer| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: shown,
                    border: Border {
                        color: ink,
                        width: 1.0,
                        radius: 2.0.into(),
                    },
                    ..renderer::Quad::default()
                },
                Color { a: 0.18, ..ink },
            );
        });
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, M, Theme, Renderer>> {
        let inner = layout.children().next()?;
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            inner,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, M: 'a> From<Marquee<'a, M>> for Element<'a, M, Theme, Renderer> {
    fn from(marquee: Marquee<'a, M>) -> Self {
        Element::new(marquee)
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use iced::{
        Event, Length, Point, Rectangle, Settings, Size,
        advanced::mouse,
        widget::{Space, column},
        window,
    };
    use iced_test::Simulator;

    use super::{EDGE, EDGE_FASTEST, EDGE_SLOWEST, Marquee, edge_speed};
    use crate::widgets::smooth::{Floor, held_scroll_view, scroll_view};

    #[derive(Clone, Debug)]
    enum Message {
        Boxed(Rectangle, bool),
        Started(Point),
        /// The list's offset from its foot, as it says it.
        Scrolled(f32),
    }

    /// A marquee over a 400 px list of 4000, in a window its size; a
    /// held-down list starts at its foot.
    fn list_ui(
        held_down: bool,
    ) -> Simulator<'static, Message, iced::Theme, crate::widgets::Renderer> {
        let rows = column![Space::new().height(4000.0)].width(Length::Fill);
        let list: iced::Element<'_, Message, iced::Theme, crate::widgets::Renderer> = if held_down {
            held_scroll_view(rows, &Floor::default())
                .on_scroll(|viewport| Message::Scrolled(viewport.absolute_offset().y))
                .width(300)
                .height(400)
                .into()
        } else {
            scroll_view(rows).width(300).height(400).into()
        };
        let marquee = Marquee::new(list, iced::Color::WHITE, Message::Boxed)
            .on_start(Message::Started)
            .held_down(held_down);
        Simulator::with_size(Settings::default(), Size::new(300.0, 400.0), marquee)
    }

    /// Frames `from..to`, 16 ms apart, with nothing else happening.
    fn frames(
        ui: &mut Simulator<'_, Message, iced::Theme, crate::widgets::Renderer>,
        start: Instant,
        from: u64,
        to: u64,
    ) {
        for frame in from..to {
            ui.simulate([Event::Window(window::Event::RedrawRequested(
                start + Duration::from_millis(16 * frame),
            ))]);
        }
    }

    fn press(ui: &mut Simulator<'_, Message, iced::Theme, crate::widgets::Renderer>, at: Point) {
        ui.point_at(at);
        ui.simulate([Event::Mouse(mouse::Event::ButtonPressed(
            mouse::Button::Left,
        ))]);
    }

    fn move_to(ui: &mut Simulator<'_, Message, iced::Theme, crate::widgets::Renderer>, to: Point) {
        ui.point_at(to);
        ui.simulate([Event::Mouse(mouse::Event::CursorMoved { position: to })]);
    }

    fn release(ui: &mut Simulator<'_, Message, iced::Theme, crate::widgets::Renderer>) {
        ui.simulate([Event::Mouse(mouse::Event::ButtonReleased(
            mouse::Button::Left,
        ))]);
    }

    /// The boxes said, with whether each was let go of.
    fn boxes(messages: &[Message]) -> Vec<(Rectangle, bool)> {
        messages
            .iter()
            .filter_map(|message| match message {
                Message::Boxed(area, done) => Some((*area, *done)),
                _ => None,
            })
            .collect()
    }

    /// A press at `from` on the list, the pointer held at `edge` for a
    /// second, and let go: the boxes it said, the last the one let go of.
    fn drag(held_down: bool, from: f32, edge: f32) -> Vec<Rectangle> {
        let mut ui = list_ui(held_down);
        press(&mut ui, Point::new(150.0, from));
        move_to(&mut ui, Point::new(150.0, edge));
        frames(&mut ui, Instant::now(), 1, 61);
        release(&mut ui);
        let messages: Vec<Message> = ui.into_messages().collect();
        let boxes = boxes(&messages);
        assert!(
            boxes.last().is_some_and(|(_, done)| *done),
            "let go of last"
        );
        boxes.into_iter().map(|(area, _)| area).collect()
    }

    #[test]
    fn a_box_held_at_the_lists_foot_scrolls_it_and_reaches_rows_below() {
        let boxes = drag(false, 100.0, 398.0);
        let (first, last) = (boxes[0], boxes[boxes.len() - 1]);
        // Its start stays on the row pressed, however far the list went.
        assert!((last.y - 100.0).abs() < 0.5, "{first:?} then {last:?}");
        assert!(
            last.y + last.height > 400.0 + 100.0,
            "rows below reached: {last:?}"
        );
        let bottoms: Vec<f32> = boxes.iter().map(|area| area.y + area.height).collect();
        assert!(
            bottoms.windows(2).all(|pair| pair[1] >= pair[0]),
            "{bottoms:?}"
        );
    }

    #[test]
    fn a_box_held_at_a_held_down_lists_top_scrolls_it_up() {
        // The list shows its last 400 px: rows 3600 to 4000.
        let boxes = drag(true, 300.0, 2.0);
        let (first, last) = (boxes[0], boxes[boxes.len() - 1]);
        let pressed = 3600.0 + 300.0;
        assert!(
            (last.y + last.height - pressed).abs() < 0.5,
            "{first:?} then {last:?}"
        );
        assert!(last.y < 3600.0 - 100.0, "rows above reached: {last:?}");
        let tops: Vec<f32> = boxes.iter().map(|area| area.y).collect();
        assert!(tops.windows(2).all(|pair| pair[1] <= pair[0]), "{tops:?}");
    }

    #[test]
    fn a_box_away_from_the_edges_leaves_the_list_where_it_is() {
        let boxes = drag(false, 100.0, 200.0);
        assert_eq!(boxes.len(), 2, "one move and the release: {boxes:?}");
        assert_eq!(
            boxes[1],
            Rectangle::new(Point::new(150.0, 100.0), Size::new(0.0, 100.0))
        );
    }

    /// A pointer flung past the list's top and out of the window, then
    /// still: the list scrolls on each frame with no more moves, says
    /// where it's scrolled as it goes, and stops when the button lifts.
    #[test]
    fn a_box_flung_out_of_the_window_scrolls_on_until_let_go() {
        let mut ui = list_ui(true);
        press(&mut ui, Point::new(150.0, 300.0));
        move_to(&mut ui, Point::new(150.0, 250.0));
        // Out of the window above it: its last move, then it leaves.
        move_to(&mut ui, Point::new(150.0, -300.0));
        ui.simulate([Event::Mouse(mouse::Event::CursorLeft)]);
        let start = Instant::now();
        frames(&mut ui, start, 1, 61);
        release(&mut ui);
        frames(&mut ui, start, 61, 91);
        let messages: Vec<Message> = ui.into_messages().collect();
        assert!(
            messages.iter().any(
                |message| matches!(message, Message::Started(at) if (at.y - 3900.0).abs() < 0.5)
            ),
            "its start said: {messages:?}"
        );
        let boxes = boxes(&messages);
        let let_go = boxes.iter().position(|(_, done)| *done).expect("let go of");
        assert_eq!(let_go, boxes.len() - 1, "nothing after the release");
        let tops: Vec<f32> = boxes.iter().map(|(area, _)| area.y).collect();
        // A second of frames at the fastest, less its easing in.
        assert!(tops[let_go] < 3600.0 - 1500.0, "{tops:?}");
        assert!(tops.windows(2).all(|pair| pair[1] <= pair[0]), "{tops:?}");
        // The list said it was scrolled up, frame by frame as it went
        // (not only on the pointer's moves), and nothing once let go.
        let said: Vec<(usize, f32)> = messages
            .iter()
            .enumerate()
            .filter_map(|(index, message)| match message {
                Message::Scrolled(offset) => Some((index, *offset)),
                _ => None,
            })
            .collect();
        let after = messages
            .iter()
            .position(|message| matches!(message, Message::Boxed(_, true)))
            .expect("let go of");
        let before: Vec<f32> = said
            .iter()
            .filter(|(index, _)| *index < after)
            .map(|(_, offset)| *offset)
            .collect();
        assert!(before.len() > 30, "said each frame: {before:?}");
        assert!(
            before.last().is_some_and(|offset| *offset > 1500.0),
            "{before:?}"
        );
        let last = *before.last().expect("said");
        assert!(
            said.iter()
                .filter(|(index, _)| *index > after)
                .all(|(_, offset)| (*offset - last).abs() < 0.5),
            "still once let go: {said:?}"
        );
    }

    /// However many moves the pointer makes between two frames, the box says
    /// where it is once a frame, and what's still unsaid as it's let go: each
    /// message has the whole view built.
    #[test]
    fn a_box_says_where_it_is_once_a_frame() {
        let mut ui = list_ui(false);
        press(&mut ui, Point::new(150.0, 100.0));
        let start = Instant::now();
        for frame in 0..4_u16 {
            for step in 1..=8 {
                let y = 110.0 + f32::from(frame * 8 + step);
                move_to(&mut ui, Point::new(150.0, y));
            }
            frames(&mut ui, start, u64::from(frame), u64::from(frame) + 1);
        }
        // A frame with no move says nothing.
        frames(&mut ui, start, 4, 5);
        move_to(&mut ui, Point::new(150.0, 160.0));
        release(&mut ui);
        let messages: Vec<Message> = ui.into_messages().collect();
        let said: Vec<(f32, bool)> = boxes(&messages)
            .into_iter()
            .map(|(area, done)| (area.height, done))
            .collect();
        assert_eq!(
            said,
            [
                (18.0, false),
                (26.0, false),
                (34.0, false),
                (42.0, false),
                (60.0, false),
                (60.0, true),
            ]
        );
    }

    /// A press whose release never came, the window having lost the focus
    /// before the pointer moved: moving it later draws no box.
    #[test]
    fn a_press_the_window_lost_starts_no_box() {
        let mut ui = list_ui(false);
        press(&mut ui, Point::new(150.0, 100.0));
        ui.simulate([Event::Window(window::Event::Unfocused)]);
        move_to(&mut ui, Point::new(150.0, 200.0));
        assert_eq!(ui.into_messages().count(), 0);
    }

    /// Its owner moved the row the box started on (rows came above it):
    /// the box starts where the owner says.
    #[test]
    fn a_box_starts_where_its_owner_keeps_its_row() {
        let rows = column![Space::new().height(4000.0)].width(Length::Fill);
        let list = held_scroll_view(rows, &Floor::default())
            .width(300)
            .height(400);
        let marquee = Marquee::new(list, iced::Color::WHITE, Message::Boxed)
            .held_down(true)
            .start(Some(3000.0));
        let mut ui = Simulator::with_size(Settings::default(), Size::new(300.0, 400.0), marquee);
        press(&mut ui, Point::new(150.0, 300.0));
        move_to(&mut ui, Point::new(150.0, 200.0));
        move_to(&mut ui, Point::new(150.0, 100.0));
        release(&mut ui);
        let messages: Vec<Message> = ui.into_messages().collect();
        let boxes = boxes(&messages);
        let (last, done) = boxes[boxes.len() - 1];
        assert!(done);
        // From the pointer, 3700 among the rows, down to the start kept.
        assert_eq!(
            last,
            Rectangle::new(Point::new(150.0, 3000.0), Size::new(0.0, 700.0)),
            "{boxes:?}"
        );
    }

    /// What's carried to a list's edge sets it scrolling though nothing
    /// else is drawn.
    #[test]
    fn a_move_to_the_edge_asks_for_the_frame_that_scrolls() {
        let asks = |on| {
            let list = Space::new().width(200).height(400);
            let list: iced::Element<'_, Message> = super::edge_scroll(list, on);
            let way = [200.0, 398.0, 200.0].map(|y| Some(Point::new(50.0, y)));
            crate::testing::moves(list, Size::new(200.0, 400.0), &way)
        };
        assert_eq!(asks(true), [false, true, false]);
        assert_eq!(asks(false), [false; 3], "nothing is carried");
    }

    #[test]
    fn the_edge_scrolls_faster_the_further_out_up_to_a_cap() {
        assert_eq!(edge_speed(200.0, 400.0), 0.0, "away from the edges");
        let near = edge_speed(EDGE - 1.0, 400.0);
        assert!(near < 0.0 && near > -EDGE_SLOWEST - 50.0, "{near}");
        assert!(edge_speed(-50.0, 400.0) < near, "further out, faster");
        assert_eq!(edge_speed(-5000.0, 400.0), -EDGE_FASTEST);
        assert_eq!(edge_speed(5400.0, 400.0), EDGE_FASTEST);
        assert!(
            edge_speed(400.0 - EDGE + 1.0, 400.0) > 0.0,
            "down at the foot"
        );
    }
}
