//! The server rail down the window's left, with its Discord look: the DM
//! home (the app's logo), a line, the DMs with unread messages, then each
//! server and folder, then the tile that adds a server. Each
//! tile has its pill at the rail's edge (tall while open, half under the
//! pointer, a dot while unread), its mentions in a red badge, a speaker
//! when people are in its voice channels (green while this account is in
//! a call there), and its name in a tooltip to the right, with who is in
//! which voice channel beneath.

use crate::widgets::scroll_view;
use std::borrow::Cow;
use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

use backcord_core::{
    application::{Action, AppState, FAVORITES, Navigation, network_id},
    chat::{ChatRoom, ChatServer, MarkKind, VoicePerson},
    discord,
};
use iced::{
    Alignment, Color, Element, Length, Padding, Task,
    widget::{
        Space, column, container, mouse_area, row, scrollable::Viewport, stack, text, tooltip,
    },
};

use crate::{
    app::{App, Message, key},
    controls::{self, RAIL_COUNT, bar, count_badge, count_pill},
    fonts::{BOLD, MEDIUM},
    pictures::{Icon, initials},
    style::{corners, hex, rounded, scrollbar},
    sync::MARGIN,
    sync::Scroll,
    widgets::{Pic, RightPress, Rows},
};

/// The server rail: its DM home, its rows and its viewport.
pub struct Rail {
    pub home: Home,
    pub items: Vec<RailItem>,
    pub scroll: crate::sync::Scroll,
    /// A server or folder held down, which a move drags.
    pub drag: Option<Drag>,
    /// The servers picked together, with Ctrl and a click or a box, which
    /// one menu acts on.
    pub picked: Vec<String>,
    /// While a box is dragged over the rail, the servers picked before it.
    pub boxing: Option<Vec<String>>,
}

/// A server or folder held down on the rail: by its id, where the pointer
/// first moved and where it is now, down the rail's rows, and whether it
/// moved far enough to be dragged rather than clicked.
#[derive(Clone, Debug)]
pub struct Drag {
    pub id: String,
    /// The middle of what's held, down the rail's rows.
    start: f32,
    /// Where the pointer was first seen and is now, in the window.
    from: Option<f32>,
    at: f32,
    moved: bool,
}

impl Drag {
    /// Where what's held is now, down the rail's rows.
    fn y(&self) -> f32 {
        self.start + self.from.map_or(0.0, |from| self.at - from)
    }
}

/// While something is held on the rail, where the pointer goes and where
/// it's let go, in the window: the rail's own widgets see neither once the
/// pointer leaves the tile pressed.
pub fn drag_subscription() -> iced::Subscription<Message> {
    iced::event::listen_with(|event, _, _| match event {
        iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
            Some(Message::Rail(Event::DragTo(position)))
        }
        iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)) => {
            Some(Message::Rail(Event::Release))
        }
        // Let go outside the window, or the window left: nothing is held.
        iced::Event::Window(iced::window::Event::Unfocused)
        | iced::Event::Mouse(iced::mouse::Event::CursorLeft) => Some(Message::Rail(Event::Leave)),
        _ => None,
    })
}

/// While anything is picked (people, DMs, messages, servers), a left click
/// let go where nothing took it, without Ctrl, picks none.
pub fn elsewhere_subscription() -> iced::Subscription<Message> {
    iced::event::listen_with(|event, status, _| match event {
        iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left))
            if status == iced::event::Status::Ignored =>
        {
            Some(Message::Rail(Event::Elsewhere))
        }
        _ => None,
    })
}

/// Whether anything is picked anywhere.
pub fn anything_picked(app: &App) -> bool {
    !app.rail.picked.is_empty()
        || !app.sidebar.dm_picked.is_empty()
        || !app.timeline.picked.is_empty()
        || !app.client.state().picked.is_empty()
}

/// Every pick, everywhere, let go.
fn unpick(app: &mut App) -> Task<Message> {
    app.rail.picked.clear();
    app.sidebar.dm_picked.clear();
    app.timeline.picked.clear();
    if app.client.state().picked.is_empty() {
        return Task::none();
    }
    app.client.dispatch(Action::ClearPicks);
    app.sync()
}

/// The servers a box over the rail touches, with those picked before it.
fn boxed(app: &mut App, area: iced::Rectangle, done: bool) -> Task<Message> {
    let control = app.modifiers.control();
    let rail = &mut app.rail;
    let picked = rail.picked.clone();
    let mut now = rail
        .boxing
        .get_or_insert_with(|| if control { picked } else { Vec::new() })
        .clone();
    // The box is among the rail's rows, however far it's scrolled.
    let (top, bottom) = (area.y, area.y + area.height);
    let mut at = 0.0;
    for (index, item) in rail.items.iter().enumerate() {
        let height = item.height(index);
        let face = height - GAP;
        if matches!(item.kind, Kind::Server | Kind::Nested { .. })
            && at < bottom
            && at + face > top
            && !now.contains(&item.id)
        {
            now.push(item.id.clone());
        }
        at += height;
    }
    if done {
        rail.boxing = None;
    }
    rail.picked = now;
    Task::none()
}

/// The menu of the servers picked together, at `at`.
fn open_picked_menu(app: &mut App, at: iced::Point) -> Task<Message> {
    use crate::menus::{Menu, MenuAct, MenuRow};
    use backcord_core::application::MenuChoice;
    let count = app.rail.picked.len();
    let mut rows = vec![MenuRow {
        disabled: true,
        ..MenuRow::plain(
            MenuAct::RailPicked(MenuChoice::CopyId),
            backcord_iced_kit::i18n::t(format!("{count} servers picked")),
        )
    }];
    rows.extend(
        [
            MenuChoice::MarkRead,
            MenuChoice::MuteServer,
            MenuChoice::UnmuteServer,
        ]
        .into_iter()
        .enumerate()
        .map(|(index, choice)| MenuRow {
            icon: Some(crate::place_menus::icon(choice)),
            separated: index == 0,
            ..MenuRow::plain(
                MenuAct::RailPicked(choice),
                crate::place_menus::label(choice),
            )
        }),
    );
    app.win.menu = Some(Menu::new(at, rows).width(crate::menus::FIELD_WIDTH));
    iced::widget::operation::focus(crate::app::NOBODY)
}

/// A row of the picked servers' menu: it acts on each, then the picking
/// ends.
pub fn choose_picked(
    app: &mut App,
    choice: backcord_core::application::MenuChoice,
) -> Task<Message> {
    use backcord_core::{
        application::MenuChoice,
        chat::{Muting, NotificationChange},
    };
    let picked = std::mem::take(&mut app.rail.picked);
    let mute = |muting| {
        move |place: String| Action::ChangeNotifications {
            place,
            change: NotificationChange::Mute(muting),
        }
    };
    let actions: Vec<Action> = match choice {
        MenuChoice::MarkRead => picked.into_iter().map(Action::MarkRead).collect(),
        MenuChoice::MuteServer => picked.into_iter().map(mute(Muting::Always)).collect(),
        MenuChoice::UnmuteServer => picked.into_iter().map(mute(Muting::Off)).collect(),
        _ => Vec::new(),
    };
    for action in actions {
        app.client.dispatch(action);
    }
    app.sync()
}

/// How far the pointer moves before a press drags.
const DRAG_START: f32 = 6.0;

/// The rail, down the window's left edge.
pub fn view<'a>(rail: &'a Rail, cx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    View { s: rail, cx }.rail_view()
}

/// The rail's view: its rows and the view context.
#[derive(Clone, Copy)]
struct View<'a> {
    s: &'a Rail,
    cx: crate::ctx::Ctx<'a>,
}

impl Rail {
    pub fn new(height: f32) -> Self {
        Self {
            home: Home::default(),
            items: Vec::new(),
            scroll: crate::sync::Scroll::new(height),
            drag: None,
            picked: Vec::new(),
            boxing: None,
        }
    }
}

pub const WIDTH: f32 = 72.0;

/// The rail's width as shown: none in Focus Mode, which hides it.
pub fn shown(layout: &crate::layout::Layout) -> f32 {
    if layout.focus_view {
        0.0
    } else {
        WIDTH + crate::mp3::labels_width(&layout.prefs)
    }
}
/// A server's tile, a folder's, and the gap after each, as Discord's.
pub const TILE: f32 = 40.0;
pub const FOLDER: f32 = 48.0;
pub const GAP: f32 = 8.0;
/// A tile's corners: a server's, and a folder's.
const RADIUS: f32 = 12.0;
/// The add-a-server tile's id, and the disc and plus drawn on it.
const ADD: &str = "+";
const EXPLORE: &str = "explore";
const QUESTS: &str = "quests";
const ADD_DISC: f32 = 18.0;
const ADD_PLUS: u32 = 14;
const FOLDER_RADIUS: f32 = 16.0;

