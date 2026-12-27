//! A link's or a bot's embed, as Discord's client draws one: its colour
//! bar, author, title, text, fields, pictures and footer.

use backcord_core::chat::{self, ChatMessage, Placement};
use iced::{
    Color, Element, Font, Length, Padding, Size,
    widget::{column, container, row, span, text},
};

use crate::{
    app::Message,
    controls,
    fonts::{BOLD, MEDIUM, REGULAR, SEMIBOLD},
    markdown::{Body, EMOJI_SCALE, Look, Shape},
    media::{self, Fit, Gallery, Shot},
    style::{edge, hex, rounded},
    timeline::EmbedText,
};

use super::{EMBED_BAR, EMBED_PADDING, EMBED_PARTS, THUMBNAIL};

/// An embed at its widest, and its corners and its pictures'.
const WIDEST: f32 = 520.0;
const CORNER: f32 = 4.0;
/// A large picture this wide, or a video, sets its card's width.
const WIDE_PICTURE: f32 = 300.0;
/// Between its text and a thumbnail; between its parts, its inline fields,
/// and an icon and its line.
const THUMBNAIL_GAP: f32 = 16.0;
const GAP: f32 = 8.0;
/// The X that removes a message's embeds, and its room beside the card.
const REMOVE: f32 = 20.0;
const REMOVE_ROOM: f32 = REMOVE + 4.0;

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
    let picture = icon.and_then(|url| ctx.sharp_picture(url, side as u32, true));
    match picture {
        Some(picture) => row![
            crate::widgets::Pic::square(picture, side).radius(side / 2.0),
            line.into()
        ]
        .spacing(GAP)
        .align_y(iced::Alignment::Center)
        .into(),
        None => line.into(),
    }
}

/// How wide `content` is on one line; past any card's width, without
/// shaping it, for a long one.
pub(crate) fn wide(content: &str, size: f32, font: Font) -> f32 {
    use iced::advanced::{
        graphics::text::Paragraph,
        text::{self, LineHeight, Paragraph as _, Shaping, Wrapping},
    };
    if content.len() > 400 {
        return f32::INFINITY;
    }
    Paragraph::with_text(text::Text {
        content,
        bounds: Size::INFINITE,
        size: size.into(),
        line_height: LineHeight::default(),
        font,
        align_x: text::Alignment::Default,
        align_y: iced::alignment::Vertical::Top,
        shaping: Shaping::Advanced,
        wrapping: Wrapping::None,
    })
    .min_width()
}

/// The most footers whose widths are kept.
const FOOTERS: usize = 128;

/// How wide an embed's footer is on one line, shaped once rather than by
/// every view built while the card is near the list's view, and again once
/// the fonts change.
fn footer_width(footer: &str) -> f32 {
    use iced::advanced::graphics::text::{Version, font_system};
    type Known = (Option<Version>, std::collections::HashMap<String, f32>);
    thread_local! {
        static KNOWN: std::cell::RefCell<Known> = std::cell::RefCell::default();
    }
    let version = font_system().read().expect("font system").version();
    KNOWN.with_borrow_mut(|(of, known)| {
        if *of != Some(version) {
            *of = Some(version);
            known.clear();
        }
        if let Some(width) = known.get(footer) {
            return *width;
        }
        if known.len() >= FOOTERS {
            known.clear();
        }
        let width = wide(footer, 12.0, MEDIUM);
        known.insert(footer.to_owned(), width);
        width
    })
}

