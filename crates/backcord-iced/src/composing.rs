//! The plug-ins for writing and messages in the window (their settings are
//! `settings/pages/composing.rs`): Quick Reply's steps through the
//! messages, Message Click Actions' double click and click to delete,
//! Silent Message Toggle's bell and Scheduled Messages' calendar beside the
//! composer, Schedule Message's dialog and the question about what came due
//! while BACKCORD was closed; and Add Attachments' files on an edit, which
//! is no plug-in but how an edit of a Discord message works.

use std::{path::PathBuf, sync::Arc};

use backcord_core::{
    application::{Action, Compose, SCHEDULE_DELAYS, ScheduleAction, ScheduleDialog},
    chat::{ChatMessage, Delivery},
    network::Network,
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length, Subscription, Task,
    keyboard::{self, key::Named},
    widget::{column, operation, row, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message},
    controls::{Kind, action, choices_within},
    ctx::Ctx,
    dialog::buttons,
    form::{self, switch},
    pictures::Icon,
};

/// Schedule Message's fields' ids.
pub const SCHEDULE_TEXT: &str = "schedule-text";
const SCHEDULE_DATE: &str = "schedule-date";
const SCHEDULE_TIME: &str = "schedule-time";
/// Its width.
const WIDTH: f32 = 460.0;

/// The delays Schedule Message offers, as [`SCHEDULE_DELAYS`] has them.
const DELAY_NAMES: [&str; 5] = ["5 minutes", "30 minutes", "1 hour", "3 hours", "1 day"];

#[derive(Clone, Debug)]
pub enum Event {
    /// Message Click Actions: a message double-clicked, or clicked with
    /// Backspace or Delete held, by its item; those keys going down or up.
    DoubleRow(Arc<str>),
    DeleteRow(Arc<str>),
    DeleteHeld(bool),
    /// Silent Message Toggle's bell.
    ToggleSilent,
    /// Scheduled Messages: the dialogs' and the lists' buttons, and the
    /// clock while one waits.
    Schedule(ScheduleAction),
    ScheduleTick,
    /// Add Attachments: the edit's + opens the file dialog, the files it
    /// chose for the edit of that message, and one of them taken off again.
    EditAttach,
    EditAttached(String, Vec<PathBuf>),
    EditUnattach(usize),
}

/// The message a scheduled message's button sends.
pub fn schedule(action: ScheduleAction) -> Message {
    Message::Composing(Event::Schedule(action))
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::DoubleRow(item) => double_click(app, &item),
        Event::DeleteRow(item) => {
            app.client.dispatch(Action::DeleteNow(item.to_string()));
            app.sync()
        }
        Event::DeleteHeld(held) => {
            app.timeline.delete_held = held;
            Task::none()
        }
        Event::ToggleSilent => {
            let on = !app.client.state().silent_send;
            app.client.dispatch(Action::SilentSend(on));
            Task::batch([app.sync(), crate::composer::refocus(app)])
        }
        Event::Schedule(action) => {
            let sets = matches!(action, ScheduleAction::Set);
            if sets && crate::saved_replies::held_from_schedule(app) {
                return app.sync();
            }
            // Secret Guard looks in a message as it's scheduled.
            if matches!(action, ScheduleAction::Set)
                && let Some(asks) = crate::sendguard::gate(
                    app,
                    crate::sendguard::Target::Schedule,
                    Default::default(),
                )
            {
                return asks;
            }
            let opens = matches!(action, ScheduleAction::Open | ScheduleAction::Edit(_));
            let dialog = app.client.state().scheduled.dialog.as_ref();
            let room = dialog.map(|dialog| dialog.room.clone());
            let was_open = room.is_some();
            app.client.dispatch(Action::Schedule(action));
            let synced = app.sync();
            let open = app.client.state().scheduled.dialog.is_some();
            if sets
                && !open
                && let Some(room) = room
            {
                crate::saved_replies::scheduled(app, &room);
            }
            if opens && open {
                return Task::batch([synced, operation::focus(SCHEDULE_TEXT)]);
            }
            if was_open && !open {
                return Task::batch([synced, crate::composer::refocus(app)]);
            }
            synced
        }
        Event::ScheduleTick => {
            app.client.dispatch(Action::Schedule(ScheduleAction::Due));
            app.sync()
        }
        Event::EditAttach => {
            let Some(item) = app.client.state().edit().map(|edit| edit.item.clone()) else {
                return Task::none();
            };
            crate::uploads::pick_files(
                move |files| Message::Composing(Event::EditAttached(item.clone(), files)),
                Message::Nothing,
            )
        }
        Event::EditAttached(item, files) => {
            // Another message may be edited by now, or none: its edit
            // doesn't take the files.
            let edited = app.client.state().edit();
            if edited.is_none_or(|edit| edit.item != item) {
                return Task::none();
            }
            app.client.dispatch(Action::AddEditFiles(files));
            Task::batch([app.sync(), operation::focus(crate::composer::EDIT)])
        }
        Event::EditUnattach(at) => {
            app.client.dispatch(Action::RemoveEditAdded(at));
            app.sync()
        }
    }
}

