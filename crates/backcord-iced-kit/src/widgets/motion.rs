//! The way a popup opens and closes: over its [`Kind`]'s time, eased out,
//! its card grows from part of its size to all of it about its centre
//! ([`Grow`]) and the window's dim under it fades in ([`dim`]), and
//! closing does the same the other way. A layer that opens is wrapped in
//! [`Motion`], which says how far open it is to what's drawn inside it
//! while it draws, and asks for the window's redraws until it's open;
//! nothing sends a message or builds the view anew for it. One closing
//! ([`leave`]) is drawn and takes nothing, neither the pointer nor the
//! keys, and says once it's gone. Outside a `Motion` a card is drawn as it
//! is.
//!
//! How long each of the window's animations takes, and how far a card
//! grows, is said here alone ([`Kind::timing`]): BACKCORD's own, or with
//! Performance's Phoenix animations on ([`set_phoenix`]) the timings of
//! Discord's Phoenix client. Menus, dropdowns, tooltips ([`super::ghost::tip`])
//! and Settings' pages come with a short move unless Animate menus and
//! pages is off ([`set_menus`]); hovers show at once with BACKCORD's own,
//! and a channel switch always. What a popup leaves as it closes, going the
//! way it came in its [`Timing::close`], is [`super::ghost`]'s; the
//! soundboard's panel, the account's popover and the inbox
//! ([`Kind::Panel`]) and a dialog's steps ([`slide`]) move only with
//! Phoenix's.
//!
//! All of them, and the wrappers beside this one, read one clock
//! ([`frame_time`], [`draw_time`], [`moment`]), never `Instant::now()`: it
//! steps evenly from frame to frame and doesn't leap after a long one.

