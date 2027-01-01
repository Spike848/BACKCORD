//! The title bar BACKCORD draws in place of the desktop's, with its Discord
//! look: Back and Forward, where BACKCORD is in the middle, Stream Proof's
//! button (where Extra Features put it), Inbox and Help, then minimize,
//! maximize and close. Pressing and moving it moves the
//! window, a double click maximizes it, and its edges resize it. The Inbox
//! opens its popout under it: the channels and conversations with unread
//! messages, those that mention this account, Discord's For You
//! (`inbox_for_you.rs`), Relationship Notifier's Friend Alerts, or Keyword
//! Notify's Keywords.
//!
//! Whether BACKCORD draws it is the desktop's way (`frame.rs`) until
//! Appearance's "Use the system title bar" chooses. A window is made with
//! the frame or without; changing it makes the window again.

use std::sync::{Mutex, PoisonError};

use crate::widgets::scroll_view;
use backcord_core::{application::DmScreen, perf::Turns};
use iced::{
    Alignment, Element, Length, Point, Size, Task,
    futures::{Stream, stream},
    mouse::Interaction,
    widget::{Space, button, column, container, mouse_area, row, stack, text, tooltip},
    window,
};
use iced_runtime::pictures::{self, Ask};

use crate::{
    app::{App, Message},
    controls::{self, lit_style},
    elide::elide,
    fonts::BOLD,
    pictures::Icon,
    style::faded,
    widgets::{
        Hover, ghost, motion,
        press::{Role, key_button, press},
        tab_row,
    },
};

/// The bar's height, which moves the window's content down.
pub const HEIGHT: f32 = 32.0;

/// A caption button's width, and its glyph's size: Discord's frame draws
/// them as 1 px strokes in a 10 px square.
const CAPTION: f32 = 36.0;
const CAPTION_GLYPH: u32 = 10;

/// The inbox popout's width and tallest height, as Discord's.
const INBOX_WIDTH: f32 = 600.0;
pub(crate) const INBOX_MOST: f32 = 720.0;
/// A bookmark's card with the room under it, until it's measured, and that
/// room, which is also round the list.
const SAVED_CARD: f32 = 120.0;
const SAVED_GAP: f32 = 12.0;
/// The most channels the inbox shows at once.
const INBOX_CARDS: usize = 30;
/// The widest and tallest a message's picture shows in the inbox.
const INBOX_PICTURE: (f32, f32) = (360.0, 220.0);

/// The inbox's row of tabs, and the size of their words.
const INBOX_TABS: &str = "inbox-tabs";
const INBOX_TAB: f32 = 14.0;
/// The inbox's list, which a tab opens at its top.
pub(crate) const INBOX_LIST: &str = "inbox-list";

/// Where Discord's help opens.
const HELP: &str = "https://support.discord.com";

/// How far the pointer moves with the button down before the window moves,
/// so a double click still maximizes it.
const DRAG_AFTER: f32 = 3.0;

/// The edges' and corners' widths that resize a window without a frame.
const EDGE: f32 = 5.0;
const CORNER: f32 = 8.0;

/// Whether BACKCORD draws the title bar, as `system` (Appearance's choice)
/// or else the desktop's way has it: on Linux where the desktop gives
/// windows a title bar, and on Windows, where Discord's look draws its own.
pub fn own(system: Option<bool>) -> bool {
    offered() && !system.unwrap_or_else(system_by_default)
}

/// Where BACKCORD can draw its own title bar.
pub fn offered() -> bool {
    cfg!(any(target_os = "linux", windows))
}

/// Whether the desktop draws the title bar unless the person chose: on a
/// desktop not known to give windows one, it's the desktop's, which may be
/// none at all, as a tiling compositor's. The tests lay the window out
/// without a bar wherever they run, unless one asks for it.
fn system_by_default() -> bool {
    cfg!(test) || (!cfg!(windows) && !crate::frame::desktop_frames())
}

#[derive(Clone, Debug)]
pub enum Event {
    Back,
    Forward,
    /// Identity's dialog, the incognito button beside Help.
    Identity,
    /// Mark everything read, in every server and DM.
    MarkAllRead,
    /// The inbox's Mark all as read: Discord's question first, then its
    /// answer, yes or no.
    AskMarkAllRead,
    AnswerMarkAllRead(bool),
    Inbox,
    InboxTab(Tab),
    InboxOpen(String),
    /// A channel's or conversation's check: marked read, out of the inbox.
    InboxRead(String),
    /// Ask Discord for the tab's messages again.
    InboxReload,
    /// Empty Friend Alerts.
    InboxClearAlerts,
    /// Empty Keywords.
    InboxClearKeywords,
    /// Empty Alert History.
    InboxClearHistory,
    /// A bookmarked message, by its room and item: shown where it is.
    InboxJump(String, String),
    /// A mention's X: read, off the list, by the message's id.
    InboxDismiss(String),
    /// The Bookmarks' folders and Pin for Me (`bookmark_shelf.rs`).
    Shelf(crate::bookmark_shelf::Event),
    /// Something of For You clicked, or its X, by its id.
    InboxForYou(String),
    InboxForYouRemove(String),
    /// Remove Bookmark, by the message's item.
    InboxUnbookmark(String),
    /// A reminder's Mark Complete and Snooze Reminder, by the message's
    /// item.
    InboxComplete(String),
    InboxSnooze(String),
    /// A right click on a message's author in the inbox: their menu, by
    /// their Discord user id, where the pointer was pressed.
    InboxPerson(String),
    /// The Mentions' filters button: its list opened or closed; one of
    /// them flipped.
    InboxFilters,
    InboxFilter(MentionFilter),
    /// Discord's mark the top item read, for a keybind: the Unreads' first
    /// channel, or the Mentions' newest message, off the list.
    InboxMarkTopRead,
    /// The Bookmarks or Reminders scrolled; and their cards' heights, as
    /// they were drawn.
    InboxScrolled(iced::widget::scrollable::Viewport),
    InboxMeasured(Vec<(u64, f32)>),
    CloseInbox,
    Help,
    /// LarpCord's pencil, by the Inbox: its panel opens or closes.
    LarpCord,
    /// Backy activity's clock, by the Inbox: its popout opens or closes.
    BackyActivity,
    /// Stream Proof's button, by the Inbox.
    StreamProof,
    /// The channel tabs across the middle (`tabs.rs`).
    Tabs(crate::tabs::Event),
    /// The bar pressed, the pointer moved on it, the button let go.
    Press,
    Moved(Point),
    Release,
    Maximize,
    Minimize,
    Close,
    /// An edge or corner pressed, by the direction it resizes.
    Resize(window::Direction),
    /// Whether the window is maximized now, and full screen (as a kiosk
    /// makes it), read at the size `Shell::sized` counts so.
    State(bool, bool, u32),
}

/// The inbox's tabs, as Discord's: For You, Unreads, Mentions, Bookmarks
/// and Reminders, then Relationship Notifier's Friend Alerts, while Keyword
/// Notify is on, its Keywords and, while Alert History is on, its History.
/// Last, To do, while one of its five plug-ins is on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    ForYou,
    #[default]
    Unreads,
    Mentions,
    Bookmarks,
    Reminders,
    FriendAlerts,
    Keywords,
    History,
    ToDo,
}

/// The inbox Mentions' filters, as Discord's list offers them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MentionFilter {
    Everyone,
    Roles,
    AllServers,
}

impl MentionFilter {
    pub const ALL: [Self; 3] = [Self::Everyone, Self::Roles, Self::AllServers];

    fn label(self) -> &'static str {
        match self {
            Self::Everyone => "Include @everyone mentions",
            Self::Roles => "Include @role mentions",
            Self::AllServers => "Include all servers",
        }
    }

    fn of(self, filters: &mut crate::layout::MentionFilters) -> &mut bool {
        match self {
            Self::Everyone => &mut filters.everyone,
            Self::Roles => &mut filters.roles,
            Self::AllServers => &mut filters.all_servers,
        }
    }
}

/// The inbox popout while it's open: its tab, its channels, and their
/// messages' text laid out.
#[derive(Default)]
pub struct Inbox {
    pub tab: Tab,
    /// The Bookmarks' folder shown, and the new one's name.
    pub shelf: crate::bookmark_shelf::Shown,
    /// To do's list shown, and what's being written in it.
    pub to_do: crate::inbox_to_do::Shown,
    pub rows: Vec<InboxRow>,
    /// The messages shown, as the core had them when laid out, and each
    /// one's text, by its id.
    pub messages: Vec<backcord_core::chat::InboxMessage>,
    pub bodies: std::collections::HashMap<String, crate::markdown::Body>,
    /// The colour of the links in them, a theme's own.
    laid_in: Option<iced::Color>,
    /// How far down the Bookmarks or Reminders are scrolled, and how tall
    /// each of their cards was drawn, by its key.
    pub saved_offset: f32,
    pub saved_heights: std::collections::HashMap<u64, f32>,
    /// Discord's "Mark all as read?" asked over it.
    pub asking_read: bool,
    /// The Mentions' filters' list is open.
    pub filters_open: bool,
}

/// One line of the inbox: a channel or conversation with something waiting.
#[derive(Clone, Debug, PartialEq)]
pub struct InboxRow {
    pub id: String,
    /// As the row shows it (a channel's with its `#`), and the name its
    /// avatar's initial and tint are taken from.
    pub name: String,
    pub avatar_name: String,
    pub place: String,
    pub picture: Option<String>,
    pub mentions: u64,
    /// A conversation's picture is round, a server's a rounded square.
    pub direct: bool,
}

/// The press that may move the window, and where it was.
#[derive(Default)]
pub struct Drag {
    pub armed: Option<Option<Point>>,
}

/// Alt+Left and Alt+Right, and the mouse's back and forward buttons, go
/// back and forward through the conversations visited, as in Discord and
/// whichever bar the window has.
pub fn history_keys() -> iced::Subscription<Message> {
    use iced::keyboard::{self, Key, Modifiers, key::Named};
    iced::event::listen_with(|event, _, _| {
        let back = match event {
            iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key: Key::Named(named @ (Named::ArrowLeft | Named::ArrowRight)),
                modifiers: Modifiers::ALT,
                repeat: false,
                ..
            }) => named == Named::ArrowLeft,
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(button)) => match button {
                iced::mouse::Button::Back => true,
                iced::mouse::Button::Forward => false,
                _ => return None,
            },
            _ => return None,
        };
        Some(Message::Bar(if back {
            Event::Back
        } else {
            Event::Forward
        }))
    })
}

/// The window whose title bar shows the performance readout.
static READOUT: Mutex<Option<window::Id>> = Mutex::new(None);

/// Whether the title bar has the performance readout: BACKCORD draws the
/// bar, and it's neither locked nor signed out. Full screen covers it, but
/// the readings go on, so it's back at once.
pub fn has_readout(app: &App) -> bool {
    app.layout.prefs.perf_bar != Some(false)
        && app.shell.own_title_bar
        && crate::signin::workspace(app)
        && !app.lock.locked
}

