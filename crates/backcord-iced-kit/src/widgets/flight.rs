//! Something shown in its place in the window that takes the whole screen,
//! and goes back: a call's tile, the call, a video popped out. It grows from
//! its place in one move, its corners going square, while the rest fades to
//! black behind it, and shrinks back the same way over black ([`Flight`]).
//!
//! The window itself is the hard part: the desktop changes its size in one
//! jump, and the frames about it are laid out for either size. So nothing
//! moves while it does. The window is drawn once more and that drawing kept
//! ([`takes`]); the window takes the screen, the drawing and what grows
//! staying where they were on it ([`Path::origin`]); and only once frames
//! come at the screen's size does it move. Going back, it moves first, then
//! the window goes back under it, and the rest comes back from black.
//!
//! All of it is worked out from the frame's own time and size as it's drawn:
//! nothing is laid out again on the way, no message is sent but as a part of
//! it ends, and at rest there's no flight and no frame is asked for.

use std::{
    cell::{Cell, RefCell},
    time::{Duration, Instant},
};

use iced::{
    Border, Color, Element, Point, Rectangle, Size, Transformation, Vector,
    advanced::{Renderer as _, Shell, renderer},
};

use super::{
    At, Hooks, Inner, Renderer, Stateless, Wrap,
    motion::{draw_time, lasts, next_frame, redraw, shown},
};
use crate::renderer::{self as window_renderer, Recording, faded};

/// How long it takes from its place to the whole screen, or back; less from
/// midway.
pub const LENGTH: Duration = Duration::from_millis(260);
/// How long the rest takes to come back from black.
pub const LIFT: Duration = Duration::from_millis(140);
/// The part of the way after which its name, marks and buttons fade in.
const EXTRAS_FROM: f32 = 0.6;
/// How many frames at its new size a window whose corner moved has drawn
/// before what's in it moves: the first shows under the still picture, which
/// goes once it's there. One whose corner stays has none, and moves at once.
const STEADY: u8 = 2;
/// How many frames at its old size it waits for one that tells nothing of
/// its screen: it has it already.
const UNCHANGED: u8 = 3;
/// How long it waits for the screen's size, when that's another.
const PATIENCE: Duration = Duration::from_millis(250);
/// How far along its first frame is: it moves in that one already.
const HEAD: Duration = Duration::from_millis(8);

thread_local! {
    /// How much shows of what a tile has over its picture ([`extra`]).
    static EXTRAS: Cell<f32> = const { Cell::new(1.0) };
}

/// How what it shows, laid out for the whole screen, fits the room it has on
/// the way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fit {
    /// A picture of this width to its height, whole in it at both ends.
    Shape(f32),
    /// All of its room filled, what's past it cut.
    Cover,
    /// Whole in it.
    Within,
}

/// Its way: from its place in the window to the whole screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Path {
    /// Its place in the window as it was, title bar included.
    pub home: Rectangle,
    /// That window's size.
    pub window: Size,
    /// The screen's size, the window's own where it doesn't change; none
    /// where the desktop doesn't tell.
    pub screen: Option<Size>,
    /// How far that window's corner is from the screen's.
    pub offset: Vector,
    pub fit: Fit,
    /// How round its corners are in its place.
    pub radius: f32,
}

fn near(one: Size, other: Size) -> bool {
    (one.width - other.width).abs() < 2.0 && (one.height - other.height).abs() < 2.0
}

fn mix(from: f32, to: f32, along: f32) -> f32 {
    from + (to - from) * along
}

/// The largest room of `shape` in the middle of `room`.
fn fitted(room: Rectangle, shape: f32) -> Rectangle {
    let shape = shape.max(0.01);
    let size = if room.width > room.height * shape {
        Size::new(room.height * shape, room.height)
    } else {
        Size::new(room.width, room.width / shape)
    };
    let middle = room.center();
    Rectangle::new(
        Point::new(middle.x - size.width / 2.0, middle.y - size.height / 2.0),
        size,
    )
}

impl Path {
    /// Whether a window of `size` has taken the screen.
    pub fn covers(&self, size: Size) -> bool {
        match self.screen {
            Some(screen) => near(size, screen),
            None => !near(size, self.window),
        }
    }

