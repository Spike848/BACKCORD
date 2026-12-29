//! How things go: a popup, a dialog, a menu, a picker ([`shuts`]) and a
//! dropdown's list ([`Popout`]), each the way its [`Kind`] came in; with
//! Phoenix animations on the typing line, the panel beside the chat and the
//! picture viewed large ([`leaves`]), one thing under the next in its place
//! ([`swap`]), a card's placeholders under what they stood for
//! ([`super::come::Arrivals::melts`]); and a tooltip popping as it opens
//! ([`tip`]), which only the window's own frames can time.
//!
//! What closes is gone from the view at once, so the keys and the pointer
//! are already with what's under it: only its last drawing is kept
//! ([`renderer::record`]), and [`host`], round the window's content, draws
//! it going over the few frames it takes, then lets go of it; what was over
//! the title bar too, or in iced's overlay layer, [`host_over`] draws, round
//! all of the window. Opened again, what's still going is dropped: nothing
//! waits for it. Nothing is recorded, and everything goes at once, where it
//! takes no time ([`Leave::length`]), as with Reduce Motion. While frames
//! follow each other, as a list scrolls, a drawing is taken only now and
//! then ([`Turn`]).

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    time::{Duration, Instant},
};

use iced::{
    Element, Point, Rectangle, Transformation,
    advanced::{Renderer as _, Shell},
    mouse,
};

use super::{
    At, Hooks, Inner, Renderer, Stateless, Wrap,
    come::{self, about, along, arrivals},
    motion::{Kind, draw_time, lasts, next_frame, pivot, redraw},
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
    /// As a popup of this kind opened, the other way: its card
    /// ([`renderer::card`]) back to the size it came from, the dim round it
    /// staying where it is.
    Shut(Kind),
}

impl Leave {
    /// How long it takes; none for what goes at once.
    fn length(self) -> Duration {
        // Held still by a test that looks at one frame.
        if !come::on() {
            return Duration::ZERO;
        }
        match self {
            Leave::Shut(kind) => kind.timing().close,
            _ if !arrivals() => Duration::ZERO,
            Leave::Fade | Leave::Sink(_) => lasts(FADE),
            Leave::Slide(_) => lasts(SIDE),
            Leave::Into(_) => lasts(BACK),
        }
    }

    fn moves(self) -> bool {
        !self.length().is_zero()
    }
}

/// When a drawing kept for later is taken anew: it costs a copy of all
/// that's in it, so not in each frame of a list scrolling or a picture
/// playing, but always once they rest, and after a press, which may be
/// what closes it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Turn {
    began: Instant,
    taken: Instant,
    /// The next frame drawn takes it.
    pub(super) due: bool,
}

impl Turn {
    /// First taken at `now`.
    pub(super) fn new(now: Instant) -> Self {
        Self {
            began: now,
            taken: now,
            due: false,
        }
    }

    /// A frame at `now`: when to ask for another, for a drawing this one
    /// doesn't take. Anything still moving comes before that and puts it
    /// off, so it's one frame as all of it rests.
    pub(super) fn frame(&mut self, now: Instant) -> Option<Instant> {
        self.due |= now < self.began + lasts(FRESH) || now >= self.taken + APART;
        if self.due {
            self.taken = now;
            return None;
        }
        Some(now + STILL)
    }
}

/// Whether `event` is a press, which may close what's open.
pub(super) fn presses(event: &iced::Event) -> bool {
    matches!(event, iced::Event::Mouse(mouse::Event::ButtonPressed(_)))
}

