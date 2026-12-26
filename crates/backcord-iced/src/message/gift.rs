//! The card under a message for each gift link in it. It asks Discord
//! nothing: Open shows what the gift is in its dialog, as its link does, and
//! only the dialog's Redeem Gift redeems it.

use backcord_core::chat::ChatMessage;
use backcord_iced_kit::i18n::tr;
use iced::{
    Alignment, Element, Length, Padding, Point,
    widget::{Space, column, container, row},
};

use crate::{
    app::Message,
    controls::{self, Kind},
    elide::elide,
    fonts::{BOLD, SEMIBOLD},
    pictures::Icon,
    style::rounded,
};

use super::EMBED_WIDTH;

/// The card's height: what the timeline estimates.
pub const GIFT_CARD: f32 = 16.0 + 16.0 + 12.0 + TILE + 16.0;
/// The tile its sign is on.
const TILE: f32 = 50.0;

/// The card for the gift with this code, in `message`.
pub(super) fn gift_card<'a>(
    ctx: crate::ctx::Ctx<'a>,
    message: &'a ChatMessage,
    code: &str,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let ground = theme.hover;
    let sign = container(ctx.look.glyph(Icon::Gem, 24, theme.accent))
        .center(TILE)
        .style(move |_| rounded(ground, 16.0));
    let title = if message.own {
        tr("A gift")
    } else {
        tr("You've been sent a gift")
    };
    let open = controls::action(
        theme,
        tr("Open"),
        Kind::Primary,
        Some(Message::Link(
            format!("https://discord.gift/{code}"),
            Point::ORIGIN,
        )),
    )
    .small();
    let line = row![
        sign,
        column![
            elide(title).size(16).font(SEMIBOLD).color(theme.text),
            elide(tr("Opening it doesn't redeem it."))
                .size(14)
                .color(theme.muted),
        ]
        .spacing(2)
        .width(Length::Fill),
        open,
    ]
    .spacing(16)
    .align_y(Alignment::Center)
    .height(Length::Shrink);
    let body = row![
        // Holds the card at least GIFT_CARD tall, as estimated.
        Space::new().width(0).height(GIFT_CARD - 32.0),
        column![
            elide(tr("Gift")).size(12).font(BOLD).color(theme.secondary),
            line,
        ]
        .spacing(12)
        .width(Length::Fill),
    ];
    let ground = crate::look_extras::glass_card(theme, theme.sidebar);
    let card = container(body)
        .padding(16)
        .width(Length::Fill)
        .style(move |_| rounded(ground, 8.0));
    container(container(card).max_width(EMBED_WIDTH).clip(true))
        .padding(Padding::ZERO.top(4).bottom(3))
        .into()
}
