//! What the look plug-ins do in the window (their switches are
//! `settings/pages/look_plugins.rs`): Living Accent's colour, Font Loader's
//! font, Freeze Presence's member list, Custom Folder Icons' pictures and
//! Metadata Scanner's dialog. Each does nothing while off.

use std::{
    cell::RefCell,
    collections::HashMap,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};

use backcord_core::{chat::ChatMember, metadata_scan::Report};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Color, Element, Task,
    widget::{column, image::Handle, row, text},
};

use crate::{
    app::{App, Message},
    controls::{Kind, action},
    ctx::Ctx,
    layout::Prefs,
    settings::look_plugins::{self, FOLDER_ICON, Look, is_on},
};

/// What they hold between syncs.
#[derive(Default)]
pub struct State {
    /// Living Accent: the cover its colour was asked for, and the colour
    /// while the window shows it.
    cover: Option<String>,
    accent: Option<u32>,
    /// The accent on its way to another.
    turn: Option<Turn>,
    /// Font Loader: the family asked for, and whether one shows.
    font: Option<String>,
    font_shown: bool,
    /// It couldn't be downloaded, whether it was asked for since Discord
    /// last came online, and how many times it was asked for again.
    font_failed: bool,
    font_online: bool,
    font_again: u8,
    /// Freeze Presence: the room and the members as last shown there.
    frozen_room: Option<String>,
    frozen: Vec<ChatMember>,
    /// Metadata Scanner's dialog, while it's open.
    pub scan: Option<Scan>,
    /// The other look plug-ins' (`look_more.rs`).
    pub more: crate::look_more::State,
    /// Emoji Packs' and Twitch Emotes' (`emojiplus.rs`).
    pub emojiplus: crate::emojiplus::State,
}

impl State {
    /// The account was left: the members it saw and its dialogs go.
    pub(crate) fn account_left(&mut self) {
        let Self {
            frozen_room,
            frozen,
            scan,
            more,
            // The look, whoever is signed in.
            cover: _,
            accent: _,
            turn: _,
            font: _,
            font_shown: _,
            font_failed: _,
            font_online: _,
            font_again: _,
            emojiplus: _,
        } = self;
        *frozen_room = None;
        frozen.clear();
        *scan = None;
        more.account_left();
    }
}

/// Metadata Scanner's dialog: each file's name and, once read, what it
/// says or why it couldn't be read.
#[derive(Debug)]
pub struct Scan {
    pub files: Vec<(String, Option<Result<Report, String>>)>,
    /// This scan's number: a scan closed or replaced may still answer.
    pub round: u64,
    /// Its reads, stopped when the dialog closes or another scan replaces it.
    _reads: iced::task::Handle,
}

/// The scans started, numbered.
static SCANS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Living Accent's colour going softly from one to another, since when: to
/// the theme's own with none, and by the number its steps go by.
struct Turn {
    from: Color,
    to: Option<u32>,
    since: Instant,
    round: u64,
}

/// How long the accent takes to turn, and how far apart its steps are.
const TURNS: Duration = Duration::from_millis(600);
const TURN_STEP: Duration = Duration::from_millis(30);

#[derive(Clone, Debug)]
pub enum Event {
    /// Living Accent's colour for a cover.
    Accent(String, Option<u32>),
    /// The accent's next step, of the turn of this number.
    Turn(u64),
    /// Font Loader's faces for a family, or why not.
    Font(String, Result<Arc<Vec<Vec<u8>>>, String>),
    /// Scan Metadata on the message `item`.
    Scan(String),
    /// A file's report, by the scan's number and the file's place.
    Scanned(u64, usize, Result<Report, String>),
    CloseScan,
    Copy(String),
    /// Custom Folder Icons: a picture asked for a folder, and the one picked.
    PickFolderIcon(String),
    FolderIcon(String, Option<PathBuf>),
    /// The one picked for a folder as read, and one chosen before, by file.
    FolderPicked(String, String, Option<Handle>),
    FolderRead(String, Option<Handle>),
    /// The other look plug-ins' (`look_more.rs`).
    More(crate::look_more::Event),
    /// Emoji Packs' and Twitch Emotes' (`emojiplus.rs`).
    Emojiplus(crate::emojiplus::Event),
}

fn message(event: Event) -> Message {
    Message::Look(event)
}

