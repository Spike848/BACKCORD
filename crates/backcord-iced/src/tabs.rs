//! Channel tabs, as Discord's: several channels and DMs kept open in tabs
//! across the title bar BACKCORD draws, each a reference to its room and
//! nothing loaded for it until it's chosen. "Open in New Tab" in a
//! channel's or DM's menu, a middle click on one in the sidebar, or Ctrl+T
//! opens one; going somewhere puts it in the tab in front, or in a new
//! tab after it when that one is pinned. A tab's menu pins it or closes
//! it; Ctrl+W closes the one in front, Ctrl+Shift+P pins it, and Ctrl+Tab
//! and Ctrl+Shift+Tab go round them. Dragging one puts it in another order,
//! the pinned ones among themselves. The + after them lists the tabs
//! closed lately, to open again. They're kept in `layout.json`.

use iced::{
    Alignment, Element, Length, Point, Size, Task,
    widget::{Space, button, column, container, mouse_area, row, text, tooltip},
};
use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message},
    controls::{self, lit_style},
    elide::elide,
    fonts::BOLD,
    pictures::Icon,
    widgets::sorted::{Slots, Sorted, moved},
    window_bar,
};

/// The most tabs open at once.
pub const MOST: usize = 10;
/// How many closed tabs Recently Closed remembers.
const CLOSED: usize = 10;
/// A tab's widest and narrowest, its height in the title bar, and the room
/// between two. They share the bar's middle, all as wide.
const TAB_WIDTH: f32 = 180.0;
const TAB_LEAST: f32 = 32.0;
const TAB_HEIGHT: f32 = 24.0;
const TAB_GAP: f32 = 2.0;
/// Narrower than this, only the tab in front has its x: a middle click
/// closes any.
const TAB_WITH_X: f32 = 72.0;
/// The Recently Closed popout's width.
const POPOUT_WIDTH: f32 = 280.0;

/// The tabs open, the one in front, and those closed lately, the latest
/// first, as `layout.json` keeps them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tabs {
    pub open: Vec<Tab>,
    pub active: usize,
    pub closed: Vec<String>,
    /// The account they're of, by user id; none for those kept before each
    /// account had its own, which the next one takes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// The other accounts' tabs, by user id, for when they're back.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub others: BTreeMap<String, Tabs>,
}

/// One tab: its room, and whether it's pinned.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tab {
    pub room: String,
    #[serde(default)]
    pub pinned: bool,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// A tab chosen, by its place.
    Select(usize),
    /// A tab's x, its menu's Close Tab, or a middle click on it.
    Close(usize),
    /// A tab dragged, from its place to another's.
    Move(usize, usize),
    /// Its menu's Pin Tab or Unpin Tab.
    TogglePin(usize),
    /// A tab's menu, where the pointer was pressed.
    Menu(usize, Point),
    /// A room opened in a new tab, in front.
    OpenNew(String),
    /// Ctrl+T, Ctrl+W, Ctrl+Shift+P: the room on screen in a new tab, the
    /// tab in front closed, pinned or unpinned.
    NewFromCurrent,
    CloseActive,
    TogglePinActive,
    /// Ctrl+Tab and Ctrl+Shift+Tab: the next tab, or the one before.
    Cycle(bool),
    /// The + after the tabs: Recently Closed opens or closes.
    Popout,
    /// A tab closed lately, opened again from Recently Closed.
    Reopen(usize),
}

impl Tabs {
    /// The tabs show while there are two or more.
    pub fn shown(&self) -> bool {
        self.open.len() >= 2
    }

    fn pinned(&self) -> usize {
        self.open.iter().filter(|tab| tab.pinned).count()
    }

    /// Where a new tab goes: after the one in front, and after the pinned.
    fn next_place(&self) -> usize {
        (self.active + 1).min(self.open.len()).max(self.pinned())
    }

