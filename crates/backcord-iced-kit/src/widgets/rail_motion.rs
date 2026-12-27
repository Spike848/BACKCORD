//! The server rail's motion, as Discord's Phoenix client moves its own: a
//! tile grows a touch under the pointer and gives under a press
//! ([`Tile`]); picked up, it lifts off the rail, sways and tilts with the
//! pointer's speed, and the others slide aside to open its gap
//! ([`Drift`]); the one it's held over swells and wobbles; a folder's
//! ground grows with its servers ([`stretch`]); a badge pops as its count
//! changes ([`bounce`]).
//!
//! All of it is springs: they start from wherever the last left off, so
//! anything can be turned back halfway, and are solved exactly, on the
//! animations' own even clock ([`super::motion::frame_time`]), so they
//! look the same at any frame rate. A widget asks for the next frame only
//! while it moves, and moves what its child draws rather than the view.
//! With Phoenix animations off, or with Reduce Motion, everything is where
//! it goes at once ([`lively`]).

use std::{cell::Cell, time::Instant};

use iced::{
    Border, Color, Element, Length, Padding, Point, Rectangle, Shadow, Size, Transformation,
    Vector,
    advanced::{
        Renderer as _, Shell,
        image::{self as raster, Handle},
        mouse, renderer,
        widget::Operation,
    },
    widget::Space,
    window,
};

use super::{
    At, Hooks, Inner, Renderer, Wrap,
    motion::{moment, next_frame, redraw},
};

/// Whether the rail moves: Phoenix animations on, Reduce Motion off.
pub fn lively() -> bool {
    super::motion::phoenix() && !super::motion::reduce_motion()
}

thread_local! {
    /// How bright the pictures drawn now are (a read server's are dimmed).
    static BRIGHT: Cell<f32> = const { Cell::new(1.0) };
    /// How far the tile drawn now is turned, in radians.
    static TURN: Cell<f32> = const { Cell::new(0.0) };
}

/// How bright a picture drawn now is, of its opacity.
pub(super) fn bright() -> f32 {
    BRIGHT.get()
}

/// Something on a spring: where it is, and its speed a second.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spring {
    pub value: f32,
    pub speed: f32,
}

impl Spring {
    pub fn at(value: f32) -> Self {
        Self { value, speed: 0.0 }
    }
}

/// How a spring moves: how quick it is, how soon its swing dies (1 for
/// none), and how near its end counts as there.
#[derive(Clone, Copy, Debug)]
pub struct Pace {
    rate: f32,
    damping: f32,
    near: f32,
}

/// A row to its place, in pixels.
pub(super) const PLACE: Pace = Pace::new(21.0, 0.8, 0.1);
/// A tile's size, of its own.
pub(super) const GROW: Pace = Pace::new(25.0, 0.55, 0.002);
/// The same while something is held over it, or was just let go into it.
const WOBBLE: Pace = Pace::new(27.0, 0.28, 0.002);
/// What only comes and goes.
pub(super) const FADE: Pace = Pace::new(26.0, 1.0, 0.004);
/// The held tile's tilt, in radians, and its give to the sides.
const TILT: Pace = Pace::new(18.0, 0.55, 0.002);
const SWAY: Pace = Pace::new(24.0, 0.7, 0.1);

impl Pace {
    const fn new(rate: f32, damping: f32, near: f32) -> Self {
        Self {
            rate,
            damping,
            near,
        }
    }

    /// Moves `spring` towards `to` over `since` seconds; whether it still
    /// moves. At once when nothing is [`lively`].
    pub fn go(self, spring: &mut Spring, to: f32, since: f32) -> bool {
        if !lively() {
            *spring = Spring::at(to);
            return false;
        }
        let (rate, damping) = (self.rate / super::motion::times(), self.damping);
        let away = spring.value - to;
        let fades = (-damping * rate * since).exp();
        if damping >= 1.0 {
            let pull = spring.speed + rate * away;
            spring.value = to + fades * (away + pull * since);
            spring.speed = fades * (spring.speed - rate * pull * since);
        } else {
            let swing = rate * (1.0 - damping * damping).sqrt();
            let (sin, cos) = (swing * since).sin_cos();
            let speed = spring.speed;
            let pull = (speed + damping * rate * away) / swing;
            let drag = (damping * rate * speed + rate * rate * away) / swing;
            spring.value = to + fades * (away * cos + pull * sin);
            spring.speed = fades * (speed * cos - drag * sin);
        }
        if (spring.value - to).abs() < self.near && spring.speed.abs() < self.near * rate {
            *spring = Spring::at(to);
            return false;
        }
        true
    }
}

/// The time between the frames of something moving.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Clock(Option<Instant>);

impl Clock {
    /// The seconds since the last frame: none for the first after a rest,
    /// and no more than a tenth, so a stall doesn't jump.
    pub(super) fn tick(&mut self, now: Instant) -> f32 {
        let since = self.0.map_or(0.0, |last| {
            now.saturating_duration_since(last).as_secs_f32().min(0.1)
        });
        self.0 = Some(now);
        since
    }

