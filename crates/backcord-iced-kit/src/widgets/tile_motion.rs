//! A call tile's own motion, as Discord's Phoenix client moves them: a
//! camera not yet showing is a dark placeholder with Discord's two
//! "wandering cubes" going round its middle ([`placeholder`]), which fades
//! in as the grid appears; a camera's first picture fades in over it
//! ([`VIDEO_FADE`], drawn by the window's video); and tiles slide and grow
//! to their new places when people join or leave or one is shown large
//! ([`glide`]), a new one growing in ([`join`]) and one gone shrinking out
//! under them ([`Leaving`]). The placeholder's
//! fade and the slide take Phoenix's times only with Phoenix animations
//! on ([`super::motion::phoenix`]); else they're there at once. The cubes
//! and the picture's fade always move: they cost a redraw a frame only
//! while they show, and the cubes one of their own part alone ([`parts`]).
//!
//! What fades does it with the alpha of each quad or picture it draws. All
//! of it is drawn at the frame's own time ([`super::motion::draw_time`]),
//! the one its redraw was told of, so tiles that move together stay
//! together and step evenly.

use std::{
    cell::RefCell,
    collections::HashMap,
    rc::Rc,
    time::{Duration, Instant},
};

use iced::{
    Color, Element, Length, Point, Rectangle, Size, Theme, Transformation, Vector,
    advanced::{
        Clipboard, Layout, Renderer as _, Shell, Widget, layout, renderer,
        widget::{Tree, tree},
    },
    mouse,
};
use iced_wgpu::swap::Shape;

use super::{
    At, Hooks, Inner, Renderer, Stateless, Wrap,
    motion::{draw_time, next_frame, redraw, shown},
    parts,
};
use crate::renderer::{self as window_renderer, Recording, faded};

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
        super::motion::lasts(Duration::from_millis(60))
    } else {
        Duration::ZERO
    }
}

