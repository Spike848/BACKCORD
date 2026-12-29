//! Vim Keys, in Plugins (off at first): with the keys on no field, J and K
//! go to the message below and above, G to the oldest one loaded and
//! Shift+G to the newest, N and Shift+N to the next and last result of the
//! search open, or else unread conversation, R replies, E edits and I
//! writes. They step as the arrows do (`keys.rs`), which go on working. A
//! field has its letters before the window does, so none is taken from
//! what's being written.

use backcord_iced_kit::shared::Shared;
use iced::{
    Task,
    keyboard::{Key, Modifiers},
};

use super::{keys, scroll};
use crate::{
    app::{App, Message},
    layout::Prefs,
    settings::inspect_tools_page::InspectTools,
    shortcuts::Shortcut,
};

/// Whether it's on, for the lists of shortcuts too.
static ON: Shared<bool> = Shared::<bool>::new(false);

pub fn follow(prefs: &Prefs) {
    ON.store(crate::inspect_tools::on(prefs, InspectTools::VimKeys));
}

pub fn on() -> bool {
    ON.load()
}

/// Its rows in the lists of shortcuts, with their keys. R and E are said
/// among a selected message's.
pub const ROWS: [(&str, &[&str]); 7] = [
    ("Next message", &["J"]),
    ("Previous message", &["K"]),
    ("Oldest message loaded", &["G"]),
    ("Newest message", &["Shift", "G"]),
    ("Next search result, or unread conversation", &["N"]),
    (
        "Previous search result, or unread conversation",
        &["Shift", "N"],
    ),
    ("Write a message", &["I"]),
];

/// A key no field took, over the messages; none for one that isn't its own.
/// `text` is what the system writes for it, Caps Lock in it.
pub fn key(
    app: &mut App,
    key: &Key,
    modifiers: Modifiers,
    text: Option<&str>,
) -> Option<Task<Message>> {
    let held = modifiers.command() || modifiers.control() || modifiers.alt() || modifiers.logo();
    let Key::Character(typed) = key else {
        return None;
    };
    if !on()
        || held
        || !crate::app::focus::messages_shown(app)
        || crate::composer::composer_covered(app)
        || talks(app)
    {
        return None;
    }
    let capital = text.map_or(modifiers.shift(), |text| {
        text.chars().any(char::is_uppercase)
    });
    let last = app.timeline.messages.len().checked_sub(1)?;
    let at = keys::keyed_index(app);
    let task = match (typed.to_lowercase().as_str(), capital) {
        ("j", false) => {
            let to = at.map_or_else(|| in_view(app), |at| at + 1);
            keys::step_to(app, to)
        }
        ("k", false) => {
            let to = at.map_or_else(|| in_view(app), |at| at.saturating_sub(1));
            keys::step_to(app, to)
        }
        ("g", false) => keys::step_to(app, 0),
        ("g", true) if app.client.state().detached => {
            keys::leave_messages(app);
            scroll::to_present(app)
        }
        ("g", true) => keys::step_to(app, last),
        ("n", back) => next(app, !back),
        ("r", false) => {
            if at.is_none() {
                let to = in_view(app);
                keys::light(app, to);
            }
            return keys::browse_key(app, key, modifiers).or_else(|| Some(Task::none()));
        }
        ("e", false) => {
            if at.is_none() {
                // As Up does in an empty composer.
                let own = app
                    .timeline
                    .messages
                    .iter()
                    .rposition(|message| message.own && message.can_edit && !message.deleted);
                let Some(own) = own else {
                    return Some(Task::none());
                };
                keys::light(app, own);
            }
            return keys::browse_key(app, key, modifiers).or_else(|| Some(Task::none()));
        }
        ("i", false) => {
            keys::leave_messages(app);
            crate::composer::refocus(app)
        }
        _ => return None,
    };
    Some(task)
}

/// Push to talk's key held in a call isn't a step.
fn talks(app: &App) -> bool {
    let voice = &app.client.state().voice;
    app.talk_pressed && voice.active() && !voice.muted
}

/// The message steps start from: the newest, or while earlier ones are
/// read, the one at the view's top.
fn in_view(app: &App) -> usize {
    let reading = scroll::reading(app).and_then(|(item, _)| {
        app.timeline
            .messages
            .iter()
            .position(|message| message.item == item)
    });
    reading.unwrap_or_else(|| app.timeline.messages.len().saturating_sub(1))
}

/// The next result of the search open beside the chat, or the last one;
/// with none, the next unread conversation.
fn next(app: &mut App, forward: bool) -> Task<Message> {
    if !crate::search::has_results(app) {
        return app.shortcut(Shortcut::Unread(forward));
    }
    let shown = crate::search::step_result(app, if forward { 1 } else { -1 });
    let Some(jump) = crate::search::choose_result(app) else {
        return shown;
    };
    // The steps go on from it, where it's among the messages loaded.
    let to = match &jump {
        Message::Search(crate::search::Event::Jump(room, item))
            if app.client.state().selected.as_ref() == Some(room) =>
        {
            let mut messages = app.timeline.messages.iter();
            messages.position(|message| message.item == *item)
        }
        _ => None,
    };
    keys::leave_messages(app);
    if let Some(to) = to {
        keys::light(app, to);
    }
    Task::batch([shown, app.update(jump)])
}
