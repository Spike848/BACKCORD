//! Audio Scope (`settings/pages/mp3_plugins.rs`): an oscilloscope over the
//! bar of the voice message or sound file that's playing, drawn from what
//! the speakers are given (`backcord_core::mp3_scope`). It takes no room
//! and no clicks: the bar under it still moves through the sound.

use std::time::Duration;

use backcord_core::mp3_scope::POINTS;
use iced::{
    Color, Element, Length, Point, Rectangle, Size, Theme,
    advanced::{
        Layout, Widget, layout, mouse, renderer,
        widget::{Tree, tree},
    },
    window,
};

use crate::{
    app::Message,
    settings::mp3_plugins::{Mp3, is_on},
};

type Renderer = iced::Renderer;

/// How often the trace is drawn again, and how thick it is.
const FRAME: Duration = Duration::from_millis(33);
const THICK: f32 = 2.0;

/// `bar` with the trace over it while its sound plays and Audio Scope is
/// on; `bar` as it is otherwise.
pub fn over<'a>(
    ctx: crate::ctx::Ctx<'a>,
    bar: Element<'a, Message>,
    playing: bool,
    ink: Color,
) -> Element<'a, Message> {
    if !playing || !is_on(&ctx.layout.prefs, Mp3::AudioScope) {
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

/// The trace, drawn over the bar without taking its clicks.
struct Scope {
    ink: Color,
}

impl Widget<Message, Theme, Renderer> for Scope {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::stateless()
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.max())
    }

    fn update(
        &mut self,
        _tree: &mut Tree,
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
            shell.request_redraw_at(*now + backcord_iced_kit::widgets::paced(FRAME));
        }
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        let bounds = layout.bounds();
        let points = trace(&backcord_core::mp3_scope::wave(), bounds.size());
        // Each point joined to the next by a bar from one's height to the
        // other's, which reads as a line.
        for (at, point) in points.iter().enumerate() {
            let next = points.get(at + 1).unwrap_or(point);
            let top = point.y.min(next.y) - THICK / 2.0;
            let tall = (point.y - next.y).abs() + THICK;
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle::new(
                        Point::new(bounds.x + point.x - THICK / 2.0, bounds.y + top),
                        Size::new(THICK, tall),
                    ),
                    border: iced::Border::default().rounded(THICK / 2.0),
                    ..Default::default()
                },
                self.ink,
            );
        }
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
}
