//! Super reactions' burst, as Discord's client plays it: when a super
//! reaction is added to a message shown (this account's or anyone's, as
//! MESSAGE_REACTION_ADD says), and again as the pointer comes onto its
//! chip, the chip's emoji pops and bursts: a flash, a ring, particles and
//! sparkles in the reaction's `burst_colors` flying out over the message.
//!
//! The bursts playing are kept by message and emoji with when each began
//! ([`Bursts`]); a chip with one playing is wrapped in [`Play`], which
//! paints the frame due as it's drawn, from quads alone (no picture is
//! made or uploaded), and asks for frames only until the burst ends: then
//! nothing redraws for it. Bursts play only while moving pictures do
//! (`pictures::plays`: Messages' Animate setting, the window's focus,
//! Game Mode, away), and at most [`MOST`] at once.

use std::{
    f32::consts::{PI, TAU},
    ops::Range,
    sync::Arc,
    time::{Duration, Instant},
};

use backcord_core::chat::ChatMessage;
use iced::{
    Border, Color, Element, Point, Rectangle, Shadow, Transformation, Vector,
    advanced::{Shell, renderer},
    window,
};

use crate::{
    app::Message,
    widgets::{At, Hooks, Inner, Wrap},
};

type Renderer = iced::Renderer;

/// How long one burst plays.
pub const LENGTH: Duration = Duration::from_millis(1200);
/// The most bursts playing at once; more added meanwhile don't play.
pub const MOST: usize = 4;
/// The wait between frames while one plays (`widgets::paced`).
const FRAME: Duration = Duration::from_millis(16);
/// How far from the emoji its particles fly.
const REACH: f32 = 44.0;
/// Particles and sparkles in a burst.
const PARTICLES: u32 = 12;
const SPARKLES: u32 = 5;

/// The bursts playing, by message item and reaction key, with when each
/// began; those over are dropped as the next is added.
#[derive(Default)]
pub struct Bursts {
    live: Vec<(String, String, Instant)>,
}

impl Bursts {
    /// Starts the burst of reaction `key` on message `item` at `now`,
    /// unless it's playing already or [`MOST`] are. Whether it started.
    pub fn start(&mut self, item: &str, key: &str, now: Instant) -> bool {
        self.live
            .retain(|(_, _, began)| now.saturating_duration_since(*began) < LENGTH);
        if self.live.len() >= MOST || self.live.iter().any(|(i, k, _)| i == item && k == key) {
            return false;
        }
        self.live.push((item.to_owned(), key.to_owned(), now));
        true
    }

    /// When the burst of `key` on `item` began, while it plays at `now`.
    pub fn began(&self, item: &str, key: &str, now: Instant) -> Option<Instant> {
        self.live
            .iter()
            .find(|(i, k, _)| i == item && k == key)
            .map(|(_, _, began)| *began)
            .filter(|began| now.saturating_duration_since(*began) < LENGTH)
    }

    /// How many play at `now`.
    #[cfg(test)]
    pub fn playing(&self, now: Instant) -> usize {
        self.live
            .iter()
            .filter(|(_, _, began)| now.saturating_duration_since(*began) < LENGTH)
            .count()
    }

    /// Pretends each burst began `ago` earlier: what a test steps through
    /// time with.
    #[cfg(test)]
    pub fn rewind(&mut self, ago: Duration) {
        for (_, _, began) in &mut self.live {
            *began -= ago;
        }
    }
}

/// Starts a burst for each super reaction that grew on a message of
/// `new` in `shown` (the rows in view) from the same message in `old`,
/// while `plays`. A message new to the list (history loaded, another
/// channel opened) bursts nothing: only a super reaction added as it
/// shows does.
pub fn follow(
    bursts: &mut Bursts,
    plays: bool,
    old: &[Arc<ChatMessage>],
    new: &[Arc<ChatMessage>],
    shown: Range<usize>,
) {
    if !plays {
        return;
    }
    let now = Instant::now();
    for message in new.get(shown).unwrap_or_default() {
        if !message.reactions.iter().any(|reaction| reaction.burst > 0) {
            continue;
        }
        let Some(before) = old.iter().rfind(|known| known.item == message.item) else {
            continue;
        };
        if Arc::ptr_eq(before, message) {
            continue;
        }
        for reaction in &message.reactions {
            let had = before
                .reactions
                .iter()
                .find(|known| known.key == reaction.key)
                .map_or(0, |known| known.burst);
            if reaction.burst > had {
                bursts.start(&message.item, &reaction.key, now);
            }
        }
    }
}

/// `chip` with its burst playing, begun at `began`, in `colors`
/// (`0xRRGGBB`), sprung from its emoji `face` px in from its left.
pub fn play<'a>(
    chip: Element<'a, Message>,
    began: Instant,
    colors: &[u32],
    face: f32,
    seed: &str,
) -> Element<'a, Message> {
    let colors = colors.iter().take(4).map(|color| rgb(*color)).collect();
    Wrap::new(
        chip,
        Play {
            began,
            colors,
            face,
            seed: hash(seed),
        },
    )
    .into()
}

