//! Emoji and Stickers: the server's emoji in two framed tables, each
//! renamed in place or deleted at once, and Emoji Studio's dialog with the
//! picture at the sizes chat shows it; the stickers on Discord's four boost
//! cards, each edited or deleted, and the sticker form. Soundboard shares
//! the boosts' banner and the related emoji's field. What each holds, and what
//! this account may change ([`ExpressionRules`]), is the core's.

use crate::widgets::scroll_view;
use backcord_core::emoji::table as emojis;
use backcord_core::{
    application::{
        Action, EmojiInput, EmojiPage, ExpressionRules, LEVEL_BOOSTS, ServerSettings, SettingsPage,
        StickerCard, StickerInput, StickersPage,
    },
    chat::{ServerEmoji, ServerPicture, ServerSticker},
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Background, Border, Color, Element, Length, Padding, Size, Task,
    widget::{Space, button, column, container, mouse_area, row, stack, text, text_input, tooltip},
};

use super::View;
use super::{Event as Settings, Screen, message, moderation::face, near_end::NearEnd};
use crate::{
    app::Message,
    controls::{self, Kind, action, lights},
    ctx::{Cx, Request},
    dialog,
    elide::elide,
    fonts::{MEDIUM, SEMIBOLD},
    form,
    media::{Fit, Shot},
    pictures::Icon,
    style::{corners, edge, faded, hex, rounded},
    sync::Scroll,
    widgets::{Hover, Pan, Rows, Wrap},
};

/// Emoji's rows: a table's heading, whose strip of columns' names is so
/// tall, the room over the second table, and an emoji.
const HEADING_ROW: f32 = 92.0;
const COLUMNS: f32 = 36.0;
const TABLE_GAP: f32 = 48.0;
const EMOJI_ROW: f32 = 64.0;
/// How far in the columns' names and the emoji are, and a table's corners.
const HEADING_SIDE: f32 = 16.0;
const EMOJI_SIDE: f32 = 24.0;
const TABLE_RADIUS: f32 = 8.0;
/// The image column and the emoji in it, an uploader's avatar, and the
/// delete button with its glyph.
const IMAGE_COLUMN: f32 = 60.0;
const EMOJI: f32 = 32.0;
const UPLOADER: f32 = 20.0;
const BUTTON: f32 = 32.0;
const BUTTON_GLYPH: u32 = 16;
/// How much of the page's ground covers an emoji past the server's slots,
/// or a sticker past its level.
const UNAVAILABLE: f32 = 0.6;
/// A sticker's tile, five to a row, the picture on it with its name and
/// uploader under it, and the gap between tiles, over which the tile's
/// round buttons reach.
const TILE_WIDTH: f32 = 116.0;
const TILE_HEIGHT: f32 = 140.0;
const TILE_GAP: f32 = 10.0;
const TILES: usize = 5;
const STICKER: f32 = 72.0;
const NAME_BAND: f32 = 18.0;
const UPLOADER_BAND: f32 = 18.0;
const STICKER_UPLOADER: f32 = 16.0;
const TILE_BUTTON: f32 = 24.0;
const TILE_GLYPH: u32 = 14;
/// A card's level icon, a locked card's lock, and its picture without a
/// sticker.
const LEVEL_ICON: u32 = 32;
const LOCK: u32 = 24;
const NO_STICKER: u32 = 56;
/// A boost banner's height, its button's, and its gradient's ends, which
/// are Discord's boosting colours in every theme.
const BANNER: f32 = 72.0;
const BANNER_ICON: u32 = 40;
const BOOST_BLUE: u32 = 0x34_42_d9;
const BOOST_PURPLE: u32 = 0xb3_77_f3;
/// The dialogs' widths; Emoji Studio's square and the column beside it,
/// with the sizes the new emoji shows at; the sticker's preview.
const EMOJI_DIALOG: f32 = 640.0;
const STICKER_DIALOG: f32 = 520.0;
const EMOJI_STAGE: f32 = 256.0;
const EMOJI_ASIDE: f32 = 240.0;
const EMOJI_LARGE: f32 = 48.0;
const EMOJI_REACTION: f32 = 20.0;
const EMOJI_PREVIEW: f32 = 96.0;
const STUDIO_TOOL: f32 = 32.0;
const STICKER_STAGE: f32 = 214.0;
const PREVIEW: f32 = 160.0;
/// The related emoji's field, as tall as the text ones, and its emoji.
const FIELD: f32 = 40.0;
const FIELD_EMOJI: f32 = 22.0;
/// Discord's help on boosting a server, and on making stickers.
const BOOST_HELP: &str = "https://support.discord.com/hc/articles/360028038352";
const STICKER_HELP: &str = "https://support.discord.com/hc/articles/4403089981975";
/// How long Undo can put back an emoji or a sticker just deleted, before
/// it's deleted on Discord.
const UNDO_FOR: std::time::Duration = std::time::Duration::from_secs(6);
/// Upload Emoji's name field, which takes the keys when the dialog opens.
pub(super) const EMOJI_NAME: &str = "emoji-upload-name";

/// Emoji's own while it shows: an emoji's name being written in its row,
/// and which part of the list is in view.
#[derive(Default)]
pub struct Local {
    renaming: Option<(String, String)>,
    /// The part of the tables their lines were last built for.
    scroll: Option<Scroll>,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// An emoji's name typed in its row, by its id.
    Rename(String, String),
    /// Enter in an emoji's row, or a click beside it: the name written goes
    /// to Discord, as Discord's field sends it when it loses the keys.
    Renamed,
    Scrolled(Scroll),
}

fn local_event(event: Event) -> Message {
    message(Settings::ExpressionLocal(event))
}

fn emoji(input: EmojiInput) -> Message {
    message(Settings::Emoji(input))
}

fn sticker(input: StickerInput) -> Message {
    message(Settings::Sticker(input))
}

/// A row of Emoji's list.
enum Line<'a> {
    Heading {
        title: &'static str,
        free: usize,
        /// It has emoji, so the columns' names.
        filled: bool,
        /// The room over it, from the table before.
        above: f32,
    },
    Emoji {
        emoji: &'a ServerEmoji,
        /// The table's last, over its foot.
        last: bool,
    },
    /// A table's None, by its heading.
    Empty(&'static str),
}

impl Line<'_> {
    fn height(&self) -> f32 {
        match self {
            Line::Heading { above, filled, .. } => {
                HEADING_ROW + above - if *filled { 0.0 } else { COLUMNS }
            }
            Line::Emoji { .. } | Line::Empty(_) => EMOJI_ROW,
        }
    }
}