/// What the performance readout says now. The window is noted before the
/// reading is read, so no change passes between the two.
fn readout() -> String {
    if let Some((window, _)) = pictures::window() {
        *READOUT.lock().unwrap_or_else(PoisonError::into_inner) = Some(window);
    }
    backcord_core::perf::now()
        .map(|usage| usage.words())
        .unwrap_or_default()
}

/// What a reading asks of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reads {
    /// The first: the view is built with the readout.
    View,
    /// Other words than the last one's: the readout alone is drawn again.
    Words,
}

/// What `now` asks for after `before`.
fn reads(before: Turns, now: Turns) -> Option<Reads> {
    if now.first != before.first {
        Some(Reads::View)
    } else {
        (now.words != before.words).then_some(Reads::Words)
    }
}

/// What each change of the readings asks for, as they come.
fn readings() -> impl Stream<Item = Reads> + Send + 'static {
    let turns = backcord_core::perf::turns();
    // From none: a first reading that came before this began counts.
    stream::unfold(
        (turns, Turns::default()),
        |(mut turns, before)| async move {
            loop {
                let now = *turns.borrow_and_update();
                if let Some(reads) = reads(before, now) {
                    return Some((reads, (turns, now)));
                }
                turns.changed().await.ok()?;
            }
        },
    )
}

/// Follows the performance readings: `view`, a message, for the first, and
/// for one that shows as other words a redraw of the readout alone, with no
/// message. One that shows as the same words does nothing.
pub fn follow_readings<M: Send + 'static>(view: fn() -> M) -> Task<M> {
    Task::run(readings(), |reads| reads).then(move |reads| match reads {
        Reads::View => Task::done(view()),
        Reads::Words => {
            let window = *READOUT.lock().unwrap_or_else(PoisonError::into_inner);
            window.map_or_else(Task::none, |window| {
                iced_runtime::task::effect(iced_runtime::Action::Window(
                    iced_runtime::window::Action::Run(
                        window,
                        Box::new(|_| pictures::ask(Ask::Pictures)),
                    ),
                ))
            })
        }
    })
}

/// While the bar is pressed, the pointer's moves and the button let go,
/// anywhere in the window: a quick drag leaves the bar's few pixels at
/// once, and heard only over the bar, the window didn't move, and the
/// press stayed armed for a move with the button up.
pub fn drag_subscription() -> iced::Subscription<Message> {
    iced::event::listen_with(|event, _, _| match event {
        iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
            Some(Message::Bar(Event::Moved(position)))
        }
        iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)) => {
            Some(Message::Bar(Event::Release))
        }
        _ => None,
    })
}

/// The room under the title bar is what the window's content lays out
/// in (`Below`), so it's the window's size to everything under it.
pub fn fit_window(app: &mut App) {
    let frame = app.shell.frame;
    let room = Size::new(frame.width, (frame.height - bar_height(app)).max(0.0));
    if room != app.window {
        app.window = room;
    }
}

/// The room the title bar takes at the window's top.
pub fn bar_height(app: &App) -> f32 {
    if app.shell.own_title_bar && !full_screen(app) {
        HEIGHT
    } else {
        0.0
    }
}

/// Something full screen covers the window and the bar, or the window
/// is full screen itself.
fn full_screen(app: &App) -> bool {
    app.shell.full_screen
        || app.playback.clip_full
        || crate::call::stage::full_shown(app)
        || crate::call::stage::theatre_shown(app)
}

/// Asks the window whether it's maximized or full screen, as its size
/// changed.
pub fn read_window_state(app: &App) -> Task<Message> {
    let Some(id) = app.shell.window else {
        return Task::none();
    };
    let sized = app.shell.sized;
    window::is_maximized(id).then(move |maximized| {
        window::mode(id).map(move |mode| {
            Message::Bar(Event::State(
                maximized,
                mode == window::Mode::Fullscreen,
                sized,
            ))
        })
    })
}

/// Whether `event` is the window's own, which App Lock leaves: moving it,
/// its size, and its minimize, maximize and close.
pub fn frames(event: &Event) -> bool {
    matches!(
        event,
        Event::Press
            | Event::Moved(_)
            | Event::Release
            | Event::Maximize
            | Event::Minimize
            | Event::Close
            | Event::Resize(_)
            | Event::State(..)
    )
}

/// Minimizes the window `id` or brings it back, animated where the desktop
/// sees to it ([`crate::desktop::Desktop::minimize_window`]).
pub(crate) fn minimize(id: window::Id, minimized: bool) -> Task<Message> {
    window::run(id, move |window| {
        crate::desktop::desktop().minimize_window(window, minimized)
    })
    .then(move |done| {
        if done {
            Task::none()
        } else {
            window::minimize(id, minimized)
        }
    })
}

/// Maximizes the window `id` or restores it, animated as [`minimize`].
fn toggle_maximize(id: window::Id) -> Task<Message> {
    window::run(id, |window| {
        crate::desktop::desktop().toggle_maximize_window(window)
    })
    .then(move |done| {
        if done {
            Task::none()
        } else {
            window::toggle_maximize(id)
        }
    })
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    let id = app.shell.window;
    match event {
        Event::Back | Event::Forward
            if !crate::signin::workspace(app) || app.win.settings.is_open() =>
        {
            Task::none()
        }
        Event::Back | Event::Forward => {
            app.client.dispatch(match event {
                Event::Back => backcord_core::application::Action::NavigateBack,
                _ => backcord_core::application::Action::NavigateForward,
            });
            app.sync()
        }
        Event::MarkAllRead => {
            if crate::signin::workspace(app) && !app.win.settings.is_open() {
                app.client
                    .dispatch(backcord_core::application::Action::MarkAllRead);
            }
            app.sync()
        }
        Event::AskMarkAllRead => {
            // The question shows in the inbox, which the command palette
            // asks from while it's closed.
            let opens = app.inbox.is_none();
            app.inbox.get_or_insert_default().asking_read = true;
            if opens {
                inbox_sync(app);
                load_inbox(app);
                return app.sync();
            }
            Task::none()
        }
        Event::AnswerMarkAllRead(yes) => {
            if let Some(inbox) = &mut app.inbox {
                inbox.asking_read = false;
            }
            if yes {
                return update(app, Event::MarkAllRead);
            }
            Task::none()
        }
        Event::Inbox => {
            app.inbox = match app.inbox.take() {
                Some(_) => None,
                None => Some(Inbox::default()),
            };
            inbox_sync(app);
            load_inbox(app);
            app.sync()
        }
        Event::InboxTab(tab) => {
            if let Some(inbox) = &mut app.inbox {
                inbox.tab = tab;
                inbox.to_do.offset = 0.0;
                inbox.saved_offset = 0.0;
            }
            inbox_sync(app);
            load_inbox(app);
            let read = if tab == Tab::History {
                crate::alert_extras::open_history(app)
            } else {
                Task::none()
            };
            // What was just put there shows.
            let told = if tab == Tab::ToDo {
                app.shell.notices.hide_to_do_card()
            } else {
                Task::none()
            };
            // Every tab's list is in the same place, which keeps how far
            // the last one was scrolled.
            Task::batch([
                read,
                told,
                app.sync(),
                iced::widget::operation::snap_to(
                    iced::widget::Id::new(INBOX_LIST),
                    iced::widget::scrollable::RelativeOffset::START,
                ),
            ])
        }
        Event::InboxReload => {
            load_inbox(app);
            app.sync()
        }
        Event::InboxClearAlerts => {
            app.client
                .dispatch(backcord_core::application::Action::ClearRelationshipAlerts);
            app.sync()
        }
        Event::InboxClearKeywords => {
            app.client
                .dispatch(backcord_core::application::Action::ClearKeywordHits);
            app.sync()
        }
        Event::InboxClearHistory => {
            crate::alert_extras::update(app, crate::alert_extras::Event::ClearHistory)
        }
        Event::InboxRead(room) => {
            app.client
                .dispatch(backcord_core::application::Action::MarkRead(room));
            app.sync()
        }
        Event::InboxJump(room, item) => {
            app.inbox = None;
            app.client
                .dispatch(backcord_core::application::Action::JumpInRoom { room, item });
            app.sync()
        }
        Event::InboxDismiss(message) => {
            app.client
                .dispatch(backcord_core::application::Action::MarkMentionRead(message));
            inbox_sync(app);
            app.sync()
        }
        Event::Shelf(event) => crate::bookmark_shelf::update(app, event),
        Event::InboxForYou(id) => crate::inbox_for_you::open(app, id),
        Event::InboxForYouRemove(id) => {
            app.client
                .dispatch(backcord_core::application::Action::ForYou(
                    backcord_core::application::ForYouInput::Remove(id),
                ));
            app.sync()
        }
        Event::InboxUnbookmark(item) => {
            app.client
                .dispatch(backcord_core::application::Action::Bookmark { item, saved: false });
            inbox_sync(app);
            app.sync()
        }
        Event::InboxComplete(item) => {
            app.client
                .dispatch(backcord_core::application::Action::Reminder(
                    backcord_core::application::ReminderAction::Complete(item),
                ));
            inbox_sync(app);
            app.sync()
        }
        Event::InboxSnooze(item) => crate::reminders::snooze(app, item),
        Event::InboxPerson(user) => {
            let at = app.pressed.get();
            crate::person_menu::open_person_menu(app, &user, at, crate::person_menu::CONTEXT_MENU)
        }
        Event::InboxFilters => {
            if let Some(inbox) = &mut app.inbox {
                inbox.filters_open = !inbox.filters_open;
            }
            Task::none()
        }
        Event::InboxFilter(which) => {
            let on = which.of(&mut app.layout.mention_filters);
            *on = !*on;
            crate::layout::store(
                app.client.root(),
                "mention_filters",
                app.layout.mention_filters,
            );
            load_inbox(app);
            app.sync()
        }
        Event::InboxMarkTopRead => mark_top_read(app),
        Event::InboxOpen(room) => {
            app.inbox = None;
            app.client
                .dispatch(backcord_core::application::Action::SwitchTo(room));
            app.sync()
        }
        Event::CloseInbox => {
            app.inbox = None;
            unreads_left(app);
            Task::none()
        }
        Event::InboxScrolled(viewport) => {
            if let Some(inbox) = &mut app.inbox {
                inbox.saved_offset = viewport.absolute_offset().y;
            }
            // The pictures of the cards that came near.
            app.sync()
        }
        Event::InboxMeasured(heights) => {
            if let Some(inbox) = &mut app.inbox {
                inbox.saved_heights.extend(heights);
            }
            app.sync()
        }
        Event::Help => {
            crate::browser::open(HELP);
            Task::none()
        }
        Event::Identity => crate::identity::update(app, crate::identity::Event::Toggle),
        Event::StreamProof => app.stream_proof_event(crate::stream_proof::Event::Toggle),
        Event::LarpCord => crate::larpcord::update(app, crate::larpcord::Event::Open),
        Event::BackyActivity => crate::backy::popout(app, crate::backy::Popout::Toggle),
        Event::Tabs(_) if !crate::signin::workspace(app) || app.win.settings.is_open() => {
            Task::none()
        }
        // Their keys, not over a dialog, whose channel would change behind
        // it.
        Event::Tabs(
            crate::tabs::Event::NewFromCurrent
            | crate::tabs::Event::CloseActive
            | crate::tabs::Event::TogglePinActive
            | crate::tabs::Event::Cycle(_),
        ) if app.dialog_holds_keys() => Task::none(),
        Event::Tabs(event) => crate::tabs::update(app, event),
        Event::Press => {
            app.bar_drag.armed = Some(None);
            Task::none()
        }
        Event::Moved(at) => {
            let Some(armed) = &mut app.bar_drag.armed else {
                return Task::none();
            };
            let Some(from) = *armed else {
                *armed = Some(at);
                return Task::none();
            };
            if (at.x - from.x).abs() > DRAG_AFTER || (at.y - from.y).abs() > DRAG_AFTER {
                // The desktop takes the pointer for the move, and the
                // window may not hear the button let go.
                app.bar_drag.armed = None;
                return id.map_or_else(Task::none, window::drag);
            }
            Task::none()
        }
        Event::Release => {
            app.bar_drag.armed = None;
            Task::none()
        }
        Event::Maximize => {
            app.bar_drag.armed = None;
            id.map_or_else(Task::none, toggle_maximize)
        }
        Event::Minimize => id.map_or_else(Task::none, |id| minimize(id, true)),
        // As the desktop's close button: to the tray, or quit.
        Event::Close => app.close_requested(),
        Event::Resize(direction) => {
            id.map_or_else(Task::none, |id| window::drag_resize(id, direction))
        }
        Event::State(maximized, full, sized) => {
            // Read before the window took the size it has now, as one
            // asked while it opened and answered once it maximized: it
            // would keep the maximized size as the one to go back to. The
            // read that size asked for follows.
            if sized != app.shell.sized {
                return Task::none();
            }
            // Minimized, winit says it isn't maximized: what it was stands.
            if app.shell.minimized {
                return Task::none();
            }
            app.shell.maximized = maximized;
            app.shell.full_screen = full;
            app.keep_placement();
            Task::none()
        }
    }
}

