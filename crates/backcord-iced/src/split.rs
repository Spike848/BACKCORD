//! Side by Side (Plugins): two conversations in one window. "Open beside"
//! in a channel's or DM's menu keeps it at the right of the open one, in
//! the place a thread shows in (`thread.rs`), with that timeline and
//! composer: its own scroll, draft, reply and files.
//!
//! Which conversation is kept is the core's (`AppState::split`), as is
//! where it may show (`AppState::can_split`): a channel beside its server's
//! others, a DM beside another. This says whether the window has room for
//! it and may show it, and keeps it in `layout.json` for the next start.
//! With none kept, that's one look after each message. See
//! docs/split-chat.md.

use backcord_core::application::Action;
use iced::{Task, widget::operation};

use crate::{
    app::{App, Message},
    composer::Writing,
    layout::Prefs,
};

/// Whether the plug-in is on: off unless turned on.
pub fn on(prefs: &Prefs) -> bool {
    prefs.split_chat.unwrap_or(false)
}

/// Whether `room`'s menu offers Open beside: not while it's there already.
pub fn offers(app: &App, room: &str) -> bool {
    let state = app.client.state();
    on(&app.layout.prefs)
        && !crate::chatwin::is_child()
        && state.can_split(room)
        && !(state.split_shown() && state.split.as_deref() == Some(room))
        && !folds(app, room)
}

/// Shows `room` beside the open conversation; the keys go to its composer.
pub fn open(app: &mut App, room: &str) -> Task<Message> {
    if !offers(app, room) {
        return Task::none();
    }
    app.client.dispatch(Action::OpenBeside(room.to_owned()));
    app.composer.writing_last = Writing::Aside;
    Task::batch([app.sync(), operation::focus(crate::thread::COMPOSER)])
}

/// Whether `room` can't show beside now: the plug-in is off, the window is
/// too small, or it or the open one asks something first (an age, a
/// password), which only the open conversation has room to ask.
fn folds(app: &App, room: &str) -> bool {
    !on(&app.layout.prefs)
        || crate::conversation::narrow(app.window.width, &app.layout)
        || crate::age_gate::up(app.ctx())
        || asks_first(app, room)
}

/// Whether opening `room` asks something first: an age, a password, or
/// whether its spoilers may show. Until it's answered nothing of it shows.
pub fn asks_first(app: &App, room: &str) -> bool {
    let state = app.client.state();
    app.client.app.age_gated(room)
        || state.room(room).is_some_and(|room| {
            crate::age_gate::asks(state, room, &app.layout)
                || crate::look_more::locks_room(app, room)
                // A thread is as locked as its channel.
                || room
                    .parent
                    .as_deref()
                    .and_then(|parent| state.room(parent))
                    .is_some_and(|parent| crate::look_more::locks_room(app, parent))
        })
}

/// After each message: keeps the conversation beside for the next start,
/// and has the core fold it away or bring it back.
pub fn settle(app: &mut App) -> Task<Message> {
    let state = app.client.state();
    if state.split.is_none() && app.layout.split_chat_room.is_none() {
        return Task::none();
    }
    if state.split != app.layout.split_chat_room {
        app.layout.split_chat_room.clone_from(&state.split);
        crate::layout::store(
            app.client.root(),
            "split_chat_room",
            &app.layout.split_chat_room,
        );
    }
    // A minimized window has no width: what shows stays as it was.
    let Some(room) = state.split.as_deref().filter(|_| !app.shell.minimized) else {
        return Task::none();
    };
    let folded = folds(app, room);
    if folded == state.split_folded {
        return Task::none();
    }
    app.client.dispatch(Action::FoldSplit(folded));
    app.sync()
}
