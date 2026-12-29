//! A Discord thread beside the open channel, in place of its member list,
//! as Discord opens a thread from a message: its header (More, Open in
//! full view, Close), its timeline, and a composer of its own with the
//! reply's bar and files; and Discord's "New Thread" form in the same
//! place: the message it starts from, its name, whether it's private, and
//! the first message.
//!
//! Side by Side (`split.rs`) keeps a whole conversation in the same place,
//! with the same list and composer, at a width of its own.
//!
//! The thread's rows are the timeline's own (`timeline_row`), numbered
//! from [`ASIDE`] so the messages they send say which timeline they're
//! in. Its state goes when it closes, and with it its pictures' copies.

use crate::widgets::scroll_view;
use std::{sync::Arc, time::Instant};

use backcord_core::application::{Action, ThreadFrom};
use iced::{
    Alignment, Element, Length, Padding, Task,
    widget::{
        Id, Space, column, container, mouse_area, operation, row, scrollable, scrollable::Viewport,
        stack, text,
    },
};

use crate::{
    app::{App, Message, Messages, key},
    composer::{Event as Write, Writing},
    controls::{self, Kind, bar},
    elide::elide,
    field::{self, Draft, Field},
    fonts::BOLD,
    form,
    pictures::Icon,
    popover::{Popover, Side},
    style::{corners, rounded},
    sync::MARGIN,
    timeline::{ASIDE, Edge, Marks, RowLook},
    widgets::{Found, Rows, Watch, hold::hold},
};

/// The panel's header, its least and most width, and the width it opens at.
pub const HEAD: f32 = 48.0;
pub const WIDTH: f32 = 420.0;
const LEAST: f32 = 320.0;
const MOST: f32 = 800.0;
/// The room the conversation keeps beside it.
pub const CHAT_KEPT: f32 = 420.0;
/// A side composer's field, with one line of text.
const TALL: f32 = 50.0;
/// The thread's list and composer, for the app's scroll and focus tasks.
pub const LIST: &str = "aside";
pub const COMPOSER: &str = "aside-composer";
/// The New Thread form's name field and first message.
pub const NAME: &str = "new-thread-name";
pub const FIRST: &str = "new-thread-first";
/// How long between reports of the rows in view, as the timeline's.
const REPORT_EVERY: std::time::Duration = std::time::Duration::from_millis(50);
/// Rows reported either side of those in view.
const REPORT_MARGIN: usize = 6;

/// The thread beside the channel, as the window shows it.
pub struct Aside {
    pub room: String,
    pub name: String,
    /// A thread or a post; else the conversation Side by Side keeps here,
    /// `direct` when it's a DM.
    pub thread: bool,
    pub direct: bool,
    pub ready: bool,
    pub loading: bool,
    pub start: bool,
    pub failed: bool,
    pub messages: Messages,
    pub looks: Vec<RowLook>,
    pub heights: Vec<f32>,
    pub tops: Vec<f32>,
    pub found: Found,
    /// Its list's height as last laid out (`Timeline::floor`).
    pub floor: crate::widgets::Floor,
    /// Its viewport, as its scrollable (anchored to the bottom) reports it.
    pub from_end: f32,
    pub height: f32,
    pub width: f32,
    /// The message just jumped to here, tinted a moment, and the number of
    /// that jump: the channel's own is `Timeline::jump_lit`.
    pub lit: Option<String>,
    pub jumps: u64,
    reported: Option<Instant>,
    /// A report held back by the throttle is due: the view as it is then
    /// goes, so where a scroll stopped is told.
    report_due: bool,
}

impl Aside {
    fn new(room: String, width: f32, height: f32) -> Self {
        Self {
            room,
            name: String::new(),
            thread: true,
            direct: false,
            ready: false,
            loading: false,
            start: false,
            failed: false,
            messages: Messages::default(),
            looks: Vec::new(),
            heights: Vec::new(),
            tops: vec![0.0],
            found: Found::default(),
            floor: Default::default(),
            from_end: 0.0,
            height,
            width,
            lit: None,
            jumps: 0,
            reported: None,
            report_due: false,
        }
    }

    pub fn total_height(&self) -> f32 {
        self.tops.last().copied().unwrap_or(0.0)
    }

    /// Its list's height: as last laid out where that's more than was last
    /// reported, as a list its rows fit in reports nothing.
    fn view_height(&self) -> f32 {
        self.height.max(self.floor.get())
    }

    /// The room above a short thread held down to its list's foot.
    pub fn lead(&self) -> f32 {
        crate::timeline::lead(&self.floor, self.height, self.total_height())
    }

    /// Where the view's top is among the rows.
    pub fn view_top(&self) -> f32 {
        (self.total_height() - self.view_height() - self.from_end).max(0.0)
    }

    /// The row at the view's top while someone reads earlier messages;
    /// none at the end, which the list follows.
    fn top_row(&self) -> Option<usize> {
        if self.from_end <= 2.0 || self.heights.is_empty() {
            return None;
        }
        let top = self.view_top();
        let index = self.tops[1..].partition_point(|end| *end <= top);
        Some(index.min(self.heights.len() - 1))
    }

    /// The history's edge's height, over the first row's message.
    fn edge_height(&self) -> f32 {
        if self.ready {
            crate::timeline::EDGE
        } else {
            0.0
        }
    }

    /// Where row `index`'s message starts among the rows, under what's
    /// over it in its row, as `timeline::scroll::message_top`.
    fn message_top(&self, index: usize) -> f32 {
        let edge = if index == 0 { self.edge_height() } else { 0.0 };
        let over = self
            .looks
            .get(index)
            .map_or(0.0, crate::timeline::top_space);
        self.tops[index] + edge + over
    }

    /// While someone reads earlier messages, the one at the view's top and
    /// how far past its top the view starts (`timeline::scroll::reading`).
    fn reading(&self) -> Option<(String, f32)> {
        let index = self.top_row()?;
        let item = self.messages.get(index)?.item.clone();
        Some((item, self.view_top() - self.message_top(index)))
    }

    /// Puts the message [`Self::reading`] found back where it was in the
    /// view, whatever came, went or changed height around it
    /// (`timeline::scroll::keep_reading`).
    fn keep_reading(&mut self, reading: Option<(String, f32)>) -> Task<Message> {
        let Some((item, into)) = reading else {
            return Task::none();
        };
        let Some(index) = self
            .messages
            .iter()
            .position(|message| message.item == item)
        else {
            return Task::none();
        };
        let top = (self.message_top(index) + into).max(0.0);
        let from_end = (self.total_height() - self.view_height() - top).max(0.0);
        let by = from_end - self.from_end;
        if by.abs() <= 0.5 {
            return Task::none();
        }
        self.from_end = from_end;
        operation::scroll_by(LIST, scrollable::AbsoluteOffset { x: 0.0, y: by })
    }

