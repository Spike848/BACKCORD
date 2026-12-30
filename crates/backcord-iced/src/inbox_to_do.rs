//! The inbox's To do, there while one of its five plug-ins is on
//! (`settings/pages/inbox_to_do_page.rs`), each a list of its own: what
//! today has (`today.rs`), the chats to read later, the tasks made from messages or typed, the drafts,
//! and the conversations that wait for an answer. The core keeps them
//! (`application/to_do.rs`) and nothing here is ever sent. A ticked task
//! slides down among those done as a line grows over its words. While Stream
//! Proof hides the messages, the lists are hidden too.

use std::{
    cell::OnceCell,
    collections::HashMap,
    time::{Duration, Instant},
};

use backcord_core::{
    application::{Action, AppState, Later, TASK_TEXT, ToDoInput, ToDoTask},
    chat::ChatRoom,
    clock, discord, spoiler,
};
use backcord_iced_kit::i18n::tr;
use iced::{
    Alignment, Element, Length, Size, Task,
    widget::{Column, Space, button, column, container, operation, row, stack, text},
};

use crate::{
    app::{App, Message},
    controls::{self, Kind, action, lit_style},
    elide::elide,
    fonts::BOLD,
    form,
    layout::Prefs,
    menus::{MenuAct, MenuRow},
    pictures::Icon,
    settings::{
        inbox_to_do_page::{InboxToDo, is_on},
        look_plugins::locked_places,
    },
    widgets::{
        Settle, motion,
        press::{Role, key_button, press},
        scroll_view,
        sorted::{Slots, Sorted},
    },
    window_bar::{self, Inbox, Tab},
};

mod today;

/// The new task's field, and the one a task is written anew in.
const NEW_FIELD: &str = "to-do-new";
const EDIT_FIELD: &str = "to-do-edit";
/// A row's height, the room between two, and that round the list.
const ROW: f32 = 60.0;
const GAP: f32 = 8.0;
const AROUND: f32 = 12.0;
/// How long the place read in a chat put off waits to be kept.
const REACHED_WAIT: Duration = Duration::from_secs(5);
/// How far past the view's edges the rows are built.
const MARGIN: f32 = 400.0;
/// How long after a read that couldn't they're read again.
const AGAIN: Duration = Duration::from_secs(60);

/// A message's menu's rows, by their keys.
const MAKE: &str = "make";
const UNMAKE: &str = "unmake";

#[derive(Clone, Debug)]
pub enum Event {
    /// Show one of the lists.
    Show(InboxToDo),
    /// Open what a row of Today stands for.
    Today(today::Opens),
    /// Put a chat among those to read later, or take it out.
    Later(String, bool),
    Continue(String),
    /// The new task's text, and its making.
    Typed(String),
    Add,
    /// By their ids: a task's tick, its text's field opened, written, taken
    /// and left, and its removal.
    Tick(String, bool),
    Edit(String),
    EditText(String),
    EditDone,
    EditLeft,
    Remove(String),
    ClearDone,
    NoReply(String),
    /// Delete a chat's draft, and put back the last one deleted.
    DeleteDraft(String),
    UndoDraft,
    Scrolled(iced::widget::scrollable::Viewport),
    /// Read them from disk again, as they couldn't be.
    ReadAgain,
}

/// What the inbox's To do shows of them.
#[derive(Default)]
pub struct Shown {
    list: Option<InboxToDo>,
    typed: String,
    /// The task being written anew, by its id, and its text so far.
    editing: Option<(String, String)>,
    /// How far the list is scrolled.
    pub offset: f32,
}

/// The chat to read later on screen: its room and the last message seen, and
/// since when that's to be kept.
#[derive(Default)]
pub struct Reading {
    seen: Option<(String, String)>,
    since: Option<Instant>,
}

impl Reading {
    /// What was read for the account left isn't the next one's.
    pub(crate) fn account_left(&mut self) {
        *self = Self::default();
        pending(None);
    }
}

/// The place read that isn't kept yet, for BACKCORD's end to keep: it may
/// come on another thread, or once the window is gone.
#[cfg(not(test))]
static PENDING: std::sync::Mutex<Option<(String, String)>> = std::sync::Mutex::new(None);

// Each test has its own, as tests run side by side.
#[cfg(test)]
thread_local! {
    static PENDING: std::cell::RefCell<Option<(String, String)>> =
        const { std::cell::RefCell::new(None) };
}

/// Puts `place` there, a room and a message in it; what was there.
#[cfg(not(test))]
fn pending(place: Option<(String, String)>) -> Option<(String, String)> {
    let mut held = PENDING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    std::mem::replace(&mut *held, place)
}

#[cfg(test)]
pub(crate) fn pending(place: Option<(String, String)>) -> Option<(String, String)> {
    PENDING.replace(place)
}

/// Keeps the place read that waits to be, as BACKCORD ends.
pub fn keep_reached() {
    if let Some((room, item)) = pending(None) {
        backcord_core::application::keep_reached(room, item);
    }
}

