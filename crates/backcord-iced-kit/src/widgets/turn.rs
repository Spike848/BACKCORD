//! The chevron of what folds, turning as it does ([`Look::chevron`]).

use std::time::{Duration, Instant};

use iced::{
    Color, Element, Radians,
    advanced::{
        Shell,
        image::{self as raster, Handle, Renderer as _},
    },
};

use super::{At, Hooks, Inner, Pic, Renderer, Wrap, motion, rail_motion};
use crate::{icons::Icon, look::Look};

/// How long it takes to turn, as long as the rows under it glide.
const TURN: Duration = super::GLIDE;

/// A chevron `size` px, one of a pair of pictures of the same ink, right and
/// down, that turns as [`Look::chevron`] does; `which` says what it folds,
/// so one in another's place doesn't turn for it.
pub fn turning<'a, M: 'a>(open: bool, pair: &[Handle; 2], size: f32, which: u64) -> Element<'a, M> {
    let turn = Turn {
        which,
        open,
        right: pair[0].clone(),
        alpha: 1.0,
    };
    Wrap::new(Pic::square(pair[usize::from(open)].clone(), size), turn).into()
}

impl Look<'_> {
    /// A chevron pointing down over what's `open` and right by what's
    /// folded, which turns from one to the other: at once unless Phoenix
    /// animations are on, or with Reduce motion.
    pub fn chevron<'a, M: 'a>(self, open: bool, size: u32, color: Color) -> Element<'a, M> {
        let icon = if open {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        let turn = Turn {
            which: 0,
            open,
            right: self.icon(Icon::ChevronRight, size, crate::theme::rgb(color)),
            alpha: color.a,
        };
        Wrap::new(self.glyph(icon, size, color), turn).into()
    }
}

/// What [`Look::chevron`] does to its glyph.
struct Turn {
    which: u64,
    open: bool,
    right: Handle,
    alpha: f32,
}

/// Which way it pointed last, and since when it's been turning, from how
/// far round.
#[derive(Default)]
struct Turning {
    which: u64,
    open: Option<bool>,
    from: f32,
    since: Option<Instant>,
    now: Option<Instant>,
}

impl Turning {
    /// A frame at `now` with it `open` or not; whether it's turning.
    fn frame(&mut self, open: bool, lively: bool, now: Instant) -> bool {
        if let Some(was) = self.open.replace(open)
            && was != open
            && lively
        {
            self.from = self.at(was, now);
            self.since = Some(now);
        }
        self.now = Some(now);
        if self
            .since
            .is_some_and(|since| now.saturating_duration_since(since) >= motion::lasts(TURN))
        {
            self.since = None;
        }
        self.since.is_some()
    }

    /// How far it's turned from pointing right, in quarters, while it is.
    fn turned(&self) -> Option<f32> {
        self.since?;
        Some(self.at(self.open?, self.now?))
    }

    /// The same at `now`, on its way to `open` or there.
    fn at(&self, open: bool, now: Instant) -> f32 {
        let to = f32::from(u8::from(open));
        self.since.map_or(to, |since| {
            self.from + (to - self.from) * motion::shown(since, now, motion::lasts(TURN))
        })
    }
}

impl<M> Hooks<M> for Turn {
    type State = Turning;

    fn update(
        &mut self,
        state: &mut Turning,
        event: &iced::Event,
        _at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        if state.which != self.which {
            *state = Turning {
                which: self.which,
                ..Turning::default()
            };
        }
        if let Some(now) = motion::redraw(event)
            && state.frame(self.open, rail_motion::lively(), now)
        {
            motion::next_frame(shell, event);
        }
        child.update(shell);
    }

    fn draw(
        &self,
        state: &Turning,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        let Some(turned) = state.turned() else {
            child(renderer);
            return;
        };
        renderer.draw_image(
            raster::Image {
                handle: crate::icons::newest(&self.right),
                filter_method: raster::FilterMethod::Linear,
                rotation: Radians(turned * std::f32::consts::FRAC_PI_2),
                border_radius: iced::border::Radius::default(),
                opacity: self.alpha,
                snap: false,
            },
            at.bounds,
            at.viewport,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chevron_turns_once_as_it_folds_and_rests() {
        let start = Instant::now();
        let mut turning = Turning::default();
        assert!(!turning.frame(true, true, start), "first seen, at rest");
        assert!(turning.frame(false, true, start), "folded, it turns");
        assert_eq!(turning.turned(), Some(1.0), "from pointing down");
        assert!(turning.frame(false, true, start + TURN / 2));
        assert!(turning.turned().is_some_and(|at| at > 0.0 && at < 1.0));
        assert!(!turning.frame(false, true, start + TURN), "and rests");
        assert_eq!(turning.turned(), None);
        assert!(!turning.frame(true, false, start + TURN), "at once");
    }

    #[test]
    fn a_chevron_turned_back_goes_on_from_where_it_is() {
        let start = Instant::now();
        let mut turning = Turning::default();
        turning.frame(false, true, start);
        turning.frame(true, true, start);
        turning.frame(true, true, start + TURN / 3);
        let turned = turning.turned().expect("on its way");
        assert!(turning.frame(false, true, start + TURN / 3));
        let back = turning.turned().expect("on its way back");
        assert!((back - turned).abs() < 1e-3, "{turned} then {back}");
    }
}
