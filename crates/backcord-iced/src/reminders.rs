//! Remind Me, as Discord's client has it: a message's menu offers its
//! times (in 30 minutes, an hour or four, tomorrow or next Monday at 9:00,
//! or Custom...), Edit Reminder and Remove Reminder once it has one; the
//! inbox's Reminders offers them again as Snooze Reminder. Custom... opens
//! Set Custom Reminder, a day and a time in this computer's time zone. The
//! reminders and the dialog are the core's (`AppState::bookmarks`); see
//! "Reminders" in docs/discord/messages.md.

use backcord_core::application::{Action, ReminderAction, ReminderChoice};
use backcord_iced_kit::i18n::tr;
use iced::{
    Element, Task,
    widget::{column, operation, row},
};

use crate::{
    app::{App, Message},
    controls::{Kind, action},
    ctx::Ctx,
    dialog::buttons,
    form,
    menus::{MenuAct, MenuRow},
};

/// Set Custom Reminder's width, and its fields' ids.
const WIDTH: f32 = 400.0;
const DATE_FIELD: &str = "reminder-date";
const TIME_FIELD: &str = "reminder-time";

/// Discord's times, each by its menu row's key and its words.
const TIMES: [(&str, &str, ReminderChoice); 5] = [
    ("30m", "in 30m", ReminderChoice::ThirtyMinutes),
    ("1h", "in 1h", ReminderChoice::OneHour),
    ("4h", "in 4h", ReminderChoice::FourHours),
    ("tomorrow", "Tomorrow at 9:00am", ReminderChoice::Tomorrow),
    ("week", "Monday at 9:00am", ReminderChoice::NextWeek),
];
/// The rows' keys for Custom... and for taking the reminder away.
const CUSTOM: &str = "custom";
const DONE: &str = "done";

/// Set Custom Reminder's fields and buttons.
#[derive(Clone, Debug)]
pub enum Event {
    Date(String),
    Time(String),
    Set,
    Cancel,
}

/// The times to choose from, then Custom...: Remind Me's and Edit
/// Reminder's submenu, and Snooze Reminder's menu.
pub fn time_rows() -> Vec<MenuRow> {
    TIMES
        .iter()
        .map(|(key, words, _)| MenuRow::plain(MenuAct::Remind, tr(words)).key(*key))
        .chain([MenuRow::plain(MenuAct::Remind, tr("Custom...")).key(CUSTOM)])
        .collect()
}

/// A message's menu's rows for its reminder: Remind Me with its times, or
/// for one it has, Edit Reminder and Remove Reminder.
pub fn message_rows(reminded: bool) -> Vec<MenuRow> {
    let (label, icon) = if reminded {
        (tr("Edit Reminder"), crate::pictures::Icon::Clock)
    } else {
        (tr("Remind Me"), crate::pictures::Icon::Clock)
    };
    let mut rows = vec![MenuRow {
        submenu: time_rows(),
        ..MenuRow::new(MenuAct::Remind, label, icon)
    }];
    if reminded {
        rows.push(
            MenuRow::new(
                MenuAct::Remind,
                tr("Remove Reminder"),
                crate::pictures::Icon::X,
            )
            .key(DONE),
        );
    }
    rows
}

/// Snooze Reminder's menu, at the pointer, for the message `item`.
pub fn snooze(app: &mut App, item: String) -> Task<Message> {
    let at = app.pressed.get();
    app.win.menu = Some(crate::menus::Menu {
        item: Some(item),
        ..crate::menus::Menu::new(at, time_rows())
    });
    operation::focus(crate::app::NOBODY)
}

/// A row chosen, by its key, for the message `item`: a time, Custom..., or
/// the reminder taken away.
pub fn choose(app: &mut App, item: String, key: &str) -> Task<Message> {
    let action = match key {
        CUSTOM => ReminderAction::Custom(item),
        DONE => ReminderAction::Complete(item),
        key => match TIMES.iter().find(|(each, ..)| *each == key) {
            Some(&(_, _, choice)) => ReminderAction::Set { item, choice },
            // The row that opens the times does nothing itself.
            None => return Task::none(),
        },
    };
    let custom = matches!(action, ReminderAction::Custom(_));
    app.client.dispatch(Action::Reminder(action));
    crate::window_bar::inbox_sync(app);
    if custom {
        return Task::batch([app.sync(), operation::focus(DATE_FIELD)]);
    }
    app.sync()
}

/// What Set Custom Reminder's fields and buttons do.
pub fn update(app: &mut App, event: Event) -> Task<Message> {
    let action = match event {
        Event::Date(date) => ReminderAction::CustomDate(date),
        Event::Time(time) => ReminderAction::CustomTime(time),
        Event::Set => ReminderAction::CustomSet,
        Event::Cancel => ReminderAction::CustomCancel,
    };
    app.client.dispatch(Action::Reminder(action));
    crate::window_bar::inbox_sync(app);
    app.sync()
}

fn message(event: Event) -> Message {
    Message::Dialog(crate::dialogs::Event::Reminder(event))
}

/// Set Custom Reminder, while it's open: the day and the time, what's
/// wrong with them, Cancel and Create Reminder.
pub fn view(ctx: Ctx<'_>) -> Option<Element<'_, Message>> {
    let custom = ctx.state.bookmarks.custom.as_ref()?;
    let theme = ctx.look.theme;
    let mut body = vec![
        ctx.look
            .dialog_head(tr("Set Custom Reminder"), message(Event::Cancel)),
        row![
            column![
                form::heading(theme, tr("Date")),
                form::field(theme, DATE_FIELD, "YYYY-MM-DD", &custom.date)
                    .on_input(|date| message(Event::Date(date)))
                    .on_submit(message(Event::Set)),
            ]
            .spacing(8),
            column![
                form::heading(theme, tr("Time")),
                form::field(theme, TIME_FIELD, "HH:MM", &custom.time)
                    .on_input(|time| message(Event::Time(time)))
                    .on_submit(message(Event::Set)),
            ]
            .spacing(8),
        ]
        .spacing(12)
        .into(),
    ];
    if let Some(error) = custom.error {
        body.push(form::error(theme, tr(error)).into());
    }
    body.push(buttons([
        action(
            theme,
            tr("Cancel"),
            Kind::Plain,
            Some(message(Event::Cancel)),
        )
        .into(),
        action(
            theme,
            tr("Create Reminder"),
            Kind::Primary,
            Some(message(Event::Set)),
        )
        .into(),
    ]));
    Some(ctx.look.framed(body, WIDTH, message(Event::Cancel)))
}