/// The roundest Appearance's window corners go, in pixels.
pub const WINDOW_CORNERS: u32 = 16;

/// Appearance's window corners: their radius in pixels, up to
/// [`WINDOW_CORNERS`].
pub fn window_corners(pixels: u32) -> u8 {
    pixels.min(WINDOW_CORNERS) as u8
}

/// The window's corners as Appearance says (as the desktop draws them
/// while unset), given to the window by the desktop, which cuts them to
/// the radius while BACKCORD draws its own title bar.
pub fn round_window(app: &App) -> Task<Message> {
    let Some(id) = app.shell.window else {
        return Task::none();
    };
    let corners = app.layout.prefs.window_corners;
    let own_title_bar = app.shell.own_title_bar;
    iced::window::run(id, move |window| {
        crate::desktop::desktop().round_window(window, corners, own_title_bar);
    })
    .discard()
}

/// Appearance's switch: the window is made again with the desktop's
/// frame or without it, where it was.
pub fn choose_title_bar(app: &mut App, system: bool) -> Task<Message> {
    let own = own(Some(system));
    if own == app.shell.own_title_bar {
        return Task::none();
    }
    app.shell.own_title_bar = own;
    app.inbox = None;
    if app.shell.window.is_none() {
        return Task::none();
    }
    // iced could take the frame off the window as it is, but where the
    // desktop draws none winit draws its own, and a maximized window
    // taking it or losing it grows or shrinks past the screen.
    // Settings, which the switch is in, stay open as they are.
    let closed = app.drop_window_keeping(crate::app::Keep { settings: true });
    let opened = app.open_window();
    Task::batch([closed, opened])
}

/// The inbox open at its Unreads, whatever it showed.
pub fn open_unreads(app: &mut App) -> Task<Message> {
    let event = match app.inbox {
        Some(_) => Event::InboxTab(Tab::Unreads),
        None => Event::Inbox,
    };
    update(app, event)
}

/// Asks the core for the open inbox's messages, for its tab.
fn load_inbox(app: &mut App) {
    let Some(inbox) = app
        .inbox
        .as_ref()
        .filter(|inbox| !matches!(inbox.tab, Tab::FriendAlerts | Tab::Keywords | Tab::History))
    else {
        return;
    };
    if inbox.tab == Tab::ToDo {
        crate::inbox_to_do::load(app);
        return;
    }
    if inbox.tab == Tab::ForYou {
        app.client
            .dispatch(backcord_core::application::Action::ForYou(
                backcord_core::application::ForYouInput::Load,
            ));
        return;
    }
    if matches!(inbox.tab, Tab::Bookmarks | Tab::Reminders) {
        app.client
            .dispatch(backcord_core::application::Action::LoadBookmarks);
        crate::bookmark_shelf::load(app);
        return;
    }
    let filters = app.layout.mention_filters;
    app.client
        .dispatch(backcord_core::application::Action::LoadInbox {
            mentions: inbox.tab == Tab::Mentions,
            everyone: filters.everyone,
            roles: filters.roles,
            all_servers: filters.all_servers,
        });
}

/// Marks the open inbox's top item read, as Discord's keybind does: the
/// Unreads' first channel, the Mentions' newest message, which leaves
/// Discord's recent mentions too, or For You's newest one not read.
pub fn mark_top_read(app: &mut App) -> Task<Message> {
    let Some(inbox) = &app.inbox else {
        return Task::none();
    };
    let action = match inbox.tab {
        Tab::Unreads => inbox
            .rows
            .first()
            .map(|row| backcord_core::application::Action::MarkRead(row.id.clone())),
        // The newest one shown: one with no card, as of a server left,
        // isn't what the keybind is pressed at.
        Tab::Mentions => inbox
            .messages
            .iter()
            .find(|message| {
                let mut shown = inbox.rows.iter().take(INBOX_CARDS);
                shown.any(|row| row.id == message.room)
            })
            .map(|message| backcord_core::application::Action::MarkMentionRead(message.id.clone())),
        Tab::ForYou => app
            .client
            .state()
            .for_you
            .value
            .iter()
            .flatten()
            .find(|item| !item.read)
            .map(|item| {
                backcord_core::application::Action::ForYou(
                    backcord_core::application::ForYouInput::Read(item.id.clone()),
                )
            }),
        Tab::Bookmarks
        | Tab::Reminders
        | Tab::FriendAlerts
        | Tab::Keywords
        | Tab::History
        | Tab::ToDo => None,
    };
    let Some(action) = action else {
        return Task::none();
    };
    app.client.dispatch(action);
    inbox_sync(app);
    app.sync()
}

/// The pictures the open inbox shows: its channels' servers' icons and
/// its conversations' pictures, and its messages' authors and pictures.
pub fn inbox_pictures(app: &App) -> Vec<String> {
    let Some(inbox) = &app.inbox else {
        return Vec::new();
    };
    let of = |message: &backcord_core::chat::InboxMessage| {
        let picture = message.picture.as_ref().map(|(url, _, _)| url.clone());
        message.avatar.clone().into_iter().chain(picture)
    };
    if matches!(inbox.tab, Tab::Bookmarks | Tab::Reminders) {
        // Their cards have no picture of their own.
        let saved = Saved::of(app, inbox);
        return saved.cards[saved.near(inbox.saved_offset)]
            .iter()
            .filter_map(|(_, bookmark)| bookmark.message.as_ref())
            .flat_map(of)
            .collect();
    }
    let mut urls: Vec<String> = inbox
        .rows
        .iter()
        .take(INBOX_CARDS)
        .filter_map(|row| row.picture.clone())
        .collect();
    urls.extend(inbox.messages.iter().flat_map(of));
    if inbox.tab == Tab::FriendAlerts {
        let alerts = &app.client.state().relationship_alerts;
        urls.extend(alerts.iter().filter_map(|alert| alert.avatar.clone()));
    }
    if inbox.tab == Tab::ForYou {
        let items = app.client.state().for_you.value.iter().flatten();
        urls.extend(items.filter_map(|item| item.picture.clone()));
    }
    if inbox.tab == Tab::Keywords {
        let hits = &app.client.state().keyword_hits;
        urls.extend(hits.iter().filter_map(|hit| hit.avatar.clone()));
    }
    if inbox.tab == Tab::ToDo {
        urls.extend(crate::inbox_to_do::pictures(app, inbox));
    }
    urls
}

/// The inbox's channels for its tab, from what the client already knows:
/// those with unread messages, muted ones only for a mention, or those its
/// mentions are in; and its messages' text laid out.
pub fn inbox_sync(app: &mut App) {
    crate::alert_extras::refresh(app);
    let Some(inbox) = &mut app.inbox else {
        return;
    };
    let (rows, messages) = inbox_shown(&app.client, inbox.tab);
    if rows != inbox.rows {
        inbox.rows = rows;
    }
    if messages.iter().copied().ne(&inbox.messages) {
        // Those that read as before stay laid out: as each chat answers,
        // only its own are laid out.
        let ink = app.theme.mention;
        let mut laid = if inbox.laid_in.replace(ink) == Some(ink) {
            std::mem::take(&mut inbox.bodies)
        } else {
            std::collections::HashMap::new()
        };
        let now: std::collections::HashMap<&str, &backcord_core::chat::InboxMessage> = messages
            .iter()
            .map(|message| (message.id.as_str(), *message))
            .collect();
        for message in &inbox.messages {
            if now.get(message.id.as_str()) != Some(&message) {
                laid.remove(&message.id);
            }
        }
        let link = crate::theme::rgb(ink);
        inbox.bodies = messages
            .iter()
            .map(|message| {
                let body = laid.remove(&message.id).unwrap_or_else(|| {
                    crate::markdown::parse(
                        &message.text,
                        &message.mentions,
                        link,
                        &message.id,
                        |_| false,
                    )
                });
                (message.id.clone(), body)
            })
            .collect();
        inbox.messages = messages.into_iter().cloned().collect();
    }
}

