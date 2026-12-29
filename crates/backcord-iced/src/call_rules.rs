//! What the voice plug-ins of settings/pages/call_rules_page.rs do, on a clock
//! of their own while a call is on: Call Sleep Timer leaves the call when its time is up, a notice
//! a minute before; Input Mode per Channel puts calls in push to talk or
//! voice activity by the rule of the call's channel or server.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::{Duration, Instant};

use backcord_core::application::{Action, AppState};
use backcord_core::sounds::Sound;
use backcord_iced_kit::i18n::tr;
use iced::{Subscription, Task};

use crate::app::{App, Message};
use crate::layout::InputMode;
use crate::settings::call_rules_page::{self as page, CallRules};

/// How often they look.
const EVERY: Duration = Duration::from_millis(500);
/// How long before the end Call Sleep Timer says so.
const WARNS: Duration = Duration::from_secs(60);

#[derive(Clone, Debug)]
pub enum Event {
    Tick,
    /// Call Summary's card.
    Summary(crate::call_summary::Event),
}

/// Call Sleep Timer's clock.
#[derive(Debug, Default)]
struct Timer {
    /// The call it runs for.
    room: Option<String>,
    /// When the call ends; none once stopped for this call.
    ends: Option<Instant>,
    warned: bool,
}

/// What the timer asks for at a look.
#[derive(Debug, PartialEq, Eq)]
enum Due {
    Nothing,
    Warn,
    Leave,
}

impl Timer {
    const fn new() -> Self {
        Self {
            room: None,
            ends: None,
            warned: false,
        }
    }

    /// A look at now, in the call room if any, the timer set to lasts.
    fn step(&mut self, room: Option<&str>, lasts: Duration, now: Instant) -> Due {
        let Some(room) = room else {
            *self = Self::new();
            return Due::Nothing;
        };
        if self.room.as_deref() != Some(room) {
            self.room = Some(room.to_owned());
            self.ends = Some(now + lasts);
            self.warned = false;
        }
        let Some(ends) = self.ends else {
            return Due::Nothing;
        };
        let left = ends.saturating_duration_since(now);
        if left.is_zero() {
            self.ends = None;
            Due::Leave
        } else if left <= WARNS && !self.warned {
            self.warned = true;
            Due::Warn
        } else {
            Due::Nothing
        }
    }

    /// Whether a look at now, in the call room if any, would do anything.
    fn wants(&self, room: Option<&str>, now: Instant) -> bool {
        if self.room.as_deref() != room {
            return true;
        }
        self.ends.is_some_and(|ends| {
            let left = ends.saturating_duration_since(now);
            left.is_zero() || (left <= WARNS && !self.warned)
        })
    }
}

/// Call Sleep Timer's clock.
#[cfg(not(test))]
fn timer() -> std::sync::MutexGuard<'static, Timer> {
    static TIMER: Mutex<Timer> = Mutex::new(Timer::new());
    lock(&TIMER)
}

/// The same for the tests, which share one process: each its own.
#[cfg(test)]
fn timer() -> std::sync::MutexGuard<'static, Timer> {
    thread_local! {
        static OWN: &'static Mutex<Timer> = Box::leak(Box::new(Mutex::new(Timer::new())));
    }
    lock(OWN.with(|own| *own))
}

/// Call Sleep Timer's time is up for the call in `room`, for a test.
#[cfg(test)]
pub(crate) fn time_is_up(room: &str) {
    *timer() = Timer {
        room: Some(room.to_owned()),
        ends: Some(Instant::now()),
        warned: true,
    };
}

/// The clock's copy of [`MODE`]: it looks from another thread.
static CLOCK_MODE: AtomicU8 = AtomicU8::new(0);
thread_local! {
    /// Input Mode per Channel's rule for the call: 0 none, 1 voice activity,
    /// 2 push to talk. The window's thread's, the only one that asks which
    /// mode is in force.
    static MODE: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
    /// What Toggle VAD put in the channel rule's place, on the window's
    /// thread, until the call leaves the channel or the rule changes.
    static TOGGLED: std::cell::RefCell<Option<Toggled>> = const { std::cell::RefCell::new(None) };
}

fn put_mode(mode: u8) {
    MODE.set(mode);
    CLOCK_MODE.store(mode, Ordering::Relaxed);
}

struct Toggled {
    room: String,
    /// The rule's own mode, and the one in its place, as [`MODE`]'s.
    rule: u8,
    mode: u8,
}

/// The MODE the keybinds were last watched for.
static WATCHED: AtomicU8 = AtomicU8::new(0);
/// Something above is under way, so the clock ticks once more to end it.
static BUSY: AtomicBool = AtomicBool::new(false);

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Whether calls are in push to talk, global being Voice's Input Mode:
/// the running game's own setting first (`game_rules.rs`), then the call's
/// rule.
pub fn push_to_talk(global: bool) -> bool {
    crate::game_rules::push_to_talk(match MODE.get() {
        1 => false,
        2 => true,
        _ => global,
    })
}

