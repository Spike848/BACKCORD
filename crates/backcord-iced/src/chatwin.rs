//! Pop Out Chat: a conversation (a channel, a DM, a group, a thread, a forum
//! post) in a window of its own, beside BACKCORD's. "Open in New Window" in
//! the conversation's menu, the header's button, Ctrl+Shift and a click on
//! it in the sidebar, or Shift and a middle click there opens one; asked
//! for again, the one open comes to the front.
//!
//! A chat window is another BACKCORD on the same folder and account, as an
//! account's window is (`status.rs`), started with the conversation in
//! [`ROOM`]: the whole client, so sending, replies, reactions, files, typing
//! and reading all work, and Discord keeps it and the main window in step
//! as it does two devices. It shows the conversation alone, with no server
//! list, sidebar or account card; its title is the conversation's name; it
//! keeps its size, place and Stay on Top for each conversation in
//! `chatwin.json`, and leaves `layout.json` to the main window. It has no
//! tray icon, notifications, sounds, keybinds or automations of its own:
//! those stay the main window's. It ends when it's closed, or when the
//! BACKCORD that opened it ends. See docs/client/chatwin.md.

use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap},
    io::{BufRead, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use backcord_core::application::Action;
use iced::{Size, Task, window};
use serde::{Deserialize, Serialize};

use crate::{
    app::{App, Message},
    layout::{Layout, Prefs},
    pictures::Icon,
};

/// The environment variable a chat window is started with: its
/// conversation's id.
pub const ROOM: &str = "BACKCORD_CHAT_WINDOW";
/// Set with it by the BACKCORD that opens the window, which the window
/// then follows on its standard input and tells on its standard output.
const PARENT: &str = "BACKCORD_CHAT_WINDOW_PARENT";
/// Where the windows' places and the ones open are kept, in the data folder.
const FILE: &str = "chatwin.json";

/// A chat window's first size and its least, in the app's units.
const FIRST: Size = Size::new(760.0, 620.0);
const LEAST: Size = Size::new(440.0, 360.0);
/// The most a side is asked to be, whatever the file says.
const MOST: f32 = 16384.0;
/// The most windows opened again at the start.
const RESTORED: usize = 12;
/// How long after the window last moved its place is written.
const KEEP_AFTER: Duration = Duration::from_secs(1);

/// What a chat window is told, and what its buttons ask.
#[derive(Clone, Debug)]
pub enum Event {
    /// The header's button: the conversation in a window of its own.
    Open(String),
    /// A chat window: the account is there, so its conversation opens.
    Show,
    /// A chat window: asked for again in the main window, it comes forward.
    Front,
    /// A chat window: the BACKCORD that opened it ended.
    ParentGone,
    /// A chat window's Stay on Top, or Remove From Top.
    OnTop(bool),
}

/// A chat window's place as `chatwin.json` keeps it: its size in the
/// desktop's pixels, where its frame was, and whether it stays on top.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    pub width: u32,
    pub height: u32,
    pub position: Option<[i32; 2]>,
    pub on_top: bool,
}

/// `chatwin.json`: each conversation's place, and the windows open.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub places: BTreeMap<String, Place>,
    pub open: Vec<String>,
}

/// A chat window the main window opened.
struct Open {
    /// Its process and the pipe it's told on; none in the tests.
    process: Option<(std::process::Child, std::process::ChildStdin)>,
    /// Whether it's in front, as it last said.
    focused: Arc<AtomicBool>,
}

impl Open {
    fn alive(&mut self) -> bool {
        match &mut self.process {
            Some((child, _)) => matches!(child.try_wait(), Ok(None)),
            None => true,
        }
    }

    /// Asks it to come to the front.
    fn front(&mut self) {
        if let Some((_, pipe)) = &mut self.process {
            writeln!(pipe, "front").and_then(|()| pipe.flush()).ok();
        }
    }
}

/// What a chat window knows of itself.
#[derive(Default)]
struct Own {
    /// Its conversation was opened.
    shown: bool,
    on_top: bool,
    /// The place last kept.
    place: Option<Place>,
}

