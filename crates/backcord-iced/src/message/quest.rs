//! The card under a message for each of Discord's Quests it links to: when
//! it ends, its name, its game and its reward. A click opens it on the
//! Quests page, as its link does. One this account's list has shows how it
//! stands there; the core looks any other up once
//! (`AppState::quest_cards`), and until it answers the card is a
//! placeholder as tall.

use backcord_core::{
    application::QuestCard,
    quests::{Quest, RewardKind},
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length, Padding, Point,
    widget::{Space, button, column, container, image, row, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::Message,
    controls,
    elide::elide,
    fonts::{BOLD, SEMIBOLD},
    pictures::Icon,
    style::rounded,
};

use super::EMBED_WIDTH;

/// The card's height, whatever it shows, as an event's: what the timeline
/// estimates.
pub const QUEST_CARD: f32 = 16.0 + 16.0 + 12.0 + TILE + 16.0;
/// The game's tile, and its corners while there's none.
const TILE: f32 = 50.0;
const TILE_RADIUS: f32 = 16.0;

/// How the quest stands, over its name.
fn standing(quest: &Quest) -> String {
    if quest.claimed() {
        tr("Reward claimed").to_owned()
    } else if quest.expired(backcord_core::clock::now_ms()) && !quest.completed() {
        tr("Quest expired").to_owned()
    } else {
        quest.expires_ms.map_or_else(
            || tr("Quest").to_owned(),
            |ends| t(format!("Ends {}", backcord_core::clock::day(ends / 1000))),
        )
    }
}

/// Its game and its reward, on one line.
fn detail(quest: &Quest) -> String {
    let reward = quest.reward().map(|reward| match reward.orbs {
        Some(orbs) if reward.kind == RewardKind::Orbs => t(format!("{orbs} Orbs")),
        _ => reward.name.clone(),
    });
    [
        Some(quest.game.clone()),
        reward
            .filter(|name| !name.is_empty())
            .map(|name| t(format!("Reward: {name}"))),
    ]
    .into_iter()
    .flatten()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(" · ")
    // A line break would be taller than the card.
    .replace(['\n', '\r'], " ")
}

/// The card for the quest with this id.
pub(super) fn quest_card<'a>(ctx: crate::ctx::Ctx<'a>, id: &'a str) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let blank = |width: f32, height: f32, radius: f32| {
        let ground = theme.hover;
        container(Space::new().width(width).height(height)).style(move |_| rounded(ground, radius))
    };
    let sign = |ink| {
        let ground = theme.hover;
        container(ctx.look.glyph(Icon::Quests, 24, ink))
            .center(TILE)
            .style(move |_| rounded(ground, TILE_RADIUS))
    };
    let found = ctx.state.linked_quest(id);
    let gone = matches!(ctx.state.quest_cards.get(id), Some(QuestCard::Unavailable));
    let (head, line) = if let Some(quest) = found {
        let tile: Element<'a, Message> = match quest
            .tile
            .as_deref()
            .and_then(|tile| ctx.sharp_picture(tile, TILE as u32, true))
        {
            Some(handle) => image(handle).width(TILE).height(TILE).into(),
            None => sign(theme.secondary).into(),
        };
        (
            standing(quest),
            row![
                tile,
                column![
                    elide(quest.name.replace(['\n', '\r'], " "))
                        .size(16)
                        .font(SEMIBOLD)
                        .color(theme.text),
                    elide(detail(quest)).size(14).color(theme.muted),
                ]
                .spacing(2)
                .width(Length::Fill)
            ],
        )
    } else if gone {
        (
            tr("Quest").to_owned(),
            row![
                sign(theme.faint),
                column![
                    text(tr("Quest not available"))
                        .size(16)
                        .font(SEMIBOLD)
                        .color(theme.muted),
                    elide(tr("Discord doesn't know this Quest, or took it down."))
                        .size(14)
                        .color(theme.muted),
                ]
                .spacing(2)
                .width(Length::Fill)
            ],
        )
    } else {
        // Still looked up, or about to be.
        (
            tr("Looking up the Quest...").to_owned(),
            row![
                blank(TILE, TILE, TILE_RADIUS),
                column![blank(160.0, 16.0, 8.0), blank(110.0, 14.0, 7.0)]
                    .spacing(8)
                    .width(Length::Fill)
            ],
        )
    };
    let body = row![
        // Holds the card at least QUEST_CARD tall, as estimated.
        Space::new().width(0).height(QUEST_CARD - 32.0),
        column![
            elide(head).size(12).font(BOLD).color(theme.secondary),
            line.spacing(16)
                .align_y(Alignment::Center)
                .height(Length::Shrink),
        ]
        .spacing(12)
        .width(Length::Fill),
    ];
    let ground = crate::look_extras::glass_card(theme, theme.sidebar);
    let card: Element<'a, Message> = if found.is_some() {
        button(body)
            .padding(16)
            .width(Length::Fill)
            .on_press(Message::Link(
                format!("https://discord.com/quests/{id}"),
                Point::ORIGIN,
            ))
            .style(controls::outlined_lit_style(
                ground,
                theme.hover,
                theme.line,
                theme.line,
                8.0,
            ))
            .by_keys(tr("Quest"), theme.text)
    } else {
        container(body)
            .padding(16)
            .width(Length::Fill)
            .style(move |_| rounded(ground, 8.0))
            .into()
    };
    container(container(card).max_width(EMBED_WIDTH).clip(true))
        .padding(Padding::ZERO.top(4).bottom(3))
        .into()
}
