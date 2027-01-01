//! Channel Peek and Mouse Gestures (`settings/pages/ways_around_page.rs`),
//! both off unless turned on. Channel Peek: with Alt alone held and the
//! pointer resting on a channel or DM of the sidebar, its newest messages show
//! over the chat until either goes. The core reads them without opening the
//! room (`Application::peek`), so nothing is marked read and the chat under it
//! keeps its place. Mouse Gestures: a stroke drawn with the right button
//! (`widgets::Strokes`) goes back or forward, or to an end of what's new.

use std::{collections::HashMap, time::Duration};

use backcord_core::{
    application::{Action, AppState, Peek},
    chat::InboxMessage,
};
use backcord_iced_kit::i18n::tr;
use iced::{
    Alignment, Element, Length, Task,
    keyboard::{self, Modifiers, key::Named},
    widget::{column, container, row, text},
};

use crate::{
    after,
    app::{App, Message},
    elide::elide,
    fonts::BOLD,
    settings::ways_around_page::{WaysAround, is_on},
    widgets::{
        Stroke,
        come::{How, appear},
        scroll_view,
    },
    window_bar,
};

/// How long the pointer rests on a room with the key held before it's looked
/// into: Alt+Tab, or the pointer passing over the list, asks for nothing.
const REST: Duration = Duration::from_millis(250);
/// The card: its most width and height, and its distance from the window's
/// and the lists' edges.
const WIDTH: f32 = 560.0;
const HEIGHT: f32 = 620.0;
const MARGIN: f32 = 12.0;

#[derive(Clone, Debug)]
pub enum Event {
    /// The pointer rested on the room, unless another wait began since.
    Rested(u64),
    /// Mouse Gestures: a stroke was drawn.
    Drawn(Stroke),
}

/// What they keep while BACKCORD runs.
#[derive(Default)]
pub struct State {
    /// The room under the pointer with the key held, and which wait it is.
    wanted: Option<String>,
    pub wait: u64,
    /// The peeked messages' text laid out, by id.
    bodies: HashMap<String, crate::markdown::Body>,
}

impl State {
    /// The account was left: the room looked into was its own.
    pub(crate) fn account_left(&mut self) {
        self.wanted = None;
        self.wait += 1;
        self.bodies = HashMap::new();
    }
}

/// The chats show, with nothing over them that takes the keys.
fn at_the_chats(app: &App) -> bool {
    !app.lock.locked
        && crate::signin::workspace(app)
        && !app.win.settings.is_open()
        && !app.dialog_holds_keys()
}

// ---------------------------------------------------------------------------
// Channel Peek

/// The room to look into now: under the pointer, with Alt alone held.
fn wanted(app: &App) -> Option<String> {
    if app.modifiers != Modifiers::ALT
        || !app.shell.focused
        || !is_on(&app.layout.prefs, WaysAround::ChannelPeek)
        || !at_the_chats(app)
        || app.stream_hidden()
    {
        return None;
    }
    let state = app.client.state();
    let room = state.room(app.pointed.side.as_deref()?)?;
    let shows = !room.voice
        && !room.locked
        && !room.forum
        && !room.request
        && state.selected.as_deref() != Some(room.id.as_str())
        && !crate::split::asks_first(app, &room.id);
    shows.then(|| room.id.clone())
}

/// The keys held or the row pointed at changed.
pub fn follow(app: &mut App) -> Task<Message> {
    let wanted = wanted(app);
    if wanted == app.ways.wanted {
        return Task::none();
    }
    let_go(app);
    if wanted.is_none() {
        return Task::none();
    }
    app.ways.wanted = wanted;
    let rested = Event::Rested(app.ways.wait);
    after(REST, Message::WaysAround(rested))
}

/// Lets go of the room looked into, or waited on.
pub fn let_go(app: &mut App) {
    if app.ways.wanted.take().is_none() {
        return;
    }
    app.ways.wait += 1;
    app.ways.bodies = HashMap::new();
    app.client.dispatch(Action::Peek(None));
}

/// Another key pressed while looking is a shortcut's: Alt+Down goes to the
/// next channel.
pub fn pressed(app: &mut App, key: &keyboard::Key) {
    if *key != keyboard::Key::Named(Named::Alt) {
        let_go(app);
    }
}

/// The room looked into, with what came of it.
fn shown(state: &AppState) -> Option<&Peek> {
    state
        .peek
        .as_ref()
        .filter(|peek| peek.shown && state.selected.as_deref() != Some(peek.room.as_str()))
}

