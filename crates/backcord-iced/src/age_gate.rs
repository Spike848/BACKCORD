//! Discord's gate before an age-restricted channel: in place of its
//! messages and the composer, "Age-Restricted Channel" asks whether to go
//! on. Continue opens every age-restricted channel of that server from
//! then on, as Discord's client keeps the servers agreed to on the device
//! (`layout.json`'s `age_restricted_servers`); Nope goes back to where
//! the person was.
//!
//! An account whose age Discord hasn't confirmed (READY's `nsfw_allowed`
//! false) can't go on: the gate says so and offers Confirm Age instead,
//! which opens Discord's age check in the browser, as Settings' Confirm
//! Age does. Back in the window, the age group is read again, and once
//! Discord lets the account in (its `USER_UPDATE`) the gate asks as
//! before.
//!
//! A channel marked as a spoiler has a gate of its own, after that one:
//! Continue shows it, and that channel alone, from then on
//! (`spoiler_channels`).
//!
//! A thread or post asks as its channel does, and answers for it.

use backcord_core::{
    application::{Action, AppState, Navigation},
    chat::ChatRoom,
    discord,
};
use backcord_iced_kit::i18n::tr;
use iced::{
    Alignment, Element, Length, Task,
    widget::{column, container, row, text},
};

use crate::{
    app::{App, Message},
    controls::{Kind, action},
    fonts::BOLD,
    layout::Layout,
    pictures::Icon,
    widgets::Pic,
};

/// How wide the gate's words go, and its sign.
const WIDTH: f32 = 440.0;
const SIGN: u32 = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Continue,
    Nope,
    /// Discord's age check opened in the browser.
    ConfirmAge,
}

/// Whether the open channel is age-restricted and this account's age
/// isn't confirmed, so it can't be shown at all.
fn needs_age(app: &backcord_core::application::Application) -> bool {
    app.state
        .selected
        .as_deref()
        .is_some_and(|room| app.age_gated(room))
}

/// The channel that says whether `room` asks first: a thread's or post's
/// own, else the room itself.
fn place<'a>(state: &'a AppState, room: &'a ChatRoom) -> &'a ChatRoom {
    room.parent
        .as_deref()
        .and_then(|parent| state.rooms.iter().find(|known| known.id == parent))
        .map_or(room, |known| known)
}

/// The server an age-restricted channel is in, by its id, while it hasn't
/// been agreed to. It goes by the channel, not by the list it was opened
/// from: one of the Favorites asks too.
fn unagreed(room: &ChatRoom, layout: &Layout) -> Option<String> {
    if !room.mark.age_restricted {
        return None;
    }
    let (guild, _) = discord::parse_room(&room.id)?;
    let server = discord::server_id(guild);
    (!layout.age_restricted_servers.contains(&server)).then_some(server)
}

/// The server whose age-restricted channel is open without having been
/// agreed to, by its id.
fn gated(state: &AppState, layout: &Layout) -> Option<String> {
    unagreed(place(state, state.selected_room()?), layout)
}

/// The spoiler channel open without having been let show, by its room id.
fn spoiler<'a>(state: &'a AppState, layout: &Layout) -> Option<&'a str> {
    let room = place(state, state.selected_room()?);
    (room.mark.spoiler && !layout.spoiler_channels.contains(&room.id)).then_some(room.id.as_str())
}

/// Whether `room` would ask before showing its messages, so nothing else
/// shows them either.
pub fn asks(state: &AppState, room: &ChatRoom, layout: &Layout) -> bool {
    let room = place(state, room);
    unagreed(room, layout).is_some()
        || room.mark.spoiler && !layout.spoiler_channels.contains(&room.id)
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Continue => {
            if let Some(server) = gated(app.client.state(), &app.layout) {
                app.layout.age_restricted_servers.insert(server);
                crate::layout::store(
                    app.client.root(),
                    "age_restricted_servers",
                    &app.layout.age_restricted_servers,
                );
            } else if let Some(room) = spoiler(app.client.state(), &app.layout).map(str::to_owned) {
                app.layout.spoiler_channels.insert(room);
                crate::layout::store(
                    app.client.root(),
                    "spoiler_channels",
                    &app.layout.spoiler_channels,
                );
            }
        }
        Event::ConfirmAge => {
            app.client.dispatch(Action::Security(
                backcord_core::application::SecurityInput::VerifyAge,
            ));
        }
        Event::Nope => {
            let gate = app.client.state().selected.clone();
            app.client.dispatch(Action::NavigateBack);
            // With nowhere to go back to, the DM home.
            if app.client.state().selected == gate {
                app.client
                    .dispatch(Action::Navigate(Navigation::DirectMessages));
            }
        }
    }
    app.sync()
}

/// Whether the open channel shows its gate, so a thread of it beside the
/// chat doesn't show either.
pub fn up(ctx: crate::ctx::Ctx<'_>) -> bool {
    needs_age(ctx.app)
        || ctx
            .state
            .selected_room()
            .is_some_and(|room| asks(ctx.state, room, ctx.layout))
}

/// The gate, while the open channel asks for it.
pub fn view<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    let age = needs_age(ctx.app);
    let spoils = !age && gated(ctx.state, ctx.layout).is_none();
    if spoils {
        spoiler(ctx.state, ctx.layout)?;
    }
    let theme = ctx.look.theme;
    let icon = if spoils {
        Icon::EyeOff
    } else {
        Icon::HashWarning
    };
    let sign = Pic::square(
        ctx.look.icon(icon, SIGN, crate::theme::rgb(theme.muted)),
        SIGN as f32,
    );
    let mut body = column![
        sign,
        text(if spoils {
            tr("Spoiler Channel")
        } else {
            tr("Age-Restricted Channel")
        })
        .size(24)
        .font(BOLD)
        .color(theme.text),
        text(if spoils {
            tr("This channel is marked as a spoiler. Do you wish to see it?")
        } else if age {
            tr("This channel contains adult content marked as age-restricted. Discord shows it once you confirm your age.")
        } else {
            tr("This channel contains adult content marked as age-restricted. Do you wish to proceed?")
        })
        .size(16)
        .color(theme.secondary)
        .align_x(Alignment::Center),
        row![
            action(
                theme,
                tr("Nope"),
                Kind::Plain,
                Some(Message::AgeGate(Event::Nope))
            ),
            if age {
                let security = &ctx.state.security;
                let busy = security.editor.as_ref().is_some_and(|editor| editor.busy);
                action(
                    theme,
                    tr("Confirm Age"),
                    Kind::Primary,
                    (!busy).then_some(Message::AgeGate(Event::ConfirmAge)),
                )
            } else {
                action(
                    theme,
                    tr("Continue"),
                    Kind::Primary,
                    Some(Message::AgeGate(Event::Continue)),
                )
            },
        ]
        .spacing(12),
    ]
    .spacing(16)
    .max_width(WIDTH)
    .align_x(Alignment::Center);
    // Once asked, where the check goes on.
    if age && ctx.state.security.age_check_open {
        body = body.push(
        text(tr(
            "Discord's age check opened in your browser. Your age group changes once it's done.",
        ))
        .size(14)
        .color(theme.muted)
        .align_x(Alignment::Center)
        );
    }
    Some(container(body).center(Length::Fill).into())
}
