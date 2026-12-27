//! My Channel Order (`settings/pages/place_tools_page.rs`, off unless turned
//! on): an order of a server's channels and categories of one's own, on this
//! computer alone. Nothing here is ever sent to Discord. A server's menu
//! starts arranging ([`Mode`]): the list then shows its categories and
//! channels alone, each dragged on the springs of the DMs and the server
//! rail (`sidebar/own_order.rs`), under a line that says who sees it, until
//! Done. What's kept is ids, by server, with these plug-ins' other settings.
//!
//! The core goes on knowing the server's order alone: a channel's
//! permissions, its muting and its real category stay the server's, whatever
//! it's listed under here ([`Placed`]). So a real move, worked out from the
//! list, waits for the server's order to be back (`arrange.rs`).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash as _, Hasher as _};

use backcord_core::{
    application::{Action, AppState, ListedCategory, Navigation},
    chat::ChatRoom,
};
use backcord_iced_kit::i18n::{tf, tr};
use iced::{Subscription, Task};
use serde::{Deserialize, Serialize};

use crate::{
    app::{App, Message},
    controls::Check,
    layout::Prefs,
    menus::{MenuAct, MenuRow},
    pictures::Icon,
    settings::place_tools_page::{ORDER, PlaceTools, is_on, text},
    sidebar::SideRow,
};

/// A server's order of one's own, by Discord's own ids. What it doesn't
/// name follows the server's.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OwnOrder {
    /// Its categories, once one was moved.
    pub categories: Vec<String>,
    /// The channels of the categories something was moved in.
    pub channels: Vec<String>,
    /// The channels listed under another category than the server's, and
    /// which; an empty one is outside any.
    pub elsewhere: BTreeMap<String, String>,
}

/// Where in its category something goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum At {
    First,
    /// After the channel, or for a category after the category, with this
    /// room id.
    After(String),
    Last,
}

/// Where what's held goes: for a channel, in which category, by room id
/// (empty for outside any), which a category held doesn't say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spot {
    pub group: String,
    pub at: At,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// A channel or category was picked up, by room id.
    Take(String),
    /// What's held goes here, and the others make room.
    Over(Spot),
    /// It's out of the list: back to where it was.
    Home,
    /// It was let go: the order is kept.
    Drop,
    /// Escape, or the window left: it's as before it was picked up.
    Cancel,
    /// The arranging ends; the order stays.
    Done,
    /// The server's order again, and the order that was back.
    Back,
    Undo,
}

/// A server's channels being arranged.
#[derive(Clone, Debug, Default)]
pub struct Mode {
    pub server: String,
    pub order: OwnOrder,
    pub held: Option<Held>,
    /// The order put away by the last Back.
    pub undo: Option<OwnOrder>,
}

/// What's held, and the order there was.
#[derive(Clone, Debug)]
pub struct Held {
    pub id: String,
    pub category: bool,
    before: OwnOrder,
}

impl Mode {
    /// Whether the category `id` is held: its channels go with it.
    pub fn holds_category(&self, id: &str) -> bool {
        self.held
            .as_ref()
            .is_some_and(|held| held.category && held.id == id)
    }

    /// Whether the channel `id` is held.
    pub fn holds_room(&self, id: &str) -> bool {
        self.held
            .as_ref()
            .is_some_and(|held| !held.category && held.id == id)
    }

    pub fn holds(&self, row: &SideRow) -> bool {
        match row {
            SideRow::Heading { fold, .. } => self.holds_category(fold),
            SideRow::Room(room) => self.holds_room(&room.id),
            _ => false,
        }
    }

    /// Whether what's held left its place.
    pub fn strayed(&self) -> bool {
        self.held
            .as_ref()
            .is_some_and(|held| held.before != self.order)
    }

    /// Whether the channel `id` is listed under another category than the
    /// server's.
    pub fn elsewhere(&self, id: &str) -> bool {
        self.order.elsewhere.contains_key(short(id))
    }
}

/// Discord's own id at the end of a room's.
fn short(id: &str) -> &str {
    id.rsplit(':').next().unwrap_or(id)
}

/// Where something goes: by its place in the order kept, and after it those
/// the order doesn't name.
type Rank = (usize, usize);

/// Ranks ids told in the server's order: one the order kept doesn't name
/// goes right after the one before it.
struct Ranks<'a> {
    places: HashMap<&'a str, usize>,
    last: Rank,
}

