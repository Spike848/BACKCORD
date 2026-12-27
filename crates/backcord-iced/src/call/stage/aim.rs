//! Zoom for viewers, over this account's own screen on the stage: the wheel
//! and a drag choose the part of it that who watches sees, larger, in place
//! of this window's own zoom. The picture under it is the one they get.

use std::time::{Duration, Instant};

use backcord_core::on_air::View;
use iced::{
    Element, Event, Length, Point, Rectangle, Size, Theme,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse, renderer,
        widget::{Tree, tree},
    },
};

use crate::widgets::Renderer;

/// How often a drag says where it is, at most: a frame of the stream.
const TOLD_EVERY: Duration = Duration::from_millis(16);
/// How long what was chosen here goes before what the call says it is, which
/// comes back a little after.
const SETTLES: Duration = Duration::from_millis(500);

pub struct Aim<'a, M> {
    view: View,
    /// The picture's size, which shows whole in the tile.
    picture: (u32, u32),
    on_view: Box<dyn Fn(View) -> M + 'a>,
}

impl<'a, M> Aim<'a, M> {
    pub fn new(view: View, picture: (u32, u32), on_view: impl Fn(View) -> M + 'a) -> Self {
        Self {
            view,
            picture,
            on_view: Box::new(on_view),
        }
    }
}

#[derive(Default)]
struct State {
    /// The part chosen here, until the call says the same.
    view: Option<View>,
    dragging: Option<Point>,
    told: Option<Instant>,
    /// The drag went on since it was last told.
    owed: bool,
}

/// Where a picture of `size` shows in `tile`, whole, bars beside it.
pub(super) fn shown(tile: Rectangle, size: (u32, u32)) -> Rectangle {
    let (width, height) = (size.0.max(1) as f32, size.1.max(1) as f32);
    let scale = (tile.width / width).min(tile.height / height);
    let room = Size::new((width * scale).max(1.0), (height * scale).max(1.0));
    Rectangle::new(
        Point::new(
            tile.x + (tile.width - room.width) / 2.0,
            tile.y + (tile.height - room.height) / 2.0,
        ),
        room,
    )
}

impl<M> Widget<M, Theme, Renderer> for Aim<'_, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.max())
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        _viewport: &Rectangle,
    ) {
        let tile = layout.bounds();
        let picture = shown(tile, self.picture);
        let state = tree.state.downcast_mut::<State>();
        let settled = state.told.is_none_or(|at| at.elapsed() >= SETTLES);
        if state.dragging.is_none() && settled && !state.owed {
            state.view = None;
        }
        let view = state.view.unwrap_or(self.view);
        match event {
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                let Some(at) = cursor.position_over(tile) else {
                    return;
                };
                let turns = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => *y,
                    mouse::ScrollDelta::Pixels { y, .. } => *y / 40.0,
                };
                let at = (
                    ((at.x - picture.x) / picture.width).clamp(0.0, 1.0),
                    ((at.y - picture.y) / picture.height).clamp(0.0, 1.0),
                );
                let next = view.wheeled(at, turns);
                if next != view {
                    state.view = Some(next);
                    state.owed = true;
                    self.tell(state, shell, false);
                }
                shell.capture_event();
            }
            // At the whole there's nothing to drag: the press is the tile's.
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) if view.zoom > 1.0 => {
                if let Some(at) = cursor.position_over(tile) {
                    state.dragging = Some(at);
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                let Some(last) = state.dragging else {
                    return;
                };
                let next = view.dragged((
                    (position.x - last.x) / picture.width,
                    (position.y - last.y) / picture.height,
                ));
                state.dragging = Some(*position);
                state.view = Some(next);
                state.owed |= next != view;
                self.tell(state, shell, false);
                shell.capture_event();
            }
            Event::Window(iced::window::Event::RedrawRequested(_)) => {
                self.tell(state, shell, false);
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                if state.dragging.is_some() =>
            {
                state.dragging = None;
                self.tell(state, shell, true);
                shell.capture_event();
            }
            // Let go of over another window, the button says nothing here.
            Event::Window(iced::window::Event::Unfocused) if state.dragging.is_some() => {
                state.dragging = None;
                self.tell(state, shell, true);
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
        let state = tree.state.downcast_ref::<State>();
        if state.dragging.is_some() {
            mouse::Interaction::Grabbing
        } else if cursor.is_over(layout.bounds()) && state.view.unwrap_or(self.view).zoom > 1.0 {
            mouse::Interaction::Grab
        } else {
            mouse::Interaction::None
        }
    }

    fn draw(
        &self,
        _tree: &Tree,
        _renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        _layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
    }
}

impl<M> Aim<'_, M> {
    /// Says where a drag is once it's due, or `now`; before, it asks for the
    /// window's next frame, to say it then.
    fn tell(&self, state: &mut State, shell: &mut Shell<'_, M>, now: bool) {
        let Some(view) = state.view.filter(|_| state.owed) else {
            return;
        };
        if now || state.told.is_none_or(|at| at.elapsed() >= TOLD_EVERY) {
            state.told = Some(Instant::now());
            state.owed = false;
            shell.publish((self.on_view)(view));
        } else {
            shell.request_redraw();
        }
    }
}

impl<'a, M: 'a> From<Aim<'a, M>> for Element<'a, M, Theme, Renderer> {
    fn from(aim: Aim<'a, M>) -> Self {
        Element::new(aim)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_shows_whole_in_the_middle_of_its_tile() {
        let tile = Rectangle::new(Point::new(10.0, 20.0), Size::new(400.0, 400.0));
        let wide = shown(tile, (1920, 1080));
        assert_eq!((wide.x, wide.width, wide.height), (10.0, 400.0, 225.0));
        assert_eq!(wide.y, 20.0 + 87.5);
        // None known yet doesn't divide by nothing.
        assert!(shown(tile, (0, 0)).width > 0.0);
    }
}
