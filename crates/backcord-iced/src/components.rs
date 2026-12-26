//! Discord apps' components on a message: a container of components
//! (framed, with a bar of its colour) or those outside one; text beside a
//! thumbnail or a button, galleries and files, gaps and lines, rows of
//! buttons, and menus. A link button opens its page; a button that asks its
//! app does so through the core, which holds the message's other controls
//! back until the app answers; why one failed shows under them. A menu
//! opens its dropdown (`bot_select.rs`).

use backcord_core::chat::{
    Beside, ButtonStyle, Card, CardActivity, CardButton, CardRow, ChatMessage, CustomEmoji,
    Placement,
};
use iced::{
    Alignment, Element, Length, Padding, Point, Size,
    widget::{Space, column, container, row, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::Message,
    controls::{self, Kind, action},
    markdown::{Body, FIRST_PART, InlinePart, Look},
    media::{Fit, Gallery, Shot},
    message::{PICTURE_RADIUS, attachments, files},
    pictures::Icon,
    theme::rgb,
};

/// A framed card at its widest, a section's thumbnail, a gallery's room
/// inside a card, a menu's box at its widest.
const WIDTH: f32 = 600.0;
const THUMBNAIL: f32 = 85.0;
const GALLERY: f32 = 566.0;
const SELECT: f32 = 400.0;
/// The picture beside a reply's activity.
const ACTIVITY_PICTURE: f32 = 56.0;
/// An emoji's side on a button, in a menu's box and its options.
pub const EMOJI: u32 = 18;
/// Its text's pieces in the selection, after the message's and its
/// embeds' (left out of copies).
const CARD_PARTS: crate::piece::PartNo = 2 * crate::message::EMBED_PARTS;

/// A card's text rows laid out, in order.
pub fn laid(
    card: &Card,
    laid: impl Fn(&str, &[backcord_core::mention::Mentioned]) -> Body,
) -> Vec<Body> {
    card.rows
        .iter()
        .filter_map(|row| match row {
            CardRow::Text { text, mentions, .. } => Some(laid(text, mentions)),
            _ => None,
        })
        .collect()
}

/// A text row's height in `room` across: its lines by character count, and
/// no less than what a section has beside it.
fn text_estimate(text: &str, beside: Option<&Beside>, room: f32) -> f32 {
    let (taken, least) = match beside {
        Some(Beside::Thumbnail(_)) => (THUMBNAIL + 12.0, THUMBNAIL),
        Some(Beside::Button(_)) => (100.0, 28.0),
        None => (0.0, 0.0),
    };
    let per_line = ((room - taken) / crate::timeline::CHAR).floor().max(1.0) as usize;
    let lines: usize = text
        .split('\n')
        .map(|line| line.chars().count().div_ceil(per_line).max(1))
        .sum();
    (lines as f32 * crate::timeline::LINE_HEIGHT).max(least)
}

/// A card's height in a row whose content is `across` wide, for estimates.
pub fn estimate(card: &Card, across: f32) -> f32 {
    let room = if card.framed {
        across.min(WIDTH) - 32.0
    } else {
        across
    };
    let rows: f32 = card
        .rows
        .iter()
        .map(|row| match row {
            CardRow::Text { text, beside, .. } => text_estimate(text, beside.as_ref(), room),
            CardRow::Media(_) => 280.0,
            CardRow::Separator { large, .. } => {
                if *large {
                    17.0
                } else {
                    1.0
                }
            }
            CardRow::Buttons(_) => 28.0,
            CardRow::Select { .. } => 40.0,
            CardRow::Activity(_) => 72.0,
            CardRow::Checkpoint(_) => 200.0,
            CardRow::Unknown => 52.0,
        })
        .sum();
    rows + card.rows.len().saturating_sub(1) as f32 * 8.0
        + if card.framed { 32.0 } else { 0.0 }
        + 4.0
}

/// Where the covers of a message's cards count from in what a click on a
/// spoiler reveals, past any attachment's place.
const COVERS: usize = 1_000_000;

/// Whether a click showed the message's card at `place` past its cover.
fn uncovered(ctx: crate::ctx::Ctx<'_>, message: &ChatMessage, place: usize) -> bool {
    let key = crate::message::reveal_key(&message.item, COVERS + place);
    ctx.lanes.timeline.revealed.contains(&key)
}

/// Whether `placement` is in a container shown past its cover, whose one
/// click shows its pictures too.
pub fn shown_with_card(
    ctx: crate::ctx::Ctx<'_>,
    message: &ChatMessage,
    placement: Placement,
) -> bool {
    let Placement::Component(slot) = placement else {
        return false;
    };
    message.cards.iter().enumerate().any(|(place, card)| {
        card.spoiler
            && card.rows.iter().any(|row| match row {
                CardRow::Media(at) => *at == slot,
                CardRow::Text {
                    beside: Some(Beside::Thumbnail(at)),
                    ..
                } => *at == slot,
                _ => false,
            })
            && uncovered(ctx, message, place)
    })
}

/// A container's cover, about as big as what it hides, which a click
/// takes off.
fn card_cover<'a>(
    ctx: crate::ctx::Ctx<'a>,
    index: usize,
    card: &Card,
    place: usize,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let (ground, edge) = (theme.sidebar, theme.edge);
    let across = crate::message::content_width_of(ctx, index);
    let word = container(
        text(backcord_iced_kit::i18n::tr("SPOILER"))
            .size(15)
            .font(crate::fonts::BOLD)
            .color(theme.text),
    )
    .padding([8, 12]);
    iced::widget::mouse_area(
        container(word)
            .width(Length::Fill)
            .max_width(WIDTH)
            .height(estimate(card, across).max(56.0))
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .style(move |_| crate::style::outlined(ground, edge, 8.0)),
    )
    .on_press(Message::Timeline(crate::timeline::Event::Reveal(
        ctx.row_item(index),
        COVERS + place,
    )))
    .interaction(iced::mouse::Interaction::Pointer)
    .by_keys(backcord_iced_kit::i18n::tr("SPOILER"), theme.text)
}