thread_local! {
    /// This BACKCORD is a chat window, of this conversation. The window's
    /// thread reads it; any other reads the same from the environment.
    static CHILD: RefCell<Option<String>> = RefCell::new(from_environment());
    static OWN: RefCell<Own> = RefCell::new(Own::default());
    /// The main window's chat windows, by conversation, and whether those
    /// kept were opened again at this start.
    static WINDOWS: RefCell<HashMap<String, Open>> = RefCell::new(HashMap::new());
    static RESTORED_ONCE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn from_environment() -> Option<String> {
    if cfg!(test) {
        return None;
    }
    std::env::var(ROOM).ok().filter(|room| !room.is_empty())
}

/// Makes this test's thread a chat window of `room`, or the main window.
#[cfg(test)]
pub fn set_child(room: Option<&str>) {
    CHILD.set(room.map(str::to_owned));
    OWN.set(Own::default());
}

/// Makes this test's thread a new start, whose kept windows aren't opened yet.
#[cfg(test)]
pub fn forget_start() {
    RESTORED_ONCE.set(false);
    WINDOWS.with_borrow_mut(HashMap::clear);
}

/// Whether this BACKCORD is a chat window.
pub fn is_child() -> bool {
    CHILD.with_borrow(Option::is_some)
}

/// The conversation this chat window is of.
pub fn child_room() -> Option<String> {
    CHILD.with_borrow(Clone::clone)
}

/// Whether Pop Out Chat is on.
pub fn on(prefs: &Prefs) -> bool {
    prefs.chatwin.unwrap_or(false)
}

/// Whether this window offers Open in New Window: the main one, with the
/// plug-in on.
pub fn offers(app: &App) -> bool {
    on(&app.layout.prefs) && !is_child()
}

/// A click on a conversation in the sidebar with Ctrl and Shift held opens
/// its window.
pub fn click_opens(app: &App) -> bool {
    offers(app) && app.modifiers.control() && app.modifiers.shift()
}

/// A middle click there with Shift held does, in place of a tab.
pub fn middle_opens(app: &App) -> bool {
    offers(app) && app.modifiers.shift()
}

/// The layout a window starts with: as read, or for a chat window, the
/// one [`chat_layout`] makes of it.
pub fn layout(mut layout: Layout) -> Layout {
    if is_child() {
        chat_layout(&mut layout);
    }
    layout
}

/// A chat window's layout: the conversation alone (Focus View with
/// Collapsible UI's channel list and account card hidden), and nothing
/// that acts by itself, which stays the main window's: keybinds, the
/// automations, the presence and status plug-ins, the tools that listen,
/// scheduled messages, Message Logger's log, the update check, sounds,
/// Gift Auto Redeem and Auto-Save Files, Channel Bridge and Giveaway
/// Joiner, and the "mq" plug-ins that drive the desktop or a device
/// (Discord Status and Voice State Export leave a chat window alone
/// themselves, in `mp6.rs`, and so do most "mq" ones in their modules).
/// What changes how a message is written or sent stays as it is: Secret
/// Guard, Undo Send and Confirm Mass Mentions among it.
fn chat_layout(layout: &mut Layout) {
    layout.focus_view = true;
    layout.keybinds.clear();
    layout.channel_tabs = Default::default();
    layout.placement = None;
    let prefs = &mut layout.prefs;
    prefs.collapsible_ui = Some(true);
    prefs.collapse_channels = Some(true);
    prefs.collapse_card = Some(true);
    prefs.chatwin = Some(false);
    prefs.risky_on.clear();
    prefs.tools_on.clear();
    prefs.presence_on.clear();
    prefs.status_cycler = Some(false);
    prefs.auto_bump = Some(false);
    prefs.fake_typing = Some(false);
    prefs.questify = Some(false);
    prefs.scheduled_messages = Some(false);
    prefs.message_logger = Some(false);
    prefs.ghost_ping_alert = Some(false);
    // Media Only and Text Only delete once: from the main window.
    prefs.auto_purge_on.clear();
    prefs.relationship_notifier = Some(false);
    prefs.badge_farmer = Some(false);
    prefs.custom_activity = Some(false);
    prefs.music_presence = Some(false);
    // Each of these writes its file whole, from what its own window saw.
    prefs.name_history = Some(false);
    prefs.presence_lab = Some(false);
    prefs.stalking = Some(false);
    {
        use crate::settings::people_plus::Switch;
        for switch in [Switch::Streaks, Switch::RememberYou] {
            prefs.people_plus.remove(switch.key());
        }
    }
    // A gift is redeemed once and a file saved once: by the main window.
    prefs
        .mp5_on
        .remove(crate::settings::mp5_plugins::Mp5::GiftRedeem.key());
    prefs
        .mp2_on
        .remove(crate::settings::mp2_plugins::Mp2::AutoSaveFiles.key());
    // A message is bridged once and a giveaway joined once, and the
    // lights, the Stream Deck, the MCP server, the media keys, the lyrics
    // in the status, the mixer, the controller and the memory ceiling
    // answer to one window.
    {
        use crate::settings::{
            mq4_plugins::Mq4, mq5_plugins::Mq5, mq6_plugins::Mq6, mq9_plugins::Mq9,
            mq10_plugins::Mq10, mq11_plugins::Mq11, mr1_plugins::Mr1, mr4_plugins::Mr4,
        };
        prefs.mq9_on.remove(Mq9::ChannelBridge.key());
        prefs.mq9_on.remove(Mq9::GiveawayJoiner.key());
        for plugin in [Mq4::Aurora, Mq4::StreamDeck, Mq4::Mcp] {
            prefs.mq4_on.remove(plugin.key());
        }
        for plugin in [Mq5::LyricStatus, Mq5::MediaControls] {
            prefs.mq5_on.remove(plugin.key());
        }
        prefs.mq6_on.remove(Mq6::PriorityDucking.key());
        prefs.mq10_on.remove(Mq10::Controller.key());
        prefs.mq11_on.remove(Mq11::MemoryCeiling.key());
        // Share to a Browser's server goes with the main window's shares.
        prefs
            .mr2_on
            .remove(crate::settings::mr2_plugins::Mr2::BrowserShare.key());
        // The calls' tools are the main window's, as its calls are.
        for plugin in [Mr1::MicVst, Mr1::QuietCall, Mr1::VoiceRelay] {
            prefs.mr1_on.remove(plugin.key());
        }
        // Animated Background's GPU work is the main window's alone.
        prefs
            .mr3_on
            .remove(crate::settings::mr3_plugins::Mr3::Background.key());
        // Bot Manager's bots run in the main window's BACKCORD only.
        prefs
            .mr5_on
            .remove(crate::settings::mr5_plugins::Mr5::BotManager.key());
        // IRC Bridge listens and Folder Mirror sends once: from the main
        // window.
        for plugin in [Mr4::IrcBridge, Mr4::FolderMirror] {
            prefs.mr4_on.remove(plugin.key());
        }
    }
    // Status Alerts and Keep Awake in Calls are the main window's too:
    // told once, asked of the desktop once.
    prefs.status_alerts = Some(false);
    prefs.sysplus_keep_awake = Some(false);
    prefs.check_for_updates = Some(false);
    prefs.island = Some(false);
    prefs.perf_bar = Some(false);
    prefs.disable_all_sounds = true;
}

/// `chatwin.json` as it is; nothing for a missing or unreadable one.
pub fn read_kept(root: &Path) -> Kept {
    std::fs::read(root.join(FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Changes `chatwin.json`, replaced whole: several windows write it.
fn update_kept(root: &Path, change: impl FnOnce(&mut Kept)) {
    let before = read_kept(root);
    let mut kept = before.clone();
    change(&mut kept);
    if kept == before {
        return;
    }
    let beside = root.join(format!("{FILE}.{}.tmp", std::process::id()));
    let written = serde_json::to_vec(&kept)
        .map_err(std::io::Error::other)
        .and_then(|bytes| std::fs::write(&beside, bytes))
        .and_then(|()| std::fs::rename(&beside, root.join(FILE)));
    if let Err(error) = written {
        tracing::warn!(%error, "could not keep the chat windows");
    }
}

/// The place waiting to be written, a moment after the window last moved.
static WAITING: Mutex<Option<(PathBuf, String, Place)>> = Mutex::new(None);

fn keep_later(root: &Path, room: String, place: Place) {
    // The tests' threads share nothing: each writes at once.
    if cfg!(test) {
        update_kept(root, |kept| {
            kept.places.insert(room, place);
        });
        return;
    }
    let first = WAITING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .replace((root.to_owned(), room, place))
        .is_none();
    if first {
        let spawned = std::thread::Builder::new()
            .name("backcord-chatwin-keep".into())
            .stack_size(64 * 1024)
            .spawn(|| {
                std::thread::sleep(KEEP_AFTER);
                flush();
            });
        if spawned.is_err() {
            flush();
        }
    }
}

/// Writes the place waiting, now: as the window ends, too.
pub fn flush() {
    let waiting = WAITING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take();
    if let Some((root, room, place)) = waiting {
        update_kept(&root, |kept| {
            kept.places.insert(room, place);
        });
    }
}

// The main window's part.

/// Opens `room` in a window of its own, or brings the one it has forward.
pub fn open(app: &mut App, room: &str) -> Task<Message> {
    if !offers(app) {
        return Task::none();
    }
    let state = app.client.state();
    if !state
        .rooms
        .iter()
        .any(|known| known.id == room && known.has_text())
    {
        return Task::none();
    }
    let preview = state.preview;
    let root = app.client.root().to_owned();
    if let Err(error) = open_window(&root, room, preview) {
        tracing::warn!(%error, "could not open a chat window");
        app.client.app.state.notice = Some(backcord_iced_kit::i18n::t(format!(
            "Could not open the chat in a new window: {error}"
        )));
    }
    Task::none()
}

fn open_window(root: &Path, room: &str, preview: bool) -> std::io::Result<()> {
    WINDOWS.with_borrow_mut(|windows| {
        windows.retain(|_, open| open.alive());
        if let Some(open) = windows.get_mut(room) {
            open.front();
            return Ok(());
        }
        let open = spawn(root, room, preview)?;
        windows.insert(room.to_owned(), open);
        update_kept(root, |kept| {
            if !kept.open.iter().any(|open| open == room) {
                kept.open.push(room.to_owned());
            }
        });
        Ok(())
    })
}

/// Starts the chat window's BACKCORD: on this one's folder, so with its
/// account, themes and settings, and with pipes to tell it to come forward
/// and to hear whether it's in front. Its end of them closes with this
/// BACKCORD, which is how it knows to end.
#[cfg(not(test))]
fn spawn(root: &Path, room: &str, preview: bool) -> std::io::Result<Open> {
    use std::process::{Command, Stdio};
    let program = std::env::current_exe()?;
    tracing::info!(room, "opening a chat window");
    let mut command = Command::new(program);
    if preview {
        command.arg("--preview");
    }
    // Safe Mode is the chat windows' too.
    if backcord_core::sysplus_safe::active() {
        command.arg("--safe-mode");
    }
    // The renderer this one draws with, which started.
    command.args([
        "--renderer",
        if crate::renderer::gpu() {
            "gpu"
        } else {
            "software"
        },
    ]);
    let mut child = command
        .arg("--data-dir")
        .arg(root)
        .env(ROOM, room)
        .env(PARENT, "1")
        .env_remove("BACKCORD_RESTARTED")
        .env_remove("BACKCORD_GPU_FALLBACK_REASON")
        // Its own size, on the test display too.
        .env_remove("BACKCORD_UI_TEST_SIZE")
        .env_remove("BACKCORD_UI_TEST_CONTROL")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let focused = Arc::new(AtomicBool::new(false));
    if let Some(told) = child.stdout.take() {
        let focused = focused.clone();
        let heard = std::thread::Builder::new()
            .name("backcord-chatwin".into())
            .stack_size(64 * 1024)
            .spawn(move || {
                for line in std::io::BufReader::new(told).lines() {
                    let Ok(line) = line else { break };
                    if let Some(front) = focus_line(&line) {
                        focused.store(front, Ordering::Relaxed);
                    }
                }
                focused.store(false, Ordering::Relaxed);
            });
        if let Err(error) = heard {
            tracing::warn!(%error, "a chat window's focus isn't followed");
        }
    }
    let pipe = child.stdin.take();
    Ok(Open {
        process: pipe.map(|pipe| (child, pipe)),
        focused,
    })
}

/// In the tests nothing starts: what was asked for is kept to read.
#[cfg(test)]
fn spawn(root: &Path, room: &str, preview: bool) -> std::io::Result<Open> {
    SPAWNED.with_borrow_mut(|spawned| spawned.push((root.to_owned(), room.to_owned(), preview)));
    Ok(Open {
        process: None,
        focused: Arc::new(AtomicBool::new(false)),
    })
}

#[cfg(test)]
thread_local! {
    /// The chat windows this test's thread asked for.
    pub static SPAWNED: RefCell<Vec<(PathBuf, String, bool)>> = const { RefCell::new(Vec::new()) };
}

/// Sets whether the chat window of `room` says it's in front.
#[cfg(test)]
pub fn set_focused(room: &str, focused: bool) {
    WINDOWS.with_borrow(|windows| {
        if let Some(open) = windows.get(room) {
            open.focused.store(focused, Ordering::Relaxed);
        }
    });
}

/// What a chat window says of its focus, as a line of its output.
fn focus_line(line: &str) -> Option<bool> {
    match line.trim() {
        "focus 1" => Some(true),
        "focus 0" => Some(false),
        _ => None,
    }
}

/// Whether `room` is read in a chat window in front.
pub fn reading(room: &str) -> bool {
    WINDOWS.with_borrow(|windows| {
        windows
            .get(room)
            .is_some_and(|open| open.focused.load(Ordering::Relaxed))
    })
}

/// Whether an alert stays untold here: all of them in a chat window, whose
/// sounds and notifications are the main window's; in the main window, a
/// message of a conversation read in its chat window in front.
pub fn hushes(alert: &backcord_core::chat::Alert) -> bool {
    is_child() || (!alert.call && !alert.room.is_empty() && reading(&alert.room))
}

/// After each change. A chat window opens its conversation once the
/// account is there; the main window opens those kept again, once, with
/// "Open chat windows again at startup" on, and else forgets them.
pub fn sync(app: &App) -> Task<Message> {
    let state = app.client.state();
    let ready = crate::signin::workspace(app) && (state.preview || state.discord_online);
    if is_child() {
        if ready
            && app.shell.window.is_some()
            && !OWN.with_borrow_mut(|own| std::mem::replace(&mut own.shown, true))
        {
            return Task::done(Message::ChatWin(Event::Show));
        }
        return Task::none();
    }
    if !ready || !on(&app.layout.prefs) || RESTORED_ONCE.replace(true) {
        return Task::none();
    }
    let root = app.client.root().to_owned();
    let kept = read_kept(&root).open;
    if kept.is_empty() {
        return Task::none();
    }
    if !app.layout.prefs.chatwin_restore.unwrap_or(false) {
        update_kept(&root, |kept| kept.open.clear());
        return Task::none();
    }
    let preview = state.preview;
    for room in kept.iter().take(RESTORED) {
        if let Err(error) = open_window(&root, room, preview) {
            tracing::warn!(%error, "could not open a chat window again");
        }
    }
    Task::none()
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Open(room) => open(app, &room),
        Event::Show => {
            let Some(room) = child_room() else {
                return Task::none();
            };
            app.client.dispatch(Action::OpenChat(room));
            app.sync()
        }
        Event::Front if is_child() => app.open_window(),
        Event::ParentGone if is_child() => {
            tracing::info!("the BACKCORD that opened this chat window ended");
            app.quit()
        }
        Event::Front | Event::ParentGone => Task::none(),
        Event::OnTop(on_top) => {
            if !is_child() {
                return Task::none();
            }
            OWN.with_borrow_mut(|own| own.on_top = on_top);
            keeps_placement(app);
            // Maximized, full screen or too small, the window's place isn't
            // kept, but Stay on Top is, with the place last kept.
            let changed = OWN.with_borrow_mut(|own| match &mut own.place {
                Some(place) if place.on_top != on_top => {
                    place.on_top = on_top;
                    Some(*place)
                }
                _ => None,
            });
            if let (Some(place), Some(room)) = (changed, child_room()) {
                keep_later(app.client.root(), room, place);
            }
            match app.shell.window {
                Some(id) => window::set_level(id, level(on_top)),
                None => Task::none(),
            }
        }
    }
}

fn level(on_top: bool) -> window::Level {
    if on_top {
        window::Level::AlwaysOnTop
    } else {
        window::Level::Normal
    }
}

/// The header's button: in the main window, the open conversation in a
/// window of its own; in a chat window, Stay on Top or Remove From Top.
pub fn header_button(
    prefs: &Prefs,
    selected: Option<&str>,
) -> Option<(Icon, &'static str, Message, bool)> {
    let tr = backcord_iced_kit::i18n::tr;
    if is_child() {
        let on_top = OWN.with_borrow(|own| own.on_top);
        return Some(if on_top {
            (
                Icon::PinOff,
                tr("Remove From Top"),
                Message::ChatWin(Event::OnTop(false)),
                true,
            )
        } else {
            (
                Icon::Pin,
                tr("Stay on Top"),
                Message::ChatWin(Event::OnTop(true)),
                false,
            )
        });
    }
    let room = selected.filter(|_| on(prefs))?;
    Some((
        Icon::Maximize,
        tr("Open in New Window"),
        Message::ChatWin(Event::Open(room.to_owned())),
        false,
    ))
}

// A chat window's part.

/// As a chat window starts: it takes the size, place and Stay on Top kept
/// for its conversation, with the desktop's own title bar, which shows its
/// name; and it follows the BACKCORD that opened it, to come forward when
/// asked and to end with it.
pub fn start_child(app: &mut App) -> Task<Message> {
    let Some(room) = child_room() else {
        return Task::none();
    };
    let kept = read_kept(app.client.root()).places.get(&room).copied();
    let zoom = app.shell.zoom;
    app.shell.own_title_bar = false;
    app.shell.gpu_notice = false;
    app.shell.maximized = false;
    app.shell.position = kept.and_then(|place| place.position);
    app.shell.size = Some(match kept.filter(|_| !app.shell.fixed_size) {
        Some(place) if place.width > 0 && place.height > 0 => Size::new(
            (place.width as f32 / zoom).clamp(LEAST.width, MOST),
            (place.height as f32 / zoom).clamp(LEAST.height, MOST),
        ),
        _ if app.shell.fixed_size => app.shell.frame,
        _ => FIRST,
    });
    let on_top = kept.map_or_else(
        || app.layout.prefs.chatwin_on_top.unwrap_or(false),
        |place| place.on_top,
    );
    OWN.with_borrow_mut(|own| {
        own.on_top = on_top;
        own.place = kept;
    });
    if std::env::var_os(PARENT).is_none() || cfg!(test) {
        return Task::none();
    }
    let (sender, told) = tokio::sync::mpsc::unbounded_channel();
    let followed = std::thread::Builder::new()
        .name("backcord-chatwin".into())
        .stack_size(64 * 1024)
        .spawn(move || {
            for line in std::io::stdin().lock().lines() {
                let Ok(line) = line else { break };
                if line.trim() == "front" && sender.send(Event::Front).is_err() {
                    return;
                }
            }
            // Its end of the pipe closed: the BACKCORD that held it is gone.
            sender.send(Event::ParentGone).ok();
        });
    if let Err(error) = followed {
        tracing::warn!(%error, "this chat window can't follow the BACKCORD that opened it");
        return Task::none();
    }
    Task::run(
        iced::futures::stream::unfold(told, |mut told| async move {
            let next = told.recv().await?;
            Some((next, told))
        }),
        Message::ChatWin,
    )
}

/// What a chat window's own window takes: its least size, and its level.
pub fn window_settings(settings: &mut window::Settings) {
    if !is_child() {
        return;
    }
    settings.min_size = Some(LEAST);
    settings.decorations = true;
    settings.level = level(OWN.with_borrow(|own| own.on_top));
}

/// A chat window keeps its size, its place and Stay on Top for its
/// conversation, in `chatwin.json`, where the main window keeps its own in
/// `layout.json`. Whether this is a chat window, which did.
pub fn keeps_placement(app: &mut App) -> bool {
    let Some(room) = child_room() else {
        return false;
    };
    let frame = app.shell.frame;
    if app.shell.window.is_none()
        || app.shell.full_screen
        || app.shell.maximized
        || app.shell.fixed_size
        || frame.width < LEAST.width
        || frame.height < LEAST.height
    {
        return true;
    }
    app.shell.size = Some(frame);
    let factor = app.window_factor();
    let place = Place {
        width: (frame.width * factor).round() as u32,
        height: (frame.height * factor).round() as u32,
        position: app.shell.position,
        on_top: OWN.with_borrow(|own| own.on_top),
    };
    if OWN.with_borrow_mut(|own| own.place.replace(place)) != Some(place) {
        keep_later(app.client.root(), room, place);
    }
    true
}

/// A chat window tells the BACKCORD that opened it whether it's in front,
/// so a message read here neither sounds nor notifies there.
pub fn focused(focused: bool) {
    if !is_child() || cfg!(test) || std::env::var_os(PARENT).is_none() {
        return;
    }
    let mut out = std::io::stdout().lock();
    writeln!(out, "focus {}", u8::from(focused))
        .and_then(|()| out.flush())
        .ok();
}

/// A chat window's close button: it's no longer one of the windows open,
/// which the main window opens again at its next start.
pub fn closing(app: &App) {
    let Some(room) = child_room() else {
        return;
    };
    flush();
    update_kept(app.client.root(), |kept| {
        kept.open.retain(|open| *open != room);
    });
}

/// A chat window's title: its conversation's name.
pub fn title(app: &App) -> Option<String> {
    if !is_child() {
        return None;
    }
    let state = app.client.state();
    let room = state
        .selected
        .as_ref()
        .and_then(|id| state.rooms.iter().find(|room| room.id == *id));
    Some(match room {
        Some(room) if room.direct || room.parent.is_some() || room.name.starts_with('#') => {
            format!("{} - BACKCORD", room.name)
        }
        Some(room) => format!("#{} - BACKCORD", room.name),
        None => backcord_iced_kit::i18n::tr("BACKCORD").to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chat_windows_focus_is_read_from_its_lines() {
        assert_eq!(focus_line("focus 1"), Some(true));
        assert_eq!(focus_line("focus 0\r"), Some(false));
        assert_eq!(focus_line("2026-12-08 INFO starting"), None);
    }

    #[test]
    fn the_windows_kept_are_changed_one_key_at_a_time() {
        let folder = tempfile::tempdir().expect("a folder");
        let root = folder.path();
        assert_eq!(read_kept(root), Kept::default());
        update_kept(root, |kept| kept.open.push("10".into()));
        let place = Place {
            width: 800,
            height: 600,
            position: Some([40, -20]),
            on_top: true,
        };
        keep_later(root, "10".into(), place);
        let kept = read_kept(root);
        assert_eq!(kept.open, ["10"]);
        assert_eq!(kept.places.get("10"), Some(&place));
        // A file that isn't one reads as nothing, and is replaced.
        std::fs::write(root.join(FILE), b"not json").expect("written");
        assert_eq!(read_kept(root), Kept::default());
        update_kept(root, |kept| kept.open.push("11".into()));
        assert_eq!(read_kept(root).open, ["11"]);
    }

    #[test]
    fn a_chat_windows_layout_shows_the_conversation_alone_and_runs_nothing() {
        let mut layout = Layout::default();
        layout.prefs.risky_on.insert("auto_reply".into(), true);
        layout.prefs.chatwin = Some(true);
        layout.prefs.status_alerts = Some(true);
        layout.prefs.sysplus_keep_awake = Some(true);
        layout.prefs.secret_guard = Some(true);
        layout.prefs.undo_send = Some(true);
        layout.prefs.confirm_mentions = Some(true);
        chat_layout(&mut layout);
        assert_eq!(layout.prefs.status_alerts, Some(false));
        assert_eq!(crate::sysplus_awake::wanted(&layout.prefs, true), None);
        // What a message passes as it's sent is the chat window's too.
        assert!(crate::settings::sendguard_settings::secret_guard(&layout.prefs).is_some());
        assert!(crate::settings::sendguard_settings::undo_send(&layout.prefs).is_some());
        assert!(crate::settings::sendguard_settings::confirm_mentions(&layout.prefs).is_some());
        assert!(crate::conversation::hides_channels(&layout));
        assert!(crate::conversation::hides_card(&layout));
        assert_eq!(crate::conversation::navigation(&layout), 0.0);
        assert!(layout.prefs.risky_on.is_empty());
        assert!(!on(&layout.prefs), "a chat window opens none");
        assert!(layout.prefs.disable_all_sounds);
        assert!(!layout.prefs.checks_updates());
    }
}
