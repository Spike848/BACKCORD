//! One message's content in the timeline: the gutter (the author's avatar,
//! a notice's icon, the time beside a grouped message under the pointer, a
//! reply's spine), the line above (the reply it quotes, the command it
//! answers), the author line, the text in its blocks, `(edited)`, picture
//! previews (GIFs playing), and reaction chips with who reacted in their
//! tooltips.

use backcord_core::chat::{self, ChatMessage, NoticeKind, Placement};
use iced::{
    Alignment, Element, Length, Padding, Point,
    widget::{Space, button, column, container, mouse_area, row, span, stack, text},
};

use crate::widgets::press::{ByKeys as _, Role};
use crate::{
    app::{App, Message},
    controls::{self, placed},
    fonts::{BOLD, ITALIC, MEDIUM, SEMIBOLD, shown_name, style_font},
    looks::{self, Chip},
    markdown::{After, Look},
    media::Gallery,
    pictures::{Face, Icon},
    piece::Piece,
    style::{CHIP, hex},
    timeline::{
        AUTHOR_GAP, AUTHOR_LINE, AVATAR, CONTENT_PAD, END_PAD, GUTTER, LINE_HEIGHT, RowLook,
    },
    widgets::{Fold, RightPress},
};

mod activity;
pub mod attachments;
mod embed;
mod event;
mod game_invite;
mod gift;
pub mod glow;
pub mod hover_bar;
mod invite;
pub mod linked;
mod quest;
mod reaction_chips;
mod sounds;
pub mod tc;
mod upload_bar;

pub use activity::ACTIVITY_CARD;
pub use attachments::files;
pub use embed::estimate as embed_estimate;
pub(crate) use embed::wide as text_wide;
pub use event::EVENT_CARD;
pub use game_invite::GAME_INVITE_CARD;
pub use gift::GIFT_CARD;
pub use invite::INVITE_CARD;
pub use linked::LINKED_CARD;
pub use quest::QUEST_CARD;
pub use reaction_chips::{emoji_shortcode, reacts};
pub use sounds::{SOUND_CHIP, failed as sound_failed, play as play_sound};

/// The line above a reply or a command's answer, and its avatar.
const HEADER_LINE: f32 = 22.0;
const HEADER_AVATAR: f32 = 16.0;
/// A custom emoji's picture on a reply's quote line.
const REPLY_EMOJI: u32 = 16;
/// A card under a message (an invite, an activity) at its widest, an
/// embed's bar and its thumbnail at its widest, and the pieces its text is
/// in the selection (left out of copies).
const EMBED_WIDTH: f32 = 432.0;
const EMBED_BAR: f32 = 4.0;
const THUMBNAIL: f32 = 80.0;
/// Past any message's body's parts (Discord's 4000 characters make far
/// fewer), each embed 16 of them, before a bot's cards' (`components.rs`).
pub const EMBED_PARTS: crate::piece::PartNo = 16384;
/// A file's card at its widest, and its icon.
const FILE_CARD_WIDTH: f32 = 432.0;
const FILE_ICON: u32 = 30;
/// An embed's padding across, around its text and pictures.
const EMBED_PADDING: f32 = 4.0 + 12.0 + 16.0;
/// A custom emoji's picture on a reaction's chip.
const REACTION_EMOJI: u32 = 18;
/// A picture's corners in a message.
pub const PICTURE_RADIUS: f32 = 8.0;
/// A message's sticker, as Discord draws it whatever size its picture is.
pub const STICKER: f32 = 160.0;
/// The bar beside what a forward carries, and the room it takes with the
/// space after it.
const FORWARD_BAR: f32 = 4.0;
pub const FORWARD_INSET: f32 = 16.0;
/// The play mark over a video's poster.
const PLAY_BADGE: f32 = 48.0;
/// The reply spine's square.
const SPINE: u32 = 33;
/// The hover bar's buttons.
const BAR_BUTTON: f32 = 32.0;
/// Discord's flag on an answer only this account sees.
pub const EPHEMERAL: u64 = 1 << 6;
/// `IS_GUILD_OFFICIAL`: an official message of the server.
pub const OFFICIAL: u64 = 1 << 19;
/// Discord's flag on an app's answer still to come.
pub const LOADING: u64 = 1 << 7;
/// Folding long messages: a text taller than the first is cut to the second,
/// with Show more the third under it.
pub const FOLD: (f32, f32, f32) = (LINE_HEIGHT * 15.0, LINE_HEIGHT * 12.0, 3.0);
/// How long Discord's client waits for an answer still to come before it
/// says the app didn't respond: 15 minutes from the message's time.
const THINKING_SECS: u64 = 15 * 60;

/// A message's avatar or author was clicked: the card opens beside the
/// avatar.
pub fn open_author(app: &mut App, index: usize) -> iced::Task<Message> {
    let Some(message) = crate::timeline::row_message(app, index) else {
        return iced::Task::none();
    };
    let (lane, _) = app.ctx().lane_place(index);
    // The avatar's top: moved down under a reply's line.
    let header = message.reply.is_some() || message.used.is_some();
    let y = app.ctx().row_body_top(index) + CONTENT_PAD + if header { 24.0 } else { 2.0 };
    let x = lane.left + (GUTTER - AVATAR) / 2.0;
    let width = crate::profile::WIDTH;
    let beside = if x + AVATAR + 8.0 + width <= app.window.width - 8.0 {
        x + AVATAR + 8.0
    } else {
        (x - width - 8.0).max(8.0)
    };
    // A Discord author's sender is `discord:` and their id; the
    // profile is asked for by the id, as the member list's is.
    let sender = &message.sender;
    let user = backcord_core::discord::sender_user(sender).unwrap_or(sender);
    app.open_card(user.to_owned(), Point::new(beside, y - 8.0))
}

/// What `revealed` holds for a blocked person's message shown.
pub fn blocked_key(item: &str) -> String {
    format!("{item}/blocked")
}

/// What `revealed` holds for a long message shown whole.
pub fn fold_key(item: &str) -> String {
    format!("{item}/more")
}

/// What `revealed` holds for a long code block or quote shown whole, by the
/// place of its first part in its message (Fold long code and quotes).
pub fn block_key(item: &str, part: usize) -> String {
    format!("{item}/block/{part}")
}

/// What `revealed` holds for a message's attachment shown past its
/// spoiler's cover.
/// Whether spoilers in `room` show uncovered, as Settings' "Show spoiler
/// content" says: always, or on servers where this account may Manage
/// Messages, as Discord's `IF_MODERATOR` does.
pub fn spoilers_shown(
    prefs: &crate::layout::Prefs,
    app: &backcord_core::application::Application,
    room: Option<&str>,
) -> bool {
    match prefs.spoilers {
        2 => true,
        1 => {
            room.is_some_and(|room| app.may(room, backcord_core::chat::Permission::ManageMessages))
        }
        _ => false,
    }
}

/// How an official message of the open server shows: its colour, and
/// whether the style setting lets it colour its text and its background.
pub fn official_look(
    ctx: crate::ctx::Ctx<'_>,
    message: &chat::ChatMessage,
) -> Option<(u32, bool, bool)> {
    if message.flags & OFFICIAL == 0 || ctx.layout.prefs.official_style >= 3 {
        return None;
    }
    let color = ctx.app.official_color(ctx.state.selected.as_deref()?)?;
    let style = ctx.layout.prefs.official_style;
    Some((color, style != 1, style != 2))
}

pub fn reveal_key(item: &str, index: usize) -> String {
    format!("{item}/a{index}")
}

/// What `revealed` holds for a message shown though `cover` (`cw` for
/// Content Warning, `shield` for Mass Mention Shield) hides it: each
/// cover has its own, so showing one leaves the others, Stream Proof's
/// too, in place.
pub fn cover_key(item: &str, cover: &str) -> String {
    format!("{item}/{cover}")
}

/// The line in place of `message`'s content on a card (a pin, a search's
/// result, a link's) while Content Warning or Mass Mention Shield covers it
/// in the chat. A click on the card goes to the message, where one shows it.
pub fn covered_on_card(ctx: crate::ctx::Ctx<'_>, message: &ChatMessage) -> Option<&'static str> {
    covered_line(
        &ctx.layout.prefs,
        message,
        |cover| {
            let revealed = &ctx.lanes.timeline.revealed;
            revealed.contains(&cover_key(&message.item, cover))
        },
        backcord_core::extras::content_warned,
    )
}

/// [`covered_on_card`], with the covers `shown` in the chat and the texts
/// `warned` of.
fn covered_line(
    prefs: &crate::layout::Prefs,
    message: &ChatMessage,
    shown: impl Fn(&str) -> bool,
    warned: impl Fn(&str) -> bool,
) -> Option<&'static str> {
    if !message.own && message.notice.is_none() && warned(&message.body) && !shown("cw") {
        return Some(backcord_iced_kit::i18n::tr("Hidden by Content Warning."));
    }
    (crate::mention_shield::covers(prefs, message) && !shown("shield"))
        .then(|| backcord_iced_kit::i18n::tr("Hidden by Mass Mention Shield."))
}