/// Quick Reply: Ctrl+Up or Ctrl+Down, the message above or below the one
/// the reply being written answers to reply to, lit as the reply's is and
/// brought into view, the keys staying in the composer; with neither, Up
/// takes the newest. With `edit` (Shift held), one of this account's own
/// to edit in its row. Down past the newest lets go.
pub fn quick_step(app: &mut App, down: bool, edit: bool) -> Task<Message> {
    if !backcord_core::extras::quick_reply() {
        return Task::none();
    }
    let messages = Arc::clone(&app.timeline.messages);
    let current = if edit {
        app.composer.editing.clone()
    } else {
        match app.client.state().compose() {
            Some(Compose::Reply { item, .. }) => Some(item.clone()),
            _ => None,
        }
    };
    let at = current
        .as_deref()
        .and_then(|item| messages.iter().position(|message| message.item == item));
    let fits = |index: &usize| {
        let message = &messages[*index];
        !message.deleted
            && message.delivery == Delivery::default()
            && if edit {
                message.own && message.can_edit
            } else {
                message.can_reply
            }
    };
    let found = match (at, down) {
        (Some(at), false) => (0..at).rev().find(fits),
        (None, false) => (0..messages.len()).rev().find(fits),
        (Some(at), true) => (at + 1..messages.len()).find(fits),
        (None, true) => None,
    };
    let Some(index) = found else {
        if down && at.is_some() {
            let leave = if edit {
                crate::composer::Event::CancelEdit
            } else {
                crate::composer::Event::CancelReply
            };
            return crate::composer::update(app, leave);
        }
        return Task::none();
    };
    let item = messages[index].item.clone();
    if edit {
        if app.client.state().edit().is_some_and(edit_changed) {
            return Task::none();
        }
        return crate::edit::begin_edit(app, item);
    }
    app.client.dispatch(Action::Reply(item));
    let reveal = crate::edit::reveal_row(app, index);
    Task::batch([app.sync(), reveal, crate::composer::refocus(app)])
}

/// Whether leaving the edit would lose something.
fn edit_changed(edit: &backcord_core::application::Editing) -> bool {
    edit.text != edit.original || !edit.removed.is_empty() || !edit.added.is_empty()
}

/// Message Click Actions' double click: an edit of one's own message,
/// else a reply, where the composer can write.
fn double_click(app: &mut App, item: &str) -> Task<Message> {
    let state = app.client.state();
    let Some(message) = state.message(item) else {
        return Task::none();
    };
    if message.deleted || message.delivery != Delivery::default() {
        return Task::none();
    }
    let edits = message.own && message.can_edit;
    if !edits && !(message.can_reply && state.can_write()) {
        return Task::none();
    }
    // Nor in place of an edit with something written in it.
    if edits && state.edit().is_some_and(edit_changed) {
        return Task::none();
    }
    // The double click picked a word too: let go of it.
    app.timeline.selection = None;
    if edits {
        return crate::edit::begin_edit(app, item.to_owned());
    }
    app.client.dispatch(Action::Reply(item.to_owned()));
    Task::batch([app.sync(), crate::composer::refocus(app)])
}