    /// Keeps going while something `moving`, asking for the next frame.
    pub(super) fn settle<M>(
        &mut self,
        moving: bool,
        shell: &mut Shell<'_, M>,
        event: &iced::Event,
    ) {
        if moving {
            next_frame(shell, event);
        } else {
            self.0 = None;
        }
    }
}

/// `by` times the size about `centre`.
pub(super) fn about(centre: Point, by: f32) -> Transformation {
    Transformation::translate(centre.x * (1.0 - by), centre.y * (1.0 - by))
        * Transformation::scale(by)
}

// ---------------------------------------------------------------------------
// A row's place

/// How far the pointer goes with a tile pressed before it's picked up.
const PICKED_UP: f32 = 6.0;
/// How far out of the rail's sides a tile let go goes back to its place.
const OUTSIDE: f32 = 28.0;
/// A row said to come or go longer ago than this just is there, or gone:
/// it was scrolled to since.
const FRESH: f32 = 0.7;
/// The most the held tile tilts, in radians, and for each pixel a second.
const MOST_TILT: f32 = 0.16;
const TILT_BY: f32 = 0.00022;

/// A wide row's own ground, for one that isn't a tile (a conversation's):
/// how far in from its room it lies, its corners and its colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Card {
    pub inset: Padding,
    pub radius: f32,
    pub color: Color,
}

impl Card {
    fn over(self, bounds: Rectangle) -> Rectangle {
        Rectangle {
            x: bounds.x + self.inset.left,
            y: bounds.y + self.inset.top,
            width: bounds.width - self.inset.left - self.inset.right,
            height: bounds.height - self.inset.top - self.inset.bottom,
        }
    }
}

/// When a row comes or goes, and where from: its own place with none.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Start {
    pub at: Instant,
    pub from: Option<f32>,
}

/// Says where the held tile would go, from its middle down the list and
/// whether it's out of the list's sides; none when that's where it was.
pub type Aim<'a, M> = Box<dyn Fn(f32, bool) -> Option<M> + 'a>;

/// A row held down.
pub struct Lifted<'a, M> {
    /// It was picked up: it goes with the pointer.
    pub moved: bool,
    /// It's over another it would go into, and shrinks to show it.
    pub tucked: bool,
    /// Said as it's picked up.
    pub start: M,
    pub aim: Aim<'a, M>,
}

/// A row of the rail on its way to its place; see [`drift`].
pub struct Drift<'a, M> {
    top: f32,
    to: f32,
    centre: Point,
    shown: bool,
    start: Option<Start>,
    lifted: Option<Lifted<'a, M>>,
    quiet: bool,
    card: Option<Card>,
}

/// A row laid out at `top` down its list which belongs at `to`, its tile's
/// middle `centre` from its corner. It springs there from where it was.
pub fn drift<'a, M>(top: f32, to: f32, centre: Point) -> Drift<'a, M> {
    Drift {
        top,
        to,
        centre,
        shown: true,
        start: None,
        lifted: None,
        quiet: false,
        card: None,
    }
}

impl<'a, M: Clone + 'a> Drift<'a, M> {
    /// Whether it's there, or shrinks away and takes nothing.
    pub fn shown(mut self, shown: bool) -> Self {
        self.shown = shown;
        self
    }

    pub fn start(mut self, start: Option<Start>) -> Self {
        self.start = start;
        self
    }

    pub fn lifted(mut self, lifted: Option<Lifted<'a, M>>) -> Self {
        self.lifted = lifted;
        self
    }

    /// While something is carried no row shows its tooltip.
    pub fn quiet(mut self, quiet: bool) -> Self {
        self.quiet = quiet;
        self
    }

    /// It's a wide row, not a tile: held, it lies on `card` and grows and
    /// shrinks less, and out past the list's ends it goes nowhere.
    pub fn card(mut self, card: Card) -> Self {
        self.card = Some(card);
        self
    }

    pub fn wrap(self, row: impl Into<Element<'a, M>>) -> Element<'a, M> {
        Wrap::new(row, self).into()
    }
}

/// Where a row is, down its list, and what moves it.
#[derive(Debug, Default)]
pub struct DriftState {
    begun: bool,
    place: Spring,
    size: Spring,
    lift: Spring,
    sway: Spring,
    turn: Spring,
    /// Where it was as it was pressed, and the pointer then and now, all
    /// down the list, which may scroll under them.
    home: f32,
    pressed: Option<Point>,
    pointer: Option<Point>,
    /// How fast the pointer takes it, evened out.
    speed: f32,
    clock: Clock,
}

/// When a row wants its next frame.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Next {
    Rest,
    Now,
    At(Instant),
}

