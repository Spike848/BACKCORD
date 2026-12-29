//! The parts of this account's stream that nobody watching can read: boxes
//! drawn by hand over its large tile, moved, sized and taken away there. The
//! worker smears what's in them before a picture leaves (`backcord_core`'s
//! `stream_worker/areas.rs`), so the tile shows them as viewers get them. They
//! stay when something else is shared, and end with the stream.

use std::sync::{Arc, Weak};

use backcord_core::{
    application::Action,
    frames::Frames,
    on_air::{Area, MOST_AREAS, View},
    voice::Command,
};
use backcord_iced_kit::i18n::tr;
use iced::{
    Border, Color, Element, Event as Input, Length, Padding, Point, Rectangle, Size, Task, Theme,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse, renderer,
        widget::{Tree, tree},
    },
    widget::{container, stack, text},
};

use super::{BOARD_BAR, Focus, OWN_SCREEN, aim::shown as shown_in, draw};
use crate::{
    app::{App, Message},
    call::board,
    pictures::Icon,
    widgets::Renderer,
};

/// How near a side, in pixels, the pointer takes hold of it.
const REACH: f32 = 8.0;
/// The least of the picture a box is across and down: less is a click.
const LEAST: f32 = 0.01;

#[derive(Clone, Debug)]
pub enum Event {
    /// The boxes can be drawn, over this account's large tile, or are done
    /// with; what they hide stays hidden.
    Open(bool),
    /// These are hidden now.
    Hide(Vec<Area>),
}

/// The areas hidden in this account's stream; none as each starts.
#[derive(Default)]
pub struct Areas {
    /// They're being drawn.
    pub on: bool,
    hidden: Vec<Area>,
    /// The stream they're of.
    of: Weak<Frames>,
}

impl Areas {
    pub fn count(&self) -> usize {
        self.hidden.len()
    }
}

/// The boxes are being drawn, over a stream that shows.
pub fn shown(app: &App) -> bool {
    app.call.areas.on && draw::offered(app)
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    follow(app);
    match event {
        Event::Open(true) => {
            if !draw::offered(app) {
                return Task::none();
            }
            crate::call::popups::close_popup(app);
            // One of them has the pointer.
            let closed = if app.call.drawing.on {
                draw::update(app, draw::Event::Open(false))
            } else {
                Task::none()
            };
            app.client.dispatch(Action::GoToCall);
            // This window's own zoom would move the picture from under them.
            app.video.zoom_to(OWN_SCREEN, 1.0, (0.0, 0.0));
            app.call.focus = Some(Focus::OwnScreen);
            super::place_videos(app);
            let sharing = app.client.state().voice.sharing.as_ref();
            app.call.areas.of =
                sharing.map_or_else(Weak::new, |sharing| Arc::downgrade(&sharing.frames));
            app.call.areas.on = true;
            Task::batch([closed, app.sync()])
        }
        Event::Open(false) => {
            app.call.areas.on = false;
            Task::none()
        }
        Event::Hide(hidden) => {
            let sharing = app.client.state().voice.sharing.as_ref();
            let Some(of) = sharing.map(|sharing| Arc::downgrade(&sharing.frames)) else {
                return Task::none();
            };
            let areas = &mut app.call.areas;
            areas.of = of;
            areas.hidden.clone_from(&hidden);
            app.client
                .dispatch(Action::Voice(Command::StreamAreas(hidden)));
            app.sync()
        }
    }
}

/// After the call or its large tile changed: they end with their stream,
/// and aren't drawn over another tile.
pub fn follow(app: &mut App) {
    if !app.call.areas.on && app.call.areas.hidden.is_empty() {
        return;
    }
    let sharing = app.client.state().voice.sharing.as_ref();
    let of = sharing.map(|sharing| Arc::downgrade(&sharing.frames));
    let large = app.call.focus == Some(Focus::OwnScreen);
    let areas = &mut app.call.areas;
    let same = of.is_some_and(|of| Weak::ptr_eq(&of, &areas.of));
    if !same {
        areas.hidden.clear();
    }
    areas.on &= large && same;
}

