//! What the plug-ins of `settings/pages/compose_extras_page.rs` do in the window:
//! Auto Code Block wraps code pasted in the composer (`code_paste.rs`);
//! Remember Reading Position keeps the message read in each conversation
//! and goes back to it; JSON Tree (`json_tree.rs`) and LaTeX Preview
//! (`latex_preview.rs`) draw under a message; BUZZ! sends a buzz and shakes the
//! window at one; Image Folder shows a folder's pictures to attach; GIF
//! Converter makes a picture or a video into a GIF
//! (`backcord_core::gif_converter`). Paste Tables (`table_paste.rs`) and
//! Answer Tray (`answer_tray.rs`) have their bars over the composer.

use std::{
    collections::{HashMap, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use backcord_core::{
    application::Action,
    chat::{Alert, ChatMessage, Picture},
};
use backcord_iced_kit::i18n::{t, tr};
use iced::{
    Element, Length, Point, Size, Subscription, Task,
    widget::{Space, column, container, mouse_area, row, text},
    window,
};

use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message},
    controls::{Kind, action},
    ctx::Ctx,
    form,
    layout::Prefs,
    media::{Fit, Shot},
    menus::{MenuAct, MenuRow},
    pictures::Icon,
    settings::{
        Event as SettingsEvent, Pref,
        compose_extras_page::{self as plugins, ComposeExtras, Setting},
    },
};

/// A buzz, as Buzzcord sends it: this message alone.
pub const BUZZ: &str = "BUZZ!!!";
/// The least time between two shakes, how often the window moves in one,
/// how many times, and how far.
const BUZZ_REST: Duration = Duration::from_secs(4);
const BUZZ_FRAME: Duration = Duration::from_millis(32);
const BUZZ_MOVES: usize = 16;
const BUZZ_FAR: f32 = 12.0;
/// A buzz older than this, in seconds, as its conversation shows it again,
/// shakes nothing.
const BUZZ_FRESH: u64 = 90;
/// The most places Remember Reading Position keeps, and how long a place
/// that changed waits before it's kept.
const PLACES: usize = 200;
const PLACE_WAIT: Duration = Duration::from_secs(2);
/// What the core says of a jump whose message it can't find.
const NOT_FOUND: &str = "BACKCORD couldn't find that message. It may have been deleted.";
/// Image Folder: the pictures a page shows, across and in all, a tile's
/// side, and the most pictures of a folder listed.
const ACROSS: usize = 6;
const PAGE: usize = 24;
const TILE: f32 = 96.0;
const LISTED: usize = 5000;
/// The rows' keys, as `MenuAct::ComposeExtras` carries them.
const ROW_BUZZ: &str = "buzz";
const ROW_FOLDER: &str = "folder";
const ROW_GIF: &str = "gif";
const ROW_SAVE: &str = "save/";

#[derive(Clone, Debug)]
pub enum Event {
    /// JSON Tree: an object or a list clicked.
    JsonToggle(String),
    /// BUZZ!: where the window is as a shake starts, and its next move.
    BuzzAt(Option<Point>),
    BuzzStep,
    /// Image Folder: its settings' Choose Folder and what was chosen; its
    /// dialog opened, the folder's pictures listed, one's tile made, a
    /// page turned, a picture chosen, the dialog closed.
    PickFolder,
    FolderPicked(Option<PathBuf>),
    FolderOpen,
    FolderListed(PathBuf, Result<Vec<PathBuf>, String>),
    FolderTile(PathBuf, Option<Arc<Picture>>),
    FolderPage(usize),
    FolderChoose(PathBuf),
    FolderClose,
    /// Image Folder: where the message's file of this place goes, or none
    /// without its folder.
    FolderSave(String, usize, Option<PathBuf>),
    /// GIF Converter: the file chosen for the room its dialog was opened in,
    /// and the GIF made of it for that room.
    GifPicked(String, Option<PathBuf>),
    GifMade(String, Result<PathBuf, String>),
    /// Paste Tables' bar and Answer Tray's.
    Table(crate::table_paste::Event),
    Answers(crate::answer_tray::Event),
}

/// Image Folder's dialog while it's open.
pub struct Folder {
    pub(crate) path: PathBuf,
    /// Its pictures, newest first; none while they're listed.
    pub(crate) files: Option<Vec<PathBuf>>,
    failed: Option<String>,
    page: usize,
    /// The tiles of the page showing, by path: none while one is made.
    tiles: HashMap<PathBuf, Option<Arc<Picture>>>,
}