/// Row `index`'s message, beside its gutter.
pub fn message_content<'a>(
    ctx: crate::ctx::Ctx<'a>,
    index: usize,
    look: &'a RowLook,
) -> Element<'a, Message> {
    let Some(message) = ctx.row_message(index) else {
        return Space::new().into();
    };
    if message.blocked
        && !ctx
            .lanes
            .timeline
            .revealed
            .contains(&blocked_key(&message.item))
    {
        return blocked_row(ctx, look);
    }
    if ctx.stream_hidden
        && message.notice.is_none()
        && !ctx
            .lanes
            .timeline
            .revealed
            .contains(&crate::stream_proof::reveal_key(&message.item))
    {
        return veiled_row(
            ctx,
            index,
            message,
            look,
            "Hidden by Stream Proof. Click to show it.",
            crate::stream_proof::reveal_key(&message.item),
        );
    }
    // Content Warning: covered while it says one of the words chosen.
    if !message.own
        && message.notice.is_none()
        && backcord_core::extras::content_warned(&message.body)
        && !ctx
            .lanes
            .timeline
            .revealed
            .contains(&cover_key(&message.item, "cw"))
    {
        return veiled_row(
            ctx,
            index,
            message,
            look,
            "Hidden by Content Warning. Click to show it.",
            cover_key(&message.item, "cw"),
        );
    }
    // Collapse Repeated Messages: one faded line until clicked.
    if let Some(repeated) = crate::chat_extras::repeated_row(ctx, index, message, look) {
        return repeated;
    }
    // Mass Mention Shield: covered while it mentions many people.
    if crate::mention_shield::covers(&ctx.layout.prefs, message)
        && !ctx
            .lanes
            .timeline
            .revealed
            .contains(&cover_key(&message.item, "shield"))
    {
        return veiled_row(
            ctx,
            index,
            message,
            look,
            "Hidden by Mass Mention Shield. Click to show it.",
            cover_key(&message.item, "shield"),
        );
    }
    let theme = ctx.look.theme;
    // The Terminal theme's layout: Compact's, without avatars, each line
    // led as endcord's are.
    let terminal = crate::terminal::on(theme);
    let compact = ctx.layout.prefs.compact || terminal;
    let header = message.reply.is_some() || message.used.is_some();
    let mut content = column![].width(Length::Fill);
    // Compact puts the author before what follows, rather than over it.
    let mut lead = None;
    if let Some(reply) = &message.reply {
        content = content.push(if terminal {
            terminal_reply(ctx, look, reply)
        } else {
            reply_line(ctx, look, reply)
        });
    } else if let Some(used) = &message.used {
        content = content.push(used_line(ctx, index, &message.item, used));
    }
    if terminal && message.notice.is_none() {
        // endcord's: `[time] <name>` on a line of its own, the text set in
        // under it; the same author's next messages led by ` │  `.
        let mut above = std::mem::replace(&mut content, column![].width(Length::Fill));
        let mark = if look.first {
            above = above.push(
                container(terminal_author(ctx, index, message))
                    .height(LINE_HEIGHT)
                    .align_y(Alignment::Center),
            );
            crate::terminal::INDENT
        } else {
            crate::terminal::GROUPED
        };
        lead = Some((
            above,
            crate::terminal::words(mark, text_size(ctx), crate::terminal::STAMP).into(),
        ));
    } else if look.first && message.notice.is_none() {
        if compact {
            lead = Some((
                std::mem::replace(&mut content, column![].width(Length::Fill)),
                author_line(ctx, index, message, false),
            ));
        } else {
            content = content.push(
                container(author_line(ctx, index, message, true))
                    .padding(Padding::ZERO.bottom(AUTHOR_GAP)),
            );
        }
    }
    // What a forward carries goes behind a bar, as in Discord: what's over
    // it waits here meanwhile.
    let above_forward = if message.forwarded {
        content = content.push(
            row![
                ctx.look.glyph(Icon::Forward, 16, theme.muted),
                text(backcord_iced_kit::i18n::tr("Forwarded"))
                    .size(14)
                    .font(ITALIC)
                    .color(theme.muted)
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        );
        Some(std::mem::replace(
            &mut content,
            column![].width(Length::Fill),
        ))
    } else {
        None
    };
    // Message Logger's versions before each edit, oldest first.
    for (at, before) in message.history.iter().enumerate() {
        let after = message.history.get(at + 1).unwrap_or(&message.body);
        content = content.push(said_before(ctx, message, before, after));
    }
    let ink = if message.deleted {
        theme.danger_text
    } else if message.delivery != chat::Delivery::default() {
        theme.muted
    } else if message.notice.is_some() {
        theme.secondary
    } else if let Some((color, true, _)) = official_look(ctx, message) {
        crate::style::hex(color)
    } else {
        theme.text
    };
    let editing = ctx.composer.editing.as_deref() == Some(message.item.as_str());
    if message.sealed == chat::Sealed::Locked && !editing {
        content = content.push(
            row![
                ctx.look.glyph(Icon::Lock, 14, theme.muted),
                text(backcord_iced_kit::i18n::tr(
                    "Encrypted message. Set this chat's password to read it."
                ))
                .size(14)
                .font(ITALIC)
                .color(theme.muted)
                .width(Length::Fill)
                .wrapping(text::Wrapping::WordOrGlyph)
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        );
    }
    let edited = (message.edited
        && !message.deleted
        && message.notice.is_none()
        && !editing
        && !ctx.layout.prefs.no_edited.unwrap_or(false))
    .then(|| backcord_iced_kit::i18n::tr("(edited)"));
    // A notice's own time follows its words, as Discord's does.
    let mark: Option<After<'a>> = match edited {
        Some(words) => Some(After {
            words,
            size: 10.0,
            at: message.edited_at,
        }),
        None if message.notice.is_some() && message.timestamp != 0 => Some(After {
            words: &look.time,
            size: 12.0,
            at: message.timestamp,
        }),
        None => None,
    };
    if editing {
        content = content.push(crate::edit::inline_edit(ctx));
    } else if !look.body.is_blank() {
        let body = ctx.marked_view(
            &look.body,
            index,
            Look {
                size: text_size(ctx),
                line_height: LINE_HEIGHT,
                ink,
            },
            mark,
        );
        content = content.push(if ctx.layout.collapse_long {
            // Folded, the text's end is cut off, and the mark with it: it
            // goes beside Show more then.
            let cut_off = edited
                .filter(|_| look.body.ends_inline())
                .map(|words| (words, message.edited_at));
            folding(ctx, index, body, look.body.tables(), cut_off)
        } else {
            body
        });
    }
    // Hide Embed Links: the line that shows the links taken out.
    if !editing && let Some(links) = crate::chat_extras::hidden_links(ctx, message) {
        content = content.push(links);
    }
    if message.flags & LOADING != 0 {
        content = content.push(thinking(ctx, message));
    }
    if message.deleted {
        content = content.push(
            text(backcord_iced_kit::i18n::tr("(deleted)"))
                .size(10)
                .color(theme.danger_text),
        );
    } else if let Some(edited) = edited
        && (look.body.is_blank() || !look.body.ends_inline())
    {
        // After the text's last word otherwise.
        let mark = text(edited).size(10).color(theme.muted);
        content = content.push(dated(ctx, message.edited_at, mark));
    }
    // Encrypted Messages: a small lock under one its password opened.
    if message.sealed == chat::Sealed::Opened {
        content = content.push(
            row![
                ctx.look.glyph(Icon::Lock, 10, theme.muted),
                text(backcord_iced_kit::i18n::tr("encrypted"))
                    .size(10)
                    .color(theme.muted)
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        );
    }
    // Link Scams, in Settings › Security: a red line naming the domains.
    if !message.scam_links.is_empty() {
        content = content.push(scam_warning(ctx, &message.scam_links));
    }
    if !editing
        && let Some(translation) = crate::translate::under(ctx, &message.item, &message.body)
    {
        content = content.push(translation);
    }
    // Mermaid Diagrams, in Plugins: its code blocks drawn.
    if !editing {
        for diagram in crate::mermaid::under(ctx, message) {
            content = content.push(diagram);
        }
    }
    // Tone Indicators, Rich Magnet Links, Song Link, Pin Icon, Word Count.
    if !editing {
        for line in tc::under(ctx, message) {
            content = content.push(line);
        }
        // LaTeX Preview and JSON Tree.
        for line in crate::compose_extras::under(ctx, message) {
            content = content.push(line);
        }
        // Page Preview: a button under each link, or its page's card.
        for line in crate::web_extras::under(ctx, message) {
            content = content.push(line);
        }
    }
    // Hide Media: the message's media folded away, a line in their place.
    let media_hidden = ctx.layout.prefs.hide_media.unwrap_or(false)
        && ctx.layout.prefs.hidden_media.contains(&message.item)
        && (!message.attachments.is_empty() || !message.embeds.is_empty());
    if media_hidden {
        content = content.push(
            mouse_area(
                text(backcord_iced_kit::i18n::tr("Media hidden: click to show"))
                    .size(12)
                    .color(theme.muted),
            )
            .on_press(Message::Timeline(crate::timeline::Event::ToggleMedia(
                message.item.clone(),
            )))
            .interaction(iced::mouse::Interaction::Pointer)
            .by_keys(
                backcord_iced_kit::i18n::tr("Media hidden: click to show"),
                theme.text,
            ),
        );
    }
    let gallery = if media_hidden {
        Gallery {
            cells: Vec::new(),
            size: iced::Size::ZERO,
        }
    } else {
        Gallery::of(
            &message.attachments,
            Placement::Message,
            content_width_of(ctx, index),
        )
    };
    if !gallery.is_empty() {
        content = content.push(
            container(crate::message::attachments::gallery(
                ctx, index, message, &gallery,
            ))
            // Discord leaves 3px under a picture, measured against its next
            // message.
            .padding(Padding::ZERO.top(4).bottom(3)),
        );
    }
    if !media_hidden && let Some(stickers) = crate::message::attachments::stickers(ctx, message) {
        content = content.push(container(stickers).padding(Padding::ZERO.top(4)));
    }
    for (at, (index, attachment)) in files(message, Placement::Message)
        .enumerate()
        .filter(|_| !media_hidden)
    {
        // A voice message's recording is its first attachment.
        if at == 0
            && let Some(voice) = &message.voice
        {
            content = content.push(crate::playback::voice_card(ctx, message, voice));
            continue;
        }
        content = content.push(
            container(crate::message::attachments::covered_file(
                ctx, message, index, attachment,
            ))
            .padding(Padding::ZERO.top(4)),
        );
    }
    if let Some(poll) = &message.poll {
        content = content.push(crate::polls::view(
            ctx,
            message,
            poll,
            content_width_of(ctx, index),
        ));
    }
    if let Some(NoticeKind::PollClosed(closed)) = message.notice.as_ref().map(|notice| &notice.kind)
    {
        content = content.push(crate::polls::closed_view(ctx, message, closed, true));
    }
    if let Some(instance) = &message.activity {
        content = content.push(activity::activity_card(ctx, instance));
    }
    if let Some(invite) = &message.game_invite {
        content = content.push(game_invite::game_invite_card(ctx, invite));
    }
    if !message.sounds.is_empty() {
        content = content.push(sounds::chips(ctx, message));
    }
    // A card for each invite the text links to, while Discord can say
    // what they invite to.
    if ctx.state.discord_online || ctx.state.preview {
        for code in &look.body.invites {
            content = content.push(invite::invite_card(ctx, message, code));
        }
        for link in &look.body.events {
            content = content.push(event::event_card(ctx, link));
        }
        for id in &look.body.quests {
            content = content.push(quest::quest_card(ctx, id));
        }
        for code in &look.body.gifts {
            content = content.push(gift::gift_card(ctx, message, code));
        }
    }
    // A card for each Discord message the text links to, unless Settings'
    // Message Link Previews is off.
    if !ctx.state.hide_message_links {
        for link in &look.body.linked {
            if let Some(card) = linked::linked_card(ctx, link) {
                content = content.push(card);
            }
        }
    }
    if media_hidden {
        // Hide Media's line stands for the embeds too.
    } else if ctx.layout.prefs.link_previews.unwrap_or(true) {
        for (place, embed) in message.embeds.iter().enumerate() {
            // Hardening's Block embeds from unknown sites: a line that
            // shows it this once when clicked.
            if let Some(host) = crate::hardening::hidden_embed(message, place, embed) {
                let words = backcord_iced_kit::i18n::t(format!("Embed from {host} hidden"));
                content = content.push(
                    iced::widget::button(
                        text(words.clone())
                            .size(text_size(ctx))
                            .color(ctx.look.theme.muted),
                    )
                    .padding(0)
                    .on_press(Message::Hardening(crate::hardening::Global::ShowEmbed(
                        message.id.clone(),
                        place,
                    )))
                    .style(|_, _| iced::widget::button::Style::default())
                    .by_keys(words, ctx.look.theme.text),
                );
                continue;
            }
            if let Some(laid) = look.body.embeds.get(place) {
                content = content.push(crate::message::embed::embed(
                    ctx, index, message, place, embed, laid,
                ));
            }
        }
    } else if let Some(hidden) = embed::hidden_card(message) {
        // A bot's card can be the whole message: say it's there.
        content = content.push(
            text(hidden)
                .size(text_size(ctx))
                .color(ctx.look.theme.muted),
        );
    }
    for (place, card) in message.cards.iter().enumerate() {
        if let Some(bodies) = look.body.cards.get(place) {
            content = content.push(crate::components::app_card(
                ctx, index, message, card, bodies,
            ));
        }
    }
    if let Some(failed) = crate::components::bot_failed(ctx, message) {
        content = content.push(failed);
    }
    if let Some(above) = above_forward {
        if let Some(source) = message
            .forwarded_from
            .as_ref()
            .and_then(|from| forward_source(theme, from))
        {
            content = content.push(source);
        }
        let ink = iced::Color {
            a: 0.3,
            ..theme.text
        };
        content = above.push(
            container(
                row![
                    controls::bar(ink, FORWARD_BAR, Length::Fill)
                        .style(move |_| crate::style::rounded(ink, FORWARD_BAR / 2.0)),
                    container(content)
                        .width(Length::Fill)
                        .padding(Padding::ZERO.left(FORWARD_INSET - FORWARD_BAR)),
                ]
                .height(Length::Shrink),
            )
            .padding(Padding::ZERO.top(2)),
        );
    }
    if let Some(thread) = &message.thread {
        content = content.push(thread_chip(ctx, thread));
    }
    if !message.reactions.is_empty() && ctx.layout.prefs.reactions.unwrap_or(true) {
        let chips = crate::message::reaction_chips::reactions(ctx, index, message);
        content = content.push(if terminal {
            row![
                crate::terminal::words(
                    crate::terminal::REACTIONS,
                    text_size(ctx),
                    crate::terminal::STAMP
                ),
                chips
            ]
            .align_y(Alignment::Center)
            .into()
        } else {
            Element::from(container(chips).padding(Padding::ZERO.top(4)))
        });
    }
    if let Some(delivery) = delivery_line(ctx, message) {
        content = content.push(delivery);
    }
    if let Some(bump) = publish_bump(ctx, index, message) {
        content = content.push(bump);
    }
    if message.flags & EPHEMERAL != 0 {
        content = content.push(ephemeral_line(ctx, message));
    }
    // No avatars in Terminal: only a notice's icon.
    let gutter: Element<'a, Message> = if terminal && message.notice.is_none() {
        Space::new().width(0).into()
    } else {
        gutter(ctx, index, message, look, header && !compact)
    };
    let content: Element<'a, Message> = match lead {
        Some((above, author)) => column![
            above,
            row![
                container(author)
                    .height(LINE_HEIGHT)
                    .align_y(Alignment::Center),
                content
            ]
            .spacing(if terminal { 0 } else { 8 })
        ]
        .width(Length::Fill)
        .into(),
        None => content.into(),
    };
    // Chat Bubbles: a ground of the shape chosen behind the message, in the room the
    // row already has, so nothing moves.
    let end = if editing { 21.0 } else { END_PAD };
    let (content, between, end) = match crate::view_extras::bubble(ctx, message) {
        Some((ground, corners)) => {
            let side = crate::view_extras::BUBBLE_SIDE.min(end);
            (
                container(content)
                    .width(Length::Fill)
                    .padding(
                        Padding::ZERO
                            .left(crate::view_extras::BUBBLE_SIDE)
                            .right(side),
                    )
                    .style(move |_| crate::style::rounded(ground, corners))
                    .into(),
                16.0 - crate::view_extras::BUBBLE_SIDE,
                end - side,
            )
        }
        None => (content, 16.0, end),
    };
    let (between, left) = if terminal && message.notice.is_none() {
        (0.0, 4.0)
    } else {
        (between, (GUTTER - AVATAR) / 2.0)
    };
    let shown = container(row![gutter, content].spacing(between))
        .width(Length::Fill)
        .padding(Padding {
            top: CONTENT_PAD,
            bottom: CONTENT_PAD,
            left,
            right: end,
        });
    if !header || compact {
        return shown.into();
    }
    // The spine from the line above down to the avatar, over the
    // gutter's edge and the space after it.
    let spine = ctx.look.glyph(Icon::ReplySpine, SPINE, theme.reply_spine);
    stack![
        shown,
        placed(spine, (GUTTER - AVATAR) / 2.0 + 19.0, CONTENT_PAD + 11.0)
    ]
    .into()
}