/// What a tab of the inbox lists: its rows, and the messages they show.
fn inbox_shown(
    client: &crate::client::Client,
    tab: Tab,
) -> (Vec<InboxRow>, Vec<&backcord_core::chat::InboxMessage>) {
    use backcord_core::chat::{ChatRoom, ChatServer, InboxMessage};
    use std::collections::{HashMap, HashSet};
    let state = client.state();
    // A row, before its server is found: its id, and its room if it's
    // listed, else what shows without one.
    let mut picked: Vec<Result<(&str, &ChatRoom), Box<InboxRow>>> = Vec::new();
    let mut messages: Vec<&InboxMessage> = Vec::new();
    // Each of the rooms wanted, found in one walk through them all.
    let listed = |wanted: &HashSet<&str>| -> HashMap<&str, &ChatRoom> {
        let mut found = HashMap::new();
        for room in &state.rooms {
            if wanted.contains(room.id.as_str()) {
                found.entry(room.id.as_str()).or_insert(&**room);
            }
        }
        found
    };
    match tab {
        // From the core's own, they list no channels.
        Tab::ForYou | Tab::FriendAlerts | Tab::Keywords | Tab::History | Tab::ToDo => {}
        Tab::Bookmarks | Tab::Reminders => {
            // One for each bookmark, the newest first, or each reminder,
            // the soonest due first, which its card shows.
            let saved = state.saved_messages(tab == Tab::Reminders);
            let rooms = listed(
                &saved
                    .iter()
                    .map(|bookmark| bookmark.room.as_str())
                    .collect(),
            );
            messages.extend(
                saved
                    .iter()
                    .filter_map(|bookmark| bookmark.message.as_ref()),
            );
            picked.extend(saved.iter().map(|bookmark| {
                let room = rooms.get(bookmark.room.as_str());
                room.map(|room| (bookmark.item.as_str(), *room))
                    .ok_or_else(|| {
                        Box::new(InboxRow {
                            id: bookmark.item.clone(),
                            name: String::new(),
                            avatar_name: String::new(),
                            place: String::new(),
                            picture: None,
                            mentions: 0,
                            direct: false,
                        })
                    })
            }));
        }
        Tab::Mentions => {
            if state.inbox.mentions {
                messages.extend(&state.inbox.messages);
            }
            // The conversations the mentions are in, newest first. A
            // thread this account isn't in, or an archived one, isn't among
            // the rooms; its card says the server's, and its name when
            // Discord told it.
            let unlisted = |id: &str| {
                let (guild, _) = backcord_core::discord::parse_room(id)?;
                let server = backcord_core::discord::server_id(guild);
                let server = state.servers.iter().find(|listed| listed.id == server)?;
                Some(InboxRow {
                    id: id.to_owned(),
                    name: client.app.channel_name(id).map_or_else(
                        || backcord_iced_kit::i18n::tr("Thread").to_owned(),
                        |name| format!("#{name}"),
                    ),
                    avatar_name: server.name.clone(),
                    place: server.name.clone(),
                    picture: server.icon.clone(),
                    mentions: 0,
                    direct: false,
                })
            };
            let rooms = listed(
                &messages
                    .iter()
                    .map(|message| message.room.as_str())
                    .collect(),
            );
            let mut seen = HashSet::new();
            picked.extend(
                messages
                    .iter()
                    .map(|message| message.room.as_str())
                    .filter(|room| seen.insert(*room))
                    .filter_map(|id| match rooms.get(id) {
                        Some(room) => Some(Ok((id, *room))),
                        None => unlisted(id).map(|row| Err(Box::new(row))),
                    }),
            );
        }
        Tab::Unreads => {
            if !state.inbox.mentions {
                messages.extend(&state.inbox.messages);
            }
            // As many as the core asks about, picked as it picks them.
            picked.extend(
                state
                    .rooms
                    .iter()
                    .filter(|room| !room.request && !room.unlisted)
                    .filter(|room| room.mentions > 0 || (room.unread > 0 && !room.muted))
                    .take(backcord_core::chat::INBOX_ROOMS)
                    .map(|room| Ok((room.id.as_str(), &**room))),
            );
        }
    }
    // The servers of those channels alone: a busy account has thousands.
    let wanted: HashSet<&str> = picked
        .iter()
        .filter_map(|row| Some(row.as_ref().ok()?.1.id.as_str()))
        .collect();
    let mut servers: HashMap<&str, &ChatServer> = HashMap::new();
    if !wanted.is_empty() {
        for server in &state.servers {
            for channel in &server.channels {
                if wanted.contains(channel.as_str()) {
                    servers.insert(channel, server);
                }
            }
        }
    }
    let row = |(id, room): (&str, &ChatRoom)| {
        let server = servers.get(room.id.as_str());
        InboxRow {
            id: id.to_owned(),
            name: if room.direct {
                room.name.clone()
            } else {
                format!("#{}", room.name)
            },
            avatar_name: server.map_or(room.name.clone(), |server| server.name.clone()),
            place: server.map(|server| server.name.clone()).unwrap_or_default(),
            picture: if room.direct {
                room.avatar.clone()
            } else {
                server.and_then(|server| server.icon.clone())
            },
            mentions: room.mentions,
            direct: room.direct,
        }
    };
    let rows = picked
        .into_iter()
        .map(|picked| picked.map_or_else(|made| *made, row))
        .collect();
    (rows, messages)
}

/// The Unreads closed, or another tab shows, while their chats are still
/// asked about: the rest aren't.
pub fn unreads_left(app: &mut App) {
    let shown = app
        .inbox
        .as_ref()
        .is_some_and(|inbox| inbox.tab == Tab::Unreads);
    let feed = &app.client.state().inbox;
    if !shown && feed.loading && !feed.mentions {
        app.client
            .dispatch(backcord_core::application::Action::LeaveUnreads);
    }
}

/// The Bookmarks or Reminders the inbox lists, each with its row, those of
/// the folder shown; and where each starts, then where the last ends.
struct Saved<'a> {
    cards: Vec<(&'a InboxRow, &'a backcord_core::chat::Bookmark)>,
    tops: Vec<f32>,
}

impl<'a> Saved<'a> {
    fn of(app: &'a App, inbox: &'a Inbox) -> Self {
        let state = app.client.state();
        let cards: Vec<_> = inbox
            .rows
            .iter()
            .zip(state.saved_messages(inbox.tab == Tab::Reminders))
            .filter(|(_, bookmark)| crate::bookmark_shelf::shows(state, inbox, &bookmark.item))
            .collect();
        let mut next = 0.0;
        let mut tops = vec![next];
        for (row, _) in &cards {
            let height = inbox.saved_heights.get(&crate::app::key(&row.id));
            next += height.copied().unwrap_or(SAVED_CARD);
            tops.push(next);
        }
        Self { cards, tops }
    }

    /// Those near the view, by their places: the others aren't built, nor
    /// are their pictures loaded.
    fn near(&self, offset: f32) -> std::ops::Range<usize> {
        let total = self.tops[self.cards.len()];
        // A list that grew shorter shows its end, whatever it was scrolled
        // to.
        let offset = offset.min((total - INBOX_MOST).max(0.0));
        let first = self.tops[1..].partition_point(|end| *end < offset - crate::sync::MARGIN);
        let last = self.tops[..self.cards.len()]
            .partition_point(|top| *top <= offset + INBOX_MOST + crate::sync::MARGIN);
        first.min(last)..last
    }
}

/// The Bookmarks or Reminders, scrolled: only those near the view are built,
/// each at the height it was measured at.
fn saved_list<'a>(app: &'a App, inbox: &'a Inbox, saved: &Saved<'a>) -> Element<'a, Message> {
    // Read from the top: a card measured taller moves those after it.
    let mut list = crate::widgets::Rows::new(saved.tops[saved.cards.len()]).measured(
        |heights| Message::Bar(Event::InboxMeasured(heights)),
        Default::default(),
        Some(0),
    );
    for at in saved.near(inbox.saved_offset) {
        let (row, bookmark) = saved.cards[at];
        let card = container(bookmark_card(app, inbox, row, bookmark)).padding(iced::Padding {
            bottom: SAVED_GAP,
            ..iced::Padding::ZERO
        });
        let (top, end) = (saved.tops[at], saved.tops[at + 1]);
        list.push(crate::app::key(&row.id), top, end - top, card);
    }
    // The last card's own room is the list's at its foot.
    let list = container(list).width(Length::Fill).padding(iced::Padding {
        bottom: 0.0,
        ..iced::Padding::new(SAVED_GAP)
    });
    crate::widgets::Settle::new(
        scroll_view(list)
            .id(INBOX_LIST)
            .on_scroll(|viewport| Message::Bar(Event::InboxScrolled(viewport)))
            .height(Length::Fill),
        |message| match message {
            Message::Bar(Event::InboxScrolled(viewport)) => Some(viewport),
            _ => None,
        },
    )
    .into()
}

