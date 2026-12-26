//! Fourteen small plug-ins, each off until turned on in Plugins
//! (`settings/pages/chat_extras_page.rs`), from the list of what other clients
//! have: Collapse Repeated Messages, Hide Unusable Expressions, Save Tenor
//! GIFs as GIFs, User Embeds, Animated Messages, Hide Embed Links, Sticker
//! Preview, Sticker Size, Double Send Guard, Wrong Channel Guard, Zalgo
//! Filter, Hidden Emoji, Reply from Search and Auto-Spoiler Uploads.
//!
//! See "More plug-ins" in docs/client/writing.md.

use std::{
    path::PathBuf,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    time::{Duration, Instant},
};

use backcord_core::emoji::table as emojis;
use backcord_core::{
    application::Action,
    chat::{self, ChatMessage},
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Alignment, Element, Length, Padding, Subscription, Task,
    widget::{button, column, container, mouse_area, row, text},
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message},
    controls,
    ctx::Ctx,
    markdown::{Body, Run},
    pictures::Icon,
    sendguard::{Passed, Target, What},
    settings::chat_extras_page::{self as settings, Switch},
    style::{corners, rounded},
    timeline::RowLook,
};

/// Zalgo Filter off.
const NO_ZALGO: usize = usize::MAX;
/// What the rows' text and Save read where the preferences aren't at hand:
/// Zalgo Filter's most marks, Hide Embed Links and Save Tenor GIFs as GIFs.
static ZALGO: AtomicUsize = AtomicUsize::new(NO_ZALGO);
static HIDE_LINKS: AtomicBool = AtomicBool::new(false);
static TENOR: AtomicBool = AtomicBool::new(false);

pub fn set_shared(zalgo: Option<usize>, hide_links: bool, tenor: bool) {
    ZALGO.store(zalgo.unwrap_or(NO_ZALGO), Ordering::Relaxed);
    HIDE_LINKS.store(hide_links, Ordering::Relaxed);
    TENOR.store(tenor, Ordering::Relaxed);
}

/// An animation has this many steps at most, and this long to end.
const STEPS_MOST: usize = 30;
const ANIMATION_MOST: Duration = Duration::from_secs(180);
/// How long Reply from Search waits for its message's chat to open.
const REPLY_WAIT: Duration = Duration::from_secs(20);
/// Discord's longest message.
const MESSAGE_MOST: usize = 2000;
/// An embed link's longest description, as its generator takes it.
const DESCRIPTION_MOST: usize = 350;

/// What the plug-ins keep while BACKCORD runs.
#[derive(Default)]
pub struct ChatExtras {
    /// The chat open, and when it opened in place of another.
    room: Option<String>,
    switched: Option<Instant>,
    /// How many files the chat's next message had, and the thread's beside
    /// it: those added since are Auto-Spoiler Uploads' to mark.
    staged: usize,
    aside: Option<(String, usize)>,
    /// The last message sent: its chat, its text and when.
    sent: Option<(String, String, Instant)>,
    /// Reply from Search's message, until its chat shows it.
    reply_due: Option<(String, String, Instant)>,
    animation: Option<Animation>,
}

/// A sticker picked, not sent yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sticker {
    pub room: String,
    pub id: String,
    pub name: String,
    pub picture: String,
}

/// A message being edited step by step.
struct Animation {
    room: String,
    frames: Vec<String>,
    /// The frame the next step shows.
    next: usize,
    /// The message, once Discord has it.
    item: Option<String>,
    /// What went as its first frame, as the other plug-ins left it (a
    /// signature under it, a translation): none until it goes.
    sent: Option<String>,
    /// The newest message there as it began, by its row key, which stays
    /// as Discord takes a message: its message is one after it, never an
    /// older one saying the same (a second `/eyes`).
    after: Option<String>,
    started: Instant,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// A line that shows what a plug-in folded, or folds it again, by its
    /// key among the timeline's `revealed`.
    Toggle(String),
    /// Reply on a search result: its chat and its message.
    SearchReply(String, String),
    /// Sticker Preview's Send and its X.
    SendSticker,
    DropSticker,
    /// An animation's next step.
    Step,
    /// Where a Tenor GIF is saved, once chosen.
    SaveGif(String, Option<PathBuf>),
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Toggle(key) => {
            if !app.timeline.revealed.remove(&key) {
                app.timeline.revealed.insert(key);
            }
            Task::none()
        }
        Event::SearchReply(room, item) => {
            app.client.dispatch(Action::JumpInRoom {
                room: room.clone(),
                item: item.clone(),
            });
            app.chat_extras.reply_due = Some((room, item, Instant::now()));
            Task::batch([app.sync(), crate::composer::refocus(app)])
        }
        Event::SendSticker => {
            send_sticker(app);
            Task::batch([app.sync(), crate::composer::refocus(app)])
        }
        Event::DropSticker => {
            app.composer.chat_extras_sticker = None;
            crate::composer::refocus(app)
        }
        Event::Step => {
            if step(app) {
                app.sync()
            } else {
                Task::none()
            }
        }
        Event::SaveGif(url, path) => {
            if let Some(path) = path {
                app.client.dispatch(Action::SaveUrl { url, path });
            }
            app.sync()
        }
    }
}