/// A server icon's or folder's corner `radius` as Appearance's roundness of
/// avatars and icons draws it: as Discord's at 100, square at 0. The
/// renderers scale it again by the corner roundness, as every corner.
pub(crate) fn icon_radius(radius: f32) -> f32 {
    radius * backcord_iced_kit::renderer::rounds() as f32 / 100.0
}
/// Room left above each tile for the call speaker, which stands 3 px above
/// it, and below it for the badge, 4 px past it.
const ABOVE: f32 = 3.0;
/// The same, for Server Labels' names beside the tiles (`mp3.rs`).
pub(crate) const LABEL_TOP: f32 = ABOVE;
const BELOW: f32 = 4.0;
/// Discord's colour for a folder that wasn't given one.
const FOLDER_COLOR: u32 = 0x5865f2;
/// The pill at the rail's edge: open, pointed at, unread.
const PILL_OPEN: f32 = 40.0;
const PILL_POINTED: f32 = 20.0;
const PILL_UNREAD: f32 = 8.0;
/// A server's tooltip lists this many busy voice channels at most, each
/// with this many faces, and counts the rest.
pub(crate) const CARD_ROOMS: usize = 4;
pub(crate) const CARD_FACES: usize = 6;
const CARD_WIDTH: f32 = 220.0;

/// What's done on the rail.
#[derive(Clone, Debug)]
pub enum Event {
    Scrolled(Viewport),
    /// The pointer came onto a tile or left it, by its id ("" for the home,
    /// "+" for the add-a-server tile).
    Point(String, bool),
    Home,
    /// The Favorites' star.
    Favorites,
    Server(String),
    Folder(String),
    /// An unread DM on the rail opens.
    Dm(String),
    Join,
    Explore,
    Quests,
    /// A right click on a server, a folder or an unread DM: its menu, where
    /// the pointer was pressed.
    Menu(String, iced::Point),
    /// A server or folder pressed: a click once let go, or a drag.
    Press(String),
    /// The pointer moved while one is held, down the rail's rows.
    DragTo(iced::Point),
    /// Let go: a click where it didn't move, else a drop.
    Release,
    /// The pointer left the rail while one was held, or the window lost
    /// its focus.
    Leave,
    /// A box dragged over the rail's rows, in the list's terms, and
    /// whether it was let go.
    Boxed(iced::Rectangle, bool),
    /// A click let go somewhere nothing took it: whatever is picked, here
    /// or elsewhere, stops being picked.
    Elsewhere,
}

/// Where a server or folder dragged to `y`, down the rail's rows, would
/// drop.
struct Drop {
    /// The server or folder it goes before; none after the last.
    before: Option<String>,
    /// The server or folder it's dropped onto, to go into a folder with.
    into: Option<String>,
    /// Down the rows, the gap it goes into, or the top and height of the
    /// tile it's dropped onto.
    line: f32,
    tile: (f32, f32),
}

/// Where `moved` dragged to `y` drops: onto the middle of another server
/// or a folder, a server goes into a folder with it, as on Discord;
/// otherwise before the row whose top half it's in.
/// What BACKCORD places itself (`placed`: pinned servers, hidden ones
/// and their folder) takes no drop.
fn drop_target(items: &[RailItem], moved: &str, y: f32, placed: &dyn Fn(&str) -> bool) -> Drop {
    let folder = items
        .iter()
        .any(|item| item.id == moved && matches!(item.kind, Kind::Folder { .. }));
    let mut top = 0.0;
    for (index, item) in items.iter().enumerate() {
        let height = item.height(index);
        let movable = matches!(
            item.kind,
            Kind::Server | Kind::Folder { .. } | Kind::Nested { .. }
        ) && !placed(&item.id);
        let joins = !folder && item.id != moved && movable;
        let face = height - GAP;
        if joins && y >= top + face * 0.25 && y < top + face * 0.75 {
            return Drop {
                before: None,
                into: Some(item.id.clone()),
                line: 0.0,
                tile: (top, face),
            };
        }
        if movable && y < top + height / 2.0 {
            return Drop {
                before: Some(item.id.clone()),
                into: None,
                line: top - GAP / 2.0,
                tile: (0.0, 0.0),
            };
        }
        top += height;
    }
    Drop {
        before: None,
        into: None,
        line: top - GAP / 2.0,
        tile: (0.0, 0.0),
    }
}

/// The DM home's marks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Home {
    pub selected: bool,
    pub unread: bool,
    /// DM mentions and incoming friend requests.
    pub badge: String,
}

/// What a row of the rail is.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Server,
    /// An unread DM, above the servers.
    Dm,
    /// The line between the unread DMs and the servers.
    Divider,
    /// A folder, open or closed (with its first four servers' initials and
    /// icons), in its colour.
    Folder {
        open: bool,
        tint: u32,
        preview: Vec<(String, Option<String>)>,
    },
    /// A server in an open folder, and whether it's the folder's last.
    Nested {
        tint: u32,
        last: bool,
    },
    /// Discord's "Add a server" tile, under the DMs, above the servers.
    Add,
    /// Explore servers, under Quests.
    Explore,
    /// Discord's Quests, right under Add a server.
    Quests,
    /// The Favorites, first of the servers, as Discord's Favorites server.
    Favorites,
}

/// One row of the rail.
#[derive(Clone, Debug, PartialEq)]
pub struct RailItem {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    pub kind: Kind,
    pub selected: bool,
    pub unread: bool,
    /// Mentions, as the badge shows them ("3", "99+"); empty for none.
    pub badge: String,
    /// This account is in a call in one of its voice channels, which
    /// turns its speaker green.
    pub call: bool,
    /// The speaker at its top right, if it shows one.
    pub media: Option<Media>,
    /// Its voice channels with people in them, which its tooltip lists
    /// under the pointer.
    pub busy: Busy,
    /// Out of reach in a Discord outage, shown faded.
    pub unavailable: bool,
}

/// A server's voice channels with people in them, in its channel list's
/// order: the core's rooms, shared.
#[derive(Clone, Default, PartialEq)]
pub struct Busy(pub Vec<Arc<ChatRoom>>);

impl std::fmt::Debug for Busy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list()
            .entries(self.0.iter().map(|room| &room.id))
            .finish()
    }
}

/// What a server's speaker shows, as Discord's server list picks it:
/// someone sharing their screen over someone on camera over anyone in
/// voice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Media {
    Voice,
    Video,
    Screen,
}

/// A server's marks from its channels: whether any is unread, its
/// mentions, its speaker and its busy voice channels.
#[derive(Default)]
struct ServerMarks {
    unread: bool,
    mentions: u64,
    media: Option<Media>,
    busy: Busy,
}

impl RailItem {
    fn server(server: &ChatServer, selected: bool, marks: ServerMarks) -> Self {
        Self {
            id: server.id.clone(),
            name: server.name.clone(),
            icon: server.icon.clone(),
            kind: Kind::Server,
            selected,
            unread: marks.unread,
            badge: count_badge(marks.mentions),
            call: false,
            media: marks.media,
            busy: marks.busy,
            unavailable: server.unavailable,
        }
    }

    /// The row's height, its gap included.
    pub fn height(&self, index: usize) -> f32 {
        match &self.kind {
            Kind::Divider if index == 0 => 0.0,
            Kind::Divider => 1.0 + GAP,
            Kind::Folder { open: true, .. } => FOLDER + 4.0,
            Kind::Folder { open: false, .. } => FOLDER + GAP,
            Kind::Nested { last, .. } => TILE + if *last { 4.0 } else { 0.0 } + GAP,
            Kind::Server
            | Kind::Dm
            | Kind::Add
            | Kind::Quests
            | Kind::Explore
            | Kind::Favorites => TILE + GAP,
        }
    }
}

