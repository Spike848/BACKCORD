//! The server rail down the window's left, with its Discord look: the DM
//! home (the app's logo), a line, the DMs with unread messages, then each
//! server and folder, then the tile that adds a server. Those
//! with nothing unread but the open one are a little dimmed, and each has its mentions in a red badge, a speaker when people
//! are in its voice channels (green while this account is in a call there),
//! and its name in a tooltip to the right, with who is in voice there
//! beneath. How it all moves is the kit's `rail_motion`.

use crate::widgets::scroll_view;
use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use backcord_iced_kit::widgets::rail_motion::{
    Lifted, Start, Tile, bounce, drift, lively, stretch,
};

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
    style::{corners, hex, rounded},
    sync::MARGIN,
    sync::Scroll,
    widgets::{
        Pic, RightPress, Rows,
        press::{Listed, Role, press},
    },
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
    /// The rows that came with the last change, to pop in, and those that
    /// went, to shrink away.
    arrivals: Vec<Arrival>,
    ghosts: Vec<Ghost>,
    /// What was let go, kept where it was let go until the core's order
    /// has it there.
    settling: Option<Settling>,
    /// The tile something was last let go into, and when: it wobbles.
    kick: Option<(String, Instant)>,
}

/// A row that came: by its id, when it pops in and where from.
#[derive(Clone, Debug, PartialEq)]
struct Arrival {
    id: String,
    start: Start,
}

/// A row that went: it shrinks away from `at` on, on its way `to` a place.
#[derive(Clone, Debug)]
struct Ghost {
    item: RailItem,
    to: f32,
    at: Instant,
}

/// How long after a change the rows that went are still built, and how long
/// what was let go waits for the core's order.
const GHOSTS: Duration = Duration::from_millis(900);
const SETTLES: Duration = Duration::from_millis(1500);
/// A folder's servers come and go this long after one another, up to so
/// many; and with more rows than this changing at once (an account
/// switched to), they're just there.
const STAGGER: Duration = Duration::from_millis(22);
const STAGGERED: usize = 8;
const CROWD: usize = 4;

#[derive(Clone, Debug)]
struct Settling {
    id: String,
    aim: Aim,
    since: Instant,
}

/// A server or folder held down on the rail, by its id: whether the pointer
/// went far enough to pick it up rather than click it, and where it would
/// go. Its row keeps to the pointer by itself (`rail_motion` in the kit).
#[derive(Clone, Debug)]
pub struct Drag {
    pub id: String,
    moved: bool,
    aim: Aim,
}

/// Where what's held would go, among the rail's rows: the gap open for it
/// (before the row of that index), and the row it's over the middle of, to
/// go into a folder with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Aim {
    gap: usize,
    into: Option<usize>,
}

impl Aim {
    /// Back to where it was.
    fn home(held: &Range<usize>) -> Self {
        Self {
            gap: held.start,
            into: None,
        }
    }
}