impl<'a> Ranks<'a> {
    fn of(kept: &'a [String]) -> Self {
        Self {
            places: kept.iter().map(String::as_str).zip(1..).collect(),
            last: (0, 0),
        }
    }

    fn known(&self, id: &str) -> Rank {
        (self.places.get(id).copied().unwrap_or(usize::MAX), 0)
    }

    fn next(&mut self, id: &str) -> Rank {
        self.last = match self.places.get(id) {
            Some(&place) => (place, 0),
            None => (self.last.0, self.last.1 + 1),
        };
        self.last
    }
}

/// A server's channels and categories as an [`OwnOrder`] puts them.
pub struct Placed<'a> {
    pub categories: Vec<ListedCategory>,
    /// Each channel in order, by room id, with its category: 0 outside any,
    /// else one past its place in `categories`.
    pub order: Vec<(&'a str, usize)>,
    /// Each one's category and place in `order`.
    places: HashMap<&'a str, (usize, usize)>,
}

impl<'a> Placed<'a> {
    pub fn new(
        order: &OwnOrder,
        state: &'a AppState,
        server: &str,
        categories: &[ListedCategory],
    ) -> Self {
        let channels: HashSet<&str> = state
            .servers
            .iter()
            .find(|known| known.id == server)
            .map(|known| known.channels.iter().map(String::as_str).collect())
            .unwrap_or_default();
        let rooms: Vec<&'a ChatRoom> = state
            .rooms
            .iter()
            .map(|room| &**room)
            .filter(|room| room.parent.is_none() && channels.contains(room.id.as_str()))
            .collect();
        let mut listed = categories.to_vec();
        // One this account can't see but for a channel in it goes before
        // the category of the next channel, as on the server.
        for (at, room) in rooms.iter().enumerate() {
            if let Some(id) = room.category_id.as_deref()
                && !listed.iter().any(|category| category.id == id)
            {
                let next = rooms[at + 1..].iter().find_map(|room| {
                    let id = room.category_id.as_deref()?;
                    listed.iter().position(|category| category.id == id)
                });
                let category = ListedCategory {
                    id: id.to_owned(),
                    name: room.category.clone(),
                    empty: false,
                };
                listed.insert(next.unwrap_or(listed.len()), category);
            }
        }
        let mut ranks = Ranks::of(&order.categories);
        let mut ranked: Vec<(Rank, ListedCategory)> = listed
            .into_iter()
            .map(|category| (ranks.next(short(&category.id)), category))
            .collect();
        ranked.sort_by_key(|(rank, _)| *rank);
        let mut categories: Vec<ListedCategory> =
            ranked.into_iter().map(|(_, category)| category).collect();

        let groups: HashMap<&str, usize> = categories
            .iter()
            .map(|category| short(&category.id))
            .zip(1..)
            .collect();
        let mut ranks = Ranks::of(&order.channels);
        let mut last = None;
        let mut left = HashSet::new();
        let mut ranked: Vec<(usize, Rank, &'a str)> = Vec::with_capacity(rooms.len());
        for room in rooms {
            let id = short(&room.id);
            let home = room
                .category_id
                .as_deref()
                .and_then(|id| groups.get(short(id)).copied())
                .unwrap_or(0);
            if last.replace(home) != Some(home) {
                ranks.last = (0, 0);
            }
            let group = match order.elsewhere.get(id) {
                Some(to) if to.is_empty() => 0,
                // Back home once the category it was put in is gone.
                Some(to) => groups.get(to.as_str()).copied().unwrap_or(home),
                None => home,
            };
            let rank = if group == home {
                ranks.next(id)
            } else {
                left.insert(home);
                ranks.known(id)
            };
            ranked.push((group, rank, room.id.as_str()));
        }
        ranked.sort_by_key(|&(group, rank, _)| (group, rank));
        let filled: HashSet<usize> = ranked.iter().map(|(group, ..)| *group).collect();
        for (group, category) in (1..).zip(&mut categories) {
            category.empty = !filled.contains(&group) && (category.empty || left.contains(&group));
        }
        Self {
            places: ranked
                .iter()
                .enumerate()
                .map(|(place, (group, _, id))| (*id, (*group, place)))
                .collect(),
            order: ranked
                .into_iter()
                .map(|(group, _, id)| (id, group))
                .collect(),
            categories,
        }
    }

    /// Whether both list the same in the same order.
    fn same(&self, other: &Placed<'_>) -> bool {
        self.order == other.order
            && self
                .categories
                .iter()
                .map(|category| &category.id)
                .eq(other.categories.iter().map(|category| &category.id))
    }

    /// A channel's place, or a thread's channel's.
    fn place(&self, room: &ChatRoom) -> Option<(usize, usize)> {
        let id = room.parent.as_deref().unwrap_or(&room.id);
        self.places.get(id).copied()
    }

    /// Puts a server's channels in order, each with its threads after it, as
    /// they come.
    pub fn sort(&self, listed: &mut [&ChatRoom]) {
        listed.sort_by_key(|room| self.place(room).map_or(usize::MAX, |(_, place)| place));
    }

    /// The category a channel is listed under: its room id and name.
    pub fn category<'s>(&'s self, room: &'s ChatRoom) -> (Option<&'s str>, &'s str) {
        match self.place(room) {
            Some((0, _)) => (None, ""),
            Some((group, _)) => {
                let category = &self.categories[group - 1];
                (Some(&category.id), &category.name)
            }
            None => (room.category_id.as_deref(), &room.category),
        }
    }
}

