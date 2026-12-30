//! Rows and columns whose items come and go with the lights of who speaks
//! ([`Lit`]): a light that turns has the window laid out and drawn again,
//! and no view built.

use backcord_core::voice::Light;
use iced::{
    Element, Length, Rectangle, Size, Theme,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse, renderer,
        widget::{
            Operation,
            tree::{self, Tree},
        },
    },
    window,
};

use crate::{call::lights, widgets::Renderer};

/// Items one after the other, as an iced row or column that shrinks round
/// them. One with a light is there, and takes room, only while it's lit; the
/// others always. None of them may fill or open an overlay.
pub struct Lit<'a, M> {
    lights: Vec<Option<Light>>,
    items: Vec<Element<'a, M>>,
    spacing: f32,
    /// A row, its items centred across it, rather than a column.
    row: bool,
}

/// Which items were there at the last layout.
type Shown = Vec<bool>;

impl<'a, M> Lit<'a, M> {
    pub fn row(spacing: f32) -> Self {
        Self {
            lights: Vec::new(),
            items: Vec::new(),
            spacing,
            row: true,
        }
    }

    pub fn column(spacing: f32) -> Self {
        Self {
            row: false,
            ..Self::row(spacing)
        }
    }

    /// Adds `item`, there only while `light` is lit if it has one.
    pub fn push(mut self, light: Option<Light>, item: impl Into<Element<'a, M>>) -> Self {
        self.lights.push(light);
        self.items.push(item.into());
        self
    }

    fn lit(&self) -> Shown {
        let lit = |light: &Option<Light>| light.as_ref().is_none_or(Light::now);
        self.lights.iter().map(lit).collect()
    }
}