/// What they keep while BACKCORD runs.
#[derive(Default)]
pub struct State {
    /// Remember Reading Position: the conversation showing, the message
    /// read in it (none at its end), the one being gone back to, and
    /// since when a change waits to be kept.
    place_room: Option<String>,
    place_item: Option<String>,
    place_restoring: Option<String>,
    place_changed: Option<Instant>,
    /// BUZZ!: the conversation whose messages were last looked at and its
    /// newest then, when the window last shook, and the shake going on:
    /// where the window was and how many moves it made.
    buzz_seen: crate::fun::Seen,
    pub(crate) buzzed: Option<Instant>,
    pub(crate) shake: Option<(Point, usize)>,
    /// Image Folder's dialog.
    pub folder: Option<Folder>,
    /// GIF Converter is making one.
    pub(crate) converting: bool,
    /// The account it's for was left meanwhile.
    converting_left: bool,
}

impl State {
    /// The account was left: Image Folder's pictures would be attached as the
    /// next one, and so would the GIF being made.
    pub(crate) fn account_left(&mut self) {
        let Self {
            folder,
            converting,
            converting_left,
            // Follow the conversation showing.
            place_room: _,
            place_item: _,
            place_restoring: _,
            place_changed: _,
            buzz_seen: _,
            buzzed: _,
            shake: _,
        } = self;
        *folder = None;
        *converting_left = *converting;
    }
}

fn on(prefs: &Prefs, plugin: ComposeExtras) -> bool {
    plugins::is_on(prefs, plugin)
}

fn message(event: Event) -> Message {
    Message::ComposeExtras(event)
}

/// BUZZ!'s clock, while the window shakes.
pub fn subscriptions(app: &App) -> Vec<Subscription<Message>> {
    if app.compose_extras.shake.is_some() {
        vec![iced::time::every(BUZZ_FRAME).map(|_| message(Event::BuzzStep))]
    } else {
        Vec::new()
    }
}

// Auto Code Block.

/// What a paste puts in the composer: `pasted`, or with Auto Code Block on
/// and code in it, the code in a block. `before` is the text up to the
/// caret: in a block left open, what's pasted stays as it is.
pub fn pasted(prefs: &Prefs, before: &str, pasted: Option<String>) -> Option<String> {
    let text = pasted?;
    if on(prefs, ComposeExtras::AutoCodeBlock)
        && !crate::code_paste::in_block(before)
        && let Some(wrapped) = crate::code_paste::wrapped(&text)
    {
        return Some(wrapped);
    }
    Some(text)
}

// Remember Reading Position.

/// The message at the view's top while earlier messages are read; none at
/// the end.
fn reading(app: &App) -> Option<&str> {
    let timeline = &app.timeline;
    if timeline.at_end || timeline.messages.is_empty() {
        return None;
    }
    let (index, _) = timeline.top_row();
    Some(timeline.messages[index].item.as_str())
}

/// `places` with `room`'s place set to `item`, or forgotten with none: the
/// newest last, the oldest let go past the most kept. Whether it changed.
pub fn place_set(places: &mut Vec<(String, String)>, room: &str, item: Option<&str>) -> bool {
    let at = places.iter().position(|(kept, _)| kept == room);
    match (at, item) {
        (Some(at), Some(item)) if places[at].1 == item => false,
        (None, None) => false,
        (at, item) => {
            if let Some(at) = at {
                places.remove(at);
            }
            if let Some(item) = item {
                places.push((room.to_owned(), item.to_owned()));
                if places.len() > PLACES {
                    let over = places.len() - PLACES;
                    places.drain(..over);
                }
            }
            true
        }
    }
}

/// After each message: the place read in the conversation showing is
/// noted, kept a moment after it stops changing and as the conversation is
/// left, and a conversation opened goes back to its place.
pub fn place_sync(app: &mut App) {
    if !on(&app.layout.prefs, ComposeExtras::ReadingPlace) || crate::chatwin::is_child() {
        if app.compose_extras.place_room.is_some() {
            app.compose_extras.place_room = None;
            app.compose_extras.place_item = None;
            app.compose_extras.place_restoring = None;
            app.compose_extras.place_changed = None;
        }
        return;
    }
    let state = app.client.state();
    let showing = state.selected.as_deref().filter(|_| state.shows_text());
    if showing != app.compose_extras.place_room.as_deref() {
        // Another conversation: the one left keeps its place, and this one
        // goes back to its own.
        let showing = showing.map(str::to_owned);
        place_keep(app);
        app.compose_extras.place_item = None;
        app.compose_extras.place_restoring = None;
        app.compose_extras.place_room = showing;
        let Some(room) = app.compose_extras.place_room.as_deref() else {
            return;
        };
        let kept = app
            .layout
            .prefs
            .mq2_places
            .iter()
            .find(|(kept, _)| kept == room)
            .map(|(_, item)| item.clone());
        // A jump on its way already (a link's, a search's) wins.
        if let Some(item) = kept
            && app.client.state().jump.is_none()
        {
            app.compose_extras.place_item = Some(item.clone());
            app.compose_extras.place_restoring = Some(item.clone());
            app.client.dispatch(Action::Jump(item));
            app.dirty = true;
        }
        return;
    }
    if app.compose_extras.place_room.is_none() {
        return;
    }
    // Going back: the place stays as kept until the timeline is there.
    if let Some(restoring) = &app.compose_extras.place_restoring {
        let there = app
            .timeline
            .jumped
            .as_ref()
            .is_some_and(|(item, _)| item == restoring);
        if !there {
            // Its message is gone: the place is forgotten, without the
            // notice a jump of one's own would get.
            if app.client.state().notice.as_deref() == Some(NOT_FOUND) {
                app.client.app.state.notice = None;
                app.compose_extras.place_restoring = None;
                app.compose_extras.place_item = None;
                place_keep(app);
                app.dirty = true;
                return;
            }
            if place_awaited(app, restoring) {
                return;
            }
        }
        app.compose_extras.place_restoring = None;
    }
    let read = reading(app);
    if read != app.compose_extras.place_item.as_deref() {
        app.compose_extras.place_item = read.map(str::to_owned);
        app.compose_extras.place_changed = Some(Instant::now());
    } else if app
        .compose_extras
        .place_changed
        .is_some_and(|since| since.elapsed() >= PLACE_WAIT)
    {
        place_keep(app);
    }
}

