//! The tint on a message just jumped to: whole while it's found, then it
//! fades, drawn under the row on the window's redraws and only while it
//! fades. With Reduce motion on, or Phoenix animations off, it stays whole
//! until it goes. A row without one keeps nothing and asks for nothing.

use std::time::{Duration, Instant};

use iced::{
    Color, Element,
    advanced::{Shell, renderer},
    window,
};

use crate::{
    app::Message,
    widgets::{At, Hooks, Inner, Wrap, come::arrivals},
};

use super::JUMP_LIT;

/// How long the tint takes to fade, at the end of [`JUMP_LIT`].
const FADE: Duration = Duration::from_millis(600);

/// `row` over `ink`, for the jump numbered `jump`: another jump to the same
/// message starts it anew. None for a row not jumped to.
pub fn under<'a>(
    row: impl Into<Element<'a, Message>>,
    ink: Option<Color>,
    jump: u64,
) -> Element<'a, Message> {
    Wrap::new(row, Flash { ink, jump }).into()
}

struct Flash {
    ink: Option<Color>,
    jump: u64,
}

/// The jump shown, since when, and the time of the frame being drawn.
#[derive(Default)]
struct Shown {
    jump: Option<(u64, Instant)>,
    now: Option<Instant>,
}

/// How much of the tint shows `elapsed` after the jump.
fn strength(elapsed: Duration) -> f32 {
    let left = JUMP_LIT.saturating_sub(elapsed).as_secs_f32();
    (left / FADE.as_secs_f32()).min(1.0)
}

impl Hooks<Message> for Flash {
    type State = Shown;

    fn update(
        &mut self,
        state: &mut Shown,
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, Message>,
        child: &mut Inner<'_, '_, Message>,
    ) {
        if let iced::Event::Window(window::Event::RedrawRequested(now)) = event {
            if self.ink.is_none() {
                state.jump = None;
            } else {
                let since = match state.jump {
                    Some((jump, since)) if jump == self.jump => since,
                    _ => *now,
                };
                state.jump = Some((self.jump, since));
                state.now = Some(*now);
                let elapsed = now.saturating_duration_since(since);
                if arrivals() && elapsed < JUMP_LIT && at.bounds.intersects(&at.viewport) {
                    if elapsed + FADE < JUMP_LIT {
                        shell.request_redraw_at(since + (JUMP_LIT - FADE));
                    } else {
                        shell.request_redraw();
                    }
                }
            }
        }
        child.update(shell);
    }

    fn draw(
        &self,
        state: &Shown,
        renderer: &mut iced::Renderer,
        at: At,
        child: &mut dyn FnMut(&mut iced::Renderer),
    ) {
        use iced::advanced::Renderer as _;
        if let Some(ink) = self.ink {
            let shown = match (state.jump, state.now) {
                (Some((jump, since)), Some(now)) if jump == self.jump && arrivals() => {
                    strength(now.saturating_duration_since(since))
                }
                _ => 1.0,
            };
            if shown > 0.0 {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: at.bounds,
                        ..Default::default()
                    },
                    Color {
                        a: ink.a * shown,
                        ..ink
                    },
                );
            }
        }
        child(renderer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tint_holds_then_fades_to_nothing() {
        assert_eq!(strength(Duration::ZERO), 1.0);
        assert_eq!(strength(JUMP_LIT - FADE), 1.0);
        let half = strength(JUMP_LIT - FADE / 2);
        assert!((half - 0.5).abs() < 0.01, "{half}");
        assert_eq!(strength(JUMP_LIT), 0.0);
        assert_eq!(strength(JUMP_LIT * 2), 0.0);
    }
}