use std::{
    cell::{Cell, RefCell},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

use iced::{
    Color, Element, Point, Rectangle, Size, Transformation,
    advanced::{Renderer as _, Shell, renderer, widget::Operation},
    mouse, window,
};

use iced::advanced::image::Handle;

use super::{At, Hooks, Inner, Renderer, Stateless, Wrap};

/// How long a popup takes to open and to close, BACKCORD's own.
pub const DURATION: Duration = Duration::from_millis(100);
/// How large a card opens from, BACKCORD's own.
pub const FROM: f32 = 0.8;

/// The longest a movement's first frame counts, and any later one: past
/// that the frame was held up (a card's words laid out, a view built), and
/// the movement goes on from where it was drawn instead of leaping.
const FIRST_FRAME: Duration = Duration::from_millis(17);
const LONG_FRAME: Duration = Duration::from_millis(50);
/// The most the frames' time falls behind the clock's, and the longest
/// between two frames that are still one movement: hidden for longer, what
/// moved is just there.
const MOST_BEHIND: Duration = Duration::from_millis(400);
const PAUSED: Duration = Duration::from_secs(1);
/// A redraw heard of later than this after its own time is a test's.
const FRESH: Duration = Duration::from_millis(250);

/// The time the window's animations go by: one for all that's drawn in a
/// frame, a frame's length on from the last. A redraw is told when it was
/// handled, not when it shows, so its times come a few ms early or late,
/// and after a long frame all at once; here what's early or late is evened
/// out, and what a frame was held up by is left out and made up for a
/// little in each that follows.
#[derive(Debug)]
struct FrameClock {
    /// The last redraw's own time, and the clock's as it was heard of.
    told: Option<(Instant, Instant)>,
    /// The time drawn at then.
    now: Option<Instant>,
    /// How far that's behind the clock's.
    behind: Duration,
    /// How far apart the frames are; none as a movement starts.
    apart: Duration,
    /// How many have come evenly since the pace last changed: the first few
    /// tell it, those after hardly move it.
    even: u16,
    /// Something moving asked for the next frame.
    asked: bool,
}

impl FrameClock {
    const fn new() -> Self {
        Self {
            told: None,
            now: None,
            behind: Duration::ZERO,
            apart: Duration::ZERO,
            even: 0,
            asked: false,
        }
    }

    /// The time to draw at for the redraw of `at`, heard of at `heard`: the
    /// same however many ask.
    fn frame(&mut self, at: Instant, heard: Instant) -> Instant {
        let (Some((last, last_heard)), Some(before)) = (self.told, self.now) else {
            return self.restart(at, heard);
        };
        if last == at {
            return before;
        }
        let asked = std::mem::take(&mut self.asked);
        let gone = at.checked_duration_since(last);
        let Some(gone) = gone.filter(|gone| asked && *gone < PAUSED) else {
            // At rest since, or a time before the last.
            return self.restart(at, heard);
        };
        self.told = Some((at, heard));
        let most = (self.apart * 2).clamp(FIRST_FRAME, LONG_FRAME);
        // Only what really passed holds a frame up, not a test's own times.
        let held = gone
            .min(heard.saturating_duration_since(last_heard))
            .saturating_sub(most);
        self.behind = if held.is_zero() {
            self.behind.saturating_sub(gone / 10)
        } else {
            (self.behind + held).min(MOST_BEHIND)
        };
        let due = at.checked_sub(self.behind).unwrap_or(at);
        let next = before + self.apart;
        // How far off the even step it is: evened out within half a frame,
        // taken as it is past that, a frame missed or a new pace.
        let (off, late) = match due.checked_duration_since(next) {
            Some(off) => (off, true),
            None => (next.saturating_duration_since(due), false),
        };
        let now = if off < self.apart / 2 {
            // As a line is fitted to the frames so far, then to the last few.
            self.even = self.even.saturating_add(1);
            let count = f32::from(self.even);
            let part = (count + 1.0) * (count + 2.0);
            let step = off.mul_f32((2.0 * (2.0 * count + 1.0) / part).clamp(0.2, 1.0));
            let pace = off.mul_f32((6.0 / part).clamp(0.02, 0.5));
            if late {
                self.apart += pace;
                next + step
            } else {
                self.apart = self.apart.saturating_sub(pace);
                next.checked_sub(step).unwrap_or(next)
            }
        } else {
            self.even = 0;
            self.apart = gone.min(LONG_FRAME);
            due.max(before)
        };
        self.now = Some(now);
        now
    }

    fn restart(&mut self, at: Instant, heard: Instant) -> Instant {
        *self = Self {
            told: Some((at, heard)),
            now: Some(at),
            ..Self::new()
        };
        at
    }

    /// The time at `real`, between two frames.
    fn moment(&self, real: Instant) -> Instant {
        real.checked_sub(self.behind).unwrap_or(real)
    }

    /// The time what's drawn at `real` shows: its frame's, unless none was
    /// told of just now.
    fn drawn(&self, real: Instant) -> Instant {
        match (self.told, self.now) {
            (Some((at, heard)), Some(now))
                if heard.saturating_duration_since(at) < FRESH
                    && real.saturating_duration_since(heard) < PAUSED =>
            {
                now
            }
            _ => self.moment(real),
        }
    }
}

thread_local! {
    /// One for each thread, as the window updates and draws on one.
    static CLOCK: RefCell<FrameClock> = const { RefCell::new(FrameClock::new()) };
}

#[cfg(any(test, feature = "test-fixtures"))]
thread_local! {
    /// The time a test holds the clock at ([`hold_time`]).
    static HELD: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// Holds this thread's clock at `now`, for a test that plays what moves
/// frame by frame however long it takes to draw; none lets it go on.
#[cfg(any(test, feature = "test-fixtures"))]
pub fn hold_time(now: Option<Instant>) {
    HELD.set(now);
}

#[cfg(any(test, feature = "test-fixtures"))]
fn held() -> Option<Instant> {
    HELD.get()
}

#[cfg(not(any(test, feature = "test-fixtures")))]
const fn held() -> Option<Instant> {
    None
}

/// The time to draw at for a redraw told of as `at` ([`FrameClock`]).
pub fn frame_time(at: Instant) -> Instant {
    if let Some(held) = held() {
        return held;
    }
    CLOCK.with_borrow_mut(|clock| clock.frame(at, Instant::now()))
}

/// Now, for what starts moving between two frames: on the same clock as
/// [`frame_time`] and [`draw_time`].
pub fn moment() -> Instant {
    if let Some(held) = held() {
        return held;
    }
    CLOCK.with_borrow(|clock| clock.moment(Instant::now()))
}

/// The time of the frame being drawn: the same for all that's in it,
/// however long drawing it takes.
pub fn draw_time() -> Instant {
    if let Some(held) = held() {
        return held;
    }
    CLOCK.with_borrow(|clock| clock.drawn(Instant::now()))
}

/// The time of the frame `event` announces, if it does.
pub(super) fn redraw(event: &iced::Event) -> Option<Instant> {
    match event {
        iced::Event::Window(window::Event::RedrawRequested(now)) => Some(frame_time(*now)),
        _ => None,
    }
}

/// Something moving goes on at the next frame, however it asks for it: the
/// time to that one is the movement's, not a rest.
pub(super) fn goes_on() {
    CLOCK.with_borrow_mut(|clock| clock.asked = true);
}

/// Asks for the next frame, for what moves: asked at a frame, the time to
/// the next one is the movement's, not a rest.
#[track_caller]
pub(super) fn next_frame<M>(shell: &mut Shell<'_, M>, event: &iced::Event) {
    #[cfg(any(test, feature = "test-fixtures"))]
    super::live::parts::rehearsal::whole_asked(std::panic::Location::caller());
    if let iced::Event::Window(window::Event::RedrawRequested(now)) = event {
        goes_on();
        let period = SCREEN_PERIOD.load(Ordering::Relaxed);
        // The CPU's frames don't wait for the screen: asked for at once,
        // they'd come as fast as they can be drawn, and unevenly.
        if period > 0 && !crate::renderer::gpu() {
            shell.request_redraw_at(on_beat(began(), *now, Duration::from_nanos(period)));
            return;
        }
    }
    shell.request_redraw();
}

/// How long the screen shows a frame, in ns; 0 until the window says.
static SCREEN_PERIOD: AtomicU64 = AtomicU64::new(0);

/// Says how long the screen shows a frame, for the CPU renderer's frames.
pub fn set_screen_period(period: Duration) {
    let nanos = u64::try_from(period.as_nanos()).unwrap_or(0);
    SCREEN_PERIOD.store(nanos, Ordering::Relaxed);
}

/// When the window's one beat began, which all that moves without end goes
/// by.
pub fn began() -> Instant {
    static BEGAN: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    *BEGAN.get_or_init(Instant::now)
}

/// The next beat after `now` of a clock that beats every `period` from
/// `began`. Drawn a little before a beat, a frame was that beat's; one that
/// came late moves none of the beats after it.
pub fn on_beat(began: Instant, now: Instant, period: Duration) -> Instant {
    let period = period.as_nanos().max(1);
    let since = now.saturating_duration_since(began).as_nanos();
    let beat = (since + period / 4) / period + 1;
    began + Duration::from_nanos((beat * period) as u64)
}

/// Which of the window's animations: each moves as [`Kind::timing`] says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A dialog, a card, a popover or a profile opening over the window.
    Popup,
    /// A profile's card, or the full one: a popup that comes in on a soft
    /// spring, its parts after it ([`super::come::Arrivals`]).
    Profile,
    /// A picture opening large, out of where it was pressed.
    Picture,
    /// The emoji, GIF and sticker picker, out of its button.
    Picker,
    /// Settings, a server's or a channel's, over the whole window.
    Screen,
    /// A wheel's notch moving a list (`open`), on the wheel's own curve
    /// (`flick`).
    Wheel,
    /// A tile's ground changing colour as the pointer comes onto it
    /// (`open`) and leaves (`close`).
    Hover,
    /// A panel opening from the control it's for: the soundboard's, the
    /// account's popover, the inbox.
    Panel,
    /// A dialog going on to its next step, or back ([`slide`]).
    Step,
    /// A switch's knob going to its other end ([`toggle`]), and the ground
    /// of a row of choices to another one ([`thumb`]).
    Switch,
    /// A menu, a submenu or a dropdown's list opening ([`pop`]), and a
    /// settings page coming in place of another ([`enter`]): at once with
    /// Animate menus and pages off ([`set_menus`]).
    Menu,
    Page,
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

thread_local! {
    /// Themes' Animate menus and pages.
    static MENUS: Cell<bool> = const { Cell::new(false) };
}

/// Glow and motion's Animation speed: how long what moves takes beside
/// what [`Kind::timing`] and each wrapper say.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Speed {
    Calm,
    /// As they say.
    #[default]
    Normal,
    Quick,
}

impl Speed {
    /// In the order Settings offers them, which is how it's kept.
    pub const ALL: [Self; 3] = [Self::Calm, Self::Normal, Self::Quick];

    /// The one kept as `place`; Normal for none, or one unknown.
    pub fn at(place: Option<u8>) -> Self {
        place
            .and_then(|place| Self::ALL.get(usize::from(place)))
            .copied()
            .unwrap_or_default()
    }

    /// How many times as long everything takes.
    fn times(self) -> f32 {
        match self {
            Self::Calm => 1.5,
            Self::Normal => 1.0,
            Self::Quick => 0.65,
        }
    }
}

thread_local! {
    /// Glow and motion's Animation speed.
    static SPEED: Cell<Speed> = const { Cell::new(Speed::Normal) };
}

/// Takes the Animation speed.
pub fn set_speed(speed: Speed) {
    SPEED.set(speed);
}

pub fn speed() -> Speed {
    SPEED.get()
}

/// How long something that moves for `length` does at the speed chosen:
/// `length` itself at Normal, to the nanosecond. For what goes from one
/// place to another; what repeats, waits or follows the hand keeps its own.
pub fn lasts(length: Duration) -> Duration {
    match speed() {
        Speed::Normal => length,
        speed => length.mul_f32(speed.times()),
    }
}

/// How many times as long a spring takes at the speed chosen.
pub(super) fn times() -> f32 {
    speed().times()
}

/// Animate menus and pages turned on or off.
pub fn set_menus(on: bool) {
    MENUS.set(on);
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
    /// Whether it opens on a spring rather than eased out.
    fn springs(self) -> bool {
        self == Kind::Profile && phoenix()
    }

    /// How it moves now: BACKCORD's own, or Phoenix's with its animations
    /// on ([`phoenix`]), at the speed chosen ([`lasts`]). The wheel keeps
    /// its own: it follows the hand.
    pub fn timing(self) -> Timing {
        let own = self.own_timing();
        if self == Kind::Wheel {
            return own;
        }
        Timing {
            open: lasts(own.open),
            close: lasts(own.close),
            from: own.from,
            dim_open: lasts(own.dim_open),
            dim_close: lasts(own.dim_close),
        }
    }

    /// [`Kind::timing`] at the Normal speed.
    fn own_timing(self) -> Timing {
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
            (Kind::Popup | Kind::Profile | Kind::Screen, false) => even(DURATION, DURATION, FROM),
            // Phoenix's profile and dialogs: in over 190 ms from 94% of
            // their size, the backdrop with them, out over 135 ms.
            (Kind::Popup, true) => even(ms(190), ms(135), 0.94),
            // Its spring is nearly there by 190 ms too.
            (Kind::Profile, true) => Timing {
                open: ms(280),
                close: ms(135),
                from: 0.94,
                dim_open: ms(190),
                dim_close: ms(135),
            },
            // BACKCORD's viewer and pickers show at once. The viewer's picture
            // goes back on its own way ([`super::ghost::Leave::Into`]).
            (Kind::Picture, true) if super::come::arrivals() => even(ms(220), ms(110), 0.4),
            (Kind::Picker, true) if super::come::arrivals() => even(ms(150), ms(110), 0.88),
            (Kind::Picture | Kind::Picker, _) => even(Duration::ZERO, Duration::ZERO, 1.0),
            // Phoenix's settings: the backdrop dims by 100 ms and the
            // content is in by 140; back in 90 and 110.
            (Kind::Screen, true) => Timing {
                open: ms(140),
                close: ms(110),
                from: 0.94,
                dim_open: ms(100),
                dim_close: ms(90),
            },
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
            // Discord's switches slide in about 150 ms; BACKCORD's own in
            // a popup's time.
            (Kind::Switch, false) => even(DURATION, DURATION, 1.0),
            (Kind::Switch, true) => even(ms(150), ms(150), 1.0),
            // Nearly its size from its first frame, and taking a click from
            // then on, where it will be.
            (Kind::Menu, _) if MENUS.get() => even(ms(120), ms(90), 0.92),
            (Kind::Page, _) if MENUS.get() => even(ms(130), Duration::ZERO, 1.0),
            (Kind::Menu | Kind::Page, _) => even(Duration::ZERO, Duration::ZERO, 1.0),
        }
    }
}

/// How far a layer is drawn open, eased: its card and its dim, from 0 to
/// 1, how much of its card shows, and the size that grows from.
#[derive(Clone, Copy)]
struct Drawn {
    card: f32,
    dim: f32,
    shows: f32,
    from: f32,
}