/// A message from someone this account blocked, as Discord shows it
/// until asked: "Blocked user" by a blank face, and "Blocked message."
/// with Show it.
/// A message Stream Proof, Content Warning or Mass Mention Shield hides:
/// who wrote it, and Show it, which puts `key` in `revealed`.
fn veiled_row<'a>(
    ctx: crate::ctx::Ctx<'a>,
    index: usize,
    message: &'a ChatMessage,
    look: &'a RowLook,
    tip: &'static str,
    key: String,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let size = text_size(ctx);
    // Faint, as each of the blur's sixteen draws adds to the rest.
    let faint = |ink: iced::Color| iced::Color { a: 0.13, ..ink };
    let mut lines = column![].spacing(2).width(Length::Fill);
    if look.first {
        lines = lines.push(
            text(message.author.as_str())
                .size(size)
                .font(MEDIUM)
                .color(faint(theme.text))
                .wrapping(text::Wrapping::None),
        );
    }
    // Its words, as long as they run (a few lines at most), blurred.
    let words: String = message.body.chars().take(400).collect();
    if !words.trim().is_empty() {
        lines = lines.push(text(words).size(size).color(faint(theme.text)));
    }
    // Its pictures, files and cards as a box of their ground.
    if !message.attachments.is_empty() || !message.embeds.is_empty() || message.poll.is_some() {
        let ground = faint(theme.secondary);
        lines = lines.push(
            container(Space::new())
                .width(220)
                .height(120)
                .style(move |_| crate::style::rounded(ground, 8)),
        );
    }
    let veil = button(
        container(crate::stream_proof::blurred(
            container(lines).padding(Padding::from([2, 6])),
        ))
        .width(Length::Fill)
        .clip(true),
    )
    .padding(0)
    .width(Length::Fill)
    .on_press(Message::Timeline(crate::timeline::Event::Uncover(key)))
    .style(|_, _| button::Style::default())
    .by_keys(backcord_iced_kit::i18n::tr(tip), theme.text);
    let veil = iced::widget::tooltip(
        veil,
        controls::tip(theme, backcord_iced_kit::i18n::tr(tip)),
        iced::widget::tooltip::Position::Top,
    );
    let gutter = gutter(ctx, index, message, look, false);
    container(row![gutter, veil].spacing(16))
        .width(Length::Fill)
        .padding(Padding {
            top: CONTENT_PAD,
            bottom: CONTENT_PAD,
            left: (GUTTER - AVATAR) / 2.0,
            right: END_PAD,
        })
        .into()
}