/// A card's pieces in the selection start after the message's own.
const _: () = assert!(CARD_PARTS > FIRST_PART);

/// A menu's box: what it picked, the custom emoji of `emoji` named in it
/// drawn, or its placeholder; cut short before the chevron.
pub fn select_box<'a>(
    ctx: crate::ctx::Ctx<'a>,
    shown: impl Into<std::borrow::Cow<'a, str>>,
    emoji: &[CustomEmoji],
    picked: bool,
    enabled: bool,
    open: Option<Message>,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let (ground, edge) = (theme.field, theme.edge);
    let ink = if picked { theme.text } else { theme.secondary };
    let words = |words: std::borrow::Cow<'a, str>| {
        text(words)
            .font(crate::fonts::MEDIUM)
            .color(ink)
            .wrapping(text::Wrapping::None)
    };
    let shown = shown.into();
    let said: Element<'a, Message> = if emoji
        .iter()
        .any(|custom| !custom.text.is_empty() && shown.contains(&custom.text))
    {
        let mut line = row![].spacing(4).align_y(Alignment::Center);
        for part in crate::markdown::split_emoji(&shown, emoji) {
            line = line.push(match part {
                InlinePart::Text(said) => words(said.trim().to_owned().into()).into(),
                InlinePart::Emoji(custom) => emoji_face(ctx, Some(custom), &custom.text, EMOJI),
            });
        }
        line.into()
    } else {
        words(shown).into()
    };
    let face = row![
        container(said).width(Length::Fill).clip(true),
        ctx.look.glyph(Icon::ChevronDown, 18, theme.secondary),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    let opacity = if enabled { 1.0 } else { 0.5 };
    let lit = theme.secondary;
    container(
        iced::widget::button(
            container(face)
                .height(Length::Fill)
                .width(Length::Fill)
                .align_y(Alignment::Center)
                .clip(true),
        )
        .padding([0, 12])
        .height(40)
        .width(Length::Fill)
        .on_press_maybe(open)
        .style(move |_, status| iced::widget::button::Style {
            background: Some(crate::style::faded(ground, opacity).into()),
            border: crate::style::edge(
                crate::style::faded(
                    if enabled && controls::lights(status) {
                        lit
                    } else {
                        edge
                    },
                    opacity,
                ),
                8.0,
            ),
            ..Default::default()
        }),
    )
    .max_width(SELECT)
    .into()
}