    /// How many frames of the window over the screen come before it moves.
    fn frames(&self) -> u8 {
        if self.screen.is_some() && self.offset == Vector::ZERO {
            1
        } else {
            STEADY
        }
    }

    /// Whether a window of `size` is back as it was.
    pub fn back(&self, size: Size) -> bool {
        near(size, self.window)
    }

    /// Where the corner of the window as it was is, in one of `size` now:
    /// what was drawn in it stays where it was on the screen. Untold, the
    /// window is taken to have been in the screen's middle.
    pub fn origin(&self, size: Size) -> Vector {
        if near(size, self.window) {
            Vector::ZERO
        } else if self.screen.is_some() {
            self.offset
        } else {
            Vector::new(
                (size.width - self.window.width) / 2.0,
                (size.height - self.window.height) / 2.0,
            )
        }
    }

    /// The room it has `along` its way, from 0 in its place to 1 over all of
    /// a window of `size`.
    pub fn frame(&self, along: f32, size: Size) -> Rectangle {
        let home = self.home + self.origin(size);
        Rectangle {
            x: mix(home.x, 0.0, along),
            y: mix(home.y, 0.0, along),
            width: mix(home.width, size.width, along),
            height: mix(home.height, size.height, along),
        }
    }

    /// How round its corners are `along` its way.
    pub fn corners(&self, along: f32) -> f32 {
        self.radius * (1.0 - along)
    }

    /// What draws in `to` what was laid out over `from`, never stretched.
    fn content(&self, from: Rectangle, to: Rectangle) -> Transformation {
        let (from, to) = match self.fit {
            Fit::Shape(shape) => (fitted(from, shape), fitted(to, shape)),
            Fit::Cover | Fit::Within => (from, to),
        };
        let wide = to.width / from.width.max(1.0);
        let tall = to.height / from.height.max(1.0);
        let scale = match self.fit {
            Fit::Shape(_) => wide,
            Fit::Cover => wide.max(tall),
            Fit::Within => wide.min(tall),
        };
        let (from, to) = (from.center(), to.center());
        Transformation::translate(to.x, to.y)
            * Transformation::scale(scale)
            * Transformation::translate(-from.x, -from.y)
    }
}

/// Which part of it a flight is at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// The window, as it was, is drawn once more and kept.
    Taking,
    /// It grows, once the window has the screen.
    Growing,
    /// It shrinks.
    Shrinking,
    /// In its place, the window goes back.
    Back,
    /// The window is as it was, and the rest comes back from black.
    Lifting,
}

/// Something on its way to the whole screen, or back.
#[derive(Debug)]
pub struct Flight {
    pub path: Path,
    phase: Phase,
    /// How far along it was as it last turned, and when: none until the
    /// window is ready.
    from: f32,
    since: Cell<Option<Instant>>,
    /// The frames drawn at the size waited for, and the last one's time.
    steady: Cell<(u8, Option<Instant>)>,
    /// Those drawn at another meanwhile, and the first one's time.
    waited: Cell<(u8, Option<Instant>)>,
    waits: Cell<Option<Instant>>,
    /// The end of this part was told.
    told: Cell<bool>,
    /// The desktop fades the black out itself ([`Flight::uncovered`]).
    uncovered: bool,
    /// The window as it was last drawn before it all.
    past: RefCell<Option<Recording>>,
}

impl Flight {
    /// About to go over the whole screen.
    pub fn new(path: Path) -> Self {
        Self {
            path,
            phase: Phase::Taking,
            from: 0.0,
            since: Cell::new(None),
            steady: Cell::default(),
            waited: Cell::default(),
            waits: Cell::default(),
            told: Cell::default(),
            uncovered: false,
            past: RefCell::default(),
        }
    }

