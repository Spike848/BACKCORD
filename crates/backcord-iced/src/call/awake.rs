//! The call full screen as its pointer rests: the pointer itself goes with
//! the controls ([`Rest`]), and they fade back in as it moves ([`Rise`]),
//! which is told now and then rather than at each of its moves ([`Stirs`]).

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

/// When it was first drawn, the time of the frame being drawn, and whether
/// it's there.
#[derive(Default)]
pub struct Rising {
    since: Option<Instant>,
    now: Option<Instant>,
    there: bool,
}

impl Rising {
    /// A frame at `now`; whether it's still rising.
    fn frame(&mut self, now: Instant) -> bool {
        let since = *self.since.get_or_insert(now);
        self.now = Some(now);
        self.there = motion::reduce_motion() || now.saturating_duration_since(since) >= RISES;
        !self.there
    }

    /// How far it has come in the frame being drawn, while it's rising: by
    /// that frame's own time, not by when its drawing got to it, which
    /// varies from frame to frame with what else is drawn.
    fn risen(&self) -> Option<f32> {
        if self.there {
            return None;
        }
        Some(motion::shown(self.since?, self.now?, RISES))
    }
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
            && state.frame(*now)
        {
            shell.request_redraw();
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
        let Some(shown) = state.risen() else {
            child(renderer);
            return;
        };
        let below = Transformation::translate(0.0, RISE * (1.0 - shown));
        backcord_iced_kit::renderer::faded(shown, || {
            renderer.with_transformation(below, |renderer| child(renderer));
        });
    }
}

/// The least time between two words of the pointer moving over the call.
const TOLD_APART: Duration = Duration::from_millis(250);

/// Says the pointer moves over its child ([`Event::Stir`]): at once while
/// the controls are `away`, which it brings back, else at most every
/// [`TOLD_APART`]. Each word builds the whole view again, and a mouse says
/// it moved up to a thousand times a second: said each time, the call's
/// pictures waited for views in which nothing had changed.
pub struct Stirs {
    away: bool,
}

impl Stirs {
    pub fn new<'a>(child: impl Into<Element<'a, Message>>, away: bool) -> Wrap<'a, Self, Message> {
        Wrap::new(child, Self { away })
    }
}

/// When the pointer's moving was last told.
#[derive(Default)]
pub struct Told(Option<Instant>);

impl Told {
    /// Whether a move at `now` is told.
    fn moved(&mut self, away: bool, now: Instant) -> bool {
        let tells = away
            || self
                .0
                .is_none_or(|last| now.saturating_duration_since(last) >= TOLD_APART);
        if tells {
            self.0 = Some(now);
        }
        tells
    }
}

impl Hooks<Message> for Stirs {
    type State = Told;

    fn update(
        &mut self,
        state: &mut Told,
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, Message>,
        child: &mut Inner<'_, '_, Message>,
    ) {
        child.update(shell);
        if matches!(event, iced::Event::Mouse(mouse::Event::CursorMoved { .. }))
            && at.cursor.is_over(at.bounds)
            && state.moved(self.away, Instant::now())
        {
            shell.publish(Message::Call(super::Event::Stir));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_of_the_pointer_moving_is_told_four_times() {
        let (start, mut told) = (Instant::now(), Told::default());
        let count = (0..1000)
            .filter(|ms| told.moved(false, start + Duration::from_millis(*ms)))
            .count();
        assert_eq!(count, 4, "not at each of its thousand moves");
        let mut told = Told::default();
        assert!(told.moved(false, start));
        assert!(!told.moved(false, start + Duration::from_millis(1)));
        assert!(
            told.moved(true, start + Duration::from_millis(2)),
            "the controls away, it brings them back at once"
        );
    }

    #[test]
    fn the_controls_rise_by_each_frames_own_time() {
        let start = Instant::now();
        let mut rising = Rising::default();
        assert_eq!(rising.risen(), None, "nothing before its first frame");
        assert!(rising.frame(start));
        assert_eq!(rising.risen(), Some(0.0));
        // At 240 frames a second each goes on from the one before.
        let mut before = 0.0;
        for frame in 1..33_u32 {
            assert!(rising.frame(start + Duration::from_micros(4167) * frame));
            let risen = rising.risen().expect("on its way");
            assert!(risen > before, "frame {frame}: {before} then {risen}");
            before = risen;
        }
        assert!(!rising.frame(start + RISES));
        assert_eq!(rising.risen(), None, "there");
    }
}
