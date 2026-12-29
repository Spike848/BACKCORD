//! Reading mode: the conversation alone, larger, with no list at its sides,
//! turned on and off by F9 (`shortcuts.rs`). It lasts until F9 again or the
//! window's end: neither it nor its zoom is ever written.
//!
//! The window turns under a veil, as for a theme (`widgets::veil`), so its
//! lists go and its text grows in one drawing behind it.

use std::time::Duration;

use backcord_core::application::Action;
use iced::Task;

use crate::{
    app::{App, Message},
    layout::Reading,
    widgets::{motion, veil},
};

/// How many times larger everything is while reading, as far as the
/// window has room.
const LARGER: f32 = 1.3;

/// The turn under way and the zoom to go back to.
#[derive(Default)]
pub struct State {
    turn: Option<Turn>,
    /// The turn the next step is for: an older one's step does nothing.
    count: u64,
    /// The level before, and the one it became.
    zoom: Option<(f32, f32)>,
}

struct Turn {
    veil: veil::Veil,
    /// Pressed again as the veil lifted: turned once more at its end.
    again: bool,
}

#[derive(Clone, Copy, Debug)]
pub enum Event {
    /// The veil is down, or gone.
    Step(u64),
}

/// The veil over the window while it turns.
pub fn veil(app: &App) -> Option<veil::Veil> {
    app.reading.turn.as_ref().map(|turn| turn.veil)
}

/// F9: into Reading mode, or out of it.
pub fn toggle(app: &mut App) -> Task<Message> {
    if app.shell.unseen || app.lock.locked || !veil::moves() {
        app.reading.turn = None;
        return turn(app, !app.layout.reading.on);
    }
    let ground = crate::access::theme_ground(&app.theme_solid);
    match &mut app.reading.turn {
        // Still coming down: nothing changed yet, and nothing does.
        Some(turn) if !turn.veil.lifting() => {
            let (back, left) = turn.veil.turned_back();
            turn.veil = back;
            step_in(app, left)
        }
        Some(turn) => {
            turn.again = !turn.again;
            Task::none()
        }
        None => {
            app.reading.turn = Some(Turn {
                veil: veil::Veil::falls(ground),
                again: false,
            });
            step_in(app, veil::FALLS)
        }
    }
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    let Event::Step(count) = event;
    if count != app.reading.count {
        return Task::none();
    }
    let Some(under) = app.reading.turn.take() else {
        return Task::none();
    };
    if under.veil.lifting() {
        return if under.again {
            toggle(app)
        } else {
            Task::none()
        };
    }
    let turned = turn(app, !app.layout.reading.on);
    app.reading.turn = Some(Turn {
        veil: under.veil.lifts(),
        ..under
    });
    Task::batch([turned, step_in(app, veil::LIFTS)])
}

/// The veil's next step once it's still, with a few frames to spare.
fn step_in(app: &mut App, moves: Duration) -> Task<Message> {
    const SPARE: Duration = Duration::from_millis(60);
    app.reading.count += 1;
    crate::after(
        motion::lasts(moves) + SPARE,
        Message::Reading(Event::Step(app.reading.count)),
    )
}

/// The window in Reading mode, or as it was before it.
fn turn(app: &mut App, on: bool) -> Task<Message> {
    let before = std::mem::replace(
        &mut app.layout.reading,
        Reading {
            on,
            ..Reading::default()
        },
    );
    // A member list opened over the chat in a narrow window.
    app.roster.over = false;
    let zoomed = if on {
        let level = app.shell.zoom;
        zoom_to(app, level)
    } else {
        match app.reading.zoom.take() {
            // Another level since, as the system's text size, stays.
            Some((level, set)) if (app.shell.zoom - set).abs() < f32::EPSILON => app.zoom_to(level),
            _ => Task::none(),
        }
    };
    if before.panel_raised {
        app.client.dispatch(Action::ShowProfilePanel(false));
    }
    Task::batch([zoomed, app.sync(), app.ask()])
}

/// Zooms to `level` without keeping it, or while reading to as much larger
/// than it as everything is then.
pub fn zoom_to(app: &mut App, level: f32) -> Task<Message> {
    if !app.layout.reading.on {
        return app.zoom_to(level);
    }
    let zoomed = app.zoom_to(level * LARGER);
    app.reading.zoom = Some((level, app.shell.zoom));
    zoomed
}

/// The level the window has when it isn't reading.
pub fn usual_zoom(app: &App) -> f32 {
    match app.reading.zoom {
        Some((level, _)) if app.layout.reading.on => level,
        _ => app.shell.zoom,
    }
}

/// The zoom's keys changed the level to `next`: whether that's Reading
/// mode's own, which goes with it and isn't kept.
pub fn zoomed(app: &mut App, next: f32) -> bool {
    match &mut app.reading.zoom {
        Some((_, set)) if app.layout.reading.on => {
            *set = next;
            true
        }
        _ => false,
    }
}