/// Follows what changed in the core or the settings: Spotify's cover for
/// Living Accent, the family chosen for Font Loader.
pub fn sync(app: &mut App) -> Task<Message> {
    let mut tasks = vec![crate::look_more::sync(app), crate::emojiplus::sync(app)];
    let prefs = &app.layout.prefs;
    let cover = is_on(prefs, Look::LivingAccent)
        .then(|| app.client.state().spotify.as_ref())
        .flatten()
        .filter(|now| now.playing)
        .and_then(|now| now.cover.clone());
    if cover != app.look.cover {
        app.look.cover.clone_from(&cover);
        match cover {
            Some(url) => tasks.push(Task::perform(
                backcord_core::look_tools::cover_accent(url.clone()),
                move |colour| message(Event::Accent(url, colour)),
            )),
            None => tasks.push(turn_to(app, None)),
        }
    }
    let font = look_plugins::font(&app.layout.prefs).map(str::to_owned);
    if !app.client.state().online {
        app.look.font_online = false;
    }
    if font == app.look.font {
        tasks.push(font_again(app));
    } else {
        app.look.font.clone_from(&font);
        app.look.font_again = 0;
        match font {
            Some(family) => tasks.push(ask_font(app, family)),
            None => {
                if std::mem::take(&mut app.look.font_shown) {
                    backcord_iced_kit::fonts::drop_custom_face();
                    app.show_roster(false);
                }
            }
        }
    }
    tasks.extend(read_icons(&app.layout.prefs));
    Task::batch(tasks)
}

/// Font Loader's `family`, from the disk or downloaded.
fn ask_font(app: &mut App, family: String) -> Task<Message> {
    app.look.font_failed = false;
    app.look.font_online = app.client.state().online;
    let folder = app.client.root().join("fonts");
    Task::perform(
        backcord_core::look_tools::google_font(family.clone(), folder),
        move |faces| message(Event::Font(family, faces.map(Arc::new))),
    )
}

/// How many times a font that couldn't be downloaded is asked for again:
/// one Google doesn't have, its name misspelt, fails as no network does.
const FONT_AGAIN: u8 = 3;

/// A font that couldn't be downloaded asked for again, once each time the
/// connection comes back (Discord's own says that the network is there), up
/// to [`FONT_AGAIN`] times until another is chosen.
fn font_again(app: &mut App) -> Task<Message> {
    if app.look.font_again >= FONT_AGAIN {
        return Task::none();
    }
    if !app.look.font_failed || app.look.font_online || !app.client.state().online {
        return Task::none();
    }
    let Some(family) = app.look.font.clone() else {
        return Task::none();
    };
    app.look.font_again += 1;
    ask_font(app, family)
}

/// Shows `accent`, or the theme's own again with none, a step at a time; at
/// once where nobody would see it move, with Reduce motion on, and while
/// the theme editor has the window in the theme it edits.
fn turn_to(app: &mut App, accent: Option<u32>) -> Task<Message> {
    static ROUNDS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    if accent.is_none() && app.look.accent.is_none() && app.look.turn.is_none() {
        return Task::none();
    }
    let unseen = !app.window_shows() || app.shell.unseen || app.lock.locked;
    if unseen || edited(app) || !backcord_iced_kit::widgets::veil::moves() {
        turned(app, accent);
        return Task::none();
    }
    let round = ROUNDS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    app.look.turn = Some(Turn {
        from: app.theme_solid.accent,
        to: accent,
        since: Instant::now(),
        round,
    });
    crate::after(TURN_STEP, message(Event::Turn(round)))
}

/// Whether the theme editor's theme shows.
fn edited(app: &App) -> bool {
    app.win
        .settings
        .get()
        .is_some_and(|settings| settings.preview().is_some())
}

/// The accent is `accent`: what was laid out in the one before is made
/// again.
fn turned(app: &mut App, accent: Option<u32>) {
    app.look.turn = None;
    app.look.accent = accent;
    let theme = to_show(app);
    app.show_theme(theme);
}

/// The accent's step at `now`; the last ends the turn, and nothing more is
/// asked for.
fn turn(app: &mut App, round: u64, now: Instant) -> Task<Message> {
    let Some(turn) = app.look.turn.as_ref().filter(|turn| turn.round == round) else {
        return Task::none();
    };
    let (from, to) = (turn.from, turn.to);
    let along = now.saturating_duration_since(turn.since).as_secs_f32() / TURNS.as_secs_f32();
    if along >= 1.0 || edited(app) {
        turned(app, to);
        return Task::none();
    }
    let theme = app.themes.shown();
    let end = to.map_or(theme.accent, |to| seen_on(&theme, crate::style::hex(to)));
    let eased = along * along * (3.0 - 2.0 * along);
    let between = |from: f32, to: f32| from + (to - from) * eased;
    app.look.accent = Some(crate::theme::rgb(Color::from_rgb(
        between(from.r, end.r),
        between(from.g, end.g),
        between(from.b, end.b),
    )));
    let theme = to_show(app);
    Task::batch([
        app.move_theme(theme),
        crate::after(TURN_STEP, message(Event::Turn(round))),
    ])
}