/// Toggle VAD while a game or the channel decides: the mode in force is the
/// other one until the game closes or the call leaves the channel, and no
/// setting changes. False where Voice's Input Mode decides, for it to change.
pub fn toggle(app: &App) -> bool {
    let talks = !push_to_talk(app.layout.voice.input_mode == InputMode::PushToTalk);
    // What was under a game's may be push to talk too.
    if crate::game_rules::toggle(talks)
        && push_to_talk(app.layout.voice.input_mode == InputMode::PushToTalk) == talks
    {
        return true;
    }
    let before = MODE.get();
    let Some(room) = call_room(app.client.state())
        .cloned()
        .filter(|_| before != 0)
    else {
        return false;
    };
    let mode = if talks { 2 } else { 1 };
    TOGGLED.with_borrow_mut(|toggled| {
        let rule = toggled.as_ref().map_or(before, |toggled| toggled.rule);
        *toggled = Some(Toggled { room, rule, mode });
    });
    put_mode(mode);
    true
}

/// How long until Call Sleep Timer leaves the call, while it runs.
pub fn timer_left() -> Option<Duration> {
    let timer = timer();
    timer
        .ends
        .map(|ends| ends.saturating_duration_since(Instant::now()))
}

/// The timer starts again at the next look.
pub fn restart_timer() {
    *timer() = Timer::new();
}

/// The timer stops for the call it runs for.
pub fn stop_timer() {
    timer().ends = None;
}

/// The server a room is in, by its id.
pub fn server_of<'s>(state: &'s AppState, room: &str) -> Option<&'s str> {
    state
        .servers
        .iter()
        .find(|server| server.channels.iter().any(|channel| channel == room))
        .map(|server| server.id.as_str())
}

/// The name of a room or a server, by its id; the id when it's gone.
pub fn place_name(state: &AppState, id: &str) -> String {
    state
        .rooms
        .iter()
        .find(|room| room.id == id)
        .map(|room| room.name.clone())
        .or_else(|| {
            state
                .servers
                .iter()
                .find(|server| server.id == id)
                .map(|server| server.name.clone())
        })
        .unwrap_or_else(|| id.to_owned())
}

/// The rule for a call in room: its own, else its server's.
fn rule(prefs: &crate::layout::Prefs, state: &AppState, room: &str) -> Option<bool> {
    page::input_rule(prefs, room)
        .or_else(|| server_of(state, room).and_then(|server| page::input_rule(prefs, server)))
}

/// The room of the call going on, or of the one Anti-Disconnect is about to
/// join again, which is the same call to whoever is in it.
fn call_room(state: &AppState) -> Option<&String> {
    if state.voice.active() {
        state.voice.room.as_ref()
    } else {
        state.rejoining.as_ref()
    }
}

/// After each sync: Input Mode per Channel puts the call in its rule's
/// mode, and gives Voice's back once the call or the rule is gone.
pub fn synced(app: &App) {
    let prefs = &app.layout.prefs;
    let state = app.client.state();
    let room = call_room(state);
    let wanted = if page::is_on(prefs, CallRules::InputModePerChannel) {
        room.and_then(|room| rule(prefs, state, room))
    } else {
        None
    };
    let code = match wanted {
        None => 0,
        Some(false) => 1,
        Some(true) => 2,
    };
    let code = TOGGLED.with_borrow_mut(|toggled| match toggled {
        Some(own) if own.rule == code && room == Some(&own.room) => own.mode,
        _ => {
            *toggled = None;
            code
        }
    });
    let before = MODE.get();
    put_mode(code);
    if code != 0 || before != 0 {
        let global = app.layout.voice.input_mode == InputMode::PushToTalk;
        backcord_core::push_to_talk::set_on(push_to_talk(global));
        BUSY.store(true, Ordering::Relaxed);
    }
}

/// Their clock, while a call is on and one of them is, or one has
/// something to end. A look that finds nothing to do sends no message, which
/// would build the window again twice a second; with Settings open in a
/// window that shows each does, for the time left there.
pub fn subscription(app: &App) -> Option<Subscription<Message>> {
    let prefs = &app.layout.prefs;
    let on = [CallRules::SleepTimer, CallRules::InputModePerChannel]
        .into_iter()
        .any(|call_rules| page::is_on(prefs, call_rules));
    let needed = (on && call_room(app.client.state()).is_some()) || BUSY.load(Ordering::Relaxed);
    needed.then(|| {
        let looks = iced::time::every(EVERY);
        if app.window_shows() && app.win.settings.is_open() {
            return looks.map(|_| Message::CallRules(Event::Tick));
        }
        looks
            .with(timed_room(app))
            .filter_map(|(room, _)| due(room.as_deref()).then_some(Message::CallRules(Event::Tick)))
    })
}

