//! Dragging a Discord server's channels and categories in the sidebar to
//! move them: each category and each channel showing outside a folded one
//! has a place, as Discord's client lists them to drop on (pinned channels
//! and threads stay put). A row pressed and moved 4 px starts a drag where
//! the core lets this account drag it (`Application::draggable`); the rows
//! it can't land among dim, it follows the pointer faintly, a line marks
//! where it would land, and the list scrolls near its ends. Let go over a
//! place it may drop on, it moves there (`Application::landing`,
//! `Action::MoveChannel`), which may first ask whether a channel takes its
//! new category's permissions (`server_dialogs`, the core's `MoveSync`).
//!
//! Someone listed under a voice channel drags the same way onto another
//! voice channel, which moves them as their menu's Move to does
//! (`Application::move_to`): the channels Move to offers stay bright and
//! the rest dim, the one under the pointer is outlined, they follow the
//! pointer just below it, and let go anywhere else, or Escape, nothing
//! moves. One of several picked (`picks.rs`) takes them all along, as they
//! were picked when the drag started, whatever lets go of the picks
//! meanwhile, and wherever each is by then: the channels at least one of
//! them may go to stay bright, their rows dim, and how many more come along
//! shows beside who was pressed. The
//! list stays where it's scrolled while a drag starts and ends: what's
//! dragged is a layer over it, in a stack that's always there.

use std::collections::HashSet;

use backcord_core::application::{Action, Navigation, Picked};
use backcord_core::chat::VoicePerson;
use iced::{
    Alignment, Element, Length, Point, Subscription, Task,
    widget::{container, operation, row, scrollable::AbsoluteOffset},
};

use crate::{
    app::{App, Message},
    elide::elide,
    fonts::{BOLD, MEDIUM},
    pictures::Icon,
    sidebar::{self, SideRow},
    style::{faded, rounded},
};

/// How near the list's ends the pointer scrolls it, and how fast, in px a
/// second.
const EDGE: f32 = 40.0;
const SPEED: f32 = 500.0;
/// The line where it would land: its height, and its inset from the left.
pub const LINE: f32 = 4.0;
/// How faint the dragged row is, and the rows it can't land among.
const GHOST: f32 = 0.6;
pub const DIM: f32 = 0.3;
/// How many faces what follows the pointer shows, and how far apart.
const FACES: usize = 3;
const FACE_STEP: f32 = 12.0;

/// The places of the sidebar's rows, while it lists a Discord server's
/// channels in full.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Places {
    /// Each place's room id: a category's or a channel's.
    pub ids: Vec<String>,
    /// Each row's place, by the row's index.
    pub of_row: Vec<Option<usize>>,
}

/// A drag going on.
#[derive(Clone, Debug)]
pub struct Arranging {
    /// The dragged row's place, and where on it it was pressed.
    pub dragged: usize,
    grab: f32,
    /// The pointer's height in the window.
    y: f32,
    /// The place the pointer is over.
    pub hovered: Option<usize>,
    pub(crate) droppable: Vec<bool>,
    /// A category is dragged, or a voice channel.
    pub(crate) category: bool,
    pub(crate) voice: bool,
    /// What the faint copy following the pointer shows.
    name: String,
    icon: Icon,
    collapsed: bool,
    height: f32,
}

/// Someone being dragged from a voice channel to another.
#[derive(Clone, Debug)]
pub struct Moving {
    /// The voice channel they're in, and who.
    pub place: String,
    pub user: String,
    /// The voice channels they may drop on, of those listed.
    pub targets: HashSet<String>,
    /// The voice channel the pointer is over.
    pub hovered: Option<String>,
    /// The pointer, in the window.
    pub(crate) at: Point,
    /// What follows the pointer.
    pub(crate) name: String,
    pub(crate) avatar: Option<String>,
    /// The others picked as the drag started, who go along.
    pub(crate) others: Vec<Along>,
    /// Their ids: hundreds may go along, and each row asks.
    pub(crate) along: HashSet<String>,
}

/// Someone picked who goes along with the one dragged.
#[derive(Clone, Debug)]
pub struct Along {
    pub(crate) pick: Picked,
    pub(crate) name: String,
    pub(crate) avatar: Option<String>,
}

impl Moving {
    /// Whether `user` is dragged, or goes along.
    pub fn takes(&self, user: &str) -> bool {
        self.user == user || self.along.contains(user)
    }