fn blocked_row<'a>(ctx: crate::ctx::Ctx<'a>, look: &RowLook) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let mut content = column![].width(Length::Fill);
    let mut gutter =
        stack![
            Space::new()
                .width(AVATAR)
                .height(if look.first { AVATAR } else { 0.0 })
        ];
    if look.first {
        content = content.push(
            container(
                text(backcord_iced_kit::i18n::tr("Blocked user"))
                    .size(text_size(ctx))
                    .font(MEDIUM)
                    .color(theme.text)
                    .height(AUTHOR_LINE),
            )
            .padding(Padding::ZERO.bottom(AUTHOR_GAP)),
        );
        gutter = gutter.push(placed(
            ctx.avatar(None, "?", AVATAR, AVATAR / 2.0, 1.0),
            0.0,
            2.0,
        ));
    }
    content = content.push(
        row![
            text(backcord_iced_kit::i18n::tr("Blocked message."))
                .size(text_size(ctx))
                .font(ITALIC)
                .color(theme.text),
            button(text(backcord_iced_kit::i18n::tr("Show it")).size(text_size(ctx)))
                .padding(0)
                .on_press(Message::Timeline(crate::timeline::Event::ShowBlocked(
                    look.item.clone()
                )))
                .style(controls::ink_style(theme.link, theme.text))
                .by_keys(backcord_iced_kit::i18n::tr("Show it"), theme.text),
        ]
        .spacing(4)
        .height(LINE_HEIGHT)
        .align_y(Alignment::Center),
    );
    container(row![container(gutter).width(AVATAR), content].spacing(16))
        .width(Length::Fill)
        .padding(Padding {
            top: CONTENT_PAD,
            bottom: CONTENT_PAD,
            left: (GUTTER - AVATAR) / 2.0,
            right: END_PAD,
        })
        .into()
}

/// An app's answer still to come, as Discord's client words it: "{app} is
/// thinking…", and once it has waited too long, that it didn't respond.
fn thinking<'a>(ctx: crate::ctx::Ctx<'a>, message: &ChatMessage) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let timed_out = message.timestamp != 0
        && backcord_core::clock::now_ms() / 1000 >= message.timestamp + THINKING_SECS;
    if timed_out {
        text(backcord_iced_kit::i18n::tr(
            "The application did not respond",
        ))
        .size(text_size(ctx))
        .color(theme.danger_text)
        .into()
    } else {
        text(backcord_iced_kit::i18n::t(format!(
            "{} is thinking…",
            message.author
        )))
        .size(text_size(ctx))
        .font(ITALIC)
        .color(theme.muted)
        .into()
    }
}

/// The Terminal theme's author line: `[12:34] <name> `, the time in
/// endcord's grey and the brackets in its blue, the name as Compact's is
/// (its colour, menus and card).
fn terminal_author<'a>(
    ctx: crate::ctx::Ctx<'a>,
    index: usize,
    message: &'a ChatMessage,
) -> Element<'a, Message> {
    use crate::terminal::{BRACKET, STAMP, words};
    let size = text_size(ctx);
    let clock = sent_time(ctx, index, message)
        .split_whitespace()
        .find(|word| word.contains(':'))
        .unwrap_or_default();
    row![
        dated(
            ctx,
            message.timestamp,
            words(format!("[{clock}] "), size, STAMP)
        ),
        words("<", size, BRACKET),
        author_line(ctx, index, message, false),
        words(">", size, BRACKET),
    ]
    .align_y(Alignment::Center)
    .into()
}

/// The Terminal theme's reply quote: ` ╭──→ <name>: text` in endcord's
/// greys, on one line; a click jumps to it.
fn terminal_reply<'a>(
    ctx: crate::ctx::Ctx<'a>,
    look: &'a RowLook,
    reply: &'a chat::Reply,
) -> Element<'a, Message> {
    use crate::terminal::{BRACKET, REPLY, STAMP, words};
    let theme = ctx.look.theme;
    let size = text_size(ctx) - 1.0;
    let mut line = row![words(REPLY, size, STAMP)].align_y(Alignment::Center);
    if !reply.author.is_empty() {
        line = line
            .push(words("<", size, BRACKET))
            .push(words(
                reply.author.as_str(),
                size,
                crate::access::role(reply.color).map_or(theme.secondary, hex),
            ))
            .push(words(">: ", size, BRACKET));
    }
    line = line.push(
        container(ctx.inline_emoji_line(
            &[],
            &look.body.reply,
            &reply.emoji,
            Look {
                size,
                line_height: size * 1.3,
                ink: theme.muted,
            },
            REPLY_EMOJI,
            true,
        ))
        .width(Length::Fill)
        .clip(true),
    );
    match &reply.item {
        Some(item) => button(line)
            .padding(0)
            .width(Length::Fill)
            .on_press(Message::Link(
                format!("{}{item}", crate::links::JUMP_LINK),
                Point::ORIGIN,
            ))
            .style(|_, _| button::Style::default())
            .by_keys(replying_to(reply), theme.text),
        None => line.into(),
    }
}

/// What's left of a message: its author's avatar, a notice's icon, the
/// clock time of a grouped message under the pointer, and the spine
/// that leads a reply's line to its avatar.
fn gutter<'a>(
    ctx: crate::ctx::Ctx<'a>,
    index: usize,
    message: &'a ChatMessage,
    look: &RowLook,
    header: bool,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let compact = ctx.layout.prefs.compact;
    let mut layers = stack![Space::new().width(AVATAR).height(
        if look.first && message.notice.is_none() && !compact {
            if header { 64.0 } else { AVATAR }
        } else {
            0.0
        }
    )];
    if let Some(notice) = &message.notice {
        let (icon, ink) = match notice.kind {
            NoticeKind::Pinned(_) => (Icon::Pin, theme.muted),
            NoticeKind::Joined => (Icon::UserPlus, crate::style::good(theme)),
            NoticeKind::Added { .. } | NoticeKind::Followed => {
                (Icon::ArrowRight, crate::style::good(theme))
            }
            NoticeKind::Removed { .. } | NoticeKind::Left => (Icon::ArrowLeft, theme.danger),
            NoticeKind::ThreadStarted => (Icon::Thread, theme.muted),
            NoticeKind::Call => (Icon::Phone, crate::style::good(theme)),
            NoticeKind::MissedCall => (Icon::PhoneOff, theme.danger),
            NoticeKind::PollResult | NoticeKind::PollClosed(_) => (Icon::ChartBar, theme.muted),
            NoticeKind::Renamed | NoticeKind::IconChanged => (Icon::Pencil, theme.muted),
            NoticeKind::Boosted => (Icon::Gem, crate::style::seen(theme, crate::members::BOOST)),
            NoticeKind::Subscribed | NoticeKind::Upgraded => (
                Icon::StarFilled,
                crate::style::seen(theme, crate::members::BOOST),
            ),
            NoticeKind::DiscoveryRemoved => (Icon::X, theme.danger),
            NoticeKind::DiscoveryRelisted => (Icon::Check, crate::style::good(theme)),
            NoticeKind::DiscoveryWarning | NoticeKind::Raid => (Icon::TriangleAlert, theme.danger),
            NoticeKind::AutoMod
            | NoticeKind::Security
            | NoticeKind::Incident
            | NoticeKind::Report { .. }
            | NoticeKind::ReportClosed => (Icon::Shield, theme.muted),
            NoticeKind::InviteReminder | NoticeKind::JoinRequest => (Icon::UserPlus, theme.muted),
            NoticeKind::FriendAccepted => (Icon::UserPlus, crate::style::good(theme)),
            NoticeKind::StarterMissing => (Icon::Thread, theme.muted),
            NoticeKind::VoiceHangout => (Icon::Voice, crate::style::good(theme)),
            NoticeKind::FalseAlarm => (Icon::Check, theme.muted),
            NoticeKind::Stage => (Icon::Stage, theme.muted),
            NoticeKind::Speaker => (Icon::Mic, theme.muted),
            NoticeKind::RaisedHand => (Icon::Hand, theme.muted),
            NoticeKind::Purchased => (Icon::Shop, theme.muted),
            NoticeKind::Sticker => (Icon::Sticker, theme.muted),
            NoticeKind::Poll => (Icon::ChartBar, theme.muted),
        };
        layers = layers.push(placed(
            ctx.look.glyph(icon, 16, ink),
            12.0,
            (text_size(ctx) * 1.375 - 16.0) / 2.0 + 1.0,
        ));
    } else if look.first && !compact {
        let decoration = ctx
            .state
            .cosmetics
            .decoration(message.decoration.as_deref());
        let face = ctx.face(
            Face::new(message.avatar.as_deref(), &message.author, AVATAR)
                .decoration(decoration, true),
        );
        let face = mouse_area(face)
            .interaction(iced::mouse::Interaction::Pointer)
            .on_press(Message::Timeline(crate::timeline::Event::OpenAuthor(
                look.item.clone(),
            )));
        layers = layers.push(placed(
            person_menu(ctx, index, message, face),
            0.0,
            if header { 24.0 } else { 2.0 },
        ));
    } else if (compact && look.first)
        || ctx.pointed.message.as_deref() == Some(message.item.as_str())
    {
        // Right-aligned to the avatar's edge; in Compact, always on the
        // first of a group, as Discord's.
        let clock = sent_time(ctx, index, message)
            .split_whitespace()
            .find(|word| word.contains(':'))
            .unwrap_or_default();
        let clock = text(clock)
            .size(12)
            .font(MEDIUM)
            .color(theme.muted)
            .wrapping(text::Wrapping::None);
        layers = layers.push(placed(
            container(full_date(ctx, message, clock))
                .width(AVATAR)
                .align_x(Alignment::End),
            0.0,
            4.0,
        ));
    }
    container(layers).width(AVATAR).into()
}

