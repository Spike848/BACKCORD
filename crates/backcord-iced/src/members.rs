//! The member list beside a server channel's timeline: the Activity panel
//! of Discord's feed over it, then each group's heading and its members
//! with their looks (`looks::MemberLook`), virtualized. A click opens
//! someone's card, a right click their menu (`person_menu.rs`).

use crate::widgets::scroll_view;
use std::collections::HashMap;

use backcord_core::{
    application::{Action, AppState},
    chat::{ActivityKind, ChatMember, Presence},
};
use iced::{
    Alignment, Color, Element, Length, Padding, Point, Rectangle, Size, Task, Vector,
    widget::{Space, column, container, mouse_area, row, scrollable::Viewport, text, tooltip},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message, key, point},
    controls::{self, bar, lit_style},
    ctx::Ctx,
    fonts::{MEDIUM, SEMIBOLD},
    header,
    looks::{self, Chip, MemberLine, MemberLook},
    panel_windows::{self, Panel},
    people::StatusInk,
    people::{NameInk, Person},
    pictures::{Face, Icon},
    profile,
    style::{CHIP, CROWN, MEMBER_HOVER, MEMBER_OPEN, faded, fill, hex, rounded},
    sync::Scroll,
    theme::rgb,
    widgets::{
        Pic, PlateRow, RightPress, Rows,
        hold::hold,
        press::{Listed, Role, press},
    },
};

/// Rows the shape of members, under what says they're loading.
fn skeleton<'a>(theme: &crate::theme::Theme) -> Element<'a, Message> {
    use crate::widgets::skeleton::face_row;
    let mut rows = column![].spacing(12).padding(Padding::ZERO.left(16));
    for name in [104.0, 76.0, 128.0, 92.0, 116.0, 70.0] {
        rows = rows.push(
            face_row(theme, 32.0, 16.0, &[(name, 12.0)])
                .spacing(12)
                .align_y(Alignment::Center),
        );
    }
    rows.into()
}

/// The member list: the members as shown, which change at most once per
/// `ROSTER_PAUSE`, their lines and what their looks were made with, the
/// Activity panel's cards over them, and the list's viewport.
pub struct Roster {
    pub members: Option<std::sync::Arc<Vec<backcord_core::chat::ChatMember>>>,
    pub lines: Vec<crate::looks::MemberLine>,
    pub made: Option<crate::looks::LooksMadeWith>,
    /// When the members shown were taken, and whether newer ones wait for
    /// the pause to end.
    pub shown: Option<std::time::Instant>,
    pub waiting: bool,
    /// The Activity panel's cards, and whether it's opened past its first
    /// three.
    pub activity_cards: Vec<ActivityCard>,
    pub activity_open: bool,
    /// The feed and its people the cards were made from, held so a new
    /// one is told by its address.
    pub activity_for: (
        std::sync::Arc<[backcord_core::chat::FeedEntry]>,
        Option<std::sync::Arc<[backcord_core::chat::FeedPerson]>>,
    ),
    pub scroll: crate::sync::Scroll,
    /// The rows last asked for past a big server's first ones, as
    /// `member_list::window` counts them; 0 at the top.
    pub asked: usize,
    /// The header's toggle hid the list, everywhere there's one, as
    /// `Layout::members_hidden` keeps it for the next start.
    pub hidden: bool,
    /// Where there's no room for it beside the chat: the header's toggle
    /// opened it over the chat, until another conversation opens.
    pub over: bool,
    /// The width the list had as its edge was pressed, while it's dragged.
    pub drag: Option<f32>,
    /// User Voice Show: where each person in a voice channel this account
    /// sees is, by their id (the channel's room id, its name and its
    /// server's); made again with the lists, empty while it's off.
    pub voices: HashMap<String, (String, String, String)>,
}

/// User Voice Show's [`Roster::voices`]: none while it's off.
pub fn voices(
    state: &AppState,
    prefs: &crate::layout::Prefs,
) -> HashMap<String, (String, String, String)> {
    if !prefs.user_voice_show.unwrap_or(false) {
        return HashMap::new();
    }
    crate::people::voice_spots(state)
        .into_iter()
        .map(|(person, (room, channel, server))| {
            (
                person.to_owned(),
                (room.to_owned(), channel.to_owned(), server.to_owned()),
            )
        })
        .collect()
}

/// The member list beside the conversation, while it shows.
pub fn view<'a>(roster: &'a Roster, cx: Ctx<'a>) -> Element<'a, Message> {
    View { s: roster, cx }.members_view()
}

/// The member list's view: the roster and the view context.
#[derive(Clone, Copy)]
struct View<'a> {
    s: &'a Roster,
    cx: Ctx<'a>,
}

impl Roster {
    /// How many of the Activity panel's cards show: none while Discord's
    /// "Hide Activity Cards" is on, all once it's opened, else the first
    /// three.
    pub fn cards_shown(&self, state: &backcord_core::application::AppState) -> usize {
        if state.activity_cards_hidden {
            0
        } else if self.activity_open {
            self.activity_cards.len()
        } else {
            self.activity_cards.len().min(FIRST_CARDS)
        }
    }

    /// The Activity panel's height over a list that shows (`shown`),
    /// which the list starts below.
    pub fn activity_height(
        &self,
        state: &backcord_core::application::AppState,
        shown: bool,
    ) -> f32 {
        if self.activity_cards.is_empty() || !shown {
            return 0.0;
        }
        PANEL_TOP + ACTIVITY_HEAD + self.cards_shown(state) as f32 * CARD_PITCH + PANEL_BOTTOM
    }

    pub fn new(height: f32) -> Self {
        Self {
            members: None,
            lines: Vec::new(),
            made: None,
            shown: None,
            waiting: false,
            activity_cards: Vec::new(),
            activity_open: false,
            activity_for: (std::sync::Arc::from([]), None),
            scroll: crate::sync::Scroll::new(height),
            asked: 0,
            hidden: false,
            over: false,
            drag: None,
            voices: HashMap::new(),
        }
    }
}

pub const WIDTH: f32 = 265.0;
/// The least and the most its edge drags it to.
const LEAST: f32 = 200.0;
const MOST: f32 = 480.0;

/// The member list's width: as its edge was dragged, else [`WIDTH`].
pub fn width(layout: &crate::layout::Layout) -> f32 {
    layout
        .members_width
        .map_or(WIDTH, |width| width.clamp(LEAST, MOST))
        // Whole pixels, so lines along its edge don't shimmer as it's dragged.
        .round()
}