/// How long a tile takes to slide to its new place: Phoenix's 200 ms, else
/// none, as with Reduce Motion.
pub fn glide_time() -> Duration {
    if super::motion::phoenix() && !super::motion::reduce_motion() {
        super::motion::lasts(Duration::from_millis(200))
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

/// When the placeholder first showed, and its part of the window.
#[derive(Default)]
struct Waits {
    since: Option<Instant>,
    key: parts::Key,
}

impl<M> Widget<M, Theme, Renderer> for Placeholder {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Waits>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Waits::default())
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
        if let Some(now) = redraw(event) {
            let waits = tree.state.downcast_mut::<Waits>();
            waits.since.get_or_insert(now);
            // The cubes go round while it shows, with every frame of the
            // screen, or at the pace Game Mode allows, as the flames do, and
            // alone; scrolled out of view, they ask for none.
            if viewport.intersects(&layout.bounds()) {
                super::each_part_frame(&waits.key, shell, event);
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
        let now = draw_time();
        let Waits { since, key } = tree.state.downcast_ref::<Waits>();
        let since = since.unwrap_or(now);
        let (ground, accent, radius) = (self.ground, self.accent, self.radius);
        let bounds = layout.bounds();
        // The ground, and each cube over it.
        let shapes = move |now: Instant| {
            let shown = shown(since, now, placeholder_fade());
            let square = |bounds: Rectangle, radius: f32, color: Color| {
                let quad = renderer::Quad {
                    bounds,
                    border: iced::Border::default().rounded(radius),
                    ..Default::default()
                };
                let faded = Color {
                    a: color.a * shown,
                    ..color
                };
                Shape::Quad(quad, faded.into())
            };
            let turn =
                now.saturating_duration_since(since).as_secs_f32() / CUBES_TURN.as_secs_f32();
            let middle = bounds.center();
            let [one, other] = cubes(turn).map(|(place, side)| {
                let at = Point::new(
                    middle.x + place.x - side / 2.0,
                    middle.y + place.y - side / 2.0,
                );
                square(Rectangle::new(at, Size::new(side, side)), 1.0, accent)
            });
            vec![square(bounds, radius, ground), one, other]
        };
        parts::draw(key, renderer, shapes(now), || {
            Rc::new(move |frame: Instant| {
                let (now, due) = super::part_frame(frame);
                parts::Painted {
                    shapes: shapes(now),
                    due: Some(due),
                }
            })
        });
    }
}

/// Where a tile on its way is drawn, from its place: how far its middle is
/// from its place's, and how large it is, as a part of its own size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Way {
    pub shift: Vector,
    pub scale: f32,
}

impl Way {
    /// In its place.
    pub const HOME: Self = Self {
        shift: Vector::ZERO,
        scale: 1.0,
    };

    /// The way that draws a tile placed at `place` over `from`: as large as
    /// it, whatever its shape, about its middle.
    pub fn between(from: Rectangle, place: Rectangle) -> Self {
        let area = |of: Rectangle| (of.width * of.height).max(1.0);
        Self {
            shift: from.center() - place.center(),
            scale: (area(from) / area(place)).sqrt(),
        }
    }

    /// Where it draws a tile placed at `place`.
    pub fn over(self, place: Rectangle) -> Rectangle {
        let size = Size::new(place.width * self.scale, place.height * self.scale);
        let middle = place.center() + self.shift;
        Rectangle::new(
            Point::new(middle.x - size.width / 2.0, middle.y - size.height / 2.0),
            size,
        )
    }

    /// The same, for what's drawn at `place`.
    fn transformation(self, place: Rectangle) -> Transformation {
        Transformation::translate(self.shift.x, self.shift.y)
            * super::come::about(place, self.scale)
    }
}

/// A tile moving to its place: drawn `from` its place's way off at
/// `since`, sliding and growing home over [`glide_time`], eased out. Where
/// the pointer finds it is its place all along.
pub fn glide<'a, M: 'a>(
    tile: impl Into<Element<'a, M>>,
    from: Way,
    since: Instant,
) -> Element<'a, M> {
    Wrap::new(tile, Glide { from, since }).into()
}

/// How far from its place a tile gliding `from` since `since` is drawn
/// at `now`.
pub fn glided(from: Way, since: Instant, now: Instant) -> Way {
    let left = 1.0 - shown(since, now, glide_time());
    Way {
        shift: from.shift * left,
        scale: 1.0 + (from.scale - 1.0) * left,
    }
}

struct Glide {
    from: Way,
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
        if let Some(now) = redraw(event)
            && glided(self.from, self.since, now) != Way::HOME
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
        let way = glided(self.from, self.since, draw_time());
        if way == Way::HOME {
            child(renderer);
        } else {
            renderer.with_transformation(way.transformation(at.child), |renderer| {
                child(renderer);
            });
        }
    }
}

/// How small a tile gets as it goes.
const LEAVES_TO: f32 = 0.85;
/// How long after it first showed a tile's drawing is taken in every
/// frame, as its picture comes, and how far apart after that: with a
/// camera playing in it, not in each of its frames.
const FRESH: Duration = Duration::from_millis(400);
const APART: Duration = Duration::from_millis(100);

/// The tiles' last drawings, by what each shows, and those gone from the
/// stage still drawn on their way out. The stage's own, not the window's
/// ([`super::ghost`]): tiles go so only while the stage stays, in its own
/// scroll and cut to it.
#[derive(Default)]
pub struct Leaving {
    kept: RefCell<HashMap<String, Kept>>,
    going: RefCell<Vec<Gone>>,
}

struct Kept {
    last: Recording,
    bounds: Rectangle,
    began: Instant,
    taken: Instant,
}

/// A tile gone since `since`, from where it was drawn then.
struct Gone {
    last: Recording,
    bounds: Rectangle,
    from: Way,
    since: Instant,
}