    /// Over the whole screen, and going back from `now`.
    pub fn leaving(path: Path, now: Instant) -> Self {
        let mut flight = Self::new(path);
        flight.from = 1.0;
        flight.phase = Phase::Shrinking;
        flight.since.set(Some(now));
        flight
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// Whether what flies is drawn over the window, in place of all of it.
    pub fn up(&self) -> bool {
        matches!(self.phase, Phase::Growing | Phase::Shrinking | Phase::Back)
    }

    /// Goes on to `phase`, from its place.
    pub fn go(&mut self, phase: Phase) {
        self.phase = phase;
        self.from = 0.0;
        self.since.set(None);
        self.steady.set((0, None));
        self.waited.set((0, None));
        self.waits.set(None);
        self.told.set(false);
        self.uncovered = false;
    }

    /// The desktop fades what the window showed out over it, the black and
    /// what was around the window alike: none of it is left to do here.
    pub fn uncovered(&mut self) {
        self.uncovered = true;
    }

    /// Turns to grow, or to shrink, from where it is at `now`.
    pub fn turn(&mut self, grows: bool, now: Instant) {
        let waits = self.since.get().is_none();
        self.from = self.along(now);
        self.phase = if grows {
            Phase::Growing
        } else {
            Phase::Shrinking
        };
        // Not begun yet, it still waits for the window to grow.
        self.since.set((!grows || !waits).then_some(now));
        self.told.set(false);
    }

    fn goal(&self) -> f32 {
        if self.phase == Phase::Growing {
            1.0
        } else {
            0.0
        }
    }

    /// How far along it is at `now`, from 0 in its place to 1 over the whole
    /// screen.
    pub fn along(&self, now: Instant) -> f32 {
        if !matches!(self.phase, Phase::Growing | Phase::Shrinking) {
            return 0.0;
        }
        let Some(since) = self.since.get() else {
            return self.from;
        };
        let goal = self.goal();
        let length = lasts(LENGTH).mul_f32((goal - self.from).abs());
        let done = shown(since, now, length);
        if done >= 1.0 {
            goal
        } else {
            mix(self.from, goal, done)
        }
    }

    /// How black it is behind it `along` its way: all of it where there's no
    /// drawing of the window as it was.
    pub fn black(&self, along: f32) -> f32 {
        if self.past.borrow().is_some() {
            along
        } else {
            1.0
        }
    }

    /// How much is left at `now` of the black over the rest of the window.
    pub fn veil(&self, now: Instant) -> f32 {
        if self.uncovered {
            return 0.0;
        }
        1.0 - self
            .since
            .get()
            .map_or(0.0, |since| shown(since, now, lasts(LIFT)))
    }

    /// Whether the frame at `now` is another one after enough at the size
    /// waited for.
    fn steadies(&self, now: Instant) -> bool {
        count(&self.steady, now) >= STEADY
    }

    /// Whether it may begin to move in a window of `size` at `now`: over the
    /// screen, or when its size doesn't change after all.
    fn ready(&self, size: Size, now: Instant) -> bool {
        if self.path.covers(size) {
            return count(&self.steady, now) >= self.path.frames();
        }
        let first = self.waits.get().unwrap_or(now);
        self.waits.set(Some(first));
        let frames = count(&self.waited, now);
        self.path.screen.is_none() && frames >= UNCHANGED
            || now.saturating_duration_since(first) >= PATIENCE
    }

    fn tell<M: Clone>(&self, shell: &mut Shell<'_, M>, word: &M) {
        if !self.told.replace(true) {
            shell.publish(word.clone());
        }
    }
}

/// Counts the frame at `now` in `frames`, once: one frame may tell its time
/// more than once.
fn count(frames: &Cell<(u8, Option<Instant>)>, now: Instant) -> u8 {
    let (counted, last) = frames.get();
    if last == Some(now) {
        return counted;
    }
    let counted = counted.saturating_add(1);
    frames.set((counted, Some(now)));
    counted
}

/// How much shows of a tile's name, marks and buttons `along` its way: they'd
/// be tiny in its place.
fn extras(along: f32) -> f32 {
    ((along - EXTRAS_FROM) / (1.0 - EXTRAS_FROM)).clamp(0.0, 1.0)
}

/// Draws `draw` with `much` of the tiles' extras.
fn with_extras(much: f32, draw: impl FnOnce()) {
    let before = EXTRAS.replace(much);
    draw();
    EXTRAS.set(before);
}

/// What a tile has over its picture, which fades while the tile flies.
pub fn extra<'a, M: 'a>(child: impl Into<Element<'a, M>>) -> Element<'a, M> {
    Wrap::new(child, Extra).into()
}

struct Extra;

impl<M> Hooks<M> for Extra {
    type State = Stateless;

    fn draw(
        &self,
        _state: &Stateless,
        renderer: &mut Renderer,
        _at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        let much = EXTRAS.get();
        if much >= 1.0 {
            child(renderer);
        } else if much > 0.0 {
            faded(much, || child(renderer));
        }
    }
}

/// The controls over what flies, there only as it nears the whole screen.
pub fn controls<'a, M: 'a>(
    child: impl Into<Element<'a, M>>,
    flight: Option<&'a Flight>,
) -> Element<'a, M> {
    Wrap::new(child, Controls { flight }).into()
}

struct Controls<'a> {
    flight: Option<&'a Flight>,
}