fn message(event: Event) -> Message {
    Message::InboxToDo(event)
}

fn dispatch(app: &mut App, input: ToDoInput) {
    app.client.dispatch(Action::ToDo(input));
}

/// Whether the inbox has its To do.
pub fn any_on(prefs: &Prefs) -> bool {
    InboxToDo::ALL
        .into_iter()
        .any(|plugin| is_on(prefs, plugin))
}

/// The list shown: the one chosen while it's on, else the first that is.
fn shown(prefs: &Prefs, inbox: &Inbox) -> Option<InboxToDo> {
    let on = |plugin: &InboxToDo| is_on(prefs, *plugin);
    inbox
        .to_do
        .list
        .filter(on)
        .or_else(|| InboxToDo::ALL.into_iter().find(on))
}

/// Has the core read them once something shows them, when it hasn't for this
/// account; and the inbox leaves To do once it's off.
pub fn sync(app: &mut App) {
    let any = any_on(&app.layout.prefs);
    let shows = any || app.layout.prefs.ghosted.unwrap_or(false);
    if shows && app.client.state().to_do_unread() {
        dispatch(app, ToDoInput::Read { again: false });
    }
    if let Some(inbox) = app
        .inbox
        .as_mut()
        .filter(|inbox| !any && inbox.tab == Tab::ToDo)
    {
        inbox.tab = Tab::default();
        window_bar::inbox_sync(app);
    }
}

/// Has the core read them again as the inbox's To do opens, and the drafts
/// on disk.
pub fn load(app: &mut App) {
    dispatch(app, ToDoInput::Read { again: true });
    if is_on(&app.layout.prefs, InboxToDo::Drafts) {
        dispatch(app, ToDoInput::Drafts);
    }
}

/// Has the core read them again a while after it couldn't, until it can;
/// no timer otherwise.
pub fn subscription(app: &App) -> Option<iced::Subscription<Message>> {
    let to_do = &app.client.state().bookmarks.to_do;
    (to_do.failed() && !to_do.reading())
        .then(|| iced::time::every(AGAIN).map(|_| message(Event::ReadAgain)))
}

/// After each message: the last one seen in a chat to read later is noted,
/// and kept once it stood a while or the chat is left.
pub fn place_sync(app: &mut App) {
    let state = app.client.state();
    if app.reading_later.seen.is_none() && state.bookmarks.to_do.later.is_empty() {
        return;
    }
    let on = is_on(&app.layout.prefs, InboxToDo::ReadLater) && !crate::chatwin::is_child();
    let room = state
        .selected
        .as_deref()
        .filter(|room| on && state.shows_text() && state.bookmarks.to_do.is_later(room));
    let seen = app.reading_later.seen.as_ref();
    let stays = seen.is_some_and(|(seen, _)| Some(seen.as_str()) == room);
    let item = room.and_then(|_| last_seen(app));
    let moved = item.filter(|item| !stays || seen.is_none_or(|(_, seen)| seen != item));
    let now_seen = room
        .zip(moved)
        .map(|(room, item)| (room.to_owned(), item.to_owned()));
    let due = app
        .reading_later
        .since
        .is_some_and(|since| since.elapsed() >= REACHED_WAIT);
    if !stays || due {
        let kept = app.reading_later.since.take().is_some();
        pending(None);
        if let Some((room, item)) = app.reading_later.seen.clone().filter(|_| kept) {
            dispatch(app, ToDoInput::Reached { room, item });
        }
        if !stays {
            app.reading_later.seen = None;
        }
    }
    if now_seen.is_some() {
        pending(now_seen.clone());
        app.reading_later.seen = now_seen;
        app.reading_later.since.get_or_insert_with(Instant::now);
    }
}

