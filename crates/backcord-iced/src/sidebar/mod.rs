//! The sidebar beside the rail, with its Discord look: on the DM home the
//! search field, Friends and Requests, the "Direct Messages" heading and
//! each DM with its person's presence and what they're up to; in a server
//! its name (which opens its menu), then its channels under their
//! categories, which fold, with who is in each voice channel under it. The
//! list is virtualized: only rows near its viewport are built.

use crate::widgets::scroll_view;
use backcord_core::application::{Action, DmScreen, MenuChoice, Navigation, Picked};
use iced::{
    Element, Length, Padding, Point, Rectangle, Task,
    widget::{column, container, scrollable::Viewport, stack},
};

use crate::{
    app::{App, Message, key},
    controls::{self},
    style::{corners, rounded},
    sync::Scroll,
    widgets::Rows,
};

mod channels;
mod dm_motion;
mod dms;
pub mod favorites;
pub mod folders;
mod lead;
pub(crate) mod own_order;
mod rows;
#[cfg(test)]
pub(crate) use rows::last_online_words;
pub(crate) use rows::{category_name, said};
mod top;
mod unfold;
pub(crate) mod voice;

#[cfg(test)]
pub(crate) use dm_motion::target_at;
pub use lead::boost_line;
pub use rows::{
    EventPrompt, Extras, Room, SideHeader, SideRow, awaits_prompt, channel_name, lead_rows,
    room_icon, side_header, sidebar,
};

/// The sidebar: its header and rows, its viewport, what's dragged in it,
/// and the filters typed into it and into Browse Channels.
pub struct Sidebar {
    pub header: SideHeader,
    pub rows: Vec<SideRow>,
    pub scroll: crate::sync::Scroll,
    /// The busy voice channel's card under the pointer was put away by a
    /// click or its menu, until the pointer leaves the row.
    pub voice_card_off: bool,
    /// Voice Double Click: the voice channel last clicked once, and when.
    pub voice_click: Option<(String, std::time::Instant)>,
    /// The rows' places to drag a channel or category among, and the drag
    /// going on.
    pub places: crate::arrange::Places,
    pub arranging: Option<crate::arrange::Arranging>,
    /// Someone being dragged from a voice channel to another.
    pub moving_person: Option<crate::arrange::Moving>,
    /// DMs being dragged, onto a folder or another DM.
    pub dm_moving: Option<crate::arrange::DmMoving>,
    /// The open server's channels being put in an order of one's own.
    pub own: Option<crate::own_order::Mode>,
    /// The DMs picked with Ctrl, by room id, whose menu acts on them all.
    pub dm_picked: Vec<String>,
    /// While a selection box is dragged over the list: what was picked as
    /// it started, kept when Ctrl was held (DMs, and people by their
    /// channel), which what the box touches adds to.
    pub boxing: Option<Boxing>,
    /// The DM folder being renamed, and the name typed.
    pub renaming: Option<(String, String)>,
    /// The width the sidebar had as its edge was pressed, while it's
    /// dragged.
    pub drag: Option<f32>,
    /// The DM search's filter, and where the rail went last, so the filter
    /// goes when it goes elsewhere.
    pub filter: String,
    pub filtered_in: Option<backcord_core::application::Navigation>,
    /// Where the list was scrolled to in each place left, as Discord
    /// keeps it: back in a server or the DMs, the list is where it was.
    pub kept_offsets: std::collections::HashMap<backcord_core::application::Navigation, f32>,
    /// Browse Channels' search.
    pub browse_filter: String,
    /// The Terminal theme's tree: each row's lead, by the row's key.
    pub tree: std::collections::HashMap<String, String>,
    /// When the place it shows opened, which its Boost Goal bar fills from.
    pub opened: std::time::Instant,
    /// The rows gliding as a category folds or opens.
    pub(crate) unfold: unfold::Unfold,
    /// The DM home's and the Favorites' rows on their springs.
    pub(crate) dms: dm_motion::DmMotion,
}

/// The sidebar beside the rail.
pub fn view<'a>(sidebar: &'a Sidebar, cx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    View { s: sidebar, cx }.sidebar_view()
}

/// The sidebar's view: its rows and what's dragged in it, and the view
/// context.
#[derive(Clone, Copy)]
pub(crate) struct View<'a> {
    pub(crate) s: &'a Sidebar,
    pub(crate) cx: crate::ctx::Ctx<'a>,
}

impl Sidebar {
    /// The list's height.
    fn total(&self) -> f32 {
        self.rows.iter().map(SideRow::height).sum::<f32>() + END - GAP
    }

    /// Where the list is scrolled to, past its end no further than the
    /// scrollable shows it: an offset kept from a longer list, which the
    /// scrollable brings back to the end without saying so, would build
    /// only rows out of view and leave the list blank.
    pub fn viewport(&self) -> crate::sync::Scroll {
        let mut scroll = self.scroll;
        scroll.offset = scroll.offset.min(self.total() - scroll.height).max(0.0);
        scroll
    }

