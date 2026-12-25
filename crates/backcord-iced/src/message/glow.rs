//! Super reactions' glow: the chip of a super reaction is ringed by a
//! rainbow edge and a soft light whose hue flows round, always on, to set
//! super reactions apart from the plain ones.
//!
//! Every glow takes its hue from one clock ([`phase`]), so all of them
//! flow together. A chip is wrapped in [`Glow`], which paints its ring
//! from two quads as it's drawn (no picture is made or uploaded) and asks
//! for the next frame only while moving pictures play
//! (`pictures::plays`: Messages' Animate setting, the window's focus,
//! Game Mode, away), Reduce Motion is off and the chip is in view. Else the
//! ring holds still: a rainbow edge that doesn't move and asks for nothing.

use std::{
    f32::consts::TAU,
    rc::Rc,
    sync::OnceLock,
    time::{Duration, Instant},
};

use iced::{
    Background, Border, Color, Element, Radians, Rectangle, Shadow, Vector,
    advanced::{Shell, renderer},
    gradient, window,
};
use iced_wgpu::swap::Shape;

use crate::{
    app::Message,
    widgets::{
        At, Hooks, Inner, Wrap,
        parts::{self, Painted},
    },
};

type Renderer = iced::Renderer;

/// Discord's default super reaction colour, for one that names none.
pub const DEFAULT: u32 = 0xF0CA59;
/// How long the hue takes to flow once round.
pub const CYCLE: Duration = Duration::from_millis(4000);
/// How thick the rainbow edge is, outside the chip.
const RING: f32 = 1.5;
/// How far the soft light spreads round it.
const BLUR: f32 = 10.0;
/// The hues across the edge: a whole turn of the colour wheel.
const STOPS: u8 = 7;

/// A colour as `0xRRGGBB`.
pub fn rgb(color: u32) -> Color {
    Color::from_rgb8((color >> 16) as u8, (color >> 8) as u8, color as u8)
}

/// The colour at `turns` round the colour wheel (red at 0, green at a
/// third, blue at two thirds), at full strength.
pub fn hue(turns: f32) -> Color {
    let h = turns.rem_euclid(1.0) * 6.0;
    let x = 1.0 - ((h % 2.0) - 1.0).abs();
    let (r, g, b) = match h as u8 {
        0 => (1.0, x, 0.0),
        1 => (x, 1.0, 0.0),
        2 => (0.0, 1.0, x),
        3 => (0.0, x, 1.0),
        4 => (x, 0.0, 1.0),
        _ => (1.0, 0.0, x),
    };
    Color::from_rgb(r, g, b)
}

/// The clock every glow reads: from the first glow drawn.
fn clock(now: Instant) -> Duration {
    static START: OnceLock<Instant> = OnceLock::new();
    let since = now.saturating_duration_since(*START.get_or_init(Instant::now));
    #[cfg(test)]
    let since = since + AHEAD.get();
    since
}

#[cfg(test)]
thread_local! {
    /// How far a test moved the glows' clock on.
    static AHEAD: std::cell::Cell<Duration> = const { std::cell::Cell::new(Duration::ZERO) };
}

/// Moves the glows' clock on by `by`: what a test steps through time with.
#[cfg(test)]
pub fn skip(by: Duration) {
    AHEAD.set(AHEAD.get() + by);
}

/// How far round its cycle the glow is at `now`, from 0 to 1; 0 while it
/// holds still.
pub fn phase(moving: bool, now: Instant) -> f32 {
    if !moving {
        return 0.0;
    }
    let cycle = CYCLE.as_millis();
    (clock(now).as_millis() % cycle) as f32 / cycle as f32
}

/// When the next frame, the screen's next, is due after the one at `now`,
/// for a chip in `bounds` seen through `viewport`: none while it holds still or is out
/// of view, so nothing redraws for it.
pub fn next_frame(
    moving: bool,
    bounds: Rectangle,
    viewport: Rectangle,
    now: Instant,
) -> Option<window::RedrawRequest> {
    let seen = bounds.expand(BLUR).intersects(&viewport);
    (moving && seen).then(|| crate::video::next_frame(now))
}

/// `chip`, its corners `radius` round, ringed by its glow, which flows
/// while `moving`.
pub fn glow<'a>(chip: Element<'a, Message>, radius: f32, moving: bool) -> Element<'a, Message> {
    Wrap::new(chip, Glow { radius, moving }).into()
}

