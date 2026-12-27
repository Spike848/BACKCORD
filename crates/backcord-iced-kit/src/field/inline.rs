//! The composer's field on a line of other parts: an app command's name and
//! its options, each a pill, the one being written holding the field.
//!
//! The field is this widget's first child wherever it stands, so it keeps its
//! state (the keys, a click half made) as it goes from a pill to another, and
//! as a command comes and goes. The parts follow each other, wrapping onto
//! further lines, and the draft is told the height of them all
//! ([`Draft::height`]), for what opens over the composer.

use std::ops::Range;

use iced::{
    Border, Color, Element, Length, Padding, Point, Rectangle, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Renderer as _, Shell, Widget, layout, mouse, overlay, renderer,
        widget::{Operation, Tree},
    },
};

use super::{Draft, Field, Renderer};

/// The room between two parts, and between two lines of them.
const GAP: f32 = 6.0;
/// The least room a field in no pill takes the rest of a line for.
const SPARE: f32 = 160.0;
/// The least room a field in a pill has beside the pill's other parts.
const LEAST: f32 = 40.0;
/// A pill's corners.
const RADIUS: f32 = 4.0;

pub struct Inline<'a, M> {
    /// The field, then the parts in their order.
    children: Vec<Element<'a, M>>,
    draft: &'a Draft,
    /// The part the field stands before.
    at: usize,
    /// The parts in one pill with the field, with no gaps, and its ground.
    pill: Option<(Range<usize>, Color)>,
    pad: Padding,
}

impl<'a, M: Clone + 'a> Inline<'a, M> {
    /// The field alone, laid out as it would be by itself.
    pub fn alone(field: Field<'a, M>) -> Self {
        Self {
            draft: field.draft,
            children: vec![field.into()],
            at: 0,
            pill: None,
            pad: Padding::ZERO,
        }
    }

    /// The field before the part `at` of `parts`, `pad` round them all: in
    /// a pill with those of `pill`, which has `at` in it or at its end, as
    /// wide as its text; or without one over the rest of its line.
    pub fn among(
        mut field: Field<'a, M>,
        parts: Vec<Element<'a, M>>,
        at: usize,
        pill: Option<(Range<usize>, Color)>,
        pad: Padding,
    ) -> Self {
        field.hugs = pill.is_some();
        let draft = field.draft;
        let mut children = Vec::with_capacity(parts.len() + 1);
        children.push(field.into());
        children.extend(parts);
        Self {
            children,
            draft,
            at,
            pill,
            pad,
        }
    }

    /// Whether `at` is on the line but on none of its parts.
    fn blank(layout: Layout<'_>, at: Point) -> bool {
        layout.bounds().contains(at) && !layout.children().any(|part| part.bounds().contains(at))
    }
}

/// Where the next part goes: along a line, then on the next.
struct Pen {
    room: f32,
    x: f32,
    y: f32,
    tall: f32,
}

impl Pen {
    /// What's left of the line.
    fn left(&self) -> f32 {
        if self.x > 0.0 {
            self.room - self.x - GAP
        } else {
            self.room
        }
    }

    /// The corner of a part of `size`, on a new line where it doesn't fit.
    fn place(&mut self, size: Size) -> Point {
        if self.x > 0.0 && size.width > self.left() + 0.5 {
            self.y += self.tall + GAP;
            self.x = 0.0;
            self.tall = 0.0;
        }
        let corner = Point::new(self.room - self.left(), self.y);
        self.x = corner.x + size.width;
        self.tall = self.tall.max(size.height);
        corner
    }
}