/// An animation's steps, while one runs.
pub fn subscription(app: &App) -> Option<Subscription<Message>> {
    app.chat_extras.animation.as_ref()?;
    let every = settings::number(&app.layout.prefs, settings::ANIMATED_MS, 300, 60_000);
    Some(iced::time::every(Duration::from_millis(every)).map(|_| Message::ChatExtras(Event::Step)))
}

/// Before the window takes in what changed: the chat open is followed
/// (Wrong Channel Guard), the files just attached are marked (Auto-Spoiler
/// Uploads) and Reply from Search's reply starts once its message is there.
pub fn on_sync(app: &mut App) {
    let prefs = &app.layout.prefs;
    let spoils = Switch::AutoSpoiler.on(prefs);
    let state = app.client.state();
    let staged = state.staged().len();
    let mut mark: Vec<Action> = Vec::new();
    if app.chat_extras.room != state.selected {
        if app.chat_extras.room.is_some() && state.selected.is_some() {
            app.chat_extras.switched = Some(Instant::now());
        }
        app.chat_extras.room.clone_from(&state.selected);
        if app
            .composer
            .chat_extras_sticker
            .as_ref()
            .is_some_and(|sticker| Some(&sticker.room) != state.selected.as_ref())
        {
            app.composer.chat_extras_sticker = None;
        }
    } else if spoils && staged > app.chat_extras.staged && state.can_mark_spoilers() {
        let room = state.selected_room();
        mark.extend(
            state
                .staged()
                .iter()
                .enumerate()
                .skip(app.chat_extras.staged)
                .filter(|(_, file)| !file.spoiler && spoiled(prefs, room, file))
                .map(|(index, _)| Action::ToggleSpoiler(index)),
        );
    }
    app.chat_extras.staged = staged;
    // The thread beside the channel has files of its own.
    let aside = state
        .aside
        .as_ref()
        .map(|aside| (aside.room.clone(), state.aside_staged().len()));
    if let (Some((room, count)), Some((known, before))) = (&aside, &app.chat_extras.aside)
        && room == known
        && count > before
        && spoils
        && state.aside_can_mark_spoilers()
    {
        let listed = state.rooms.iter().find(|listed| &listed.id == room);
        mark.extend(
            state
                .aside_staged()
                .iter()
                .enumerate()
                .skip(*before)
                .filter(|(_, file)| {
                    !file.spoiler && spoiled(prefs, listed.map(std::sync::Arc::as_ref), file)
                })
                .map(|(index, _)| Action::ToggleAsideSpoiler(index)),
        );
    }
    app.chat_extras.aside = aside;
    if let Some((room, item, since)) = &app.chat_extras.reply_due {
        if since.elapsed() > REPLY_WAIT {
            app.chat_extras.reply_due = None;
        } else if state.selected.as_ref() == Some(room) && state.message(item).is_some() {
            mark.push(Action::Reply(item.clone()));
            app.chat_extras.reply_due = None;
        }
    }
    for action in mark {
        app.client.dispatch(action);
    }
}

/// Whether Auto-Spoiler Uploads marks `file`, attached in `room`.
fn spoiled(
    prefs: &crate::layout::Prefs,
    room: Option<&chat::ChatRoom>,
    file: &chat::Staged,
) -> bool {
    let place: usize = settings::text(prefs, settings::SPOILER_WHERE)
        .parse()
        .unwrap_or(0);
    let here = match place {
        0 => true,
        1 => room.is_some_and(|room| !room.direct),
        _ => room.is_some_and(|room| room.mark.age_restricted),
    };
    if !here {
        return false;
    }
    if settings::flag(prefs, settings::SPOILER_ALL, false) {
        return true;
    }
    let extension = file
        .name
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default();
    let video = ["mp4", "mov", "webm", "mkv", "avi", "m4v"].contains(&extension.as_str());
    let picture = file.image
        || ["png", "jpg", "jpeg", "gif", "webp", "avif", "bmp"].contains(&extension.as_str());
    (picture && settings::flag(prefs, settings::SPOILER_PICTURES, true))
        || (video && settings::flag(prefs, settings::SPOILER_VIDEOS, true))
}

// Zalgo Filter and Hide Embed Links: a message's text as it's laid out.

/// Whether `character` is a mark stacked on the letter before it, of the
/// kinds glitchy text piles up.
fn is_mark(character: char) -> bool {
    matches!(
        u32::from(character),
        0x0300..=0x036F
            | 0x0483..=0x0489
            | 0x0591..=0x05BD
            | 0x0610..=0x061A
            | 0x064B..=0x065F
            | 0x0E31
            | 0x0E34..=0x0E3A
            | 0x0E47..=0x0E4E
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x20D0..=0x20FF
            | 0xFE20..=0xFE2F
    )
}