/// The list's width in a window `window` wide: narrower than it's kept
/// where the chat beside it would be left less than it reads in, and all the
/// chat's where it lies over it ([`crate::conversation::side_alone`]).
pub fn fitted(window: f32, layout: &crate::layout::Layout) -> f32 {
    let column = crate::conversation::column_width(window, layout);
    if crate::conversation::side_alone(window, layout) {
        return column;
    }
    width(layout)
        .min(column - crate::conversation::CHAT_LEAST)
        .max(LEAST)
        .round()
}

/// `width` within what the list may take: 200 to 480 px, and no more than
/// leaves the conversation 420 px.
fn room(app: &App, width: f32) -> f32 {
    let most = app.window.width
        - crate::free_layout::right_width(&app.layout)
        - crate::conversation::chat_left(app)
        - crate::thread::CHAT_KEPT;
    width.clamp(LEAST, most.clamp(LEAST, MOST))
}

/// The list, for the app's scroll tasks.
const LIST: &str = "members";

/// Scrolls the list back to its first line.
pub fn to_top() -> Task<Message> {
    to(0.0)
}

/// Scrolls the list this far down.
pub fn to(y: f32) -> Task<Message> {
    iced::widget::operation::scroll_to(
        LIST,
        iced::widget::scrollable::AbsoluteOffset {
            x: None,
            y: Some(y),
        },
    )
}

/// Where each line starts after the last, and the room above the first.
pub fn pitch() -> f32 {
    tall() + 2.0
}
pub const TOP: f32 = 8.0;
/// A line's height, as the lists' density is chosen (`access.rs`).
fn tall() -> f32 {
    42.0 + crate::access::list_room()
}
/// The counts' line pinned over the rows, "Members — N · Online — M".
const SUMMARY: f32 = 32.0;
/// Discord's boosting pink, the same in every theme.
pub(crate) const BOOST: u32 = 0xff73fa;
/// The Activity panel: its header, a card and the room each card keeps
/// under it, the room above and below the panel, and how many cards show
/// until it's opened.
const ACTIVITY_HEAD: f32 = 32.0;
const CARD: f32 = 68.0;
const CARD_PITCH: f32 = 76.0;
const PANEL_TOP: f32 = 8.0;
const PANEL_BOTTOM: f32 = 4.0;
const FIRST_CARDS: usize = 3;

/// What's done in the member list and its Activity panel.
#[derive(Clone, Debug)]
pub enum Event {
    /// The list's viewport, as its scrollable reports it.
    Scrolled(Viewport),
    /// The pointer came onto or left a member's row, by their id.
    Point(String, bool),
    /// A member's line was clicked, by their id.
    Open(String),
    /// The held member list's changes are due.
    Due,
    /// The header's toggle: hide the list, or show it.
    Toggle,
    /// The list's edge was dragged this far from where it was pressed, let
    /// go, or double-clicked, which gives it its own width back.
    Resize(f32),
    Resized,
    ResetWidth,
    /// The Activity panel's header: open or close it (or show the cards
    /// again).
    ToggleActivity,
    /// The Activity panel's eye: hide the cards, or show them.
    HideActivity,
    /// A card of the Activity panel was clicked, by whose it is: the
    /// cards may have moved since.
    OpenActivity(String),
}

/// A card of the Activity panel, from Discord's feed.
#[derive(Clone, Debug, PartialEq)]
pub struct ActivityCard {
    pub id: String,
    pub name: String,
    pub avatar: Option<String>,
    /// The game, artist or show, the words about when, and its picture.
    pub game: String,
    pub since: String,
    pub thumb: Option<String>,
    /// The kind's icon, as `Icon::activity` takes it.
    pub icon: u8,
    /// Going on now, which its icon and time show in green.
    pub live: bool,
}

/// How many of the Activity panel's cards show.
/// The Activity panel's height, which the list starts below.
pub fn activity_height(app: &App) -> f32 {
    app.roster.activity_height(
        app.client.state(),
        crate::panel_windows::members_listed(app),
    )
}

/// What the counts' line over the rows says, when there's a count: how
/// many members the list has, and how many of them are online.
pub fn summary(state: &AppState) -> Option<String> {
    let (members, online) = state.member_counts()?;
    let members = crate::shop::grouped(members);
    let online = online.map(crate::shop::grouped);
    Some(backcord_iced_kit::i18n::t(match online {
        Some(online) => format!("Members \u{2014} {members} \u{b7} Online \u{2014} {online}"),
        None => format!("Members \u{2014} {members}"),
    }))
}

/// How many people are in the voice channels of the server open, as
/// Member Count says; none outside a server.
pub fn in_voice(state: &AppState) -> Option<usize> {
    if !matches!(
        state.navigation,
        backcord_core::application::Navigation::Server(_)
    ) {
        return None;
    }
    Some(
        state
            .scoped_rooms()
            .filter(|room| room.voice && !room.direct)
            .map(|room| room.people.len())
            .sum(),
    )
}

/// The counts' line with Member Count's voice count after it.
pub fn with_voice(summary: String, count: usize) -> String {
    format!(
        "{summary} \u{b7} {}",
        backcord_iced_kit::i18n::t(format!("In voice \u{2014} {count}"))
    )
}

/// The counts' line's height, which the rows start below; none without a
/// count.
pub fn summary_height(state: &AppState) -> f32 {
    if state.member_counts().is_some() {
        SUMMARY
    } else {
        0.0
    }
}

/// Closes what shows in the member list's place, each as its own Close
/// does: a web page, the search, then the New Thread form, which asks first when
/// something is written in it, and the thread or conversation beside.
fn uncover(app: &mut App) -> Task<Message> {
    let mut tasks = Vec::new();
    crate::web_extras::close_beside();
    crate::reply_chain::close(app);
    if crate::search::beside(app) {
        let mut cx = crate::ctx::cx!(app);
        tasks.push(app.searching.update(crate::search::Event::Clear, &mut cx));
    }
    if app.client.state().new_thread().is_some() {
        tasks.push(crate::thread::update(app, crate::thread::Event::CloseForm));
    }
    // A thread gives its place back to the conversation kept beside, which
    // closes too.
    for _ in 0..2 {
        if app.client.state().aside.is_some() {
            tasks.push(crate::thread::update(app, crate::thread::Event::Close));
        }
    }
    Task::batch(tasks)
}