/// The theme chosen, with Living Accent's colour while it shows one.
pub fn themed(app: &App) -> crate::theme::Theme {
    let theme = app.themes.shown();
    match app.look.accent {
        // On its way it's what it is, for no step to jump.
        Some(colour) if app.look.turn.is_some() => tinted(theme, colour),
        Some(colour) => lit(theme, colour),
        None => theme,
    }
}

/// The theme the window is to show now: the one being edited, as the open
/// theme editor has it, else the one chosen ([`themed`]). What changes by
/// itself (a song's colour, the hour, Windows' mode) shows this one, so it
/// never takes the edited theme out of sight.
pub fn to_show(app: &App) -> crate::theme::Theme {
    app.win
        .settings
        .get()
        .and_then(crate::settings::Settings::preview)
        .cloned()
        .unwrap_or_else(|| themed(app))
}

/// `accent` as it's told apart on every ground of `theme` it's drawn on:
/// itself, or as much nearer the theme's text as it needs.
fn seen_on(theme: &crate::theme::Theme, accent: Color) -> Color {
    const STEPS: u8 = 20;
    let grounds = [
        theme.rail,
        theme.sidebar,
        theme.panel,
        theme.chat,
        theme.raised,
    ];
    let text = Color {
        a: 1.0,
        ..theme.text
    };
    (0..=STEPS)
        .map(|step| crate::theme::mix(text, accent, f32::from(step) / f32::from(STEPS)))
        .find(|accent| {
            grounds
                .iter()
                .all(|ground| crate::theme::contrast(*accent, *ground) >= crate::theme::READS_BOLD)
        })
        .unwrap_or(text)
}

/// [`tinted`] with `colour` moved as far as it needs to show on the theme's
/// grounds ([`seen_on`]).
fn lit(theme: crate::theme::Theme, colour: u32) -> crate::theme::Theme {
    let accent = seen_on(&theme, crate::style::hex(colour));
    let mut theme = in_accent(theme, accent);
    theme.on_accent = crate::theme::ink_on(accent, Color::WHITE);
    theme.worked_out()
}

/// `theme` with its accent `colour` (0xRRGGBB): its hover a shade
/// darker, the text on it black or white as it reads best, and its soft
/// tint a quarter of it.
pub fn tinted(theme: crate::theme::Theme, colour: u32) -> crate::theme::Theme {
    in_accent(theme, crate::style::hex(colour)).worked_out()
}

