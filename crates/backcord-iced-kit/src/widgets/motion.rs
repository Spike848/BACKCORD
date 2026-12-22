//! The way a popup opens and closes: over its [`Kind`]'s time, eased out,
//! its card grows from part of its size to all of it about its centre
//! ([`Grow`]) and the window's dim under it fades in ([`dim`]), and
//! closing does the same the other way. A layer that opens is wrapped in
//! [`Motion`], which says how far open it is to what's drawn inside it
//! while it draws, and asks for the window's redraws until it's open;
//! nothing sends a message or builds the view anew for it. One closing
//! ([`leave`]) is drawn and takes nothing, neither the pointer nor the
//! keys, and says once it's gone. Outside a `Motion` a card is drawn as it
//! is. The rail's [`pill`] grows and shrinks the same way.
//!
//! How long each of the window's animations takes, and how far a card
//! grows, is said here alone ([`Kind::timing`]): BACKCORD's own, or with
//! Performance's Phoenix animations on ([`set_phoenix`]) the timings of
//! Discord's Phoenix client. Menus, tooltips, hovers and a channel
//! switch show at once either way, as Phoenix's menus, message hovers and
//! channel switches do; the soundboard's panel ([`Kind::Panel`]) and a
//! dialog's steps ([`slide`]) move only with Phoenix's.

use std::{
    cell::Cell,
    time::{Duration, Instant},
};

use iced::{
    Color, Element, Length, Rectangle, Size, Theme, Transformation,
    advanced::{
        Clipboard, Layout, Renderer as _, Shell, Widget, layout, renderer,
        widget::{Operation, Tree, tree},
    },
    mouse, window,
};

use iced::advanced::image::Handle;

use super::{At, Hooks, Inner, Renderer, Stateless, Wrap};

/// How long a popup takes to open and to close, BACKCORD's own.
pub const DURATION: Duration = Duration::from_millis(100);
/// How large a card opens from, BACKCORD's own.
pub const FROM: f32 = 0.8;

/// Which of the window's animations: each moves as [`Kind::timing`] says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A dialog, a card, a popover or a profile opening over the window.
    Popup,
    /// Settings, a server's or a channel's, over the whole window.
    Screen,
    /// The rail's pill growing (open, then close for shrinking).
    Pill,
    /// A wheel's notch moving a list (`open`), on the wheel's own curve
    /// (`flick`).
    Wheel,
    /// A tile's ground changing colour as the pointer comes onto it
    /// (`open`) and leaves (`close`).
    Hover,
    /// A panel opening above the control it's from, the soundboard's.
    Panel,
    /// A dialog going on to its next step, or back ([`slide`]).
    Step,
}

/// How an animation of a [`Kind`] moves: eased out on a quadratic curve,
/// the wheel's on its own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timing {
    /// How long it takes to open (or grow), and to close (or shrink).
    pub open: Duration,
    pub close: Duration,
    /// How large a card is as it starts to open, and as it's gone.
    pub from: f32,
    /// How long the dim under it takes to fade in, and out: never longer
    /// than the card.
    pub dim_open: Duration,
    pub dim_close: Duration,
}

thread_local! {
    /// Performance's Phoenix animations. One for each thread, as the
    /// window updates and draws on one, so each window test has its own.
    static PHOENIX: Cell<bool> = const { Cell::new(false) };
}

thread_local! {
    /// Reduce Motion: every animation shows at once.
    static STILL: Cell<bool> = const { Cell::new(false) };
}

/// Reduce Motion turned on or off.
pub fn set_reduce_motion(on: bool) {
    STILL.set(on);
}

/// Whether Reduce Motion is on.
pub fn reduce_motion() -> bool {
    STILL.get()
}

/// Performance's Phoenix animations turned on or off.
pub fn set_phoenix(on: bool) {
    PHOENIX.set(on);
}

/// Whether the window's animations take Phoenix's timings.
pub fn phoenix() -> bool {
    PHOENIX.get()
}

