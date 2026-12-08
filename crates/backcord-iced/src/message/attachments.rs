//! What a message carries besides its text: pictures and videos in their
//! gallery, stickers, and files as cards.

use backcord_core::chat::{self, Attachment, ChatMessage, Placement};
use iced::{
    Alignment, Color, Element, Length, Padding, Size,
    widget::{Space, column, container, mouse_area, row, stack, text},
};

use crate::{
    app::Message,
    controls::placed,
    fonts::{BOLD, MEDIUM},
    media::{self, Fit, Gallery, Shot},
    pictures::Icon,
    style::rounded,
};

use super::{FILE_CARD_WIDTH, FILE_ICON, PLAY_BADGE, STICKER, reveal_key};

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
        let covered = covered(ctx, message, at);
        let shot = ctx.shot(
            Shot::new(attachment.preview.as_ref(), cell.size())
                .radius(CELL_RADIUS)
                .covered(covered),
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
                .interaction(iced::mouse::Interaction::Pointer);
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
        // place.
        if !ctx.plays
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
        if !covered
            && embed.is_none()
            && let Some(description) = attachment
                .description
                .as_deref()
                .filter(|description| !description.trim().is_empty())
        {
            shot = stack![
                shot,
                container(alt_badge(ctx, description))
                    .padding(6)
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
        cells = cells.push(placed(shot, cell.x, cell.y));
    }
    cells.into()
}

/// A Save button's side over a picture, and its inset from the corner.
const SAVE_BUTTON: f32 = 32.0;
const PICTURE_INSET: f32 = 8.0;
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
        .center_x(32)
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

/// Whether a message's attachment `at` is a spoiler not yet uncovered.
pub fn covered(ctx: crate::ctx::Ctx<'_>, message: &ChatMessage, at: usize) -> bool {
    // Blur NSFW: in an age-restricted channel every picture is covered too.
    let nsfw = ctx.layout.prefs.blur_nsfw.unwrap_or(false)
        && ctx
            .state
            .selected
            .as_deref()
            .is_some_and(|room| ctx.app.channel_nsfw(room));
    ((message.attachments[at].spoiler && !ctx.spoilers_shown()) || nsfw)
        && !ctx
            .lanes
            .timeline
            .revealed
            .contains(&reveal_key(&message.item, at))
}

/// A message's picture `at`, drawn as `shot`: while covered a click
/// uncovers it; else a click shows it large, and a right click opens the
/// message's menu with the picture's rows.
pub fn pressed<'a>(
    ctx: crate::ctx::Ctx<'a>,
    index: usize,
    message: &ChatMessage,
    at: usize,
    shot: Element<'a, Message>,
) -> Element<'a, Message> {
    if covered(ctx, message, at) {
        mouse_area(shot)
            .on_press(Message::Timeline(crate::timeline::Event::Reveal(
                ctx.row_item(index),
                at,
            )))
            .interaction(iced::mouse::Interaction::Pointer)
            .into()
    } else if message.attachments[at].image {
        let opened = mouse_area(shot)
            .on_press(Message::Image(crate::image_viewer::Event::Open(
                message.item.clone(),
                at,
            )))
            .on_enter(Message::Image(crate::image_viewer::Event::Ahead(
                message.item.clone(),
                at,
            )))
            .interaction(iced::mouse::Interaction::Pointer);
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
        let size = Size::new(STICKER, STICKER);
        let shown = match attachment.preview.as_ref() {
            Some(picture) => ctx.shot(Shot::new(Some(picture), size).fit(Fit::Contain).bare()),
            None => ctx.shot(Shot::new(None, size).radius(12.0)),
        };
        // A click opens its card under it.
        let open = Message::Info(crate::info_cards::Event::Sticker(
            message.item.clone(),
            index,
        ));
        let pressable = iced::widget::mouse_area(shown)
            .on_press(open)
            .interaction(iced::mouse::Interaction::Pointer);
        stickers = stickers.push(crate::widgets::Spot::new(pressable, ctx.link_spot).by_press());
    }
    any.then(|| stickers.into())
}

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
    // Suspicious Files, in Security: the name as it really reads, with no
    // hidden characters turning it around, and why it may be harmful.
    let warning = backcord_core::security::file_warnings()
        .then(|| backcord_core::security::file_warning(&attachment.name))
        .flatten();
    let name: Element<'a, Message> = match warning {
        Some(_) => text(backcord_core::security::without_invisible(&attachment.name).into_owned())
            .font(MEDIUM)
            .color(theme.danger)
            .wrapping(text::Wrapping::None)
            .into(),
        None => text(attachment.name.as_str())
            .font(MEDIUM)
            .color(theme.text)
            .wrapping(text::Wrapping::None)
            .into(),
    };
    let mut words = column![name];
    if let Some(warning) = warning {
        use backcord_core::security::FileWarning;
        let why = match warning {
            FileWarning::Runs => "A program: it runs when opened.",
            FileWarning::Disguised => "A program named to look like another file.",
            FileWarning::HiddenCharacters => "Its name hides characters that change how it reads.",
        };
        words = words.push(
            text(backcord_iced_kit::i18n::tr(why))
                .size(12)
                .color(theme.danger)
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
        Some(preview) => column![card, file_preview(ctx, &attachment.name, preview)]
            .spacing(10)
            .into(),
        None => card.into(),
    };
    let ground = theme.sidebar;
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

/// A text file's first lines under its card, coloured as a code block in
/// its language is, as Discord's client previews them; or while they
/// load, or why there are none.
fn file_preview<'a>(
    ctx: crate::ctx::Ctx<'a>,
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
        FilePreview::Pages(pages, total) => {
            let mut shown = column![].spacing(8);
            for page in pages {
                shown = shown.push(
                    iced::widget::image(crate::pictures::shared(page))
                        .width(Length::Fill)
                        .content_fit(iced::ContentFit::ScaleDown),
                );
            }
            let note = if *total > pages.len() {
                backcord_iced_kit::i18n::t(format!(
                    "Pages 1–{} of {total}: save it to read the rest.",
                    pages.len()
                ))
            } else {
                backcord_iced_kit::i18n::t(format!("{total} pages"))
            };
            return column![
                iced::widget::scrollable(shown).height(520.0),
                text(note).size(12).color(theme.muted),
            ]
            .spacing(6)
            .into();
        }
    };
    // Up to its hundredth line; the highlighter reads only those.
    let end = text_shown
        .match_indices('\n')
        .nth(PREVIEW_LINES - 1)
        .map_or(text_shown.len(), |(at, _)| at);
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
                vertical: Default::default(),
                horizontal: Default::default(),
            })
            .height((lines.min(15) as f32 * 18.0 + 16.0 + 10.0).min(296.0))
    ];
    if cut || end < text_shown.len() {
        body = body.push(
            text(backcord_iced_kit::i18n::tr(
                "The file goes on: save it to read the rest.",
            ))
            .size(12)
            .color(theme.muted),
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