/// The last message seen in the open chat: its latest at the end, else the
/// one at the view's top; none while the timeline still has another chat's.
fn last_seen(app: &App) -> Option<&str> {
    let timeline = &app.timeline;
    let seen = if timeline.at_end {
        timeline.messages.last()?
    } else if timeline.messages.is_empty() {
        return None;
    } else {
        &timeline.messages[timeline.top_row().0]
    };
    let here = &app.client.state().messages;
    here.iter()
        .any(|message| message.item == seen.item)
        .then_some(seen.item.as_str())
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    let input = match event {
        Event::Show(list) => {
            if let Some(inbox) = &mut app.inbox {
                inbox.to_do.list = Some(list);
                inbox.to_do.editing = None;
                inbox.to_do.offset = 0.0;
            }
            // The lists are in the same place, which keeps how far the last
            // one was scrolled.
            return operation::snap_to(
                iced::widget::Id::new(window_bar::INBOX_LIST),
                iced::widget::scrollable::RelativeOffset::START,
            );
        }
        Event::Today(opens) => return today::open(app, opens),
        Event::Later(room, later) => {
            let there = |app: &App| app.client.state().bookmarks.to_do.is_later(&room);
            let before = there(app);
            let input = ToDoInput::Later {
                room: room.clone(),
                later,
            };
            dispatch(app, input);
            let told = if !before && there(app) {
                tell_added(app, InboxToDo::ReadLater)
            } else {
                Task::none()
            };
            return Task::batch([told, app.sync()]);
        }
        Event::Continue(room) => {
            app.inbox = None;
            ToDoInput::Continue(room)
        }
        Event::Typed(typed) => {
            if let Some(inbox) = &mut app.inbox {
                inbox.to_do.typed = typed.chars().take(TASK_TEXT).collect();
            }
            return Task::none();
        }
        Event::Add => {
            let Some(typed) = app.inbox.as_ref().map(|inbox| inbox.to_do.typed.clone()) else {
                return Task::none();
            };
            let made = |app: &App| {
                let tasks = app.client.state().bookmarks.to_do.tasks.iter();
                tasks.filter(|task| task.done_at.is_none()).count()
            };
            let before = made(app);
            dispatch(app, ToDoInput::TaskTyped(typed));
            // One too many stays in the field.
            let added = made(app) > before;
            if let Some(inbox) = app.inbox.as_mut().filter(|_| added) {
                inbox.to_do.typed.clear();
            }
            return app.sync();
        }
        Event::Tick(id, done) => ToDoInput::Tick { id, done },
        Event::Edit(id) => {
            let tasks = &app.client.state().bookmarks.to_do.tasks;
            let Some(written) = tasks
                .iter()
                .find(|task| task.id == id)
                .map(|task| task.text.clone())
            else {
                return Task::none();
            };
            if let Some(inbox) = &mut app.inbox {
                inbox.to_do.editing = Some((id, written));
            }
            return operation::focus(EDIT_FIELD);
        }
        Event::EditText(written) => {
            if let Some((_, text)) = app
                .inbox
                .as_mut()
                .and_then(|inbox| inbox.to_do.editing.as_mut())
            {
                *text = written.chars().take(TASK_TEXT).collect();
            }
            return Task::none();
        }
        Event::EditDone => {
            let editing = app
                .inbox
                .as_mut()
                .and_then(|inbox| inbox.to_do.editing.take());
            let Some((id, text)) = editing else {
                return Task::none();
            };
            let input = ToDoInput::TaskText {
                id: id.clone(),
                text: text.clone(),
            };
            dispatch(app, input);
            // Words that couldn't be kept stay in their field.
            let tasks = &app.client.state().bookmarks.to_do.tasks;
            let words = text.trim();
            let refused =
                !words.is_empty() && tasks.iter().any(|task| task.id == id && task.text != words);
            if let Some(inbox) = app.inbox.as_mut().filter(|_| refused) {
                inbox.to_do.editing = Some((id, text));
            }
            return app.sync();
        }
        Event::EditLeft => {
            leave_edit(app);
            return Task::none();
        }
        Event::Remove(id) => ToDoInput::RemoveTask(id),
        Event::ClearDone => ToDoInput::ClearDone,
        Event::NoReply(room) => ToDoInput::NoReply(room),
        Event::DeleteDraft(room) => {
            let written = app.client.state().written_drafts();
            let text = written
                .iter()
                .find(|(of, _)| *of == room)
                .map(|(_, text)| (*text).to_owned());
            if let Some(text) = text {
                app.deleted_drafts.push((room.clone(), text));
            }
            let text = String::new();
            ToDoInput::Draft { room, text }
        }
        Event::UndoDraft => {
            let Some(at) = See::of(app).deleted() else {
                return Task::none();
            };
            let (room, text) = app.deleted_drafts[at].clone();
            let input = ToDoInput::Draft {
                room: room.clone(),
                text: text.clone(),
            };
            dispatch(app, input);
            // It's let go of only once its text is back.
            if app.client.state().draft_in(&room) == text {
                app.deleted_drafts.remove(at);
            }
            return app.sync();
        }
        Event::Scrolled(viewport) => {
            if let Some(inbox) = &mut app.inbox {
                inbox.to_do.offset = viewport.absolute_offset().y;
            }
            // The pictures of the rows that came near.
            return app.sync();
        }
        Event::ReadAgain => ToDoInput::Read { again: true },
    };
    dispatch(app, input);
    app.sync()
}

/// Whether a task is being written anew.
pub fn editing(app: &App) -> bool {
    app.inbox
        .as_ref()
        .is_some_and(|inbox| inbox.to_do.editing.is_some())
}

/// Leaves the task being written anew as it was; whether there was one.
pub fn leave_edit(app: &mut App) -> bool {
    app.inbox
        .as_mut()
        .is_some_and(|inbox| inbox.to_do.editing.take().is_some())
}

/// A message's menu's row: Make a task, or its undoing.
pub fn message_row(made: bool) -> MenuRow {
    let (label, key) = if made {
        (tr("Remove the task"), UNMAKE)
    } else {
        (tr("Make a task"), MAKE)
    };
    MenuRow::new(MenuAct::ToDo, label, Icon::ClipboardList).key(key)
}

