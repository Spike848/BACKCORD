//! A link's or a bot's embed, as Discord's client draws one: its colour
//! bar, author, title, text, fields, pictures and footer.

use backcord_core::chat::{self, ChatMessage, Placement};
use iced::{
    Color, Element, Length, Padding, Point, Size,
    widget::{button, column, container, row, text},
};

use crate::{
    app::Message,
    controls,
    fonts::{MEDIUM, SEMIBOLD},
    markdown::Look,
    media::{self, Fit, Gallery, Shot},
    style::{hex, rounded},
    timeline::EmbedText,
};

use super::{EMBED_BAR, EMBED_PADDING, EMBED_PARTS, EMBED_WIDTH, PICTURE_RADIUS, THUMBNAIL};

/// What a message whose only content is a card says while link previews are
/// off.
pub(super) fn hidden_card(message: &ChatMessage) -> Option<String> {
    let embed = message.embeds.first()?;
    let pictures = message.attachments.iter().any(|attachment| {
        matches!(
            attachment.placement,
            Placement::Message | Placement::Sticker
        )
    });
    if !message.body.trim().is_empty() || pictures {
        return None;
    }
    Some(if embed.title.is_empty() {
        backcord_iced_kit::i18n::tr("A card, hidden while link previews are off.").to_owned()
    } else {
        backcord_iced_kit::i18n::t(format!(
            "A card, \"{}\", hidden while link previews are off.",
            embed.title
        ))
    })
}

/// The round icons beside an embed's author and before its footer, as
/// Discord's client draws them.
const AUTHOR_ICON: f32 = 24.0;
const FOOTER_ICON: f32 = 20.0;

/// `line` after its round icon, once the icon's picture has come; until
/// then, and without one, the line alone.
fn with_icon<'a>(
    ctx: crate::ctx::Ctx<'a>,
    icon: Option<&str>,
    side: f32,
    line: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let picture = icon.and_then(|url| ctx.picture(url, side as u32, side as u32, true));
    match picture {
        Some(picture) => row![
            crate::widgets::Pic::square(picture, side).radius(side / 2.0),
            line.into()
        ]
        .spacing(8)
        .align_y(iced::Alignment::Center)
        .into(),
        None => line.into(),
    }
}

