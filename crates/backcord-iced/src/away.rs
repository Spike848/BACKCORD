//! Whether someone is using BACKCORD, judged as Discord's web client judges
//! it: a key, a click or the wheel in the window counts, a passing pointer
//! doesn't. Once nobody has for [`QUIET`], Discord hears since when
//! (`Action::Inactive`), and goes AFK, so the phone gets notifications,
//! without showing the account idle. Moving pictures play on: only the
//! window's focus and the settings stop them (`pictures::plays`).
//!
//! Input while someone is using it costs no message: the event filter
//! notes the time in [`LAST_USE`], and one timer, due [`QUIET`] after the
//! last check, reads it. Only the first input after going quiet comes as
//! a message, and no timer runs then.

use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use backcord_core::{application::Action, clock::now_ms};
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
    /// The time to let go of what wasn't used for an hour
    /// (`sleep_parts.rs`).
    Rest,
}

/// Whether Discord heard nobody is using BACKCORD.
#[derive(Default)]
pub struct Away {
    pub inactive: bool,
    /// The timer of [`Event::Rest`] runs.
    pub look_due: bool,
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
    LAST_USE.store(now_ms(), Ordering::Relaxed);
    crate::after(QUIET, Message::Away(Event::Check))
}

/// How long nobody has used it.
pub(crate) fn quiet() -> Duration {
    Duration::from_millis(now_ms().saturating_sub(LAST_USE.load(Ordering::Relaxed)))
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Check if app.away.inactive => Task::none(),
        Event::Check => {
            let look = crate::sleep_parts::watch(app);
            let quiet = quiet();
            if quiet < QUIET {
                let check = crate::after(QUIET - quiet, Message::Away(Event::Check));
                return Task::batch([look, check]);
            }
            app.away.inactive = true;
            tell_away(app);
            // Trim Memory When Away, once it has been quiet long enough.
            if app.layout.prefs.trim_memory == Some(true) {
                let trim = crate::after(TRIM_AFTER - QUIET, Message::Away(Event::Trim));
                return Task::batch([look, trim]);
            }
            look
        }
        Event::Rest => crate::sleep_parts::rest(app),
        Event::Trim => {
            let quiet = quiet();
            if app.away.inactive
                && quiet >= TRIM_AFTER
                && app.layout.prefs.trim_memory == Some(true)
            {
                backcord_core::memory::trim();
            }
            Task::none()
        }
        Event::Used => {
            LAST_USE.store(now_ms(), Ordering::Relaxed);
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
                LAST_USE.store(now_ms(), Ordering::Relaxed);
            }
            None
        })
    }
}