/// A message's row with Message Click Actions round it, while it's on: a
/// double click (not in the thread beside, whose rows reply in their own
/// composer), and while Backspace or Delete is held a click that deletes
/// one's own at once.
pub fn row_clicks<'a>(
    ctx: Ctx<'a>,
    content: impl Into<Element<'a, Message>>,
    message: &ChatMessage,
    item: &Arc<str>,
    aside: bool,
) -> Element<'a, Message> {
    let prefs = &ctx.layout.prefs;
    let content = content.into();
    if !prefs.click_actions.unwrap_or(true) {
        return content;
    }
    // Always round one's own rows, held or not: a row whose widgets
    // changed as Backspace went down would be made anew, and the edit open
    // in it would lose its focus and the key's repeats.
    let content: Element<'a, Message> = if prefs.click_delete.unwrap_or(true)
        && message.own
        && message.can_delete
        && !message.deleted
    {
        crate::widgets::CtrlPress::new(
            content,
            ctx.lanes.timeline.delete_held,
            Message::Composing(Event::DeleteRow(Arc::clone(item))),
            None,
        )
        .into()
    } else {
        content
    };
    if aside || !prefs.click_double.unwrap_or(true) {
        return content;
    }
    crate::widgets::DoublePress::new(
        content,
        Message::Composing(Event::DoubleRow(Arc::clone(item))),
        |message| {
            matches!(
                message,
                Message::Select(_) | Message::Timeline(crate::timeline::Event::ClearPicks)
            )
        },
    )
    .into()
}

/// What they listen for: Backspace and Delete going down and up while a
/// click deletes, and the clock while a scheduled message waits, every
/// second once one is near, else every ten.
pub fn subscriptions(app: &App) -> impl Iterator<Item = Subscription<Message>> {
    let prefs = &app.layout.prefs;
    let keys =
        (prefs.click_actions.unwrap_or(true) && prefs.click_delete.unwrap_or(true)).then(|| {
            iced::event::listen_with(|event, _, _| match event {
                iced::Event::Keyboard(keyboard::Event::KeyPressed {
                    key: keyboard::Key::Named(Named::Backspace | Named::Delete),
                    ..
                }) => Some(Message::Composing(Event::DeleteHeld(true))),
                iced::Event::Keyboard(keyboard::Event::KeyReleased {
                    key: keyboard::Key::Named(Named::Backspace | Named::Delete),
                    ..
                })
                | iced::Event::Window(iced::window::Event::Unfocused) => {
                    Some(Message::Composing(Event::DeleteHeld(false)))
                }
                _ => None,
            })
        });
    let clock = prefs
        .scheduled_messages
        .unwrap_or(false)
        .then(|| app.client.state().scheduled.next_due())
        .flatten()
        .map(|due| {
            let near = due <= backcord_core::clock::now_ms() + 15_000;
            let every = std::time::Duration::from_secs(if near { 1 } else { 10 });
            iced::time::every(every).with(due).filter_map(|(due, _)| {
                let near = due <= backcord_core::clock::now_ms() + 15_000;
                near.then_some(Message::Composing(Event::ScheduleTick))
            })
        });
    keys.into_iter().chain(clock)
}

/// Silent Message Toggle's bell and Scheduled Messages' calendar, beside
/// the composer's emoji, in a Discord room it can write in.
pub fn composer_buttons<'a>(ctx: Ctx<'a>, enabled: bool) -> Vec<Element<'a, Message>> {
    let prefs = &ctx.layout.prefs;
    let theme = ctx.look.theme;
    let discord = ctx
        .state
        .selected_room()
        .is_some_and(|room| room.network == Network::Discord);
    let mut buttons = Vec::new();
    if !enabled || !discord {
        return buttons;
    }
    if prefs.silent_toggle.unwrap_or(false) {
        let lit = ctx.state.silent_send;
        buttons.push(crate::composer::composer_button(
            ctx,
            if lit { Icon::BellOff } else { Icon::Bell },
            if lit {
                tr("Send with notifications")
            } else {
                tr("Send silently")
            },
            22,
            if lit { theme.accent } else { theme.secondary },
            Some(Message::Composing(Event::ToggleSilent)),
        ));
    }
    if prefs.scheduled_messages.unwrap_or(false) {
        buttons.push(crate::composer::composer_button(
            ctx,
            Icon::Calendar,
            tr("Schedule message"),
            22,
            theme.secondary,
            Some(schedule(ScheduleAction::Open)),
        ));
    }
    buttons
}