/// The bar across the window's top, when BACKCORD draws it.
pub fn window_bar(app: &App) -> Option<Element<'_, Message>> {
    if bar_height(app) == 0.0 {
        return None;
    }
    let theme = &app.theme;
    // Locked, the bar names no place and has no tools, only the window's
    // own buttons.
    let workspace = crate::signin::workspace(app) && !app.lock.locked;
    let state = app.client.state();
    let settings_open = app.win.settings.is_open();
    let place = if !workspace {
        backcord_iced_kit::i18n::tr("BACKCORD").to_owned()
    } else if app.sidebar.header.server.is_none() {
        backcord_iced_kit::i18n::tr("Direct Messages").to_owned()
    } else {
        app.sidebar.header.name.clone()
    };
    let ink = if !app.shell.focused {
        theme.faint
    } else if theme.dark {
        theme.nav_open
    } else {
        theme.secondary
    };
    // The Friends page names the bar "Friends", as Discord's does.
    let friends = workspace
        && app.sidebar.header.server.is_none()
        && crate::friends::dm_screen(app) == Some(DmScreen::Friends);
    let place = if friends {
        backcord_iced_kit::i18n::tr("Friends").to_owned()
    } else {
        place
    };
    let middle = row![
        app.look()
            .glyph(
                if friends { Icon::Users } else { Icon::Dm },
                16,
                theme.secondary
            )
            .boxed(16.0),
        elide(place).size(12).font(BOLD).color(ink).shrink()
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    let back = workspace && !settings_open && state.can_go_back();
    let forward = workspace && !settings_open && state.can_go_forward();
    let left = row![
        bar_button(
            app,
            Icon::ArrowLeft,
            backcord_iced_kit::i18n::tr("Back"),
            back.then_some(Event::Back),
            false,
            BarSize::Arrow
        ),
        bar_button(
            app,
            Icon::ArrowRight,
            backcord_iced_kit::i18n::tr("Forward"),
            forward.then_some(Event::Forward),
            false,
            BarSize::Arrow
        ),
        bar_button(
            app,
            Icon::Check,
            backcord_iced_kit::i18n::tr("Mark everything as read"),
            (workspace && !settings_open).then_some(Event::MarkAllRead),
            false,
            BarSize::Arrow
        ),
    ]
    .padding(iced::Padding {
        left: 12.0,
        ..iced::Padding::ZERO
    })
    .align_y(Alignment::Center);
    let mut right = row![].align_y(Alignment::Center);
    if workspace {
        let mut tools = row![].spacing(4).align_y(Alignment::Center);
        // Appearance's performance readout: BACKCORD's own CPU, memory and GPU.
        // It's drawn again alone, and only as its words change
        // (`follow_readings`).
        if has_readout(app) && backcord_core::perf::now().is_some() {
            let theme = &app.theme;
            // Room for its widest, so new digits lay nothing out again.
            let widest = if backcord_core::perf::now().is_some_and(|usage| usage.gpu.is_some()) {
                "CPU 100%  ·  RAM 9999 MB  ·  GPU 100%"
            } else {
                "CPU 100%  ·  RAM 9999 MB"
            };
            tools = tools.push(
                container(
                    crate::widgets::told_text(readout)
                        .room_for(widest)
                        .size(12)
                        .color(theme.muted),
                )
                .padding(iced::Padding::ZERO.right(8)),
            );
        }
        // World Clock: the time in the places chosen.
        if let Some(clock) = crate::small_tools::clock(&app.layout.prefs) {
            tools = tools.push(
                container(
                    text(clock)
                        .size(12)
                        .color(app.theme.muted)
                        .wrapping(iced::widget::text::Wrapping::None),
                )
                .padding(iced::Padding::ZERO.right(8)),
            );
        }
        // Stream Proof's button, before the Inbox, unless Extra Features
        // put it elsewhere.
        if crate::stream_proof::location(&app.layout.prefs, true)
            == Some(crate::stream_proof::TITLE_BAR)
        {
            let on = app.stream_proof_on();
            tools = tools.push(bar_button(
                app,
                if on { Icon::EyeOff } else { Icon::Eye },
                if on {
                    backcord_iced_kit::i18n::tr("Turn Stream Proof off")
                } else {
                    backcord_iced_kit::i18n::tr("Turn Stream Proof on")
                },
                Some(Event::StreamProof),
                on,
                BarSize::Tool,
            ));
        }
        for (icon, label, event, lit) in bar_tools(app) {
            tools = tools.push(bar_button(
                app,
                icon,
                label,
                Some(event),
                lit,
                BarSize::Tool,
            ));
        }
        right = right.push(tools.padding(iced::Padding {
            right: 11.5,
            ..iced::Padding::ZERO
        }));
    }
    let maximized = app.shell.maximized;
    right = right
        .push(caption_button(
            app,
            Icon::CaptionMin,
            Event::Minimize,
            false,
        ))
        .push(caption_button(
            app,
            if maximized {
                Icon::CaptionRestore
            } else {
                Icon::CaptionMax
            },
            Event::Maximize,
            false,
        ))
        .push(caption_button(app, Icon::CaptionClose, Event::Close, true));
    // The bar's ground moves the window; its buttons sit over it. Once
    // pressed, the pointer's moves come from `drag_subscription`, over
    // the whole window: a pointer passing over it sends none.
    let ground = mouse_area(container(Space::new()).width(Length::Fill).height(HEIGHT))
        .interaction(Interaction::Idle)
        .on_press(Message::Bar(Event::Press))
        .on_release(Message::Bar(Event::Release))
        .on_double_click(Message::Bar(Event::Maximize));
    let rail = theme.rail;
    // Two channel tabs or more take the place's name.
    let middle: Element<'_, Message> = if workspace && !settings_open {
        crate::tabs::bar_tabs(app).unwrap_or_else(|| middle.into())
    } else {
        middle.into()
    };
    let middle = container(container(middle).clip(true))
        .center_x(Length::Fill)
        .height(HEIGHT)
        .align_y(Alignment::Center);
    // In the window's middle, or in a narrow one in what the buttons and
    // readouts leave, which would else lie over it.
    let bar = if app.shell.frame.width < NARROW {
        stack![
            ground,
            row![left, middle.padding([0, 8]), right]
                .height(HEIGHT)
                .align_y(Alignment::Center),
        ]
    } else {
        stack![
            ground,
            middle.padding([0, 230]),
            row![left, Space::new().width(Length::Fill), right]
                .height(HEIGHT)
                .align_y(Alignment::Center),
        ]
    };
    Some(
        container(bar)
            .width(Length::Fill)
            .height(HEIGHT)
            .style(move |_| crate::style::fill(rail))
            .into(),
    )
}

/// A window narrower than this has its title between the bar's buttons
/// rather than in its own middle.
const NARROW: f32 = 1400.0;

/// The bar's buttons: Discord draws the back and forward arrows 16 px in
/// a 24 px box and the inbox and help 18 px in a 32 px one.
#[derive(Clone, Copy)]
enum BarSize {
    Arrow,
    Tool,
}

impl BarSize {
    fn width(self) -> f32 {
        match self {
            BarSize::Arrow => 24.0,
            BarSize::Tool => 32.0,
        }
    }

    fn glyph(self) -> u32 {
        match self {
            BarSize::Arrow => 16,
            BarSize::Tool => 18,
        }
    }
}

/// A button in the bar's own row: a glyph on a 4 px rounded ground, its
/// label in a tip below.
/// The title bar's tools at its right, after the readouts and Stream
/// Proof's: LarpCord's pencil while it's shown, Backy activity's clock
/// while Settings show it, the Inbox and Help, each with its icon, its tip, what a click does and whether it's
/// lit.
pub(crate) fn bar_tools(app: &App) -> Vec<(Icon, &'static str, Event, bool)> {
    let tr = backcord_iced_kit::i18n::tr;
    let mut tools = Vec::new();
    if crate::larpcord::button_shown(&app.layout.prefs) {
        tools.push((
            Icon::Pencil,
            tr("LarpCord"),
            Event::LarpCord,
            app.larpcord.open,
        ));
    }
    if crate::backy::button_shown(&app.layout.prefs) {
        tools.push((
            Icon::Clock,
            tr("Backy activity"),
            Event::BackyActivity,
            app.backy_activity,
        ));
    }
    tools.push((Icon::Inbox, tr("Inbox"), Event::Inbox, app.inbox.is_some()));
    tools.push((
        Icon::Incognito,
        tr("Identity"),
        Event::Identity,
        app.identity.open,
    ));
    tools.push((Icon::Help, tr("Help"), Event::Help, false));
    tools
}

fn bar_button<'a>(
    app: &'a App,
    icon: Icon,
    label: &'static str,
    event: Option<Event>,
    active: bool,
    size: BarSize,
) -> Element<'a, Message> {
    let theme = &app.theme;
    let enabled = event.is_some();
    let rest_ink = if !enabled {
        faded(theme.secondary, 0.3)
    } else if active {
        theme.text
    } else {
        theme.secondary
    };
    let glyph = size.glyph();
    let box_size = glyph as f32;
    let base = app.look().glyph(icon, glyph, rest_ink).boxed(box_size);
    let face: Element<'_, Message> = if enabled && !active {
        Hover::new(
            base,
            app.look().glyph(icon, glyph, theme.text).boxed(box_size),
        )
        .into()
    } else {
        base.into()
    };
    let rest = active.then(|| theme.wash(0.12));
    let lit = if !enabled {
        iced::Color::TRANSPARENT
    } else if active {
        theme.wash(0.12)
    } else {
        theme.wash(0.08)
    };
    let face = button(container(face).center(Length::Fill))
        .padding(0)
        .width(size.width())
        .height(24)
        .on_press_maybe(event.clone().map(Message::Bar))
        .style(lit_style(rest, lit, 4.0));
    let face = key_button(label, theme.text, 4.0, event.map(Message::Bar), face);
    // What the click opens opens under the tip, which goes while it's open.
    if active {
        return face;
    }
    tooltip(face, controls::tip(theme, label), tooltip::Position::Bottom)
        .gap(6)
        .into()
}

/// The window's minimize, maximize and close: close lights red. The three
/// sit 2 px nearer the edge than their 36 px boxes put them, as Discord's
/// do, so the close box is 2 px narrower and its glyph keeps its place.
fn caption_button(app: &App, icon: Icon, event: Event, close: bool) -> Element<'_, Message> {
    let theme = &app.theme;
    let label = backcord_iced_kit::i18n::tr(match event {
        Event::Close => "Close",
        Event::Minimize => "Minimize",
        _ => "Maximize",
    });
    let message = Message::Bar(event.clone());
    // macOS Buttons: a red, yellow or green dot, a shade lighter pointed.
    if backcord_core::tweaks::Tweak::MacButtons.on() {
        let rgb = match event {
            Event::Close => 0x00FF_5F57,
            Event::Minimize => 0x00FE_BC2E,
            _ => 0x0028_C840,
        };
        let colour = iced::Color::from_rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
        let dot = move |alpha: f32| {
            container(Space::new())
                .width(13)
                .height(13)
                .style(move |_| iced::widget::container::Style {
                    background: Some(iced::Background::Color(iced::Color { a: alpha, ..colour })),
                    border: iced::Border {
                        radius: 7.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                })
        };
        let face: Element<'_, Message> = Hover::new(dot(0.85), dot(1.0)).into();
        let face = button(container(face).center(Length::Fill))
            .padding(0)
            .width(24)
            .height(HEIGHT)
            .on_press(message.clone())
            .style(lit_style(None, iced::Color::TRANSPARENT, 0.0));
        return key_button(label, theme.text, 4.0, Some(message), face);
    }
    let size = CAPTION_GLYPH as f32;
    let base = app
        .look()
        .glyph(icon, CAPTION_GLYPH, theme.secondary)
        .boxed(size);
    let face: Element<'_, Message> = if close {
        Hover::new(
            base,
            app.look()
                .glyph(icon, CAPTION_GLYPH, theme.on_danger)
                .boxed(size),
        )
        .into()
    } else {
        base.into()
    };
    let lit = if close { theme.danger } else { theme.hover };
    let (width, inset) = if close {
        (CAPTION - 2.0, 2.0)
    } else {
        (CAPTION, 0.0)
    };
    let face = button(container(face).center(Length::Fill).padding(iced::Padding {
        left: inset,
        ..iced::Padding::ZERO
    }))
    .padding(0)
    .width(width)
    .height(HEIGHT)
    .on_press(message.clone())
    .style(lit_style(None, lit, 0.0));
    key_button(label, theme.text, 0.0, Some(message), face)
}

/// The edges and corners that resize a window without the desktop's
/// frame, while it isn't maximized: a layer over the window that only
/// they take the pointer in.
pub fn resize_edges(app: &App) -> Option<Element<'_, Message>> {
    if bar_height(app) == 0.0 || app.shell.maximized {
        return None;
    }
    use window::Direction;
    let grip = |direction: Direction, width: Length, height: Length| -> Element<'_, Message> {
        let cursor = match direction {
            Direction::North | Direction::South => Interaction::ResizingVertically,
            Direction::East | Direction::West => Interaction::ResizingHorizontally,
            Direction::NorthWest | Direction::SouthEast => Interaction::ResizingDiagonallyDown,
            Direction::NorthEast | Direction::SouthWest => Interaction::ResizingDiagonallyUp,
        };
        mouse_area(container(Space::new()).width(width).height(height))
            .interaction(cursor)
            .on_press(Message::Bar(Event::Resize(direction)))
            .into()
    };
    let fill = Length::Fill;
    let top = row![
        grip(
            Direction::NorthWest,
            Length::Fixed(CORNER),
            Length::Fixed(CORNER)
        ),
        column![
            grip(Direction::North, fill, Length::Fixed(EDGE)),
            Space::new().height(CORNER - EDGE)
        ]
        .width(fill),
        grip(
            Direction::NorthEast,
            Length::Fixed(CORNER),
            Length::Fixed(CORNER)
        ),
    ]
    .height(CORNER);
    let sides = row![
        grip(Direction::West, Length::Fixed(EDGE), fill),
        Space::new().width(fill).height(fill),
        grip(Direction::East, Length::Fixed(EDGE), fill),
    ]
    .height(fill);
    let bottom = row![
        grip(
            Direction::SouthWest,
            Length::Fixed(CORNER),
            Length::Fixed(CORNER)
        ),
        column![
            Space::new().height(CORNER - EDGE),
            grip(Direction::South, fill, Length::Fixed(EDGE))
        ]
        .width(fill),
        grip(
            Direction::SouthEast,
            Length::Fixed(CORNER),
            Length::Fixed(CORNER)
        ),
    ]
    .height(CORNER);
    Some(column![top, sides, bottom].into())
}