/// Whether the place `item` still stands though the timeline isn't there:
/// its jump is on its way, or its messages wouldn't load and nothing else
/// was read since. One left for the newest messages, or for others read,
/// doesn't.
fn place_awaited(app: &App, item: &str) -> bool {
    let core = &app.client.app;
    core.seeks()
        || core.state.jump.as_ref().is_some_and(|(to, _)| to == item)
        || (!core.seek_left() && reading(app).is_none())
}

/// Keeps the place noted for the conversation showing, if it changed.
fn place_keep(app: &mut App) {
    app.compose_extras.place_changed = None;
    let Some(room) = app.compose_extras.place_room.as_deref() else {
        return;
    };
    // Left before the timeline went back: the place is as it was.
    if app.compose_extras.place_restoring.is_some() {
        return;
    }
    if place_set(
        &mut app.layout.prefs.mq2_places,
        room,
        app.compose_extras.place_item.as_deref(),
    ) {
        crate::layout::store(
            app.client.root(),
            "mq2_places",
            &app.layout.prefs.mq2_places,
        );
    }
}

// JSON Tree and LaTeX Preview.

/// What they draw under `message`.
pub fn under<'a>(ctx: Ctx<'a>, message: &'a ChatMessage) -> Vec<Element<'a, Message>> {
    if message.notice.is_some() || message.deleted {
        return Vec::new();
    }
    let mut lines = crate::latex_preview::under(ctx, message);
    lines.extend(crate::json_tree::under(ctx, message));
    lines
}

// BUZZ!

/// Whether `body` is a buzz.
pub fn is_buzz(body: &str) -> bool {
    body.trim() == BUZZ
}

/// The buzz's sound: two short low rasps, 48 kHz interleaved stereo.
fn buzz_samples() -> Vec<i16> {
    const RATE: usize = 48_000;
    let length = RATE * 55 / 100;
    let mut samples = Vec::with_capacity(length * 2);
    for at in 0..length {
        let seconds = at as f32 / RATE as f32;
        // Silent between the two rasps.
        let sounding = !(0.24..0.31).contains(&seconds);
        // A square wave with an overtone, faded in and out over 10 ms.
        let low = if (seconds * 92.0).fract() < 0.5 {
            1.0
        } else {
            -1.0
        };
        let high = if (seconds * 184.0).fract() < 0.5 {
            0.4
        } else {
            -0.4
        };
        let edge = (at.min(length - at) as f32 / 480.0).min(1.0);
        let level = if sounding {
            (low + high) * edge * 7000.0
        } else {
            0.0
        };
        let sample = level as i16;
        samples.extend([sample, sample]);
    }
    samples
}

/// A buzz came from `who`: the window shakes with its sound and a notice
/// says who buzzed, unless it shook a moment ago.
fn buzzed(app: &mut App, who: &str) -> Task<Message> {
    if app
        .compose_extras
        .buzzed
        .is_some_and(|last| last.elapsed() < BUZZ_REST)
    {
        return Task::none();
    }
    app.compose_extras.buzzed = Some(Instant::now());
    let prefs = &app.layout.prefs;
    let sound = plugins::text_of(prefs, plugins::BUZZ_SOUND) != "off";
    let shake = plugins::text_of(prefs, plugins::BUZZ_SHAKE) != "off";
    // Reduce motion, or maximized: the taskbar still says so, the window
    // stays put.
    let moves = shake && app.can_shake();
    if sound {
        backcord_core::sounds::play_made(buzz_samples(), 0.8, None);
    }
    app.client.dispatch(Action::Notice(if who.is_empty() {
        tr("You got a BUZZ!").to_owned()
    } else {
        t(format!("{who} sent you a BUZZ!"))
    }));
    app.dirty = true;
    match app.shell.window {
        Some(id) if shake => Task::batch([
            window::request_user_attention(id, Some(window::UserAttention::Informational)),
            if moves {
                window::position(id).map(|at| message(Event::BuzzAt(at)))
            } else {
                Task::none()
            },
        ]),
        _ => Task::none(),
    }
}