/// What the DM home's own picture was made from, bumped as it changes.
static HOME_ICON: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// The DM home's own picture changed: it's made again from its file.
pub(crate) fn forget_home_icon() {
    HOME_ICON.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// The DM home's face: Appearance's own picture when one is chosen and
/// reads, cut square at its middle and fitted to `side`, or the theme's.
pub(crate) fn home_face(
    prefs: &crate::layout::Prefs,
    theme: &str,
    side: u32,
) -> Option<iced::advanced::image::Handle> {
    use std::{cell::RefCell, collections::HashMap};
    type Made = HashMap<(String, u32, u32), Option<iced::advanced::image::Handle>>;
    thread_local! {
        static MADE: RefCell<Made> = RefCell::default();
    }
    let Some(file) = prefs.home_icon.as_deref() else {
        return theme_logo(theme, side);
    };
    let generation = HOME_ICON.load(std::sync::atomic::Ordering::Relaxed);
    let made = MADE.with(|made| {
        let mut made = made.borrow_mut();
        made.retain(|(_, _, at), _| *at == generation);
        made.entry((file.to_owned(), side, generation))
            .or_insert_with(|| square_picture(file, side))
            .clone()
    });
    made.or_else(|| theme_logo(theme, side))
}

/// The picture at `file`, cut square at its middle and `side` pixels.
fn square_picture(file: &str, side: u32) -> Option<iced::advanced::image::Handle> {
    let picture = image::open(file).ok()?.to_rgba8();
    let (width, height) = picture.dimensions();
    let cut = width.min(height);
    let square =
        image::imageops::crop_imm(&picture, (width - cut) / 2, (height - cut) / 2, cut, cut)
            .to_image();
    let fitted =
        image::imageops::resize(&square, side, side, image::imageops::FilterType::Lanczos3);
    let mut pixels = fitted.into_raw();
    crate::paint::to_native(&mut pixels);
    Some(iced::advanced::image::Handle::from_rgba(side, side, pixels))
}

/// BACKCORD's logo, `side` pixels square, as the DM home's face: made
/// once for each size asked, so each is as sharp as its size.
pub(crate) fn home_logo(side: u32) -> Option<iced::advanced::image::Handle> {
    type Made = Vec<(u32, Option<iced::advanced::image::Handle>)>;
    static LOGOS: std::sync::Mutex<Made> = std::sync::Mutex::new(Vec::new());
    let mut logos = LOGOS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((_, made)) = logos.iter().find(|(at, _)| *at == side) {
        return made.clone();
    }
    let made = (|| {
        let picture =
            image::load_from_memory(include_bytes!("../../../packaging/backcord-logo.png"))
                .ok()?
                .to_rgba8();
        let fitted =
            image::imageops::resize(&picture, side, side, image::imageops::FilterType::Lanczos3);
        let mut pixels = fitted.into_raw();
        crate::paint::to_native(&mut pixels);
        Some(iced::advanced::image::Handle::from_rgba(side, side, pixels))
    })();
    logos.push((side, made.clone()));
    made
}

/// A built-in theme's own logo, as a PNG, and whether it stands for
/// BACKCORD's wherever that shows (the sign-in, Messages' sample), not
/// only on the DM home: those of the themes made after BACKCORD Spark's
/// presets do.
fn own_logo(theme: &str) -> Option<(&'static str, &'static [u8], bool)> {
    macro_rules! logo {
        ($id:literal, $app:literal) => {
            Some((
                $id,
                include_bytes!(concat!("../../../packaging/themes/", $id, ".png")),
                $app,
            ))
        };
    }
    match theme {
        "discord" => logo!("discord", false),
        "inferno-red" => logo!("inferno-red", true),
        "cyberpunk-purple" => logo!("cyberpunk-purple", true),
        "premium-gold" => logo!("premium-gold", true),
        "frost-blue" => logo!("frost-blue", true),
        _ => None,
    }
}

/// BACKCORD's logo as the theme `theme` shows it, `side` pixels square:
/// the theme's own where it has one that stands for it, else BACKCORD's.
pub(crate) fn app_logo(theme: &str, side: u32) -> Option<iced::advanced::image::Handle> {
    match own_logo(theme) {
        Some((_, _, true)) => theme_logo(theme, side),
        _ => home_logo(side),
    }
}

/// The DM home's face for the theme `theme`: a built-in theme's own
/// picture, or BACKCORD's logo; `side` pixels square, made once.
pub(crate) fn theme_logo(theme: &str, side: u32) -> Option<iced::advanced::image::Handle> {
    use std::{cell::RefCell, collections::HashMap};
    let Some((key, bytes, _)) = own_logo(theme) else {
        return home_logo(side);
    };
    thread_local! {
        static LOGOS: RefCell<HashMap<(&'static str, u32), Option<iced::advanced::image::Handle>>> =
            RefCell::default();
    }
    LOGOS.with(|logos| {
        logos
            .borrow_mut()
            .entry((key, side))
            .or_insert_with(|| {
                let picture = image::load_from_memory(bytes).ok()?.to_rgba8();
                let fitted = image::imageops::resize(
                    &picture,
                    side,
                    side,
                    image::imageops::FilterType::Lanczos3,
                );
                let mut pixels = fitted.into_raw();
                crate::paint::to_native(&mut pixels);
                Some(iced::advanced::image::Handle::from_rgba(side, side, pixels))
            })
            .clone()
    })
}

/// The DM home's marks, from the core's state: selected, any DM unread, and
/// the DM mentions with the friend requests waiting, as Discord counts them.
pub fn home(state: &AppState) -> Home {
    // The home carries no unread mark and no count: BACKCORD's logo only.
    Home {
        selected: state.navigation == Navigation::DirectMessages,
        unread: false,
        badge: String::new(),
    }
}

/// The id of Hide Servers' folder at the rail's end.
pub const HIDDEN: &str = "hidden-servers";
/// Its colour: Discord's grey.
const HIDDEN_TINT: u32 = 0x0080_848E;

/// What the window keeps of the rail, apart from Discord's order: the
/// folders open, and the servers Hide Servers hides and Server Pinner
/// pins, while each is on, and whether the hidden ones show in a folder
/// of their own at the rail's end.
#[derive(Clone, Copy)]
pub struct Local<'a> {
    pub open_folders: &'a BTreeSet<String>,
    pub hidden: &'a [String],
    pub pinned: &'a [String],
    pub hidden_folder: bool,
    /// Muted Badges' choices (`mp3.rs`).
    pub muted: crate::mp3::MutedBadges,
}

impl<'a> Local<'a> {
    pub fn of(layout: &'a crate::layout::Layout) -> Self {
        Self {
            open_folders: &layout.open_folders,
            hidden: hidden_servers(&layout.prefs),
            pinned: pinned_servers(&layout.prefs),
            hidden_folder: layout.prefs.hidden_servers_folder.unwrap_or(false),
            muted: crate::mp3::MutedBadges::of(&layout.prefs),
        }
    }

    /// A row BACKCORD places, not Discord's order: a server pinned or
    /// hidden, or the hidden ones' folder. It neither drags nor takes a
    /// drop.
    pub fn placed(&self, id: &str) -> bool {
        id == HIDDEN
            || self.hidden.iter().any(|one| one == id)
            || self.pinned.iter().any(|one| one == id)
    }
}

/// The servers Hide Servers hides, by id: none while it's off.
pub fn hidden_servers(prefs: &crate::layout::Prefs) -> &[String] {
    if prefs.hide_servers.unwrap_or(false) {
        &prefs.hidden_servers
    } else {
        &[]
    }
}

/// The servers Server Pinner keeps at the rail's top, by id, the first
/// pinned first: none while it's off.
pub fn pinned_servers(prefs: &crate::layout::Prefs) -> &[String] {
    if prefs.server_pinner.unwrap_or(false) {
        &prefs.pinned_servers
    } else {
        &[]
    }
}

/// The rail's rows, from the core's state: the unread DMs (in the core's
/// order, latest first), a line, then the servers pinned, each server, and
/// each folder with its servers after it while it's open, then the hidden
/// servers' folder. Hidden servers show only there, and pinned ones only
/// at the top, out of their folders.
pub fn rail(state: &AppState, local: Local<'_>) -> Vec<RailItem> {
    let Local {
        open_folders,
        hidden,
        pinned,
        hidden_folder,
        muted,
    } = local;
    let is_hidden = |server: &ChatServer| hidden.contains(&server.id);
    let is_pinned = |server: &ChatServer| pinned.contains(&server.id);
    // Every room by id, looked up for each server's channels: FxHash, as
    // SipHash took most of the rail's time with thousands of channels.
    let rooms: rustc_hash::FxHashMap<&str, &Arc<ChatRoom>> = state
        .rooms
        .iter()
        .map(|room| (room.id.as_str(), room))
        .collect();
    let mut items: Vec<RailItem> = state
        .rooms
        .iter()
        .filter(|room| {
            room.direct
                && !room.request
                && room.category != discord::SPAM
                && (room.unread > 0 || room.mentions > 0)
        })
        .map(|room| RailItem {
            id: room.id.clone(),
            name: room.name.clone(),
            icon: room.avatar.clone(),
            kind: Kind::Dm,
            selected: false,
            unread: true,
            // Discord counts each of a DM's messages; Matrix counts its
            // unread messages apart from its mentions.
            badge: count_badge(room.mentions.max(room.unread)),
            call: false,
            media: None,
            busy: Busy::default(),
            unavailable: false,
        })
        .collect();
    // Add a server, Quests and Explore servers, under the DMs and above the
    // servers.
    // Bot Accounts: joining servers, Quests and Explore are a person's.
    if (state.discord_online || state.preview) && !backcord_core::botlogin::active() {
        items.push(RailItem {
            id: ADD.into(),
            name: backcord_iced_kit::i18n::tr("Add a server").into(),
            icon: None,
            kind: Kind::Add,
            selected: false,
            unread: false,
            badge: String::new(),
            call: false,
            media: None,
            busy: Busy::default(),
            unavailable: false,
        });
        items.push(RailItem {
            id: QUESTS.into(),
            name: backcord_iced_kit::i18n::tr("Quests").into(),
            icon: None,
            kind: Kind::Quests,
            selected: state.quests.open,
            unread: false,
            badge: String::new(),
            call: false,
            media: None,
            busy: Busy::default(),
            unavailable: false,
        });
        items.push(RailItem {
            id: EXPLORE.into(),
            name: backcord_iced_kit::i18n::tr("Explore servers").into(),
            icon: None,
            kind: Kind::Explore,
            selected: state.explore.is_some(),
            unread: false,
            badge: String::new(),
            call: false,
            media: None,
            busy: Busy::default(),
            unavailable: false,
        });
    }
    items.push(RailItem {
        id: "divider".into(),
        name: String::new(),
        icon: None,
        kind: Kind::Divider,
        selected: false,
        unread: false,
        badge: String::new(),
        call: false,
        media: None,
        busy: Busy::default(),
        unavailable: false,
    });
    // The Favorites, first of the servers while they hold anything or
    // show: unread while any of theirs is, with all their mentions.
    if !state.favorites.is_empty() || state.navigation == Navigation::Favorites {
        let ids = state.favorite_ids();
        let (mut unread, mut mentions) = (false, 0);
        for room in state
            .rooms
            .iter()
            .filter(|room| ids.contains(network_id(&room.id)))
        {
            unread |= room.mentions > 0 || (room.unread > 0 && !room.muted);
            mentions += room.mentions;
        }
        items.push(RailItem {
            id: FAVORITES.into(),
            name: backcord_iced_kit::i18n::tr("Favorites").into(),
            icon: None,
            kind: Kind::Favorites,
            selected: state.navigation == Navigation::Favorites,
            unread,
            badge: count_badge(mentions),
            call: false,
            media: None,
            busy: Busy::default(),
            unavailable: false,
        });
    }
    let call = state
        .voice
        .active()
        .then_some(state.voice.room.as_deref())
        .flatten();
    let in_call = |server: &ChatServer| {
        call.is_some_and(|room| server.channels.iter().any(|channel| channel == room))
    };
    // The speaker of the call this account is in, as Discord's
    // GuildMediaStateStore has it: its own screen shared, else anyone on
    // camera in its channel.
    let call_media = || {
        if state.voice.sharing.is_some() {
            Media::Screen
        } else if call
            .and_then(|room| rooms.get(room))
            .is_some_and(|room| room.people.iter().any(|person| person.video))
        {
            Media::Video
        } else {
            Media::Voice
        }
    };
    let hidden = hidden_people(state);
    // A server's channels in one pass: whether any is unread, and its
    // mentions; one its channel list leaves out, or a Discord voice
    // channel's chat, marks it only by mentions, as in Discord's client
    // (GuildReadStateStore). And who is in its voice channels, which a
    // muted server's speaker leaves out unless this account is in a call
    // there.
    let marks = |server: &ChatServer| {
        let mut marks = ServerMarks::default();
        let voice = server.discord && !server.unavailable;
        for room in server
            .channels
            .iter()
            .filter_map(|channel| rooms.get(channel.as_str()))
            .filter(|room| !room.direct)
        {
            // Muted Badges: a muted channel's or server's mentions left
            // out, and a muted server's unread channels marking it.
            let mentions = if muted.quiet(server.muted, room.muted) {
                0
            } else {
                room.mentions
            };
            marks.unread = marks.unread
                || mentions > 0
                || (room.unread > 0
                    && (!server.muted || muted.server_unread)
                    && !room.unlisted
                    && !(server.discord && room.voice));
            marks.mentions += mentions;
            if voice && let Some(media) = room_media(room, &hidden) {
                if counted(server, room) {
                    marks.media = marks.media.max(Some(media));
                }
                // The card lists everyone the channel list shows in voice:
                // muted channels' and Stages' too, not the inactive one's.
                if carded(server, room) {
                    marks.busy.0.push(Arc::clone(room));
                }
            }
        }
        if in_call(server) {
            marks.media = Some(call_media());
        } else if server.muted && !muted.server_voice {
            marks.media = None;
        }
        marks
    };
    let selected = |server: &ChatServer| state.navigation == Navigation::Server(server.id.clone());
    // Server Pinner's, in the order pinned, out of their folders.
    for id in pinned {
        if let Some(server) = state
            .servers
            .iter()
            .find(|server| server.id == *id && !is_hidden(server))
        {
            items.push(RailItem {
                call: in_call(server),
                ..RailItem::server(server, selected(server), marks(server))
            });
        }
    }
    // A folder's servers needn't sit side by side in the list: the folder
    // takes the place of its first, with all of them.
    let mut folders_done: HashSet<&str> = HashSet::new();
    for server in &state.servers {
        if is_hidden(server) || is_pinned(server) {
            continue;
        }
        let Some(folder) = &server.folder else {
            items.push(RailItem {
                call: in_call(server),
                ..RailItem::server(server, selected(server), marks(server))
            });
            continue;
        };
        if !folders_done.insert(folder.id.as_str()) {
            continue;
        }
        let inside: Vec<&Arc<ChatServer>> = state
            .servers
            .iter()
            .filter(|other| {
                other
                    .folder
                    .as_ref()
                    .is_some_and(|other| other.id == folder.id)
                    && !is_hidden(other)
                    && !is_pinned(other)
            })
            .collect();
        let open = open_folders.contains(&folder.id);
        let tint = folder.color.unwrap_or(FOLDER_COLOR);
        let (unread, mentions) = inside
            .iter()
            .map(|server| marks(server))
            .fold((false, 0), |(unread, mentions), one| {
                (unread || one.unread, mentions + one.mentions)
            });
        // A closed folder's speaker is only for the call this account is
        // in, as Discord's is, never for others in its servers' channels.
        let call = inside.iter().any(|server| in_call(server));
        let name = folder.name.clone().unwrap_or_else(|| {
            let mut names: Vec<_> = inside
                .iter()
                .take(3)
                .map(|server| server.name.as_str())
                .collect();
            if inside.len() > 3 {
                names.push("…");
            }
            names.join(", ")
        });
        items.push(RailItem {
            id: folder.id.clone(),
            name,
            icon: None,
            kind: Kind::Folder {
                open,
                tint,
                preview: inside
                    .iter()
                    .take(4)
                    .map(|server| (server_initials(&server.name), server.icon.clone()))
                    .collect(),
            },
            selected: inside.iter().any(|server| selected(server)),
            unread,
            badge: count_badge(mentions),
            call,
            media: call.then(call_media),
            busy: Busy::default(),
            unavailable: false,
        });
        if open {
            let last = inside.len() - 1;
            for (index, server) in inside.into_iter().enumerate() {
                items.push(RailItem {
                    kind: Kind::Nested {
                        tint,
                        last: index == last,
                    },
                    call: in_call(server),
                    ..RailItem::server(server, selected(server), marks(server))
                });
            }
        }
    }
    // Hide Servers' folder, at the end: quiet, as its servers are meant
    // to be, unless opened.
    let hidden: Vec<&Arc<ChatServer>> = if hidden_folder {
        state
            .servers
            .iter()
            .filter(|server| is_hidden(server))
            .collect()
    } else {
        Vec::new()
    };
    if !hidden.is_empty() {
        let open = open_folders.contains(HIDDEN);
        items.push(RailItem {
            id: HIDDEN.into(),
            name: backcord_iced_kit::i18n::tr("Hidden servers").into(),
            icon: None,
            kind: Kind::Folder {
                open,
                tint: HIDDEN_TINT,
                preview: hidden
                    .iter()
                    .take(4)
                    .map(|server| (server_initials(&server.name), server.icon.clone()))
                    .collect(),
            },
            selected: hidden.iter().any(|server| selected(server)),
            unread: false,
            badge: String::new(),
            call: false,
            media: None,
            busy: Busy::default(),
            unavailable: false,
        });
        if open {
            let last = hidden.len() - 1;
            for (index, server) in hidden.into_iter().enumerate() {
                items.push(RailItem {
                    kind: Kind::Nested {
                        tint: HIDDEN_TINT,
                        last: index == last,
                    },
                    call: in_call(server),
                    ..RailItem::server(server, selected(server), marks(server))
                });
            }
        }
    }
    items
}

/// The people the rail leaves out of who is in voice: those this Discord
/// account blocked or ignored, as Discord's server list does.
fn hidden_people(state: &AppState) -> HashSet<&str> {
    state
        .discord_blocked
        .iter()
        .map(|blocked| blocked.id.as_str())
        .chain(state.discord_ignored.iter().map(String::as_str))
        .collect()
}

/// A voice channel whose people count on its server's speaker and
/// tooltip, as Discord's: one this account may see, not a Stage, not the
/// inactive channel, not muted.
fn counted(server: &ChatServer, room: &ChatRoom) -> bool {
    room.voice
        && !room.locked
        && !room.muted
        && room.mark.kind != MarkKind::Stage
        && server.afk_channel.as_deref() != Some(room.id.as_str())
}

/// A voice channel whose people a server's card lists: one this account
/// may see, but the inactive channel.
fn carded(server: &ChatServer, room: &ChatRoom) -> bool {
    room.voice && !room.locked && server.afk_channel.as_deref() != Some(room.id.as_str())
}

/// What a voice channel's people show on its server's speaker, if anyone
/// shown is in it.
fn room_media(room: &ChatRoom, hidden: &HashSet<&str>) -> Option<Media> {
    room.people
        .iter()
        .filter(|person| !hidden.contains(person.id.as_str()))
        .map(|person| {
            if person.streaming {
                Media::Screen
            } else if person.video {
                Media::Video
            } else {
                Media::Voice
            }
        })
        .max()
}

/// A server's letters without its icon: the first letter of up to three
/// words, as "Co-op crew" makes "CC".
pub fn server_initials(name: &str) -> String {
    let shown: String = name
        .split_whitespace()
        .filter_map(|word| word.chars().next())
        .take(3)
        .flat_map(char::to_uppercase)
        .collect();
    if shown.is_empty() { "?".into() } else { shown }
}

/// A tile's letters: a server's initials, a DM's first letter.
fn tile_initials(item: &RailItem) -> String {
    match item.kind {
        Kind::Dm => initials(&item.name),
        _ => server_initials(&item.name),
    }
}

/// What a tile shows around it.
#[derive(Default)]
struct Marks<'a> {
    selected: bool,
    unread: bool,
    badge: &'a str,
    /// Its speaker, and whether this account is in a call there.
    speaker: Option<(Media, bool)>,
    pointed: bool,
    open_folder: bool,
    /// A right click on it opens its menu.
    menu: bool,
    /// What a middle click does, and the badge's own colour (Questify's).
    middle: Option<Message>,
    badge_ground: Option<Color>,
}

