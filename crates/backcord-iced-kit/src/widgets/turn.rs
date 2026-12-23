//! The chevron of what folds, turning as it does ([`Look::chevron`]).

use std::time::{Duration, Instant};

use iced::{
    Color, Element, Radians,
    advanced::{
        Shell,
        image::{self as raster, Handle, Renderer as _},
    },
};

use super::{At, Hooks, Inner, Renderer, Wrap, motion, rail_motion};
use crate::{icons::Icon, look::Look};

/// How long it takes to turn, as long as the rows under it glide.
const TURN: Duration = super::GLIDE;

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
            open,
            right: self.icon(Icon::ChevronRight, size, crate::theme::rgb(color)),
            alpha: color.a,
        };
        Wrap::new(self.glyph(icon, size, color), turn).into()
    }
}

/// What [`Look::chevron`] does to its glyph.
struct Turn {
    open: bool,
    right: Handle,
    alpha: f32,
}

/// Which way it pointed last, and since when it's been turning.
#[derive(Default)]
struct Turning {
    open: Option<bool>,
    since: Option<Instant>,
    now: Option<Instant>,
}

impl Turning {
    /// A frame at `now` with it `open` or not; whether it's turning.
    fn frame(&mut self, open: bool, lively: bool, now: Instant) -> bool {
        if self.open.replace(open).is_some_and(|was| was != open) && lively {
            self.since = Some(now);
        }
        self.now = Some(now);
        if self
            .since
            .is_some_and(|since| now.saturating_duration_since(since) >= TURN)
        {
            self.since = None;
        }
        self.since.is_some()
    }

    /// How far it's turned from pointing right, in quarters, while it is.
    fn turned(&self) -> Option<f32> {
        let along = motion::shown(self.since?, self.now?, TURN);
        Some(if self.open? { along } else { 1.0 - along })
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
        if let iced::Event::Window(iced::window::Event::RedrawRequested(now)) = event
            && state.frame(self.open, rail_motion::lively(), *now)
        {
            shell.request_redraw();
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
                handle: self.right.clone(),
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
}