    pub fn new(height: f32) -> Self {
        Self {
            header: SideHeader::default(),
            rows: Vec::new(),
            scroll: crate::sync::Scroll::new(height),
            voice_card_off: false,
            voice_click: None,
            places: Default::default(),
            arranging: None,
            moving_person: None,
            dm_moving: None,
            own: None,
            dm_picked: Vec::new(),
            boxing: None,
            renaming: None,
            drag: None,
            filter: String::new(),
            filtered_in: None,
            kept_offsets: Default::default(),
            browse_filter: String::new(),
            tree: std::collections::HashMap::new(),
            opened: std::time::Instant::now(),
            unfold: Default::default(),
            dms: Default::default(),
        }
    }

    /// DMs dragged were let go: what they go into wobbles.
    pub(crate) fn dm_landed(&mut self, moving: &crate::arrange::DmMoving) {
        use crate::arrange::DmTarget;
        let into = match &moving.hovered {
            Some(DmTarget::Folder(folder)) => folder.clone(),
            Some(DmTarget::Room(onto)) => self
                .rows
                .iter()
                .find_map(|row| match row {
                    SideRow::Room(room) if room.id == *onto => room.folder.clone(),
                    _ => None,
                })
                // One of the muted and quiet ones makes a folder with them.
                .filter(|folder| folder != crate::quiet_chats::FOLDER)
                .unwrap_or_else(|| onto.clone()),
            Some(DmTarget::Loose) | None => return,
        };
        self.dms.knock(into, moving.rooms.clone());
    }

    /// Starts putting a server's channels in order, or ends it: another list,
    /// whose rows don't come from this one's.
    pub(crate) fn start_own(&mut self, own: Option<crate::own_order::Mode>) {
        self.own = own;
        self.unfold.forget();
    }

    /// Whether a channel or category is held to put it in order.
    pub(crate) fn own_held(&self) -> bool {
        self.own.as_ref().is_some_and(|own| own.held.is_some())
    }

    /// Another place opened: its top plays anew.
    pub fn open_top(&mut self) {
        self.opened = std::time::Instant::now();
    }
}

impl Sidebar {
    /// The rows that aren't the dragged one's kind dim: all of them under
    /// a category, and voice and text channels under each other; while
    /// someone is dragged, all but the voice channels they may drop on.
    pub fn arrange_dimmed(&self, room: Option<&str>, voice: bool) -> bool {
        if let Some(moving) = &self.moving_person {
            return !room.is_some_and(|room| moving.targets.contains(room));
        }
        self.arranging
            .as_ref()
            .is_some_and(|arranging| arranging.category || voice != arranging.voice)
    }

    /// Whether someone dragged would drop on this voice channel.
    pub fn move_aimed(&self, room: &str) -> bool {
        self.moving_person.as_ref().is_some_and(|moving| {
            moving.hovered.as_deref() == Some(room) && moving.targets.contains(room)
        })
    }

    /// Whether `user`, listed in voice, is dragged or goes along: their row
    /// dims.
    pub fn carried(&self, user: &str) -> bool {
        self.moving_person
            .as_ref()
            .is_some_and(|moving| moving.takes(user))
    }

    /// A drag of either kind is on, and the rows follow it.
    pub fn dragging(&self) -> bool {
        self.arranging.is_some() || self.moving_person.is_some()
    }

    /// Whether DMs dragged would land on this row's target.
    pub fn dm_aimed(&self, target: &crate::arrange::DmTarget) -> bool {
        self.dm_moving
            .as_ref()
            .is_some_and(|moving| moving.hovered.as_ref() == Some(target))
    }

    /// Whether the line showing where the dragged row would land is at the
    /// row at `place`, and whether below it (dragged down) or above.
    pub fn drop_line(&self, place: Option<usize>) -> Option<bool> {
        let arranging = self.arranging.as_ref()?;
        let place = place?;
        (arranging.hovered == Some(place)
            && place != arranging.dragged
            && arranging.droppable.get(place) == Some(&true))
        .then_some(place > arranging.dragged)
    }

    /// How tall the sidebar's top is over its list: the header (taller
    /// with a banner), the boost goal and the events row.
    /// Where the list of rows starts and ends in the window, `above` the
    /// content's top: under the header, as tall as its viewport.
    pub fn list_span(&self, above: f32) -> (f32, f32) {
        let top = above + self.top_height();
        (top, top + self.scroll.height)
    }

    /// The header's height: the banner, the events and Channels & Roles
    /// are rows of the list, and scroll with it.
    pub fn top_height(&self) -> f32 {
        // The Terminal theme has no header: its list starts inside the box,
        // under the box's top edge and title.
        if crate::terminal::active() {
            return crate::terminal::FRAME_TOP;
        }
        HEADER
    }