/// The call Call Sleep Timer runs for, if it's on. One that dropped and is
/// about to be joined again is still the same: its time goes on.
fn timed_room(app: &App) -> Option<String> {
    let timed = page::is_on(&app.layout.prefs, CallRules::SleepTimer);
    call_room(app.client.state()).filter(|_| timed).cloned()
}

/// Whether a tick has something to do, in the timed call room if any.
fn due(room: Option<&str>) -> bool {
    let mode = CLOCK_MODE.load(Ordering::Relaxed);
    let timer = timer();
    timer.wants(room, Instant::now())
        || mode != WATCHED.load(Ordering::Relaxed)
        // Over: the clock stops.
        || (mode == 0 && timer.room.is_none() && BUSY.load(Ordering::Relaxed))
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Tick => tick(app),
        Event::Summary(event) => crate::call_summary::update(app, event),
    }
}

fn tick(app: &mut App) -> Task<Message> {
    let now = Instant::now();
    let prefs = &app.layout.prefs;
    let room = timed_room(app);

    let due = {
        let mut timer = timer();
        let lasts = Duration::from_secs(page::sleep_minutes(prefs) * 60);
        timer.step(room.as_deref(), lasts, now)
    };

    let busy = timer().room.is_some();
    let mode = MODE.get();
    BUSY.store(busy || mode != 0, Ordering::Relaxed);
    WATCHED.store(mode, Ordering::Relaxed);

    let mut tasks = vec![crate::keybinds::watch_keybinds(app)];
    match due {
        Due::Nothing => {}
        Due::Warn => {
            crate::call::play(app, Sound::Mute);
            tasks.push(app.shell.notices.note(
                tr("Call Sleep Timer"),
                tr("BACKCORD leaves this call in a minute.").into(),
            ));
        }
        Due::Leave => {
            app.client.dispatch(Action::LeaveCallByItself);
            tasks.push(app.shell.notices.note(
                tr("Disconnected"),
                tr("Call Sleep Timer's time was up.").into(),
            ));
            tasks.push(app.sync());
        }
    }
    Task::batch(tasks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_timer_warns_a_minute_before_then_leaves_once() {
        let mut timer = Timer::new();
        let start = Instant::now();
        let lasts = Duration::from_secs(15 * 60);
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        assert_eq!(timer.step(Some("a"), lasts, at(0)), Due::Nothing);
        assert_eq!(timer.step(Some("a"), lasts, at(13 * 60)), Due::Nothing);
        assert_eq!(timer.step(Some("a"), lasts, at(14 * 60)), Due::Warn);
        assert_eq!(timer.step(Some("a"), lasts, at(14 * 60 + 1)), Due::Nothing);
        assert_eq!(timer.step(Some("a"), lasts, at(15 * 60)), Due::Leave);
        assert_eq!(timer.step(Some("a"), lasts, at(15 * 60 + 1)), Due::Nothing);
        // Out of the call it forgets, and another call starts it again.
        assert_eq!(timer.step(None, lasts, at(16 * 60)), Due::Nothing);
        assert!(timer.room.is_none());
        assert_eq!(timer.step(Some("b"), lasts, at(17 * 60)), Due::Nothing);
        assert_eq!(timer.ends, Some(at(17 * 60) + lasts));
        // Moving to another channel starts it again too.
        assert_eq!(timer.step(Some("c"), lasts, at(18 * 60)), Due::Nothing);
        assert_eq!(timer.ends, Some(at(18 * 60) + lasts));
    }

    #[test]
    fn a_look_that_does_nothing_sends_no_tick() {
        let mut timer = Timer::new();
        let start = Instant::now();
        let lasts = Duration::from_secs(15 * 60);
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        assert!(!timer.wants(None, at(0)), "no call");
        assert!(timer.wants(Some("a"), at(0)), "a call to time");
        timer.step(Some("a"), lasts, at(0));
        for seconds in [1, 60, 14 * 60 - 1] {
            assert!(!timer.wants(Some("a"), at(seconds)), "{seconds} s in");
        }
        assert!(timer.wants(Some("a"), at(14 * 60)), "to warn");
        assert_eq!(timer.step(Some("a"), lasts, at(14 * 60)), Due::Warn);
        assert!(!timer.wants(Some("a"), at(14 * 60 + 1)));
        assert!(timer.wants(Some("a"), at(15 * 60)), "to leave");
        assert_eq!(timer.step(Some("a"), lasts, at(15 * 60)), Due::Leave);
        assert!(!timer.wants(Some("a"), at(16 * 60)));
        assert!(timer.wants(Some("b"), at(16 * 60)), "another call");
        assert!(timer.wants(None, at(16 * 60)), "out of it");
    }
}
