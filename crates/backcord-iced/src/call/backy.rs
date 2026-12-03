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
//! view, and holds its frame while the flames hold still
//! (`pictures::flames_move`). It takes no pointer.

use std::{
    cell::Cell,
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
struct Shown(Cell<usize>);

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
        _tree: &mut Tree,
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
            let start = clock();
            let (_, next) = frame_at(now.saturating_duration_since(start));
            let wait = (start + next).saturating_duration_since(*now);
            shell.request_redraw_at(*now + backcord_iced_kit::widgets::paced(wait));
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
        use iced::advanced::image::Renderer as _;
        let Shown(shown) = tree.state.downcast_ref::<Shown>();
        if self.moving {
            shown.set(frame_at(clock().elapsed()).0);
        }
        let Some(handle) = frames().get(shown.get()) else {
            return;
        };
        renderer.draw_image(
            image::Image {
                handle: handle.clone(),
                filter_method: image::FilterMethod::Nearest,
                rotation: iced::Radians(0.0),
                border_radius: iced::border::Radius::default(),
                opacity: 1.0,
                snap: true,
            },
            layout.bounds(),
            *viewport,
        );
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