/// The large tile's picture with the boxes over it, and what they need
/// unless the call's controls are `away`.
pub(super) fn over<'a>(
    app: &'a App,
    framed: Element<'a, Message>,
    width: f32,
    away: bool,
) -> Element<'a, Message> {
    let told = |event| Message::Call(crate::call::Event::Areas(event));
    let hidden = &app.call.areas.hidden;
    let sharing = app.client.state().voice.sharing.as_ref();
    let mut layers = stack![framed];
    if !app.video.zoomed(OWN_SCREEN)
        && let Some((_, picture)) = app.video.frame(OWN_SCREEN)
    {
        let view = sharing.and_then(|sharing| sharing.showing.view);
        layers = layers.push(Boxes {
            areas: hidden,
            view: view.unwrap_or(View::WHOLE).bounded(),
            picture,
            on_change: Box::new(move |areas| told(Event::Hide(areas))),
        });
    }
    if away {
        return layers.into();
    }
    let look = app.look();
    let some = !hidden.is_empty();
    let less = some.then(|| {
        let left = hidden[..hidden.len() - 1].to_vec();
        told(Event::Hide(left))
    });
    let none = some.then(|| told(Event::Hide(Vec::new())));
    let hint = if hidden.len() < MOST_AREAS {
        tr("Drag over what nobody should see; right-click a box to remove it")
    } else {
        tr("There's no room for another box")
    };
    let hint = container(text(hint).size(13).color(Color::WHITE)).padding([7, 10]);
    let buttons = vec![
        hint.into(),
        board::icon(look, Icon::Undo, tr("Remove the last box"), false, less),
        board::icon(look, Icon::Trash, tr("Remove every box"), false, none),
        board::icon(
            look,
            Icon::X,
            tr("Done"),
            false,
            Some(told(Event::Open(false))),
        ),
    ];
    let bar = container(board::glass(buttons, (width - 32.0).max(80.0)))
        .center_x(Length::Fill)
        .padding(Padding {
            top: BOARD_BAR,
            ..Padding::from([0, 16])
        });
    layers.push(bar).into()
}

/// The boxes over the picture, for the pointer to draw, move and size.
struct Boxes<'a, M> {
    areas: &'a [Area],
    /// The part of the source the picture has.
    view: View,
    /// The picture's size, which shows whole in the tile.
    picture: (u32, u32),
    on_change: Box<dyn Fn(Vec<Area>) -> M + 'a>,
}

/// What a drag does to its box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Grip {
    /// Draws it, from where the drag began.
    New,
    Move,
    /// Moves these sides alone: across, the left one if first or the right
    /// one if second; down, the top or the bottom.
    Sides((bool, bool), (bool, bool)),
}

#[derive(Clone, Copy, Debug)]
struct Drag {
    grip: Grip,
    /// Which of them, one past the last for a new one.
    index: usize,
    /// The box and the pointer as it began, and the box now.
    was: Area,
    from: (f32, f32),
    now: Area,
}

#[derive(Default)]
struct State {
    drag: Option<Drag>,
}

/// What the pointer `at` a place takes hold of in `area`, `reach` from its
/// sides across and down; none outside it.
fn grip(area: Area, at: (f32, f32), reach: (f32, f32)) -> Option<Grip> {
    let along = |start: f32, end: f32, at: f32, reach: f32| {
        if at < start - reach || at > end + reach {
            return None;
        }
        // A third of a small one is left to move it by.
        let inside = reach.min((end - start) / 3.0);
        let far = at > end - inside;
        Some((at < start + inside && !far, far))
    };
    let across = along(area.left, area.right, at.0, reach.0)?;
    let down = along(area.top, area.bottom, at.1, reach.1)?;
    if [across, down] == [(false, false); 2] {
        return Some(Grip::Move);
    }
    Some(Grip::Sides(across, down))
}

/// The box once `drag` has gone on to `to`.
fn dragged(drag: Drag, to: (f32, f32)) -> Area {
    let (was, by) = (drag.was, (to.0 - drag.from.0, to.1 - drag.from.1));
    match drag.grip {
        Grip::New => Area {
            left: drag.from.0,
            top: drag.from.1,
            right: to.0,
            bottom: to.1,
        },
        Grip::Move => {
            let across = by.0.clamp(-was.left, 1.0 - was.right);
            let down = by.1.clamp(-was.top, 1.0 - was.bottom);
            Area {
                left: was.left + across,
                top: was.top + down,
                right: was.right + across,
                bottom: was.bottom + down,
            }
        }
        Grip::Sides((left, right), (top, bottom)) => {
            let moved = |held: bool, side: f32, by: f32| if held { side + by } else { side };
            Area {
                left: moved(left, was.left, by.0).min(was.right - LEAST),
                top: moved(top, was.top, by.1).min(was.bottom - LEAST),
                right: moved(right, was.right, by.0).max(was.left + LEAST),
                bottom: moved(bottom, was.bottom, by.1).max(was.top + LEAST),
            }
        }
    }
    .bounded()
}