/// The picture placed in component `slot`, `side` square, which opens it
/// when pressed; none when the message has none there.
fn thumbnail<'a>(
    ctx: crate::ctx::Ctx<'a>,
    index: usize,
    message: &'a ChatMessage,
    slot: usize,
    side: f32,
) -> Option<Element<'a, Message>> {
    let at = message
        .attachments
        .iter()
        .position(|attachment| attachment.placement == Placement::Component(slot))?;
    let attachment = &message.attachments[at];
    let shot = ctx.shot(
        Shot::new(attachment.preview.as_ref(), Size::new(side, side))
            .placeholder(attachment.placeholder.as_ref())
            .fit(Fit::Cover)
            .radius(PICTURE_RADIUS)
            .cover(attachments::cover(ctx, message, at)),
    );
    Some(attachments::pressed(ctx, index, message, at, shot))
}

/// What someone did, as a reply to their activity carries it: what they
/// did, in words, the game or the music in bold, how much this week for a
/// week's top one, and its picture beside. Long names wrap inside the row.
fn activity_row<'a>(
    ctx: crate::ctx::Ctx<'a>,
    index: usize,
    message: &'a ChatMessage,
    entry: &'a CardActivity,
) -> Element<'a, Message> {
    use backcord_core::backcord_discord::activity_feed::Kind;
    use backcord_iced_kit::i18n::t;
    let theme = ctx.look.theme;
    let who = &entry.author;
    let did = match (entry.kind, entry.live) {
        (Kind::Game, true) => t(format!("{who} is playing")),
        (Kind::Game, false) => t(format!("{who} played")),
        (Kind::Watched, true) => t(format!("{who} is watching")),
        (Kind::Watched, false) => t(format!("{who} watched")),
        (Kind::Listened, true) => t(format!("{who} is listening to")),
        (Kind::Listened, false) => t(format!("{who} listened to")),
        (Kind::TopGame, _) => t(format!("{who}'s most played game this week")),
        (Kind::TopArtist, _) => t(format!("{who}'s top artist this week")),
        (Kind::Launched, _) => t(format!("{who} launched")),
    };
    let mut words = column![
        text(did)
            .size(14)
            .color(theme.secondary)
            .wrapping(text::Wrapping::WordOrGlyph),
        text(entry.title.as_str())
            .size(16)
            .font(crate::fonts::BOLD)
            .color(theme.text)
            .wrapping(text::Wrapping::WordOrGlyph),
    ]
    .spacing(2)
    .width(Length::Fill);
    let detail = match (entry.kind, entry.hours, entry.tracks) {
        (Kind::TopGame, Some(hours), _) => Some(t(format!("Most played: {hours}h"))),
        (Kind::TopArtist, _, Some(tracks)) => Some(t(format!("{tracks} tracks this week"))),
        _ => None,
    };
    if let Some(detail) = detail {
        words = words.push(
            text(detail)
                .size(14)
                .color(theme.secondary)
                .wrapping(text::Wrapping::WordOrGlyph),
        );
    }
    let mut line = row![words].spacing(12).align_y(Alignment::Center);
    if let Some(shown) = entry
        .thumbnail
        .and_then(|slot| thumbnail(ctx, index, message, slot, ACTIVITY_PICTURE))
    {
        line = line.push(shown);
    }
    line.into()
}

