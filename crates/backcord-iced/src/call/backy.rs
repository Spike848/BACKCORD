//! Backy, BACKCORD's mascot, beside noise suppression's toggle in the
//! call's dock while Themes' Flaming buttons is on: the user's own
//! pixel-art sprite (a little devil with a trident, wrapped in flames)
//! burning in a loop, then bursting into fire and burning again. All its
//! eleven frames play, cropped to one box that holds every one (the burst
//! is wider than Backy), so it doesn't jump; they were shrunk to a third
//! (an average of each 3x3 pixels) once, offline, into `assets/backy.png`,
//! built into the executable: 57x44 pixels each, drawn a pixel to a pixel
//! without smoothing, so whole pixels at any whole scale. It steps on the
//! window's redraws (`SCHEDULE`), with no message and no rebuild of the
//! view, with the GPU drawing nothing else for it (`widgets::parts`), and
//! holds its frame while the flames hold still
//! (`pictures::flames_move`). It takes no pointer.

use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use iced::{
    Element, Length, Rectangle, Size, Theme,
    advanced::{
        Layout, Widget, image, layout, mouse, renderer,
        widget::{Tree, tree},
    },
    window,
};
use iced_wgpu::swap::Shape;

use crate::widgets::parts::{self, Painted};

type Renderer = iced::Renderer;

/// The sprite's frames, side by side, and how many there are.
const STRIP: &[u8] = include_bytes!("../../assets/backy.png");
const FRAMES: usize = 11;
/// Its box, in the window's units.
pub const WIDE: f32 = 57.0;
pub const HIGH: f32 = 44.0;

/// The cycle, as frames and how long each shows: Backy burns (the first
/// five frames, twice, at 110 ms) for most of it, so he's seen, then
/// bursts (the other six, faster, at 90 ms), as a burst goes: 1.64 s.
const SCHEDULE: [(usize, u64); 16] = [
    (0, 110),
    (1, 110),
    (2, 110),
    (3, 110),
    (4, 110),
    (0, 110),
    (1, 110),
    (2, 110),
    (3, 110),
    (4, 110),
    (5, 90),
    (6, 90),
    (7, 90),
    (8, 90),
    (9, 90),
    (10, 90),
];

/// The frames, in the renderer's format, made once.
fn frames() -> &'static [image::Handle] {
    use std::sync::OnceLock;
    static MADE: OnceLock<Vec<image::Handle>> = OnceLock::new();
    MADE.get_or_init(|| {
        let Ok(strip) = ::image::load_from_memory(STRIP) else {
            return Vec::new();
        };
        let strip = strip.to_rgba8();
        let (width, height) = (strip.width() / FRAMES as u32, strip.height());
        (0..FRAMES as u32)
            .map(|frame| {
                let mut pixels =
                    ::image::imageops::crop_imm(&strip, frame * width, 0, width, height)
                        .to_image()
                        .into_raw();
                crate::paint::to_native(&mut pixels);
                image::Handle::from_rgba(width, height, pixels)
            })
            .collect()
    })
}

/// Backy, moving while `moving`.
pub struct Backy {
    moving: bool,
}

/// The frame it shows, held while it doesn't move.
#[derive(Default)]
struct Shown {
    frame: Rc<Cell<usize>>,
    key: parts::Key,
}

/// The `frame`th in `bounds`, cut to `viewport`.
fn shapes(frame: usize, bounds: Rectangle, viewport: Rectangle) -> Vec<Shape> {
    let Some(handle) = frames().get(frame) else {
        return Vec::new();
    };
    let picture = image::Image {
        handle: handle.clone(),
        filter_method: image::FilterMethod::Nearest,
        rotation: iced::Radians(0.0),
        border_radius: iced::border::Radius::default(),
        opacity: 1.0,
        snap: true,
    };
    vec![Shape::Image(picture, bounds, viewport)]
}

