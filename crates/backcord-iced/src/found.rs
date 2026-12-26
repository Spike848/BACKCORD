//! A message found: a pinned message, a search's result, or the message a
//! thread starts from. Its author's avatar, name in their role colour and
//! when it was sent, its text (eight lines at most; a bot's card's, for one
//! with none of its own), its first pictures smaller, its poll's card (not
//! to be voted in) and its other files' names; one line instead while Content
//! Warning or Mass Mention Shield covers it in the chat. A click on it, or on Jump under the pointer, shows the message;
//! a pin's card has the X beside Jump that unpins it.

use std::sync::Arc;

use backcord_core::chat::{ChatMessage, FOUND_PICTURES, NoticeKind, Placement};
use iced::{
    Alignment, Element, Length, Padding,
    widget::{Space, button, column, container, row, stack},
};

use crate::{
    app::{App, Message},
    controls::{self, Kind},
    elide::elide,
    fonts::SEMIBOLD,
    markdown::{Body, FIRST_PART, Look},
    media::{Gallery, Shot},
    pictures::{Face, Icon},
    style::hex,
    timeline::{LINE_HEIGHT, Laid},
};

/// Its pictures' gallery at its widest, its text at its most lines, its
/// avatar.
const GALLERY: f32 = 300.0;
const LINES: f32 = 8.0;
const AVATAR: f32 = 36.0;
/// No timeline's row: its text's pieces select nothing.
const NO_ROW: usize = usize::MAX;

/// A message found and its text laid out, made once as it's found.
#[derive(Clone)]
pub struct Found {
    pub message: Arc<ChatMessage>,
    pub body: Arc<Laid>,
    /// When it was sent, as its card says it.
    pub when: String,
}

/// `message` found, laid out once for its card.
pub fn found(app: &App, message: Arc<ChatMessage>) -> Found {
    found_marked(app, message, &backcord_core::search_words::Words::default())
}

/// `message` found by a search for `words`, which its text highlights.
pub fn found_marked(
    app: &App,
    message: Arc<ChatMessage>,
    words: &backcord_core::search_words::Words,
) -> Found {
    let revealed = &app.timeline.revealed;
    let spoilers = app.spoilers_shown();
    let mut body = crate::timeline::body_of(
        &message,
        crate::theme::rgb(app.theme.mention),
        crate::theme::rgb(app.theme.text),
        crate::theme::rgb(app.theme.muted),
        |spoiler| {
            spoilers || revealed.contains(&crate::timeline::spoiler_key(&message.item, spoiler))
        },
    );
    crate::markdown::highlight(&mut body.body, words);
    let now = backcord_core::clock::now_ms() / 1000;
    let when = if message.timestamp == 0 {
        String::new()
    } else {
        backcord_iced_kit::i18n::t(backcord_core::clock::sent(
            message.timestamp,
            now,
            app.layout.prefs.twelve_hour_clock,
            false,
        ))
    };
    Found {
        message,
        body: Arc::new(body),
        when,
    }
}

/// What a found message's card says, one text under another: its own, or,
/// for one with none, its first embed's and its apps' cards' text, without
/// which a bot's card pinned or linked showed as an empty card. A card
/// hidden as a spoiler stays unsaid.
pub fn said<'a>(message: &ChatMessage, laid: &'a Laid) -> Vec<&'a Body> {
    if !message.body.trim().is_empty() {
        return vec![&laid.body];
    }
    let embed = laid.embeds.first().into_iter().flat_map(|embed| {
        let fields = embed.fields.iter().flat_map(|(name, value)| [name, value]);
        embed
            .title
            .iter()
            .chain(std::iter::once(&embed.description))
            .chain(fields)
    });
    let cards = message
        .cards
        .iter()
        .zip(&laid.cards)
        .filter(|(card, _)| !card.spoiler)
        .flat_map(|(_, texts)| texts);
    embed
        .chain(cards)
        .filter(|body| !body.plain().trim().is_empty())
        .take(MOST_SAID)
        .collect()
}

/// The most texts of its embed and cards a found message's card says.
const MOST_SAID: usize = 6;

/// A found message's card; a click on it sends `jump`.
pub fn found_view<'a>(
    ctx: crate::ctx::Ctx<'a>,
    found: &'a Found,
    jump: Message,
) -> Element<'a, Message> {
    found_card(ctx, found, jump, None)
}

/// The card of a search's result, found in `room`, as [`found_view`]; with
/// `reply`, Reply beside Jump as the pointer is over it (Reply from Search,
/// in Plugins); `keyed` is the one the arrow keys are on.
pub fn found_reply_view<'a>(
    ctx: crate::ctx::Ctx<'a>,
    room: Option<&str>,
    found: &'a Found,
    jump: Message,
    reply: Option<Message>,
    keyed: bool,
) -> Element<'a, Message> {
    found_card_with(ctx, room, found, jump, (None, reply), keyed)
}

/// A found message's card, as [`found_view`]; with `unpin`, the pins'
/// X beside Jump as the pointer is over it, which sends it.
pub fn found_card<'a>(
    ctx: crate::ctx::Ctx<'a>,
    found: &'a Found,
    jump: Message,
    unpin: Option<Message>,
) -> Element<'a, Message> {
    found_card_with(ctx, None, found, jump, (unpin, None), false)
}