fn in_accent(mut theme: crate::theme::Theme, accent: Color) -> crate::theme::Theme {
    let light = 0.2126 * accent.r + 0.7152 * accent.g + 0.0722 * accent.b;
    let shade = |value: f32| value * 0.85;
    theme.accent = accent;
    theme.accent_hover = Color {
        r: shade(accent.r),
        g: shade(accent.g),
        b: shade(accent.b),
        a: 1.0,
    };
    theme.on_accent = if light > 0.6 {
        Color::BLACK
    } else {
        Color::WHITE
    };
    theme.accent_soft = Color { a: 0.24, ..accent };
    theme
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::More(event) => crate::look_more::update(app, event),
        Event::Emojiplus(event) => crate::emojiplus::update(app, event),
        Event::Accent(url, colour) => {
            if app.look.cover.as_deref() == Some(url.as_str())
                && is_on(&app.layout.prefs, Look::LivingAccent)
            {
                return turn_to(app, colour);
            }
            Task::none()
        }
        Event::Turn(round) => turn(app, round, Instant::now()),
        Event::Font(family, faces) => {
            if app.look.font.as_deref() != Some(family.as_str()) {
                return Task::none();
            }
            match faces {
                Ok(faces) => {
                    let faces = Arc::unwrap_or_clone(faces);
                    if backcord_iced_kit::fonts::choose_custom_face(faces).is_some() {
                        app.look.font_shown = true;
                        app.show_roster(false);
                    }
                }
                Err(why) => {
                    // Said once: it's asked for again by itself.
                    if app.look.font_again == 0 {
                        app.client.app.state.notice = Some(t(why));
                    }
                    app.look.font_failed = true;
                    return font_again(app);
                }
            }
            Task::none()
        }
        Event::Scan(item) => {
            let files: Vec<(String, Arc<str>)> = app
                .client
                .state()
                .message(&item)
                .map(|message| scannable(&message.attachments))
                .unwrap_or_default();
            if files.is_empty() {
                return Task::none();
            }
            let round = SCANS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            let tasks: Vec<_> = files
                .iter()
                .enumerate()
                .map(|(at, (_, url))| {
                    Task::perform(
                        backcord_core::look_tools::scan_url(url.to_string()),
                        move |report| message(Event::Scanned(round, at, report)),
                    )
                })
                .collect();
            let (reads, handle) = Task::batch(tasks).abortable();
            app.look.scan = Some(Scan {
                files: files.into_iter().map(|(name, _)| (name, None)).collect(),
                round,
                _reads: handle.abort_on_drop(),
            });
            reads
        }
        Event::Scanned(round, at, report) => {
            if let Some(scan) = &mut app.look.scan
                && scan.round == round
                && let Some((_, slot)) = scan.files.get_mut(at)
            {
                *slot = Some(report);
            }
            Task::none()
        }
        Event::CloseScan => {
            app.look.scan = None;
            Task::none()
        }
        Event::Copy(copied) => iced::clipboard::write(copied),
        // A cancelled dialog changes nothing: `FolderIcon` with no picture
        // is Remove, which would drop the folder's picture.
        Event::PickFolderIcon(folder) => Task::future(async {
            crate::file_dialog::new()
                .set_title(tr("Choose a Picture"))
                .add_filter("PNG, JPEG, WebP", &["png", "jpg", "jpeg", "webp"])
                .pick_file()
                .await
                .map(|file| file.path().to_owned())
        })
        .and_then(move |path| Task::done(message(Event::FolderIcon(folder.clone(), Some(path))))),
        Event::FolderIcon(folder, path) => {
            let key = format!("{FOLDER_ICON}{folder}");
            if let Some(path) = path {
                let path = path.to_string_lossy().into_owned();
                // Read again: the file may have changed since it was last.
                return Task::perform(read_icon(path.clone()), move |picture| {
                    message(Event::FolderPicked(folder, path, picture))
                });
            }
            app.layout.prefs.look_text.remove(&key);
            crate::layout::store(app.client.root(), "look_text", &app.layout.prefs.look_text);
            Task::none()
        }
        Event::FolderPicked(folder, path, picture) => {
            if picture.is_none() {
                app.client.app.state.notice =
                    Some(tr("BACKCORD couldn't read that picture.").to_owned());
                return Task::none();
            }
            ICONS.with_borrow_mut(|icons| icons.insert(path.clone(), picture));
            let key = format!("{FOLDER_ICON}{folder}");
            app.layout.prefs.look_text.insert(key, path);
            crate::layout::store(app.client.root(), "look_text", &app.layout.prefs.look_text);
            Task::none()
        }
        Event::FolderRead(path, picture) => {
            ICONS.with_borrow_mut(|icons| icons.insert(path, picture));
            Task::none()
        }
    }
}

/// The attachments Scan Metadata reads: pictures and files with an address,
/// at most ten, each by its name.
fn scannable(attachments: &[backcord_core::chat::Attachment]) -> Vec<(String, Arc<str>)> {
    attachments
        .iter()
        .filter(|attachment| attachment.placement != backcord_core::chat::Placement::Sticker)
        .filter_map(|attachment| Some((attachment.name.clone(), attachment.url.clone()?)))
        .take(10)
        .collect()
}

/// Whether a message's menu offers Scan Metadata.
pub fn offered(prefs: &Prefs, attachments: &[backcord_core::chat::Attachment]) -> bool {
    is_on(prefs, Look::MetadataScanner) && !scannable(attachments).is_empty()
}

/// The side a folder's picture is kept at, in pixels.
const ICON_SIDE: u32 = 96;

thread_local! {
    /// Custom Folder Icons' pictures, read once each, by file: none for one
    /// still being read, or that can't be.
    static ICONS: RefCell<HashMap<String, Option<Handle>>> = RefCell::new(HashMap::new());
}

