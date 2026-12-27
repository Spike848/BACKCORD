//! A picture that zooms and pans inside its box: [`Zoomed`], the picture
//! viewer's. The picture already loaded is drawn larger by the renderer,
//! with no copy made at each size.

use iced::{
    Element, Length, Point, Rectangle, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget,
        image::{self as raster, Handle},
        layout, mouse, renderer,
        widget::{Tree, tree},
    },
    touch,
};

use super::Renderer;

/// How far the pointer may move between press and release for a click.
const CLICK_SLOP: f32 = 4.0;

/// `handle` drawn `fitted` times `zoom` across, its middle `pan` from
/// the middle of a box `size` across, cut to the box. The wheel says how
/// many notches it turned (up zooms in) and where the pointer was, from
/// the box's middle; a click says where it was; a drag, once zoomed, moves
/// the picture as the pointer goes and says where it was left.
pub struct Zoomed<'a, M> {
    /// None draws nothing: the picture drawn under it, fitted.
    handle: Option<Handle>,
    fitted: Size,
    zoom: f32,
    pan: Vector,
    size: Size,
    /// Says where the picture is all along a drag ([`Self::live`]).
    live: bool,
    on_wheel: Box<dyn Fn(f32, Vector) -> M + 'a>,
    on_click: Box<dyn Fn(Vector) -> M + 'a>,
    on_pan: Box<dyn Fn(Vector) -> M + 'a>,
}

impl<'a, M> Zoomed<'a, M> {
    #[allow(clippy::too_many_arguments, reason = "each is one of its parts")]
    pub fn new(
        handle: Option<Handle>,
        fitted: Size,
        size: Size,
        zoom: f32,
        pan: Vector,
        on_wheel: impl Fn(f32, Vector) -> M + 'a,
        on_click: impl Fn(Vector) -> M + 'a,
        on_pan: impl Fn(Vector) -> M + 'a,
    ) -> Self {
        Self {
            handle,
            fitted,
            zoom,
            pan,
            size,
            live: false,
            on_wheel: Box::new(on_wheel),
            on_click: Box::new(on_click),
            on_pan: Box::new(on_pan),
        }
    }

    /// Says where a drag has the picture as it goes, not only where it was
    /// left: for one drawn under it, which plays.
    pub fn live(mut self) -> Self {
        self.live = true;
        self
    }

    /// Where a drag in a box `bounds` across has the picture now.
    fn dragged(&self, state: &State, bounds: Size) -> Vector {
        // Told all along, `pan` has what was dragged so far.
        let from = if self.live { state.began } else { self.pan };
        held_pan(from + state.moved, self.drawn(), bounds)
    }

    /// The picture's size as drawn.
    fn drawn(&self) -> Size {
        Size::new(
            self.fitted.width * self.zoom,
            self.fitted.height * self.zoom,
        )
    }
}

/// `pan` held so a picture `drawn` across never leaves a gap at an edge
/// of a box `size` across that it's larger than, and stays centred along
/// a side it's smaller than.
pub fn held_pan(pan: Vector, drawn: Size, size: Size) -> Vector {
    let reach = |drawn: f32, side: f32| ((drawn - side) / 2.0).max(0.0);
    let (x, y) = (
        reach(drawn.width, size.width),
        reach(drawn.height, size.height),
    );
    Vector::new(pan.x.clamp(-x, x), pan.y.clamp(-y, y))
}

/// Where the button went down, and how far the picture has moved since.
#[derive(Default)]
struct State {
    pressed: Option<Point>,
    dragged: bool,
    moved: Vector,
    /// The picture's place as the button went down.
    began: Vector,
}

