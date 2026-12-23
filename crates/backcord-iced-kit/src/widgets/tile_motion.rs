//! A call tile's own motion, as Discord's Phoenix client moves them: a
//! camera not yet showing is a dark placeholder with Discord's two
//! "wandering cubes" going round its middle ([`placeholder`]), which fades
//! in as the grid appears; a camera's first picture fades in over it
//! ([`VIDEO_FADE`], drawn by the window's video); and tiles slide to their
//! new places when people join or leave ([`glide`]). The placeholder's
//! fade and the slide take Phoenix's times only with Phoenix animations
//! on ([`super::motion::phoenix`]); else they're there at once. The cubes
//! and the picture's fade always move: they cost a redraw a frame only
//! while they show.
//!
//! What fades does it with the alpha of each quad or picture it draws.

use std::time::{Duration, Instant};

use iced::{
    Color, Element, Length, Point, Rectangle, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Renderer as _, Shell, Widget, layout, renderer,
        widget::{Tree, tree},
    },
    mouse, window,
};

use super::{At, Hooks, Inner, Renderer, Stateless, Wrap, motion::shown};

/// A camera's first picture fading in over its placeholder.
pub const VIDEO_FADE: Duration = Duration::from_millis(155);
/// One turn of the cubes round the placeholder's middle.
pub const CUBES_TURN: Duration = Duration::from_millis(1200);
/// A cube's side, and how far from the middle the corners it goes round
/// are.
const CUBE: f32 = 6.0;
const REACH: f32 = 7.0;

/// How long the placeholder takes to fade in as the grid appears:
/// Phoenix's 60 ms, else none, as with Reduce Motion.
pub fn placeholder_fade() -> Duration {
    if super::motion::phoenix() && !super::motion::reduce_motion() {
        Duration::from_millis(60)
    } else {
        Duration::ZERO
    }
}

/// How long a tile takes to slide to its new place: Phoenix's 200 ms, else
/// none, as with Reduce Motion.
pub fn glide_time() -> Duration {
    if super::motion::phoenix() && !super::motion::reduce_motion() {
        Duration::from_millis(200)
    } else {
        Duration::ZERO
    }
}

/// Where the two cubes are `t` of a turn in, from the middle, and how
/// large: each goes round the corners of a square, a quarter a corner,
/// eased in and out and shrinking between them; the second half a turn
/// behind the first, so they swap corners.
pub fn cubes(t: f32) -> [(Vector, f32); 2] {
    let corners = [
        Vector::new(-REACH, -REACH),
        Vector::new(REACH, -REACH),
        Vector::new(REACH, REACH),
        Vector::new(-REACH, REACH),
    ];
    let at = |t: f32| {
        let t = t.rem_euclid(1.0) * 4.0;
        let corner = (t.floor() as usize).min(3);
        let along = t - corner as f32;
        // Eased in and out along each side.
        let eased = along * along * (3.0 - 2.0 * along);
        let (from, to) = (corners[corner], corners[(corner + 1) % 4]);
        let place = from + (to - from) * eased;
        let size = CUBE * (1.0 - 0.3 * (std::f32::consts::PI * along).sin());
        (place, size)
    };
    [at(t), at(t + 0.5)]
}

/// A camera's tile until its first picture: `ground` with its corners
/// `radius` round, fading in as it first shows, and the cubes in
/// `accent` in its middle.
pub fn placeholder<'a, M: 'a>(ground: Color, accent: Color, radius: f32) -> Element<'a, M> {
    Element::new(Placeholder {
        ground,
        accent,
        radius,
    })
}

struct Placeholder {
    ground: Color,
    accent: Color,
    radius: f32,
}

/// When the placeholder first showed.
#[derive(Default)]
struct Since(Option<Instant>);

impl<M> Widget<M, Theme, Renderer> for Placeholder {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Since>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Since::default())
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::Node::new(limits.max())
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &iced::Event,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        if let iced::Event::Window(window::Event::RedrawRequested(now)) = event {
            let since = tree.state.downcast_mut::<Since>();
            since.0.get_or_insert(*now);
            // The cubes go round while it shows, a frame at the pace Game
            // Mode allows, as the flames do; scrolled out of view, they
            // ask for none.
            if viewport.intersects(&layout.bounds()) {
                shell.request_redraw_at(*now + super::paced(super::flames::FRAME));
            }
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
        let now = Instant::now();
        let since = tree.state.downcast_ref::<Since>().0.unwrap_or(now);
        let shown = shown(since, now, placeholder_fade());
        let bounds = layout.bounds();
        let faded = |color: Color| Color {
            a: color.a * shown,
            ..color
        };
        renderer.fill_quad(
            renderer::Quad {
                bounds,
                border: iced::Border::default().rounded(self.radius),
                ..Default::default()
            },
            faded(self.ground),
        );
        let turn = now.saturating_duration_since(since).as_secs_f32() / CUBES_TURN.as_secs_f32();
        let middle = bounds.center();
        for (place, side) in cubes(turn) {
            let at = Point::new(
                middle.x + place.x - side / 2.0,
                middle.y + place.y - side / 2.0,
            );
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle::new(at, Size::new(side, side)),
                    border: iced::Border::default().rounded(1.0),
                    ..Default::default()
                },
                faded(self.accent),
            );
        }
    }
}

/// A tile moving to its place: drawn `from` its place's offset at
/// `since`, sliding home over [`glide_time`], eased out. Where the
/// pointer finds it is its place all along.
pub fn glide<'a, M: 'a>(
    tile: impl Into<Element<'a, M>>,
    from: Vector,
    since: Instant,
) -> Element<'a, M> {
    Wrap::new(tile, Glide { from, since }).into()
}