/// One of the inbox's 32 px buttons: `icon`, with `label` (translated) as
/// its tooltip.
pub(crate) fn inbox_tool<'a>(
    app: &'a App,
    icon: Icon,
    label: &'a str,
    event: Event,
) -> Element<'a, Message> {
    let theme = &app.theme;
    let message = Message::Bar(event);
    let glyph = app.look().glyph(icon, 16, theme.secondary);
    // The entry goes with its X.
    let glyph = if icon == Icon::X {
        glyph.exact()
    } else {
        glyph
    };
    let face = button(container(glyph.boxed(16.0)).center(Length::Fill))
        .padding(0)
        .width(32)
        .height(32)
        .on_press(message.clone())
        .style(lit_style(Some(theme.wash(0.06)), theme.wash(0.12), 8.0));
    tooltip(
        key_button(label, theme.text, 8.0, Some(message), face),
        controls::tip(theme, label),
        tooltip::Position::Bottom,
    )
    .gap(4)
    .into()
}

/// The inbox's tabs, in their order: what each says, and which it is.
fn inbox_tabs(app: &App) -> Vec<(&'static str, Tab)> {
    use backcord_iced_kit::i18n::tr;
    let prefs = &app.layout.prefs;
    let mut tabs = vec![
        (tr("For You"), Tab::ForYou),
        (tr("Unreads"), Tab::Unreads),
        (tr("Mentions"), Tab::Mentions),
        (tr("Bookmarks"), Tab::Bookmarks),
        (tr("Reminders"), Tab::Reminders),
        (tr("Friend Alerts"), Tab::FriendAlerts),
    ];
    if prefs.keyword_notify.unwrap_or(false) {
        tabs.push((tr("Keywords"), Tab::Keywords));
    }
    if crate::alert_extras::has_history(prefs) {
        tabs.push((tr("History"), Tab::History));
    }
    if crate::inbox_to_do::any_on(prefs) {
        tabs.push((tr("To do"), Tab::ToDo));
    }
    tabs
}

/// The inbox popout under the bar's Inbox button, as Discord's: Unreads
/// and Mentions, a card for each channel or conversation with its newest
/// messages, a check that marks it read, a click going there.
pub fn inbox_view<'a>(app: &'a App) -> Option<Element<'a, Message>> {
    let inbox = app.inbox.as_ref()?;
    if !crate::signin::workspace(app) {
        return None;
    }
    let theme = &app.theme;
    let feed = &app.client.state().inbox;
    let accent = theme.accent;
    // A narrow window's takes what there is, 8 px from both edges.
    let width = INBOX_WIDTH.min(app.window.width - 16.0);
    let tab = |label: &'static str, which: Tab, wide: f32| -> Element<'_, Message> {
        let selected = inbox.tab == which;
        let words = crate::elide::elide(label)
            .size(INBOX_TAB)
            .font(BOLD)
            .color(if selected {
                theme.text
            } else {
                theme.secondary
            })
            .centred();
        let underline = container(Space::new().width(Length::Fill).height(2)).style(move |_| {
            crate::style::fill(if selected {
                accent
            } else {
                iced::Color::TRANSPARENT
            })
        });
        let open = Message::Bar(Event::InboxTab(which));
        let face = button(
            column![
                container(words)
                    .center_x(Length::Fill)
                    .height(32)
                    .align_y(Alignment::Center),
                underline
            ]
            .width(Length::Fill),
        )
        .padding(0)
        .width(wide)
        .on_press(open.clone())
        .style(lit_style(None, theme.wash(0.06), 4.0));
        press(label, Role::Page { selected }, theme.text, Some(open))
            .round(4.0, -1.0)
            .wrap(face)
    };
    let tool = |icon: Icon, label: &'static str, event: Event| inbox_tool(app, icon, label, event);
    let alerts = inbox.tab == Tab::FriendAlerts;
    let keywords = inbox.tab == Tab::Keywords;
    let history = inbox.tab == Tab::History;
    let mut head = row![
        app.look().glyph(Icon::Inbox, 20, theme.text).boxed(20.0),
        text(backcord_iced_kit::i18n::tr("Inbox"))
            .size(18)
            .font(BOLD)
            .color(theme.text),
        Space::new().width(Length::Fill),
    ];
    head = if alerts {
        head.push(tool(
            Icon::Trash,
            backcord_iced_kit::i18n::tr("Clear alerts"),
            Event::InboxClearAlerts,
        ))
    } else if keywords {
        head.push(tool(
            Icon::Trash,
            backcord_iced_kit::i18n::tr("Clear keywords"),
            Event::InboxClearKeywords,
        ))
    } else if history {
        head.push(tool(
            Icon::Trash,
            backcord_iced_kit::i18n::tr("Clear history"),
            Event::InboxClearHistory,
        ))
    } else if matches!(
        inbox.tab,
        Tab::ForYou | Tab::Bookmarks | Tab::Reminders | Tab::ToDo
    ) {
        head.push(tool(
            Icon::Refresh,
            backcord_iced_kit::i18n::tr("Refresh"),
            Event::InboxReload,
        ))
    } else {
        let head = if inbox.tab == Tab::Mentions {
            head.push(tool(
                Icon::Filter,
                backcord_iced_kit::i18n::tr("Filter"),
                Event::InboxFilters,
            ))
        } else {
            head
        };
        head.push(tool(
            Icon::Refresh,
            backcord_iced_kit::i18n::tr("Refresh"),
            Event::InboxReload,
        ))
        .push(tool(
            Icon::Check,
            backcord_iced_kit::i18n::tr("Mark everything as read"),
            Event::AskMarkAllRead,
        ))
    };
    let head = head
        .spacing(10)
        .padding([0, 16])
        .height(56)
        .align_y(Alignment::Center);
    let tabs = inbox_tabs(app);
    // Each as wide as its words at least: they share the panel's width
    // while they fit, and scroll sideways past it.
    let natural: Vec<f32> = tabs
        .iter()
        .map(|(label, _)| tab_row::words_width(label, INBOX_TAB, BOLD).ceil() + 12.0)
        .collect();
    let widths = tab_row::tab_widths(&natural, width - 24.0, 4.0);
    let mut chosen = (0.0, 0.0);
    let mut start = 12.0;
    let mut faces = row![].spacing(4).padding([0, 12]);
    for ((label, which), wide) in tabs.into_iter().zip(widths) {
        if inbox.tab == which {
            chosen = (start, wide);
        }
        start += wide + 4.0;
        faces = faces.push(tab(label, which, wide));
    }
    let tabs = tab_row::tab_row(INBOX_TABS, faces, width, chosen, theme.raised);
    // Discord's empty inbox: its header, and a tip under it.
    let caught_up = |header: &'static str, tip: &'static str| -> Element<'_, Message> {
        container(
            column![
                text(backcord_iced_kit::i18n::tr(header))
                    .size(16)
                    .font(BOLD)
                    .color(theme.text),
                text(backcord_iced_kit::i18n::tr(tip))
                    .size(14)
                    .color(theme.muted)
                    .align_x(Alignment::Center),
            ]
            .spacing(6)
            .width(Length::Fill)
            .align_x(Alignment::Center),
        )
        .padding(16)
        .height(136)
        .align_y(Alignment::Center)
        .into()
    };
    let note = |words: String| -> Element<'_, Message> {
        container(
            text(words)
                .size(14)
                .color(theme.muted)
                .align_x(Alignment::Center)
                .width(Length::Fill),
        )
        .padding(16)
        .height(136)
        .align_y(Alignment::Center)
        .into()
    };
    // Cards on their way.
    let coming = || -> Element<'a, Message> {
        container(crate::form::coming(
            theme,
            backcord_iced_kit::i18n::tr("Loading…"),
        ))
        .padding(16)
        .into()
    };
    // The cards, scrolled.
    let scrolled = |cards: iced::widget::Column<'a, Message>| -> Element<'a, Message> {
        scroll_view(cards)
            .id(INBOX_LIST)
            .height(Length::Fill)
            .into()
    };
    let body: Element<'_, Message> = if inbox.tab == Tab::ToDo {
        match crate::inbox_to_do::body(app, inbox, width) {
            Ok(list) => list,
            Err(words) => note(words.to_owned()),
        }
    } else if !alerts && app.stream_hidden() {
        note(backcord_iced_kit::i18n::tr("Hidden by Stream Proof.").to_owned())
    } else if inbox.tab == Tab::ForYou {
        let items = &app.client.state().for_you;
        if let Some(cards) = crate::inbox_for_you::cards(app) {
            scrolled(cards)
        } else if items.loading {
            coming()
        } else if let Some(error) = &items.error {
            note(backcord_iced_kit::i18n::t(error))
        } else {
            note(
                backcord_iced_kit::i18n::tr(
                    "Friend requests, events and other news meant for you show up here.",
                )
                .to_owned(),
            )
        }
    } else if history {
        if let Some(cards) = crate::alert_extras::history(app) {
            scrolled(cards)
        } else if crate::alert_extras::history_loading(app) {
            coming()
        } else {
            note(
                backcord_iced_kit::i18n::tr(
                    "The notifications you get from now on are listed here.",
                )
                .to_owned(),
            )
        }
    } else if keywords {
        keyword_hits(app).unwrap_or_else(|| {
            note(
                backcord_iced_kit::i18n::tr(
                    "When a message says one of Keyword Notify's keywords, it shows up here.",
                )
                .to_owned(),
            )
        })
    } else if alerts {
        friend_alerts(app).unwrap_or_else(|| {
            note(
                backcord_iced_kit::i18n::tr(
                    "When a friend removes you, a friend request ends, or you're removed from a group DM or a server, it shows up here.",
                )
                .to_owned(),
            )
        })
    } else if matches!(inbox.tab, Tab::Bookmarks | Tab::Reminders) {
        let state = app.client.state();
        let bookmarks = &state.bookmarks;
        let reminders = inbox.tab == Tab::Reminders;
        if !inbox.rows.is_empty() {
            let saved = Saved::of(app, inbox);
            if saved.cards.is_empty() {
                note(
                    backcord_iced_kit::i18n::tr(
                        "No bookmarks in this folder yet. Put one here with the folder button on its card.",
                    )
                    .to_owned(),
                )
            } else {
                saved_list(app, inbox, &saved)
            }
        } else if bookmarks.loading {
            coming()
        } else if let Some(error) = &bookmarks.error {
            note(backcord_iced_kit::i18n::t(error))
        } else if reminders {
            note(
                backcord_iced_kit::i18n::tr(
                    "Right-click any message and pick Remind Me. We'll nudge you here when it's due.",
                )
                .to_owned(),
            )
        } else {
            note(
                backcord_iced_kit::i18n::tr(
                    "Right-click any message and pick Bookmark Message. Find it here, for your eyes only.",
                )
                .to_owned(),
            )
        }
    } else if inbox.rows.is_empty() {
        if feed.loading && inbox.tab == Tab::Mentions {
            coming()
        } else if let Some(error) = feed.error.as_ref().filter(|_| inbox.tab == Tab::Mentions) {
            note(backcord_iced_kit::i18n::t(error))
        } else if inbox.tab == Tab::Unreads {
            caught_up(
                "You're all caught up!",
                "Open the Inbox by pressing CTRL+I, and mark your top message as read with CTRL+Shift+E.",
            )
        } else {
            caught_up(
                "You made it through everything!",
                "Whenever someone mentions you it will be saved here for 7 days.",
            )
        }
    } else {
        let mut cards = column![].spacing(12).padding(12);
        for entry in inbox.rows.iter().take(INBOX_CARDS) {
            cards = cards.push(inbox_card(app, inbox, entry, feed.loading));
        }
        scrolled(cards)
    };
    let (raised, line) = (theme.raised, theme.line);
    let mut parts = column![head, tabs, controls::bar(theme.line, Length::Fill, 1)];
    if inbox.filters_open && inbox.tab == Tab::Mentions {
        parts = parts
            .push(mention_filters(app))
            .push(controls::bar(theme.line, Length::Fill, 1));
    }
    if let Some(folders) = crate::bookmark_shelf::folders(app, inbox) {
        parts = parts
            .push(folders)
            .push(controls::bar(theme.line, Length::Fill, 1));
    }
    if let Some(head) = crate::inbox_to_do::head(app, inbox) {
        parts = parts
            .push(head)
            .push(controls::bar(theme.line, Length::Fill, 1));
    }
    let panel = container(parts.push(body))
        .width(width)
        // `window` is the room under the bar already: the panel starts 4 px
        // under it and stops 12 px over the window's foot.
        .height((app.window.height - 4.0 - 12.0).min(INBOX_MOST))
        .style(move |_| crate::style::panel(raised, line, 8.0));
    // Out of its button, at the bar's right.
    let panel = motion::grow_from(panel, 1.0, 0.0);
    let at = Point::new(
        (app.window.width - width - 8.0).max(0.0),
        // At the window's top under the desktop's own title bar and in
        // full screen, where Ctrl+I opens it.
        bar_height(app) + 4.0,
    );
    let mut layers = stack![
        controls::outside(Message::Bar(Event::CloseInbox), false),
        controls::placed(mouse_area(panel).on_press(Message::Nothing), at.x, at.y),
    ];
    if inbox.asking_read {
        let question = motion::opens(mark_all_read_question(app), motion::Kind::Popup);
        let question = ghost::shuts_over(question, "inbox-question", 0, motion::Kind::Popup);
        layers = layers.push(question);
    }
    Some(layers.into())
}

