//! A long body folded under Show more ([`Fold`]), there at once or smoothly
//! ([`Fold::smooth`]).

use iced::{
    Element, Length, Rectangle, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse, renderer,
        widget::{Operation, Tree, tree},
    },
};

use super::{
    Renderer,
    motion::{moment, next_frame, redraw},
    unroll,
};

/// How far a piece of text's grounds may reach past its sides.
const OVERHANG: f32 = 4.0;

/// A body that folds once it's longer than `long` pixels: folded, it's cut
/// off at `cut`, and `more` (Show more, or Show less unfolded) shows under
/// it, `gap` below; a short body shows whole, without it.
pub struct Fold<'a, M> {
    /// The body, then Show more.
    parts: [Element<'a, M>; 2],
    folded: bool,
    long: f32,
    /// Where it's cut as laid out: at `most`, or before a table's row that
    /// would be cut in two.
    cut: f32,
    most: f32,
    gap: f32,
    /// Which of the body's parts are tables ([`Fold::tables`]).
    tables: Vec<usize>,
    /// How many lines of text show folded, and each part's line height
    /// ([`Fold::lines`]).
    lines: Option<(usize, Vec<f32>)>,
    /// How much longer than its cut a body cut after whole lines may be
    /// and still show whole.
    spare: f32,
    /// It goes from one height to the other ([`Fold::smooth`]).
    smooth: bool,
}

impl<'a, M> Fold<'a, M> {
    pub fn new(
        body: impl Into<Element<'a, M>>,
        more: impl Into<Element<'a, M>>,
        folded: bool,
        (long, cut, gap): (f32, f32, f32),
    ) -> Self {
        Self {
            parts: [body.into(), more.into()],
            folded,
            long,
            cut,
            most: cut,
            gap,
            tables: Vec::new(),
            lines: None,
            spare: 0.0,
            smooth: false,
        }
    }

    /// It unfolds and folds again over a moment, as
    /// [`unroll`](super::unroll::unroll) does, what's under it going along;
    /// a body whose height changes by itself is there at once.
    pub fn smooth(mut self) -> Self {
        self.smooth = true;
        self
    }

    /// With [`Fold::lines`], a body no more than `spare` pixels past its cut
    /// shows whole: Show more would uncover next to nothing.
    pub fn spare(mut self, spare: f32) -> Self {
        self.spare = spare;
        self
    }

    /// Cuts between a table's rows rather than through one, where the body
    /// is a column and `tables` which of its parts are tables.
    pub fn tables(mut self, tables: Vec<usize>) -> Self {
        self.tables = tables;
        self
    }

    /// Cuts after `count` lines of text whatever their sizes and the space
    /// between them, where the body is a column whose parts' lines are
    /// `heights` tall: a heading's aren't the text's.
    pub fn lines(mut self, count: usize, heights: Vec<f32>) -> Self {
        self.lines = Some((count, heights));
        self
    }
}

/// Where `body`, a column of parts with lines `heights` tall, is cut to show
/// `count` lines: its end when it has no more.
fn cut_after(body: &layout::Node, count: usize, heights: &[f32]) -> f32 {
    let mut left = count;
    for (part, line) in body.children().iter().zip(heights) {
        // Its text is innermost, first in each box round it.
        let (mut text, mut top) = (part, part.bounds().y);
        while let Some(inner) = text.children().first() {
            text = inner;
            top += inner.bounds().y;
        }
        let lines = (text.bounds().height / line).round().max(1.0) as usize;
        if lines > left {
            return top + left as f32 * line;
        }
        left -= lines;
        if left == 0 {
            return part.bounds().y + part.bounds().height;
        }
    }
    body.size().height
}

/// Where each row of a table laid out as `part` starts and ends, down the
/// column the part is in: none for one of a single row.
fn rows_of(part: &layout::Node) -> Vec<(f32, f32)> {
    let (mut within, mut top) = (part, part.bounds().y);
    // The rows are the first boxes inside it that lie one under another.
    while let Some(first) = within.children().first() {
        if let Some(second) = within.children().get(1)
            && second.bounds().y + 0.5 >= first.bounds().y + first.bounds().height
        {
            let rows = within.children().iter().map(layout::Node::bounds);
            return rows
                .map(|row| (top + row.y, top + row.y + row.height))
                .collect();
        }
        within = first;
        top += first.bounds().y;
    }
    Vec::new()
}