impl<M> Drift<'_, M> {
    fn held(&self) -> Option<&Lifted<'_, M>> {
        self.lifted.as_ref().filter(|lifted| lifted.moved)
    }

    fn begin(&self, state: &mut DriftState, now: Instant) {
        if state.begun {
            return;
        }
        state.begun = true;
        let fresh = self.start.filter(|start| {
            lively() && now.saturating_duration_since(start.at).as_secs_f32() < FRESH
        });
        state.place = Spring::at(fresh.and_then(|start| start.from).unwrap_or(self.to));
        let there = self.shown && fresh.is_none();
        state.size = Spring::at(if there { 1.0 } else { 0.0 });
    }

    /// The frame at `now`.
    fn step(&self, state: &mut DriftState, now: Instant) -> Next {
        self.begin(state, now);
        if let Some(start) = self.start
            && lively()
            && start.at > now
        {
            return Next::At(start.at);
        }
        let since = state.clock.tick(now);
        let held = self.held();
        let mut moving = false;
        let (mut sway, mut turn) = (0.0, 0.0);
        if held.is_some()
            && let (Some(pressed), Some(pointer)) = (state.pressed, state.pointer)
        {
            // Under the pointer at once: only what follows from it springs.
            let to = state.home + pointer.y - pressed.y;
            if since > 0.0 {
                let speed = (to - state.place.value) / since;
                state.speed += (speed - state.speed) * (1.0 - (-since / 0.05).exp());
            }
            state.place = Spring {
                value: to,
                speed: state.speed.clamp(-1200.0, 1200.0),
            };
            if lively() {
                sway = ((pointer.x - pressed.x) * 0.3).clamp(-10.0, 10.0);
                turn = (state.speed * TILT_BY).clamp(-MOST_TILT, MOST_TILT);
                moving = state.speed.abs() > 1.0;
            }
        } else {
            state.speed = 0.0;
            moving |= PLACE.go(&mut state.place, self.to, since);
        }
        moving |= SWAY.go(&mut state.sway, sway, since);
        moving |= TILT.go(&mut state.turn, turn, since);
        let (carried, tucked) = if self.card.is_some() {
            (1.03, 0.8)
        } else {
            (1.1, 0.62)
        };
        let (size, pace) = match held {
            _ if !self.shown => (0.0, FADE),
            Some(held) if held.tucked => (tucked, GROW),
            Some(_) if lively() => (carried, GROW),
            _ => (1.0, GROW),
        };
        moving |= pace.go(&mut state.size, size, since);
        let lift = if held.is_some() { 1.0 } else { 0.0 };
        moving |= FADE.go(&mut state.lift, lift, since);
        if moving {
            Next::Now
        } else {
            state.clock = Clock::default();
            Next::Rest
        }
    }
}