/// Where the window is at move `step` of a shake that began at `origin`:
/// side to side and a little up and down, less each time, and back.
pub fn shaken(origin: Point, step: usize) -> Point {
    if step >= BUZZ_MOVES {
        return origin;
    }
    let left = (BUZZ_MOVES - step) as f32 / BUZZ_MOVES as f32;
    let side = if step.is_multiple_of(2) { 1.0 } else { -1.0 };
    let lift = if step % 4 < 2 { 0.35 } else { -0.35 };
    Point::new(
        origin.x + side * BUZZ_FAR * left,
        origin.y + lift * BUZZ_FAR * left,
    )
}

/// A notification's message: a buzz in a DM or a group chat shakes the
/// window.
pub fn buzz_alert(app: &mut App, alert: &Alert) -> Task<Message> {
    if alert.call
        || alert.notice.is_some()
        || !is_buzz(&alert.body)
        || !on(&app.layout.prefs, ComposeExtras::Buzz)
        || crate::chatwin::is_child()
    {
        return Task::none();
    }
    let direct = app
        .client
        .state()
        .rooms
        .iter()
        .any(|room| room.id == alert.room && room.direct);
    if !direct {
        return Task::none();
    }
    let who = alert.title.clone();
    buzzed(app, &who)
}

/// The open conversation's new messages: a buzz from someone else in a DM
/// or a group chat shakes the window. Those already there as it opened
/// shake nothing.
pub fn buzz_heard(app: &mut App) -> Task<Message> {
    if !on(&app.layout.prefs, ComposeExtras::Buzz) || crate::chatwin::is_child() {
        return Task::none();
    }
    let state = app.client.state();
    let fresh = crate::fun::fresh_since(&mut app.compose_extras.buzz_seen, state);
    let now = backcord_core::clock::now_ms() / 1000;
    let who = state
        .selected_room()
        .filter(|room| room.direct)
        .and_then(|_| {
            fresh.iter().rev().find(|message| {
                !message.own
                    && !message.deleted
                    && is_buzz(&message.body)
                    && message.timestamp + BUZZ_FRESH >= now
            })
        })
        .map(|message| message.author.clone());
    match who {
        Some(who) => buzzed(app, &who),
        None => Task::none(),
    }
}

// The composer's + menu, and a picture's.

/// Whether one of them has a row for the composer's + menu here.
pub fn has_rows(prefs: &Prefs, state: &backcord_core::application::AppState) -> bool {
    on(prefs, ComposeExtras::ImageFolder)
        || on(prefs, ComposeExtras::GifConverter)
        || buzz_here(prefs, state)
}

/// Whether BUZZ! is on and the conversation showing is a DM or a group
/// chat this account can write in.
fn buzz_here(prefs: &Prefs, state: &backcord_core::application::AppState) -> bool {
    on(prefs, ComposeExtras::Buzz)
        && state.can_write()
        && state.selected_room().is_some_and(|room| room.direct)
}

fn menu_row(key: &str, label: &'static str, icon: Icon) -> MenuRow {
    MenuRow::new(MenuAct::ComposeExtras, tr(label), icon).key(key)
}

/// Their rows in the composer's + menu.
pub fn composer_rows(app: &App) -> Vec<MenuRow> {
    let prefs = &app.layout.prefs;
    let mut rows = Vec::new();
    if on(prefs, ComposeExtras::ImageFolder) {
        rows.push(menu_row(ROW_FOLDER, "Image Folder", Icon::Image));
    }
    if on(prefs, ComposeExtras::GifConverter) {
        rows.push(MenuRow {
            disabled: app.compose_extras.converting,
            ..menu_row(ROW_GIF, "Convert to GIF", Icon::Gif)
        });
    }
    if buzz_here(prefs, app.client.state()) {
        rows.push(menu_row(ROW_BUZZ, "BUZZ!", Icon::Bell));
    }
    rows
}

/// Image Folder's row in a picture's menu: Save to Image Folder, while a
/// folder is chosen.
pub fn save_row(app: &App, rows: &mut Vec<MenuRow>, index: usize, video: bool) {
    let prefs = &app.layout.prefs;
    if on(prefs, ComposeExtras::ImageFolder)
        && !video
        && !app.client.state().preview
        && !plugins::text_of(prefs, plugins::FOLDER).trim().is_empty()
    {
        rows.push(menu_row(
            &format!("{ROW_SAVE}{index}"),
            "Save to Image Folder",
            Icon::Download,
        ));
    }
}

