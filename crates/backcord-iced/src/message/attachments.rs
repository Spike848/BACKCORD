//! What a message carries besides its text: pictures and videos in their
//! gallery, stickers, and files as cards.

use backcord_core::chat::{self, Attachment, ChatMessage, Placement};
use iced::{
    Alignment, Color, Element, Length, Padding, Size,
    widget::{Space, column, container, mouse_area, row, stack, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::Message,
    controls::placed,
    fonts::{BOLD, MEDIUM},
    media::{self, Fit, Gallery, Shot},
    pictures::Icon,
    style::rounded,
};

use super::{FILE_CARD_WIDTH, FILE_ICON, PLAY_BADGE, reveal_key};

/// A message's files shown as cards in `placement`, with their places
/// among its attachments.
pub fn files(
    message: &ChatMessage,
    placement: Placement,
) -> impl Iterator<Item = (usize, &Attachment)> {
    message
        .attachments
        .iter()
        .enumerate()
        .filter(move |(_, attachment)| {
            attachment.placement == placement && !media::pictured(attachment)
        })
}

/// The round play mark over a video's poster, before it plays.
pub fn play_badge<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    container(ctx.look.glyph(Icon::PlayMark, 20, Color::WHITE))
        .center(PLAY_BADGE)
        .style(|_| rounded(crate::style::SMOKE, PLAY_BADGE / 2.0))
        .into()
}

/// A message's pictures laid out as its gallery ([`Gallery`]): each in
/// its cell with round corners, a spoiler covered until clicked; on the
/// message under the pointer, a Save button on each, and a star on a GIF
/// under the pointer.
pub fn gallery<'a>(
    ctx: crate::ctx::Ctx<'a>,
    index: usize,
    message: &'a ChatMessage,
    gallery: &Gallery,
) -> Element<'a, Message> {
    cells(ctx, index, message, gallery, None)
}

/// A link preview's pictures laid out as [`gallery`] does, without Save
/// or a star: a video's poster (one that doesn't play here, such as
/// YouTube's) shows a play mark and opens the video's page.
pub fn embed_gallery<'a>(
    ctx: crate::ctx::Ctx<'a>,
    index: usize,
    message: &'a ChatMessage,
    gallery: &Gallery,
    embed: &'a chat::Embed,
) -> Element<'a, Message> {
    cells(ctx, index, message, gallery, Some(embed))
}