impl<M> Widget<M, Theme, Renderer> for Lit<'_, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Shown>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Shown::new())
    }

    fn children(&self) -> Vec<Tree> {
        self.items.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.items);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let shown = self.lit();
        let count = shown.iter().filter(|shown| **shown).count();
        let gaps = self.spacing * count.saturating_sub(1) as f32;
        let most = limits.max();
        // Along the items, what's left for the next of them; across, the most
        // any takes.
        let mut left = (if self.row { most.width } else { most.height } - gaps).max(0.0);
        let (mut next, mut across) = (0.0_f32, 0.0_f32);
        let mut nodes = Vec::with_capacity(self.items.len());
        for ((item, state), &shown) in self.items.iter_mut().zip(&mut tree.children).zip(&shown) {
            if !shown {
                nodes.push(layout::Node::new(Size::ZERO));
                continue;
            }
            let room = if self.row {
                Size::new(left, most.height)
            } else {
                Size::new(most.width, left)
            };
            let node = item.as_widget_mut().layout(
                state,
                renderer,
                &layout::Limits::new(Size::ZERO, room),
            );
            let size = node.size();
            let (long, wide) = if self.row {
                (size.width, size.height)
            } else {
                (size.height, size.width)
            };
            let at = if self.row { (next, 0.0) } else { (0.0, next) };
            nodes.push(node.move_to(at));
            next += long + self.spacing;
            left = (left - long).max(0.0);
            across = across.max(wide);
        }
        let long = if count == 0 { 0.0 } else { next - self.spacing };
        let size = if self.row {
            nodes = nodes
                .into_iter()
                .map(|node| {
                    let bounds = node.bounds();
                    node.move_to((bounds.x, (across - bounds.height) / 2.0))
                })
                .collect();
            Size::new(long, across)
        } else {
            Size::new(across, long)
        };
        *tree.state.downcast_mut::<Shown>() = shown;
        layout::Node::with_children(size, nodes)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let shown = tree.state.downcast_ref::<Shown>();
        operation.container(None, layout.bounds());
        operation.traverse(&mut |operation| {
            for (((item, state), layout), _) in self
                .items
                .iter_mut()
                .zip(&mut tree.children)
                .zip(layout.children())
                .zip(shown)
                .filter(|(_, shown)| **shown)
            {
                item.as_widget_mut()
                    .operate(state, layout, renderer, operation);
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
        let shown = tree.state.downcast_ref::<Shown>();
        if let iced::Event::Window(window::Event::RedrawRequested(_)) = event {
            // Each light is followed from here on, so each is read: one that
            // turns later has the window drawn again, and heard here first.
            let mut turned = false;
            for (light, shown) in self.lights.iter().zip(shown) {
                if let Some(light) = light {
                    turned |= lights::followed(light) != *shown;
                }
            }
            if turned {
                shell.invalidate_layout();
                // Who comes hears of their first redraw at the next.
                shell.request_redraw();
            }
        }
        for (((item, state), layout), _) in self
            .items
            .iter_mut()
            .zip(&mut tree.children)
            .zip(layout.children())
            .zip(shown)
            .filter(|(_, shown)| **shown)
        {
            item.as_widget_mut().update(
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
        self.items
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .zip(tree.state.downcast_ref::<Shown>())
            .filter(|(_, shown)| **shown)
            .map(|(((item, state), layout), _)| {
                item.as_widget()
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
        for (((item, state), layout), _) in self
            .items
            .iter()
            .zip(&tree.children)
            .zip(layout.children())
            .zip(tree.state.downcast_ref::<Shown>())
            .filter(|(_, shown)| **shown)
        {
            item.as_widget()
                .draw(state, renderer, theme, style, layout, cursor, viewport);
        }
    }
}

impl<'a, M: 'a> From<Lit<'a, M>> for Element<'a, M> {
    fn from(lit: Lit<'a, M>) -> Self {
        Self::new(lit)
    }
}

#[cfg(test)]
mod tests {
    use iced::{
        Point,
        advanced::renderer::Headless as _,
        widget::{Space, column, row},
    };
    use iced_runtime::{UserInterface, user_interface::Cache};

    use super::*;

    const ROOM: Size = Size::new(200.0, 300.0);

    /// Where the pieces of a view are: the boxes of everything laid out that
    /// takes room.
    fn places(layout: Layout<'_>, into: &mut Vec<Rectangle>) {
        let mut any = false;
        for child in layout.children() {
            any = true;
            places(child, into);
        }
        if !any && layout.bounds().height > 0.0 {
            into.push(layout.bounds());
        }
    }

    fn laid(view: Element<'_, ()>, renderer: &Renderer) -> (Size, Vec<Rectangle>) {
        let mut view = view;
        let mut tree = Tree::new(&view);
        let node = view.as_widget_mut().layout(
            &mut tree,
            renderer,
            &layout::Limits::new(Size::ZERO, ROOM),
        );
        let mut at = Vec::new();
        places(Layout::new(&node), &mut at);
        (node.size(), at)
    }

    fn renderer() -> Renderer {
        let made = Renderer::new(iced::Font::DEFAULT, iced::Pixels(16.0), None);
        iced::futures::executor::block_on(made).expect("a headless renderer")
    }

    /// Whoever is lit, each piece is where a plain column of plain rows made
    /// of those alone has it.
    #[test]
    fn what_is_lit_is_laid_out_as_if_the_rest_werent_there() {
        let renderer = renderer();
        let piece = |wide: u32, tall: u32| Space::new().width(wide).height(tall);
        for lit in 0..8_u32 {
            let on = |at: u32| lit & (1 << at) != 0;
            let mut own = Lit::column(4.0);
            let mut plain = column![].spacing(4);
            for at in 0..3 {
                let light = Light::from(on(at));
                let line = Lit::row(8.0)
                    .push(None, piece(36, 36))
                    .push(Some(light.clone()), piece(50 + at, 21))
                    .push(None, piece(14, 14));
                own = own.push((at != 1).then_some(light), line);
                let mut line = row![piece(36, 36)]
                    .spacing(8)
                    .align_y(iced::Alignment::Center);
                if on(at) {
                    line = line.push(piece(50 + at, 21));
                }
                if at == 1 || on(at) {
                    plain = plain.push(line.push(piece(14, 14)));
                }
            }
            let (own, plain) = (laid(own.into(), &renderer), laid(plain.into(), &renderer));
            assert_eq!(own, plain, "lit: {lit:03b}");
        }
    }

    /// A light that turns has its item come and go at the window's next
    /// redraw, with no message.
    #[test]
    fn a_light_that_turns_lays_its_item_out_at_the_next_redraw() {
        let mut renderer = renderer();
        let light = Light::from(false);
        let view: Element<'_, ()> = Lit::column(4.0)
            .push(Some(light.clone()), Space::new().width(10).height(10))
            .push(
                None,
                iced::widget::button(Space::new().width(10).height(10)).on_press(()),
            )
            .into();
        let mut ui = UserInterface::build(view, ROOM, Cache::default(), &mut renderer);
        for on in [true, false, true] {
            backcord_core::voice::turn([(&light, on)]);
            let mut messages = Vec::new();
            let _ = ui.update(
                &[iced::Event::Window(window::Event::RedrawRequested(
                    std::time::Instant::now(),
                ))],
                mouse::Cursor::Unavailable,
                &mut renderer,
                &mut iced::advanced::clipboard::Null,
                &mut messages,
            );
            assert!(messages.is_empty());
            // Its padding makes the button 20 px tall: at the top, or 14 px
            // under it while the light is on.
            let press = mouse::Event::ButtonPressed(mouse::Button::Left);
            let release = mouse::Event::ButtonReleased(mouse::Button::Left);
            let _ = ui.update(
                &[iced::Event::Mouse(press), iced::Event::Mouse(release)],
                mouse::Cursor::Available(Point::new(5.0, 30.0)),
                &mut renderer,
                &mut iced::advanced::clipboard::Null,
                &mut messages,
            );
            assert_eq!(messages.len(), usize::from(on), "lit: {on}");
        }
    }
}