/// Where a file called `name` is saved in `folder`, none when that isn't
/// there: a name no file has, nor one of the last given, which are still
/// downloading. It asks the disk, so it's called off the window's thread.
fn place_to_save(folder: &Path, name: &str) -> Option<PathBuf> {
    /// The most names remembered as given.
    const GIVEN_KEPT: usize = 32;
    static GIVEN: Mutex<VecDeque<PathBuf>> = Mutex::new(VecDeque::new());
    if !folder.is_dir() {
        return None;
    }
    let mut given = GIVEN.lock().unwrap_or_else(PoisonError::into_inner);
    let path = name_not(folder, name, |path| {
        given.iter().any(|given| given == path) || path.exists()
    });
    if given.len() >= GIVEN_KEPT {
        given.pop_front();
    }
    given.push_back(path.clone());
    Some(path)
}

/// `name` in `folder`, or numbered before its extension while `taken`.
fn name_not(folder: &Path, name: &str, taken: impl Fn(&Path) -> bool) -> PathBuf {
    let whole = folder.join(name);
    if !taken(&whole) {
        return whole;
    }
    let named = Path::new(name);
    let stem = named
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or(name);
    let extension = named.extension().and_then(|extension| extension.to_str());
    (2..10_000)
        .map(|count| match extension {
            Some(extension) => folder.join(format!("{stem} ({count}).{extension}")),
            None => folder.join(format!("{stem} ({count})")),
        })
        .find(|path| !taken(path))
        .unwrap_or(whole)
}

/// A row of theirs was chosen, for the message `item` if it's a message's.
pub fn menu_act(
    app: &mut App,
    key: &str,
    item: Option<String>,
    focus: Task<Message>,
) -> Task<Message> {
    if key == crate::answer_tray::ROW {
        return match item {
            Some(item) => crate::answer_tray::toggle(app, &item, focus),
            None => focus,
        };
    }
    if let Some(index) = key.strip_prefix(ROW_SAVE) {
        let (Some(item), Ok(index)) = (item, index.parse::<usize>()) else {
            return focus;
        };
        let folder = PathBuf::from(plugins::text_of(&app.layout.prefs, plugins::FOLDER).trim());
        let Some(name) = app
            .client
            .state()
            .message(&item)
            .and_then(|message| message.attachments.get(index))
            .map(|attachment| crate::image_viewer::suggested_name(&attachment.name))
        else {
            return focus;
        };
        // A folder on another computer, or on a disk asleep, answers late.
        let place = Task::perform(
            async move {
                tokio::task::spawn_blocking(move || place_to_save(&folder, &name))
                    .await
                    .ok()
                    .flatten()
            },
            move |path| message(Event::FolderSave(item, index, path)),
        );
        return Task::batch([focus, place]);
    }
    match key {
        ROW_BUZZ => {
            if let Some(room) = app.client.state().selected.clone()
                && buzz_here(&app.layout.prefs, app.client.state())
            {
                app.client.dispatch(Action::ReplyFromNotification {
                    room,
                    text: BUZZ.to_owned(),
                });
            }
            Task::batch([focus, app.sync()])
        }
        ROW_FOLDER => update(app, Event::FolderOpen),
        ROW_GIF => {
            // The GIF goes here, wherever the window is once the file is
            // chosen.
            let room = app.client.state().selected.clone().unwrap_or_default();
            Task::batch([
                focus,
                Task::perform(
                    async {
                        crate::file_dialog::new()
                            .set_title(tr("Convert to GIF"))
                            .pick_file()
                            .await
                            .map(|file| file.path().to_owned())
                    },
                    move |file| message(Event::GifPicked(room, file)),
                ),
            ])
        }
        _ => focus,
    }
}

// Image Folder.

/// The pictures in `folder` itself, newest first.
pub fn pictures_in(folder: &Path) -> Result<Vec<PathBuf>, String> {
    let entries =
        std::fs::read_dir(folder).map_err(|_| "BACKCORD couldn't read the folder.".to_owned())?;
    let mut found: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let pictured = path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| {
                    ["png", "jpg", "jpeg", "gif", "webp"]
                        .iter()
                        .any(|known| extension.eq_ignore_ascii_case(known))
                });
            let about = entry.metadata().ok()?;
            (pictured && about.is_file()).then(|| {
                (
                    about
                        .modified()
                        .unwrap_or(std::time::SystemTime::UNIX_EPOCH),
                    path,
                )
            })
        })
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    found.truncate(LISTED);
    Ok(found.into_iter().map(|(_, path)| path).collect())
}