fn cells<'a>(
    ctx: crate::ctx::Ctx<'a>,
    index: usize,
    message: &'a ChatMessage,
    gallery: &Gallery,
    embed: Option<&'a chat::Embed>,
) -> Element<'a, Message> {
    let mut cells = stack![
        Space::new()
            .width(gallery.size.width)
            .height(gallery.size.height)
    ];
    let page = embed
        .filter(|embed| embed.video && !embed.url.is_empty())
        .map(|embed| embed.url.as_str());
    // Save and the star are for the message's own pictures, once sent.
    let own = embed.is_none()
        && !ctx.state.preview
        && !message.deleted
        && message.delivery == chat::Delivery::default();
    let pointed = own && ctx.pointed.message.as_deref() == Some(message.item.as_str());
    for &(at, cell) in &gallery.cells {
        let attachment = &message.attachments[at];
        let cover = cover(ctx, message, at);
        let covered = cover.is_some();
        // Viewed large, it goes back here as it closes.
        let shot: Element<'a, Message> = crate::widgets::ghost::place(
            ctx.shot(
                Shot::new(attachment.preview.as_ref(), cell.size())
                    .placeholder(attachment.placeholder.as_ref())
                    .radius(CELL_RADIUS)
                    .cover(cover)
                    .comes(&(&message.id, at)),
            ),
        );
        let mut shot: Element<'a, Message> = if covered {
            pressed(ctx, index, message, at, shot)
        } else if attachment.video && !media::loading(attachment) && !ctx.state.preview {
            media_press(
                message,
                at,
                true,
                crate::playback::clip_cell(ctx, message, at, cell.size(), shot),
            )
        } else if attachment.video {
            stack![shot, container(play_badge(ctx)).center(Length::Fill)].into()
        } else if let Some(page) = page {
            // A YouTube, TikTok or Instagram video plays in its place, as
            // in Discord's app; another site's opens its page.
            let playing = ctx
                .playback
                .web
                .as_ref()
                .is_some_and(|playing| playing.item == message.item && playing.index == at);
            let press = if crate::web_video::plays_here(ctx, page) {
                Message::WebVideo(crate::web_video::Event::Play(message.item.clone(), at))
            } else {
                Message::Link(page.to_owned(), iced::Point::ORIGIN)
            };
            if playing {
                crate::web_video::spot(cell.size())
            } else {
                let poster = mouse_area(stack![
                    shot,
                    container(play_badge(ctx)).center(Length::Fill)
                ])
                .on_press(press)
                .interaction(iced::mouse::Interaction::Pointer)
                .by_keys(attachment.name.as_str(), ctx.look.theme.text);
                media_press(message, at, false, poster)
            }
        } else {
            pressed(ctx, index, message, at, shot)
        };
        if pointed && !covered {
            let save = ctx
                .look
                .icon_button(
                    Icon::Download,
                    backcord_iced_kit::i18n::t(format!("Save {}", attachment.name)),
                    Message::Image(crate::image_viewer::Event::Save(message.item.clone(), at)),
                )
                .size(SAVE_BUTTON, 20)
                .ink(Color::WHITE)
                .fill(crate::style::SMOKE);
            shot = stack![
                shot,
                container(save)
                    .padding(PICTURE_INSET)
                    .width(Length::Fill)
                    .align_x(Alignment::End),
            ]
            .into();
        }
        // Discord marks an animated picture's corner with GIF while it
        // isn't playing (animations off, or the window not in front) and
        // the message isn't pointed at, when the favourite star takes its
        // place. Data Saver's still of one is marked so too, unless it came
        // whole.
        let still = backcord_core::data_saver::on()
            && attachment
                .preview
                .as_ref()
                .is_none_or(|picture| picture.animation.is_none());
        if (!ctx.plays || still)
            && !pointed
            && !covered
            && !attachment.video
            && !media::loading(attachment)
            && attachment.gif.is_some()
        {
            shot = stack![shot, container(gif_badge()).padding(6)].into();
        }
        // Discord's ALT mark on a picture that has a description: its
        // popout, "Image Description (Alt Text)", says it.
        let described = attachment
            .description
            .as_deref()
            .filter(|description| !covered && embed.is_none() && !description.trim().is_empty());
        if let Some(description) = described {
            shot = stack![
                shot,
                container(alt_badge(ctx, description))
                    .padding(ALT_INSET)
                    .height(Length::Fill)
                    .align_y(Alignment::End),
            ]
            .into();
        }
        // Built for the message under the pointer alone: the star looks
        // its GIF up among the favourites.
        if own
            && pointed
            && !covered
            && let Some(gif) = if backcord_core::extras::favorite_media() {
                attachment.as_gif()
            } else {
                attachment.gif.clone()
            }
        {
            shot = iced::widget::hover(shot, favorite_star(ctx, message, at, &gif));
        }
        // Image Filename: the file's name, or a GIF's from its link, while
        // the pointer rests on it, inside the picture's bottom left corner:
        // a tooltip under it would lie over the composer when the picture
        // reaches the bottom of the list. One line cut with "…" to the
        // picture's width, so a long name never spills out of it; never on
        // a video, whose controls take that corner. The ALT mark keeps its
        // place, the name after it.
        let left = if described.is_some() {
            ALT_INSET + ALT_MARK + ALT_INSET
        } else {
            PICTURE_INSET
        };
        let room = filename_room(cell.size().width, left);
        if pointed
            && !covered
            && (described.is_none() || room >= ALT_MARK)
            && ctx.layout.prefs.image_filename.unwrap_or(true)
            && let Some(label) = filename_label(attachment)
        {
            let (ground, ink) = (ctx.look.theme.raised, ctx.look.theme.text);
            let tip = container(backcord_iced_kit::elide::elide(label).size(13).color(ink))
                .padding([4, 8])
                .width(Length::Shrink)
                .max_width(room)
                .style(move |_| rounded(ground, 6));
            let corner = container(tip)
                .padding(Padding::new(PICTURE_INSET).left(left))
                .width(Length::Fill)
                .height(Length::Fill)
                .align_x(iced::alignment::Horizontal::Left)
                .align_y(iced::alignment::Vertical::Bottom);
            shot = iced::widget::hover(shot, corner);
        }
        cells = cells.push(placed(shot, cell.x, cell.y));
    }
    cells.into()
}

/// The name Image Filename shows on a picture: a GIF's from its link, or
/// the file's; none on a video, whose controls lie where it would.
fn filename_label(attachment: &Attachment) -> Option<String> {
    if attachment.video {
        return None;
    }
    let label = attachment
        .gif
        .as_ref()
        .and_then(|gif| gif_title(&gif.url))
        .unwrap_or_else(|| attachment.name.clone());
    (!label.trim().is_empty()).then_some(label)
}

/// The widest the name's pill may be on a picture `width` across, `left`
/// from its left edge: what's left less its inset, and at most 360.
fn filename_room(width: f32, left: f32) -> f32 {
    (width - left - PICTURE_INSET).clamp(0.0, 360.0)
}

/// A Save button's side over a picture, and its inset from the corner.
const SAVE_BUTTON: f32 = 32.0;
const PICTURE_INSET: f32 = 8.0;
/// The ALT mark's width, and its inset from the corner.
const ALT_MARK: f32 = 32.0;
const ALT_INSET: f32 = 6.0;
/// A gallery picture's corners, as Discord's client rounds them.
const CELL_RADIUS: f32 = 4.0;