impl<'a, M: Clone + 'a> Widget<M, Theme, Renderer> for Inline<'a, M> {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Shrink)
    }

    fn children(&self) -> Vec<Tree> {
        self.children.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.children);
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let ([field, parts @ ..], [state, states @ ..]) =
            (&mut self.children[..], &mut tree.children[..])
        else {
            return layout::Node::new(Size::ZERO);
        };
        let mut write = |limits: &layout::Limits| {
            let field = field.as_widget_mut();
            field.layout(state, renderer, limits)
        };
        if parts.is_empty() {
            let node = write(limits);
            return layout::Node::with_children(node.size(), vec![node]);
        }
        let width = limits.max().width;
        let room = (width - self.pad.x()).max(1.0);
        let within =
            |width: f32| layout::Limits::new(Size::ZERO, Size::new(width.max(1.0), f32::INFINITY));
        let mut pill = self.pill.as_ref().map(|(pill, _)| pill.clone());
        let nodes: Vec<layout::Node> = parts
            .iter_mut()
            .zip(states)
            .enumerate()
            .map(|(index, (part, state))| {
                let most = match &pill {
                    Some(pill) if pill.contains(&index) => (room - LEAST) / pill.len() as f32,
                    _ => room,
                };
                let part = part.as_widget_mut();
                part.layout(state, renderer, &within(most))
            })
            .collect();
        let mut pen = Pen {
            room,
            x: 0.0,
            y: 0.0,
            tall: 0.0,
        };
        let mut spots = vec![Point::ORIGIN; nodes.len()];
        let mut own: Option<(layout::Node, Point)> = None;
        let at = self.at.min(nodes.len());
        let mut index = 0;
        loop {
            if let Some(glued) = pill.take_if(|pill| pill.start == index) {
                let beside: f32 = nodes[glued.clone()].iter().map(|n| n.size().width).sum();
                let node = write(&within((room - beside).max(LEAST)));
                let size = nodes[glued.clone()].iter().fold(
                    Size::new(beside + node.size().width, node.size().height),
                    |size, node| Size::new(size.width, size.height.max(node.size().height)),
                );
                let mut to = pen.place(size);
                let mut stands = None;
                let others = nodes.iter().enumerate().take(glued.end);
                for (part, other) in others.skip(glued.start) {
                    if part == at {
                        stands = Some(to);
                        to.x += node.size().width;
                    }
                    spots[part] = to;
                    to.x += other.size().width;
                }
                own = Some((node, stands.unwrap_or(to)));
                index = glued.end;
                continue;
            }
            if own.is_none() && pill.is_none() && index == at {
                let left = pen.left();
                let node = write(&within(if left < SPARE { room } else { left }));
                let spot = pen.place(node.size());
                own = Some((node, spot));
            }
            let Some(node) = nodes.get(index) else {
                break;
            };
            spots[index] = pen.place(node.size());
            index += 1;
        }
        let height = self.pad.y() + pen.y + pen.tall;
        self.draft.0.borrow_mut().height = height;
        let corner = Vector::new(self.pad.left, self.pad.top);
        let children = own
            .into_iter()
            .chain(nodes.into_iter().zip(spots))
            .map(|(node, spot)| node.move_to(spot + corner))
            .collect();
        layout::Node::with_children(Size::new(width, height), children)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        operation.container(None, layout.bounds());
        operation.traverse(&mut |operation| {
            let layouts: Vec<Layout<'_>> = layout.children().collect();
            // As they're seen, for Tab and a screen reader.
            let parts = layouts.len().saturating_sub(1);
            let at = self.at.min(parts);
            for index in (1..=at).chain([0]).chain(at + 1..=parts) {
                let child = self.children[index].as_widget_mut();
                let state = &mut tree.children[index];
                child.operate(state, layouts[index], renderer, operation);
            }
        });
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
        // A press on the line but on no part of it is the field's, at its
        // text's end.
        let pressed = matches!(
            event,
            iced::Event::Mouse(mouse::Event::ButtonPressed(
                mouse::Button::Left | mouse::Button::Right
            ))
        );
        let elsewhere = pressed && cursor.position().is_some_and(|at| Self::blank(layout, at));
        for (index, ((child, state), layout)) in self
            .children
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
            .enumerate()
            .rev()
        {
            let cursor = if index == 0 && elsewhere {
                let field = layout.bounds();
                let end = Vector::new(field.width - 1.0, field.height - 1.0);
                mouse::Cursor::Available(field.position() + end)
            } else {
                cursor
            };
            child.as_widget_mut().update(
                state, event, layout, cursor, renderer, clipboard, shell, viewport,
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
        if cursor.position().is_some_and(|at| Self::blank(layout, at)) {
            return mouse::Interaction::Text;
        }
        self.children
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .map(|((child, state), layout)| {
                child
                    .as_widget()
                    .mouse_interaction(state, layout, cursor, viewport, renderer)
            })
            .max()
            .unwrap_or_default()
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
        if let Some((pill, ground)) = &self.pill
            && let Some(field) = layout.children().next()
        {
            let parts = layout.children().skip(1 + pill.start).take(pill.len());
            let bounds = parts.fold(field.bounds(), |all, part| all.union(&part.bounds()));
            renderer.fill_quad(
                renderer::Quad {
                    bounds,
                    border: Border::default().rounded(RADIUS),
                    ..Default::default()
                },
                *ground,
            );
        }
        for ((child, state), layout) in self
            .children
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
        {
            child
                .as_widget()
                .draw(state, renderer, theme, style, layout, cursor, viewport);
        }
    }

    // A tooltip inside shows (iced asks each widget for its children's overlays).
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, M, Theme, Renderer>> {
        overlay::from_children(
            &mut self.children,
            tree,
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, M: Clone + 'a> From<Inline<'a, M>> for Element<'a, M> {
    fn from(inline: Inline<'a, M>) -> Self {
        Element::new(inline)
    }
}

#[cfg(test)]
mod tests {
    use iced::{
        Color, Element, Event, Font, Padding, Pixels, Point, Size,
        advanced::{clipboard, renderer::Headless as _, widget::Id},
        keyboard::{self, key::Named},
        mouse,
        widget::Space,
    };
    use iced_test::runtime::{UserInterface, user_interface::Cache};

    use super::{Draft, Field, Inline};
    use crate::{field, testing::install_fonts};

    /// A command's line: its name, 80 px wide, and a pill for each option, a
    /// name of 60 px and the field in the one at `focused`, or a value of
    /// `value` px.
    fn line(
        draft: &Draft,
        focused: usize,
        options: usize,
        value: f32,
    ) -> Element<'_, field::Event> {
        let colors = field::Colors {
            ground: Color::BLACK,
            text: Color::WHITE,
            placeholder: Color::WHITE,
            selection: Color::WHITE,
        };
        let field = Field::new(
            draft,
            Id::new("field"),
            String::new(),
            |event| event,
            colors,
        )
        .padding(Padding::from([1, 6]))
        .tabs(true);
        let part = |width: f32| -> Element<'_, field::Event> {
            Space::new().width(width).height(26).into()
        };
        let mut parts: Vec<Element<'_, field::Event>> = vec![part(80.0)];
        let mut at = 0;
        for option in 0..options {
            if option == focused {
                parts.push(part(60.0));
                at = parts.len();
            } else {
                parts.push(part(60.0 + value));
            }
        }
        Inline::among(
            field,
            parts,
            at,
            Some((at - 1..at, Color::WHITE)),
            Padding::from([16, 6]),
        )
        .into()
    }

    fn renderer() -> iced::Renderer {
        install_fonts();
        let made = iced::Renderer::new(Font::DEFAULT, Pixels(16.0), None);
        iced::futures::executor::block_on(made).expect("a headless renderer")
    }

    fn press(at: Point) -> (Point, Event) {
        let left = mouse::Button::Left;
        (at, Event::Mouse(mouse::Event::ButtonPressed(left)))
    }

    fn key(key: keyboard::Key, text: Option<&str>) -> (Point, Event) {
        let event = keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: key,
            physical_key: keyboard::key::Physical::Unidentified(
                keyboard::key::NativeCode::Unidentified,
            ),
            location: keyboard::Location::Standard,
            modifiers: keyboard::Modifiers::empty(),
            repeat: false,
            text: text.map(Into::into),
        };
        (Point::new(1.0, 1.0), Event::Keyboard(event))
    }

    /// Gives `events` to `line` in a window 400 px wide, kept in `cache`:
    /// what the field told.
    fn give(
        line: Element<'_, field::Event>,
        cache: &mut Cache,
        renderer: &mut iced::Renderer,
        events: &[(Point, Event)],
    ) -> Vec<field::Event> {
        let size = Size::new(400.0, 300.0);
        let mut ui = UserInterface::build(line, size, std::mem::take(cache), renderer);
        let mut told = Vec::new();
        for (at, event) in events {
            let _ = ui.update(
                std::slice::from_ref(event),
                mouse::Cursor::Available(*at),
                renderer,
                &mut clipboard::Null,
                &mut told,
            );
        }
        *cache = ui.into_cache();
        told
    }

    /// The field goes to another pill with the keys it has, and Left and
    /// Right leave the text only at its ends.
    #[test]
    fn the_field_keeps_the_keys_from_pill_to_pill() {
        let (mut renderer, mut cache) = (renderer(), Cache::default());
        let draft = Draft::default();
        let letter = |letter: &str| key(keyboard::Key::Character(letter.into()), Some(letter));
        let named = |named: Named| key(keyboard::Key::Named(named), None);
        let mut told = |focused: usize, events: &[(Point, Event)]| {
            let line = line(&draft, focused, 2, 0.0);
            let told = give(line, &mut cache, &mut renderer, events);
            let past = told.into_iter().filter_map(|event| match event {
                field::Event::Past(back) => Some(back),
                _ => None,
            });
            past.collect::<Vec<bool>>()
        };
        // The line's far end is no part's: the press is the field's.
        assert!(told(0, &[press(Point::new(390.0, 29.0)), letter("a")]).is_empty());
        assert_eq!(draft.text(), "a");
        assert!(told(1, &[letter("b")]).is_empty());
        assert_eq!(draft.text(), "ab", "in the second pill");
        let left = named(Named::ArrowLeft);
        let within = told(1, &[left.clone(), left.clone()]);
        assert!(within.is_empty(), "in the text");
        assert_eq!(told(1, std::slice::from_ref(&left)), [true]);
        let right = named(Named::ArrowRight);
        assert!(told(1, &[right.clone(), right.clone()]).is_empty());
        assert_eq!(told(1, std::slice::from_ref(&right)), [false]);
    }

    /// The composer's line is as tall as without a command while its parts
    /// fit, and takes more as they wrap or a value is long.
    #[test]
    fn the_line_grows_only_as_its_parts_wrap() {
        let (mut renderer, mut cache) = (renderer(), Cache::default());
        let draft = Draft::default();
        let mut tall = |focused: usize, options: usize, value: f32| {
            let line = line(&draft, focused, options, value);
            give(line, &mut cache, &mut renderer, &[]);
            draft.height()
        };
        assert_eq!(tall(0, 2, 40.0), 58.0, "one line");
        assert_eq!(tall(1, 3, 100.0), 90.0, "two");
        draft.reset(&"word ".repeat(40));
        let long = tall(0, 1, 0.0);
        assert!(long > 90.0, "{long}: the value wraps in its pill");
    }
}
