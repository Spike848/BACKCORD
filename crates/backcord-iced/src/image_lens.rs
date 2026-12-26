//! Image Lens, in Plugins: with Alt held over the image viewer's picture,
//! a square that shows what's under the pointer enlarged. It lies over
//! the picture and takes nothing from it but the wheel while Alt is held,
//! which changes how much it enlarges.

use iced::{
    Color, Element, Length, Point, Rectangle, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget,
        image::{self as raster, Handle},
        layout, mouse, renderer,
        widget::{Tree, tree},
    },
    keyboard,
};

type Renderer = iced::Renderer;

/// The least and most it enlarges, and what it does unless told.
pub const LEAST: f32 = 1.5;
pub const MOST: f32 = 10.0;
pub const USUAL: f32 = 3.0;
/// How many pixels across the lens is: the least, the most, the usual.
pub const SMALLEST: f32 = 80.0;
pub const LARGEST: f32 = 600.0;
pub const USUAL_SIZE: f32 = 220.0;

/// The enlargement written in the plug-in's settings, held to what's
/// allowed; the usual one for anything else.
pub fn zoom_of(written: &str) -> f32 {
    written
        .trim()
        .replace(',', ".")
        .parse::<f32>()
        .ok()
        .filter(|zoom| zoom.is_finite())
        .map_or(USUAL, |zoom| zoom.clamp(LEAST, MOST))
}

/// The lens's size written in the plug-in's settings, likewise.
pub fn size_of(written: &str) -> f32 {
    written
        .trim()
        .parse::<f32>()
        .ok()
        .filter(|size| size.is_finite())
        .map_or(USUAL_SIZE, |size| size.clamp(SMALLEST, LARGEST))
}

/// Where the enlarged picture is drawn so that the point of it under the
/// pointer stays under the pointer: the picture is `drawn` across with
/// its top left corner at `corner`, the pointer at `at`.
pub fn enlarged(corner: Point, drawn: Size, at: Point, zoom: f32) -> Rectangle {
    Rectangle::new(
        Point::new(
            at.x - (at.x - corner.x) * zoom,
            at.y - (at.y - corner.y) * zoom,
        ),
        Size::new(drawn.width * zoom, drawn.height * zoom),
    )
}

/// The lens over a picture drawn `drawn` across, its middle `pan` from
/// the middle of a box `size` across.
pub struct Lens {
    handle: Handle,
    /// A moving picture's frames, shown instead as they play.
    showing: Option<crate::animated::Showing>,
    drawn: Size,
    pan: Vector,
    size: Size,
    zoom: f32,
    lens: f32,
}

impl Lens {
    pub fn new(handle: Handle, drawn: Size, pan: Vector, size: Size, zoom: f32, lens: f32) -> Self {
        Self {
            handle,
            showing: None,
            drawn,
            pan,
            size,
            zoom,
            lens,
        }
    }

    /// Enlarges the frame the picture shows, once it has one. It's the
    /// very frame drawn under the lens, so the next takes both places.
    pub fn showing(mut self, showing: Option<crate::animated::Showing>) -> Self {
        self.showing = showing;
        self
    }

    /// What it enlarges now.
    fn shown(&self) -> Handle {
        let frame = self.showing.as_ref().and_then(|showing| showing.frame());
        frame.unwrap_or_else(|| self.handle.clone())
    }

    /// The picture's box inside the widget's.
    fn picture(&self, bounds: Rectangle) -> Rectangle {
        let middle = bounds.center() + self.pan;
        Rectangle::new(
            Point::new(
                middle.x - self.drawn.width / 2.0,
                middle.y - self.drawn.height / 2.0,
            ),
            self.drawn,
        )
    }
}

/// Whether Alt is held, and how much more or less the wheel made it
/// enlarge since.
struct State {
    alt: bool,
    turned: f32,
}

impl Default for State {
    fn default() -> Self {
        Self {
            alt: false,
            turned: 1.0,
        }
    }
}