impl<M: Clone> Hooks<M> for Drift<'_, M> {
    type State = DriftState;

    fn update(
        &mut self,
        state: &mut DriftState,
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        if self.shown {
            child.update(shell);
        }
        // Down the list, whichever place in it the row was laid out at.
        let pointer = at
            .cursor
            .land()
            .position()
            .map(|spot| Point::new(spot.x, spot.y - at.bounds.y + self.top));
        if let iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) = event
            && at.cursor.is_over(at.bounds)
        {
            self.begin(state, moment());
            state.home = state.place.value;
            state.pressed = pointer;
            state.pointer = pointer;
            state.speed = 0.0;
        }
        let now = redraw(event);
        let moved = matches!(event, iced::Event::Mouse(mouse::Event::CursorMoved { .. }));
        if (moved || now.is_some())
            && let Some(lifted) = &self.lifted
            && let Some(pointer) = pointer
        {
            if state.pressed.is_none() {
                state.home = state.place.value;
                state.pressed = Some(pointer);
            }
            state.pointer = Some(pointer);
            let pressed = state.pressed.unwrap_or(pointer);
            let by = pointer - pressed;
            if lifted.moved {
                let middle = state.home + by.y + self.centre.y;
                let outside = pointer.x < at.viewport.x - OUTSIDE
                    || pointer.x > at.viewport.x + at.viewport.width + OUTSIDE
                    || self.card.is_some() && {
                        let y = pointer.y + at.bounds.y - self.top;
                        y < at.viewport.y || y > at.viewport.y + at.viewport.height
                    };
                if let Some(message) = (lifted.aim)(middle, outside) {
                    shell.publish(message);
                }
            } else if by.x.hypot(by.y) > PICKED_UP {
                shell.publish(lifted.start.clone());
            }
            if moved {
                shell.request_redraw();
            }
        }
        let Some(now) = now else {
            return;
        };
        match self.step(state, now) {
            Next::Rest => {}
            Next::Now => next_frame(shell, event),
            Next::At(at) => shell.request_redraw_at(at),
        }
    }

    fn interaction(
        &self,
        _state: &DriftState,
        _at: At,
        child: mouse::Interaction,
    ) -> mouse::Interaction {
        if !self.shown {
            mouse::Interaction::None
        } else if self.held().is_some() {
            mouse::Interaction::Grabbing
        } else {
            child
        }
    }

    fn draw(
        &self,
        state: &DriftState,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        if !state.begun {
            if self.shown {
                child(renderer);
            }
            return;
        }
        let size = state.size.value;
        if size < 0.01 {
            return;
        }
        let (across, down) = (state.sway.value, state.place.value - self.top);
        let lift = state.lift.value.clamp(0.0, 1.0);
        let resting = across.abs() < 0.05 && down.abs() < 0.05 && (size - 1.0).abs() < 0.0005;
        if resting && lift < 0.004 {
            child(renderer);
            return;
        }
        let centre = Point::new(at.bounds.x + self.centre.x, at.bounds.y + self.centre.y);
        let to = Transformation::translate(across, down) * about(centre, size);
        if lift < 0.004 {
            renderer.with_transformation(to, |renderer| child(renderer));
            return;
        }
        // Over the rest of the rail, on a soft shadow.
        renderer.with_layer(at.viewport, |renderer| {
            renderer.with_transformation(to, |renderer| {
                let side = 2.0 * (self.centre.x.min(20.0));
                let tile = Rectangle::new(
                    Point::new(centre.x - side / 2.0, centre.y - side / 2.0),
                    Size::new(side, side),
                );
                let (bounds, radius, ground) =
                    self.card.map_or((tile, 12.0, Color::TRANSPARENT), |card| {
                        let ground = card.color.scale_alpha(lift);
                        (card.over(at.bounds), card.radius, ground)
                    });
                renderer.fill_quad(
                    renderer::Quad {
                        bounds,
                        border: Border::default().rounded(radius),
                        shadow: Shadow {
                            color: Color::from_rgba(0.0, 0.0, 0.0, 0.45 * lift),
                            offset: Vector::new(0.0, 5.0 * lift),
                            blur_radius: 14.0,
                        },
                        ..renderer::Quad::default()
                    },
                    ground,
                );
                TURN.set(state.turn.value);
                child(renderer);
                TURN.set(0.0);
            });
        });
    }

    fn overlays(&self) -> bool {
        self.shown && !self.quiet && self.lifted.is_none()
    }

    fn operate(
        &mut self,
        _state: &mut DriftState,
        operation: &mut dyn Operation,
        child: &mut dyn FnMut(&mut dyn Operation),
    ) {
        if self.shown {
            child(operation);
        }
    }
}

// ---------------------------------------------------------------------------
// A tile

/// How long after something was let go into a tile it still wobbles, and
/// how hard it's knocked, in sizes a second.
const KNOCK_FRESH: f32 = 0.4;
const KNOCK: f32 = 5.0;
/// How long a tile let go keeps its cut picture, for its tilt to settle.
const CUT_KEPT: f32 = 0.6;

/// How a tile looks and gives; see the module.
#[derive(Clone, Debug)]
pub struct Tile {
    /// Its corners, as they're asked for.
    pub radius: f32,
    pub accent: Color,
    /// How bright its pictures are at rest; whole under the pointer.
    pub bright: f32,
    /// Something is held over it that would go into it.
    pub into: bool,
    /// When something last went into it.
    pub knocked: Option<Instant>,
    /// It's the one picked up, and its picture, which then tilts.
    pub held: bool,
    pub picture: Option<Handle>,
    /// It's a wide row: it swells and gives less, stays as it is under the
    /// pointer, and lights this ground where a tile has its glow.
    pub card: Option<Card>,
}