/// That row chosen, by its key, in a menu over the message `item`.
pub fn choose(app: &mut App, item: String, key: &str) -> Task<Message> {
    if key == UNMAKE {
        dispatch(app, ToDoInput::RemoveTask(item));
        return app.sync();
    }
    let there = |app: &App| app.client.state().bookmarks.to_do.has_task(&item);
    let before = there(app);
    dispatch(app, ToDoInput::TaskOf(item.clone()));
    let told = if !before && there(app) {
        tell_added(app, InboxToDo::Tasks)
    } else {
        Task::none()
    };
    Task::batch([told, app.sync()])
}

/// Says that something went to `list`, with a card that opens it: unless
/// the inbox's To do is open, which shows it.
fn tell_added(app: &mut App, list: InboxToDo) -> Task<Message> {
    if app
        .inbox
        .as_ref()
        .is_some_and(|inbox| inbox.tab == Tab::ToDo)
    {
        return Task::none();
    }
    app.shell.notices.added(list, label(list).to_owned())
}

/// Opens the inbox on `list` of its To do.
pub fn open(app: &mut App, list: InboxToDo) -> Task<Message> {
    let inbox = if app.inbox.is_none() {
        window_bar::update(app, window_bar::Event::Inbox)
    } else {
        Task::none()
    };
    let tab = window_bar::update(app, window_bar::Event::InboxTab(Tab::ToDo));
    Task::batch([inbox, tab, update(app, Event::Show(list))])
}

/// The pictures its list shows.
pub fn pictures(app: &App, inbox: &Inbox) -> Vec<String> {
    if app.stream_hidden() {
        return Vec::new();
    }
    let see = See::of(app);
    let of = |room: &str| see.place(room).picture;
    match shown(&app.layout.prefs, inbox) {
        Some(InboxToDo::Today) => today::pictures(&see, inbox),
        Some(InboxToDo::ReadLater) => near(inbox, &see.later())
            .filter_map(|(_, later)| of(&later.room))
            .collect(),
        Some(InboxToDo::Drafts) => near(inbox, &see.drafts())
            .filter_map(|(_, (room, _))| of(room))
            .collect(),
        Some(InboxToDo::Waiting) => near(inbox, &see.waiting())
            .filter_map(|(_, room)| room.avatar.clone())
            .collect(),
        Some(InboxToDo::Tasks) | None => Vec::new(),
    }
}

/// Those of `rows` near the view, each with its place: the others aren't
/// built, nor are their pictures loaded.
fn near<T: Copy>(inbox: &Inbox, rows: &[T]) -> impl Iterator<Item = (usize, T)> {
    let step = ROW + GAP;
    let most = window_bar::INBOX_MOST;
    // A list that grew shorter shows its end, whatever it was scrolled to.
    let end = (rows.len() as f32 * step - most).max(0.0);
    let top = inbox.to_do.offset.min(end) - MARGIN;
    let first = (top / step).max(0.0) as usize;
    let count = ((most + MARGIN * 2.0) / step).ceil() as usize + 1;
    rows.iter().copied().enumerate().skip(first).take(count)
}

/// What the lists are made from: the rooms by their ids, found once something
/// asks for one (a busy account has thousands, and the tasks written by hand
/// name none), and the places Password Protect locks, whose chats, and their threads, stay out.
struct See<'a> {
    app: &'a App,
    rooms: OnceCell<HashMap<&'a str, &'a ChatRoom>>,
    locked: Vec<&'a str>,
}

impl<'a> See<'a> {
    fn of(app: &'a App) -> Self {
        let prefs = &app.layout.prefs;
        Self {
            app,
            rooms: OnceCell::new(),
            locked: if prefs.app_lock_password_hash.is_some() {
                locked_places(prefs)
            } else {
                Vec::new()
            },
        }
    }