    /// Puts the tab at `from` at `to`, a pinned one among the pinned and
    /// another after them; the same one stays in front. Whether it moved.
    pub fn move_to(&mut self, from: usize, to: usize) -> bool {
        let Some(tab) = self.open.get(from) else {
            return false;
        };
        let pinned = self.pinned();
        let to = if tab.pinned {
            to.min(pinned - 1)
        } else {
            to.min(self.open.len() - 1).max(pinned)
        };
        if from == to {
            return false;
        }
        moved(&mut self.open, from, to);
        let active = self.active;
        self.active = if active == from {
            to
        } else if from < active && active <= to {
            active - 1
        } else if to <= active && active < from {
            active + 1
        } else {
            active
        };
        true
    }

    /// The room in the tab in front.
    pub fn active_room(&self) -> Option<&str> {
        self.open.get(self.active).map(|tab| tab.room.as_str())
    }

    /// Going to `room`: the tab in front takes it, or a new tab after it
    /// when it's pinned; a tab that has it already comes to the front.
    /// Whether anything changed.
    pub fn follow(&mut self, room: &str) -> bool {
        if !self.shown() || self.active_room() == Some(room) {
            return false;
        }
        if let Some(at) = self.open.iter().position(|tab| tab.room == room) {
            self.active = at;
            return true;
        }
        let count = self.open.len();
        match self.open.get_mut(self.active) {
            Some(tab) if !tab.pinned => room.clone_into(&mut tab.room),
            _ if count < MOST => {
                let at = self.next_place();
                self.open.insert(
                    at,
                    Tab {
                        room: room.to_owned(),
                        pinned: false,
                    },
                );
                self.active = at;
            }
            // At the most, the last unpinned tab takes it.
            _ => match self.open.iter().rposition(|tab| !tab.pinned) {
                Some(at) => {
                    room.clone_into(&mut self.open[at].room);
                    self.active = at;
                }
                None => return false,
            },
        }
        true
    }

    /// Opens `room` in a new tab after the one in front, and brings it to
    /// the front; with no tabs yet, `current`, the room on screen, takes
    /// the first. A room already in a tab comes to the front, unless
    /// `again` opens it once more, as Ctrl+T does. False when the most
    /// are open. One tab alone is no tabs, as after [`Self::close`]: none
    /// is kept to lag behind while the bar doesn't show it.
    pub fn open_new(&mut self, current: Option<&str>, room: &str, again: bool) -> bool {
        if self.open.is_empty()
            && let Some(current) = current.filter(|current| *current != room || again)
        {
            self.open.push(Tab {
                room: current.to_owned(),
                pinned: false,
            });
            self.active = 0;
        }
        if !again && let Some(at) = self.open.iter().position(|tab| tab.room == room) {
            self.active = at;
            return true;
        }
        if self.open.len() >= MOST {
            return false;
        }
        let at = self.next_place();
        self.open.insert(
            at,
            Tab {
                room: room.to_owned(),
                pinned: false,
            },
        );
        self.active = at;
        self.closed.retain(|closed| closed != room);
        if self.open.len() == 1 {
            self.open.clear();
            self.active = 0;
        }
        true
    }

    /// Closes the tab at `index`, remembering it in Recently Closed; the
    /// tab before it comes to the front if it was. The room the tab in
    /// front has then, to show.
    pub fn close(&mut self, index: usize) -> Option<String> {
        if index >= self.open.len() || self.open.len() < 2 {
            return None;
        }
        let gone = self.open.remove(index);
        self.closed.retain(|closed| *closed != gone.room);
        self.closed.insert(0, gone.room);
        self.closed.truncate(CLOSED);
        if self.active > index || (self.active == index && index > 0) {
            self.active -= 1;
        }
        self.active = self.active.min(self.open.len() - 1);
        let front = self.active_room().map(str::to_owned);
        // One tab left is no tabs: the bar shows the place again.
        if self.open.len() == 1 && !self.open[0].pinned {
            self.open.clear();
            self.active = 0;
        }
        front
    }

    /// Pins the tab at `index`, or unpins it: pinned tabs stand first, in
    /// the order they were pinned.
    pub fn toggle_pin(&mut self, index: usize) {
        let Some(tab) = self.open.get_mut(index) else {
            return;
        };
        tab.pinned = !tab.pinned;
        let front = self.open.get(self.active).cloned();
        let tab = self.open.remove(index);
        let pinned = self.pinned();
        self.open.insert(pinned, tab);
        if let Some(front) = front {
            self.active = self.open.iter().position(|tab| *tab == front).unwrap_or(0);
        }
    }