impl Tile {
    pub fn wrap<'a, M: 'a>(self, face: impl Into<Element<'a, M>>) -> Element<'a, M> {
        Wrap::new(face, self).into()
    }

    /// The size it goes to, of its own.
    fn size(&self, over: bool, pressed: bool) -> f32 {
        let wide = self.card.is_some();
        if !lively() || self.held {
            1.0
        } else if wide {
            match (self.into, pressed) {
                (true, _) => 1.04,
                (_, true) => 0.98,
                _ => 1.0,
            }
        } else if self.into {
            1.14
        } else if pressed {
            0.9
        } else if over {
            1.05
        } else {
            1.0
        }
    }

    /// The frame at `now`; whether it still moves.
    fn step(&self, state: &mut TileState, now: Instant) -> bool {
        let glow = if self.into { 1.0 } else { 0.0 };
        let bright = if state.over || self.into || self.held {
            1.0
        } else {
            self.bright
        };
        if !state.begun {
            state.begun = true;
            state.size = Spring::at(1.0);
            state.bright = Spring::at(bright);
        }
        if state.knocked != self.knocked {
            state.knocked = self.knocked;
            let fresh = |at: Instant| now.saturating_duration_since(at).as_secs_f32() < KNOCK_FRESH;
            if self.knocked.is_some_and(fresh) && lively() {
                state.size.speed += if self.card.is_some() {
                    KNOCK * 0.3
                } else {
                    KNOCK
                };
                state.wobbles = true;
            }
        }
        state.wobbles |= self.into;
        let since = state.clock.tick(now);
        let pace = if state.wobbles { WOBBLE } else { GROW };
        let to = self.size(state.over, state.pressed);
        let grows = pace.go(&mut state.size, to, since);
        state.wobbles &= grows || self.into;
        let glows = FADE.go(&mut state.glow, glow, since);
        let lights = FADE.go(&mut state.bright, bright, since);
        if self.held {
            state.held = Some(now);
            if state.cut.is_none() && lively() {
                state.cut = self
                    .picture
                    .as_ref()
                    .and_then(|picture| cut_copy(picture, state.side, self.radius));
            }
        } else if state
            .held
            .is_some_and(|at| now.saturating_duration_since(at).as_secs_f32() > CUT_KEPT)
        {
            state.held = None;
            state.cut = None;
        }
        grows || glows || lights
    }
}

#[derive(Debug, Default)]
pub struct TileState {
    begun: bool,
    over: bool,
    pressed: bool,
    size: Spring,
    glow: Spring,
    bright: Spring,
    knocked: Option<Instant>,
    wobbles: bool,
    side: f32,
    /// Its picture with its corners cut and how far that reaches past the
    /// tile, while it's held, and when it last was.
    cut: Option<(Handle, f32)>,
    held: Option<Instant>,
    clock: Clock,
}

impl TileState {
    /// Whether it's held down after `event`: a window that loses its focus
    /// may never hear the button let go.
    fn hear(&mut self, event: &iced::Event) {
        match event {
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                self.pressed = self.over;
            }
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | iced::Event::Window(window::Event::Unfocused) => self.pressed = false,
            _ => {}
        }
    }
}

impl<M> Hooks<M> for Tile {
    type State = TileState;

    fn update(
        &mut self,
        state: &mut TileState,
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        child.update(shell);
        let before = (state.over, state.pressed);
        state.over = at.cursor.is_over(at.bounds);
        state.hear(event);
        if (state.over, state.pressed) != before {
            shell.request_redraw();
        }
        if let Some(now) = redraw(event) {
            state.side = at.bounds.width;
            let moving = self.step(state, now);
            state.clock.settle(moving, shell, event);
        }
    }

    fn draw(
        &self,
        state: &TileState,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        if !state.begun {
            BRIGHT.set(self.bright);
            child(renderer);
            BRIGHT.set(1.0);
            return;
        }
        let size = state.size.value.max(0.0);
        let bounds = at.bounds;
        let mut face = |renderer: &mut Renderer| {
            let around = |reach: f32, line: f32, alpha: f32| renderer::Quad {
                bounds: bounds.expand(reach),
                border: Border {
                    color: Color {
                        a: self.accent.a * alpha,
                        ..self.accent
                    },
                    width: line,
                    radius: (self.radius + reach).into(),
                },
                ..renderer::Quad::default()
            };
            if let Some(card) = self.card {
                if state.glow.value > 0.004 {
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds: card.over(bounds),
                            border: Border::default().rounded(card.radius),
                            ..renderer::Quad::default()
                        },
                        card.color.scale_alpha(state.glow.value.min(1.0)),
                    );
                }
            } else if state.glow.value > 0.004 {
                let glow = 0.45 * state.glow.value.min(1.0);
                renderer.fill_quad(around(5.0, 5.0, glow), Color::TRANSPARENT);
            }
            BRIGHT.set(state.bright.value.clamp(0.0, 1.0));
            match &state.cut {
                Some((picture, edge)) if TURN.get().abs() > 0.002 => {
                    draw_turned(renderer, picture, bounds.expand(*edge), TURN.get());
                }
                _ => child(renderer),
            }
            BRIGHT.set(1.0);
        };
        if (size - 1.0).abs() < 0.0005 {
            face(renderer);
        } else {
            renderer.with_transformation(about(bounds.center(), size), face);
        }
    }
}

/// `picture` over `bounds`, turned `by` radians about its middle.
fn draw_turned(renderer: &mut Renderer, picture: &Handle, bounds: Rectangle, by: f32) {
    use iced::advanced::image::Renderer as _;
    renderer.draw_image(
        raster::Image {
            handle: picture.clone(),
            filter_method: raster::FilterMethod::Linear,
            rotation: iced::Radians(by),
            // Not quite none: the CPU's renderer then turns it about its
            // exact middle rather than a whole pixel.
            border_radius: 0.01.into(),
            opacity: 1.0,
            snap: false,
        },
        bounds,
        bounds.expand(10.0),
    );
}

/// The clear pixels round a cut copy, which smooth its edge as it turns.
const EDGE: u32 = 2;

