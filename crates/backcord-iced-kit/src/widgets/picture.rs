//! Pictures drawn one to one: [`Pic`].

use std::{rc::Rc, time::Instant};

use iced::{
    Element, Length, Rectangle, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget,
        image::Handle,
        layout, mouse, renderer,
        widget::{Operation, Tree, tree},
    },
    widget::{Container, container},
    window,
};
use iced_wgpu::swap::Shape;

use super::{
    Renderer, draw_picture, one_to_one,
    parts::{self, Painted},
    rail_motion,
};
use crate::icons::{self, Moves};

/// A picture drawn one to one (the patched renderer copies it in), with
/// round corners and an opacity. It takes `size` in the layout but may be
/// drawn elsewhere around it (`at`, from the layout's corner), as a
/// decoration overhangs its avatar. A frame of an icon that moves goes on to
/// the next ones by itself, each drawn alone ([`parts`]).
pub struct Pic {
    handle: Handle,
    size: Size,
    at: Rectangle,
    radius: [f32; 4],
    opacity: f32,
    /// A glow drawn under it, and how far it reaches out past it each side.
    halo: Option<(Handle, f32)>,
    /// The icon that moves it's a frame of.
    moves: Option<Moves>,
    exact: bool,
}

/// Of a picture that moves: when it was last drawn, and its part.
#[derive(Default)]
struct Plays {
    now: Option<Instant>,
    key: parts::Key,
}

impl Pic {
    pub fn new(handle: Handle, size: Size) -> Self {
        Self {
            moves: icons::moves(&handle),
            handle,
            size,
            at: Rectangle::with_size(size),
            radius: [0.0; 4],
            opacity: 1.0,
            halo: None,
            exact: false,
        }
    }

    /// The control it's on is pressed only right on it (`near::exact`): what
    /// deletes, or loses what was written.
    pub fn exact(mut self) -> Self {
        self.exact = true;
        self
    }

    /// A square picture, `side` across.
    pub fn square(handle: Handle, side: f32) -> Self {
        Self::new(handle, Size::new(side, side))
    }

    /// Centred in a box `side` across, as an icon on a button's face or a
    /// badge; the box can be styled further.
    pub fn boxed<'a, M: 'a>(self, side: impl Into<Length>) -> Container<'a, M, Theme, Renderer> {
        container(self).center(side)
    }

    pub fn at(mut self, at: Rectangle) -> Self {
        self.at = at;
        self
    }

    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = [radius; 4];
        self
    }

    pub fn radius_each(mut self, radius: [f32; 4]) -> Self {
        self.radius = radius;
        self
    }

    /// `halo` drawn under it, `pad` wider each side, out of the layout:
    /// it takes no more room.
    pub fn halo(mut self, halo: Handle, pad: f32) -> Self {
        self.halo = Some((halo, pad));
        self
    }

    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity;
        self
    }
}

impl<M> Widget<M, Theme, Renderer> for Pic {
    fn tag(&self) -> tree::Tag {
        if self.moves.is_some() {
            tree::Tag::of::<Plays>()
        } else {
            tree::Tag::stateless()
        }
    }

    fn state(&self) -> tree::State {
        if self.moves.is_some() {
            tree::State::new(Plays::default())
        } else {
            tree::State::None
        }
    }

    fn size(&self) -> Size<Length> {
        Size::new(
            Length::Fixed(self.size.width),
            Length::Fixed(self.size.height),
        )
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        _limits: &layout::Limits,
    ) -> layout::Node {
        layout::Node::new(self.size)
    }

    fn operate(
        &mut self,
        _tree: &mut Tree,
        layout: Layout<'_>,
        _renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        if self.exact {
            super::near::exact_face(layout.bounds(), operation);
        }
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &iced::Event,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        if let Some(moves) = &self.moves
            && icons::customs_play()
            && let iced::Event::Window(window::Event::RedrawRequested(now)) = event
        {
            let plays = tree.state.downcast_mut::<Plays>();
            plays.now = Some(*now);
            if viewport.intersects(&layout.bounds()) {
                let next = window::RedrawRequest::At(moves.shown(*now).1);
                parts::asks(&plays.key, shell, *now, next);
            }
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
        let bounds = self.at + Vector::new(layout.bounds().x, layout.bounds().y);
        if let Some((halo, pad)) = &self.halo {
            draw_picture(renderer, halo, bounds.expand(*pad), [0.0; 4], self.opacity);
        }
        let Some(moves) = self.moves.as_ref().filter(|_| icons::customs_play()) else {
            draw_picture(renderer, &self.handle, bounds, self.radius, self.opacity);
            return;
        };
        let plays = tree.state.downcast_ref::<Plays>();
        let (moves, radius) = (moves.clone(), self.radius);
        let opacity = self.opacity * rail_motion::bright();
        let paint = move |now| {
            let (frame, next) = moves.shown(now);
            let picture = one_to_one(frame, radius, opacity);
            Painted {
                shapes: vec![Shape::Image(picture, bounds, bounds)],
                due: Some(next),
            }
        };
        let shapes = paint(plays.now.unwrap_or_else(Instant::now)).shapes;
        parts::draw(&plays.key, renderer, shapes, || Rc::new(paint));
    }
}

impl<'a, M: 'a> From<Pic> for Element<'a, M> {
    fn from(picture: Pic) -> Self {
        Element::new(picture)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::{
        icons::{CUSTOM_SIDE, Custom},
        widgets::parts::rehearsal::Rehearsal,
    };

    fn icon() -> Pic {
        let side = (CUSTOM_SIDE * CUSTOM_SIDE) as usize;
        let frame = |shade: u8| (vec![shade; side * 4], Duration::from_millis(40));
        let custom = Custom::new(vec![frame(80), frame(255)]).expect("two frames");
        let moves = Moves::new(custom, 16);
        Pic {
            moves: Some(moves.clone()),
            ..Pic::square(moves.shown(Instant::now()).0, 16.0)
        }
    }

    /// One's own animated icon shows each frame at its time with nothing else
    /// of the window drawn, no view built and no timer.
    #[test]
    fn an_icon_that_moves_does_so_alone() {
        icons::set_customs_play(true);
        let mut window = Rehearsal::default();
        let drawn = window.draws::<()>(icon(), Size::new(50.0, 50.0), None);
        assert_eq!(drawn.whole, window::RedrawRequest::Wait);
        let mut due = drawn.parts.expect("its next frame");
        assert!(due <= drawn.now + Duration::from_millis(40));
        for _ in 0..3 {
            let (new, next) = window.frame(due).expect("no whole frame");
            assert!(matches!(&new[..], [shapes] if shapes.len() == 1));
            let next = next.expect("it goes on");
            assert_eq!(next, due + Duration::from_millis(40), "at its own pace");
            due = next;
        }
    }

    #[test]
    fn an_icon_holds_still_while_pictures_do() {
        icons::set_customs_play(false);
        let mut window = Rehearsal::default();
        let drawn = window.draws::<()>(icon(), Size::new(50.0, 50.0), None);
        assert_eq!(drawn.whole, window::RedrawRequest::Wait);
        assert_eq!(drawn.parts, None);
    }
}
