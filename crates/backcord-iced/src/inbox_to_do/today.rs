//! Today Page, a list of the inbox's To do: what this day has, from what
//! BACKCORD already holds, each kind under its heading. The servers' events
//! under way or starting today, the reminders due by its end, the messages
//! scheduled for it, the birthdays written of people, and the tasks still to
//! do, the last three while their own plug-ins are on. Nothing is asked of
//! Discord for it, nothing notifies, and no timer runs: it's worked out as
//! the inbox is drawn. A click opens each where it lives.

use backcord_core::{
    application::{EventsAction, EventsShown, ListedEvent, ScheduleAction, ScheduledMessage},
    calendar,
    chat::Bookmark,
};
use backcord_iced_kit::i18n::{t, tf};

use super::{
    Action, Alignment, App, BOLD, Column, Element, Event, Icon, Inbox, InboxToDo, Length, Message,
    See, Slots, Sorted, Tab, Task, ToDoTask, card, clock, column, container, discord, elide, is_on,
    message, near, row, tool, tr, window_bar,
};
use crate::settings::people_plus::Switch;

/// What a row opens that no other list of the inbox does.
#[derive(Clone, Debug)]
pub enum Opens {
    /// The Events dialog of a server, by its id.
    Events(String),
    /// A scheduled message in its dialog, by its id.
    Scheduled(u64),
    /// Someone's card, by their id.
    Person(String),
}

/// A line of the page.
#[derive(Clone, Copy)]
enum Row<'a> {
    Head(&'static str),
    Event(ListedEvent<'a>),
    Reminder(&'a Bookmark),
    Scheduled(&'a ScheduledMessage),
    /// Whose, and how old they turn when the year is known.
    Birthday(&'a str, Option<i32>),
    Task(&'a ToDoTask),
}

/// Adds `found` under `head`; nothing when there are none.
fn section<'a>(rows: &mut Vec<Row<'a>>, head: &'static str, found: Vec<Row<'a>>) {
    if !found.is_empty() {
        rows.push(Row::Head(head));
        rows.extend(found);
    }
}

/// The day's lines, Password Protect's places left out.
fn rows<'a>(see: &See<'a>) -> Vec<Row<'a>> {
    let app = see.app;
    let prefs = &app.layout.prefs;
    let state = app.client.state();
    let today = calendar::now().date();
    let locks_server = |id: &str| {
        let mut locked = see.locked.iter();
        locked.any(|place| discord::server_id(place) == id)
    };
    // What's due by the day's end, what's late with it.
    let due = |ms: u64| clock::date(ms / 1000).is_some_and(|day| day <= today);
    let mut rows = Vec::new();

    let events = backcord_core::application::all_events(&state.servers, EventsShown::All, "")
        .into_iter()
        .filter(|listed| {
            let start = u64::try_from(listed.start).unwrap_or_default();
            listed.event.active || !listed.canceled && clock::date(start) == Some(today)
        })
        .filter(|listed| {
            let room = listed.event.room.as_deref();
            !locks_server(&listed.server.id) && !room.is_some_and(|room| see.hides(room))
        })
        .map(Row::Event)
        .collect();
    section(&mut rows, tr("Events"), events);

    let reminders = state
        .saved_messages(true)
        .into_iter()
        .filter(|reminder| reminder.due_at.is_some_and(due) && !see.hides(&reminder.room))
        .map(Row::Reminder)
        .collect();
    section(&mut rows, tr("Reminders"), reminders);

    if prefs.scheduled_messages.unwrap_or(false) {
        let scheduled = &state.scheduled;
        let waiting = scheduled
            .list
            .iter()
            .filter(|waits| due(waits.due_ms) && !scheduled.missed.contains(&waits.id))
            .filter(|waits| !see.hides(&waits.room))
            .map(Row::Scheduled)
            .collect();
        section(&mut rows, tr("Scheduled Messages"), waiting);
    }
    if Switch::Birthdays.on(prefs) {
        let shelf = &state.bookmarks.shelf;
        let birthdays = shelf
            .coming_birthdays(today)
            .into_iter()
            .filter(|(user, _, next)| *next == today && !see.locked.contains(user))
            .map(|(user, birthday, next)| Row::Birthday(user, birthday.turns(next)))
            .collect();
        section(&mut rows, tr("Birthdays"), birthdays);
    }
    if is_on(prefs, InboxToDo::Tasks) {
        let mut tasks = see.tasks();
        tasks.retain(|task| task.done_at.is_none());
        tasks.sort_by_key(|task| std::cmp::Reverse(task.made_at));
        section(
            &mut rows,
            tr("Tasks"),
            tasks.into_iter().map(Row::Task).collect(),
        );
    }
    rows
}

/// Someone's picture, as the friends list or their DM has it.
fn picture_of<'a>(app: &'a App, user: &str) -> Option<&'a str> {
    let state = app.client.state();
    let friend = state.friends.iter().find(|friend| friend.id == user);
    friend
        .and_then(|friend| friend.avatar.as_deref())
        .or_else(|| {
            state
                .rooms
                .iter()
                .find(|room| room.direct && room.person.as_deref() == Some(user))
                .and_then(|room| room.avatar.as_deref())
        })
}