impl Kind {
    /// How it moves now: BACKCORD's own, or Phoenix's with its animations
    /// on ([`phoenix`]).
    pub fn timing(self) -> Timing {
        let ms = Duration::from_millis;
        let even = |open, close, from| Timing {
            open,
            close,
            from,
            dim_open: open,
            dim_close: close,
        };
        if STILL.get() {
            return even(Duration::ZERO, Duration::ZERO, 1.0);
        }
        match (self, phoenix()) {
            (Kind::Popup | Kind::Screen, false) => even(DURATION, DURATION, FROM),
            // Phoenix's profile and dialogs: in over 190 ms from 94% of
            // their size, the backdrop with them, out over 135 ms.
            (Kind::Popup, true) => even(ms(190), ms(135), 0.94),
            // Phoenix's settings: the backdrop dims by 100 ms and the
            // content is in by 140; back in 90 and 110.
            (Kind::Screen, true) => Timing {
                open: ms(140),
                close: ms(110),
                from: 0.94,
                dim_open: ms(100),
                dim_close: ms(90),
            },
            // BACKCORD's pill changes at once; Phoenix's grows over 175 ms
            // and shrinks over 75.
            (Kind::Pill, false) => even(Duration::ZERO, Duration::ZERO, 1.0),
            (Kind::Pill, true) => even(ms(175), ms(75), 1.0),
            // Phoenix shows no wheel of its own to match: a notch takes
            // Phoenix's snappier 150 ms.
            (Kind::Wheel, false) => {
                let wheel = super::smooth::flick::WHEEL_DURATION;
                even(wheel, wheel, 1.0)
            }
            (Kind::Wheel, true) => even(ms(150), ms(150), 1.0),
            // BACKCORD's tiles light at once; Phoenix's rail tiles fade to
            // their lit ground over about 130 ms, and back a little faster.
            (Kind::Hover, false) => even(Duration::ZERO, Duration::ZERO, 1.0),
            (Kind::Hover, true) => even(ms(130), ms(100), 1.0),
            // BACKCORD's panels show at once, as its menus do; Phoenix's
            // soundboard and activities grow from about 88% of their size
            // over 130 ms, eased out, and go in 100.
            (Kind::Panel, false) => even(Duration::ZERO, Duration::ZERO, 1.0),
            (Kind::Panel, true) => even(ms(130), ms(100), 0.88),
            // BACKCORD's steps change at once; Phoenix's Create a Server
            // slides the next step in from the right over 190 ms, eased
            // out, and the one before back in from the left.
            (Kind::Step, false) => even(Duration::ZERO, Duration::ZERO, 1.0),
            (Kind::Step, true) => even(ms(190), ms(190), 1.0),
        }
    }
}

/// How far a layer is drawn open, eased: its card and its dim, from 0 to
/// 1, and the size its card grows from.
#[derive(Clone, Copy)]
struct Drawn {
    card: f32,
    dim: f32,
    from: f32,
}

thread_local! {
    /// How far open the layer being drawn is: set by the [`Motion`]
    /// drawing it, all the way outside one.
    static DRAWN: Cell<Drawn> = const {
        Cell::new(Drawn {
            card: 1.0,
            dim: 1.0,
            from: FROM,
        })
    };
}

/// How far along something is that started moving at `start`, at `now`,
/// over `duration`, eased out on a quadratic curve: all the way once it's
/// past, and at once for no time.
pub fn shown(start: Instant, now: Instant, duration: Duration) -> f32 {
    if duration.is_zero() {
        return 1.0;
    }
    let t = (now.saturating_duration_since(start).as_secs_f32() / duration.as_secs_f32()).min(1.0);
    1.0 - (1.0 - t) * (1.0 - t)
}