/// Questify's count on the Quests button, in its own colour: as the
/// mention count, on the rail's ring, its digits black or white as read.
fn tinted_pill<'a>(
    theme: &crate::theme::Theme,
    count: &str,
    ground: Color,
) -> Element<'a, Message> {
    let ink = crate::questify::ink_on(ground);
    let number = text(count.to_owned())
        .size(RAIL_COUNT.size)
        .font(BOLD)
        .color(ink)
        .wrapping(iced::widget::text::Wrapping::None);
    let mut pill = container(number)
        .padding([0.0, RAIL_COUNT.pad])
        .height(RAIL_COUNT.height)
        .align_y(Alignment::Center)
        .align_x(Alignment::Center);
    if count.chars().count() < 2 {
        pill = pill.width(RAIL_COUNT.height);
    }
    let rail = theme.rail;
    container(pill.style(move |_| rounded(ground, RAIL_COUNT.height / 2.0)))
        .padding(3)
        .style(move |_| rounded(rail, RAIL_COUNT.height / 2.0 + 3.0))
        .into()
}

/// What's done on the rail.
/// Close All Folders, from a folder's menu: every folder of the rail
/// closes, as Discord's does.
pub fn close_all_folders(app: &mut App) -> Task<Message> {
    if app.layout.open_folders.is_empty() {
        return Task::none();
    }
    app.lists_shown = None;
    app.layout.open_folders.clear();
    crate::layout::store(app.client.root(), "open_folders", &app.layout.open_folders);
    refresh_items(app);
    app.ask()
}