    /// The room `id`, if it's listed.
    fn room(&self, id: &str) -> Option<&'a ChatRoom> {
        let rooms = self.rooms.get_or_init(|| {
            let rooms = self.app.client.state().rooms.iter();
            rooms.map(|room| (room.id.as_str(), &**room)).collect()
        });
        rooms.get(id).copied()
    }

    /// Whether Password Protect locks the chat `id` now, or a thread's
    /// channel.
    fn hides(&self, id: &str) -> bool {
        if self.locked.is_empty() {
            return false;
        }
        let locks = |id: &str, person: Option<&str>| {
            crate::look_more::unlocked(self.app) != Some(id)
                && crate::look_more::locks(&self.locked, id, person)
        };
        let room = self.room(id);
        locks(id, room.and_then(|room| room.person.as_deref()))
            || room
                .and_then(|room| room.parent.as_deref())
                .is_some_and(|parent| locks(parent, None))
    }

    /// The chats to read later, the first put off first.
    fn later(&self) -> Vec<&'a Later> {
        let later = self.app.client.state().bookmarks.to_do.later.iter();
        later.filter(|later| !self.hides(&later.room)).collect()
    }

    /// Every half-written text, with its room.
    fn drafts(&self) -> Vec<(&'a str, &'a str)> {
        let drafts = self.app.client.state().written_drafts().into_iter();
        drafts.filter(|(room, _)| !self.hides(room)).collect()
    }

    /// The conversations that wait for an answer.
    fn waiting(&self) -> Vec<&'a ChatRoom> {
        let waiting = self.app.client.state().waiting_for_you().into_iter();
        waiting.filter(|room| !self.hides(&room.id)).collect()
    }

    fn tasks(&self) -> Vec<&'a ToDoTask> {
        let tasks = self.app.client.state().bookmarks.to_do.tasks.iter();
        let hidden = |task: &ToDoTask| {
            let source = task.message.as_ref();
            source.is_some_and(|source| self.hides(&source.room))
        };
        tasks.filter(|task| !hidden(task)).collect()
    }

    /// The draft deleted last whose chat has nothing written now, by its
    /// place among them: Undo puts it back. The others wait for their chat.
    fn deleted(&self) -> Option<usize> {
        let state = self.app.client.state();
        self.app
            .deleted_drafts
            .iter()
            .rposition(|(room, _)| state.draft_in(room).trim().is_empty() && !self.hides(room))
    }

    fn place(&self, id: &str) -> Place {
        Place::of(self.app, id, self.room(id))
    }
}

/// A chat as its row shows it.
struct Place {
    name: String,
    /// What its picture's initial is taken from.
    of: String,
    picture: Option<String>,
    direct: bool,
    unread: bool,
    mentions: u64,
}

impl Place {
    fn of(app: &App, id: &str, room: Option<&ChatRoom>) -> Self {
        let state = app.client.state();
        if let Some(room) = room.filter(|room| room.direct) {
            return Self {
                name: room.name.clone(),
                of: room.name.clone(),
                picture: room.avatar.clone(),
                direct: true,
                unread: room.unread > 0,
                mentions: room.mentions,
            };
        }
        let name = room
            .map(|room| room.name.clone())
            .or_else(|| app.client.app.channel_name(id));
        let server = server_of(state, id);
        Self {
            name: name.as_ref().map_or_else(
                || tr("Unknown chat").to_owned(),
                |name| match server {
                    Some((server, _)) => format!("#{name} · {server}"),
                    None => format!("#{name}"),
                },
            ),
            of: server.map_or_else(|| name.unwrap_or_default(), |(server, _)| server.to_owned()),
            picture: server.and_then(|(_, icon)| icon.map(str::to_owned)),
            direct: false,
            unread: room.is_some_and(|room| room.unread > 0),
            mentions: room.map_or(0, |room| room.mentions),
        }
    }
}

/// The name and icon of the server the channel `room` is in.
fn server_of<'a>(state: &'a AppState, room: &str) -> Option<(&'a str, Option<&'a str>)> {
    let (guild, _) = discord::parse_room(room)?;
    let id = discord::server_id(guild);
    let server = state.servers.iter().find(|server| server.id == id)?;
    Some((server.name.as_str(), server.icon.as_deref()))
}