/// Emoji's list: each table's heading, then its emoji newest first, or None;
/// nothing for a server without any.
fn lines(page: &EmojiPage) -> Vec<Line<'_>> {
    let mut lines = Vec::new();
    if page.emojis.is_empty() {
        return lines;
    }
    for (animated, title) in [
        (false, backcord_iced_kit::i18n::tr("Emoji")),
        (true, backcord_iced_kit::i18n::tr("Animated Emoji")),
    ] {
        let mut listed = page
            .emojis
            .iter()
            .rev()
            .filter(|emoji| emoji.animated == animated)
            .peekable();
        let filled = listed.peek().is_some();
        lines.push(Line::Heading {
            title,
            free: page.free(animated),
            filled,
            above: if animated { TABLE_GAP } else { 0.0 },
        });
        while let Some(emoji) = listed.next() {
            lines.push(Line::Emoji {
                emoji,
                last: listed.peek().is_none(),
            });
        }
        if !filled {
            lines.push(Line::Empty(title));
        }
    }
    lines
}

/// Where each line starts, and the list's height.
fn tops(lines: &[Line<'_>]) -> (Vec<f32>, f32) {
    let mut top = 0.0;
    let tops = lines
        .iter()
        .map(|line| {
            let at = top;
            top += line.height();
            at
        })
        .collect();
    (tops, top)
}

/// The lines in view, and a viewport's height beyond either side. A list
/// grown short enough to fit reports no scroll, so one scrolled further
/// than its lines reach is at their end.
fn in_view(tops: &[f32], scroll: Option<Scroll>, height: f32) -> (usize, usize) {
    let scroll = scroll.unwrap_or(Scroll::new(height));
    let offset = scroll.offset.min(tops.last().copied().unwrap_or(0.0));
    let from = offset - scroll.height;
    let to = offset + scroll.height * 2.0;
    let first = tops.partition_point(|top| *top <= from).saturating_sub(1);
    let last = tops.partition_point(|top| *top < to);
    (first.min(last), last)
}

/// The pictures of the emoji in view, and their uploaders'.
pub fn emoji_pictures(page: &EmojiPage, local: &Local, height: f32) -> Vec<String> {
    let lines = lines(page);
    let (tops, _) = tops(&lines);
    let (first, last) = in_view(&tops, local.scroll, height);
    let mut urls = Vec::new();
    for line in &lines[first..last] {
        if let Line::Emoji { emoji: listed, .. } = line {
            urls.push(listed.picture.clone());
            urls.extend(listed.user.as_ref().map(|user| user.avatar.clone()));
        }
    }
    urls.retain(|url| !url.is_empty());
    urls
}

/// The stickers' pictures and their uploaders': at most a few dozen, on
/// their cards; and the form's related emoji, a custom one's.
pub fn sticker_pictures(page: &StickersPage) -> Vec<String> {
    let related = page
        .draft
        .as_ref()
        .and_then(|draft| custom(&draft.form.tags));
    page.stickers
        .iter()
        .flat_map(|listed| {
            [
                listed.picture.clone(),
                listed.user.as_ref().map(|user| user.avatar.clone()),
            ]
        })
        .flatten()
        .chain(related.and_then(backcord_core::discord::emoji_picture))
        .filter(|url| !url.is_empty())
        .collect()
}

/// A related emoji as a sticker keeps it, from the emoji picker's key: a
/// custom one's id, a Unicode one itself.
pub(super) fn tag_of(key: String) -> String {
    match key.rsplit_once(':').and_then(|(_, id)| custom(id)) {
        Some(id) => id.to_owned(),
        None => key,
    }
}

/// The custom emoji a sticker's related emoji is, by its id.
fn custom(tag: &str) -> Option<&str> {
    (!tag.is_empty() && tag.bytes().all(|byte| byte.is_ascii_digit())).then_some(tag)
}

/// The fill of Discord's boost cards, blue to purple.
fn boost_fill() -> Background {
    Background::Gradient(
        iced::gradient::Linear::new(iced::Degrees(90.0))
            .add_stop(0.0, hex(BOOST_BLUE))
            .add_stop(1.0, hex(BOOST_PURPLE))
            .into(),
    )
}

/// `content` in its table's frame: its sides, and under the last row its
/// foot, whose corners are round.
fn framed<'a>(
    theme: &crate::theme::Theme,
    content: Element<'a, Message>,
    last: bool,
) -> Element<'a, Message> {
    let (line, page) = (theme.line, theme.chat);
    if !last {
        return row![
            controls::bar(line, 1, Length::Fill),
            container(content).width(Length::Fill),
            controls::bar(line, 1, Length::Fill),
        ]
        .height(EMOJI_ROW)
        .into();
    }
    stack![
        container(content)
            .width(Length::Fill)
            .height(EMOJI_ROW)
            .style(move |_| container::Style {
                border: edge(line, corners([0.0, 0.0, TABLE_RADIUS, TABLE_RADIUS])),
                ..Default::default()
            }),
        // The edge's own top line, which the row before has already.
        container(controls::bar(page, Length::Fill, 1)).padding([0, 1]),
    ]
    .into()
}

/// The field that takes the keys while Upload Emoji's dialog shows.
pub(super) fn dialog_field(page: &EmojiPage) -> Option<&'static str> {
    page.upload.as_ref().map(|_| EMOJI_NAME)
}

/// How many slots are left, in Discord's words.
fn slots(free: usize) -> String {
    match free {
        0 => backcord_iced_kit::i18n::tr("no slots available").to_owned(),
        1 => backcord_iced_kit::i18n::tr("1 slot available").to_owned(),
        free => backcord_iced_kit::i18n::t(format!("{free} slots available")),
    }
}

/// `words` that open a `page` of Discord's help.
fn link<'a>(
    theme: &crate::theme::Theme,
    words: &'static str,
    page: &'static str,
) -> Element<'a, Message> {
    crate::widgets::press::key_button(
        words,
        theme.text,
        4.0,
        Some(message(Settings::Help(page))),
        button(text(words).size(14))
            .padding(0)
            .on_press(message(Settings::Help(page)))
            .style(controls::ink_style(theme.link, theme.text)),
    )
}

/// An error under a dialog's fields.
fn error_text<'a>(theme: &crate::theme::Theme, error: &'a str) -> Element<'a, Message> {
    form::error(theme, backcord_iced_kit::i18n::t(error)).into()
}

impl Screen {
    /// What Emoji's own controls did: a name written in a row goes to
    /// Discord on Enter, on a click beside it, or once another row's is
    /// written (and as the settings' other controls are used:
    /// [`Screen::rename_written`]).
    pub(super) fn expressions_local(&mut self, event: Event, cx: &mut Cx<'_>) -> Task<Message> {
        let local = &mut self.expressions;
        let renamed = match event {
            Event::Rename(id, name) => {
                let earlier = local.renaming.take().filter(|(renamed, _)| *renamed != id);
                local.renaming = Some((id, name));
                earlier
            }
            Event::Renamed => local.renaming.take(),
            Event::Scrolled(scroll) => {
                local.scroll = Some(scroll);
                cx.request(Request::Ask);
                return Task::none();
            }
        };
        match renamed {
            Some((id, name)) => self.update(Settings::Emoji(EmojiInput::Rename { id, name }), cx),
            None => Task::none(),
        }
    }