impl<M> Hooks<M> for Controls<'_> {
    type State = Stateless;

    fn draw(
        &self,
        _state: &Stateless,
        renderer: &mut Renderer,
        _at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        let much = self
            .flight
            .filter(|flight| flight.up())
            .map_or(1.0, |flight| extras(flight.along(draw_time())));
        if much >= 1.0 {
            child(renderer);
        } else if much > 0.0 {
            faded(much, || child(renderer));
        }
    }
}

/// The whole window: drawn once more and kept as a flight begins, and coming
/// back from black, but for what flew, as one ends. `done` is said as either
/// is over.
pub fn takes<'a, M: Clone + 'a>(
    window: impl Into<Element<'a, M>>,
    flight: Option<(&'a Flight, M)>,
) -> Element<'a, M> {
    Wrap::new(window, Takes { flight }).into()
}

struct Takes<'a, M> {
    flight: Option<(&'a Flight, M)>,
}

impl<M: Clone> Hooks<M> for Takes<'_, M> {
    type State = Stateless;

    fn update(
        &mut self,
        _state: &mut Stateless,
        event: &iced::Event,
        _at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        if let Some((flight, done)) = &self.flight
            && let Some(now) = redraw(event)
        {
            let over = match flight.phase {
                Phase::Taking => flight.past.borrow().is_some(),
                Phase::Lifting => {
                    if flight.since.get().is_none() {
                        flight.since.set(Some(now));
                    }
                    flight.veil(now) <= 0.0
                }
                Phase::Growing | Phase::Shrinking | Phase::Back => {
                    child.update(shell);
                    return;
                }
            };
            if over {
                flight.tell(shell, done);
            } else {
                next_frame(shell, event);
            }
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
        let Some((flight, _)) = &self.flight else {
            child(renderer);
            return;
        };
        match flight.phase {
            Phase::Taking if flight.past.borrow().is_none() => {
                let past = window_renderer::record(false, || child(renderer));
                *flight.past.borrow_mut() = Some(past);
            }
            Phase::Lifting => {
                let left = flight.veil(draw_time());
                with_extras(1.0 - left, || child(renderer));
                // The window as it was is there already behind one that
                // turned back.
                if left > 0.0 && flight.past.borrow().is_none() {
                    veil(renderer, at.bounds, flight.path.home, left);
                }
            }
            _ => child(renderer),
        }
    }
}

/// Black at `alpha` over `all` but `hole`.
fn veil(renderer: &mut Renderer, all: Rectangle, hole: Rectangle, alpha: f32) {
    let hole = hole.intersection(&all).unwrap_or_default();
    let (right, foot) = (all.x + all.width, all.y + all.height);
    let (hole_right, hole_foot) = (hole.x + hole.width, hole.y + hole.height);
    let part = |x: f32, y: f32, right: f32, foot: f32| {
        Rectangle::new(
            Point::new(x, y),
            Size::new((right - x).max(0.0), (foot - y).max(0.0)),
        )
    };
    let parts = [
        part(all.x, all.y, right, hole.y),
        part(all.x, hole_foot, right, foot),
        part(all.x, hole.y, hole.x, hole_foot),
        part(hole_right, hole.y, right, hole_foot),
    ];
    renderer.with_layer(all, |renderer| {
        for bounds in parts {
            if bounds.width > 0.0 && bounds.height > 0.0 {
                fill(renderer, bounds, faint(alpha));
            }
        }
    });
}

