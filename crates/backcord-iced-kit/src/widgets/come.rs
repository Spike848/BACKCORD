//! How things come in with Phoenix animations on: a card's parts one after
//! the other ([`Arrivals`]), its ground from the one before ([`tint`]), a
//! picture over its placeholder the first time it's seen ([`reveal`]), a
//! new message, a reaction and its count ([`enters`]), what mounts beside
//! or over the chat ([`appear`]), and a tile growing under the pointer
//! ([`swell`]).
//!
//! Each is a wrapper that moves and fades what its child draws, on the
//! window's redraws and only while it moves: no message is sent, nothing is
//! laid out again and the pointer finds everything at its place all along.
//! How far each is comes from the time since it started, so it's the same
//! at every refresh rate. With Phoenix animations off, or Reduce motion on,
//! all of it shows at once ([`arrivals`]).

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, VecDeque},
    time::{Duration, Instant},
};

use iced::{
    Color, Element, Rectangle, Transformation,
    advanced::{Renderer as _, Shell, image::Handle, renderer},
};

use super::{
    At, Hooks, Inner, Renderer, Wrap, draw_picture, ghost, gradient_quad,
    motion::{draw_time, lasts, moment, next_frame, phoenix, redraw, reduce_motion},
};
use crate::renderer::{self as window_renderer, Recording, faded};

/// How long a part of a card takes to come, and how much later than the
/// one before it each starts.
const PART: Duration = Duration::from_millis(260);
const STAGGER: Duration = Duration::from_millis(28);
/// The parts at a card's head, there before anything is asked for: what
/// comes later doesn't wait for them.
const HEAD: u32 = 4;
/// How long a card's ground takes to go from one profile's to the next's.
const TINT: Duration = Duration::from_millis(260);
/// How long a picture takes to come over its placeholder, and how much
/// larger than its place it starts.
const REVEAL: Duration = Duration::from_millis(180);
const REVEAL_FROM: f32 = 1.02;
/// The most pictures remembered as seen.
const MOST_SEEN: usize = 2048;
/// How long a tile takes to grow under the pointer, and back.
const SWELL: Duration = Duration::from_millis(120);
/// How fast a list goes, in pixels a second, for the pictures it brings to
/// show at once, and for how long after it last went so.
const RUSH: f32 = 3000.0;
const RUSH_LASTS: Duration = Duration::from_millis(120);

thread_local! {
    /// Whether anything comes in at all; the window's tests, which look at
    /// one frame, turn it off.
    static ON: Cell<bool> = const { Cell::new(true) };
    /// When a list last went by too fast for its pictures to fade in.
    static RUSHED: Cell<Option<Instant>> = const { Cell::new(None) };
    /// The pictures seen, and since when each came.
    static SEEN: RefCell<Seen> = RefCell::new(Seen::default());
}

/// Whether things come in at all, for a test to turn off.
pub fn set_arrivals(on: bool) {
    ON.set(on);
}

/// Whether things come in: with Phoenix animations on and Reduce motion
/// off.
pub fn arrivals() -> bool {
    phoenix() && !reduce_motion() && ON.get()
}

/// Whether anything moves at all here, but for a test that turned it off.
pub(super) fn on() -> bool {
    ON.get()
}

/// How far along `length` what started at `since` is at `now`, from 0 to 1.
pub(super) fn along(since: Instant, now: Instant, length: Duration) -> f32 {
    (now.saturating_duration_since(since).as_secs_f32() / length.as_secs_f32()).min(1.0)
}

/// A soft spring's way to its rest over `t` from 0 to 1, never past it.
pub fn spring(t: f32) -> f32 {
    const STIFF: f32 = 8.0;
    let at = |t: f32| 1.0 - (1.0 + STIFF * t) * (-STIFF * t).exp();
    at(t.clamp(0.0, 1.0)) / at(1.0)
}

/// A springier way there, once a little past it: a pop.
pub fn bounce(t: f32) -> f32 {
    const DAMP: f32 = 7.0;
    const TURN: f32 = 9.0;
    if t >= 1.0 {
        return 1.0;
    }
    let t = t.max(0.0);
    1.0 - (-DAMP * t).exp() * ((TURN * t).cos() + DAMP / TURN * (TURN * t).sin())
}