/// For a layer of `kind` closing since `start`, when it would have
/// started opening to be as far open at `now` as it is: a popup opened
/// again as it closes grows on from there.
pub fn reopened(start: Instant, now: Instant, kind: Kind) -> Instant {
    let timing = kind.timing();
    let open = 1.0 - shown(start, now, timing.close);
    // `shown` backwards: the time at which it's `open`.
    let t = 1.0 - (1.0 - open).sqrt();
    now - timing.open.mul_f32(t)
}

/// A layer opening or closing: `start` is when it was first drawn so,
/// kept by the one who keeps what's open, as the widget tree's state
/// would go with a layer opened or closed under it.
pub struct Motion<'a, M> {
    start: &'a Cell<Option<Instant>>,
    timing: Timing,
    /// While it closes, what it says once it's closed.
    closed: Option<M>,
}

impl<M> Motion<'_, M> {
    /// How far open it is at `now`, its start set if it had none.
    fn drawn(&self, now: Instant) -> Drawn {
        let start = *self.start.get().get_or_insert(now);
        self.start.set(Some(start));
        let timing = self.timing;
        let (card, dim) = if self.closed.is_some() {
            (
                1.0 - shown(start, now, timing.close),
                1.0 - shown(start, now, timing.dim_close),
            )
        } else {
            (
                shown(start, now, timing.open),
                shown(start, now, timing.dim_open),
            )
        };
        Drawn {
            card,
            dim,
            from: timing.from,
        }
    }
}

/// `layer`, opening as a `kind` does since it was first drawn (`start`,
/// empty until then).
pub fn motion<'a, M: Clone + 'a>(
    layer: impl Into<Element<'a, M>>,
    start: &'a Cell<Option<Instant>>,
    kind: Kind,
) -> Element<'a, M> {
    Wrap::new(
        layer,
        Motion {
            start,
            timing: kind.timing(),
            closed: None,
        },
    )
    .into()
}

/// `layer`, closed and closing as a `kind` does since it was first drawn
/// so (`start`): drawn, it takes nothing, and says `closed` as it's gone.
pub fn leave<'a, M: Clone + 'a>(
    layer: impl Into<Element<'a, M>>,
    start: &'a Cell<Option<Instant>>,
    closed: M,
    kind: Kind,
) -> Element<'a, M> {
    Wrap::new(
        layer,
        Motion {
            start,
            timing: kind.timing(),
            closed: Some(closed),
        },
    )
    .into()
}

impl<M: Clone> Hooks<M> for Motion<'_, M> {
    type State = Stateless;

    fn update(
        &mut self,
        _state: &mut Stateless,
        event: &iced::Event,
        _at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        if let iced::Event::Window(window::Event::RedrawRequested(now)) = event {
            let start = *self.start.get().get_or_insert(*now);
            self.start.set(Some(start));
            let length = if self.closed.is_some() {
                self.timing.close
            } else {
                self.timing.open
            };
            if now.saturating_duration_since(start) < length {
                shell.request_redraw();
            } else if let Some(closed) = &self.closed {
                shell.publish(closed.clone());
            }
        }
        if self.closed.is_none() {
            child.update(shell);
        }
    }

    fn interaction(
        &self,
        _state: &Stateless,
        _at: At,
        child: mouse::Interaction,
    ) -> mouse::Interaction {
        // Closing, the pointer goes to what's under it.
        if self.closed.is_some() {
            mouse::Interaction::None
        } else {
            child
        }
    }

    fn draw(
        &self,
        _state: &Stateless,
        renderer: &mut Renderer,
        _at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        // The dim is never slower than the card, so it's gone with it.
        let drawn = self.drawn(Instant::now());
        if drawn.card <= 0.0 {
            return;
        }
        let outer = DRAWN.replace(drawn);
        child(renderer);
        DRAWN.set(outer);
    }

    fn overlays(&self) -> bool {
        self.closed.is_none()
    }

    fn operate(
        &mut self,
        _state: &mut Stateless,
        operation: &mut dyn Operation,
        child: &mut dyn FnMut(&mut dyn Operation),
    ) {
        // Closing, no focus or scroll finds what's in it.
        if self.closed.is_none() {
            child(operation);
        }
    }
}