/// `picture`, a tile `side` across, with its corners cut to `radius` as
/// the renderer draws them and a clear edge round it, and how wide that
/// edge is: a picture that turns can't have its corners cut as it's drawn.
fn cut_copy(picture: &Handle, side: f32, radius: f32) -> Option<(Handle, f32)> {
    let Handle::Rgba {
        width,
        height,
        pixels,
        ..
    } = picture
    else {
        return None;
    };
    let (width, height) = (*width, *height);
    if width == 0 || height == 0 || side <= 0.0 {
        return None;
    }
    let scale = width as f32 / side;
    let radius = crate::renderer::corner(radius, side / 2.0) * scale;
    let half = (width as f32 / 2.0, height as f32 / 2.0);
    let gpu = crate::renderer::gpu();
    let (wide, tall) = (width + 2 * EDGE, height + 2 * EDGE);
    let mut cut = vec![0_u8; wide as usize * tall as usize * 4];
    for y in 0..height {
        for x in 0..width {
            // How far the pixel's middle is inside the rounded edge.
            let across = (x as f32 + 0.5 - half.0).abs() - (half.0 - radius);
            let down = (y as f32 + 0.5 - half.1).abs() - (half.1 - radius);
            let out = across.max(0.0).hypot(down.max(0.0)) + across.max(down).min(0.0) - radius;
            let kept = (0.5 - out).clamp(0.0, 1.0);
            let from = (y as usize * width as usize + x as usize) * 4;
            let to = ((y + EDGE) as usize * wide as usize + (x + EDGE) as usize) * 4;
            let pixel = pixels.get(from..from + 4)?;
            for (channel, value) in pixel.iter().enumerate() {
                // Straight colours for the GPU, premultiplied for the CPU.
                cut[to + channel] = if gpu && channel < 3 {
                    *value
                } else {
                    (f32::from(*value) * kept).round() as u8
                };
            }
        }
    }
    Some((Handle::from_rgba(wide, tall, cut), EDGE as f32 / scale))
}

// ---------------------------------------------------------------------------
// A folder's ground, and a badge

/// A ground of `color` down a list, laid out at `top`: from `to`, `height`
/// tall and `width` wide in its row's middle. It grows and moves with what
/// stands on it, and fades out when it isn't `shown`.
pub fn stretch<'a, M: 'a>(
    (top, to): (f32, f32),
    (width, height): (f32, f32),
    shown: bool,
    color: Color,
    radius: f32,
) -> Element<'a, M> {
    let ground = Stretch {
        top,
        to,
        width,
        height,
        shown,
        color,
        radius,
    };
    let room = Space::new().width(Length::Fill).height(Length::Fill);
    Wrap::new(room, ground).into()
}

struct Stretch {
    top: f32,
    to: f32,
    width: f32,
    height: f32,
    shown: bool,
    color: Color,
    radius: f32,
}

#[derive(Debug, Default)]
struct StretchState {
    begun: bool,
    place: Spring,
    height: Spring,
    shown: Spring,
    clock: Clock,
}

impl<M> Hooks<M> for Stretch {
    type State = StretchState;

    fn update(
        &mut self,
        state: &mut StretchState,
        event: &iced::Event,
        _at: At,
        shell: &mut Shell<'_, M>,
        _child: &mut Inner<'_, '_, M>,
    ) {
        let Some(now) = redraw(event) else {
            return;
        };
        let shown = if self.shown { 1.0 } else { 0.0 };
        if !state.begun {
            state.begun = true;
            state.place = Spring::at(self.to);
            state.height = Spring::at(self.height);
            state.shown = Spring::at(shown);
        }
        let since = state.clock.tick(now);
        let mut moving = PLACE.go(&mut state.place, self.to, since);
        moving |= PLACE.go(&mut state.height, self.height, since);
        moving |= FADE.go(&mut state.shown, shown, since);
        state.clock.settle(moving, shell, event);
    }

    fn draw(
        &self,
        state: &StretchState,
        renderer: &mut Renderer,
        at: At,
        _child: &mut dyn FnMut(&mut Renderer),
    ) {
        let (place, height, shown) = if state.begun {
            (state.place.value, state.height.value, state.shown.value)
        } else {
            (self.to, self.height, if self.shown { 1.0 } else { 0.0 })
        };
        if shown < 0.004 || height < 1.0 {
            return;
        }
        renderer.fill_quad(
            renderer::Quad {
                bounds: Rectangle {
                    x: at.bounds.x + (at.bounds.width - self.width) / 2.0,
                    y: at.bounds.y - self.top + place,
                    width: self.width,
                    height,
                },
                border: Border::default().rounded(self.radius),
                ..renderer::Quad::default()
            },
            Color {
                a: self.color.a * shown.min(1.0),
                ..self.color
            },
        );
    }
}