/// The lists' names over the one shown, while more than one is on, and the
/// new task's field.
pub fn head<'a>(app: &'a App, inbox: &'a Inbox) -> Option<Element<'a, Message>> {
    if inbox.tab != Tab::ToDo || app.stream_hidden() {
        return None;
    }
    let theme = &app.theme;
    let prefs = &app.layout.prefs;
    let list = shown(prefs, inbox)?;
    let chips: Vec<Element<'a, Message>> = InboxToDo::ALL
        .into_iter()
        .filter(|plugin| is_on(prefs, *plugin))
        .map(|plugin| {
            let kind = if plugin == list {
                Kind::Primary
            } else {
                Kind::Ghost
            };
            action(
                theme,
                label(plugin),
                kind,
                Some(message(Event::Show(plugin))),
            )
            .small()
            .into()
        })
        .collect();
    let mut parts = column![].spacing(8);
    if chips.len() > 1 {
        parts = parts.push(form::buttons(chips));
    } else if list != InboxToDo::Tasks {
        return None;
    }
    if list == InboxToDo::Tasks {
        let typed = inbox.to_do.typed.as_str();
        let add = (!typed.trim().is_empty()).then(|| message(Event::Add));
        parts = parts.push(
            row![
                form::field(theme, NEW_FIELD, tr("Write a task"), typed)
                    .on_input(|typed| message(Event::Typed(typed)))
                    .on_submit(message(Event::Add)),
                action(theme, tr("Add"), Kind::Primary, add).small(),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
    }
    Some(
        container(parts)
            .padding([8.0, AROUND])
            .width(Length::Fill)
            .into(),
    )
}

/// A list's name in the inbox.
fn label(list: InboxToDo) -> &'static str {
    match list {
        InboxToDo::Today => tr("Today"),
        InboxToDo::ReadLater => tr("Read later"),
        InboxToDo::Tasks => tr("Tasks"),
        InboxToDo::Drafts => tr("Drafts"),
        InboxToDo::Waiting => tr("Waiting for you"),
    }
}

/// The list shown in an inbox `width` wide, or what's said in its place.
pub fn body<'a>(
    app: &'a App,
    inbox: &'a Inbox,
    width: f32,
) -> Result<Element<'a, Message>, &'static str> {
    if app.stream_hidden() {
        return Err(tr("Hidden by Stream Proof."));
    }
    let list = shown(&app.layout.prefs, inbox).ok_or("")?;
    let see = See::of(app);
    let slots = Slots {
        columns: 1,
        step: Size::new(width - AROUND * 2.0, ROW + GAP),
        tile: Size::new(width - AROUND * 2.0, ROW),
        top: 0.0,
    };
    let rows = match list {
        InboxToDo::Today => today::list(&see, inbox, slots),
        InboxToDo::ReadLater => later(&see, inbox, slots),
        InboxToDo::Tasks => tasks(&see, inbox, slots),
        InboxToDo::Drafts => drafts(&see, inbox, slots),
        InboxToDo::Waiting => waiting(&see, inbox, slots),
    };
    // The drafts are the composer's own, read apart; today has the tasks.
    let to_do = &app.client.state().bookmarks.to_do;
    let tasks = is_on(&app.layout.prefs, InboxToDo::Tasks);
    let kept = match list {
        InboxToDo::Drafts => false,
        InboxToDo::Today => tasks,
        InboxToDo::ReadLater | InboxToDo::Tasks | InboxToDo::Waiting => true,
    };
    let failed = to_do.failed() && kept;
    let unread = "What's kept here couldn't be read, so some may be missing. BACKCORD tries again every minute.";
    let undo = (list == InboxToDo::Drafts)
        .then(|| see.deleted())
        .flatten()
        .and_then(|at| app.deleted_drafts.get(at))
        .map(|(room, _)| undo_row(app, see.place(room).name));
    if rows.is_none() && undo.is_none() {
        return Err(match list {
            _ if failed => tr(unread),
            InboxToDo::Today if tasks && to_do.coming() => tr("Loading…"),
            InboxToDo::Today => tr(
                "Nothing for today. Your servers' events, reminders, scheduled messages, birthdays and tasks show up here on their day.",
            ),
            InboxToDo::ReadLater | InboxToDo::Tasks if to_do.coming() => tr("Loading…"),
            InboxToDo::ReadLater => tr(
                "Right-click a chat and pick Read later. It waits here until you're done with it.",
            ),
            InboxToDo::Tasks => {
                tr("Right-click a message and pick Make a task, or write one above.")
            }
            InboxToDo::Drafts => tr("Messages you began and didn't send show up here."),
            InboxToDo::Waiting => tr("Nobody is waiting for your answer."),
        });
    }
    let failed = failed.then(|| text(tr(unread)).size(14).color(app.theme.secondary));
    let mut parts = Column::new().spacing(GAP).padding(AROUND);
    if let Some(failed) = failed {
        parts = parts.push(failed);
    }
    if let Some(undo) = undo {
        parts = parts.push(undo);
    }
    if let Some(rows) = rows {
        parts = parts.push(rows);
    }
    let list = Settle::new(
        scroll_view(parts)
            .id(iced::widget::Id::new(window_bar::INBOX_LIST))
            .on_scroll(|viewport| message(Event::Scrolled(viewport)))
            .height(Length::Fill),
        |message| match message {
            Message::InboxToDo(Event::Scrolled(viewport)) => Some(viewport),
            _ => None,
        },
    );
    Ok(list.into())
}

/// The way back for the draft deleted last, by its chat's `name`.
fn undo_row(app: &App, name: String) -> Element<'_, Message> {
    let theme = &app.theme;
    let undo = Some(message(Event::UndoDraft));
    let words = column![
        text(tr("Draft deleted.")).size(14).color(theme.secondary),
        elide(name).size(12).color(theme.muted),
    ]
    .spacing(2);
    row![
        container(words).width(Length::Fill).clip(true),
        action(theme, tr("Undo"), Kind::Ghost, undo).small(),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

/// A row's card: `face`, which goes to its chat, and its buttons.
fn card<'a>(
    app: &'a App,
    name: &str,
    face: impl Into<Element<'a, Message>>,
    open: Message,
    tools: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    let theme = &app.theme;
    let face = button(face)
        .padding(4)
        .width(Length::Fill)
        .on_press(open.clone())
        .style(lit_style(None, theme.wash(0.06), 6.0));
    let mut line = row![key_button(name, theme.text, 6.0, Some(open), face)]
        .spacing(4)
        .align_y(Alignment::Center);
    for tool in tools {
        line = line.push(tool);
    }
    let (ground, edge) = (theme.wash(0.03), theme.line);
    container(line)
        .padding(6)
        .width(Length::Fill)
        .center_y(Length::Fill)
        .style(move |_| crate::style::outlined(ground, edge, 10.0))
        .into()
}