/// `text` with at most `most` marks after each letter; none when it has no
/// more than that anywhere, as nearly every text.
pub fn tame(text: &str, most: usize) -> Option<String> {
    let mut run = 0;
    if !text.chars().any(|character| {
        run = if is_mark(character) { run + 1 } else { 0 };
        run > most
    }) {
        return None;
    }
    let mut tamed = String::with_capacity(text.len());
    let mut run = 0;
    for character in text.chars() {
        run = if is_mark(character) { run + 1 } else { 0 };
        if run <= most {
            tamed.push(character);
        }
    }
    Some(tamed)
}

/// Each list of runs in `body`: its parts' and its tables' cells'.
fn each_runs(body: &mut Body, mut with: impl FnMut(&mut Vec<Run>)) {
    for part in &mut body.parts {
        with(&mut part.runs);
        if let Some(table) = &mut part.table {
            for cell in table.rows.iter_mut().flatten() {
                with(cell);
            }
        }
    }
}

/// A message's text as the plug-ins on show it: Zalgo Filter's marks cut,
/// and Hide Embed Links' links taken out.
pub fn lay(body: &mut Body, message: &ChatMessage) {
    let most = ZALGO.load(Ordering::Relaxed);
    if most != NO_ZALGO {
        tame_body(body, most);
    }
    if HIDE_LINKS.load(Ordering::Relaxed) && !message.embeds.is_empty() {
        drop_embed_links(body, &message.embeds);
    }
}

pub fn tame_body(body: &mut Body, most: usize) {
    each_runs(body, |runs| {
        for run in runs {
            if let Some(tamed) = tame(&run.text, most) {
                run.text = tamed;
            }
        }
    });
}

/// An address as two of them are told to be the same: without its scheme
/// or the slash at its end.
fn bare(url: &str) -> &str {
    let url = url.trim();
    let url = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    url.strip_suffix('/').unwrap_or(url)
}

/// The addresses in `message`'s text that one of its embeds shows.
pub fn embedded_links(message: &ChatMessage) -> Vec<&str> {
    let mut links: Vec<&str> = Vec::new();
    for embed in &message.embeds {
        let url = embed.url.as_str();
        if !url.is_empty() && message.body.contains(bare(url)) && !links.contains(&url) {
            links.push(url);
        }
    }
    links
}

/// Takes out of `body` each link written as its own address that one of
/// `embeds` shows; a masked link stays.
pub fn drop_embed_links(body: &mut Body, embeds: &[chat::Embed]) {
    let shown = |run: &Run| {
        run.link.as_deref().is_some_and(|link| {
            bare(&run.text) == bare(link)
                && embeds
                    .iter()
                    .any(|embed| !embed.url.is_empty() && bare(&embed.url) == bare(link))
        })
    };
    let mut emptied = false;
    each_runs(body, |runs| {
        let before = runs.len();
        runs.retain(|run| !shown(run));
        emptied |= runs.len() != before;
    });
    if emptied {
        body.parts.retain(|part| {
            part.table.is_some() || part.runs.iter().any(|run| !run.text.trim().is_empty())
        });
    }
}

/// What `revealed` holds for a message whose hidden links show.
fn links_key(item: &str) -> String {
    format!("{item}/mp1-links")
}

/// What `revealed` holds for a repeated message shown.
fn repeat_key(item: &str) -> String {
    format!("{item}/mp1-repeat")
}

/// Hide Embed Links' line under a message whose links it took out: a
/// click shows them, and another hides them again.
pub fn hidden_links<'a>(ctx: Ctx<'a>, message: &'a ChatMessage) -> Option<Element<'a, Message>> {
    if message.embeds.is_empty() || !Switch::HideEmbedLinks.on(&ctx.layout.prefs) {
        return None;
    }
    let links = embedded_links(message);
    if links.is_empty() {
        return None;
    }
    let theme = ctx.look.theme;
    let key = links_key(&message.item);
    let shown = ctx.lanes.timeline.revealed.contains(&key);
    let mut lines = column![].spacing(2);
    if shown {
        for link in links {
            lines = lines.push(
                button(text(link).size(12))
                    .padding(0)
                    .on_press(Message::Link(link.to_owned(), iced::Point::ORIGIN))
                    .style(controls::ink_style(theme.link, theme.text))
                    .by_keys(link, theme.text),
            );
        }
    }
    let words = if shown {
        tr("Hide link")
    } else {
        tr("Link hidden: click to show")
    };
    lines = lines.push(
        mouse_area(text(words).size(12).color(theme.muted))
            .on_press(Message::ChatExtras(Event::Toggle(key)))
            .interaction(iced::mouse::Interaction::Pointer)
            .by_keys(words, theme.text),
    );
    Some(lines.into())
}

/// The same text, as Collapse Repeated Messages tells: but for its case
/// and the space round it.
fn same_text(a: &str, b: &str) -> bool {
    a.trim()
        .chars()
        .flat_map(char::to_lowercase)
        .eq(b.trim().chars().flat_map(char::to_lowercase))
}