/// The Mentions' filters, each a row with its checkbox, as Discord's list
/// has them.
fn mention_filters(app: &App) -> Element<'_, Message> {
    let theme = &app.theme;
    let mut filters = app.layout.mention_filters;
    let mut list = column![].spacing(2).padding([6, 12]);
    for which in MentionFilter::ALL {
        let ticked = *which.of(&mut filters);
        let toggle = Message::Bar(Event::InboxFilter(which));
        let keys = press(
            backcord_iced_kit::i18n::tr(which.label()),
            Role::Switch(ticked),
            theme.text,
            Some(toggle.clone()),
        );
        list = list.push(
            keys.round(4.0, -1.0).wrap(
                button(
                    row![
                        text(backcord_iced_kit::i18n::tr(which.label()))
                            .size(14)
                            .color(theme.text)
                            .width(Length::Fill),
                        app.look().checkbox(ticked, false),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .padding([6, 8])
                .width(Length::Fill)
                .on_press(toggle)
                .style(lit_style(None, theme.wash(0.06), 4.0)),
            ),
        );
    }
    list.into()
}

/// Discord's question before the inbox marks everything read, over the
/// dimmed window: Cancel, and Mark As Read. A click outside, or Escape,
/// cancels.
fn mark_all_read_question(app: &App) -> Element<'_, Message> {
    use crate::controls::{Kind, action};
    let theme = &app.theme;
    let body = column![
        text(backcord_iced_kit::i18n::tr("Mark all as read?"))
            .size(20)
            .font(BOLD)
            .color(theme.text),
        text(backcord_iced_kit::i18n::tr(
            "This will mark all your unmuted channels as read. Are you sure you want to continue?"
        ))
        .size(16)
        .color(theme.secondary),
        row![
            Space::new().width(Length::Fill),
            action(
                theme,
                backcord_iced_kit::i18n::tr("Cancel"),
                Kind::Ghost,
                Some(Message::Bar(Event::AnswerMarkAllRead(false)))
            ),
            action(
                theme,
                backcord_iced_kit::i18n::tr("Mark As Read"),
                Kind::Primary,
                Some(Message::Bar(Event::AnswerMarkAllRead(true)))
            ),
        ]
        .spacing(8),
    ]
    .spacing(12)
    .padding(16);
    crate::dialog::dialog(
        theme,
        body.into(),
        crate::dialog::CONFIRM_WIDTH,
        Message::Bar(Event::AnswerMarkAllRead(false)),
    )
}

/// Relationship Notifier's Friend Alerts, the newest first: each person's,
/// group's or server's picture and name, when, and what happened; none
/// while there are none.
fn friend_alerts(app: &App) -> Option<Element<'_, Message>> {
    let alerts = &app.client.state().relationship_alerts;
    if alerts.is_empty() {
        return None;
    }
    let theme = &app.theme;
    let ctx = app.ctx();
    let twelve = app.layout.prefs.twelve_hour_clock;
    let (ground, edge) = (theme.wash(0.03), theme.line);
    let mut list = column![].spacing(8).padding(12);
    for alert in alerts {
        let when = crate::place_menus::sent(alert.at / 1000, twelve);
        let words = column![
            row![
                elide(alert.name.as_str())
                    .size(16)
                    .font(BOLD)
                    .color(theme.text)
                    .shrink(),
                text(when).size(12).color(theme.muted),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            text(backcord_iced_kit::i18n::tr(alert.says()))
                .size(14)
                .color(theme.secondary),
        ]
        .spacing(2)
        .width(Length::Fill);
        let radius = if alert.round() { 16.0 } else { 10.0 };
        list = list.push(
            container(
                row![
                    ctx.avatar_tinted(
                        alert.avatar.as_deref(),
                        &alert.name,
                        &alert.id,
                        32.0,
                        radius,
                        1.0
                    ),
                    words
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            )
            .padding(8)
            .width(Length::Fill)
            .style(move |_| crate::style::outlined(ground, edge, 10.0)),
        );
    }
    Some(scroll_view(list).id(INBOX_LIST).height(Length::Fill).into())
}

/// Keyword Notify's Keywords, the newest first: each message's author's
/// picture, who wrote where, when, and what it says; a click shows it
/// where it is. None while there are none.
fn keyword_hits(app: &App) -> Option<Element<'_, Message>> {
    let hits = &app.client.state().keyword_hits;
    if hits.is_empty() {
        return None;
    }
    let theme = &app.theme;
    let ctx = app.ctx();
    let twelve = app.layout.prefs.twelve_hour_clock;
    let ground = theme.wash(0.03);
    let mut list = column![].spacing(8).padding(12);
    for hit in hits {
        let when = crate::place_menus::sent(hit.at / 1000, twelve);
        let words = column![
            row![
                elide(hit.title.as_str())
                    .size(16)
                    .font(BOLD)
                    .color(theme.text)
                    .shrink(),
                text(when).size(12).color(theme.muted),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            text(hit.body.as_str()).size(14).color(theme.secondary),
        ]
        .spacing(2)
        .width(Length::Fill);
        let jump = Message::Bar(Event::InboxJump(hit.room.clone(), hit.item.clone()));
        list = list.push(key_button(
            hit.title.as_str(),
            theme.text,
            10.0,
            Some(jump.clone()),
            button(
                row![
                    ctx.avatar_tinted(
                        hit.avatar.as_deref(),
                        &hit.title,
                        &hit.room,
                        32.0,
                        16.0,
                        1.0
                    ),
                    words
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            )
            .padding(8)
            .width(Length::Fill)
            .on_press(jump)
            .style(lit_style(Some(ground), theme.wash(0.06), 10.0)),
        ));
    }
    Some(scroll_view(list).id(INBOX_LIST).height(Length::Fill).into())
}

/// A channel's or conversation's card: its picture, name and place, its
/// mentions and its check, then its newest messages.
fn inbox_card<'a>(
    app: &'a App,
    inbox: &'a Inbox,
    entry: &'a InboxRow,
    loading: bool,
) -> Element<'a, Message> {
    let theme = &app.theme;
    let mut names = column![
        elide(entry.name.as_str())
            .size(16)
            .font(BOLD)
            .color(theme.text)
    ];
    if !entry.place.is_empty() {
        names = names.push(elide(entry.place.as_str()).size(12).color(theme.muted));
    }
    let radius = if entry.direct { 16.0 } else { 10.0 };
    let mut top = row![
        app.ctx().avatar_tinted(
            entry.picture.as_deref(),
            &entry.avatar_name,
            &entry.id,
            32.0,
            radius,
            1.0
        ),
        container(names.spacing(2)).width(Length::Fill).clip(true)
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    if entry.mentions > 0 {
        top = top.push(controls::count_pill(
            theme,
            &controls::count_badge(entry.mentions),
            controls::INBOX_COUNT,
            None,
        ));
    }
    let open = Message::Bar(Event::InboxOpen(entry.id.clone()));
    let top = button(top)
        .padding(4)
        .width(Length::Fill)
        .on_press(open.clone())
        .style(lit_style(None, theme.wash(0.06), 6.0));
    let top = key_button(entry.name.as_str(), theme.text, 6.0, Some(open), top);
    let read: Element<'_, Message> = if inbox.tab == Tab::Unreads {
        inbox_tool(
            app,
            Icon::Check,
            backcord_iced_kit::i18n::tr("Mark as read"),
            Event::InboxRead(entry.id.clone()),
        )
    } else {
        Space::new().width(0).into()
    };
    let mut card = column![row![top, read].spacing(8).align_y(Alignment::Center)].spacing(4);
    let mut shown = 0;
    for message in inbox
        .messages
        .iter()
        .filter(|message| message.room == entry.id)
    {
        card = card.push(inbox_message(app, inbox, message));
        shown += 1;
    }
    if shown == 0 && loading {
        card = card.push(
            container(
                text(backcord_iced_kit::i18n::tr("Loading…"))
                    .size(12)
                    .color(theme.muted),
            )
            .padding([4, 48]),
        );
    }
    let (ground, edge) = (theme.wash(0.03), theme.line);
    container(card)
        .padding(8)
        .width(Length::Fill)
        .style(move |_| crate::style::outlined(ground, edge, 10.0))
        .into()
}