    /// How faded the banner is as the list scrolls, as Discord's: 1 at the
    /// list's top, 0 once it's scrolled the banner's height.
    pub fn banner_shown(&self) -> f32 {
        (1.0 - self.viewport().offset / BANNER).clamp(0.0, 1.0)
    }
}

/// What was picked as a selection box started: DMs by room, and people by
/// their channel and id.
pub type Boxing = (Vec<String>, Vec<Picked>);

/// The selection box over the list: everything it touches picked, after
/// what was picked as it started when Ctrl was held. DMs on the DM home;
/// people in voice channels in a server.
fn boxed(app: &mut App, area: Rectangle, done: bool) -> Task<Message> {
    let control = app.modifiers.control();
    let state = app.client.state();
    let side = &mut app.sidebar;
    let base = side.boxing.get_or_insert_with(|| {
        if control {
            (side.dm_picked.clone(), state.picked.to_vec())
        } else {
            (Vec::new(), Vec::new())
        }
    });
    let (mut dms, mut people) = base.clone();
    // Where each of them is in `people`, who may be a crowd.
    let mut known: std::collections::HashMap<String, usize> = people
        .iter()
        .enumerate()
        .map(|(at, pick)| (pick.user.clone(), at))
        .collect();
    // The box is in the list's scrolled content already.
    let (top, bottom) = (area.y, area.y + area.height);
    let touches = |at: f32, height: f32| at < bottom && at + height > top;
    let home = state.navigation == backcord_core::application::Navigation::DirectMessages;
    let mut at = 0.0;
    for row in &side.rows {
        let height = row.height();
        if let SideRow::Room(room) = row {
            if home
                && room.direct
                && touches(at + GAP, room.row_height())
                && !dms.contains(&room.id)
            {
                dms.push(room.id.clone());
            }
            let first = at + GAP + room.row_height() + room.lines_height() + GAP;
            // Only a channel the box reaches is gone through.
            if home || !touches(first, room.people.len() as f32 * PERSON) {
                at += height;
                continue;
            }
            let listed = crate::picks::listed(&state.voice, room);
            for (index, person) in listed.into_iter().enumerate() {
                if !touches(first + index as f32 * PERSON, PERSON) {
                    continue;
                }
                let pick = Picked {
                    place: room.id.clone(),
                    user: person.id.clone(),
                };
                // Picked already, where they are now.
                match known.get(&person.id) {
                    Some(&at) => people[at] = pick,
                    None => {
                        known.insert(person.id.clone(), people.len());
                        people.push(pick);
                    }
                }
            }
        }
        at += height;
    }
    if done {
        side.boxing = None;
    }
    if home {
        side.dm_picked = dms;
        return Task::none();
    }
    if state.picked[..] == people[..] {
        return Task::none();
    }
    app.client.dispatch(Action::PickThese(people));
    app.sync()
}

/// The sidebar's width, as its Discord look sets it.
pub const WIDTH: f32 = 304.0;
/// The least and the most its edge drags it to.
const LEAST: f32 = 180.0;
const MOST: f32 = 380.0;

/// The sidebar's width: as its edge was dragged, else [`WIDTH`].
pub fn width(layout: &crate::layout::Layout) -> f32 {
    layout
        .sidebar_width
        .map_or(WIDTH, |width| width.clamp(LEAST, MOST))
        // Whole pixels, so lines along its edge don't shimmer as it's dragged.
        .round()
}

/// `width` in steps that move an edge by whole pixels of the screen at
/// `scale` (4 px at 125%, 2 at 150%), so the thin lines along the panels'
/// edges stay as sharp while one is dragged instead of shimmering between
/// one pixel and two half-lit ones.
pub fn on_pixels(width: f32, scale: f32) -> f32 {
    let step = (1..=8)
        .find(|&step| {
            let pixels = step as f32 * scale;
            (pixels - pixels.round()).abs() < 0.01
        })
        .unwrap_or(1) as f32;
    (width / step).round() * step
}

/// `width` within what the sidebar may take: 180 to 380 px, and no more
/// than leaves the conversation 420 px.
fn room(app: &App, width: f32) -> f32 {
    let beside = app.window.width
        - crate::conversation::chat_right(app)
        - crate::free_layout::right_width(&app.layout);
    let most =
        app.window.width - crate::rail::shown(&app.layout) - crate::thread::CHAT_KEPT - beside;
    width.clamp(LEAST, most.clamp(LEAST, MOST))
}
/// Its header, the line under it included: the conversation's header
/// and its line, so the two lines run on as one across the window.
pub const HEADER: f32 = crate::header::HEIGHT + 1.0;
/// A channel's row, a DM's, a category's heading, someone in a voice
/// channel, and the gap after each row.
const ROW: f32 = 32.0;
const DM_ROW: f32 = 42.0;

/// A channel's row, as the lists' density is chosen (`access.rs`).
pub fn room_tall() -> f32 {
    ROW + crate::access::list_room()
}