    /// The rows in view, and `margin` beyond.
    fn in_view(&self, margin: f32) -> (usize, usize) {
        let top = self.view_top();
        let bottom = top + self.view_height();
        let count = self.heights.len();
        let first = self.tops[1..].partition_point(|end| *end <= top - margin);
        let last = self.tops[..count].partition_point(|start| *start < bottom + margin);
        (first.min(count), last.max(first).min(count))
    }

    /// Puts row `index` at the view's top.
    fn show_row(&mut self, index: usize) -> Task<Message> {
        let below = self.total_height() - self.view_height() - self.tops[index];
        self.from_end = below.max(0.0);
        let y = Some(self.from_end);
        operation::scroll_to(LIST, scrollable::AbsoluteOffset { x: None, y })
    }

    fn place_rows(&mut self) {
        self.tops.clear();
        let mut top = 0.0;
        self.tops.push(top);
        for height in &self.heights {
            top += height;
            self.tops.push(top);
        }
    }

    fn edge(&self) -> Edge {
        Edge {
            ready: self.ready,
            loading: self.loading,
            failed: self.failed,
            start: self.start,
            thread: self.thread,
            direct: self.direct,
            name: self.name.clone(),
            ..Edge::default()
        }
    }
}

/// The composers of the thread beside and of the New Thread form.
#[derive(Default)]
pub struct Drafts {
    pub aside: Draft,
    pub aside_known: String,
    pub first: Draft,
    pub first_known: String,
    /// The form's name, as typed, and the message it starts from.
    pub name: String,
    pub starter: Option<crate::found::Found>,
}

#[derive(Clone, Debug)]
pub enum Event {
    Scrolled(Viewport),
    /// A report the throttle held back fell due.
    Report,
    /// The tint on the message jumped to is over, for the jump numbered so.
    LitFaded(u64),
    Measured(Vec<(u64, f32)>),
    Earlier,
    Close,
    Expand,
    More,
    Send,
    Attach,
    CancelReply,
    TogglePing,
    /// A thread to show beside its channel: View Thread, a thread's link,
    /// a list's row with Shift.
    Open(String),
    /// Create Thread from a message's menu.
    Start(String),
    /// The form: its name, private or not, Create, its close and the
    /// question before leaving it.
    Name(String),
    Private(bool),
    Create,
    CloseForm,
    Leave,
    Stay,
    Jump(String),
    /// Its edge dragged this far since the press, let go, or double
    /// clicked back to the width it opens at.
    Resize(f32),
    Resized,
    ResetWidth,
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Scrolled(viewport) => {
            let Some(aside) = &mut app.aside else {
                return Task::none();
            };
            // Where it was read, before its rows wrap to another width.
            let reading = aside.reading();
            aside.from_end = viewport.absolute_offset().y;
            let was = std::mem::replace(&mut aside.height, viewport.bounds().height);
            let mut resized = (aside.height - was).abs() > 1.0;
            let width = viewport.bounds().width + 1.0;
            let mut kept = Task::none();
            if (width - aside.width).abs() > 1.0 {
                resized = true;
                aside.width = width;
                aside.heights.clear();
                let same = aside.messages.clone();
                measure_aside(app, &same, true);
                kept = keep_aside(app, reading);
            }
            // Another size may show more elsewhere too.
            let ask = if resized {
                app.ask()
            } else {
                app.ask_scrolled(crate::sync::Scrolled::Messages)
            };
            Task::batch([kept, aside_report(app), ask])
        }
        Event::Report => {
            if let Some(aside) = &mut app.aside {
                aside.report_due = false;
            }
            aside_report(app)
        }
        Event::LitFaded(jump) => {
            // Jumped again meanwhile, that one's tint stays its whole time.
            if let Some(aside) = &mut app.aside
                && aside.jumps == jump
            {
                aside.lit = None;
            }
            Task::none()
        }
        Event::Measured(heights) => {
            let reading = app.aside.as_ref().and_then(|aside| aside.reading());
            if !aside_found(app, heights) {
                return Task::none();
            }
            Task::batch([keep_aside(app, reading), aside_report(app)])
        }
        Event::Earlier => {
            app.client.dispatch(Action::AsideEarlier);
            app.sync()
        }
        Event::Close => {
            app.client.dispatch(Action::CloseAside);
            Task::batch([app.sync(), crate::composer::refocus(app)])
        }
        Event::Expand => {
            app.client.dispatch(Action::ExpandAside);
            Task::batch([app.sync(), crate::composer::refocus(app)])
        }
        Event::More => {
            let Some(room) = app.aside.as_ref().map(|aside| aside.room.clone()) else {
                return Task::none();
            };
            let at = app.pressed.get();
            let at = iced::Point::new(at.x - 200.0, at.y + 20.0);
            if app.client.state().split_shown() {
                return crate::place_menus::open_place_menu(app, &room, at, false);
            }
            crate::place_menus::open_thread_more(app, &room, at)
        }
        Event::Send => send_aside(app),
        Event::Attach => attach_aside(app),
        Event::CancelReply => {
            app.client.dispatch(Action::CancelAsideCompose);
            Task::batch([app.sync(), operation::focus(COMPOSER)])
        }
        Event::TogglePing => {
            app.client.dispatch(Action::ToggleReplyPing { aside: true });
            Task::batch([app.sync(), operation::focus(COMPOSER)])
        }
        Event::Open(room) => {
            app.client.dispatch(Action::OpenAside(room));
            Task::batch([app.sync(), operation::focus(COMPOSER)])
        }
        Event::Start(item) => {
            app.client.dispatch(Action::NewThread {
                message: Some(item),
                from: ThreadFrom::Message,
            });
            Task::batch([app.sync(), operation::focus(FIRST)])
        }
        Event::Name(name) => {
            app.drafts.name.clone_from(&name);
            app.client.dispatch(Action::WriteNewThread {
                name: Some(name),
                body: None,
            });
            app.sync()
        }
        Event::Private(private) => {
            app.client.dispatch(Action::SetThreadPrivate(private));
            app.sync()
        }
        Event::Create => {
            app.client.dispatch(Action::WriteNewThread {
                name: Some(app.drafts.name.clone()),
                body: Some(app.drafts.first.text()),
            });
            app.client.dispatch(Action::CreateThread);
            app.sync()
        }
        Event::CloseForm => {
            app.client.dispatch(Action::CloseNewThread);
            Task::batch([app.sync(), crate::composer::refocus(app)])
        }
        Event::Leave => {
            app.client.dispatch(Action::LeaveNewThread);
            Task::batch([app.sync(), crate::composer::refocus(app)])
        }
        Event::Stay => {
            app.client.dispatch(Action::StayInNewThread);
            Task::batch([app.sync(), operation::focus(FIRST)])
        }
        Event::Jump(item) => {
            app.client.dispatch(Action::Jump(item));
            app.sync()
        }
        // Over the whole chat, its edge has nowhere to go.
        Event::Resize(_) | Event::Resized
            if crate::conversation::side_alone(app.window.width, &app.layout) =>
        {
            app.aside_drag = None;
            Task::none()
        }
        Event::Resize(by) => {
            let from = *app.aside_drag.get_or_insert(aside_width(app));
            let width = aside_room(app, from - by);
            *kept_width(app).0 = Some(width);
            Task::none()
        }
        Event::Resized => {
            app.aside_drag = None;
            let width = aside_width(app);
            let key = kept_width(app).1;
            crate::layout::store(app.client.root(), key, width);
            Task::none()
        }
        Event::ResetWidth => {
            app.aside_drag = None;
            // A conversation's is half the column, whatever the window's size.
            if app.client.state().split_shown() {
                app.layout.split_chat_width = None;
                crate::layout::forget(app.client.root(), "split_chat_width");
                return Task::none();
            }
            app.layout.aside_width = Some(WIDTH);
            crate::layout::store(app.client.root(), "aside_width", WIDTH);
            Task::none()
        }
    }
}