/// A scale about the middle of `bounds`.
pub(super) fn about(bounds: Rectangle, scale: f32) -> Transformation {
    let middle = bounds.center();
    Transformation::translate(middle.x, middle.y)
        * Transformation::scale(scale)
        * Transformation::translate(-middle.x, -middle.y)
}

/// How something comes to its place, fading in as it does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum How {
    /// Up from this many pixels below.
    Rise(f32),
    /// In from this many pixels to its right, cut to its own bounds.
    Slide(f32),
    /// Growing from this part of its size, once a little past it.
    Pop(f32),
    /// Growing from this part of its size, slowly and never past it: what
    /// takes the whole screen.
    Grow(f32),
    /// A count going up (from below) or down (from above), cut to its line.
    Roll { up: bool },
}

/// Draws `child` `t` of the way in.
fn come(how: How, t: f32, renderer: &mut Renderer, at: At, child: &mut dyn FnMut(&mut Renderer)) {
    if t >= 1.0 {
        child(renderer);
        return;
    }
    // Not started: its turn comes later.
    if t <= 0.0 {
        return;
    }
    let left = 1.0 - spring(t);
    let bounds = at.child;
    faded(1.0 - (1.0 - t) * (1.0 - t), || match how {
        How::Rise(from) => {
            renderer.with_transformation(Transformation::translate(0.0, from * left), |renderer| {
                child(renderer);
            });
        }
        How::Pop(from) => {
            let scale = from + (1.0 - from) * bounce(t);
            renderer.with_transformation(about(bounds, scale), |renderer| child(renderer));
        }
        How::Grow(from) => {
            let scale = 1.0 - (1.0 - from) * left;
            renderer.with_transformation(about(bounds, scale), |renderer| child(renderer));
        }
        How::Slide(from) => cut(
            renderer,
            at,
            Transformation::translate(from * left, 0.0),
            child,
        ),
        How::Roll { up } => {
            let from = if up { bounds.height } else { -bounds.height };
            cut(
                renderer,
                at,
                Transformation::translate(0.0, from * left),
                child,
            );
        }
    });
}

/// Draws `child` moved by `moved` and cut to its bounds.
fn cut(
    renderer: &mut Renderer,
    at: At,
    moved: Transformation,
    child: &mut dyn FnMut(&mut Renderer),
) {
    let Some(within) = at.child.intersection(&at.viewport) else {
        return;
    };
    renderer.with_layer(within, |renderer| {
        renderer.with_transformation(moved, |renderer| child(renderer));
    });
}

/// A card's parts coming in after each other as it opens, and those that
/// were still being asked for when it did, as they come: kept with what the
/// card shows, so opening another starts anew and building the view again
/// doesn't.
#[derive(Debug, Default)]
pub struct Arrivals {
    opened: Cell<Option<Instant>>,
    /// The parts drawn since, a bit each: they stay as the rest comes.
    there: Cell<u32>,
    /// What was asked for has come after the card opened, and since when
    /// it's drawn.
    late: Cell<bool>,
    filled: Cell<Option<Instant>>,
    /// What stood for the parts asked for, as last drawn, by its id, and
    /// since when it goes.
    bones: RefCell<Vec<(u32, Recording)>>,
    melting: Cell<Option<Instant>>,
}

impl Arrivals {
    /// Its parts come in again, as it opens in another shape.
    pub fn restart(&self) {
        self.opened.set(None);
        self.there.set(0);
        self.late.set(false);
        self.filled.set(None);
        self.bones.borrow_mut().clear();
        self.melting.set(None);
    }

    /// What was asked for came: the parts not there yet come in from now, in
    /// the place of what stood for them.
    pub fn fill(&self) {
        self.late.set(true);
        self.filled.set(None);
    }

