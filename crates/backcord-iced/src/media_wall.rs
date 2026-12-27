//! Media Wall, in Plugins: a conversation's pictures, videos and files over
//! the window, by month, found with Discord's own search a page at a time
//! as it's scrolled (`application/media_wall.rs`). Only the rows near the
//! view are built, and only their pictures are kept, small. A picture opens
//! in the viewer, which steps through the wall and jumps to its message; a
//! video or another file jumps there at once.

use std::{cell::RefCell, ops::Range, rc::Rc};

use backcord_core::{
    application::{Action, WallKind, WallPerson},
    chat::{WALL_TILE, WallItem},
    discord,
};
use chrono::Datelike;
use iced::{
    Alignment, Element, Length, Size, Task,
    widget::{Space, button, column, container, row, scrollable::Viewport, stack, text},
};

use crate::{
    app::{App, Message},
    controls::{self, Kind},
    ctx::Ctx,
    elide::elide,
    fonts::SEMIBOLD,
    icon_viewer::{OnWall, Shown},
    media::{Cover, Fit, Shot},
    message::attachments,
    widgets::press::ByKeys as _,
};
use backcord_iced_kit::i18n::{t, tf, tr};

/// The wall's list, which goes back to its top as another kind shows.
const LIST: &str = "media-wall";
/// A tile's side, the room between two, and how many a row holds at most.
const TILE: f32 = WALL_TILE as f32;
const GAP: f32 = 6.0;
const ACROSS: usize = 6;
/// A month's heading, and a file's card where only files show.
const MONTH: f32 = 34.0;
const CARD: f32 = 56.0;
/// The dialog's own room each side, and what it takes over and under the
/// list, the window's edges with it.
const SIDE: f32 = 20.0;
const AROUND: f32 = 220.0;
/// How much of a view is built above and below it.
const BEYOND: f32 = 0.6;

#[derive(Clone, Debug)]
pub enum Event {
    /// Opens it on a conversation, by its room id.
    Open(String),
    /// Opens it on what one person sent in a DM or a server, by its id.
    OpenPerson(String, WallPerson),
    Close,
    Kind(WallKind),
    Scrolled(Viewport),
    /// The next page, or the one that failed again.
    More,
    /// A tile: its picture in the viewer, or else its message.
    Show(usize),
    /// The viewer's Jump: the message of the item it shows.
    Jump(usize),
    /// The viewer steps to a picture before or after the one it shows.
    Step(isize),
}

fn event(event: Event) -> Message {
    Message::MediaWall(event)
}

/// What the window keeps of the wall while it's open.
#[derive(Default)]
pub struct Wall {
    /// How far down it's scrolled, and how tall its list is; zero until it
    /// says.
    scroll: f32,
    height: f32,
    /// Where it was scrolled to, and how many items showed, as the last page
    /// was asked for.
    asked: (f32, usize),
    /// The pictures the core was last told are near.
    pub near: Vec<String>,
    laid: RefCell<Option<(Key, Rc<Laid>)>>,
}

impl Wall {
    /// Scrolled to `scroll`, its list `height` tall.
    pub fn look_at(&mut self, scroll: f32, height: f32) {
        self.scroll = scroll;
        self.height = height;
    }
}

/// What its rows were laid out for: the conversation and kind, how many
/// items there were, how many go across, how many people are blocked or
/// ignored, and on a person's wall the rooms left out.
#[derive(Clone, PartialEq)]
struct Key {
    room: String,
    kind: WallKind,
    items: usize,
    across: usize,
    hidden: (usize, usize),
    sealed: Vec<String>,
}

/// A month, as its year and number.
type Month = Option<(i32, u32)>;

#[derive(Debug, PartialEq)]
enum Row {
    Month(Month),
    /// The items beside each other, by their place in the wall.
    Items(Vec<usize>),
}