    /// Shows the tabs of the account `user`, keeping those of the one
    /// before for when it's back; whether anything changed.
    pub fn turn_to(&mut self, user: &str) -> bool {
        if self.account.as_deref() == Some(user) {
            return false;
        }
        let mut others = std::mem::take(&mut self.others);
        if let Some(before) = self.account.take() {
            let next = others.remove(user).unwrap_or_default();
            let left = std::mem::replace(self, next);
            if !left.open.is_empty() || !left.closed.is_empty() {
                others.insert(before, left);
            }
        }
        self.account = Some(user.to_owned());
        self.others = others;
        true
    }

    /// Forgets tabs whose rooms are gone, as `known` says; whether any went.
    pub fn prune(&mut self, known: impl Fn(&str) -> bool) -> bool {
        let before = (self.open.len(), self.closed.len());
        let front = self.active_room().map(str::to_owned);
        self.open.retain(|tab| known(&tab.room));
        self.closed.retain(|room| known(room));
        if (self.open.len(), self.closed.len()) == before {
            return false;
        }
        self.active = front
            .and_then(|front| self.open.iter().position(|tab| tab.room == front))
            .unwrap_or(0);
        if self.open.len() == 1 && !self.open[0].pinned {
            self.open.clear();
        }
        true
    }
}

/// Keeps the tabs in `layout.json`.
fn keep(app: &App) {
    crate::layout::store(app.client.root(), "channel_tabs", &app.layout.channel_tabs);
}

/// After a sync: the tabs are the account's in use, the tab in front
/// follows the room on screen, and tabs whose rooms are gone go once
/// Discord's lists are in.
pub fn follow(app: &mut App) {
    let state = app.client.state();
    let mut changed = false;
    match &state.discord_user {
        Some(user) => changed |= app.layout.channel_tabs.turn_to(user),
        // Between two accounts: the tabs wait for the next.
        None if app.layout.channel_tabs.account.is_some() => return,
        None => {}
    }
    if state.discord_online && !state.rooms.is_empty() {
        let rooms = &state.rooms;
        changed |= app.layout.channel_tabs.prune(|id| {
            backcord_core::network::Network::of(id) != backcord_core::network::Network::Discord
                || rooms.iter().any(|room| room.id == id)
        });
    }
    // A room not listed may still be the account's before.
    if let Some(room) = state
        .selected
        .clone()
        .filter(|id| state.rooms.iter().any(|room| room.id == *id))
    {
        changed |= app.layout.channel_tabs.follow(&room);
    }
    if changed {
        app.tabs_popout &= app.layout.channel_tabs.shown();
        keep(app);
    }
}

/// Shows the room of the tab in front.
fn show_active(app: &mut App) -> Task<Message> {
    let room = app.layout.channel_tabs.active_room().map(str::to_owned);
    show(app, room)
}