/// The mark in an animated picture's top left corner: "GIF" on a dark
/// pill, 29 by 22.
fn gif_badge<'a>() -> Element<'a, Message> {
    container(text("GIF").size(13).font(BOLD).color(Color::WHITE))
        .center_x(29)
        .center_y(22)
        .style(|_| rounded(Color::from_rgba8(0x00, 0x02, 0x05, 0xb3 as f32 / 255.0), 4))
        .into()
}

/// The ALT mark in a described picture's bottom left corner, as the GIF
/// mark is drawn, and the description over it while the pointer is on it,
/// under Discord's title for it.
fn alt_badge<'a>(ctx: crate::ctx::Ctx<'a>, description: &'a str) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let badge = container(text("ALT").size(13).font(BOLD).color(Color::WHITE))
        .center_x(ALT_MARK)
        .center_y(22)
        .style(|_| rounded(Color::from_rgba8(0x00, 0x02, 0x05, 0xb3 as f32 / 255.0), 4));
    let (ground, ink, title) = (theme.raised, theme.text, theme.secondary);
    let popout = container(
        iced::widget::column![
            text(backcord_iced_kit::i18n::tr("Image Description (Alt Text)"))
                .size(12)
                .font(BOLD)
                .color(title),
            text(description)
                .size(14)
                .color(ink)
                .wrapping(text::Wrapping::WordOrGlyph),
        ]
        .spacing(4),
    )
    .padding(10)
    .max_width(320)
    .style(move |_| rounded(ground, 8));
    iced::widget::tooltip(badge, popout, iced::widget::tooltip::Position::Top)
        .gap(6)
        .into()
}

/// A message's GIF's star in its top left corner, filled while it's among
/// the favourite GIFs: a click adds it or takes it out. The pointer coming
/// onto it asks for the favourites, if they haven't come.
fn favorite_star<'a>(
    ctx: crate::ctx::Ctx<'a>,
    message: &ChatMessage,
    at: usize,
    gif: &chat::Gif,
) -> Element<'a, Message> {
    use crate::image_viewer::Event;
    let theme = ctx.look.theme;
    let (icon, ink, label) = if ctx.state.is_favorite_gif(&gif.url) {
        (
            Icon::StarFilled,
            crate::style::hex(crate::style::CROWN),
            backcord_iced_kit::i18n::tr("Remove from Favorites"),
        )
    } else {
        (
            Icon::Star,
            theme.secondary,
            backcord_iced_kit::i18n::tr("Add to Favorites"),
        )
    };
    let star = ctx
        .look
        .face_button(
            ctx.look.glyph(icon, 20, ink),
            SAVE_BUTTON,
            label,
            Message::Image(Event::FavoriteGif(message.item.clone(), at)),
        )
        .fill(theme.panel)
        .radius(5.0);
    container(mouse_area(star).on_enter(Message::Image(Event::WantFavorites)))
        .padding(PICTURE_INSET)
        .into()
}

/// A GIF's name as its link on Tenor, Giphy or Klipy says it, words
/// apart: `tenor.com/view/bowing-thank-you-gif-123` is "bowing thank
/// you"; none when the link names nothing.
pub(crate) fn gif_title(url: &str) -> Option<String> {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    let last = path.trim_end_matches('/').rsplit('/').next()?;
    if last.contains("://") || last.contains('.') && !last.contains('-') {
        return None;
    }
    let stem = last.rsplit_once('.').map_or(last, |(stem, _)| stem);
    let mut words: Vec<&str> = stem
        .split(['-', '_'])
        .filter(|word| !word.is_empty())
        .collect();
    // Tenor's "-gif-1234" and Giphy's id close the name.
    while let Some(word) = words.last() {
        let id = word.chars().all(|c| c.is_ascii_digit())
            || word.eq_ignore_ascii_case("gif")
            || (word.len() >= 10
                && word.chars().all(|c| c.is_ascii_alphanumeric())
                && word
                    .chars()
                    .any(|c| c.is_ascii_uppercase() || c.is_ascii_digit()));
        if !id {
            break;
        }
        words.pop();
    }
    (!words.is_empty()).then(|| words.join(" "))
}

/// Whether one of Trigger Warning's words, as written in Settings, is in a
/// file's `name` or its link.
pub(crate) fn trigger_matches(list: &str, name: &str, url: Option<&str>) -> bool {
    let (name, url) = (name.to_lowercase(), url.unwrap_or_default().to_lowercase());
    list.split([',', ';', '\n'])
        .map(|word| word.trim().to_lowercase())
        .filter(|word| !word.is_empty())
        .any(|word| name.contains(&word) || url.contains(&word))
}

/// Whether Trigger Warning covers a message's attachment `at`.
fn triggered(ctx: crate::ctx::Ctx<'_>, attachment: &Attachment) -> bool {
    let prefs = &ctx.layout.prefs;
    prefs.trigger_warning.unwrap_or(false)
        && prefs
            .trigger_words
            .as_deref()
            .is_some_and(|list| trigger_matches(list, &attachment.name, attachment.url.as_deref()))
}

