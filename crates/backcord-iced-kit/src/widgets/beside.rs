//! Something that stretches with something at its end, as a setting's words
//! and its button: side by side while the words keep room to read in, else
//! the end under them. A row gives its end the room it asks for first, so in
//! a small window, or a language with longer words, a long button left the
//! words a column one word wide.
//!
//! And something over a foot ([`footed`]), as a dialog's parts over its
//! buttons: the foot has its height first. A column gives what comes first the
//! room it asks for, so in a short window a long form left its buttons none.

use iced::{
    Element, Length, Rectangle, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer,
        widget::{Operation, Tree},
    },
};

use super::Renderer;

/// Between the two side by side, and one under the other.
const GAP: f32 = 12.0;
const UNDER: f32 = 8.0;
/// With less than `LEAST` left beside the end, the end goes under; with less
/// than `READS`, only if the words take more lines beside it than above.
const LEAST: f32 = 90.0;
const READS: f32 = 160.0;

/// The two of them; see the module.
pub struct Beside<'a, M> {
    parts: [Element<'a, M, Theme, Renderer>; 2],
    /// The second is a foot under the first ([`footed`]).
    foot: bool,
}

/// `stretched` with `end` at its end, or under it where there's no room.
pub fn beside<'a, M: 'a>(
    stretched: impl Into<Element<'a, M, Theme, Renderer>>,
    end: impl Into<Element<'a, M, Theme, Renderer>>,
) -> Beside<'a, M> {
    Beside {
        parts: [stretched.into(), end.into()],
        foot: false,
    }
}

/// `body` with `foot` under it, as wide as there's room: where they're taller
/// together than there's room, `body` (a scrolled one) is the shorter.
pub fn footed<'a, M: 'a>(
    body: impl Into<Element<'a, M, Theme, Renderer>>,
    foot: impl Into<Element<'a, M, Theme, Renderer>>,
) -> Beside<'a, M> {
    Beside {
        parts: [body.into(), foot.into()],
        foot: true,
    }
}

impl<M> Widget<M, Theme, Renderer> for Beside<'_, M> {
    fn children(&self) -> Vec<Tree> {
        self.parts.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.parts);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let room = limits.max();
        let [stretched, end] = &mut self.parts;
        let [first, second] = &mut tree.children[..] else {
            return layout::Node::new(Size::ZERO);
        };
        if self.foot {
            let across = |height: f32| {
                layout::Limits::new(
                    Size::new(room.width, 0.0),
                    Size::new(room.width, height.max(0.0)),
                )
            };
            let foot = end
                .as_widget_mut()
                .layout(second, renderer, &across(room.height));
            let under = foot.size().height;
            let body =
                stretched
                    .as_widget_mut()
                    .layout(first, renderer, &across(room.height - under));
            let tall = body.size().height;
            return layout::Node::with_children(
                Size::new(room.width, tall + under),
                vec![body, foot.move_to((0.0, tall))],
            );
        }
        // An end that stretches too has half, as in a row.
        let most = if end.as_widget().size().width.is_fill() {
            ((room.width - GAP) / 2.0).max(0.0)
        } else {
            room.width
        };
        let end = end.as_widget_mut().layout(
            second,
            renderer,
            &layout::Limits::new(Size::ZERO, Size::new(most, room.height)),
        );
        let mut across = |width: f32| {
            stretched.as_widget_mut().layout(
                first,
                renderer,
                &layout::Limits::new(Size::new(width, 0.0), Size::new(width, room.height)),
            )
        };
        let left = room.width - GAP - end.size().width;
        let mut words = across(left.max(LEAST).min(room.width));
        let mut under = left < LEAST;
        if under {
            words = across(room.width);
        } else if left < READS {
            let whole = across(room.width);
            under = whole.size().height + 1.0 < words.size().height;
            // What was laid out last is what's drawn.
            words = if under { whole } else { across(left) };
        }
        let (tall, end_tall) = (words.size().height, end.size().height);
        if under {
            let end = end.move_to((0.0, tall + UNDER));
            return layout::Node::with_children(
                Size::new(room.width, tall + UNDER + end_tall),
                vec![words, end],
            );
        }
        let height = tall.max(end_tall);
        let at = room.width - end.size().width;
        layout::Node::with_children(
            Size::new(room.width, height),
            vec![
                words.move_to((0.0, (height - tall) / 2.0)),
                end.move_to((at, (height - end_tall) / 2.0)),
            ],
        )
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        for ((part, tree), layout) in self
            .parts
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
        {
            part.as_widget_mut()
                .operate(tree, layout, renderer, operation);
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
        for ((part, tree), layout) in self
            .parts
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
        {
            part.as_widget_mut().update(
                tree, event, layout, cursor, renderer, clipboard, shell, viewport,
            );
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
        self.parts
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .map(|((part, tree), layout)| {
                part.as_widget()
                    .mouse_interaction(tree, layout, cursor, viewport, renderer)
            })
            .find(|interaction| *interaction != mouse::Interaction::None)
            .unwrap_or(mouse::Interaction::None)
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
        for ((part, tree), layout) in self.parts.iter().zip(&tree.children).zip(layout.children()) {
            part.as_widget()
                .draw(tree, renderer, theme, style, layout, cursor, viewport);
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, M, Theme, Renderer>> {
        overlay::from_children(
            &mut self.parts,
            tree,
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, M: 'a> From<Beside<'a, M>> for Element<'a, M, Theme, Renderer> {
    fn from(beside: Beside<'a, M>) -> Self {
        Element::new(beside)
    }
}