/// Whether `message` repeats the one `before` it: the same person, the
/// same text, within `secs`, and nothing but text.
pub fn repeats(before: &ChatMessage, message: &ChatMessage, secs: u64) -> bool {
    !message.body.trim().is_empty()
        && message.notice.is_none()
        && before.notice.is_none()
        && message.attachments.is_empty()
        && message.embeds.is_empty()
        && message.reply.is_none()
        && message.poll.is_none()
        && !message.deleted
        && before.sender == message.sender
        && (message.timestamp == 0
            || before.timestamp == 0
            || message.timestamp.abs_diff(before.timestamp) <= secs)
        && same_text(&before.body, &message.body)
}

/// Collapse Repeated Messages: row `index`'s message as one faded line,
/// when it repeats the one before it and wasn't clicked.
pub fn repeated_row<'a>(
    ctx: Ctx<'a>,
    index: usize,
    message: &'a ChatMessage,
    look: &RowLook,
) -> Option<Element<'a, Message>> {
    let prefs = &ctx.layout.prefs;
    if !Switch::CollapseRepeats.on(prefs) || look.first || look.highlighted {
        return None;
    }
    let before = ctx.row_message(index.checked_sub(1)?)?;
    let secs = settings::number(prefs, settings::REPEATS_SECS, 1, 86_400);
    if !repeats(before, message, secs)
        || ctx.composer.editing.as_deref() == Some(message.item.as_str())
    {
        return None;
    }
    let key = repeat_key(&message.item);
    if ctx.lanes.timeline.revealed.contains(&key) {
        return None;
    }
    let theme = ctx.look.theme;
    let faded = crate::style::faded(theme.muted, 0.6);
    let line = row![
        text(tr("Repeated:")).size(12).color(faded),
        container(
            crate::elide::elide(message.body.trim())
                .size(12)
                .color(faded)
        )
        .width(Length::Fill)
        .clip(true),
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    Some(
        mouse_area(line)
            .on_press(Message::ChatExtras(Event::Toggle(key)))
            .interaction(iced::mouse::Interaction::Pointer)
            .by_keys(
                format!("{} {}", tr("Repeated:"), message.body.trim()),
                theme.text,
            ),
    )
}

// Hide Unusable Expressions and Hidden Emoji: what the pickers leave out.

/// What the emoji and sticker pickers leave out.
#[derive(Clone, Debug, Default, Hash, PartialEq, Eq)]
pub struct PickerRules {
    pub hide_unusable: bool,
    /// Hidden Emoji's list: emoji and names, lowercase, without colons.
    hidden: Vec<String>,
}

/// An emoji without what only changes how it's drawn: its skin tone and
/// its variation selector.
fn plain_emoji(emoji: &str) -> String {
    emoji
        .chars()
        .filter(|character| !matches!(u32::from(*character), 0xFE0F | 0x1F3FB..=0x1F3FF))
        .collect()
}

impl PickerRules {
    pub fn of(prefs: &crate::layout::Prefs) -> Self {
        let hidden = if Switch::HiddenEmoji.on(prefs) {
            settings::text(prefs, settings::HIDDEN_EMOJI)
                .split(|character: char| character.is_whitespace() || character == ',')
                .map(|entry| plain_emoji(entry.trim_matches(':')).to_lowercase())
                .filter(|entry| !entry.is_empty())
                .collect()
        } else {
            Vec::new()
        };
        Self {
            hide_unusable: Switch::HideUnusable.on(prefs),
            hidden,
        }
    }

    /// Whether they leave nothing out.
    pub fn none(&self) -> bool {
        !self.hide_unusable && self.hidden.is_empty()
    }

    /// Whether the picker shows a Unicode emoji.
    pub fn keeps_unicode(&self, key: &str) -> bool {
        if self.hidden.is_empty() {
            return true;
        }
        let plain = plain_emoji(key);
        let known = emojis::get(key).or_else(|| emojis::get(&plain));
        !self.hidden.iter().any(|entry| {
            *entry == plain
                || known.is_some_and(|emoji| {
                    emoji.shortcodes().any(|code| code == entry)
                        || emoji.name().eq_ignore_ascii_case(entry)
                })
        })
    }

    /// Whether the picker shows a server's emoji, by its name and id.
    pub fn keeps_custom(&self, name: &str, id: &str) -> bool {
        let name = name.trim_matches(':').to_lowercase();
        !self
            .hidden
            .iter()
            .any(|entry| *entry == name || entry == id)
    }
}

// Save Tenor GIFs as GIFs.

