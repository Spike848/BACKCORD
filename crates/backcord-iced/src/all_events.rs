//! The All Events page, a screen of the DM list: every server's scheduled
//! events in one list, those under way first and the rest under their day,
//! with a search, what to show, and the ones shown saved as a calendar
//! file. A click opens the event's own server's Events dialog, where the
//! rest is done. What it lists is the servers' own
//! (`application::all_events`): opening it asks nothing of Discord. Its
//! state is kept with the friends' screens (`Friends::events`).

use backcord_core::{
    application::{Action, EventsAction, EventsShown, ListedEvent, all_events},
    clock,
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length, Padding, Task,
    widget::{button, column, container, operation, row, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message},
    controls::{self, Kind, action, bar},
    ctx::Ctx,
    elide::elide,
    fonts::{BOLD, MEDIUM, SEMIBOLD},
    pictures::Icon,
    style::outlined,
    sync::Scroll,
    widgets::{Rows, scroll_view},
};

/// An event's row, a day's heading over its events, and a server's icon.
const ROW: f32 = 60.0;
const HEAD: f32 = 38.0;
const ICON: f32 = 40.0;
/// The list's id, which a change of what's shown scrolls back to its top.
const LIST: &str = "all-events";
/// The search field's.
const SEARCH: &str = "all-events-search";

/// What the page keeps.
#[derive(Clone, Debug, Default)]
pub struct State {
    pub shown: EventsShown,
    pub query: String,
    pub scroll: Option<Scroll>,
}

#[derive(Clone, Debug)]
pub enum Event {
    Show(EventsShown),
    Search(String),
    Scrolled(iced::widget::scrollable::Viewport),
    /// The Events dialog of a server, by its id.
    Open(String),
    /// The events shown, as one calendar file.
    Save,
}

fn message(event: Event) -> Message {
    Message::Friends(crate::friends::Event::AllEvents(event))
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Show(shown) => {
            app.friends.events.shown = shown;
            from_the_top(app)
        }
        Event::Search(query) => {
            app.friends.events.query = query;
            from_the_top(app)
        }
        Event::Scrolled(viewport) => {
            app.friends.events.scroll = Some(Scroll::of(viewport));
            app.ask()
        }
        Event::Open(server) => {
            app.client
                .dispatch(Action::Events(EventsAction::Open(server)));
            app.sync()
        }
        Event::Save => save(app),
    }
}

/// Another list: its top, and the icons it shows.
fn from_the_top(app: &mut App) -> Task<Message> {
    app.friends.events.scroll = None;
    Task::batch([
        operation::scroll_to(
            LIST,
            iced::widget::scrollable::AbsoluteOffset {
                x: None,
                y: Some(0.0),
            },
        ),
        app.ask(),
    ])
}

/// Asks where to save the events shown as one ICS file, and writes it
/// there. The preview's go nowhere.
fn save(app: &App) -> Task<Message> {
    let state = app.client.state();
    if state.preview {
        return Task::none();
    }
    let events = &app.friends.events;
    let calendars: Vec<_> = all_events(&state.servers, events.shown, &events.query)
        .iter()
        .filter_map(|listed| {
            app.client
                .app
                .event_calendar(&listed.server.id, &listed.event.id)
        })
        .collect();
    if calendars.is_empty() {
        return Task::none();
    }
    let now = i64::try_from(clock::now_ms() / 1000).unwrap_or_default();
    crate::server_dialogs::save_calendar(
        tr("Save as calendar file"),
        "events.ics".into(),
        backcord_core::application::events_ics(&calendars, now),
    )
}

/// A line of the list.
enum Line<'a> {
    Head(String),
    Event(ListedEvent<'a>),
}

/// The list's lines with their tops, and its height in all.
fn lines(ctx: Ctx<'_>) -> (Vec<(f32, Line<'_>)>, f32) {
    let events = &ctx.friends.events;
    let now = clock::now_ms() / 1000;
    let mut lines = Vec::new();
    let mut top = 0.0;
    let mut under = None;
    for listed in all_events(&ctx.state.servers, events.shown, &events.query) {
        // None for those under way, which come first.
        let day = (!listed.event.active).then(|| seconds(listed.start));
        let day = day.map(clock::date);
        if under != Some(day) {
            under = Some(day);
            let words = match day {
                None => tr("Happening now").to_owned(),
                Some(_) => day_words(seconds(listed.start), now),
            };
            lines.push((top, Line::Head(words)));
            top += HEAD;
        }
        lines.push((top, Line::Event(listed)));
        top += ROW;
    }
    (lines, top)
}

