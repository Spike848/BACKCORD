//! The call full screen as its pointer rests: the pointer itself goes with
//! the controls ([`Rest`]), and they fade back in as it moves ([`Rise`]),
//! which is told as they come back alone: while they show, each move only
//! notes when it was ([`Stirs`], [`Moves`]).

use std::{
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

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

/// When the pointer last moved over the call full screen, noted by
/// [`Stirs`] without a word to the window and read by what looks whether the
/// controls should go: with the time they came, whose moves alone count.
#[derive(Clone, Default)]
pub struct Moves(Arc<Mutex<Option<(Instant, Instant)>>>);

impl Moves {
    fn note(&self, stirred: Instant, now: Instant) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some((stirred, now));
    }

    /// Since when the pointer is still, the controls being there since
    /// `stirred`.
    pub fn since(&self, stirred: Instant) -> Instant {
        match *self.0.lock().unwrap_or_else(PoisonError::into_inner) {
            Some((of, moved)) if of == stirred => moved.max(stirred),
            _ => stirred,
        }
    }
}

/// A move changes nothing of what listens for it.
impl std::hash::Hash for Moves {
    fn hash<H: std::hash::Hasher>(&self, _state: &mut H) {}
}

/// Says the pointer moves over its child ([`Event::Stir`](super::Event::Stir))
/// while the controls are away, which it brings back; while they show, there
/// since `stirred`, it's only noted in `moves`. Each word builds the whole
/// view again, and a mouse says it moved up to a thousand times a second:
/// the call's pictures waited for views in which nothing had changed.
pub struct Stirs {
    stirred: Option<Instant>,
    moves: Moves,
}

impl Stirs {
    pub fn new<'a>(
        child: impl Into<Element<'a, Message>>,
        stirred: Option<Instant>,
        moves: Moves,
    ) -> Wrap<'a, Self, Message> {
        Wrap::new(child, Self { stirred, moves })
    }
}

impl Hooks<Message> for Stirs {
    type State = Stateless;

    fn update(
        &mut self,
        _state: &mut Stateless,
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, Message>,
        child: &mut Inner<'_, '_, Message>,
    ) {
        child.update(shell);
        if matches!(event, iced::Event::Mouse(mouse::Event::CursorMoved { .. }))
            && at.cursor.is_over(at.bounds)
        {
            match self.stirred {
                Some(stirred) => self.moves.note(stirred, Instant::now()),
                None => shell.publish(Message::Call(super::Event::Stir)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pointer moving over the call builds no view while the controls
    /// show, and they still count from its last move.
    #[test]
    fn a_pointer_moving_over_shown_controls_says_nothing() {
        let moves = Moves::default();
        let told = |stirred| {
            crate::tests::install_fonts();
            let child = iced::widget::Space::new().width(400).height(300);
            let view: Element<'_, Message> = Stirs::new(child, stirred, moves.clone()).into();
            let mut ui = iced_test::Simulator::with_size(
                iced::Settings::default(),
                iced::Size::new(400.0, 300.0),
                view,
            );
            for x in 0..20_u8 {
                ui.point_at(iced::Point::new(10.0 + f32::from(x), 20.0));
                let _ = ui.simulate([iced::Event::Mouse(mouse::Event::CursorMoved {
                    position: iced::Point::new(10.0 + f32::from(x), 20.0),
                })]);
            }
            ui.into_messages().count()
        };
        assert_eq!(told(None), 20, "away, they come back at once");
        let stirred = Instant::now();
        assert_eq!(moves.since(stirred), stirred);
        assert_eq!(told(Some(stirred)), 0);
        assert!(moves.since(stirred) > stirred, "still since the last move");
        // One before the controls came back isn't theirs.
        let later = Instant::now();
        assert_eq!(moves.since(later), later);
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