/// The `.gif` of a Tenor GIF played from the video at `url` (Tenor's own
/// address, or Discord's proxy of it), and the name to save it under.
/// Tenor names each form of a GIF by its id and a code: `AAAAC` is the GIF.
pub fn tenor_gif(url: &str) -> Option<(String, String)> {
    const HOST: &str = "media.tenor.com/";
    const GIF: &str = "AAAAC";
    let rest = &url[url.find(HOST)? + HOST.len()..];
    let rest = rest.split(['?', '#']).next()?;
    let (folder, file) = rest.split_once('/')?;
    if file.contains('/') || !folder.is_ascii() {
        return None;
    }
    let id = folder.get(..folder.len().checked_sub(GIF.len())?)?;
    let (stem, extension) = file.rsplit_once('.')?;
    if id.is_empty() || stem.is_empty() || extension.eq_ignore_ascii_case("gif") {
        return None;
    }
    Some((
        format!("https://{HOST}{id}{GIF}/{stem}.gif"),
        format!("{stem}.gif"),
    ))
}

/// Save on a Tenor GIF, while the plug-in is on: asks where its `.gif`
/// goes; none for any other file, which is saved as ever.
pub fn save_gif(attachment: &chat::Attachment) -> Option<Task<Message>> {
    if !TENOR.load(Ordering::Relaxed) {
        return None;
    }
    let (url, name) = tenor_gif(attachment.url.as_deref()?)?;
    Some(Task::perform(
        async move {
            crate::file_dialog::new()
                .set_title(tr("Save attachment"))
                .set_file_name(crate::image_viewer::suggested_name(&name))
                .save_file()
                .await
                .map(|file| file.path().to_owned())
        },
        move |path| Message::ChatExtras(Event::SaveGif(url, path)),
    ))
}

// Sticker Preview and Sticker Size.

/// A sticker in chat's side: Sticker Size's, or Discord's.
pub fn sticker_size(prefs: &crate::layout::Prefs) -> f32 {
    settings::sticker_size(prefs).unwrap_or(crate::message::STICKER)
}

/// Sticker Preview: the sticker picked at `index` of the picker waits over
/// the composer; none while it's off, or for anything else picked, which
/// goes as ever.
pub fn stage_sticker(app: &mut App, index: usize) -> Option<Task<Message>> {
    if !Switch::StickerPreview.on(&app.layout.prefs) {
        return None;
    }
    let room = app.client.state().selected.clone()?;
    let (id, name, picture) = app.win.picker.get()?.sticker_at(index)?;
    app.composer.chat_extras_sticker = Some(Sticker {
        room,
        id,
        name,
        picture,
    });
    Some(Task::batch([
        crate::picker::close_picker(app),
        crate::composer::refocus(app),
    ]))
}

/// Sends the sticker waiting in the chat open; whether there was one.
fn send_sticker(app: &mut App) -> bool {
    let Some(sticker) = app.composer.chat_extras_sticker.take() else {
        return false;
    };
    if app.client.state().selected.as_ref() != Some(&sticker.room) {
        return false;
    }
    app.client.dispatch(Action::PickSticker(sticker.id));
    true
}

/// Enter in the composer: the sticker waiting goes first. With nothing
/// else to send, that's all Enter does.
pub fn enter(app: &mut App) -> Option<Task<Message>> {
    if !send_sticker(app) {
        return None;
    }
    let state = app.client.state();
    (app.composer.draft.text().trim().is_empty() && state.staged().is_empty()).then(|| app.sync())
}