/// How wide `body` is unwrapped, its text `size` big, as
/// [`crate::ctx::Ctx::body_view`] draws it.
fn body_width(body: &Body, size: f32) -> f32 {
    let mut widest: f32 = 0.0;
    for part in &body.parts {
        // A quote's bar and its room, a code block's padding.
        let (size, around) = match part.shape {
            Shape::Heading(1) => (size * 1.5, 0.0),
            Shape::Heading(2) => (size * 1.25, 0.0),
            Shape::Subtext => (size * 0.875, 0.0),
            Shape::Code => (size * 0.875, size * 0.875),
            Shape::Table => return f32::INFINITY,
            Shape::Heading(_) | Shape::Text => (size, 0.0),
        };
        let around = around + if part.quoted { 16.0 } else { 0.0 };
        let heading = matches!(part.shape, Shape::Heading(_));
        let mut line = 0.0;
        for run in &part.runs {
            if run.emoji.is_some() {
                line += (size * EMOJI_SCALE).round();
                continue;
            }
            let font = Font {
                weight: if run.bold || heading {
                    BOLD.weight
                } else {
                    REGULAR.weight
                },
                style: if run.italic {
                    iced::font::Style::Italic
                } else {
                    iced::font::Style::Normal
                },
                ..if run.code { Font::MONOSPACE } else { REGULAR }
            };
            for (index, piece) in run.text.split('\n').enumerate() {
                if index > 0 {
                    widest = widest.max(line + around);
                    line = 0.0;
                }
                if !piece.is_empty() {
                    line += wide(piece, size, font);
                }
            }
        }
        widest = widest.max(line + around);
    }
    widest
}

/// The fields that share each row: inline ones up to three, whatever is
/// beside them; another has its row alone.
fn field_rows(fields: &[chat::EmbedField]) -> Vec<std::ops::Range<usize>> {
    let mut rows: Vec<std::ops::Range<usize>> = Vec::new();
    for (index, field) in fields.iter().enumerate() {
        match rows.last_mut() {
            Some(row) if field.inline && fields[row.start].inline && row.len() < 3 => {
                row.end = index + 1;
            }
            _ => rows.push(index..index + 1),
        }
    }
    rows
}

/// How wide the embed's text above its footer is unwrapped.
fn text_width(embed: &chat::Embed, laid: &EmbedText) -> f32 {
    let icon = if embed.author_icon.is_some() {
        AUTHOR_ICON + GAP
    } else {
        0.0
    };
    let mut widest = wide(&embed.provider, 12.0, REGULAR)
        .max(icon + wide(&embed.author, 14.0, SEMIBOLD))
        .max(body_width(&laid.description, 14.0));
    if let Some(title) = &laid.title {
        widest = widest.max(body_width(title, 16.0));
    }
    // A row's cells are as wide as each other.
    for row in field_rows(&embed.fields) {
        let cells = row.len() as f32;
        let cell = laid.fields[row]
            .iter()
            .map(|(name, value)| body_width(name, 14.0).max(body_width(value, 14.0)))
            .fold(0.0, f32::max);
        widest = widest.max(cells * cell + (cells - 1.0) * GAP);
    }
    widest
}

/// How tall a message's embed at `place` is taken to be before it's drawn,
/// in a row whose content is `across` wide, with the space over it.
pub fn estimate(message: &ChatMessage, place: usize, laid: &EmbedText, across: f32) -> f32 {
    /// The body font's average advance, by the text's size.
    const ADVANCE: f32 = 0.47;
    let Some(embed) = message.embeds.get(place) else {
        return 0.0;
    };
    let natural = Gallery::of(&message.attachments, Placement::Embed(place), 0.0);
    let widest = match natural.cells.as_slice() {
        [_] if embed.video || natural.size.width >= WIDE_PICTURE => {
            natural.size.width + EMBED_PADDING
        }
        _ => WIDEST,
    };
    let room = (widest.min(across) - EMBED_PADDING).max(1.0);
    let thumbnail = message
        .attachments
        .iter()
        .find(|attachment| attachment.placement == Placement::Thumbnail(place))
        .map(|attachment| {
            let size = media::coming_size(attachment);
            let scale = (THUMBNAIL / size.width.max(size.height).max(1.0)).min(1.0);
            Size::new(size.width * scale, size.height * scale)
        });
    let beside = thumbnail.map_or(0.0, |size| size.width + THUMBNAIL_GAP);
    let height = |text: &str, size: f32, width: f32| {
        let per_line = (width / (size * ADVANCE)).floor().max(1.0) as usize;
        let lines: usize = text
            .split('\n')
            .map(|line| line.chars().count().div_ceil(per_line).max(1))
            .sum();
        lines as f32 * (size * 1.3).round()
    };
    let text_room = (room - beside).max(1.0);
    let mut words: Vec<f32> = Vec::new();
    if !embed.provider.is_empty() {
        words.push(height(&embed.provider, 12.0, text_room));
    }
    if !embed.author.is_empty() {
        words.push(height(&embed.author, 14.0, text_room));
    }
    if let Some(title) = &laid.title {
        words.push(height(&title.plain(), 16.0, text_room));
    }
    if !embed.description.is_empty() {
        words.push(height(&laid.description.plain(), 14.0, text_room));
    }
    for shared in field_rows(&embed.fields) {
        let cells = shared.len() as f32;
        let cell = (text_room - (cells - 1.0) * GAP) / cells;
        words.push(
            laid.fields
                .get(shared)
                .unwrap_or_default()
                .iter()
                .map(|(name, value)| {
                    height(&name.plain(), 14.0, cell) + 2.0 + height(&value.plain(), 14.0, cell)
                })
                .fold(0.0, f32::max),
        );
    }
    let text = words.iter().sum::<f32>() + words.len().saturating_sub(1) as f32 * GAP;
    let mut parts: Vec<f32> = Vec::new();
    if !words.is_empty() || thumbnail.is_some() {
        parts.push(text.max(thumbnail.map_or(0.0, |size| size.height)));
    }
    let gallery = Gallery::of(&message.attachments, Placement::Embed(place), room);
    if !gallery.is_empty() {
        parts.push(gallery.size.height + 8.0);
    }
    if !embed.footer.is_empty() || embed.timestamp.is_some() {
        parts.push(height(&embed.footer, 12.0, room));
    }
    // The card's own padding, and the space over it in its message.
    parts.iter().sum::<f32>() + parts.len().saturating_sub(1) as f32 * GAP + 26.0 + 4.0
}