/// A chat's picture, its name and a line under it.
fn chat<'a>(app: &'a App, id: &str, place: &Place, under: String) -> Element<'a, Message> {
    let theme = &app.theme;
    let radius = if place.direct { 16.0 } else { 10.0 };
    let mut line = row![
        app.ctx()
            .avatar_tinted(place.picture.as_deref(), &place.of, id, 32.0, radius, 1.0),
        container(
            column![
                elide(place.name.clone())
                    .size(15)
                    .font(BOLD)
                    .color(theme.text),
                elide(under).size(13).color(theme.muted),
            ]
            .spacing(2)
        )
        .width(Length::Fill)
        .clip(true),
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    if place.mentions > 0 {
        line = line.push(controls::count_pill(
            theme,
            &controls::count_badge(place.mentions),
            controls::INBOX_COUNT,
            None,
        ));
    }
    line.into()
}

fn tool<'a>(app: &'a App, icon: Icon, label: &'static str, event: Event) -> Element<'a, Message> {
    app.look()
        .icon_button(icon, label, message(event))
        .size(28.0, 16)
        .into()
}

/// The chats to read later, the first put off first; none without any.
fn later<'a>(see: &See<'a>, inbox: &Inbox, slots: Slots) -> Option<Sorted<'a, Message>> {
    let app = see.app;
    let twelve = app.layout.prefs.twelve_hour_clock;
    let rows = see.later();
    let mut list = Sorted::new(slots, rows.len());
    for (at, later) in near(inbox, &rows) {
        let place = see.place(&later.room);
        let under = if place.unread {
            tr("New messages").to_owned()
        } else {
            crate::place_menus::sent(later.added_at / 1000, twelve)
        };
        let go = message(Event::Continue(later.room.clone()));
        let onward = action(&app.theme, tr("Continue"), Kind::Ghost, Some(go.clone()));
        let done = Event::Later(later.room.clone(), false);
        let tile = card(
            app,
            &place.name,
            chat(app, &later.room, &place, under),
            go,
            vec![
                onward.small().into(),
                tool(app, Icon::Check, tr("Done"), done),
            ],
        );
        list.push(crate::app::key(&later.room), at, tile);
    }
    (!rows.is_empty()).then_some(list)
}

/// The drafts; none without any.
fn drafts<'a>(see: &See<'a>, inbox: &Inbox, slots: Slots) -> Option<Sorted<'a, Message>> {
    let app = see.app;
    let rows = see.drafts();
    let mut list = Sorted::new(slots, rows.len());
    for (at, (room, draft)) in near(inbox, &rows) {
        let place = see.place(room);
        let tile = card(
            app,
            &place.name,
            chat(app, room, &place, draft.trim().replace('\n', " ")),
            Message::Bar(window_bar::Event::InboxOpen(room.to_owned())),
            vec![tool(
                app,
                Icon::Trash,
                tr("Delete draft"),
                Event::DeleteDraft(room.to_owned()),
            )],
        );
        list.push(crate::app::key(room), at, tile);
    }
    (!rows.is_empty()).then_some(list)
}

/// The conversations that wait for an answer, each with what was said last
/// and how long ago; none without any.
fn waiting<'a>(see: &See<'a>, inbox: &Inbox, slots: Slots) -> Option<Sorted<'a, Message>> {
    let app = see.app;
    let now = clock::now_ms() / 1000;
    let rows = see.waiting();
    let mut list = Sorted::new(slots, rows.len());
    for (at, room) in near(inbox, &rows) {
        // They're those with one.
        let Some(preview) = room.preview.as_deref() else {
            continue;
        };
        let place = see.place(&room.id);
        let said = spoiler::hide(&crate::sidebar::said(preview));
        let waited = clock::lasted(preview.at / 1000, now);
        let tile = card(
            app,
            &place.name,
            chat(app, &room.id, &place, format!("{waited} · {said}")),
            Message::Bar(window_bar::Event::InboxOpen(room.id.clone())),
            vec![tool(
                app,
                Icon::Check,
                tr("No reply needed"),
                Event::NoReply(room.id.clone()),
            )],
        );
        list.push(crate::app::key(&room.id), at, tile);
    }
    (!rows.is_empty()).then_some(list)
}

/// The tasks: those to do, the newest first, then those done, the last ticked
/// first; none without any. Each keeps its tile as it moves, which slides to
/// its new place.
fn tasks<'a>(see: &See<'a>, inbox: &'a Inbox, slots: Slots) -> Option<Sorted<'a, Message>> {
    let app = see.app;
    let (mut left, mut done): (Vec<&'a ToDoTask>, Vec<&'a ToDoTask>) = see
        .tasks()
        .into_iter()
        .partition(|task| task.done_at.is_none());
    left.sort_by_key(|task| std::cmp::Reverse(task.made_at));
    done.sort_by_key(|task| std::cmp::Reverse(task.done_at));
    // None is the heading over those done.
    let mut rows: Vec<Option<&'a ToDoTask>> = left.into_iter().map(Some).collect();
    if !done.is_empty() {
        rows.push(None);
        rows.extend(done.into_iter().map(Some));
    }
    let mut list = Sorted::new(slots, rows.len());
    for (at, task) in near(inbox, &rows) {
        if let Some(task) = task {
            list.push(crate::app::key(&task.id), at, task_tile(see, inbox, task));
            continue;
        }
        let clear = Some(message(Event::ClearDone));
        let words = row![
            text(tr("Done"))
                .size(14)
                .font(BOLD)
                .color(app.theme.secondary)
                .width(Length::Fill),
            action(&app.theme, tr("Clear done"), Kind::Ghost, clear).small(),
        ]
        .align_y(Alignment::Center);
        let heading = container(words).center_y(Length::Fill);
        list.push(crate::app::key("done"), at, heading);
    }
    (!rows.is_empty()).then_some(list)
}