    /// Everyone who goes, the one dragged first.
    fn group(&self) -> Vec<Picked> {
        let dragged = Picked {
            place: self.place.clone(),
            user: self.user.clone(),
        };
        std::iter::once(dragged)
            .chain(self.others.iter().map(|along| along.pick.clone()))
            .collect()
    }
}

/// Where DMs dragged would land: a DM's row, a folder's heading, or the
/// "Direct Messages" heading, out of folders and pins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DmTarget {
    Room(String),
    Folder(String),
    Loose,
}

/// DMs being dragged: the one pressed, with the rest picked along with it.
#[derive(Clone, Debug)]
pub struct DmMoving {
    pub rooms: Vec<String>,
    /// The one pressed, whose row follows the pointer by itself
    /// (`sidebar/dm_motion.rs`).
    pub held: String,
    /// What that row is over.
    pub hovered: Option<DmTarget>,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// The row at this place was pressed and moved, this far down it.
    Start(usize, f32),
    /// Someone under the voice channel was pressed and moved.
    Take(String, String),
    /// The pointer came onto the voice channel's row or left it, while
    /// someone is dragged.
    Onto(String, bool),
    /// A DM's row was pressed and moved, by its room id.
    TakeDm(String),
    /// The DM held came over a row it may land on, or left it.
    OntoDm(DmTarget, bool),
    /// Escape: nothing moves.
    Cancel,
    /// The pointer came onto the row at this place or left it.
    Over(usize, bool),
    /// The pointer moved, in the window.
    At(Point),
    /// The button went up.
    Drop,
    /// Near an end of the list, a step of scrolling.
    Scroll(std::time::Instant),
    /// A channel this account may not drag for now (pinned, or Show All
    /// Channels off) was pressed and moved, by room id: Discord's
    /// question why.
    Refused(String),
}

fn message(event: Event) -> Message {
    Message::Arrange(event)
}

/// The rows' places: none on the DM home, in a server that isn't
/// Discord's, or while the list is filtered.
pub fn places(rows: &[SideRow], discord: bool, filtered: bool) -> Places {
    let mut places = Places {
        ids: Vec::new(),
        of_row: vec![None; rows.len()],
    };
    if !discord || filtered {
        return places;
    }
    // Pinned channels come first, before a line, and the suggested ones,
    // before one too.
    let mut pinned = false;
    let mut folded = false;
    for (index, row) in rows.iter().enumerate() {
        let id = match row {
            SideRow::Pinned | SideRow::Suggested => {
                pinned = true;
                None
            }
            SideRow::PinnedEnd | SideRow::SuggestedEnd => {
                pinned = false;
                None
            }
            _ if pinned => None,
            SideRow::Heading {
                fold, collapsed, ..
            } => {
                folded = *collapsed;
                Some(fold)
            }
            SideRow::Room(room) if !room.thread && !folded => Some(&room.id),
            _ => None,
        };
        if let Some(id) = id {
            places.of_row[index] = Some(places.ids.len());
            places.ids.push(id.clone());
        }
    }
    places
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Start(place, grab) => return start_arranging(app, place, grab),
        Event::Refused(room) => {
            app.client.dispatch(Action::AskReorder(room));
            return app.sync();
        }
        Event::Take(place, user) => start_moving(app, place, user),
        Event::Onto(room, over) => {
            if let Some(moving) = &mut app.sidebar.moving_person {
                if over {
                    moving.hovered = Some(room);
                } else if moving.hovered.as_ref() == Some(&room) {
                    moving.hovered = None;
                }
            }
        }
        Event::TakeDm(room) => start_dm(app, room),
        Event::OntoDm(target, over) => {
            if let Some(moving) = &mut app.sidebar.dm_moving {
                if over {
                    moving.hovered = Some(target);
                } else if moving.hovered.as_ref() == Some(&target) {
                    moving.hovered = None;
                }
            }
        }
        Event::Cancel => {
            app.sidebar.moving_person = None;
            app.sidebar.dm_moving = None;
            app.sidebar.arranging = None;
        }
        Event::Over(place, over) => {
            if let Some(arranging) = &mut app.sidebar.arranging {
                if over {
                    arranging.hovered = Some(place);
                } else if arranging.hovered == Some(place) {
                    arranging.hovered = None;
                }
            }
        }
        // The button went up over another app, which told nobody.
        Event::At(_) if !crate::panel_windows::still_held(app) => {
            app.sidebar.moving_person = None;
        }
        Event::At(at) => {
            if let Some(arranging) = &mut app.sidebar.arranging {
                arranging.y = at.y;
            }
            if let Some(moving) = &mut app.sidebar.moving_person {
                moving.at = at;
            }
        }
        Event::Drop if app.sidebar.moving_person.is_some() => return finish_moving(app),
        Event::Drop if app.sidebar.dm_moving.is_some() => return finish_dm(app),
        Event::Drop => return finish_arranging(app),
        Event::Scroll(now) => {
            thread_local!(static LAST: std::cell::Cell<Option<std::time::Instant>> =
                const { std::cell::Cell::new(None) });
            // By time, not by frame; after a pause, a frame's worth at most.
            let step = SPEED
                * LAST.replace(Some(now)).map_or(0.0, |last| {
                    now.saturating_duration_since(last).as_secs_f32().min(0.05)
                });
            let Some(y) = drag_y(app) else {
                return Task::none();
            };
            let (top, bottom) = side_list_span(app);
            let by = if y < top + EDGE {
                -step
            } else if y > bottom - EDGE {
                step
            } else {
                return Task::none();
            };
            return operation::scroll_by(sidebar::LIST, AbsoluteOffset { x: 0.0, y: by });
        }
    }
    Task::none()
}