/// A colour as `0xRRGGBB`.
pub fn rgb(color: u32) -> Color {
    Color::from_rgb8((color >> 16) as u8, (color >> 8) as u8, color as u8)
}

/// How far into its burst `now` is, from 0 to 1; none once it's over.
fn progress(began: Instant, now: Instant) -> Option<f32> {
    let elapsed = now.saturating_duration_since(began);
    (elapsed < LENGTH).then(|| elapsed.as_secs_f32() / LENGTH.as_secs_f32())
}

/// When the next frame is due after the one at `now`: none once the
/// burst is over, so nothing redraws for it.
pub fn next_frame(began: Instant, now: Instant) -> Option<Instant> {
    progress(began, now).map(|_| now + backcord_iced_kit::widgets::paced(FRAME))
}

/// A chip whose burst plays (see the module).
struct Play {
    began: Instant,
    colors: Vec<Color>,
    face: f32,
    seed: u32,
}

impl Hooks<Message> for Play {
    type State = crate::widgets::Stateless;

    fn update(
        &mut self,
        _state: &mut crate::widgets::Stateless,
        event: &iced::Event,
        _at: At,
        shell: &mut Shell<'_, Message>,
        child: &mut Inner<'_, '_, Message>,
    ) {
        if let iced::Event::Window(window::Event::RedrawRequested(now)) = event
            && let Some(next) = next_frame(self.began, *now)
        {
            shell.request_redraw_at(next);
        }
        child.update(shell);
    }

    fn draw(
        &self,
        _state: &crate::widgets::Stateless,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        use iced::advanced::Renderer as _;
        let Some(t) = progress(self.began, Instant::now()) else {
            child(renderer);
            return;
        };
        let centre = Point::new(at.child.x + self.face, at.child.center_y());
        // The emoji pops: the chip swells about it, and settles.
        let pop = if t < 0.3 {
            1.0 + 0.16 * (PI * t / 0.3).sin()
        } else {
            1.0
        };
        if pop > 1.0 {
            let swell = Transformation::translate(centre.x, centre.y)
                * Transformation::scale(pop)
                * Transformation::translate(-centre.x, -centre.y);
            renderer.with_transformation(swell, |renderer| child(renderer));
        } else {
            child(renderer);
        }
        // A layer of its own over the rows drawn after, within the list.
        let side = 2.0 * (REACH + 12.0);
        let area = Rectangle {
            x: centre.x - side / 2.0,
            y: centre.y - side / 2.0,
            width: side,
            height: side,
        };
        let Some(clip) = area.intersection(&at.viewport) else {
            return;
        };
        renderer.with_layer(clip, |renderer| {
            paint(renderer, centre, t, &self.colors, self.seed);
        });
    }
}

/// Discord's default burst colour, for a super reaction that names none.
pub const DEFAULT: u32 = 0xF0CA59;

/// A burst's frame `t` (0 to 1) about `centre`.
fn paint(renderer: &mut Renderer, centre: Point, t: f32, colors: &[Color], seed: u32) {
    use iced::advanced::Renderer as _;
    let color = |index: u32| {
        colors
            .get(index as usize % colors.len().max(1))
            .copied()
            .unwrap_or_else(|| rgb(DEFAULT))
    };
    let out = 1.0 - (1.0 - t).powi(3);
    // The flash behind the emoji.
    if t < 0.35 {
        let flash = t / 0.35;
        disc(
            renderer,
            centre,
            8.0 + 18.0 * flash,
            Color {
                a: 0.45 * (1.0 - flash),
                ..color(0)
            },
            14.0,
        );
    }
    // The ring going out.
    let radius = 10.0 + (REACH - 10.0) * out;
    let fade = (1.0 - t).powf(1.5);
    renderer.fill_quad(
        renderer::Quad {
            bounds: square(centre, radius),
            border: Border {
                color: Color {
                    a: 0.9 * fade,
                    ..color(1)
                },
                width: 0.5 + 2.5 * (1.0 - t),
                radius: backcord_iced_kit::renderer::ALWAYS_ROUND.into(),
            },
            ..Default::default()
        },
        Color::TRANSPARENT,
    );
    // The particles, each its own way and pace, falling a little.
    for index in 0..PARTICLES {
        let angle = index as f32 * TAU / PARTICLES as f32 + (noise(seed, index) - 0.5) * 0.5;
        let pace = 0.6 + 0.4 * noise(seed, index + 64);
        let distance = 8.0 + (REACH - 4.0) * pace * out;
        let at = Point::new(
            centre.x + angle.cos() * distance,
            centre.y + angle.sin() * distance + 10.0 * t * t,
        );
        disc(
            renderer,
            at,
            0.6 + 2.0 * (1.0 - t),
            Color {
                a: 1.0 - t * t,
                ..color(index)
            },
            0.0,
        );
    }
    // The sparkles: four-pointed stars twinkling in after the flash.
    for index in 0..SPARKLES {
        let from = 0.12 + 0.25 * noise(seed, index + 128);
        let life = (t - from) / 0.55;
        if !(0.0..1.0).contains(&life) {
            continue;
        }
        let twinkle = (PI * life).sin();
        let angle = (index as f32 + 0.5) * TAU / SPARKLES as f32 + noise(seed, index + 192);
        let distance = 16.0 + (REACH - 18.0) * noise(seed, index + 256) + 6.0 * life;
        let at = Point::new(
            centre.x + angle.cos() * distance,
            centre.y + angle.sin() * distance,
        );
        let light = lighten(color(index + 1), 0.55);
        star(
            renderer,
            at,
            7.0 * twinkle,
            Color {
                a: twinkle,
                ..light
            },
        );
    }
}