thread_local! {
    /// How far open the layer being drawn is: set by the [`Motion`]
    /// drawing it, all the way outside one.
    static DRAWN: Cell<Drawn> = const {
        Cell::new(Drawn {
            card: 1.0,
            dim: 1.0,
            shows: 1.0,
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

/// How far open a layer is, its card and its dim, from 0 to 1: where one
/// turned back halfway goes on from, whichever way it goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Open {
    card: f32,
    dim: f32,
    /// How much of the card shows where things come in
    /// ([`super::come::arrivals`]): all of it by two thirds of its way in,
    /// and going, as much less as the card is. Whole for longer than the
    /// dim round it, the window lit up for a frame or two as it closed.
    shows: f32,
}

impl Open {
    /// Not there yet.
    pub const SHUT: Self = Self {
        card: 0.0,
        dim: 0.0,
        shows: 0.0,
    };

    /// As far open as `part` of it, card and dim: one still seen going
    /// ([`super::ghost::still_open`]).
    pub fn part(part: f32) -> Self {
        Self {
            card: part,
            dim: part,
            shows: part,
        }
    }

    /// How far open a layer of `kind` is at `now` that started so at
    /// `start` (none before it's first drawn), `closing` or opening.
    pub fn at(self, start: Option<Instant>, now: Instant, kind: Kind, closing: bool) -> Self {
        start.map_or(self, |start| {
            self.moved(start, now, kind.timing(), kind.springs(), closing)
        })
    }

    fn moved(
        self,
        start: Instant,
        now: Instant,
        timing: Timing,
        springs: bool,
        closing: bool,
    ) -> Self {
        if closing {
            let left = 1.0 - shown(start, now, timing.close);
            return Self {
                card: self.card * left,
                dim: self.dim * (1.0 - shown(start, now, timing.dim_close)),
                shows: self.shows * left,
            };
        }
        let card = if springs && !timing.open.is_zero() {
            let gone = now.saturating_duration_since(start).as_secs_f32();
            super::come::spring(gone / timing.open.as_secs_f32())
        } else {
            shown(start, now, timing.open)
        };
        let dim = shown(start, now, timing.dim_open);
        Self {
            card: self.card + (1.0 - self.card) * card,
            dim: self.dim + (1.0 - self.dim) * dim,
            shows: self.shows + (1.0 - self.shows) * (card * 1.5).min(1.0),
        }
    }
}

/// A layer opening or closing: `start` is when it was first drawn so,
/// kept by the one who keeps what's open, as the widget tree's state
/// would go with a layer opened or closed under it.
pub struct Motion<'a, M> {
    start: &'a Cell<Option<Instant>>,
    /// How far open it was then.
    from: Open,
    timing: Timing,
    /// It opens on a spring rather than eased out.
    springs: bool,
    /// While it closes, what it says once it's closed.
    closed: Option<M>,
}

impl<M> Motion<'_, M> {
    /// How far open it is at `now`, its start set if it had none.
    fn drawn(&self, now: Instant) -> Drawn {
        let start = *self.start.get().get_or_insert(now);
        self.start.set(Some(start));
        let timing = self.timing;
        let closing = self.closed.is_some();
        let Open { card, dim, shows } = self.from.moved(start, now, timing, self.springs, closing);
        Drawn {
            card,
            dim,
            shows,
            from: timing.from,
        }
    }
}

/// `layer`, opening as a `kind` does since it was first drawn (`start`,
/// empty until then), `from` how far open it already was.
pub fn motion<'a, M: Clone + 'a>(
    layer: impl Into<Element<'a, M>>,
    start: &'a Cell<Option<Instant>>,
    from: Open,
    kind: Kind,
) -> Element<'a, M> {
    Wrap::new(
        layer,
        Motion {
            start,
            from,
            timing: kind.timing(),
            springs: kind.springs(),
            closed: None,
        },
    )
    .into()
}