impl<M> Widget<M, Theme, Renderer> for Zoomed<'_, M> {
    fn size(&self) -> Size<Length> {
        Size::new(
            Length::Fixed(self.size.width),
            Length::Fixed(self.size.height),
        )
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, _: &layout::Limits) -> layout::Node {
        layout::Node::new(self.size)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &iced::Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        let bounds = layout.bounds();
        let from_middle = |at: Point| at - bounds.center();
        // A finger is held back by `near` until it drags.
        if matches!(event, iced::Event::Touch(_)) && !super::near::fingers() {
            return;
        }
        match event {
            iced::Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                let Some(at) = cursor.position_over(bounds) else {
                    return;
                };
                let notches = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => *y,
                    mouse::ScrollDelta::Pixels { y, .. } => *y / 100.0,
                };
                if notches != 0.0 {
                    shell.publish((self.on_wheel)(notches, from_middle(at)));
                    shell.capture_event();
                }
            }
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            | iced::Event::Touch(touch::Event::FingerPressed { .. }) => {
                if let Some(at) = cursor.position_over(bounds) {
                    super::near::follows();
                    state.pressed = Some(at);
                    state.dragged = false;
                    state.moved = Vector::ZERO;
                    state.began = self.pan;
                    shell.capture_event();
                }
            }
            iced::Event::Mouse(mouse::Event::CursorMoved { .. })
            | iced::Event::Touch(touch::Event::FingerMoved { .. }) => {
                // In the space the press was taken in, not the window's.
                let (Some(from), Some(position)) = (state.pressed, cursor.land().position()) else {
                    return;
                };
                let moved = position - from;
                if !state.dragged && moved.x.hypot(moved.y) > CLICK_SLOP {
                    state.dragged = true;
                }
                if state.dragged && self.zoom > 1.0 {
                    state.moved = moved;
                    if self.live {
                        shell.publish((self.on_pan)(self.dragged(state, bounds.size())));
                    } else {
                        shell.request_redraw();
                    }
                }
            }
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | iced::Event::Touch(
                touch::Event::FingerLifted { .. } | touch::Event::FingerLost { .. },
            ) => {
                let Some(from) = state.pressed.take() else {
                    return;
                };
                if state.dragged {
                    if self.zoom > 1.0 {
                        let pan = self.dragged(state, bounds.size());
                        shell.publish((self.on_pan)(pan));
                    }
                } else {
                    shell.publish((self.on_click)(from_middle(from)));
                }
                state.dragged = false;
                state.moved = Vector::ZERO;
                shell.capture_event();
            }
            // The release may go to another window: the picture is left
            // where it is, and it's no click.
            iced::Event::Window(iced::window::Event::Unfocused) => {
                if state.pressed.take().is_some() && state.dragged && self.zoom > 1.0 {
                    let pan = self.dragged(state, bounds.size());
                    shell.publish((self.on_pan)(pan));
                }
                state.dragged = false;
                state.moved = Vector::ZERO;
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
        if state.dragged && self.zoom > 1.0 {
            mouse::Interaction::Grabbing
        } else if !cursor.is_over(layout.bounds()) {
            mouse::Interaction::default()
        } else if self.zoom > 1.0 {
            mouse::Interaction::Grab
        } else {
            mouse::Interaction::ZoomIn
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
        use iced::advanced::image::Renderer as _;
        let Some(handle) = &self.handle else {
            return;
        };
        let state = tree.state.downcast_ref::<State>();
        let bounds = layout.bounds();
        let drawn = self.drawn();
        let pan = held_pan(self.pan + state.moved, drawn, bounds.size());
        let middle = bounds.center() + pan;
        let at = Rectangle::new(
            Point::new(
                (middle.x - drawn.width / 2.0).round(),
                (middle.y - drawn.height / 2.0).round(),
            ),
            drawn,
        );
        iced::advanced::Renderer::with_layer(renderer, bounds, |renderer| {
            renderer.draw_image(
                raster::Image {
                    handle: handle.clone(),
                    filter_method: raster::FilterMethod::Linear,
                    rotation: iced::Radians(0.0),
                    border_radius: iced::border::Radius::default(),
                    opacity: 1.0,
                    snap: true,
                },
                at,
                bounds,
            );
        });
    }
}

impl<'a, M: 'a> From<Zoomed<'a, M>> for Element<'a, M> {
    fn from(zoomed: Zoomed<'a, M>) -> Self {
        Element::new(zoomed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_dragged_as_the_window_loses_the_focus_is_left_there() {
        let size = Size::new(100.0, 100.0);
        let zoomed = Zoomed::new(
            None,
            size,
            size,
            2.0,
            Vector::ZERO,
            |_, at| at,
            |at| at,
            |pan| pan,
        );
        let mut ui = iced_test::Simulator::with_size(iced::Settings::default(), size, zoomed);
        ui.point_at(Point::new(10.0, 10.0));
        ui.simulate([iced::Event::Mouse(mouse::Event::ButtonPressed(
            mouse::Button::Left,
        ))]);
        let position = Point::new(30.0, 10.0);
        ui.point_at(position);
        ui.simulate([
            iced::Event::Mouse(mouse::Event::CursorMoved { position }),
            iced::Event::Window(iced::window::Event::Unfocused),
        ]);
        let position = Point::new(50.0, 10.0);
        ui.point_at(position);
        ui.simulate([
            iced::Event::Mouse(mouse::Event::CursorMoved { position }),
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
        ]);
        let said: Vec<Vector> = ui.into_messages().collect();
        assert_eq!(said, [Vector::new(20.0, 0.0)]);
    }

    /// One that plays under it follows the drag: each move says where it is,
    /// from where it was as the drag began.
    #[test]
    fn a_live_drag_says_where_the_picture_is_all_along() {
        let size = Size::new(100.0, 100.0);
        let zoomed = Zoomed::new(
            None,
            size,
            size,
            2.0,
            Vector::new(5.0, 0.0),
            |_, at| at,
            |at| at,
            |pan| pan,
        )
        .live();
        let mut ui = iced_test::Simulator::with_size(iced::Settings::default(), size, zoomed);
        ui.point_at(Point::new(10.0, 10.0));
        ui.simulate([iced::Event::Mouse(mouse::Event::ButtonPressed(
            mouse::Button::Left,
        ))]);
        for x in [20.0, 30.0] {
            let position = Point::new(x, 10.0);
            ui.point_at(position);
            ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved { position })]);
        }
        let said: Vec<Vector> = ui.into_messages().collect();
        assert_eq!(said, [Vector::new(15.0, 0.0), Vector::new(25.0, 0.0)]);
    }

    #[test]
    fn a_zoomed_picture_is_held_against_the_edges_of_its_box() {
        let size = Size::new(100.0, 100.0);
        // Twice the box across, it may move half the box either way.
        let drawn = Size::new(200.0, 80.0);
        assert_eq!(
            held_pan(Vector::new(80.0, 30.0), drawn, size),
            Vector::new(50.0, 0.0)
        );
        assert_eq!(
            held_pan(Vector::new(-20.0, -5.0), drawn, size),
            Vector::new(-20.0, 0.0)
        );
    }
}