/// When its next frame is due, at `now`.
fn next(now: Instant) -> Instant {
    let start = clock();
    let (_, next) = frame_at(now.saturating_duration_since(start));
    let wait = (start + next).saturating_duration_since(now);
    now + backcord_iced_kit::widgets::paced(wait)
}

/// One clock for every Backy, so a new one (the dock built again) carries
/// on where the last was.
fn clock() -> Instant {
    use std::sync::OnceLock;
    static START: OnceLock<Instant> = OnceLock::new();
    *START.get_or_init(Instant::now)
}

/// The frame `elapsed` on the clock shows, and how long after the clock's
/// start the next begins.
fn frame_at(elapsed: Duration) -> (usize, Duration) {
    let cycle: u64 = SCHEDULE.iter().map(|(_, ms)| ms).sum();
    let ms = elapsed.as_millis() as u64;
    let mut at = ms - ms % cycle;
    for (frame, long) in SCHEDULE {
        at += long;
        if ms < at {
            return (frame, Duration::from_millis(at));
        }
    }
    (0, Duration::from_millis(at))
}

impl<M> Widget<M, Theme, Renderer> for Backy {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(WIDE), Length::Fixed(HIGH))
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Shown>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Shown::default())
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, _: &layout::Limits) -> layout::Node {
        layout::Node::new(Size::new(WIDE, HIGH))
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &iced::Event,
        _layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn iced::advanced::Clipboard,
        shell: &mut iced::advanced::Shell<'_, M>,
        _viewport: &Rectangle,
    ) {
        if self.moving
            && let iced::Event::Window(window::Event::RedrawRequested(now)) = event
        {
            let shown = tree.state.downcast_ref::<Shown>();
            let due = window::RedrawRequest::At(next(*now));
            parts::asks(&shown.key, shell, *now, due);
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
        let Shown { frame, key } = tree.state.downcast_ref::<Shown>();
        if self.moving {
            frame.set(frame_at(clock().elapsed()).0);
        }
        let (bounds, viewport) = (layout.bounds(), *viewport);
        parts::draw(key, renderer, shapes(frame.get(), bounds, viewport), || {
            let frame = frame.clone();
            Rc::new(move |now| {
                frame.set(frame_at(now.saturating_duration_since(clock())).0);
                Painted {
                    shapes: shapes(frame.get(), bounds, viewport),
                    due: Some(next(now)),
                }
            })
        });
    }
}

/// Backy, moving while `moving`, else still on his frame.
pub fn backy<'a, M: 'a>(moving: bool) -> Element<'a, M> {
    Element::new(Backy { moving })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backys_strip_holds_eleven_frames_and_his_cycle_plays_them_all() {
        assert_eq!(frames().len(), FRAMES);
        let strip = ::image::load_from_memory(STRIP).unwrap();
        assert_eq!(
            (strip.width(), strip.height()),
            (WIDE as u32 * FRAMES as u32, HIGH as u32),
            "a pixel to a pixel"
        );
        for frame in 0..FRAMES {
            assert!(SCHEDULE.iter().any(|&(shown, _)| shown == frame), "{frame}");
        }
        // Each takes the last one's place in the window.
        let room = Rectangle::with_size(Size::new(WIDE, HIGH));
        for frame in 1..FRAMES {
            let (last, next) = (shapes(frame - 1, room, room), shapes(frame, room, room));
            assert!(last != next && iced_wgpu::swap::alike(&last, &next));
        }
        let ms = Duration::from_millis;
        assert_eq!(frame_at(Duration::ZERO), (0, ms(110)));
        assert_eq!(frame_at(ms(560)), (0, ms(660)), "burning twice");
        assert_eq!(frame_at(ms(1100)), (5, ms(1190)), "then the burst");
        assert_eq!(frame_at(ms(1639)), (10, ms(1640)));
        assert_eq!(
            frame_at(ms(1640 + 230)),
            (2, ms(1640 + 330)),
            "and round again"
        );
    }
}
