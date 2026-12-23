//! How things go with Phoenix animations on: a popup, a menu, the typing
//! line, the panel beside the chat and the picture viewed large ([`leaves`]),
//! one thing under the next in its place ([`swap`]), a card's placeholders
//! under what they stood for ([`super::come::Arrivals::melts`]); and a
//! tooltip popping as it opens ([`tip`]), which only the window's own
//! frames can time.
//!
//! What closes is gone from the view at once, so the keys and the pointer
//! are already with what's under it: only its last drawing is kept
//! ([`renderer::record`]), and [`host`], round the window's content, draws
//! it going over the few frames it takes, then lets go of it. Nothing is
//! recorded, and everything goes at once, where nothing comes in
//! ([`arrivals`]). While frames follow each other, as a list scrolls, a
//! drawing is taken only now and then ([`Turn`]).

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    time::{Duration, Instant},
};

use iced::{
    Element, Point, Rectangle, Transformation,
    advanced::{Renderer as _, Shell},
    mouse,
};

use super::{
    At, Hooks, Inner, Renderer, Stateless, Wrap,
    come::{about, along, arrivals},
    motion::{Kind, draw_time, next_frame, pivot, redraw},
};
use crate::renderer::{self, Recording, faded};

/// How long what fades out takes, what moves to its side as it does, and a
/// picture going back to its place.
const FADE: Duration = Duration::from_millis(110);
const SIDE: Duration = Duration::from_millis(150);
const BACK: Duration = Duration::from_millis(180);
/// How long what's under the next in its place takes to fade.
const SWAP: Duration = Duration::from_millis(140);
/// How long after it opened something's drawing is taken in every frame,
/// as it still comes in; how far apart they're taken then, and how long
/// after the last frame one passed over is made up for.
const FRESH: Duration = Duration::from_millis(400);
const APART: Duration = Duration::from_millis(100);
const STILL: Duration = Duration::from_millis(120);
/// How small a tooltip starts.
const TIP_FROM: f32 = 0.88;
/// How long after a press what it opens is still from there.
const PRESSED: Duration = Duration::from_secs(1);

/// How something goes, fading out as it does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Leave {
    /// Where it is.
    Fade,
    /// Down by this many pixels.
    Sink(f32),
    /// To its right by this many pixels, cut to its own bounds.
    Slide(f32),
    /// Back into this place, it opened from.
    Into(Rectangle),
}

impl Leave {
    fn length(self) -> Duration {
        match self {
            Leave::Fade | Leave::Sink(_) => FADE,
            Leave::Slide(_) => SIDE,
            Leave::Into(_) => BACK,
        }
    }
}

/// When a drawing kept for later is taken anew: it costs a copy of all
/// that's in it, so not in each frame of a list scrolling or a picture
/// playing, but always once they rest, and after a press, which may be
/// what closes it.
#[derive(Clone, Copy, Debug)]
struct Turn {
    began: Instant,
    taken: Instant,
    /// The next frame drawn takes it.
    due: bool,
}

impl Turn {
    /// First taken at `now`.
    fn new(now: Instant) -> Self {
        Self {
            began: now,
            taken: now,
            due: false,
        }
    }

    /// A frame at `now`: when to ask for another, for a drawing this one
    /// doesn't take. Anything still moving comes before that and puts it
    /// off, so it's one frame as all of it rests.
    fn frame(&mut self, now: Instant) -> Option<Instant> {
        self.due |= now < self.began + FRESH || now >= self.taken + APART;
        if self.due {
            self.taken = now;
            return None;
        }
        Some(now + STILL)
    }
}

/// Whether `event` is a press, which may close what's open.
fn presses(event: &iced::Event) -> bool {
    matches!(event, iced::Event::Mouse(mouse::Event::ButtonPressed(_)))
}

/// What may go: its last drawing, and whether the view still has it.
struct Slot {
    key: u64,
    how: Leave,
    bounds: Rectangle,
    last: Recording,
    turn: Turn,
    there: bool,
    /// Which was drawn before which, for them to go in that order.
    drawn: u64,
}

/// Something gone from the view and still drawn, since when.
struct Going {
    slot: Slot,
    since: Instant,
}