/// A task: its box, its words with a line through them once it's done, who
/// wrote the message it's from and where, and its buttons.
fn task_tile<'a>(see: &See<'a>, inbox: &'a Inbox, task: &'a ToDoTask) -> Element<'a, Message> {
    let app = see.app;
    let theme = &app.theme;
    let done = task.done_at.is_some();
    let editing = inbox.to_do.editing.as_ref();
    if let Some((_, written)) = editing.filter(|(id, _)| *id == task.id) {
        return container(
            row![
                form::field(theme, EDIT_FIELD, tr("Write a task"), written)
                    .on_input(|written| message(Event::EditText(written)))
                    .on_submit(message(Event::EditDone)),
                tool(app, Icon::Check, tr("Save"), Event::EditDone),
                tool(app, Icon::X, tr("Cancel"), Event::EditLeft),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        )
        .center_y(Length::Fill)
        .into();
    }
    let source = task.message.as_ref();
    let words = if task.text.is_empty() {
        source.map(crate::bookmark_shelf::line).unwrap_or_default()
    } else {
        task.text.clone()
    };
    let tick = message(Event::Tick(task.id.clone(), !done));
    let check = press(
        words.as_str(),
        Role::Switch(done),
        theme.text,
        Some(tick.clone()),
    )
    .round(4.0, -1.0)
    .wrap(
        button(app.look().checkbox(done, false))
            .padding(6)
            .on_press(tick)
            .style(lit_style(None, theme.wash(0.06), 4.0)),
    );
    let ink = if done { theme.muted } else { theme.text };
    let line = Space::new().width(Length::Fill).height(1);
    let mut said = column![stack![
        elide(words.clone()).size(15).color(ink),
        container(motion::underline(line, done, theme.muted)).center_y(Length::Fill),
    ]]
    .spacing(2);
    if let Some(source) = source {
        let place = see.place(&source.room).name;
        let author = source.message.as_ref().map(|from| from.author.as_str());
        let from = match author.filter(|author| !author.is_empty() && *author != place) {
            Some(author) => format!("{author} · {place}"),
            None => place,
        };
        said = said.push(elide(from).size(12).color(theme.muted));
    }
    let said = container(said).width(Length::Fill).clip(true);
    let said: Element<'a, Message> = match source {
        Some(source) => {
            let go = window_bar::Event::InboxJump(source.room.clone(), source.item.clone());
            let go = Message::Bar(go);
            let face = button(said)
                .padding([4, 6])
                .width(Length::Fill)
                .on_press(go.clone())
                .style(lit_style(None, theme.wash(0.06), 6.0));
            key_button(words, theme.text, 6.0, Some(go), face)
        }
        None => container(said).padding([4, 6]).into(),
    };
    let (ground, edge) = (theme.wash(0.03), theme.line);
    container(
        row![
            check,
            said,
            tool(app, Icon::Pencil, tr("Edit"), Event::Edit(task.id.clone())),
            tool(
                app,
                Icon::Trash,
                tr("Remove"),
                Event::Remove(task.id.clone())
            ),
        ]
        .spacing(4)
        .align_y(Alignment::Center),
    )
    .padding([0, 6])
    .center_y(Length::Fill)
    .style(move |_| crate::style::outlined(ground, edge, 10.0))
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_rows_near_the_view_are_made() {
        let mut inbox = Inbox::default();
        let rows: Vec<usize> = (0..500).collect();
        let made = |inbox: &Inbox, rows: &[usize]| -> Vec<usize> {
            near(inbox, rows).map(|(_, row)| row).collect()
        };
        let top = made(&inbox, &rows);
        assert_eq!(top[0], 0);
        assert!(top.len() < 40, "{}", top.len());
        // Each place in the view has its row, and the last is there.
        inbox.to_do.offset = 100.0 * (ROW + GAP);
        let middle = made(&inbox, &rows);
        assert!((100..112).all(|row| middle.contains(&row)));
        inbox.to_do.offset = 500.0 * (ROW + GAP);
        assert_eq!(made(&inbox, &rows).last(), Some(&499));
        // One that grew shorter shows what's left.
        assert_eq!(made(&inbox, &rows[..3]), [0, 1, 2]);
    }
}