/// A DM's row, as [`room_tall`].
fn dm_tall() -> f32 {
    DM_ROW + crate::access::list_room()
}

/// The Friends and Requests rows, taller than a channel's.
const NAV_ROW: f32 = 38.0;
/// A row's corners.
const ROW_RADIUS: f32 = 6.0;
const HEADING: f32 = 38.0;
/// A DM folder's heading.
const DM_FOLDER: f32 = 34.0;
/// How far a DM in a folder is set in.
const IN_FOLDER: f32 = 12.0;
/// A row's own small button: a voice channel's Open chat, a category's "+".
const CHAT_BUTTON: f32 = 24.0;
pub(crate) const PERSON: f32 = 30.0;
/// A voice channel's status line under its row.
const STATUS: f32 = 16.0;
const GAP: f32 = 2.0;
/// The space the list leaves after its last row.
const END: f32 = 12.0;
/// The list's inset from the sidebar's sides.
const INSET: f32 = 8.0;
/// The search field's id, and the list's.
pub const FILTER: &str = "sidebar-filter";
pub const LIST: &str = "sidebar-list";
/// How much taller the header is with the server's banner behind it, and
/// how far down the banner's shade reaches.
const BANNER: f32 = 81.0;
/// The room under the banner, before the list's first row, as Discord's.
const UNDER_BANNER: f32 = 13.0;
/// A busy voice channel's card beside its row: its width, how far from
/// the row, and the people it names before "and N more".
const VOICE_CARD_WIDTH: f32 = 232.0;
const VOICE_CARD_GAP: f32 = 8.0;
const VOICE_CARD_PEOPLE: usize = 8;

/// The header's button that invites people, and the icon in it.
const INVITE: f32 = 32.0;

/// What's done in the sidebar.
#[derive(Clone, Debug)]
pub enum Event {
    Scrolled(Viewport),
    /// The selection box over the list, in its unscrolled terms, and
    /// whether it was let go of.
    Boxed(Rectangle, bool),
    /// The pointer came onto a row or left it, by its key.
    Point(String, bool),
    /// Stream Peek: the pointer went over someone's LIVE in a voice
    /// channel (room, user), whose preview is asked for.
    Peek(String, String),
    /// The sidebar's edge was dragged this far from where it was pressed,
    /// let go, or double-clicked, which gives it its own width back.
    Resize(f32),
    Resized,
    ResetWidth,
    Select(String),
    /// A room in any place, such as a friend's voice channel from the DM
    /// home: goes to its place and shows it.
    Open(String),
    /// A voice channel: joins its call and shows it.
    Voice(String),
    /// A category's heading, by what it folds by.
    Toggle(String),
    Filter(String),
    Friends,
    Requests,
    Shop,
    /// Open the App Directory.
    Apps,
    /// Open every server's events.
    AllEvents,
    Browse,
    /// The server's name: its menu, below it.
    Header,
    /// A right click on the server's banner or name: its menu, there.
    HeaderAt(Point),
    /// The header's Invite people.
    Invite,
    /// A channel row's Create invite, by its room id.
    InviteTo(String),
    /// Fast Delete Channels' trash on a channel's row, by its room id.
    FastDelete(String),
    /// The events row: the server's scheduled events, under it.
    Events,
    /// The host's prompt: Start Event, or putting it away, by the event's
    /// id; and looking again whether it shows, now and then.
    PromptStart(String),
    DismissPrompt(String),
    PromptTick,
    /// Channels & Roles: the server's onboarding questions, to answer again.
    ChannelsRoles,
    /// Server Guide: the server's guide for new members.
    ServerGuide,
    /// Members: that page of the server's settings.
    Members,
    /// The Boost Goal bar: the server's Server Boosts page.
    Boosts,
    /// A right click on a row, by its room id, where the pointer is.
    Menu(String, Point),
    /// Wave, in an empty DM, by its person.
    Wave(String),
    /// An Activity's Join under a voice channel, by its room id: the
    /// channel opens in Discord, in the browser, where the Activity runs.
    JoinActivity(String),
    /// An Activity's invite button under a voice channel, by its room id
    /// and the Activity's application id: its invite dialog.
    InviteToActivity(String, String),
    /// A voice channel's status line, by its room id, where this account
    /// may set it: the dialog that sets it.
    SetStatus(String),
    /// Enter on the row with the keys of someone in a voice channel: a click
    /// there, as their card opens where it's pressed.
    PressKeyed,
    /// A DM's close button, by its room id.
    CloseDm(String),
    /// A voice channel's chat, without joining its call.
    OpenChat(String),
    /// The voice channel open shows its chat (true) or its call.
    VoiceChat(bool),
    /// A category's "+": a channel made in it.
    CreateIn(String),
    /// A DM folder's heading, by its id: it folds or opens.
    ToggleFolder(String),
    /// The name typed for the DM folder being renamed, and Enter.
    FolderName(String),
    FolderRenamed,
    /// Escape in its field, which leaves the name as it was.
    FolderNameLeft,
}