    /// `bone`, which stands for something still asked for: it fades out
    /// under what comes ([`Arrivals::melts`]). `id` is which of the card's.
    pub fn bone<'a, M: 'a>(&'a self, bone: impl Into<Element<'a, M>>, id: u32) -> Element<'a, M> {
        let arrivals = self;
        Wrap::new(bone, Bone { arrivals, id }).into()
    }

    /// `parts`, all the card's, with what stood for those that came fading
    /// out under them, where it was.
    pub fn melts<'a, M: 'a>(&'a self, parts: impl Into<Element<'a, M>>) -> Element<'a, M> {
        Wrap::new(parts, Melts { arrivals: self }).into()
    }

    /// Whether what stood for the late parts still goes at `now`; it's let
    /// go of once it has.
    fn melting(&self, now: Instant) -> bool {
        if !self.late.get() || self.bones.borrow().is_empty() {
            return false;
        }
        let since = self.melting.get().unwrap_or(now);
        self.melting.set(Some(since));
        let goes = arrivals() && ghost::left(since, now) > 0.0;
        if !goes {
            self.bones.borrow_mut().clear();
        }
        goes
    }

    /// When the part `id`, the card's `order`th, starts, first drawn at
    /// `now`.
    fn start(&self, id: u32, order: u32, now: Instant) -> Instant {
        let bit = 1_u32 << (id % u32::BITS);
        let (of, order) = if self.late.get() && self.there.get() & bit == 0 {
            // Those before it are there already.
            (&self.filled, order.saturating_sub(HEAD))
        } else {
            self.there.set(self.there.get() | bit);
            (&self.opened, order)
        };
        let since = *of.get().get_or_insert(now);
        of.set(Some(since));
        since + lasts(STAGGER) * order
    }

    /// `child`, the card's part `id` (under 32, its own whatever else the
    /// card has), coming in as `how` says after the `order` parts before it.
    pub fn part<'a, M: 'a>(
        &'a self,
        child: impl Into<Element<'a, M>>,
        id: u32,
        order: u32,
        how: How,
    ) -> Element<'a, M> {
        let part = Part {
            arrivals: self,
            id,
            order,
            how,
        };
        Wrap::new(child, part).into()
    }
}

struct Bone<'a> {
    arrivals: &'a Arrivals,
    id: u32,
}

impl<M> Hooks<M> for Bone<'_> {
    type State = super::Stateless;

    fn draw(
        &self,
        _state: &super::Stateless,
        renderer: &mut Renderer,
        _at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        if self.arrivals.late.get() || !arrivals() {
            child(renderer);
            return;
        }
        let last = window_renderer::record(false, || child(renderer));
        let mut bones = self.arrivals.bones.borrow_mut();
        bones.retain(|(id, _)| *id != self.id);
        bones.push((self.id, last));
    }
}

struct Melts<'a> {
    arrivals: &'a Arrivals,
}

impl<M> Hooks<M> for Melts<'_> {
    type State = super::Stateless;

    fn update(
        &mut self,
        _state: &mut super::Stateless,
        event: &iced::Event,
        _at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        if redraw(event).is_some_and(|now| self.arrivals.melting(now)) {
            next_frame(shell, event);
        }
        child.update(shell);
    }

    fn draw(
        &self,
        _state: &super::Stateless,
        renderer: &mut Renderer,
        _at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        if let Some(since) = self.arrivals.melting.get() {
            let left = ghost::left(since, draw_time());
            for (_, bone) in self.arrivals.bones.borrow().iter() {
                window_renderer::replay(bone, renderer, left);
            }
        }
        child(renderer);
    }
}

struct Part<'a> {
    arrivals: &'a Arrivals,
    id: u32,
    order: u32,
    how: How,
}

impl Part<'_> {
    fn along(&self, now: Instant) -> f32 {
        if arrivals() {
            let start = self.arrivals.start(self.id, self.order, now);
            along(start, now, lasts(PART))
        } else {
            1.0
        }
    }
}

impl<M> Hooks<M> for Part<'_> {
    type State = super::Stateless;

    fn update(
        &mut self,
        _state: &mut super::Stateless,
        event: &iced::Event,
        _at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        if redraw(event).is_some_and(|now| self.along(now) < 1.0) {
            next_frame(shell, event);
        }
        child.update(shell);
    }

    fn draw(
        &self,
        _state: &super::Stateless,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        come(self.how, self.along(draw_time()), renderer, at, child);
    }
}

/// How long something that [`enters`] or [`appear`]s takes.
pub const ENTER: Duration = Duration::from_millis(240);
/// The same for what takes the whole screen ([`How::Grow`]).
const GROW: Duration = Duration::from_millis(420);

