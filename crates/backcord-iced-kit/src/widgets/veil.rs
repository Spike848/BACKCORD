//! A veil of one colour over the whole window while its theme turns by
//! itself: it comes down over the old theme, the window is drawn once in the
//! new one behind it, and it lifts. Only the veil moves, so the turn costs
//! the one drawing again it always did, and nothing flickers.

use std::time::{Duration, Instant};

use iced::{
    Color, Element,
    advanced::{Renderer as _, Shell, renderer},
};

use super::{
    At, Hooks, Inner, Renderer, Stateless, Wrap, come,
    motion::{draw_time, lasts, moment, next_frame, redraw, reduce_motion},
};

/// How long the veil takes to come down, and to lift.
pub const FALLS: Duration = Duration::from_millis(160);
pub const LIFTS: Duration = Duration::from_millis(240);

/// Whether a veil moves at all: not with Reduce motion on.
pub fn moves() -> bool {
    come::on() && !reduce_motion()
}

/// A veil coming down or lifting, since when.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Veil {
    color: Color,
    since: Instant,
    lifts: bool,
}

impl Veil {
    /// One coming down from now, in `color`.
    pub fn falls(color: Color) -> Self {
        Self {
            color: Color { a: 1.0, ..color },
            since: moment(),
            lifts: false,
        }
    }

    /// The same one lifting from now.
    pub fn lifts(self) -> Self {
        Self {
            since: moment(),
            lifts: true,
            ..self
        }
    }

    /// One still coming down turned back from as far as it is, and the part
    /// of [`LIFTS`] it takes to be gone.
    pub fn turned_back(self) -> (Self, Duration) {
        let now = moment();
        let down = come::along(self.since, now, lasts(FALLS));
        let gone = lasts(LIFTS).mul_f32(1.0 - down);
        let back = Self {
            since: now.checked_sub(gone).unwrap_or(now),
            lifts: true,
            ..self
        };
        (back, LIFTS.mul_f32(down))
    }

    /// The same one in `color`.
    pub fn colored(self, color: Color) -> Self {
        Self {
            color: Color { a: 1.0, ..color },
            ..self
        }
    }

    pub fn lifting(&self) -> bool {
        self.lifts
    }

    /// Whether it still moves at `now`, and how much of it there is.
    fn at(&self, now: Instant) -> (bool, f32) {
        let length = lasts(if self.lifts { LIFTS } else { FALLS });
        let along = come::along(self.since, now, length);
        let eased = along * along * (3.0 - 2.0 * along);
        (along < 1.0, if self.lifts { 1.0 - eased } else { eased })
    }
}

/// `child` under `veil`, if there's one. Always there, with a veil or
/// not, so the child keeps its state.
pub fn veiled<'a, M: 'a>(child: impl Into<Element<'a, M>>, veil: Option<Veil>) -> Element<'a, M> {
    Wrap::new(child, Veiled { veil }).into()
}

struct Veiled {
    veil: Option<Veil>,
}

impl<M> Hooks<M> for Veiled {
    type State = Stateless;

    fn update(
        &mut self,
        _state: &mut Stateless,
        event: &iced::Event,
        _at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        if let Some(veil) = self.veil
            && redraw(event).is_some_and(|now| veil.at(now).0)
        {
            next_frame(shell, event);
        }
        child.update(shell);
    }

    fn draw(
        &self,
        _state: &Stateless,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        child(renderer);
        let Some(veil) = self.veil else {
            return;
        };
        let (_, shade) = veil.at(draw_time());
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
                    a: shade,
                    ..veil.color
                },
            );
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_veil_comes_down_whole_and_lifts_away() {
        let down = Veil::falls(Color::from_rgba(0.2, 0.2, 0.2, 0.5));
        assert_eq!(down.color.a, 1.0, "nothing shows through it");
        assert_eq!(down.at(down.since), (true, 0.0));
        assert_eq!(down.at(down.since + FALLS), (false, 1.0));
        let up = down.lifts();
        assert!(up.lifting());
        assert_eq!(up.at(up.since), (true, 1.0));
        assert_eq!(up.at(up.since + LIFTS), (false, 0.0));
    }

    #[test]
    fn a_veil_turned_back_halfway_lifts_from_there() {
        let mut down = Veil::falls(Color::BLACK);
        down.since -= FALLS / 2;
        let (back, left) = down.turned_back();
        assert!(back.lifting() && left < LIFTS);
        // Time goes on between the two looks at the clock.
        let (moves, shade) = back.at(moment());
        assert!(moves && (0.3..0.7).contains(&shade), "{shade}");
        assert_eq!(back.colored(Color::WHITE).color, Color::WHITE);
    }
}