/// Where the width of what shows beside is kept, and its key: a
/// conversation's is its own, so a thread's stays as it was.
fn kept_width(app: &mut App) -> (&mut Option<f32>, &'static str) {
    if app.client.state().split_shown() {
        (&mut app.layout.split_chat_width, "split_chat_width")
    } else {
        (&mut app.layout.aside_width, "aside_width")
    }
}

/// `width` within what the panel may take: 320 to 800 px, more for a
/// conversation kept beside, and no more than leaves the open one 420 px.
fn aside_room(app: &App, width: f32) -> f32 {
    let widest = if app.client.state().split_shown() {
        f32::INFINITY
    } else {
        MOST
    };
    let most = (app.window.width
        - crate::free_layout::right_width(&app.layout)
        - CHAT_KEPT
        - crate::conversation::chat_left(app))
    .clamp(LEAST, widest);
    width.clamp(LEAST, most)
}

/// Takes in the core's thread beside the channel and New Thread form:
/// a new thread starts from nothing, one gone lets go of its rows.
pub fn thread_sync(app: &mut App) -> Task<Message> {
    let state = app.client.state();
    let Some(core) = state.aside.as_ref() else {
        // Once, as the thread closes: a new editor each sync takes the
        // font system's lock the renderer shapes with.
        if app.aside.take().is_some() || !app.drafts.aside.is_empty() {
            app.drafts.aside.reset("");
        }
        app.drafts.aside_known.clear();
        return new_thread_sync(app);
    };
    let width = aside_width(app);
    if app
        .aside
        .as_ref()
        .is_none_or(|aside| aside.room != core.room)
    {
        app.aside = Some(Box::new(Aside::new(
            core.room.clone(),
            width,
            app.window.height,
        )));
        // Keys typed anywhere go to it from when it opens; a conversation
        // kept beside, back on its own, leaves them where they went.
        if !state.split_shown() {
            app.composer.writing_last = Writing::Aside;
        }
        let draft = state.aside_draft().to_owned();
        app.drafts.aside.reset(&draft);
        app.drafts.aside_known = draft;
        // Its commands' list is its own.
        if app.composer.suggest.field == Writing::Aside {
            app.composer.suggest.list_anew();
        }
    }
    let (name, thread, direct) = state
        .aside_room()
        .map(|room| (room.name.clone(), !state.split_shown(), room.direct))
        .unwrap_or((String::new(), true, false));
    let (ready, loading, start, failed) = (
        core.ready,
        core.loading_history,
        core.history_start,
        core.history_failed,
    );
    let messages = core.messages.clone();
    let seen = core.seen.clone();
    let draft = state.aside_draft().to_owned();
    if draft != app.drafts.aside_known {
        if draft != app.drafts.aside.text() {
            app.drafts.aside.reset(&draft);
        }
        app.drafts.aside_known = draft;
    }
    let Some(aside) = &mut app.aside else {
        return Task::none();
    };
    let edge_changed =
        (aside.ready, aside.loading, aside.start, aside.failed) != (ready, loading, start, failed);
    // What someone reads stays put as messages come, go or change around it,
    // the next one that stays once it's deleted.
    let reading =
        crate::timeline::scroll::staying(&aside.messages, aside.reading(), &messages, |index| {
            aside.message_top(index)
        });
    aside.name = name;
    (aside.thread, aside.direct) = (thread, direct);
    aside.ready = ready;
    aside.loading = loading;
    aside.start = start;
    aside.failed = failed;
    let mut tasks = Vec::new();
    if edge_changed || !Arc::ptr_eq(&aside.messages, &messages) {
        // A thread short enough to fit reports no scroll: its rows are told
        // of all the same, for their pictures to load.
        if !aside.report_due {
            aside.report_due = true;
            tasks.push(crate::after(REPORT_EVERY, Message::Thread(Event::Report)));
        }
        let old = std::mem::replace(&mut aside.messages, messages.clone());
        tasks.push(crate::menus::close_deleted(app, &old, &messages));
        app.seen_aside = seen;
        measure_aside(app, &old, edge_changed);
        tasks.push(keep_aside(app, reading));
        // Whatever was sent there while earlier messages were read shows, as
        // in the channel.
        if crate::timeline::scroll::sent_here(&old, &messages)
            && let Some(aside) = &mut app.aside
            && aside.from_end > 2.0
        {
            aside.from_end = 0.0;
            tasks.push(operation::scroll_to(
                LIST,
                scrollable::AbsoluteOffset {
                    x: None,
                    y: Some(0.0),
                },
            ));
        }
    }
    tasks.push(aside_earlier(app));
    tasks.push(new_thread_sync(app));
    Task::batch(tasks)
}