/// A bookmark in the inbox's Bookmarks: where it is, Remove Bookmark, and
/// the message, a click showing it where it is; or, once it's gone,
/// Discord's word that it could not be found. A reminder in its Reminders
/// says when it's due, with Snooze Reminder and Mark Complete instead.
fn bookmark_card<'a>(
    app: &'a App,
    inbox: &'a Inbox,
    entry: &'a InboxRow,
    bookmark: &'a backcord_core::chat::Bookmark,
) -> Element<'a, Message> {
    let theme = &app.theme;
    let mut names = column![].spacing(2);
    if !entry.name.is_empty() {
        names = names.push(
            elide(entry.name.as_str())
                .size(14)
                .font(BOLD)
                .color(theme.text),
        );
    }
    if !entry.place.is_empty() {
        names = names.push(elide(entry.place.as_str()).size(12).color(theme.muted));
    }
    let tool = |icon: Icon, label: &'static str, event: Event| {
        inbox_tool(app, icon, backcord_iced_kit::i18n::tr(label), event)
    };
    let mut top = row![container(names).width(Length::Fill).clip(true)]
        .spacing(8)
        .align_y(Alignment::Center);
    top = match bookmark.due_at {
        Some(due) => {
            let now = backcord_core::clock::now_ms() / 1000;
            let (due, overdue) = (due / 1000, due / 1000 <= now);
            let when = if overdue {
                backcord_iced_kit::i18n::t(format!(
                    "Due {} ago",
                    backcord_core::clock::lasted(due, now)
                ))
            } else {
                backcord_iced_kit::i18n::t(format!(
                    "Due in {}",
                    backcord_core::clock::lasted(now, due)
                ))
            };
            let colour = if overdue {
                theme.danger_text
            } else {
                theme.muted
            };
            top.push(text(when).size(12).color(colour))
                .push(tool(
                    Icon::Clock,
                    "Snooze Reminder",
                    Event::InboxSnooze(bookmark.item.clone()),
                ))
                .push(tool(
                    Icon::Check,
                    "Mark Complete",
                    Event::InboxComplete(bookmark.item.clone()),
                ))
        }
        None => {
            if let Some(folder) = crate::bookmark_shelf::folder_tool(app, &bookmark.item) {
                top = top.push(folder);
            }
            top.push(tool(
                Icon::BookmarkFilled,
                "Remove Bookmark",
                Event::InboxUnbookmark(bookmark.item.clone()),
            ))
        }
    };
    let shown: Element<'_, Message> = match &bookmark.message {
        Some(message) => inbox_message_to(
            app,
            inbox,
            message,
            Event::InboxJump(bookmark.room.clone(), bookmark.item.clone()),
        ),
        None => container(
            text(backcord_iced_kit::i18n::tr(if bookmark.due_at.is_some() {
                "A message you set a reminder for could not be found."
            } else {
                "A message you bookmarked could not be found."
            }))
            .size(14)
            .color(theme.muted),
        )
        .padding([6, 8])
        .into(),
    };
    let (ground, edge) = (theme.wash(0.03), theme.line);
    container(column![top, shown].spacing(4))
        .padding(8)
        .width(Length::Fill)
        .style(move |_| crate::style::outlined(ground, edge, 10.0))
        .into()
}

/// A message in the inbox: its author's picture and name, when, its text
/// formatted as in the chat, and its first picture. A click shows it where
/// it is; a mention has an X that marks it read.
fn inbox_message<'a>(
    app: &'a App,
    inbox: &'a Inbox,
    message: &'a backcord_core::chat::InboxMessage,
) -> Element<'a, Message> {
    let shown = inbox_message_to(
        app,
        inbox,
        message,
        Event::InboxJump(message.room.clone(), format!("d:{}", message.id)),
    );
    if inbox.tab != Tab::Mentions {
        return shown;
    }
    row![
        container(shown).width(Length::Fill),
        inbox_tool(
            app,
            Icon::X,
            backcord_iced_kit::i18n::tr("Mark as read"),
            Event::InboxDismiss(message.id.clone()),
        )
    ]
    .spacing(8)
    .into()
}

/// A message in the inbox, a click on it doing `open`.
fn inbox_message_to<'a>(
    app: &'a App,
    inbox: &'a Inbox,
    message: &'a backcord_core::chat::InboxMessage,
    open: Event,
) -> Element<'a, Message> {
    let theme = &app.theme;
    let line = message_line(app, &inbox.bodies, message);
    let open = Message::Bar(open);
    let shown = button(line)
        .padding([6, 8])
        .width(Length::Fill)
        .on_press(open.clone())
        .style(lit_style(None, theme.wash(0.04), 6.0));
    let shown = key_button(message.author.as_str(), theme.text, 6.0, Some(open), shown);
    // A right click opens its author's menu, as on their name in the chat,
    // so Message takes this account to their DM from here too.
    if message.author_id.is_empty() {
        return shown;
    }
    let author = message.author_id.clone();
    crate::widgets::RightPress::new(shown, move |_| {
        Message::Bar(Event::InboxPerson(author.clone()))
    })
    .into()
}

/// What a message of the inbox or of Channel Peek (`ways_around.rs`) shows:
/// its author's picture and name, when, its text as `bodies` has it laid out
/// and its first picture.
pub fn message_line<'a>(
    app: &'a App,
    bodies: &'a std::collections::HashMap<String, crate::markdown::Body>,
    message: &'a backcord_core::chat::InboxMessage,
) -> Element<'a, Message> {
    let theme = &app.theme;
    let ctx = app.ctx();
    let when = crate::place_menus::sent(message.at / 1000, app.layout.prefs.twelve_hour_clock);
    let mut words = column![
        row![
            elide(message.author.as_str())
                .size(14)
                .font(BOLD)
                .color(theme.text)
                .shrink(),
            text(when).size(12).color(theme.muted),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
    ]
    .spacing(2)
    .width(Length::Fill);
    if let Some(body) = bodies.get(&message.id) {
        for part in &body.parts {
            let size = match part.shape {
                crate::markdown::Shape::Heading(1) => 20.0,
                crate::markdown::Shape::Heading(2) => 18.0,
                crate::markdown::Shape::Heading(_) => 16.0,
                crate::markdown::Shape::Subtext => 12.0,
                _ => 14.0,
            };
            let ink = if part.shape == crate::markdown::Shape::Subtext {
                theme.muted
            } else {
                theme.text
            };
            let (sunken, link) = (theme.sunken, theme.link);
            let spans: Vec<_> = part
                .runs
                .iter()
                .map(|run| inbox_span(run, ink, sunken, link))
                .collect();
            let line: Element<'_, Message> = iced::widget::rich_text::<(), _, _, _>(spans)
                .size(size)
                .color(ink)
                .width(Length::Fill)
                .into();
            let line: Element<'_, Message> = if part.quoted {
                let bar_ink = theme.faint;
                row![
                    container(Space::new().width(4).height(Length::Fill))
                        .style(move |_| crate::style::rounded(bar_ink, 2)),
                    line
                ]
                .spacing(8)
                .height(Length::Shrink)
                .into()
            } else if part.shape == crate::markdown::Shape::Code {
                let code_ground = theme.sunken;
                container(line)
                    .padding(8)
                    .width(Length::Fill)
                    .style(move |_| crate::style::rounded(code_ground, 6))
                    .into()
            } else {
                line
            };
            words = words.push(line);
        }
    }
    // One of no text says what it is.
    if let Some(kind) = message.kind.filter(|_| message.text.trim().is_empty()) {
        words = words.push(
            text(backcord_iced_kit::i18n::tr(kind))
                .size(14)
                .color(theme.muted),
        );
    }
    if let Some((url, width, height)) = &message.picture {
        let scale = (INBOX_PICTURE.0 / *width as f32)
            .min(INBOX_PICTURE.1 / *height as f32)
            .min(1.0);
        let size = iced::Size::new(
            (*width as f32 * scale).round().max(16.0),
            (*height as f32 * scale).round().max(16.0),
        );
        if let Some(picture) = ctx.picture(url, size.width as u32, size.height as u32, true) {
            words = words.push(crate::widgets::Pic::new(picture, size).radius(8.0));
        } else {
            let ground = theme.sunken;
            words = words.push(
                container(Space::new())
                    .width(size.width)
                    .height(size.height)
                    .style(move |_| crate::style::rounded(ground, 8)),
            );
        }
    }
    if message.files > 0 {
        words = words.push(
            text(backcord_iced_kit::i18n::t(format!(
                "📎 {} attachments",
                message.files
            )))
            .size(12)
            .color(theme.muted),
        );
    }
    row![
        ctx.avatar(message.avatar.as_deref(), &message.author, 32.0, 16.0, 1.0),
        words
    ]
    .spacing(12)
    .into()
}

/// A run of a message's text as the inbox draws it: its weight, slant,
/// lines and colour, code on its ground, a spoiler covered.
fn inbox_span(
    run: &crate::markdown::Run,
    ink: iced::Color,
    sunken: iced::Color,
    link: iced::Color,
) -> iced::widget::text::Span<'_, (), iced::Font> {
    use iced::{Font, font::Style};
    let font = if run.code {
        Font::MONOSPACE
    } else {
        Font {
            style: if run.italic {
                Style::Italic
            } else {
                Style::Normal
            },
            ..if run.bold {
                BOLD
            } else {
                crate::fonts::REGULAR
            }
        }
    };
    let piece = iced::widget::span(run.text.as_str())
        .font(font)
        .strikethrough(run.strike)
        .underline(run.underline);
    if run.hidden {
        return piece.color(sunken).background(sunken);
    }
    if let Some(rgb) = run.color {
        piece.color(crate::style::hex(rgb))
    } else if run.link.is_some() {
        piece.color(link)
    } else if run.code {
        piece.color(ink).background(sunken)
    } else {
        piece
    }
}

#[cfg(test)]
mod perf_tests {
    use backcord_core::perf::Turns;

    use super::{Reads, reads};

    /// A reading with the last one's words asks for no redraw, and one with
    /// others for the readout's alone.
    #[test]
    fn only_other_words_have_the_readout_drawn_again() {
        let none = Turns::default();
        let first = Turns { first: 1, words: 0 };
        let moved = Turns { first: 1, words: 1 };
        assert_eq!(reads(none, first), Some(Reads::View));
        assert_eq!(reads(first, first), None);
        assert_eq!(reads(first, moved), Some(Reads::Words));
        let again = Turns { first: 2, words: 1 };
        assert_eq!(reads(moved, again), Some(Reads::View));
    }
}
