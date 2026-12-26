//! The shapes of what's on its way, shown while it loads: [`bone`]s where
//! its pictures and words will be, a soft light passing over them all from
//! left to right. The light is a colour per bone, worked out from where it
//! stands and when, so it costs a quad each, drawn again alone ([`parts`]);
//! it passes only while the bones are in view, stops for good after
//! [`TIRED`] (what's late by then may never come), and with Reduce motion
//! never starts.

use std::{
    rc::Rc,
    time::{Duration, Instant},
};

use iced::{
    Color, Element, Length, Rectangle, Size,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse, renderer,
        widget::{Tree, tree},
    },
};
use iced_wgpu::swap::Shape;

use super::{Renderer, motion, parts};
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

/// When it first showed, and its part of the window.
#[derive(Default)]
struct Shown {
    since: Option<Instant>,
    key: parts::Key,
}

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
        tree::Tag::of::<Shown>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Shown::default())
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
            let shown = tree.state.downcast_mut::<Shown>();
            let since = *shown.since.get_or_insert(now);
            if passes(since, now) && viewport.intersects(&layout.bounds()) {
                super::each_part_frame(&shown.key, shell, event);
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
        let Shown { since, key } = tree.state.downcast_ref::<Shown>();
        let (since, rest, lit) = (*since, self.rest, self.lit);
        let quad = renderer::Quad {
            bounds,
            border: iced::Border::default().rounded(self.radius),
            ..Default::default()
        };
        let shapes = move |now: Instant| {
            let light = since.map_or(0.0, |since| light(since, now, bounds.x));
            let ink = Color {
                a: rest.a + (lit.a - rest.a) * light,
                ..rest
            };
            vec![Shape::Quad(quad, ink.into())]
        };
        parts::draw(key, renderer, shapes(motion::draw_time()), || {
            Rc::new(move |frame: Instant| {
                let (now, due) = super::part_frame(frame);
                parts::Painted {
                    shapes: shapes(now),
                    // It rests with the window drawn whole.
                    due: since.filter(|since| passes(*since, now)).map(|_| due),
                }
            })
        });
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

    /// The light passes with nothing else of the window drawn, each bone by
    /// itself, until it rests, which the window is drawn whole for.
    #[test]
    fn the_light_draws_only_the_bones_again() {
        use iced::window::RedrawRequest;

        let theme = Theme::new("test", true);
        let row = || -> Element<'static, ()> {
            face_row(&theme, 32.0, 16.0, &[(80.0, 12.0), (120.0, 12.0)]).into()
        };
        let size = Size::new(300.0, 100.0);
        let mut window = parts::rehearsal::Rehearsal::default();
        let drawn = window.draws(row(), size, None);
        assert_eq!(drawn.whole, RedrawRequest::Wait, "never the whole window");
        assert!(drawn.parts.is_some(), "the bones ask for themselves");
        // Frame by frame, as a screen has them: the animations' clock takes a
        // long wait for a stop, not for time gone by.
        let frame = Duration::from_millis(16);
        let (mut now, end) = (drawn.now, drawn.now + TIRED * 2);
        let mut together = 0;
        let rested = loop {
            now += frame;
            let Some((new, next)) = window.frame(now) else {
                break true;
            };
            assert!(new.iter().all(|shapes| shapes.len() == 1));
            assert!(next.is_some(), "and they go on");
            together = together.max(new.len());
            if now > end {
                break false;
            }
        };
        assert_eq!(together, 3, "the face and its two lines");
        assert!(rested, "it rests");
    }
}