/// What a right click on a message's author (their avatar or name) opens:
/// their menu, where the pointer is, rather than the message's.
fn person_menu<'a>(
    ctx: crate::ctx::Ctx<'a>,
    index: usize,
    message: &'a ChatMessage,
    on: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let sender = message.sender.as_str();
    if sender.is_empty() {
        return on.into();
    }
    let user = backcord_core::discord::sender_user(sender).unwrap_or(sender);
    // The press is in the list's space: the lane's corner, as the press
    // itself notes it, makes it the window's.
    RightPress::new(on, move |at| {
        let (lane, _) = ctx.lane_place(index);
        let origin = iced::Vector::new(lane.left, lane.top);
        Message::PersonMenu(user.to_owned(), at + origin)
    })
    .into()
}

/// The quote a reply leads with: its author's avatar and "@name" in
/// their colour, its text on one line; a click jumps to it.
fn reply_line<'a>(
    ctx: crate::ctx::Ctx<'a>,
    look: &'a RowLook,
    reply: &'a chat::Reply,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let mut line = row![].spacing(6).align_y(Alignment::Center);
    if !reply.author.is_empty() {
        line = line
            .push(ctx.face(Face::new(
                reply.avatar.as_deref(),
                &reply.author,
                HEADER_AVATAR,
            )))
            .push(
                text(format!("@{}", reply.author))
                    .size(14)
                    .color(crate::access::role(reply.color).map_or(theme.secondary, hex))
                    .wrapping(text::Wrapping::None),
            );
        // Reply Timestamp: when the message it answers was sent.
        if ctx.layout.prefs.reply_timestamp.unwrap_or(true)
            && let Some(sent) = reply.item.as_deref().and_then(tc::sent_of)
        {
            let now = backcord_core::clock::now_ms() / 1000;
            let when = text(backcord_iced_kit::i18n::t(backcord_core::clock::sent(
                sent,
                now,
                ctx.layout.prefs.twelve_hour_clock,
                false,
            )))
            .size(11)
            .color(theme.muted)
            .wrapping(text::Wrapping::None);
            line = line.push(dated(ctx, sent, when));
        }
        // The tag the author wears, a little smaller than a message's.
        if let Some(tag) = ctx.state.cosmetics.tag(reply.tag.as_ref()) {
            let size = 12.0 * 0.9;
            line = line.push(crate::tag_card::opens(
                ctx.tag_chip(
                    &tag.text,
                    tag.badge.as_deref(),
                    Chip {
                        size,
                        font: SEMIBOLD,
                        height: size * 1.3333,
                        pad: 4.0,
                        radius: 4.0,
                        fill: CHIP,
                        ink: theme.text,
                    },
                    1.0,
                ),
                tag,
                theme.accent,
            ));
        }
    }
    line = line.push(
        container(ctx.inline_emoji_line(
            &[],
            &look.body.reply,
            &reply.emoji,
            Look {
                size: 14.0,
                line_height: 18.0,
                ink: theme.text,
            },
            REPLY_EMOJI,
            true,
        ))
        .width(Length::Fill)
        .clip(true),
    );
    // A long name stops at the row's end, in a narrow thread too.
    let line = container(line)
        .height(HEADER_LINE)
        .align_y(Alignment::Center)
        .clip(true);
    match &reply.item {
        Some(item) => button(line)
            .padding(0)
            .width(Length::Fill)
            .on_press(Message::Timeline(crate::timeline::Event::JumpQuoted(
                look.item.clone(),
                item.clone(),
            )))
            .style(|_, _| button::Style::default())
            .by_keys(replying_to(reply), theme.text),
        None => line.into(),
    }
}

/// What a reply's line, which goes to what it answers, is called to the keys.
fn replying_to(reply: &chat::Reply) -> String {
    format!(
        "{}{}",
        backcord_iced_kit::i18n::tr("Replying to "),
        reply.author
    )
}

/// What a message said before an edit, for Message Logger, and with Changed
/// Words, in Plugins, what the edit made of it, `after`. Its spoilers
/// stay covered, as the message's own do, until a click shows those of all
/// its versions.
fn said_before<'a>(
    ctx: crate::ctx::Ctx<'a>,
    message: &'a ChatMessage,
    before: &'a str,
    after: &str,
) -> Element<'a, Message> {
    let key = cover_key(&message.item, "history");
    let shown =
        !message.spoilers || ctx.spoilers_shown() || ctx.lanes.timeline.revealed.contains(&key);
    let words = if shown {
        std::borrow::Cow::Borrowed(before)
    } else {
        std::borrow::Cow::Owned(backcord_core::spoiler::hide(before))
    };
    let covers = *words != *before;
    if !covers && crate::message_changes::marks(&ctx.layout.prefs) {
        let hand = crate::message_changes::Hand {
            size: 14.0,
            font: Some(ITALIC),
            ink: ctx.look.theme.muted,
        };
        // A spoiler the edit put in stays covered too.
        let after = if shown {
            std::borrow::Cow::Borrowed(after)
        } else {
            std::borrow::Cow::Owned(backcord_core::spoiler::hide(after))
        };
        return crate::message_changes::version(ctx.look.theme, before, &after, hand);
    }
    let line = text(words)
        .size(14)
        .font(ITALIC)
        .color(ctx.look.theme.muted)
        // A long link breaks in the row rather than run out of it.
        .wrapping(text::Wrapping::WordOrGlyph);
    if covers {
        mouse_area(line)
            .interaction(iced::mouse::Interaction::Pointer)
            .on_press(Message::Timeline(crate::timeline::Event::Uncover(key)))
            .by_keys(backcord_iced_kit::i18n::tr("Spoiler"), ctx.look.theme.text)
    } else {
        line.into()
    }
}

/// An app's answer's line: "Ann used /ping". The person opens their card;
/// a slash command, where one may write, opens what it was used with, and
/// Use Command, which writes it in the composer for its list to find.
fn used_line<'a>(
    ctx: crate::ctx::Ctx<'a>,
    index: usize,
    item: &str,
    used: &'a chat::UsedCommand,
) -> Element<'a, Message> {
    use crate::timeline::Event;
    let theme = ctx.look.theme;
    // One line, cut at the row's end: two would each lose half their height.
    let user = text(used.user.as_str())
        .size(14)
        .font(MEDIUM)
        .wrapping(text::Wrapping::None)
        .color(crate::access::role(used.color).map_or(theme.secondary, hex));
    let user: Element<'a, Message> = if used.sender.is_empty() {
        user.into()
    } else {
        let sender = &used.sender;
        let id = backcord_core::discord::sender_user(sender).unwrap_or(sender);
        mouse_area(user)
            .interaction(iced::mouse::Interaction::Pointer)
            .on_press(Message::Timeline(Event::OpenPerson(id.to_owned())))
            .by_keys_as(used.user.as_str(), Role::Link, theme.text, true)
    };
    let command = text(used.name.as_str())
        .size(14)
        .font(MEDIUM)
        .wrapping(text::Wrapping::None);
    let command: Element<'a, Message> = match used.slash.as_deref() {
        // Written in the channel's composer, so not from the thread beside.
        Some(slash)
            if !slash.is_empty()
                && index < crate::timeline::ASIDE
                && crate::composer::composer_look(ctx).enabled =>
        {
            button(command)
                .padding(0)
                .on_press(Message::Timeline(Event::UsedCommand {
                    item: item.to_owned(),
                    name: used.name.clone(),
                    slash: slash.to_owned(),
                }))
                .style(controls::ink_style(theme.link, theme.text))
                .by_keys(used.name.as_str(), theme.text)
        }
        _ => command.color(theme.link).into(),
    };
    let mut line = row![
        ctx.face(Face::new(used.avatar.as_deref(), &used.user, HEADER_AVATAR)),
        user,
        text(backcord_iced_kit::i18n::tr("used"))
            .size(14)
            .color(theme.muted)
            .wrapping(text::Wrapping::None),
        command,
    ]
    .spacing(4)
    .align_y(Alignment::Center);
    if let Some(target) = used.target.as_deref().filter(|target| !target.is_empty()) {
        line = line.push(
            text(backcord_iced_kit::i18n::t(format!("on @{target}")))
                .size(14)
                .color(theme.muted)
                .wrapping(text::Wrapping::None),
        );
    }
    container(line)
        .height(HEADER_LINE)
        .align_y(Alignment::Center)
        .clip(true)
        .into()
}