/// Reads the folders' pictures not read yet, while the plug-in is on.
fn read_icons(prefs: &Prefs) -> Vec<Task<Message>> {
    if !is_on(prefs, Look::CustomFolderIcons) {
        return Vec::new();
    }
    prefs
        .look_text
        .iter()
        .filter(|(key, path)| key.starts_with(FOLDER_ICON) && !path.is_empty())
        .filter(|(_, path)| {
            ICONS.with_borrow_mut(|icons| {
                let unread = !icons.contains_key(*path);
                if unread {
                    icons.insert((*path).clone(), None);
                }
                unread
            })
        })
        .map(|(_, path)| {
            let path = path.clone();
            Task::perform(read_icon(path.clone()), move |picture| {
                message(Event::FolderRead(path, picture))
            })
        })
        .collect()
}

/// The picture at `path`, cut square and sized for the rail, read off the
/// window's thread: a photo takes a good part of a second.
async fn read_icon(path: String) -> Option<Handle> {
    tokio::task::spawn_blocking(move || icon(&path))
        .await
        .ok()
        .flatten()
}

fn icon(path: &str) -> Option<Handle> {
    let picture = image::open(path).ok()?;
    let side = picture.width().min(picture.height());
    if side == 0 {
        return None;
    }
    let square = picture.crop_imm(
        (picture.width() - side) / 2,
        (picture.height() - side) / 2,
        side,
        side,
    );
    let pixels = square
        .resize_exact(ICON_SIDE, ICON_SIDE, image::imageops::FilterType::Triangle)
        .into_rgba8()
        .into_raw();
    Some(crate::paint::straight_handle(ICON_SIDE, ICON_SIDE, pixels))
}

/// A closed folder's face with Custom Folder Icons: its picture, `side`
/// across with `radius` corners; none without one, or till it's read.
pub fn folder_face<'a>(
    prefs: &Prefs,
    folder: &str,
    side: f32,
    radius: f32,
) -> Option<Element<'a, Message>> {
    let path = look_plugins::folder_icon(prefs, folder)?;
    let handle = ICONS.with_borrow(|icons| icons.get(path).cloned().flatten())?;
    Some(
        iced::widget::image(handle)
            .width(side)
            .height(side)
            .border_radius(radius)
            .into(),
    )
}

/// Folder colour's rows for the folder's picture, while Custom Folder
/// Icons is on: put before its buttons.
pub fn folder_rows<'a>(body: &mut Vec<Element<'a, Message>>, folder: &str, ctx: Ctx<'a>) {
    let prefs = &ctx.layout.prefs;
    if !is_on(prefs, Look::CustomFolderIcons) {
        return;
    }
    let theme = ctx.look.theme;
    let chosen = look_plugins::folder_icon(prefs, folder).is_some();
    let rows: [Element<'a, Message>; 2] = [
        crate::form::heading(theme, tr("Folder picture")),
        row![
            action(
                theme,
                tr("Choose Picture"),
                Kind::Plain,
                Some(message(Event::PickFolderIcon(folder.to_owned()))),
            ),
            action(
                theme,
                tr("Remove"),
                Kind::Ghost,
                chosen.then(|| message(Event::FolderIcon(folder.to_owned(), None))),
            ),
        ]
        .spacing(8)
        .into(),
    ];
    let at = body.len().saturating_sub(1);
    body.splice(at..at, rows);
}

/// Freeze Presence: the members of the list in `room` as they show, while
/// it's on: those shown before where they were, those gone offline still
/// there; none while it's off, the list showing as Discord sends it.
pub fn freeze(
    state: &mut State,
    prefs: &Prefs,
    room: Option<&str>,
    members: Option<&[ChatMember]>,
) -> Option<Vec<ChatMember>> {
    let members = members.filter(|_| is_on(prefs, Look::FreezePresence));
    let Some(members) = members else {
        state.frozen_room = None;
        state.frozen.clear();
        return None;
    };
    if state.frozen_room.as_deref() != room {
        state.frozen_room = room.map(str::to_owned);
        state.frozen = members.to_vec();
    } else {
        state.frozen = frozen(&state.frozen, members);
    }
    let mut shown = state.frozen.clone();
    // Its option: everyone who has a presence shows as online.
    if look_plugins::flag(prefs, look_plugins::ALL_ONLINE) {
        for member in &mut shown {
            if member.presence.is_some() {
                member.presence = Some(backcord_core::chat::Presence::Online);
            }
        }
    }
    Some(shown)
}

/// A group heading's name, without its count: "Online" of "Online — 12".
fn heading_name(group: &str) -> &str {
    group.split(" — ").next().unwrap_or(group)
}