/// Starts dragging the row at `place`, if this account may move it.
fn start_arranging(app: &mut App, place: usize, grab: f32) -> Task<Message> {
    let Some(room) = app.sidebar.places.ids.get(place) else {
        return Task::none();
    };
    if app.sidebar.arranging.is_some() || app.sidebar.moving_person.is_some() {
        return Task::none();
    }
    if !app.client.app.draggable(room) {
        if app.client.app.reorder_refusal(room).is_some() {
            let room = room.clone();
            app.client.dispatch(Action::AskReorder(room));
            return app.sync();
        }
        return Task::none();
    }
    // Where it would land is worked out from the list, which must be the
    // server's.
    if crate::own_order::refuses_move(app) {
        return app.sync();
    }
    let Some(row) = app
        .sidebar
        .places
        .of_row
        .iter()
        .position(|known| *known == Some(place))
        .and_then(|index| app.sidebar.rows.get(index))
    else {
        return Task::none();
    };
    let (name, icon, collapsed, category, voice, height) = match row {
        SideRow::Heading {
            name, collapsed, ..
        } => (
            name.clone(),
            Icon::ChevronDown,
            *collapsed,
            true,
            false,
            36.0,
        ),
        SideRow::Room(room) => (
            room.name.clone(),
            room.icon,
            false,
            false,
            room.voice,
            sidebar::room_tall(),
        ),
        _ => return Task::none(),
    };
    let droppable = app.client.app.droppable(&app.sidebar.places.ids, place);
    app.sidebar.arranging = Some(Arranging {
        dragged: place,
        grab,
        y: app.pressed.get().y,
        hovered: Some(place),
        droppable,
        category,
        voice,
        name,
        icon,
        collapsed,
        height,
    });
    // A busy voice channel's card would cover the list.
    app.sidebar.voice_card_off = true;
    Task::none()
}

/// Drops what's dragged on the place it's over, if it may land there.
fn finish_arranging(app: &mut App) -> Task<Message> {
    let Some(arranging) = app.sidebar.arranging.take() else {
        return Task::none();
    };
    let Some(onto) = arranging
        .hovered
        .filter(|onto| *onto != arranging.dragged && arranging.droppable[*onto])
    else {
        return Task::none();
    };
    let places = &app.sidebar.places.ids;
    let landing = app.client.app.landing(places, arranging.dragged, onto);
    if let Some(landing) = landing {
        let room = places[arranging.dragged].clone();
        app.client.dispatch(Action::MoveChannel { room, landing });
    }
    app.sync()
}