fn faint(alpha: f32) -> Color {
    Color {
        a: alpha,
        ..Color::BLACK
    }
}

fn fill(renderer: &mut Renderer, bounds: Rectangle, color: Color) {
    renderer.fill_quad(
        renderer::Quad {
            bounds,
            ..Default::default()
        },
        color,
    );
}

/// The window under what flies: its last drawing before it all, where it was
/// on the screen, in place of the window laid out for another size.
pub fn under<'a, M: 'a>(
    window: impl Into<Element<'a, M>>,
    flight: Option<&'a Flight>,
) -> Element<'a, M> {
    Wrap::new(window, Under { flight }).into()
}

struct Under<'a> {
    flight: Option<&'a Flight>,
}

impl<M> Hooks<M> for Under<'_> {
    type State = Stateless;

    fn draw(
        &self,
        _state: &Stateless,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        let Some(flight) = self.flight.filter(|flight| flight.up()) else {
            child(renderer);
            return;
        };
        if let Some(past) = &*flight.past.borrow() {
            let origin = flight.path.origin(at.bounds.size());
            renderer.with_translation(origin, |renderer| {
                window_renderer::replay(past, renderer, 1.0);
            });
        }
    }
}

/// How what flies is drawn.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    /// The room it's laid out over: the window's, as the view knows it.
    pub room: Size,
    /// What fills the room it has where it doesn't.
    pub fill: Color,
    /// What its round corners show, as it's in its place.
    pub behind: Color,
    /// It fades in over the window's drawing as it begins: what it shows
    /// there is laid out another way.
    pub fades: bool,
    /// Nothing of the window is drawn behind it: that's black at once.
    pub bare: bool,
}

impl Look {
    /// How black it is behind `flight`, `along` its way.
    fn black(&self, flight: &Flight, along: f32) -> f32 {
        if self.bare { 1.0 } else { flight.black(along) }
    }
}

/// `child`, laid out over the whole window, drawn on its way there or back
/// while `flight` has it. It says the first word as it begins to move, the
/// window having the screen, and the second as this part of it is over.
pub fn flies<'a, M: Clone + 'a>(
    child: impl Into<Element<'a, M>>,
    flight: Option<(&'a Flight, M, M)>,
    look: Look,
) -> Element<'a, M> {
    Wrap::new(child, Flies { flight, look }).into()
}

struct Flies<'a, M> {
    flight: Option<(&'a Flight, M, M)>,
    look: Look,
}