/// `members` in the order of `before`: those in both where they were, under
/// the heading they were under (with its new count); those only before
/// still there, offline; those only now after the last of their group.
pub fn frozen(before: &[ChatMember], members: &[ChatMember]) -> Vec<ChatMember> {
    let now: HashMap<&str, &ChatMember> = members
        .iter()
        .map(|member| (member.id.as_str(), member))
        .collect();
    let headings: HashMap<&str, &String> = members
        .iter()
        .filter_map(|member| member.group.as_ref())
        .map(|group| (heading_name(group), group))
        .collect();
    let regroup = |group: &Option<String>| {
        group.as_ref().map(|group| {
            headings
                .get(heading_name(group))
                .map_or_else(|| group.clone(), |&heading| heading.clone())
        })
    };
    let mut shown: Vec<ChatMember> = before
        .iter()
        .map(|old| match now.get(old.id.as_str()) {
            Some(new) => ChatMember {
                group: regroup(&old.group),
                ..(*new).clone()
            },
            None => ChatMember {
                group: regroup(&old.group),
                presence: old.presence.map(|_| backcord_core::chat::Presence::Offline),
                ..old.clone()
            },
        })
        .collect();
    let known: std::collections::HashSet<&str> = before.iter().map(|old| old.id.as_str()).collect();
    for new in members
        .iter()
        .filter(|new| !known.contains(new.id.as_str()))
    {
        let name = new.group.as_deref().map(heading_name);
        let at = shown
            .iter()
            .rposition(|member| member.group.as_deref().map(heading_name) == name)
            .map_or(shown.len(), |at| at + 1);
        shown.insert(at, new.clone());
    }
    shown
}

/// Metadata Scanner's dialog, while it's open.
pub fn view<'a>(scan: Option<&'a Scan>, ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    let scan = scan?;
    let theme = ctx.look.theme;
    let mut body: Vec<Element<'a, Message>> = vec![
        ctx.look
            .dialog_head(tr("Scan Metadata"), message(Event::CloseScan)),
    ];
    for (name, report) in &scan.files {
        let mut block = column![text(name.as_str()).size(15).color(theme.text)].spacing(4);
        match report {
            None => block = block.push(text(tr("Reading…")).size(12).color(theme.muted)),
            Some(Err(why)) => block = block.push(text(t(why.clone())).size(12).color(theme.muted)),
            Some(Ok(report)) => {
                block = block.push(
                    text(t(format!("Kind: {}", report.kind)))
                        .size(12)
                        .color(theme.secondary),
                );
                if report.clean() {
                    block = block.push(
                        text(tr("It says nothing about itself beyond the picture."))
                            .size(13)
                            .color(theme.text),
                    );
                }
                if let Some((lat, lon)) = report.gps {
                    block = block.push(
                        text(t(format!("Where it was taken: {lat:.5}, {lon:.5}")))
                            .size(13)
                            .color(theme.danger_text),
                    );
                    if let Some(link) = report.map_link() {
                        block = block.push(action(
                            theme,
                            tr("Copy Map Link"),
                            Kind::Plain,
                            Some(message(Event::Copy(link))),
                        ));
                    }
                }
                for (label, value) in &report.found {
                    block = block.push(
                        text(format!("{}: {value}", tr(label)))
                            .size(13)
                            .color(theme.text)
                            .wrapping(text::Wrapping::WordOrGlyph),
                    );
                }
                if !report.blocks.is_empty() {
                    block = block.push(
                        text(t(format!("Also holds: {}", report.blocks.join(", "))))
                            .size(12)
                            .color(theme.secondary)
                            .wrapping(text::Wrapping::WordOrGlyph),
                    );
                }
            }
        }
        body.push(block.into());
    }
    Some(ctx.look.framed(body, 560.0, message(Event::CloseScan)))
}

#[cfg(test)]
mod tests {
    use backcord_core::chat::Presence;

    use super::*;

    fn member(id: &str, group: &str, presence: Presence) -> ChatMember {
        ChatMember {
            id: id.to_owned(),
            bot: false,
            name: id.to_owned(),
            username: None,
            role: backcord_core::chat::Role::Member,
            avatar: None,
            decoration: None,
            nameplate: None,
            style: None,
            group: Some(group.to_owned()),
            group_icon: None,
            role_icon: None,
            presence: Some(presence),
            color: None,
            activity: None,
            activities: Default::default(),
            roles: Arc::from(Vec::new()),
            timed_out_until: None,
            tag: None,
            boosting_since: None,
        }
    }

    fn ids(members: &[ChatMember]) -> Vec<&str> {
        members.iter().map(|member| member.id.as_str()).collect()
    }