/// Starts dragging `user` from the voice channel `place`, if their
/// menu's Move to offers a channel listed.
fn start_moving(app: &mut App, place: String, user: String) {
    if app.sidebar.arranging.is_some() || app.sidebar.moving_person.is_some() {
        return;
    }
    let Some(person) = voice_person_listed(app, &place, &user) else {
        return;
    };
    let (name, avatar) = (person.name.clone(), person.avatar.clone());
    // Taken now: a click let go elsewhere may end the picking before the
    // drop comes.
    let (core, state) = (&app.client.app, app.client.state());
    let others = if crate::picks::picked(state, &user) {
        // Someone who isn't in voice has nowhere to be moved from.
        core.in_voice(&state.picked)
            .into_iter()
            .filter(|(now, _)| now.user != user)
            .map(|(now, person)| Along {
                name: person.name.clone(),
                avatar: person.avatar.clone(),
                pick: now,
            })
            .collect()
    } else {
        Vec::new()
    };
    let along = others.iter().map(|one| one.pick.user.clone()).collect();
    // From the member list's own window: the pointer isn't in this one yet,
    // so it's level with the list's middle, which scrolls nothing.
    app.panels.dragged = app.panels.acting().is_some();
    let at = if app.panels.dragged {
        // The window under the pointer hears it from here on.
        crate::desktop::desktop().release_mouse();
        let (top, bottom) = side_list_span(app);
        Point::new(AWAY, f32::midpoint(top, bottom))
    } else {
        app.pressed.get()
    };
    app.sidebar.moving_person = Some(Moving {
        place,
        user,
        targets: HashSet::new(),
        hovered: None,
        at,
        name,
        avatar,
        others,
        along,
    });
    moving_targets(app);
    // A busy voice channel's card would cover the list.
    if app.sidebar.moving_person.is_some() {
        app.sidebar.voice_card_off = true;
    }
}

/// Who is listed under the voice channel `place`, by their id.
fn voice_person_listed<'a>(app: &'a App, place: &str, user: &str) -> Option<&'a VoicePerson> {
    app.sidebar.rows.iter().find_map(|row| match row {
        SideRow::Room(room) if room.id == place => {
            room.people.iter().find(|person| person.id == user)
        }
        _ => None,
    })
}

/// The voice channels listed that someone dragged, or one going along, may
/// drop on, again as the list changes; the drag stops once there's none, as
/// when they left the channel (all of several did) or another list shows.
pub fn moving_targets(app: &mut App) {
    let Some(moving) = &app.sidebar.moving_person else {
        return;
    };
    let core = &app.client.app;
    let group = moving.group();
    let offered = core.group_move_targets(&group);
    let rooms: HashSet<&str> = app
        .sidebar
        .rows
        .iter()
        .filter_map(|row| match row {
            SideRow::Room(room) => Some(room.id.as_str()),
            _ => None,
        })
        .collect();
    let targets: HashSet<String> = offered
        .into_iter()
        .map(|(room, _)| room)
        .filter(|room| rooms.contains(room.as_str()))
        .collect();
    let listed = if moving.others.is_empty() {
        voice_person_listed(app, &moving.place, &moving.user).is_some()
    } else {
        app.sidebar.rows.iter().any(|row| {
            matches!(row, SideRow::Room(room)
                if room.people.iter().any(|person| moving.takes(&person.id)))
        })
    };
    match &mut app.sidebar.moving_person {
        Some(moving) if listed && !targets.is_empty() => moving.targets = targets,
        _ => app.sidebar.moving_person = None,
    }
}

/// Drops whoever is dragged on the voice channel the pointer is over,
/// within the list, if they may go there.
fn finish_moving(app: &mut App) -> Task<Message> {
    let Some(moving) = app.sidebar.moving_person.take() else {
        return Task::none();
    };
    let (top, bottom) = side_list_span(app);
    let left = crate::free_layout::sidebar_x(&app.layout, app.window.width);
    let within = (left..left + sidebar::width(&app.layout)).contains(&moving.at.x)
        && (top..bottom).contains(&moving.at.y);
    let Some(room) = moving
        .hovered
        .clone()
        .filter(|room| within && moving.targets.contains(room))
    else {
        return Task::none();
    };
    // One of several picked takes them all along, those the drag started
    // with, even if nobody is picked any more.
    if !moving.others.is_empty() || crate::picks::picked(app.client.state(), &moving.user) {
        return crate::picks::move_people(app, &moving.group(), &room);
    }
    // Alone, they join those being moved now, if any.
    crate::picks::send(app, &moving.group(), &room);
    app.sync()
}