    /// A name being written in a row goes to Discord as the keys leave it
    /// for another of the settings' controls: another page, an emoji's
    /// own buttons, closing the settings. A rename on its way is the
    /// earlier row's, sent as the keys went to this one, whose name is
    /// still being written.
    pub(super) fn rename_written(&mut self, event: &Settings, cx: &mut Cx<'_>) {
        let leaves = match event {
            Settings::Emoji(EmojiInput::Rename { .. } | EmojiInput::DeleteHeld(_)) => false,
            Settings::Section(_)
            | Settings::Close
            | Settings::DeleteServer
            | Settings::AppDirectory
            | Settings::Emoji(_) => true,
            _ => false,
        };
        if let Some((id, name)) = leaves.then(|| self.expressions.renaming.take()).flatten() {
            cx.dispatch(Action::Emoji(EmojiInput::Rename { id, name }));
        }
    }
}

/// Deletes an emoji or a sticker, which Undo can put back till its
/// seconds pass.
pub(super) fn delete(delete: Action, cx: &mut Cx<'_>) -> Task<Message> {
    cx.dispatch(delete);
    let core = cx.state().server_settings.as_ref();
    let over = match core.and_then(|core| core.page.as_ref()) {
        Some(SettingsPage::Emoji(page)) => page
            .held
            .as_ref()
            .map(|held| emoji(EmojiInput::DeleteHeld(held.since))),
        Some(SettingsPage::Stickers(page)) => page
            .held
            .as_ref()
            .map(|held| sticker(StickerInput::DeleteHeld(held.since))),
        _ => None,
    };
    match over {
        Some(over) => crate::after(UNDO_FOR, over),
        None => Task::none(),
    }
}