/// `ids` with `id` where `at` says.
fn put(ids: &mut Vec<String>, id: &str, at: &At) {
    let to = match at {
        At::First => 0,
        At::After(other) => ids
            .iter()
            .position(|known| known == short(other))
            .map_or(ids.len(), |place| place + 1),
        At::Last => ids.len(),
    };
    ids.insert(to, id.to_owned());
}

impl OwnOrder {
    /// This order with the category `id` at `at`.
    fn category_moved(&self, id: &str, at: &At, placed: &Placed<'_>) -> Self {
        let id = short(id);
        let mut categories: Vec<String> = placed
            .categories
            .iter()
            .map(|category| short(&category.id))
            .filter(|known| *known != id)
            .map(str::to_owned)
            .collect();
        put(&mut categories, id, at);
        Self {
            categories,
            ..self.clone()
        }
    }

    /// This order with the channel `id`, which the server lists under
    /// `home` (empty outside any), at `spot`. None if its category is gone.
    fn channel_moved(
        &self,
        id: &str,
        home: &str,
        spot: &Spot,
        placed: &Placed<'_>,
    ) -> Option<Self> {
        let group = if spot.group.is_empty() {
            0
        } else {
            let mut categories = placed.categories.iter();
            categories.position(|category| category.id == spot.group)? + 1
        };
        let id = short(id);
        // The category it goes in is told whole; the others stay as told.
        let mut told: Vec<String> = placed
            .order
            .iter()
            .filter(|(_, of)| *of == group)
            .map(|(known, _)| short(known))
            .filter(|known| *known != id)
            .map(str::to_owned)
            .collect();
        put(&mut told, id, &spot.at);
        let there: HashSet<&str> = placed.order.iter().map(|(known, _)| short(known)).collect();
        let again: HashSet<&str> = told.iter().map(String::as_str).collect();
        let mut channels: Vec<String> = self
            .channels
            .iter()
            .filter(|known| there.contains(known.as_str()) && !again.contains(known.as_str()))
            .cloned()
            .collect();
        channels.extend(told);
        let mut elsewhere = self.elsewhere.clone();
        elsewhere.retain(|known, _| there.contains(known.as_str()));
        if short(&spot.group) == short(home) {
            elsewhere.remove(id);
        } else {
            elsewhere.insert(id.to_owned(), short(&spot.group).to_owned());
        }
        Some(Self {
            categories: self.categories.clone(),
            channels,
            elsewhere,
        })
    }
}