/// A popup's card, grown from its [`Timing::from`] of its size about its
/// centre as the [`Motion`] it's drawn in opens.
pub struct Grow;

/// `card`, grown as its layer opens.
pub fn grow<'a, M: 'a>(card: impl Into<Element<'a, M>>) -> Element<'a, M> {
    Wrap::new(card, Grow).into()
}

impl<M> Hooks<M> for Grow {
    type State = Stateless;

    fn draw(
        &self,
        _state: &Stateless,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        let drawn = DRAWN.get();
        if drawn.card >= 1.0 {
            child(renderer);
            return;
        }
        let scale = drawn.from + (1.0 - drawn.from) * drawn.card;
        let centre = at.child.center();
        let transformation = Transformation::translate(centre.x, centre.y)
            * Transformation::scale(scale)
            * Transformation::translate(-centre.x, -centre.y);
        renderer.with_transformation(transformation, |renderer| child(renderer));
    }
}

/// The window dimmed by `color` under a popup, fading in as its layer
/// opens: `layer` (taking the clicks, holding the id) is drawn over it.
pub fn dim<'a, M: 'a>(layer: impl Into<Element<'a, M>>, color: Color) -> Element<'a, M> {
    Wrap::new(layer, Dim { color }).into()
}

/// What [`dim`] paints.
pub struct Dim {
    color: Color,
}

impl<M> Hooks<M> for Dim {
    type State = Stateless;

    fn draw(
        &self,
        _state: &Stateless,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        let color = Color {
            a: self.color.a * DRAWN.get().dim,
            ..self.color
        };
        renderer.fill_quad(
            renderer::Quad {
                bounds: at.bounds,
                ..Default::default()
            },
            color,
        );
        child(renderer);
    }
}

/// The rail's pill at a tile's edge, `width` across and `height` tall in
/// the middle of the tile's `side`, rounded on its right. A new height is
/// grown or shrunk to over [`Kind::Pill`]'s time, from the height it was
/// drawn at; at once when that's none.
pub fn pill<'a, M: 'a>(width: f32, side: f32, height: f32, color: Color) -> Element<'a, M> {
    Element::new(Pill {
        width,
        side,
        height,
        color,
    })
}

/// What [`pill`] draws.
struct Pill {
    width: f32,
    side: f32,
    height: f32,
    color: Color,
}

/// A pill's height changing: from what it was, to what it's becoming,
/// since when (none once it's there).
struct PillState {
    from: f32,
    to: f32,
    since: Option<Instant>,
}

impl PillState {
    /// How long its change takes: growing or shrinking.
    fn length(&self) -> Duration {
        let timing = Kind::Pill.timing();
        if self.to >= self.from {
            timing.open
        } else {
            timing.close
        }
    }

    /// How tall it is at `now`.
    fn height(&self, now: Instant) -> f32 {
        match self.since {
            Some(since) => self.from + (self.to - self.from) * shown(since, now, self.length()),
            None => self.to,
        }
    }
}

impl<M> Widget<M, Theme, Renderer> for Pill {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fixed(self.width), Length::Fixed(self.side))
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<PillState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(PillState {
            from: self.height,
            to: self.height,
            since: None,
        })
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        _limits: &layout::Limits,
    ) -> layout::Node {
        layout::Node::new(Size::new(self.width, self.side))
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
        let iced::Event::Window(window::Event::RedrawRequested(now)) = event else {
            return;
        };
        let state = tree.state.downcast_mut::<PillState>();
        if state.to != self.height {
            state.from = state.height(*now);
            state.to = self.height;
            state.since = Some(*now);
        }
        if let Some(since) = state.since {
            if now.saturating_duration_since(since) < state.length() {
                shell.request_redraw();
            } else {
                state.since = None;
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
        let height = tree
            .state
            .downcast_ref::<PillState>()
            .height(Instant::now());
        if height <= 0.0 {
            return;
        }
        let bounds = layout.bounds();
        renderer.fill_quad(
            renderer::Quad {
                bounds: Rectangle {
                    y: bounds.y + (self.side - height) / 2.0,
                    height,
                    ..bounds
                },
                border: iced::Border::default()
                    .rounded(crate::style::corners([0.0, self.width, self.width, 0.0])),
                ..Default::default()
            },
            self.color,
        );
    }
}

/// `child` on a ground of `color` with corners of `radius`, which fades to
/// a new colour over [`Kind::Hover`]'s time when it changes: at once
/// unless Phoenix animations are on.
pub fn ground<'a, M: 'a>(
    child: impl Into<Element<'a, M>>,
    color: Color,
    radius: f32,
) -> Element<'a, M> {
    Wrap::new(child, Ground { color, radius }).into()
}