/// Collapse All Categories, from a category's menu: every category of the
/// server the category is in folds, as Discord's does.
pub fn collapse_all(app: &mut App, category: &str) {
    let Some(server) = app
        .client
        .state()
        .servers
        .iter()
        .find(|server| category.starts_with(&format!("{}:", server.id)))
        .map(|server| server.id.clone())
    else {
        return;
    };
    let all: std::collections::BTreeSet<String> = app
        .client
        .app
        .categories(&server)
        .into_iter()
        .map(|listed| listed.id)
        .collect();
    if all.is_empty() {
        return;
    }
    app.lists_shown = None;
    app.layout.collapsed.entry(server).or_default().extend(all);
    crate::layout::store(app.client.root(), "collapsed", &app.layout.collapsed);
}

/// What's done in the sidebar.
pub fn update(app: &mut App, event: Event) -> Task<Message> {
    // Going somewhere ends the naming of a folder or a category.
    if matches!(
        event,
        Event::Select(_)
            | Event::Open(_)
            | Event::Friends
            | Event::Requests
            | Event::Shop
            | Event::Apps
            | Event::AllEvents
    ) {
        folders::keep_name(app);
    }
    if let Some(task) = favorites::update(app, &event) {
        return task;
    }
    if let Some(task) = folders::update(app, &event) {
        return task;
    }
    match event {
        Event::Boxed(area, done) => return boxed(app, area, done),
        Event::Scrolled(viewport) => {
            let was = app.sidebar.scroll.height;
            app.sidebar.scroll = Scroll::of(viewport);
            // Another size may show more elsewhere too.
            if (app.sidebar.scroll.height - was).abs() > 1.0 {
                return app.ask();
            }
            return app.ask_scrolled(crate::sync::Scrolled::Sidebar);
        }
        Event::Resize(by) => {
            let from = *app.sidebar.drag.get_or_insert(width(&app.layout));
            let wanted = room(app, from + by);
            app.layout.sidebar_width = Some(on_pixels(wanted, app.device_scale()));
            return Task::none();
        }
        Event::Resized => {
            app.sidebar.drag = None;
            crate::layout::store(app.client.root(), "sidebar_width", width(&app.layout));
            return app.ask();
        }
        Event::ResetWidth => {
            app.sidebar.drag = None;
            app.layout.sidebar_width = None;
            crate::layout::store(app.client.root(), "sidebar_width", None::<f32>);
            return app.ask();
        }
        Event::Peek(room, user) => {
            // Asked again once a minute at most.
            let due = app
                .call
                .previews_asked
                .get(&user)
                .is_none_or(|at| at.elapsed() >= std::time::Duration::from_secs(60));
            if due {
                app.call
                    .previews_asked
                    .insert(user.clone(), std::time::Instant::now());
                app.client
                    .dispatch(backcord_core::application::Action::StreamPreview { room, user });
            }
            return Task::none();
        }
        Event::Point(id, entered) => {
            if !entered {
                app.sidebar.voice_card_off = false;
            }
            // Channel Preview reads the channel's kept messages.
            let preview = if entered {
                crate::channel_extras::pointed(app, &id)
            } else {
                Task::none()
            };
            crate::app::point(&mut app.pointed.side, id, entered);
            let peek = crate::ways_around::follow(app);
            // What only a DM pointed at shows comes now.
            return Task::batch([app.ask(), preview, peek]);
        }
        Event::Select(id) => {
            // Pop Out Chat: Ctrl+Shift opens it in a window of its own.
            if crate::chatwin::click_opens(app) {
                return crate::chatwin::open(app, &id);
            }
            // With Ctrl, a DM is picked rather than opened.
            if folders::click(app, &id) {
                return Task::none();
            }
            app.client.dispatch(Action::SelectRoom(id));
        }
        Event::Open(id) => app.client.dispatch(Action::Open(id)),
        // The core's `SelectRoom` joins a voice channel's call first, and
        // shows it once in it.
        Event::Voice(id) => {
            app.sidebar.voice_card_off = true;
            // Voice Double Click: a call not yet joined waits for the
            // second click.
            if app.layout.prefs.voice_double_click.unwrap_or(false)
                && app.client.state().voice.room.as_deref() != Some(id.as_str())
                && !double_clicked(&mut app.sidebar.voice_click, &id, std::time::Instant::now())
            {
                return Task::none();
            }
            app.client.dispatch(Action::SelectRoom(id));
        }
        Event::Toggle(fold) => {
            app.lists_shown = None;
            let Navigation::Server(server) = app.client.state().navigation.clone() else {
                return Task::none();
            };
            let collapsed = app.layout.collapsed.entry(server.clone()).or_default();
            if !collapsed.remove(&fold) {
                collapsed.insert(fold);
            }
            if collapsed.is_empty() {
                app.layout.collapsed.remove(&server);
            }
            crate::layout::store(app.client.root(), "collapsed", &app.layout.collapsed);
        }
        Event::Filter(filter) => {
            app.lists_shown = None;
            app.sidebar.filter = filter;
        }
        Event::Friends => app.client.dispatch(Action::OpenDmScreen(DmScreen::Friends)),
        Event::Requests => app
            .client
            .dispatch(Action::OpenDmScreen(DmScreen::Requests)),
        Event::Shop => app.client.dispatch(Action::OpenDmScreen(DmScreen::Shop)),
        Event::Apps => app.client.dispatch(Action::OpenDmScreen(DmScreen::Apps)),
        Event::AllEvents => app.client.dispatch(Action::OpenDmScreen(DmScreen::Events)),
        Event::Browse => {
            // From Channels & Roles' dialog, which gives way to it.
            if app.client.state().membership.is_some() {
                app.client.dispatch(Action::CloseMembership);
            }
            app.client.dispatch(Action::BrowseChannels);
        }
        Event::Members => {
            if let Some(server) = app.sidebar.header.server.clone() {
                app.client.dispatch(Action::OpenServerSettings(server));
                app.client.dispatch(Action::ServerSettingsSection(
                    backcord_core::chat::SettingsSection::Members,
                ));
            }
        }
        Event::Boosts => app.client.dispatch(Action::OpenBoosts),
        Event::Header => {
            let Some(server) = app.sidebar.header.server.clone() else {
                return Task::none();
            };
            if app.win.menu.as_ref().is_some_and(|menu| menu.header) {
                app.win.menu = None;
                return Task::none();
            }
            let at = Point::new(
                crate::free_layout::sidebar_x(&app.layout, app.window.width) + INSET,
                HEADER - 4.0,
            );
            return crate::place_menus::open_place_menu(app, &server, at, true);
        }
        Event::HeaderAt(at) => {
            let Some(server) = app.sidebar.header.server.clone() else {
                return Task::none();
            };
            return crate::place_menus::open_place_menu(app, &server, at, true);
        }
        Event::FastDelete(room) => {
            if crate::mod_tools::fast_delete(&app.layout.prefs, &app.client.app, &room) {
                app.client.dispatch(Action::AskChannel(
                    backcord_core::application::ChannelAsk::Delete(room),
                ));
            }
            return Task::batch([
                app.sync(),
                iced::widget::operation::focus(crate::app::NOBODY),
            ]);
        }
        Event::Invite | Event::InviteTo(_) => {
            // A channel's invite is to that channel, the header's to the
            // open one or the server's first it may invite to.
            let place = match event {
                Event::InviteTo(room) => room,
                _ => match app.sidebar.header.server.clone() {
                    Some(server) => server,
                    None => return Task::none(),
                },
            };
            app.client.dispatch(Action::OpenInvite(place));
            return Task::batch([
                app.sync(),
                iced::widget::operation::focus(crate::app::NOBODY),
            ]);
        }
        Event::ChannelsRoles => {
            if let Some(server) = app.sidebar.header.server.clone() {
                app.client.dispatch(Action::OpenMembership(server));
            }
        }
        Event::PromptStart(event) => {
            if let Some(server) = app.sidebar.header.server.clone() {
                app.client.dispatch(Action::Events(
                    backcord_core::application::EventsAction::StartFromPrompt { server, event },
                ));
            }
        }
        Event::DismissPrompt(event) => {
            app.client.dispatch(Action::Events(
                backcord_core::application::EventsAction::DismissPrompt(event),
            ));
            app.make_lists();
        }
        Event::PromptTick => app.make_lists(),
        Event::ServerGuide => {
            if let Some(server) = app.sidebar.header.server.clone() {
                app.client.dispatch(Action::OpenServerGuide(server));
            }
        }
        Event::Events => {
            let Some(server) = app.sidebar.header.server.clone() else {
                return Task::none();
            };
            app.client.dispatch(Action::Events(
                backcord_core::application::EventsAction::Open(server),
            ));
        }
        Event::Menu(id, at) => {
            app.sidebar.voice_card_off = true;
            if id == crate::quiet_chats::FOLDER {
                return crate::place_tools::open(
                    app,
                    crate::settings::place_tools_page::PlaceTools::QuietChats,
                );
            }
            if let Some(task) = folders::open_if_picked(app, &id, at) {
                return task;
            }
            return crate::place_menus::open_place_menu(app, &id, at, false);
        }
        // A group's x leaves it, asking first, as Discord's does.
        Event::CloseDm(room) => {
            let leave = app
                .client
                .state()
                .menu_choices(&room)
                .contains(&MenuChoice::LeaveGroup);
            app.client.dispatch(if leave {
                Action::AskLeaveGroup(room)
            } else {
                Action::CloseDm(room)
            });
        }
        Event::Wave(user) => app.client.dispatch(Action::MessageFromProfile {
            user,
            text: "\u{1F44B}".to_owned(),
        }),
        Event::OpenChat(room) => app.client.dispatch(Action::OpenChat(room)),
        Event::JoinActivity(room) => return crate::call::activities::join(app, room),
        Event::InviteToActivity(room, application) => {
            app.client
                .dispatch(Action::InviteToActivity { room, application });
        }
        Event::SetStatus(room) => app.client.dispatch(Action::AskChannel(
            backcord_core::application::ChannelAsk::Status(room),
        )),
        Event::PressKeyed => return crate::app::focus::follow(),
        Event::VoiceChat(chat) => {
            app.client.dispatch(Action::ShowVoiceChat(chat));
            // The stage is narrower or wider by the chat beside it.
            crate::call::stage::place_videos(app);
        }
        Event::CreateIn(category) => {
            return crate::place_menus::choose_place(app, category, MenuChoice::CreateChannel);
        }
        Event::ToggleFolder(_)
        | Event::FolderName(_)
        | Event::FolderRenamed
        | Event::FolderNameLeft => {}
    }
    app.sync()
}