fn seconds(time: i64) -> u64 {
    u64::try_from(time).unwrap_or_default()
}

/// A day over its events: today, tomorrow or its date.
fn day_words(start: u64, now: u64) -> String {
    let days = clock::date(start)
        .zip(clock::date(now))
        .map(|(day, today)| (day - today).num_days());
    match days {
        Some(0) => tr("Today").to_owned(),
        Some(1) => tr("Tomorrow").to_owned(),
        _ => t(clock::day(start)),
    }
}

/// The lines in view and a little beyond.
fn in_view<'a, 'b>(
    ctx: Ctx<'a>,
    lines: &'b [(f32, Line<'a>)],
    total: f32,
) -> impl Iterator<Item = &'b (f32, Line<'a>)> {
    let scroll = ctx
        .friends
        .events
        .scroll
        .unwrap_or(Scroll::new(ctx.look.window.height));
    let offset = scroll.offset.min((total - scroll.height).max(0.0));
    let from = offset - crate::sync::MARGIN;
    let to = offset + scroll.height + crate::sync::MARGIN;
    lines
        .iter()
        .filter(move |(top, _)| *top + ROW >= from && *top <= to)
}

/// The servers' icons in view.
pub fn pictures(ctx: Ctx<'_>) -> Vec<String> {
    let (lines, total) = lines(ctx);
    let mut urls: Vec<String> = in_view(ctx, &lines, total)
        .filter_map(|(_, line)| match line {
            Line::Head(_) => None,
            Line::Event(listed) => listed.server.icon.clone(),
        })
        .collect();
    urls.dedup();
    urls
}