/// The page's files.
fn page_of(folder: &Folder) -> &[PathBuf] {
    let files = folder.files.as_deref().unwrap_or_default();
    let from = (folder.page * PAGE).min(files.len());
    &files[from..(from + PAGE).min(files.len())]
}

/// Makes the tiles of the page showing that aren't made, off the window's
/// thread, and lets go of the other pages'.
fn tiles(app: &mut App) -> Task<Message> {
    let Some(folder) = app.compose_extras.folder.as_mut() else {
        return Task::none();
    };
    let page: Vec<PathBuf> = page_of(folder).to_vec();
    folder.tiles.retain(|path, _| page.contains(path));
    let mut tasks = Vec::new();
    for path in page {
        if folder.tiles.contains_key(&path) {
            continue;
        }
        folder.tiles.insert(path.clone(), None);
        tasks.push(Task::perform(
            {
                let path = path.clone();
                async move {
                    tokio::task::spawn_blocking(move || {
                        // Read where it is: a moving picture's frames stay
                        // in its file.
                        backcord_core::chat::decode_picture_at(&path, 192, 192).map(Arc::new)
                    })
                    .await
                    .ok()
                    .flatten()
                }
            },
            move |picture| message(Event::FolderTile(path, picture)),
        ));
    }
    Task::batch(tasks)
}

/// Lists `path`'s pictures off the window's thread.
fn list(path: PathBuf) -> Task<Message> {
    Task::perform(
        {
            let path = path.clone();
            async move {
                tokio::task::spawn_blocking(move || pictures_in(&path))
                    .await
                    .unwrap_or_else(|_| Err("BACKCORD couldn't read the folder.".into()))
            }
        },
        move |listed| message(Event::FolderListed(path, listed)),
    )
}

/// Whether Image Folder's dialog is open.
pub fn open(state: &State) -> bool {
    state.folder.is_some()
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Table(event) => crate::table_paste::update(app, event),
        Event::Answers(event) => crate::answer_tray::update(app, event),
        Event::JsonToggle(key) => {
            crate::json_tree::toggle(key);
            Task::none()
        }
        Event::BuzzAt(at) => {
            app.compose_extras.shake = at.map(|at| (at, 0));
            Task::none()
        }
        Event::BuzzStep => {
            let (Some((origin, step)), Some(id)) =
                (app.compose_extras.shake.as_mut(), app.shell.window)
            else {
                app.compose_extras.shake = None;
                return Task::none();
            };
            *step += 1;
            let to = shaken(*origin, *step);
            if *step >= BUZZ_MOVES {
                app.compose_extras.shake = None;
            }
            window::move_to(id, to)
        }
        Event::PickFolder => Task::perform(
            async {
                crate::file_dialog::new()
                    .set_title(tr("Image Folder"))
                    .pick_folder()
                    .await
                    .map(|folder| folder.path().to_owned())
            },
            |folder| message(Event::FolderPicked(folder)),
        ),
        Event::FolderPicked(None) => Task::none(),
        Event::FolderPicked(Some(path)) => {
            let set = app.settings_apply(SettingsEvent::Pref(Pref::ComposeExtras(Setting::Text(
                plugins::FOLDER,
                path.display().to_string(),
            ))));
            // The dialog open on another folder shows this one.
            let listed = if app.compose_extras.folder.is_some() {
                update(app, Event::FolderOpen)
            } else {
                Task::none()
            };
            Task::batch([set, listed])
        }
        Event::FolderOpen => {
            app.win.menu = None;
            let written = plugins::text_of(&app.layout.prefs, plugins::FOLDER).trim();
            let path = PathBuf::from(written);
            let chosen = !written.is_empty();
            app.compose_extras.folder = Some(Folder {
                path: path.clone(),
                files: (!chosen).then(Vec::new),
                failed: None,
                page: 0,
                tiles: HashMap::new(),
            });
            if chosen { list(path) } else { Task::none() }
        }
        Event::FolderListed(path, listed) => {
            let Some(folder) = app
                .compose_extras
                .folder
                .as_mut()
                .filter(|folder| folder.path == path)
            else {
                return Task::none();
            };
            match listed {
                Ok(files) => folder.files = Some(files),
                Err(why) => {
                    folder.files = Some(Vec::new());
                    folder.failed = Some(why);
                }
            }
            tiles(app)
        }
        Event::FolderTile(path, picture) => {
            if let Some(tile) = app
                .compose_extras
                .folder
                .as_mut()
                .and_then(|folder| folder.tiles.get_mut(&path))
            {
                *tile = picture;
            }
            Task::none()
        }
        Event::FolderPage(page) => {
            if let Some(folder) = app.compose_extras.folder.as_mut() {
                let pages = folder.files.as_ref().map_or(0, Vec::len).div_ceil(PAGE);
                folder.page = page.min(pages.saturating_sub(1));
            }
            tiles(app)
        }
        Event::FolderChoose(path) => {
            app.compose_extras.folder = None;
            app.client.dispatch(Action::Stage(vec![path]));
            Task::batch([app.sync(), crate::composer::refocus(app)])
        }
        Event::FolderClose => {
            app.compose_extras.folder = None;
            crate::composer::refocus(app)
        }
        Event::FolderSave(item, index, Some(path)) => {
            app.client
                .dispatch(Action::SaveAttachment { item, index, path });
            app.sync()
        }
        Event::FolderSave(_, _, None) => {
            app.client.dispatch(Action::Notice(
                tr("Image Folder's folder isn't there: choose it again in its settings.")
                    .to_owned(),
            ));
            app.sync()
        }
        Event::GifPicked(_, None) => Task::none(),
        Event::GifPicked(room, Some(source)) => {
            if app.compose_extras.converting {
                return Task::none();
            }
            app.compose_extras.converting = true;
            let prefs = &app.layout.prefs;
            let side =
                backcord_core::gif_converter::side(plugins::text_of(prefs, plugins::GIF_SIDE));
            let fps = backcord_core::gif_converter::fps(plugins::text_of(prefs, plugins::GIF_FPS));
            app.client
                .dispatch(Action::Notice(tr("Converting to GIF…").to_owned()));
            Task::batch([
                app.sync(),
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || gif_of(&source, side, fps))
                            .await
                            .unwrap_or_else(|_| Err("BACKCORD couldn't write the GIF.".into()))
                    },
                    move |made| message(Event::GifMade(room, made)),
                ),
            ])
        }
        Event::GifMade(room, made) => {
            app.compose_extras.converting = false;
            let left = std::mem::take(&mut app.compose_extras.converting_left);
            match made {
                Ok(_) if left => app.client.dispatch(Action::Notice(
                    tr("You changed account while the GIF was being made: it isn't attached.")
                        .to_owned(),
                )),
                Ok(path) => {
                    app.client.app.state.notice = None;
                    app.client.dispatch(Action::StageIn {
                        room,
                        paths: vec![path],
                    });
                }
                Err(why) => app.client.dispatch(Action::Notice(t(why))),
            }
            Task::batch([app.sync(), crate::composer::refocus(app)])
        }
    }
}

