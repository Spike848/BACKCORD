//! The card under a message carrying a Discord Rich Presence invite, as
//! Discord's: "Game Invitation", the game's icon and name, and Join, which
//! hands the invite's join secret to the game running here (Joined once
//! it did). One asking to be invited says "Ask to Join"; the game itself
//! hears of it over RPC, and answers with an invite. An invite to listen
//! along on Spotify says so, and its button, Listen Along, plays the song
//! of the one who sent it, on the linked Spotify.

use backcord_core::chat::GameInvite;
use backcord_iced_kit::i18n::tr;
use iced::{
    Alignment, Element, Length, Padding,
    widget::{Space, column, container, row, text},
};

use crate::{
    app::Message,
    controls::{Kind, action},
    fonts::{BOLD, SEMIBOLD},
    pictures::Icon,
    style::rounded,
};

use super::EMBED_WIDTH;

/// The card's height: what the timeline estimates, and the least it takes.
pub const GAME_INVITE_CARD: f32 = 16.0 + 16.0 + 12.0 + ICON + 16.0;
/// The game's icon, and its corners.
const ICON: f32 = 50.0;
const ICON_RADIUS: f32 = 12.0;

/// The card for a message's Rich Presence invite.
pub(super) fn game_invite_card<'a>(
    ctx: crate::ctx::Ctx<'a>,
    invite: &'a std::sync::Arc<GameInvite>,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let picture = (!invite.listen)
        .then(|| backcord_core::chat::application_icon(&invite.application))
        .flatten()
        .and_then(|icon| ctx.picture(&icon, ICON as u32, ICON as u32, false));
    let icon: Element<'a, Message> = match picture {
        Some(handle) => iced::widget::image(handle)
            .width(Length::Fixed(ICON))
            .height(Length::Fixed(ICON))
            .border_radius(ICON_RADIUS)
            .into(),
        None => container(ctx.look.glyph(
            if invite.listen {
                Icon::Headphones
            } else {
                Icon::Gamepad
            },
            28,
            theme.muted,
        ))
        .center(ICON)
        .style({
            let ground = theme.hover;
            move |_| rounded(ground, ICON_RADIUS)
        })
        .into(),
    };
    let head = if invite.listen {
        tr("Invite to Listen Along on Spotify")
    } else if invite.request {
        tr("Ask to Join")
    } else {
        tr("Game Invitation")
    };
    let mut line = row![
        icon,
        column![
            text(invite.name.as_str())
                .size(16)
                .font(SEMIBOLD)
                .color(theme.text)
                .wrapping(text::Wrapping::None)
        ]
        .width(Length::Fill)
        .clip(true),
    ]
    .spacing(16)
    .align_y(Alignment::Center);
    // One's own invite can't be joined from here, as Discord's can't.
    if !invite.request {
        let joined = ctx.state.joined_games.contains(&invite.message);
        let (label, kind) = if joined {
            (tr("Joined"), Kind::Plain)
        } else {
            (
                if invite.listen {
                    tr("Listen Along")
                } else {
                    tr("Join")
                },
                Kind::Success,
            )
        };
        let press = (!joined && !invite.own)
            .then(|| Message::Timeline(crate::timeline::Event::JoinGame(invite.clone())));
        line = line.push(action(theme, label, kind, press));
    }
    let ground = crate::mq10::glass_card(theme, theme.sidebar);
    container(
        container(row![
            // Holds the card at least GAME_INVITE_CARD tall, as estimated.
            Space::new().width(0).height(GAME_INVITE_CARD - 32.0),
            column![
                container(
                    text(head.to_uppercase())
                        .size(12)
                        .font(BOLD)
                        .color(theme.muted)
                        .wrapping(text::Wrapping::None)
                )
                .width(Length::Fill)
                .clip(true),
                line
            ]
            .spacing(12)
            .width(Length::Fill),
        ])
        .padding(16)
        .width(Length::Fill)
        .max_width(EMBED_WIDTH)
        .clip(true)
        .style(move |_| rounded(ground, 8.0)),
    )
    .padding(Padding::ZERO.top(4).bottom(3))
    .into()
}
