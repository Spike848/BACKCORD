//! A small picture that says how something is, a presence dot, going from
//! one to the next ([`Blend`]): the new one fades in over the last in a
//! moment, its colour and its shape at once. It asks for frames only
//! meanwhile. With Phoenix animations off, or Reduce motion on, it
//! changes at once, as when the place it's in shows someone else.

use std::time::{Duration, Instant};

use iced::{
    Element, Length, Point, Rectangle, Size, Theme,
    advanced::{
        Clipboard, Layout, Shell, Widget,
        image::Handle,
        layout, mouse, renderer,
        widget::{Tree, tree},
    },
};

use super::{
    Renderer,
    come::arrivals,
    draw_picture,
    motion::{draw_time, lasts, next_frame, redraw, shown},
};

/// How long one takes to become the next.
pub const BLEND: Duration = Duration::from_millis(180);

/// A picture and where it goes in the widget's room.
type Placed = (Handle, Rectangle);

/// A picture over something `size` large, which blends into the next.
pub struct Blend {
    who: u64,
    which: Option<u64>,
    picture: Option<Placed>,
    size: Size,
}

impl Blend {
    /// What `who` shows: the picture `which` names and where it goes, or
    /// none. Only another `which` of the same `who` blends.
    pub fn new(who: u64, shown: Option<(u64, Handle, Rectangle)>, size: Size) -> Self {
        let which = shown.as_ref().map(|(which, ..)| *which);
        Self {
            who,
            which,
            picture: shown.map(|(_, handle, at)| (handle, at)),
            size,
        }
    }
}

/// What it showed at the last frame, and what that took the place of.
#[derive(Default)]
struct State {
    last: Option<Last>,
    before: Option<Placed>,
    since: Option<Instant>,
}

struct Last {
    who: u64,
    which: Option<u64>,
    picture: Option<Placed>,
}

impl State {
    /// Takes in what's shown at `now`; whether it still blends.
    fn take(&mut self, blend: &Blend, now: Instant) -> bool {
        let same = self.last.as_ref().is_some_and(|last| last.who == blend.who);
        let kept = same
            && self
                .last
                .as_ref()
                .is_some_and(|last| last.which == blend.which);
        if !kept {
            let last = self.last.take();
            let blends = same && arrivals();
            self.before = last.filter(|_| blends).and_then(|last| last.picture);
            self.since = blends.then_some(now);
        }
        // The same one on another ground is another picture.
        self.last = Some(Last {
            who: blend.who,
            which: blend.which,
            picture: blend.picture.clone(),
        });
        if self
            .since
            .is_some_and(|since| shown(since, now, lasts(BLEND)) >= 1.0)
        {
            self.since = None;
            self.before = None;
        }
        self.since.is_some()
    }

    /// How far `blend` has come at `now`: all the way for one not taken in.
    fn along(&self, blend: &Blend, now: Instant) -> f32 {
        self.last
            .as_ref()
            .filter(|last| (last.who, last.which) == (blend.who, blend.which))
            .and(self.since)
            .map_or(1.0, |since| shown(since, now, lasts(BLEND)))
    }
}

impl<M> Widget<M, Theme, Renderer> for Blend {
    fn size(&self) -> Size<Length> {
        Size::new(
            Length::Fixed(self.size.width),
            Length::Fixed(self.size.height),
        )
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        _limits: &layout::Limits,
    ) -> layout::Node {
        layout::Node::new(self.size)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &iced::Event,
        _layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        _viewport: &Rectangle,
    ) {
        if let Some(now) = redraw(event)
            && tree.state.downcast_mut::<State>().take(self, now)
        {
            next_frame(shell, event);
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
        _viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let along = state.along(self, draw_time());
        let origin = layout.bounds().position() - Point::ORIGIN;
        if along < 1.0
            && let Some((before, at)) = &state.before
        {
            // Under one in its very place it stays whole, or what's behind
            // both would show through.
            let covered = self.picture.as_ref().is_some_and(|(_, over)| over == at);
            let opacity = if covered { 1.0 } else { 1.0 - along };
            draw_picture(renderer, before, *at + origin, [0.0; 4], opacity);
        }
        if let Some((picture, at)) = &self.picture {
            draw_picture(renderer, picture, *at + origin, [0.0; 4], along);
        }
    }
}

impl<'a, M: 'a> From<Blend> for Element<'a, M> {
    fn from(blend: Blend) -> Self {
        Element::new(blend)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        super::motion::{set_phoenix, set_reduce_motion},
        *,
    };

    fn dot(who: u64, which: Option<u64>) -> Blend {
        let size = Size::new(16.0, 16.0);
        let shown = which.map(|which| {
            let handle = Handle::from_rgba(1, 1, vec![0u8; 4]);
            (which, handle, Rectangle::with_size(size))
        });
        Blend::new(who, shown, size)
    }

    #[test]
    fn a_dot_blends_into_the_next_of_the_same_person_only() {
        set_phoenix(true);
        let (mut state, now) = (State::default(), Instant::now());
        assert!(!state.take(&dot(1, Some(1)), now), "first shown as it is");
        assert_eq!(state.along(&dot(1, Some(2)), now), 1.0, "not taken in yet");
        assert!(state.take(&dot(1, Some(2)), now));
        assert_eq!(state.along(&dot(1, Some(2)), now), 0.0);
        assert!(state.before.is_some());
        assert!(!state.take(&dot(1, Some(2)), now + BLEND), "then it rests");
        assert!(state.before.is_none());
        assert!(state.take(&dot(1, None), now + BLEND), "gone, it fades out");
        assert!(!state.take(&dot(2, Some(1)), now + BLEND), "someone else");
        assert!(state.before.is_none());
        set_reduce_motion(true);
        assert!(!state.take(&dot(2, Some(2)), now + BLEND), "Reduce motion");
        set_reduce_motion(false);
        set_phoenix(false);
    }
}