/// The New Thread form's first message follows the core's.
fn new_thread_sync(app: &mut App) -> Task<Message> {
    match app.client.state().new_thread() {
        Some(form) => {
            if form.body != app.drafts.first_known {
                if form.body != app.drafts.first.text() {
                    app.drafts.first.reset(&form.body);
                }
                app.drafts.first_known = form.body.clone();
            }
            if form.name != app.drafts.name {
                app.drafts.name = form.name.clone();
            }
            let item = form.message.clone();
            if app.drafts.starter.as_ref().map(|found| &found.message.item) != item.as_ref() {
                let message = item.and_then(|item| app.client.state().message(&item).cloned());
                app.drafts.starter =
                    message.map(|message| crate::found::found(app, Arc::new(message)));
            }
        }
        None => {
            if !app.drafts.first_known.is_empty() || !app.drafts.first.is_empty() {
                app.drafts.first.reset("");
                app.drafts.first_known.clear();
            }
            app.drafts.name.clear();
            app.drafts.starter = None;
        }
    }
    Task::none()
}

/// Brings the message `item` of the thread beside to its view's top, tinted
/// a moment as one jumped to in the channel is; none when it isn't among
/// those loaded there.
pub fn jump_beside(app: &mut App, item: &str) -> Option<Task<Message>> {
    let aside = app.aside.as_mut()?;
    let index = aside
        .messages
        .iter()
        .position(|message| message.item == item)?;
    let shown = aside.show_row(index);
    aside.lit = Some(item.to_owned());
    aside.jumps += 1;
    let faded = Message::Thread(Event::LitFaded(aside.jumps));
    Some(Task::batch([
        shown,
        crate::after(crate::timeline::JUMP_LIT, faded),
    ]))
}

/// The quote of the reply `from` was clicked: when the reply is in the
/// thread beside, the message `to` it quotes shows there, or in the thread
/// opened in full view when it isn't loaded yet, as only the open
/// conversation loads the messages around one. None when it isn't.
pub fn jump_quoted(app: &mut App, from: &str, to: &str) -> Option<Task<Message>> {
    let aside = app.aside.as_ref()?;
    if !aside.messages.iter().any(|message| message.item == from) {
        return None;
    }
    let (room, whole) = (aside.room.clone(), aside.start);
    if let Some(task) = jump_beside(app, to) {
        return Some(task);
    }
    // A message of the channel's shows there, as a click on any quote did.
    if app
        .timeline
        .messages
        .iter()
        .any(|message| message.item == to)
    {
        return None;
    }
    app.client.dispatch(if whole {
        Action::Notice(
            backcord_iced_kit::i18n::tr(
                "BACKCORD couldn't find that message. It may have been deleted.",
            )
            .to_owned(),
        )
    } else {
        Action::JumpInRoom {
            room,
            item: to.to_owned(),
        }
    });
    Some(app.sync())
}

/// A long message of the thread beside folded: its start shows, as in the
/// channel (`timeline::unfold`).
pub fn folded(app: &mut App, item: &str) -> Task<Message> {
    let Some(aside) = &mut app.aside else {
        return Task::none();
    };
    let Some(index) = aside
        .messages
        .iter()
        .position(|message| message.item == item)
    else {
        return Task::none();
    };
    if aside.from_end <= 2.0 || aside.tops[index] >= aside.view_top() {
        return Task::none();
    }
    let edge = if index == 0 { aside.edge_height() } else { 0.0 };
    let height = crate::timeline::row_height(
        &aside.messages[index],
        &aside.looks[index],
        aside.width - 1.0,
        edge,
        true,
    );
    if height < aside.heights[index] {
        aside.heights[index] = height;
        aside.place_rows();
    }
    aside.show_row(index)
}

/// Works out the thread's rows as the timeline's are (`measured_rows`).
fn measure_aside(app: &mut App, old: &Messages, edge_changed: bool) {
    let Some(aside) = &app.aside else {
        return;
    };
    let marks = Marks {
        seen: app.seen_aside.as_deref(),
        first_unread: None,
    };
    let (looks, heights) = app.measured_rows(crate::sync::Measuring {
        old,
        old_looks: &aside.looks,
        old_heights: &aside.heights,
        messages: &aside.messages,
        marks,
        width: aside.width - 1.0,
        edge: aside.edge_height(),
        edge_changed,
        foot: 0.0,
    });
    if let Some(aside) = &mut app.aside {
        aside.looks = looks;
        aside.heights = heights;
        aside.place_rows();
        // A time counting down here goes on though the channel's rows, which
        // say it for both, aren't measured again.
        if aside
            .messages
            .iter()
            .any(|message| crate::timeline::clocks::relative_time(message))
        {
            app.timeline.clocks.relative = true;
        }
    }
}

/// [`Aside::keep_reading`] in the thread beside.
fn keep_aside(app: &mut App, reading: Option<(String, f32)>) -> Task<Message> {
    match &mut app.aside {
        Some(aside) => aside.keep_reading(reading),
        None => Task::none(),
    }
}

/// Heights the thread's rows found at their last layout; whether any was
/// another than was known.
fn aside_found(app: &mut App, heights: Vec<(u64, f32)>) -> bool {
    let Some(aside) = &mut app.aside else {
        return false;
    };
    let (first, last) = aside.in_view(MARGIN);
    let mut changed = false;
    for (row, height) in heights {
        if let Some(index) = (first..last).find(|&index| key(&aside.messages[index].item) == row)
            && (aside.heights[index] - height).abs() > 0.5
        {
            aside.heights[index] = height;
            changed = true;
        }
    }
    if changed {
        aside.place_rows();
    }
    changed
}

/// Heights found since the last message, taken in before the next.
pub fn take_aside_found(app: &mut App) {
    let Some(found) = app
        .aside
        .as_ref()
        .map(|aside| std::mem::take(&mut *aside.found.borrow_mut()))
    else {
        return;
    };
    if !found.is_empty() {
        aside_found(app, found);
    }
}

/// Earlier messages load as the list nears its top, a page at a time,
/// until the first; after a failure they wait for Retry.
fn aside_earlier(app: &mut App) -> Task<Message> {
    let busy = app.client.state().busy;
    let Some(aside) = &app.aside else {
        return Task::none();
    };
    let wants = aside.ready
        && !busy
        && !aside.messages.is_empty()
        && !aside.loading
        && !aside.start
        && !aside.failed
        && aside.view_top() < aside.view_height();
    if wants {
        app.client.dispatch(Action::AsideEarlier);
    }
    Task::none()
}