/// Sticker Blocker: whether it hides a sticker, by its id (from its
/// picture's link) or its name, as the list in Settings has them.
pub(crate) fn sticker_blocked(list: &str, attachment: &Attachment) -> bool {
    let id = attachment.url.as_deref().and_then(sticker_id);
    list.split([',', ';', '\n'])
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .any(|entry| Some(entry) == id || entry.eq_ignore_ascii_case(attachment.name.trim()))
}

/// A sticker's id, from its picture's link (`…/stickers/ID.png`).
pub(crate) fn sticker_id(url: &str) -> Option<&str> {
    let after = url.split("/stickers/").nth(1)?;
    let id = after.split(['.', '?', '/']).next()?;
    (!id.is_empty() && id.chars().all(|c| c.is_ascii_digit())).then_some(id)
}

/// What the account's content filters do with a message's `attachment`:
/// nothing with one's own. It's in `room`, or the open conversation.
fn filtered(
    ctx: crate::ctx::Ctx<'_>,
    room: Option<&str>,
    message: &ChatMessage,
    attachment: &Attachment,
) -> Option<media::Cover> {
    use backcord_core::chat::privacy::Redaction;
    if message.own {
        return None;
    }
    let author = backcord_core::discord::sender_user(&message.sender).unwrap_or_default();
    let redaction = match room {
        Some(room) => ctx.state.redaction_in(room, author, attachment.sensitive),
        None => ctx.state.redaction(author, attachment.sensitive),
    };
    match redaction {
        Redaction::Show => None,
        Redaction::Blur => Some(media::Cover::Sensitive),
        Redaction::Block => Some(media::Cover::Blocked),
    }
}

/// Blur NSFW: whether it covers every picture of `room`, or of the open
/// conversation: an age-restricted channel's.
fn blurred_room(ctx: crate::ctx::Ctx<'_>, room: Option<&str>) -> bool {
    ctx.layout.prefs.blur_nsfw.unwrap_or(false)
        && room
            .or(ctx.state.selected.as_deref())
            .is_some_and(|room| ctx.app.channel_nsfw(room))
}

/// What a message's picture shows under where a click can't take it off,
/// as in a list or a link's card: whatever would cover it in its own
/// `room`'s timeline (the open conversation's without one).
pub fn cover_in_list(
    ctx: crate::ctx::Ctx<'_>,
    room: Option<&str>,
    message: &ChatMessage,
    attachment: &Attachment,
) -> Option<media::Cover> {
    let spoilers = crate::message::spoilers_shown(
        &ctx.layout.prefs,
        ctx.app,
        room.or(ctx.state.selected.as_deref()),
    );
    filtered(ctx, room, message, attachment).or_else(|| {
        ((attachment.spoiler && !spoilers) || blurred_room(ctx, room) || triggered(ctx, attachment))
            .then_some(media::Cover::Spoiler)
    })
}

/// Whether a message's attachment `at` is hidden: a spoiler or sensitive,
/// and not yet uncovered.
pub fn covered(ctx: crate::ctx::Ctx<'_>, message: &ChatMessage, at: usize) -> bool {
    cover(ctx, message, at).is_some()
}

/// What hides a message's attachment `at`: one click takes a spoiler's
/// cover and a filter's off together, but never a block.
pub fn cover(ctx: crate::ctx::Ctx<'_>, message: &ChatMessage, at: usize) -> Option<media::Cover> {
    let filtered = filtered(ctx, None, message, &message.attachments[at]);
    if filtered == Some(media::Cover::Blocked) {
        return filtered;
    }
    // Blur NSFW: in an age-restricted channel every picture is covered too.
    let nsfw = blurred_room(ctx, None);
    let spoiler = message.attachments[at].spoiler
        && !ctx.spoilers_shown()
        && !crate::components::shown_with_card(ctx, message, message.attachments[at].placement);
    let covered = spoiler || nsfw || triggered(ctx, &message.attachments[at]);
    filtered
        .or_else(|| covered.then_some(media::Cover::Spoiler))
        .filter(|_| {
            let revealed = &ctx.lanes.timeline.revealed;
            // One uncovered while it was sending stays so as it arrives.
            !revealed.contains(&reveal_key(&message.item, at))
                && (message.id == message.item || !revealed.contains(&reveal_key(&message.id, at)))
        })
}