/// Sticker Preview's bar over the composer: the sticker waiting in
/// `room`, Send and the X that takes it away.
pub fn sticker_bar<'a>(ctx: Ctx<'a>, room: &str) -> Option<Element<'a, Message>> {
    let sticker = ctx
        .composer
        .chat_extras_sticker
        .as_ref()
        .filter(|sticker| sticker.room == room)?;
    let theme = ctx.look.theme;
    let shown = match ctx.state.stickers.pictures.get(&sticker.picture) {
        Some(backcord_core::application::StickerPicture::Shown(picture)) => Some(picture),
        _ => None,
    };
    let face: Element<'a, Message> = match shown {
        Some(picture) => ctx.shot(
            crate::media::Shot::new(Some(picture), iced::Size::new(48.0, 48.0))
                .fit(crate::media::Fit::Contain)
                .bare(),
        ),
        None => ctx.look.glyph(Icon::Sticker, 24, theme.muted).into(),
    };
    let ground = theme.sidebar;
    Some(
        container(
            row![
                face,
                container(
                    crate::elide::elide(sticker.name.as_str())
                        .size(14)
                        .color(theme.text)
                )
                .width(Length::Fill),
                controls::action(
                    theme,
                    tr("Send"),
                    controls::Kind::Primary,
                    Some(Message::ChatExtras(Event::SendSticker)),
                )
                .small(),
                ctx.look
                    .icon_button(
                        Icon::X,
                        tr("Remove sticker preview"),
                        Message::ChatExtras(Event::DropSticker),
                    )
                    .size(28.0, 16),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
        .padding(Padding::ZERO.left(14).right(14).top(6).bottom(6))
        .width(Length::Fill)
        .style(move |_| rounded(ground, corners([10.0, 10.0, 0.0, 0.0])))
        .into(),
    )
}

// Double Send Guard and Wrong Channel Guard.

/// Asks about what the composer is about to send, unless it was asked
/// already: the same text again, or a text for a chat just opened. What
/// passes is remembered as the last message sent.
pub fn gate(app: &mut App, passed: Passed) -> Option<Task<Message>> {
    let prefs = &app.layout.prefs;
    let state = app.client.state();
    let room = state.selected.clone()?;
    let written = state.draft().trim().to_owned();
    let now = Instant::now();
    if !passed.chat_extras {
        let within = |since: Instant, secs: u64| now.duration_since(since).as_secs() < secs;
        let wrong = Switch::WrongChannel.on(prefs)
            && app.chat_extras.switched.is_some_and(|since| {
                within(since, settings::number(prefs, settings::WRONG_SECS, 1, 600))
            });
        let twice = Switch::DoubleSend.on(prefs)
            && !written.is_empty()
            && app
                .chat_extras
                .sent
                .as_ref()
                .is_some_and(|(sent_in, text, since)| {
                    *sent_in == room
                        && *text == written
                        && within(
                            *since,
                            settings::number(prefs, settings::DOUBLE_SECS, 1, 3600),
                        )
                });
        let what = if wrong {
            let name = state
                .selected_room()
                .map(|room| room.name.clone())
                .unwrap_or_default();
            Some(What::ChatExtras {
                title: tr("Send it here?").to_owned(),
                lines: vec![t(format!(
                    "You've just changed chat: this message would go to {name}."
                ))],
            })
        } else if twice {
            Some(What::ChatExtras {
                title: tr("Send it again?").to_owned(),
                lines: vec![tr("You've just sent this same message here.").to_owned()],
            })
        } else {
            None
        };
        if let Some(what) = what {
            return Some(crate::sendguard::ask(app, Target::Draft, passed, what));
        }
    }
    app.chat_extras.switched = None;
    app.chat_extras.sent = Some((room, written, now));
    None
}

// User Embeds and Animated Messages: what Enter rewrites.

/// `text` as a command and what follows it: `/name rest`.
fn command(text: &str) -> Option<(String, &str)> {
    let rest = text.trim_start().strip_prefix('/')?;
    let (name, after) = match rest.find(char::is_whitespace) {
        Some(at) => (&rest[..at], rest[at..].trim()),
        None => (rest, ""),
    };
    Some((name.to_ascii_lowercase(), after))
}

/// The message that shows as an embed from a user account: the generator
/// at `host`'s link for what `/embed` was given (`title | description |
/// colour | link`), behind the empty spoilers after which Discord's client
/// shows no text. None without a title, or past Discord's limit.
pub fn embed_message(host: &str, asked: &str) -> Option<String> {
    let mut parts = asked.split('|').map(str::trim);
    let title = parts.next().filter(|title| !title.is_empty())?;
    let description: String = parts
        .next()
        .unwrap_or_default()
        .chars()
        .take(DESCRIPTION_MOST)
        .collect();
    let colour = parts.next().unwrap_or_default().trim_start_matches('#');
    let colour = if colour.len() == 6 && colour.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        colour
    } else {
        "000000"
    };
    let link = parts.next().unwrap_or_default();
    let host = host.trim().trim_end_matches(['?', '&']);
    if !host.starts_with("https://") {
        return None;
    }
    let mut url = format!(
        "{host}?title={}&description={}&color={colour}",
        crate::browser::url_part(title),
        crate::browser::url_part(&description)
    );
    if !link.is_empty() {
        url.push_str("&url=");
        url.push_str(&crate::browser::url_part(link));
    }
    // As many empty spoilers as leave the link its room, 200 at most.
    const HIDE: &str = "||\u{200b}||";
    let room = MESSAGE_MOST.checked_sub(url.chars().count() + 1)?;
    let hides = (room / HIDE.chars().count()).min(200);
    if hides < 100 {
        return None;
    }
    Some(format!("{} {url}", HIDE.repeat(hides)))
}

/// The frames `/typewriter`, `/eyes` and `/animate` ask for: two or more,
/// [`STEPS_MOST`] at most.
pub fn frames(name: &str, after: &str) -> Option<Vec<String>> {
    let frames: Vec<String> = match name {
        "typewriter" => {
            let letters: Vec<char> = after.chars().collect();
            // A long text goes several letters a step.
            let stride = letters.len().div_ceil(STEPS_MOST).max(1);
            let mut frames: Vec<String> = Vec::new();
            let mut shown = 0;
            while shown < letters.len() {
                shown = (shown + stride).min(letters.len());
                let frame: String = letters[..shown].iter().collect();
                // Discord sends no message of only spaces.
                if !frame.trim().is_empty()
                    && frames.last().map(|last| last.trim_end()) != Some(frame.trim_end())
                {
                    frames.push(frame);
                }
            }
            frames
        }
        "eyes" => [
            "(•_•)",
            "( •_•)",
            "(  •_•)",
            "( •_•)",
            "(•_•)",
            "(•_• )",
            "(•_•  )",
            "(•_• )",
            "(•_•)",
            "(-_-)",
            "(•_•)",
        ]
        .into_iter()
        .map(|eyes| {
            if after.is_empty() {
                eyes.to_owned()
            } else {
                format!("{eyes} {after}")
            }
        })
        .collect(),
        "animate" => after
            .split('|')
            .map(str::trim)
            .filter(|frame| !frame.is_empty())
            .take(STEPS_MOST)
            .map(str::to_owned)
            .collect(),
        _ => return None,
    };
    (frames.len() >= 2).then_some(frames)
}