/// A Checkpoint card: the year's counts and favourites, a label and its
/// value to a line; a long value wraps under its label's line.
fn checkpoint_card<'a>(
    ctx: crate::ctx::Ctx<'a>,
    checkpoint: &'a backcord_core::backcord_discord::components::Checkpoint,
) -> Element<'a, Message> {
    use backcord_iced_kit::i18n::tr;
    let theme = ctx.look.theme;
    let number = crate::shop::grouped;
    let mut facts: Vec<(&str, String)> = vec![
        (tr("Messages sent"), number(checkpoint.messages)),
        (tr("Minutes in voice"), number(checkpoint.voice_minutes)),
        (tr("Emoji sent"), number(checkpoint.emojis)),
    ];
    for (label, value) in [
        (tr("Top server"), &checkpoint.top_server),
        (tr("Top game"), &checkpoint.top_game),
        (tr("Top emoji"), &checkpoint.top_emoji),
    ] {
        if let Some(value) = value {
            facts.push((label, value.clone()));
        }
    }
    let mut card = column![
        text(tr("Your Discord Checkpoint"))
            .size(16)
            .font(crate::fonts::BOLD)
            .color(theme.text)
            .wrapping(text::Wrapping::WordOrGlyph)
    ]
    .spacing(6)
    .width(Length::Fill);
    for (label, value) in facts {
        card = card.push(
            row![
                container(
                    text(label)
                        .size(14)
                        .color(theme.secondary)
                        .wrapping(text::Wrapping::WordOrGlyph)
                )
                .width(Length::FillPortion(1)),
                container(
                    text(value)
                        .size(14)
                        .font(crate::fonts::MEDIUM)
                        .color(theme.text)
                        .wrapping(text::Wrapping::WordOrGlyph)
                )
                .width(Length::FillPortion(1)),
            ]
            .spacing(12),
        );
    }
    card.into()
}

/// A framed card's corners, and the bar of its colour down its left side.
const CORNER: f32 = 8.0;
const BAR: f32 = 4.0;

/// The bar of a card's colour, 4 px wide, inside the card's round corners:
/// a strip wide enough to be rounded as the card is, coloured only as far
/// as the bar goes. A bar of its own width kept its corners out of the
/// card's.
fn side_bar<'a>(ink: iced::Color) -> Element<'a, Message> {
    let share = BAR / (2.0 * CORNER);
    container(Space::new())
        .width(2.0 * CORNER)
        .height(Length::Fill)
        .style(move |_| container::Style {
            background: Some(iced::Background::Gradient(
                iced::gradient::Linear::new(std::f32::consts::FRAC_PI_2)
                    .add_stop(0.0, ink)
                    .add_stop(share, ink)
                    .add_stop(share + 0.001, iced::Color::TRANSPARENT)
                    .add_stop(1.0, iced::Color::TRANSPARENT)
                    .into(),
            )),
            border: crate::style::round(crate::style::corners([CORNER, 0.0, 0.0, CORNER])),
            ..container::Style::default()
        })
        .into()
}