impl<'a> View<'a> {
    /// Where someone on their way to another voice channel will be.
    fn flight_ends(self, flight: &unfold::Flight) -> Option<f32> {
        let mut top = 0.0;
        for row in &self.s.rows {
            if let SideRow::Room(room) = row
                && room.id == flight.room
            {
                // Out of view its people aren't built: where they're listed.
                let place = self.s.unfold.place_in(&room.id, &flight.person.id);
                let place = place.or_else(|| {
                    let mut people = room.people.iter();
                    let at = people.position(|person| person.id == flight.person.id)?;
                    Some(at as f32 * PERSON)
                })?;
                return Some(top + room.people_offset() + place);
            }
            top += row.height();
        }
        None
    }

    pub fn sidebar_view(self) -> Element<'a, Message> {
        // Messenger Skin's buddy list, in place of the DMs (`messenger_skin.rs`).
        if let Some(buddies) = crate::messenger_skin::buddy_list(self.cx) {
            return buddies;
        }
        let theme = self.cx.look.theme;
        let total = self.s.total();
        let viewport = self.s.viewport();
        let mut rows = Rows::new(total);
        let mut top = 0.0;
        let moves = self.s.unfold.playing();
        let drifts = dm_motion::drifts(&self.cx.state.navigation) || self.s.own.is_some();
        if drifts {
            rows = self.dm_rows(rows);
        }
        let listed = if drifts { &[][..] } else { &self.s.rows[..] };
        for (index, row) in listed.iter().enumerate() {
            let height = row.height();
            let at = top;
            top += height;
            let glide = moves
                .and_then(|moves| moves.glide(key(&row.key())))
                .unwrap_or_default();
            if !unfold::near(viewport, glide.reach(at, height)) {
                continue;
            }
            let place = self.s.places.of_row.get(index).copied().flatten();
            let face = self.side_row(row, place);
            if moves.is_some() {
                rows.push_gliding(key(&row.key()), at, height, glide, face);
            } else {
                rows.push(key(&row.key()), at, height, face);
            }
        }
        // Those a fold hides, on their way out.
        if let Some(moves) = moves {
            for (row, at, glide) in &moves.leaving {
                let face = self.side_row(row, None);
                rows.push_gliding(key(&row.key()), *at, row.height(), *glide, face);
            }
            // Those who went to another voice channel, over all of them.
            for flight in &moves.flights {
                let Some(to) = self.flight_ends(flight) else {
                    continue;
                };
                let face = container(self.voice_person(&flight.room, &flight.person, None))
                    .padding(Padding::ZERO.left(32.0));
                let id = key(&format!("flight:{}", flight.person.id));
                rows.push_gliding(id, to, PERSON, flight.glide(to), face);
            }
            rows = rows.since(moves.start).lasting(moves.lasts);
        }
        let list = scroll_view(rows)
            .id(LIST)
            .on_scroll(|viewport| Message::Side(Event::Scrolled(viewport)))
            .height(Length::Fill);
        // A report builds the view again only when it matters; a server's
        // banner fades with each of the list's first pixels.
        let fading = if self.s.header.banner.is_some() {
            BANNER
        } else {
            0.0
        };
        let list = crate::widgets::Settle::with(
            list,
            |message| match message {
                Message::Side(Event::Scrolled(viewport)) => Some(viewport),
                _ => None,
            },
            |message| match message {
                Message::Side(Event::Point(id, entered)) => Some(crate::widgets::Pointed {
                    of: key(id),
                    entered: *entered,
                }),
                _ => None,
            },
            fading,
        );
        // A DM carried to the list's ends scrolls it, or a channel put in
        // an order of one's own.
        let carried = self.s.dm_moving.is_some() || self.s.own_held();
        let list = backcord_iced_kit::widgets::marquee::edge_scroll(list, carried);
        // A box dragged with Ctrl held, from anywhere on the list, picks
        // the DMs and the people in voice it touches, as Ctrl and a click
        // does; without Ctrl a press drags people, DMs and channels.
        let control = self.cx.modifiers.control();
        let list =
            backcord_iced_kit::widgets::marquee::Marquee::new(list, theme.accent, |area, done| {
                Message::Side(Event::Boxed(area, done))
            })
            .enabled(control)
            .forced(control)
            // Someone picked drags with Ctrl held too.
            .yielding(true);
        // What's dragged follows the pointer, faint, over the list;
        // someone dragged from a voice channel, below it. Always a stack,
        // the list its first layer, so the list keeps where it's scrolled
        // as a drag starts and ends.
        let mut list = stack![list];
        if let Some((ghost, y)) = self.moving_view() {
            list = list.push(controls::placed(ghost, 40.0, y));
        }
        if let Some((ghost, y)) = self.arranged_view() {
            list = list.push(controls::placed(
                container(ghost).padding([0.0, INSET]),
                0.0,
                y.clamp(0.0, (viewport.height - room_tall()).max(0.0)),
            ));
        }
        // Under the line of an order being made, always in the same place, so
        // the list keeps where it's scrolled.
        let list = column![self.own_line(), list];
        let ground = theme.sidebar;
        // The Terminal theme: the tree alone, in a box named for the app,
        // as endcord's.
        if crate::terminal::on(theme) {
            // Settings at the box's foot, as the account's card it hides
            // had them.
            let settings = iced::widget::mouse_area(
                iced::widget::row![
                    self.cx.look.icon_button(
                        crate::pictures::Icon::Settings,
                        backcord_iced_kit::i18n::tr("Settings"),
                        Message::Settings(crate::settings::Event::Reopen),
                    ),
                    crate::terminal::words(
                        backcord_iced_kit::i18n::tr("Settings"),
                        14.0,
                        theme.secondary
                    ),
                ]
                .spacing(4)
                .align_y(iced::Alignment::Center),
            )
            .interaction(iced::mouse::Interaction::Pointer)
            .on_press(Message::Settings(crate::settings::Event::Reopen));
            // The call's controls (mute, deafen, leave) where the account's
            // card would have had them, while there's a call.
            let mut body = column![container(list).height(Length::Fill)];
            if let Some(dock) = crate::call::dock::view(crate::pictures::lit(self.cx)) {
                body = body.push(
                    container(dock)
                        .padding(iced::Padding::ZERO.top(4.0))
                        .clip(true),
                );
            }
            let body = body.push(container(settings).padding(iced::Padding::ZERO.top(4.0)));
            return container(crate::terminal::frame(
                crate::terminal::title("backcord", theme.text),
                body.into(),
                ground,
                true,
            ))
            .width(width(self.cx.layout))
            .height(Length::Fill)
            .style(move |_| crate::style::fill(ground))
            .into();
        }
        // The banner behind the header and the list's top, which scrolls
        // over it as it fades.
        let face = column![self.side_header_view(), list];
        let banner = self.banner_back().filter(|_| self.s.own.is_none());
        let face: Element<'a, Message> = match banner {
            Some(banner) => stack![
                column![banner, iced::widget::Space::new().height(Length::Fill)],
                face
            ]
            .into(),
            None => face.into(),
        };
        container(face)
            .width(width(self.cx.layout))
            .height(Length::Fill)
            .clip(true)
            .style(move |_| rounded(ground, corners([12.0, 0.0, 0.0, 0.0])))
            .into()
    }
}