/// `badge`, which pops as `key` changes: what it counts, 0 for none. The
/// first one is just there.
pub fn bounce<'a, M: 'a>(badge: impl Into<Element<'a, M>>, key: u64) -> Element<'a, M> {
    Wrap::new(badge, Bounce { key }).into()
}

struct Bounce {
    key: u64,
}

#[derive(Debug, Default)]
struct BounceState {
    key: Option<u64>,
    size: Spring,
    clock: Clock,
}

impl Bounce {
    /// The frame at `now`; whether it still moves.
    fn step(&self, state: &mut BounceState, now: Instant) -> bool {
        match state.key.replace(self.key) {
            None => state.size = Spring::at(1.0),
            Some(before) if before != self.key && lively() => {
                if before == 0 {
                    state.size = Spring::at(0.3);
                } else {
                    state.size.speed += 7.5;
                }
            }
            Some(_) => {}
        }
        let since = state.clock.tick(now);
        GROW.go(&mut state.size, 1.0, since)
    }
}

impl<M> Hooks<M> for Bounce {
    type State = BounceState;

    fn update(
        &mut self,
        state: &mut BounceState,
        event: &iced::Event,
        _at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        child.update(shell);
        if let Some(now) = redraw(event) {
            let moving = self.step(state, now);
            state.clock.settle(moving, shell, event);
        }
    }

    fn draw(
        &self,
        state: &BounceState,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        let size = state.size.value;
        if state.key.is_none() || (size - 1.0).abs() < 0.0005 {
            child(renderer);
            return;
        }
        let to = about(at.bounds.center(), size.max(0.0));
        renderer.with_transformation(to, |renderer| child(renderer));
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::widgets::motion::{set_phoenix, set_reduce_motion};

    fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    /// Phoenix animations on for one test: the setting is its thread's.
    fn moving(test: impl FnOnce()) {
        set_phoenix(true);
        test();
        set_phoenix(false);
    }

    fn row(to: f32) -> Drift<'static, ()> {
        drift(to, to, Point::new(36.0, 23.0))
    }

    fn held(to: f32) -> Drift<'static, ()> {
        row(to).lifted(Some(Lifted {
            moved: true,
            tucked: false,
            start: (),
            aim: Box::new(|_, _| None),
        }))
    }

    /// Steps `row` a frame every 16 ms from `from` for `frames`, and says
    /// what it wants last.
    fn run(row: &Drift<'_, ()>, state: &mut DriftState, from: Instant, frames: u64) -> Next {
        let mut next = Next::Rest;
        for frame in 0..frames {
            next = row.step(state, from + ms(16 * frame));
        }
        next
    }

    #[test]
    fn a_spring_is_the_same_at_any_frame_rate() {
        moving(|| {
            for pace in [PLACE, WOBBLE, FADE] {
                let after = |frames: u32| {
                    let mut spring = Spring::at(100.0);
                    for _ in 0..frames {
                        pace.go(&mut spring, 0.0, 0.1 / frames as f32);
                    }
                    spring.value
                };
                assert!((after(6) - after(24)).abs() < 0.05, "60 and 240 Hz");
            }
        });
    }

    #[test]
    fn a_row_springs_to_its_place_and_rests() {
        moving(|| {
            let start = Instant::now();
            let mut state = DriftState::default();
            assert_eq!(run(&row(100.0), &mut state, start, 1), Next::Rest);
            assert_eq!(state.place.value, 100.0, "there from the first");
            let start = start + ms(100);
            assert_eq!(run(&row(148.0), &mut state, start, 4), Next::Now);
            let halfway = state.place.value;
            assert!(halfway > 100.0 && halfway < 148.0, "{halfway}");
            // Turned back halfway, it goes from where it is.
            let start = start + ms(64);
            run(&row(100.0), &mut state, start, 1);
            assert!((state.place.value - halfway).abs() < 12.0);
            assert_eq!(run(&row(100.0), &mut state, start, 90), Next::Rest);
            assert_eq!(state.place.value, 100.0);
        });
    }

    #[test]
    fn a_new_row_pops_in_after_its_wait_and_one_gone_shrinks_away() {
        moving(|| {
            let now = Instant::now();
            let from = Start {
                at: now + ms(40),
                from: Some(20.0),
            };
            let mut state = DriftState::default();
            let coming = row(100.0).start(Some(from));
            assert_eq!(coming.step(&mut state, now), Next::At(now + ms(40)));
            assert_eq!((state.size.value, state.place.value), (0.0, 20.0));
            run(&coming, &mut state, now + ms(40), 90);
            assert_eq!((state.size.value, state.place.value), (1.0, 100.0));
            // Scrolled to later, it's just there.
            let mut later = DriftState::default();
            assert_eq!(coming.step(&mut later, now + ms(2000)), Next::Rest);
            assert_eq!(later.size.value, 1.0);
            let gone = row(100.0).shown(false);
            run(&gone, &mut state, now + ms(4000), 60);
            assert_eq!(state.size.value, 0.0);
        });
    }

    #[test]
    fn a_held_row_keeps_to_the_pointer_and_springs_home() {
        moving(|| {
            let now = Instant::now();
            let mut state = DriftState::default();
            run(&row(100.0), &mut state, now, 1);
            state.home = 100.0;
            state.pressed = Some(Point::new(36.0, 120.0));
            state.pointer = state.pressed;
            let now = now + ms(16);
            held(100.0).step(&mut state, now);
            state.pointer = Some(Point::new(36.0, 200.0));
            held(100.0).step(&mut state, now + ms(16));
            assert_eq!(state.place.value, 180.0, "no lag");
            held(100.0).step(&mut state, now + ms(32));
            assert!(state.turn.value > 0.0, "it tilts as it's moved");
            run(&held(100.0), &mut state, now + ms(48), 120);
            assert!(state.turn.value.abs() < 0.003, "held still, it settles");
            let next = run(&row(100.0), &mut state, now + ms(4000), 120);
            assert_eq!((next, state.place.value), (Next::Rest, 100.0));
            assert_eq!(state.lift.value, 0.0);
        });
    }

    #[test]
    fn a_wide_row_swells_and_shrinks_less_than_a_tile() {
        moving(|| {
            let card = Card {
                inset: Padding::ZERO,
                radius: 6.0,
                color: Color::WHITE,
            };
            let now = Instant::now();
            let mut state = DriftState::default();
            run(&held(100.0).card(card), &mut state, now, 120);
            assert_eq!(state.size.value, 1.03);
            let tile = |into| Tile {
                radius: 6.0,
                accent: Color::WHITE,
                bright: 1.0,
                into,
                knocked: None,
                held: false,
                picture: None,
                card: Some(card),
            };
            let mut state = TileState::default();
            for frame in 0..200 {
                tile(true).step(&mut state, now + ms(16 * frame));
            }
            assert_eq!((state.size.value, state.glow.value), (1.04, 1.0));
            assert_eq!(tile(false).size(true, false), 1.0, "still when pointed");
        });
    }

    #[test]
    fn with_reduce_motion_everything_is_there_at_once() {
        set_phoenix(true);
        set_reduce_motion(true);
        let now = Instant::now();
        let mut state = DriftState::default();
        let coming = row(100.0).start(Some(Start {
            at: now + ms(500),
            from: Some(0.0),
        }));
        assert_eq!(coming.step(&mut state, now), Next::Rest);
        assert_eq!((state.size.value, state.place.value), (1.0, 100.0));
        assert_eq!(row(148.0).step(&mut state, now + ms(16)), Next::Rest);
        assert_eq!(state.place.value, 148.0);
        let tile = Tile {
            radius: 12.0,
            accent: Color::WHITE,
            bright: 1.0,
            into: true,
            knocked: Some(now),
            held: false,
            picture: None,
            card: None,
        };
        let mut state = TileState {
            over: true,
            pressed: true,
            ..TileState::default()
        };
        assert!(!tile.step(&mut state, now));
        assert_eq!((state.size.value, state.glow.value), (1.0, 1.0));
        set_reduce_motion(false);
        set_phoenix(false);
    }

    #[test]
    fn a_pressed_tile_springs_back_when_the_window_loses_its_focus() {
        let mut state = TileState {
            over: true,
            ..TileState::default()
        };
        let press = mouse::Event::ButtonPressed(mouse::Button::Left);
        state.hear(&iced::Event::Mouse(press));
        assert!(state.pressed);
        state.hear(&iced::Event::Window(window::Event::Unfocused));
        assert!(!state.pressed);
    }

    #[test]
    fn a_badge_pops_only_as_its_count_changes() {
        moving(|| {
            let now = Instant::now();
            let mut state = BounceState::default();
            assert!(!Bounce { key: 3 }.step(&mut state, now), "the first");
            assert!(!Bounce { key: 3 }.step(&mut state, now + ms(16)));
            assert!(Bounce { key: 4 }.step(&mut state, now + ms(32)));
            let mut most = 1.0_f32;
            for frame in 0..60 {
                Bounce { key: 4 }.step(&mut state, now + ms(48 + 16 * frame));
                most = most.max(state.size.value);
            }
            assert!(most > 1.05, "{most}");
            assert_eq!(state.size.value, 1.0);
        });
    }

    #[test]
    fn a_turning_pictures_corners_and_edge_are_clear() {
        let picture = Handle::from_rgba(40, 40, vec![255_u8; 40 * 40 * 4]);
        let (cut, edge) = cut_copy(&picture, 40.0, 12.0).expect("a copy");
        assert_eq!(edge, 2.0);
        let Handle::Rgba {
            width,
            height,
            pixels,
            ..
        } = cut
        else {
            panic!("pixels");
        };
        assert_eq!((width, height), (44, 44));
        let alpha = |x: usize, y: usize| pixels[(y * 44 + x) * 4 + 3];
        assert_eq!((alpha(0, 22), alpha(1, 22)), (0, 0), "the edge");
        assert_eq!(alpha(2, 2), 0, "a corner");
        assert_eq!((alpha(22, 22), alpha(3, 22)), (255, 255));
    }
}