/// The rows, and where each starts, the end of the last with them.
#[derive(Debug, Default)]
struct Laid {
    rows: Vec<Row>,
    tops: Vec<f32>,
    /// How many items aren't shown, from someone blocked or ignored.
    hidden: usize,
    /// How many aren't, from a room that asks something first.
    sealed: usize,
}

impl Laid {
    /// `items`, by their place and month, `across` a row, each `tall`.
    fn new(items: impl Iterator<Item = (usize, Month)>, across: usize, tall: f32) -> Self {
        let across = across.max(1);
        let mut rows: Vec<Row> = Vec::new();
        let mut last = None;
        for (index, month) in items {
            if last != Some(month) {
                last = Some(month);
                rows.push(Row::Month(month));
            }
            match rows.last_mut() {
                Some(Row::Items(items)) if items.len() < across => items.push(index),
                _ => rows.push(Row::Items(vec![index])),
            }
        }
        let mut top = 0.0;
        let mut tops = vec![top];
        for row in &rows {
            top += match row {
                Row::Month(_) => MONTH,
                Row::Items(_) => tall + GAP,
            };
            tops.push(top);
        }
        Self {
            rows,
            tops,
            hidden: 0,
            sealed: 0,
        }
    }

    /// The rows any of which is between `from` and `to` down the list.
    fn between(&self, from: f32, to: f32) -> Range<usize> {
        let last = self
            .tops
            .partition_point(|top| *top < to)
            .min(self.rows.len());
        let first = self
            .tops
            .partition_point(|top| *top <= from)
            .saturating_sub(1)
            .min(last);
        first..last
    }

    /// How many items show.
    fn shown(&self) -> usize {
        self.items(0..self.rows.len()).count()
    }

    fn top(&self, row: usize) -> f32 {
        self.tops.get(row).copied().unwrap_or_default()
    }

    fn items(&self, rows: Range<usize>) -> impl Iterator<Item = usize> + '_ {
        self.rows[rows]
            .iter()
            .flat_map(|row| match row {
                Row::Month(_) => &[][..],
                Row::Items(items) => items.as_slice(),
            })
            .copied()
    }
}

/// The month of a Unix time, here.
fn month(seconds: u64) -> Month {
    backcord_core::clock::date(seconds).map(|date| (date.year(), date.month()))
}

/// A month's heading, such as `October 2026`.
fn month_name(month: Month) -> String {
    let Some((year, month)) = month else {
        return String::new();
    };
    let name = match month {
        1 => tr("January"),
        2 => tr("February"),
        3 => tr("March"),
        4 => tr("April"),
        5 => tr("May"),
        6 => tr("June"),
        7 => tr("July"),
        8 => tr("August"),
        9 => tr("September"),
        10 => tr("October"),
        11 => tr("November"),
        _ => tr("December"),
    };
    format!("{name} {year}")
}

/// The dialog's width in `window`, how many tiles or cards go across, how
/// wide and tall each is, and the list's height.
fn sizes(window: Size, kind: WallKind) -> (f32, usize, Size, f32) {
    let most = (TILE + GAP) * ACROSS as f32 - GAP + 2.0 * SIDE;
    let width = most.min(window.width - 48.0).max(TILE + 2.0 * SIDE);
    let inside = width - 2.0 * SIDE;
    let height = (window.height - AROUND).clamp(120.0, 620.0);
    if matches!(kind, WallKind::Files | WallKind::Links) {
        let across = if inside >= 520.0 { 2 } else { 1 };
        let wide = (inside - GAP * (across - 1) as f32) / across as f32;
        return (width, across, Size::new(wide, CARD), height);
    }
    let across = (((inside + GAP) / (TILE + GAP)) as usize).clamp(1, ACROSS);
    (width, across, Size::new(TILE, TILE), height)
}