/// While something is held on the rail, where it's let go, anywhere in the
/// window.
pub fn drag_subscription() -> iced::Subscription<Message> {
    iced::event::listen_with(|event, _, _| match event {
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

/// The servers picked that this account is still in; the rest are let go,
/// as are those of an account switched from.
pub fn keep_picked(app: &mut App) {
    let rail = &mut app.rail;
    if rail.picked.is_empty() && rail.boxing.is_none() {
        return;
    }
    let servers = &app.client.state().servers;
    let listed = |id: &String| servers.iter().any(|server| server.id == *id);
    rail.picked.retain(listed);
    if let Some(before) = &mut rail.boxing {
        before.retain(listed);
    }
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
            arrivals: Vec::new(),
            ghosts: Vec::new(),
            settling: None,
            kick: None,
        }
    }

    /// The rows as the core and the layout have them now. Those that came
    /// pop in and those that went shrink away; what's held or was let go
    /// takes its place among them.
    pub fn take(&mut self, items: Vec<RailItem>) {
        let kind = |item: &RailItem| std::mem::discriminant(&item.kind);
        let same = self.items.len() == items.len()
            && self
                .items
                .iter()
                .zip(&items)
                .all(|(old, new)| old.id == new.id && kind(old) == kind(new));
        if same {
            self.items = items;
            return;
        }
        self.settling = None;
        let before = std::mem::replace(&mut self.items, items);
        self.regroup(before, crate::widgets::motion::moment());
        if let Some(drag) = &mut self.drag {
            match held_span(&self.items, &drag.id) {
                Some(held) => drag.aim = Aim::home(&held),
                None => self.drag = None,
            }
        }
    }

    /// What came and went between the rows `before` and now.
    fn regroup(&mut self, before: Vec<RailItem>, now: Instant) {
        self.arrivals.clear();
        self.ghosts.clear();
        if !lively() || before.is_empty() {
            return;
        }
        let (old_tops, new_tops) = (arranged(&before, None), arranged(&self.items, None));
        let old: HashMap<&str, usize> = indices(&before);
        let new: HashMap<&str, usize> = indices(&self.items);
        let wait = |place: usize| STAGGER * place.min(STAGGERED) as u32;
        // The folder a server is listed in, and its place there.
        let mut folder = None;
        for (index, item) in self.items.iter().enumerate() {
            let nested = matches!(item.kind, Kind::Nested { .. });
            if !nested {
                folder = matches!(item.kind, Kind::Folder { .. }).then_some(index);
            }
            if old.contains_key(item.id.as_str()) || item.kind == Kind::Divider {
                continue;
            }
            let from = folder
                .filter(|_| nested)
                .and_then(|at| Some((at, *old.get(self.items[at].id.as_str())?)));
            self.arrivals.push(Arrival {
                id: item.id.clone(),
                start: Start {
                    at: from.map_or(now, |(at, _)| now + wait(index - at - 1)),
                    from: from.map(|(_, was)| old_tops[was] - ABOVE),
                },
            });
        }
        let mut folder = None;
        for (index, item) in before.iter().enumerate() {
            let nested = matches!(item.kind, Kind::Nested { .. });
            if !nested {
                folder = matches!(item.kind, Kind::Folder { .. }).then_some(index);
            }
            if new.contains_key(item.id.as_str()) || item.kind == Kind::Divider {
                continue;
            }
            // Into the folder that closed, the last first.
            let into = folder
                .filter(|_| nested)
                .and_then(|at| new.get(before[at].id.as_str()))
                .filter(|at| matches!(self.items[**at].kind, Kind::Folder { open: false, .. }));
            let after = before[index + 1..]
                .iter()
                .take_while(|item| matches!(item.kind, Kind::Nested { .. }))
                .count();
            self.ghosts.push(Ghost {
                item: RailItem {
                    busy: Busy::default(),
                    ..item.clone()
                },
                to: into.map_or(old_tops[index], |at| new_tops[*at]),
                at: into.map_or(now, |_| now + wait(after)),
            });
        }
        // Many at once are another account's, not a change to look at.
        let came = self.arrivals.iter().filter(|it| it.start.from.is_none());
        let went = self
            .ghosts
            .iter()
            .filter(|ghost| !matches!(ghost.item.kind, Kind::Nested { .. }));
        if came.count() > CROWD || went.count() > CROWD {
            self.arrivals.retain(|it| it.start.from.is_some());
            self.ghosts.clear();
        }
    }

    /// The rows held or just let go, where they would go, and whether
    /// they're still held.
    fn arrangement(&self) -> Option<(Range<usize>, Aim, bool)> {
        let (id, aim, held) = match (&self.drag, &self.settling) {
            (Some(drag), _) if drag.moved => (&drag.id, drag.aim, true),
            (_, Some(settling)) => (&settling.id, settling.aim, false),
            _ => return None,
        };
        Some((held_span(&self.items, id)?, aim, held))
    }

    /// Lets go of `drag`: the row it goes before and the one it goes into,
    /// for the core; none when it goes back to where it was.
    fn let_go(
        &mut self,
        drag: &Drag,
        placed: &dyn Fn(&str) -> bool,
        now: Instant,
    ) -> Option<Landing> {
        let held = held_span(&self.items, &drag.id)?;
        let landing = landing(&self.items, &held, drag.aim, placed)?;
        let entered = drag
            .aim
            .into
            .or_else(|| folder_around(&self.items, &held, drag.aim.gap));
        self.kick = entered
            .and_then(|at| self.items.get(at))
            .map(|item| (item.id.clone(), now));
        self.settling = Some(Settling {
            id: drag.id.clone(),
            aim: drag.aim,
            since: now,
        });
        Some(landing)
    }
}

fn indices(items: &[RailItem]) -> HashMap<&str, usize> {
    let ids = items.iter().map(|item| item.id.as_str());
    ids.zip(0..).collect()
}

pub const WIDTH: f32 = 72.0;

/// The rail's width as shown: none in Focus Mode, which hides it.
pub fn shown(layout: &crate::layout::Layout) -> f32 {
    if layout.focus_view {
        0.0
    } else {
        WIDTH + crate::view_extras::labels_width(&layout.prefs)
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
/// The focus ring's gap round a tile: with its 2 px line it takes the room
/// left above a tile, so nothing cuts it, the first in the list and Direct
/// Messages' at the window's top edge neither.
const RING_GAP: f32 = 1.0;
const _: () = assert!(RING_GAP + 2.0 <= ABOVE, "the focus ring is cut");
/// The same, for Server Labels' names beside the tiles (`view_extras.rs`).
pub(crate) const LABEL_TOP: f32 = ABOVE;
const BELOW: f32 = 4.0;
/// Discord's colour for a folder that wasn't given one.
const FOLDER_COLOR: u32 = 0x5865f2;
/// How bright a server's picture is with nothing unread, of one with
/// something: enough to tell them apart side by side, and still legible.
const READ: f32 = 0.76;
/// Each row of a server's voice card shows this many faces at most, and
/// counts the rest.
const CARD_FACES: usize = 6;
const CARD_WIDTH: f32 = 220.0;

/// The rail's list, for scrolling it.
const LIST: &str = "rail-list";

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
    /// The one held was picked up: the pointer went far enough.
    Lift,
    /// Where it would go changed.
    Aim(Aim),
    /// What was let go at this moment had its time to settle in.
    Settled(Instant),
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

/// The rows that go with the one of this `id`: an open folder's servers
/// with it.
fn held_span(items: &[RailItem], id: &str) -> Option<Range<usize>> {
    let start = items.iter().position(|item| item.id == id)?;
    let inside = match items[start].kind {
        Kind::Folder { .. } => items[start + 1..]
            .iter()
            .take_while(|item| matches!(item.kind, Kind::Nested { .. }))
            .count(),
        _ => 0,
    };
    Some(start..start + 1 + inside)
}

/// Each row's top down the rail; with rows held, theirs is the gap open for
/// them before the row at the index given, which the others make room for.
fn arranged(items: &[RailItem], held: Option<(&Range<usize>, usize)>) -> Vec<f32> {
    let mut order: Vec<usize> = (0..items.len()).collect();
    if let Some((held, gap)) = held {
        order.retain(|index| !held.contains(index));
        let at = order
            .iter()
            .position(|index| *index >= gap)
            .unwrap_or(order.len());
        order.splice(at..at, held.clone());
    }
    let mut tops = vec![0.0; items.len()];
    let mut top = 0.0;
    for index in order {
        tops[index] = top;
        top += items[index].height(index);
    }
    tops
}

/// Whether `item` has a place in Discord's order: what BACKCORD places
/// itself (`placed`: pinned servers, hidden ones and their folder) hasn't.
fn movable(item: &RailItem, placed: &dyn Fn(&str) -> bool) -> bool {
    matches!(
        item.kind,
        Kind::Server | Kind::Folder { .. } | Kind::Nested { .. }
    ) && !placed(&item.id)
}

/// Where the rows `held` would go with their tile's middle at `y`, the rows
/// standing as `aim` has them: over the middle of another server or a
/// folder, a server goes into a folder with it, as on Discord; over its
/// upper or lower end, the gap goes to that side. Over the gap itself
/// nothing changes, so the rows never flicker between two places.
fn aim_at(
    items: &[RailItem],
    held: &Range<usize>,
    aim: Aim,
    y: f32,
    placed: &dyn Fn(&str) -> bool,
) -> Aim {
    let tops = arranged(items, Some((held, aim.gap)));
    let stays = Aim {
        gap: aim.gap,
        into: None,
    };
    let folder = matches!(items[held.start].kind, Kind::Folder { .. });
    let last_inside = matches!(items[held.start].kind, Kind::Nested { last: true, .. });
    let over = (0..items.len()).find(|index| {
        !held.contains(index)
            && y >= tops[*index]
            && y < tops[*index] + items[*index].height(*index)
    });
    let gap = match over {
        Some(index) => {
            let item = &items[index];
            if !movable(item, placed) {
                return stays;
            }
            let height = item.height(index);
            let within = y - tops[index];
            let face = height - GAP;
            // In its own folder already, it only changes place there.
            let folder_of = |at: usize| {
                items[..=at]
                    .iter()
                    .rposition(|item| matches!(item.kind, Kind::Folder { .. }))
            };
            let own = matches!(items[held.start].kind, Kind::Nested { .. })
                && matches!(item.kind, Kind::Nested { .. } | Kind::Folder { .. })
                && folder_of(index) == folder_of(held.start);
            if !folder && !own && within >= face * 0.25 && within < face * 0.75 {
                return Aim {
                    gap: aim.gap,
                    into: Some(index),
                };
            }
            let below = within >= height / 2.0;
            // A folder goes before or after another whole one, never in it.
            let around = items[..=index]
                .iter()
                .rposition(|item| !matches!(item.kind, Kind::Nested { .. }))
                .filter(|_| folder)
                .and_then(|start| held_span(items, &items[start].id));
            match around {
                Some(block) if below => block.end,
                Some(block) => block.start,
                None => index + usize::from(below),
            }
        }
        None => {
            // Past either end of what moves, or over the gap.
            let ends = |index: &usize| !held.contains(index) && movable(&items[*index], placed);
            let first = (0..items.len()).find(ends);
            let last = (0..items.len()).rfind(ends);
            match (first, last) {
                (Some(first), _) if y < 0.0 => first,
                (_, Some(last)) if y >= tops[last].max(tops[held.end - 1]) + FOLDER + GAP => {
                    last + 1
                }
                _ => return stays,
            }
        }
    };
    // Its own two sides are one place, but for a folder's last server:
    // after it is out of the folder.
    let home = held.contains(&gap) || (gap == held.end && !last_inside);
    Aim {
        gap: if home { held.start } else { gap },
        into: None,
    }
}

/// What the core is told of a drop: the server or folder it goes before
/// (none after the last), and the one it goes into a folder with.
type Landing = (Option<String>, Option<String>);

/// Where the rows `held` land let go at `aim`; none back where they were.
fn landing(
    items: &[RailItem],
    held: &Range<usize>,
    aim: Aim,
    placed: &dyn Fn(&str) -> bool,
) -> Option<Landing> {
    if let Some(into) = aim.into {
        return Some((None, Some(items.get(into)?.id.clone())));
    }
    if aim.gap == held.start {
        return None;
    }
    let before = items
        .iter()
        .enumerate()
        .skip(aim.gap)
        .find(|(index, item)| !held.contains(index) && movable(item, placed))
        .map(|(_, item)| item.id.clone());
    Some((before, None))
}

/// The open folder a server from elsewhere enters in the gap before `gap`.
fn folder_around(items: &[RailItem], held: &Range<usize>, gap: usize) -> Option<usize> {
    let nested = |index: usize| {
        items
            .get(index)
            .is_some_and(|item| matches!(item.kind, Kind::Nested { .. }))
    };
    if nested(held.start) || !nested(gap) {
        return None;
    }
    items[..gap]
        .iter()
        .rposition(|item| matches!(item.kind, Kind::Folder { .. }))
}

/// The moving icons of the servers in view, to the disk cache ahead, each
/// once a session, so they play as soon as the pointer comes. They decode
/// only then. None with Reduce Motion, which keeps them still.
pub fn moving_ahead(app: &mut App) {
    if app.layout.prefs.reduce_motion == Some(true) {
        return;
    }
    let view = app.rail.scroll;
    let mut ahead = Vec::new();
    let mut top = 0.0;
    for (index, item) in app.rail.items.iter().enumerate() {
        let at = top;
        top += item.height(index);
        if top < view.offset || at > view.offset + view.height {
            continue;
        }
        ahead.extend(
            item.icon
                .as_deref()
                .and_then(backcord_core::chat::moving_banner),
        );
    }
    ahead.retain(|url| app.icons_ahead.insert(url.clone()));
    if !ahead.is_empty() {
        app.client.dispatch(Action::PrefetchPictures(ahead));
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

    /// Its tile's side.
    fn side(&self) -> f32 {
        match self.kind {
            Kind::Folder { .. } => FOLDER,
            _ => TILE,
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
            // A video's shows once it's ready to move (`Backdrop::moving_icon`).
            .or_insert_with(|| {
                (!crate::backdrop::is_video(file))
                    .then(|| home_square(file, side))
                    .flatten()
            })
            .clone()
    });
    made.or_else(|| theme_logo(theme, side))
}

/// The DM home's own picture as [`read_home_icon`] made it ready.
struct Ready {
    file: String,
    /// When the file was written: another chosen has the same name.
    written: Option<std::time::SystemTime>,
    square: Option<image::RgbaImage>,
}

static READY: std::sync::Mutex<Option<Ready>> = std::sync::Mutex::new(None);
/// How large it's kept, at most: more than any face is drawn at.
const READY_SIDE: u32 = 512;

fn ready_home_icon() -> std::sync::MutexGuard<'static, Option<Ready>> {
    READY
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn written(file: &str) -> Option<std::time::SystemTime> {
    std::fs::metadata(file).ok()?.modified().ok()
}

/// Reads the DM home's own picture before it's drawn, off the window's
/// thread: a photo takes a tenth of a second and more to decode, which held
/// the window up at each start and each choice.
pub(crate) fn read_home_icon(file: &str) {
    if crate::backdrop::is_video(file) {
        return;
    }
    // Held while it's read, so a face drawn meanwhile waits for what's left
    // of it rather than read it again.
    let mut ready = ready_home_icon();
    *ready = Some(Ready {
        file: file.to_owned(),
        written: written(file),
        square: cut_square(file).map(|square| {
            if square.width() > READY_SIDE {
                image::imageops::resize(
                    &square,
                    READY_SIDE,
                    READY_SIDE,
                    image::imageops::FilterType::Lanczos3,
                )
            } else {
                square
            }
        }),
    });
}

/// [`read_home_icon`] on a thread of its own, as the window opens.
pub(crate) fn read_home_icon_ahead(prefs: &crate::layout::Prefs) {
    let Some(file) = prefs.home_icon.clone() else {
        return;
    };
    let spawned = std::thread::Builder::new()
        .name("backcord-home-icon".into())
        .spawn(move || read_home_icon(&file));
    if let Err(error) = spawned {
        tracing::debug!(%error, "the DM home's picture is read as it's drawn");
    }
}

/// The DM home's own picture, `side` pixels: from what was made ready, or
/// from its file.
fn home_square(file: &str, side: u32) -> Option<iced::advanced::image::Handle> {
    if side <= READY_SIDE
        && let Some(ready) = ready_home_icon().as_ref()
        && ready.file == file
        && ready.written == written(file)
    {
        return ready.square.as_ref().map(|square| fitted(square, side));
    }
    square_picture(file, side)
}

/// The picture at `file`, cut square at its middle and `side` pixels.
pub(crate) fn square_picture(file: &str, side: u32) -> Option<iced::advanced::image::Handle> {
    cut_square(file).map(|square| fitted(&square, side))
}

fn cut_square(file: &str) -> Option<image::RgbaImage> {
    let picture = image::open(file).ok()?.to_rgba8();
    let (width, height) = picture.dimensions();
    let cut = width.min(height);
    Some(
        image::imageops::crop_imm(&picture, (width - cut) / 2, (height - cut) / 2, cut, cut)
            .to_image(),
    )
}

fn fitted(square: &image::RgbaImage, side: u32) -> iced::advanced::image::Handle {
    let fitted = image::imageops::resize(square, side, side, image::imageops::FilterType::Lanczos3);
    let mut pixels = fitted.into_raw();
    crate::paint::to_native(&mut pixels);
    iced::advanced::image::Handle::from_rgba(side, side, pixels)
}

/// BACKCORD's logo, `side` pixels square, as the DM home's face: made
/// once for each size asked, so each is as sharp as its size.
pub(crate) fn home_logo(side: u32) -> Option<iced::advanced::image::Handle> {
    if crate::form::is_listing() {
        return None;
    }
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
        "discord" | "discord-light" | "discord-ash" | "discord-onyx" => logo!("discord", false),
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
    if crate::form::is_listing() {
        return None;
    }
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
    /// Muted Badges' choices (`view_extras.rs`).
    pub muted: crate::view_extras::MutedBadges,
}

impl<'a> Local<'a> {
    pub fn of(layout: &'a crate::layout::Layout) -> Self {
        Self {
            open_folders: &layout.open_folders,
            hidden: hidden_servers(&layout.prefs),
            pinned: pinned_servers(&layout.prefs),
            hidden_folder: layout.prefs.hidden_servers_folder.unwrap_or(false),
            muted: crate::view_extras::MutedBadges::of(&layout.prefs),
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
pub(crate) fn hidden_people(state: &AppState) -> HashSet<&str> {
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

/// Everyone a server's voice card counts, in its channels' order.
fn card_people<'a>(
    busy: &'a [Arc<ChatRoom>],
    hidden: &HashSet<&str>,
) -> impl Iterator<Item = &'a VoicePerson> {
    busy.iter()
        .flat_map(|room| room.people.iter())
        .filter(move |person| !hidden.contains(person.id.as_str()))
}

/// The avatars a server's voice card shows, and no others: a large
/// server's hundreds in voice aren't fetched for the few faces it has.
pub(crate) fn card_pictures<'a>(
    busy: &'a Busy,
    hidden: &HashSet<&str>,
) -> impl Iterator<Item = &'a str> {
    let sharing = card_people(&busy.0, hidden)
        .filter(|person| person.streaming)
        .take(CARD_FACES);
    card_people(&busy.0, hidden)
        .take(CARD_FACES)
        .chain(sharing)
        .filter_map(|person| person.avatar.as_deref())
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
    /// Its name to the keyboard's reader.
    name: String,
    selected: bool,
    badge: &'a str,
    /// Its speaker, and whether this account is in a call there.
    speaker: Option<(Media, bool)>,
    /// A right click on it opens its menu.
    menu: bool,
    /// What a middle click does, and the badge's own colour (Questify's).
    middle: Option<Message>,
    badge_ground: Option<Color>,
    /// Nothing unread in it: a little dimmed.
    read: bool,
    motion: Moves,
    /// Its picture, while it's the one carried.
    picture: Option<iced::advanced::image::Handle>,
}

/// What a drag does to a tile: something held over it would go into it,
/// when something last did, and whether it's the one carried.
#[derive(Clone, Copy, Default)]
struct Moves {
    into: bool,
    kicked: Option<Instant>,
    held: bool,
}

/// Whether `item` is a server or a closed folder with nothing new in it,
/// which is a little dimmed.
fn is_read(item: &RailItem) -> bool {
    let dims = matches!(
        item.kind,
        Kind::Server | Kind::Nested { .. } | Kind::Folder { open: false, .. } | Kind::Favorites
    );
    let marked = item.unread || item.selected || item.call || !item.badge.is_empty();
    dims && !marked && !item.unavailable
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

/// A row's tile's middle, from the row's corner.
fn middle(item: &RailItem) -> iced::Point {
    iced::Point::new(WIDTH / 2.0, ABOVE + item.side() / 2.0)
}

/// How tall the ground of the open folder at `index` is, down to the last of
/// what stands in it: its servers, less one carried away, and the gap open
/// in it for one carried there.
fn strip_height(
    items: &[RailItem],
    tops: &[f32],
    index: usize,
    gap: Option<(&Range<usize>, usize)>,
) -> f32 {
    let end = index
        + 1
        + items[index + 1..]
            .iter()
            .take_while(|item| matches!(item.kind, Kind::Nested { .. }))
            .count();
    let inside = |at: usize| match gap {
        Some((held, gap)) if held.contains(&at) && held.start != index => {
            // At home, or in a gap between the folder's own.
            let home = gap == held.start && (index + 1..end).contains(&at);
            home || (gap != held.start && gap > index && gap < end)
        }
        _ => (index + 1..end).contains(&at),
    };
    let last = (0..items.len())
        .filter(|at| inside(*at))
        .map(|at| tops[at])
        .fold(tops[index], f32::max);
    if last > tops[index] {
        last + TILE + 4.0 - tops[index]
    } else {
        FOLDER
    }
}

/// The faces of `people` as a server's voice card shows them.
#[cfg(test)]
pub fn voice_faces<'a>(app: &'a App, people: &[&'a VoicePerson]) -> Element<'a, Message> {
    let view = View {
        s: &app.rail,
        cx: app.ctx(),
    };
    view.faces(people)
}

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
    let mut items = rail(app.client.state(), Local::of(&app.layout));
    crate::questify::rail_tile(&mut items, app.client.state(), &app.layout.prefs);
    app.rail.take(items);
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
    // A DM folder or a category being named keeps its name as its list is left.
    if matches!(
        event,
        Event::Home | Event::Favorites | Event::Server(_) | Event::Dm(_)
    ) {
        crate::sidebar::folders::keep_name(app);
    }
    match event {
        Event::Scrolled(viewport) => {
            app.rail.scroll = Scroll::of(viewport);
            moving_ahead(app);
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
            let Some(held) = held_span(&app.rail.items, &id) else {
                return Task::none();
            };
            app.rail.settling = None;
            app.rail.drag = Some(Drag {
                id,
                moved: false,
                aim: Aim::home(&held),
            });
            return Task::none();
        }
        Event::Lift => {
            if let Some(drag) = &mut app.rail.drag {
                drag.moved = true;
            }
            return Task::none();
        }
        Event::Aim(aim) => {
            let rows = app.rail.items.len();
            if let Some(drag) = &mut app.rail.drag
                && aim.gap <= rows
                && aim.into.is_none_or(|into| into < rows)
            {
                drag.aim = aim;
            }
            return Task::none();
        }
        Event::Settled(since) => {
            let rail = &mut app.rail;
            if rail.settling.as_ref().is_some_and(|it| it.since == since) {
                rail.settling = None;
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
            let now = crate::widgets::motion::moment();
            // Let go at its own place, or off the rail, it springs back.
            let Some((before, into)) = app.rail.let_go(&drag, &|id| local.placed(id), now) else {
                return Task::none();
            };
            tracing::debug!(
                moved = drag.id,
                ?before,
                ?into,
                "a server dropped on the rail"
            );
            app.client.dispatch(Action::MoveServer {
                moved: drag.id,
                before,
                into,
            });
            let settled = Message::Rail(Event::Settled(now));
            return Task::batch([app.sync(), crate::after(SETTLES, settled)]);
        }
    }
    app.sync()
}

impl<'a> View<'a> {
    pub fn rail_view(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let viewport = self.s.scroll;
        let items = &self.s.items;
        let top: f32 = items
            .iter()
            .enumerate()
            .map(|(i, item)| item.height(i))
            .sum();
        let mut rows = Rows::new(top);
        let arrangement = self.s.arrangement();
        let dragging = matches!(arrangement, Some((_, _, true)));
        let gap = arrangement.as_ref().map(|(held, aim, _)| (held, aim.gap));
        let tops = arranged(items, gap);
        let near = |at: f32, height: f32| {
            at + height >= viewport.offset - MARGIN
                && at <= viewport.offset + viewport.height + MARGIN
        };
        // Under everything, each folder's ground, which grows as it opens.
        for (index, item) in items.iter().enumerate() {
            let Kind::Folder { open, tint, .. } = item.kind else {
                continue;
            };
            let carried = gap.is_some_and(|(held, _)| dragging && held.start == index);
            let height = if open {
                strip_height(items, &tops, index, gap)
            } else {
                FOLDER
            };
            if !near(tops[index], height) {
                continue;
            }
            let ground = Color {
                a: 0.16,
                ..hex(tint)
            };
            rows.push(
                key(&format!("ground:{}", item.id)),
                tops[index],
                height,
                stretch(
                    (tops[index], tops[index]),
                    (FOLDER, height),
                    open && !carried,
                    ground,
                    // The closed tile's own corners, which it grows from.
                    icon_radius(FOLDER_RADIUS),
                ),
            );
        }
        // Rows that went shrink away under those there.
        let now = crate::widgets::motion::moment();
        for ghost in &self.s.ghosts {
            if now.saturating_duration_since(ghost.at) > GHOSTS || !near(ghost.to, TILE) {
                continue;
            }
            let height = ghost.item.height(1);
            let row = self.rail_row(1, &ghost.item, height, Moves::default());
            let to = ghost.to - ABOVE;
            let row = drift(to, to, middle(&ghost.item))
                .shown(false)
                .start(Some(Start {
                    at: ghost.at,
                    from: None,
                }))
                .wrap(row);
            rows.push(key(&ghost.item.id), to, height + ABOVE, row);
        }
        let mut carried = None;
        for (index, item) in items.iter().enumerate() {
            let height = item.height(index);
            let held = arrangement
                .as_ref()
                .filter(|(held, _, _)| held.contains(&index));
            let leads = held.is_some_and(|(held, _, _)| held.start == index);
            let lifted = dragging && leads;
            if !lifted && !near(tops[index], height) {
                continue;
            }
            let moves = Moves {
                into: dragging
                    && arrangement
                        .as_ref()
                        .is_some_and(|(_, aim, _)| aim.into == Some(index)),
                kicked: self
                    .s
                    .kick
                    .as_ref()
                    .filter(|(id, _)| *id == item.id)
                    .map(|(_, at)| *at),
                held: lifted,
            };
            // An open folder is carried closed; what went into another
            // shrinks away into it.
            let shown = match held {
                Some((_, _, true)) => leads,
                Some((_, aim, false)) => aim.into.is_none(),
                None => true,
            };
            let to = tops[index] - ABOVE;
            // The one carried is always in view, wherever its place is.
            let at = if lifted {
                viewport.offset + viewport.height / 2.0
            } else {
                to
            };
            let arrival = self.s.arrivals.iter().find(|come| come.id == item.id);
            let row = drift(at, to, middle(item))
                .shown(shown)
                .quiet(dragging)
                .start(arrival.map(|come| come.start))
                .lifted(self.lifted(item))
                .wrap(self.rail_row(index, item, height, moves));
            // Each row reaches above its tile for the call speaker.
            let row = (key(&item.id), at, height + ABOVE, row);
            if lifted {
                carried = Some(row);
            } else {
                rows.push(row.0, row.1, row.2, row.3);
            }
        }
        if let Some((key, at, height, row)) = carried {
            rows.push(key, at, height, row);
        }
        // Always in it, so the rows keep their state as a drag starts.
        let mut rows = mouse_area(rows);
        if dragging {
            rows = rows.interaction(iced::mouse::Interaction::Grabbing);
        }
        let rows: Element<'a, Message> = rows.into();
        // Tiles that only pass under the pointer say nothing.
        let list = crate::widgets::Settle::with(
            scroll_view(rows)
                .id(LIST)
                .on_scroll(|viewport| Message::Rail(Event::Scrolled(viewport)))
                .height(Length::Fill),
            |message| match message {
                Message::Rail(Event::Scrolled(viewport)) => Some(viewport),
                _ => None,
            },
            |message| match message {
                Message::Rail(Event::Point(id, entered)) => Some(crate::widgets::Pointed {
                    of: crate::app::key(id),
                    entered: *entered,
                }),
                _ => None,
            },
            0.0,
        );
        // Something carried to the rail's ends scrolls it.
        let list: Element<'a, Message> =
            backcord_iced_kit::widgets::marquee::edge_scroll(list, dragging);
        // A box dragged from the rail's margins, or anywhere with Ctrl,
        // picks the servers it touches.
        let list =
            backcord_iced_kit::widgets::marquee::Marquee::new(list, theme.accent, |area, done| {
                Message::Rail(Event::Boxed(area, done))
            })
            .forced(self.cx.modifiers.control());
        let line = container(bar(theme.outline, 32, 1)).center_x(WIDTH);
        // Server Labels: the names beside the tiles widen the rail.
        let across = WIDTH + crate::view_extras::labels_width(&self.cx.layout.prefs);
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
            // The focus ring's round Direct Messages.
            top: ABOVE,
            bottom: 12.0,
            ..Padding::ZERO
        }))
        .width(across)
        .height(Length::Fill)
        .into()
    }

    /// What its row needs to be picked up, while `item` is held down.
    fn lifted(self, item: &RailItem) -> Option<Lifted<'a, Message>> {
        let drag = self.s.drag.as_ref().filter(|drag| drag.id == item.id)?;
        let items = &self.s.items;
        let held = held_span(items, &drag.id)?;
        let (aim, layout) = (drag.aim, self.cx.layout);
        Some(Lifted {
            moved: drag.moved,
            tucked: drag.moved && aim.into.is_some(),
            start: Message::Rail(Event::Lift),
            aim: Box::new(move |middle, outside| {
                let local = Local::of(layout);
                let placed = |id: &str| local.placed(id);
                let next = if outside || placed(&items[held.start].id) {
                    Aim::home(&held)
                } else {
                    aim_at(items, &held, aim, middle, &placed)
                };
                (next != aim).then_some(Message::Rail(Event::Aim(next)))
            }),
        })
    }

    /// The DM home: the app's logo, as Discord puts its own there.
    fn home_tile(self) -> Element<'a, Message> {
        let home = &self.s.home;
        let pointed = self.cx.pointed.rail.as_deref() == Some("");
        let lit = home.selected || pointed;
        let still = || {
            home_face(
                &self.cx.layout.prefs,
                self.cx.themes.chosen_id(),
                TILE as u32,
            )
        };
        let face: Element<'a, Message> = match self.cx.backdrop.moving_icon(TILE, self.cx.plays) {
            Some(moving) => moving,
            None => match still() {
                // The logo alone, on no ground.
                Some(logo) => container(Pic::square(logo, TILE)).center(TILE).into(),
                None => self.glyph_tile(Icon::Logo, lit),
            },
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
            name: backcord_iced_kit::i18n::tr("Direct messages").to_owned(),
            selected: home.selected,
            badge: if typing && home.badge.is_empty() {
                "•••"
            } else {
                &home.badge
            },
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
            .and_then(|url| self.cx.sharp_picture(url, side, true))
        {
            // A moving icon plays while pointed at, as Discord's.
            let square = iced::Size::new(TILE, TILE);
            // Whatever Messages' Animate choice is, which is of GIFs, emoji
            // and stickers; only Reduce Motion keeps it still.
            let cx = crate::ctx::Ctx {
                plays: self.cx.layout.prefs.reduce_motion != Some(true),
                ..self.cx
            };
            let moving = (self.cx.pointed.rail.as_deref() == Some(item.id.as_str()))
                .then(|| {
                    item.icon
                        .as_deref()
                        .and_then(backcord_core::chat::moving_banner)
                })
                .flatten()
                .and_then(|url| {
                    let at = iced::Rectangle::with_size(square);
                    cx.moving(&url, square, at, true)
                });
            if let Some(moving) = moving {
                return moving
                    .forever()
                    .still(Some(picture))
                    .radius(icon_radius(RADIUS))
                    .opacity(opacity)
                    .into();
            }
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
        let read = if is_read(item) && !lit { READ } else { 1.0 };
        let (ground, ink) = (
            crate::style::faded(ground, opacity),
            crate::style::faded(ink, opacity * read),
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
                .and_then(|url| self.cx.sharp_picture(url, SMALL as u32, true))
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

    fn rail_row(
        self,
        index: usize,
        item: &'a RailItem,
        height: f32,
        motion: Moves,
    ) -> Element<'a, Message> {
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
            name: item.name.clone(),
            selected: item.selected,
            badge: if open_folder { "" } else { &item.badge },
            speaker: item
                .media
                .filter(|_| !open_folder)
                .map(|media| (media, item.call)),
            menu: !matches!(item.kind, Kind::Add | Kind::Quests | Kind::Explore)
                || (questify && item.kind == Kind::Quests),
            middle: (questify && item.kind == Kind::Quests)
                .then(|| Message::Questify(crate::questify::Event::Click(1))),
            badge_ground: (item.kind == Kind::Quests)
                .then(|| crate::questify::badge_color(&self.cx.layout.prefs))
                .flatten(),
            read: is_read(item),
            motion,
            picture: item
                .icon
                .as_deref()
                .filter(|_| motion.held)
                .and_then(|url| self.cx.sharp_picture(url, TILE as u32, true)),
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
        let face = crate::colour_labels::dotted(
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
        let label = crate::view_extras::server_label(self.cx, item, side, message.clone());
        let cell = self.tile_cell(item.id.clone(), tip, face, (side, ABOVE), marks, message);
        let tile = container(cell).width(WIDTH).height(height + ABOVE);
        match label {
            Some(label) => iced::widget::row![tile, label].into(),
            None => tile.into(),
        }
    }

    /// A tile of `side` in its cell across the rail, `above` px under the
    /// cell's top: the tile under the pointer's watch, its badge and speaker, its tooltip.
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
        let face = Tile {
            radius: icon_radius(if side == FOLDER {
                FOLDER_RADIUS
            } else {
                RADIUS
            }),
            accent: theme.accent,
            bright: if marks.read { READ } else { 1.0 },
            into: marks.motion.into,
            knocked: marks.motion.kicked,
            held: marks.motion.held,
            picture: marks.picture,
            card: None,
        }
        .wrap(face);
        let mut layers = stack![];
        // A key opens at once what a press holds until it's let go.
        let opens = match &message {
            Message::Rail(Event::Press(id)) if side == FOLDER => {
                Message::Rail(Event::Folder(id.clone()))
            }
            Message::Rail(Event::Press(id)) => Message::Rail(Event::Server(id.clone())),
            other => other.clone(),
        };
        let role = Role::Row {
            list: Listed::Servers,
            selected: marks.selected,
        };
        let keys =
            press(marks.name, role, theme.text, Some(opens)).round(icon_radius(RADIUS), RING_GAP);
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
        let tile = tooltip(keys.wrap(tile), tip, tooltip::Position::Right)
            .gap(8)
            .snap_within_viewport(true);
        layers = layers.push(controls::placed(tile, left, above));
        // Always there, so it pops as its count comes and changes.
        let count: Element<'a, Message> = match marks.badge_ground {
            _ if marks.badge.is_empty() => Space::new().into(),
            Some(ground) => tinted_pill(theme, marks.badge, ground),
            None => count_pill(theme, marks.badge, RAIL_COUNT, Some(theme.rail)),
        };
        let counts = if marks.badge.is_empty() {
            0
        } else {
            key(marks.badge)
        };
        // Its right and bottom edges 4 px past the tile's.
        layers = layers.push(
            container(bounce(count, counts))
                .width(left + side + BELOW)
                .height(above + side + BELOW)
                .align_x(Alignment::End)
                .align_y(Alignment::End),
        );
        if let Some((media, joined)) = marks.speaker {
            layers = layers.push(controls::placed(
                self.speaker(media, joined),
                left + side + 3.0 - 20.0,
                above - 3.0,
            ));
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

    /// A server's tooltip while people are in its voice channels, as
    /// Discord's: its name, then everyone in voice in one row after a
    /// speaker, and those sharing a screen in one after a screen, the first
    /// [`CARD_FACES`] faces each and how many more.
    fn voice_card(self, name: Cow<'a, str>, busy: &'a [Arc<ChatRoom>]) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let hidden = hidden_people(self.cx.state);
        let mut card = column![text(name).size(14).font(BOLD).color(theme.text)]
            .spacing(8)
            .width(CARD_WIDTH);
        let people: Vec<&'a VoicePerson> = card_people(busy, &hidden).collect();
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
        // A step from the card's own colour in every theme: the raised ground
        // is the card's in some, and near black in others.
        let (ring, ink) = (theme.tooltip, theme.text);
        let ground = crate::style::faded(ink, 0.16);
        let shown = people.len().min(CARD_FACES);
        let more = people.len() - shown;
        let count = shown + usize::from(more > 0);
        let mut layers = stack![Space::new().width(count as f32 * 20.0 + 6.0).height(26)];
        for (index, person) in people.iter().take(shown).enumerate() {
            layers = layers.push(controls::placed(
                container(
                    // On a ground: an avatar with see-through parts, or all
                    // of it, is a face still, not a hole in the card.
                    container(self.cx.avatar(
                        person.avatar.as_deref(),
                        &person.name,
                        22.0,
                        11.0,
                        1.0,
                    ))
                    .center(22)
                    .style(move |_| rounded(ground, 11)),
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
                        text(format!("+{}", more.min(99)))
                            .size(10)
                            .font(BOLD)
                            .color(ink)
                            .wrapping(iced::widget::text::Wrapping::None),
                    )
                    .center(22)
                    .style(move |_| rounded(ground, 11)),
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

    use super::{
        ABOVE, Aim, Busy, CROWD, Drag, FOLDER, GAP, Kind, Rail, RailItem, STAGGER, TILE, aim_at,
        arranged, held_span, is_read, landing, strip_height,
    };

    fn item(id: &str, kind: Kind) -> RailItem {
        RailItem {
            id: id.into(),
            name: id.into(),
            icon: None,
            kind,
            selected: false,
            unread: false,
            badge: String::new(),
            call: false,
            media: None,
            busy: Busy::default(),
            unavailable: false,
        }
    }

    fn folder(id: &str, open: bool) -> RailItem {
        let kind = Kind::Folder {
            open,
            tint: 0,
            preview: vec![],
        };
        item(id, kind)
    }

    fn nested(id: &str, last: bool) -> RailItem {
        item(id, Kind::Nested { tint: 0, last })
    }

    /// Add a server, a, an open folder with b and c, d.
    fn rows() -> Vec<RailItem> {
        vec![
            item("+", Kind::Add),
            item("a", Kind::Server),
            folder("folder", true),
            nested("b", false),
            nested("c", true),
            item("d", Kind::Server),
        ]
    }

    /// Carries `id` to each of `stops` in turn, given as a row and how far
    /// down its tile, as the rows stand then.
    fn carry(items: &[RailItem], id: &str, stops: &[(usize, f32)]) -> Aim {
        let held = held_span(items, id).expect("listed");
        let mut aim = Aim::home(&held);
        for (row, down) in stops {
            let tops = arranged(items, Some((&held, aim.gap)));
            let y = tops[*row] + down * (items[*row].height(*row) - GAP);
            aim = aim_at(items, &held, aim, y, &|_| false);
        }
        aim
    }

    fn lands(items: &[RailItem], id: &str, stops: &[(usize, f32)]) -> Option<super::Landing> {
        let held = held_span(items, id).expect("listed");
        landing(items, &held, carry(items, id, stops), &|_| false)
    }

    #[test]
    fn a_carried_server_opens_its_gap_or_goes_into_what_its_over() {
        let items = rows();
        let before = |id: &str| Some((Some(id.to_owned()), None));
        let into = |id: &str| Some((None, Some(id.to_owned())));
        assert_eq!(lands(&items, "a", &[(5, 0.5)]), into("d"));
        assert_eq!(lands(&items, "a", &[(2, 0.5)]), into("folder"));
        assert_eq!(lands(&items, "a", &[(5, 0.1)]), before("d"));
        assert_eq!(lands(&items, "a", &[(5, 0.95)]), Some((None, None)), "last");
        assert_eq!(lands(&items, "d", &[(1, 0.1)]), before("a"));
        assert_eq!(
            lands(&items, "d", &[(3, 0.95)]),
            before("c"),
            "in the folder"
        );
        assert_eq!(
            lands(&items, "c", &[(3, 0.3)]),
            before("b"),
            "only moved in its own folder"
        );
        assert_eq!(lands(&items, "a", &[(0, 0.5)]), None, "Add takes nothing");
        // Its gap opened, over the gap nothing changes.
        let aim = carry(&items, "a", &[(5, 0.95)]);
        let held = held_span(&items, "a").expect("a");
        let gap = arranged(&items, Some((&held, aim.gap)))[1] + TILE / 2.0;
        assert_eq!(aim_at(&items, &held, aim, gap, &|_| false), aim);
        // And back over its own place it goes home.
        assert_eq!(lands(&items, "a", &[(5, 0.95), (2, 0.05)]), None);
    }

    #[test]
    fn a_folders_last_server_leaves_it_and_a_folder_goes_into_none() {
        let items = rows();
        let leaves = lands(&items, "c", &[(5, 0.1)]);
        assert_eq!(leaves, Some((Some("d".to_owned()), None)));
        let mut items = rows();
        items.push(folder("other", false));
        assert_eq!(held_span(&items, "folder"), Some(2..5));
        let over = |row, down| lands(&items, "other", &[(row, down)]);
        assert_eq!(over(1, 0.4), Some((Some("a".to_owned()), None)));
        let block = Some((Some("folder".to_owned()), None));
        assert_eq!(over(2, 0.4), block);
        assert_eq!(over(3, 0.2), block, "before the whole folder");
        assert_eq!(over(4, 0.9), Some((Some("d".to_owned()), None)));
    }

    #[test]
    fn what_backcord_places_itself_takes_no_drop() {
        let items = rows();
        let held = held_span(&items, "a").expect("a");
        let tops = arranged(&items, None);
        let home = Aim::home(&held);
        let over = tops[5] + TILE / 2.0;
        assert_eq!(aim_at(&items, &held, home, over, &|id| id == "d"), home);
    }

    #[test]
    fn a_folders_ground_reaches_what_stands_in_it() {
        let items = rows();
        let height = |id: &str, gap: Option<usize>| {
            let held = held_span(&items, id).expect("listed");
            let gap = gap.map(|gap| (&held, gap));
            strip_height(&items, &arranged(&items, gap), 2, gap)
        };
        let whole = height("a", None);
        assert_eq!(whole, FOLDER + 4.0 + 2.0 * TILE + GAP + 4.0);
        assert_eq!(
            height("a", Some(4)),
            whole + TILE + GAP,
            "room for one more"
        );
        assert!(height("c", Some(5)) < whole, "one leaves");
        assert_eq!(height("c", Some(4)), whole, "at home");
    }

    #[test]
    fn a_folders_servers_unfold_from_it_and_fold_back_one_after_another() {
        use backcord_iced_kit::widgets::motion;
        let closed = || {
            vec![
                item("a", Kind::Server),
                folder("folder", false),
                item("d", Kind::Server),
            ]
        };
        let open = || {
            vec![
                item("a", Kind::Server),
                folder("folder", true),
                nested("b", false),
                nested("c", true),
                item("d", Kind::Server),
            ]
        };
        let mut rail = Rail::new(600.0);
        rail.take(closed());
        rail.take(open());
        assert!(
            rail.arrivals.is_empty(),
            "at once without Phoenix animations"
        );
        rail.take(closed());
        motion::set_phoenix(true);
        rail.take(open());
        let [b, c] = &rail.arrivals[..] else {
            panic!("two came: {:?}", rail.arrivals);
        };
        let from = Some(TILE + GAP - ABOVE);
        assert_eq!((b.start.from, c.start.from), (from, from), "their folder");
        assert_eq!(c.start.at - b.start.at, STAGGER);
        rail.take(closed());
        let [b, c] = &rail.ghosts[..] else {
            panic!("two went: {:?}", rail.ghosts);
        };
        assert_eq!((b.to, c.to), (TILE + GAP, TILE + GAP));
        assert_eq!(b.at - c.at, STAGGER, "the last first");
        // A server joined pops in where it is; another account's are there.
        let mut joined = closed();
        joined.push(item("e", Kind::Server));
        rail.take(joined);
        assert_eq!(rail.arrivals.len(), 1);
        assert_eq!(rail.arrivals[0].start.from, None);
        let others = (0..=CROWD).map(|index| item(&format!("other{index}"), Kind::Server));
        rail.take(others.collect());
        motion::set_phoenix(false);
        assert!(rail.arrivals.is_empty() && rail.ghosts.is_empty());
    }

    #[test]
    fn what_was_let_go_waits_there_for_the_cores_order() {
        let mut rail = Rail::new(600.0);
        rail.take(rows());
        let aim = carry(&rail.items, "a", &[(5, 0.95)]);
        let drag = Drag {
            id: "a".into(),
            moved: true,
            aim,
        };
        let now = std::time::Instant::now();
        assert_eq!(rail.let_go(&drag, &|_| false, now), Some((None, None)));
        assert_eq!(rail.arrangement(), Some((1..2, aim, false)));
        let mut marked = rows();
        marked[5].unread = true;
        rail.take(marked);
        assert!(rail.arrangement().is_some(), "a mark isn't the order");
        let mut moved = rows();
        let a = moved.remove(1);
        moved.push(a);
        rail.take(moved);
        assert_eq!(rail.arrangement(), None);
        // Held as the rows change, it's carried from its new place.
        rail.drag = Some(drag);
        rail.take(rows());
        assert_eq!(rail.arrangement(), Some((1..2, Aim::home(&(1..2)), true)));
        rail.take(vec![item("d", Kind::Server)]);
        assert!(rail.drag.is_none(), "it's gone");
    }

    #[test]
    fn only_a_server_with_nothing_new_is_dimmed() {
        let server = || item("a", Kind::Server);
        assert!(is_read(&server()));
        let marks: [fn(&mut RailItem); 4] = [
            |item| item.unread = true,
            |item| item.selected = true,
            |item| item.call = true,
            |item| item.badge = "3".into(),
        ];
        for mark in marks {
            let mut marked = server();
            mark(&mut marked);
            assert!(!is_read(&marked), "{marked:?}");
        }
        assert!(!is_read(&item("+", Kind::Add)));
    }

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
