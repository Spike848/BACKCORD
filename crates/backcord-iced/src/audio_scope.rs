//! Audio Scope (`settings/pages/view_extras_page.rs`): an oscilloscope over the
//! bar of the voice message or sound file that's playing, drawn from what
//! the speakers are given (`backcord_core::audio_scope`). It takes no room
//! and no clicks: the bar under it still moves through the sound. It's painted
//! with each frame of the screen, without the rest of the window.

use std::rc::Rc;

use backcord_core::audio_scope::POINTS;
use iced::{
    Color, Element, Length, Point, Rectangle, Size, Theme,
    advanced::{
        Layout, Widget, layout, mouse, renderer,
        widget::{Tree, tree},
    },
    window,
};
use iced_wgpu::swap::Shape;

use crate::{
    app::Message,
    settings::view_extras_page::{ViewExtras, is_on},
    widgets::parts::{self, Painted},
};

type Renderer = iced::Renderer;

/// How thick the trace is.
const THICK: f32 = 2.0;

/// `bar` with the trace over it while its sound plays and Audio Scope is
/// on; `bar` as it is otherwise.
pub fn over<'a>(
    ctx: crate::ctx::Ctx<'a>,
    bar: Element<'a, Message>,
    playing: bool,
    ink: Color,
) -> Element<'a, Message> {
    if !playing || !is_on(&ctx.layout.prefs, ViewExtras::AudioScope) {
        return bar;
    }
    iced::widget::stack![bar, Element::new(Scope { ink })].into()
}

/// Where the trace's points are in a box `size` across: each a full
/// swing's share of half its height from the middle, left to right.
pub fn trace(wave: &[i16; POINTS], size: Size) -> [Point; POINTS] {
    let middle = size.height / 2.0;
    let reach = (middle - THICK / 2.0).max(0.0);
    let pitch = size.width / (POINTS - 1) as f32;
    std::array::from_fn(|at| {
        let swing = (f32::from(wave[at]) / -f32::from(i16::MIN)).clamp(-1.0, 1.0);
        Point::new(at as f32 * pitch, middle - swing * reach)
    })
}

/// `wave` as it's drawn in `bounds`: each point joined to the next by a bar
/// from one's height to the other's, which reads as a line.
fn shapes(wave: &[i16; POINTS], bounds: Rectangle, ink: Color) -> Vec<Shape> {
    let points = trace(wave, bounds.size());
    points
        .iter()
        .enumerate()
        .map(|(at, point)| {
            let next = points.get(at + 1).unwrap_or(point);
            let top = point.y.min(next.y) - THICK / 2.0;
            let tall = (point.y - next.y).abs() + THICK;
            let quad = renderer::Quad {
                bounds: Rectangle::new(
                    Point::new(bounds.x + point.x - THICK / 2.0, bounds.y + top),
                    Size::new(THICK, tall),
                ),
                border: iced::Border::default().rounded(THICK / 2.0),
                ..Default::default()
            };
            Shape::Quad(quad, ink.into())
        })
        .collect()
}

/// The trace, drawn over the bar without taking its clicks.
struct Scope {
    ink: Color,
}

impl Widget<Message, Theme, Renderer> for Scope {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<parts::Key>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(parts::Key::default())
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.max())
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &iced::Event,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn iced::advanced::Clipboard,
        shell: &mut iced::advanced::Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        // Scrolled out of view it rests, and in a window minimized, which
        // has no size; the frame drawn as it's back starts it again.
        if let iced::Event::Window(window::Event::RedrawRequested(now)) = event
            && layout.bounds().intersects(viewport)
        {
            let key = tree.state.downcast_ref::<parts::Key>();
            parts::asks(key, shell, *now, crate::video::next_frame(*now));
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
        let (bounds, ink) = (layout.bounds(), self.ink);
        let now = move || shapes(&backcord_core::audio_scope::wave(), bounds, ink);
        let key = tree.state.downcast_ref::<parts::Key>();
        parts::draw(key, renderer, now(), || {
            Rc::new(move |at| Painted {
                shapes: now(),
                due: parts::due(at, crate::video::next_frame(at)),
            })
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_trace_stays_in_its_box_and_swings_about_the_middle() {
        let size = Size::new(190.0, 16.0);
        let flat = trace(&[0; POINTS], size);
        assert!(flat.iter().all(|point| (point.y - 8.0).abs() < 0.01));
        assert_eq!(flat[0].x, 0.0);
        assert!((flat[POINTS - 1].x - 190.0).abs() < 0.01);
        let mut wave = [0; POINTS];
        wave[1] = i16::MAX;
        wave[2] = i16::MIN;
        let swung = trace(&wave, size);
        assert!(swung[1].y < 8.0 && swung[1].y >= 0.0, "up, inside");
        assert!(swung[2].y > 8.0 && swung[2].y <= 16.0, "down, inside");
    }

    /// It's drawn again with each frame of the screen, and nothing else of
    /// the window is.
    #[test]
    fn the_trace_goes_on_with_no_whole_frame() {
        crate::tests::install_fonts();
        use crate::widgets::parts::rehearsal::Rehearsal;

        let mut window = Rehearsal::default();
        let scope = Element::<'_, Message>::new(Scope { ink: Color::WHITE });
        let played = window.draws(scope, Size::new(190.0, 16.0), None);
        assert_eq!(played.whole, window::RedrawRequest::Wait);
        let mut due = played.parts.expect("it asks for its own");
        for _ in 0..5 {
            let (_, next) = window.frame(due).expect("no whole frame");
            due = next.expect("it goes on") + std::time::Duration::from_millis(7);
        }
        let bounds = Rectangle::with_size(Size::new(190.0, 16.0));
        let (flat, mut wave) = (shapes(&[0; POINTS], bounds, Color::WHITE), [0; POINTS]);
        wave[1] = i16::MAX;
        let swung = shapes(&wave, bounds, Color::WHITE);
        assert!(flat != swung && iced_wgpu::swap::alike(&flat, &swung));
    }
}
