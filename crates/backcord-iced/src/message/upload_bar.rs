//! The bar under a message whose files go. How many percent went is told
//! four times a second: the bar runs from one to the next with each frame of
//! the screen, painted without the rest of the window, and rests in between.
//! With Reduce motion on it goes there at once.

use std::{
    rc::Rc,
    time::{Duration, Instant},
};

use iced::{
    Color, Element, Rectangle,
    advanced::{Shell, renderer},
    widget::Space,
    window::{self, RedrawRequest},
};
use iced_wgpu::swap::Shape;

use crate::{
    app::Message,
    widgets::{
        At, Hooks, Inner, Wrap,
        come::arrivals,
        parts::{self, Painted},
    },
};

/// The bar's size.
const WIDTH: f32 = 200.0;
const HEIGHT: f32 = 4.0;
/// How long it takes to where it was told: as long as until it's told more.
const RUN: Duration = Duration::from_millis(250);

/// The bar with `percent` of it in `done`, the rest in `rest`.
pub fn upload_bar<'a>(percent: u8, done: Color, rest: Color) -> Element<'a, Message> {
    let part = f32::from(percent.min(100)) / 100.0;
    Wrap::new(
        Space::new().width(WIDTH).height(HEIGHT),
        Bar { part, done, rest },
    )
    .into()
}

struct Bar {
    part: f32,
    done: Color,
    rest: Color,
}

/// The bar in `bounds` with `part` of it done: both its boxes always, as a
/// part of the window keeps as many.
fn shapes(bounds: Rectangle, part: f32, done: Color, rest: Color) -> Vec<Shape> {
    let fill = |width: f32, ink: Color| {
        let quad = renderer::Quad {
            bounds: Rectangle { width, ..bounds },
            border: iced::Border::default().rounded(HEIGHT / 2.0),
            ..Default::default()
        };
        Shape::Quad(quad, ink.into())
    };
    let ink = if part > 0.0 { done } else { Color::TRANSPARENT };
    vec![
        fill(bounds.width, rest),
        // At least a round dot, so a start shows.
        fill((bounds.width * part).max(HEIGHT), ink),
    ]
}

/// What has it painted alone, and where it runs from and to, since when, and
/// the time of the frame being drawn: none before its first frame.
#[derive(Default)]
struct Run {
    key: parts::Key,
    going: Option<Going>,
}

#[derive(Clone, Copy)]
struct Going {
    from: f32,
    to: f32,
    since: Instant,
    now: Instant,
}

impl Going {
    fn part(&self) -> f32 {
        let along =
            self.now.saturating_duration_since(self.since).as_secs_f32() / RUN.as_secs_f32();
        if along >= 1.0 {
            // Exactly there, or it would never rest.
            return self.to;
        }
        self.from + (self.to - self.from) * along
    }

    /// Takes in the part told at `now`.
    fn told(self, part: f32, now: Instant) -> Self {
        let going = Self { now, ..self };
        if going.to == part {
            return going;
        }
        Self {
            // Never back: a retry starts from where it is.
            from: going.part().min(part),
            to: part,
            since: now,
            now,
        }
    }
}

impl Hooks<Message> for Bar {
    type State = Run;

    fn update(
        &mut self,
        state: &mut Run,
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, Message>,
        child: &mut Inner<'_, '_, Message>,
    ) {
        if let iced::Event::Window(window::Event::RedrawRequested(now)) = event {
            let going = match state.going {
                Some(going) => going.told(self.part, *now),
                None => Going {
                    from: self.part,
                    to: self.part,
                    since: *now,
                    now: *now,
                },
            };
            state.going = Some(going);
            if arrivals() && going.part() < going.to && at.bounds.intersects(&at.viewport) {
                parts::asks(&state.key, shell, *now, RedrawRequest::NextFrame);
            }
        }
        child.update(shell);
    }

    fn draw(
        &self,
        state: &Run,
        renderer: &mut iced::Renderer,
        at: At,
        _child: &mut dyn FnMut(&mut iced::Renderer),
    ) {
        let going = state.going.filter(|_| arrivals());
        let part = going.map_or(self.part, |going| going.part());
        let (bounds, done, rest) = (at.bounds, self.done, self.rest);
        parts::draw(
            &state.key,
            renderer,
            shapes(bounds, part, done, rest),
            || {
                let to = self.part;
                Rc::new(move |now| {
                    let part = going.map_or(to, |going| Going { now, ..going }.part());
                    Painted {
                        shapes: shapes(bounds, part, done, rest),
                        // There, it rests with the window drawn whole, once.
                        due: (part < to).then_some(now),
                    }
                })
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_runs_from_one_percent_told_to_the_next_and_rests_there() {
        let start = Instant::now();
        let at = Going {
            from: 0.2,
            to: 0.2,
            since: start,
            now: start,
        };
        let told = at.told(0.6, start);
        assert!((told.part() - 0.2).abs() < 0.001);
        let half = told.told(0.6, start + RUN / 2);
        assert!((half.part() - 0.4).abs() < 0.001, "{}", half.part());
        assert_eq!(half.told(0.6, start + RUN * 2).part(), 0.6);
    }

    /// From one percent told to the next only the bar is painted; there, the
    /// window is drawn whole once, and it asks for nothing more.
    #[test]
    fn it_runs_with_no_whole_frame() {
        crate::tests::install_fonts();
        use crate::widgets::{
            come::set_arrivals, motion::set_phoenix, parts::rehearsal::Rehearsal,
        };
        use iced::Size;

        set_phoenix(true);
        set_arrivals(true);
        let size = Size::new(300.0, 50.0);
        let bar = |percent| upload_bar(percent, Color::WHITE, Color::BLACK);
        let mut window = Rehearsal::default();
        let still = window.draws(bar(20), size, None);
        assert_eq!((still.whole, still.parts), (RedrawRequest::Wait, None));

        let runs = window.draws_after(bar(20), bar(60), size);
        assert_eq!(runs.whole, RedrawRequest::Wait, "no whole frame");
        assert!(runs.parts.is_some(), "it asks for its own");
        let wide = |at: Duration| {
            let (new, next) = window.frame(runs.now + at)?;
            assert!(next.is_some(), "it goes on");
            let Shape::Quad(quad, _) = &new[0][1] else {
                panic!("a box");
            };
            Some(quad.bounds.width)
        };
        let quarter = wide(RUN / 4).expect("alone");
        let half = wide(RUN / 2).expect("alone");
        assert!((quarter - 60.0).abs() < 0.5, "{quarter}");
        assert!((half - 80.0).abs() < 0.5, "{half}");
        assert!(wide(RUN).is_none(), "there: drawn whole, once");
        set_arrivals(false);
        set_phoenix(false);
    }
}
