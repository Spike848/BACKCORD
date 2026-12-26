//! A long body folded under Show more ([`Fold`]).

use iced::{
    Element, Length, Rectangle, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse, renderer,
        widget::{Operation, Tree, tree},
    },
};

use super::Renderer;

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
        }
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
    /// What shows of the body while it's folded.
    fn cut_of(&self, body: Layout<'_>) -> Rectangle {
        Rectangle::new(body.position(), Size::new(body.bounds().width, self.cut))
    }

    /// The pointer as the body sees it: what's cut off takes none.
    fn body_cursor(&self, long: bool, body: Layout<'_>, cursor: mouse::Cursor) -> mouse::Cursor {
        match cursor.position() {
            Some(at) if self.folded && long && !self.cut_of(body).contains(at) => {
                mouse::Cursor::Unavailable
            }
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

/// Whether the body was long at the last layout.
#[derive(Default)]
struct FoldState {
    long: bool,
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
            self.long = self.cut + 1.0;
        } else {
            self.cut = cut_at_rows(&body, self.most, &self.tables);
        }
        let long = body.size().height > self.long;
        tree.state.downcast_mut::<FoldState>().long = long;
        if !long {
            let height = body.size().height;
            let more = layout::Node::new(Size::ZERO);
            return layout::Node::with_children(Size::new(width, height), vec![body, more]);
        }
        let shown = if self.folded {
            self.cut
        } else {
            body.size().height
        };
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
        let long = tree.state.downcast_ref::<FoldState>().long;
        let mut children = layout.children();
        if let Some(body) = children.next() {
            let body_state = &mut tree.children[0];
            if self.folded && long {
                // What's cut off isn't on screen to be found.
                let mut shown = Within {
                    inner: operation,
                    shown: self.cut_of(body),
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
        let long = tree.state.downcast_ref::<FoldState>().long;
        let mut children = layout.children();
        let (Some(body), more) = (children.next(), children.next()) else {
            return;
        };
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
        let cursor = self.body_cursor(long, body, cursor);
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
        let long = tree.state.downcast_ref::<FoldState>().long;
        let mut children = layout.children();
        let body = children.next().map_or_else(Default::default, |body| {
            self.parts[0].as_widget().mouse_interaction(
                &tree.children[0],
                body,
                self.body_cursor(long, body, cursor),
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
        let long = tree.state.downcast_ref::<FoldState>().long;
        let mut children = layout.children();
        let Some(body) = children.next() else {
            return;
        };
        if long && self.folded {
            let cursor = self.body_cursor(long, body, cursor);
            // A layer's clip replaces the one around it, so it keeps to
            // what the list shows of the body. Inline code's ground and a
            // mention's start a little before their text: only the height
            // is cut.
            let cut = self.cut_of(body);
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