/// Where what's held goes with its middle at `middle` down the list: the
/// gap whose own middle is nearest, so a row that made room for it never
/// takes it back. None while that's where it is.
pub fn aim(rows: &[SideRow], held: &Held, middle: f32) -> Option<Spot> {
    let is_held = |row: &SideRow| match row {
        SideRow::Heading { fold, .. } => held.category && *fold == held.id,
        SideRow::Room(room) => !held.category && room.id == held.id,
        _ => false,
    };
    let now = rows.iter().position(is_held)?;
    let half = rows[now].height() / 2.0;
    let others: Vec<&SideRow> = rows.iter().filter(|row| !is_held(row)).collect();
    let heading = |row: &SideRow| matches!(row, SideRow::Heading { .. });
    let mut top = 0.0;
    let mut nearest: Option<(f32, usize)> = None;
    for gap in 0..=others.len() {
        // A category goes before another, or last.
        if !held.category || others.get(gap).is_none_or(|row| heading(row)) {
            let away = (top + half - middle).abs();
            if nearest.is_none_or(|(least, _)| away < least) {
                nearest = Some((away, gap));
            }
        }
        top += others.get(gap).map_or(0.0, |row| row.height());
    }
    let (_, gap) = nearest?;
    if gap == now {
        return None;
    }
    let over = others[..gap].iter().rev().find_map(|row| match row {
        SideRow::Heading { fold, .. } => Some(fold),
        _ => None,
    });
    if held.category {
        return Some(Spot {
            group: String::new(),
            at: over.map_or(At::First, |fold| At::After(fold.clone())),
        });
    }
    let at = match gap.checked_sub(1).map(|before| others[before]) {
        Some(SideRow::Room(room)) => At::After(room.id.clone()),
        // A folded category takes it after those it hides.
        Some(SideRow::Heading {
            collapsed: true, ..
        }) => At::Last,
        _ => At::First,
    };
    Some(Spot {
        group: over.cloned().unwrap_or_default(),
        at,
    })
}

/// The order kept for `server`; none while there's none, or it's off.
pub fn kept(prefs: &Prefs, server: &str) -> Option<OwnOrder> {
    if !is_on(prefs, PlaceTools::ChannelOrder) {
        return None;
    }
    let kept = text(prefs, &format!("{ORDER}{server}"));
    serde_json::from_str(kept)
        .ok()
        .filter(|order| *order != OwnOrder::default())
}

/// The open server, by id.
fn open_server(state: &AppState) -> Option<&str> {
    match &state.navigation {
        Navigation::Server(server) => Some(server),
        Navigation::DirectMessages | Navigation::Favorites => None,
    }
}

/// The open server's channels as they're listed here: as they're being
/// arranged, else as kept; none for the server's own order.
pub fn placed<'a>(
    prefs: &Prefs,
    mode: Option<&Mode>,
    state: &'a AppState,
    categories: &[ListedCategory],
) -> Option<Placed<'a>> {
    let server = open_server(state)?;
    let kept = match mode {
        Some(_) => None,
        None => Some(kept(prefs, server)?),
    };
    let order = kept.as_ref().or(mode.map(|mode| &mode.order))?;
    Some(Placed::new(order, state, server, categories))
}

/// The open server's order kept, for the lists' key. Zero for none.
pub fn list_key(prefs: &Prefs, state: &AppState) -> u64 {
    if !is_on(prefs, PlaceTools::ChannelOrder) {
        return 0;
    }
    let Some(server) = open_server(state) else {
        return 0;
    };
    let kept = text(prefs, &format!("{ORDER}{server}"));
    if kept.is_empty() {
        return 0;
    }
    let mut hasher = DefaultHasher::new();
    kept.hash(&mut hasher);
    hasher.finish()
}

/// Whether the open server is listed in an order of one's own, so a move on
/// Discord can't be worked out from the list; says why if so.
pub fn refuses_move(app: &mut App) -> bool {
    let own = open_server(app.client.state())
        .is_some_and(|server| kept(&app.layout.prefs, server).is_some());
    if own {
        app.client.dispatch(Action::Notice(
            tr("You see this server in an order of your own, so its channels can't be moved on Discord from here. Choose Back to the Server's Order in the server's menu first.")
                .to_owned(),
        ));
    }
    own
}

/// The server's name for the category `room` is in on Discord, as shown;
/// empty for none.
pub fn real_category(room: &ChatRoom) -> String {
    if room.category_id.is_some() {
        crate::sidebar::category_name(&room.category)
    } else {
        String::new()
    }
}

/// Where a channel of the category `home` (`real_category`) is on the
/// server, in words.
pub fn real_place(home: &str) -> String {
    if home.is_empty() {
        tr("Only here: on the server it's outside any category.").to_owned()
    } else {
        tf("Only here: on the server it's in {0}.", &[home.to_owned()])
    }
}