/// `layer`, closed and closing as a `kind` does since it was first drawn
/// so (`start`), `from` how far open it had got: drawn, it takes nothing,
/// and says `closed` as it's gone.
pub fn leave<'a, M: Clone + 'a>(
    layer: impl Into<Element<'a, M>>,
    start: &'a Cell<Option<Instant>>,
    from: Open,
    closed: M,
    kind: Kind,
) -> Element<'a, M> {
    Wrap::new(
        layer,
        Motion {
            start,
            from,
            timing: kind.timing(),
            springs: false,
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
        if let Some(now) = redraw(event) {
            let start = *self.start.get().get_or_insert(now);
            self.start.set(Some(start));
            let length = if self.closed.is_some() {
                self.timing.close
            } else {
                self.timing.open
            };
            if now.saturating_duration_since(start) < length {
                next_frame(shell, event);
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
        let drawn = self.drawn(draw_time());
        if drawn.card <= 0.0 {
            return;
        }
        let outer = DRAWN.replace(drawn);
        if self.closed.is_some() {
            super::ghost::closing(|| child(renderer));
        } else {
            child(renderer);
        }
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

/// `layer`, a dialog drawn in something open already (a page of Settings),
/// opening as a `kind` does from the first frame it hears of. Nobody keeps
/// what's open there, so its start is in the widget tree.
pub fn opens<'a, M: 'a>(layer: impl Into<Element<'a, M>>, kind: Kind) -> Element<'a, M> {
    Wrap::new(layer, Opens { kind }).into()
}

struct Opens {
    kind: Kind,
}

/// Since when it opens, and whether it's all there.
#[derive(Default)]
struct OpensState {
    since: Option<Instant>,
    there: bool,
}

impl<M> Hooks<M> for Opens {
    type State = OpensState;

    fn update(
        &mut self,
        state: &mut OpensState,
        event: &iced::Event,
        _at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        if let Some(now) = redraw(event)
            && !state.there
        {
            let since = *state.since.get_or_insert(now);
            // A test that looks at one frame sees it all there.
            state.there = !super::come::on()
                || now.saturating_duration_since(since) >= self.kind.timing().open;
            if !state.there {
                next_frame(shell, event);
            }
        }
        child.update(shell);
    }

    fn draw(
        &self,
        state: &OpensState,
        renderer: &mut Renderer,
        _at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        // There, it's as far open as what it's in.
        let Some(since) = state.since.filter(|_| !state.there) else {
            child(renderer);
            return;
        };
        let timing = self.kind.timing();
        let springs = self.kind.springs();
        let open = Open::SHUT.moved(since, draw_time(), timing, springs, false);
        let Open { card, dim, shows } = open;
        if card <= 0.0 {
            return;
        }
        let from = timing.from;
        let outer = DRAWN.replace(Drawn {
            card,
            dim,
            shows,
            from,
        });
        child(renderer);
        DRAWN.set(outer);
    }
}

/// A popup's card, grown from its [`Timing::from`] of its size as the
/// [`Motion`] it's drawn in opens, and fading in with it where things come
/// in ([`super::come::arrivals`]).
pub struct Grow {
    /// The point it grows about, as parts of its width and height.
    about: (f32, f32),
}

/// `card`, grown about its centre as its layer opens.
pub fn grow<'a, M: 'a>(card: impl Into<Element<'a, M>>) -> Element<'a, M> {
    grow_from(card, 0.5, 0.5)
}

/// `card`, grown as its layer opens out of the point `across` of its width
/// and `down` of its height: the corner by what opened it.
pub fn grow_from<'a, M: 'a>(
    card: impl Into<Element<'a, M>>,
    across: f32,
    down: f32,
) -> Element<'a, M> {
    let about = (across, down);
    Wrap::new(card, Grow { about }).into()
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
        let x = at.child.x + at.child.width * self.about.0;
        let y = at.child.y + at.child.height * self.about.1;
        crate::renderer::card(Point::new(x, y), || {
            let drawn = DRAWN.get();
            if drawn.card >= 1.0 {
                child(renderer);
                return;
            }
            let scale = drawn.from + (1.0 - drawn.from) * drawn.card;
            let transformation = Transformation::translate(x, y)
                * Transformation::scale(scale)
                * Transformation::translate(-x, -y);
            let mut grown = || {
                renderer.with_transformation(transformation, |renderer| child(renderer));
            };
            if super::come::arrivals() {
                crate::renderer::faded(drawn.shows, grown);
            } else {
                grown();
            }
        });
    }
}

/// `layer`, all that's on it fading in as it opens, where things come in
/// ([`super::come::arrivals`]).
pub fn fade<'a, M: 'a>(layer: impl Into<Element<'a, M>>) -> Element<'a, M> {
    Wrap::new(layer, Fade).into()
}

/// What [`fade`] does.
struct Fade;

impl<M> Hooks<M> for Fade {
    type State = Stateless;

    fn draw(
        &self,
        _state: &Stateless,
        renderer: &mut Renderer,
        _at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        let shown = DRAWN.get().dim;
        if shown < 1.0 && super::come::arrivals() {
            crate::renderer::faded(shown, || child(renderer));
        } else {
            child(renderer);
        }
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
        if let Some(now) = redraw(event) {
            match state.to {
                None => {
                    state.from = Some(self.color);
                    state.to = Some(self.color);
                }
                Some(to) if to != self.color => {
                    state.from = Some(state.color(now, self.color));
                    state.to = Some(self.color);
                    state.since = Some(now);
                }
                Some(_) => {}
            }
            if let (Some(since), Some(from), Some(to)) = (state.since, state.from, state.to) {
                let length = state.length(lightness(to) >= lightness(from));
                if now.saturating_duration_since(since) < length {
                    next_frame(shell, event);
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
            state.color(draw_time(), self.color),
        );
        child(renderer);
    }
}

/// `child`, a dialog's body on its step `step`: on another step it slides
/// in over [`Kind::Step`]'s time, from the right for a later step and
/// from the left for an earlier one, cut to its own bounds, over the one
/// before, which fades out where it was, so its room is never empty; at
/// once unless Phoenix animations are on.
pub fn slide<'a, M: 'a>(child: impl Into<Element<'a, M>>, step: u32) -> Element<'a, M> {
    let slides = Wrap::new(child, Slide { step });
    super::ghost::swap(slides, before(Kind::Step, u64::from(step)))
}

/// What tells `key` from the one before it that fades out under it, for
/// [`super::ghost::swap`]: always the same where a `kind` takes no time, so
/// nothing fades.
fn before(kind: Kind, key: u64) -> u64 {
    if kind.timing().open.is_zero() { 0 } else { key }
}

/// What [`slide`] does to its child.
struct Slide {
    step: u32,
}

/// The step it was last drawn on, and since when it slides, and from how
/// far to the right, in parts of its width (less than none for the left).
#[derive(Default)]
struct SlideState {
    step: Option<u32>,
    since: Option<Instant>,
    from: f32,
}

impl SlideState {
    /// How far along the slide is at `now`: all the way when none.
    fn shown(&self, now: Instant) -> f32 {
        self.since
            .map_or(1.0, |since| shown(since, now, Kind::Step.timing().open))
    }

    /// Takes in the step it's on at `now`. Another comes in from its own
    /// side; back to the one just left, it comes from where that had got.
    fn take(&mut self, step: u32, now: Instant) {
        if let Some(was) = self.step.filter(|was| *was != step) {
            let side = if step > was { 1.0 } else { -1.0 };
            let left = self.from * (1.0 - self.shown(now));
            self.from = (side + left).clamp(-1.0, 1.0);
            self.since = (!Kind::Step.timing().open.is_zero()).then_some(now);
        }
        self.step = Some(step);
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
        if let Some(now) = redraw(event) {
            state.take(self.step, now);
            if let Some(since) = state.since {
                if now.saturating_duration_since(since) < Kind::Step.timing().open {
                    next_frame(shell, event);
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
        let shown = state.shown(draw_time());
        if shown >= 1.0 {
            child(renderer);
            return;
        }
        let shift = state.from * at.bounds.width * (1.0 - shown);
        let Some(within) = at.bounds.intersection(&at.viewport) else {
            return;
        };
        renderer.with_layer(within, |renderer| {
            renderer.with_transformation(Transformation::translate(shift, 0.0), |renderer| {
                child(renderer);
            });
        });
    }
}

/// What tells `of` from another in its place, for [`pop`], [`enter`],
/// [`toggle`] and [`thumb`].
pub fn key(of: &(impl std::hash::Hash + ?Sized)) -> u64 {
    use std::hash::Hasher as _;
    let mut hasher = std::hash::DefaultHasher::new();
    of.hash(&mut hasher);
    hasher.finish()
}

/// `menu`, just opened, growing the last of its way over [`Kind::Menu`]'s
/// time out of the point it was opened at, `from`: the corner it has there,
/// whichever way it had room to open; about its middle with none. `key` is
/// which menu it is: another in its place opens anew.
pub fn pop<'a, M: 'a>(
    menu: impl Into<Element<'a, M>>,
    key: u64,
    from: Option<Point>,
) -> Element<'a, M> {
    let how = Come::Grow(from);
    Wrap::new(menu, Coming { key, how }).into()
}

/// `page`, rising the last few pixels into its place (fading in with it
/// where things come in, [`super::come::arrivals`]) over
/// [`Kind::Page`]'s time when it comes in place of another, by `key`, which
/// fades out under it, so the page never goes dark in between. The first one
/// shows as it is: the window it's in opens by itself.
pub fn enter<'a, M: 'a>(page: impl Into<Element<'a, M>>, key: u64) -> Element<'a, M> {
    let how = Come::Rise;
    let comes = Wrap::new(page, Coming { key, how });
    super::ghost::swap(comes, before(Kind::Page, key))
}

/// How far below its place a page starts.
const RISE: f32 = 10.0;

#[derive(Clone, Copy)]
enum Come {
    Grow(Option<Point>),
    Rise,
}

/// The point of `card` it grows about, opened at `from`: the nearest it has
/// to it, or its middle.
pub(super) fn pivot(card: Rectangle, from: Option<Point>) -> Point {
    from.map_or(card.center(), |from| {
        Point::new(
            from.x.min(card.x + card.width).max(card.x),
            from.y.min(card.y + card.height).max(card.y),
        )
    })
}

/// What [`pop`] and [`enter`] do to their child.
struct Coming {
    key: u64,
    how: Come,
}

/// Which one was last drawn, and since when it comes, none once it's there.
#[derive(Default)]
struct ComingState {
    key: Option<u64>,
    since: Option<Instant>,
}

impl Coming {
    /// Draws `child` as far on its way as it is.
    fn come(
        &self,
        state: &ComingState,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        let Some(since) = state.since else {
            child(renderer);
            return;
        };
        let timing = self.timing();
        let shown = shown(since, draw_time(), timing.open);
        let transformation = match self.how {
            Come::Grow(from) => {
                let scale = timing.from + (1.0 - timing.from) * shown;
                let Point { x, y } = pivot(at.child, from);
                Transformation::translate(x, y)
                    * Transformation::scale(scale)
                    * Transformation::translate(-x, -y)
            }
            Come::Rise => Transformation::translate(0.0, RISE * (1.0 - shown)),
        };
        let mut moved = || {
            renderer.with_transformation(transformation, |renderer| child(renderer));
        };
        if matches!(self.how, Come::Grow(_)) && super::come::arrivals() {
            // Never bare: it's read from the start.
            crate::renderer::faded(0.4 + 0.6 * shown, moved);
        } else if super::come::arrivals() {
            crate::renderer::faded(0.3 + 0.7 * shown, moved);
        } else {
            moved();
        }
    }

    fn timing(&self) -> Timing {
        match self.how {
            Come::Grow(_) => Kind::Menu.timing(),
            Come::Rise => Kind::Page.timing(),
        }
    }

    /// Takes in which one shows at `now`: whether it's still on its way.
    fn take(&self, state: &mut ComingState, now: Instant) -> bool {
        let length = self.timing().open;
        if state.key != Some(self.key) {
            let first = state.key.is_none();
            let comes = !length.is_zero() && !(first && matches!(self.how, Come::Rise));
            state.since = comes.then_some(now);
            state.key = Some(self.key);
        }
        if state
            .since
            .is_some_and(|since| now.saturating_duration_since(since) >= length)
        {
            state.since = None;
        }
        state.since.is_some()
    }
}

impl<M> Hooks<M> for Coming {
    type State = ComingState;

    fn update(
        &mut self,
        state: &mut ComingState,
        event: &iced::Event,
        _at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        if let Some(now) = redraw(event)
            && self.take(state, now)
        {
            next_frame(shell, event);
        }
        child.update(shell);
    }

    fn draw(
        &self,
        state: &ComingState,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        match self.how {
            Come::Grow(from) => {
                crate::renderer::card(pivot(at.child, from), || {
                    self.come(state, renderer, at, child);
                });
            }
            Come::Rise => self.come(state, renderer, at, child),
        }
    }
}

/// `child`, a card that came `since` then, sliding in from the right over
/// [`Kind::Popup`]'s time, `from` px away: it's laid out, and takes the
/// pointer, where it will be. Once it's `left` it slides back out and takes
/// nothing; whoever keeps it lets go of it after that kind's `close`.
pub fn arrive<'a, M: 'a>(
    child: impl Into<Element<'a, M>>,
    since: Instant,
    left: Option<Instant>,
    from: f32,
) -> Element<'a, M> {
    Wrap::new(child, Arrive { since, left, from }).into()
}

struct Arrive {
    since: Instant,
    left: Option<Instant>,
    from: f32,
}

impl Arrive {
    /// How far right of its place it is at `now`.
    fn away(&self, now: Instant) -> f32 {
        let timing = Kind::Popup.timing();
        let coming = |at| 1.0 - shown(self.since, at, timing.open);
        let gone = match self.left {
            // From where it had got, never further in first.
            Some(left) => {
                let from = coming(left);
                from + (1.0 - from) * shown(left, now, timing.close)
            }
            None => coming(now),
        };
        self.from * gone
    }

    /// Whether it's still moving at `now`.
    fn moves(&self, now: Instant) -> bool {
        match self.left {
            Some(left) => now.saturating_duration_since(left) < Kind::Popup.timing().close,
            None => self.away(now) > 0.0,
        }
    }
}

impl<M> Hooks<M> for Arrive {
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
            && self.moves(now)
        {
            next_frame(shell, event);
        }
        if self.left.is_none() {
            child.update(shell);
        }
    }

    fn draw(
        &self,
        _state: &Stateless,
        renderer: &mut Renderer,
        _at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        let away = self.away(draw_time());
        if away <= 0.0 {
            child(renderer);
            return;
        }
        renderer.with_transformation(Transformation::translate(away, 0.0), |renderer| {
            child(renderer);
        });
    }
}

/// `from` on its way to `to`, `t` of it gone.
fn between(from: Color, to: Color, t: f32) -> Color {
    Color {
        r: from.r + (to.r - from.r) * t,
        g: from.g + (to.g - from.g) * t,
        b: from.b + (to.b - from.b) * t,
        a: from.a + (to.a - from.a) * t,
    }
}

/// A button that draws no ground of its own on `faces`' (at rest, under
/// the pointer, pressed) with corners of `radius`: it fades from one to
/// the next over [`Kind::Hover`]'s time, at once unless Phoenix animations
/// are on; the pressed one shows at once, as a press answers. One not
/// `enabled` stays at rest.
pub fn lit<'a, M: 'a>(
    button: impl Into<Element<'a, M>>,
    faces: [Color; 3],
    radius: f32,
    enabled: bool,
) -> Element<'a, M> {
    Wrap::new(
        button,
        Lit {
            faces,
            radius,
            enabled,
        },
    )
    .into()
}

/// What [`lit`] draws under its button.
struct Lit {
    faces: [Color; 3],
    radius: f32,
    enabled: bool,
}

/// Which face shows, and the colour it's fading from since when (none once
/// it's there): kept as a face, so a new theme's colours show at once.
#[derive(Default)]
struct LitState {
    face: usize,
    fading: Option<(Color, Instant)>,
    held: bool,
}

impl Lit {
    fn color(&self, state: &LitState, now: Instant) -> Color {
        let to = self.faces[state.face];
        match state.fading {
            Some((from, since)) => between(from, to, shown(since, now, fade_time(state.face))),
            None => to,
        }
    }
}

/// How long a face takes to fade in: none for the pressed one.
fn fade_time(face: usize) -> Duration {
    match face {
        0 => Kind::Hover.timing().close,
        1 => Kind::Hover.timing().open,
        _ => Duration::ZERO,
    }
}

impl<M> Hooks<M> for Lit {
    type State = LitState;

    fn update(
        &mut self,
        state: &mut LitState,
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        let over = self.enabled && at.cursor.is_over(at.child);
        let now = match event {
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                state.held = over;
                moment()
            }
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                state.held = false;
                moment()
            }
            iced::Event::Window(window::Event::RedrawRequested(now)) => frame_time(*now),
            _ => moment(),
        };
        let face = match (over, state.held) {
            (true, true) => 2,
            (true, false) => 1,
            (false, _) => 0,
        };
        if face != state.face {
            let from = self.color(state, now);
            state.face = face;
            state.fading = (!fade_time(face).is_zero()).then_some((from, now));
            next_frame(shell, event);
        }
        if let Some((_, since)) = state.fading {
            if now.saturating_duration_since(since) < fade_time(state.face) {
                next_frame(shell, event);
            } else {
                state.fading = None;
            }
        }
        child.update(shell);
    }

    fn draw(
        &self,
        state: &LitState,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        let color = self.color(state, draw_time());
        if color.a > 0.0 {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: at.child,
                    border: iced::Border::default().rounded(self.radius),
                    ..Default::default()
                },
                color,
            );
        }
        child(renderer);
    }
}

/// How a switch's pill is drawn: its ground at rest and under the pointer,
/// its edge, its knob's ink and side.
#[derive(Clone, Copy)]
pub struct Track {
    pub ground: [Color; 2],
    pub edge: Color,
    pub ink: Color,
    pub knob: f32,
}

/// The switch `button` (its room alone, no look of its own) drawn as a pill
/// with its knob at the end `on` says, off and on as `tracks` say. Turned,
/// its knob slides over and its ground fades with it over
/// [`Kind::Switch`]'s time; held down, the knob stretches towards the
/// other end, as Discord's do. `key` is the setting it stands for: another
/// one coming in its place, as a page changes, shows as it is. One not
/// `enabled` takes no press.
pub fn toggle<'a, M: 'a>(
    button: impl Into<Element<'a, M>>,
    on: bool,
    enabled: bool,
    tracks: [Track; 2],
    key: u64,
) -> Element<'a, M> {
    Wrap::new(
        button,
        Toggle {
            on,
            enabled,
            tracks,
            key,
        },
    )
    .into()
}

struct Toggle {
    on: bool,
    enabled: bool,
    tracks: [Track; 2],
    key: u64,
}

/// Which setting it showed and which way, how far over its knob was as it
/// last turned (0 off, 1 on) and when, and whether it's held down.
#[derive(Default)]
struct ToggleState {
    shows: Option<(u64, bool)>,
    from: f32,
    since: Option<Instant>,
    held: bool,
    /// While its knob stretches or goes back: how far it was, since when.
    squeeze: Option<(f32, Instant)>,
    /// Whether the pointer is on it, as last drawn.
    lit: bool,
}

/// How much longer a switch's knob is while it's held down.
const STRETCH: f32 = 4.0;

impl ToggleState {
    /// How far over the knob is at `now`, for a switch now `on`.
    fn along(&self, on: bool, now: Instant) -> f32 {
        let to = f32::from(u8::from(on));
        match self.since {
            Some(since) => {
                self.from + (to - self.from) * shown(since, now, Kind::Switch.timing().open)
            }
            None => to,
        }
    }

    /// How far stretched its knob is at `now`, from 0 to 1.
    fn stretched(&self, now: Instant) -> f32 {
        let to = f32::from(u8::from(self.held));
        self.squeeze.map_or(to, |(from, since)| {
            from + (to - from) * shown(since, now, Kind::Switch.timing().open)
        })
    }

    /// Held down at `now`, or let go of.
    fn hold(&mut self, held: bool, now: Instant) {
        self.squeeze = Some((self.stretched(now), now));
        self.held = held;
    }

    /// Takes in what it shows now, starting to turn when that changed.
    fn take(&mut self, key: u64, on: bool, now: Instant) {
        match self.shows {
            Some((was, before)) if was == key && before != on => {
                self.from = self.along(before, now);
                self.since = Some(now);
            }
            Some((was, _)) if was == key => {}
            _ => self.since = None,
        }
        self.shows = Some((key, on));
    }
}

impl<M> Hooks<M> for Toggle {
    type State = ToggleState;

    fn update(
        &mut self,
        state: &mut ToggleState,
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        match event {
            iced::Event::Window(window::Event::RedrawRequested(now)) => {
                let now = frame_time(*now);
                state.take(self.key, self.on, now);
                if let Some(since) = state.since {
                    if now.saturating_duration_since(since) < Kind::Switch.timing().open {
                        next_frame(shell, event);
                    } else {
                        state.since = None;
                    }
                }
                if let Some((_, since)) = state.squeeze {
                    if now.saturating_duration_since(since) < Kind::Switch.timing().open {
                        next_frame(shell, event);
                    } else {
                        state.squeeze = None;
                    }
                }
            }
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                if self.enabled && at.cursor.is_over(at.child) =>
            {
                state.hold(true, moment());
                next_frame(shell, event);
            }
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) if state.held => {
                state.hold(false, moment());
                next_frame(shell, event);
            }
            _ => {}
        }
        super::told_lit(&mut state.lit, at.cursor.is_over(at.child), event, shell);
        child.update(shell);
    }

    fn draw(
        &self,
        state: &ToggleState,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        // Built anew since the last frame, it's drawn where it was until
        // the redraw above starts it moving.
        let on = match state.shows {
            Some((key, on)) if key == self.key => on,
            _ => self.on,
        };
        let now = draw_time();
        let along = state.along(on, now);
        let lit = usize::from(at.cursor.is_over(at.child));
        let [off, over] = self.tracks;
        let bounds = at.child;
        renderer.fill_quad(
            renderer::Quad {
                bounds,
                border: crate::style::edge(
                    between(off.edge, over.edge, along),
                    bounds.height / 2.0,
                ),
                ..Default::default()
            },
            between(off.ground[lit], over.ground[lit], along),
        );
        let side = off.knob;
        let gap = (bounds.height - side) / 2.0;
        let width = side + STRETCH * state.stretched(now);
        renderer.fill_quad(
            renderer::Quad {
                bounds: Rectangle {
                    x: bounds.x + gap + (bounds.width - 2.0 * gap - width) * along,
                    y: bounds.y + gap,
                    width,
                    height: side,
                },
                border: iced::Border::default().rounded(side / 2.0),
                ..Default::default()
            },
            between(off.ink, over.ink, along),
        );
        child(renderer);
    }
}

/// Something on or off on its way from one to the other: which it showed
/// last, how far on it was as that changed, and since when (none once it's
/// there).
#[derive(Default)]
struct Swing {
    shows: Option<bool>,
    from: f32,
    since: Option<Instant>,
}

impl Swing {
    /// How far on it is at `now`, from 0 to 1; as `own` before it's first
    /// drawn.
    fn along(&self, own: bool, now: Instant) -> f32 {
        let to = f32::from(u8::from(self.shows.unwrap_or(own)));
        self.since.map_or(to, |since| {
            self.from + (to - self.from) * shown(since, now, Kind::Switch.timing().open)
        })
    }

    /// Takes in whether it's `on` at `now`, there at once unless it
    /// `moves`: whether it's still on its way.
    fn take(&mut self, on: bool, moves: bool, now: Instant) -> bool {
        if self.shows != Some(on) {
            self.from = self.along(on, now);
            self.since = (moves && self.shows.is_some()).then_some(now);
            self.shows = Some(on);
        }
        let length = Kind::Switch.timing().open;
        self.since = self
            .since
            .filter(|since| now.saturating_duration_since(*since) < length);
        self.since.is_some()
    }
}

/// How long after a press a checkbox that changes is one that was pressed.
const TICKED_BY: Duration = Duration::from_secs(1);

/// `mark`, a checkbox's tick or nothing in its box's room, on its box:
/// filled with `accent` while `ticked`, else an outline of `edge`. Pressed,
/// it goes from one to the other over [`Kind::Switch`]'s time; another
/// row's coming in its place, as a list is searched, shows as it is.
pub fn tick<'a, M: 'a>(
    mark: impl Into<Element<'a, M>>,
    ticked: bool,
    accent: Color,
    edge: Color,
) -> Element<'a, M> {
    let tick = Tick {
        ticked,
        accent,
        edge,
    };
    Wrap::new(mark, tick).into()
}

struct Tick {
    ticked: bool,
    accent: Color,
    edge: Color,
}

#[derive(Default)]
struct TickState {
    swing: Swing,
    /// The last press let go of anywhere, or key that presses.
    pressed: Option<Instant>,
}

/// Whether `event` ends a press, or is a key that makes one.
fn chooses(event: &iced::Event) -> bool {
    use iced::keyboard::{self, Key, key::Named};
    matches!(
        event,
        iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key: Key::Named(Named::Space | Named::Enter),
                ..
            })
    )
}