/// Enter in a Discord chat's composer: Embed Links' `/embed` becomes its
/// hidden link, and Animated Messages' commands their first frame, the
/// rest following as edits.
pub fn rewrite(app: &mut App, text: &mut String) {
    let prefs = &app.layout.prefs;
    let Some((name, after)) = command(text) else {
        return;
    };
    if name == "embed" && Switch::EmbedLinks.on(prefs) {
        let host = match settings::text(prefs, settings::EMBED_HOST.0).trim() {
            "" => settings::EMBED_HOST.1,
            written => written,
        };
        if let Some(message) = embed_message(host, after) {
            *text = message;
        }
        return;
    }
    if Switch::AnimatedMessages.on(prefs)
        && let Some(frames) = frames(&name, after)
        && let Some(room) = app.client.state().selected.clone()
    {
        text.clone_from(&frames[0]);
        let after = app
            .client
            .state()
            .messages
            .last()
            .map(|message| message.id.clone());
        app.chat_extras.animation = Some(Animation {
            room,
            frames,
            next: 1,
            item: None,
            sent: None,
            after,
            started: Instant::now(),
        });
    }
}

/// What Enter sends, once every plug-in has rewritten it: an animation
/// just begun looks for its message by this, not by its first frame.
pub fn going(app: &mut App, text: &str) {
    if let Some(animation) = &mut app.chat_extras.animation
        && animation.item.is_none()
        && animation.sent.is_none()
    {
        // As the core sends it: Auto Vaporwave's and Signature's part too.
        animation.sent = Some(backcord_core::compose_plus::dress(text));
    }
}

/// An animation's next frame, as an edit of its message; whether anything
/// changed. It ends at its last frame, in another chat, or when its message
/// isn't found in time.
fn step(app: &mut App) -> bool {
    let Some(animation) = &mut app.chat_extras.animation else {
        return false;
    };
    let state = app.client.state();
    if !Switch::AnimatedMessages.on(&app.layout.prefs)
        || state.selected.as_ref() != Some(&animation.room)
        || animation.started.elapsed() > ANIMATION_MOST
    {
        app.chat_extras.animation = None;
        return false;
    }
    if animation.item.is_none() {
        // The message Discord has by now: this account's newest saying
        // what went as the first frame.
        // Only those after the newest as it began; with that one no longer
        // loaded, none.
        let first = animation.sent.as_deref().unwrap_or(&animation.frames[0]);
        let messages = state.messages.as_slice();
        let since = match &animation.after {
            None => Some(0),
            Some(after) => messages
                .iter()
                .rposition(|message| message.id == *after)
                .map(|at| at + 1),
        };
        animation.item = messages[since.unwrap_or(messages.len())..]
            .iter()
            .rev()
            .find(|message| {
                message.own
                    && !message.deleted
                    && message.delivery == chat::Delivery::default()
                    // Discord trims what it's sent.
                    && message.body.trim() == first.trim()
            })
            .map(|message| message.item.clone());
    }
    let Some(item) = animation.item.clone() else {
        return false;
    };
    let frame = animation.frames[animation.next].clone();
    animation.next += 1;
    if animation.next >= animation.frames.len() {
        app.chat_extras.animation = None;
    }
    app.client.dispatch(Action::EditBody { item, text: frame });
    true
}

// Reply from Search.

