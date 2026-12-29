//! The keyboard's way through the messages (docs/chat-ui.md): Shift+Tab in the
//! composer moves into the messages at the newest, lit with its hover bar
//! as the pointer would; the arrows, Page Up and Down, Home and End step;
//! Enter (or the Menu key, or Shift+F10) opens its menu, + reacts, R
//! replies, E edits one's own, Delete deletes, C copies its text, F
//! forwards, Alt+Enter marks a Discord message unread, Tab goes among what's
//! in it (`App::message_key`), and Escape goes back to the composer. While it
//! steps the window's focus is on nobody, so the keys come here. Vim Keys'
//! are in `vim.rs`.

use std::sync::Arc;

use backcord_core::{
    application::Action,
    chat::{ChatMessage, Delivery},
};
use iced::{
    Task,
    keyboard::{self, Key, key::Named},
    widget::operation,
};

use crate::{
    app::{App, Message, NOBODY},
    menus::MenuAct,
};

/// Shift+Tab in the composer: the newest message is the one stepped on.
pub fn step_into_messages(app: &mut App) -> Task<Message> {
    let Some(last) = app.timeline.messages.len().checked_sub(1) else {
        return Task::none();
    };
    Task::batch([operation::focus(NOBODY), step_to(app, last)])
}

/// The message stepped on, by its place, while there is one.
pub(super) fn keyed_index(app: &App) -> Option<usize> {
    let item = app.keyed.as_ref()?;
    app.timeline
        .messages
        .iter()
        .position(|message| message.item == *item)
}

pub(super) fn step_to(app: &mut App, index: usize) -> Task<Message> {
    let index = index.min(app.timeline.messages.len().saturating_sub(1));
    if !light(app, index) {
        return Task::none();
    }
    crate::edit::reveal_row(app, index)
}

/// Makes the message at `index` the one stepped on, where it is; false with
/// none there.
pub(super) fn light(app: &mut App, index: usize) -> bool {
    let Some(message) = app.timeline.messages.get(index) else {
        return false;
    };
    app.keyed = Some(message.item.clone());
    app.timeline.keyed_press = app.pressed.get();
    app.pointed.message = Some(crate::timeline::row_item(app, index));
    tell_message(app, index);
    true
}

/// Tells a screen reader the message stepped on, in place of the last one.
fn tell_message(app: &App, index: usize) {
    let desktop = crate::desktop::desktop();
    if app.lock.locked || !desktop.reader_listens() {
        return;
    }
    if let Some(words) = read_out(app, index) {
        desktop.tell_reader(&words, true);
    }
}

/// The most new messages read at once; more, as a connection that comes back
/// brings, are counted, and the last of them read.
const MOST_READ: usize = 3;