/// The rail's rows built again from the core's state and the layout, the
/// Quests tile with them.
fn refresh_items(app: &mut App) {
    app.rail.items = rail(app.client.state(), Local::of(&app.layout));
    crate::questify::rail_tile(&mut app.rail.items, app.client.state(), &app.layout.prefs);
}

/// Hide Servers, from a server's menu: the server hidden, or shown again.
pub fn hide_server(app: &mut App, id: &str, hide: bool) -> Task<Message> {
    let hidden = &mut app.layout.prefs.hidden_servers;
    if !keep_listed(hidden, id, hide) {
        return Task::none();
    }
    crate::layout::store(app.client.root(), "hidden_servers", &*hidden);
    app.lists_shown = None;
    app.sync()
}

/// Server Pinner, from a server's menu: the server pinned after those
/// pinned before, or unpinned.
pub fn pin_server(app: &mut App, id: &str, pin: bool) -> Task<Message> {
    let pinned = &mut app.layout.prefs.pinned_servers;
    if !keep_listed(pinned, id, pin) {
        return Task::none();
    }
    crate::layout::store(app.client.root(), "pinned_servers", &*pinned);
    app.lists_shown = None;
    app.sync()
}

/// `id` put at the end of `list`, or taken out of it; whether that
/// changed it.
pub fn keep_listed(list: &mut Vec<String>, id: &str, listed: bool) -> bool {
    match (listed, list.iter().position(|one| one == id)) {
        (true, None) => list.push(id.to_owned()),
        (false, Some(at)) => {
            list.remove(at);
        }
        _ => return false,
    }
    true
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Scrolled(viewport) => {
            app.rail.scroll = Scroll::of(viewport);
            return app.ask();
        }
        Event::Point(id, entered) => {
            crate::app::point(&mut app.pointed.rail, id.clone(), entered);
            // The faces of the voice card it shows come as it's pointed
            // at, wherever it is on the rail, and Discord sends who comes
            // and goes in its calls live from then on.
            if !entered {
                return Task::none();
            }
            app.client.dispatch(Action::PeekServer(id));
            return Task::batch([app.sync(), app.ask()]);
        }
        Event::Home => app
            .client
            .dispatch(Action::Navigate(Navigation::DirectMessages)),
        Event::Favorites => app.client.dispatch(Action::Navigate(Navigation::Favorites)),
        Event::Server(id) => app
            .client
            .dispatch(Action::Navigate(Navigation::Server(id))),
        Event::Folder(id) => {
            app.lists_shown = None;
            if !app.layout.open_folders.remove(&id) {
                app.layout.open_folders.insert(id);
            }
            crate::layout::store(app.client.root(), "open_folders", &app.layout.open_folders);
            refresh_items(app);
            return app.ask();
        }
        Event::Dm(id) => app.client.dispatch(Action::Open(id)),
        Event::Join => app.client.dispatch(Action::NewServer(
            backcord_core::application::NewServerAction::Open,
        )),
        Event::Explore => app.client.dispatch(Action::OpenExplore),
        Event::Quests => app
            .client
            .dispatch(Action::Quests(backcord_core::application::QuestInput::Open)),
        // Questify's Quests button: what its right click does.
        Event::Menu(id, _) if id == QUESTS => {
            return crate::questify::update(app, crate::questify::Event::Click(2));
        }
        // The hidden servers' folder has no menu: Settings has its list.
        Event::Menu(id, _) if id == HIDDEN => return Task::none(),
        Event::Menu(id, at) => {
            // On one of several picked servers, the menu of them all.
            if app.rail.picked.len() > 1 && app.rail.picked.contains(&id) {
                return open_picked_menu(app, at);
            }
            app.rail.picked.clear();
            return crate::place_menus::open_place_menu(app, &id, at, false);
        }
        // With Ctrl, a server is picked, or picked no more.
        Event::Press(id)
            if app.modifiers.control()
                && app.rail.items.iter().any(|item| {
                    item.id == id && matches!(item.kind, Kind::Server | Kind::Nested { .. })
                }) =>
        {
            match app.rail.picked.iter().position(|picked| *picked == id) {
                Some(at) => {
                    app.rail.picked.remove(at);
                }
                None => app.rail.picked.push(id),
            }
            return Task::none();
        }
        Event::Press(id) => {
            // The middle of the tile held, down the rows.
            let mut top = 0.0;
            let mut start = 0.0;
            for (index, item) in app.rail.items.iter().enumerate() {
                let height = item.height(index);
                if item.id == id {
                    start = top + height / 2.0;
                    break;
                }
                top += height;
            }
            app.rail.drag = Some(Drag {
                id,
                start,
                from: None,
                at: 0.0,
                moved: false,
            });
            return Task::none();
        }
        Event::DragTo(at) => {
            if let Some(drag) = &mut app.rail.drag {
                let from = *drag.from.get_or_insert(at.y);
                drag.at = at.y;
                drag.moved |= (at.y - from).abs() > DRAG_START;
            }
            return Task::none();
        }
        Event::Leave => {
            app.rail.drag = None;
            return Task::none();
        }
        Event::Boxed(area, done) => return boxed(app, area, done),
        Event::Elsewhere => {
            // Ctrl adds to what's picked; a drag or a menu has its own
            // use for the click.
            if app.modifiers.control()
                || app.rail.drag.is_some()
                || app.sidebar.arranging.is_some()
                || app.win.menu.is_some()
            {
                return Task::none();
            }
            return unpick(app);
        }
        Event::Release => {
            let Some(drag) = app.rail.drag.take() else {
                return Task::none();
            };
            if !drag.moved {
                // A click: what the tile opens.
                let folder = app
                    .rail
                    .items
                    .iter()
                    .any(|item| item.id == drag.id && matches!(item.kind, Kind::Folder { .. }));
                return update(
                    app,
                    if folder {
                        Event::Folder(drag.id)
                    } else {
                        Event::Server(drag.id)
                    },
                );
            }
            // What BACKCORD places itself stays where it's placed.
            let local = Local::of(&app.layout);
            if local.placed(&drag.id) {
                return Task::none();
            }
            let Drop { before, into, .. } =
                drop_target(&app.rail.items, &drag.id, drag.y(), &|id| local.placed(id));
            tracing::debug!(
                moved = drag.id,
                ?before,
                ?into,
                "a server dropped on the rail"
            );
            if into.is_none() && before.as_deref() == Some(drag.id.as_str()) {
                return Task::none();
            }
            app.client.dispatch(Action::MoveServer {
                moved: drag.id,
                before,
                into,
            });
        }
    }
    app.sync()
}