/// What may go: its last drawing, and whether the view has said since the
/// last [`sweep`] that it's still there.
struct Slot {
    key: u64,
    how: Leave,
    bounds: Rectangle,
    last: Recording,
    turn: Turn,
    there: bool,
    /// [`host_over`] draws it going, rather than [`host`].
    over: bool,
    /// What it's drawn in and is in the drawing of, by its place: that one
    /// gone too, it takes this one with it.
    within: Option<(&'static str, u64)>,
    /// Which was drawn before which, for them to go in that order.
    drawn: u64,
}

/// Something gone from the view and still drawn, since when.
struct Going {
    place: &'static str,
    which: u64,
    slot: Slot,
    since: Instant,
}

/// What [`apart`] keeps of a window of its own, as the thread keeps the main
/// window's: what may go from it, what's going, and its frames. Freed with
/// the window.
#[derive(Default)]
struct World {
    slots: HashMap<&'static str, HashMap<u64, Slot>>,
    going: Vec<Going>,
    frame: u64,
    next: bool,
    tips: Option<Instant>,
}

impl World {
    /// Changes places with what the thread keeps.
    fn trade(&mut self) {
        SLOTS.with_borrow_mut(|slots| std::mem::swap(slots, &mut self.slots));
        GOING.with_borrow_mut(|going| std::mem::swap(going, &mut self.going));
        self.frame = FRAME.replace(self.frame);
        self.next = NEXT.replace(self.next);
        self.tips = TIPS.replace(self.tips);
    }
}

/// A window beside the main one with frames of its own to follow
/// ([`apart`]): kept by whoever opened it, for as long as it's open.
#[derive(Clone, Default)]
pub struct Own(Rc<RefCell<World>>);

impl Own {
    /// Runs `with` with this window's drawings and frames in place of the
    /// main one's.
    fn within<T>(&self, with: impl FnOnce() -> T) -> T {
        self.0.borrow_mut().trade();
        let made = with();
        self.0.borrow_mut().trade();
        made
    }

    /// Makes a view of this window's with `with`: its tooltips follow its
    /// frames, and no panel in it shows the main window's glass
    /// ([`super::frost`]).
    pub fn build<T>(&self, with: impl FnOnce() -> T) -> T {
        let outer = BUILDING.replace(Some(self.clone()));
        let made = with();
        BUILDING.set(outer);
        made
    }
}

/// Whether the view being made is a window's of its own ([`Own::build`]).
pub(super) fn building() -> bool {
    BUILDING.with_borrow(Option::is_some)
}

/// All of a window beside the main one, [`host`] in it: what goes from it is
/// drawn going there, and never by the main window's frames, nor the other
/// way round.
pub fn apart<'a, M: 'a>(window: impl Into<Element<'a, M>>, own: &Own) -> Element<'a, M> {
    Wrap::new(window, Apart { own: own.clone() }).into()
}

struct Apart {
    own: Own,
}

impl<M> Hooks<M> for Apart {
    type State = Stateless;

    fn update(
        &mut self,
        _state: &mut Stateless,
        _event: &iced::Event,
        _at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        self.own.within(|| child.update(shell));
    }

    fn draw(
        &self,
        _state: &Stateless,
        renderer: &mut Renderer,
        _at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        self.own.within(|| child(renderer));
    }
}

thread_local! {
    /// The window beside the main one whose view is being made.
    static BUILDING: RefCell<Option<Own>> = const { RefCell::new(None) };
    /// What's in the window and would be drawn going, by its place. One for
    /// each thread, as the window draws on one.
    static SLOTS: RefCell<HashMap<&'static str, HashMap<u64, Slot>>> =
        RefCell::new(HashMap::new());
    static GOING: RefCell<Vec<Going>> = const { RefCell::new(Vec::new()) };
    static DRAWN: Cell<u64> = const { Cell::new(0) };
    /// The one being drawn, for what's in it ([`Slot::within`]).
    static WITHIN: Cell<Option<(&'static str, u64)>> = const { Cell::new(None) };
    /// The window's frames, counted; whether the next is on its way
    /// whatever asks for it, and until when a tooltip pops.
    static FRAME: Cell<u64> = const { Cell::new(0) };
    static NEXT: Cell<bool> = const { Cell::new(false) };
    static TIPS: Cell<Option<Instant>> = const { Cell::new(None) };
    /// Whether what's being updated is in the window [`host_over`] is round:
    /// others have their own frames, which its sweep doesn't follow.
    static HOSTED: Cell<bool> = const { Cell::new(false) };
    /// Whether what's being drawn is in something closing by itself
    /// ([`closing`]).
    static CLOSING: Cell<bool> = const { Cell::new(false) };
    /// How many [`Popout`]s there have been.
    static POPOUTS: Cell<u64> = const { Cell::new(0) };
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
            over: false,
        },
    )
    .into()
}

/// A popup in `child`, which closes the way a `kind` opens
/// ([`Leave::Shut`]): `place` and `which` name it, one at a time in the
/// window.
pub fn shuts<'a, M: 'a>(
    child: impl Into<Element<'a, M>>,
    place: &'static str,
    which: u64,
    kind: Kind,
) -> Element<'a, M> {
    leaves(child, place, which, 0, Leave::Shut(kind))
}