/// A message's card at `place`, its text laid out in `bodies`.
pub fn app_card<'a>(
    ctx: crate::ctx::Ctx<'a>,
    index: usize,
    message: &'a ChatMessage,
    card: &'a Card,
    bodies: &'a [Body],
) -> Element<'a, Message> {
    let place = message
        .cards
        .iter()
        .position(|each| std::ptr::eq(each, card))
        .unwrap_or_default();
    if card.spoiler && !ctx.spoilers_shown() && !uncovered(ctx, message, place) {
        return container(card_cover(ctx, index, card, place))
            .padding(Padding::ZERO.top(4))
            .into();
    }
    let theme = ctx.look.theme;
    let state = ctx.state;
    let busy = state.interactions.newest_busy() == Some(message.item.as_str());
    let mut rows = column![].spacing(8).width(Length::Fill);
    let mut texts = bodies.iter();
    // Each text's parts are numbered on from those before it, the cards'
    // before this one too, so selecting in one highlights none of the others.
    let parts = |body: &Body| {
        crate::piece::PartNo::try_from(body.parts.len()).unwrap_or(crate::piece::PartNo::MAX)
    };
    let mut next = ctx
        .row_look(index)
        .into_iter()
        .flat_map(|look| look.body.cards.iter().take(place).flatten())
        .fold(CARD_PARTS, |next, body| next.saturating_add(parts(body)));
    for each in &card.rows {
        let shown: Element<'a, Message> = match each {
            CardRow::Text { beside, .. } => {
                let Some(body) = texts.next() else {
                    continue;
                };
                let first = next;
                next = next.saturating_add(parts(body));
                let look = Look {
                    size: crate::message::text_size(ctx),
                    line_height: crate::timeline::LINE_HEIGHT,
                    ink: theme.text,
                };
                let mut line =
                    row![container(ctx.body_view(body, index, first, look)).width(Length::Fill)]
                        .spacing(12);
                match beside {
                    Some(Beside::Thumbnail(slot)) => {
                        if let Some(shown) = thumbnail(ctx, index, message, *slot, THUMBNAIL) {
                            line = line.push(shown);
                        }
                    }
                    Some(Beside::Button(button)) => {
                        line = line.push(card_button(ctx, message, button, busy));
                    }
                    None => {}
                }
                line.into()
            }
            CardRow::Media(slot) => {
                let placement = Placement::Component(*slot);
                let room = GALLERY.min(
                    crate::message::content_width_of(ctx, index)
                        - if card.framed { 32.0 } else { 0.0 },
                );
                let gallery = Gallery::of(&message.attachments, placement, room);
                let mut media = column![].spacing(4);
                if !gallery.is_empty() {
                    media = media.push(crate::message::attachments::gallery(
                        ctx, index, message, &gallery,
                    ));
                }
                for (at, attachment) in files(message, placement) {
                    media = media.push(crate::message::attachments::covered_file(
                        ctx, message, at, attachment,
                    ));
                }
                media.into()
            }
            // With the spacing either side, a small gap is 16 px and a
            // large one 32, a divider's line between.
            CardRow::Separator { divider, large } => {
                let gap = if *large { 16.0 } else { 0.0 };
                let mut separator = column![Space::new().height(gap / 2.0)];
                if *divider {
                    separator = separator.push(controls::bar(theme.line, Length::Fill, 1));
                }
                separator.push(Space::new().height(gap / 2.0)).into()
            }
            // As Discord's, buttons that don't fit go on to another
            // line, each as wide as its label.
            CardRow::Buttons(buttons) => {
                let mut line = row![].spacing(8);
                for button in buttons {
                    line = line.push(card_button(ctx, message, button, busy));
                }
                line.wrap().vertical_spacing(8).into()
            }
            CardRow::Select {
                text: shown,
                disabled,
                options,
                custom_id,
                ..
            } => {
                let enabled = !disabled && !busy;
                crate::bot_select::select_with_dropdown(
                    ctx,
                    select_box(
                        ctx,
                        shown.as_str(),
                        &message.emoji,
                        options.iter().any(|option| option.default),
                        enabled,
                        enabled.then(|| {
                            Message::BotSelect(crate::bot_select::Event::Open(
                                message.item.clone(),
                                custom_id.clone(),
                            ))
                        }),
                    ),
                    &message.item,
                    custom_id,
                )
            }
            CardRow::Activity(entry) => activity_row(ctx, index, message, entry),
            CardRow::Checkpoint(checkpoint) => checkpoint_card(ctx, checkpoint),
            // As Discord's client tells of components it doesn't know.
            CardRow::Unknown => {
                let accent = theme.accent;
                container(
                    text(backcord_iced_kit::i18n::tr(
                        "BACKCORD can't show this part of the message yet.",
                    ))
                    .size(14)
                    .color(theme.secondary),
                )
                .padding(16)
                .width(Length::Fill)
                .style(move |_| container::Style {
                    border: crate::style::edge(accent, 12.0),
                    ..container::Style::default()
                })
                .into()
            }
        };
        rows = rows.push(shown);
    }
    let shown: Element<'a, Message> = if card.framed {
        let (ground, edge) = (theme.sidebar, theme.edge);
        let inner = container(rows).padding(16).width(Length::Fill);
        let inner: Element<'a, Message> = match card.color {
            Some(color) => iced::widget::stack![inner, side_bar(crate::style::hex(color))].into(),
            None => inner.into(),
        };
        container(inner)
            .max_width(WIDTH)
            .clip(true)
            .style(move |_| crate::style::outlined(ground, edge, CORNER))
            .into()
    } else {
        rows.into()
    };
    container(shown).padding(Padding::ZERO.top(4)).into()
}