/// Shows `room`, if it isn't on screen, and keeps the tabs.
fn show(app: &mut App, room: Option<String>) -> Task<Message> {
    if let Some(room) = room
        && app.client.state().selected.as_deref() != Some(room.as_str())
    {
        app.client
            .dispatch(backcord_core::application::Action::SwitchTo(room));
    }
    // Recently Closed goes with the bar's tabs, not to come back by itself
    // with the next ones.
    app.tabs_popout &= app.layout.channel_tabs.shown();
    keep(app);
    app.sync()
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    let current = app.client.state().selected.clone();
    let tabs = &mut app.layout.channel_tabs;
    match event {
        Event::Select(index) => {
            if index < tabs.open.len() {
                tabs.active = index;
            }
            show_active(app)
        }
        Event::Close(index) => {
            let front = tabs.close(index);
            show(app, front)
        }
        Event::CloseActive => {
            let active = tabs.active;
            let front = tabs.close(active);
            show(app, front)
        }
        Event::Move(from, to) => {
            if tabs.move_to(from, to) {
                keep(app);
            }
            Task::none()
        }
        Event::TogglePin(index) => {
            tabs.toggle_pin(index);
            keep(app);
            Task::none()
        }
        Event::TogglePinActive => {
            let active = tabs.active;
            if tabs.shown() {
                tabs.toggle_pin(active);
            }
            keep(app);
            Task::none()
        }
        Event::OpenNew(room) => {
            // Pop Out Chat: a middle click with Shift opens a window.
            if crate::chatwin::middle_opens(app) {
                return crate::chatwin::open(app, &room);
            }
            let opens = app
                .client
                .state()
                .rooms
                .iter()
                .any(|known| known.id == room && known.has_text());
            let tabs = &mut app.layout.channel_tabs;
            if !opens {
                return Task::none();
            }
            if !tabs.open_new(current.as_deref(), &room, false) {
                app.client.app.state.notice = Some(full());
            }
            show_opened(app, room)
        }
        Event::NewFromCurrent => {
            let Some(room) = current else {
                return Task::none();
            };
            if !tabs.open_new(Some(&room), &room, true) {
                app.client.app.state.notice = Some(full());
            }
            show_active(app)
        }
        Event::Cycle(forward) => {
            // Recent DM Switcher takes Ctrl+Tab while it's on.
            if let Some(task) = crate::settings::tool_plugins::recent_dm(app, forward) {
                return task;
            }
            let tabs = &mut app.layout.channel_tabs;
            let count = tabs.open.len();
            // One tab left is hidden with the bar: nothing to go to.
            if count < 2 {
                return Task::none();
            }
            tabs.active = if forward {
                (tabs.active + 1) % count
            } else {
                (tabs.active + count - 1) % count
            };
            show_active(app)
        }
        Event::Menu(index, at) => {
            let Some(tab) = tabs.open.get(index) else {
                return Task::none();
            };
            let pin = if tab.pinned {
                (backcord_iced_kit::i18n::tr("Unpin Tab"), Icon::PinOff)
            } else {
                (backcord_iced_kit::i18n::tr("Pin Tab"), Icon::Pin)
            };
            let rows = vec![
                crate::menus::MenuRow::new(crate::menus::MenuAct::TogglePinTab, pin.0, pin.1)
                    .key(index.to_string()),
                crate::menus::MenuRow::new(
                    crate::menus::MenuAct::CloseTab,
                    backcord_iced_kit::i18n::tr("Close Tab"),
                    Icon::X,
                )
                .key(index.to_string()),
            ];
            app.win.menu = Some(crate::menus::Menu::new(at, rows));
            iced::widget::operation::focus(crate::app::NOBODY)
        }
        Event::Popout => {
            app.tabs_popout = !app.tabs_popout;
            Task::none()
        }
        Event::Reopen(index) => {
            app.tabs_popout = false;
            let Some(room) = tabs.closed.get(index).cloned() else {
                return Task::none();
            };
            if !tabs.open_new(current.as_deref(), &room, false) {
                app.client.app.state.notice = Some(full());
            }
            show_opened(app, room)
        }
    }
}

/// After `room` opened in a new tab: the tab in front, or `room` itself
/// when no tabs show.
fn show_opened(app: &mut App, room: String) -> Task<Message> {
    if app.layout.channel_tabs.shown() {
        show_active(app)
    } else {
        show(app, Some(room))
    }
}

/// Discord's word that no more tabs open.
fn full() -> String {
    backcord_iced_kit::i18n::t(format!(
        "You can have up to {MOST} tabs open. Close one to open another."
    ))
}

/// A room's name as a tab shows it, and whether it's a conversation.
fn name_of(app: &App, id: &str) -> (String, Icon, bool) {
    match app.client.state().rooms.iter().find(|room| room.id == id) {
        Some(room) => (
            room.name.clone(),
            crate::sidebar::room_icon(room),
            room.direct,
        ),
        None => (
            backcord_iced_kit::i18n::tr("Unknown").to_owned(),
            Icon::Hash,
            false,
        ),
    }
}

