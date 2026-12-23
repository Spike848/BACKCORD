//! The bar under a message whose files go. How many percent went is told
//! four times a second: the bar runs from one to the next on the window's
//! redraws, and rests in between. With Reduce motion on it goes there at
//! once.

use std::time::{Duration, Instant};

use iced::{
    Color, Element, Rectangle,
    advanced::{Shell, renderer},
    widget::Space,
    window,
};

use crate::{
    app::Message,
    widgets::{At, Hooks, Inner, Wrap, come::arrivals},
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

/// Where it runs from and to, since when, and the time of the frame being
/// drawn. None before its first frame.
#[derive(Default)]
struct Run(Option<Going>);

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
            let going = match state.0 {
                Some(going) => going.told(self.part, *now),
                None => Going {
                    from: self.part,
                    to: self.part,
                    since: *now,
                    now: *now,
                },
            };
            state.0 = Some(going);
            if arrivals() && going.part() < going.to && at.bounds.intersects(&at.viewport) {
                shell.request_redraw();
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
        use iced::advanced::Renderer as _;
        let part = match state.0 {
            Some(going) if arrivals() => going.part(),
            _ => self.part,
        };
        let mut fill = |width: f32, ink: Color| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle { width, ..at.bounds },
                    border: iced::Border::default().rounded(HEIGHT / 2.0),
                    ..Default::default()
                },
                ink,
            );
        };
        fill(at.bounds.width, self.rest);
        if part > 0.0 {
            // At least a round dot, so a start shows.
            fill((at.bounds.width * part).max(HEIGHT), self.done);
        }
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
}