impl<M: Clone> Hooks<M> for Flies<'_, M> {
    type State = Stateless;

    fn update(
        &mut self,
        _state: &mut Stateless,
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        if let Some((flight, there, done)) = &self.flight
            && flight.up()
            && let Some(now) = redraw(event)
        {
            let size = at.bounds.size();
            if flight.phase == Phase::Back {
                if flight.path.back(size) && flight.steadies(now) {
                    flight.tell(shell, done);
                }
                next_frame(shell, event);
            } else if flight.since.get().is_none() {
                if flight.ready(size, now) {
                    flight.since.set(Some(now.checked_sub(HEAD).unwrap_or(now)));
                    shell.publish(there.clone());
                }
                next_frame(shell, event);
            } else if flight.along(now) == flight.goal() {
                flight.tell(shell, done);
            } else {
                next_frame(shell, event);
            }
        }
        child.update(shell);
    }

    /// No more of it than the room it has: its own layers would draw past it.
    fn seen(&self, at: At) -> Rectangle {
        let Some((flight, ..)) = self.flight.as_ref().filter(|(flight, ..)| flight.up()) else {
            return at.viewport;
        };
        let to = flight
            .path
            .frame(flight.along(draw_time()), at.bounds.size());
        let laid = Rectangle::new(at.bounds.position(), self.look.room);
        let shown = to.intersection(&at.bounds).unwrap_or_default();
        unmoved(shown, flight.path.content(laid, to))
    }

    fn draw(
        &self,
        _state: &Stateless,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        let Some((flight, ..)) = self.flight.as_ref().filter(|(flight, ..)| flight.up()) else {
            child(renderer);
            return;
        };
        let (path, look) = (&flight.path, self.look);
        let along = flight.along(draw_time());
        let black = look.black(flight, along);
        renderer.with_layer(at.bounds, |renderer| {
            fill(renderer, at.bounds, faint(black));
        });
        // Nothing left to fly: only the black, until the window is back.
        if path.home.width < 1.0 || path.home.height < 1.0 {
            return;
        }
        let to = path.frame(along, at.bounds.size());
        let Some(seen) = to.intersection(&at.bounds) else {
            return;
        };
        let laid = Rectangle::new(at.bounds.position(), look.room);
        let alpha = if look.fades && flight.past.borrow().is_some() {
            (along * 3.0).min(1.0)
        } else {
            1.0
        };
        renderer.with_layer(seen, |renderer| {
            faded(alpha, || {
                fill(renderer, to, look.fill);
                with_extras(extras(along), || {
                    renderer.with_transformation(path.content(laid, to), |renderer| {
                        child(renderer);
                    });
                });
            });
        });
        let radius = path.corners(along);
        if radius >= 0.5 {
            let behind = Color {
                r: mix(look.behind.r, 0.0, black),
                g: mix(look.behind.g, 0.0, black),
                b: mix(look.behind.b, 0.0, black),
                a: 1.0,
            };
            renderer.with_layer(seen, |renderer| corners(renderer, to, radius, behind));
        }
    }
}

/// What `by` draws in `room`.
fn unmoved(room: Rectangle, by: Transformation) -> Rectangle {
    let (scale, off) = (by.scale_factor().max(0.001), by.translation());
    Rectangle {
        x: (room.x - off.x) / scale,
        y: (room.y - off.y) / scale,
        width: room.width / scale,
        height: room.height / scale,
    }
}

/// Notes where `child` is in `spot` as it's drawn.
pub fn notes<'a, M: 'a>(
    child: impl Into<Element<'a, M>>,
    spot: &'a Cell<Rectangle>,
) -> Element<'a, M> {
    Wrap::new(child, Notes { spot }).into()
}

struct Notes<'a> {
    spot: &'a Cell<Rectangle>,
}

impl<M> Hooks<M> for Notes<'_> {
    type State = Stateless;

    fn draw(
        &self,
        _state: &Stateless,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        self.spot.set(at.bounds);
        child(renderer);
    }
}