/// `child`, coming in as `how` says since it was first drawn, which
/// `since` keeps (empty until then); as it is with none.
pub fn enters<'a, M: 'a>(
    child: impl Into<Element<'a, M>>,
    since: Option<&'a Cell<Option<Instant>>>,
    how: How,
) -> Element<'a, M> {
    Wrap::new(child, Enter { since, how }).into()
}

struct Enter<'a> {
    since: Option<&'a Cell<Option<Instant>>>,
    how: How,
}

impl Enter<'_> {
    fn along(&self, now: Instant) -> f32 {
        let Some(kept) = self.since.filter(|_| arrivals()) else {
            return 1.0;
        };
        let since = *kept.get().get_or_insert(now);
        kept.set(Some(since));
        // Its first frame is already on its way, never bare.
        let length = match self.how {
            How::Grow(_) => GROW,
            _ => ENTER,
        };
        along(since, now, lasts(length)).max(0.01)
    }
}

impl<M> Hooks<M> for Enter<'_> {
    type State = super::Stateless;

    fn update(
        &mut self,
        _state: &mut super::Stateless,
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        if let Some(now) = redraw(event)
            && self.since.is_some()
            && at.bounds.intersects(&at.viewport)
            && self.along(now) < 1.0
        {
            next_frame(shell, event);
        }
        child.update(shell);
    }

    fn draw(
        &self,
        _state: &super::Stateless,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        come(self.how, self.along(draw_time()), renderer, at, child);
    }
}

/// `child`, coming in as `how` says when it's first there: what takes its
/// place later doesn't come in again.
pub fn appear<'a, M: 'a>(child: impl Into<Element<'a, M>>, how: How) -> Element<'a, M> {
    Wrap::new(child, Appear { how }).into()
}

struct Appear {
    how: How,
}

/// Since when it's there.
#[derive(Default)]
struct AppearState(Option<Instant>);

impl AppearState {
    fn along(&self, now: Instant) -> f32 {
        if arrivals() {
            self.0.map_or(0.0, |since| along(since, now, lasts(ENTER)))
        } else {
            1.0
        }
    }
}

impl<M> Hooks<M> for Appear {
    type State = AppearState;

    fn update(
        &mut self,
        state: &mut AppearState,
        event: &iced::Event,
        _at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        if let Some(now) = redraw(event) {
            state.0.get_or_insert(now);
            if state.along(now) < 1.0 {
                next_frame(shell, event);
            }
        }
        child.update(shell);
    }

    fn draw(
        &self,
        state: &AppearState,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        come(self.how, state.along(draw_time()), renderer, at, child);
    }
}

/// What's on a card's ground, which is `ground` from top to bottom with
/// corners of `radius`: when that changes, the one before fades from over
/// it; the first comes from `plain`.
pub fn tint<'a, M: 'a>(
    child: impl Into<Element<'a, M>>,
    ground: [Color; 2],
    plain: Color,
    radius: f32,
) -> Element<'a, M> {
    Wrap::new(
        child,
        Tint {
            ground,
            plain,
            radius,
        },
    )
    .into()
}

struct Tint {
    ground: [Color; 2],
    plain: Color,
    radius: f32,
}

/// The ground it's on, and the one it comes from since when.
#[derive(Default)]
struct TintState {
    to: Option<[Color; 2]>,
    from: Option<([Color; 2], Instant)>,
}

impl TintState {
    /// How much of the ground before still shows at `now`.
    fn left(&self, now: Instant) -> f32 {
        self.from.map_or(0.0, |(_, since)| {
            let t = along(since, now, lasts(TINT));
            1.0 - t * t * (3.0 - 2.0 * t)
        })
    }

    /// The ground as it shows at `now`, `own` before it's first drawn.
    fn shown(&self, now: Instant, own: [Color; 2]) -> [Color; 2] {
        let to = self.to.unwrap_or(own);
        let left = self.left(now);
        let Some((from, _)) = self.from else {
            return to;
        };
        let mix = |to: Color, from: Color| Color {
            r: to.r + (from.r - to.r) * left,
            g: to.g + (from.g - to.g) * left,
            b: to.b + (from.b - to.b) * left,
            a: to.a + (from.a - to.a) * left,
        };
        [mix(to[0], from[0]), mix(to[1], from[1])]
    }