/// Messages' text size, as Messages' settings chose it.
pub fn text_size(ctx: crate::ctx::Ctx<'_>) -> f32 {
    crate::settings::message_size(ctx.layout.prefs.text_size)
}

/// When the message at `index` was sent, on the clock Messages'
/// settings chose.
fn sent_time<'a>(ctx: crate::ctx::Ctx<'a>, index: usize, message: &'a ChatMessage) -> &'a str {
    ctx.row_look(index)
        .map_or(message.time.as_str(), |look| &*look.time)
}

/// A name's letters in a role's gradient, from its colour through its
/// second (and a holographic role's third), as Discord draws such a name.
pub(crate) fn gradient_letters(
    name: &str,
    first: u32,
    (second, third): (u32, Option<u32>),
) -> Vec<(String, u32)> {
    let stops: Vec<u32> = [first, second].into_iter().chain(third).collect();
    let count = name.chars().count();
    name.chars()
        .enumerate()
        .map(|(at, letter)| {
            let along = if count > 1 {
                at as f32 / (count - 1) as f32
            } else {
                0.0
            } * (stops.len() - 1) as f32;
            let low = (along.floor() as usize).min(stops.len() - 2);
            let share = along - low as f32;
            let channel = |shift: u32| {
                let (a, b) = (
                    ((stops[low] >> shift) & 255) as f32,
                    ((stops[low + 1] >> shift) & 255) as f32,
                );
                ((a + (b - a) * share).round() as u32) << shift
            };
            (letter.to_string(), channel(16) | channel(8) | channel(0))
        })
        .collect()
}

/// Words after a name, on one line cut off where the row's room ends:
/// wrapped, their second line would lie over the message.
fn beside_name<'a>(words: &'a str, size: f32, ink: iced::Color) -> Element<'a, Message> {
    container(
        text(words)
            .size(size)
            .color(ink)
            .wrapping(text::Wrapping::None),
    )
    .clip(true)
    .into()
}

/// A message's author line: the name in its style's font (only the font, in
/// a server) and role colour, the server tag chip, APP for a bot, the time.
fn author_line<'a>(
    ctx: crate::ctx::Ctx<'a>,
    index: usize,
    message: &'a ChatMessage,
    timed: bool,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let cosmetics = ctx.state.cosmetics;
    // Bridge Names: a relayed message's author apart from its bridge, whose
    // badge stands in APP's place.
    let bridged = message
        .bot
        .then(crate::text_extras::config)
        .filter(|config| config.bridge)
        .and_then(|config| crate::text_extras::bridged(&config.origins, &message.author));
    let author = bridged
        .as_ref()
        .map_or(message.author.as_str(), |(author, _)| author);
    let style = looks::name_look(
        cosmetics.style(message.style.as_deref()),
        author,
        ctx.in_server,
        theme.dark,
    );
    // Custom User Colors: a colour of your own for them, before any other.
    let own_color = crate::user_colors::of(&ctx.layout.prefs, &message.sender);
    // Local Roles: the account's own name in its roles' colours and icon.
    let local = message
        .own
        .then(|| crate::channel_extras::own_name(ctx))
        .flatten();
    let (gradient, role_color) = match local.as_ref().and_then(|(colour, _)| *colour) {
        Some((first, second)) => (second.map(|second| (second, None)), Some(first)),
        None => (message.gradient, message.color),
    };
    // Accessibility's Role colours: in the name, on a dot before it, or
    // nowhere.
    let role_dot = crate::access::role_dot(role_color);
    let (gradient, role_color) = (
        crate::access::role_gradient(gradient),
        crate::access::role(role_color),
    );
    // IRC Colors: a colour of their own for those without a role's.
    let irc = backcord_core::tweaks::Tweak::IrcColors.on() && !message.bot;
    let color = own_color
        .or(role_color)
        .or_else(|| irc.then(|| backcord_core::tweaks::irc_color(&message.sender, theme.dark)))
        .map_or(theme.channel_white, hex);
    // Out of a server a whole style shows; its first colour stands in
    // for the effect in a timeline row.
    let color = match &style {
        Some(style) if !ctx.in_server && own_color.is_none() => {
            style.colors.first().map_or(color, |rgb| hex(*rgb))
        }
        _ => color,
    };
    let font = style_font(style.as_ref().and_then(crate::looks::NameLook::font), 500);
    let shown = shown_name(
        author,
        style.as_ref().and_then(crate::looks::NameLook::font),
    )
    .into_owned();
    // A gradient or holographic role draws the name in its colours.
    let spans = match (gradient, role_color) {
        (Some(rest), Some(first)) if ctx.in_server && own_color.is_none() => {
            gradient_letters(&shown, first, rest)
                .into_iter()
                .map(|(letter, rgb)| span(letter).font(font).color(hex(rgb)))
                .collect()
        }
        _ => vec![span(shown).font(font)],
    };
    let name = Piece::new(spans, index, 0, Message::Link, Message::Select)
        .item(Some(ctx.row_item(index)))
        .size(text_size(ctx), AUTHOR_LINE)
        .color(color)
        .starts(false)
        .selection(
            ctx.selected(index, 0),
            ctx.lanes.timeline.selecting,
            theme.selection,
        );
    // Over its message a long name ends in "…", so the time and the marks
    // after it stay in the row.
    let name = if timed { name.elided() } else { name };
    let name = mouse_area(name)
        .interaction(iced::mouse::Interaction::Pointer)
        .on_press(Message::Timeline(crate::timeline::Event::OpenAuthor(
            ctx.row_item(index),
        )));
    // Underlined under the pointer, as a link is; drawn, with no message.
    let name: Element<'a, Message> = if message.sender.is_empty() {
        name.into()
    } else {
        let under = column![
            // Under the name's letters, and within the line at any size.
            Space::new()
                .height(((AUTHOR_LINE + text_size(ctx)) / 2.0 + 1.0).min(AUTHOR_LINE - 1.0)),
            controls::bar(color, Length::Fill, 1),
        ];
        // The avatar opens the same card, so the keys come to the name alone.
        let name = name.by_keys_as(author, Role::Link, theme.text, true);
        crate::widgets::Hover::new(name, under).into()
    };
    let mut line = row![]
        .push(role_dot)
        .push(person_menu(ctx, index, message, name))
        .spacing(8)
        .align_y(Alignment::Center);
    if let Some((_, Some(icon))) = local {
        line = line.push(text(icon).size(text_size(ctx)));
    }
    // Show Me Your Name's other names, Show Roles in Chat's role and Staff
    // Tags' mark, as worked out with the row.
    let tags = ctx.row_look(index).and_then(|look| look.author.as_deref());
    if let Some(tags) = tags {
        if let Some(names) = &tags.names {
            line = line.push(beside_name(names, text_size(ctx), theme.muted));
        }
        if let Some(bond) = tags.bond {
            line = line.push(crate::name_tags::bond_mark(ctx.look, bond, 14.0));
        }
        if let Some(staff) = tags.staff {
            line = line.push(crate::name_tags::staff_mark(ctx.look, staff, 14.0, 1.0));
        }
        if let Some(flag) = &tags.flag {
            line = line.push(crate::name_tags::flag_chip(
                ctx.look,
                flag,
                text_size(ctx) * 0.75,
            ));
        }
        if let Some(days) = tags.new_days {
            line = line.push(crate::name_tags::new_mark(ctx.look, days, 14.0));
        }
        if let Some(friend) = &tags.lookalike {
            line = line.push(crate::impersonation::mark(ctx.look, friend, 14.0));
        }
        // User Messages Pronouns and Message Listening Cover.
        if let Some(pronouns) = &tags.pronouns {
            line = line.push(beside_name(pronouns, text_size(ctx) * 0.8, theme.muted));
        }
        if let Some((cover, song)) = &tags.cover {
            line = line.push(crate::people_plus::cover(ctx, cover, song, 16.0));
        }
        // Show Badges in Chat's badges and Dead Members' mark.
        for (hash, name) in &tags.badges {
            if let Some(badge) = crate::server_plugins::badge_mark(ctx, hash, name, 16.0) {
                line = line.push(badge);
            }
        }
        if tags.left {
            line = line.push(crate::server_plugins::left_mark(
                ctx.look,
                text_size(ctx) * 0.7,
            ));
        }
        if let Some((role, color)) = &tags.role {
            line = line.push(crate::name_tags::role_chip(
                ctx.look,
                role,
                *color,
                text_size(ctx) * 0.75,
            ));
        }
    }
    // Timezones: the author's own time when they wrote it.
    if let Some(offset) = crate::user_colors::offset_of(&ctx.layout.prefs, &message.sender)
        && message.timestamp != 0
    {
        let local = crate::user_colors::local_time(
            message.timestamp,
            offset,
            ctx.layout.prefs.twelve_hour_clock,
        );
        line = line.push(
            iced::widget::tooltip(
                text(format!("🕒 {local}"))
                    .size(text_size(ctx) * 0.8)
                    .color(theme.muted),
                controls::tip(theme, backcord_iced_kit::i18n::tr("Their local time")),
                iced::widget::tooltip::Position::Top,
            )
            .gap(6),
        );
    }
    if let Some(tag) = cosmetics.tag(message.tag.as_ref()) {
        let size = text_size(ctx) * 0.72;
        let chip = ctx.tag_chip(
            &tag.text,
            tag.badge.as_deref(),
            Chip {
                size,
                font: SEMIBOLD,
                height: size * 1.3333,
                pad: 4.0,
                radius: 4.0,
                fill: CHIP,
                ink: theme.text,
            },
            1.0,
        );
        line = line.push(crate::tag_card::opens(chip, tag, ctx.look.theme.text));
    }
    // OP gives way to the APP tag, as in Discord's client.
    if let Some(platforms) = ctx.platforms(&message.sender, 14, 1.0) {
        line = line.push(platforms);
    }
    if let Some((_, badge)) = bridged {
        line = line.push(crate::writing_extras::origin_tag(badge));
    } else if message.bot {
        line = line.push(if message.verified_bot {
            ctx.verified_tag()
        } else {
            ctx.bot_tag(1.0)
        });
    } else if ctx
        .post_author
        .is_some_and(|author| author == message.sender)
    {
        line = line.push(ctx.blurple_tag("OP", 1.0));
    }
    if !timed {
        return line.height(AUTHOR_LINE).into();
    }
    let time = Piece::new(
        vec![span(sent_time(ctx, index, message))],
        index,
        1,
        Message::Link,
        Message::Select,
    )
    .item(Some(ctx.row_item(index)))
    .size(text_size(ctx) - 4.0, 16.0)
    // Discord's dark theme draws the time in its channel list's grey.
    .color(theme.muted)
    .selection(
        ctx.selected(index, 1),
        ctx.lanes.timeline.selecting,
        theme.selection,
    );
    line.push(full_date(ctx, message, time))
        .height(AUTHOR_LINE)
        .into()
}