/// Starts dragging the DM `room`, and the others picked along with it.
fn start_dm(app: &mut App, room: String) {
    let side = &app.sidebar;
    if side.arranging.is_some() || side.moving_person.is_some() || side.dm_moving.is_some() {
        return;
    }
    // DMs on the DM home; any conversation in the Favorites.
    let favorites = app.client.state().navigation == Navigation::Favorites;
    let listed = |row: &SideRow| matches!(row, SideRow::Room(listed) if (listed.direct || favorites) && listed.id == room);
    if !side.rows.iter().any(listed) {
        return;
    }
    let rooms = if side.dm_picked.contains(&room) {
        side.dm_picked.clone()
    } else {
        vec![room.clone()]
    };
    app.sidebar.dm_moving = Some(DmMoving {
        rooms,
        held: room,
        hovered: None,
    });
}

/// Drops the DMs dragged on what the one held is over; over nothing they
/// spring home.
fn finish_dm(app: &mut App) -> Task<Message> {
    let Some(moving) = app.sidebar.dm_moving.take() else {
        return Task::none();
    };
    app.sidebar.dm_landed(&moving);
    match moving.hovered {
        Some(target) if app.client.state().navigation == Navigation::Favorites => {
            sidebar::favorites::drop_rooms(app, moving.rooms, target)
        }
        Some(target) => sidebar::folders::drop_dms(app, moving.rooms, target),
        None => Task::none(),
    }
}

/// The DMs dragged stop once the DM home doesn't list the one pressed.
pub fn dm_moving_listed(app: &mut App) {
    let Some(moving) = &app.sidebar.dm_moving else {
        return;
    };
    let listed = app
        .sidebar
        .rows
        .iter()
        .any(|row| matches!(row, SideRow::Room(room) if room.id == moving.held));
    if !listed {
        app.sidebar.dm_moving = None;
    }
}

/// The pointer's height in the window while a drag is on.
fn drag_y(app: &App) -> Option<f32> {
    app.sidebar
        .arranging
        .as_ref()
        .map(|arranging| arranging.y)
        .or(app.sidebar.moving_person.as_ref().map(|moving| moving.at.y))
}

/// How far left of the window the pointer is taken to be while someone is
/// dragged from a window beside it and hasn't come over it.
const AWAY: f32 = -10_000.0;

/// What ends a drag.
fn ending(event: &iced::Event) -> Option<Message> {
    match event {
        iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)) => {
            Some(message(Event::Drop))
        }
        iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
            key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
            ..
        }) => Some(message(Event::Cancel)),
        // A release that never came (let go outside the window, or the
        // window lost the focus): the next press, or the focus going,
        // ends the drag, so nothing stays held to the pointer.
        iced::Event::Mouse(iced::mouse::Event::ButtonPressed(_))
        | iced::Event::Window(iced::window::Event::Unfocused) => Some(message(Event::Cancel)),
        _ => None,
    }
}

/// The pointer's moves and the button's release while a drag is on,
/// Escape while someone is dragged, and the list's scrolling while
/// it's near an end.
pub fn arrange_subscription(app: &App) -> Option<Subscription<Message>> {
    // A DM's row follows the pointer by itself, and scrolls the list
    // (`edge_scroll`): only its end is told.
    if app.sidebar.dm_moving.is_some() {
        return Some(iced::event::listen_with(|event, _, _| ending(&event)));
    }
    let y = drag_y(app)?;
    let main = app.shell.window;
    let follow = iced::event::listen_with(|event, _, id| Some((event, id)))
        .with(main)
        .filter_map(|(main, (event, id))| match event {
            // Another window's pointer is in its own places.
            iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => main
                .is_none_or(|main| main == id)
                .then(|| message(Event::At(position))),
            event => ending(&event),
        });
    let (top, bottom) = side_list_span(app);
    if y < top + EDGE || y > bottom - EDGE {
        let scroll = iced::window::frames().map(|now| message(Event::Scroll(now)));
        return Some(Subscription::batch([follow, scroll]));
    }
    Some(follow)
}

/// Where the sidebar's list is in the window, from its top to its
/// bottom.
fn side_list_span(app: &App) -> (f32, f32) {
    app.sidebar
        .list_span(app.shell.frame.height - app.window.height)
}

/// The ground and the ink of how many more go along: a veil of the text's
/// colour, calm in every theme, where the accent may be red and would read
/// as something unread.
pub(crate) fn count_colours(theme: &crate::theme::Theme) -> (iced::Color, iced::Color) {
    (faded(theme.text, 0.12), theme.text)
}