/// How far from its place a tile gliding `from` since `since` is drawn
/// at `now`.
pub fn glided(from: Vector, since: Instant, now: Instant) -> Vector {
    from * (1.0 - shown(since, now, glide_time()))
}

struct Glide {
    from: Vector,
    since: Instant,
}

impl<M> Hooks<M> for Glide {
    type State = Stateless;

    fn update(
        &mut self,
        _state: &mut Stateless,
        event: &iced::Event,
        _at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        if let iced::Event::Window(window::Event::RedrawRequested(now)) = event
            && glided(self.from, self.since, *now) != Vector::ZERO
        {
            shell.request_redraw();
        }
        child.update(shell);
    }

    fn draw(
        &self,
        _state: &Stateless,
        renderer: &mut Renderer,
        _at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        let off = glided(self.from, self.since, Instant::now());
        if off == Vector::ZERO {
            child(renderer);
        } else {
            renderer.with_translation(off, |renderer| child(renderer));
        }
    }
}

/// An emoji sent in a call, rising from the foot of its sender's tile
/// to its top over `lasts` since `since`, swaying a little, as Discord's
/// voice channel effects do; gone once it has risen. `emoji` is laid out
/// at the foot of the room it's given.
pub fn rise<'a, M: 'a>(
    emoji: impl Into<Element<'a, M>>,
    since: Instant,
    lasts: Duration,
    sway: f32,
) -> Element<'a, M> {
    Wrap::new(emoji, Rise { since, lasts, sway }).into()
}

/// How far up a rising emoji is drawn, and how far aside, at `along` of
/// its way, from 0 to 1, in a room `height` tall.
pub fn risen(along: f32, height: f32, sway: f32) -> Vector {
    let along = along.clamp(0.0, 1.0);
    let up = 1.0 - (1.0 - along) * (1.0 - along);
    Vector::new(
        (along * std::f32::consts::TAU).sin() * sway,
        -up * height * 0.8,
    )
}

struct Rise {
    since: Instant,
    lasts: Duration,
    sway: f32,
}

impl Rise {
    fn along(&self, now: Instant) -> f32 {
        now.saturating_duration_since(self.since).as_secs_f32()
            / self.lasts.as_secs_f32().max(0.001)
    }
}

impl<M> Hooks<M> for Rise {
    type State = Stateless;

    fn update(
        &mut self,
        _state: &mut Stateless,
        event: &iced::Event,
        _at: At,
        shell: &mut Shell<'_, M>,
        _child: &mut Inner<'_, '_, M>,
    ) {
        // It takes no pointer or keys, only the window's redraws.
        if let iced::Event::Window(window::Event::RedrawRequested(now)) = event
            && self.along(*now) < 1.0
        {
            if super::motion::reduce_motion() {
                shell.request_redraw_at(self.since + self.lasts);
            } else {
                shell.request_redraw();
            }
        }
    }

    fn interaction(
        &self,
        _state: &Stateless,
        _at: At,
        _child: mouse::Interaction,
    ) -> mouse::Interaction {
        mouse::Interaction::None
    }

    fn draw(
        &self,
        _state: &Stateless,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        let along = self.along(Instant::now());
        if along >= 1.0 {
            return;
        }
        let off = if super::motion::reduce_motion() {
            Vector::ZERO
        } else {
            risen(along, at.bounds.height, self.sway)
        };
        renderer.with_translation(off, |renderer| child(renderer));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_emoji_rises_from_the_foot_and_sways_back() {
        assert_eq!(risen(0.0, 100.0, 8.0), Vector::new(0.0, 0.0));
        let top = risen(1.0, 100.0, 8.0);
        assert!((top.y + 80.0).abs() < 0.01 && top.x.abs() < 0.01);
        assert!(
            risen(0.25, 100.0, 8.0).x > 7.9,
            "aside a quarter of the way"
        );
    }

    #[test]
    fn the_cubes_go_round_opposite_each_other_and_swap_in_half_a_turn() {
        let [a, b] = cubes(0.0);
        assert_eq!(a.0, Vector::new(-REACH, -REACH));
        assert_eq!(b.0, Vector::new(REACH, REACH), "opposite corners");
        assert_eq!(a.1, CUBE, "full size at a corner");
        let [a_half, b_half] = cubes(0.5);
        assert_eq!((a_half.0, b_half.0), (b.0, a.0), "swapped");
        // Between corners they're smaller, and a whole turn comes back.
        assert!(cubes(0.125)[0].1 < CUBE);
        assert_eq!(cubes(1.0)[0].0, a.0);
    }

    #[test]
    fn tiles_glide_and_placeholders_fade_only_with_phoenixs_animations() {
        let since = Instant::now();
        let from = Vector::new(100.0, 0.0);
        super::super::motion::set_phoenix(false);
        assert_eq!(glide_time(), Duration::ZERO);
        assert_eq!(placeholder_fade(), Duration::ZERO);
        assert_eq!(glided(from, since, since), Vector::ZERO, "at once");
        super::super::motion::set_phoenix(true);
        assert_eq!(glide_time(), Duration::from_millis(200));
        assert_eq!(placeholder_fade(), Duration::from_millis(60));
        assert_eq!(glided(from, since, since), from, "from where it was");
        let half = glided(from, since, since + Duration::from_millis(100));
        assert!((half.x - 25.0).abs() < 0.01, "eased out: {half:?}");
        assert_eq!(
            glided(from, since, since + Duration::from_millis(200)),
            Vector::ZERO
        );
        super::super::motion::set_reduce_motion(true);
        assert_eq!(glided(from, since, since), Vector::ZERO, "Reduce Motion");
        assert_eq!(placeholder_fade(), Duration::ZERO);
        super::super::motion::set_reduce_motion(false);
        super::super::motion::set_phoenix(false);
    }
}