    /// On the CPU, which the tests draw with, a picture is BGRA: a red one
    /// was drawn blue.
    #[test]
    fn a_folders_picture_keeps_its_colours() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("red.png");
        image::RgbaImage::from_pixel(4, 4, image::Rgba([255, 0, 0, 255]))
            .save(&path)
            .unwrap();
        let Some(Handle::Rgba { pixels, .. }) = icon(path.to_str().unwrap()) else {
            panic!("no picture");
        };
        assert_eq!(&pixels[..4], &[0, 0, 255, 255]);
    }

    #[test]
    fn people_stay_where_they_were_as_their_status_changes() {
        let before = vec![
            member("a", "Online — 3", Presence::Online),
            member("b", "Online — 3", Presence::Online),
            member("c", "Online — 3", Presence::Online),
        ];
        // b went offline: Discord drops them from Online; d came online.
        let now = vec![
            member("d", "Online — 3", Presence::Online),
            member("a", "Online — 3", Presence::Idle),
            member("c", "Online — 3", Presence::Online),
        ];
        let shown = frozen(&before, &now);
        assert_eq!(ids(&shown), ["a", "b", "c", "d"]);
        assert_eq!(shown[0].presence, Some(Presence::Idle));
        assert_eq!(shown[1].presence, Some(Presence::Offline));
        assert!(
            shown
                .iter()
                .all(|member| member.group.as_deref() == Some("Online — 3"))
        );
    }

    #[test]
    fn headings_take_their_new_counts_and_newcomers_join_their_group() {
        let before = vec![
            member("a", "Mods — 1", Presence::Online),
            member("b", "Online — 1", Presence::Online),
        ];
        let now = vec![
            member("a", "Mods — 2", Presence::Online),
            member("m", "Mods — 2", Presence::Online),
            member("b", "Offline — 1", Presence::Offline),
        ];
        let shown = frozen(&before, &now);
        assert_eq!(ids(&shown), ["a", "m", "b"]);
        assert_eq!(shown[0].group.as_deref(), Some("Mods — 2"));
        assert_eq!(shown[1].group.as_deref(), Some("Mods — 2"));
        // b keeps their place under Online, now offline.
        assert_eq!(shown[2].group.as_deref(), Some("Online — 1"));
        assert_eq!(shown[2].presence, Some(Presence::Offline));
    }

    #[test]
    fn freezing_follows_its_switch_and_starts_again_in_each_room() {
        let mut state = State::default();
        let mut prefs = Prefs::default();
        let one = vec![member("a", "Online — 1", Presence::Online)];
        let two = vec![member("b", "Online — 1", Presence::Online)];
        assert_eq!(freeze(&mut state, &prefs, Some("r1"), Some(&one)), None);
        prefs
            .look_on
            .insert(Look::FreezePresence.key().into(), true);
        let shown = freeze(&mut state, &prefs, Some("r1"), Some(&one)).unwrap();
        assert_eq!(ids(&shown), ["a"]);
        let shown = freeze(&mut state, &prefs, Some("r1"), Some(&two)).unwrap();
        assert_eq!(ids(&shown), ["a", "b"]);
        let shown = freeze(&mut state, &prefs, Some("r2"), Some(&two)).unwrap();
        assert_eq!(ids(&shown), ["b"]);
    }

    /// A font that couldn't be downloaded was never asked for again until
    /// BACKCORD started again: it is, once each time Discord is back.
    #[test]
    fn a_font_that_failed_is_asked_for_again_when_the_network_is_back() {
        let (mut app, _folder) = crate::tests::preview();
        // What it asks for isn't run: a task does nothing until iced has it.
        let online = |app: &mut App, online: bool| {
            app.client.app.state.online = online;
            let _ = sync(app);
        };
        let fails = |app: &mut App| {
            app.client.app.state.notice = None;
            let why = Err("It couldn't be downloaded.".to_owned());
            let _ = update(app, Event::Font("Inter".into(), why));
            app.client.app.state.notice.is_some()
        };
        let prefs = &mut app.layout.prefs;
        prefs.look_on.insert(Look::FontLoader.key().into(), true);
        let chosen = look_plugins::FONT_CHOSEN.to_owned();
        prefs.look_text.insert(chosen, "Inter".into());
        online(&mut app, false);
        assert_eq!(app.look.font.as_deref(), Some("Inter"));
        assert!(fails(&mut app), "said");
        online(&mut app, false);
        assert!(app.look.font_failed, "still no network");
        online(&mut app, true);
        assert!(!app.look.font_failed, "asked for again");
        assert!(!fails(&mut app), "said once");
        online(&mut app, true);
        assert!(app.look.font_failed, "once each time");
        online(&mut app, false);
        online(&mut app, true);
        assert!(!app.look.font_failed);
        // Three times in all: its name may be misspelt.
        for asked in [true, false, false] {
            fails(&mut app);
            online(&mut app, false);
            online(&mut app, true);
            assert_eq!(!app.look.font_failed, asked);
        }
        assert_eq!(app.look.font_again, FONT_AGAIN);
        // The network came back before the failure was known.
        online(&mut app, false);
        app.look.font = None;
        online(&mut app, false);
        app.client.app.state.online = true;
        fails(&mut app);
        assert!(!app.look.font_failed && app.look.font_again == 1);
    }

    #[test]
    fn living_accent_tints_the_accent_and_what_reads_on_it() {
        let theme = crate::themes::Themes {
            custom: Vec::new(),
            chosen: None,
            here: None,
        }
        .shown();
        let red = tinted(theme.clone(), 0xff2020);
        assert_eq!(red.accent, crate::style::hex(0xff2020));
        assert_eq!(red.on_accent, Color::WHITE);
        assert!(red.accent_hover.r < red.accent.r);
        let yellow = tinted(theme, 0xffff80);
        assert_eq!(yellow.on_accent, Color::BLACK);
    }

    /// Whatever the cover, on every built-in theme, light ones too.
    #[test]
    fn living_accent_shows_on_every_theme() {
        use crate::theme::{READS_BOLD, contrast};
        for built in backcord_core::theme::BUILT_IN {
            let theme = crate::themes::theme(built.id, &built.theme);
            for cover in [
                0x00_00_00, 0xff_ff_ff, 0x80_80_80, 0x10_10_60, 0xff_ff_80, 0xff_20_20,
            ] {
                // The theme's own text, further than which none goes.
                let most = |ground: Color| contrast(theme.text, ground).min(READS_BOLD);
                let lit = lit(theme.clone(), cover);
                for ground in [lit.rail, lit.sidebar, lit.panel, lit.chat, lit.raised] {
                    let ratio = contrast(lit.accent, ground);
                    assert!(
                        ratio >= most(ground) - 0.01,
                        "{} {cover:06x}: {ratio}",
                        built.id
                    );
                }
                assert!(contrast(lit.on_accent, lit.accent) >= READS_BOLD);
            }
        }
    }

    /// One song's colour turns into the next's a step at a time, and once
    /// there nothing more is asked for.
    #[test]
    fn living_accent_turns_softly_and_then_rests() {
        let (mut app, _folder) = crate::tests::preview();
        assert!(app.choose_theme("discord"));
        app.shell.window = Some(iced::window::Id::unique());
        app.shell.unseen = false;
        backcord_iced_kit::widgets::motion::set_reduce_motion(false);
        backcord_iced_kit::widgets::come::set_arrivals(true);
        let own = app.theme_solid.accent;
        let end = lit(app.themes.shown(), 0xff_80_20).accent;
        drop(turn_to(&mut app, Some(0xff_80_20)));
        let (round, since) = {
            let turn = app.look.turn.as_ref().expect("on its way");
            (turn.round, turn.since)
        };
        assert_eq!(app.theme_solid.accent, own, "not at once");
        drop(turn(&mut app, round, since + TURNS / 2));
        let half = app.theme_solid.accent;
        assert!(half != own && half != end, "{half:?}");
        // A step of a turn since taken over does nothing.
        drop(turn(&mut app, round + 1000, since + TURNS));
        assert_eq!(app.theme_solid.accent, half);
        drop(turn(&mut app, round, since + TURNS));
        assert_eq!(app.theme_solid.accent, end);
        assert!(
            app.look.turn.is_none() && app.theme_moved.is_none(),
            "at rest"
        );
        // It stops: the theme's own comes back the same way.
        drop(turn_to(&mut app, None));
        let round = app.look.turn.as_ref().expect("on its way back").round;
        drop(turn(&mut app, round, Instant::now() + TURNS));
        assert_eq!(app.theme_solid.accent, own);
        // With Reduce motion on, at once.
        backcord_iced_kit::widgets::motion::set_reduce_motion(true);
        drop(turn_to(&mut app, Some(0xff_80_20)));
        assert!(app.look.turn.is_none());
        assert_eq!(app.theme_solid.accent, end);
        backcord_iced_kit::widgets::motion::set_reduce_motion(false);
        backcord_iced_kit::widgets::come::set_arrivals(false);
    }
}