/// Tells the core which of the thread's rows are in view, at most every
/// 50 ms, so their pictures load and they're read.
fn aside_report(app: &mut App) -> Task<Message> {
    let Some(aside) = &mut app.aside else {
        return Task::none();
    };
    if aside.messages.is_empty() {
        return aside_earlier(app);
    }
    // At most one every REPORT_EVERY, the last after the throttle.
    if let Some(since) = aside.reported.map(|reported| reported.elapsed())
        && since < REPORT_EVERY
    {
        if aside.report_due {
            return aside_earlier(app);
        }
        aside.report_due = true;
        return Task::batch([
            aside_earlier(app),
            crate::after(REPORT_EVERY - since, Message::Thread(Event::Report)),
        ]);
    }
    aside.reported = Some(Instant::now());
    let (first, last) = aside.in_view(0.0);
    let end = aside.messages.len() - 1;
    let items = aside.messages
        [first.saturating_sub(REPORT_MARGIN).min(end)..=(last + REPORT_MARGIN).min(end)]
        .iter()
        .map(|message| message.item.clone())
        .collect();
    let room = aside.room.clone();
    app.client.dispatch(Action::VisibleMessages {
        room,
        items,
        at_end: false,
    });
    Task::batch([aside_earlier(app), app.sync()])
}

/// The rows of the thread in view, for the pictures they want.
pub fn aside_rows_in_view(app: &App) -> std::ops::Range<usize> {
    match &app.aside {
        Some(aside) => {
            let (first, last) = aside.in_view(MARGIN);
            first..last
        }
        None => 0..0,
    }
}

fn send_aside(app: &mut App) -> Task<Message> {
    if let Some(task) = crate::commands::command_enter(app, Writing::Aside) {
        return task;
    }
    if let Some(task) = crate::saved_replies::enter(app, Writing::Aside) {
        return task;
    }
    send_aside_gated(app, crate::sendguard::Passed::default())
}

/// The thread's draft sent, past Secret Guard's and Confirm Mass Mentions'
/// questions unless `passed` says they were answered (`sendguard.rs`). A
/// command written there is no message: it runs, unasked and at once.
pub(crate) fn send_aside_gated(app: &mut App, passed: crate::sendguard::Passed) -> Task<Message> {
    let commanding = crate::commands::command(app.client.state(), Writing::Aside).is_some();
    if !commanding
        && let Some(asks) = crate::sendguard::gate(app, crate::sendguard::Target::Aside, passed)
    {
        return asks;
    }
    if !commanding {
        app.client
            .dispatch(Action::SetAsideDraft(app.drafts.aside.text()));
    }
    // Undo Send, in Plugins: the message waits under its bar.
    if commanding || crate::sendguard::hold(app, None, true).is_none() {
        app.client.dispatch(Action::SendAside);
    }
    app.composer.suggest.clear(&mut app.client);
    // The end is followed from now on, not what was being read.
    if let Some(aside) = &mut app.aside {
        aside.from_end = 0.0;
    }
    let to_end = operation::scroll_to(
        LIST,
        scrollable::AbsoluteOffset {
            x: None,
            y: Some(0.0),
        },
    );
    Task::batch([app.sync(), to_end])
}

fn attach_aside(app: &App) -> Task<Message> {
    let Some(room) = app.aside.as_ref().map(|aside| aside.room.clone()) else {
        return Task::none();
    };
    // Cancelled, the field takes the keys again all the same.
    let chosen = move |files| {
        Message::Write(Write::Uploads(crate::uploads::Event::Chosen(
            room.clone(),
            files,
        )))
    };
    let cancelled = chosen(Vec::new());
    crate::uploads::pick_files(chosen, cancelled)
}

/// Whether the panel beside the conversation is the thread's or the
/// New Thread form.
pub fn aside_shown(app: &App) -> bool {
    (app.aside.is_some() || app.client.state().new_thread().is_some())
        && !crate::search::beside(app)
}

/// The panel's width, as dragged and kept, or the chat's whole column
/// where it lies over it ([`crate::conversation::side_alone`]).
pub fn aside_width(app: &App) -> f32 {
    if crate::conversation::side_alone(app.window.width, &app.layout) {
        return crate::conversation::column_width(app.window.width, &app.layout);
    }
    if app.client.state().split_shown() {
        let half = crate::conversation::column_width(app.window.width, &app.layout) / 2.0;
        return aside_room(app, app.layout.split_chat_width.unwrap_or(half));
    }
    aside_room(app, app.layout.aside_width.unwrap_or(WIDTH))
}

/// How dark the window goes under the question before leaving, in the
/// theme's shade.
const DIM: f32 = 0xa0 as f32 / 255.0;

/// A composer of a panel beside the conversation, as the thread and forms
/// have: a reply's bar over it, the files waiting, the Attach button, the
/// field (one of [`Writing`]'s), and Send. The thread's writes apps' commands
/// as the channel's does (`commands.rs`).
pub struct SideComposer<'a> {
    which: Writing,
    placeholder: String,
    enabled: bool,
    reply: Option<crate::composer::ReplyBar<'a>>,
    attach: Option<Option<Message>>,
    send: Option<(&'static str, Option<Message>, bool)>,
    tray: Option<Element<'a, Message>>,
}

