//! What the voice plug-ins of settings/pages/mp4_plugins.rs do, on a clock
//! of their own while a call is on: Muted Mic Alert listens to the
//! microphone while it's muted and plays the mute sound when it hears
//! speech; Call Sleep Timer leaves the call when its time is up, a notice
//! a minute before; Input Mode per Channel puts calls in push to talk or
//! voice activity by the rule of the call's channel or server.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::{Duration, Instant};

use backcord_core::application::{Action, AppState};
use backcord_core::meter::InputMeter;
use backcord_core::sounds::Sound;
use backcord_core::voice::Command;
use backcord_iced_kit::i18n::tr;
use iced::{Subscription, Task};

use crate::app::{App, Message};
use crate::layout::InputMode;
use crate::settings::mp4_plugins::{self as page, Mp4};

/// How often they look.
const EVERY: Duration = Duration::from_millis(500);
/// How long before the end Call Sleep Timer says so.
const WARNS: Duration = Duration::from_secs(60);
/// Muted Mic Alert: how long after muting it starts to listen, and the
/// least between two of its sounds.
const SETTLES: Duration = Duration::from_secs(2);
const APART: Duration = Duration::from_secs(4);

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
}

/// Muted Mic Alert's ear.
struct Ear {
    meter: Option<InputMeter>,
    microphone: Option<String>,
    since: Option<Instant>,
    /// Looks in a row that heard speech.
    loud: u8,
    played: Option<Instant>,
}

impl Ear {
    const fn new() -> Self {
        Self {
            meter: None,
            microphone: None,
            since: None,
            loud: 0,
            played: None,
        }
    }

    /// Whether the sound plays at now, the microphone at level since it
    /// was muted at since: after two loud looks in a row, and not too soon
    /// after the last.
    fn hears(&mut self, level: f32, threshold: f32, since: Instant, now: Instant) -> bool {
        if level < threshold || now.saturating_duration_since(since) < SETTLES {
            self.loud = 0;
            return false;
        }
        self.loud = self.loud.saturating_add(1);
        if self.loud < 2
            || self
                .played
                .is_some_and(|played| now.saturating_duration_since(played) < APART)
        {
            return false;
        }
        self.loud = 0;
        self.played = Some(now);
        true
    }
}

/// The level, 0 to 1 over the meter's 60 dB, speech must reach.
fn threshold(level: usize) -> f32 {
    match level {
        0 => 0.75,
        1 => 0.6,
        _ => 0.45,
    }
}

static TIMER: Mutex<Timer> = Mutex::new(Timer::new());
static EAR: Mutex<Ear> = Mutex::new(Ear::new());
/// Input Mode per Channel's rule for the call: 0 none, 1 voice activity,
/// 2 push to talk.
static MODE: AtomicU8 = AtomicU8::new(0);
/// Something above is under way, so the clock ticks once more to end it.
static BUSY: AtomicBool = AtomicBool::new(false);

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Whether calls are in push to talk, global being Voice's Input Mode:
/// the call's rule first.
pub fn push_to_talk(global: bool) -> bool {
    match MODE.load(Ordering::Relaxed) {
        1 => false,
        2 => true,
        _ => global,
    }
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
    let wanted = if page::is_on(prefs, Mp4::InputModePerChannel) && state.voice.active() {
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
        backcord_core::push_to_talk::set_on(wanted.unwrap_or(global));
        BUSY.store(true, Ordering::Relaxed);
    }
}

/// Their clock, while a call is on and one of them is, or one has
/// something to end.
pub fn subscription(app: &App) -> Option<Subscription<Message>> {
    let prefs = &app.layout.prefs;
    let on = [
        Mp4::MutedMicAlert,
        Mp4::SleepTimer,
        Mp4::InputModePerChannel,
    ]
    .into_iter()
    .any(|mp4| page::is_on(prefs, mp4));
    let needed = (on && app.client.state().voice.active()) || BUSY.load(Ordering::Relaxed);
    needed.then(|| iced::time::every(EVERY).map(|_| Message::Mp4Voice(Event::Tick)))
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Tick => tick(app),
    }
}

fn tick(app: &mut App) -> Task<Message> {
    let now = Instant::now();
    let prefs = &app.layout.prefs;
    let voice = &app.client.state().voice;
    let active = voice.active();
    let room = voice.room.as_deref().filter(|_| active);

    let due = {
        let mut timer = lock(&TIMER);
        let timed = room.filter(|_| page::is_on(prefs, Mp4::SleepTimer));
        let lasts = Duration::from_secs(page::sleep_minutes(prefs) * 60);
        timer.step(timed, lasts, now)
    };

    let listens = page::is_on(prefs, Mp4::MutedMicAlert)
        && active
        && voice.muted
        && !voice.deafened
        && crate::call::voice_ready(voice)
        && backcord_core::hardening::mic_refusal(active).is_none();
    let heard = {
        let mut ear = lock(&EAR);
        if listens {
            if ear.meter.is_none() || ear.microphone != voice.microphone {
                ear.meter = Some(InputMeter::start(voice.microphone.as_deref()));
                ear.microphone.clone_from(&voice.microphone);
                ear.since = Some(now);
                ear.loud = 0;
            }
            let level = ear.meter.as_ref().map_or(0.0, InputMeter::level);
            let since = ear.since.unwrap_or(now);
            ear.hears(level, threshold(page::alert_level(prefs)), since, now)
        } else {
            // Lets go of the microphone.
            ear.meter = None;
            ear.since = None;
            false
        }
    };
    let busy = lock(&TIMER).room.is_some() || lock(&EAR).meter.is_some();
    BUSY.store(busy || MODE.load(Ordering::Relaxed) != 0, Ordering::Relaxed);

    let mut tasks = vec![crate::keybinds::watch_keybinds(app)];
    if heard {
        crate::call::play(app, Sound::Mute);
    }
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
    fn the_ear_wants_two_loud_looks_and_keeps_its_sounds_apart() {
        let mut ear = Ear::new();
        let muted = Instant::now();
        let at = |millis: u64| muted + Duration::from_millis(millis);
        // Just muted: the end of a word doesn't count.
        assert!(!ear.hears(0.9, 0.6, muted, at(500)));
        assert!(!ear.hears(0.9, 0.6, muted, at(2_000)));
        assert!(ear.hears(0.9, 0.6, muted, at(2_500)));
        // Still talking: not again at once.
        assert!(!ear.hears(0.9, 0.6, muted, at(3_000)));
        assert!(!ear.hears(0.9, 0.6, muted, at(3_500)));
        assert!(ear.hears(0.9, 0.6, muted, at(7_000)));
        // A quiet look between two loud ones starts the count again.
        let mut ear = Ear::new();
        assert!(!ear.hears(0.9, 0.6, muted, at(3_000)));
        assert!(!ear.hears(0.1, 0.6, muted, at(3_500)));
        assert!(!ear.hears(0.9, 0.6, muted, at(4_000)));
        assert!(ear.hears(0.9, 0.6, muted, at(4_500)));
        assert!(threshold(0) > threshold(1) && threshold(1) > threshold(2));
    }
}