/// Voice Double Click: whether this click on the voice channel `id` is the
/// second of a double click; a first one is kept in `last` for the next.
pub(crate) fn double_clicked(
    last: &mut Option<(String, std::time::Instant)>,
    id: &str,
    now: std::time::Instant,
) -> bool {
    const BETWEEN: std::time::Duration = std::time::Duration::from_millis(500);
    match last.take() {
        Some((room, at)) if room == id && now.duration_since(at) <= BETWEEN => true,
        _ => {
            *last = Some((id.to_owned(), now));
            false
        }
    }
}

#[cfg(test)]
mod voice_double_click_tests {
    use super::double_clicked;
    use std::time::{Duration, Instant};

    #[test]
    fn a_voice_channel_joins_on_the_second_click_only() {
        let start = Instant::now();
        let mut last = None;
        assert!(!double_clicked(&mut last, "lounge", start));
        assert!(double_clicked(
            &mut last,
            "lounge",
            start + Duration::from_millis(200)
        ));
        assert!(!double_clicked(
            &mut last,
            "lounge",
            start + Duration::from_secs(1)
        ));
        assert!(!double_clicked(
            &mut last,
            "other",
            start + Duration::from_millis(1100)
        ));
        assert!(
            !double_clicked(&mut last, "lounge", start + Duration::from_secs(3)),
            "too slow"
        );
    }
}