impl Leaving {
    /// The tile `key`, drawn at `from` its place, is gone from the stage at
    /// `now`.
    pub fn go(&self, key: &str, from: Way, now: Instant) {
        if let Some(kept) = self.kept.borrow_mut().remove(key)
            && !glide_time().is_zero()
        {
            self.going.borrow_mut().push(Gone {
                last: kept.last,
                bounds: kept.bounds,
                from,
                since: now,
            });
        }
    }

    /// Lets go of the drawings of tiles `there` says no of.
    pub fn retain(&self, there: impl Fn(&str) -> bool) {
        self.kept.borrow_mut().retain(|key, _| there(key));
    }

    /// Lets go of everything: the stage no longer shows.
    pub fn forget(&self) {
        *self.kept.borrow_mut() = HashMap::new();
        *self.going.borrow_mut() = Vec::new();
    }

    /// How many tiles are kept, and how many are going.
    pub fn count(&self) -> (usize, usize) {
        (self.kept.borrow().len(), self.going.borrow().len())
    }

    /// Whether the frame at `now` takes the tile `key`'s drawing.
    fn due(&self, key: &str, now: Instant) -> bool {
        self.kept
            .borrow()
            .get(key)
            .is_none_or(|kept| now < kept.began + FRESH || now >= kept.taken + APART)
    }

    fn keep(&self, key: &str, last: Recording, bounds: Rectangle, now: Instant) {
        let mut all = self.kept.borrow_mut();
        if let Some(kept) = all.get_mut(key) {
            (kept.last, kept.bounds, kept.taken) = (last, bounds, now);
        } else {
            let kept = Kept {
                last,
                bounds,
                began: now,
                taken: now,
            };
            all.insert(key.to_owned(), kept);
        }
    }

    /// Lets go of what has gone by `now`; whether anything still goes.
    fn sweep(&self, now: Instant) -> bool {
        let mut going = self.going.borrow_mut();
        going.retain(|gone| shown(gone.since, now, glide_time()) < 1.0);
        !going.is_empty()
    }
}

/// `tile`, which shows `key`, its drawing kept in `leaving` to draw it
/// going once the stage no longer has it. It asks for no frame of its own.
pub fn leaves<'a, M: 'a>(
    tile: impl Into<Element<'a, M>>,
    leaving: &'a Leaving,
    key: String,
) -> Element<'a, M> {
    Wrap::new(tile, Leaves { leaving, key }).into()
}

struct Leaves<'a> {
    leaving: &'a Leaving,
    key: String,
}

impl<M> Hooks<M> for Leaves<'_> {
    type State = Stateless;

    fn draw(
        &self,
        _state: &Stateless,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        let now = draw_time();
        if glide_time().is_zero() || !self.leaving.due(&self.key, now) {
            child(renderer);
            return;
        }
        let last = window_renderer::record(false, || child(renderer));
        self.leaving.keep(&self.key, last, at.child, now);
    }
}

/// The layer under the stage's tiles that draws those `leaving` it: each
/// shrinks a little and fades out over [`glide_time`] where it was, as the
/// others slide over its place. It takes no event.
pub fn left<'a, M: 'a>(leaving: &'a Leaving) -> Element<'a, M> {
    let room = iced::widget::Space::new()
        .width(Length::Fill)
        .height(Length::Fill);
    Wrap::new(room, Left { leaving }).into()
}

struct Left<'a> {
    leaving: &'a Leaving,
}

