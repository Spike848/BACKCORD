//! What the look plug-ins do in the window (their switches are
//! `settings/pages/look_plugins.rs`): Living Accent's colour, Font Loader's
//! font, Freeze Presence's member list, Custom Folder Icons' pictures and
//! Metadata Scanner's dialog. Each does nothing while off.

use std::{cell::RefCell, collections::HashMap, path::PathBuf, sync::Arc};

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
    /// Font Loader: the family asked for, and whether one shows.
    font: Option<String>,
    font_shown: bool,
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
            font: _,
            font_shown: _,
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

#[derive(Clone, Debug)]
pub enum Event {
    /// Living Accent's colour for a cover.
    Accent(String, Option<u32>),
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
            None => untint(app),
        }
    }
    let font = look_plugins::font(&app.layout.prefs).map(str::to_owned);
    if font != app.look.font {
        app.look.font.clone_from(&font);
        match font {
            Some(family) => {
                let folder = app.client.root().join("fonts");
                tasks.push(Task::perform(
                    backcord_core::look_tools::google_font(family.clone(), folder),
                    move |faces| message(Event::Font(family, faces.map(Arc::new))),
                ));
            }
            None => {
                if std::mem::take(&mut app.look.font_shown) {
                    backcord_iced_kit::fonts::drop_custom_face();
                    app.show_roster(false);
                }
            }
        }
    }
    Task::batch(tasks)
}

/// The theme's own accent again, after Living Accent's.
fn untint(app: &mut App) {
    if app.look.accent.take().is_some() {
        let theme = app.themes.shown();
        app.show_theme(theme);
    }
}

/// The theme chosen, with Living Accent's colour while it shows one.
pub fn themed(app: &App) -> crate::theme::Theme {
    let theme = app.themes.shown();
    match app.look.accent {
        Some(colour) => tinted(theme, colour),
        None => theme,
    }
}

/// `theme` with its accent `colour` (0xRRGGBB): its hover a shade
/// darker, the text on it black or white as it reads best, and its soft
/// tint a quarter of it.
pub fn tinted(mut theme: crate::theme::Theme, colour: u32) -> crate::theme::Theme {
    let accent = crate::style::hex(colour);
    let shade = |value: f32| value * 0.85;
    let light = 0.2126 * accent.r + 0.7152 * accent.g + 0.0722 * accent.b;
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
    theme.worked_out()
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::More(event) => crate::look_more::update(app, event),
        Event::Emojiplus(event) => crate::emojiplus::update(app, event),
        Event::Accent(url, colour) => {
            if app.look.cover.as_deref() == Some(url.as_str())
                && is_on(&app.layout.prefs, Look::LivingAccent)
            {
                match colour {
                    Some(colour) => {
                        app.look.accent = Some(colour);
                        let theme = themed(app);
                        app.show_theme(theme);
                    }
                    None => untint(app),
                }
            }
            Task::none()
        }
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
                Err(why) => app.client.app.state.notice = Some(t(why)),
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
            match path {
                Some(path) => {
                    let path = path.to_string_lossy().into_owned();
                    // Read again: the file may have changed since it was last.
                    ICONS.with_borrow_mut(|icons| icons.remove(&path));
                    if icon(&path).is_none() {
                        app.client.app.state.notice =
                            Some(tr("BACKCORD couldn't read that picture.").to_owned());
                        return Task::none();
                    }
                    app.layout.prefs.look_text.insert(key, path);
                }
                None => {
                    app.layout.prefs.look_text.remove(&key);
                }
            }
            crate::layout::store(app.client.root(), "look_text", &app.layout.prefs.look_text);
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
    /// Custom Folder Icons' pictures, read once each, by file.
    static ICONS: RefCell<HashMap<String, Option<Handle>>> = RefCell::new(HashMap::new());
}

/// The picture at `path`, cut square and sized for the rail, read the
/// first time it's asked for.
fn icon(path: &str) -> Option<Handle> {
    ICONS.with_borrow_mut(|icons| {
        icons
            .entry(path.to_owned())
            .or_insert_with(|| {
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
            })
            .clone()
    })
}

/// A closed folder's face with Custom Folder Icons: its picture, `side`
/// across with `radius` corners; none without one.
pub fn folder_face<'a>(
    prefs: &Prefs,
    folder: &str,
    side: f32,
    radius: f32,
) -> Option<Element<'a, Message>> {
    let handle = icon(look_plugins::folder_icon(prefs, folder)?)?;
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

    #[test]
    fn living_accent_tints_the_accent_and_what_reads_on_it() {
        let theme = crate::themes::Themes {
            custom: Vec::new(),
            chosen: None,
        }
        .shown();
        let red = tinted(theme.clone(), 0xff2020);
        assert_eq!(red.accent, crate::style::hex(0xff2020));
        assert_eq!(red.on_accent, Color::WHITE);
        assert!(red.accent_hover.r < red.accent.r);
        let yellow = tinted(theme, 0xffff80);
        assert_eq!(yellow.on_accent, Color::BLACK);
    }
}