/// `words` in `font` and `ink`, `size` big, which open `url` when it has
/// one, underlined under the pointer. A word longer than the card breaks
/// rather than running past it.
fn leads<'a>(
    words: std::borrow::Cow<'a, str>,
    (size, font, ink): (f32, Font, Color),
    url: String,
) -> Element<'a, Message> {
    if url.is_empty() {
        return text(words)
            .size(size)
            .font(font)
            .color(ink)
            .wrapping(text::Wrapping::WordOrGlyph)
            .into();
    }
    let words = span(words)
        .font(font)
        .underline(backcord_iced_kit::access::underline_links());
    crate::piece::Piece::new(vec![words], usize::MAX, 0, Message::Link, Message::Select)
        .size(size, (size * 1.3).round())
        .color(ink)
        .fill()
        .starts(false)
        .leads(url)
        .into()
}

/// A link preview or bot card, as wide as it needs: behind a bar of its
/// colour, its site, author, title (each a link to its page), description
/// and fields (inline ones sharing a row), a thumbnail beside them, and
/// under both its large picture and its footer.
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
    let thumbnail = message
        .attachments
        .iter()
        .position(|attachment| attachment.placement == Placement::Thumbnail(place))
        .map(|at| {
            let size = media::coming_size(&message.attachments[at]);
            let scale = (THUMBNAIL / size.width.max(size.height)).min(1.0);
            let size = Size::new((size.width * scale).round(), (size.height * scale).round());
            (at, size)
        });
    // The footer, with the time the embed says after it.
    let when = embed.timestamp.map(|at| {
        backcord_iced_kit::i18n::t(backcord_core::clock::sent(
            at,
            backcord_core::clock::now_ms() / 1000,
            ctx.layout.prefs.twelve_hour_clock,
            false,
        ))
    });
    let footer = crate::markdown::shortcodes(&embed.footer);
    let footer = match when {
        Some(when) if footer.is_empty() => when,
        Some(when) => format!("{footer} • {when}"),
        None => footer.into_owned(),
    };
    // Its width: its content's, up to the picture's or Discord's most.
    let natural = Gallery::of(&message.attachments, Placement::Embed(place), 0.0);
    let widest = match natural.cells.as_slice() {
        [_] if embed.video || natural.size.width >= WIDE_PICTURE => {
            natural.size.width + EMBED_PADDING
        }
        _ => WIDEST,
    };
    let beside = thumbnail.map_or(0.0, |(_, size)| size.width + THUMBNAIL_GAP);
    let text_room = *laid.width.get_or_init(|| text_width(embed, laid)) + beside;
    let mut content = text_room.max(natural.size.width);
    if content + EMBED_PADDING < widest && !footer.is_empty() {
        let icon = if embed.footer_icon.is_some() {
            FOOTER_ICON + GAP
        } else {
            0.0
        };
        content = content.max(icon + footer_width(&footer));
    }
    let across = crate::message::content_width_of(ctx, index);
    // A pixel over, so what fits exactly doesn't wrap.
    let width = (content.min(WIDEST).ceil() + 1.0 + EMBED_PADDING)
        .min(widest)
        .min(across)
        .max(EMBED_PADDING + 1.0);
    let room = width - EMBED_PADDING;
    // Its text isn't selected with the message's.
    let first = EMBED_PARTS
        + crate::piece::PartNo::try_from(place * 16)
            .unwrap_or(0)
            .min(EMBED_PARTS - 16);
    // Each body (the description, each field's name and value) numbers its
    // parts on from the one before, so selecting in one highlights none of
    // the others; past the embed's 16 the rest share its last.
    let next = std::cell::Cell::new(first);
    let numbered = |body: &Body| {
        let at = next.get().min(first + 15);
        let count =
            crate::piece::PartNo::try_from(body.parts.len()).unwrap_or(crate::piece::PartNo::MAX);
        next.set(next.get().saturating_add(count));
        at
    };
    // Its words are its site's or an app's own: a link asks first, unless
    // the message itself shows where it goes.
    let goes = |label: &str, url: &str| {
        if backcord_core::links::written(&message.body, url) {
            url.to_owned()
        } else {
            backcord_core::links::labelled(label, url)
        }
    };
    let mut words: Vec<Element<'a, Message>> = Vec::new();
    if !embed.provider.is_empty() {
        words.push(leads(
            embed.provider.as_str().into(),
            (12.0, REGULAR, theme.text),
            goes(&embed.provider, &embed.provider_url),
        ));
    }
    if !embed.author.is_empty() {
        words.push(with_icon(
            ctx,
            embed.author_icon.as_deref(),
            AUTHOR_ICON,
            leads(
                crate::markdown::shortcodes(&embed.author),
                (14.0, SEMIBOLD, theme.text),
                goes(&embed.author, &embed.author_url),
            ),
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
        let (part, look) = (numbered(title), small(16.0, ink));
        words.push(if embed.url.is_empty() {
            ctx.body_view(title, index, part, look)
        } else {
            let link = goes(&embed.title, &embed.url);
            ctx.title_view(title, index, part, look, link)
        });
    } else if let Some(shown) = dearrowed {
        let ink = if embed.url.is_empty() {
            theme.text
        } else {
            theme.link
        };
        words.push(leads(
            crate::markdown::shortcodes(&shown).into_owned().into(),
            (16.0, SEMIBOLD, ink),
            goes(&embed.title, &embed.url),
        ));
    }
    if !laid.description.parts.is_empty() && !embed.description.is_empty() {
        words.push(ctx.body_view(
            &laid.description,
            index,
            numbered(&laid.description),
            small(14.0, theme.text),
        ));
    }
    for shared in field_rows(&embed.fields) {
        let cells = laid.fields[shared]
            .iter()
            .map(|(name, value)| -> Element<'a, Message> {
                column![
                    ctx.body_view(name, index, numbered(name), small(14.0, theme.text)),
                    ctx.body_view(value, index, numbered(value), small(14.0, theme.text)),
                ]
                .spacing(2)
                .width(Length::Fill)
                .into()
            });
        words.push(row(cells).spacing(GAP).into());
    }
    let mut card = column![].spacing(GAP).width(Length::Fill);
    if !words.is_empty() || thumbnail.is_some() {
        let mut top = row![column(words).spacing(GAP).width(Length::Fill)].spacing(THUMBNAIL_GAP);
        if let Some((at, size)) = thumbnail {
            let attachment = &message.attachments[at];
            let shot = ctx.shot(
                Shot::new(attachment.preview.as_ref(), size)
                    .placeholder(attachment.placeholder.as_ref())
                    .fit(Fit::Contain)
                    .radius(CORNER)
                    .cover(crate::message::attachments::cover(ctx, message, at))
                    .comes(&(&message.id, at)),
            );
            top = top.push(crate::message::attachments::pressed(
                ctx, index, message, at, shot,
            ));
        }
        card = card.push(top);
    }
    let gallery = Gallery::of(&message.attachments, Placement::Embed(place), room);
    if !gallery.is_empty() {
        // Discord leaves 16px above a picture, 8 of them the spacing.
        card = card.push(
            container(crate::message::attachments::embed_gallery(
                ctx, index, message, &gallery, embed,
            ))
            .padding(Padding::ZERO.top(8)),
        );
    }
    if !footer.is_empty() {
        let footer = text(footer)
            .size(12)
            .font(MEDIUM)
            .color(theme.text)
            .wrapping(text::Wrapping::WordOrGlyph);
        card = card.push(with_icon(
            ctx,
            embed.footer_icon.as_deref(),
            FOOTER_ICON,
            footer,
        ));
    }
    let bar_ink = embed.color.map_or(theme.edge, hex);
    let bar_corners = iced::border::Radius {
        top_left: CORNER,
        top_right: 0.0,
        bottom_right: 0.0,
        bottom_left: CORNER,
    };
    let bar = controls::bar(bar_ink, EMBED_BAR, Length::Fill)
        .style(move |_| rounded(bar_ink, bar_corners));
    let body = container(card).padding(Padding {
        top: 10.0,
        bottom: 16.0,
        left: 12.0,
        right: 16.0,
    });
    let ground = crate::look_extras::glass_card(theme, theme.sidebar);
    let line = theme.line;
    let card: Element<'a, Message> = container(row![bar, body].height(Length::Shrink))
        .width(width)
        .clip(true)
        .style(move |_| container::Style {
            border: edge(line, CORNER),
            ..rounded(ground, CORNER)
        })
        .into();
    // The author, or a moderator, may remove its embeds: an X by its top
    // right corner while the pointer is on it, as in Discord; inside it
    // where the window leaves no room beside.
    let pointed = ctx.pointed.message.as_deref() == Some(message.item.as_str());
    let card = if pointed && ctx.app.removes_embeds(&message.item) {
        let remove = ctx
            .look
            .icon_button(
                crate::pictures::Icon::X,
                backcord_iced_kit::i18n::tr("Remove All Embeds"),
                Message::Timeline(crate::timeline::Event::RemoveEmbeds(message.item.clone())),
            )
            .size(REMOVE, 14);
        let outside = if width + REMOVE_ROOM <= across {
            REMOVE_ROOM
        } else {
            0.0
        };
        iced::widget::hover(
            container(card).padding(Padding::ZERO.right(outside)),
            container(remove)
                .width(width + outside)
                .align_x(iced::Alignment::End),
        )
    } else {
        card
    };
    // Discord leaves 3px under an embed, measured against its next message.
    container(card)
        .padding(Padding::ZERO.top(4).bottom(3))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_fields_share_rows_of_three() {
        let field = |inline| chat::EmbedField {
            name: "a".into(),
            name_mentions: Vec::new(),
            value: "b".into(),
            value_mentions: Vec::new(),
            inline,
        };
        let fields = [true, true, true, true, false, false, true, true].map(field);
        assert_eq!(field_rows(&fields), [0..3, 3..4, 4..5, 5..6, 6..8]);
        assert!(field_rows(&[]).is_empty());
    }

    #[test]
    fn a_bodys_width_is_its_longest_lines() {
        crate::tests::install_fonts();
        let lay = |text: &str| crate::markdown::parse(text, &[], 0, "item", |_| true);
        let short = body_width(&lay("hello"), 14.0);
        assert!(short > 20.0 && short < 60.0, "{short}");
        assert_eq!(body_width(&lay("hello\nhi"), 14.0), short);
        assert!(body_width(&lay("hello **there**"), 14.0) > short);
        assert_eq!(body_width(&lay("> hello"), 14.0), short + 16.0);
        assert!(body_width(&lay(&"long ".repeat(200)), 14.0).is_infinite());
    }
}