/// A message went from the composer: the bell, unless it stays lit, rings
/// again.
pub fn sent(app: &mut App) {
    let state = app.client.state();
    if state.silent_send
        && state.sending.is_some()
        && !app.layout.prefs.silent_toggle_stays.unwrap_or(false)
    {
        app.client.dispatch(Action::SilentSend(false));
    }
}

/// Whether Schedule Message, or the question about what was missed, shows.
pub fn schedule_open(app: &App) -> bool {
    let scheduled = &app.client.state().scheduled;
    scheduled.dialog.is_some() || asks_missed(&app.layout.prefs, scheduled)
}

/// Whether the question about the scheduled messages missed shows.
fn asks_missed(
    prefs: &crate::layout::Prefs,
    scheduled: &backcord_core::application::Scheduled,
) -> bool {
    prefs.scheduled_messages.unwrap_or(false) && scheduled.asking && !scheduled.missed.is_empty()
}

/// What Escape does to it: the dialog closes, the question waits.
pub fn schedule_escape(app: &mut App) -> Task<Message> {
    let action = if app.client.state().scheduled.dialog.is_some() {
        ScheduleAction::Close
    } else {
        ScheduleAction::Later
    };
    update(app, Event::Schedule(action))
}

/// Schedule Message, or the question about what was missed, while open.
pub fn schedule_view(ctx: Ctx<'_>) -> Option<Element<'_, Message>> {
    let scheduled = &ctx.state.scheduled;
    if let Some(dialog) = &scheduled.dialog {
        return Some(schedule_dialog(ctx, dialog));
    }
    asks_missed(&ctx.layout.prefs, scheduled).then(|| missed_dialog(ctx))
}

/// Schedule Message: what goes, where, when (a delay, or a day and a time),
/// silently or not, and the messages already waiting.
fn schedule_dialog<'a>(ctx: Ctx<'a>, dialog: &'a ScheduleDialog) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let close = schedule(ScheduleAction::Close);
    let title = if dialog.editing.is_some() {
        tr("Edit Scheduled Message")
    } else {
        tr("Schedule Message")
    };
    let mut body = vec![
        ctx.look.dialog_head(title, close.clone()),
        form::note(theme, t(format!("Sends in #{}", dialog.place))),
        form::field(theme, SCHEDULE_TEXT, tr("Write the message"), &dialog.text)
            .on_input(|typed| schedule(ScheduleAction::Text(typed)))
            .on_submit(schedule(ScheduleAction::Set))
            .into(),
        form::heading(theme, tr("SEND IN")),
        choices_within(theme, &DELAY_NAMES.map(tr), usize::MAX, WIDTH, |at| {
            schedule(ScheduleAction::In(SCHEDULE_DELAYS[at]))
        }),
        row![
            column![
                form::heading(theme, tr("Date")),
                form::field(theme, SCHEDULE_DATE, "YYYY-MM-DD", &dialog.date)
                    .on_input(|date| schedule(ScheduleAction::Date(date)))
                    .on_submit(schedule(ScheduleAction::Set)),
            ]
            .spacing(8),
            column![
                form::heading(theme, tr("Time")),
                form::field(theme, SCHEDULE_TIME, "HH:MM", &dialog.time)
                    .on_input(|time| schedule(ScheduleAction::Time(time)))
                    .on_submit(schedule(ScheduleAction::Set)),
            ]
            .spacing(8),
        ]
        .spacing(12)
        .into(),
        switch(
            tr("Send silently"),
            dialog.silent,
            Some(schedule(ScheduleAction::Silent(!dialog.silent))),
        )
        .view(ctx.look),
    ];
    if let Some(error) = dialog.error {
        body.push(form::error(theme, tr(error)).into());
    }
    body.push(buttons([
        action(theme, tr("Cancel"), Kind::Plain, Some(close.clone())).into(),
        action(
            theme,
            if dialog.editing.is_some() {
                tr("Save")
            } else {
                tr("Schedule")
            },
            Kind::Primary,
            Some(schedule(ScheduleAction::Set)),
        )
        .into(),
    ]));
    if dialog.editing.is_none() && !ctx.state.scheduled.list.is_empty() {
        body.extend(crate::settings::scheduled_list(ctx, false));
    }
    ctx.look.framed(body, WIDTH, close)
}