/// What [`ground`] draws under its child.
struct Ground {
    color: Color,
    radius: f32,
}

/// A ground's colour changing: from what it was, to what it's becoming,
/// since when (none once it's there, or before it's first drawn).
#[derive(Default)]
struct GroundState {
    from: Option<Color>,
    to: Option<Color>,
    since: Option<Instant>,
}

impl GroundState {
    fn length(&self, lighter: bool) -> Duration {
        let timing = Kind::Hover.timing();
        if lighter { timing.open } else { timing.close }
    }

    /// Its colour at `now`, the ground's own until it has one.
    fn color(&self, now: Instant, own: Color) -> Color {
        let (Some(from), Some(to)) = (self.from, self.to) else {
            return own;
        };
        let Some(since) = self.since else {
            return to;
        };
        let t = shown(since, now, self.length(lightness(to) >= lightness(from)));
        Color {
            r: from.r + (to.r - from.r) * t,
            g: from.g + (to.g - from.g) * t,
            b: from.b + (to.b - from.b) * t,
            a: from.a + (to.a - from.a) * t,
        }
    }
}

/// How light a colour is, roughly: lighting a tile takes the open time.
fn lightness(color: Color) -> f32 {
    color.r + color.g + color.b
}

impl<M> Hooks<M> for Ground {
    type State = GroundState;

    fn update(
        &mut self,
        state: &mut GroundState,
        event: &iced::Event,
        _at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        if let iced::Event::Window(window::Event::RedrawRequested(now)) = event {
            match state.to {
                None => {
                    state.from = Some(self.color);
                    state.to = Some(self.color);
                }
                Some(to) if to != self.color => {
                    state.from = Some(state.color(*now, self.color));
                    state.to = Some(self.color);
                    state.since = Some(*now);
                }
                Some(_) => {}
            }
            if let (Some(since), Some(from), Some(to)) = (state.since, state.from, state.to) {
                let length = state.length(lightness(to) >= lightness(from));
                if now.saturating_duration_since(since) < length {
                    shell.request_redraw();
                } else {
                    state.since = None;
                }
            }
        }
        child.update(shell);
    }

    fn draw(
        &self,
        state: &GroundState,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        renderer.fill_quad(
            renderer::Quad {
                bounds: at.bounds,
                border: iced::Border::default().rounded(self.radius),
                ..Default::default()
            },
            state.color(Instant::now(), self.color),
        );
        child(renderer);
    }
}

