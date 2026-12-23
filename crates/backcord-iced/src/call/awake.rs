//! The call full screen as its pointer rests: the pointer itself goes with
//! the controls ([`Rest`]), and they fade back in as it moves ([`Rise`]).

use std::time::{Duration, Instant};

use iced::{
    Element, Transformation,
    advanced::{Renderer as _, Shell},
    mouse, window,
};

use crate::{
    app::Message,
    widgets::{At, Hooks, Inner, Renderer, Stateless, Wrap, motion},
};

/// How long the controls take to come, and from how far below.
const RISES: Duration = Duration::from_millis(140);
const RISE: f32 = 12.0;

/// Hides the pointer over its child while `resting`. It's around the whole
/// screen rather than a layer over it: a layer with a pointer of its own
/// takes the clicks of those under it.
pub struct Rest {
    resting: bool,
}

impl Rest {
    pub fn new<'a>(
        child: impl Into<Element<'a, Message>>,
        resting: bool,
    ) -> Wrap<'a, Self, Message> {
        Wrap::new(child, Self { resting })
    }
}

impl Hooks<Message> for Rest {
    type State = Stateless;

    fn interaction(
        &self,
        _state: &Stateless,
        at: At,
        child: mouse::Interaction,
    ) -> mouse::Interaction {
        if self.resting && at.cursor.is_over(at.bounds) {
            mouse::Interaction::Hidden
        } else {
            child
        }
    }
}

/// Fades its child in, rising the last pixels into its place, from when it's
/// first drawn: at once with Reduce Motion. It takes presses where it will
/// be from the start.
pub struct Rise;

impl Rise {
    pub fn new<'a>(child: impl Into<Element<'a, Message>>) -> Wrap<'a, Self, Message> {
        Wrap::new(child, Self)
    }
}

/// When it was first drawn, and whether it's there.
#[derive(Default)]
pub struct Rising {
    since: Option<Instant>,
    there: bool,
}

impl Hooks<Message> for Rise {
    type State = Rising;

    fn update(
        &mut self,
        state: &mut Rising,
        event: &iced::Event,
        _at: At,
        shell: &mut Shell<'_, Message>,
        child: &mut Inner<'_, '_, Message>,
    ) {
        if !state.there
            && let iced::Event::Window(window::Event::RedrawRequested(now)) = event
        {
            let since = *state.since.get_or_insert(*now);
            state.there = motion::reduce_motion() || now.saturating_duration_since(since) >= RISES;
            if !state.there {
                shell.request_redraw();
            }
        }
        child.update(shell);
    }

    fn draw(
        &self,
        state: &Rising,
        renderer: &mut Renderer,
        _at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        let Some(since) = state.since.filter(|_| !state.there) else {
            child(renderer);
            return;
        };
        let shown = motion::shown(since, Instant::now(), RISES);
        let below = Transformation::translate(0.0, RISE * (1.0 - shown));
        backcord_iced_kit::renderer::faded(shown, || {
            renderer.with_transformation(below, |renderer| child(renderer));
        });
    }
}
