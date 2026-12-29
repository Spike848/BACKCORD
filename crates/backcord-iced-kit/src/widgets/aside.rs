//! What stands beside the thing being read, under a shade of one colour:
//! it fades in, and lifts while the pointer is over it. Frames are asked for
//! only while it fades, so a shade at rest costs nothing.

use std::time::{Duration, Instant};

use iced::{
    Color, Element,
    advanced::{Renderer as _, Shell, renderer},
};

use super::{
    At, Hooks, Inner, Renderer, Wrap, come,
    motion::{draw_time, lasts, moment, next_frame, redraw, reduce_motion},
};

/// How long the shade takes to come, and to lift.
const FADES: Duration = Duration::from_millis(200);
/// How much of what's under it a shade hides.
const SHADE: f32 = 0.62;

/// `child` under a shade of `ground` while `shaded`. Always there, shaded
/// or not, so the child keeps its state.
pub fn aside<'a, M: 'a>(
    child: impl Into<Element<'a, M>>,
    ground: Color,
    shaded: bool,
) -> Element<'a, M> {
    Wrap::new(child, Aside { ground, shaded }).into()
}

struct Aside {
    ground: Color,
    shaded: bool,
}

/// Where the shade goes, from where and since when; none before the first
/// event, when it's at its place already.
#[derive(Default)]
struct Shade {
    going: Option<Going>,
}

#[derive(Clone, Copy)]
struct Going {
    from: f32,
    to: f32,
    since: Option<Instant>,
}

impl Going {
    /// How much of the shade there is at `now`, and whether it still moves.
    fn at(&self, now: Instant) -> (f32, bool) {
        let Some(since) = self.since else {
            return (self.to, false);
        };
        let along = come::along(since, now, lasts(FADES));
        let eased = along * along * (3.0 - 2.0 * along);
        (self.from + (self.to - self.from) * eased, along < 1.0)
    }
}

impl Shade {
    /// Has it go to `to` from where it is at `now`, at once where nothing
    /// `moves`. Whether that's somewhere new.
    fn go(&mut self, to: f32, now: Instant, moves: bool) -> bool {
        let Some(going) = &mut self.going else {
            self.going = Some(Going {
                from: to,
                to,
                since: None,
            });
            return true;
        };
        if going.to == to {
            return false;
        }
        let (from, _) = going.at(now);
        *going = Going {
            from,
            to,
            since: moves.then_some(now),
        };
        true
    }

    /// Whether it still moves at `now`; once it doesn't, it's at rest.
    fn moves(&mut self, now: Instant) -> bool {
        let Some(going) = &mut self.going else {
            return false;
        };
        let (_, moves) = going.at(now);
        if !moves {
            going.since = None;
        }
        moves
    }
}

impl<M> Hooks<M> for Aside {
    type State = Shade;

    fn update(
        &mut self,
        state: &mut Shade,
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        let lit = !self.shaded || at.cursor.is_over(at.bounds);
        let to = if lit { 0.0 } else { 1.0 };
        let frame = redraw(event);
        let now = frame.unwrap_or_else(moment);
        if state.go(to, now, come::on() && !reduce_motion()) && frame.is_none() {
            shell.request_redraw();
        }
        if frame.is_some_and(|now| state.moves(now)) {
            next_frame(shell, event);
        }
        child.update(shell);
    }

    fn draw(
        &self,
        state: &Shade,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        child(renderer);
        let shade = match &state.going {
            Some(going) => going.at(draw_time()).0,
            None => f32::from(u8::from(self.shaded)),
        };
        if shade <= 0.0 {
            return;
        }
        // A layer of its own: text and pictures are drawn over the grounds
        // of the layer they're in.
        renderer.with_layer(at.bounds, |renderer| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: at.bounds,
                    ..renderer::Quad::default()
                },
                Color {
                    a: shade * SHADE,
                    ..self.ground
                },
            );
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shade_is_there_at_first_then_fades_and_rests() {
        let start = Instant::now();
        let mut shade = Shade::default();
        assert!(shade.go(1.0, start, true));
        assert!(!shade.moves(start), "nothing fades as the window opens");
        assert!(!shade.go(1.0, start, true), "it's there already");
        assert!(shade.go(0.0, start, true));
        assert!(shade.moves(start + FADES / 2));
        let (halfway, _) = shade.going.expect("a shade").at(start + FADES / 2);
        assert!((0.4..0.6).contains(&halfway), "{halfway}");
        // Turned back halfway, it goes on from there.
        assert!(shade.go(1.0, start + FADES / 2, true));
        let (from, _) = shade.going.expect("a shade").at(start + FADES / 2);
        assert!((from - halfway).abs() < 0.001, "{from}");
        assert!(!shade.moves(start + FADES * 2), "at rest it asks for none");
    }

    #[test]
    fn with_nothing_moving_a_shade_goes_at_once() {
        let start = Instant::now();
        let mut shade = Shade::default();
        shade.go(0.0, start, false);
        assert!(shade.go(1.0, start, false));
        assert_eq!(shade.going.expect("a shade").at(start), (1.0, false));
        assert!(!shade.moves(start));
    }
}