/// What Reply on a search result sends, while the plug-in is on.
pub fn search_reply(ctx: Ctx<'_>, room: &str, item: &str) -> Option<Message> {
    Switch::SearchReply
        .on(&ctx.layout.prefs)
        .then(|| Message::ChatExtras(Event::SearchReply(room.to_owned(), item.to_owned())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zalgo_keeps_a_few_marks_and_leaves_plain_text_alone() {
        assert_eq!(tame("perché no, là", 2), None, "nothing stacked");
        assert_eq!(tame("e\u{301}\u{302}", 2), None, "two marks stay");
        let glitchy = "h\u{300}\u{301}\u{302}\u{303}\u{304}i\u{310}\u{311}\u{312}!";
        assert_eq!(
            tame(glitchy, 2).as_deref(),
            Some("h\u{300}\u{301}i\u{310}\u{311}!")
        );
        assert_eq!(tame(glitchy, 0).as_deref(), Some("hi!"));
        // An emoji's joiners and selectors aren't marks.
        assert_eq!(tame("👨‍👩‍👧 ❤️", 0), None);
    }

    #[test]
    fn a_tenor_video_names_its_gif() {
        assert_eq!(
            tenor_gif("https://media.tenor.com/abcDEF123AAAPo/cat-dance.mp4"),
            Some((
                "https://media.tenor.com/abcDEF123AAAAC/cat-dance.gif".to_owned(),
                "cat-dance.gif".to_owned()
            ))
        );
        // Through Discord's proxy, as a message's GIF comes.
        assert_eq!(
            tenor_gif(
                "https://images-ext-1.discordapp.net/external/sig/https/media.tenor.com/xyzAAAPo/hi.mp4?ex=1"
            )
            .map(|(url, _)| url)
            .as_deref(),
            Some("https://media.tenor.com/xyzAAAAC/hi.gif")
        );
        assert_eq!(tenor_gif("https://media.tenor.com/xyzAAAAC/hi.gif"), None);
        assert_eq!(
            tenor_gif("https://cdn.discordapp.com/attachments/1/2/a.mp4"),
            None
        );
        assert_eq!(
            tenor_gif("https://media.tenor.com/AAAPo/hi.mp4"),
            None,
            "no id"
        );
    }

    #[test]
    fn an_embed_link_hides_behind_spoilers_and_fits_a_message() {
        let message = embed_message(
            "https://example.test/api/embed",
            "Hello there | A description & more | #FF8800 | https://example.com/a?b=c",
        )
        .expect("a title");
        let (hide, url) = message.rsplit_once(' ').expect("the link last");
        assert!(hide.starts_with("||\u{200b}||") && hide.ends_with("||"));
        assert_eq!(
            url,
            "https://example.test/api/embed?title=Hello%20there&description=A%20description%20%26%20more&color=FF8800&url=https%3A%2F%2Fexample.com%2Fa%3Fb%3Dc"
        );
        assert!(message.chars().count() <= MESSAGE_MOST);
        // A backtick, which would end the message's code, is escaped; a
        // tilde, which an address may hold, isn't.
        let ticked = embed_message("https://example.test/e", "`x` ~y").expect("a title");
        assert!(ticked.contains("?title=%60x%60%20~y&"), "{ticked}");
        assert_eq!(embed_message("https://example.test/e", " | no title"), None);
        assert_eq!(
            embed_message("http://example.test/e", "Title"),
            None,
            "https only"
        );
        let long = "d".repeat(900);
        let cut = embed_message("https://example.test/e", &format!("T | {long}")).expect("cut");
        assert!(cut.contains(&format!("description={}&", "d".repeat(350))));
        assert!(
            cut.ends_with("&color=000000"),
            "black unless a colour is given"
        );
    }

    #[test]
    fn animations_have_their_frames() {
        assert_eq!(
            frames("typewriter", "hey"),
            Some(vec!["h".to_owned(), "he".to_owned(), "hey".to_owned()])
        );
        let long = "x".repeat(100);
        let typed = frames("typewriter", &long).expect("frames");
        assert!(typed.len() <= STEPS_MOST);
        assert_eq!(typed.last(), Some(&long));
        assert_eq!(frames("typewriter", "a"), None, "one frame is no animation");
        assert_eq!(
            frames("animate", "one | two |  | three"),
            Some(vec!["one".to_owned(), "two".to_owned(), "three".to_owned()])
        );
        let eyes = frames("eyes", "").expect("eyes");
        assert_eq!(eyes[0], "(•_•)");
        assert!(frames("eyes", "hm").expect("eyes")[1].ends_with(" hm"));
        assert_eq!(frames("shrug", "x"), None);
        assert_eq!(command("  /Eyes  now "), Some(("eyes".to_owned(), "now")));
        assert_eq!(command("eyes"), None);
    }

    #[test]
    fn the_pickers_leave_out_the_emoji_listed() {
        let mut prefs = crate::layout::Prefs::default();
        assert!(PickerRules::of(&prefs).none());
        prefs.mp1_text.insert(
            settings::HIDDEN_EMOJI.into(),
            "🤡, skull :Pepe_Cry: 👍".into(),
        );
        assert!(PickerRules::of(&prefs).none(), "off: the list waits");
        prefs.mp1_on.insert(Switch::HiddenEmoji.key().into(), true);
        let rules = PickerRules::of(&prefs);
        assert!(!rules.keeps_unicode("🤡"));
        assert!(!rules.keeps_unicode("💀"), "by its name");
        assert!(!rules.keeps_unicode("👍🏽"), "whatever its skin tone");
        assert!(rules.keeps_unicode("😀"));
        assert!(!rules.keeps_custom(":pepe_cry:", "1"));
        assert!(!rules.keeps_custom("pepe_cry", "1"));
        assert!(rules.keeps_custom("pepe_laugh", "2"));
        assert!(!rules.hide_unusable);
        prefs.mp1_on.insert(Switch::HideUnusable.key().into(), true);
        assert!(PickerRules::of(&prefs).hide_unusable);
    }

    #[test]
    fn the_same_text_is_told_whatever_its_case() {
        assert!(same_text(" Hello ", "hello"));
        assert!(!same_text("hello", "hello!"));
        assert_eq!(bare("https://example.com/a/"), "example.com/a");
        assert_eq!(bare("http://example.com"), "example.com");
    }
}