thread_local! {
    /// What's in the window and would be drawn going, by its place. One for
    /// each thread, as the window draws on one.
    static SLOTS: RefCell<HashMap<&'static str, HashMap<u64, Slot>>> =
        RefCell::new(HashMap::new());
    static GOING: RefCell<Vec<Going>> = const { RefCell::new(Vec::new()) };
    static DRAWN: Cell<u64> = const { Cell::new(0) };
    /// The window's frames, counted; whether the next is on its way
    /// whatever asks for it, and until when a tooltip pops.
    static FRAME: Cell<u64> = const { Cell::new(0) };
    static NEXT: Cell<bool> = const { Cell::new(false) };
    static TIPS: Cell<Option<Instant>> = const { Cell::new(None) };
    /// Where the picture last pressed is from where it was pressed.
    static PLACE: Cell<Option<(Rectangle, Instant)>> = const { Cell::new(None) };
}

/// `child`, drawn going as `how` says (as it was first there with this
/// `key`) once the view no longer has it: `place` and `which` name what it
/// is, one at a time in the window. Another in its place, by `key`, takes
/// it at once, and only fades later. One inside another goes with it.
pub fn leaves<'a, M: 'a>(
    child: impl Into<Element<'a, M>>,
    place: &'static str,
    which: u64,
    key: u64,
    how: Leave,
) -> Element<'a, M> {
    Wrap::new(
        child,
        Leaves {
            place,
            which,
            key,
            how,
            apart: false,
        },
    )
    .into()
}

/// As [`leaves`], for what goes its own way out of another that does.
pub fn leaves_apart<'a, M: 'a>(
    child: impl Into<Element<'a, M>>,
    place: &'static str,
    key: u64,
    how: Leave,
) -> Element<'a, M> {
    Wrap::new(
        child,
        Leaves {
            place,
            which: 0,
            key,
            how,
            apart: true,
        },
    )
    .into()
}

struct Leaves {
    place: &'static str,
    which: u64,
    key: u64,
    how: Leave,
    apart: bool,
}

impl Leaves {
    /// Keeps `last`, its drawing just now, the `drawn`th.
    fn keep(&self, last: Recording, bounds: Rectangle, drawn: u64) {
        SLOTS.with_borrow_mut(|slots| {
            let place = slots.entry(self.place).or_default();
            let (how, turn) = match place.get(&self.which) {
                Some(slot) if slot.key == self.key => {
                    let turn = Turn {
                        due: false,
                        ..slot.turn
                    };
                    (slot.how, turn)
                }
                Some(_) => (Leave::Fade, Turn::new(draw_time())),
                None => (self.how, Turn::new(draw_time())),
            };
            place.insert(
                self.which,
                Slot {
                    key: self.key,
                    how,
                    bounds,
                    last,
                    turn,
                    there: true,
                    drawn,
                },
            );
        });
    }

    /// Runs `with` on what's kept of it, if anything is.
    fn slot<T>(&self, with: impl FnOnce(&mut Slot) -> T) -> Option<T> {
        SLOTS.with_borrow_mut(|slots| {
            let place = slots.get_mut(self.place)?;
            place.get_mut(&self.which).map(with)
        })
    }

    /// Says the view still has it in the frame at `now`; when it asks for
    /// another ([`Turn::frame`]).
    fn stay(&self, now: Instant) -> Option<Instant> {
        self.slot(|slot| {
            slot.there = true;
            slot.turn.frame(now)
        })
        .flatten()
    }

    /// Whether the frame being drawn takes its drawing. One that goes
    /// apart always does, or it would be in the drawing of what it's in.
    fn takes(&self) -> bool {
        self.apart
            || self
                .slot(|slot| slot.key != self.key || slot.turn.due)
                .unwrap_or(true)
    }
}

impl<M> Hooks<M> for Leaves {
    type State = Stateless;