impl<M> Boxes<'_, M> {
    /// Where a place on the screen is in the source, the picture in `place`.
    fn spot(&self, at: Point, place: Rectangle) -> (f32, f32) {
        let along = |at: f32, start: f32, length: f32, middle: f32| {
            let part = ((at - start) / length).clamp(0.0, 1.0);
            (middle + (part - 0.5) / self.view.zoom).clamp(0.0, 1.0)
        };
        (
            along(at.x, place.x, place.width, self.view.x),
            along(at.y, place.y, place.height, self.view.y),
        )
    }

    /// Where a box is on the screen.
    fn on_screen(&self, area: Area, place: Rectangle) -> Rectangle {
        let along = |side: f32, start: f32, length: f32, middle: f32| {
            start + ((side - middle) * self.view.zoom + 0.5) * length
        };
        let left = along(area.left, place.x, place.width, self.view.x);
        let top = along(area.top, place.y, place.height, self.view.y);
        let right = along(area.right, place.x, place.width, self.view.x);
        let bottom = along(area.bottom, place.y, place.height, self.view.y);
        Rectangle::new(Point::new(left, top), Size::new(right - left, bottom - top))
    }

    /// What the pointer at `at` takes hold of: the box drawn last first.
    fn held(&self, at: (f32, f32), place: Rectangle) -> Option<(usize, Grip)> {
        let reach = (
            REACH / (place.width * self.view.zoom),
            REACH / (place.height * self.view.zoom),
        );
        let mut areas = self.areas.iter().enumerate().rev();
        areas.find_map(|(index, area)| Some((index, grip(*area, at, reach)?)))
    }

    /// Ends the drag where it is; whether there was one.
    fn finish(&self, state: &mut State, shell: &mut Shell<'_, M>) -> bool {
        let Some(drag) = state.drag.take() else {
            return false;
        };
        shell.request_redraw();
        let (area, mut areas) = (drag.now, self.areas.to_vec());
        match areas.get_mut(drag.index) {
            Some(kept) if *kept == area => return true,
            Some(kept) => *kept = area,
            None if area.right - area.left < LEAST || area.bottom - area.top < LEAST => {
                return true;
            }
            None => areas.push(area),
        }
        shell.publish((self.on_change)(areas));
        true
    }
}

impl<M> Widget<M, Theme, Renderer> for Boxes<'_, M> {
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
        event: &Input,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        _viewport: &Rectangle,
    ) {
        let place = shown_in(layout.bounds(), self.picture);
        let state = tree.state.downcast_mut::<State>();
        match event {
            Input::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let Some(at) = cursor.position_over(place) else {
                    return;
                };
                shell.capture_event();
                let from = self.spot(at, place);
                let (index, grip) = match self.held(from, place) {
                    Some(held) => held,
                    None if self.areas.len() < MOST_AREAS => (self.areas.len(), Grip::New),
                    None => return,
                };
                let was = self.areas.get(index).copied().unwrap_or(Area {
                    left: from.0,
                    top: from.1,
                    right: from.0,
                    bottom: from.1,
                });
                state.drag = Some(Drag {
                    grip,
                    index,
                    was,
                    from,
                    now: was,
                });
                shell.request_redraw();
            }
            Input::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right))
                if state.drag.is_none() =>
            {
                let Some(at) = cursor.position_over(place) else {
                    return;
                };
                if let Some((index, _)) = self.held(self.spot(at, place), place) {
                    let mut areas = self.areas.to_vec();
                    areas.remove(index);
                    shell.publish((self.on_change)(areas));
                    shell.capture_event();
                }
            }
            Input::Mouse(mouse::Event::CursorMoved { position }) => {
                let to = self.spot(*position, place);
                if let Some(drag) = &mut state.drag {
                    let now = dragged(*drag, to);
                    if now != drag.now {
                        drag.now = now;
                        shell.request_redraw();
                    }
                }
            }
            Input::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if self.finish(state, shell) {
                    shell.capture_event();
                }
            }
            // Let go of over another window, the button says nothing here.
            Input::Window(iced::window::Event::Unfocused) => {
                self.finish(state, shell);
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
        use mouse::Interaction;
        let place = shown_in(layout.bounds(), self.picture);
        let drag = tree.state.downcast_ref::<State>().drag;
        let over = cursor.position_over(place);
        if drag.is_none() && over.is_none() {
            return Interaction::None;
        }
        let under = || over.and_then(|at| self.held(self.spot(at, place), place));
        let held = match drag {
            Some(drag) => Some(drag.grip),
            None => under().map(|(_, grip)| grip),
        };
        match held {
            None if self.areas.len() >= MOST_AREAS => Interaction::Idle,
            None | Some(Grip::New) => Interaction::Crosshair,
            Some(Grip::Move) if drag.is_some() => Interaction::Grabbing,
            Some(Grip::Move) => Interaction::Grab,
            Some(Grip::Sides(_, (false, false))) => Interaction::ResizingHorizontally,
            Some(Grip::Sides((false, false), _)) => Interaction::ResizingVertically,
            // From the first corner to the last, or the other way.
            Some(Grip::Sides((left, _), (top, _))) if left == top => {
                Interaction::ResizingDiagonallyDown
            }
            Some(Grip::Sides(..)) => Interaction::ResizingDiagonallyUp,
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
        viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        let place = shown_in(layout.bounds(), self.picture);
        let drag = tree.state.downcast_ref::<State>().drag;
        let Some(seen) = place.intersection(viewport) else {
            return;
        };
        if self.areas.is_empty() && drag.is_none() {
            return;
        }
        let new = drag.filter(|drag| drag.index >= self.areas.len());
        renderer.with_layer(seen, |renderer| {
            let kept = self.areas.iter().enumerate().map(|(index, area)| {
                let held = drag.filter(|drag| drag.index == index);
                (held.map_or(*area, |drag| drag.now), held.is_some())
            });
            for (area, held) in kept.chain(new.map(|drag| (drag.now, true))) {
                let bounds = self.on_screen(area, place);
                // A dark line round a white one, which reads on any picture;
                // darker inside while it's drawn, till the picture has it.
                let inside = if held { 0.45 } else { 0.0 };
                for (bounds, ink, alpha) in [
                    (bounds.expand(1.0), Color::BLACK, 0.0),
                    (bounds, Color::WHITE, inside),
                ] {
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds,
                            border: Border {
                                color: Color { a: 0.85, ..ink },
                                width: 1.5,
                                radius: 3.0.into(),
                            },
                            ..Default::default()
                        },
                        Color::from_rgba(0.0, 0.0, 0.0, alpha),
                    );
                }
            }
        });
    }
}

