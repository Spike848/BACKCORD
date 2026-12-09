//! Confetti (`settings/pages/mp3_plugins.rs`): a burst of confetti over the
//! window when a new message of the open conversation says one of the
//! words chosen. Drawn over everything without taking a click, for a few
//! seconds, and not while moving pictures are still.

use std::time::{Duration, Instant};

use iced::{
    Color, Element, Length, Point, Rectangle, Size, Theme,
    advanced::{
        Layout, Widget, layout, mouse, renderer,
        widget::{Tree, tree},
    },
    window,
};

use crate::{
    app::{App, Message},
    layout::Prefs,
    settings::mp3_plugins::{self, Mp3, is_on},
};

type Renderer = iced::Renderer;

/// The words that start it unless others are chosen.
pub const WORDS: &str = "congratulations, congrats, happy birthday, 🎉";
/// How many pieces fall, for how long, and how often they move.
const PIECES: usize = 110;
const LASTS: Duration = Duration::from_millis(3800);
const FRAME: Duration = Duration::from_millis(33);
/// The pieces' colours.
const COLOURS: [u32; 6] = [0xf94144, 0xf9c74f, 0x90be6d, 0x43aa8b, 0x577590, 0xb5179e];

/// What Confetti keeps while BACKCORD runs.
#[derive(Default)]
pub struct State {
    /// The conversation whose messages were last looked at, and its newest
    /// message then.
    room: String,
    newest: String,
    /// When the burst falling now began.
    pub burst: Option<Instant>,
}

/// The words Confetti listens for, apart by commas.
pub fn words(prefs: &Prefs) -> &str {
    match mp3_plugins::text(prefs, mp3_plugins::CONFETTI_WORDS).trim() {
        "" => WORDS,
        chosen => chosen,
    }
}

/// Whether `body` says one of `words`: a word as a whole word, anything
/// else anywhere.
pub fn says(body: &str, words: &str) -> bool {
    backcord_core::fun_sounds::trigger(body, words).is_some()
}

/// The open conversation's new messages: a burst starts if one says a
/// word. Those already there when the conversation opened start none.
pub fn heard(app: &mut App) {
    if !is_on(&app.layout.prefs, Mp3::Confetti) {
        return;
    }
    let state = app.client.state();
    let Some(room) = state.selected.clone() else {
        return;
    };
    let Some(newest) = state.messages.last().map(|message| message.item.clone()) else {
        return;
    };
    let seen = &mut app.mp3.confetti;
    if room != seen.room {
        seen.room = room;
        seen.newest = newest;
        return;
    }
    if newest == seen.newest {
        return;
    }
    let words = words(&app.layout.prefs);
    let said = state
        .messages
        .iter()
        .rev()
        .take_while(|message| message.item != seen.newest)
        .take(10)
        .any(|message| !message.deleted && says(&message.body, words));
    seen.newest = newest;
    if said {
        seen.burst = Some(Instant::now());
    }
}

/// The burst over the window, while one falls.
pub fn overlay<'a>(app: &'a App) -> Option<Element<'a, Message>> {
    let start = app.mp3.confetti.burst?;
    (start.elapsed() < LASTS
        && is_on(&app.layout.prefs, Mp3::Confetti)
        && crate::pictures::plays(app))
    .then(|| Element::new(Confetti { start }))
}

/// A number from 0 to 1, the same each time for `n` and `salt`.
fn unit(n: usize, salt: u32) -> f32 {
    let mut x = (n as u32).wrapping_mul(0x9E37_79B9) ^ salt.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    (x % 10_000) as f32 / 10_000.0
}

/// Piece `n`, `seconds` into a burst over a box `size` across: where its
/// middle is, how wide and tall it shows as it flutters, and its colour.
/// Each starts above the box and falls through it.
pub fn piece(n: usize, seconds: f32, size: Size) -> (Point, Size, u32) {
    let speed = 260.0 + unit(n, 1) * 320.0;
    let from = -20.0 - unit(n, 2) * size.height * 0.6;
    // Faster as it falls, a little.
    let y = from + seconds * speed + seconds * seconds * 60.0;
    let sway = (seconds * (2.0 + unit(n, 3) * 3.0) + unit(n, 4) * 6.3).sin() * 26.0;
    let x = unit(n, 5) * size.width + sway;
    let flutter = (seconds * (5.0 + unit(n, 6) * 6.0) + unit(n, 7) * 6.3)
        .cos()
        .abs();
    let width = 3.0 + flutter * 6.0;
    let height = 6.0 + unit(n, 8) * 6.0;
    let colour = COLOURS[(unit(n, 9) * COLOURS.len() as f32) as usize % COLOURS.len()];
    (Point::new(x, y), Size::new(width, height), colour)
}

/// The burst, drawn over the window without taking its clicks.
struct Confetti {
    start: Instant,
}

impl Widget<Message, Theme, Renderer> for Confetti {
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
        _layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn iced::advanced::Clipboard,
        shell: &mut iced::advanced::Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        if let iced::Event::Window(window::Event::RedrawRequested(now)) = event
            && self.start.elapsed() < LASTS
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
        let elapsed = self.start.elapsed();
        if elapsed >= LASTS {
            return;
        }
        let seconds = elapsed.as_secs_f32();
        // They fade over the last half second.
        let left = (LASTS.as_secs_f32() - seconds).min(0.5) * 2.0;
        let bounds = layout.bounds();
        for n in 0..PIECES {
            let (at, size, colour) = piece(n, seconds, bounds.size());
            if at.y < -size.height || at.y > bounds.height + size.height {
                continue;
            }
            let ink = crate::style::hex(colour);
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle::new(
                        Point::new(
                            bounds.x + at.x - size.width / 2.0,
                            bounds.y + at.y - size.height / 2.0,
                        ),
                        size,
                    ),
                    border: iced::Border::default().rounded(1.0),
                    ..Default::default()
                },
                Color { a: left, ..ink },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_starts_it_as_a_whole_word() {
        assert!(says("Congrats to you!", WORDS));
        assert!(says("happy BIRTHDAY mate", WORDS));
        assert!(says("yay 🎉🎉", WORDS));
        assert!(!says("congratsss", WORDS));
        assert!(!says("nothing here", WORDS));
        let mut prefs = Prefs::default();
        assert_eq!(words(&prefs), WORDS);
        prefs
            .mp3_text
            .insert(mp3_plugins::CONFETTI_WORDS.into(), " auguri, gg ".into());
        assert!(says("GG wp", words(&prefs)));
        assert!(!says("congrats", words(&prefs)));
    }

    #[test]
    fn the_pieces_start_above_the_window_and_fall_through_it() {
        let size = Size::new(1000.0, 600.0);
        for n in 0..PIECES {
            let (start, shape, _) = piece(n, 0.0, size);
            assert!(start.y < 0.0, "{n} starts above");
            assert!(shape.width >= 3.0 && shape.width <= 9.0);
            let (later, _, _) = piece(n, 1.0, size);
            assert!(later.y > start.y, "{n} falls");
            let (end, _, _) = piece(n, LASTS.as_secs_f32(), size);
            assert!(
                end.y > size.height * 0.9,
                "{n} has fallen through by the end"
            );
        }
    }
}
