//! The shapes of what's on its way, shown while it loads: [`bone`]s where
//! its pictures and words will be, a soft light passing over them all from
//! left to right. The light is a colour per bone, worked out from where it
//! stands and when, so it costs a quad each; it passes only while the bones
//! are in view, stops for good after [`TIRED`] (what's late by then may
//! never come), and with Reduce motion never starts.

use std::time::{Duration, Instant};

use iced::{
    Color, Element, Length, Rectangle, Size,
    advanced::{
        Clipboard, Layout, Renderer as _, Shell, Widget, layout, mouse, renderer,
        widget::{Tree, tree},
    },
};

use super::{Renderer, motion};
use crate::theme::Theme;

/// How long the light takes from one pass to the next, and how far apart two
/// passes are.
const PASS: f32 = 1.8;
const APART: f32 = 1400.0;
/// How long the light goes on passing.
pub const TIRED: Duration = Duration::from_secs(20);

/// A bone `width` by `height` (narrower where there's no room), its corners
/// rounded by `radius`: a wash of the theme's, seen on any of its grounds.
pub fn bone<'a, M: 'a>(theme: &Theme, width: f32, height: f32, radius: f32) -> Element<'a, M> {
    Element::new(Bone {
        rest: theme.wash(0.07),
        lit: theme.wash(0.14),
        width,
        height,
        radius,
    })
}

/// A row to come: a face `side` across, its corners rounded by `radius`,
/// and a bone for each of `lines`, its width and height, beside it.
pub fn face_row<'a, M: 'a>(
    theme: &Theme,
    side: f32,
    radius: f32,
    lines: &[(f32, f32)],
) -> iced::widget::Row<'a, M> {
    let mut words = iced::widget::column![].spacing(8);
    for &(width, height) in lines {
        words = words.push(bone(theme, width, height, height / 2.0));
    }
    iced::widget::row![bone(theme, side, side, radius), words]
}

struct Bone {
    rest: Color,
    lit: Color,
    width: f32,
    height: f32,
    radius: f32,
}

/// When it first showed.
#[derive(Default)]
struct Since(Option<Instant>);

/// Whether the light passes over what has shown since `since`.
fn passes(since: Instant, now: Instant) -> bool {
    !motion::reduce_motion() && now.saturating_duration_since(since) < TIRED
}

/// How lit a bone whose left edge is at `x` is, from 0 to 1.
fn light(since: Instant, now: Instant, x: f32) -> f32 {
    if !passes(since, now) {
        return 0.0;
    }
    let gone = now.saturating_duration_since(since).as_secs_f32() / PASS - x / APART;
    if gone < 0.0 {
        return 0.0;
    }
    // Lit for half of a pass, coming and going softly.
    let along = gone.fract() * 2.0;
    if along >= 1.0 {
        0.0
    } else {
        (along * std::f32::consts::PI).sin()
    }
}

impl<M> Widget<M, iced::Theme, Renderer> for Bone {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(self.width), Length::Fixed(self.height))
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Since>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Since::default())
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::atomic(limits, self.width, self.height)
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
        if let Some(now) = motion::redraw(event) {
            let since = *tree.state.downcast_mut::<Since>().0.get_or_insert(now);
            if passes(since, now) && viewport.intersects(&layout.bounds()) {
                if super::game_mode() {
                    shell.request_redraw_at(Instant::now() + super::paced(Duration::ZERO));
                } else {
                    motion::next_frame(shell, event);
                }
            }
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _theme: &iced::Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        let bounds = layout.bounds();
        let now = motion::draw_time();
        let lit = tree
            .state
            .downcast_ref::<Since>()
            .0
            .map_or(0.0, |since| light(since, now, bounds.x));
        renderer.fill_quad(
            renderer::Quad {
                bounds,
                border: iced::Border::default().rounded(self.radius),
                ..Default::default()
            },
            Color {
                a: self.rest.a + (self.lit.a - self.rest.a) * lit,
                ..self.rest
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_light_passes_from_left_to_right_then_rests() {
        let since = Instant::now();
        let at = |seconds: f32| since + Duration::from_secs_f32(seconds);
        assert_eq!(light(since, since, 0.0), 0.0, "as it first shows");
        // A quarter of a pass in, the left is lit and the right not yet.
        let quarter = at(PASS / 4.0);
        assert!(light(since, quarter, 0.0) > 0.99);
        assert_eq!(light(since, quarter, APART / 2.0), 0.0);
        assert!(light(since, at(PASS * 0.75), APART / 2.0) > 0.99);
        assert_eq!(light(since, since + TIRED, 0.0), 0.0, "it gives up");
        motion::set_reduce_motion(true);
        assert_eq!(light(since, quarter, 0.0), 0.0, "still");
        assert!(!passes(since, quarter), "and asks for no frame");
        motion::set_reduce_motion(false);
    }
}