/// The tabs across the title bar's middle, then the + that lists those
/// closed lately: none while fewer than two are open.
pub fn bar_tabs(app: &App) -> Option<Element<'_, Message>> {
    if !app.layout.channel_tabs.shown() {
        return None;
    }
    Some(iced::widget::responsive(move |room| strip(app, room.width).into()).into())
}

/// The strip in `room`, its tabs as wide as it leaves them.
fn strip(app: &App, room: f32) -> iced::widget::Container<'_, Message> {
    let tabs = &app.layout.channel_tabs;
    let theme = &app.theme;
    let count = tabs.open.len() as f32;
    let width = ((room - TAB_HEIGHT) / count - TAB_GAP)
        .floor()
        .clamp(TAB_LEAST, TAB_WIDTH);
    let tile = Size::new(width, TAB_HEIGHT);
    let slots = Slots {
        columns: usize::MAX,
        step: Size::new(width + TAB_GAP, TAB_HEIGHT),
        tile,
        top: 0.0,
    };
    let mut strip = row![].spacing(TAB_GAP).align_y(Alignment::Center);
    // The pinned drag among themselves, and so do the others.
    for pinned in [true, false] {
        let places: Vec<usize> = (0..tabs.open.len())
            .filter(|at| tabs.open[*at].pinned == pinned)
            .collect();
        if places.is_empty() {
            continue;
        }
        let mut tiles = Sorted::new(slots, places.len());
        // A room may be in two tabs: each is known by which of them it is.
        let mut again: HashMap<&str, usize> = HashMap::new();
        for (place, index) in places.iter().copied().enumerate() {
            let tab = &tabs.open[index];
            let nth = again.entry(tab.room.as_str()).or_default();
            let key = crate::app::key(&format!("{}/{nth}", tab.room));
            *nth += 1;
            tiles.push(key, place, tab_face(app, index, tab, width));
        }
        if places.len() > 1 {
            tiles = tiles.on_move(places.len(), move |from, to| {
                let at = |place: usize| places.get(place).copied().unwrap_or_default();
                tab_message(Event::Move(at(from), at(to)))
            });
        }
        strip = strip.push(tiles);
    }
    let plus = button(
        container(app.look().glyph(Icon::Add, 14, theme.secondary).boxed(14.0))
            .center(Length::Fill),
    )
    .padding(0)
    .width(TAB_HEIGHT)
    .height(TAB_HEIGHT)
    .on_press(tab_message(Event::Popout))
    .style(lit_style(
        app.tabs_popout.then(|| theme.wash(0.12)),
        theme.wash(0.08),
        6.0,
    ))
    .by_keys(backcord_iced_kit::i18n::tr("Recently Closed"), theme.text);
    strip = strip.push(
        tooltip(
            plus,
            controls::tip(theme, backcord_iced_kit::i18n::tr("Recently Closed")),
            tooltip::Position::Bottom,
        )
        .gap(6),
    );
    container(strip).center(Length::Fill)
}