/// A message's picture `at`, drawn as `shot`: while covered a click
/// uncovers it, unless the filters block it; else a click shows it large, and a right click opens the
/// message's menu with the picture's rows.
pub fn pressed<'a>(
    ctx: crate::ctx::Ctx<'a>,
    index: usize,
    message: &ChatMessage,
    at: usize,
    shot: Element<'a, Message>,
) -> Element<'a, Message> {
    let cover = cover(ctx, message, at);
    if cover == Some(media::Cover::Blocked) {
        iced::widget::tooltip(
            shot,
            crate::controls::tip(
                ctx.look.theme,
                backcord_iced_kit::i18n::tr(
                    "Blocked by your sensitive content filters, in Settings, Content & Social",
                ),
            ),
            iced::widget::tooltip::Position::Top,
        )
        .gap(6)
        .into()
    } else if cover.is_some() {
        mouse_area(shot)
            .on_press(Message::Timeline(crate::timeline::Event::Reveal(
                ctx.row_item(index),
                at,
            )))
            .interaction(iced::mouse::Interaction::Pointer)
            .by_keys(backcord_iced_kit::i18n::tr("Show"), ctx.look.theme.text)
    } else if message.attachments[at].image && message.opens_pictures() {
        let opened = mouse_area(shot)
            .on_press(Message::Image(crate::image_viewer::Event::Open(
                message.item.clone(),
                at,
            )))
            .on_enter(Message::Image(crate::image_viewer::Event::Ahead(
                message.item.clone(),
                at,
            )))
            .interaction(iced::mouse::Interaction::Pointer)
            .by_keys(message.attachments[at].name.as_str(), ctx.look.theme.text);
        media_press(message, at, false, opened)
    } else {
        shot
    }
}

/// A message's picture or video that a right click opens the
/// message's menu on, with what can be done with it.
pub(super) fn media_press<'a>(
    message: &ChatMessage,
    at: usize,
    video: bool,
    shown: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    if message.deleted || message.delivery != chat::Delivery::default() {
        return shown.into();
    }
    let item = message.item.clone();
    crate::widgets::RightPress::new(shown, move |_| {
        Message::Image(crate::image_viewer::Event::Menu(item.clone(), at, video))
    })
    .into()
}

/// A message's Discord stickers, each on its own at Discord's size,
/// moving ones playing; none when it has none.
pub(super) fn stickers<'a>(
    ctx: crate::ctx::Ctx<'a>,
    message: &'a ChatMessage,
) -> Option<Element<'a, Message>> {
    let mut stickers = row![].spacing(8);
    let mut any = false;
    for (index, attachment) in message
        .attachments
        .iter()
        .enumerate()
        .filter(|(_, attachment)| attachment.placement == Placement::Sticker)
    {
        any = true;
        if ctx.layout.prefs.sticker_blocker.unwrap_or(false)
            && ctx
                .layout
                .prefs
                .blocked_stickers
                .as_deref()
                .is_some_and(|list| sticker_blocked(list, attachment))
        {
            stickers = stickers.push(
                text(backcord_iced_kit::i18n::t(format!(
                    "Blocked sticker: {}",
                    attachment.name
                )))
                .size(12)
                .color(ctx.look.theme.muted),
            );
            continue;
        }
        // Sticker Size, in Plugins, or Discord's.
        let side = crate::chat_extras::sticker_size(&ctx.layout.prefs);
        let size = Size::new(side, side);
        let shown = match attachment.preview.as_ref() {
            Some(picture) => ctx.shot(
                Shot::new(Some(picture), size)
                    .fit(Fit::Contain)
                    .bare()
                    .comes(&(&message.id, index)),
            ),
            // One whose picture can't come says which it was.
            None if attachment.preview_failed => stack![
                ctx.shot(Shot::new(None, size).radius(12.0)),
                container(
                    text(backcord_core::security::shown_name(&attachment.name))
                        .size(14)
                        .color(ctx.look.theme.muted)
                        .align_x(Alignment::Center)
                        .wrapping(text::Wrapping::WordOrGlyph),
                )
                .padding(8)
                .center(Length::Fill)
                .clip(true),
            ]
            .into(),
            None => ctx.shot(Shot::new(None, size).radius(12.0)),
        };
        // A click opens its card under it.
        let open = Message::Info(crate::info_cards::Event::Sticker(
            message.item.clone(),
            index,
        ));
        let pressable = iced::widget::mouse_area(shown)
            .on_press(open)
            .interaction(iced::mouse::Interaction::Pointer)
            .by_keys_as(
                backcord_core::security::shown_name(&attachment.name),
                crate::widgets::press::Role::Link,
                ctx.look.theme.text,
                true,
            );
        stickers = stickers.push(crate::widgets::Spot::new(pressable, ctx.link_spot).by_press());
    }
    // Wrapped where the lane (a thread beside) is narrower than the three.
    any.then(|| stickers.wrap().vertical_spacing(8).into())
}