impl<'a> SideComposer<'a> {
    pub fn new(which: Writing, placeholder: String) -> Self {
        Self {
            which,
            placeholder,
            enabled: true,
            reply: None,
            attach: None,
            send: None,
            tray: None,
        }
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// The reply's bar over it.
    pub fn reply(mut self, reply: crate::composer::ReplyBar<'a>) -> Self {
        self.reply = Some(reply);
        self
    }

    /// The Attach button, greyed without a message.
    pub fn attach(mut self, message: Option<Message>) -> Self {
        self.attach = Some(message);
        self
    }

    /// The Send button: its tip, what it sends, and whether it's lit.
    pub fn send(mut self, label: &'static str, message: Option<Message>, lit: bool) -> Self {
        self.send = Some((label, message, lit));
        self
    }

    /// The files waiting, over the field.
    pub fn tray(mut self, tray: Element<'a, Message>) -> Self {
        self.tray = Some(tray);
        self
    }

    pub fn view(self, cx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
        let theme = cx.look.theme;
        let draft = crate::composer::writing(cx, self.which);
        let command = crate::commands::command_line(cx, self.which);
        let placeholder = crate::commands::command_placeholder(cx, self.which);
        let field = Field::new(
            draft,
            Id::new(field_id(self.which)),
            placeholder.unwrap_or(self.placeholder),
            on_field(self.which),
            field::Colors {
                ground: iced::Color::TRANSPARENT,
                text: theme.text,
                placeholder: theme.placeholder,
                selection: theme.selection,
            },
        )
        .emoji(crate::composer::field_emoji(cx, draft))
        .enabled(self.enabled)
        .markdown()
        .spelling(&cx.composer.spelling, theme.danger)
        .passes(crate::shortcuts::field_passes(
            cx.state,
            cx.layout.prefs.compose_mode.unwrap_or(false) && !draft.is_empty(),
        ))
        .suggesting(crate::suggest::suggesting(cx, self.which))
        // Compose Mode and Typing Settings, as in the channel's composer.
        .compose_mode(cx.layout.prefs.compose_mode.unwrap_or(false))
        .caret_look(crate::look_more::caret(&cx.layout.prefs));
        // Ctrl+V takes files and pictures where the thread takes them, as
        // the channel's composer does.
        let field = if self.which == Writing::Aside && cx.state.aside_can_attach() {
            field.pastes()
        } else {
            field
        };
        let alone = (TALL, Padding::from([(TALL - 24.0) / 2.0, 6.0]));
        let field = crate::commands::with_field(cx, self.which, field, command, alone);
        let lift = |button: Element<'static, Message>| -> Element<'a, Message> {
            container(button).padding(Padding::ZERO.bottom(8)).into()
        };
        let mut line = row![].spacing(6).align_y(Alignment::End);
        if let Some(attach) = self.attach {
            line = line.push(lift(crate::composer::composer_button(
                cx,
                Icon::CirclePlus,
                backcord_iced_kit::i18n::tr("Attach files"),
                22,
                theme.secondary,
                attach,
            )));
        }
        line = line.push(field);
        if self.enabled {
            line = line.push(lift(crate::format::button(
                cx,
                crate::format::Target::Writing(self.which),
            )));
        }
        if let Some((label, message, lit)) = self.send {
            let tint = if lit { theme.accent } else { theme.secondary };
            line = line.push(lift(crate::composer::composer_button(
                cx,
                Icon::Send,
                label,
                20,
                tint,
                message,
            )));
        }
        let replying = self.reply.is_some();
        let radius = if replying {
            corners([0.0, 0.0, 10.0, 10.0])
        } else {
            10.0.into()
        };
        // The tray and the reply's bar come and go in columns of their own:
        // the field stays the same child, and keeps the keys.
        let mut tray = column![];
        if let Some(files) = self.tray {
            tray = tray.push(files);
        }
        let ground = theme.field;
        let line = container(line).padding(Padding::ZERO.left(8).right(8));
        let frame = container(column![tray, line])
            .width(Length::Fill)
            .style(move |_| rounded(ground, radius));
        let frame = Popover::new(
            frame,
            crate::suggest::suggestions_view(cx, self.which)
                .or_else(|| crate::commands::option_bar(cx, self.which)),
            Side::Above,
        );
        let mut over = column![];
        if let Some(reply) = self.reply {
            // Rising in as the channel's composer's does.
            over = over.push(crate::widgets::come::appear(
                crate::composer::reply_bar_for(
                    cx,
                    reply,
                    Message::Thread(Event::TogglePing),
                    Message::Thread(Event::CancelReply),
                ),
                crate::widgets::come::How::Rise(6.0),
            ));
        }
        container(column![over, frame])
            .padding(Padding {
                top: 0.0,
                right: 12.0,
                bottom: 12.0,
                left: 12.0,
            })
            .into()
    }
}

/// The id of a side composer's field.
pub fn field_id(which: Writing) -> &'static str {
    match which {
        Writing::Aside => COMPOSER,
        Writing::NewThread => FIRST,
        Writing::NewPost => crate::forum::BODY,
        Writing::Draft => crate::composer::COMPOSER,
        Writing::Edit => crate::composer::EDIT,
    }
}

fn on_field(which: Writing) -> fn(field::Event) -> Message {
    match which {
        Writing::Aside => |event| Message::Write(Write::Field(Writing::Aside, event)),
        Writing::NewThread => |event| Message::Write(Write::Field(Writing::NewThread, event)),
        Writing::NewPost => |event| Message::Write(Write::Field(Writing::NewPost, event)),
        Writing::Draft => |event| Message::Write(Write::Field(Writing::Draft, event)),
        Writing::Edit => |event| Message::Write(Write::Field(Writing::Edit, event)),
    }
}

/// Starts a thread from the composer's + menu or a list's Create.
pub fn start_from(from: ThreadFrom) -> Action {
    Action::NewThread {
        message: None,
        from,
    }
}

/// Whether this account can write in the thread beside.
pub fn aside_writes(ctx: crate::ctx::Ctx<'_>) -> bool {
    ctx.lanes
        .aside
        .is_some_and(|aside| ctx.state.can_write_in(&aside.room))
}

/// The thread's history edge, at its first row.
pub fn aside_edge<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    match ctx.lanes.aside {
        Some(aside) => {
            crate::timeline::view::edge_line(ctx, &aside.edge(), Message::Thread(Event::Earlier))
        }
        None => Space::new().into(),
    }
}

/// The thread beside the channel, or the New Thread form.
pub fn aside_view<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    if let Some(form) = new_thread_view(ctx) {
        return Some(panel(ctx, form));
    }
    let aside = ctx.lanes.aside?;
    let theme = ctx.look.theme;
    let (icon, close) = match (aside.thread, aside.direct) {
        (true, _) => (Icon::Thread, backcord_iced_kit::i18n::tr("Close thread")),
        (false, true) => (Icon::AtSign, backcord_iced_kit::i18n::tr("Close")),
        (false, false) => (Icon::Hash, backcord_iced_kit::i18n::tr("Close")),
    };
    let head = row![
        ctx.look.glyph(icon, 18, theme.muted),
        container(
            elide(aside.name.as_str())
                .size(16)
                .font(BOLD)
                .color(theme.text)
        )
        .width(Length::Fill),
        ctx.look
            .icon_button(
                Icon::Ellipsis,
                backcord_iced_kit::i18n::tr("More"),
                Message::Thread(Event::More)
            )
            .below(),
        ctx.look
            .icon_button(
                Icon::Maximize,
                backcord_iced_kit::i18n::tr("Open in full view"),
                Message::Thread(Event::Expand)
            )
            .below(),
        ctx.look
            .icon_button(Icon::X, close, Message::Thread(Event::Close))
            .below(),
    ];
    // Another thread's opened from the last: those messages stay until its
    // own are read.
    let waits = aside.messages.is_empty() && !aside.ready && !aside.failed;
    let list = hold(aside_list(ctx, aside), "aside", key(&aside.room), waits);
    let body = column![panel_head(ctx, head), list, aside_composer(ctx, aside),];
    Some(panel(ctx, body.into()))
}