/// Whether `item` is from someone this account blocked or ignores, whose
/// files the wall leaves out.
fn hidden(ctx: Ctx<'_>, item: &WallItem) -> bool {
    discord::sender_user(&item.message.sender).is_some_and(|user| {
        ctx.state.is_blocked(user)
            || ctx
                .state
                .discord_ignored
                .iter()
                .any(|ignored| ignored == user)
    })
}

/// The wall's rows as they are now, laid out again only when what they're
/// of changed.
fn laid(app: &App) -> Rc<Laid> {
    let ctx = app.ctx();
    let Some(wall) = &ctx.state.media_wall else {
        return Rc::default();
    };
    let (_, across, tile, _) = sizes(app.window, wall.kind);
    let key = Key {
        room: wall.room.clone(),
        kind: wall.kind,
        items: wall.items.len(),
        across,
        hidden: (
            ctx.state.discord_blocked.len(),
            ctx.state.discord_ignored.len(),
        ),
        sealed: crate::person_wall::sealed(app, wall),
    };
    let mut kept = app.media_wall.laid.borrow_mut();
    if let Some((of, laid)) = kept.as_ref()
        && *of == key
    {
        return laid.clone();
    }
    let open = |item: &WallItem| !key.sealed.contains(&item.room);
    let sealed = wall.items.iter().filter(|item| !open(item)).count();
    let shown: Vec<(usize, Month)> = wall
        .items
        .iter()
        .enumerate()
        .filter(|(_, item)| open(item) && !hidden(ctx, item))
        .map(|(index, item)| (index, month(item.message.timestamp)))
        .collect();
    let left_out = wall.items.len() - sealed - shown.len();
    let mut made = Laid::new(shown.into_iter(), across, tile.height);
    made.hidden = left_out;
    made.sealed = sealed;
    let made = Rc::new(made);
    *kept = Some((key, made.clone()));
    made
}

/// The rows built now: those in view and a little beyond.
fn built(app: &App, laid: &Laid) -> Range<usize> {
    let wall = &app.media_wall;
    let height = if wall.height > 0.0 {
        wall.height
    } else {
        let kind = app
            .client
            .state()
            .media_wall
            .as_ref()
            .map_or(WallKind::All, |wall| wall.kind);
        sizes(app.window, kind).3
    };
    laid.between(
        wall.scroll - height * BEYOND,
        wall.scroll + height * (1.0 + BEYOND),
    )
}

/// Whether the item's picture is covered, itself or with its whole
/// message, until it's shown in the chat, or never shown: it isn't
/// downloaded either.
fn covered(ctx: Ctx<'_>, item: &WallItem) -> Option<Cover> {
    let file = item.attachment()?;
    let whole = crate::message::covered_on_card(ctx, &item.message).map(|_| Cover::Spoiler);
    whole.or_else(|| {
        let shown = crate::message::reveal_key(&item.message.item, item.index);
        attachments::cover_in_list(ctx, Some(&item.room), &item.message, file).filter(|cover| {
            *cover == Cover::Blocked || !ctx.lanes.timeline.revealed.contains(&shown)
        })
    })
}

/// The pictures near the view: the one the viewer shows, then the tiles'.
fn near(app: &App) -> Vec<String> {
    let ctx = app.ctx();
    let Some(wall) = &ctx.state.media_wall else {
        return Vec::new();
    };
    let laid = laid(app);
    let viewed = app
        .icon
        .as_ref()
        .filter(|shown| shown.wall.is_some())
        .map(|shown| shown.url.clone());
    let tiles = laid
        .items(built(app, &laid))
        .filter_map(|index| wall.items.get(index))
        .filter(|item| covered(ctx, item).is_none())
        .filter_map(|item| item.thumb.clone());
    viewed.into_iter().chain(tiles).collect()
}