    fn update(
        &mut self,
        _state: &mut Stateless,
        event: &iced::Event,
        _at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        if let Some(now) = redraw(event) {
            if let Some(next) = self.stay(now).filter(|_| arrivals()) {
                shell.request_redraw_at(next);
            }
        } else if presses(event) {
            self.slot(|slot| slot.turn.due = true);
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
        // Without a host nothing would let go of it.
        if !arrivals() || FRAME.get() == 0 || !self.takes() {
            child(renderer);
            return;
        }
        let drawn = DRAWN.get() + 1;
        DRAWN.set(drawn);
        let last = renderer::record(self.apart, || child(renderer));
        self.keep(last, at.child, drawn);
    }
}

/// Lets go of every drawing kept, and of what's going: as the window closes
/// or App Lock shuts, and as an account is left. Nothing else would while
/// the content isn't drawn, and the first frame after would show them going
/// over the next account's window, or the one just unlocked.
pub fn forget() {
    SLOTS.with_borrow_mut(HashMap::clear);
    GOING.with_borrow_mut(Vec::clear);
    PLACE.set(None);
}

/// Before the view hears of a frame: nothing in it has said it's there.
fn ask() {
    SLOTS.with_borrow_mut(|slots| {
        for slot in slots.values_mut().flat_map(HashMap::values_mut) {
            slot.there = false;
        }
    });
}

/// After it did, at `now`: what said nothing starts going, and what has
/// gone is let go of. Whether anything is still going.
fn sweep(now: Instant) -> bool {
    let moves = arrivals();
    SLOTS.with_borrow_mut(|slots| {
        GOING.with_borrow_mut(|going| {
            for place in slots.values_mut() {
                for (_, slot) in place.extract_if(|_, slot| !slot.there || !moves) {
                    going.push(Going { slot, since: now });
                }
            }
            going.retain(|gone| moves && along(gone.since, now, gone.slot.how.length()) < 1.0);
            going.sort_by_key(|gone| gone.slot.drawn);
            !going.is_empty()
        })
    })
}

/// `from` moved and sized to be over `to`, `t` of the way there: as wide
/// or as high as it, whichever is larger, about its middle.
fn towards(from: Rectangle, to: Rectangle, t: f32) -> Transformation {
    let size = (to.width / from.width.max(1.0)).max(to.height / from.height.max(1.0));
    let scale = 1.0 + (size - 1.0) * t;
    let (start, end) = (from.center(), to.center());
    Transformation::translate(
        start.x + (end.x - start.x) * t,
        start.y + (end.y - start.y) * t,
    ) * Transformation::scale(scale)
        * Transformation::translate(-start.x, -start.y)
}

impl Going {
    fn draw(&self, renderer: &mut Renderer, now: Instant) {
        let slot = &self.slot;
        let t = along(self.since, now, slot.how.length());
        let gone = 1.0 - (1.0 - t) * (1.0 - t);
        let mut moved = |transformation, alpha| {
            renderer.with_transformation(transformation, |renderer| {
                renderer::replay(&slot.last, renderer, alpha);
            });
        };
        match slot.how {
            Leave::Fade => moved(Transformation::IDENTITY, 1.0 - gone),
            Leave::Sink(by) => moved(Transformation::translate(0.0, by * gone), 1.0 - gone),
            // Seen all the way there, it fades as it arrives.
            Leave::Into(place) => moved(towards(slot.bounds, place, gone), 1.0 - t * t),
            Leave::Slide(by) => renderer.with_layer(slot.bounds, |renderer| {
                let transformation = Transformation::translate(by * gone, 0.0);
                renderer.with_transformation(transformation, |renderer| {
                    renderer::replay(&slot.last, renderer, 1.0 - gone);
                });
            }),
        }
    }
}

/// The window's content, what has just gone from it drawn going over it.
/// `bare` leaves that out: the window taken for the glass under its menus.
pub fn host<'a, M: 'a>(content: impl Into<Element<'a, M>>, bare: bool) -> Element<'a, M> {
    Wrap::new(content, Host { bare }).into()
}

struct Host {
    bare: bool,
}

/// Whether something was laid out anew since the last frame, a tooltip
/// opened maybe; and whether the frame now is only there for that.
#[derive(Default)]
struct HostState {
    laid: bool,
    asked: bool,
}

impl HostState {
    /// At a frame, `laid` anew by it or not: whether another is asked for,
    /// so what opened can move. Not for one asked for so itself, or a
    /// window that lays itself out at each frame would never rest.
    fn asks(&mut self, laid: bool) -> bool {
        let asks = std::mem::take(&mut self.laid) || (laid && !self.asked);
        self.asked = asks;
        asks
    }
}

impl<M> Hooks<M> for Host {
    type State = HostState;

    fn update(
        &mut self,
        state: &mut HostState,
        event: &iced::Event,
        _at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        let now = redraw(event);
        if now.is_some() {
            ask();
        }
        child.update(shell);
        let laid = shell.is_layout_invalid();
        let Some(now) = now else {
            state.laid |= laid && tips();
            return;
        };
        let next = state.asks(laid && tips());
        NEXT.set(next);
        let popping = TIPS.get().is_some_and(|until| now < until);
        if !popping {
            TIPS.set(None);
        }
        if sweep(now) || next || popping {
            next_frame(shell, event);
        }
    }

    fn draw(
        &self,
        _state: &HostState,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        FRAME.set(FRAME.get() + 1);
        child(renderer);
        if self.bare {
            return;
        }
        let now = draw_time();
        GOING.with_borrow(|going| {
            for gone in going {
                // Over all the content's own layers.
                renderer.with_layer(at.bounds, |renderer| gone.draw(renderer, now));
            }
        });
    }
}

/// `child`, with the one before in its place, by `key`, fading out under
/// it when another comes.
pub fn swap<'a, M: 'a>(child: impl Into<Element<'a, M>>, key: u64) -> Element<'a, M> {
    Wrap::new(child, Swap { key }).into()
}

struct Swap {
    key: u64,
}

/// Which one it is, its last drawing, and the one before since when.
#[derive(Default)]
struct SwapState {
    key: Option<u64>,
    last: RefCell<Option<Recording>>,
    /// When `last` is taken anew, none before the first.
    turn: Cell<Option<Turn>>,
    before: Option<(Recording, Instant)>,
}

impl SwapState {
    /// Takes in which one it is at `now`: whether the one before still
    /// goes.
    fn take(&mut self, key: u64, now: Instant) -> bool {
        if self.key != Some(key) {
            self.key = Some(key);
            self.turn.set(None);
            let last = self.last.take().filter(|_| arrivals());
            self.before = last.map(|last| (last, now));
        }
        if self
            .before
            .as_ref()
            .is_some_and(|(_, since)| along(*since, now, SWAP) >= 1.0)
        {
            self.before = None;
        }
        self.before.is_some()
    }
}

impl<M> Hooks<M> for Swap {
    type State = SwapState;

    fn update(
        &mut self,
        state: &mut SwapState,
        event: &iced::Event,
        _at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        let mut turn = state.turn.get();
        if let Some(now) = redraw(event) {
            if state.take(self.key, now) {
                next_frame(shell, event);
            }
            // None for another in its place: its first frame is taken.
            turn = state.turn.get();
            if let Some(next) = turn.as_mut().and_then(|turn| turn.frame(now)) {
                shell.request_redraw_at(next);
            }
        } else if presses(event)
            && let Some(turn) = &mut turn
        {
            turn.due = true;
        }
        state.turn.set(turn);
        child.update(shell);
    }

    fn draw(
        &self,
        state: &SwapState,
        renderer: &mut Renderer,
        _at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        if let Some((before, since)) = &state.before {
            renderer::replay(before, renderer, left(*since, draw_time()));
        }
        if !arrivals() {
            state.last.replace(None);
            state.turn.set(None);
            child(renderer);
            return;
        }
        let turn = state.turn.get();
        if turn.is_some_and(|turn| !turn.due) {
            child(renderer);
            return;
        }
        let last = renderer::record(false, || child(renderer));
        state.last.replace(Some(last));
        let turn = turn.unwrap_or_else(|| Turn::new(draw_time()));
        state.turn.set(Some(Turn { due: false, ..turn }));
    }
}

/// How much of what goes under the next since `since` still shows at
/// `now`.
pub(super) fn left(since: Instant, now: Instant) -> f32 {
    let t = along(since, now, SWAP);
    (1.0 - t) * (1.0 - t)
}

/// `picture`, which a press may open large: where it is then is where the
/// large one goes back to ([`pressed_place`]).
pub fn place<'a, M: 'a>(picture: impl Into<Element<'a, M>>) -> Element<'a, M> {
    Wrap::new(picture, Place).into()
}

struct Place;

impl<M> Hooks<M> for Place {
    type State = Stateless;

    fn update(
        &mut self,
        _state: &mut Stateless,
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        if let iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) = event
            && let Some(pressed) = at.cursor.position_over(at.bounds)
        {
            // From the press, as a list tells its rows the pointer in its
            // own places, scrolled.
            let from = Rectangle {
                x: at.bounds.x - pressed.x,
                y: at.bounds.y - pressed.y,
                ..at.bounds
            };
            PLACE.set(Some((from, Instant::now())));
        }
        child.update(shell);
    }
}

/// Where the picture just pressed at `pressed` in the window is; none for a
/// press on none, or one a while ago.
pub fn pressed_place(pressed: Point) -> Option<Rectangle> {
    let (from, when) = PLACE.get()?;
    (when.elapsed() < PRESSED).then_some(Rectangle {
        x: from.x + pressed.x,
        y: from.y + pressed.y,
        ..from
    })
}

/// Whether tooltips pop: with menus moving, where things come in.
fn tips() -> bool {
    arrivals() && !Kind::Menu.timing().open.is_zero()
}

/// A tooltip's `content`, popping out of what it's for as it opens. A
/// tooltip tells what's in it of no event, so it knows it opened from the
/// frames it wasn't drawn in, and [`host`] asks for its next ones.
pub fn tip<'a, M: 'a>(content: impl Into<Element<'a, M>>) -> Element<'a, M> {
    Wrap::new(content, Tip).into()
}

struct Tip;

/// The frame it was last drawn in, and since when it pops.
#[derive(Default)]
struct TipState {
    frame: Cell<u64>,
    since: Cell<Option<Instant>>,
}

impl TipState {
    /// How far open it is, drawn in frame `frame` at `now`: all the way
    /// unless the `next` frame is sure to come.
    fn open(&self, frame: u64, next: bool, now: Instant) -> f32 {
        if frame.saturating_sub(self.frame.replace(frame)) > 1 {
            self.since.set((next && tips()).then_some(now));
        }
        let Some(since) = self.since.get() else {
            return 1.0;
        };
        let length = Kind::Menu.timing().open;
        if length.is_zero() || along(since, now, length) >= 1.0 {
            self.since.set(None);
            return 1.0;
        }
        TIPS.set(Some(since + length));
        along(since, now, length)
    }
}

impl<M> Hooks<M> for Tip {
    type State = TipState;

    fn draw(
        &self,
        state: &TipState,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        let t = state.open(FRAME.get(), NEXT.get(), draw_time());
        if t >= 1.0 {
            child(renderer);
            return;
        }
        let shown = 1.0 - (1.0 - t) * (1.0 - t);
        // Its nearest point to the pointer, which is on what it's for.
        let from = pivot(at.child, at.cursor.position());
        let scale = TIP_FROM + (1.0 - TIP_FROM) * shown;
        let grown = about(Rectangle::new(from, iced::Size::ZERO), scale);
        faded(0.3 + 0.7 * shown, || {
            renderer.with_transformation(grown, |renderer| child(renderer));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::motion::{set_menus, set_phoenix, set_reduce_motion};

    fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    fn drawing() -> Recording {
        renderer::record(false, || {})
    }

    fn popup(key: u64, how: Leave) -> Leaves {
        Leaves {
            place: "popup",
            which: 1,
            key,
            how,
            apart: false,
        }
    }

    fn going() -> Vec<(u64, Leave)> {
        GOING.with_borrow(|going| {
            going
                .iter()
                .map(|gone| (gone.slot.key, gone.slot.how))
                .collect()
        })
    }

    #[test]
    fn what_the_view_no_longer_has_goes_for_a_moment_and_is_let_go_of() {
        set_phoenix(true);
        let bounds = Rectangle::with_size(iced::Size::new(100.0, 50.0));
        let start = Instant::now();
        let shown = popup(1, Leave::Sink(6.0));
        shown.keep(drawing(), bounds, 1);
        ask();
        shown.stay(start);
        assert!(!sweep(start), "still there");
        ask();
        assert!(sweep(start), "the view has it no more");
        assert_eq!(going(), [(1, Leave::Sink(6.0))]);
        assert!(sweep(start + ms(60)));
        assert!(!sweep(start + FADE), "gone, and asks for no frame");
        assert!(going().is_empty());
        // Another in its place takes it at once, and only fades later.
        shown.keep(drawing(), bounds, 2);
        popup(2, Leave::Sink(6.0)).keep(drawing(), bounds, 3);
        assert!(going().is_empty());
        ask();
        assert!(sweep(start));
        assert_eq!(going(), [(2, Leave::Fade)]);
        // Reduce motion on: what goes is gone.
        shown.keep(drawing(), bounds, 4);
        set_reduce_motion(true);
        ask();
        assert!(!sweep(start));
        assert!(going().is_empty() && SLOTS.with_borrow(|slots| slots["popup"].is_empty()));
        set_reduce_motion(false);
    }

    /// Locked, closed or on another account, nothing drawn before is kept,
    /// and none of it goes over what's drawn next.
    #[test]
    fn forgotten_drawings_never_go_over_what_comes_next() {
        set_phoenix(true);
        let bounds = Rectangle::with_size(iced::Size::new(100.0, 50.0));
        let start = Instant::now();
        let shown = popup(1, Leave::Fade);
        shown.keep(drawing(), bounds, 1);
        ask();
        assert!(sweep(start), "one is going");
        shown.keep(drawing(), bounds, 2);
        forget();
        assert!(going().is_empty());
        ask();
        assert!(!sweep(start), "the other never starts");
        assert!(shown.takes(), "there again, it's drawn anew");
    }

    #[test]
    fn a_drawing_is_taken_now_and_then_while_it_moves_and_once_as_it_rests() {
        let start = Instant::now();
        let mut turn = Turn::new(start);
        // The frame at `now`, drawn: whether it took one, and what it asks.
        let mut frame = |now: u64| {
            let next = turn.frame(start + ms(now));
            (std::mem::take(&mut turn.due), next)
        };
        assert_eq!(frame(16), (true, None), "each as it comes in");
        assert_eq!(frame(390), (true, None));
        // A second of scrolling at 125 frames a second.
        let taken = (0..125).filter(|at| frame(1000 + at * 8).0).count();
        assert!((8..=11).contains(&taken), "a few a second: {taken}");
        // Its last frame, passed over, has one more after it; that one asks
        // for none, and frames far apart never do.
        let (took, next) = frame(2008);
        assert_eq!((took, next), (false, Some(start + ms(2008) + STILL)));
        assert_eq!(frame(2128), (true, None), "at rest");
        assert_eq!(frame(2628), (true, None), "a caret's blink");
    }

    #[test]
    fn a_press_has_the_next_frame_taken_and_another_in_its_place_too() {
        let bounds = Rectangle::with_size(iced::Size::new(100.0, 50.0));
        let start = Instant::now();
        let shown = popup(7, Leave::Fade);
        assert!(shown.takes(), "its first");
        shown.keep(drawing(), bounds, 1);
        assert_eq!(shown.stay(start + ms(500)), None);
        shown.keep(drawing(), bounds, 2);
        assert!(shown.stay(start + ms(510)).is_some() && !shown.takes());
        shown.slot(|slot| slot.turn.due = true);
        assert_eq!(shown.stay(start + ms(520)), None);
        assert!(shown.takes());
        shown.keep(drawing(), bounds, 3);
        assert!(!shown.takes());
        assert!(popup(8, Leave::Fade).takes());
        SLOTS.with_borrow_mut(HashMap::clear);
    }

    #[test]
    fn the_one_before_goes_under_the_next() {
        set_phoenix(true);
        let start = Instant::now();
        let mut state = SwapState::default();
        assert!(!state.take(1, start), "the first has none before");
        state.last.replace(Some(drawing()));
        assert!(!state.take(1, start));
        assert!(state.take(2, start));
        assert!(!state.take(2, start + SWAP));
        assert!(left(start, start) > left(start, start + ms(70)));
        assert_eq!(left(start, start + SWAP), 0.0);
    }

    #[test]
    fn a_picture_goes_back_over_its_place() {
        let large = Rectangle::new(Point::new(100.0, 100.0), iced::Size::new(400.0, 200.0));
        let small = Rectangle::new(Point::new(10.0, 20.0), iced::Size::new(80.0, 40.0));
        assert_eq!(large * towards(large, small, 0.0), large);
        let back = large * towards(large, small, 1.0);
        assert!((back.x - small.x).abs() < 0.01 && (back.width - small.width).abs() < 0.01);
    }

    #[test]
    fn a_tooltip_pops_as_it_opens_and_never_waits_for_a_frame_that_may_not_come() {
        set_phoenix(true);
        set_menus(true);
        let start = Instant::now();
        let length = Kind::Menu.timing().open;
        let tip = TipState::default();
        assert_eq!(tip.open(5, false, start), 1.0, "no frame to follow");
        assert_eq!(tip.open(6, true, start), 1.0, "still open");
        assert!(tip.open(9, true, start) < 1.0, "opened again");
        assert_eq!(TIPS.get(), Some(start + length));
        assert_eq!(tip.open(10, false, start + length), 1.0);
        set_menus(false);
        assert_eq!(tip.open(20, true, start), 1.0, "at once with menus still");
        // A frame asked for so asks for no other.
        let mut host = HostState::default();
        assert!(host.asks(true));
        assert!(!host.asks(true));
        host.laid = true;
        assert!(host.asks(false));
        assert!(!host.asks(false));
    }
}