/// The panel's frame: the edge on its left, its ground. A web page beside
/// the chat (`web_extras.rs`) has it too.
pub fn panel<'a>(ctx: crate::ctx::Ctx<'a>, body: Element<'a, Message>) -> Element<'a, Message> {
    let ground = ctx.look.theme.chat;
    let theme = ctx.look.theme;
    // Its edge drags it wider or narrower.
    let edge = crate::widgets::Splitter::new(
        theme.edge,
        theme.line,
        theme.faint,
        |by| Message::Thread(Event::Resize(by)),
        Message::Thread(Event::Resized),
        Message::Thread(Event::ResetWidth),
    );
    row![
        edge,
        container(body)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| crate::style::fill(ground)),
    ]
    .width(ctx.aside_width)
    .height(Length::Fill)
    .into()
}

/// A panel's header: its row, and the line under it.
pub fn panel_head<'a>(
    ctx: crate::ctx::Ctx<'a>,
    head: iced::widget::Row<'a, Message>,
) -> Element<'a, Message> {
    column![
        container(head.spacing(8).align_y(Alignment::Center))
            .padding(Padding::ZERO.left(16).right(10))
            .height(HEAD - 1.0)
            .align_y(Alignment::Center),
        bar(ctx.look.theme.line, Length::Fill, 1),
    ]
    .into()
}

fn aside_list<'a>(ctx: crate::ctx::Ctx<'a>, aside: &'a Aside) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    if aside.messages.is_empty() {
        // Still loading: rows the shape of messages, as the channel's.
        if !aside.ready {
            return if aside.failed {
                container(aside_edge(ctx)).center_y(Length::Fill).into()
            } else {
                crate::timeline::view::messages_skeleton(ctx)
            };
        }
        let words = match (aside.thread, aside.direct) {
            (true, _) => format!("This is the start of the {} thread.", aside.name),
            (false, true) => {
                format!(
                    "This is the beginning of your messages with {}.",
                    aside.name
                )
            }
            (false, false) => format!("This is the start of #{}.", aside.name),
        };
        let words = text(backcord_iced_kit::i18n::t(words))
            .size(14)
            .color(theme.muted)
            .center();
        return container(words)
            .padding([0, 16])
            .center(Length::Fill)
            .into();
    }
    let (first, last) = aside.in_view(MARGIN);
    // As the timeline's: read earlier, the row at the view's top and those
    // after it keep their tops as they're measured.
    let held = (first..last).find(|&index| {
        let item = &aside.messages[index].item;
        ctx.lanes.timeline.holds_foot(item)
    });
    let pivot = aside.top_row().map(|index| {
        let index = held.map_or(index, |held| index.max(held + 1));
        index.saturating_sub(first)
    });
    let mut rows = Rows::new(aside.total_height()).measured(
        |heights| Message::Thread(Event::Measured(heights)),
        aside.found.clone(),
        pivot,
    );
    for index in first..last {
        rows.push(
            key(&aside.messages[index].item),
            aside.tops[index],
            aside.heights[index],
            crate::timeline::view::timeline_row(ctx, ASIDE + index),
        );
    }
    // A short thread is held down, its newest message over the composer.
    let list = crate::widgets::held_scroll_view(rows, &aside.floor)
        .id(LIST)
        .on_scroll(|viewport| Message::Thread(Event::Scrolled(viewport)))
        .width(Length::Fill)
        .height(Length::Fill);
    // As the timeline's: a report builds the view again only when it
    // matters.
    let list = crate::widgets::Settle::with(
        list,
        |message| match message {
            Message::Thread(Event::Scrolled(viewport)) => Some(viewport),
            _ => None,
        },
        crate::timeline::view::hovered,
        0.0,
    );
    Watch::new(
        list,
        ctx.lanes
            .timeline
            .selection
            .is_some()
            .then_some(Message::SelectClear),
        ctx.lanes.timeline.selecting.then_some(Message::SelectEnd),
    )
    .into()
}

/// The thread's composer: the reply's bar over it, the files waiting,
/// Attach, the field and Send.
fn aside_composer<'a>(ctx: crate::ctx::Ctx<'a>, aside: &'a Aside) -> Element<'a, Message> {
    let state = ctx.state;
    let writes = state.can_write_in(&aside.room);
    let reply = crate::composer::reply_bar_info(state.aside_compose());
    let placeholder = if reply.is_some() {
        backcord_iced_kit::i18n::tr("Write a reply").to_owned()
    } else if let Some(room) = state.aside_room().filter(|_| !aside.thread) {
        // Its name as it is: a channel's may be a word of the table's.
        backcord_iced_kit::i18n::tf("Message {}", &[state.destination(room)])
    } else {
        backcord_iced_kit::i18n::t(format!("Message {}", aside.name))
    };
    // A command says itself what it still needs.
    let can_send = state.can_send_in(&aside.room)
        || (writes && crate::commands::command(state, Writing::Aside).is_some());
    let sending = state.sending.is_some();
    let mut composer = SideComposer::new(Writing::Aside, placeholder)
        .enabled(writes)
        .send(
            if sending {
                backcord_iced_kit::i18n::tr("Sending...")
            } else {
                backcord_iced_kit::i18n::tr("Send")
            },
            can_send.then_some(Message::Thread(Event::Send)),
            can_send,
        );
    if let Some(reply) = reply {
        composer = composer.reply(reply);
    }
    if let Some(tray) = crate::uploads::aside_tray(ctx) {
        composer = composer.tray(tray);
    }
    composer = composer.attach(
        state
            .aside_can_attach()
            .then_some(Message::Thread(Event::Attach)),
    );
    // Undo Send's bar, and Discord's notice over a locked thread's composer,
    // level with it.
    let over = [
        crate::sendguard::bar(ctx, &aside.room),
        crate::composer::thread_notice(ctx, &aside.room),
    ];
    // Always in a column of their own, so the field keeps the keys as they
    // come and go.
    let mut bars = column![];
    for bar in over.into_iter().flatten() {
        bars = bars.push(container(bar).padding(Padding::ZERO.left(12).right(12)));
    }
    let gathered = container(crate::composer::gathered_bars(ctx, Writing::Aside))
        .padding(Padding::ZERO.left(12).right(12));
    column![bars, gathered, composer.view(ctx)].into()
}