/// The tab at `index`, `width` wide: what it shows, its x, a middle click
/// that closes it and its menu.
fn tab_face<'a>(app: &'a App, index: usize, tab: &'a Tab, width: f32) -> Element<'a, Message> {
    let theme = &app.theme;
    let front = index == app.layout.channel_tabs.active;
    let (name, icon, direct) = name_of(app, &tab.room);
    let said = name.clone();
    let label = backcord_iced_kit::i18n::t(format!("Close tab, {name}"));
    let ink = if front { theme.text } else { theme.secondary };
    let mut face = row![].spacing(6).align_y(Alignment::Center);
    if tab.pinned {
        face = face.push(app.look().glyph(Icon::Pin, 12, ink).boxed(12.0));
    }
    let picture: Element<'_, Message> = if direct {
        let avatar = app
            .client
            .state()
            .rooms
            .iter()
            .find(|room| room.id == tab.room)
            .and_then(|room| room.avatar.as_deref());
        app.ctx().avatar(avatar, &name, 16.0, 8.0, 1.0)
    } else {
        app.look().glyph(icon, 14, ink).boxed(14.0).into()
    };
    face = face
        .push(picture)
        .push(elide(name).size(12).font(BOLD).color(ink).shrink());
    let mut line = row![container(face).width(Length::Fill).clip(true)]
        .spacing(4)
        .align_y(Alignment::Center);
    if front || width >= TAB_WITH_X {
        let close = button(
            container(app.look().glyph(Icon::X, 10, theme.secondary).boxed(10.0))
                .center(Length::Fill),
        )
        .padding(0)
        .width(16)
        .height(16)
        .on_press(tab_message(Event::Close(index)))
        .style(lit_style(None, theme.wash(0.12), 4.0))
        .by_keys(label.as_str(), theme.text);
        line = line.push(
            tooltip(
                close,
                controls::tip(theme, label),
                tooltip::Position::Bottom,
            )
            .gap(6),
        );
    }
    let rest = front.then(|| theme.wash(0.12));
    let body = button(line)
        .padding([0, if width >= TAB_WITH_X { 8 } else { 4 }])
        .width(Length::Fill)
        .height(TAB_HEIGHT)
        .on_press(tab_message(Event::Select(index)))
        .style(lit_style(rest, theme.wash(0.08), 6.0))
        .by_keys(said, theme.text);
    let area = mouse_area(body).on_middle_press(tab_message(Event::Close(index)));
    crate::widgets::RightPress::new(area, move |at| tab_message(Event::Menu(index, at))).into()
}

fn tab_message(event: Event) -> Message {
    Message::Bar(window_bar::Event::Tabs(event))
}

