//! What the voice plug-ins of settings/pages/call_rules_page.rs do, on a clock
//! of their own while a call is on: Call Sleep Timer leaves the call when its time is up, a notice
//! a minute before; Input Mode per Channel puts calls in push to talk or
//! voice activity by the rule of the call's channel or server.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::{Duration, Instant};

use backcord_core::application::{Action, AppState};
use backcord_core::sounds::Sound;
use backcord_core::voice::Command;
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

static TIMER: Mutex<Timer> = Mutex::new(Timer::new());
/// Input Mode per Channel's rule for the call: 0 none, 1 voice activity,
/// 2 push to talk.
static MODE: AtomicU8 = AtomicU8::new(0);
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
    crate::game_rules::push_to_talk(match MODE.load(Ordering::Relaxed) {
        1 => false,
        2 => true,
        _ => global,
    })
}

/// How long until Call Sleep Timer leaves the call, while it runs.
pub fn timer_left() -> Option<Duration> {
    let timer = lock(&TIMER);
    timer
        .ends
        .map(|ends| ends.saturating_duration_since(Instant::now()))
}

/// The timer starts again at the next look.
pub fn restart_timer() {
    *lock(&TIMER) = Timer::new();
}

/// The timer stops for the call it runs for.
pub fn stop_timer() {
    lock(&TIMER).ends = None;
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

/// After each sync: Input Mode per Channel puts the call in its rule's
/// mode, and gives Voice's back once the call or the rule is gone.
pub fn synced(app: &App) {
    let prefs = &app.layout.prefs;
    let state = app.client.state();
    let wanted = if page::is_on(prefs, CallRules::InputModePerChannel) && state.voice.active() {
        state
            .voice
            .room
            .as_deref()
            .and_then(|room| rule(prefs, state, room))
    } else {
        None
    };
    let code = match wanted {
        None => 0,
        Some(false) => 1,
        Some(true) => 2,
    };
    let before = MODE.swap(code, Ordering::Relaxed);
    if code != 0 || before != 0 {
        let global = app.layout.voice.input_mode == InputMode::PushToTalk;
        backcord_core::push_to_talk::set_on(push_to_talk(global));
        BUSY.store(true, Ordering::Relaxed);
    }
}

/// Their clock, while a call is on and one of them is, or one has
/// something to end. A look that finds nothing to do sends no message, which
/// would build the window again twice a second; with Settings open each
/// does, for the time left it shows.
pub fn subscription(app: &App) -> Option<Subscription<Message>> {
    let prefs = &app.layout.prefs;
    let on = [CallRules::SleepTimer, CallRules::InputModePerChannel]
        .into_iter()
        .any(|call_rules| page::is_on(prefs, call_rules));
    let needed = (on && app.client.state().voice.active()) || BUSY.load(Ordering::Relaxed);
    needed.then(|| {
        let looks = iced::time::every(EVERY);
        if app.win.settings.is_open() {
            return looks.map(|_| Message::CallRules(Event::Tick));
        }
        looks
            .with(timed_room(app))
            .filter_map(|(room, _)| due(room.as_deref()).then_some(Message::CallRules(Event::Tick)))
    })
}

/// The call Call Sleep Timer runs for, if it's on.
fn timed_room(app: &App) -> Option<String> {
    let voice = &app.client.state().voice;
    let timed = voice.active() && page::is_on(&app.layout.prefs, CallRules::SleepTimer);
    voice.room.clone().filter(|_| timed)
}

/// Whether a tick has something to do, in the timed call room if any.
fn due(room: Option<&str>) -> bool {
    let mode = MODE.load(Ordering::Relaxed);
    let timer = lock(&TIMER);
    timer.wants(room, Instant::now())
        || mode != WATCHED.load(Ordering::Relaxed)
        // Over: the clock stops.
        || (mode == 0 && timer.room.is_none() && BUSY.load(Ordering::Relaxed))
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Tick => tick(app),
    }
}

fn tick(app: &mut App) -> Task<Message> {
    let now = Instant::now();
    let prefs = &app.layout.prefs;
    let room = timed_room(app);

    let due = {
        let mut timer = lock(&TIMER);
        let lasts = Duration::from_secs(page::sleep_minutes(prefs) * 60);
        timer.step(room.as_deref(), lasts, now)
    };

    let busy = lock(&TIMER).room.is_some();
    let mode = MODE.load(Ordering::Relaxed);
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
            app.client.dispatch(Action::Voice(Command::Leave));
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