    /// Takes in the ground at `now`: whether it's still changing.
    fn take(&mut self, tint: &Tint, now: Instant) -> bool {
        if self.to != Some(tint.ground) {
            let from = match self.to {
                Some(_) => self.shown(now, tint.ground),
                None => [tint.plain; 2],
            };
            self.from = (arrivals() && from != tint.ground).then_some((from, now));
            self.to = Some(tint.ground);
        }
        if self.left(now) <= 0.0 {
            self.from = None;
        }
        self.from.is_some()
    }
}

impl<M> Hooks<M> for Tint {
    type State = TintState;

    fn update(
        &mut self,
        state: &mut TintState,
        event: &iced::Event,
        _at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        if redraw(event).is_some_and(|now| state.take(self, now)) {
            next_frame(shell, event);
        }
        child.update(shell);
    }

    fn draw(
        &self,
        state: &TintState,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        if let Some((from, _)) = state.from {
            let left = state.left(draw_time());
            let over = |color: Color| Color {
                a: color.a * left,
                ..color
            };
            let stops = [(0.0, over(from[0])), (1.0, over(from[1]))];
            gradient_quad(renderer, at.bounds, self.radius, 180.0, &stops);
        }
        child(renderer);
    }
}

/// The pictures seen, the one seen first let go of first.
#[derive(Default)]
struct Seen {
    since: HashMap<u64, Instant>,
    order: VecDeque<u64>,
}

impl Seen {
    /// Since when the picture `key` comes, from `start` for one not seen.
    fn begin(&mut self, key: u64, start: Instant) -> Instant {
        if let Some(since) = self.since.get(&key) {
            return *since;
        }
        if self.order.len() >= MOST_SEEN
            && let Some(first) = self.order.pop_front()
        {
            self.since.remove(&first);
        }
        self.order.push_back(key);
        self.since.insert(key, start);
        start
    }
}

/// Whether the picture `key` needs nothing under it: it has come, or
/// pictures show at once.
pub fn seen(key: u64) -> bool {
    !arrivals()
        || SEEN.with_borrow(|seen| {
            seen.since
                .get(&key)
                .is_some_and(|since| along(*since, draw_time(), lasts(REVEAL)) >= 1.0)
        })
}

/// A list moved `by` pixels in `over`, up to `now`.
pub(super) fn scrolled(by: f32, over: Duration, now: Instant) {
    // Two reports in one frame are no speed.
    let over = over.max(Duration::from_millis(4)).as_secs_f32();
    if by / over >= RUSH {
        RUSHED.set(Some(now));
    }
}

/// Whether a list goes by too fast at `now` for its pictures to fade in.
fn rushing(now: Instant) -> bool {
    RUSHED
        .get()
        .is_some_and(|last| now.saturating_duration_since(last) < RUSH_LASTS)
}

/// What stands in a picture's place until it has come: its blurred copy,
/// else a plain ground, with its corners.
#[derive(Clone, Debug, Default)]
pub struct Under {
    pub blur: Option<Handle>,
    pub ground: Option<Color>,
    pub radius: f32,
}

/// `picture`, there now: the first time `key` is seen it fades in `under`
/// what stood for it, settling from a hair larger, `delay` after its place
/// comes into view; at once while the list it's in goes by fast.
pub fn reveal<'a, M: 'a>(
    picture: impl Into<Element<'a, M>>,
    key: u64,
    delay: Duration,
    under: Under,
) -> Element<'a, M> {
    Wrap::new(picture, Reveal { key, delay, under }).into()
}

struct Reveal {
    key: u64,
    delay: Duration,
    under: Under,
}

/// Which picture it last was, and since when it comes.
#[derive(Default)]
struct RevealState(Option<(u64, Instant)>);

impl Reveal {
    fn along(&self, state: &RevealState, now: Instant) -> f32 {
        if !arrivals() {
            return 1.0;
        }
        let since = state
            .0
            .filter(|(key, _)| *key == self.key)
            .map(|(_, since)| since)
            .or_else(|| SEEN.with_borrow(|seen| seen.since.get(&self.key).copied()));
        since.map_or(0.0, |since| along(since, now, lasts(REVEAL)))
    }
}

impl<M> Hooks<M> for Reveal {
    type State = RevealState;