impl<'a, M: 'a> From<Boxes<'a, M>> for Element<'a, M, Theme, Renderer> {
    fn from(boxes: Boxes<'a, M>) -> Self {
        Element::new(boxes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOX: Area = Area {
        left: 0.25,
        top: 0.25,
        right: 0.5,
        bottom: 0.75,
    };
    const NEAR: (f32, f32) = (0.02, 0.02);

    fn drag(grip: Grip, from: (f32, f32), to: (f32, f32)) -> Area {
        let (index, was) = (0, BOX);
        dragged(
            Drag {
                grip,
                index,
                was,
                from,
                now: was,
            },
            to,
        )
    }

    #[test]
    fn a_box_is_held_by_its_middle_its_sides_and_its_corners() {
        assert_eq!(grip(BOX, (0.4, 0.5), NEAR), Some(Grip::Move));
        let left = Grip::Sides((true, false), (false, false));
        assert_eq!(grip(BOX, (0.24, 0.5), NEAR), Some(left));
        let corner = Grip::Sides((false, true), (false, true));
        assert_eq!(grip(BOX, (0.51, 0.76), NEAR), Some(corner));
        assert_eq!(grip(BOX, (0.6, 0.5), NEAR), None);
        // One smaller than the reach can still be moved.
        let small = Area {
            right: 0.26,
            bottom: 0.26,
            ..BOX
        };
        assert_eq!(grip(small, (0.255, 0.255), NEAR), Some(Grip::Move));
    }

    #[test]
    fn a_drag_draws_moves_and_sizes_inside_the_picture() {
        // Drawn backwards, it's the same box.
        assert_eq!(drag(Grip::New, (0.5, 0.75), (0.25, 0.25)), BOX);
        let moved = drag(Grip::Move, (0.4, 0.4), (1.0, 0.4));
        assert_eq!((moved.left, moved.right), (0.75, 1.0), "at the edge");
        assert_eq!((moved.top, moved.bottom), (0.25, 0.75));
        let left = Grip::Sides((true, false), (false, false));
        let wider = drag(left, (0.25, 0.5), (0.125, 0.9));
        assert_eq!(wider, Area { left: 0.125, ..BOX });
        let through = drag(left, (0.25, 0.5), (0.9, 0.5));
        assert!(through.left < through.right, "never turned inside out");
        assert_eq!(through.right, BOX.right);
    }

    #[test]
    fn a_box_shows_where_it_hides_however_near_viewers_are() {
        let place = Rectangle::new(Point::new(10.0, 20.0), Size::new(800.0, 400.0));
        for (x, y, zoom) in [(0.5, 0.5, 1.0), (0.375, 0.5, 2.0)] {
            let boxes = Boxes::<()> {
                areas: &[BOX],
                view: View { x, y, zoom },
                picture: (800, 400),
                on_change: Box::new(|_| ()),
            };
            let shows = boxes.on_screen(BOX, place);
            assert_eq!(boxes.spot(shows.position(), place), (0.25, 0.25));
            let middle = boxes.spot(shows.center(), place);
            assert_eq!(boxes.held(middle, place), Some((0, Grip::Move)));
        }
    }
}