fn found_card_with<'a>(
    ctx: crate::ctx::Ctx<'a>,
    room: Option<&str>,
    found: &'a Found,
    jump: Message,
    (unpin, reply): (Option<Message>, Option<Message>),
    keyed: bool,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let message = &found.message;
    let name_ink = crate::access::role(message.color).map_or(theme.text, hex);
    let mut words = column![
        container(
            row![
                elide(message.author.clone())
                    .size(16)
                    .font(SEMIBOLD)
                    .color(name_ink),
                elide(found.when.as_str()).size(12).color(theme.muted),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding(Padding::ZERO.right(52))
    ]
    .spacing(2)
    .width(Length::Fill);
    // Covered as in the chat: nothing of it but who and when.
    let covered = crate::message::covered_on_card(ctx, message);
    if let Some(line) = covered {
        words = words.push(elide(line).size(14).color(theme.muted));
    }
    let texts = match covered {
        Some(_) => vec![],
        None => said(message, &found.body),
    };
    let attachments: &[backcord_core::chat::Attachment] = match covered {
        Some(_) => &[],
        None => &message.attachments[..],
    };
    if !texts.is_empty() {
        let mut body = column![].width(Length::Fill);
        for text in texts {
            body = body.push(ctx.body_view(
                text,
                NO_ROW,
                FIRST_PART,
                Look {
                    size: 16.0,
                    line_height: LINE_HEIGHT,
                    ink: theme.text,
                },
            ));
        }
        words = words.push(container(body).max_height(LINE_HEIGHT * LINES).clip(true));
    }
    let gallery = Gallery::of(
        &attachments[..attachments.len().min(FOUND_PICTURES + 4)],
        Placement::Message,
        GALLERY,
    );
    let mut shown = Vec::new();
    if !gallery.is_empty() {
        let mut cells = stack![
            Space::new()
                .width(gallery.size.width)
                .height(gallery.size.height)
        ];
        for &(at, cell) in gallery.cells.iter().take(FOUND_PICTURES) {
            shown.push(at);
            let attachment = &message.attachments[at];
            let cover = crate::message::attachments::cover_in_list(ctx, room, message, attachment);
            let shot = ctx.shot(
                Shot::new(attachment.preview.as_ref(), cell.size())
                    .radius(crate::message::PICTURE_RADIUS)
                    .cover(cover),
            );
            let shot: Element<'a, Message> = if attachment.video && cover.is_none() {
                stack![
                    shot,
                    container(crate::message::attachments::play_badge(ctx)).center(Length::Fill)
                ]
                .into()
            } else {
                shot
            };
            cells = cells.push(controls::placed(shot, cell.x, cell.y));
        }
        words = words.push(container(cells).padding(Padding::ZERO.top(4)));
    }
    // Nothing is done in it: a click on it goes to the card.
    if covered.is_none()
        && let Some(poll) = &message.poll
    {
        words = words.push(crate::polls::found_view(ctx, message, poll));
    }
    if let Some(NoticeKind::PollClosed(closed)) = message.notice.as_ref().map(|notice| &notice.kind)
    {
        words = words.push(crate::polls::closed_view(ctx, message, closed, false));
    }
    let files: Vec<&str> = attachments
        .iter()
        .enumerate()
        .filter(|(index, attachment)| {
            attachment.placement == Placement::Message && !shown.contains(index)
        })
        .map(|(_, attachment)| attachment.name.as_str())
        .collect();
    if !files.is_empty() {
        words = words.push(
            row![
                ctx.look.glyph(Icon::File, 14, theme.muted),
                elide(files.join(", ")).size(14).color(theme.muted),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        );
    }
    let face = ctx.face(Face::new(
        message.avatar.as_deref(),
        &message.author,
        AVATAR,
    ));
    let content = row![container(face).align_y(Alignment::Start), words]
        .spacing(12)
        .padding(12);
    let lit = theme.hover;
    // The one the arrow keys are on.
    let (rest, edge) = if keyed {
        (theme.hover, theme.accent)
    } else {
        (theme.chat, theme.line)
    };
    let card = button(content)
        .padding(0)
        .width(Length::Fill)
        .on_press(jump.clone())
        .style(controls::outlined_lit_style(rest, lit, edge, edge, 8.0));
    let mut buttons = row![].spacing(4).align_y(Alignment::Center);
    if let Some(unpin) = unpin {
        buttons = buttons.push(
            ctx.look
                .icon_button(Icon::X, backcord_iced_kit::i18n::tr("Unpin Message"), unpin)
                .size(28.0, 16),
        );
    }
    if let Some(reply) = reply {
        buttons = buttons.push(
            controls::action(
                theme,
                backcord_iced_kit::i18n::tr("Reply"),
                Kind::Plain,
                Some(reply),
            )
            .small(),
        );
    }
    buttons = buttons.push(
        controls::action(
            theme,
            backcord_iced_kit::i18n::tr("Jump"),
            Kind::Plain,
            Some(jump),
        )
        .small(),
    );
    let jump_button = container(buttons)
        .width(Length::Fill)
        .padding(8)
        .align_x(Alignment::End);
    crate::widgets::Hover::new(card, jump_button).into()
}