/// As [`shuts`], for one over the window's content and its title bar, whose
/// [`host_over`] draws it going.
pub fn shuts_over<'a, M: 'a>(
    child: impl Into<Element<'a, M>>,
    place: &'static str,
    which: u64,
    kind: Kind,
) -> Element<'a, M> {
    Wrap::new(
        child,
        Leaves {
            place,
            which,
            key: 0,
            how: Leave::Shut(kind),
            apart: false,
            over: true,
        },
    )
    .into()
}

/// How far open what was last there as `which` in `place` still looks at
/// `now`, from 1 to 0, for one opened again to go on from.
pub fn still_open(place: &'static str, which: u64, now: Instant) -> f32 {
    GOING.with_borrow(|going| {
        going
            .iter()
            .find(|gone| gone.place == place && gone.which == which)
            .map_or(0.0, |gone| 1.0 - gone.gone(now))
    })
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
            over: false,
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
    over: bool,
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
                Some(_) if !matches!(self.how, Leave::Shut(_)) => {
                    (Leave::Fade, Turn::new(draw_time()))
                }
                _ => (self.how, Turn::new(draw_time())),
            };
            place.insert(
                self.which,
                Slot {
                    key: self.key,
                    how,
                    bounds,
                    last,
                    turn,
                    // Said at each frame, as the view hears of it.
                    there: false,
                    over: self.over,
                    within: WITHIN.get().filter(|_| !self.apart),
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
    /// another ([`Turn::frame`]). A popup opened again isn't drawn going
    /// over itself.
    fn stay(&self, now: Instant) -> Option<Instant> {
        if matches!(self.how, Leave::Shut(_)) {
            GOING.with_borrow_mut(|going| {
                going.retain(|gone| (gone.place, gone.which) != (self.place, self.which));
            });
        }
        self.slot(|slot| {
            slot.there = true;
            slot.turn.frame(now)
        })
        .flatten()
    }

    /// Lets go of its drawing, kept or already going.
    fn drop_kept(&self) {
        SLOTS.with_borrow_mut(|slots| {
            if let Some(place) = slots.get_mut(self.place) {
                place.remove(&self.which);
            }
        });
        GOING.with_borrow_mut(|going| {
            going.retain(|gone| (gone.place, gone.which) != (self.place, self.which));
        });
    }

    /// Whether the frame being drawn takes its drawing. One that goes
    /// apart always does, or it would be in the drawing of what it's in.
    fn takes(&self) -> bool {
        self.apart
            || self
                .slot(|slot| slot.key != self.key || slot.turn.due)
                .unwrap_or(true)
    }

    /// Hears of an event, before what's in it does.
    fn hear<M>(&self, event: &iced::Event, shell: &mut Shell<'_, M>) {
        if let Some(now) = redraw(event) {
            if let Some(next) = self.stay(now).filter(|_| self.how.moves()) {
                shell.request_redraw_at(next);
            }
        } else if presses(event) {
            self.slot(|slot| slot.turn.due = true);
        }
    }

    /// Draws `child`, in `bounds`, keeping its drawing when it's due.
    fn show(
        &self,
        renderer: &mut Renderer,
        bounds: Rectangle,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        // It goes with what it's in, and never by itself: that one passes it
        // no frame, so the sweep before this took it for gone, and would
        // again at each.
        if CLOSING.get() {
            self.drop_kept();
            child(renderer);
            return;
        }
        // Without a host nothing would let go of it.
        if !self.how.moves() || FRAME.get() == 0 {
            child(renderer);
            return;
        }
        let within = WITHIN.replace(Some((self.place, self.which)));
        if !self.takes() {
            child(renderer);
            WITHIN.set(within);
            return;
        }
        let drawn = DRAWN.get() + 1;
        DRAWN.set(drawn);
        let last = renderer::record(self.apart, || child(renderer));
        WITHIN.set(within);
        self.keep(last, bounds, drawn);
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
        self.hear(event, shell);
        child.update(shell);
    }

    fn draw(
        &self,
        _state: &Stateless,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        self.show(renderer, at.child, child);
    }
}

/// The [`Popout`]s' place.
const POPOUT: &str = "popout";

/// What a [`crate::popover::Popover`] keeps for what opens from it to be
/// drawn going: iced draws that in its overlay layer, out of the content's
/// reach and gone with the widget's own frame, so the popover itself says it
/// opened, and hears and draws through this.
pub(crate) struct Popout {
    which: u64,
    /// It's in the window [`host_over`] is round; in another it goes at
    /// once.
    hosted: Cell<bool>,
    /// The finger that went down on what's open, or outside it.
    pub(crate) finger: Cell<super::near::Finger>,
}

impl Default for Popout {
    fn default() -> Self {
        let which = POPOUTS.get() + 1;
        POPOUTS.set(which);
        Self {
            which,
            hosted: Cell::new(false),
            finger: Cell::default(),
        }
    }
}

impl Popout {
    fn leaves(&self) -> Leaves {
        Leaves {
            place: POPOUT,
            which: self.which,
            key: 0,
            how: Leave::Shut(Kind::Menu),
            apart: false,
            over: true,
        }
    }

    /// The widget it opens from hears of an event, in its own window.
    pub(crate) fn find_window(&self) {
        self.hosted.set(HOSTED.get());
    }

    /// What's open hears of an event.
    pub(crate) fn hear<M>(&self, event: &iced::Event, shell: &mut Shell<'_, M>) {
        if self.hosted.get() {
            self.leaves().hear(event, shell);
        }
    }

    /// Draws what's open, `child`, in `bounds` of the window.
    pub(crate) fn show(
        &self,
        renderer: &mut Renderer,
        bounds: Rectangle,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        if self.hosted.get() {
            self.leaves().show(renderer, bounds, child);
        } else {
            child(renderer);
        }
    }
}

/// Draws what `draw` does, something closing by itself
/// ([`super::motion::leave`]) that passes what's in it no event: nothing in
/// it is recorded, or drawn going too.
pub(super) fn closing(draw: impl FnOnce()) {
    let outer = CLOSING.replace(true);
    draw();
    CLOSING.set(outer);
}

/// Lets go of every drawing kept, and of what's going: as the window closes
/// or App Lock shuts, and as an account is left. Nothing else would while
/// the content isn't drawn, and the first frame after would show them going
/// over the next account's window, or the one just unlocked.
pub fn forget() {
    SLOTS.with_borrow_mut(HashMap::clear);
    GOING.with_borrow_mut(Vec::clear);
    PLACE.set(None);
    super::hold::forget();
}

/// The frames of the window drawn so far, counted by [`host`]: none where
/// there's no host.
pub(super) fn frames() -> u64 {
    FRAME.get()
}

/// After the view heard of the frame at `now`: what said nothing since the
/// last starts going, and what has gone is let go of. Whether anything is
/// still going. What's over the content hears of a frame before it does, so
/// what they said counts until here rather than from the content's start.
fn sweep(now: Instant) -> bool {
    SLOTS.with_borrow_mut(|slots| {
        GOING.with_borrow_mut(|going| {
            let before = going.len();
            for (&place, slots) in slots.iter_mut() {
                let gone = slots.extract_if(|_, slot| {
                    let there = std::mem::take(&mut slot.there);
                    !there || !slot.how.moves()
                });
                going.extend(gone.map(|(which, slot)| Going {
                    place,
                    which,
                    slot,
                    since: now,
                }));
            }
            // One in another that goes as well is in that one's drawing.
            let now_gone: Vec<_> = going[before..]
                .iter()
                .map(|gone| (gone.place, gone.which))
                .collect();
            going.retain(|gone| {
                let taken = gone.since == now
                    && gone
                        .slot
                        .within
                        .is_some_and(|within| now_gone.contains(&within));
                !taken && gone.slot.how.moves() && gone.along(now) < 1.0
            });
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
    /// How far through its time it is at `now`, from 0 to 1.
    fn along(&self, now: Instant) -> f32 {
        let length = self.slot.how.length();
        if length.is_zero() {
            return 1.0;
        }
        along(self.since, now, length)
    }

    /// How much of it is gone at `now`, eased out.
    fn gone(&self, now: Instant) -> f32 {
        let left = 1.0 - self.along(now);
        1.0 - left * left
    }

    fn draw(&self, renderer: &mut Renderer, now: Instant) {
        let slot = &self.slot;
        let t = self.along(now);
        let gone = self.gone(now);
        let mut moved = |transformation, alpha| {
            renderer.with_transformation(transformation, |renderer| {
                renderer::replay(&slot.last, renderer, alpha);
            });
        };
        match slot.how {
            Leave::Shut(kind) => {
                let size = 1.0 - (1.0 - kind.timing().from) * gone;
                renderer::replay_shut(&slot.last, renderer, 1.0 - gone, size);
            }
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
        draw_going(renderer, at.bounds, false);
    }
}

/// Draws what's going, that [`host_over`] does (`over`) or [`host`], over
/// all the layers of what's `within` those bounds.
fn draw_going(renderer: &mut Renderer, within: Rectangle, over: bool) {
    let now = draw_time();
    GOING.with_borrow(|going| {
        for gone in going.iter().filter(|gone| gone.slot.over == over) {
            // iced cuts what's in its overlay layer to its own bounds.
            let bounds = if gone.place == POPOUT {
                gone.slot.bounds
            } else {
                within
            };
            renderer.with_layer(bounds, |renderer| gone.draw(renderer, now));
        }
    });
}

/// All of the window, its title bar and what's over it too, drawing going
/// what [`shuts_over`] and dropdowns' lists were; [`host`] is in it, and
/// sees to the frames. `bare` as [`host`]'s.
pub fn host_over<'a, M: 'a>(window: impl Into<Element<'a, M>>, bare: bool) -> Element<'a, M> {
    Wrap::new(window, HostOver { bare }).into()
}

struct HostOver {
    bare: bool,
}

impl<M> Hooks<M> for HostOver {
    type State = Stateless;

    fn update(
        &mut self,
        _state: &mut Stateless,
        _event: &iced::Event,
        _at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        let outer = HOSTED.replace(true);
        child.update(shell);
        HOSTED.set(outer);
    }

    fn draw(
        &self,
        _state: &Stateless,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        child(renderer);
        if !self.bare {
            draw_going(renderer, at.bounds, true);
        }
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
            .is_some_and(|(_, since)| along(*since, now, lasts(SWAP)) >= 1.0)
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
    let t = along(since, now, lasts(SWAP));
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
    let own = BUILDING.with_borrow(Clone::clone);
    Wrap::new(content, Tip { own }).into()
}

/// `own`: the window it's in, but for the main one. iced draws it in its
/// overlay layer, out of [`apart`]'s reach.
struct Tip {
    own: Option<Own>,
}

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
        let open = || state.open(FRAME.get(), NEXT.get(), draw_time());
        let t = match &self.own {
            Some(own) => own.within(open),
            None => open(),
        };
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
            over: false,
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
        shown.stay(start);
        assert!(!sweep(start), "still there");
        assert!(sweep(start), "the view has it no more");
        assert_eq!(going(), [(1, Leave::Sink(6.0))]);
        assert!(sweep(start + ms(60)));
        assert!(!sweep(start + FADE), "gone, and asks for no frame");
        assert!(going().is_empty());
        // Another in its place takes it at once, and only fades later.
        shown.keep(drawing(), bounds, 2);
        popup(2, Leave::Sink(6.0)).keep(drawing(), bounds, 3);
        assert!(going().is_empty());
        assert!(sweep(start));
        assert_eq!(going(), [(2, Leave::Fade)]);
        // Reduce motion on: what goes is gone.
        shown.keep(drawing(), bounds, 4);
        set_reduce_motion(true);
        assert!(!sweep(start));
        assert!(going().is_empty() && SLOTS.with_borrow(|slots| slots["popup"].is_empty()));
        set_reduce_motion(false);
    }

    /// What goes from a window beside the main one is drawn by its own
    /// frames alone, and what goes from the main one never in it.
    #[test]
    fn a_window_beside_keeps_what_goes_from_it_to_itself() {
        set_phoenix(true);
        let bounds = Rectangle::with_size(iced::Size::new(100.0, 50.0));
        let start = Instant::now();
        let own = Own::default();
        own.within(|| {
            popup(1, Leave::Fade).keep(drawing(), bounds, 1);
            assert!(sweep(start));
            assert_eq!(going(), [(1, Leave::Fade)]);
        });
        assert!(
            going().is_empty() && !sweep(start),
            "none of the main one's"
        );
        popup(2, Leave::Fade).keep(drawing(), bounds, 1);
        assert!(sweep(start));
        own.within(|| assert_eq!(going(), [(1, Leave::Fade)]));
        assert_eq!(going(), [(2, Leave::Fade)]);
        forget();
        assert!(!building() && own.build(building) && !building());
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
        assert!(sweep(start), "one is going");
        shown.keep(drawing(), bounds, 2);
        forget();
        assert!(going().is_empty());
        assert!(!sweep(start), "the other never starts");
        assert!(shown.takes(), "there again, it's drawn anew");
    }

    /// A popup goes with Phoenix animations off too, over its own closing
    /// time, and opened again as it goes it goes on from there, alone.
    #[test]
    fn a_popup_shuts_as_it_opened_and_never_goes_over_itself() {
        let bounds = Rectangle::with_size(iced::Size::new(100.0, 50.0));
        let start = Instant::now();
        let shut = Leave::Shut(Kind::Popup);
        let length = Kind::Popup.timing().close;
        assert!(!Leave::Fade.moves() && shut.moves());
        let shown = popup(0, shut);
        shown.keep(drawing(), bounds, 1);
        shown.stay(start);
        assert!(!sweep(start), "still there");
        assert_eq!(still_open("popup", 1, start), 0.0, "nothing going");
        assert!(sweep(start), "the view has it no more");
        assert_eq!(still_open("popup", 1, start), 1.0);
        let half = still_open("popup", 1, start + length / 2);
        assert!((half - 0.25).abs() < 1e-3, "eased out: {half}");
        shown.stay(start + length / 2);
        assert!(going().is_empty(), "opened again");
        shown.keep(drawing(), bounds, 2);
        assert!(sweep(start));
        assert!(!sweep(start + length), "gone, and asks for no frame");
        // At once with Reduce Motion, menus that don't move and in a test.
        shown.keep(drawing(), bounds, 3);
        set_reduce_motion(true);
        assert!(!shut.moves() && !sweep(start));
        set_reduce_motion(false);
        assert!(!Leave::Shut(Kind::Menu).moves());
        come::set_arrivals(false);
        assert!(!shut.moves());
        come::set_arrivals(true);
    }

    /// A dialog in a popup goes alone, and with the popup in its drawing.
    #[test]
    fn one_in_another_goes_with_it_and_not_twice() {
        let bounds = Rectangle::with_size(iced::Size::new(100.0, 50.0));
        let start = Instant::now();
        let outer = popup(1, Leave::Shut(Kind::Popup));
        let inner = Leaves {
            place: "inner",
            key: 2,
            ..popup(2, Leave::Shut(Kind::Popup))
        };
        let draw = || {
            outer.keep(drawing(), bounds, 1);
            WITHIN.set(Some(("popup", 1)));
            inner.keep(drawing(), bounds, 2);
            WITHIN.set(None);
        };
        draw();
        outer.stay(start);
        assert!(sweep(start), "the dialog alone");
        assert_eq!(going(), [(2, Leave::Shut(Kind::Popup))]);
        forget();
        draw();
        assert!(sweep(start), "both");
        assert_eq!(going(), [(1, Leave::Shut(Kind::Popup))]);
        forget();
    }

    /// A dialog in Settings as they close: drawn in them at every frame, it
    /// hears of none, and is never drawn going as well, then or after.
    #[test]
    fn one_in_something_closing_by_itself_goes_only_with_it() {
        use crate::widgets::motion::{Open, leave};
        use iced::advanced::{clipboard, renderer::Headless as _};
        use iced::widget::Space;
        use iced_test::runtime::{UserInterface, user_interface::Cache};

        let size = iced::Size::new(100.0, 50.0);
        let mut renderer = iced_test::futures::futures::executor::block_on(iced::Renderer::new(
            iced::Font::DEFAULT,
            iced::Pixels(16.0),
            None,
        ))
        .expect("a headless renderer");
        // One frame of `view`: how many are kept and going after it, and
        // whether it said it's gone.
        let mut frame = |view: Element<'_, ()>| {
            let mut ui = UserInterface::build(view, size, Cache::default(), &mut renderer);
            let mut said = Vec::new();
            let now = iced::window::Event::RedrawRequested(Instant::now());
            let _ = ui.update(
                &[iced::Event::Window(now)],
                mouse::Cursor::Unavailable,
                &mut renderer,
                &mut clipboard::Null,
                &mut said,
            );
            let style = iced::advanced::renderer::Style {
                text_color: iced::Color::WHITE,
            };
            let theme = iced::Theme::Dark;
            ui.draw(&mut renderer, &theme, &style, mouse::Cursor::Unavailable);
            let kept = SLOTS.with_borrow(|slots| slots.values().map(HashMap::len).sum::<usize>());
            (kept, going().len(), !said.is_empty())
        };
        let dialog = || shuts(Space::new().width(40).height(20), "inner", 0, Kind::Popup);
        assert_eq!(frame(host(dialog(), false)), (1, 0, false), "open");
        let start = Cell::new(None);
        let mut frames = 0;
        loop {
            let settings = leave(dialog(), &start, Open::part(1.0), (), Kind::Screen);
            let (kept, going, gone) = frame(host(settings, false));
            if gone {
                assert_eq!((kept, going), (0, 0), "as they're gone");
                break;
            }
            assert_eq!((kept, going), (0, 0), "at frame {frames}");
            frames += 1;
            assert!(frames < 1000, "they never went");
            std::thread::sleep(ms(8));
        }
        assert!(frames > 0, "seen closing");
        let after = frame(host(Space::new(), false));
        assert_eq!(after, (0, 0, false), "nothing after them");
        forget();
    }

    /// A dropdown's list goes from the window whose frames are followed, and
    /// at once from any other.
    #[test]
    fn a_popout_goes_only_from_the_window_with_the_host() {
        set_menus(true);
        FRAME.set(1);
        let bounds = Rectangle::with_size(iced::Size::new(100.0, 50.0));
        let start = Instant::now();
        let (one, other) = (Popout::default(), Popout::default());
        assert_ne!(one.which, other.which);
        HOSTED.set(true);
        one.find_window();
        HOSTED.set(false);
        other.find_window();
        assert!(one.hosted.get() && !other.hosted.get());
        one.leaves().keep(drawing(), bounds, 1);
        one.leaves().stay(start);
        assert!(!sweep(start));
        assert!(sweep(start));
        assert_eq!(going(), [(0, Leave::Shut(Kind::Menu))]);
        GOING.with_borrow(|going| assert!(going[0].slot.over));
        forget();
        set_menus(false);
    }

    /// Its dim stays over all the window as its card shrinks about its
    /// middle, both fading.
    #[test]
    fn a_popup_played_back_shrinks_its_card_and_not_its_dim() {
        use iced::advanced::renderer::{Headless as _, Quad};
        let mut renderer = iced_test::futures::futures::executor::block_on(iced::Renderer::new(
            iced::Font::DEFAULT,
            iced::Pixels(16.0),
            None,
        ))
        .expect("a headless renderer");
        let quad = |x: f32, side: f32| Quad {
            bounds: Rectangle::new(Point::new(x, x), iced::Size::new(side, side)),
            ..Default::default()
        };
        let red = iced::Color::from_rgb(1.0, 0.0, 0.0);
        let window = Rectangle::with_size(iced::Size::new(100.0, 100.0));
        renderer.reset(window);
        let last = renderer::record(false, || {
            renderer.fill_quad(quad(0.0, 100.0), iced::Color::WHITE);
            renderer::card(Point::new(50.0, 50.0), || {
                renderer.fill_quad(quad(20.0, 60.0), red);
            });
        });
        let mut shown = |alpha: f32, size: f32| {
            renderer.reset(window);
            renderer::replay_shut(&last, &mut renderer, alpha, size);
            let pixels = renderer.screenshot(iced::Size::new(100, 100), 1.0, iced::Color::BLACK);
            // Green and blue are the dim's alone: 0 where the card is.
            move |x: usize| pixels[(50 * 100 + x) * 4 + 1]
        };
        let whole = shown(1.0, 1.0);
        assert_eq!((whole(2), whole(22), whole(50)), (255, 0, 0));
        let half = shown(1.0, 0.5);
        assert_eq!((half(2), half(22), half(50)), (255, 255, 0), "smaller");
        let faded = shown(0.5, 0.5);
        assert!(faded(2) > 0 && faded(2) < 255, "the dim fades where it is");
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

    /// The window's own way of drawing: a frame as it's asked for.
    #[test]
    fn drawings_begun_apart_all_rest_with_the_one_frame_they_ask_for() {
        let start = Instant::now();
        let turn = |taken: u64| Turn {
            began: start,
            taken: start + ms(taken),
            due: false,
        };
        // The typing line's, and that of a popup opened after it.
        let mut turns = [turn(1000), turn(1060)];
        let mut frame = |at: Instant| {
            let next = turns.iter_mut().filter_map(|turn| {
                let next = turn.frame(at);
                turn.due = false;
                next
            });
            next.min()
        };
        // While frames follow each other one or the other always waits.
        let mut last = start + ms(1060);
        for _ in 0..20 {
            last += ms(60);
            assert_eq!(frame(last), Some(last + STILL));
        }
        assert_eq!(frame(last + STILL), None, "one more, and both rest");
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