/// Its messages, but those of people blocked.
fn messages(state: &AppState) -> impl Iterator<Item = &InboxMessage> {
    shown(state)
        .and_then(|peek| peek.messages.as_ref()?.as_ref().ok())
        .into_iter()
        .flatten()
        .filter(|message| !state.is_blocked(&message.author_id))
}

/// Lays out the text of the messages that came.
pub fn sync(app: &mut App) {
    if app.ways.wanted.is_none() {
        return;
    }
    let link = crate::theme::rgb(app.theme.mention);
    let known = &app.ways.bodies;
    let new: Vec<_> = messages(app.client.state())
        .filter(|message| !known.contains_key(&message.id))
        .map(|message| {
            let body =
                crate::markdown::parse(&message.text, &message.mentions, link, &message.id, |_| {
                    false
                });
            (message.id.clone(), body)
        })
        .collect();
    app.ways.bodies.extend(new);
}

/// The pictures the messages show.
pub fn pictures(app: &App) -> Vec<String> {
    messages(app.client.state())
        .flat_map(|message| {
            let picture = message.picture.as_ref().map(|(url, _, _)| url.clone());
            message.avatar.clone().into_iter().chain(picture)
        })
        .collect()
}

/// The card over the chat, beside the lists.
pub fn view(app: &App) -> Option<Element<'_, Message>> {
    let state = app.client.state();
    let peek = shown(state).filter(|_| app.ways.wanted.is_some())?;
    let room = state.room(&peek.room)?;
    let theme = &app.theme;
    let head = row![
        app.look()
            .glyph(crate::sidebar::room_icon(room), 18, theme.muted)
            .boxed(18.0),
        elide(room.name.as_str())
            .size(16)
            .font(BOLD)
            .color(theme.text)
            .shrink(),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    let note = |words: &'static str| -> Element<'_, Message> {
        text(tr(words)).size(14).color(theme.muted).into()
    };
    let body = match &peek.messages {
        None => note("Loading…"),
        Some(Err(_)) => note("Its messages couldn't be loaded."),
        Some(Ok(_)) => {
            let mut list = column![].spacing(12).width(Length::Fill);
            let mut any = false;
            for message in messages(state) {
                any = true;
                list = list.push(window_bar::message_line(app, &app.ways.bodies, message));
            }
            if any {
                scroll_view(list).anchor_bottom().into()
            } else {
                note("No messages yet")
            }
        }
    };
    let (left, right) = (
        crate::free_layout::left_width(&app.layout),
        crate::free_layout::right_width(&app.layout),
    );
    let room_for = (app.window.width - left - right - 2.0 * MARGIN).max(0.0);
    let (ground, line) = (theme.raised, theme.line);
    let card = container(column![head, body].spacing(12))
        .padding(16)
        .width(room_for.min(WIDTH))
        .max_height((app.window.height - 2.0 * MARGIN).clamp(0.0, HEIGHT))
        .clip(true)
        .style(move |_| container::Style {
            shadow: crate::style::card_shadow(),
            ..crate::style::outlined(ground, line, 10.0)
        });
    // Beside the sidebar, whichever side it's on.
    let x = if crate::free_layout::sidebar_right(&app.layout) {
        app.window.width - right - MARGIN - room_for.min(WIDTH)
    } else {
        left + MARGIN
    };
    Some(crate::controls::placed(
        appear(card, How::Rise(8.0)),
        x,
        MARGIN,
    ))
}

// ---------------------------------------------------------------------------
// Mouse Gestures

/// What a stroke says, while strokes are heard: off, the right button is the
/// menus' alone and costs nothing more.
pub fn strokes(app: &App) -> Option<fn(Stroke) -> Message> {
    (is_on(&app.layout.prefs, WaysAround::MouseGestures) && at_the_chats(app))
        .then_some(drawn as fn(Stroke) -> Message)
}

fn drawn(stroke: Stroke) -> Message {
    Message::WaysAround(Event::Drawn(stroke))
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Rested(wait) => {
            if wait != app.ways.wait || wanted(app) != app.ways.wanted {
                return Task::none();
            }
            app.client.dispatch(Action::Peek(app.ways.wanted.clone()));
            app.sync()
        }
        Event::Drawn(_) if !at_the_chats(app) => Task::none(),
        Event::Drawn(Stroke::Left) => window_bar::update(app, window_bar::Event::Back),
        Event::Drawn(Stroke::Right) => window_bar::update(app, window_bar::Event::Forward),
        Event::Drawn(Stroke::Up) => {
            crate::timeline::update(app, crate::timeline::Event::JumpUnread)
        }
        Event::Drawn(Stroke::Down) => {
            crate::timeline::update(app, crate::timeline::Event::JumpPresent)
        }
    }
}