impl<M> Hooks<M> for Tick {
    type State = TickState;

    fn update(
        &mut self,
        state: &mut TickState,
        event: &iced::Event,
        _at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        if let Some(now) = redraw(event) {
            let pressed = state
                .pressed
                .is_some_and(|at| now.saturating_duration_since(at) < TICKED_BY);
            if state.swing.take(self.ticked, pressed, now) {
                next_frame(shell, event);
            }
        } else if chooses(event) {
            state.pressed = Some(moment());
        }
        child.update(shell);
    }

    fn draw(
        &self,
        state: &TickState,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        let along = state.swing.along(self.ticked, draw_time());
        let part = |color: Color, part: f32| Color {
            a: color.a * part,
            ..color
        };
        renderer.fill_quad(
            renderer::Quad {
                bounds: at.child,
                border: iced::Border {
                    color: part(self.edge, 1.0 - along),
                    width: if along < 1.0 { 1.5 } else { 0.0 },
                    radius: 4.0.into(),
                },
                ..Default::default()
            },
            part(self.accent, along),
        );
        if self.ticked && along < 1.0 {
            let grown = super::come::about(at.child, 0.6 + 0.4 * along);
            renderer.with_transformation(grown, |renderer| child(renderer));
        } else {
            child(renderer);
        }
    }
}

