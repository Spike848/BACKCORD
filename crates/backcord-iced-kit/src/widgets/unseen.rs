//! What can't be seen asks for no frames. iced redraws the whole window for
//! any one widget that asks, so a flame burning under a call over the whole
//! screen has all of it drawn again with every frame of the screen.

use std::time::{Duration, Instant};

use iced::{
    Element,
    advanced::Shell,
    window::{self, RedrawRequest},
};

use super::{At, Hooks, Inner, Wrap};

/// How often what can't be seen is still redrawn, for what it does beside
/// drawing.
pub const UNSEEN: Duration = Duration::from_secs(1);

/// How long something is covered before it rests: what comes over it is
/// see-through until it has come in.
const COMES_IN: Duration = Duration::from_millis(600);

/// `child`, which while it's `unseen` hears everything as ever and has the
/// window redrawn for it at most once each [`UNSEEN`]. Always there, seen or
/// not, so the child keeps its state.
pub fn unseen<'a, M: 'a>(child: impl Into<Element<'a, M>>, unseen: bool) -> Element<'a, M> {
    Wrap::new(child, Unseen { unseen }).into()
}

struct Unseen {
    unseen: bool,
}

/// Since when it's unseen, and whether it rests by now.
#[derive(Default)]
struct Resting {
    since: Option<Instant>,
    rests: bool,
}

impl<M> Hooks<M> for Unseen {
    type State = Resting;

    fn update(
        &mut self,
        state: &mut Resting,
        event: &iced::Event,
        _at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        let now = match event {
            iced::Event::Window(window::Event::RedrawRequested(now)) => Some(*now),
            _ => None,
        };
        if !self.unseen {
            *state = Resting::default();
        } else if let Some(now) = now {
            let since = *state.since.get_or_insert(now);
            state.rests = now.saturating_duration_since(since) >= COMES_IN;
        }
        if !state.rests {
            child.update(shell);
            return;
        }
        let others = shell.redraw_request();
        Shell::replace_redraw_request(shell, RedrawRequest::Wait);
        // Its moving pictures ask through the shell too, to be held back.
        iced_runtime::pictures::without(|| child.update(shell));
        let asked = shell.redraw_request();
        Shell::replace_redraw_request(shell, others);
        // Asked at another event, it waits for the next redraw: the window
        // keeps one time to redraw at, and a later one would take the place
        // of what's seen's.
        if let Some(now) = now {
            let soonest = now + UNSEEN;
            match asked {
                RedrawRequest::Wait => {}
                RedrawRequest::NextFrame => shell.request_redraw_at(soonest),
                RedrawRequest::At(at) => shell.request_redraw_at(at.max(soonest)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use iced::{
        Font, Pixels, Size,
        advanced::renderer::Headless as _,
        mouse,
        widget::{Space, stack},
    };
    use iced_test::runtime::{
        UserInterface,
        user_interface::{Cache, State},
    };

    use super::*;
    use crate::{
        testing::Message,
        widgets::{flames, live::set_game_mode, motion::set_reduce_motion},
    };

    /// What a window of `view` asks for at each of `events`, one after
    /// another.
    fn asks(view: Element<'_, Message>, events: &[iced::Event]) -> Vec<RedrawRequest> {
        // This test's own, whatever those beside it switch on.
        set_game_mode(false);
        set_reduce_motion(false);
        crate::testing::install_fonts();
        let mut renderer = iced_test::futures::futures::executor::block_on(iced::Renderer::new(
            Font::DEFAULT,
            Pixels(16.0),
            None,
        ))
        .expect("a headless renderer");
        let size = Size::new(200.0, 50.0);
        let mut ui = UserInterface::build(view, size, Cache::default(), &mut renderer);
        events
            .iter()
            .map(|event| {
                let (state, _) = ui.update(
                    std::slice::from_ref(event),
                    mouse::Cursor::Unavailable,
                    &mut renderer,
                    &mut iced::advanced::clipboard::Null,
                    &mut Vec::new(),
                );
                match state {
                    State::Updated { redraw_request, .. } => redraw_request,
                    State::Outdated => panic!("laid out as it was"),
                }
            })
            .collect()
    }

    fn burning<'a>() -> Element<'a, Message> {
        let flame = flames::Flame::new(flames::Tone::Rest, true);
        flames::flames(Space::new().width(40).height(30), flame)
    }

    fn at(now: Instant) -> iced::Event {
        iced::Event::Window(window::Event::RedrawRequested(now))
    }

    #[test]
    fn what_cant_be_seen_redraws_the_window_once_a_second() {
        let start = Instant::now();
        let later = start + Duration::from_secs(1);
        let events = [at(start), at(later)];
        let next = RedrawRequest::NextFrame;
        assert_eq!(asks(unseen(burning(), false), &events), [next, next]);
        // As ever while what covers it comes in.
        assert_eq!(
            asks(unseen(burning(), true), &events),
            [next, RedrawRequest::At(later + UNSEEN)]
        );
    }

    #[test]
    fn whats_seen_beside_it_moves_on() {
        let start = Instant::now();
        let events = [at(start), at(start + Duration::from_secs(1))];
        let view = stack![unseen(burning(), true), burning()].into();
        assert_eq!(asks(view, &events)[1], RedrawRequest::NextFrame);
    }
}