/// What's done in the member list and its Activity panel.
pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Scrolled(viewport) => {
            let was = app.roster.scroll.height;
            app.roster.scroll = Scroll::of(viewport);
            // A big server's rows come as they're scrolled to.
            let first = ((app.roster.scroll.offset - TOP) / pitch()).max(0.0) as usize;
            let window = backcord_core::backcord_discord::member_list::window(first);
            if window > 0 || app.roster.asked > 0 {
                app.roster.asked = window;
                app.client.dispatch(Action::ScrollMembers(first));
            }
            // Another size may show more elsewhere too.
            if (app.roster.scroll.height - was).abs() > 1.0 {
                return app.ask();
            }
            app.ask_scrolled(crate::sync::Scrolled::Members)
        }
        Event::Point(id, entered) => {
            point(&mut app.pointed.member, id, entered);
            app.ask()
        }
        Event::Open(id) => {
            let place = app
                .client
                .app
                .member_place(&id)
                .map(str::to_owned)
                .or_else(|| app.client.state().selected.clone());
            if let Some(task) = crate::picks::click(app, place, &id) {
                return task;
            }
            open_member(app, &id)
        }
        Event::Resize(by) => {
            let from = *app
                .roster
                .drag
                .get_or_insert(fitted(app.window.width, &app.layout));
            let wanted = room(app, from - by);
            app.layout.members_width = Some(crate::sidebar::on_pixels(wanted, app.device_scale()));
            Task::none()
        }
        Event::Resized => {
            app.roster.drag = None;
            crate::layout::store(app.client.root(), "members_width", width(&app.layout));
            app.ask()
        }
        Event::ResetWidth => {
            app.roster.drag = None;
            app.layout.members_width = None;
            crate::layout::store(app.client.root(), "members_width", None::<f32>);
            app.ask()
        }
        Event::Due => {
            app.roster.waiting = false;
            app.show_roster(true);
            app.ask()
        }
        // Its shortcut where nothing lists members: a list out of sight
        // would be hidden, and stay so.
        Event::Toggle if !app.header.members_available => Task::none(),
        // In its own window it isn't hidden: that one comes forward.
        Event::Toggle if app.panels.is_out(Panel::Members) => {
            crate::panel_windows::open(app, Panel::Members)
        }
        Event::Toggle => {
            // In a search's or a thread's place it shows, rather than be
            // hidden, and stay so, out of sight.
            let covered = crate::web_extras::beside(app)
                || crate::reply_chain::beside(app)
                || crate::search::beside(app)
                || crate::thread::aside_shown(app);
            let uncovered = if covered { uncover(app) } else { Task::none() };
            if crate::conversation::side_alone(app.window.width, &app.layout) {
                app.roster.over = covered || !app.roster.over;
            } else if app.layout.reading.on {
                // For as long as it's read: what's kept stays.
                app.layout.reading.members = covered || !app.layout.reading.members;
            } else {
                app.roster.hidden = !covered && !app.roster.hidden;
                app.layout.members_hidden = app.roster.hidden;
                crate::layout::store(app.client.root(), "members_hidden", app.roster.hidden);
            }
            // Hidden, the list lets its lines and pictures go.
            Task::batch([uncovered, app.sync(), app.ask()])
        }
        Event::ToggleActivity => {
            if app.client.state().activity_cards_hidden {
                return hide_activity(app, false);
            }
            app.roster.activity_open = !app.roster.activity_open;
            app.ask()
        }
        Event::HideActivity => {
            let hidden = !app.client.state().activity_cards_hidden;
            hide_activity(app, hidden)
        }
        Event::OpenActivity(id) => {
            let Some((index, card)) = app
                .roster
                .activity_cards
                .iter()
                .enumerate()
                .find(|(_, card)| card.id == id)
            else {
                return Task::none();
            };
            let (left, top) = corner(app);
            let top = top + PANEL_TOP + ACTIVITY_HEAD + index as f32 * CARD_PITCH;
            let at = Point::new(left - 8.0 - profile::WIDTH, top - 16.0);
            app.open_card(card.id.clone(), at)
        }
    }
}

/// Hides the Activity panel's cards or shows them, and keeps it.
fn hide_activity(app: &mut App, hidden: bool) -> Task<Message> {
    crate::layout::store(app.client.root(), "activity_cards_hidden", hidden);
    app.client.dispatch(Action::ActivityCardsHidden(hidden));
    Task::batch([app.sync(), app.ask()])
}

/// Makes the Activity panel's cards again from the core's feed, keeping
/// them when they come out the same.
pub fn make_activity_cards(app: &mut App) {
    let state = app.client.state();
    let cards = match (&state.selected, &app.roster.members) {
        (Some(room), Some(members)) if app.server => {
            activity_cards(state, room, members, backcord_core::clock::now_ms())
        }
        _ => Vec::new(),
    };
    if cards != app.roster.activity_cards {
        app.roster.activity_cards = cards;
    }
}

/// The list's left edge in a window `window` wide: Free Layout's
/// navigation at the right stands beside it there.
fn list_left(window: f32, layout: &crate::layout::Layout) -> f32 {
    window - crate::free_layout::right_width(layout) - fitted(window, layout)
}

/// The list's top left corner in the window what's done now was done in: the
/// main one, or its own, where a card has no room beside it and lies over it.
fn corner(app: &App) -> (f32, f32) {
    if app.panels.acting().is_some() {
        (0.0, crate::panel_windows::BAR)
    } else {
        (
            list_left(app.window.width, &app.layout),
            header::HEIGHT + 1.0,
        )
    }
}

/// A member's line was clicked: their card opens beside the list, its
/// top 16 px above the row's.
pub fn open_member(app: &mut App, id: &str) -> Task<Message> {
    // Found by id: the lines may have moved since the click.
    let Some((index, look)) = app
        .roster
        .lines
        .iter()
        .enumerate()
        .find_map(|(index, line)| match line {
            MemberLine::Member(look) if look.id == id => Some((index, look)),
            _ => None,
        })
    else {
        return Task::none();
    };
    let (left, top) = corner(app);
    let top = top
        + activity_height(app)
        + summary_height(app.client.state())
        + TOP
        + index as f32 * pitch()
        - app.roster.scroll.offset;
    let at = Point::new(left - 8.0 - profile::WIDTH, top - 16.0);
    let user = look.id.clone();
    app.open_card(user, at)
}

/// The pictures the Activity panel's cards show.
pub fn activity_pictures(app: &App) -> Vec<&str> {
    app.roster
        .activity_cards
        .iter()
        .take(app.roster.cards_shown(app.client.state()))
        .flat_map(|card| [card.avatar.as_deref(), card.thumb.as_deref()])
        .flatten()
        .collect()
}