/// `room`, a line's under a tab, with the line of `color` in it while the
/// tab is `chosen`: it grows from its middle as it's chosen, and shrinks
/// back as another is, over [`Kind::Switch`]'s time.
pub fn underline<'a, M: 'a>(
    room: impl Into<Element<'a, M>>,
    chosen: bool,
    color: Color,
) -> Element<'a, M> {
    Wrap::new(room, Underline { chosen, color }).into()
}

struct Underline {
    chosen: bool,
    color: Color,
}

impl<M> Hooks<M> for Underline {
    type State = Swing;

    fn update(
        &mut self,
        state: &mut Swing,
        event: &iced::Event,
        _at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        if let Some(now) = redraw(event)
            && state.take(self.chosen, true, now)
        {
            next_frame(shell, event);
        }
        child.update(shell);
    }

    fn draw(
        &self,
        state: &Swing,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        let along = state.along(self.chosen, draw_time());
        if along > 0.0 {
            let width = at.child.width * along;
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle {
                        x: at.child.x + (at.child.width - width) / 2.0,
                        width,
                        ..at.child
                    },
                    border: iced::Border::default().rounded(1.0),
                    ..Default::default()
                },
                self.color,
            );
        }
        child(renderer);
    }
}

/// Where something stacked up from the window's foot was last drawn, and
/// the way it still has: kept with what it shows ([`follow`]).
#[derive(Clone, Copy, Debug, Default)]
pub struct Placed {
    /// How far its top was over the foot.
    foot: Option<f32>,
    from: Option<(f32, Instant)>,
}

impl Placed {
    /// How far below its place it's drawn at `now`.
    fn off(self, now: Instant) -> f32 {
        self.from.map_or(0.0, |(from, since)| {
            from * (1.0 - shown(since, now, Kind::Popup.timing().open))
        })
    }

    /// Its place's top is `foot` over the window's foot at `now`.
    fn take(self, foot: f32, now: Instant) -> Self {
        let length = Kind::Popup.timing().open;
        let from = match self.foot {
            Some(was) if (was - foot).abs() > 0.5 => Some((foot - was + self.off(now), now)),
            _ => self.from,
        };
        Self {
            foot: Some(foot),
            from: from.filter(|(_, since)| now.saturating_duration_since(*since) < length),
        }
    }
}

/// `child`, one of a stack at the window's foot, sliding over
/// [`Kind::Popup`]'s time to its new place as those under it come and go;
/// a window resized takes it along at once. `placed` keeps where it is.
pub fn follow<'a, M: 'a>(
    child: impl Into<Element<'a, M>>,
    placed: &'a Cell<Placed>,
) -> Element<'a, M> {
    Wrap::new(child, Follow { placed }).into()
}

struct Follow<'a> {
    placed: &'a Cell<Placed>,
}

impl<M> Hooks<M> for Follow<'_> {
    type State = Stateless;

    fn update(
        &mut self,
        _state: &mut Stateless,
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        if let Some(now) = redraw(event) {
            let foot = at.viewport.y + at.viewport.height - at.bounds.y;
            let placed = self.placed.get().take(foot, now);
            self.placed.set(placed);
            if placed.from.is_some() {
                next_frame(shell, event);
            }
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
        let off = self.placed.get().off(draw_time());
        if off == 0.0 {
            child(renderer);
            return;
        }
        renderer.with_transformation(Transformation::translate(0.0, off), |renderer| {
            child(renderer);
        });
    }
}

/// `row`, choices of which one is chosen, with the chosen one's ground of
/// `color` under it, `radius` round, at `place` worked out from the row's
/// own size. When another is chosen it slides there over
/// [`Kind::Switch`]'s time. `key` is what the choices are: others coming in
/// their place show as they are.
pub fn thumb<'a, M: 'a>(
    row: impl Into<Element<'a, M>>,
    place: impl Fn(Size) -> Rectangle + 'a,
    chosen: usize,
    color: Color,
    radius: f32,
    key: u64,
) -> Element<'a, M> {
    Wrap::new(
        row,
        Thumb {
            place: Box::new(place),
            chosen,
            color,
            radius,
            key,
        },
    )
    .into()
}

struct Thumb<'a> {
    place: Box<dyn Fn(Size) -> Rectangle + 'a>,
    chosen: usize,
    color: Color,
    radius: f32,
    key: u64,
}

/// The choice it's under, and, while it slides, from where (in the row's
/// own space) and since when.
#[derive(Default)]
struct ThumbState {
    shows: Option<(u64, usize)>,
    /// Where it was last headed.
    to: Rectangle,
    sliding: Option<(Rectangle, Instant)>,
}

impl ThumbState {
    fn at(&self, to: Rectangle, now: Instant) -> Rectangle {
        let Some((from, since)) = self.sliding else {
            return to;
        };
        let t = shown(since, now, Kind::Switch.timing().open);
        let along = |from: f32, to: f32| from + (to - from) * t;
        Rectangle {
            x: along(from.x, to.x),
            y: along(from.y, to.y),
            width: along(from.width, to.width),
            height: along(from.height, to.height),
        }
    }
}