/// Discord's New Thread form, beside the channel.
fn new_thread_view<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    let form = ctx.state.new_thread()?;
    let theme = ctx.look.theme;
    let head = row![
        ctx.look.glyph(Icon::Thread, 18, theme.muted),
        container(
            elide(backcord_iced_kit::i18n::tr("New Thread"))
                .size(16)
                .font(BOLD)
                .color(theme.text)
        )
        .width(Length::Fill),
        ctx.look
            .icon_button(
                Icon::X,
                backcord_iced_kit::i18n::tr("Close"),
                Message::Thread(Event::CloseForm)
            )
            .below(),
    ];
    let mut fields = column![].spacing(16).padding(16).width(Length::Fill);
    if let Some(starter) = &ctx.drafts.starter {
        fields = fields.push(crate::found::found_view(
            ctx,
            starter,
            Message::Thread(Event::Jump(starter.message.item.clone())),
        ));
    }
    let placeholder = if form.default_name.is_empty() {
        backcord_iced_kit::i18n::tr("New Thread")
    } else {
        form.default_name.as_str()
    };
    let mut name = form::entry(theme, NAME, placeholder, &ctx.drafts.name);
    if !form.starting {
        name = name
            .on_input(|name| Message::Thread(Event::Name(name)))
            .on_submit(Message::Focus(FIRST));
    }
    fields = fields.push(
        column![
            form::heading(
                theme,
                if form.message.is_some() {
                    backcord_iced_kit::i18n::tr("THREAD NAME (OPTIONAL)")
                } else {
                    backcord_iced_kit::i18n::tr("THREAD NAME")
                }
            ),
            name,
        ]
        .spacing(8),
    );
    if form.can_private {
        let words = if form.private {
            backcord_iced_kit::i18n::tr(
                "Only people you invite and moderators can see. You can invite new people by @mentioning them.",
            )
        } else {
            backcord_iced_kit::i18n::tr("Only people you invite and moderators can see")
        };
        fields = fields.push(
            form::switch(
                backcord_iced_kit::i18n::tr("Private Thread"),
                form.private,
                (!form.only_private && !form.starting)
                    .then_some(Message::Thread(Event::Private(!form.private))),
            )
            .description(words)
            .view(ctx.look),
        );
    }
    if let Some(error) = &form.error {
        fields = fields.push(form::error(theme, backcord_iced_kit::i18n::t(error)));
    }
    let composer = SideComposer::new(
        Writing::NewThread,
        backcord_iced_kit::i18n::tr("Enter a message to start the conversation!").to_owned(),
    )
    .enabled(!form.starting)
    .send(
        if form.starting {
            backcord_iced_kit::i18n::tr("Creating...")
        } else {
            backcord_iced_kit::i18n::tr("Create Thread")
        },
        (!form.starting).then_some(Message::Thread(Event::Create)),
        !form.starting && !ctx.drafts.first.is_empty(),
    )
    .view(ctx);
    let body: Element<'a, Message> = column![
        panel_head(ctx, head),
        scroll_view(fields).height(Length::Fill),
        composer,
    ]
    .into();
    if !form.leaving {
        return Some(body);
    }
    Some(
        stack![
            body,
            leave_question(
                ctx,
                Message::Thread(Event::Stay),
                Message::Thread(Event::Leave)
            )
        ]
        .into(),
    )
}

/// Discord's question before leaving what was written: Back to editing,
/// or Exit, over the panel or form it's about.
pub fn leave_question<'a>(
    ctx: crate::ctx::Ctx<'a>,
    stay: Message,
    leave: Message,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let (ground, edge) = (theme.sidebar, theme.edge);
    let card = container(
        column![
            text(backcord_iced_kit::i18n::tr("Are you sure you want to go?"))
                .size(18)
                .font(BOLD)
                .color(theme.text),
            text(backcord_iced_kit::i18n::tr(
                "Any changes you made will be lost if you exit now."
            ))
            .size(14)
            .color(theme.secondary),
            container(
                row![
                    controls::action(
                        theme,
                        backcord_iced_kit::i18n::tr("Back to editing"),
                        Kind::Ghost,
                        Some(stay)
                    ),
                    controls::action(
                        theme,
                        backcord_iced_kit::i18n::tr("Exit"),
                        Kind::Danger,
                        Some(leave)
                    ),
                ]
                .spacing(8)
            )
            .width(Length::Fill)
            .padding(Padding::ZERO.top(6))
            .align_x(Alignment::End),
        ]
        .spacing(10),
    )
    .padding(16)
    .max_width(440)
    .style(move |_| crate::style::outlined(ground, edge, 10.0));
    mouse_area(
        container(card)
            .padding([0, 16])
            .center(Length::Fill)
            .style(|_| crate::style::fill(backcord_iced_kit::style::shade(DIM))),
    )
    .on_press(Message::Nothing)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use backcord_core::chat::ChatMessage;

    /// A thread of `count` messages 100 px tall each, in a list 200 tall.
    fn thread(count: usize) -> Aside {
        let mut aside = Aside::new("plans".into(), 420.0, 200.0);
        fill(&mut aside, 0..count);
        aside
    }

    fn fill(aside: &mut Aside, numbers: std::ops::Range<usize>) {
        aside.heights = vec![100.0; numbers.len()];
        aside.messages = Arc::new(
            numbers
                .map(|number| {
                    Arc::new(ChatMessage {
                        item: format!("m{number}"),
                        ..ChatMessage::default()
                    })
                })
                .collect(),
        );
        aside.place_rows();
    }

    /// A message coming while someone read earlier ones moved them all up.
    #[test]
    fn a_new_message_leaves_the_earlier_ones_read_in_a_thread_where_they_are() {
        let mut aside = thread(10);
        aside.from_end = 330.0;
        let reading = aside.reading();
        assert_eq!(reading, Some(("m4".to_owned(), 70.0)));
        fill(&mut aside, 0..11);
        let _ = aside.keep_reading(reading.clone());
        assert_eq!(aside.from_end, 430.0);
        assert_eq!(aside.reading(), reading);
        // At the end, the list follows it.
        aside.from_end = 0.0;
        assert_eq!(aside.reading(), None);
    }
}