/// How far a nameplate's palette reaches over its row: further pointed at,
/// furthest selected.
pub fn plate_end(pointed: bool, selected: bool) -> f32 {
    if selected {
        0.5
    } else if pointed {
        0.3
    } else {
        0.2
    }
}

/// What the channel's Activity panel shows: Discord's feed, in its order,
/// of those `state.activity_people` says it may show. Between two channels
/// of a server the last answer shows until this one's comes.
pub fn activity_cards(
    state: &AppState,
    room: &str,
    members: &[ChatMember],
    now_ms: u64,
) -> Vec<ActivityCard> {
    use backcord_core::{
        backcord_discord::activity_feed::Kind, chat::FeedEntry, discord::parse_room,
    };
    let Some((asked, people)) = &state.activity_people else {
        return Vec::new();
    };
    let server = |room| parse_room(room).map(|(server, _)| server);
    if server(asked) != server(room) {
        return Vec::new();
    }
    // What their presence says of it, which is more than the feed does.
    let doing = |member: &ChatMember, entry: &FeedEntry| {
        member
            .activities
            .iter()
            .find(|activity| match entry.kind {
                Kind::Game | Kind::Launched => {
                    activity.kind == ActivityKind::Playing && activity.name == entry.title
                }
                Kind::Listened => activity.kind == ActivityKind::Listening,
                Kind::Watched => activity.kind == ActivityKind::Watching,
                Kind::TopGame | Kind::TopArtist => false,
            })
            .cloned()
    };
    state
        .activity_feed
        .iter()
        .filter_map(|entry| {
            let person = people.iter().find(|person| person.id == entry.author)?;
            let live = entry.live_at(now_ms);
            let member = live
                .then(|| members.iter().find(|member| *member.id == *entry.author))
                .flatten();
            // Discord's client leaves out what someone offline "is" doing.
            if member.is_some_and(|member| member.presence == Some(Presence::Offline)) {
                return None;
            }
            let activity = member.and_then(|member| doing(member, entry));
            let since = match (entry.hours, entry.tracks) {
                (Some(hours), _) if entry.kind == Kind::TopGame => {
                    backcord_iced_kit::i18n::t(format!("Most played: {hours}h"))
                }
                (_, Some(tracks)) if entry.kind == Kind::TopArtist => {
                    backcord_iced_kit::i18n::t(format!("{tracks} tracks this week"))
                }
                _ if live => backcord_iced_kit::i18n::t(running_for(
                    activity
                        .as_ref()
                        .and_then(|activity| activity.start)
                        .unwrap_or(entry.at_ms),
                    now_ms,
                )),
                _ => backcord_iced_kit::i18n::t(finished_ago(entry.at_ms, now_ms)),
            };
            let picture = activity
                .as_ref()
                .and_then(|activity| activity.large_image.as_deref())
                .or(entry.picture.as_deref())
                .unwrap_or_default();
            let thumb = backcord_core::backcord_discord::activity::small_picture(picture);
            Some(ActivityCard {
                id: person.id.to_string(),
                name: person.name.to_string(),
                avatar: (!person.avatar.is_empty()).then(|| person.avatar.to_string()),
                icon: match entry.kind {
                    Kind::Game | Kind::Launched => 1,
                    Kind::Listened => 2,
                    Kind::Watched => 3,
                    Kind::TopGame | Kind::TopArtist => 5,
                },
                live,
                game: entry.title.to_string(),
                since,
                thumb: (!thumb.is_empty()).then(|| thumb.to_string()),
            })
        })
        .collect()
}

/// A running time as the activity panel words it: "for 12 min".
fn running_for(started_ms: u64, now_ms: u64) -> String {
    let minutes = now_ms.saturating_sub(started_ms) / 60_000;
    match minutes {
        0 => "just started".to_owned(),
        1..=59 => format!("for {minutes} min"),
        60..=1439 => format!("for {} hr", minutes / 60),
        _ => format!("for {} d", minutes / 1440),
    }
}

/// How long ago something finished as the activity panel words it, in
/// Discord's steps: "3h ago", "2d ago".
pub fn finished_ago(at_ms: u64, now_ms: u64) -> String {
    const MINUTE: u64 = 60;
    const HOUR: u64 = 60 * MINUTE;
    const DAY: u64 = 24 * HOUR;
    let seconds = now_ms.saturating_sub(at_ms) / 1000;
    match seconds {
        0..MINUTE => format!("{seconds}s ago"),
        MINUTE..HOUR => format!("{}m ago", seconds / MINUTE),
        _ if seconds < 12 * HOUR => format!("{}h ago", seconds / HOUR),
        _ if seconds < 9 * DAY => format!("{}d ago", (seconds / DAY).max(1)),
        _ if seconds < 28 * DAY => format!("{}w ago", seconds / (7 * DAY)),
        _ => format!("{}mo ago", (seconds / (30 * DAY)).max(1)),
    }
}

/// The account's own nameplate behind its card or a tile `height` tall,
/// with its palette's colour for the theme: .4 strong, .6 when `hot`,
/// playing when `play`. None without one, or with Show nameplates off.
pub fn account_plate<'a>(
    ctx: crate::ctx::Ctx<'a>,
    height: f32,
    hot: bool,
    play: bool,
) -> Option<(Element<'a, Message>, Option<Color>)> {
    let plate = account_nameplate(ctx)?;
    let picture = plate_picture(
        ctx,
        &plate.picture,
        height,
        8.0,
        if hot { 0.6 } else { 0.4 },
        play,
    )?;
    Some((picture, plate_palette(ctx, plate)))
}

/// The account's own nameplate covering its card's row, `size`, cut from
/// the middle of its picture, its corners `radius` (top left, top right,
/// bottom right, bottom left): .4 strong, .6 when `hot`, playing when
/// `play`, its still showing until the first frame. None without one, or
/// with Show nameplates off.
pub fn account_plate_covering<'a>(
    ctx: crate::ctx::Ctx<'a>,
    size: Size,
    radius: [f32; 4],
    hot: bool,
    play: bool,
) -> Option<(Element<'a, Message>, Option<Color>)> {
    let plate = account_nameplate(ctx)?;
    let url = &*plate.picture;
    let picture = ctx.state.pictures.get(url)?;
    let size = Size::new(size.width.round().max(1.0), size.height.round().max(1.0));
    let strength = if hot { 0.6 } else { 0.4 };
    let still = ctx.fit(picture, size.width as u32, size.height as u32, true);
    let moving = (play && ctx.state.cosmetics.moving)
        .then(|| {
            ctx.moving(
                &looks::animated_url(url),
                size,
                Rectangle::with_size(size),
                true,
            )
        })
        .flatten();
    let picture: Element<'a, Message> = match moving {
        Some(moving) => moving
            .forever()
            .still(still)
            .radius_each(radius)
            .opacity(strength)
            .into(),
        None => Pic::new(still?, size)
            .radius_each(radius)
            .opacity(strength)
            .into(),
    };
    Some((picture, plate_palette(ctx, plate)))
}