/// A message's file `at` as its card, or, marked as a spoiler and not yet
/// uncovered, a cover as big that a click takes off.
pub fn covered_file<'a>(
    ctx: crate::ctx::Ctx<'a>,
    message: &'a ChatMessage,
    at: usize,
    attachment: &'a Attachment,
) -> Element<'a, Message> {
    let hidden = attachment.spoiler
        && !ctx.spoilers_shown()
        && !crate::components::shown_with_card(ctx, message, attachment.placement)
        && !ctx
            .lanes
            .timeline
            .revealed
            .contains(&reveal_key(&message.item, at));
    if !hidden {
        return file_card(ctx, &message.item, at, attachment);
    }
    let theme = ctx.look.theme;
    let (ground, edge) = (theme.sidebar, theme.edge);
    let word = text(backcord_iced_kit::i18n::tr("SPOILER"))
        .size(15)
        .font(BOLD)
        .color(theme.text);
    mouse_area(
        container(word)
            .width(Length::Fill)
            .max_width(FILE_CARD_WIDTH)
            .height(FILE_COVER)
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .style(move |_| crate::style::outlined(ground, edge, 8.0)),
    )
    .on_press(Message::Timeline(crate::timeline::Event::Reveal(
        std::sync::Arc::from(message.item.as_str()),
        at,
    )))
    .interaction(iced::mouse::Interaction::Pointer)
    .by_keys(backcord_iced_kit::i18n::tr("SPOILER"), theme.text)
}

/// A covered file's height, about its card's.
const FILE_COVER: f32 = 58.0;

/// A file's card: its icon in the accent, its name and size (and why a
/// picture shows no preview), and Save, which asks where.
pub fn file_card<'a>(
    ctx: crate::ctx::Ctx<'a>,
    item: &str,
    index: usize,
    attachment: &'a Attachment,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let size = attachment.size.map(chat::file_size);
    let detail = match (attachment.image, attachment.preview_failed, size.clone()) {
        (true, true, Some(size)) => {
            backcord_iced_kit::i18n::t(format!("{size} · Preview unavailable"))
        }
        (true, true, None) => backcord_iced_kit::i18n::tr("Preview unavailable").to_owned(),
        (_, _, Some(size)) => size,
        _ => String::new(),
    };
    // Suspicious Files, in Security: why it may be harmful. The name always
    // shows as it really reads, no hidden character turning it around.
    let warning = backcord_core::security::file_warnings()
        .then(|| backcord_core::security::file_warning(&attachment.name))
        .flatten();
    // One too long for the card ends in "…".
    let name =
        backcord_iced_kit::elide::elide(backcord_core::security::shown_name(&attachment.name))
            .size(16)
            .font(MEDIUM)
            .color(match warning {
                Some(_) => theme.danger_text,
                None => theme.text,
            });
    let mut words = column![name];
    if let Some(warning) = warning {
        use backcord_core::security::FileWarning;
        let why = match warning {
            FileWarning::Runs => "A program: it runs when opened.",
            FileWarning::Disguised => "A program named to look like another file.",
            FileWarning::HiddenCharacters => "Its name hides characters that change how it reads.",
            FileWarning::PathSeparators => {
                "Its name has slashes, which could put it in another folder."
            }
            FileWarning::Macros => "A document that can run macros.",
            FileWarning::TrailingDots => {
                "Its name ends in dots or spaces, which hide its real type."
            }
        };
        words = words.push(
            text(backcord_iced_kit::i18n::tr(why))
                .size(12)
                .color(theme.danger_text)
                .wrapping(text::Wrapping::WordOrGlyph),
        );
    }
    // A sound file sent on Discord plays in place: its button in the
    // icon's place, its bar and time in the size's.
    let sound = (attachment.url.is_some() && chat::is_audio_file(&attachment.name))
        .then(|| crate::playback::sound_player(ctx, item, index, size.clone()));
    let mut mute = None;
    let icon = match sound {
        Some((play, bar, speaker)) => {
            words = words.push(bar);
            mute = Some(speaker);
            play
        }
        None => {
            if !detail.is_empty() {
                words = words.push(text(detail).size(12).color(theme.muted));
            }
            ctx.look
                .drawn(file_icon(&attachment.name), FILE_ICON)
                .into()
        }
    };
    let previewing = ctx
        .state
        .file_previews
        .get(&backcord_core::application::file_preview_key(item, index));
    let previews = attachment.url.is_some()
        && chat::preview_limit(&attachment.name)
            .is_some_and(|most| attachment.size.is_none_or(|size| size <= most));
    let mut card = row![icon, container(words).width(Length::Fill).clip(true)]
        .spacing(12)
        .align_y(Alignment::Center)
        .push(mute);
    if previews {
        let (glyph, label) = if previewing.is_some() {
            (Icon::ChevronUp, "Collapse")
        } else {
            (Icon::ChevronDown, "Expand")
        };
        card = card.push(
            ctx.look
                .icon_button(
                    glyph,
                    backcord_iced_kit::i18n::tr(label),
                    Message::Timeline(crate::timeline::Event::PreviewFile(item.to_owned(), index)),
                )
                .size(32.0, 20),
        );
    }
    let card = card.push(
        ctx.look
            .icon_button(
                Icon::Download,
                backcord_iced_kit::i18n::tr("Save"),
                Message::Image(crate::image_viewer::Event::Save(item.to_owned(), index)),
            )
            .size(32.0, 20),
    );
    let card: Element<'a, Message> = match previewing {
        Some(preview) => column![
            card,
            file_preview(ctx, item, index, &attachment.name, preview)
        ]
        .spacing(10)
        .into(),
        None => card.into(),
    };
    let ground = crate::look_extras::glass_card(theme, theme.sidebar);
    let edge = if warning.is_some() {
        theme.danger
    } else {
        theme.edge
    };
    container(card)
        .padding(Padding {
            top: 12.0,
            bottom: 12.0,
            left: 12.0,
            right: 8.0,
        })
        .max_width(FILE_CARD_WIDTH)
        .style(move |_| crate::style::outlined(ground, edge, 8.0))
        .into()
}