/// The page, which takes the whole column.
pub fn screen(ctx: Ctx<'_>) -> Element<'_, Message> {
    let theme = ctx.look.theme;
    let head = container(
        row![
            ctx.look.glyph(Icon::CalendarFilled, 22, theme.channel_read),
            elide(tr("All Events"))
                .size(16)
                .font(SEMIBOLD)
                .color(theme.channel_white),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .padding([0, 16])
    .height(48)
    .align_y(Alignment::Center);
    let page = column![head, bar(theme.line, Length::Fill, 1)]
        .width(Length::Fill)
        .height(Length::Fill);
    if ctx
        .state
        .servers
        .iter()
        .all(|server| server.events.is_empty())
    {
        return page
            .push(ctx.look.empty_screen(
                Icon::CalendarFilled,
                tr("No events coming up"),
                tr("The scheduled events of all your servers show here."),
                None,
            ))
            .into();
    }
    let (lines, total) = lines(ctx);
    let none = lines.is_empty();
    let body: Element<'_, Message> = if none {
        container(
            text(tr("No event matches that."))
                .size(14)
                .color(theme.secondary),
        )
        .padding([0, 8])
        .height(Length::Fill)
        .into()
    } else {
        list(ctx, &lines, total)
    };
    page.push(
        column![
            search(ctx),
            container(choices(ctx, !none)).padding(Padding::ZERO.right(16)),
            body
        ]
        .spacing(12)
        .height(Length::Fill)
        .padding(Padding {
            top: 16.0,
            left: 24.0,
            right: 0.0,
            bottom: 0.0,
        }),
    )
    .into()
}

fn search(ctx: Ctx<'_>) -> Element<'_, Message> {
    let theme = ctx.look.theme;
    let (ink, hint, selection) = (theme.text, theme.muted, theme.selection);
    let input = iced::widget::text_input(tr("Search events"), &ctx.friends.events.query)
        .id(iced::widget::Id::new(SEARCH))
        .size(16)
        .padding(0)
        .on_input(|typed| message(Event::Search(typed)))
        .style(move |_, _| iced::widget::text_input::Style {
            background: iced::Color::TRANSPARENT.into(),
            border: iced::Border::default(),
            icon: ink,
            placeholder: hint,
            value: ink,
            selection,
        });
    let ground = theme.sunken;
    let field = container(
        row![ctx.look.glyph(Icon::Search, 16, theme.secondary), input]
            .spacing(8)
            .align_y(Alignment::Center),
    )
    .padding([0, 14])
    .height(40)
    .width(Length::Fill)
    .align_y(Alignment::Center)
    .style(move |_| outlined(ground, iced::Color::TRANSPARENT, 8.0));
    container(field).padding(Padding::ZERO.right(16)).into()
}

/// What to show, and the button that saves it, with what it can't do.
fn choices(ctx: Ctx<'_>, any: bool) -> Element<'_, Message> {
    let theme = ctx.look.theme;
    let shown = ctx.friends.events.shown;
    let chip = |label: &'static str, which: EventsShown| -> Element<'_, Message> {
        let on = shown == which;
        let (ink, hover) = (theme.text, theme.hover);
        let quiet = theme.secondary;
        let face = button(text(label).size(14).font(MEDIUM))
            .padding([4, 12])
            .on_press(message(Event::Show(which)))
            .style(move |_, status| {
                let lit = controls::lights(status);
                button::Style {
                    background: (lit && !on).then(|| hover.into()),
                    text_color: if on || lit { ink } else { quiet },
                    border: crate::style::round(16),
                    ..Default::default()
                }
            })
            .by_keys(label, theme.text);
        // The chosen one's ground is under it, fading.
        let ground = theme.wash(if on { 0.1 } else { 0.0 });
        crate::widgets::motion::ground(face, ground, 16.0)
    };
    let line = row![
        chip(tr("All"), EventsShown::All),
        chip(tr("Interested"), EventsShown::Interested),
        chip(tr("Happening now"), EventsShown::UnderWay),
        action(
            theme,
            tr("Save as calendar file"),
            Kind::Plain,
            any.then(|| message(Event::Save)),
        ),
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    column![
        line.wrap().vertical_spacing(6),
        crate::form::note(
            theme,
            tr("The file has the events shown here. Later changes on Discord don't reach it."),
        ),
    ]
    .spacing(6)
    .into()
}

fn list<'a>(ctx: Ctx<'a>, lines: &[(f32, Line<'a>)], total: f32) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let now = clock::now_ms() / 1000;
    let mut rows = Rows::new(total + 16.0);
    for (top, line) in in_view(ctx, lines, total) {
        match line {
            Line::Head(words) => rows.push(
                crate::app::key(&format!("head:{words}")),
                *top,
                HEAD,
                container(
                    elide(words.clone())
                        .size(14)
                        .font(SEMIBOLD)
                        .color(theme.secondary),
                )
                .padding([0, 8])
                .height(HEAD)
                .align_y(Alignment::Center),
            ),
            Line::Event(listed) => rows.push(
                crate::app::key(&format!("{}:{}", listed.server.id, listed.event.id)),
                *top,
                ROW,
                container(event_row(ctx, listed, now)).padding(Padding::ZERO.right(16)),
            ),
        }
    }
    crate::widgets::Settle::new(
        scroll_view(rows)
            .id(iced::widget::Id::new(LIST))
            .on_scroll(|viewport| message(Event::Scrolled(viewport)))
            .height(Length::Fill),
        |message| match message {
            Message::Friends(crate::friends::Event::AllEvents(Event::Scrolled(viewport))) => {
                Some(viewport)
            }
            _ => None,
        },
    )
    .into()
}

/// An event: its server's icon, its name, then its server and when it is.
fn event_row<'a>(ctx: Ctx<'a>, listed: &ListedEvent<'a>, now: u64) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let (server, event) = (listed.server, listed.event);
    let (when, ink) = if event.active {
        (tr("Happening now").to_owned(), theme.live)
    } else if listed.canceled {
        (tr("Canceled").to_owned(), theme.muted)
    } else {
        let end = listed.end.and_then(|end| u64::try_from(end).ok());
        let twelve = ctx.layout.prefs.twelve_hour_clock;
        let words = clock::event(seconds(listed.start), end, now, twelve);
        (t(words), theme.secondary)
    };
    let mut name = row![
        elide(event.name.as_str())
            .size(16)
            .font(BOLD)
            .color(theme.text)
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    if event.interested_here() {
        name = name.push(ctx.look.glyph(Icon::Check, 16, theme.accent));
    }
    let face = row![
        ctx.avatar(server.icon.as_deref(), &server.name, ICON, 12.0, 1.0),
        column![
            name,
            row![
                elide(server.name.as_str()).size(14).color(theme.muted),
                elide(when.clone()).size(14).color(ink),
            ]
            .spacing(12),
        ]
        .spacing(2)
        .width(Length::Fill),
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    let hover = theme.hover;
    button(face)
        .width(Length::Fill)
        .height(ROW - 4.0)
        .padding([0, 8])
        .on_press(message(Event::Open(server.id.clone())))
        .style(move |_, status| button::Style {
            background: controls::lights(status).then(|| hover.into()),
            border: crate::style::round(8),
            ..Default::default()
        })
        .by_keys(
            format!("{}, {}, {when}", event.name, server.name),
            theme.text,
        )
}