/// Recently Closed, under the bar's +: the tabs closed lately, the latest
/// first, a click opening one again.
pub fn popout_view(app: &App) -> Option<Element<'_, Message>> {
    if !app.tabs_popout || !app.layout.channel_tabs.shown() {
        return None;
    }
    let theme = &app.theme;
    let mut list = column![
        text(backcord_iced_kit::i18n::tr("Recently Closed"))
            .size(12)
            .font(BOLD)
            .color(theme.muted)
    ]
    .spacing(4)
    .padding(8);
    let closed = &app.layout.channel_tabs.closed;
    if closed.is_empty() {
        list = list.push(
            text(backcord_iced_kit::i18n::tr("Nothing closed lately."))
                .size(14)
                .color(theme.secondary),
        );
    }
    for (index, room) in closed.iter().enumerate() {
        let (name, icon, _) = name_of(app, room);
        list = list.push(
            button(
                row![
                    app.look().glyph(icon, 16, theme.secondary).boxed(16.0),
                    elide(name.clone()).size(14).color(theme.text).shrink()
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding([6, 8])
            .width(Length::Fill)
            .on_press(tab_message(Event::Reopen(index)))
            .style(lit_style(None, theme.wash(0.08), 4.0))
            .by_keys(name, theme.text),
        );
    }
    let (raised, line) = (theme.raised, theme.line);
    let panel = container(list)
        .width(POPOUT_WIDTH)
        .style(move |_| crate::style::panel(raised, line, 8.0));
    let panel = crate::widgets::motion::grow_from(panel, 0.5, 0.0);
    let x = ((app.window.width - POPOUT_WIDTH) / 2.0).max(0.0);
    Some(
        iced::widget::stack![
            controls::outside(tab_message(Event::Popout), false),
            controls::placed(
                mouse_area(panel).on_press(Message::Nothing),
                x,
                window_bar::HEIGHT + 4.0
            ),
            Space::new().width(0)
        ]
        .into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rooms(tabs: &Tabs) -> Vec<(&str, bool)> {
        tabs.open
            .iter()
            .map(|tab| (tab.room.as_str(), tab.pinned))
            .collect()
    }

    /// Another account's tabs wait for it, pinned ones too, while this one's
    /// are pruned against its own rooms.
    #[test]
    fn each_account_keeps_its_own_tabs() {
        let mut tabs = Tabs::default();
        tabs.open_new(Some("a"), "b", false);
        tabs.toggle_pin(1);
        let first = rooms(&tabs)
            .into_iter()
            .map(|(room, pinned)| (room.to_owned(), pinned))
            .collect::<Vec<_>>();
        assert!(tabs.turn_to("1"), "those kept before are the first one's");
        assert!(!tabs.turn_to("1"));
        assert_eq!(tabs.open.len(), 2);
        assert!(tabs.turn_to("2"));
        assert!(tabs.open.is_empty());
        tabs.open_new(Some("x"), "y", false);
        tabs.prune(|room| ["x", "y"].contains(&room));
        // Kept in `layout.json` with the rest.
        let kept = serde_json::to_string(&tabs).expect("written");
        let mut tabs: Tabs = serde_json::from_str(&kept).expect("read");
        assert_eq!(rooms(&tabs), [("x", false), ("y", false)]);
        assert!(tabs.turn_to("1"));
        let back: Vec<(String, bool)> = rooms(&tabs)
            .into_iter()
            .map(|(room, pinned)| (room.to_owned(), pinned))
            .collect();
        assert_eq!(back, first);
        assert!(tabs.turn_to("2"));
        assert_eq!(tabs.open.len(), 2);
    }

    #[test]
    fn tabs_open_follow_pin_and_close_as_discords_do() {
        let mut tabs = Tabs::default();
        assert!(!tabs.follow("a"), "no tabs, nothing follows");
        assert!(tabs.open_new(Some("a"), "b", false));
        assert_eq!(rooms(&tabs), [("a", false), ("b", false)]);
        assert_eq!(tabs.active_room(), Some("b"));
        // Going somewhere puts it in the tab in front.
        assert!(tabs.follow("c"));
        assert_eq!(rooms(&tabs), [("a", false), ("c", false)]);
        // A room in another tab brings that one to the front.
        assert!(tabs.follow("a"));
        assert_eq!(tabs.active, 0);
        // A pinned tab keeps its room: going on opens a tab after it.
        tabs.toggle_pin(0);
        assert!(tabs.follow("d"));
        assert_eq!(rooms(&tabs), [("a", true), ("d", false), ("c", false)]);
        assert_eq!(tabs.active_room(), Some("d"));
        // Pinned tabs stand first.
        tabs.toggle_pin(2);
        assert_eq!(rooms(&tabs), [("a", true), ("c", true), ("d", false)]);
        assert_eq!(tabs.active_room(), Some("d"), "the same tab in front");
        // Closing the one in front brings the one before it.
        assert_eq!(tabs.close(2).as_deref(), Some("c"));
        assert_eq!(tabs.closed, ["d"]);
        // Ctrl+T opens the room on screen again.
        assert!(tabs.open_new(Some("c"), "c", true));
        assert_eq!(rooms(&tabs), [("a", true), ("c", true), ("c", false)]);
    }

    #[test]
    fn the_last_tab_closed_leaves_no_tabs_and_the_most_are_ten() {
        let mut tabs = Tabs::default();
        tabs.open_new(Some("a"), "b", false);
        assert_eq!(tabs.close(1).as_deref(), Some("a"));
        assert!(tabs.open.is_empty(), "one tab is none");
        // "start" takes the first tab.
        for room in 1..MOST {
            assert!(tabs.open_new(Some("start"), &room.to_string(), false));
        }
        assert_eq!(tabs.open.len(), MOST);
        assert!(!tabs.open_new(None, "more", false), "at the most");
        // A room already open just comes to the front.
        assert!(tabs.open_new(None, "start", false));
        assert_eq!(tabs.active, 0);
        assert!(tabs.prune(|room| room != "start"));
        assert_eq!(tabs.open.len(), MOST - 1);
    }

    #[test]
    fn a_new_tab_with_nothing_to_go_beside_it_is_no_tab() {
        // Nothing on screen, or the room on screen itself: one tab alone,
        // which the bar wouldn't show, isn't kept.
        let mut tabs = Tabs::default();
        assert!(tabs.open_new(None, "a", false));
        assert!(tabs.open.is_empty() && !tabs.shown());
        assert!(tabs.open_new(Some("a"), "a", false));
        assert!(tabs.open.is_empty());
        // Next time, the room on screen and the new one take two tabs.
        assert!(tabs.open_new(Some("a"), "b", false));
        assert_eq!(rooms(&tabs), [("a", false), ("b", false)]);
    }
}