/// Tells the core which pictures are near the view, when they changed: the
/// others go.
pub fn wall_sync(app: &mut App) {
    if app.client.state().media_wall.is_none() {
        // Closed by the core, as another account's is.
        if app.icon.as_ref().is_some_and(|shown| shown.wall.is_some()) {
            app.icon = None;
        }
        if !app.media_wall.near.is_empty() {
            app.media_wall = Wall::default();
        }
        return;
    }
    // Its conversation locked since, or the screen shared.
    let room = app
        .client
        .state()
        .media_wall
        .as_ref()
        .map(|wall| &wall.room);
    if app.stream_hidden() || room.is_some_and(|room| crate::split::asks_first(app, room)) {
        close(app);
        return;
    }
    let near = near(app);
    if near != app.media_wall.near {
        app.media_wall.near.clone_from(&near);
        app.client.dispatch(Action::MediaWallNear(near));
        app.win.pictures.prune();
    }
}

/// The wall's item at `index` in the viewer, if it's a picture that may
/// show.
fn viewed(app: &App, index: usize) -> Option<Shown> {
    let ctx = app.ctx();
    let wall = ctx.state.media_wall.as_ref()?;
    let item = wall.items.get(index)?;
    let file = item.attachment()?;
    let url = item.view.clone()?;
    let sealed = crate::person_wall::sealed(app, wall).contains(&item.room);
    if sealed || covered(ctx, item).is_some() || hidden(ctx, item) {
        return None;
    }
    let sent = backcord_core::clock::sent(
        item.message.timestamp,
        backcord_core::clock::now_ms() / 1000,
        ctx.layout.prefs.twelve_hour_clock,
        false,
    );
    Some(Shown {
        url,
        title: backcord_core::security::shown_name(&file.name).into_owned(),
        fallback: item.thumb.iter().cloned().collect(),
        zoom: 1.0,
        wall: Some(OnWall {
            index,
            natural: file.dimensions,
            original: file.url.as_deref().map(str::to_owned),
            from: format!("{} · {}", item.message.author, t(sent)),
        }),
    })
}

/// Closes the wall and brings the message of its item at `index` into view.
fn jump(app: &mut App, index: usize) -> Task<Message> {
    let target = app
        .client
        .state()
        .media_wall
        .as_ref()
        .and_then(|wall| wall.items.get(index))
        .map(|item| (item.room.clone(), item.message.item.clone()));
    let Some((room, item)) = target else {
        return Task::none();
    };
    close(app);
    app.client.dispatch(Action::JumpInRoom { room, item });
    app.sync()
}

/// Whether the next page is due with `left` still to scroll: as the end
/// nears, once one that failed was tried again by hand. What's under the
/// rows changes height as a page comes, which reads as a scroll: a page that
/// showed nothing new brings no other until the list is scrolled, or Load
/// more pressed.
pub fn due(app: &App, left: f32) -> bool {
    let wall = &app.media_wall;
    let (scroll, shown) = wall.asked;
    let more = |wall: &backcord_core::application::MediaWall| {
        wall.more() && !wall.loading && wall.error.is_none()
    };
    left < wall.height
        && app.client.state().media_wall.as_ref().is_some_and(more)
        && ((wall.scroll - scroll).abs() >= 1.0 || laid(app).shown() != shown)
}

/// Asks for the next page, from where the list is now.
pub fn ask_more(app: &mut App) {
    app.media_wall.asked = (app.media_wall.scroll, laid(app).shown());
    app.client.dispatch(Action::MoreMediaWall);
}