/// `child`, a dialog's body on its step `step`: on another step it slides
/// in over [`Kind::Step`]'s time, from the right for a later step and
/// from the left for an earlier one, cut to its own bounds; at once
/// unless Phoenix animations are on.
pub fn slide<'a, M: 'a>(child: impl Into<Element<'a, M>>, step: u32) -> Element<'a, M> {
    Wrap::new(child, Slide { step }).into()
}

/// What [`slide`] does to its child.
struct Slide {
    step: u32,
}

/// The step it was last drawn on, and since when it slides, and from
/// which side.
#[derive(Default)]
struct SlideState {
    step: Option<u32>,
    since: Option<Instant>,
    from_right: bool,
}

impl SlideState {
    /// How far along the slide is at `now`: all the way when none.
    fn shown(&self, now: Instant) -> f32 {
        self.since
            .map_or(1.0, |since| shown(since, now, Kind::Step.timing().open))
    }
}

impl<M> Hooks<M> for Slide {
    type State = SlideState;

    fn update(
        &mut self,
        state: &mut SlideState,
        event: &iced::Event,
        _at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        if let iced::Event::Window(window::Event::RedrawRequested(now)) = event {
            if let Some(was) = state.step.filter(|was| *was != self.step) {
                state.from_right = self.step > was;
                state.since = (!Kind::Step.timing().open.is_zero()).then_some(*now);
            }
            state.step = Some(self.step);
            if let Some(since) = state.since {
                if now.saturating_duration_since(since) < Kind::Step.timing().open {
                    shell.request_redraw();
                } else {
                    state.since = None;
                }
            }
        }
        child.update(shell);
    }

    fn draw(
        &self,
        state: &SlideState,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        let shown = state.shown(Instant::now());
        if shown >= 1.0 {
            child(renderer);
            return;
        }
        let side = if state.from_right { 1.0 } else { -1.0 };
        let shift = side * at.bounds.width * (1.0 - shown);
        renderer.with_layer(at.bounds, |renderer| {
            renderer.with_transformation(Transformation::translate(shift, 0.0), |renderer| {
                child(renderer);
            });
        });
    }
}

/// How far around an icon the pointer starts its play: about the room
/// between a call button's icon and its edge.
const PLAY_REACH: f32 = 12.0;

/// `face`, an icon of `side`, which plays `frames` over `length` each
/// time the pointer comes onto it or near it (by [`PLAY_REACH`]) while
/// Phoenix animations are on, as Phoenix's call buttons move.
pub fn play<'a, M: 'a>(
    face: impl Into<Element<'a, M>>,
    frames: Vec<Handle>,
    length: Duration,
    side: f32,
) -> Element<'a, M> {
    Wrap::new(
        face,
        Play {
            frames,
            length,
            side,
        },
    )
    .into()
}

/// What [`play`] adds to its icon.
struct Play {
    frames: Vec<Handle>,
    length: Duration,
    side: f32,
}

/// Whether the pointer is on the icon, and since when it plays.
#[derive(Default)]
struct PlayState {
    over: bool,
    since: Option<Instant>,
}

impl Play {
    /// The frame it shows at `now`, if it's playing.
    fn frame(&self, since: Option<Instant>, now: Instant) -> Option<&Handle> {
        let gone = now.saturating_duration_since(since?);
        if gone >= self.length || self.frames.is_empty() {
            return None;
        }
        let at = gone.as_secs_f32() / self.length.as_secs_f32() * self.frames.len() as f32;
        self.frames.get((at as usize).min(self.frames.len() - 1))
    }
}

impl<M> Hooks<M> for Play {
    type State = PlayState;

    fn update(
        &mut self,
        state: &mut PlayState,
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        let now = match event {
            iced::Event::Window(window::Event::RedrawRequested(now)) => *now,
            _ => Instant::now(),
        };
        let over = at.cursor.is_over(at.child.expand(PLAY_REACH));
        if over && !state.over && phoenix() && !reduce_motion() {
            state.since = Some(now);
            shell.request_redraw();
        }
        state.over = over;
        if let Some(since) = state.since {
            if now.saturating_duration_since(since) < self.length {
                shell.request_redraw();
            } else {
                state.since = None;
            }
        }
        child.update(shell);
    }