impl<M> Widget<M, Theme, Renderer> for Lens {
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
        match event {
            iced::Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
                let alt = modifiers.alt();
                if alt != state.alt {
                    state.alt = alt;
                    shell.request_redraw();
                }
            }
            iced::Event::Window(iced::window::Event::Unfocused) => {
                if state.alt {
                    state.alt = false;
                    shell.request_redraw();
                }
            }
            iced::Event::Mouse(mouse::Event::CursorMoved { .. }) if state.alt => {
                shell.request_redraw();
            }
            iced::Event::Mouse(mouse::Event::WheelScrolled { delta }) if state.alt => {
                if cursor.position_over(layout.bounds()).is_none() {
                    return;
                }
                let notches = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => *y,
                    mouse::ScrollDelta::Pixels { y, .. } => *y / 100.0,
                };
                let turned = state.turned * 1.2_f32.powf(notches);
                state.turned = turned.clamp(LEAST / self.zoom, MOST / self.zoom);
                shell.request_redraw();
                shell.capture_event();
            }
            _ => {}
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        use iced::advanced::image::Renderer as _;
        let state = tree.state.downcast_ref::<State>();
        if !state.alt {
            return;
        }
        let bounds = layout.bounds();
        let picture = self.picture(bounds);
        let Some(at) = cursor.position().filter(|at| picture.contains(*at)) else {
            return;
        };
        let half = self.lens / 2.0;
        let glass = Rectangle::new(
            Point::new((at.x - half).round(), (at.y - half).round()),
            Size::new(self.lens, self.lens),
        );
        let zoom = (self.zoom * state.turned).clamp(LEAST, MOST);
        let enlarged = enlarged(picture.position(), picture.size(), at, zoom);
        renderer.with_layer(glass, |renderer| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: glass,
                    ..Default::default()
                },
                Color::BLACK,
            );
            renderer.draw_image(
                raster::Image {
                    handle: self.shown(),
                    filter_method: raster::FilterMethod::Linear,
                    rotation: iced::Radians(0.0),
                    border_radius: iced::border::Radius::default(),
                    opacity: 1.0,
                    snap: true,
                },
                enlarged,
                glass,
            );
        });
        renderer.with_layer(glass.expand(2.0), |renderer| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: glass,
                    border: iced::Border {
                        color: Color::WHITE,
                        width: 2.0,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                },
                Color::TRANSPARENT,
            );
        });
    }
}

impl<'a, M: 'a> From<Lens> for Element<'a, M> {
    fn from(lens: Lens) -> Self {
        Element::new(lens)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_point_under_the_pointer_stays_there() {
        let corner = Point::new(100.0, 50.0);
        let drawn = Size::new(400.0, 200.0);
        let at = Point::new(300.0, 100.0);
        let large = enlarged(corner, drawn, at, 3.0);
        assert_eq!(large.size(), Size::new(1200.0, 600.0));
        // The pointer is half way across and a quarter down, in both.
        assert_eq!((at.x - large.x) / large.width, 0.5);
        assert_eq!((at.y - large.y) / large.height, 0.25);
    }

    /// Over a moving picture it enlarges the frame showing now, though made
    /// before that came; its still until there's one.
    #[test]
    fn it_enlarges_the_frame_showing() {
        let picture = std::sync::Arc::new(backcord_core::chat::Picture {
            width: 1,
            height: 1,
            rgba: backcord_core::chat::Pixels::new(1, 1, vec![0; 4]),
            ..Default::default()
        });
        let players = crate::animated::Players::default();
        let size = Size::new(1.0, 1.0);
        let showing = players.showing(&picture, size);
        let still = crate::pictures::shared(&picture);
        let lens = Lens::new(still.clone(), size, Vector::ZERO, size, 3.0, 80.0)
            .showing(Some(showing.clone()));
        assert_eq!(lens.shown().id(), still.id());
        for shade in [1, 2] {
            let frame = Handle::from_rgba(1, 1, vec![shade; 4]);
            players.put(&showing, frame.clone());
            assert_eq!(lens.shown().id(), frame.id());
        }
    }

    #[test]
    fn what_is_written_is_held_to_what_is_allowed() {
        assert_eq!(zoom_of(""), USUAL);
        assert_eq!(zoom_of("4,5"), 4.5);
        assert_eq!(zoom_of("99"), MOST);
        assert_eq!(zoom_of("nan"), USUAL);
        assert_eq!(size_of("300"), 300.0);
        assert_eq!(size_of("5"), SMALLEST);
        assert_eq!(size_of("big"), USUAL_SIZE);
    }
}
