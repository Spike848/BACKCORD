//! The soft red glow that flickers on the eyes of BACKDOOR's own
//! background: drawn over the picture and under everything else, from
//! slow waves that never quite repeat. It holds still with Reduce Motion.
//! With the GPU its frames draw nothing else of the window
//! (`widgets::parts`).

use std::{
    rc::Rc,
    time::{Duration, Instant},
};

use iced::{
    Border, Color, Element, Length, Point, Rectangle, Shadow, Size, Vector,
    advanced::renderer::Quad,
};
use iced_wgpu::swap::Shape;

use crate::{
    app::Message,
    widgets::{motion, paced, part_gauge, parts::Painted},
};

/// The picture's side, and in it the middle of each eye and how far its
/// iris reaches.
const SIDE: f32 = 1254.0;
const EYES: [Point; 2] = [Point::new(926.0, 598.0), Point::new(1108.0, 487.0)];
const IRIS: f32 = 38.0;
const RED: Color = Color::from_rgb(1.0, 0.13, 0.08);
/// The glow at its brightest.
const BRIGHT: f32 = 0.34;
const EVERY: Duration = Duration::from_millis(50);

/// How bright it is `seconds` in, from 0 to 1: a slow breath with quicker
/// and fainter waves on it.
fn bright(seconds: f32) -> f32 {
    let wave = |every: f32, from: f32| (seconds / every * std::f32::consts::TAU + from).sin();
    let sum = 0.62 + 0.2 * wave(4.7, 0.0) + 0.1 * wave(1.9, 1.3) + 0.06 * wave(0.83, 2.1);
    sum.clamp(0.0, 1.0)
}

/// Where a point of the picture shows in a box where its part `cut` fills
/// `room`, and how much larger than the picture it's drawn there.
fn placed(eye: Point, cut: Rectangle, room: Rectangle) -> (Point, f32) {
    let scale = room.width / cut.width.max(1.0);
    let at = Point::new(
        room.x + (eye.x - cut.x) * scale,
        room.y + (eye.y - cut.y) * room.height / cut.height.max(1.0),
    );
    (at, scale)
}

/// The glow's quads `light` bright, over the picture whose part `part`
/// fills `room`.
fn shapes(light: f32, part: Rectangle, room: Rectangle) -> Vec<Shape> {
    let mut shapes = Vec::with_capacity(4);
    for eye in EYES {
        let (at, scale) = placed(eye, part, room);
        let radius = IRIS * 0.45 * scale;
        let bounds = Rectangle::new(
            Point::new(at.x - radius, at.y - radius),
            Size::new(radius * 2.0, radius * 2.0),
        );
        // A wide faint halo, and a closer one.
        for (reach, share) in [(4.0, 0.5), (1.7, 0.8)] {
            let quad = Quad {
                bounds,
                border: Border::default().rounded(radius),
                shadow: Shadow {
                    color: RED.scale_alpha(light * share),
                    offset: Vector::ZERO,
                    blur_radius: IRIS * reach * scale,
                },
                ..Quad::default()
            };
            // As bright as the halo is at its edge, so no rim shows.
            shapes.push(Shape::Quad(
                quad,
                RED.scale_alpha(light * share * 0.5).into(),
            ));
        }
    }
    shapes
}

/// The glow over the background, `width` pixels wide as decoded, whose part
/// `cut` says for a box fills it, `strong` from 0 to 1; it flickers while it
/// `plays`.
pub fn view<'a>(
    width: u32,
    cut: impl Fn(Size) -> Rectangle<u32> + 'a,
    strong: f32,
    plays: bool,
) -> Element<'a, Message> {
    let plays = plays && !motion::reduce_motion();
    let smaller = width.max(1) as f32 / SIDE;
    let paint = move |room: Rectangle| -> crate::widgets::parts::Paint {
        let part = cut(room.size());
        let part = Rectangle::new(
            Point::new(part.x as f32 / smaller, part.y as f32 / smaller),
            Size::new(part.width as f32 / smaller, part.height as f32 / smaller),
        );
        Rc::new(move |now| {
            let seconds = if plays { since_start(now) } else { 0.0 };
            Painted {
                shapes: shapes(BRIGHT * strong * bright(seconds), part, room),
                due: Some(now + paced(EVERY)),
            }
        })
    };
    part_gauge(EVERY, paint)
        .timed()
        .held(!plays)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// How long since the first glow was drawn, at `now`, so one built again
/// goes on.
fn since_start(now: Instant) -> f32 {
    static BEGAN: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    let began = *BEGAN.get_or_init(|| now);
    now.saturating_duration_since(began).as_secs_f32()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_flickers_softly_and_never_goes_out() {
        let mut last = bright(0.0);
        let (mut least, mut most) = (last, last);
        for step in 1..2400 {
            let now = bright(step as f32 * 0.05);
            assert!((now - last).abs() < 0.07, "a jump at step {step}");
            (least, most) = (least.min(now), most.max(now));
            last = now;
        }
        assert!(least > 0.2 && most <= 1.0 && most - least > 0.3);
    }

    /// However bright, it's the same quads in the same place, so each frame
    /// of it can take the last one's.
    #[test]
    fn only_its_light_changes() {
        let room = Rectangle::with_size(Size::new(800.0, 600.0));
        let part = Rectangle::with_size(Size::new(SIDE, SIDE));
        let (dim, lit) = (shapes(0.0, part, room), shapes(0.3, part, room));
        assert_eq!(dim.len(), 4);
        assert!(iced_wgpu::swap::alike(&dim, &lit));
        for (dim, lit) in dim.iter().zip(&lit) {
            let (Shape::Quad(dim, _), Shape::Quad(lit, _)) = (dim, lit) else {
                panic!("quads alone");
            };
            assert_eq!((dim.bounds, dim.border), (lit.bounds, lit.border));
        }
    }

    #[test]
    fn it_stays_on_the_eyes_however_the_picture_is_cut() {
        let cut = Rectangle::new(Point::new(0.0, 313.5), Size::new(1254.0, 627.0));
        let room = Rectangle::with_size(Size::new(2508.0, 1254.0));
        let (at, scale) = placed(EYES[0], cut, room);
        assert_eq!((at, scale), (Point::new(1852.0, 569.0), 2.0));
    }
}