impl<M> Hooks<M> for Thumb<'_> {
    type State = ThumbState;

    fn update(
        &mut self,
        state: &mut ThumbState,
        event: &iced::Event,
        at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        if let Some(now) = redraw(event) {
            let to = (self.place)(at.child.size());
            match state.shows {
                Some((key, was)) if key == self.key && was != self.chosen => {
                    state.sliding = Some((state.at(state.to, now), now));
                }
                Some((key, _)) if key == self.key => {}
                _ => state.sliding = None,
            }
            state.shows = Some((self.key, self.chosen));
            state.to = to;
            if let Some((_, since)) = state.sliding {
                if now.saturating_duration_since(since) < Kind::Switch.timing().open {
                    next_frame(shell, event);
                } else {
                    state.sliding = None;
                }
            }
        }
        child.update(shell);
    }

    fn draw(
        &self,
        state: &ThumbState,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        let place = state.at((self.place)(at.child.size()), draw_time());
        renderer.fill_quad(
            renderer::Quad {
                bounds: Rectangle {
                    x: at.child.x + place.x,
                    y: at.child.y + place.y,
                    ..place
                },
                border: iced::Border::default().rounded(self.radius),
                ..Default::default()
            },
            self.color,
        );
        child(renderer);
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
            iced::Event::Window(window::Event::RedrawRequested(now)) => frame_time(*now),
            _ => moment(),
        };
        let over = at.cursor.is_over(at.child.expand(PLAY_REACH));
        if over && !state.over && phoenix() && !reduce_motion() {
            state.since = Some(now);
            next_frame(shell, event);
        }
        state.over = over;
        if let Some(since) = state.since {
            if now.saturating_duration_since(since) < self.length {
                next_frame(shell, event);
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
        match self.frame(state.since, draw_time()) {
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

    /// Normal is what each says, exactly; Calm and Quick take longer and
    /// shorter, and what's at once stays so. The wheel follows the hand.
    #[test]
    fn the_speed_chosen_stretches_every_move_but_the_wheels() {
        let kinds = [
            Kind::Popup,
            Kind::Profile,
            Kind::Screen,
            Kind::Panel,
            Kind::Step,
            Kind::Switch,
            Kind::Hover,
            Kind::Menu,
            Kind::Page,
        ];
        let ms = Duration::from_millis;
        for phoenix in [false, true] {
            set_phoenix(phoenix);
            set_speed(Speed::Normal);
            for kind in kinds {
                assert_eq!(kind.timing(), kind.own_timing(), "{kind:?}");
            }
            for (speed, times) in [(Speed::Calm, 1.5), (Speed::Quick, 0.65)] {
                set_speed(speed);
                for kind in kinds {
                    let (shown, own) = (kind.timing(), kind.own_timing());
                    assert_eq!(shown.open, own.open.mul_f32(times), "{kind:?}");
                    assert_eq!(shown.close, own.close.mul_f32(times), "{kind:?}");
                    assert_eq!(shown.open.is_zero(), own.open.is_zero());
                    assert!((shown.from - own.from).abs() < f32::EPSILON);
                }
                assert_eq!(Kind::Wheel.timing(), Kind::Wheel.own_timing());
            }
        }
        set_reduce_motion(true);
        assert_eq!(Kind::Popup.timing().open, Duration::ZERO, "goes before it");
        set_reduce_motion(false);
        set_speed(Speed::Normal);
        assert_eq!(lasts(ms(123)), ms(123));
        set_phoenix(false);
        let kept = [None, Some(0), Some(1), Some(2), Some(9)].map(Speed::at);
        assert_eq!(
            kept,
            [
                Speed::Normal,
                Speed::Calm,
                Speed::Normal,
                Speed::Quick,
                Speed::Normal
            ]
        );
    }

    /// Frames `gaps` µs apart, each asked for by something moving: how far
    /// the time drawn at goes on for each.
    fn steps(clock: &mut FrameClock, start: Instant, gaps: &[u64]) -> Vec<f32> {
        let mut at = start;
        let mut last = clock.frame(at, at);
        gaps.iter()
            .map(|gap| {
                clock.asked = true;
                at += Duration::from_micros(*gap);
                let now = clock.frame(at, at);
                assert_eq!(clock.frame(at, at), now, "one time for a frame");
                assert_eq!(clock.drawn(at + Duration::from_millis(30)), now);
                let step = now.duration_since(last).as_secs_f32() * 1000.0;
                last = now;
                step
            })
            .collect()
    }

    #[test]
    fn frames_told_of_early_and_late_are_drawn_evenly() {
        // 144 Hz, each told of up to 1.5 ms early or late.
        let late = [0_u64, 1500, 200, 1400, 0, 900, 1500, 100];
        let gaps: Vec<u64> = (1..200)
            .map(|frame| 6944 + late[frame % 8] - late[(frame - 1) % 8])
            .collect();
        let steps = steps(&mut FrameClock::new(), Instant::now(), &gaps);
        for step in &steps[50..] {
            assert!((step - 6.944).abs() < 0.5, "{step}");
        }
        let gone: f32 = steps.iter().sum();
        let real = gaps.iter().sum::<u64>() as f32 / 1000.0;
        assert!(
            (gone - real).abs() < 3.5,
            "and keeps time: {gone} of {real}"
        );
    }

    #[test]
    fn a_long_first_frame_skips_none_of_the_movement() {
        let mut clock = FrameClock::new();
        let start = Instant::now();
        let mut gaps = vec![90_000];
        gaps.extend([6944; 200]);
        let steps = steps(&mut clock, start, &gaps);
        assert!(steps[0] < 17.1, "{}", steps[0]);
        for step in &steps[1..] {
            assert!((6.0..8.5).contains(step), "never still nor a leap: {step}");
        }
        assert_eq!(clock.behind, Duration::ZERO, "made up for by and by");
    }

    #[test]
    fn slow_frames_that_go_on_keep_the_movements_length() {
        let steps = steps(&mut FrameClock::new(), Instant::now(), &[40_000; 10]);
        for step in &steps[1..] {
            assert!(*step > 39.0, "{step}");
        }
    }

    #[test]
    fn a_rest_or_a_hidden_window_leaves_the_clock_at_the_real_time() {
        let mut clock = FrameClock::new();
        let start = Instant::now();
        let ms = Duration::from_millis;
        clock.frame(start, start);
        clock.asked = true;
        let held = start + ms(200);
        assert!(clock.frame(held, held) < held);
        assert!(clock.moment(held) < held, "what starts now is on it too");
        // Nothing asked for the next one.
        let rested = held + ms(300);
        assert_eq!(clock.frame(rested, rested), rested);
        clock.asked = true;
        let shown = rested + ms(5000);
        assert_eq!(clock.frame(shown, shown), shown);
    }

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
        turned_back_halfway(Kind::Popup);
        let start = Instant::now();
        let full = Open::part(1.0);
        // Closed all the way, it opens from the start.
        let gone = full.at(Some(start), start + DURATION, Kind::Popup, true);
        assert_eq!(gone, Open::SHUT);
        assert_eq!(
            full.at(None, start, Kind::Popup, true),
            full,
            "not drawn yet"
        );
    }

    /// A card closing never stays whole as the dim round it goes: the window
    /// lit up for a frame or two.
    #[test]
    fn a_card_closing_fades_from_its_first_frame() {
        set_phoenix(true);
        set_menus(true);
        let start = Instant::now();
        for kind in [Kind::Popup, Kind::Profile, Kind::Screen, Kind::Menu] {
            let close = kind.timing().close;
            let at = |part: f32| {
                Open::part(1.0).at(Some(start), start + close.mul_f32(part), kind, true)
            };
            assert_eq!(at(0.0).shows, 1.0);
            for part in [0.1, 0.3, 0.6, 0.9] {
                let open = at(part);
                assert!(open.shows < 1.0, "{kind:?} at {part}: {open:?}");
                assert!((open.shows - open.card).abs() < 1e-3, "{kind:?}: {open:?}");
            }
        }
        set_menus(false);
        set_phoenix(false);
    }

    /// A layer of `kind` closed as it opens, and opened again as it closes,
    /// goes on from where its card and its dim are, all the way.
    fn turned_back_halfway(kind: Kind) {
        let timing = kind.timing();
        let start = Instant::now();
        let turn = start + timing.open / 3;
        let half = Open::SHUT.at(Some(start), turn, kind, false);
        assert!(half.card > 0.1 && half.card < 1.0, "{half:?}");
        assert_eq!(half.at(Some(turn), turn, kind, true), half);
        let again = turn + timing.close / 3;
        let less = half.at(Some(turn), again, kind, true);
        assert!(less.card < half.card && less.dim < half.dim);
        assert_eq!(less.at(Some(again), again, kind, false), less);
        let there = less.at(Some(again), again + timing.open, kind, false);
        assert!((there.card - 1.0).abs() < 1e-3 && (there.dim - 1.0).abs() < 1e-3);
    }

    #[test]
    fn a_dialogs_step_turned_back_comes_from_where_it_had_got() {
        set_phoenix(true);
        let length = Kind::Step.timing().open;
        let start = Instant::now();
        let mut state = SlideState::default();
        state.take(1, start);
        assert_eq!(state.shown(start), 1.0, "the first as it is");
        state.take(2, start);
        assert_eq!(state.from, 1.0, "from the right");
        let half = start + length / 2;
        let left = 1.0 - state.shown(half);
        state.take(1, half);
        assert!((state.from - (left - 1.0)).abs() < 1e-3, "{}", state.from);
        set_phoenix(false);
    }

    #[test]
    fn a_checkbox_and_a_tabs_line_turn_back_from_where_they_are() {
        let length = Kind::Switch.timing().open;
        let start = Instant::now();
        let mut swing = Swing::default();
        assert!(!swing.take(false, true, start), "first seen, at rest");
        assert!(swing.take(true, true, start));
        let half = start + length / 2;
        let along = swing.along(true, half);
        assert!(along > 0.0 && along < 1.0);
        assert!(swing.take(false, true, half));
        assert!((swing.along(false, half) - along).abs() < 1e-3);
        assert!(!swing.take(false, true, half + length), "and rests");
        // Another row's in its place, nothing pressed.
        assert!(!swing.take(true, false, half + length));
        assert_eq!(swing.along(true, half + length), 1.0);
    }

    #[test]
    fn a_held_switch_stretches_and_goes_back_without_a_jump() {
        let start = Instant::now();
        let length = Kind::Switch.timing().open;
        let mut state = ToggleState::default();
        state.hold(true, start);
        assert_eq!(state.stretched(start), 0.0);
        let half = state.stretched(start + length / 2);
        state.hold(false, start + length / 2);
        assert!((state.stretched(start + length / 2) - half).abs() < 1e-3);
        assert_eq!(state.stretched(start + length * 2), 0.0);
    }

    #[test]
    fn a_stacked_card_slides_as_those_under_it_come_and_go() {
        let start = Instant::now();
        let length = Kind::Popup.timing().open;
        let placed = Placed::default().take(100.0, start);
        assert_eq!(placed.off(start), 0.0, "first shown in place");
        // One came under it: it starts lower, where it was.
        let up = placed.take(180.0, start);
        assert_eq!(up.off(start), 80.0);
        let half = start + length / 2;
        let off = up.off(half);
        let down = up.take(100.0, half);
        assert!((down.off(half) - (off - 80.0)).abs() < 1e-3, "no jump");
        let rest = down.take(100.0, half + length);
        assert!(rest.from.is_none() && rest.off(half + length) == 0.0);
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
            from: 1.0,
        };
        assert_eq!(sliding.shown(start), 0.0);
        assert_eq!(sliding.shown(start + Duration::from_millis(190)), 1.0);
        set_phoenix(false);
    }

    #[test]
    fn a_switch_slides_over_when_turned_but_not_when_another_takes_its_place() {
        let start = Instant::now();
        let length = Kind::Switch.timing().open;
        let mut state = ToggleState::default();
        state.take(1, false, start);
        assert_eq!(state.along(false, start), 0.0, "off as it first shows");
        state.take(1, true, start);
        assert_eq!(state.along(true, start), 0.0, "from where it was");
        let half = state.along(true, start + length / 2);
        assert!((half - 0.75).abs() < 1e-3, "eased out: {half}");
        // Turned back half way, it goes back from there.
        state.take(1, false, start + length / 2);
        assert!((state.along(false, start + length / 2) - half).abs() < 1e-3);
        assert_eq!(state.along(false, start + length * 2), 0.0);
        // Another page's switch in its place is just on.
        state.take(2, true, start + length / 2);
        assert_eq!(state.along(true, start + length / 2), 1.0);
    }

    #[test]
    fn a_choices_ground_slides_from_the_one_before() {
        let start = Instant::now();
        let place = |x: f32| Rectangle {
            x,
            y: 0.0,
            width: 40.0,
            height: 30.0,
        };
        let state = ThumbState {
            shows: Some((1, 1)),
            to: place(100.0),
            sliding: Some((place(0.0), start)),
        };
        let length = Kind::Switch.timing().open;
        assert_eq!(state.at(place(100.0), start), place(0.0));
        assert_eq!(state.at(place(100.0), start + length), place(100.0));
        set_reduce_motion(true);
        assert_eq!(state.at(place(100.0), start), place(100.0), "at once");
        set_reduce_motion(false);
    }

    #[test]
    fn a_card_slides_in_rests_and_slides_out() {
        let start = Instant::now();
        let timing = Kind::Popup.timing();
        let mut card = Arrive {
            since: start,
            left: None,
            from: 300.0,
        };
        assert_eq!(card.away(start), 300.0);
        let there = start + timing.open;
        assert!(card.away(there) == 0.0 && !card.moves(there), "at rest");
        // Let go of on its way in, it turns back from there.
        let half = start + timing.open / 2;
        let away = card.away(half);
        card.left = Some(half);
        assert!((card.away(half) - away).abs() < 1e-3);
        assert!(card.away(half + timing.close / 8) > away, "straight out");
        assert!(!card.moves(half + timing.close));
        card.left = Some(there);
        assert!(card.away(there) == 0.0 && card.moves(there));
        let gone = there + timing.close;
        assert!(
            card.away(gone) == 300.0 && !card.moves(gone),
            "out, at rest"
        );
    }

    #[test]
    fn one_seen_going_opens_from_as_far_as_it_is() {
        let start = Instant::now();
        let half = Open::part(0.5);
        let at = |ms| half.at(Some(start), start + ms, Kind::Popup, false);
        assert_eq!(at(Duration::ZERO), half);
        assert_eq!(at(Kind::Popup.timing().open), Open::part(1.0));
        assert_eq!(Open::part(0.0), Open::SHUT);
    }

    #[test]
    fn a_menu_grows_from_the_corner_at_the_pointer_wherever_it_opened() {
        let card = Rectangle {
            x: 100.0,
            y: 200.0,
            width: 80.0,
            height: 120.0,
        };
        let below = pivot(card, Some(Point::new(100.0, 196.0)));
        assert_eq!(below, Point::new(100.0, 200.0));
        // No room under the pointer, it opened over it, and to its left.
        let above = pivot(card, Some(Point::new(190.0, 324.0)));
        assert_eq!(above, Point::new(180.0, 320.0));
        assert_eq!(pivot(card, None), card.center());
    }

    #[test]
    fn menus_and_pages_come_with_a_move_only_while_animated() {
        let menu = Coming {
            key: 1,
            how: Come::Grow(None),
        };
        let page = |key| Coming {
            key,
            how: Come::Rise,
        };
        let start = Instant::now();
        assert!(!menu.take(&mut ComingState::default(), start), "at once");
        set_menus(true);
        let mut state = ComingState::default();
        assert!(menu.take(&mut state, start));
        let length = Kind::Menu.timing().open;
        assert!(length < Duration::from_millis(150));
        assert!(!menu.take(&mut state, start + length), "then it rests");
        let mut state = ComingState::default();
        assert!(!page(1).take(&mut state, start), "the first as it is");
        assert!(page(2).take(&mut state, start), "another rises");
        set_reduce_motion(true);
        assert!(!menu.take(&mut ComingState::default(), start));
        set_reduce_motion(false);
        set_menus(false);
    }

    #[test]
    fn a_button_fades_to_its_lit_face_and_answers_a_press_at_once() {
        let faces = [Color::BLACK, Color::WHITE, Color::from_rgb(1.0, 0.0, 0.0)];
        let button = Lit {
            faces,
            radius: 6.0,
            enabled: true,
        };
        let start = Instant::now();
        let mut state = LitState {
            face: 1,
            fading: Some((faces[0], start)),
            held: false,
        };
        assert_eq!(button.color(&state, start), faces[1], "at once");
        set_phoenix(true);
        assert_eq!(button.color(&state, start), faces[0]);
        assert_eq!(
            button.color(&state, start + Duration::from_millis(130)),
            faces[1]
        );
        state.face = 2;
        assert_eq!(button.color(&state, start), faces[2], "pressed: at once");
        set_phoenix(false);
    }

    /// A switch's ground under the pointer is drawn as it comes and goes,
    /// with no button in it to ask.
    #[test]
    fn a_switch_asks_to_be_drawn_as_the_pointer_comes_and_goes() {
        let track = Track {
            ground: [Color::BLACK, Color::WHITE],
            edge: Color::BLACK,
            ink: Color::WHITE,
            knob: 18.0,
        };
        let room = iced::widget::Space::new().width(40).height(24);
        let switch: Element<'_, ()> = toggle(room, true, true, [track; 2], 1);
        let (on, off) = (Point::new(20.0, 12.0), Point::new(90.0, 12.0));
        let way = [Some(on), Some(off), Some(on), None];
        let size = Size::new(100.0, 40.0);
        assert_eq!(crate::testing::moves(switch, size, &way), [true; 4]);
    }

    #[test]
    fn phoenix_reopens_on_its_own_times() {
        set_phoenix(true);
        for kind in [Kind::Popup, Kind::Profile, Kind::Screen] {
            turned_back_halfway(kind);
        }
        set_phoenix(false);
    }

    #[test]
    fn reduce_motion_shows_everything_at_once() {
        set_reduce_motion(true);
        for kind in [
            Kind::Popup,
            Kind::Screen,
            Kind::Wheel,
            Kind::Panel,
            Kind::Switch,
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