/// Covers the corners of `room` outside a radius of `radius`: a border past
/// its edges whose inner side is round so.
fn corners(renderer: &mut Renderer, room: Rectangle, radius: f32, behind: Color) {
    // The renderers scale every quad's corners as Appearance says; this
    // radius is as drawn already.
    let scale = window_renderer::corner(1.0, 2.0);
    if scale < 0.05 {
        return;
    }
    let width = radius + 2.0;
    renderer.fill_quad(
        renderer::Quad {
            bounds: room.expand(width),
            border: Border {
                color: behind,
                width,
                radius: ((radius + width) / scale).into(),
            },
            ..Default::default()
        },
        Color::TRANSPARENT,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Size = Size::new(1000.0, 700.0);
    const SCREEN: Size = Size::new(1920.0, 1080.0);

    fn path() -> Path {
        Path {
            home: Rectangle::new(Point::new(300.0, 100.0), Size::new(640.0, 360.0)),
            window: WINDOW,
            screen: Some(SCREEN),
            offset: Vector::new(200.0, 150.0),
            fit: Fit::Shape(16.0 / 9.0),
            radius: 8.0,
        }
    }

    fn close(one: Rectangle, other: Rectangle) -> bool {
        (one.x - other.x).abs() < 0.01
            && (one.y - other.y).abs() < 0.01
            && (one.width - other.width).abs() < 0.01
            && (one.height - other.height).abs() < 0.01
    }

    /// In the window it's where it was, and in the one over the screen it's
    /// still there on the screen: no frame of either size shows it move.
    #[test]
    fn it_stays_where_it_was_on_the_screen_as_the_window_changes() {
        let path = path();
        assert_eq!(path.frame(0.0, WINDOW), path.home);
        assert!(close(
            path.frame(0.0, SCREEN),
            Rectangle::new(Point::new(500.0, 250.0), Size::new(640.0, 360.0))
        ));
        assert!(!path.covers(WINDOW) && path.back(WINDOW));
        assert!(path.covers(SCREEN) && !path.back(SCREEN));
        // Neither: a window on its way, as a maximized one restored first.
        let between = Size::new(800.0, 600.0);
        assert!(!path.covers(between) && !path.back(between));
        // Where the desktop tells no place, from the middle.
        let untold = Path {
            screen: None,
            ..path
        };
        assert!(untold.covers(SCREEN) && !untold.covers(WINDOW));
        assert_eq!(untold.origin(SCREEN), Vector::new(460.0, 190.0));
    }

    #[test]
    fn it_grows_to_the_whole_screen_and_back_eased_out() {
        let (path, now) = (path(), Instant::now());
        let mut flight = Flight::new(path);
        assert_eq!(flight.along(now), 0.0);
        flight.go(Phase::Growing);
        assert_eq!(flight.along(now + LENGTH), 0.0, "until the window is ready");
        flight.since.set(Some(now));
        assert_eq!(flight.along(now), 0.0);
        let half = flight.along(now + LENGTH / 2);
        assert!((half - 0.75).abs() < 0.01, "eased out: {half}");
        assert_eq!(flight.along(now + LENGTH), 1.0);
        let middle = path.frame(half, SCREEN);
        assert!(close(
            middle,
            Rectangle::new(Point::new(125.0, 62.5), Size::new(1600.0, 900.0))
        ));
        assert!((path.corners(half) - 2.0).abs() < 0.05);
        assert!(close(path.frame(1.0, SCREEN), Rectangle::with_size(SCREEN)));
        assert_eq!(path.corners(1.0), 0.0, "square");
        // Back the same way.
        let flight = Flight::leaving(path, now);
        assert_eq!(flight.along(now), 1.0);
        let half = flight.along(now + LENGTH / 2);
        assert!((half - 0.25).abs() < 0.01, "eased out: {half}");
        assert_eq!(flight.along(now + LENGTH), 0.0);
        assert_eq!(flight.black(0.5), 1.0, "over black");
    }

    /// Black to be faded by the window, unless the desktop does it.
    #[test]
    fn the_desktop_fading_the_black_out_leaves_no_veil() {
        let now = Instant::now();
        let mut flight = Flight::leaving(path(), now);
        flight.go(Phase::Lifting);
        assert_eq!(flight.veil(now), 1.0);
        flight.uncovered();
        assert_eq!(flight.veil(now), 0.0);
        flight.go(Phase::Lifting);
        assert_eq!(flight.veil(now), 1.0, "the next one's its own");
    }

    #[test]
    fn turned_midway_it_goes_on_from_where_it_is() {
        let now = Instant::now();
        let mut flight = Flight::new(path());
        flight.go(Phase::Growing);
        flight.since.set(Some(now));
        let turned = now + LENGTH / 2;
        let there = flight.along(turned);
        flight.turn(false, turned);
        assert_eq!(flight.phase(), Phase::Shrinking);
        assert!((flight.along(turned) - there).abs() < 0.001, "no jump");
        assert!(flight.along(turned + LENGTH / 4) < there);
        assert_eq!(flight.along(turned + LENGTH.mul_f32(there)), 0.0);
        // And back again.
        let again = turned + LENGTH / 8;
        let there = flight.along(again);
        flight.turn(true, again);
        assert!((flight.along(again) - there).abs() < 0.001);
        assert_eq!(flight.along(again + LENGTH), 1.0);
        // Turned before the window was ready, it's in its place at once.
        let mut flight = Flight::new(path());
        flight.go(Phase::Growing);
        flight.turn(false, now);
        assert_eq!(flight.along(now), 0.0);
    }

    /// A window with nothing behind what flies is black from the start: its
    /// own drawing kept, the theme's ground would show through.
    #[test]
    fn nothing_behind_it_is_black_from_the_start() {
        let flight = Flight::new(path());
        *flight.past.borrow_mut() = Some(window_renderer::record(false, || {}));
        let look = |bare| Look {
            room: SCREEN,
            fill: Color::BLACK,
            behind: Color::BLACK,
            fades: false,
            bare,
        };
        assert_eq!(look(true).black(&flight, 0.0), 1.0);
        assert_eq!(look(true).black(&flight, 0.5), 1.0);
        assert_eq!(look(false).black(&flight, 0.0), 0.0, "over the window");
    }

    /// The picture is as wide to its height at every point of its way, whole
    /// in its tile at one end and in the screen at the other.
    #[test]
    fn a_picture_is_never_stretched() {
        let upright = Path {
            fit: Fit::Shape(0.75),
            ..path()
        };
        let screen = Rectangle::with_size(SCREEN);
        for step in 0..=10 {
            let to = upright.frame(step as f32 / 10.0, SCREEN);
            let drawn = fitted(screen, 0.75) * upright.content(screen, to);
            assert!(
                close(drawn, fitted(to, 0.75)),
                "{step}: {drawn:?} in {to:?}"
            );
        }
        let covering = Path {
            fit: Fit::Cover,
            ..path()
        };
        let to = Rectangle::new(Point::new(10.0, 10.0), Size::new(200.0, 200.0));
        let by = covering.content(screen, to);
        assert!(close(unmoved(to, by) * by, to), "only what shows is drawn");
        let drawn = screen * by;
        assert!((drawn.height - 200.0).abs() < 0.01 && drawn.width > 200.0);
        let within = Path {
            fit: Fit::Within,
            ..path()
        };
        let drawn = screen * within.content(screen, to);
        assert!((drawn.width - 200.0).abs() < 0.01 && drawn.height < 200.0);
    }

    #[test]
    fn the_window_is_ready_after_a_few_frames_and_the_black_lifts() {
        let now = Instant::now();
        let mut flight = Flight::new(path());
        flight.go(Phase::Growing);
        assert!(!flight.steadies(now));
        assert!(!flight.steadies(now), "the same frame, told again");
        assert!(flight.steadies(now + Duration::from_millis(16)));
        // Where its corner stays, or its size does, it moves in its first
        // frame there.
        let mut flight = Flight::new(Path {
            offset: Vector::ZERO,
            ..path()
        });
        flight.go(Phase::Growing);
        assert!(!flight.ready(WINDOW, now), "the screen's size is to come");
        assert!(flight.ready(SCREEN, now));
        let same = Flight::new(Path {
            screen: Some(WINDOW),
            offset: Vector::ZERO,
            ..path()
        });
        assert!(same.ready(WINDOW, now), "it has the screen already");
        // Nothing told of the screen: three frames of the same size.
        let untold = Flight::new(Path {
            screen: None,
            ..path()
        });
        let frame = |at: u32| now + Duration::from_millis(16) * at;
        assert!(!untold.ready(WINDOW, frame(0)));
        assert!(!untold.ready(WINDOW, frame(0)), "the same frame");
        assert!(!untold.ready(WINDOW, frame(1)));
        assert!(untold.ready(WINDOW, frame(2)));
        // One told that never comes isn't waited for long.
        let never = Flight::new(path());
        assert!(!never.ready(WINDOW, now));
        assert!(!never.ready(WINDOW, now + PATIENCE / 2));
        assert!(never.ready(WINDOW, now + PATIENCE));
        flight.go(Phase::Lifting);
        assert!(!flight.up());
        assert_eq!(flight.veil(now), 1.0);
        flight.since.set(Some(now));
        assert!(flight.veil(now + LIFT / 2) < 0.5);
        assert_eq!(flight.veil(now + LIFT), 0.0);
        assert_eq!(extras(0.0), 0.0);
        assert_eq!(extras(1.0), 1.0);
    }
}