/// `time` with the day and time the message was sent in full over it
/// while the pointer is on it, as Discord's client shows them.
fn full_date<'a>(
    ctx: crate::ctx::Ctx<'a>,
    message: &ChatMessage,
    time: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    dated(ctx, message.timestamp, time)
}

/// `shown` with the time `seconds` in full over it while the pointer is
/// on it; as it is when that time isn't known.
fn dated<'a>(
    ctx: crate::ctx::Ctx<'a>,
    seconds: u64,
    shown: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    if seconds == 0 {
        return shown.into();
    }
    iced::widget::tooltip(
        shown,
        controls::tip(ctx.look.theme, crate::markdown::full_time(seconds)),
        iced::widget::tooltip::Position::Top,
    )
    .into()
}

/// A body that folds, when long messages fold: once it's a few lines past
/// twelve, so Show more never uncovers only a line or two, it's cut to
/// twelve with Show more under it, and `edited`, the mark cut off with the
/// text's end and when that edit was. A table, one of the `tables` among its
/// parts, is cut after a whole row.
fn folding<'a>(
    ctx: crate::ctx::Ctx<'a>,
    index: usize,
    body: Element<'a, Message>,
    tables: Vec<usize>,
    edited: Option<(&'a str, u64)>,
) -> Element<'a, Message> {
    let item = ctx.row_item(index);
    let whole = ctx.lanes.timeline.revealed.contains(&fold_key(&item));
    let theme = ctx.look.theme;
    let more = show_more(ctx, whole, crate::timeline::Event::Unfold(item));
    let mut under = row![more].spacing(6).align_y(Alignment::Center);
    if let Some((edited, at)) = edited.filter(|_| !whole) {
        let mark = text(edited).size(10).color(theme.muted);
        under = under.push(dated(ctx, at, mark));
    }
    Fold::new(body, under, !whole, FOLD).tables(tables).into()
}

/// Show more under what's folded, or Show less under what shows `whole`.
pub fn show_more<'a>(
    ctx: crate::ctx::Ctx<'a>,
    whole: bool,
    pressed: crate::timeline::Event,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let words = if whole {
        backcord_iced_kit::i18n::tr("Show less")
    } else {
        backcord_iced_kit::i18n::tr("Show more")
    };
    button(text(words).size(text_size(ctx) * 0.875).font(SEMIBOLD))
        .padding(0)
        .on_press(Message::Timeline(pressed))
        .style(controls::ink_style(theme.link, theme.text))
        .by_keys(words, theme.text)
}

/// The thread a message started: its name, how many messages it has and
/// whether it's archived, and a click that opens it beside the channel.
fn thread_chip<'a>(ctx: crate::ctx::Ctx<'a>, thread: &'a chat::ThreadLink) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let count = match thread.messages {
        None => None,
        Some(0) => Some(backcord_iced_kit::i18n::tr("No messages yet").to_owned()),
        Some(1) => Some(backcord_iced_kit::i18n::tr("1 message").to_owned()),
        Some(count) => Some(backcord_iced_kit::i18n::t(format!("{count} messages"))),
    };
    let detail = match (count, thread.archived) {
        (Some(count), true) => backcord_iced_kit::i18n::t(format!("{count}, archived")),
        (Some(count), false) => count,
        (None, true) => backcord_iced_kit::i18n::tr("Archived").into(),
        (None, false) => String::new(),
    };
    // The name as long as it is, the count after it, the chevron at
    // the end.
    let mut words = row![
        crate::elide::elide(thread.name.as_str())
            .size(text_size(ctx))
            .font(BOLD)
            .color(theme.text),
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    if !detail.is_empty() {
        words = words.push(text(detail).size(14).color(theme.link));
    }
    let face = row![
        ctx.look.glyph(Icon::Thread, 18, theme.muted),
        container(words).width(Length::Fill),
        ctx.look.glyph(Icon::ChevronRight, 16, theme.muted),
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    let (rest, lit, edge) = (
        crate::look_extras::glass_card(theme, theme.sidebar),
        theme.hover,
        theme.edge,
    );
    let chip = button(face)
        .padding([8, 12])
        .on_press(Message::Thread(crate::thread::Event::Open(
            thread.room.clone(),
        )))
        .style(controls::outlined_lit_style(rest, lit, edge, edge, 8.0))
        .by_keys(thread.name.as_str(), theme.text);
    container(container(chip).max_width(EMBED_WIDTH))
        .padding(Padding::ZERO.top(4))
        .into()
}

/// What a message of one's own says while its files go, in Discord's
/// words: "Processing (2/5)..." while Discord is asked where they go, then
/// "Uploading 3 Files"; "Sending..." before either is known.
pub fn upload_words(message: &ChatMessage) -> String {
    use backcord_iced_kit::i18n::{t, tr};
    match message.upload {
        Some(chat::UploadStage::Processing { prepared, total }) if total > 1 => {
            t(format!("Processing ({prepared}/{total})..."))
        }
        Some(chat::UploadStage::Processing { .. }) => tr("Processing...").to_owned(),
        Some(chat::UploadStage::Uploading { .. }) => match message.attachments.len() {
            1 => tr("Uploading 1 File").to_owned(),
            files => t(format!("Uploading {files} Files")),
        },
        None => tr("Sending...").to_owned(),
    }
}

/// How a message of one's own is going, under it: "Sending..." with Cancel
/// while its files go, "Not sent yet" while the connection is down, or "Not
/// sent" with Retry, and Edit for a text that can go back in the composer.
fn delivery_line<'a>(
    ctx: crate::ctx::Ctx<'a>,
    message: &ChatMessage,
) -> Option<Element<'a, Message>> {
    use crate::composer::Event;
    let theme = ctx.look.theme;
    // Queued, how long until it goes, which counts by itself.
    let mut left = None;
    let (words, retry, cancel) = match message.delivery {
        chat::Delivery::Sent => return None,
        chat::Delivery::Behind => (
            backcord_iced_kit::i18n::tr("Goes after the message before it.").to_owned(),
            false,
            true,
        ),
        chat::Delivery::Sending if message.attachments.is_empty() => return None,
        chat::Delivery::Sending => (upload_words(message), false, true),
        chat::Delivery::Queued(until) => {
            let words = backcord_iced_kit::i18n::tr(
                "Queued. Discord asked to wait; it goes by itself in {}.",
            );
            let (before, after) = words.split_once("{}").unwrap_or((words, ""));
            left = Some((until, after.to_owned()));
            (before.trim_end().to_owned(), false, true)
        }
        chat::Delivery::Waiting => (
            backcord_iced_kit::i18n::tr(
                "Not sent yet. BACKCORD sends it when the connection returns.",
            )
            .to_owned(),
            false,
            true,
        ),
        // An app's command, whose row says why.
        chat::Delivery::Failed if message.item.starts_with("c:") => (
            backcord_iced_kit::i18n::tr("Not sent.").to_owned(),
            true,
            true,
        ),
        chat::Delivery::Failed => match message.refused.as_deref() {
            // Nobody knows that it wasn't sent.
            Some(why) if chat::may_have_gone(why) => (backcord_iced_kit::i18n::t(why), true, true),
            Some(why) => (
                format!(
                    "{} {}",
                    backcord_iced_kit::i18n::tr("Not sent."),
                    backcord_iced_kit::i18n::t(why)
                ),
                true,
                true,
            ),
            None => (
                backcord_iced_kit::i18n::tr("Not sent. The server refused this message.")
                    .to_owned(),
                true,
                true,
            ),
        },
    };
    let failed = message.delivery == chat::Delivery::Failed;
    let mut line = row![text(words).size(14).color(if failed {
        theme.danger_text
    } else {
        theme.muted
    })]
    .spacing(4)
    .align_y(Alignment::Center);
    if let Some((until, after)) = left {
        let counts = crate::composer::counting(until, String::new(), after).leading();
        line = line.push(counts.color(theme.muted));
    }
    if let Some(chat::UploadStage::Uploading { percent }) = message
        .upload
        .filter(|_| message.delivery == chat::Delivery::Sending)
    {
        line = line
            .push(upload_bar::upload_bar(percent, theme.accent, theme.line))
            .push(text(format!("{percent}%")).size(14).color(theme.muted));
        // Upload Details: how fast, and how long is left.
        if let Some(detail) = crate::image_extras::upload_detail(&ctx.layout.prefs, message) {
            line = line.push(text(detail).size(14).color(theme.muted));
        }
    }
    let item = &message.item;
    // An app's command isn't kept: its row goes on saying Retry and Cancel.
    let (again, drop) = if failed && !item.starts_with("c:") {
        ("Send again", "Delete")
    } else {
        ("Retry", "Cancel")
    };
    if retry {
        line = line.push(
            controls::action(
                theme,
                backcord_iced_kit::i18n::tr(again),
                controls::Kind::Ghost,
                Some(Message::Write(Event::Retry(item.clone()))),
            )
            .small(),
        );
    }
    let editable = ctx
        .state
        .unsent
        .iter()
        .any(|unsent| unsent.editable && unsent.item == *item);
    if editable {
        line = line.push(
            controls::action(
                theme,
                backcord_iced_kit::i18n::tr("Edit"),
                controls::Kind::Ghost,
                Some(Message::Write(Event::TakeBack(item.clone()))),
            )
            .small(),
        );
    }
    if cancel {
        line = line.push(
            controls::action(
                theme,
                backcord_iced_kit::i18n::tr(drop),
                controls::Kind::Ghost,
                Some(Message::Write(Event::CancelSend(item.clone()))),
            )
            .small(),
        );
    }
    // The buttons on a line of their own where the reason fills the row.
    Some(line.wrap().into())
}