/// The messages whose time passed while BACKCORD was closed: each to send
/// now or discard, all at once, or Later.
fn missed_dialog(ctx: Ctx<'_>) -> Element<'_, Message> {
    let theme = ctx.look.theme;
    let later = schedule(ScheduleAction::Later);
    let mut body = vec![
        ctx.look
            .dialog_head(tr("Scheduled messages not sent"), later.clone()),
        form::note(
            theme,
            tr("Their time came while BACKCORD was closed. Send them now, or discard them."),
        ),
    ];
    for message in ctx.state.scheduled.missed() {
        let mut words = column![
            text(format!("#{}  \u{b7}  {}", message.place, message.when()))
                .size(12)
                .color(theme.secondary),
            text(message.text.as_str())
                .size(14)
                .color(theme.text)
                .wrapping(text::Wrapping::WordOrGlyph),
        ]
        .spacing(2)
        .width(Length::Fill);
        // Sending it could make it twice.
        if message.maybe_sent {
            words = words.push(
                text(tr("It may have been sent already."))
                    .size(12)
                    .color(theme.secondary),
            );
        }
        body.push(
            row![
                words,
                action(
                    theme,
                    tr("Discard"),
                    Kind::Plain,
                    Some(schedule(ScheduleAction::DropMissed(Some(message.id)))),
                ),
                action(
                    theme,
                    tr("Send"),
                    Kind::Primary,
                    Some(schedule(ScheduleAction::SendMissed(Some(message.id)))),
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into(),
        );
    }
    body.push(buttons([
        action(theme, tr("Later"), Kind::Plain, Some(later.clone())).into(),
        action(
            theme,
            tr("Discard All"),
            Kind::Plain,
            Some(schedule(ScheduleAction::DropMissed(None))),
        )
        .into(),
        action(
            theme,
            tr("Send All"),
            Kind::Primary,
            Some(schedule(ScheduleAction::SendMissed(None))),
        )
        .into(),
    ]));
    ctx.look.framed(body, WIDTH, later)
}

/// Add Attachments: the edit's +, for an edit of a Discord message where
/// files may go and more fit.
pub fn edit_attach_button(ctx: Ctx<'_>) -> Option<Element<'_, Message>> {
    let edit = ctx.state.edit()?;
    if Network::of(&edit.room) != Network::Discord || ctx.app.disabled_in(&edit.room).attachments {
        return None;
    }
    let kept = ctx.state.message(&edit.item).map_or(0, |message| {
        message.attachments.len().saturating_sub(edit.removed.len())
    });
    let room = kept + edit.added.len() < backcord_core::chat::MAX_FILES;
    Some(crate::composer::composer_button(
        ctx,
        Icon::Add,
        tr("Add attachments"),
        18,
        ctx.look.theme.secondary,
        room.then_some(Message::Composing(Event::EditAttach)),
    ))
}

/// The files added to the edit, one chip each with its X.
pub fn added_chips<'a>(ctx: Ctx<'a>) -> impl Iterator<Item = Element<'a, Message>> {
    let theme = ctx.look.theme;
    ctx.state
        .edit()
        .into_iter()
        .flat_map(|edit| edit.added.iter().enumerate())
        .map(move |(at, file)| {
            let remove = iced::widget::tooltip(
                iced::widget::button(ctx.look.glyph(Icon::X, 14, theme.danger_text))
                    .padding(2)
                    .on_press(Message::Composing(Event::EditUnattach(at)))
                    .style(crate::controls::lit_style(None, theme.wash(0.1), 4.0))
                    .by_keys(tr("Remove attachment"), theme.text),
                crate::controls::tip(theme, tr("Remove attachment")),
                iced::widget::tooltip::Position::Top,
            )
            .gap(6);
            iced::widget::container(
                row![
                    ctx.look.glyph(Icon::Add, 14, theme.accent),
                    crate::elide::elide(file.name.as_str())
                        .size(12)
                        .color(theme.text)
                        // The room of the button after it.
                        .reserve(18.0),
                    remove
                ]
                .width(iced::Length::Shrink)
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding(iced::Padding::from([2, 8]))
            .style(move |_| crate::style::outlined(theme.composer, theme.outline_field, 6.0))
            .into()
        })
}