impl<M> Hooks<M> for Left<'_> {
    type State = Stateless;

    fn update(
        &mut self,
        _state: &mut Stateless,
        event: &iced::Event,
        _at: At,
        shell: &mut Shell<'_, M>,
        _child: &mut Inner<'_, '_, M>,
    ) {
        if let Some(now) = redraw(event)
            && self.leaving.sweep(now)
        {
            next_frame(shell, event);
        }
    }

    fn draw(
        &self,
        _state: &Stateless,
        renderer: &mut Renderer,
        at: At,
        _child: &mut dyn FnMut(&mut Renderer),
    ) {
        let Some(seen) = at.bounds.intersection(&at.viewport) else {
            return;
        };
        let now = draw_time();
        for gone in self.leaving.going.borrow().iter() {
            let t = shown(gone.since, now, glide_time());
            if t >= 1.0 {
                continue;
            }
            let way = Way {
                scale: gone.from.scale * (1.0 - (1.0 - LEAVES_TO) * t),
                ..gone.from
            };
            renderer.with_layer(seen, |renderer| {
                renderer.with_transformation(way.transformation(gone.bounds), |renderer| {
                    window_renderer::replay(&gone.last, renderer, 1.0 - t);
                });
            });
        }
    }
}

/// How small a tile starts as someone joins.
const JOINS_FROM: f32 = 0.9;