/// Where `body` is cut to show no more than `most` pixels: before the row of
/// one of its `tables` that would be cut in two, unless that row is so tall
/// that less than half would show.
fn cut_at_rows(body: &layout::Node, most: f32, tables: &[usize]) -> f32 {
    let parts = tables
        .iter()
        .filter_map(|table| body.children().get(*table));
    parts
        .flat_map(rows_of)
        .find(|(top, end)| *top < most && *end > most + 0.5)
        .map_or(most, |(top, _)| if top < most / 2.0 { most } else { top })
}

impl<M> Fold<'_, M> {
    /// What shows of the body while some of it is cut off: folded, or on its
    /// way there or back.
    fn cut_of(&self, state: &FoldState, body: Layout<'_>) -> Option<Rectangle> {
        (state.long && (self.folded || state.way.moves())).then(|| {
            let size = Size::new(body.bounds().width, state.shown);
            Rectangle::new(body.position(), size)
        })
    }

    /// The pointer as the body sees it: what's cut off takes none.
    fn body_cursor(cut: Option<Rectangle>, cursor: mouse::Cursor) -> mouse::Cursor {
        match (cut, cursor.position()) {
            (Some(cut), Some(at)) if !cut.contains(at) => mouse::Cursor::Unavailable,
            _ => cursor,
        }
    }
}

/// An operation on what shows of a body cut at `shown`: a text wholly
/// cut off is left out.
struct Within<'a> {
    inner: &'a mut dyn Operation,
    shown: Rectangle,
}

impl Operation for Within<'_> {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        let shown = self.shown;
        self.inner
            .traverse(&mut |inner| operate(&mut Within { inner, shown }));
    }

    fn container(&mut self, id: Option<&iced::advanced::widget::Id>, bounds: Rectangle) {
        self.inner.container(id, bounds);
    }

    fn scrollable(
        &mut self,
        id: Option<&iced::advanced::widget::Id>,
        bounds: Rectangle,
        content_bounds: Rectangle,
        translation: Vector,
        state: &mut dyn iced::advanced::widget::operation::Scrollable,
    ) {
        self.inner
            .scrollable(id, bounds, content_bounds, translation, state);
    }

    fn focusable(
        &mut self,
        id: Option<&iced::advanced::widget::Id>,
        bounds: Rectangle,
        state: &mut dyn iced::advanced::widget::operation::Focusable,
    ) {
        self.inner.focusable(id, bounds, state);
    }

    fn text_input(
        &mut self,
        id: Option<&iced::advanced::widget::Id>,
        bounds: Rectangle,
        state: &mut dyn iced::advanced::widget::operation::TextInput,
    ) {
        self.inner.text_input(id, bounds, state);
    }

    fn text(&mut self, id: Option<&iced::advanced::widget::Id>, bounds: Rectangle, text: &str) {
        if bounds.intersects(&self.shown) {
            self.inner.text(id, bounds, text);
        }
    }

    fn custom(
        &mut self,
        id: Option<&iced::advanced::widget::Id>,
        bounds: Rectangle,
        state: &mut dyn std::any::Any,
    ) {
        self.inner.custom(id, bounds, state);
    }
}

/// Whether the body was long at the last layout, how much of it showed, and
/// its way there.
#[derive(Default)]
struct FoldState {
    long: bool,
    shown: f32,
    way: unroll::State,
}