    fn update(
        &mut self,
        state: &mut RevealState,
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        if let Some(now) = redraw(event)
            && arrivals()
            && at.bounds.intersects(&at.viewport)
        {
            if state.0.is_none_or(|(key, _)| key != self.key) {
                let start = if rushing(now) {
                    now.checked_sub(lasts(REVEAL)).unwrap_or(now)
                } else {
                    now + self.delay
                };
                let since = SEEN.with_borrow_mut(|seen| seen.begin(self.key, start));
                state.0 = Some((self.key, since));
            }
            if self.along(state, now) < 1.0 {
                next_frame(shell, event);
            }
        }
        child.update(shell);
    }

    fn draw(
        &self,
        state: &RevealState,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        let t = self.along(state, draw_time());
        if t >= 1.0 {
            child(renderer);
            return;
        }
        // It goes as the picture nears its own, so what's behind a
        // see-through one doesn't change all at once.
        let left = (2.0 * (1.0 - t)).min(1.0);
        let radius = self.under.radius;
        if let Some(blur) = &self.under.blur {
            draw_picture(renderer, blur, at.bounds, [radius; 4], left);
        } else if let Some(ground) = self.under.ground {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: at.bounds,
                    border: iced::Border::default().rounded(radius),
                    ..Default::default()
                },
                Color {
                    a: ground.a * left,
                    ..ground
                },
            );
        }
        if t > 0.0 {
            let shown = 1.0 - (1.0 - t) * (1.0 - t);
            let scale = REVEAL_FROM + (1.0 - REVEAL_FROM) * shown;
            faded(shown, || {
                renderer.with_transformation(about(at.bounds, scale), |renderer| child(renderer));
            });
        }
    }
}

