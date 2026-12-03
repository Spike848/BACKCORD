//! The fire spirit beside noise suppression's toggle in the call's dock,
//! while Themes' Flaming buttons is on: the user's own pixel-art sprite (a
//! little spirit with a trident, wrapped in flames) burning in a loop. Its
//! five frames are the first of the sprite's eleven, those where it burns;
//! the rest are a burst that ends in fire alone, which would make the loop
//! jump. They were cropped to one box for all five, so it doesn't jump
//! either, and halved (an average of each 2x2 pixels) once, offline, into
//! `assets/fire-spirit.png`, built into the executable: 56x66 pixels each,
//! drawn without smoothing into 28x33, so a pixel each on a screen at
//! twice the scale. It steps on the window's redraws, ten frames a second,
//! with no message and no rebuild of the view, and holds its frame while
//! the flames hold still (`pictures::flames_move`). It takes no pointer.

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
const STRIP: &[u8] = include_bytes!("../../assets/fire-spirit.png");
const FRAMES: usize = 5;
/// Its box, in the window's units: half its pixels, about the dock's
/// buttons' height.
pub const WIDE: f32 = 28.0;
pub const HIGH: f32 = 33.0;
/// How long each frame shows.
const FRAME: Duration = Duration::from_millis(100);

/// The frames, in the renderer's format, made once.
fn frames() -> &'static [image::Handle] {
    use std::sync::OnceLock;
    static FRAMES_MADE: OnceLock<Vec<image::Handle>> = OnceLock::new();
    FRAMES_MADE.get_or_init(|| {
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

/// The spirit, burning while `moving`.
pub struct Spirit {
    moving: bool,
}

/// The frame it shows, held while it doesn't move.
#[derive(Default)]
struct Shown(Cell<usize>);

/// One clock for every spirit, so each steps with the others and a new
/// one (the dock built again) carries on.
fn clock() -> Instant {
    use std::sync::OnceLock;
    static START: OnceLock<Instant> = OnceLock::new();
    *START.get_or_init(Instant::now)
}

/// The frame `elapsed` on the clock shows, and how long after its start
/// the next begins.
fn frame_at(elapsed: Duration) -> (usize, Duration) {
    let step = (elapsed.as_millis() / FRAME.as_millis()) as u32;
    (step as usize % FRAMES, FRAME * (step + 1))
}

impl<M> Widget<M, Theme, Renderer> for Spirit {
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
        let bounds = layout.bounds();
        renderer.draw_image(
            image::Image {
                handle: handle.clone(),
                filter_method: image::FilterMethod::Nearest,
                rotation: iced::Radians(0.0),
                border_radius: iced::border::Radius::default(),
                opacity: 1.0,
                snap: true,
            },
            bounds,
            *viewport,
        );
    }
}

/// The fire spirit, burning while `moving`, else still on its frame.
pub fn spirit<'a, M: 'a>(moving: bool) -> Element<'a, M> {
    Element::new(Spirit { moving })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_strip_holds_five_frames_of_the_box_and_they_loop_ten_a_second() {
        let frames = frames();
        assert_eq!(frames.len(), FRAMES);
        let strip = ::image::load_from_memory(STRIP).unwrap();
        assert_eq!(
            (strip.width(), strip.height()),
            (2 * WIDE as u32 * FRAMES as u32, 2 * HIGH as u32),
            "a pixel each at twice the scale"
        );
        assert_eq!(frame_at(Duration::ZERO), (0, FRAME));
        assert_eq!(frame_at(Duration::from_millis(250)), (2, FRAME * 3));
        assert_eq!(
            frame_at(Duration::from_millis(520)),
            (0, FRAME * 6),
            "and round again"
        );
    }
}