impl<M> Widget<M, Theme, Renderer> for Fold<'_, M> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<FoldState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(FoldState::default())
    }

    fn children(&self) -> Vec<Tree> {
        self.parts.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.parts);
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let width = limits.max().width;
        let loose = layout::Limits::new(Size::ZERO, Size::new(width, f32::INFINITY));
        let body = self.parts[0]
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, &loose);
        if let Some((count, heights)) = &self.lines {
            self.cut = cut_after(&body, *count, heights);
            self.long = self.cut + 1.0 + self.spare;
        } else {
            self.cut = cut_at_rows(&body, self.most, &self.tables);
        }
        let whole = body.size().height;
        let long = whole > self.long;
        let state = tree.state.downcast_mut::<FoldState>();
        state.long = long;
        let shown = if long && self.folded { self.cut } else { whole };
        state.shown = if self.smooth {
            state.way.step(!self.folded, shown, moment())
        } else {
            shown
        };
        let shown = state.shown;
        if !long {
            let height = body.size().height;
            let more = layout::Node::new(Size::ZERO);
            return layout::Node::with_children(Size::new(width, height), vec![body, more]);
        }
        let more = self.parts[1]
            .as_widget_mut()
            .layout(&mut tree.children[1], renderer, &loose)
            .move_to((0.0, shown + self.gap));
        let height = shown + self.gap + more.size().height;
        layout::Node::with_children(Size::new(width, height), vec![body, more])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let state = tree.state.downcast_ref::<FoldState>();
        let long = state.long;
        let mut children = layout.children();
        if let Some(body) = children.next() {
            let cut = self.cut_of(state, body);
            let body_state = &mut tree.children[0];
            if let Some(shown) = cut {
                // What's cut off isn't on screen to be found.
                let mut shown = Within {
                    inner: operation,
                    shown,
                };
                self.parts[0]
                    .as_widget_mut()
                    .operate(body_state, body, renderer, &mut shown);
            } else {
                self.parts[0]
                    .as_widget_mut()
                    .operate(body_state, body, renderer, operation);
            }
        }
        if long && let Some(more) = children.next() {
            self.parts[1]
                .as_widget_mut()
                .operate(&mut tree.children[1], more, renderer, operation);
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
        let state = tree.state.downcast_ref::<FoldState>();
        if state.way.moves() && redraw(event).is_some() {
            shell.invalidate_layout();
            next_frame(shell, event);
        }
        let long = state.long;
        let mut children = layout.children();
        let (Some(body), more) = (children.next(), children.next()) else {
            return;
        };
        let cut = self.cut_of(state, body);
        // Show more goes first: the body's cut-off lines lie under it.
        if long && let Some(more) = more {
            self.parts[1].as_widget_mut().update(
                &mut tree.children[1],
                event,
                more,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
            if shell.is_event_captured() {
                return;
            }
        }
        let cursor = Self::body_cursor(cut, cursor);
        self.parts[0].as_widget_mut().update(
            &mut tree.children[0],
            event,
            body,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let state = tree.state.downcast_ref::<FoldState>();
        let long = state.long;
        let mut children = layout.children();
        let body = children.next().map_or_else(Default::default, |body| {
            self.parts[0].as_widget().mouse_interaction(
                &tree.children[0],
                body,
                Self::body_cursor(self.cut_of(state, body), cursor),
                viewport,
                renderer,
            )
        });
        let more = match children.next() {
            Some(more) if long => self.parts[1].as_widget().mouse_interaction(
                &tree.children[1],
                more,
                cursor,
                viewport,
                renderer,
            ),
            _ => mouse::Interaction::default(),
        };
        body.max(more)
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
        let state = tree.state.downcast_ref::<FoldState>();
        let long = state.long;
        let mut children = layout.children();
        let Some(body) = children.next() else {
            return;
        };
        if let Some(cut) = self.cut_of(state, body) {
            let cursor = Self::body_cursor(Some(cut), cursor);
            // A layer's clip replaces the one around it, so it keeps to
            // what the list shows of the body. Inline code's ground and a
            // mention's start a little before their text: only the height
            // is cut.
            let cut = Rectangle {
                x: cut.x - OVERHANG,
                width: cut.width + OVERHANG * 2.0,
                ..cut
            };
            if let Some(shown) = cut.intersection(viewport) {
                renderer.with_layer(shown, |renderer| {
                    self.parts[0].as_widget().draw(
                        &tree.children[0],
                        renderer,
                        theme,
                        style,
                        body,
                        cursor,
                        viewport,
                    );
                });
            }
        } else {
            self.parts[0].as_widget().draw(
                &tree.children[0],
                renderer,
                theme,
                style,
                body,
                cursor,
                viewport,
            );
        }
        if long && let Some(more) = children.next() {
            self.parts[1].as_widget().draw(
                &tree.children[1],
                renderer,
                theme,
                style,
                more,
                cursor,
                viewport,
            );
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<iced::advanced::overlay::Element<'b, M, Theme, Renderer>> {
        // A short body's Show more isn't laid out.
        let parts = if tree.state.downcast_ref::<FoldState>().long {
            &mut self.parts[..]
        } else {
            &mut self.parts[..1]
        };
        iced::advanced::overlay::from_children(parts, tree, layout, renderer, viewport, translation)
    }
}

impl<'a, M: 'a> From<Fold<'a, M>> for Element<'a, M> {
    fn from(fold: Fold<'a, M>) -> Self {
        Element::new(fold)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A part `height` tall in a box that leaves `above` over it, at `y`.
    fn part(y: f32, above: f32, height: f32) -> layout::Node {
        let text = layout::Node::new(Size::new(100.0, height)).move_to((0.0, above));
        layout::Node::with_children(Size::new(100.0, above + height), vec![text]).move_to((0.0, y))
    }

    /// A table under a text of 40 px, its rows `heights` tall, each of two
    /// cells, in boxes as the window's are.
    fn with_table(heights: &[f32]) -> layout::Node {
        let mut below = 0.0_f32;
        let mut rows = Vec::new();
        for &height in heights {
            let cells = vec![part(0.0, 4.0, height - 4.0), part(0.0, 4.0, height - 4.0)];
            let line = layout::Node::with_children(Size::new(200.0, height), cells);
            let row = layout::Node::with_children(Size::new(200.0, height), vec![line]);
            rows.push(row.move_to((0.0, below)));
            below += height;
        }
        let size = Size::new(200.0, below);
        let column = layout::Node::with_children(size, rows);
        let table = layout::Node::with_children(size, vec![column]).move_to((0.0, 8.0));
        let boxed = Size::new(200.0, below + 8.0);
        let table = layout::Node::with_children(boxed, vec![table]).move_to((0.0, 40.0));
        let whole = Size::new(200.0, below + 48.0);
        layout::Node::with_children(whole, vec![part(0.0, 0.0, 40.0), table])
    }

    /// What shows goes from one height to the other over a moment, the body
    /// clipped to it all the way, and then rests.
    #[test]
    fn a_smooth_fold_is_cut_off_all_the_way() {
        use crate::widgets::motion::{set_phoenix, set_reduce_motion};
        use iced::advanced::renderer::Headless as _;
        set_phoenix(true);
        set_reduce_motion(false);
        let renderer = iced_test::futures::futures::executor::block_on(iced::Renderer::new(
            iced::Font::DEFAULT,
            iced::Pixels(16.0),
            None,
        ))
        .expect("a renderer");
        let limits = layout::Limits::new(Size::ZERO, Size::new(400.0, f32::INFINITY));
        let words = |height: f32| iced::widget::Space::new().width(10.0).height(height);
        let fold = |folded| -> Element<'static, ()> {
            Fold::new(words(900.0), words(20.0), folded, (300.0, 200.0, 4.0))
                .smooth()
                .into()
        };
        let mut folded = fold(true);
        let mut tree = Tree::new(&folded);
        let node = folded.as_widget_mut().layout(&mut tree, &renderer, &limits);
        assert_eq!(node.size().height, 224.0, "there from the first");
        let mut open = fold(false);
        tree.diff(&open);
        let node = open.as_widget_mut().layout(&mut tree, &renderer, &limits);
        assert!(node.size().height < 600.0, "{}", node.size().height);
        let state = tree.state.downcast_ref::<FoldState>();
        assert!(state.long && state.shown < 600.0 && state.way.moves());
        // Without Phoenix animations it's there at once.
        set_phoenix(false);
        let node = open.as_widget_mut().layout(&mut tree, &renderer, &limits);
        assert_eq!(node.size().height, 924.0);
    }

    #[test]
    fn a_fold_cuts_between_a_tables_rows() {
        // Its rows start at 48 px: 25, 25, 50 and 25 px tall.
        let body = with_table(&[25.0, 25.0, 50.0, 25.0]);
        assert_eq!(cut_at_rows(&body, 130.0, &[1]), 98.0, "not in the third");
        assert_eq!(cut_at_rows(&body, 148.0, &[1]), 148.0, "after it");
        assert_eq!(cut_at_rows(&body, 60.0, &[1]), 48.0, "none of its rows");
        assert_eq!(cut_at_rows(&body, 30.0, &[1]), 30.0, "in the text");
        assert_eq!(cut_at_rows(&body, 130.0, &[]), 130.0, "no table");
        // A row taller than what shows is cut, or next to nothing would.
        let tall = with_table(&[25.0, 900.0]);
        assert_eq!(cut_at_rows(&tall, 200.0, &[1]), 200.0);
    }

    #[test]
    fn a_fold_cuts_after_whole_lines_of_any_size() {
        // A heading of one 27 px line under 8 px, then four 18 px lines
        // under 8 px: 54 px, three plain lines, would cut the first of them in two.
        let parts = vec![part(0.0, 8.0, 27.0), part(35.0, 8.0, 72.0)];
        let body = layout::Node::with_children(Size::new(100.0, 115.0), parts);
        assert_eq!(cut_after(&body, 3, &[27.0, 18.0]), 43.0 + 36.0);
        assert_eq!(cut_after(&body, 1, &[27.0, 18.0]), 35.0);
        assert_eq!(cut_after(&body, 5, &[27.0, 18.0]), 115.0, "all of it");
        assert_eq!(cut_after(&body, 9, &[27.0, 18.0]), 115.0);
    }
}
