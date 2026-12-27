//! Undo Moderation Actions' bar and menu row (`settings/pages/
//! channel_extras_page.rs` has its switch): once Discord took something this
//! account did to members or to channels' permissions, a bar at the window's
//! foot says it for ten seconds with Undo beside it; the server's menu keeps
//! Undo for the last one. What counts and what puts it back is the core's
//! (`application/mod_undo.rs`).

use std::{
    cell::Cell,
    time::{Duration, Instant},
};

use backcord_core::application::{Action, ModDone, ModUndoInput, ModWhat};
use backcord_iced_kit::{
    i18n::{tf, tr},
    widgets::{come, ghost::shuts, motion::Kind},
};
use iced::{
    Alignment, Element, Length, Padding, Task,
    widget::{Space, button, column, container, row, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message},
    channel_extras, controls,
    fonts::BOLD,
    menus::{MenuAct, MenuRow},
    pictures::Icon,
};

/// How long the bar stays.
const STAYS: Duration = Duration::from_secs(10);
const WIDTH: f32 = 460.0;
/// Over the composer.
const FOOT: f32 = 88.0;
/// What its row's key starts with in `channel_extras::menu_act`.
const ROW: &str = "undo-mod:";

/// The bar.
#[derive(Default)]
pub struct State {
    /// The latest action it told of, by id.
    told: u64,
    /// Whether it shows, and since when.
    shows: bool,
    since: Cell<Option<Instant>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Undo(u64),
    /// The bar's × or its time's end, for the action it told of then.
    Gone(u64),
}

fn message(event: Event) -> Message {
    Message::ChannelExtras(channel_extras::Event::ModUndo(event))
}

/// After each change: a new action done brings the bar, for a while.
pub fn sync(app: &mut App) -> Task<Message> {
    let last = app.client.app.last_mod_done(None).map(|done| done.id);
    let bar = &mut app.channel_extras.undo;
    let Some(id) = last.filter(|id| *id > bar.told) else {
        return Task::none();
    };
    bar.told = id;
    bar.shows = true;
    bar.since.set(None);
    crate::after(STAYS, message(Event::Gone(id)))
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Undo(id) => {
            app.channel_extras.undo.shows = false;
            app.client.dispatch(Action::ModUndo(ModUndoInput::Undo(id)));
            app.sync()
        }
        Event::Gone(id) => {
            let bar = &mut app.channel_extras.undo;
            if bar.told == id {
                bar.shows = false;
            }
            Task::none()
        }
    }
}

/// What was done, and to whom: "Ann: timed out".
fn words(done: &ModDone) -> String {
    let what = match &done.what {
        ModWhat::RoleGiven(role) => tf("role {} given", std::slice::from_ref(role)),
        ModWhat::RoleTaken(role) => tf("role {} taken away", std::slice::from_ref(role)),
        ModWhat::Moved(to) => tf("moved to {}", std::slice::from_ref(to)),
        ModWhat::Nickname => tr("nickname changed").to_owned(),
        ModWhat::TimedOut => tr("timed out").to_owned(),
        ModWhat::TimeoutEnded => tr("timeout ended").to_owned(),
        ModWhat::Muted(true) => tr("server muted").to_owned(),
        ModWhat::Muted(false) => tr("server unmuted").to_owned(),
        ModWhat::Deafened(true) => tr("server deafened").to_owned(),
        ModWhat::Deafened(false) => tr("server undeafened").to_owned(),
        ModWhat::Banned => tr("banned from the server").to_owned(),
        ModWhat::Rights => tr("permissions changed").to_owned(),
        ModWhat::Several => tr("several changes").to_owned(),
    };
    let who = match done.names.as_slice() {
        [one] => one.clone(),
        many if done.what == ModWhat::Rights => tf("{} channels", &[many.len().to_string()]),
        many => tf("{} people", &[many.len().to_string()]),
    };
    format!("{who}: {what}")
}

/// Undo in the menu of the server `id`, for the last thing done there.
pub fn row_of(app: &App, id: &str) -> Option<MenuRow> {
    let done = app.client.app.last_mod_done(Some(id))?;
    Some(
        MenuRow {
            icon: Some(Icon::Restore),
            separated: true,
            ..MenuRow::plain(MenuAct::ChannelExtras, tf("Undo: {}", &[words(done)]))
        }
        .key(format!("{ROW}{}", done.id)),
    )
}

/// Its row was chosen, if `key` is its own.
pub fn chosen(app: &mut App, key: &str) -> Option<Task<Message>> {
    let id = key.strip_prefix(ROW)?.parse().ok()?;
    Some(update(app, Event::Undo(id)))
}

/// The bar, while it shows.
pub fn view(app: &App) -> Option<Element<'_, Message>> {
    let bar = &app.channel_extras.undo;
    let done = app
        .client
        .app
        .last_mod_done(None)
        .filter(|done| bar.shows && done.id == bar.told)?;
    let theme = &app.theme;
    let look = app.look();
    let mut lines = column![
        crate::elide::elide(words(done))
            .size(14)
            .font(BOLD)
            .color(theme.text)
    ]
    .spacing(2)
    .width(Length::Fill);
    // An unban gives back only the way in.
    if done.what == ModWhat::Banned {
        lines = lines.push(
            text(tr(
                "Undo lets them join again; roles and deleted messages don't come back.",
            ))
            .size(12)
            .color(theme.secondary),
        );
    }
    let undo = button(text(tr("Undo")).size(14).font(BOLD))
        .padding([4, 8])
        .on_press(message(Event::Undo(done.id)))
        .style(controls::ink_style(theme.link, theme.text))
        .by_keys(tr("Undo"), theme.text);
    let close = button(text("×").size(16))
        .padding([2, 6])
        .on_press(message(Event::Gone(done.id)))
        .style(controls::ink_style(theme.secondary, theme.text))
        .by_keys(tr("Dismiss"), theme.text);
    let (ground, edge) = (theme.raised, theme.edge);
    let card = container(
        row![
            look.glyph(Icon::Restore, 18, theme.secondary),
            lines,
            undo,
            close
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .padding(Padding::ZERO.left(14).right(8).top(8).bottom(8))
    .width(WIDTH.min(app.window.width - 32.0))
    .style(move |_| container::Style {
        background: Some(ground.into()),
        border: crate::style::edge(edge, 10.0),
        shadow: crate::style::raised_shadow(),
        ..Default::default()
    });
    let card = come::enters(
        crate::web_video::cover(iced::widget::opaque(card)),
        Some(&bar.since),
        come::How::Rise(16.0),
    );
    Some(
        column![
            Space::new().height(Length::Fill),
            container(shuts(card, "undo-mod", done.id, Kind::Menu))
                .width(Length::Fill)
                .align_x(Alignment::Center)
                .padding(Padding::ZERO.bottom(FOOT)),
        ]
        .into(),
    )
}