/// `source` as a GIF in a folder of its own in the system's temporary
/// folder, under its own name.
pub(crate) fn gif_of(source: &Path, side: u32, fps: u32) -> Result<PathBuf, String> {
    let failed = |_| "BACKCORD couldn't write the GIF.".to_owned();
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let folder = std::env::temp_dir()
        .join("backcord-gif-converter")
        .join(stamp.to_string());
    std::fs::create_dir_all(&folder).map_err(failed)?;
    let into = folder.join(backcord_core::gif_converter::name(source));
    if let Err(why) = backcord_core::gif_converter::convert(source, &into, side, fps) {
        // Nothing half-written stays behind.
        std::fs::remove_file(&into).ok();
        std::fs::remove_dir(&folder).ok();
        return Err(why);
    }
    Ok(into)
}

/// Image Folder's dialog.
pub fn view<'a>(state: &'a State, ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    let folder = state.folder.as_ref()?;
    let theme = ctx.look.theme;
    let close = message(Event::FolderClose);
    let mut body: Vec<Element<'a, Message>> =
        vec![ctx.look.dialog_head(tr("Image Folder"), close.clone())];
    let choose = |kind| -> Element<'a, Message> {
        action(
            theme,
            tr("Choose Folder"),
            kind,
            Some(message(Event::PickFolder)),
        )
        .into()
    };
    let files = folder.files.as_deref();
    let count = files.map_or(0, <[PathBuf]>::len);
    let pages = count.div_ceil(PAGE);
    match files {
        None => body.push(form::note(theme, tr("Looking in the folder…"))),
        Some(_) if folder.path.as_os_str().is_empty() => {
            body.push(form::note(
                theme,
                tr("Choose the folder whose pictures show here."),
            ));
        }
        Some(_) if folder.failed.is_some() => {
            let why = folder.failed.as_deref().unwrap_or_default();
            body.push(form::error(theme, t(why)).into());
        }
        Some([]) => body.push(form::note(
            theme,
            tr("No PNG, JPEG, GIF or WebP pictures in this folder."),
        )),
        Some(_) => {
            let mut grid = column![].spacing(8);
            for files in page_of(folder).chunks(ACROSS) {
                let mut line = row![].spacing(8);
                for path in files {
                    let size = Size::new(TILE, TILE);
                    let picture = folder.tiles.get(path).and_then(Option::as_ref);
                    let tile = ctx.shot(Shot::new(picture, size).fit(Fit::Cover).radius(6.0));
                    line = line.push(
                        mouse_area(container(tile).width(TILE).height(TILE))
                            .on_press(message(Event::FolderChoose(path.clone())))
                            .interaction(iced::mouse::Interaction::Pointer)
                            .by_keys(
                                path.file_name()
                                    .unwrap_or(path.as_os_str())
                                    .to_string_lossy(),
                                theme.text,
                            ),
                    );
                }
                grid = grid.push(line);
            }
            body.push(grid.into());
        }
    }
    if !folder.path.as_os_str().is_empty() {
        body.push(
            text(folder.path.display().to_string())
                .size(12)
                .color(theme.muted)
                .wrapping(text::Wrapping::WordOrGlyph)
                .into(),
        );
    }
    let mut buttons: Vec<Element<'a, Message>> = Vec::new();
    if pages > 1 {
        buttons.push(
            action(
                theme,
                tr("Previous"),
                Kind::Plain,
                (folder.page > 0).then(|| message(Event::FolderPage(folder.page - 1))),
            )
            .into(),
        );
        buttons.push(
            container(
                text(t(format!("Page {} of {pages}", folder.page + 1)))
                    .size(13)
                    .color(theme.secondary),
            )
            .center_y(Length::Shrink)
            .into(),
        );
        buttons.push(
            action(
                theme,
                tr("Next"),
                Kind::Plain,
                (folder.page + 1 < pages).then(|| message(Event::FolderPage(folder.page + 1))),
            )
            .into(),
        );
        buttons.push(Space::new().width(Length::Fill).into());
    }
    buttons.push(choose(if count == 0 {
        Kind::Primary
    } else {
        Kind::Plain
    }));
    body.push(
        row(buttons)
            .spacing(8)
            .align_y(iced::Alignment::Center)
            .into(),
    );
    let width = ACROSS as f32 * TILE + (ACROSS - 1) as f32 * 8.0 + 40.0;
    Some(ctx.look.framed(body, width, close))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_set_moved_to_the_end_and_forgotten() {
        let mut places = Vec::new();
        assert!(place_set(&mut places, "a", Some("1")));
        assert!(place_set(&mut places, "b", Some("2")));
        assert!(!place_set(&mut places, "a", Some("1")), "the same again");
        assert!(place_set(&mut places, "a", Some("3")));
        assert_eq!(
            places,
            [
                ("b".to_owned(), "2".to_owned()),
                ("a".to_owned(), "3".to_owned())
            ]
        );
        assert!(place_set(&mut places, "b", None));
        assert!(!place_set(&mut places, "b", None), "nothing to forget");
        assert_eq!(places.len(), 1);
        for count in 0..PLACES + 20 {
            place_set(&mut places, &count.to_string(), Some("x"));
        }
        assert_eq!(places.len(), PLACES);
        assert!(!places.iter().any(|(room, _)| room == "a"), "the oldest go");
    }

    #[test]
    fn a_buzz_is_that_message_alone_and_its_shake_ends_where_it_began() {
        assert!(is_buzz("BUZZ!!!") && is_buzz(" BUZZ!!!\n"));
        assert!(!is_buzz("BUZZ!!! lol") && !is_buzz("buzz!!!") && !is_buzz(""));
        let origin = Point::new(100.0, 50.0);
        assert_ne!(shaken(origin, 1), origin);
        assert!((shaken(origin, 1).x - origin.x).abs() <= BUZZ_FAR);
        assert_eq!(shaken(origin, BUZZ_MOVES), origin);
        let samples = buzz_samples();
        assert_eq!(samples.len() % 2, 0);
        assert!(samples.iter().any(|sample| *sample != 0));
        assert_eq!(samples[0], 0, "it fades in");
    }

    #[test]
    fn lists_a_folders_pictures_and_finds_a_free_name() {
        let folder = tempfile::tempdir().unwrap();
        for name in ["a.png", "b.JPG", "notes.txt", "c.gif"] {
            std::fs::write(folder.path().join(name), b"x").unwrap();
        }
        std::fs::create_dir(folder.path().join("inner.png")).unwrap();
        let mut found: Vec<String> = pictures_in(folder.path())
            .unwrap()
            .iter()
            .filter_map(|path| path.file_name()?.to_str().map(str::to_owned))
            .collect();
        found.sort();
        assert_eq!(found, ["a.png", "b.JPG", "c.gif"]);
        assert!(pictures_in(&folder.path().join("gone")).is_err());
        let place = |name| place_to_save(folder.path(), name).unwrap();
        assert_eq!(place("new.png"), folder.path().join("new.png"));
        assert_eq!(place("a.png"), folder.path().join("a (2).png"));
        // Still downloading, so not there yet: the next one went over it.
        assert_eq!(place("new.png"), folder.path().join("new (2).png"));
        assert_eq!(place_to_save(&folder.path().join("gone"), "a.png"), None);
    }
}