/// A server's rows in its menu, and those of a channel listed under another
/// category than the server's.
pub fn menu_rows(app: &App, id: &str, server: bool) -> Vec<MenuRow> {
    let prefs = &app.layout.prefs;
    if !is_on(prefs, PlaceTools::ChannelOrder) {
        return Vec::new();
    }
    let state = app.client.state();
    if server {
        if !state.servers.iter().any(|one| one.id == id && one.discord) {
            return Vec::new();
        }
        let own = kept(prefs, id).is_some();
        let mut rows = vec![MenuRow {
            // A tick, not a checkbox: those keep the menu open, over the
            // list to drag.
            check: if own { Check::Current } else { Check::None },
            ..MenuRow::new(
                MenuAct::PlaceTools,
                tr("My Channel Order"),
                Icon::ArrowsUpDown,
            )
            .key(format!("order|{id}"))
        }];
        if own {
            rows.push(
                MenuRow::new(
                    MenuAct::PlaceTools,
                    tr("Back to the Server's Order"),
                    Icon::Rotate,
                )
                .key(format!("order_back|{id}")),
            );
        }
        return rows;
    }
    let moved = server_of(state, id)
        .and_then(|server| kept(prefs, server))
        .is_some_and(|order| order.elsewhere.contains_key(short(id)));
    if !moved {
        return Vec::new();
    }
    let room = state.rooms.iter().find(|room| room.id == id);
    let home = room.map(|room| real_category(room)).unwrap_or_default();
    vec![MenuRow {
        subtitle: Some(real_place(&home).into()),
        ..MenuRow::new(
            MenuAct::PlaceTools,
            tr("Put Back in Its Category"),
            Icon::Rotate,
        )
        .key(format!("order_put|{id}"))
    }]
}

/// The server of the channel `room`, by id.
fn server_of<'a>(state: &'a AppState, room: &str) -> Option<&'a str> {
    state
        .servers
        .iter()
        .find(|server| server.channels.iter().any(|known| known == room))
        .map(|server| server.id.as_str())
}

/// One of [`menu_rows`] was chosen, on the place `id`.
pub fn menu_act(app: &mut App, what: &str, id: &str, focus: Task<Message>) -> Task<Message> {
    match what {
        "order" => return Task::batch([focus, open(app, id)]),
        "order_back" => {
            keep(app, id, OwnOrder::default());
            // Being arranged, it starts from there.
            if let Some(mode) = app.sidebar.own.as_mut().filter(|mode| mode.server == id) {
                mode.undo = Some(std::mem::take(&mut mode.order));
                mode.held = None;
            }
        }
        _ => {
            let Some(server) = server_of(app.client.state(), id).map(str::to_owned) else {
                return focus;
            };
            let Some(mut order) = kept(&app.layout.prefs, &server) else {
                return focus;
            };
            order.elsewhere.remove(short(id));
            order.channels.retain(|known| known != short(id));
            keep(app, &server, order);
        }
    }
    app.lists_shown = None;
    Task::batch([focus, app.sync()])
}

/// Whether `order` lists `server` as the server does, as once what was moved
/// is back. A server whose channels aren't here yet says nothing.
fn is_servers(app: &App, server: &str, order: &OwnOrder) -> bool {
    if *order == OwnOrder::default() {
        return true;
    }
    let state = app.client.state();
    let categories = app.client.app.categories(server);
    let own = Placed::new(order, state, server, &categories);
    let servers = Placed::new(&OwnOrder::default(), state, server, &categories);
    !own.order.is_empty() && own.same(&servers)
}

/// Keeps `order` for `server`, and says what was kept: one that's the
/// server's again is forgotten, so real moves aren't refused for it.
fn keep(app: &mut App, server: &str, order: OwnOrder) -> OwnOrder {
    let (order, text) = if is_servers(app, server, &order) {
        (OwnOrder::default(), String::new())
    } else {
        let text = serde_json::to_string(&order).unwrap_or_default();
        (order, text)
    };
    crate::place_tools::keep(app, format!("{ORDER}{server}"), text);
    order
}

/// Goes to `server` and starts arranging its channels.
fn open(app: &mut App, server: &str) -> Task<Message> {
    let mut went = Task::none();
    if open_server(app.client.state()) != Some(server) {
        app.client
            .dispatch(Action::Navigate(Navigation::Server(server.to_owned())));
        went = app.sync();
        // It may ask something first.
        if open_server(app.client.state()) != Some(server) {
            return went;
        }
    }
    app.sidebar.arranging = None;
    app.sidebar.moving_person = None;
    app.sidebar.start_own(Some(Mode {
        server: server.to_owned(),
        order: kept(&app.layout.prefs, server).unwrap_or_default(),
        ..Mode::default()
    }));
    app.lists_shown = None;
    Task::batch([went, app.sync()])
}