#[cfg(test)]
thread_local! {
    /// What this test's thread was told of new messages: no reader listens
    /// in a test, which goes on as if one did.
    pub(crate) static TOLD: std::cell::RefCell<Vec<String>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Accessibility's "Read new messages to a screen reader": those that came
/// into the open conversation since it had `old`, after what the reader is
/// saying. Nothing's looked for while it's off or none listens.
pub(crate) fn tell_new(app: &App, old: &[Arc<ChatMessage>]) {
    if !app.layout.prefs.read_new_messages || app.lock.locked || !app.shell.focused {
        return;
    }
    let desktop = crate::desktop::desktop();
    if !(cfg!(test) || desktop.reader_listens()) || crate::call::dm::screen_over(app) {
        return;
    }
    if let Some(words) = new_words(app, old) {
        #[cfg(test)]
        TOLD.with_borrow_mut(|told| told.push(words.clone()));
        desktop.tell_reader(&words, false);
    }
}

/// What [`tell_new`] says; none in a conversation that's muted, or whose
/// server is, nor while Password Protect or the age or spoiler gate shows in
/// place of its messages, or when only this account's own or blocked
/// people's messages came.
pub(crate) fn new_words(app: &App, old: &[Arc<ChatMessage>]) -> Option<String> {
    let state = app.client.state();
    let room = state.selected_room()?;
    // By the channel, not the list it was opened from: one of the Favorites
    // is its server's too.
    let of = backcord_core::discord::parse_room(&room.id)
        .map(|(guild, _)| backcord_core::discord::server_id(guild));
    let server_muted = state.servers.iter().any(|server| {
        server.muted && (of.as_ref() == Some(&server.id) || server.channels.contains(&room.id))
    });
    if room.muted
        || server_muted
        || crate::look_more::locks_room(app, room)
        || crate::age_gate::up(app.ctx())
    {
        return None;
    }
    let messages = &app.timeline.messages;
    let place = |before: &Arc<ChatMessage>| messages.iter().rposition(|now| now.id == before.id);
    // After the last one that was there: someone else's if any is, as one of
    // this account's still being sent stays under those that come.
    let last = old
        .iter()
        .rev()
        .filter(|message| !message.own)
        .find_map(place)
        .or_else(|| old.iter().rev().find_map(place))?;
    let came: Vec<usize> = (last + 1..messages.len())
        .filter(|&index| !messages[index].own && !messages[index].blocked)
        .collect();
    let mut parts = Vec::new();
    let count = came.len();
    if count > MOST_READ {
        parts.push(backcord_iced_kit::i18n::t(format!("{count} new messages")));
    }
    let read = &came[count.saturating_sub(MOST_READ)..];
    parts.extend(read.iter().filter_map(|&index| read_out(app, index)));
    (!parts.is_empty()).then(|| parts.join(". "))
}

/// A message as a screen reader is told it: who wrote it and when, its
/// text, files, poll and reactions. What the timeline covers (a blocked
/// person's message, Stream Proof's, a spoiler) isn't told until it's shown.
pub(crate) fn read_out(app: &App, index: usize) -> Option<String> {
    use backcord_iced_kit::i18n::{t, tr};
    let message = app.timeline.messages.get(index)?;
    let look = app.timeline.looks.get(index)?;
    let prefs = &app.layout.prefs;
    let shown = |key: &str| app.timeline.revealed.contains(key);
    if message.blocked && !shown(&crate::message::blocked_key(&message.item)) {
        return Some(tr("Blocked message.").to_owned());
    }
    // A notice's words name its author.
    if message.notice.is_some() {
        return Some(format!("{}. {}", look.body.body.plain(), look.time));
    }
    let mut parts = vec![format!("{}, {}", message.author, look.time)];
    let cover = |key: &str| crate::message::cover_key(&message.item, key);
    let covered = if app.stream_hidden() && !shown(&crate::stream_proof::reveal_key(&message.item))
    {
        Some(tr("Hidden by Stream Proof. Click to show it."))
    } else if !message.own
        && backcord_core::extras::content_warned(&message.body)
        && !shown(&cover("cw"))
    {
        Some(tr("Hidden by Content Warning. Click to show it."))
    } else if crate::mention_shield::covers(prefs, message) && !shown(&cover("shield")) {
        Some(tr("Hidden by Mass Mention Shield. Click to show it."))
    } else {
        None
    };
    if let Some(covered) = covered {
        parts.push(covered.to_owned());
        return Some(parts.join(". "));
    }
    if message.deleted {
        parts.push(tr("Message deleted").to_owned());
    }
    if let Some(reply) = &message.reply
        && !reply.author.is_empty()
    {
        parts.push(format!("{}{}", tr("Replying to "), reply.author));
    }
    let uncovered = crate::message::spoilers_shown(
        prefs,
        &app.client.app,
        app.client.state().selected.as_deref(),
    );
    let text = if uncovered {
        backcord_core::chat::notification_text(&message.body)
    } else {
        backcord_core::chat::notification_text(&message.quoted())
    };
    if !text.trim().is_empty() {
        parts.push(text.trim().to_owned());
    }
    if message.edited {
        parts.push(tr("Edited").to_owned());
    }
    if message.voice.is_some() {
        parts.push(tr("Voice message").to_owned());
    } else {
        parts.extend(message.attachments.iter().map(|file| {
            if file.spoiler && !uncovered {
                tr("Spoiler").to_owned()
            } else {
                t(format!("Attachment: {}", file.name))
            }
        }));
    }
    if let Some(poll) = &message.poll {
        parts.push(format!("{}: {}", tr("Poll"), poll.question));
    }
    if prefs.reactions.unwrap_or(true) && !message.reactions.is_empty() {
        let reactions: Vec<String> = message
            .reactions
            .iter()
            .map(|reaction| {
                let name = backcord_core::emoji::shortcode(&reaction.key);
                let name = name.trim_matches(':').replace('_', " ");
                format!("{name} {}", reaction.count + reaction.burst)
            })
            .collect();
        parts.push(format!("{}: {}", tr("Reactions"), reactions.join(", ")));
    }
    Some(parts.join(". "))
}

/// Stops stepping, as Escape or the composer taking the keys does.
pub fn leave_messages(app: &mut App) {
    if app.keyed.take().is_some() {
        app.pointed.message = None;
    }
}

/// A press anywhere but on the messages takes the keys from them: what was
/// pressed has them now, and the edge would mark a message they've left.
pub fn follow_press(app: &mut App) {
    if app.keyed.is_none() {
        return;
    }
    let at = app.pressed.get();
    if at != app.timeline.keyed_press && !app.timeline.place.get().contains(at) {
        leave_messages(app);
    }
}

/// A key while stepping through the messages; none for one it leaves.
pub fn browse_key(
    app: &mut App,
    key: &Key,
    modifiers: keyboard::Modifiers,
) -> Option<Task<Message>> {
    let index = keyed_index(app)?;
    let named = match key {
        Key::Named(named) => Some(*named),
        _ => None,
    };
    let last = app.timeline.messages.len().saturating_sub(1);
    let step = match named {
        Some(Named::ArrowUp) => Some(index.saturating_sub(1)),
        Some(Named::ArrowDown) => Some(index + 1),
        Some(Named::PageUp) => Some(index.saturating_sub(5)),
        Some(Named::PageDown) => Some(index + 5),
        Some(Named::Home) => Some(0),
        Some(Named::End) => Some(last),
        _ => None,
    };
    if let Some(to) = step {
        return Some(step_to(app, to));
    }
    if named == Some(Named::Escape) {
        leave_messages(app);
        return Some(crate::composer::refocus(app));
    }
    let message = app.timeline.messages.get(index)?.clone();
    if message.deleted || message.delivery != Delivery::default() {
        return None;
    }
    let item = message.item.clone();
    let at = crate::message::hover_bar::bar_menu_at(app.ctx(), index);
    let writes = crate::composer::composer_look(app.ctx()).enabled;
    let letter = match key.as_ref() {
        Key::Character(text) => text.to_lowercase(),
        _ => String::new(),
    };
    let act =
        |app: &mut App, act: MenuAct| Some(crate::menus::act(app, act, item.clone(), at, None));
    match (named, letter.as_str()) {
        (Some(Named::Enter), _) if modifiers.alt() => {
            if app.client.app.marks_unread(&item) {
                app.client.dispatch(Action::MarkUnread(item.clone()));
            }
            Some(app.sync())
        }
        (Some(Named::Enter | Named::ContextMenu), _) => {
            Some(crate::menus::open_menu(app, index, at))
        }
        (Some(Named::F10), _) if modifiers.shift() => Some(crate::menus::open_menu(app, index, at)),
        // Ctrl with + is the zoom's.
        (_, "+" | "=")
            if message.can_react
                && !modifiers.command()
                && crate::menus::adds_reactions(app, index) =>
        {
            act(app, MenuAct::AddReaction)
        }
        (_, "r") if message.can_reply && writes && !modifiers.command() => {
            leave_messages(app);
            act(app, MenuAct::Reply)
        }
        (_, "e") if message.own && message.can_edit && writes => {
            leave_messages(app);
            act(app, MenuAct::Edit)
        }
        // Also where nothing can be written, as a locked thread.
        (Some(Named::Delete | Named::Backspace), _) if message.can_delete => {
            act(app, MenuAct::Delete)
        }
        // Copying leaves the keys where they are.
        (_, "c") if !message.body.is_empty() => Some(iced::clipboard::write(message.as_text())),
        // Ctrl+F is the search's.
        (_, "f")
            if message.can_forward
                && !modifiers.command()
                && crate::forward::allowed(app.client.state()) =>
        {
            act(app, MenuAct::Forward)
        }
        _ => None,
    }
}