/// The most lines of a text file its card shows; more scroll.
const PREVIEW_LINES: usize = 100;
/// How many of them its box shows at once.
const PREVIEW_ROWS: usize = 15;

/// A previewed page's image, the same one each view: one made anew each time
/// had the renderer take in the whole page again on every redraw.
fn page_handle(
    ctx: crate::ctx::Ctx<'_>,
    page: &std::sync::Arc<chat::Picture>,
) -> iced::advanced::image::Handle {
    ctx.pictures
        .previews
        .borrow_mut()
        .get(page, crate::pictures::shared)
}

/// A text file's first lines under its card, coloured as a code block in
/// its language is, as Discord's client previews them; or while they
/// load, or why there are none. View whole file opens the rest
/// (`file_view.rs`).
fn file_preview<'a>(
    ctx: crate::ctx::Ctx<'a>,
    item: &str,
    index: usize,
    name: &str,
    preview: &'a backcord_core::application::FilePreview,
) -> Element<'a, Message> {
    use backcord_core::application::FilePreview;
    let theme = ctx.look.theme;
    let (text_shown, cut) = match preview {
        FilePreview::Loading => {
            return text(backcord_iced_kit::i18n::tr("Loading…"))
                .size(12)
                .color(theme.muted)
                .into();
        }
        FilePreview::Failed(why) => {
            return text(backcord_iced_kit::i18n::tr(why))
                .size(12)
                .color(theme.muted)
                .into();
        }
        FilePreview::Shown(text, cut) => (&**text, *cut),
        // More Image Formats: the picture alone, as large as it is.
        FilePreview::Pages(pages, _)
            if backcord_core::image_extras::odd_image_kind(name).is_some() =>
        {
            let mut shown = column![].spacing(8);
            for page in pages {
                shown = shown.push(
                    iced::widget::image(page_handle(ctx, page))
                        .width(Length::Shrink)
                        .content_fit(iced::ContentFit::ScaleDown),
                );
            }
            return container(shown).max_height(520.0).into();
        }
        FilePreview::Pages(pages, total) => {
            let mut shown = column![].spacing(8);
            for page in pages {
                shown = shown.push(
                    iced::widget::image(page_handle(ctx, page))
                        .width(Length::Fill)
                        .content_fit(iced::ContentFit::ScaleDown),
                );
            }
            let note = if *total > pages.len() {
                backcord_iced_kit::i18n::t(format!(
                    "Pages 1–{} of {total}: save it to read the rest.",
                    pages.len()
                ))
            } else if *total == 1 {
                backcord_iced_kit::i18n::tr("1 page").to_owned()
            } else {
                backcord_iced_kit::i18n::t(format!("{total} pages"))
            };
            return column![
                crate::widgets::scroll_view(shown).height(520.0),
                text(note).size(12).color(theme.muted),
            ]
            .spacing(6)
            .into();
        }
    };
    // Up to its hundredth line, and no more than the highlighter takes,
    // which reads only those each time the card is drawn.
    let most = text_shown.floor_char_boundary(crate::highlight::MOST);
    let end = text_shown[..most]
        .match_indices('\n')
        .nth(PREVIEW_LINES - 1)
        .map_or(most, |(at, _)| at);
    let shown = &text_shown[..end];
    let language = name.rsplit_once('.').map_or("", |(_, extension)| extension);
    let spans: Vec<_> = crate::highlight::stretches(language, shown)
        .into_iter()
        .map(|(range, tint)| {
            iced::widget::text::Span::new(&shown[range])
                .font(iced::Font::MONOSPACE)
                .color(tint.map_or(theme.text, |tint| tint.color(theme)))
        })
        .collect();
    let code = iced::widget::rich_text(spans)
        .size(13)
        .line_height(iced::Pixels(18.0))
        .on_link_click(iced::never);
    let lines = shown.lines().count().max(1);
    let mut body = column![
        iced::widget::scrollable(container(code).padding(8))
            .direction(iced::widget::scrollable::Direction::Both {
                vertical: crate::widgets::no_bar(),
                horizontal: crate::widgets::no_bar(),
            })
            .height((lines.min(PREVIEW_ROWS) as f32 * 18.0 + 16.0 + 10.0).min(296.0))
    ];
    if cut {
        body = body.push(
            text(backcord_iced_kit::i18n::tr(
                "The file goes on: save it to read the rest.",
            ))
            .size(12)
            .color(theme.muted),
        );
    }
    // More than its box shows opens whole, in a dialog.
    let whole = (lines > PREVIEW_ROWS || end < text_shown.len()).then(|| {
        crate::controls::action(
            theme,
            backcord_iced_kit::i18n::tr("View whole file"),
            crate::controls::Kind::Ghost,
            Some(Message::FileView(crate::file_view::Event::Open(
                item.to_owned(),
                index,
            ))),
        )
        .small()
    });
    // Copy File Contents: what the preview holds, to the clipboard.
    let copy = ctx
        .layout
        .prefs
        .copy_file_contents
        .unwrap_or(true)
        .then(|| {
            ctx.look
                .icon_button(
                    Icon::Copy,
                    backcord_iced_kit::i18n::tr("Copy"),
                    Message::FileView(crate::file_view::Event::Copy(item.to_owned(), index)),
                )
                .size(28.0, 18)
        });
    if whole.is_some() || copy.is_some() {
        body = body.push(
            row![container(row![].push(whole)).width(Length::Fill)]
                .push(copy)
                .align_y(Alignment::Center),
        );
    }
    let sunken = theme.sunken;
    container(body.spacing(4))
        .width(Length::Fill)
        .style(move |_| rounded(sunken, 4))
        .into()
}