/// A link preview or bot card: behind a bar of its colour, its site,
/// author, title (a link to its page), description, fields (inline ones
/// sharing a row), its large picture and its footer.
pub(super) fn embed<'a>(
    ctx: crate::ctx::Ctx<'a>,
    index: usize,
    message: &'a ChatMessage,
    place: usize,
    embed: &'a chat::Embed,
    laid: &'a EmbedText,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let small = |size: f32, ink: Color| Look {
        size,
        line_height: (size * 1.3).round(),
        ink,
    };
    // Its text isn't selected with the message's.
    let first = EMBED_PARTS
        + crate::piece::PartNo::try_from(place * 16)
            .unwrap_or(0)
            .min(EMBED_PARTS - 16);
    // Each body (the description, each field's name and value) numbers its
    // parts on from the one before, so selecting in one highlights none of
    // the others; past the embed's 16 the rest share its last.
    let next = std::cell::Cell::new(first);
    let numbered = |body: &crate::markdown::Body| {
        let at = next.get().min(first + 15);
        let count =
            crate::piece::PartNo::try_from(body.parts.len()).unwrap_or(crate::piece::PartNo::MAX);
        next.set(next.get().saturating_add(count));
        at
    };
    let mut card = column![].spacing(8).width(Length::Fill);
    if !embed.provider.is_empty() {
        card = card.push(
            container(text(embed.provider.as_str()).size(12).color(theme.text))
                .padding(Padding::ZERO.bottom(1)),
        );
    }
    if !embed.author.is_empty() {
        let author = text(crate::markdown::shortcodes(&embed.author).into_owned())
            .size(14)
            .font(MEDIUM)
            .color(theme.text);
        card = card.push(with_icon(
            ctx,
            embed.author_icon.as_deref(),
            AUTHOR_ICON,
            author,
        ));
    }
    // DeArrow: a YouTube video's title as its community wrote it.
    let dearrowed = (!embed.title.is_empty())
        .then(|| backcord_core::dearrow::title(&embed.url))
        .flatten();
    if let Some(title) = laid.title.as_ref().filter(|_| dearrowed.is_none()) {
        // Its custom emoji as pictures, as in its description.
        let ink = if embed.url.is_empty() {
            theme.text
        } else {
            theme.link
        };
        let title = ctx.body_view(title, index, numbered(title), small(16.0, ink));
        card = card.push(
            container(if embed.url.is_empty() {
                title
            } else {
                iced::widget::mouse_area(title)
                    .interaction(iced::mouse::Interaction::Pointer)
                    .on_press(Message::Link(embed.url.clone(), Point::ORIGIN))
                    .into()
            })
            .padding(Padding::ZERO.bottom(2)),
        );
    } else if !embed.title.is_empty() {
        let shown = dearrowed;
        let title = text(
            crate::markdown::shortcodes(shown.as_deref().unwrap_or(&embed.title)).into_owned(),
        )
        .size(16)
        .font(SEMIBOLD);
        card = card.push(
            container(if embed.url.is_empty() {
                Element::from(title.color(theme.text))
            } else {
                button(title.color(theme.link))
                    .padding(0)
                    .on_press(Message::Link(embed.url.clone(), Point::ORIGIN))
                    .style(|_, _| button::Style::default())
                    .into()
            })
            .padding(Padding::ZERO.bottom(2)),
        );
    }
    if !laid.description.parts.is_empty() && !embed.description.is_empty() {
        card = card.push(ctx.body_view(
            &laid.description,
            index,
            numbered(&laid.description),
            small(14.0, theme.text),
        ));
    }
    // Inline fields share a row, up to three; others have one each.
    let mut fields = column![].spacing(8);
    let mut shared = row![].spacing(8);
    let mut in_row = 0;
    for ((name, value), field) in laid.fields.iter().zip(&embed.fields) {
        let cell = column![
            ctx.body_view(name, index, numbered(name), small(14.0, theme.text)),
            ctx.body_view(value, index, numbered(value), small(14.0, theme.text)),
        ]
        .spacing(2)
        .width(Length::Fill);
        if !field.inline || in_row == 3 {
            if in_row > 0 {
                fields = fields.push(std::mem::replace(&mut shared, row![].spacing(8)));
                in_row = 0;
            }
            if !field.inline {
                fields = fields.push(cell);
                continue;
            }
        }
        shared = shared.push(cell);
        in_row += 1;
    }
    if in_row > 0 {
        fields = fields.push(shared);
    }
    if !embed.fields.is_empty() {
        card = card.push(fields);
    }
    let thumbnail = message
        .attachments
        .iter()
        .position(|attachment| attachment.placement == Placement::Thumbnail(place));
    // Its padding, and a thumbnail beside the text, take from the room.
    let room = (crate::message::content_width_of(ctx, index).min(EMBED_WIDTH)
        - EMBED_PADDING
        - if thumbnail.is_some() {
            THUMBNAIL + 16.0
        } else {
            0.0
        })
    .max(1.0);
    let gallery = Gallery::of(&message.attachments, Placement::Embed(place), room);
    if !gallery.is_empty() {
        // Discord leaves 16px above a picture, 8 of them the spacing and,
        // under a title, 2 its own.
        card = card.push(
            container(crate::message::attachments::embed_gallery(
                ctx, index, message, &gallery, embed,
            ))
            .padding(Padding::ZERO.top(if embed.title.is_empty() { 8 } else { 5 })),
        );
    }
    if !embed.footer.is_empty() {
        let footer = text(crate::markdown::shortcodes(&embed.footer).into_owned())
            .size(12)
            .color(theme.text);
        card = card.push(with_icon(
            ctx,
            embed.footer_icon.as_deref(),
            FOOTER_ICON,
            footer,
        ));
    }
    let mut beside = row![card].spacing(16);
    if let Some(at) = thumbnail {
        let attachment = &message.attachments[at];
        let size = media::coming_size(attachment);
        let scale = (THUMBNAIL / size.width.max(size.height)).min(1.0);
        let size = Size::new((size.width * scale).round(), (size.height * scale).round());
        let shot = ctx.shot(
            Shot::new(attachment.preview.as_ref(), size)
                .fit(Fit::Contain)
                .radius(PICTURE_RADIUS)
                .covered(crate::message::attachments::covered(ctx, message, at)),
        );
        beside = beside.push(crate::message::attachments::pressed(
            ctx, index, message, at, shot,
        ));
    }
    let bar_ink = embed.color.map_or(theme.edge, hex);
    let ground = crate::mq10::glass_card(theme, theme.sidebar);
    // Under Black Glass the card's glass is laid once, not again round it.
    let edge_ground = if crate::mq10::is_glass(theme) {
        Color::TRANSPARENT
    } else {
        ground
    };
    let body = container(beside)
        .padding(Padding {
            top: 10.0,
            bottom: 16.0,
            left: 12.0,
            right: 16.0,
        })
        .style(move |_| rounded(ground, 0));
    let shown = row![controls::bar(bar_ink, EMBED_BAR, Length::Fill), body].height(Length::Shrink);
    let card: Element<'a, Message> = container(shown)
        .max_width(EMBED_WIDTH)
        .clip(true)
        .style(move |_| rounded(edge_ground, 4))
        .into();
    // The author, or a moderator, may remove its embeds: an X at its top
    // right while the pointer is on it, as in Discord.
    let pointed = ctx.pointed.message.as_deref() == Some(message.item.as_str());
    let card = if pointed && ctx.app.removes_embeds(&message.item) {
        let remove = ctx
            .look
            .icon_button(
                crate::pictures::Icon::X,
                backcord_iced_kit::i18n::tr("Remove All Embeds"),
                Message::Timeline(crate::timeline::Event::RemoveEmbeds(message.item.clone())),
            )
            .size(24.0, 14);
        iced::widget::hover(
            card,
            container(remove)
                .max_width(EMBED_WIDTH)
                .width(Length::Fill)
                .align_x(iced::Alignment::End)
                .padding(4),
        )
    } else {
        card
    };
    // Discord leaves 3px under an embed, measured against its next message.
    container(card)
        .padding(Padding::ZERO.top(4).bottom(3))
        .into()
}