/// `tile`, of someone who `joined` then, if they just did: it grows the
/// last of its way and fades in over [`glide_time`] as the others slide
/// aside for it.
pub fn join<'a, M: 'a>(tile: impl Into<Element<'a, M>>, joined: Option<Instant>) -> Element<'a, M> {
    Wrap::new(tile, Join { joined }).into()
}

struct Join {
    joined: Option<Instant>,
}

impl Join {
    fn shown(&self, now: Instant) -> f32 {
        self.joined
            .map_or(1.0, |since| shown(since, now, glide_time()))
    }
}

impl<M> Hooks<M> for Join {
    type State = Stateless;

    fn update(
        &mut self,
        _state: &mut Stateless,
        event: &iced::Event,
        _at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        if let Some(now) = redraw(event)
            && self.shown(now) < 1.0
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
        let shown = self.shown(draw_time());
        if shown >= 1.0 {
            child(renderer);
            return;
        }
        let grown = super::come::about(at.child, JOINS_FROM + (1.0 - JOINS_FROM) * shown);
        faded(shown, || {
            renderer.with_transformation(grown, |renderer| child(renderer));
        });
    }
}

/// An emoji sent in a call, rising from the foot of its sender's tile
/// to its top over `lasts` since `since`, swaying a little, as Discord's
/// voice channel effects do; it fades in as it starts and out as it ends.
/// `emoji` is laid out at the foot of the room it's given.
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

/// How much of a rising emoji shows at `along` of its way, from 0 to 1.
fn risen_shows(along: f32) -> f32 {
    (along * 12.0).min((1.0 - along) * 6.0).clamp(0.0, 1.0)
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
        if let Some(now) = redraw(event)
            && self.along(now) < 1.0
        {
            if super::motion::reduce_motion() {
                shell.request_redraw_at(self.since + self.lasts);
            } else {
                next_frame(shell, event);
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
        let along = self.along(draw_time());
        if along >= 1.0 {
            return;
        }
        if super::motion::reduce_motion() {
            child(renderer);
            return;
        }
        let off = risen(along, at.bounds.height, self.sway);
        faded(risen_shows(along), || {
            renderer.with_translation(off, |renderer| child(renderer));
        });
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

    /// A camera on its way draws its tile again alone, frame after frame.
    #[test]
    fn the_cubes_go_round_with_nothing_else_drawn() {
        use iced::window::RedrawRequest;

        let tile = placeholder::<()>(Color::BLACK, Color::WHITE, 8.0);
        let mut window = parts::rehearsal::Rehearsal::default();
        let drawn = window.draws(tile, Size::new(160.0, 90.0), None);
        assert_eq!(drawn.whole, RedrawRequest::Wait, "never the whole window");
        assert!(drawn.parts.is_some());
        let mut changed = 0;
        for step in 1..=20 {
            let now = drawn.now + Duration::from_millis(16) * step;
            let (new, next) = window.frame(now).expect("no whole frame");
            for shapes in &new {
                changed += 1;
                assert_eq!(shapes.len(), 3, "the ground and the two cubes");
            }
            assert!(next.is_some(), "round and round");
        }
        assert!(changed > 15, "{changed} of 20 frames moved them");
    }

    #[test]
    fn a_tile_made_large_starts_over_where_it_was() {
        let small = Rectangle::new(Point::new(10.0, 300.0), Size::new(160.0, 90.0));
        let large = Rectangle::new(Point::new(0.0, 0.0), Size::new(640.0, 360.0));
        let way = Way::between(small, large);
        assert!((way.scale - 0.25).abs() < 0.001);
        let drawn = way.over(large);
        assert!((drawn.x - small.x).abs() < 0.01 && (drawn.y - small.y).abs() < 0.01);
        assert!((drawn.width - small.width).abs() < 0.01);
        assert_eq!(Way::between(large, large), Way::HOME);
        assert_eq!(Way::HOME.over(large), large);
    }

    #[test]
    fn a_tile_gone_is_drawn_until_it_faded_and_then_let_go_of() {
        super::super::motion::set_phoenix(true);
        let (leaving, now) = (Leaving::default(), Instant::now());
        let keep = |key: &str| {
            let last = window_renderer::record(false, || {});
            leaving.keep(key, last, Rectangle::with_size(Size::new(160.0, 90.0)), now);
        };
        keep("a");
        keep("b");
        assert!(leaving.due("a", now), "its picture may still come");
        let later = now + FRESH;
        assert!(leaving.due("a", later));
        let last = window_renderer::record(false, || {});
        leaving.keep("a", last, Rectangle::default(), later);
        assert!(!leaving.due("a", later + APART / 2), "not in every frame");
        leaving.go("a", Way::HOME, later);
        leaving.go("nobody", Way::HOME, later);
        assert_eq!(leaving.count(), (1, 1));
        assert!(leaving.sweep(later + glide_time() / 2), "still going");
        assert!(!leaving.sweep(later + glide_time()), "then it rests");
        assert_eq!(leaving.count(), (1, 0));
        super::super::motion::set_reduce_motion(true);
        leaving.go("b", Way::HOME, later);
        assert_eq!(leaving.count(), (0, 0), "Reduce Motion: gone at once");
        super::super::motion::set_reduce_motion(false);
        super::super::motion::set_phoenix(false);
    }

    #[test]
    fn tiles_glide_and_placeholders_fade_only_with_phoenixs_animations() {
        let since = Instant::now();
        let from = Way {
            shift: Vector::new(100.0, 0.0),
            scale: 0.5,
        };
        super::super::motion::set_phoenix(false);
        assert_eq!(glide_time(), Duration::ZERO);
        assert_eq!(placeholder_fade(), Duration::ZERO);
        assert_eq!(glided(from, since, since), Way::HOME, "at once");
        super::super::motion::set_phoenix(true);
        assert_eq!(glide_time(), Duration::from_millis(200));
        assert_eq!(placeholder_fade(), Duration::from_millis(60));
        assert_eq!(glided(from, since, since), from, "from where it was");
        let half = glided(from, since, since + Duration::from_millis(100));
        assert!((half.shift.x - 25.0).abs() < 0.01, "eased out: {half:?}");
        assert!((half.scale - 0.875).abs() < 0.001, "growing: {half:?}");
        assert_eq!(
            glided(from, since, since + Duration::from_millis(200)),
            Way::HOME
        );
        let joins = |joined| Join { joined };
        assert_eq!(joins(None).shown(since), 1.0, "there already");
        assert_eq!(joins(Some(since)).shown(since), 0.0);
        assert_eq!(joins(Some(since)).shown(since + glide_time()), 1.0);
        super::super::motion::set_reduce_motion(true);
        assert_eq!(joins(Some(since)).shown(since), 1.0, "Reduce Motion");
        assert_eq!(glided(from, since, since), Way::HOME, "Reduce Motion");
        assert_eq!(placeholder_fade(), Duration::ZERO);
        super::super::motion::set_reduce_motion(false);
        super::super::motion::set_phoenix(false);
    }
}