pub fn close(app: &mut App) {
    if app.icon.as_ref().is_some_and(|shown| shown.wall.is_some()) {
        app.icon = None;
    }
    app.media_wall = Wall::default();
    app.client.dispatch(Action::CloseMediaWall);
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        // Its question first, which only the open conversation asks.
        Event::Open(room) | Event::OpenPerson(room, _) if crate::split::asks_first(app, &room) => {
            app.client.dispatch(Action::Open(room));
            app.sync()
        }
        Event::Open(_) | Event::OpenPerson(..) if app.stream_hidden() => Task::none(),
        Event::OpenPerson(place, person) => {
            app.media_wall = Wall::default();
            app.client
                .dispatch(Action::OpenPersonWall { place, person });
            app.sync()
        }
        Event::Open(room) => {
            app.media_wall = Wall::default();
            app.client.dispatch(Action::OpenMediaWall(room));
            app.sync()
        }
        Event::Close => {
            close(app);
            app.sync()
        }
        Event::Kind(kind) => {
            app.media_wall = Wall::default();
            app.client.dispatch(Action::MediaWallKind(kind));
            Task::batch([
                app.sync(),
                iced::widget::operation::snap_to(
                    iced::widget::Id::new(LIST),
                    iced::widget::scrollable::RelativeOffset::START,
                ),
            ])
        }
        Event::Scrolled(viewport) => {
            let height = viewport.bounds().height;
            app.media_wall.look_at(viewport.absolute_offset().y, height);
            let left =
                viewport.content_bounds().height - app.media_wall.scroll - app.media_wall.height;
            if due(app, left) {
                ask_more(app);
            }
            wall_sync(app);
            Task::none()
        }
        Event::More => {
            ask_more(app);
            app.sync()
        }
        Event::Show(index) => {
            if let Some(opened) = crate::person_wall::open_link(app, index) {
                return opened;
            }
            match viewed(app, index) {
                Some(shown) => {
                    app.icon = Some(shown);
                    app.sync()
                }
                None => jump(app, index),
            }
        }
        Event::Jump(index) => jump(app, index),
        Event::Step(by) => {
            let Some(at) = app
                .icon
                .as_ref()
                .and_then(|shown| shown.wall.as_ref())
                .map(|wall| wall.index)
            else {
                return Task::none();
            };
            let count = app
                .client
                .state()
                .media_wall
                .as_ref()
                .map_or(0, |wall| wall.items.len());
            let next = if by < 0 {
                (0..at).rev().find_map(|index| viewed(app, index))
            } else {
                (at + 1..count).find_map(|index| viewed(app, index))
            };
            let Some(shown) = next else {
                return Task::none();
            };
            app.icon = Some(shown);
            app.sync()
        }
    }
}

/// The wall, while it's open.
pub fn view(app: &App) -> Option<Element<'_, Message>> {
    let ctx = app.ctx();
    let wall = ctx.state.media_wall.as_ref()?;
    let theme = ctx.look.theme;
    let (width, _, tile, height) = sizes(app.window, wall.kind);
    let laid = laid(app);
    let mut kinds = row![].spacing(4).align_y(Alignment::Center);
    for &kind in crate::person_wall::kinds(wall) {
        let lit = kind == wall.kind;
        kinds = kinds.push(
            controls::action(
                theme,
                crate::person_wall::kind_name(wall, kind),
                if lit { Kind::Plain } else { Kind::Ghost },
                Some(event(Event::Kind(kind))),
            )
            .small(),
        );
    }
    let mut head = column![
        ctx.look
            .dialog_head(crate::person_wall::title(wall), event(Event::Close)),
        kinds
    ]
    .spacing(12);
    let mut notes: Vec<String> = Vec::new();
    notes.extend(crate::person_wall::place_name(ctx, wall));
    if wall.pages > 0 {
        let looked = [wall.looked().to_string(), wall.total.to_string()];
        notes.push(if wall.kind == WallKind::Links {
            tf("{} of {} messages with links looked through", &looked)
        } else {
            tf("{} of {} messages with files looked through", &looked)
        });
    }
    if laid.sealed > 0 {
        notes.push(tf(
            "{} in channels that ask something first left out",
            &[laid.sealed.to_string()],
        ));
    }
    if laid.hidden > 0 {
        notes.push(tf(
            "{} from people you blocked or ignored left out",
            &[laid.hidden.to_string()],
        ));
    }
    if wall.indexing_older {
        notes.push(tr("Discord is still indexing older messages").to_owned());
    }
    if !notes.is_empty() {
        head = head.push(elide(notes.join(" · ")).size(12).color(theme.muted));
    }
    let rows = built(app, &laid);
    let mut list = column![Space::new().height(laid.top(rows.start))].width(Length::Fill);
    for at in rows.clone() {
        list = list.push(match &laid.rows[at] {
            Row::Month(month) => Element::from(
                container(
                    text(month_name(*month))
                        .size(14)
                        .font(SEMIBOLD)
                        .color(theme.secondary),
                )
                .height(MONTH)
                .align_y(Alignment::Center),
            ),
            Row::Items(items) => {
                let mut line = row![].spacing(GAP);
                for &index in items {
                    if let Some(item) = wall.items.get(index) {
                        line = line.push(tile_view(ctx, item, index, wall.kind, tile));
                    }
                }
                container(line).height(tile.height + GAP).into()
            }
        });
    }
    let end = laid.top(laid.rows.len());
    list = list.push(Space::new().height((end - laid.top(rows.end)).max(0.0)));
    list = list.push(foot(ctx, wall, laid.rows.is_empty()));
    let list = crate::widgets::Settle::new(
        crate::widgets::scroll_view(list)
            .id(iced::widget::Id::new(LIST))
            .on_scroll(|viewport| event(Event::Scrolled(viewport)))
            .height(Length::Fixed(height)),
        |message| match message {
            Message::MediaWall(Event::Scrolled(viewport)) => Some(viewport),
            _ => None,
        },
    );
    Some(crate::dialog::dialog(
        theme,
        column![head, list].spacing(12).padding(SIDE).into(),
        width,
        event(Event::Close),
    ))
}