/// Under an announcement of one's own just written, the newest in its
/// channel and not yet published, Discord's "Share with your followers!"
/// with Publish, which asks as the menu's does, and Don't show again.
fn publish_bump<'a>(
    ctx: crate::ctx::Ctx<'a>,
    index: usize,
    message: &ChatMessage,
) -> Option<Element<'a, Message>> {
    use crate::timeline::Event;
    let newest = ctx
        .state
        .messages
        .last()
        .is_some_and(|last| last.item == message.item);
    if index >= crate::timeline::ASIDE
        || !newest
        || !message.own
        || !message.can_publish
        || message.delivery != chat::Delivery::Sent
        || ctx.layout.publish_bump_hidden
    {
        return None;
    }
    let theme = ctx.look.theme;
    let hide = button(text(backcord_iced_kit::i18n::tr("Don't show again")).size(14))
        .padding(0)
        .on_press(Message::Timeline(Event::PublishBump(None)))
        .style(controls::ink_style(theme.link, theme.text))
        .by_keys(backcord_iced_kit::i18n::tr("Don't show again"), theme.text);
    Some(
        row![
            ctx.look.glyph(Icon::Announcement, 16, theme.muted),
            text(backcord_iced_kit::i18n::tr("Share with your followers!"))
                .size(14)
                .color(theme.muted),
            controls::action(
                theme,
                backcord_iced_kit::i18n::tr("Publish"),
                controls::Kind::Primary,
                Some(Message::Timeline(Event::PublishBump(Some(
                    message.item.clone()
                )))),
            )
            .small(),
            hide,
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into(),
    )
}

/// As Discord's client marks an answer only this account sees.
fn ephemeral_line<'a>(ctx: crate::ctx::Ctx<'a>, message: &ChatMessage) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let preview = ctx.state.preview;
    let dismiss = button(text(backcord_iced_kit::i18n::tr("Dismiss message")).size(12))
        .padding(0)
        .on_press_maybe(
            (!preview)
                .then(|| Message::Write(crate::composer::Event::Dismiss(message.item.clone()))),
        )
        .style(controls::ink_style(
            if preview { theme.muted } else { theme.link },
            theme.text,
        ))
        .by_keys_as(
            backcord_iced_kit::i18n::tr("Dismiss message"),
            Role::Button,
            theme.text,
            !preview,
        );
    row![
        ctx.look.glyph(Icon::Eye, 16, theme.muted),
        text(backcord_iced_kit::i18n::tr("Only you can see this ·"))
            .size(12)
            .color(theme.muted),
        dismiss,
    ]
    .spacing(4)
    .align_y(Alignment::Center)
    .into()
}

/// The room row `row`'s content has across: its timeline's width but
/// the gutter and the room kept for its actions, and a forward's bar.
pub fn content_width_of(ctx: crate::ctx::Ctx<'_>, row: usize) -> f32 {
    let (lane, _) = ctx.lane_place(row);
    let inset = if ctx
        .row_message(row)
        .is_some_and(|message| message.forwarded)
    {
        FORWARD_INSET
    } else {
        0.0
    };
    (lane.width - GUTTER - END_PAD - inset).max(0.0)
}

/// What a forward's foot says of its original: where it is, who wrote it
/// and when, as far as known; empty with none of them.
fn forward_words(from: &chat::ForwardedFrom) -> String {
    let author = from
        .author
        .as_ref()
        .map(|author| backcord_iced_kit::i18n::tr("from {name}").replace("{name}", author));
    [
        from.place.clone(),
        author,
        (!from.time.is_empty()).then(|| from.time.clone()),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ")
}

/// A forward's foot: its original's place, author and time, which a click
/// goes to where this account knows its channel.
fn forward_source<'a>(
    theme: &crate::theme::Theme,
    from: &'a chat::ForwardedFrom,
) -> Option<Element<'a, Message>> {
    let words = forward_words(from);
    if words.is_empty() {
        return None;
    }
    let label = words.clone();
    let words = text(words)
        .size(12)
        .font(MEDIUM)
        .wrapping(text::Wrapping::WordOrGlyph);
    let shown: Element<'a, Message> = match &from.link {
        Some(link) => button(words)
            .padding(0)
            .on_press(Message::Link(link.clone(), Point::ORIGIN))
            .style(controls::ink_style(theme.muted, theme.text))
            .by_keys(label, theme.text),
        None => words.color(theme.muted).into(),
    };
    Some(container(shown).padding(Padding::ZERO.top(4)).into())
}

/// Link Scams' warning under a message: the listed scam domains its links
/// go to, in the danger's ink, wrapped to the message's width.
fn scam_warning<'a>(ctx: crate::ctx::Ctx<'a>, domains: &[String]) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let words = backcord_iced_kit::i18n::t(format!(
        "Known scam link: {}. Don't open it or sign in there.",
        domains.join(", ")
    ));
    row![
        ctx.look.glyph(Icon::TriangleAlert, 16, theme.danger),
        text(words)
            .size(14)
            .color(theme.danger_text)
            .width(Length::Fill)
            .wrapping(text::Wrapping::WordOrGlyph)
    ]
    .spacing(6)
    .align_y(Alignment::Start)
    .into()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_card_covers_what_content_warning_covers_until_its_shown() {
        use backcord_core::chat::ChatMessage;
        let prefs = crate::layout::Prefs::default();
        let mut message = ChatMessage {
            body: "a spider".into(),
            ..Default::default()
        };
        let line = |message: &ChatMessage, shown: &str| {
            super::covered_line(
                &prefs,
                message,
                |cover| cover == shown,
                |text| text.contains("spider"),
            )
        };
        assert!(line(&message, "").is_some());
        assert_eq!(line(&message, "cw"), None);
        message.own = true;
        assert_eq!(line(&message, ""), None);
    }

    #[test]
    fn a_forwards_foot_says_what_is_known_of_its_original() {
        use backcord_core::chat::ForwardedFrom;
        assert_eq!(super::forward_words(&ForwardedFrom::default()), "");
        let mut from = ForwardedFrom {
            place: Some("#plans · Trip".into()),
            time: "12:01".into(),
            ..ForwardedFrom::default()
        };
        assert_eq!(super::forward_words(&from), "#plans · Trip · 12:01");
        from.author = Some("Ann".into());
        assert_eq!(
            super::forward_words(&from),
            "#plans · Trip · from Ann · 12:01"
        );
    }

    #[test]
    fn a_gradient_name_runs_from_its_first_colour_to_its_last() {
        let letters = super::gradient_letters("abc", 0x000000, (0xff0000, None));
        let colours: Vec<u32> = letters.iter().map(|(_, rgb)| *rgb).collect();
        assert_eq!(colours, [0x000000, 0x800000, 0xff0000]);
        let holographic = super::gradient_letters("abcde", 0x0000ff, (0x00ff00, Some(0xff0000)));
        assert_eq!(holographic[2].1, 0x00ff00);
        assert_eq!(holographic[4].1, 0xff0000);
        assert_eq!(
            super::gradient_letters("a", 0x123456, (0, None))[0].1,
            0x123456
        );
    }
}