/// The glow round a chip in `chip`, its corners `radius` round, `t` of the
/// way through its cycle.
fn shapes(chip: Rectangle, radius: f32, t: f32) -> Vec<Shape> {
    let ring = chip.expand(RING);
    let border = Border::default().rounded(radius + RING);
    // The soft light round it, in the hue of the moment.
    let light = hue(t);
    let soft = renderer::Quad {
        bounds: ring,
        border,
        shadow: Shadow {
            color: Color { a: 0.55, ..light },
            offset: Vector::ZERO,
            blur_radius: BLUR,
        },
        ..Default::default()
    };
    // The rainbow edge, turning as its hues flow.
    let edge = (0..STOPS).fold(gradient::Linear::new(Radians(t * TAU)), |edge, stop| {
        let at = f32::from(stop) / f32::from(STOPS - 1);
        edge.add_stop(at, hue(t + at))
    });
    let rainbow = renderer::Quad {
        bounds: ring,
        border,
        ..Default::default()
    };
    vec![
        Shape::Quad(soft, light.into()),
        Shape::Quad(rainbow, Background::Gradient(edge.into())),
    ]
}

/// A super reaction's chip with its glow (see the module).
struct Glow {
    radius: f32,
    moving: bool,
}

impl Hooks<Message> for Glow {
    type State = parts::Key;

    fn update(
        &mut self,
        key: &mut parts::Key,
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, Message>,
        child: &mut Inner<'_, '_, Message>,
    ) {
        if let iced::Event::Window(window::Event::RedrawRequested(now)) = event
            && let Some(next) = next_frame(self.moving, at.child, at.viewport, *now)
        {
            parts::asks(key, shell, *now, next);
        }
        child.update(shell);
    }

    fn draw(
        &self,
        key: &parts::Key,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        let (chip, radius) = (at.child, self.radius);
        let t = phase(self.moving, Instant::now());
        parts::draw(key, renderer, shapes(chip, radius, t), || {
            Rc::new(move |now| Painted {
                shapes: shapes(chip, radius, phase(true, now)),
                due: parts::due(now, crate::video::next_frame(now)),
            })
        });
        child(renderer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever its hue, it's a quad and a gradient: each frame of it takes
    /// the last one's place in the window.
    #[test]
    fn its_frames_take_each_others_place() {
        let chip = Rectangle::with_size(iced::Size::new(40.0, 20.0));
        let (now, later) = (shapes(chip, 8.0, 0.1), shapes(chip, 8.0, 0.4));
        assert_eq!(now.len(), 2);
        assert!(now != later && iced_wgpu::swap::alike(&now, &later));
    }

    #[test]
    fn the_hue_goes_round_the_colour_wheel() {
        assert_eq!(hue(0.0), Color::from_rgb(1.0, 0.0, 0.0));
        assert_eq!(hue(1.0 / 3.0), Color::from_rgb(0.0, 1.0, 0.0));
        assert_eq!(hue(1.0), hue(0.0));
        assert_eq!(hue(-0.5), hue(0.5));
    }

    #[test]
    fn the_glow_flows_only_while_moving_and_in_view() {
        let now = Instant::now();
        assert_eq!(phase(false, now), 0.0, "still: one rainbow");
        let a = phase(true, now);
        let b = phase(true, now + CYCLE / 4);
        assert!((0.0..1.0).contains(&a) && (0.0..1.0).contains(&b));
        assert!(((b - a).rem_euclid(1.0) - 0.25).abs() < 0.01, "it flows");
        let chip = Rectangle::new(iced::Point::new(10.0, 10.0), iced::Size::new(50.0, 30.0));
        let view = Rectangle::new(iced::Point::ORIGIN, iced::Size::new(400.0, 300.0));
        let far = Rectangle::new(iced::Point::new(0.0, 1000.0), iced::Size::new(400.0, 300.0));
        assert!(match next_frame(true, chip, view, now) {
            Some(window::RedrawRequest::At(next)) => next > now,
            Some(window::RedrawRequest::NextFrame) => true,
            _ => false,
        });
        assert!(next_frame(false, chip, view, now).is_none(), "still");
        assert!(next_frame(true, chip, far, now).is_none(), "out of view");
    }

    /// The chip is wrapped whether its glow moves or not, so its tree
    /// keeps the glow's state either way.
    #[test]
    fn a_still_and_a_moving_glow_share_their_tree() {
        use iced::advanced::widget::Tree;
        let chip = || -> Element<'static, Message> {
            iced::widget::container(iced::widget::row![iced::widget::text("x")]).into()
        };
        let still = glow(chip(), 8.0, false);
        let mut kept = Tree::new(&still);
        let moving = glow(chip(), 8.0, true);
        kept.diff(&moving);
        assert_eq!(kept.tag, moving.as_widget().tag());
    }
}