/// What's under the last row: that more is coming or could, why it didn't
/// come, or that there's nothing.
fn foot<'a>(
    ctx: Ctx<'a>,
    wall: &'a backcord_core::application::MediaWall,
    empty: bool,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let note = |words: String| text(words).size(14).color(theme.muted);
    let again = |words: &'static str| {
        controls::action(theme, tr(words), Kind::Plain, Some(event(Event::More))).small()
    };
    let foot = if let Some(error) = &wall.error {
        column![note(t(error.as_str())), again("Try again")]
    } else if wall.indexing {
        let words = note(tr("Discord is indexing this conversation. It may take a while.").into());
        if wall.loading {
            column![words]
        } else {
            column![words, again("Try again")]
        }
    } else if wall.loading {
        column![note(tr("Loading…").into())]
    } else if wall.more() {
        column![again("Load more")]
    } else if empty {
        column![note(tr("Nothing here.").into())]
    } else {
        return Space::new().into();
    };
    container(foot.spacing(8).align_x(Alignment::Center))
        .width(Length::Fill)
        .padding([12, 0])
        .align_x(Alignment::Center)
        .into()
}

/// A tile: the picture, or a video's first frame under a play mark, or a
/// file's kind and name; where only files show, a card with its sender too.
fn tile_view<'a>(
    ctx: Ctx<'a>,
    item: &'a WallItem,
    index: usize,
    kind: WallKind,
    size: Size,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    if let Some(link) = &item.link {
        return crate::person_wall::link_card(ctx, item, link, index, size);
    }
    let Some(file) = item.attachment() else {
        return Space::new().width(size.width).into();
    };
    // Its message covered in the chat, not even its name says what it is.
    let name = match crate::message::covered_on_card(ctx, &item.message) {
        Some(line) => line.to_owned(),
        None => backcord_core::security::shown_name(&file.name).into_owned(),
    };
    let covers = covered(ctx, item).is_some();
    // A picture Discord makes no preview of is shown as a file, by its name.
    let media =
        file.video || ((file.image || file.gif.is_some()) && (covers || item.thumb.is_some()));
    let icon = |side: u32| {
        ctx.look
            .glyph(attachments::file_icon(&file.name), side, theme.secondary)
    };
    let detail = || {
        let mut said = vec![item.message.author.clone()];
        said.extend(file.size.map(backcord_core::chat::file_size));
        said.join(" · ")
    };
    let face: Element<'a, Message> = if kind == WallKind::Files {
        container(
            row![
                icon(28),
                column![
                    elide(name.clone()).size(14).color(theme.text),
                    elide(detail()).size(12).color(theme.muted),
                ]
                .spacing(2)
                .width(Length::Fill),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
        .padding([0, 12])
        .center_y(Length::Fill)
        .into()
    } else if media {
        let cover = covered(ctx, item);
        let picture = item
            .thumb
            .as_ref()
            .filter(|_| cover.is_none())
            .and_then(|url| ctx.state.pictures.get(url));
        let shot = ctx.shot(
            Shot::new(picture, size)
                .fit(Fit::Cover)
                .radius(6.0)
                .cover(cover)
                .comes_after(&("media-wall", &item.message.item, item.index), index),
        );
        let over: Option<Element<'a, Message>> = if cover.is_some() {
            None
        } else if file.video && file.gif.is_none() {
            Some(attachments::play_badge(ctx))
        } else {
            None
        };
        match over {
            Some(over) => stack![shot, container(over).center(Length::Fill)].into(),
            None => shot,
        }
    } else {
        container(
            column![
                icon(36),
                elide(name.clone()).size(12).color(theme.text).shrink(),
                elide(detail()).size(11).color(theme.muted).shrink(),
            ]
            .spacing(6)
            .align_x(Alignment::Center),
        )
        .padding(8)
        .center(Length::Fill)
        .into()
    };
    let ground = (kind == WallKind::Files || !media).then(|| theme.wash(0.04));
    button(face)
        .padding(0)
        .width(size.width)
        .height(size.height)
        .style(controls::lit_style(ground, theme.wash(0.08), 6.0))
        .on_press(event(Event::Show(index)))
        .by_keys(name, theme.text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_go_by_month_and_only_those_near_are_built() {
        let october = Some((2026, 10));
        let september = Some((2026, 9));
        let items = [october; 5].into_iter().chain([september; 2]).enumerate();
        let laid = Laid::new(items, 3, 100.0);
        assert_eq!(
            laid.rows,
            [
                Row::Month(october),
                Row::Items(vec![0, 1, 2]),
                Row::Items(vec![3, 4]),
                Row::Month(september),
                Row::Items(vec![5, 6]),
            ]
        );
        let row = 100.0 + GAP;
        assert_eq!(laid.top(5), 2.0 * MONTH + 3.0 * row);
        // From the first row of tiles into the second.
        assert_eq!(laid.between(MONTH, MONTH + row + 1.0), 1..3);
        assert_eq!(laid.between(-50.0, 1.0), 0..1);
        assert_eq!(laid.between(0.0, 10_000.0), 0..5);
        assert_eq!(laid.items(1..5).collect::<Vec<_>>(), [0, 1, 2, 3, 4, 5, 6]);
        let none = Laid::new(std::iter::empty(), 3, 100.0);
        assert_eq!(none.between(0.0, 100.0), 0..0);
        assert_eq!(Laid::default().between(0.0, 100.0), 0..0);
    }

    #[test]
    fn it_fits_the_window() {
        for width in [360.0, 700.0, 1920.0] {
            let window = Size::new(width, 500.0);
            for kind in WallKind::PERSON {
                let (dialog, across, tile, height) = sizes(window, kind);
                assert!(dialog <= width, "{width}");
                let row = tile.width * across as f32 + GAP * (across - 1) as f32;
                assert!(row <= dialog - 2.0 * SIDE + 0.5, "{width} {kind:?}");
                assert!(height < window.height);
            }
        }
        assert_eq!(month_name(Some((2026, 10))), "October 2026");
    }
}