/// An app's button: a link's with its icon opens its page, a store's offers
/// to open in Discord, one that asks its app does, unless another of the
/// message's is waiting for its app.
fn card_button<'a>(
    ctx: crate::ctx::Ctx<'a>,
    message: &ChatMessage,
    card_button: &'a CardButton,
    busy: bool,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let kind = match card_button.style {
        ButtonStyle::Primary => Kind::Primary,
        ButtonStyle::Success => Kind::Success,
        ButtonStyle::Danger => Kind::Danger,
        ButtonStyle::Secondary | ButtonStyle::Link | ButtonStyle::Premium => Kind::Plain,
    };
    // A bot's message that doesn't say its app is the bot's own.
    let app = message.application_id.as_deref().or_else(|| {
        message
            .bot
            .then(|| backcord_core::discord::sender_user(&message.sender))
            .flatten()
    });
    let store = match (&card_button.sku_id, app) {
        (Some(sku), Some(app)) => Some(format!(
            "https://discord.com/application-directory/{app}/store/{sku}"
        )),
        _ => None,
    };
    let press = if card_button.disabled {
        None
    } else if let Some(custom_id) = &card_button.custom_id {
        (!busy).then(|| {
            Message::Timeline(crate::timeline::Event::UseButton(
                message.item.clone(),
                custom_id.clone(),
            ))
        })
    } else if let (Some(sku), Some(app)) = (&card_button.sku_id, app) {
        // The app's store's checkout, which buys only from its
        // confirmation.
        Some(Message::AppPurchase(
            backcord_core::application::AppPurchaseInput::Open {
                app: app.to_owned(),
                sku: sku.clone(),
            },
        ))
    } else if let Some(store) = store {
        Some(Message::Link(store, Point::ORIGIN))
    } else {
        card_button
            .url
            .as_deref()
            // Its words are the app's, not where it goes.
            .map(|url| {
                let url = backcord_core::links::labelled(&card_button.label, url);
                Message::Link(url, Point::ORIGIN)
            })
    };
    let label = if card_button.style == ButtonStyle::Premium {
        backcord_iced_kit::i18n::tr("Open Store")
    } else {
        card_button.label.as_str()
    };
    let mut face = action(theme, label, kind, press).small();
    if let Some(emoji) = card_button.emoji.as_deref() {
        let custom = message.emoji.iter().find(|custom| custom.text == emoji);
        face = face.lead(emoji_face(ctx, custom, emoji, EMOJI));
    }
    match card_button.style {
        ButtonStyle::Link => face = face.icon(ctx.look.icon(Icon::Link, 16, rgb(theme.text))),
        ButtonStyle::Premium => face = face.icon(ctx.look.icon(Icon::Shop, 16, rgb(theme.text))),
        _ => {}
    }
    face.into()
}

/// An emoji of an app's button or menu: `custom`, one of the message's
/// custom emoji, by its picture once it comes (playing, if it moves, while
/// pictures play), else the Unicode `emoji` drawn from Twemoji.
pub fn emoji_face<'a>(
    ctx: crate::ctx::Ctx<'a>,
    custom: Option<&CustomEmoji>,
    emoji: &str,
    size: u32,
) -> Element<'a, Message> {
    let side = size as f32;
    let Some(custom) = custom else {
        return crate::suggest::emoji_face(ctx, emoji, size);
    };
    if custom.animated
        && let Some(playing) = ctx.playing_emoji(&custom.picture, size, &ctx.pictures.players)
    {
        return playing.into();
    }
    match ctx.sharp_picture(&custom.picture, size, false) {
        Some(handle) => crate::widgets::Pic::square(handle, side).into(),
        None => Space::new().width(side).height(side).into(),
    }
}

/// Why the last control of the message's used failed, under its
/// controls, as Discord's client says.
pub fn bot_failed<'a>(
    ctx: crate::ctx::Ctx<'a>,
    message: &ChatMessage,
) -> Option<Element<'a, Message>> {
    let (item, why) = ctx.state.interaction_failed.as_ref()?;
    if *item != message.item {
        return None;
    }
    let theme = ctx.look.theme;
    Some(
        container(
            row![
                ctx.look.glyph(Icon::TriangleAlert, 16, theme.danger),
                crate::form::error(theme, backcord_iced_kit::i18n::t(why)).width(Length::Fill)
            ]
            .spacing(6),
        )
        .padding(Padding::ZERO.top(4))
        .into(),
    )
}