    fn draw(
        &self,
        state: &PlayState,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        match self.frame(state.since, Instant::now()) {
            Some(frame) => {
                let bounds = at.child;
                let side = self.side;
                let spot = Rectangle {
                    x: bounds.x + (bounds.width - side) / 2.0,
                    y: bounds.y + (bounds.height - side) / 2.0,
                    width: side,
                    height: side,
                };
                super::draw_picture(renderer, frame, spot, [0.0; 4], 1.0);
            }
            None => child(renderer),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_popup_opens_eased_out_over_its_duration() {
        let start = Instant::now();
        assert_eq!(shown(start, start, DURATION), 0.0);
        let half = shown(start, start + DURATION / 2, DURATION);
        // Eased out: past half way at half the time.
        assert!((half - 0.75).abs() < 1e-4, "{half}");
        assert_eq!(shown(start, start + DURATION, DURATION), 1.0);
        assert_eq!(shown(start, start + DURATION * 3, DURATION), 1.0);
        assert_eq!(shown(start, start, Duration::ZERO), 1.0, "no time: at once");
    }

    #[test]
    fn a_popup_opened_again_as_it_closes_grows_on_from_where_it_was() {
        let closing = Instant::now();
        let now = closing + DURATION / 4;
        let open = 1.0 - shown(closing, now, DURATION);
        let again = reopened(closing, now, Kind::Popup);
        assert!((shown(again, now, DURATION) - open).abs() < 1e-3);
        // Closed all the way, it opens from the start.
        let gone = closing + DURATION;
        assert!(shown(reopened(closing, gone, Kind::Popup), gone, DURATION) < 1e-3);
    }

    #[test]
    fn the_pill_changes_at_once_unless_phoenixs_grow_it() {
        let start = Instant::now();
        let growing = PillState {
            from: 0.0,
            to: 40.0,
            since: Some(start),
        };
        assert_eq!(growing.height(start), 40.0, "at once");
        set_phoenix(true);
        assert_eq!(growing.height(start), 0.0);
        // Eased out: past half way at half the time.
        assert!(growing.height(start + Duration::from_millis(88)) > 25.0);
        assert_eq!(growing.height(start + Duration::from_millis(175)), 40.0);
        let shrinking = PillState {
            from: 40.0,
            to: 20.0,
            since: Some(start),
        };
        assert_eq!(shrinking.length(), Duration::from_millis(75));
        assert_eq!(shrinking.height(start + Duration::from_millis(75)), 20.0);
        set_phoenix(false);
    }

    #[test]
    fn panels_and_steps_move_only_with_phoenixs_animations() {
        assert_eq!(Kind::Panel.timing().open, Duration::ZERO);
        assert_eq!(Kind::Step.timing().open, Duration::ZERO);
        set_phoenix(true);
        let panel = Kind::Panel.timing();
        assert_eq!(panel.open, Duration::from_millis(130));
        assert_eq!(panel.close, Duration::from_millis(100));
        assert!((panel.from - 0.88).abs() < 1e-6);
        assert_eq!(Kind::Step.timing().open, Duration::from_millis(190));
        let start = Instant::now();
        let sliding = SlideState {
            step: Some(1),
            since: Some(start),
            from_right: true,
        };
        assert_eq!(sliding.shown(start), 0.0);
        assert_eq!(sliding.shown(start + Duration::from_millis(190)), 1.0);
        set_phoenix(false);
    }

    #[test]
    fn phoenix_reopens_on_its_own_times() {
        set_phoenix(true);
        let timing = Kind::Popup.timing();
        let closing = Instant::now();
        let now = closing + timing.close / 3;
        let open = 1.0 - shown(closing, now, timing.close);
        let again = reopened(closing, now, Kind::Popup);
        assert!((shown(again, now, timing.open) - open).abs() < 1e-3);
        set_phoenix(false);
    }

    #[test]
    fn reduce_motion_shows_everything_at_once() {
        set_reduce_motion(true);
        for kind in [
            Kind::Popup,
            Kind::Screen,
            Kind::Pill,
            Kind::Wheel,
            Kind::Panel,
        ] {
            let timing = kind.timing();
            assert_eq!(
                (timing.open, timing.close),
                (Duration::ZERO, Duration::ZERO)
            );
        }
        set_reduce_motion(false);
        assert_eq!(Kind::Popup.timing().open, DURATION);
    }
}