impl<'a> crate::sidebar::View<'a> {
    /// Who is dragged, just below the pointer so the channel they'd drop
    /// on stays readable, and how far down the list.
    pub fn moving_view(self) -> Option<(Element<'a, Message>, f32)> {
        let moving = self
            .s
            .moving_person
            .as_ref()
            .filter(|moving| moving.at.x > AWAY)?;
        let theme = self.cx.look.theme;
        // Faint all through: each part fades by `GHOST`.
        let own = self
            .cx
            .avatar(moving.avatar.as_deref(), &moving.name, 22.0, 11.0, GHOST);
        let name = elide(moving.name.as_str())
            .size(16)
            .font(MEDIUM)
            .color(faded(theme.text, GHOST));
        let more = moving.others.len();
        let face = if more == 0 {
            row![own, name]
        } else {
            // A few of those going along peek out from behind, and how many
            // they are.
            let shown = more.min(FACES - 1);
            let mut faces = iced::widget::Stack::new().push(
                iced::widget::Space::new()
                    .width(22.0 + FACE_STEP * shown as f32)
                    .height(22),
            );
            for (place, along) in moving.others.iter().enumerate().take(shown).rev() {
                let face = self
                    .cx
                    .avatar(along.avatar.as_deref(), &along.name, 22.0, 11.0, GHOST);
                faces = faces.push(
                    container(face)
                        .padding(iced::Padding::ZERO.left(FACE_STEP * (place + 1) as f32)),
                );
            }
            let (ground, ink) = count_colours(theme);
            let badge = container(
                iced::widget::text(format!("+{more}"))
                    .size(12)
                    .font(BOLD)
                    .color(ink),
            )
            .padding([1, 6])
            .style(move |_| rounded(ground, 8));
            row![faces.push(own), container(name).width(Length::Fill), badge]
        }
        .spacing(8)
        .padding(iced::Padding {
            left: 4.0,
            right: 8.0,
            ..iced::Padding::ZERO
        })
        .align_y(Alignment::Center);
        let ground = faded(theme.active, GHOST);
        let ghost = container(face)
            .width(sidebar::width(self.cx.layout) - 48.0)
            .height(30)
            .align_y(Alignment::Center)
            .style(move |_| rounded(ground, 4));
        let (top, _) = self.s.list_span(self.cx.above);
        Some((ghost.into(), moving.at.y - top + 12.0))
    }

    /// The line itself.
    pub fn drop_line_view(self) -> Element<'a, Message> {
        let live = self.cx.look.theme.live;
        container(iced::widget::Space::new())
            .width(Length::Fill)
            .height(LINE)
            .style(move |_| container::Style {
                shadow: iced::Shadow {
                    color: iced::Color::from_rgba8(0, 0, 0, 0.4),
                    offset: iced::Vector::ZERO,
                    blur_radius: 3.0,
                },
                ..rounded(live, 2)
            })
            .into()
    }

    /// The dragged row's faint copy, and how far down the list it is.
    pub fn arranged_view(self) -> Option<(Element<'a, Message>, f32)> {
        let arranging = self.s.arranging.as_ref()?;
        let theme = self.cx.look.theme;
        // Faint all through: each part fades by `GHOST`.
        let (secondary, ink) = (faded(theme.secondary, GHOST), faded(theme.text, GHOST));
        let face: Element<'a, Message> = if arranging.category {
            row![
                self.cx.look.glyph(
                    if arranging.collapsed {
                        Icon::ChevronRight
                    } else {
                        Icon::ChevronDown
                    },
                    12,
                    secondary
                ),
                elide(arranging.name.as_str())
                    .size(12)
                    .font(BOLD)
                    .color(secondary),
            ]
            .spacing(2)
            .padding([0, 2])
            .align_y(Alignment::Center)
            .into()
        } else {
            row![
                self.cx.look.glyph(arranging.icon, 20, secondary),
                elide(arranging.name.as_str())
                    .size(16)
                    .font(MEDIUM)
                    .color(ink),
            ]
            .spacing(8)
            .padding([0, 8])
            .align_y(Alignment::Center)
            .into()
        };
        let ground = faded(theme.active, GHOST);
        let radius = if arranging.category { 4 } else { 6 };
        let ghost = container(face)
            .width(Length::Fill)
            .height(arranging.height)
            .align_y(Alignment::Center)
            .style(move |_| rounded(ground, radius));
        let (top, _) = self.s.list_span(self.cx.above);
        Some((ghost.into(), arranging.y - top - arranging.grab))
    }
}
