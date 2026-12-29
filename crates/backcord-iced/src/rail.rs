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

mod home_icon;
mod items;
mod view;

pub use home_icon::LOGO;
pub(crate) use home_icon::{
    app_logo, forget_home_icon, home_face, read_home_icon, read_home_icon_ahead, square_picture,
};
#[cfg(test)]
pub(crate) use home_icon::{home_logo, theme_logo};
pub use items::{HIDDEN, Local, hidden_servers, home, pinned_servers, rail, server_initials};
pub(crate) use items::{card_pictures, hidden_people};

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
    /// The workspaces' buttons under the DM home (`place_tools.rs`).
    pub spaces: Vec<crate::place_tools::Space>,
    /// A workspace was just chosen: however many rows come and go, they
    /// move, as another account's don't.
    pub regrouping: bool,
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
            spaces: Vec::new(),
            regrouping: false,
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
        let stagger = crate::widgets::motion::lasts(STAGGER);
        let wait = |place: usize| stagger * place.min(STAGGERED) as u32;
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
        if !self.regrouping && (came.count() > CROWD || went.count() > CROWD) {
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

/// The rail's width as shown: none where the conversation is alone.
pub fn shown(layout: &crate::layout::Layout) -> f32 {
    if crate::conversation::hides_channels(layout) {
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
            // Ctrl and Shift add to what's picked; a drag or a menu has its
            // own use for the click. This may come before the drop itself.
            if app.modifiers.control()
                || app.modifiers.shift()
                || app.rail.drag.is_some()
                || app.sidebar.dragging()
                || app.sidebar.dm_moving.is_some()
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

    /// The rail lists fewer servers than the account has while Hide Servers,
    /// Workspaces or Server Hours leave some out (x, y, z): a drag there
    /// still gives Discord every one, in its order.
    #[test]
    fn a_drag_among_the_servers_listed_keeps_the_places_of_those_left_out() {
        use backcord_core::backcord_discord::settings::{Folder, ListChange};
        let entry = |id: &str, servers: &[&str]| Folder {
            id: id.into(),
            servers: servers.iter().map(|id| (*id).to_owned()).collect(),
            ..Folder::default()
        };
        let whole = [
            entry("", &["a"]),
            entry("", &["x"]),
            entry("folder", &["y", "b", "c"]),
            entry("", &["z"]),
            entry("", &["d"]),
        ];
        let dropped = |moved: &str, gap: usize| {
            let items = rows();
            let held = held_span(&items, moved).expect("listed");
            let aim = Aim { gap, into: None };
            let (before, _) = landing(&items, &held, aim, &|_| false).expect("a place");
            let change = ListChange::Move {
                moved: moved.into(),
                before,
            };
            change.apply(&whole).expect("a change")
        };
        // d before a: x, y and z stay where they were.
        let first = [
            entry("", &["d"]),
            entry("", &["a"]),
            entry("", &["x"]),
            entry("folder", &["y", "b", "c"]),
            entry("", &["z"]),
        ];
        assert_eq!(dropped("d", 1), first);
        // a after the last one listed.
        let last = [
            entry("", &["x"]),
            entry("folder", &["y", "b", "c"]),
            entry("", &["z"]),
            entry("", &["d"]),
            entry("", &["a"]),
        ];
        assert_eq!(dropped("a", 6), last);
        // Into the open folder, before c, past y which isn't listed.
        let inside = [
            entry("", &["x"]),
            entry("folder", &["y", "b", "a", "c"]),
            entry("", &["z"]),
            entry("", &["d"]),
        ];
        assert_eq!(dropped("a", 4), inside);
        // The folder, whole.
        let folder = [
            entry("folder", &["y", "b", "c"]),
            entry("", &["a"]),
            entry("", &["x"]),
            entry("", &["z"]),
            entry("", &["d"]),
        ];
        assert_eq!(dropped("folder", 1), folder);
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