/// The account's nameplate, unless Show nameplates is off.
fn account_nameplate(ctx: crate::ctx::Ctx<'_>) -> Option<&backcord_core::chat::Nameplate> {
    let state = ctx.state;
    state
        .account_nameplate
        .as_ref()
        .filter(|_| !state.hide_nameplates)
}

/// A nameplate's palette colour on the theme shown.
fn plate_palette(
    ctx: crate::ctx::Ctx<'_>,
    plate: &backcord_core::chat::Nameplate,
) -> Option<Color> {
    plate
        .colors
        .map(|[dark, light]| hex(if ctx.look.theme.dark { dark } else { light }))
}

/// A nameplate's picture at a row's right end, `height` tall with the
/// row's corners of `radius`, at `strength`, its moving picture asked for
/// and played when `play`.
pub(crate) fn plate_picture<'a>(
    ctx: crate::ctx::Ctx<'a>,
    url: &str,
    height: f32,
    radius: f32,
    strength: f32,
    play: bool,
) -> Option<Element<'a, Message>> {
    let picture = ctx.state.pictures.get(url)?;
    let width = (height * picture.width as f32 / picture.height.max(1) as f32).round();
    let size = Size::new(width, height);
    let moving = (play && ctx.state.cosmetics.moving)
        .then(|| {
            ctx.moving(
                &looks::animated_url(url),
                size,
                Rectangle::with_size(size),
                false,
            )
        })
        .flatten();
    Some(match moving {
        // Looped, with its still until the first frame, which a plate's
        // size has a thread of its own make: the plate never blinks out.
        Some(moving) => moving
            .forever()
            .still(ctx.fit(picture, size.width as u32, size.height as u32, false))
            .radius(radius)
            .opacity(strength)
            .into(),
        None => Element::from(
            Pic::new(
                ctx.fit(picture, size.width as u32, size.height as u32, false)?,
                size,
            )
            .radius(radius)
            .opacity(strength),
        ),
    })
}

/// A nameplate's picture behind a row `height` tall whose corners are of
/// `radius`, playing, stronger pointed at or selected.
pub fn nameplate<'a>(
    ctx: crate::ctx::Ctx<'a>,
    url: &str,
    (height, radius): (f32, f32),
    pointed: bool,
    selected: bool,
    opacity: f32,
) -> Option<Element<'a, Message>> {
    let strength = if pointed || selected { 0.9 } else { 0.6 } * opacity;
    plate_picture(ctx, url, height, radius, strength, true)
}