/// The pictures of the rows near the view.
pub(super) fn pictures(see: &See<'_>, inbox: &Inbox) -> Vec<String> {
    near(inbox, &rows(see))
        .filter_map(|(_, row)| match row {
            Row::Event(listed) => listed.server.icon.clone(),
            Row::Birthday(user, _) => picture_of(see.app, user).map(str::to_owned),
            Row::Head(_) | Row::Reminder(_) | Row::Scheduled(_) | Row::Task(_) => None,
        })
        .collect()
}

/// The page; none with nothing today.
pub(super) fn list<'a>(see: &See<'a>, inbox: &Inbox, slots: Slots) -> Option<Sorted<'a, Message>> {
    let rows = rows(see);
    let mut list = Sorted::new(slots, rows.len());
    for (at, row) in near(inbox, &rows) {
        let (key, tile) = tile(see, row);
        list.push(crate::app::key(&key), at, tile);
    }
    (!rows.is_empty()).then_some(list)
}

/// A row's key and what it shows.
fn tile<'a>(see: &See<'a>, row: Row<'a>) -> (String, Element<'a, Message>) {
    let app = see.app;
    let theme = &app.theme;
    let twelve = app.layout.prefs.twelve_hour_clock;
    let now = clock::now_ms() / 1000;
    let glyph = |icon: Icon| -> Element<'a, Message> {
        container(app.look().glyph(icon, 20, theme.secondary))
            .center(32.0)
            .into()
    };
    match row {
        Row::Head(words) => {
            let key = format!("head:{words}");
            let words = elide(words).size(14).font(BOLD).color(theme.secondary);
            // At the foot of its room, by what it's over.
            let heading = container(words)
                .height(Length::Fill)
                .align_y(Alignment::End);
            (key, heading.into())
        }
        Row::Event(listed) => {
            let (server, event) = (listed.server, listed.event);
            let when = if event.active {
                tr("Happening now").to_owned()
            } else {
                let start = u64::try_from(listed.start).unwrap_or_default();
                let end = listed.end.and_then(|end| u64::try_from(end).ok());
                t(clock::event(start, end, now, twelve))
            };
            let icon = app
                .ctx()
                .avatar(server.icon.as_deref(), &server.name, 32.0, 10.0, 1.0);
            (
                format!("event:{}:{}", server.id, event.id),
                line(
                    app,
                    icon,
                    event.name.clone(),
                    format!("{when} · {}", server.name),
                    message(Event::Today(Opens::Events(server.id.clone()))),
                    Vec::new(),
                ),
            )
        }
        Row::Reminder(reminder) => {
            let due = reminder.due_at.unwrap_or_default() / 1000;
            let when = if due <= now {
                t(format!("Due {} ago", clock::lasted(due, now)))
            } else {
                t(format!("Due in {}", clock::lasted(now, due)))
            };
            // One whose message is gone is done with among the Reminders.
            let (words, open) = if reminder.message.is_some() {
                (
                    crate::bookmark_shelf::line(reminder),
                    window_bar::Event::InboxJump(reminder.room.clone(), reminder.item.clone()),
                )
            } else {
                (
                    tr("A message you set a reminder for could not be found.").to_owned(),
                    window_bar::Event::InboxTab(Tab::Reminders),
                )
            };
            (
                format!("reminder:{}", reminder.item),
                line(
                    app,
                    glyph(Icon::Clock),
                    words,
                    format!("{when} · {}", see.place(&reminder.room).name),
                    Message::Bar(open),
                    Vec::new(),
                ),
            )
        }
        Row::Scheduled(waits) => {
            let when = crate::place_menus::sent(waits.due_ms / 1000, twelve);
            (
                format!("scheduled:{}", waits.id),
                line(
                    app,
                    glyph(Icon::CalendarFilled),
                    waits.text.trim().replace('\n', " "),
                    format!("{when} · {}", see.place(&waits.room).name),
                    message(Event::Today(Opens::Scheduled(waits.id))),
                    Vec::new(),
                ),
            )
        }
        Row::Birthday(user, turns) => {
            let name = crate::birthdays::name(app.client.state(), user);
            let face = app
                .ctx()
                .avatar_tinted(picture_of(app, user), &name, user, 32.0, 16.0, 1.0);
            let under = turns.map_or_else(
                || tr("Birthday").to_owned(),
                |age| tf("turns {}", &[age.to_string()]),
            );
            (
                format!("birthday:{user}"),
                line(
                    app,
                    face,
                    name,
                    under,
                    message(Event::Today(Opens::Person(user.to_owned()))),
                    Vec::new(),
                ),
            )
        }
        Row::Task(task) => {
            let source = task.message.as_ref();
            let words = if task.text.is_empty() {
                source.map(crate::bookmark_shelf::line).unwrap_or_default()
            } else {
                task.text.clone()
            };
            // One of this account's own words opens among the tasks.
            let (under, open) = match source {
                Some(source) => (
                    see.place(&source.room).name,
                    Message::Bar(window_bar::Event::InboxJump(
                        source.room.clone(),
                        source.item.clone(),
                    )),
                ),
                None => (
                    crate::place_menus::sent(task.made_at / 1000, twelve),
                    message(Event::Show(InboxToDo::Tasks)),
                ),
            };
            let done = Event::Tick(task.id.clone(), true);
            (
                format!("task:{}", task.id),
                line(
                    app,
                    glyph(Icon::ClipboardList),
                    words,
                    under,
                    open,
                    vec![tool(app, Icon::Check, tr("Done"), done)],
                ),
            )
        }
    }
}

/// A row: its picture, what it is and a line under it, which open it, and
/// its buttons.
fn line<'a>(
    app: &'a App,
    picture: Element<'a, Message>,
    name: String,
    under: String,
    open: Message,
    tools: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    let theme = &app.theme;
    let words: Column<'a, Message> = column![
        elide(name.clone()).size(15).font(BOLD).color(theme.text),
        elide(under).size(13).color(theme.muted),
    ]
    .spacing(2);
    let face = row![picture, container(words).width(Length::Fill).clip(true)]
        .spacing(12)
        .align_y(Alignment::Center);
    card(app, &name, face, open, tools)
}

/// Opens what a row stands for, the inbox closing over it.
pub(super) fn open(app: &mut App, opens: Opens) -> Task<Message> {
    app.inbox = None;
    match opens {
        Opens::Events(server) => {
            app.client
                .dispatch(Action::Events(EventsAction::Open(server)));
            app.sync()
        }
        Opens::Scheduled(id) => {
            let edit = crate::composing::Event::Schedule(ScheduleAction::Edit(id));
            crate::composing::update(app, edit)
        }
        Opens::Person(user) => {
            let at = app.pressed.get();
            app.open_card(user, at)
        }
    }
}
