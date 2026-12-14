//! A selection box dragged over a list: pressed where nothing under the
//! pointer takes the press (a list's blank space or its margins), it grows
//! with the pointer, drawn see-through in the accent, and says where it is
//! as it changes and once more as it's let go, in the terms of what the list
//! holds (its top left 0, 0, however far it's scrolled). Held near the
//! list's top or bottom edge, or past it, the pointer scrolls the list, the
//! faster the further it goes, and the box keeps its start where it was
//! pressed among the rows, so it reaches rows that weren't in view.

use iced::{
    Border, Color, Element, Length, Point, Rectangle, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer,
        widget::{Operation, Tree, operation, tree},
    },
    window,
};
use std::time::Instant;

use super::Renderer;

/// How far the pointer moves before a press becomes a box.
const SLOP: f32 = 4.0;
/// How close to the list's top or bottom edge the pointer starts it
/// scrolling.
const EDGE: f32 = 36.0;
/// How fast it scrolls, in pixels a second for each pixel the pointer is
/// past the start of the edge, and at the most.
const EDGE_SPEED: f32 = 14.0;
const EDGE_FASTEST: f32 = 3000.0;

/// `content` with a selection box over it.
pub struct Marquee<'a, M> {
    content: Element<'a, M, Theme, Renderer>,
    on_change: Box<dyn Fn(Rectangle, bool) -> M + 'a>,
    ink: Color,
    /// A press starts a box even where the list took it (Ctrl held over
    /// rows that pick on a press).
    forced: bool,
    /// Whether a press may start a box at all; a box already started goes
    /// on until it's let go.
    enabled: bool,
    /// The list is held to its foot, so its scrollable counts its offset
    /// up from there.
    held_down: bool,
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
            enabled: true,
            held_down: false,
        }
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

    /// Whether a press may start a box (only with Ctrl held, say), the
    /// list's own drags taking the presses otherwise.
    #[must_use]
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

impl<M> Marquee<'_, M> {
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
    /// How far the list was scrolled when last looked at.
    scrolled: Vector,
    /// The last frame that scrolled the list from its edge.
    frame: Option<Instant>,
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
    (past * EDGE_SPEED).clamp(-EDGE_FASTEST, EDGE_FASTEST)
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
        // A box whose release never came (let go outside the window, or
        // the window lost the focus): the next press or the focus going
        // ends it, so it never sticks to the pointer.
        let lost = matches!(
            event,
            iced::Event::Mouse(mouse::Event::ButtonPressed(_))
                | iced::Event::Window(iced::window::Event::Unfocused)
                | iced::Event::Mouse(mouse::Event::CursorLeft)
        );
        if held.dragging && lost {
            if let Some(from) = held.from.take() {
                shell.publish((self.on_change)(boxed(from, held.to + held.scrolled), true));
            }
            held.dragging = false;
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
                shell.publish((self.on_change)(boxed(from, held.to + held.scrolled), true));
                shell.request_redraw();
                shell.capture_event();
            }
            held.dragging = false;
        }
        // While a box is being drawn, the list under it hears nothing but
        // the button's release.
        let held = tree.state.downcast_mut::<Held>();
        if (!held.dragging || released)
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
                        dragging: false,
                        scrolled,
                        frame: None,
                    };
                }
            }
            iced::Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                // Where the pointer is in the space this sees, as the press
                // took it, not the window's: a title bar above moves it.
                if let Some(from) = held.from
                    && let Some(position) = cursor.land().position()
                {
                    // The list took the move first (a row dragged): no box.
                    if !held.dragging && shell.is_event_captured() && !self.forced {
                        held.from = None;
                        return;
                    }
                    held.to = local(position);
                    let moved = (held.to + held.scrolled) - from;
                    if !held.dragging && moved.x.abs().max(moved.y.abs()) > SLOP {
                        held.dragging = true;
                    }
                    if held.dragging {
                        shell.publish((self.on_change)(
                            boxed(from, held.to + held.scrolled),
                            false,
                        ));
                        shell.request_redraw();
                        shell.capture_event();
                    }
                }
            }
            // Near or past the top or bottom edge, each frame scrolls the
            // list on and the box grows over the rows that come.
            iced::Event::Window(window::Event::RedrawRequested(now)) => {
                let (Some(from), true) = (held.from, held.dragging) else {
                    return;
                };
                let speed = edge_speed(held.to.y, bounds.height);
                if speed == 0.0 {
                    held.frame = None;
                    return;
                }
                let since = held.frame.map_or(1.0 / 60.0, |last| {
                    now.saturating_duration_since(last).as_secs_f32().min(0.05)
                });
                held.frame = Some(*now);
                let before = held.scrolled;
                let after = self.scroll(tree, layout, renderer, speed * since);
                let held = tree.state.downcast_mut::<Held>();
                held.scrolled = after;
                if after != before {
                    shell.publish((self.on_change)(boxed(from, held.to + after), false));
                }
                // On until the pointer leaves the edge or the list its end.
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
        let shown = boxed(from - held.scrolled, held.to) + Vector::new(bounds.x, bounds.y);
        let Some(shown) = shown.intersection(&bounds) else {
            return;
        };
        let ink = self.ink;
        renderer.with_layer(bounds, |renderer| {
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

    use super::Marquee;
    use crate::widgets::smooth::{Floor, held_scroll_view, scroll_view};

    #[derive(Clone, Debug)]
    enum Message {
        Boxed(Rectangle, bool),
    }

    /// A press at `from` on a 400 px list of 4000, the pointer held at
    /// `edge` for half a second, and let go: the boxes it said, the last
    /// the one let go of. A held-down list starts at its foot.
    fn drag(held_down: bool, from: f32, edge: f32) -> Vec<Rectangle> {
        let rows = column![Space::new().height(4000.0)].width(Length::Fill);
        let floor = Floor::default();
        let list: iced::Element<'_, Message, iced::Theme, crate::widgets::Renderer> = if held_down {
            held_scroll_view(rows, &floor).width(300).height(400).into()
        } else {
            scroll_view(rows).width(300).height(400).into()
        };
        let marquee = Marquee::new(list, iced::Color::WHITE, Message::Boxed).held_down(held_down);
        let mut ui = Simulator::with_size(Settings::default(), Size::new(300.0, 400.0), marquee);
        ui.point_at(Point::new(150.0, from));
        ui.simulate([Event::Mouse(mouse::Event::ButtonPressed(
            mouse::Button::Left,
        ))]);
        let edge = Point::new(150.0, edge);
        ui.point_at(edge);
        ui.simulate([Event::Mouse(mouse::Event::CursorMoved { position: edge })]);
        let start = Instant::now();
        for frame in 1..=30 {
            ui.simulate([Event::Window(window::Event::RedrawRequested(
                start + Duration::from_millis(16 * frame),
            ))]);
        }
        ui.simulate([Event::Mouse(mouse::Event::ButtonReleased(
            mouse::Button::Left,
        ))]);
        let boxes: Vec<(Rectangle, bool)> = ui
            .into_messages()
            .map(|Message::Boxed(area, done)| (area, done))
            .collect();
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
}
