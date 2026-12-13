//! Status Cycler, in Extra Features: one's Discord custom status changes
//! to the next of the statuses listed, every so often (a minute at least,
//! not to look like a selfbot), round and round while it's on.

use std::{
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};

use iced::{Subscription, Task};

use crate::app::{App, Message};

/// The intervals to choose from, in minutes; five unless chosen.
pub const MINUTES: [u64; 5] = [1, 2, 5, 10, 30];
const DEFAULT_MINUTES: u64 = 5;
/// The most statuses it cycles, and the longest each may be (Discord's).
pub const MOST: usize = 20;
pub const LONGEST: usize = 128;

/// The next status's place in the list.
static NEXT: AtomicUsize = AtomicUsize::new(0);

#[derive(Clone, Debug)]
pub enum Event {
    /// The dialog's field, and Add.
    Draft(String),
    Add,
    /// Time for the next status.
    Tick,
}

/// The statuses kept, while it's on and has some.
fn statuses(app: &App) -> Option<&[String]> {
    let prefs = &app.layout.prefs;
    prefs
        .status_cycler
        .unwrap_or(false)
        .then_some(prefs.status_cycler_statuses.as_deref()?)
        .filter(|statuses| !statuses.is_empty())
}

/// How often it changes, never under a minute.
pub fn every(prefs: &crate::layout::Prefs) -> Duration {
    Duration::from_secs(
        prefs
            .status_cycler_minutes
            .unwrap_or(DEFAULT_MINUTES)
            .max(1)
            * 60,
    )
}

pub fn subscription(app: &App) -> Option<Subscription<Message>> {
    statuses(app)?;
    Some(iced::time::every(every(&app.layout.prefs)).map(|_| Message::StatusCycler(Event::Tick)))
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Draft(typed) => {
            if let Some(settings) = app.win.settings.get_mut() {
                settings.status_draft = typed.chars().take(LONGEST).collect();
            }
        }
        Event::Add => {
            let Some(settings) = app.win.settings.get_mut() else {
                return Task::none();
            };
            let statuses = app
                .layout
                .prefs
                .status_cycler_statuses
                .get_or_insert_with(Vec::new);
            // A full list keeps the draft, rather than losing what was typed.
            let typed = settings.status_draft.trim();
            if typed.is_empty() || statuses.len() >= MOST {
                return Task::none();
            }
            statuses.push(typed.to_owned());
            settings.status_draft.clear();
            let kept = statuses.clone();
            crate::layout::store(app.client.root(), "status_cycler_statuses", kept);
        }
        Event::Tick => {
            let Some(statuses) = statuses(app) else {
                return Task::none();
            };
            let at = NEXT.fetch_add(1, Ordering::Relaxed) % statuses.len();
            let text = statuses[at].clone();
            app.client
                .dispatch(backcord_core::application::Action::CycleStatus(text));
        }
    }
    Task::none()
}