impl<'a> View<'a> {
    pub fn members_view(self) -> Element<'a, Message> {
        let (first, last) = self.s.scroll.range(self.s.lines.len(), pitch(), TOP);
        let total = TOP + self.s.lines.len() as f32 * pitch() + 10.0;
        let mut rows = Rows::new(total);
        // In a window of its own who is in voice is dragged from it onto the
        // voice channels; beside the chat a press goes on as ever.
        let voiced = if self.cx.open.apart {
            crate::people::voice_spots(self.cx.state)
        } else {
            HashMap::new()
        };
        // With no counts' line the button is on the first heading's.
        let bare = self.cx.state.member_counts().is_none();
        for (index, line) in self.s.lines.iter().enumerate().take(last).skip(first) {
            let top = TOP + index as f32 * pitch();
            let (id, row) = match line {
                MemberLine::Heading { text, icon } => {
                    let heading = self.heading_row(text, icon.as_deref());
                    let heading = if bare && index == 0 {
                        row![container(heading).width(Length::Fill)]
                            .push(self.window_button())
                            .align_y(Alignment::Center)
                            .into()
                    } else {
                        heading
                    };
                    (text.as_str(), heading)
                }
                MemberLine::Member(look) => {
                    let room = voiced.get(look.id.as_str()).map(|(room, ..)| *room);
                    (look.id.as_str(), self.member_row(look, room))
                }
            };
            rows.push(key(id), top, tall(), container(row).padding([0, 8]));
        }
        // The chat's ground, an outline down its left edge.
        let (ground, edge) = (self.cx.look.theme.chat, self.cx.look.theme.outline_chat);
        let list = crate::widgets::Settle::with(
            scroll_view(rows)
                .id(LIST)
                .on_scroll(|viewport| Message::Members(Event::Scrolled(viewport)))
                .height(Length::Fill),
            |message| match message {
                Message::Members(Event::Scrolled(viewport)) => Some(viewport),
                _ => None,
            },
            |message| match message {
                Message::Members(Event::Point(id, entered)) => Some(crate::widgets::Pointed {
                    of: key(id),
                    entered: *entered,
                }),
                _ => None,
            },
            0.0,
        );
        // What the list is waiting for, or why it's empty, in a note over
        // it.
        let note = match &self.cx.state.members {
            None => Some(backcord_iced_kit::i18n::tr("Loading members...")),
            Some(Err(error)) => Some(*error),
            Some(Ok(members)) if members.is_empty() => {
                Some(backcord_iced_kit::i18n::tr("No one else has joined yet."))
            }
            Some(Ok(_)) => None,
        };
        let note = note.map(|note| {
            container(
                text(backcord_iced_kit::i18n::t(note))
                    .size(14)
                    .color(self.cx.look.theme.muted)
                    .width(Length::Fill),
            )
            .padding(16)
        });
        let list: Element<'a, Message> = column![]
            .push(self.activity_panel())
            .push(self.summary_row())
            .push(note)
            .push(
                self.cx
                    .state
                    .members
                    .is_none()
                    .then(|| skeleton(self.cx.look.theme)),
            )
            .push(list)
            .push(crate::view_extras::date_line(self.cx))
            .into();
        // All of a window of its own, whose edges size it.
        if self.cx.open.apart {
            return container(list)
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_| fill(ground))
                .into();
        }
        let list = container(row![bar(edge, 1, Length::Fill), list])
            .width(fitted(self.cx.look.window.width, self.cx.layout))
            .height(Length::Fill)
            .style(move |_| fill(ground));
        // The list before stays the moment the next one takes to come.
        let state = self.cx.state;
        let room = key(state.selected.as_deref().unwrap_or_default());
        let list = hold(list, "members", room, state.members.is_none());
        // Its edge drags it wider or narrower, over the line.
        let theme = self.cx.look.theme;
        let splitter = crate::widgets::Splitter::new(
            iced::Color::TRANSPARENT,
            theme.line,
            theme.faint,
            |by| Message::Members(Event::Resize(by)),
            Message::Members(Event::Resized),
            Message::Members(Event::ResetWidth),
        );
        iced::widget::stack![list, splitter].into()
    }

    /// The button that takes the list to its own window.
    fn window_button(self) -> Option<controls::IconButton<'a, Message>> {
        panel_windows::button(self.cx, Panel::Members).map(|button| button.size(24.0, 16).below())
    }

    /// The counts' line over the rows, pinned as they scroll, in a
    /// heading's look.
    fn summary_row(self) -> Option<Element<'a, Message>> {
        let mut summary = summary(self.cx.state)?;
        // Member Count: how many are in the server's voice channels too.
        if crate::settings::Tweak::MemberCount.on(&self.cx.layout.prefs)
            && let Some(count) = in_voice(self.cx.state)
        {
            summary = with_voice(summary, count);
        }
        // On its one line: with the voice count it can be wider than the list.
        let words = container(
            crate::elide::elide(summary)
                .size(14)
                .font(MEDIUM)
                .color(crate::style::heading(self.cx.look.theme)),
        )
        .width(Length::Fill);
        let words = panel_windows::with_menu(words.into(), Panel::Members);
        Some(
            container(
                row![words]
                    .push(self.window_button())
                    .align_y(Alignment::Center),
            )
            .padding(Padding {
                top: 12.0,
                right: 8.0,
                bottom: 0.0,
                left: 16.0,
            })
            .height(SUMMARY)
            .align_y(Alignment::Center)
            .into(),
        )
    }

    /// A group's heading: 14 px medium in the channel grey, 20 px above,
    /// its role's icon before it.
    fn heading_row(self, heading: &str, icon: Option<&str>) -> Element<'a, Message> {
        // The Terminal theme: the role and its count as a line of text.
        if crate::terminal::on(self.cx.look.theme) {
            // endcord's `Role (n)` for Discord's `ROLE — n`.
            let heading = match heading.rsplit_once(" — ") {
                Some((role, count)) => format!("{role} ({count})"),
                None => heading.to_owned(),
            };
            return container(crate::terminal::words(
                heading,
                15.0,
                self.cx.look.theme.text,
            ))
            .padding(Padding::ZERO.top(12.0).left(4.0))
            .height(tall())
            .align_y(Alignment::Center)
            .into();
        }
        let mut line = row![].spacing(8).align_y(Alignment::Center);
        if let Some(icon) = icon.and_then(|icon| self.cx.sharp_picture(icon, 20, false)) {
            line = line.push(Pic::square(icon, 20.0));
        }
        line = line.push(
            // A long role's name is cut short: the row has one line.
            crate::elide::elide(heading.to_owned())
                .size(14)
                .font(MEDIUM)
                .color(crate::style::heading(self.cx.look.theme)),
        );
        container(line)
            .padding(Padding {
                top: 20.0,
                right: 0.0,
                bottom: 4.0,
                left: 8.0,
            })
            .height(tall())
            .align_y(Alignment::Center)
            .into()
    }

    /// A member's row: the face with its decoration, both playing, and
    /// presence, the name in its style's font and its role's
    /// colour, the role icon, server tag, APP tag, crown, boosting gem and
    /// timeout's clock, the activity line, and the nameplate behind it all.
    /// With `voiced`, the voice channel they're in, a drag takes them out of
    /// it, onto another in the main window.
    fn member_row(self, look: &'a MemberLook, voiced: Option<&'a str>) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let pointed = self.cx.pointed.member.as_ref() == Some(&look.id);
        // The member whose card is open.
        let selected = self
            .cx
            .profiles
            .card
            .as_ref()
            .is_some_and(|card| card.user == look.id)
            || crate::picks::picked(self.cx.state, &look.id);
        let offline = look.offline();
        let (avatar_opacity, opacity) = if offline { (0.4, 0.5) } else { (1.0, 1.0) };
        let face = Face::new(look.avatar.as_deref(), &look.name, 32.0)
            .opacity(avatar_opacity)
            .decoration(look.decoration.as_deref(), true)
            .dot(
                look.presence
                    .filter(|presence| *presence != Presence::Offline)
                    .map(|presence| (presence, rgb(theme.sidebar), Point::new(20.0, 20.0))),
            );
        let own_color = crate::user_colors::of(&self.cx.layout.prefs, &look.id);
        let color = faded(
            own_color
                .or(crate::access::role(look.color))
                .map_or(theme.secondary, hex),
            opacity,
        );
        // A gradient or holographic role draws the name in its colours, as
        // the chat does; a colour of your own for them comes first.
        let gradient = crate::access::role_gradient(look.gradient).filter(|_| own_color.is_none());
        let name = self.cx.person_name(
            &look.name,
            NameInk::new(16.0, 500, color)
                .style(look.style.as_ref())
                .gradient(gradient)
                .flowing(pointed),
        );
        let mut name_line = row![]
            .push(crate::access::role_dot(look.color))
            .push(name)
            .spacing(4)
            .align_y(Alignment::Center);
        if let Some(icon) = look
            .role_icon
            .as_deref()
            .and_then(|icon| self.cx.sharp_picture(icon, 16, false))
        {
            name_line = name_line.push(Pic::square(icon, 16.0).opacity(opacity));
        }
        if let Some((letters, badge)) = &look.tag {
            name_line = name_line.push(self.cx.tag_chip(
                letters,
                badge.as_deref(),
                Chip {
                    size: 12.0,
                    font: SEMIBOLD,
                    height: 16.0,
                    pad: 4.0,
                    radius: 4.0,
                    fill: CHIP,
                    ink: theme.text,
                },
                opacity,
            ));
        }
        if look.bot {
            name_line = name_line.push(self.cx.bot_tag(opacity));
        }
        if let Some(platforms) = self.cx.platforms(&look.id, 14, opacity) {
            name_line = name_line.push(platforms);
        }
        // Better Activities: an icon for each of their activities, its
        // tooltip naming it.
        if crate::settings::presence_plugins::Plugin::BetterActivities.on(&self.cx.layout.prefs) {
            for (icon, name) in crate::status_plugins::activity_icons(&look.activities) {
                let glyph: Element<'_, Message> = self.cx.look.glyph(icon, 14, theme.muted).into();
                name_line = name_line.push(
                    tooltip(glyph, controls::tip(theme, name), tooltip::Position::Top).gap(6),
                );
            }
        }
        if look.owner {
            let gold = crate::theme::rgb(crate::style::seen(self.cx.look.theme, CROWN));
            let crown = self.cx.look.icon(Icon::Crown, 14, gold);
            name_line = name_line.push(Pic::square(crown, 14.0).opacity(opacity));
        } else if let Some(staff) = look.staff {
            name_line = name_line.push(crate::name_tags::staff_mark(
                self.cx.look,
                staff,
                14.0,
                opacity,
            ));
        }
        if let Some(boosting) = &look.boosting
            && self.cx.layout.prefs.boost_gems.unwrap_or(true)
        {
            let pink = crate::theme::rgb(crate::style::seen(self.cx.look.theme, BOOST));
            let gem = Pic::square(self.cx.look.icon(Icon::Gem, 14, pink), 14.0);
            name_line = name_line.push(
                tooltip(
                    gem,
                    controls::tip(theme, boosting.as_str()),
                    tooltip::Position::Top,
                )
                .gap(6),
            );
        }
        // Its tooltip says how long is left, as Discord's moderator view does.
        // One that ended since the list was made is over.
        let timed_out = look.timed_out
            && look
                .timed_out_until
                .is_none_or(|until| until > backcord_core::clock::now_ms());
        if timed_out {
            let clock: iced::Element<'_, crate::app::Message> =
                self.cx.look.glyph(Icon::Clock, 14, theme.danger).into();
            let left = look
                .timed_out_until
                .map(|until| until.saturating_sub(backcord_core::clock::now_ms()) / 1000)
                .filter(|left| *left > 0);
            name_line = name_line.push(match left {
                Some(left) => tooltip(
                    clock,
                    controls::tip(
                        theme,
                        backcord_iced_kit::i18n::t(format!(
                            "Timed out for {}",
                            crate::server_settings::people::time_left(left)
                        )),
                    ),
                    tooltip::Position::Top,
                )
                .gap(6)
                .into(),
                None => clock,
            });
        }
        // User Voice Show: a speaker for someone in voice, which goes there.
        if let Some((room, channel, server)) = self.s.voices.get(&look.id) {
            name_line = name_line.push(self.cx.voice_spot(
                (room.as_str(), channel.as_str(), server.as_str()),
                13.0,
                true,
            ));
        }
        // The Terminal theme: endcord's `● name`, the dot in the presence's
        // colour, no picture; the activity under it as ever.
        let terminal = crate::terminal::on(theme);
        let mut terminal_row = None;
        let mut person = None;
        if terminal {
            let dot = match look.presence {
                Some(Presence::Online | Presence::Mobile) => crate::style::good(theme),
                Some(Presence::Idle) => theme.idle,
                Some(Presence::DoNotDisturb) => theme.dnd,
                _ => iced::Color::TRANSPARENT,
            };
            let mut lines = iced::widget::column![name_line];
            if !look.status.is_empty() {
                lines = lines.push(self.cx.status_line(
                    &look.status,
                    StatusInk::under_name(self.cx.look.theme, opacity),
                ));
            }
            terminal_row = Some(
                row![
                    crate::terminal::words(crate::terminal::status_mark(look.presence), 15.0, dot),
                    lines
                ]
                .align_y(Alignment::Center),
            );
        } else {
            let mut made = Person::new(face, name_line);
            if !look.status.is_empty() {
                made = made.sub(self.cx.status_line(
                    &look.status,
                    StatusInk::under_name(self.cx.look.theme, opacity),
                ));
            }
            person = Some(made);
        }
        let plate = look.nameplate.as_ref().and_then(|(url, _)| {
            nameplate(self.cx, url, (tall(), 8.0), pointed, selected, opacity)
        });
        let content = match (person, terminal_row) {
            (Some(person), _) => container(self.cx.person(person)),
            (None, Some(line)) => container(line),
            (None, None) => container(Space::new()),
        }
        .width(Length::Fill)
        .padding(Padding {
            top: 0.0,
            right: if look.nameplate.is_some() { 12.0 } else { 8.0 },
            bottom: 0.0,
            left: 8.0,
        })
        .height(tall());
        // The ground the nameplate fades into.
        let ground = if selected {
            theme.active
        } else if pointed {
            theme.hover
        } else {
            theme.sidebar
        };
        let palette = look
            .nameplate
            .as_ref()
            .and_then(|(_, palette)| *palette)
            .map(hex);
        let plated = PlateRow::new(
            content,
            plate,
            palette,
            ground,
            plate_end(pointed, selected),
            opacity,
        );
        let id = look.id.clone();
        let menu_id = look.id.clone();
        let open_id = look.id.clone();
        let origin = self.member_list_origin();
        let area = mouse_area(
            container(plated)
                .width(Length::Fill)
                .height(tall())
                .clip(true)
                .style(move |_| container::Style {
                    background: if selected {
                        Some(MEMBER_OPEN.into())
                    } else {
                        pointed.then(|| MEMBER_HOVER.into())
                    },
                    border: crate::style::round(8),
                    ..Default::default()
                }),
        )
        .interaction(iced::mouse::Interaction::Pointer)
        .on_enter(Message::Members(Event::Point(id.clone(), true)))
        .on_exit(Message::Members(Event::Point(id, false)));
        // Dragged, a press is their card's only once it's let go.
        let area = if voiced.is_some() {
            area
        } else {
            area.on_press(Message::Members(Event::Open(open_id.clone())))
        };
        let keyed = Message::Members(Event::Open(open_id));
        let role = Role::Row {
            list: Listed::Members,
            selected,
        };
        let area = RightPress::new(area, move |at| {
            Message::PersonMenu(menu_id.clone(), at + origin)
        });
        let pressed = press(look.name.as_str(), role, theme.text, Some(keyed.clone()));
        let Some(room) = voiced else {
            return pressed.round(8.0, -1.0).wrap(area);
        };
        let user = look.id.clone();
        let drags = crate::widgets::Drags::new(area)
            .click(keyed)
            .dropped(Message::Arrange(crate::arrange::Event::Drop))
            .drag(move |_| {
                Message::Arrange(crate::arrange::Event::Take(room.to_owned(), user.clone()))
            });
        pressed.round(8.0, -1.0).wrap(drags)
    }

    /// Where the member list's rows start in the window, which a right
    /// click's point is taken from.
    fn member_list_origin(self) -> Vector {
        let (left, top) = if self.cx.open.apart {
            (0.0, panel_windows::BAR)
        } else {
            (
                list_left(self.cx.look.window.width, self.cx.layout) + 1.0,
                header::HEIGHT + 1.0,
            )
        };
        Vector::new(
            left,
            // Drawn only while the list shows.
            top + self.s.activity_height(self.cx.state, true) + summary_height(self.cx.state),
        )
    }

    /// The Activity panel over the list: "Activity — N" with its eye and
    /// chevron, then the first three cards (all of them once it's opened),
    /// as Discord's: 8 px corners and padding, an outline, the name, the
    /// title in bold, the kind's icon with the time, the picture.
    fn activity_panel(self) -> Option<Element<'a, Message>> {
        if self.s.activity_cards.is_empty() {
            return None;
        }
        let theme = self.cx.look.theme;
        let hidden = self.cx.state.activity_cards_hidden;
        let opens = self.s.activity_cards.len() > FIRST_CARDS || hidden;
        let mut head = row![
            text(backcord_iced_kit::i18n::t(format!(
                "Activity \u{2014} {}",
                self.s.activity_cards.len()
            )))
            .size(14)
            .font(MEDIUM)
            .color(theme.muted)
            .width(Length::Fill),
        ]
        .spacing(4)
        .align_y(Alignment::Center);
        let (eye, eye_label) = if hidden {
            (
                Icon::EyeOff,
                backcord_iced_kit::i18n::tr("Show Activity Cards"),
            )
        } else {
            (
                Icon::Eye,
                backcord_iced_kit::i18n::tr("Hide Activity Cards"),
            )
        };
        head = head.push(
            self.cx
                .look
                .icon_button(eye, eye_label, Message::Members(Event::HideActivity))
                .size(20.0, 16),
        );
        if opens {
            let icon = if self.s.activity_open && !hidden {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            };
            head = head.push(self.cx.look.glyph(icon, 16, theme.muted));
        }
        let lit = theme.wash(0.06);
        let head = iced::widget::button(
            container(head)
                .padding([0, 8])
                .height(ACTIVITY_HEAD)
                .align_y(Alignment::Center),
        )
        .padding(0)
        .on_press_maybe(opens.then_some(Message::Members(Event::ToggleActivity)))
        .style(lit_style(None, lit, 4.0))
        .by_keys_as(
            backcord_iced_kit::i18n::tr("Activity"),
            crate::widgets::press::Role::Button,
            theme.text,
            opens,
        );
        let mut panel = column![head].padding(Padding {
            top: PANEL_TOP,
            right: 8.0,
            bottom: PANEL_BOTTOM,
            left: 8.0,
        });
        for card in self
            .s
            .activity_cards
            .iter()
            .take(self.s.cards_shown(self.cx.state))
        {
            panel = panel.push(container(self.activity_card(card)).padding(Padding {
                bottom: CARD_PITCH - CARD,
                ..Padding::ZERO
            }));
        }
        Some(panel.into())
    }

    fn activity_card(self, card: &'a ActivityCard) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let tone = if card.live { theme.live } else { theme.muted };
        let mut when = row![].spacing(4).align_y(Alignment::Center);
        if let Some(icon) = Icon::activity(card.icon) {
            when = when.push(self.cx.look.glyph(icon, 16, tone));
        }
        when = when.push(
            text(card.since.as_str())
                .size(12)
                .color(tone)
                .wrapping(text::Wrapping::None),
        );
        let who = row![
            self.cx
                .avatar(card.avatar.as_deref(), &card.name, 16.0, 8.0, 1.0),
            crate::elide::elide(card.name.as_str())
                .size(14)
                .font(MEDIUM)
                .color(theme.secondary),
        ]
        .spacing(6)
        .align_y(Alignment::Center);
        let words = column![
            who,
            crate::elide::elide(card.game.as_str())
                .size(14)
                .font(SEMIBOLD)
                .color(theme.text),
            when,
        ]
        .spacing(2)
        .width(Length::Fill);
        let mut body = row![words].spacing(8).align_y(Alignment::Center);
        if let Some(thumb) = &card.thumb {
            let raised = theme.raised;
            body = body.push(match self.cx.sharp_picture(thumb, 48, true) {
                Some(picture) => Element::from(Pic::square(picture, 48.0).radius(8.0)),
                None => container(Space::new())
                    .width(48)
                    .height(48)
                    .style(move |_| rounded(raised, 8))
                    .into(),
            });
        }
        let (rest, lit, line) = (theme.wash(0.06), theme.wash(0.12), theme.line);
        let face = iced::widget::button(container(body).padding(8).height(CARD).clip(true))
            .padding(0)
            .width(Length::Fill)
            .on_press(Message::Members(Event::OpenActivity(card.id.clone())))
            .style(move |_, status| iced::widget::button::Style {
                background: Some(if controls::lights(status) { lit } else { rest }.into()),
                border: crate::style::edge(line, 8.0),
                ..Default::default()
            })
            .by_keys(format!("{}, {}", card.name, card.game), theme.text);
        // The panel is in no scrollable: the point is the window's already.
        let user = card.id.clone();
        RightPress::new(face, move |at| Message::PersonMenu(user.clone(), at)).into()
    }
}

#[cfg(test)]
mod tests {
    use super::{finished_ago, running_for};

    #[test]
    fn the_activity_panels_times_read_in_discords_steps() {
        let now = 100 * 24 * 3_600_000;
        let ago = |seconds: u64| finished_ago(now - seconds * 1000, now);
        assert_eq!(ago(42), "42s ago");
        assert_eq!(ago(5 * 60), "5m ago");
        assert_eq!(ago(3 * 3600), "3h ago");
        // From twelve hours a day, at least one.
        assert_eq!(ago(13 * 3600), "1d ago");
        assert_eq!(ago(10 * 86_400), "1w ago");
        assert_eq!(ago(40 * 86_400), "1mo ago");
        let since = |minutes: u64| running_for(now - minutes * 60_000, now);
        assert_eq!(since(0), "just started");
        assert_eq!(since(25), "for 25 min");
        assert_eq!(since(130), "for 2 hr");
        assert_eq!(since(3 * 1440), "for 3 d");
    }
}