/// A square of side `2 * radius` about `centre`.
fn square(centre: Point, radius: f32) -> Rectangle {
    Rectangle {
        x: centre.x - radius,
        y: centre.y - radius,
        width: radius * 2.0,
        height: radius * 2.0,
    }
}

/// A round dot, with a glow `blur` wide.
fn disc(renderer: &mut Renderer, centre: Point, radius: f32, color: Color, blur: f32) {
    use iced::advanced::Renderer as _;
    renderer.fill_quad(
        renderer::Quad {
            bounds: square(centre, radius),
            border: Border::default().rounded(backcord_iced_kit::renderer::ALWAYS_ROUND),
            shadow: Shadow {
                color: Color {
                    a: color.a * 0.8,
                    ..color
                },
                offset: Vector::ZERO,
                blur_radius: blur,
            },
            ..Default::default()
        },
        color,
    );
}

/// A four-pointed star `size` from tip to centre: two thin bars across.
fn star(renderer: &mut Renderer, centre: Point, size: f32, color: Color) {
    use iced::advanced::Renderer as _;
    if size < 0.5 {
        return;
    }
    let thin = (size * 0.28).max(1.0);
    for (width, height) in [(size * 2.0, thin), (thin, size * 2.0)] {
        renderer.fill_quad(
            renderer::Quad {
                bounds: Rectangle {
                    x: centre.x - width / 2.0,
                    y: centre.y - height / 2.0,
                    width,
                    height,
                },
                border: Border::default().rounded(thin / 2.0),
                ..Default::default()
            },
            color,
        );
    }
    disc(renderer, centre, thin * 0.9, color, 4.0);
}

/// `color` taken `by` of the way to white.
fn lighten(color: Color, by: f32) -> Color {
    Color {
        r: color.r + (1.0 - color.r) * by,
        g: color.g + (1.0 - color.g) * by,
        b: color.b + (1.0 - color.b) * by,
        a: color.a,
    }
}

/// A burst's own seed, so each message's and emoji's flies its own way.
fn hash(text: &str) -> u32 {
    text.bytes().fold(0x811C_9DC5_u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    })
}

/// A number from 0 to 1, the same for the same seed and index.
fn noise(seed: u32, index: u32) -> f32 {
    let mut x = seed ^ index.wrapping_mul(0x9E37_79B9);
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    (x >> 8) as f32 / (1u32 << 24) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A chip that starts bursting where the same chip was drawn still,
    /// so the tree iced kept is a stateless widget's: it must take the
    /// burst's own state, not keep none (that crashed on the next event).
    #[test]
    fn a_chip_starting_to_burst_takes_the_bursts_state() {
        use iced::advanced::widget::{Tree, tree};
        let chip = || -> Element<'static, Message> {
            iced::widget::container(iced::widget::row![iced::widget::text("x")]).into()
        };
        let still = chip();
        let mut kept = Tree::new(&still);
        assert_eq!(kept.tag, tree::Tag::stateless());
        let bursting = play(chip(), Instant::now(), &[DEFAULT], 8.0, "seed");
        kept.diff(&bursting);
        assert_eq!(kept.tag, bursting.as_widget().tag());
        assert!(
            !matches!(kept.state, tree::State::None),
            "it keeps the burst's state"
        );
    }

    #[test]
    fn a_burst_asks_for_frames_only_while_it_plays() {
        let began = Instant::now();
        let during = began + LENGTH / 2;
        let next = next_frame(began, during).expect("a frame");
        assert!(next > during);
        assert_eq!(next_frame(began, began + LENGTH), None);
        assert_eq!(next_frame(began, began + LENGTH * 3), None);
    }

    #[test]
    fn at_most_a_few_play_at_once_and_each_once() {
        let now = Instant::now();
        let mut bursts = Bursts::default();
        assert!(bursts.start("1", "a", now));
        assert!(!bursts.start("1", "a", now), "already playing");
        for key in ["b", "c", "d"] {
            assert!(bursts.start("1", key, now));
        }
        assert!(!bursts.start("1", "e", now), "four play already");
        assert_eq!(bursts.playing(now), MOST);
        // Once they're over, another plays and the old ones are let go.
        let later = now + LENGTH;
        assert_eq!(bursts.began("1", "a", later), None);
        assert!(bursts.start("1", "e", later));
        assert_eq!(bursts.live.len(), 1);
    }
}