/// `tile`, growing to `to` of its size while the pointer is on it.
pub fn swell<'a, M: 'a>(tile: impl Into<Element<'a, M>>, to: f32) -> Element<'a, M> {
    Wrap::new(tile, Swell { to }).into()
}

struct Swell {
    to: f32,
}

/// Whether the pointer is on it, and how far grown it was when that
/// changed (none once it's there).
#[derive(Default)]
struct SwellState {
    over: bool,
    from: Option<(f32, Instant)>,
}

impl SwellState {
    /// How far grown it is at `now`, from 0 to 1.
    fn grown(&self, now: Instant) -> f32 {
        let to = if self.over { 1.0 } else { 0.0 };
        match self.from {
            Some((from, since)) => from + (to - from) * spring(along(since, now, lasts(SWELL))),
            None => to,
        }
    }
}

impl<M> Hooks<M> for Swell {
    type State = SwellState;

    fn update(
        &mut self,
        state: &mut SwellState,
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        let over = at.cursor.is_over(at.bounds) && arrivals();
        if over != state.over {
            let now = redraw(event).unwrap_or_else(moment);
            state.from = Some((state.grown(now), now));
            state.over = over;
            next_frame(shell, event);
        } else if let (Some(now), Some((_, since))) = (redraw(event), state.from) {
            if along(since, now, lasts(SWELL)) < 1.0 {
                next_frame(shell, event);
            } else {
                state.from = None;
            }
        }
        child.update(shell);
    }

    fn draw(
        &self,
        state: &SwellState,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        let grown = state.grown(draw_time());
        if grown <= 0.0 || !arrivals() {
            child(renderer);
            return;
        }
        let scale = 1.0 + (self.to - 1.0) * grown;
        renderer.with_transformation(about(at.bounds, scale), |renderer| child(renderer));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::motion::{set_phoenix, set_reduce_motion};

    fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    #[test]
    fn springs_start_still_and_come_to_rest() {
        for curve in [spring, bounce] {
            assert!(curve(0.0).abs() < 0.001);
            assert!((curve(1.0) - 1.0).abs() < 0.001);
            assert!(curve(0.02) < 0.05, "no jolt as it starts");
        }
        let mut last = 0.0;
        for step in 0..=100 {
            let at = spring(step as f32 / 100.0);
            assert!((last..=1.0001).contains(&at), "never back nor past");
            last = at;
        }
        let most = (0..=100).map(|step| bounce(step as f32 / 100.0));
        let most = most.fold(0.0, f32::max);
        assert!((1.02..1.12).contains(&most), "a little past: {most}");
    }

    #[test]
    fn a_cards_parts_come_one_after_the_other_and_the_late_ones_as_they_come() {
        let arrivals = Arrivals::default();
        let opened = Instant::now();
        assert_eq!(arrivals.start(0, 0, opened), opened);
        assert_eq!(
            arrivals.start(5, 3, opened + ms(16)),
            opened + STAGGER * 3,
            "from the card's opening, whenever it's drawn"
        );
        let came = opened + ms(900);
        arrivals.fill();
        assert_eq!(arrivals.start(9, HEAD + 1, came), came + STAGGER);
        assert_eq!(
            arrivals.start(5, 4, came),
            opened + STAGGER * 4,
            "what was there stays, though more came before it"
        );
        arrivals.restart();
        assert_eq!(arrivals.start(9, 3, came), came + STAGGER * 3);
        assert_eq!(arrivals.start(0, 0, came), came);
    }

    #[test]
    fn what_stood_for_a_late_part_fades_once_it_comes_and_is_let_go_of() {
        set_phoenix(true);
        let card = Arrivals::default();
        let start = Instant::now();
        let drawing = window_renderer::record(false, || {});
        card.bones.borrow_mut().push((12, drawing));
        assert!(!card.melting(start), "still asked for");
        card.fill();
        assert!(card.melting(start));
        assert!(card.melting(start + ms(50)));
        assert!(!card.melting(start + ms(500)));
        assert!(card.bones.borrow().is_empty());
    }

    #[test]
    fn nothing_comes_in_without_phoenixs_animations_or_with_reduce_motion() {
        set_phoenix(false);
        assert!(!arrivals() && seen(1));
        set_phoenix(true);
        assert!(arrivals() && !seen(1));
        set_reduce_motion(true);
        assert!(!arrivals() && seen(1));
        set_reduce_motion(false);
        set_arrivals(false);
        assert!(!arrivals());
        set_arrivals(true);
        set_phoenix(false);
    }

    #[test]
    fn a_picture_comes_once_and_few_are_remembered() {
        let mut seen = Seen::default();
        let first = Instant::now();
        assert_eq!(seen.begin(7, first), first);
        assert_eq!(seen.begin(7, first + ms(5000)), first, "not again");
        for key in 100..100 + MOST_SEEN as u64 {
            seen.begin(key, first);
        }
        assert_eq!(seen.since.len(), MOST_SEEN);
        assert_eq!(seen.order.len(), MOST_SEEN);
        assert!(!seen.since.contains_key(&7), "the oldest goes");
    }

    #[test]
    fn pictures_show_at_once_only_while_a_list_goes_by_fast() {
        let now = Instant::now();
        scrolled(12.0, ms(16), now);
        assert!(!rushing(now), "a wheel's notch");
        scrolled(120.0, ms(16), now);
        assert!(rushing(now + ms(50)));
        assert!(!rushing(now + RUSH_LASTS));
        RUSHED.set(None);
    }

    #[test]
    fn a_ground_goes_from_the_one_showing_to_the_next() {
        set_phoenix(true);
        let tint = |ground: [Color; 2]| Tint {
            ground,
            plain: Color::BLACK,
            radius: 8.0,
        };
        let (red, blue) = (
            Color::from_rgb(1.0, 0.0, 0.0),
            Color::from_rgb(0.0, 0.0, 1.0),
        );
        let mut state = TintState::default();
        let start = Instant::now();
        assert!(state.take(&tint([red; 2]), start), "from the plain ground");
        assert_eq!(state.shown(start, [red; 2]), [Color::BLACK; 2]);
        assert!(!state.take(&tint([red; 2]), start + TINT));
        // Another profile, then a third before it's there: no jump.
        let then = start + ms(1000);
        assert!(state.take(&tint([blue; 2]), then));
        let half = state.shown(then + TINT / 2, [blue; 2]);
        assert!((half[0].r - 0.5).abs() < 0.01 && (half[0].b - 0.5).abs() < 0.01);
        assert!(state.take(&tint([red; 2]), then + TINT / 2));
        assert_eq!(state.shown(then + TINT / 2, [red; 2]), half);
        set_phoenix(false);
    }
}