/// Before the lists are made: the arranging ends once another place shows,
/// or the plug-in is turned off, and it goes on from the order kept when
/// that was changed elsewhere, as in the plug-in's settings.
pub fn follow(app: &mut App) {
    let Some(mode) = &mut app.sidebar.own else {
        return;
    };
    if open_server(app.client.state()) != Some(mode.server.as_str())
        || !is_on(&app.layout.prefs, PlaceTools::ChannelOrder)
    {
        app.sidebar.start_own(None);
        app.lists_shown = None;
    } else if mode.held.is_none() {
        let kept = kept(&app.layout.prefs, &mode.server).unwrap_or_default();
        if kept != mode.order {
            let before = std::mem::replace(&mut mode.order, kept);
            // The server's order again: it can be taken back here too.
            mode.undo = (mode.order == OwnOrder::default()).then_some(before);
            app.lists_shown = None;
        }
    }
}

pub fn message(event: Event) -> Message {
    Message::PlaceTools(crate::place_tools::Event::Order(event))
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    let Some(mode) = app.sidebar.own.as_mut() else {
        return Task::none();
    };
    match event {
        Event::Take(id) => {
            if mode.held.is_some() {
                return Task::none();
            }
            mode.held = Some(Held {
                category: app.client.state().is_category(&id),
                before: mode.order.clone(),
                id,
            });
            app.make_lists();
            return Task::none();
        }
        Event::Over(spot) => {
            let Some(held) = &mode.held else {
                return Task::none();
            };
            let state = app.client.state();
            let categories = app.client.app.categories(&mode.server);
            let placed = Placed::new(&mode.order, state, &mode.server, &categories);
            let next = if held.category {
                Some(mode.order.category_moved(&held.id, &spot.at, &placed))
            } else {
                let room = state.rooms.iter().find(|room| room.id == held.id);
                let home = room.and_then(|room| room.category_id.as_deref());
                let home = home.unwrap_or_default();
                mode.order.channel_moved(&held.id, home, &spot, &placed)
            };
            if let Some(next) = next {
                mode.order = next;
                app.make_lists();
            }
            return Task::none();
        }
        Event::Home => {
            if let Some(held) = &mode.held {
                mode.order = held.before.clone();
                app.make_lists();
            }
            return Task::none();
        }
        Event::Drop => {
            let Some(held) = mode.held.take() else {
                return Task::none();
            };
            if held.before != mode.order {
                mode.undo = None;
                let (server, order) = (mode.server.clone(), mode.order.clone());
                let kept = keep(app, &server, order);
                if let Some(mode) = &mut app.sidebar.own {
                    mode.order = kept;
                }
            }
        }
        Event::Cancel => {
            let Some(held) = mode.held.take() else {
                return Task::none();
            };
            mode.order = held.before;
        }
        Event::Done => app.sidebar.start_own(None),
        Event::Back => {
            mode.held = None;
            mode.undo = Some(std::mem::take(&mut mode.order));
            let server = mode.server.clone();
            keep(app, &server, OwnOrder::default());
        }
        Event::Undo => {
            if let Some(order) = mode.undo.take() {
                let server = mode.server.clone();
                let kept = keep(app, &server, order);
                if let Some(mode) = &mut app.sidebar.own {
                    mode.order = kept;
                }
            }
        }
    }
    app.lists_shown = None;
    app.sync()
}

/// The end of a drag, while something is held: the button let go, Escape,
/// another press or the window left.
pub fn subscription(app: &App) -> Option<Subscription<Message>> {
    app.sidebar.own.as_ref()?.held.as_ref()?;
    Some(iced::event::listen_with(|event, _, _| match event {
        iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)) => {
            Some(message(Event::Drop))
        }
        iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
            key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
            ..
        })
        | iced::Event::Mouse(iced::mouse::Event::ButtonPressed(_))
        | iced::Event::Window(iced::window::Event::Unfocused) => Some(message(Event::Cancel)),
        _ => None,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_an_order_doesnt_name_follows_the_one_before_it_on_the_server() {
        let kept = ["c", "a", "gone"].map(str::to_owned);
        let mut ranks = Ranks::of(&kept);
        let mut listed: Vec<(Rank, &str)> = ["new", "a", "b", "c", "d", "e"]
            .map(|id| (ranks.next(id), id))
            .into();
        listed.sort_unstable();
        let order: Vec<&str> = listed.into_iter().map(|(_, id)| id).collect();
        assert_eq!(order, ["new", "c", "d", "e", "a", "b"]);
    }
}