impl<'a> View<'a> {
    /// The bar over the page's foot while Undo can put back the emoji or
    /// sticker deleted last.
    pub(super) fn deleted_bar(self, core: &'a ServerSettings) -> Option<Element<'a, Message>> {
        let (name, undo) = match core.page.as_ref()? {
            SettingsPage::Emoji(page) => (&page.held.as_ref()?.item.name, emoji(EmojiInput::Undo)),
            SettingsPage::Stickers(page) => (
                &page.held.as_ref()?.item.form.name,
                sticker(StickerInput::Undo),
            ),
            _ => return None,
        };
        let theme = self.cx.look.theme;
        let raised = theme.raised;
        let bar = row![
            text(tr("Deleted")).size(14).color(theme.secondary),
            column![elide(name.as_str()).size(14).color(theme.text)].width(Length::Fill),
            action(theme, tr("Undo"), Kind::Primary, Some(undo)),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        Some(
            container(bar)
                .padding(12)
                .width(Length::Fill)
                .style(move |_| rounded(raised, 8))
                .into(),
        )
    }

    /// Discord's banner on boosting: its gem, what a boost brings, and a
    /// button that opens Server Boost.
    pub(super) fn boost_banner(
        self,
        title: impl text::IntoFragment<'a>,
        words: impl text::IntoFragment<'a>,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        container(
            row![
                self.cx.look.glyph(Icon::Gem, BANNER_ICON, Color::WHITE),
                column![
                    text(title).size(18).font(SEMIBOLD).color(Color::WHITE),
                    text(words).size(14).color(Color::WHITE),
                ]
                .spacing(2)
                .width(Length::Fill),
                action(
                    theme,
                    tr("Boost Server"),
                    Kind::Plain,
                    Some(message(Settings::BoostServer)),
                ),
            ]
            .spacing(form::GAP)
            .align_y(Alignment::Center),
        )
        .padding([0, 16])
        .width(Length::Fill)
        .center_y(BANNER)
        .style(|_| container::Style {
            background: Some(boost_fill()),
            border: crate::style::round(8),
            ..Default::default()
        })
        .into()
    }

    /// Emoji: what may be uploaded, the boosts' banner once a kind is full,
    /// Upload Emoji while a slot is free, and the two tables, or Discord's
    /// words while there are none.
    pub(super) fn emoji_page(
        self,
        core: &'a ServerSettings,
        page: &'a EmojiPage,
        screen: &'a Screen,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let rules = self.cx.app.expression_rules(&core.server);
        let mut parts = column![
            column![
                form::headline(theme, tr("Emoji")),
                text(t(format!(
                    "Add up to {} custom emoji that anyone can use in this server. Animated GIF emoji may be used by members with Discord Nitro.",
                    page.slots()
                )))
                .size(16)
                .color(theme.text),
            ]
            .spacing(4),
        ]
        .spacing(20)
        .width(Length::Fill);
        let (still, moving) = (page.free(false), page.free(true));
        let level = page.settings.premium_tier;
        if level < 3 && still.min(moving) == 0 {
            parts = parts.push(self.boost_banner(
                tr("Get Boosted"),
                t(format!(
                    "Boost your server to Level {} to unlock more emoji slots!",
                    level + 1
                )),
            ));
        }
        if (rules.manage || rules.create) && still.max(moving) > 0 {
            parts = parts
                .push(
                    column![
                        row![action(
                            theme,
                            tr("Upload Emoji"),
                            Kind::Primary,
                            (core.reading.is_none() && page.upload.is_none())
                                .then(|| message(Settings::Pick(ServerPicture::Emoji))),
                        )],
                        text(tr(
                            "Upload Emoji opens one picture in the editor. The emoji is named using the file name."
                        ))
                        .size(12)
                        .color(theme.secondary),
                    ]
                    .spacing(24),
                )
                .push(form::rule(theme));
        }
        let lines = lines(page);
        if lines.is_empty() {
            return parts
                .push(
                    column![
                        text(tr("No Emoji"))
                            .size(20)
                            .font(SEMIBOLD)
                            .color(theme.muted),
                        text(tr("Get the party started by uploading an emoji"))
                            .size(16)
                            .color(theme.muted),
                    ]
                    .spacing(8),
                )
                .into();
        }
        let local = &screen.expressions;
        let (tops, total) = tops(&lines);
        let (first, last) = in_view(&tops, local.scroll, self.cx.look.window.height);
        let mut rows = Rows::new(total);
        for (index, line) in lines.iter().enumerate().take(last).skip(first) {
            let (key, view) = match line {
                Line::Heading {
                    title,
                    free,
                    filled,
                    above,
                } => (
                    crate::app::key(title),
                    self.emoji_heading(title, *free, *filled, *above),
                ),
                Line::Emoji { emoji, last } => (
                    crate::app::key(&emoji.id),
                    framed(theme, self.emoji_row(emoji, *last, &rules, local), *last),
                ),
                Line::Empty(title) => (
                    crate::app::key(&format!("none {title}")),
                    container(text(tr("None")).size(20).font(SEMIBOLD).color(theme.text))
                        .center_x(Length::Fill)
                        .center_y(EMOJI_ROW)
                        .into(),
                ),
            };
            rows.push(key, tops[index], line.height(), view);
        }
        // The page scrolls as one, and the tables tell where they are in it.
        let built = local
            .scroll
            .unwrap_or(Scroll::new(self.cx.look.window.height));
        let near = NearEnd::new(built, |part| {
            Settings::ExpressionLocal(Event::Scrolled(part))
        })
        .slack(built.height / 2.0);
        let list = scroll_view(parts.push(Wrap::new(rows, near))).height(Length::Fill);
        // A click beside a name being written sends it, as Discord's field
        // does when it loses the keys.
        mouse_area(list)
            .on_press(local_event(Event::Renamed))
            .into()
    }

    /// A table's heading: its name, the slots left under it, then, when it
    /// has emoji, the columns' names on the strip that starts its frame.
    fn emoji_heading(
        self,
        title: &'a str,
        free: usize,
        filled: bool,
        above: f32,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let ink = theme.text;
        let name = move |name: &'a str| text(name).size(14).font(SEMIBOLD).color(ink);
        let (ground, line) = (theme.wash(0.04), theme.line);
        let strip: Option<Element<'a, Message>> = filled.then(|| {
            container(
                row![
                    container(name(tr("Image"))).width(IMAGE_COLUMN),
                    container(name(tr("Name"))).width(Length::Fill),
                    container(name(tr("Uploaded By"))).width(Length::Fill),
                    Space::new().width(BUTTON),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding([0.0, HEADING_SIDE])
            .width(Length::Fill)
            .center_y(COLUMNS)
            .style(move |_| container::Style {
                background: Some(ground.into()),
                border: edge(line, corners([TABLE_RADIUS, TABLE_RADIUS, 0.0, 0.0])),
                ..Default::default()
            })
            .into()
        });
        column![
            text(title).size(16).font(MEDIUM).color(theme.text),
            text(slots(free)).size(14).color(theme.secondary),
            // The spare height goes between the title and the columns' names.
            Space::new().height(Length::Fill),
        ]
        .push(strip)
        .spacing(2)
        .padding(Padding {
            top: above,
            ..Padding::ZERO
        })
        .height(HEADING_ROW + above - if filled { 0.0 } else { COLUMNS })
        .into()
    }

    /// An emoji: its picture, its name between colons (a field where this
    /// account may change it, which shows its ground under the pointer or
    /// while it has the keys), who uploaded it, and Delete under the
    /// pointer; a line under it but the table's `last`.
    fn emoji_row(
        self,
        listed: &'a ServerEmoji,
        last: bool,
        rules: &ExpressionRules<'_>,
        local: &'a Local,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let uploader = listed.user.as_ref();
        let may_change = rules.may_change(uploader.map(|user| user.id.as_str()));
        let picture = self.cx.shot(
            Shot::new(
                self.cx.state.pictures.get(&listed.picture),
                Size::new(EMOJI, EMOJI),
            )
            .fit(Fit::Contain)
            .bare(),
        );
        let picture: Element<'a, Message> = if listed.available {
            picture
        } else {
            let cover = faded(theme.chat, UNAVAILABLE);
            tooltip(
                stack![
                    picture,
                    container(Space::new())
                        .width(EMOJI)
                        .height(EMOJI)
                        .style(move |_| rounded(cover, 0)),
                ],
                controls::tip(theme, tr("Requires higher Server Boost Level")),
                tooltip::Position::Top,
            )
            .into()
        };
        let name: Element<'a, Message> = if may_change {
            let shown = match &local.renaming {
                Some((id, typed)) if *id == listed.id => typed.as_str(),
                _ => listed.name.as_str(),
            };
            let id = listed.id.clone();
            let field = crate::controls::field_style(theme, theme.sunken, true);
            // About as wide as the name, so its last colon follows it.
            let width = (shown.chars().count() as f32 * 9.5 + 20.0).clamp(48.0, 240.0);
            text_input("", shown)
                .id(iced::widget::Id::from(format!("emoji-name-{}", listed.id)))
                .on_input(move |name| local_event(Event::Rename(id.clone(), name)))
                .on_submit(local_event(Event::Renamed))
                .size(16)
                .padding([6, 4])
                .width(width)
                .style(move |look, status| {
                    let lit = matches!(
                        status,
                        text_input::Status::Focused { .. } | text_input::Status::Hovered
                    );
                    let style = field(look, status);
                    if lit {
                        style
                    } else {
                        text_input::Style {
                            background: Color::TRANSPARENT.into(),
                            border: Border::default(),
                            ..style
                        }
                    }
                })
                .into()
        } else {
            elide(listed.name.as_str())
                .size(16)
                .color(theme.text)
                .into()
        };
        let muted = theme.muted;
        let colon = move || text(":").size(16).color(muted);
        let name = row![colon(), name, colon()]
            .spacing(1)
            .align_y(Alignment::Center);
        let by: Option<Element<'a, Message>> = uploader.map(|user| {
            let under: Option<Element<'a, Message>> = user
                .username
                .as_deref()
                .map(|username| elide(username).size(12).color(theme.muted).into());
            row![
                face(self.cx, &user.avatar, &user.name, UPLOADER),
                column![elide(user.name.as_str()).size(14).color(theme.text)]
                    .push(under)
                    .width(Length::Fill),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into()
        });
        let base = row![
            container(picture).width(IMAGE_COLUMN),
            container(name).width(Length::Fill).clip(true),
            column![].push(by).width(Length::Fill),
            Space::new().width(BUTTON),
        ]
        .spacing(8)
        .height(EMOJI_ROW - 1.0)
        .align_y(Alignment::Center);
        let base = container(column![base].push((!last).then(|| form::rule::<Message>(theme))))
            .padding([0.0, EMOJI_SIDE])
            .height(EMOJI_ROW);
        let delete: Element<'a, Message> = if may_change {
            self.cx
                .look
                .icon_button(
                    Icon::Trash,
                    tr("Delete Emoji"),
                    Some(emoji(EmojiInput::Delete(listed.id.clone()))),
                )
                .size(BUTTON, BUTTON_GLYPH)
                .danger(Some(theme.raised))
                .into()
        } else {
            Space::new().into()
        };
        // Under the pointer the row lightens, a little wider than its line.
        let lit = theme.wash(0.04);
        let over = container(
            container(delete)
                .padding([0.0, EMOJI_SIDE - 4.0])
                .align_right(Length::Fill)
                .center_y(EMOJI_ROW - 1.0)
                .style(move |_| rounded(lit, 5)),
        )
        .padding([0, 4]);
        Hover::new(base, over).into()
    }

    /// Emoji Studio: the picture in its square with the tools that frame it,
    /// and beside it the new emoji at the sizes chat shows it, its name (as
    /// Discord makes one of the file's), what went wrong, and Finish.
    pub(super) fn emoji_dialog(self, page: &'a EmojiPage) -> Option<Element<'a, Message>> {
        let upload = page.upload.as_ref()?;
        let theme = self.cx.look.theme;
        let saving = upload.saving;
        let preview = upload.picture.as_ref().map(|picture| &picture.preview);
        let shot = |side: f32| {
            self.cx.shot(
                Shot::new(preview, Size::new(side, side))
                    .fit(Fit::Contain)
                    .bare(),
            )
        };
        // The picture is dragged in the square, and what's shown is what's
        // sent.
        let studio = upload.source();
        let square: Element<'a, Message> = if studio.is_some() && !saving {
            Pan::new(shot(EMOJI_STAGE), |dx, dy| {
                emoji(EmojiInput::Pan((dx * 1000.0) as i32, (dy * 1000.0) as i32))
            })
            .into()
        } else {
            shot(EMOJI_STAGE)
        };
        let (sunken, line, accent) = (theme.sunken, theme.line, theme.accent);
        // The square cut, in Emoji Studio's white frame.
        let square = container(square).padding(2).style(|_| container::Style {
            border: Border {
                color: Color::WHITE,
                width: 2.0,
                radius: 2.0.into(),
            },
            ..Default::default()
        });
        let mut stage = column![
            container(square)
                .center_x(Length::Fill)
                .padding(12)
                .style(move |_| rounded(sunken, 8)),
        ]
        .spacing(12)
        .width(Length::Fill);
        if let Some(source) = studio {
            let least = source.min_zoom();
            let span = backcord_core::emoji_studio::MAX_ZOOM - least;
            let tool = |icon: Icon, label: &'static str, press: EmojiInput| {
                self.cx
                    .look
                    .icon_button(icon, tr(label), (!saving).then(|| emoji(press)))
                    .size(STUDIO_TOOL, 20)
            };
            stage = stage.push(
                row![
                    tool(Icon::Rotate, "Rotate", EmojiInput::Rotate),
                    tool(Icon::Flip, "Flip", EmojiInput::Flip),
                    tool(Icon::ZoomOut, "Zoom out", EmojiInput::ZoomBy(-250)),
                    container(
                        controls::slider(tr("Zoom"), upload.zoom_percent(), 100, move |percent| {
                            let zoom = least + span * percent as f32 / 100.0;
                            emoji(EmojiInput::Zoom((zoom * 1000.0).round() as u32))
                        })
                        .step(1)
                        .shown(format!("{}%", (upload.framing.zoom * 100.0).round() as u32))
                        .view(theme),
                    )
                    .width(Length::Fill),
                    tool(Icon::ZoomIn, "Zoom in", EmojiInput::ZoomBy(250)),
                    tool(Icon::Restore, "Reset all edits", EmojiInput::Reset),
                ]
                .spacing(4)
                .align_y(Alignment::Center),
            );
        }
        // A message's reaction, and an emoji alone in a message.
        let tile = |shown: Element<'a, Message>| {
            container(shown)
                .center_x(Length::Fill)
                .center_y(EMOJI_PREVIEW)
                .style(move |_| rounded(sunken, 8))
        };
        let reaction = container(
            row![
                shot(EMOJI_REACTION),
                text("6").size(14).font(MEDIUM).color(theme.text),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .padding([4, 8])
        .style(move |_| container::Style {
            background: Some(faded(accent, 0.15).into()),
            border: edge(accent, 8.0),
            ..Default::default()
        });
        let may_finish = upload.picture.is_some() && upload.name.chars().count() >= 2 && !saving;
        let mut field = form::entry(theme, EMOJI_NAME, "", &upload.name);
        if !saving {
            field = field
                .on_input(|name| emoji(EmojiInput::Name(name)))
                .on_submit(emoji(EmojiInput::Finish));
        }
        let mut aside = column![
            form::group([
                form::label(theme, tr("Preview")),
                row![tile(reaction.into()), tile(shot(EMOJI_LARGE))]
                    .spacing(form::TIGHT)
                    .into(),
            ]),
            form::group([form::label(theme, tr("Emoji name")), field.into()]),
        ]
        .spacing(form::GAP)
        .width(EMOJI_ASIDE);
        if let Some(error) = &upload.error {
            aside = aside.push(error_text(theme, error));
        }
        aside = aside.push(
            action(
                theme,
                if saving {
                    tr("Uploading...")
                } else {
                    tr("Finish")
                },
                Kind::Primary,
                may_finish.then(|| emoji(EmojiInput::Finish)),
            )
            .wide(40.0),
        );
        let body = column![
            row![
                text(tr("Add Emoji"))
                    .size(20)
                    .font(SEMIBOLD)
                    .color(theme.text)
                    .width(Length::Fill),
                self.cx
                    .look
                    .icon_button(
                        Icon::X,
                        tr("Close"),
                        (!saving).then(|| emoji(EmojiInput::Cancel)),
                    )
                    .size(BUTTON, 20),
            ]
            .align_y(Alignment::Center),
            row![stage, controls::bar(line, 1, EMOJI_STAGE), aside].spacing(form::GAP),
        ]
        .spacing(form::GAP)
        .padding(24);
        let outside = if saving {
            Message::Nothing
        } else {
            emoji(EmojiInput::Cancel)
        };
        Some(dialog::panel(
            theme,
            body.into(),
            EMOJI_DIALOG,
            None,
            outside,
        ))
    }

    /// Stickers: a word on boosting where Discord has it, what may be
    /// uploaded, then its four cards.
    pub(super) fn stickers_page(
        self,
        core: &'a ServerSettings,
        page: &'a StickersPage,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let rules = self.cx.app.expression_rules(&core.server);
        let may_upload = (rules.manage || rules.create) && !page.full();
        let mut parts = vec![form::headline(theme, tr("Stickers"))];
        let (level, count, slots) = (page.level(), page.stickers.len(), page.slots());
        if level == 0 && count == 0 {
            parts.push(self.sticker_upsell());
        } else {
            if let Some(more) = page.next_slots().filter(|_| page.full()) {
                let next = level + 1;
                parts.push(if count > slots {
                    self.boost_banner(
                        t(format!("Level {next} stickers lost")),
                        t(format!(
                            "Boost your server to Level {next} to unlock your stickers!"
                        )),
                    )
                } else {
                    self.boost_banner(
                        tr("Get Boosted"),
                        t(format!(
                            "Boost your server to Level {next} to unlock {more} more sticker slots!"
                        )),
                    )
                });
            }
            parts.push(form::group([
                form::label(theme, tr("Upload Instructions")),
                form::note_in(
                    tr(
                        "Stickers can be static (JPG, PNG) or animated (APNG, GIF). Stickers must be exactly 320 x 320 pixels and no larger than 512 KB. We will automatically resize static JPG, PNG and animated GIF stickers for you.",
                    ),
                    theme.text,
                ),
                row![
                    text(tr("Tips on making custom stickers:"))
                        .size(14)
                        .color(theme.text),
                    link(theme, tr("Help Center"), STICKER_HELP),
                ]
                .spacing(4)
                .into(),
            ]));
        }
        parts.push(container(form::rule(theme)).padding([8, 0]).into());
        parts.push(
            column(
                page.cards()
                    .iter()
                    .map(|card| self.sticker_card(page, card, &rules, may_upload)),
            )
            .spacing(24)
            .width(Length::Fill)
            .into(),
        );
        form::page(parts)
    }

    /// Discord's card on boosting, over a server's Stickers while it has
    /// neither a level nor a sticker.
    fn sticker_upsell(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        container(
            column![
                self.cx.look.glyph(Icon::Gem, NO_STICKER, Color::WHITE),
                text(tr("Get Boosted"))
                    .size(24)
                    .font(SEMIBOLD)
                    .color(Color::WHITE),
                container(
                    text(tr(
                        "Enjoy more stickers and other perks by boosting your server to Level 1. Each Level unlocks more sticker slots and new benefits for everyone."
                    ))
                    .size(16)
                    .color(Color::WHITE)
                    .align_x(Alignment::Center),
                )
                .max_width(400.0),
                row![
                    action(
                        theme,
                        tr("Boost Server"),
                        Kind::Plain,
                        Some(message(Settings::BoostServer)),
                    ),
                    action(
                        theme,
                        tr("Learn More"),
                        Kind::Plain,
                        Some(message(Settings::Help(BOOST_HELP))),
                    ),
                ]
                .spacing(form::TIGHT),
            ]
            .spacing(form::GAP)
            .align_x(Alignment::Center),
        )
        .center_x(Length::Fill)
        .padding([40, 16])
        .style(|_| container::Style {
            background: Some(boost_fill()),
            border: crate::style::round(8),
            ..Default::default()
        })
        .into()
    }

    /// A boost level's card: its icon and name over its slots, Upload
    /// Sticker where the next one goes, or the boosts it takes with a lock;
    /// then its stickers with the row's empty slots, or what it holds.
    fn sticker_card(
        self,
        page: &'a StickersPage,
        card: &StickerCard<'a>,
        rules: &ExpressionRules<'_>,
        may_upload: bool,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let adds = card.next && may_upload;
        let title = match card.level {
            0 => tr("Free Slots").to_owned(),
            level => t(format!("Level {level}")),
        };
        let free = card.slots.saturating_sub(card.stickers.len());
        let left: Option<Element<'a, Message>> = card.unlocked.then(|| {
            let word = if card.slots == 1 { "slot" } else { "slots" };
            text(t(format!("{free} of {} {word} available", card.slots)))
                .size(12)
                .color(theme.secondary)
                .into()
        });
        let icon: Option<Element<'a, Message>> = (card.level > 0).then(|| {
            let ink = if card.unlocked {
                crate::style::seen(theme, crate::members::BOOST)
            } else {
                theme.muted
            };
            self.cx.look.glyph(Icon::Gem, LEVEL_ICON, ink).into()
        });
        let end: Option<Element<'a, Message>> = if !card.unlocked {
            Some(
                row![
                    text(t(format!("{} Boosts", LEVEL_BOOSTS[card.level])))
                        .size(16)
                        .color(theme.text),
                    self.cx.look.glyph(Icon::Lock, LOCK, theme.muted),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .into(),
            )
        } else {
            adds.then(|| {
                action(
                    theme,
                    tr("Upload Sticker"),
                    Kind::Primary,
                    Some(sticker(StickerInput::Upload)),
                )
                .into()
            })
        };
        let head = row![]
            .push(icon)
            .push(
                column![text(title).size(16).font(SEMIBOLD).color(theme.text)]
                    .push(left)
                    .spacing(2)
                    .width(Length::Fill),
            )
            .push(end)
            .spacing(form::GAP)
            .align_y(Alignment::Center);
        let shade = if card.unlocked {
            Color::TRANSPARENT
        } else {
            theme.wash(0.03)
        };
        let head = container(head)
            .padding(16)
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(shade.into()),
                border: crate::style::round(corners([8.0, 8.0, 0.0, 0.0])),
                ..Default::default()
            });
        let body: Element<'a, Message> = if !card.stickers.is_empty() || adds {
            let mut tiles = row![].spacing(TILE_GAP);
            for listed in card.stickers {
                tiles = tiles.push(self.sticker_tile(listed, card.unlocked, rules));
            }
            if adds {
                let empty = (TILES - card.stickers.len() % TILES).min(free);
                for _ in 0..empty {
                    tiles = tiles.push(self.empty_slot());
                }
            }
            tiles.wrap().vertical_spacing(TILE_GAP).into()
        } else if card.unlocked {
            container(
                text(tr(
                    "Upload more stickers to make use of this unlocked level.",
                ))
                .size(16)
                .color(theme.secondary),
            )
            .center_x(Length::Fill)
            .padding([16, 0])
            .into()
        } else {
            let more = card.slots;
            container(
                column![
                    self.cx.look.glyph(Icon::Sticker, NO_STICKER, theme.muted),
                    text(if card.level == 1 {
                        t(format!("+{more} Sticker Slots"))
                    } else {
                        t(format!(
                            "+{more} Sticker Slots ({} total)",
                            page.up_to(card.level)
                        ))
                    })
                    .size(16)
                    .font(MEDIUM)
                    .color(theme.text),
                    action(
                        theme,
                        tr("Buy Level"),
                        Kind::Plain,
                        Some(message(Settings::BoostServer)),
                    ),
                ]
                .spacing(12)
                .align_x(Alignment::Center),
            )
            .center_x(Length::Fill)
            .into()
        };
        let mut card_view = column![head];
        if !card.unlocked {
            card_view = card_view.push(form::rule(theme));
        }
        let body = container(body).width(Length::Fill).padding(Padding {
            top: if card.unlocked { 0.0 } else { 16.0 },
            right: 16.0,
            bottom: 16.0,
            left: 16.0,
        });
        let (ground, line) = (theme.wash(0.03), theme.line);
        container(card_view.push(body))
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(ground.into()),
                border: edge(line, 8.0),
                ..Default::default()
            })
            .into()
    }

    /// A sticker: its picture, name and uploader, dimmed on a card still
    /// locked, with round Edit and Remove over its corner under the pointer
    /// where this account may change it.
    fn sticker_tile(
        self,
        listed: &'a ServerSticker,
        unlocked: bool,
        rules: &ExpressionRules<'_>,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let picture = listed
            .picture
            .as_ref()
            .and_then(|url| self.cx.state.pictures.get(url));
        // A sticker's glyph stands in until its picture comes, and for good
        // when it can't: one Discord has no picture of, or that failed.
        let picture: Element<'a, Message> = if picture.is_some() {
            self.cx.shot(
                Shot::new(picture, Size::new(STICKER, STICKER))
                    .fit(Fit::Contain)
                    .bare(),
            )
        } else {
            container(self.cx.look.glyph(Icon::Sticker, NO_STICKER, theme.muted))
                .center(STICKER)
                .into()
        };
        let cover: Option<Element<'a, Message>> = (!unlocked).then(|| {
            let cover = faded(theme.chat, UNAVAILABLE);
            container(Space::new())
                .width(STICKER)
                .height(STICKER)
                .style(move |_| rounded(cover, 0))
                .into()
        });
        let by: Option<Element<'a, Message>> = listed.user.as_ref().map(|user| {
            row![
                face(self.cx, &user.avatar, &user.name, STICKER_UPLOADER),
                elide(user.name.as_str()).size(12).color(theme.secondary),
            ]
            .spacing(4)
            .width(Length::Shrink)
            .align_y(Alignment::Center)
            .into()
        });
        let rest = theme.sidebar;
        let base = container(column![
            container(stack![picture].push(cover)).center_x(Length::Fill),
            Space::new().height(8),
            container(
                elide(listed.form.name.as_str())
                    .size(14)
                    .font(MEDIUM)
                    .color(theme.text),
            )
            .center_x(Length::Fill)
            .center_y(NAME_BAND)
            .clip(true),
            container(column![].push(by))
                .center_x(Length::Fill)
                .center_y(UPLOADER_BAND)
                .clip(true),
        ])
        .padding([12, 8])
        .width(TILE_WIDTH)
        .height(TILE_HEIGHT)
        .style(move |_| rounded(rest, 8));
        let mut buttons = column![].spacing(8);
        if rules.may_change(listed.user_id.as_deref()) {
            buttons = buttons
                .push(
                    self.cx
                        .look
                        .icon_button(
                            Icon::Pencil,
                            tr("Edit"),
                            Some(sticker(StickerInput::Edit(listed.id.clone()))),
                        )
                        .size(TILE_BUTTON, TILE_GLYPH)
                        .radius(TILE_BUTTON / 2.0)
                        .fill(theme.raised),
                )
                .push(
                    self.cx
                        .look
                        .icon_button(
                            Icon::X,
                            tr("Remove"),
                            Some(sticker(StickerInput::Delete(listed.id.clone()))),
                        )
                        .size(TILE_BUTTON, TILE_GLYPH)
                        .radius(TILE_BUTTON / 2.0)
                        .ink(theme.danger)
                        .fill(theme.raised),
                );
        }
        // Under the pointer the tile lightens, as Discord's does.
        let lit = theme.wash(0.05);
        let over = container(buttons)
            .padding(4)
            .align_right(TILE_WIDTH)
            .height(TILE_HEIGHT)
            .style(move |_| rounded(lit, 8));
        Hover::new(base, over).into()
    }

    /// A slot still empty beside the last sticker, which opens the form.
    fn empty_slot(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let lit = theme.wash(0.05);
        tooltip(
            crate::widgets::press::key_button(
                tr("Upload a sticker"),
                theme.text,
                8.0,
                Some(sticker(StickerInput::Upload)),
                button(
                    container(self.cx.look.glyph(
                        Icon::StickerSlot,
                        TILE_WIDTH as u32,
                        theme.muted,
                    ))
                    .center(Length::Fill),
                )
                .padding(0)
                .width(TILE_WIDTH)
                .height(TILE_HEIGHT)
                .on_press(sticker(StickerInput::Upload))
                .style(move |_, status| button::Style {
                    background: lights(status).then(|| lit.into()),
                    border: crate::style::round(8),
                    ..Default::default()
                }),
            ),
            controls::tip(theme, tr("Upload a sticker")),
            tooltip::Position::Top,
        )
        .into()
    }

    /// A related emoji's field, in a sticker's form or a sound's: the emoji
    /// chosen, by `tag` (a custom one's id, or a Unicode one or its name),
    /// with an X that takes it off, or Click to Select. It opens the emoji
    /// picker.
    pub(super) fn related_emoji(
        self,
        tag: &str,
        enabled: bool,
        clear: Message,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let tag = tag.trim();
        let known = emojis::get(tag).or_else(|| emojis::get_by_shortcode(tag));
        let (shown, name): (Element<'a, Message>, String) = if tag.is_empty() {
            (
                self.cx.look.glyph(Icon::Smile, 20, theme.muted).into(),
                tr("Click to Select").to_owned(),
            )
        } else if let Some(id) = custom(tag) {
            let name = self
                .cx
                .app
                .emoji_by_id(&std::collections::HashSet::from([id]))
                .into_iter()
                .next()
                .map_or_else(|| tr("Custom emoji").to_owned(), |emoji| emoji.text);
            (self.custom_emoji(id, FIELD_EMOJI), name)
        } else if let Some(emoji) = known {
            let name = emoji.shortcode().unwrap_or_else(|| emoji.name());
            (
                crate::suggest::emoji_face(self.cx, emoji.as_str(), FIELD_EMOJI as u32),
                format!(":{name}:"),
            )
        } else {
            (Space::new().into(), format!(":{tag}:"))
        };
        let ink = if tag.is_empty() {
            theme.muted
        } else {
            theme.text
        };
        let (sunken, line, lit) = (theme.sunken, theme.line, theme.secondary);
        let pick = crate::widgets::press::key_button(
            format!("{}: {name}", tr("Related Emoji")),
            theme.text,
            8.0,
            enabled.then(|| message(Settings::PickEmoji)),
            button(
                row![shown, elide(name).size(16).color(ink)]
                    .spacing(8)
                    .height(Length::Fill)
                    .align_y(Alignment::Center),
            )
            .padding([0, 12])
            .width(Length::Fill)
            .height(FIELD)
            .on_press_maybe(enabled.then(|| message(Settings::PickEmoji)))
            .style(move |_, status| button::Style {
                background: Some(sunken.into()),
                border: edge(if lights(status) { lit } else { line }, 8.0),
                ..Default::default()
            }),
        );
        if tag.is_empty() || !enabled {
            return pick;
        }
        let clear = self
            .cx
            .look
            .icon_button(Icon::X, tr("Remove"), Some(clear))
            .size(TILE_BUTTON, TILE_GLYPH);
        stack![
            pick,
            container(clear)
                .padding([0, 8])
                .align_right(Length::Fill)
                .center_y(FIELD),
        ]
        .into()
    }

    /// A custom emoji's picture by its id, `side` across.
    pub(super) fn custom_emoji(self, id: &str, side: f32) -> Element<'a, Message> {
        let picture = backcord_core::discord::emoji_picture(id)
            .and_then(|url| self.cx.state.pictures.get(&url));
        self.cx.shot(
            Shot::new(picture, Size::new(side, side))
                .fit(Fit::Contain)
                .bare(),
        )
    }

    /// The file's field in a sticker's form or a sound's: the one chosen, or
    /// that none is, and Browse; greyed without `browse` for an edit, which
    /// can't change it.
    pub(super) fn file_field(
        self,
        chosen: Option<String>,
        browse: Option<Message>,
    ) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        let ink = if chosen.is_some() {
            theme.text
        } else {
            theme.muted
        };
        let (sunken, line) = (theme.sunken, theme.line);
        let words = chosen.unwrap_or_else(|| tr("Choose a file").to_owned());
        row![
            container(elide(words).size(16).color(ink))
                .padding([0, 12])
                .width(Length::Fill)
                .center_y(FIELD)
                .style(move |_| container::Style {
                    background: Some(sunken.into()),
                    border: edge(line, 8.0),
                    ..Default::default()
                }),
            action(theme, tr("Browse"), Kind::Plain, browse),
        ]
        .spacing(form::TIGHT)
        .align_y(Alignment::Center)
        .into()
    }

    /// The sticker form: how it looks on a dark and a light ground, the file
    /// for a new one (an edit can't change it), the related emoji, name and
    /// description, what went wrong, and Upload or Update.
    pub(super) fn sticker_dialog(
        self,
        core: &'a ServerSettings,
        page: &'a StickersPage,
    ) -> Option<Element<'a, Message>> {
        let draft = page.draft.as_ref()?;
        let theme = self.cx.look.theme;
        let saving = draft.saving;
        let editing = draft.editing.is_some();
        let kept = draft
            .editing
            .as_ref()
            .and_then(|id| page.stickers.iter().find(|listed| &listed.id == id))
            .and_then(|listed| listed.picture.as_ref())
            .and_then(|url| self.cx.state.pictures.get(url));
        let picture = kept.or(draft.file.as_ref().map(|file| &file.preview));
        // Discord's own grounds, whatever the theme.
        let half = |ground: Color, ink: Color, radius: [f32; 4]| {
            let shown: Element<'a, Message> = if picture.is_some() {
                self.cx.shot(
                    Shot::new(picture, Size::new(PREVIEW, PREVIEW))
                        .fit(Fit::Contain)
                        .bare(),
                )
            } else {
                self.cx.look.glyph(Icon::ImagePlus, 48, ink).into()
            };
            container(shown)
                .center_x(Length::Fill)
                .center_y(STICKER_STAGE)
                .style(move |_| rounded(ground, corners(radius)))
        };
        let preview = controls::edged(
            row![
                half(hex(0x32_33_38), hex(0xb5_ba_c1), [8.0, 0.0, 0.0, 8.0]),
                half(Color::WHITE, hex(0x4e_50_58), [0.0, 8.0, 8.0, 0.0]),
            ],
            theme.line,
            8.0,
        );
        let mut body = column![
            column![
                form::headline(
                    theme,
                    if editing {
                        tr("Edit Sticker")
                    } else {
                        tr("Upload a file")
                    }
                ),
                form::note(
                    theme,
                    tr("File should be APNG, JPG, PNG or GIF (512 KB max)"),
                ),
            ]
            .spacing(4),
            form::group([form::label(theme, tr("Preview")), preview]),
        ]
        .spacing(form::GAP)
        .padding(24);
        let (file_label, chosen, browse) = if editing {
            (
                tr("File (This cannot be edited)"),
                Some(draft.form.name.clone()),
                None,
            )
        } else {
            (
                tr("File"),
                draft.file.as_ref().map(|_| draft.file_name.clone()),
                (!saving && core.reading.is_none())
                    .then(|| message(Settings::Pick(ServerPicture::Sticker))),
            )
        };
        let field = |label: &'a str,
                     id: &'static str,
                     placeholder: &'a str,
                     value: &'a str,
                     input: fn(String) -> StickerInput| {
            let mut field = form::entry(theme, id, placeholder, value);
            if !saving {
                field = field
                    .on_input(move |typed| sticker(input(typed)))
                    .on_submit(sticker(StickerInput::Save));
            }
            form::group([form::label(theme, label), field.into()])
        };
        body = body
            .push(form::halves(
                form::group([
                    form::label(theme, file_label),
                    self.file_field(chosen, browse),
                ]),
                form::group([
                    form::label(theme, tr("Related Emoji")),
                    self.related_emoji(
                        &draft.form.tags,
                        !saving,
                        sticker(StickerInput::Tags(String::new())),
                    ),
                ]),
            ))
            .push(field(
                tr("Sticker Name"),
                "sticker-name",
                tr("e.g.: cat hug"),
                &draft.form.name,
                StickerInput::Name,
            ))
            .push(form::group([
                field(
                    tr("Description"),
                    "sticker-description",
                    tr("Say what the sticker shows"),
                    &draft.form.description,
                    StickerInput::Description,
                ),
                text(tr(
                    "Descriptions are optional but must be more than 1 character.",
                ))
                .size(12)
                .color(theme.secondary)
                .into(),
            ]));
        if let Some(error) = &draft.error {
            body = body.push(error_text(theme, error));
        }
        body = body.push(dialog::buttons([
            action(
                theme,
                tr("Never Mind"),
                Kind::Plain,
                (!saving).then(|| sticker(StickerInput::Cancel)),
            )
            .into(),
            action(
                theme,
                if saving {
                    tr("Saving...")
                } else if editing {
                    tr("Update")
                } else {
                    tr("Upload")
                },
                Kind::Primary,
                draft.ready().then(|| sticker(StickerInput::Save)),
            )
            .into(),
        ]));
        let outside = if saving {
            Message::Nothing
        } else {
            self.beside_form(sticker(StickerInput::Cancel))
        };
        Some(dialog::panel(
            theme,
            scroll_view(body).into(),
            STICKER_DIALOG,
            None,
            outside,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Most emoji deleted elsewhere while the list was scrolled down: what's
    /// left fits, so nothing says the scroll changed, and was never built.
    #[test]
    fn a_list_grown_shorter_than_its_scroll_shows_its_end() {
        let tops: Vec<f32> = (0..5_u8).map(|line| f32::from(line) * EMOJI_ROW).collect();
        let scroll = Scroll {
            offset: 12_000.0,
            height: 700.0,
        };
        assert_eq!(in_view(&tops, Some(scroll), 700.0), (0, 5));
        assert_eq!(in_view(&[], Some(scroll), 700.0), (0, 0));
    }
}
