//! Whether someone is using BACKCORD, judged as Discord's web client judges
//! it: a key, a click or the wheel in the window counts, a passing pointer
//! doesn't. Once nobody has for [`QUIET`], Discord hears since when
//! (`Action::Inactive`), and goes AFK, so the phone gets notifications,
//! without showing the account idle; moving pictures hold still until someone is back
//! ([`pictures::plays`]).
//!
//! Input while someone is using it costs no message: the event filter
//! notes the time in [`LAST_USE`], and one timer, due [`QUIET`] after the
//! last check, reads it. Only the first input after going quiet comes as
//! a message, and no timer runs then.

use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use backcord_core::application::Action;
use iced::{Subscription, Task};

use crate::app::{App, Message};

/// How long without input before BACKCORD tells Discord. Discord's shortest
/// AFK timeout that matters is a minute; its timeouts count from the last
/// input, not from this.
pub const QUIET: Duration = Duration::from_secs(15);
/// How long nobody uses BACKCORD before Trim Memory When Away hands its
/// memory back.
const TRIM_AFTER: Duration = Duration::from_secs(5 * 60);

/// When someone last used the window, in Unix milliseconds.
pub(crate) static LAST_USE: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug)]
pub enum Event {
    /// The timer: has it been quiet for long enough?
    Check,
    /// Someone used the window after it went quiet.
    Used,
    /// Trim Memory When Away's timer.
    Trim,
}

/// Whether Discord heard nobody is using BACKCORD.
#[derive(Default)]
pub struct Away {
    pub inactive: bool,
}

/// Now, in Unix milliseconds, as [`LAST_USE`] counts.
pub(crate) fn now_ms() -> u64 {
    now()
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as u64)
}

/// Whether a window event is input Discord's web client counts as someone
/// using it: a key pressed, a button released, or the wheel.
fn is_use(event: &iced::Event) -> bool {
    use iced::{keyboard, mouse};
    matches!(
        event,
        iced::Event::Keyboard(keyboard::Event::KeyPressed { .. })
            | iced::Event::Mouse(
                mouse::Event::ButtonReleased(_) | mouse::Event::WheelScrolled { .. }
            )
    )
}

/// Watches for nobody using BACKCORD, from now.
pub fn watch_away() -> Task<Message> {
    LAST_USE.store(now(), Ordering::Relaxed);
    crate::after(QUIET, Message::Away(Event::Check))
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Check if app.away.inactive => Task::none(),
        Event::Check => {
            let quiet =
                Duration::from_millis(now().saturating_sub(LAST_USE.load(Ordering::Relaxed)));
            if quiet < QUIET {
                return crate::after(QUIET - quiet, Message::Away(Event::Check));
            }
            app.away.inactive = true;
            tell_away(app);
            // Trim Memory When Away, once it has been quiet long enough.
            if app.layout.prefs.trim_memory == Some(true) {
                return crate::after(TRIM_AFTER - QUIET, Message::Away(Event::Trim));
            }
            Task::none()
        }
        Event::Trim => {
            let quiet =
                Duration::from_millis(now().saturating_sub(LAST_USE.load(Ordering::Relaxed)));
            if app.away.inactive
                && quiet >= TRIM_AFTER
                && app.layout.prefs.trim_memory == Some(true)
            {
                backcord_core::memory::trim();
            }
            Task::none()
        }
        Event::Used => {
            LAST_USE.store(now(), Ordering::Relaxed);
            if !app.away.inactive {
                return Task::none();
            }
            app.away.inactive = false;
            tell_away(app);
            Task::batch([app.sync(), crate::after(QUIET, Message::Away(Event::Check))])
        }
    }
}

fn tell_away(app: &mut App) {
    let since = app.away.inactive.then(|| LAST_USE.load(Ordering::Relaxed));
    // Away, Discord goes AFK so the phone gets notifications, and this
    // account's status stays as it was, never idle on its own.
    app.client.dispatch(Action::Inactive {
        since,
        show_idle: false,
    });
}

/// The window's input: noted without a message while someone is using
/// it, and the first once it went quiet as [`Event::Used`].
pub fn away_subscription(app: &App) -> Subscription<Message> {
    if app.away.inactive {
        iced::event::listen_with(|event, _, _| is_use(&event).then_some(Message::Away(Event::Used)))
    } else {
        iced::event::listen_with(|event, _, _| {
            if is_use(&event) {
                LAST_USE.store(now(), Ordering::Relaxed);
            }
            None
        })
    }
}