/// An attachment's page, by the kind its name's extension says.
pub(crate) fn file_icon(name: &str) -> Icon {
    let extension = name
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "zip" | "rar" | "7z" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "zst" => Icon::FileArchive,
        "pdf" => Icon::FilePdf,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "tif" | "tiff" | "svg" | "avif"
        | "heic" | "psd" | "ai" => Icon::FileImage,
        "mp4" | "mkv" | "mov" | "webm" | "avi" | "wmv" | "flv" | "m4v" => Icon::FileVideo,
        "xls" | "xlsx" | "ods" | "csv" | "tsv" | "numbers" => Icon::FileSpreadsheet,
        "doc" | "docx" | "odt" | "rtf" | "txt" | "md" | "pages" | "log" => Icon::FileDocument,
        "rs" | "py" | "js" | "ts" | "tsx" | "jsx" | "c" | "h" | "cpp" | "hpp" | "cs" | "java"
        | "kt" | "go" | "rb" | "php" | "sh" | "ps1" | "bat" | "lua" | "json" | "toml" | "yaml"
        | "yml" | "xml" | "html" | "css" | "sql" | "swift" | "zig" | "nix" => Icon::FileCode,
        _ if chat::is_audio_file(name) => Icon::FileAudio,
        "mid" | "midi" | "wma" | "aiff" => Icon::FileAudio,
        _ => Icon::FileUnknown,
    }
}

#[cfg(test)]
mod file_icon_tests {
    use super::*;

    #[test]
    fn media_plugins_read_names_links_and_lists() {
        assert_eq!(
            gif_title("https://tenor.com/view/bowing-thank-you-gif-1234567").as_deref(),
            Some("bowing thank you")
        );
        assert_eq!(
            gif_title("https://klipy.com/gifs/happy-cat").as_deref(),
            Some("happy cat")
        );
        assert_eq!(
            gif_title("https://giphy.com/gifs/dance-party-3o7TKSjRrfIPjeiVyM").as_deref(),
            Some("dance party")
        );
        assert_eq!(gif_title("https://media.tenor.com/AAAAC/x.gif"), None);
        assert!(trigger_matches("spider, gore", "Big_SPIDER.png", None));
        assert!(trigger_matches(
            "gore",
            "a.png",
            Some("https://x.example/gore/1.png")
        ));
        assert!(!trigger_matches(" , ", "spider.png", None));
        assert_eq!(
            sticker_id("https://media.discordapp.net/stickers/749054660769218631.png?size=160"),
            Some("749054660769218631")
        );
        assert_eq!(sticker_id("https://example.com/a.png"), None);
    }

    #[test]
    fn a_files_page_says_its_kind() {
        assert_eq!(file_icon("notes.PDF"), Icon::FilePdf);
        assert_eq!(file_icon("backup.tar.gz"), Icon::FileArchive);
        assert_eq!(file_icon("song.opus"), Icon::FileAudio);
        assert_eq!(file_icon("main.rs"), Icon::FileCode);
        assert_eq!(file_icon("clip.mkv"), Icon::FileVideo);
        assert_eq!(file_icon("budget.xlsx"), Icon::FileSpreadsheet);
        assert_eq!(file_icon("letter.docx"), Icon::FileDocument);
        assert_eq!(file_icon("photo.jpeg"), Icon::FileImage);
        assert_eq!(file_icon("README"), Icon::FileUnknown);
        assert_eq!(file_icon("thing.xyz"), Icon::FileUnknown);
    }
}