impl<'a> View<'a> {
    pub fn rail_view(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let viewport = self.s.scroll;
        let mut top = 0.0;
        let mut rows = Rows::new(
            self.s
                .items
                .iter()
                .enumerate()
                .map(|(i, item)| item.height(i))
                .sum(),
        );
        for (index, item) in self.s.items.iter().enumerate() {
            let height = item.height(index);
            let at = top;
            top += height;
            if at + height < viewport.offset - MARGIN
                || at > viewport.offset + viewport.height + MARGIN
            {
                continue;
            }
            // Each row reaches above its tile for the call speaker.
            rows.push(
                key(&item.id),
                at - ABOVE,
                height + ABOVE,
                self.rail_row(index, item, height),
            );
        }
        // While one is held, where the pointer goes and where it's let go;
        // dragged, a line where it would drop.
        let rows: Element<'a, Message> = match &self.s.drag {
            Some(drag) => {
                let local = Local::of(self.cx.layout);
                if drag.moved && !local.placed(&drag.id) {
                    let drop =
                        drop_target(&self.s.items, &drag.id, drag.y(), &|id| local.placed(id));
                    if drop.into.is_some() {
                        // A ring round the tile it goes into a folder with.
                        let (top, height) = drop.tile;
                        let accent = theme.accent;
                        rows.push(
                            key("rail-drop"),
                            top - 3.0,
                            height + 6.0,
                            container(
                                container(column![])
                                    .width(height + 6.0)
                                    .height(height + 6.0)
                                    .style(move |_| iced::widget::container::Style {
                                        border: iced::Border {
                                            color: accent,
                                            width: 2.0,
                                            radius: 18.0.into(),
                                        },
                                        ..Default::default()
                                    }),
                            )
                            .center_x(WIDTH),
                        );
                    } else {
                        rows.push(
                            key("rail-drop"),
                            drop.line - 1.0,
                            2.0,
                            container(bar::<Message>(theme.accent, FOLDER, 2)).center_x(WIDTH),
                        );
                    }
                }
                mouse_area(rows)
                    .interaction(if drag.moved {
                        iced::mouse::Interaction::Grabbing
                    } else {
                        iced::mouse::Interaction::Pointer
                    })
                    .into()
            }
            None => rows.into(),
        };
        let list = scroll_view(rows)
            .on_scroll(|viewport| Message::Rail(Event::Scrolled(viewport)))
            .height(Length::Fill)
            .style(scrollbar(theme));
        // A box dragged from the rail's margins, or anywhere with Ctrl,
        // picks the servers it touches.
        let list =
            backcord_iced_kit::widgets::marquee::Marquee::new(list, theme.accent, |area, done| {
                Message::Rail(Event::Boxed(area, done))
            })
            .forced(self.cx.modifiers.control());
        let line = container(bar(theme.outline, 32, 1)).center_x(WIDTH);
        // Server Labels: the names beside the tiles widen the rail.
        let across = WIDTH + crate::mp3::labels_width(&self.cx.layout.prefs);
        let mut items = column![self.home_tile()].spacing(GAP).width(across);
        // Online Friends Count: how many friends are online, under the home.
        if backcord_core::tweaks::Tweak::OnlineCount.on() {
            let online = self
                .cx
                .state
                .friends
                .iter()
                .filter(|friend| {
                    friend
                        .presence
                        .is_some_and(|presence| presence != backcord_core::chat::Presence::Offline)
                })
                .count();
            items = items.push(
                container(
                    text(backcord_iced_kit::i18n::t(format!("{online} online")))
                        .size(10)
                        .font(BOLD)
                        .color(theme.secondary),
                )
                .center_x(WIDTH),
            );
        }
        let items = items.push(line).push(list);
        container(items.padding(Padding {
            bottom: 12.0,
            ..Padding::ZERO
        }))
        .width(across)
        .height(Length::Fill)
        .into()
    }

    /// The DM home: the app's logo, as Discord puts its own there.
    fn home_tile(self) -> Element<'a, Message> {
        let home = &self.s.home;
        let pointed = self.cx.pointed.rail.as_deref() == Some("");
        let lit = home.selected || pointed;
        let face: Element<'a, Message> = match home_face(
            &self.cx.layout.prefs,
            self.cx.themes.chosen_id(),
            TILE as u32,
        ) {
            // The logo alone, on no ground.
            Some(logo) => container(Pic::square(logo, TILE)).center(TILE).into(),
            None => self.glyph_tile(Icon::Logo, lit),
        };
        // Home Typing: someone typing in a DM shows on the button.
        let typing = backcord_core::tweaks::Tweak::HomeTyping.on()
            // The few rooms someone types in, not every room listed.
            && self.cx.state.typing.iter().any(|(id, names)| {
                !names.is_empty()
                    && self
                        .cx
                        .state
                        .rooms
                        .iter()
                        .any(|room| room.direct && room.id == *id)
            });
        let marks = Marks {
            selected: home.selected,
            unread: home.unread,
            badge: if typing && home.badge.is_empty() {
                "•••"
            } else {
                &home.badge
            },
            pointed,
            ..Marks::default()
        };
        // Its badge reaches into the gap below it.
        container(self.tile_cell(
            String::new(),
            controls::tip(
                self.cx.look.theme,
                backcord_iced_kit::i18n::tr("Direct messages"),
            ),
            face,
            (TILE, 0.0),
            marks,
            Message::Rail(Event::Home),
        ))
        .height(TILE)
        .into()
    }

    /// A tile with one of the icons on the raised ground, in the accent;
    /// lit, on the accent.
    fn glyph_tile(self, icon: Icon, lit: bool) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let (ground, ink) = if lit {
            (theme.accent, theme.on_accent)
        } else {
            (theme.raised, theme.accent)
        };
        crate::widgets::motion::ground(
            self.cx.look.glyph(icon, 24, ink).boxed(TILE),
            ground,
            icon_radius(RADIUS),
        )
    }

    /// The add-a-server tile: the raised ground, a step toward the rail's
    /// while at rest, with a disc of the text's colour and the rail's plus
    /// cut from it; lit, the accent, its plus cut through to it, as
    /// Phoenix's.
    fn add_face(self, lit: bool) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let ground = if lit {
            theme.accent
        } else {
            crate::theme::mix(theme.raised, theme.rail, 0.83)
        };
        let (disc, plus) = (theme.text, if lit { theme.accent } else { theme.rail });
        let glyph = self
            .cx
            .look
            .glyph(Icon::Plus, ADD_PLUS, plus)
            .boxed(ADD_DISC);
        crate::widgets::motion::ground(
            container(
                container(glyph)
                    .center(ADD_DISC)
                    .style(move |_| rounded(disc, ADD_DISC / 2.0)),
            )
            .center(TILE),
            ground,
            icon_radius(RADIUS),
        )
    }

    /// Explore servers' tile: as Add a server's, with Phoenix's disc and
    /// its compass needle cut from it, lit in the accent.
    fn explore_face(self, lit: bool) -> Element<'a, Message> {
        self.glyph_face(Icon::Explore, lit)
    }

    /// A tile of one of Discord's glyphs, as Explore servers' and Quests'.
    fn glyph_face(self, icon: Icon, lit: bool) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let (ground, ink) = if lit {
            (theme.accent, theme.on_accent)
        } else {
            (
                crate::theme::mix(theme.raised, theme.rail, 0.83),
                theme.text,
            )
        };
        crate::widgets::motion::ground(
            container(self.cx.look.glyph(icon, 22, ink)).center(TILE),
            ground,
            icon_radius(RADIUS),
        )
    }

    /// The Favorites' tile: Discord's star on the raised ground, lit in the
    /// accent while open or pointed at.
    fn favorites_face(self, lit: bool) -> Element<'a, Message> {
        self.glyph_face(Icon::StarFilled, lit)
    }

    /// A server's or a DM's face: its picture, else its initials on the
    /// raised ground (the accent while lit); faded while out of reach.
    fn server_face(self, item: &RailItem, lit: bool) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let side = TILE as u32;
        let opacity = if item.unavailable { 0.5 } else { 1.0 };
        if let Some(picture) = item
            .icon
            .as_deref()
            .and_then(|url| self.cx.picture(url, side, side, true))
        {
            return Pic::square(picture, TILE)
                .radius(icon_radius(RADIUS))
                .opacity(opacity)
                .into();
        }
        let (ground, ink) = if lit {
            (theme.accent, theme.on_accent)
        } else {
            (theme.raised, theme.text)
        };
        let (ground, ink) = (
            crate::style::faded(ground, opacity),
            crate::style::faded(ink, opacity),
        );
        crate::widgets::motion::ground(
            container(text(tile_initials(item)).size(16).font(MEDIUM).color(ink)).center(TILE),
            ground,
            icon_radius(RADIUS),
        )
    }

    /// A closed folder's face: its colour, with its first four servers'
    /// icons in a square; open, the folder's own icon in its colour.
    fn folder_face(
        self,
        open: bool,
        tint: u32,
        preview: &[(String, Option<String>)],
        pointed: bool,
    ) -> Element<'a, Message> {
        let tint = hex(tint);
        // Plain Folder Icon: a closed folder is its glyph too.
        if open || backcord_core::tweaks::Tweak::PlainFolderIcon.on() {
            return self
                .cx
                .look
                .glyph(Icon::Folder, 24, tint)
                .boxed(FOLDER)
                .into();
        }
        const SMALL: f32 = 19.0;
        const STEP: f32 = 21.0;
        let raised = self.cx.look.theme.raised;
        // The stack takes the size of its first layer, so the faces after the
        // first would be squeezed out without one the folder's size.
        let mut faces = stack![Space::new().width(FOLDER).height(FOLDER)];
        for (index, (initial, icon)) in preview.iter().enumerate() {
            // Each one's outer corner is round, as the folder's.
            let mut radius = [icon_radius(4.0); 4];
            radius[[0, 1, 3, 2][index]] = icon_radius(13.0);
            let face: Element<'a, Message> = match icon
                .as_deref()
                .and_then(|url| self.cx.picture(url, SMALL as u32, SMALL as u32, true))
            {
                Some(picture) => Pic::square(picture, SMALL).radius_each(radius).into(),
                None => container(
                    text(initial.clone())
                        .size(8)
                        .font(BOLD)
                        .color(self.cx.look.theme.text),
                )
                .center(SMALL)
                .style(move |_| rounded(raised, corners(radius)))
                .into(),
            };
            let (x, y) = (
                4.0 + (index % 2) as f32 * STEP,
                4.0 + (index / 2) as f32 * STEP,
            );
            faces = faces.push(controls::placed(face, x, y));
        }
        let ground = Color {
            a: if pointed { 0.55 } else { 0.4 },
            ..tint
        };
        container(faces)
            .width(FOLDER)
            .height(FOLDER)
            .style(move |_| rounded(ground, icon_radius(FOLDER_RADIUS)))
            .into()
    }

    fn rail_row(self, index: usize, item: &'a RailItem, height: f32) -> Element<'a, Message> {
        let pointed = self.cx.pointed.rail.as_deref() == Some(item.id.as_str());
        if item.kind == Kind::Divider {
            return if index == 0 {
                Space::new().into()
            } else {
                controls::placed(
                    bar(self.cx.look.theme.outline, 32, 1),
                    (WIDTH - 32.0) / 2.0,
                    ABOVE,
                )
            };
        }
        let lit = item.selected || pointed;
        // Questify's Quests button: its clicks and its menu.
        let questify = crate::questify::active(&self.cx.layout.prefs);
        let (face, side, message) = match &item.kind {
            Kind::Folder {
                open,
                tint,
                preview,
            } => (
                // Custom Folder Icons: a closed folder's own picture.
                (!*open)
                    .then(|| {
                        crate::look_plugins::folder_face(
                            &self.cx.layout.prefs,
                            &item.id,
                            FOLDER,
                            icon_radius(FOLDER_RADIUS),
                        )
                    })
                    .flatten()
                    .unwrap_or_else(|| self.folder_face(*open, *tint, preview, pointed)),
                FOLDER,
                // Opens once let go where it was pressed, else drags.
                Message::Rail(Event::Press(item.id.clone())),
            ),
            Kind::Dm => (
                self.server_face(item, lit),
                TILE,
                Message::Rail(Event::Dm(item.id.clone())),
            ),
            Kind::Add => (self.add_face(pointed), TILE, Message::Rail(Event::Join)),
            Kind::Explore => (
                self.explore_face(pointed || item.selected),
                TILE,
                Message::Rail(Event::Explore),
            ),
            Kind::Quests => (
                self.glyph_face(Icon::Quests, pointed || item.selected),
                TILE,
                if questify {
                    Message::Questify(crate::questify::Event::Click(0))
                } else {
                    Message::Rail(Event::Quests)
                },
            ),
            Kind::Favorites => (
                self.favorites_face(lit),
                TILE,
                Message::Rail(Event::Favorites),
            ),
            _ => (
                self.server_face(item, lit),
                TILE,
                Message::Rail(Event::Press(item.id.clone())),
            ),
        };
        let open_folder = matches!(item.kind, Kind::Folder { open: true, .. });
        let marks = Marks {
            selected: item.selected,
            unread: item.unread,
            badge: if open_folder { "" } else { &item.badge },
            speaker: item
                .media
                .filter(|_| !open_folder)
                .map(|media| (media, item.call)),
            pointed,
            open_folder,
            menu: !matches!(item.kind, Kind::Add | Kind::Quests | Kind::Explore)
                || (questify && item.kind == Kind::Quests),
            middle: (questify && item.kind == Kind::Quests)
                .then(|| Message::Questify(crate::questify::Event::Click(1))),
            badge_ground: (item.kind == Kind::Quests)
                .then(|| crate::questify::badge_color(&self.cx.layout.prefs))
                .flatten(),
        };
        // A server out of reach in a Discord outage says so, besides
        // fading.
        let name = if item.unavailable {
            Cow::Owned(backcord_iced_kit::i18n::t(format!(
                "{} (unavailable in a Discord outage)",
                item.name
            )))
        } else {
            Cow::Borrowed(item.name.as_str())
        };
        // Who is in which voice channel, made only under the pointer.
        let tip = if pointed && !item.busy.0.is_empty() {
            self.voice_card(name, &item.busy.0)
        } else {
            self.name_tip(name)
        };
        // Colour Labels: the dot of the colour chosen for it.
        let face = crate::mp3_labels::dotted(
            &self.cx.layout.prefs,
            &item.id,
            face,
            self.cx.look.theme.rail,
        );
        // Picked with others, a ring in the accent round it.
        let face: Element<'a, Message> = if self.s.picked.contains(&item.id) {
            let accent = self.cx.look.theme.accent;
            let radius = icon_radius(if side == FOLDER {
                FOLDER_RADIUS
            } else {
                RADIUS
            });
            stack![
                face,
                container(Space::new())
                    .width(side)
                    .height(side)
                    .style(move |_| iced::widget::container::Style {
                        border: iced::Border {
                            color: accent,
                            width: 3.0,
                            radius: radius.into(),
                        },
                        ..Default::default()
                    }),
            ]
            .into()
        } else {
            face
        };
        // Server Labels: the name beside the tile, which a click opens too.
        let label = crate::mp3::server_label(self.cx, item, side, message.clone());
        let cell = self.tile_cell(item.id.clone(), tip, face, (side, ABOVE), marks, message);
        // An open folder's servers sit on a strip of its colour, from the
        // folder down to its last server.
        let strip = match &item.kind {
            Kind::Folder {
                open: true, tint, ..
            } => Some((*tint, true, false)),
            Kind::Nested { tint, last } => Some((*tint, false, *last)),
            _ => None,
        };
        let mut layers = stack![];
        if let Some((tint, top, last)) = strip {
            let ground = Color {
                a: 0.16,
                ..hex(tint)
            };
            let round = |on: bool| if on { RADIUS } else { 0.0 };
            let shape = [round(top), round(top), round(last), round(last)];
            let strip_height = if last { TILE + 4.0 } else { height };
            layers = layers.push(controls::placed(
                container(Space::new())
                    .width(FOLDER)
                    .height(strip_height)
                    .style(move |_| rounded(ground, corners(shape))),
                (WIDTH - FOLDER) / 2.0,
                ABOVE,
            ));
        }
        let tile = layers.push(cell).width(WIDTH).height(height + ABOVE);
        match label {
            Some(label) => iced::widget::row![tile, label].into(),
            None => tile.into(),
        }
    }

    /// A tile of `side` in its cell across the rail, `above` px under the
    /// cell's top: the pill at the rail's edge, the tile under the pointer's
    /// watch, its badge and speaker, its tooltip.
    fn tile_cell(
        self,
        id: String,
        tip: Element<'a, Message>,
        face: Element<'a, Message>,
        (side, above): (f32, f32),
        marks: Marks<'a>,
        message: Message,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let left = (WIDTH - side) / 2.0;
        let pill = if marks.open_folder {
            0.0
        } else if marks.selected {
            PILL_OPEN
        } else if marks.pointed {
            PILL_POINTED
        } else if marks.unread {
            PILL_UNREAD
        } else {
            0.0
        };
        let ink = theme.text;
        let mut layers = stack![];
        if crate::widgets::motion::phoenix() {
            // Always there, so it grows from nothing and shrinks to it.
            layers = layers.push(controls::placed(
                crate::widgets::motion::pill(4.0, side, pill, ink),
                0.0,
                above,
            ));
        } else if pill > 0.0 {
            layers = layers.push(controls::placed(
                container(Space::new())
                    .width(4)
                    .height(pill)
                    .style(move |_| rounded(ink, corners([0.0, 4.0, 4.0, 0.0]))),
                0.0,
                above + (side - pill) / 2.0,
            ));
        }
        let mut tile = mouse_area(face)
            .interaction(iced::mouse::Interaction::Pointer)
            .on_enter(Message::Rail(Event::Point(id.clone(), true)))
            .on_exit(Message::Rail(Event::Point(id.clone(), false)))
            .on_press(message);
        if let Some(middle) = marks.middle {
            tile = tile.on_middle_press(middle);
        }
        // Where in the window it was pressed: the rail scrolls.
        let tile: Element<'a, Message> = if marks.menu {
            let spot = self.cx.pressed;
            RightPress::new(tile, move |_| {
                Message::Rail(Event::Menu(id.clone(), spot.get()))
            })
            .into()
        } else {
            tile.into()
        };
        let tile = tooltip(tile, tip, tooltip::Position::Right)
            .gap(8)
            .snap_within_viewport(true);
        layers = layers.push(controls::placed(tile, left, above));
        if let Some((media, joined)) = marks.speaker {
            layers = layers.push(controls::placed(
                self.speaker(media, joined),
                left + side + 3.0 - 20.0,
                above - 3.0,
            ));
        }
        if !marks.badge.is_empty() {
            let pill = match marks.badge_ground {
                Some(ground) => tinted_pill(theme, marks.badge, ground),
                None => count_pill(theme, marks.badge, RAIL_COUNT, Some(theme.rail)),
            };
            // Its right and bottom edges 4 px past the tile's.
            layers = layers.push(
                container(pill)
                    .width(left + side + BELOW)
                    .height(above + side + BELOW)
                    .align_x(Alignment::End)
                    .align_y(Alignment::End),
            );
        }
        layers.width(WIDTH).height(above + side + BELOW).into()
    }

    /// People in voice: a white speaker, camera or screen on grey, on a
    /// ring of the rail's colour; on green while this account is in the
    /// call, with a dark copy a pixel lower as its shadow, which the light
    /// green needs at this size.
    fn speaker(self, media: Media, joined: bool) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let icon = match media {
            Media::Voice => Icon::Speaker,
            Media::Video => Icon::Video,
            Media::Screen => Icon::ScreenShare,
        };
        let rail = theme.rail;
        let ground = if joined {
            theme.live
        } else {
            theme.button_default
        };
        // The grey ground is light on a light theme.
        let ink = if joined { Color::WHITE } else { theme.text };
        let glyph = self.cx.look.glyph(icon, 12, ink);
        let face: Element<'a, Message> = if joined {
            let shadow = Color {
                a: 0.45,
                ..Color::BLACK
            };
            stack![
                controls::placed(self.cx.look.glyph(icon, 12, shadow), 0.0, 1.0),
                glyph,
            ]
            .into()
        } else {
            glyph.into()
        };
        container(
            container(face)
                .center(16)
                .style(move |_| rounded(ground, 8)),
        )
        .center(20)
        .style(move |_| rounded(rail, 10))
        .into()
    }

    /// A name's tooltip: wrapped within [`CARD_WIDTH`] + 40 px, and cut
    /// off with an ellipsis past a hundred and twenty characters, as
    /// Discord's, so a folder of many servers doesn't run across the window.
    fn name_tip(self, name: Cow<'a, str>) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let mut name = name.into_owned();
        if name.chars().count() > 120 {
            name = name
                .chars()
                .take(120)
                .collect::<String>()
                .trim_end()
                .to_owned()
                + "…";
        }
        container(text(name).size(14).font(BOLD).color(theme.text))
            .padding([7, 10])
            .max_width(CARD_WIDTH + 40.0)
            .style(controls::tip_style(theme))
            .into()
    }

    /// A server's tooltip while people are in its voice channels: its
    /// name, then each busy channel's name over its people's faces (a
    /// screen for a channel someone shares theirs in, else a speaker), the
    /// first [`CARD_ROOMS`] channels and [`CARD_FACES`] faces each, and
    /// how many more. Discord's puts everyone in one row; by channel, it
    /// says who is together.
    fn voice_card(self, name: Cow<'a, str>, busy: &'a [Arc<ChatRoom>]) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let hidden = hidden_people(self.cx.state);
        let mut card = column![text(name).size(14).font(BOLD).color(theme.text)]
            .spacing(8)
            .width(CARD_WIDTH);
        // As Discord's: everyone in voice in one row after a speaker, and
        // those sharing a screen in one row after a screen.
        let people: Vec<&'a VoicePerson> = busy
            .iter()
            .flat_map(|room| room.people.iter())
            .filter(|person| !hidden.contains(person.id.as_str()))
            .collect();
        let sharing: Vec<&'a VoicePerson> = people
            .iter()
            .copied()
            .filter(|person| person.streaming)
            .collect();
        for (icon, group) in [(Icon::Speaker, &people), (Icon::ScreenShare, &sharing)] {
            if group.is_empty() {
                continue;
            }
            card = card.push(
                row![self.cx.look.glyph(icon, 16, theme.muted), self.faces(group),]
                    .spacing(8)
                    .align_y(Alignment::Center),
            );
        }
        container(card)
            .padding([10, 12])
            .style(controls::tip_style(theme))
            .into()
    }

    /// Overlapping faces, the first [`CARD_FACES`], and how many more, on
    /// rings of the tooltip's colour.
    fn faces(self, people: &[&'a VoicePerson]) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let (ring, sunken, secondary) = (theme.tooltip, theme.sunken, theme.secondary);
        let shown = people.len().min(CARD_FACES);
        let more = people.len() - shown;
        let count = shown + usize::from(more > 0);
        let mut layers = stack![Space::new().width(count as f32 * 20.0 + 6.0).height(26)];
        for (index, person) in people.iter().take(shown).enumerate() {
            layers = layers.push(controls::placed(
                container(
                    self.cx
                        .avatar(person.avatar.as_deref(), &person.name, 22.0, 11.0, 1.0),
                )
                .center(26)
                .style(move |_| rounded(ring, 13)),
                index as f32 * 20.0,
                0.0,
            ));
        }
        if more > 0 {
            layers = layers.push(controls::placed(
                container(
                    container(
                        text(format!("+{more}"))
                            .size(10)
                            .font(BOLD)
                            .color(secondary),
                    )
                    .center(22)
                    .style(move |_| rounded(sunken, 11)),
                )
                .center(26)
                .style(move |_| rounded(ring, 13)),
                shown as f32 * 20.0,
                0.0,
            ));
        }
        layers.into()
    }
}

#[cfg(test)]
mod tests {
    use iced::advanced::image::Handle;

    #[test]
    fn the_home_logo_is_made_at_each_size_asked() {
        for side in [28, 40, 28] {
            let logo = super::home_logo(side).expect("the logo");
            assert!(
                matches!(logo, Handle::Rgba { width, height, .. } if width == side && height == side),
                "made at {side} px"
            );
        }
    }
}
