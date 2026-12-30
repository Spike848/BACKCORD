//! What the window asks of the desktop beyond iced: the tray icon,
//! notifications, a later start of BACKCORD handing over, starting at sign-in,
//! Discord's links, copied pictures, updates, the window's icon and files
//! dragged over it on Wayland. The root crate's desktop modules do each
//! (`src/desktop.rs`), and tell the window what they hear through a
//! [`Tell`], from threads of their own. Without them, as in the tests, each
//! does nothing.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use backcord_core::{
    chat::Alert,
    keybinds::{Action, Status, Watched},
    runtime::BackgroundRuntime,
};

/// What the tray's icon or its menu asks for, or says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayChoice {
    Open,
    Disconnect,
    Quit,
    /// A tray came or went, which decides what closing the window does.
    Available,
    /// Mute or Deafen, toggled as the account panel's buttons toggle them.
    Mute,
    Deafen,
    /// Disable All Notification Sounds, toggled as Notifications' switch.
    Sounds,
    /// Open the window on Settings.
    Settings,
    /// Check for updates, on About.
    Updates,
    /// Set the account's status.
    Status(TrayStatus),
    /// The pointer rests on the icon or presses it: Open may come next.
    Near,
}

/// A status the tray's menu sets, as Discord's own tray offers them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayStatus {
    Online,
    Idle,
    DoNotDisturb,
    Invisible,
}

impl TrayStatus {
    pub const ALL: [Self; 4] = [
        Self::Online,
        Self::Idle,
        Self::DoNotDisturb,
        Self::Invisible,
    ];

    /// Its name in Discord's presence, which `Action::SetStatus` takes.
    pub fn key(self) -> &'static str {
        match self {
            Self::Online => "online",
            Self::Idle => "idle",
            Self::DoNotDisturb => "dnd",
            Self::Invisible => "invisible",
        }
    }

    /// Its label, in the language BACKCORD shows.
    pub fn label(self) -> &'static str {
        backcord_iced_kit::i18n::tr(match self {
            Self::Online => "Online",
            Self::Idle => "Idle",
            Self::DoNotDisturb => "Do Not Disturb",
            Self::Invisible => "Invisible",
        })
    }
}

/// What the tray's icon and menu show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrayShown {
    /// A mention or a DM waits unread: the icon has a dot.
    pub unread: bool,
    /// In a call: the menu offers Disconnect.
    pub call: bool,
    /// Mute and Deafen are on, in a call or for the next one.
    pub muted: bool,
    pub deafened: bool,
    /// Disable All Notification Sounds is on.
    pub sounds_off: bool,
    /// The account's status, with Discord online; the menu offers the others.
    pub status: Option<TrayStatus>,
    /// This build finds its own updates: the menu offers to check.
    pub updates: bool,
}

/// How a start hands the running BACKCORD what the taskbar's menu was asked
/// for (`--jump`), its word after it. A link from outside is never one: they
/// come only as Discord's own.
pub const JUMP_LINK: &str = "backcord:jump/";

/// What a word of the taskbar's menu does, as the tray's menu does it.
pub fn jump_choice(word: &str) -> Option<TrayChoice> {
    match word {
        "mute" => Some(TrayChoice::Mute),
        "deafen" => Some(TrayChoice::Deafen),
        _ => TrayStatus::ALL
            .into_iter()
            .find(|status| status.key() == word)
            .map(TrayChoice::Status),
    }
}

/// A row of the taskbar's menu: its words, and what BACKCORD is started with
/// for it. Without arguments, a line between rows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JumpRow {
    pub label: String,
    pub arguments: Vec<String>,
}

/// The menu of BACKCORD's taskbar button, Windows' jump list
/// (`jump_list.rs`): the places opened last under `heading`, and the tasks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JumpList {
    pub heading: String,
    pub places: Vec<JumpRow>,
    /// The first place is the conversation opened last, so one taken off
    /// the list by hand may come back.
    pub opened: bool,
    pub tasks: Vec<JumpRow>,
}

/// What the desktop said, for the window to act on.
#[derive(Clone, Debug)]
pub enum Heard {
    Tray(TrayChoice),
    /// A notification was clicked: its conversation, or [`ABOUT`].
    Opened(String),
    /// A notification's reply field sent: its conversation and the words.
    Replied {
        room: String,
        text: String,
    },
    /// A friend request's notification: Accept, or Ignore.
    FriendRequest {
        user: String,
        accept: bool,
    },
    /// A message's notification: Mark As Read, for its conversation.
    MarkRead(String),
    /// A DM's notification: Mute 1H.
    MuteHour(String),
    /// A ringing call's notification: Join Call, or Decline.
    Call {
        room: String,
        answer: bool,
    },
    /// BACKCORD was started again on this folder: the desktop's activation
    /// token for that start, and the link it brought.
    Launched {
        token: Option<String>,
        link: Option<String>,
    },
    /// The look at the releases, or the update, went a step further.
    Updates,
    /// Files dragged over the window, where winit doesn't follow them.
    Drag(Drag),
    /// Taskbar Call Buttons: one of them was clicked.
    Thumbar(ThumbarButton),
    /// One of the system's settings changed, or a window was made, which
    /// hears of them from then on (`App::system_changed`).
    System,
    /// Windows was locked, or the computer goes to sleep.
    Left,
    /// Whether the open window can't be seen, though it isn't minimized: on
    /// a virtual desktop that isn't shown, behind the lock screen, or with
    /// the display off.
    Unseen(bool),
    /// Whether Windows is locked, as it changes.
    Locked(bool),
    /// Whether the computer runs on its battery, or saves it.
    OnBattery(bool),
    /// The graphics card's driver reset or was updated: nothing is drawn
    /// until the windows are made again (`App::gpu_lost`).
    GpuLost,
    /// The settings can't be saved, as on a full disk, or are again.
    SettingsUnsaved(bool),
    /// The credential store gave the key it hadn't: what settings keep sealed
    /// may open now.
    KeyCame,
    /// A file of BACKCORD's found no room on the disk: said once in a run.
    DiskFull,
    /// Voice State Export's file couldn't be written, or is again.
    VoiceExport,
    /// Something the thread that writes files has to say, in English.
    Notice(&'static str),
}

/// What Taskbar Call Buttons' buttons show, in a call: whether Mute and
/// Deafen are on, and the camera where the call has one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Thumbar {
    pub muted: bool,
    pub deafened: bool,
    pub camera: Option<bool>,
}

/// One of those buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThumbarButton {
    Mute,
    Deafen,
    Camera,
    Disconnect,
}

impl ThumbarButton {
    /// What it does now, in the language BACKCORD shows.
    pub fn label(self, shown: Thumbar) -> &'static str {
        backcord_iced_kit::i18n::tr(match (self, shown) {
            (Self::Mute, Thumbar { muted: true, .. }) => "Unmute",
            (Self::Mute, _) => "Mute",
            (Self::Deafen, Thumbar { deafened: true, .. }) => "Undeafen",
            (Self::Deafen, _) => "Deafen",
            (
                Self::Camera,
                Thumbar {
                    camera: Some(true), ..
                },
            ) => "Turn off camera",
            (Self::Camera, _) => "Turn on camera",
            (Self::Disconnect, _) => "Disconnect",
        })
    }
}

/// A drag of files over the window, as the root crate's `drop.rs` follows it.
#[derive(Clone, Debug)]
pub enum Drag {
    Entered,
    /// Where in the window it is, in the desktop's logical pixels.
    Moved(f64, f64),
    Left,
    Dropped(Vec<std::path::PathBuf>),
}

/// Hands what the desktop heard to the window's event loop.
pub type Tell = Arc<dyn Fn(Heard) + Send + Sync>;

/// Where the pointer is over the window, asked of the platform while files
/// hover over it where winit says nothing of where (X11 and Windows): in
/// the desktop's logical pixels, as [`Drag::Moved`].
pub trait PointerAt: Send + Sync {
    fn at(&self) -> Option<(f64, f64)>;

    /// Whether Shift is held, which the window isn't told while another
    /// app's drag has the keys; none where the platform won't say.
    fn shift(&self) -> Option<bool> {
        None
    }
}

/// The "conversation" of the notification of a newer release: opening it
/// shows About.
pub const ABOUT: &str = "backcord:about";

/// The "conversation" of an invitation to speak on a stage, before the
/// stage's room id: apart from the stage's chat, whose notifications go as
/// it's read. Opening it shows the stage.
pub const INVITED: &str = "backcord:stage-invited/";

/// The tray's icon while it's there.
pub trait Tray {
    /// A tray shows the icon now, so the window can close into it.
    fn available(&self) -> bool;
    /// The unread dot, and its menu's Disconnect, Mute, Deafen and status.
    fn show(&self, shown: TrayShown);
}

/// Shows desktop notifications.
pub trait Notifier {
    /// `text` says what the message says, rather than only who wrote;
    /// `long` keeps it up longer, where the desktop can.
    fn show(&self, alert: Alert, text: bool, long: bool);
    /// The conversation `room` was read: its notifications go from the
    /// notification center, and its count starts again.
    fn read(&self, room: &str) {
        let _ = room;
    }
    /// The call in `room` stopped ringing here: its notification goes.
    fn rung(&self, room: &str) {
        let _ = room;
    }
    /// Every notification goes, as App Lock shuts.
    fn clear(&self) {}
}

/// What About shows of the releases.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UpdatesShown {
    pub status: UpdateStatus,
    /// The release offered or skipped.
    pub latest: String,
    pub error: String,
    pub notes: String,
    /// A package manager installed this copy, which updates it.
    pub manager: String,
    pub can_install: bool,
    /// What Update and restart will do, or why this copy can't.
    pub install_note: String,
    pub install_error: String,
    /// Downloading or finishing an update: how far, in words and as a
    /// fraction (below 0 while it can't say), and whether it can stop.
    pub installing: bool,
    pub install_text: String,
    pub install_progress: f32,
    pub can_cancel: bool,
    /// This copy replaces itself, so Go back one version shows.
    pub can_go_back: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UpdateStatus {
    #[default]
    Idle,
    Checking,
    Current,
    Available,
    Skipped,
    Failed,
    Source,
}

/// The choices about updates the layout keeps.
#[derive(Clone, Debug, Default)]
pub struct UpdateChoices {
    pub nightlies: bool,
    pub skipped: Option<String>,
    /// The version that installed a newer one on this PC, by its tag.
    pub ran_before: Option<String>,
    /// A new version that keeps failing gives its place back to this one.
    pub goes_back: bool,
}

/// The release Go back one version offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Earlier {
    pub tag: String,
    /// This PC ran it, rather than it only being the release before.
    pub ran_here: bool,
    pub megabytes: u64,
    /// What it doesn't read, or do, of what this version does, in English.
    pub unread: Vec<&'static str>,
}

/// This version, as a release that's ready takes its place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Leaving {
    /// This version's tag.
    pub tag: String,
    /// For an earlier one, rather than an update.
    pub back: bool,
}

/// The release the last look found worth telling of: its tag and its page.
#[derive(Clone, Debug)]
pub struct Offered {
    pub tag: String,
    pub page: String,
    /// Skipped by the person: About still links it, but offers nothing.
    pub skipped: bool,
}

/// Looks at the releases and installs one.
pub trait Updates {
    /// Asks GitHub for the releases, unless a look is under way; tells
    /// [`Heard::Updates`] when it's done.
    fn look(&self);
    fn shown(&self, choices: &UpdateChoices) -> UpdatesShown;
    /// An update is downloading or ready, which About shows the progress
    /// of: what [`Updates::shown`] says as `installing`, without working
    /// out the rest.
    fn installing(&self) -> bool;
    /// The newest release the choices let through.
    fn offered(&self, choices: &UpdateChoices) -> Option<Offered>;
    /// Downloads the offered release and checks it; tells [`Heard::Updates`]
    /// as it goes, and once it's [`Updates::ready`].
    fn install(&self, choices: &UpdateChoices);
    fn cancel(&self);
    /// The update is ready for BACKCORD to end and finish it.
    fn ready(&self) -> bool;
    /// The release to go back to, or why there's none here; none while the
    /// releases aren't known.
    fn earlier(&self, choices: &UpdateChoices) -> Option<Result<Earlier, String>>;
    /// Downloads and checks the earlier release `tag`, as
    /// [`Updates::install`] does the offered one: only if it's still the one
    /// [`Updates::earlier`] names.
    fn go_back(&self, tag: &str, choices: &UpdateChoices);
    /// What the release that's [`Updates::ready`] takes the place of.
    fn leaving(&self) -> Option<Leaving>;
}

/// Another BACKCORD, picked to be tried in this one's place.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Program {
    pub path: String,
    /// Its version, as `--version` says it; none until it was run.
    pub said: String,
    /// Its file's SHA-256, by which it's known again.
    pub sum: String,
    /// Windows marks its file as from the internet.
    pub downloaded: bool,
    /// What it doesn't read, or do, of what this version does, in English.
    pub unread: Vec<&'static str>,
    /// It has Try another BACKCORD too, so it can come back by itself.
    pub comes_back: bool,
    /// Its file, as it was looked at.
    pub hold: Hold,
}

/// A program's file held open, so what was looked at is what starts: on
/// Windows nobody writes, renames or deletes it until this is dropped.
#[derive(Clone, Default)]
pub struct Hold(Option<Arc<std::fs::File>>);

impl Hold {
    pub fn new(file: std::fs::File) -> Self {
        Self(Some(Arc::new(file)))
    }
}

impl std::fmt::Debug for Hold {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Hold").field(&self.0.is_some()).finish()
    }
}

/// Two are one program by what's in the file ([`Program::sum`]), however many
/// hold it.
impl PartialEq for Hold {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for Hold {}

/// What looks at another BACKCORD (`updates/other.rs`). All read or run a
/// program and wait for it, so off the window's thread; why not is in English.
#[derive(Clone, Copy)]
pub struct Programs {
    /// What the file is, without running it.
    pub look: fn(&Path) -> Result<Program, String>,
    /// Runs one looked at, once the person said yes: its version and what it
    /// doesn't read, or why it doesn't start here.
    pub tries: fn(&Program) -> Result<Program, String>,
    /// The SHA-256 of a program's file; empty if it can't be read.
    pub sum: fn(&Path) -> String,
    /// This one stays, on this data folder: starting at sign-in and links name
    /// it from now on.
    pub stays: fn(&Path),
}

/// The desktop's parts, which the root crate fills in.
pub trait Desktop: Send + Sync {
    /// The window's app ID on Linux, which names its desktop entry.
    fn app_id(&self) -> &'static str {
        ""
    }
    /// Starts what talks back to the window: later starts of BACKCORD on this
    /// folder handing over, and updates' results.
    fn start(&self, _tell: Tell) {}
    /// Puts BACKCORD's icon in the tray; none where there's no tray.
    fn tray(&self, _tell: Tell) -> Option<Box<dyn Tray>> {
        None
    }
    /// The activation token of the tray click that's opening the window.
    fn tray_token(&self) -> Option<String> {
        None
    }
    /// The number on BACKCORD's taskbar or dock icon, as Discord's badge:
    /// the mentions and unread DMs waiting; 0 takes it away.
    fn taskbar_badge(&self, _count: u64) {}
    /// Taskbar Call Buttons: the buttons under the window's preview in
    /// Windows' taskbar, as `shown` says; none takes them away.
    fn thumbar(&self, _shown: Option<Thumbar>) {}
    /// Whether the system has BACKCORD's notifications turned off, so none
    /// it's asked for shows; false where it doesn't say.
    fn notifications_off(&self) -> bool {
        false
    }
    /// The menu of the taskbar's button, from now on (`jump_list.rs`).
    fn jump_list(&self, _list: JumpList) {}
    /// Whether a screen reader listens to what BACKCORD tells it.
    fn reader_listens(&self) -> bool {
        false
    }
    /// Tells the screen reader `words`, after what it's saying, or with
    /// `latest` in place of what it hasn't got to yet.
    fn tell_reader(&self, _words: &str, _latest: bool) {}
    /// Keep Awake in Calls: keeps the system from sleeping while idle, and
    /// with `true` the display on too; none lets both go again.
    fn keep_awake(&self, _wanted: Option<bool>) {}
    /// How many times a second the main display shows a new picture, where
    /// the system says.
    fn display_rate(&self) -> Option<u32> {
        None
    }
    /// The accessibility choices the system asks every app to follow.
    fn access(&self) -> crate::access::SystemAccess {
        crate::access::SystemAccess::default()
    }
    /// Whether the system asks apps to be dark, as Windows' "Choose your
    /// mode" has it now; none where it doesn't say (`system_theme.rs`).
    fn dark_apps(&self) -> Option<bool> {
        None
    }
    fn notifier(&self, _root: &Path, _tell: Tell) -> Option<Box<dyn Notifier>> {
        None
    }
    /// Brings a shown window forward with a later start's token.
    fn activate(&self, _window: &dyn iced::window::Window, _token: &str) {}
    /// Gives a window just made what iced can't: its icon on Windows; and
    /// on Wayland follows files dragged over it.
    fn decorate(&self, _window: &dyn iced::window::Window, _tell: Tell) {}
    /// Rounds the window's corners as Appearance says, their radius in
    /// pixels, or as the desktop draws them with none: on Windows, cut to
    /// that radius while BACKCORD draws its own title bar, and as the
    /// nearest Windows 11 draws (0 square, 4 small, 8 round) with the
    /// desktop's frame.
    fn round_window(
        &self,
        _window: &dyn iced::window::Window,
        _corners: Option<u8>,
        _own_title_bar: bool,
    ) {
    }
    /// Window Material and Black Glass: Windows 11's system backdrop
    /// `material` (1 none, 2 Mica, 3 Acrylic, 4 Tabbed), dark or light,
    /// behind a window made see-through (`look_extras.rs`); with BACKCORD's own
    /// title bar (`own_title_bar`), Windows' caption buttons kept from
    /// showing under it while the backdrop stretches the frame.
    fn window_material(
        &self,
        _window: &dyn iced::window::Window,
        _material: u8,
        _dark: bool,
        _own_title_bar: bool,
    ) {
    }
    /// Asks where the pointer is over `window`, whose physical pixels are
    /// `scale` of its logical ones; none where the platform says itself
    /// (Wayland) or won't.
    fn pointer(
        &self,
        _window: &dyn iced::window::Window,
        _scale: f64,
    ) -> Option<Box<dyn PointerAt>> {
        None
    }
    /// The scale of the display `window` is on, where the window's own may
    /// not be it: Windows, where a compatibility setting, HIGHDPIAWARE,
    /// holds the window to the primary display's density on every display
    /// and sends no change of scale, while each monitor still names its
    /// own. None elsewhere, as a Wayland monitor names only a whole scale
    /// and the window has its fractional one.
    fn monitor_scale(&self, _window: &dyn iced::window::Window) -> Option<f32> {
        None
    }
    /// Where `window`'s frame is on the desktop, its top left corner in
    /// the desktop's pixels, while it's neither maximized, minimized nor
    /// full screen. None where the place isn't kept: Wayland doesn't say
    /// it, and on X11 a monitor gone since could leave the next window off
    /// screen, so only Windows, which tells where the monitors are, does.
    fn window_place(&self, _window: &dyn iced::window::Window) -> Option<[i32; 2]> {
        None
    }
    /// Puts a window not yet shown at `at`, as [`Desktop::window_place`]
    /// gave it, unless its title bar would show on no monitor then, as
    /// after one was unplugged: it's fitted as [`Desktop::fit_window`]
    /// does then. At `at`, it's shrunk to the work area of the monitor
    /// it's on if it no longer fits there.
    fn put_window(&self, _window: &dyn iced::window::Window, _at: [i32; 2]) {}
    /// Whether [`Desktop::fit_window`] does anything: a window with no
    /// place kept is made hidden then, and shown once it's fitted. Only
    /// Windows needs it; the other desktops place windows themselves.
    fn fits_windows(&self) -> bool {
        false
    }
    /// How many monitors show the desktop, 1 where it doesn't say.
    fn monitors(&self) -> usize {
        1
    }
    /// Moves `window` to the monitor after the one it's on, to the same
    /// part of it, shrunk where it's larger than its work area.
    fn to_other_monitor(&self, _window: &dyn iced::window::Window) {}
    /// The mouse button held in one of BACKCORD's windows is heard by
    /// whichever the pointer is over from now on, as a drag from one to
    /// another needs. Only Windows gives it back: elsewhere the window
    /// pressed in hears of it until it's let go.
    fn release_mouse(&self) {}
    /// Whether a button of the mouse is down, wherever it was pressed; so it
    /// says where the desktop doesn't.
    fn mouse_held(&self) -> bool {
        true
    }
    /// The longest between a double click's two presses.
    fn double_click_time(&self) -> std::time::Duration {
        std::time::Duration::from_millis(500)
    }
    /// Whether [`Desktop::cover_screen`] and [`Desktop::uncover_screen`] see
    /// to a maximized window going full screen: elsewhere it's restored
    /// first, and maximized again after.
    fn covers_screens(&self) -> bool {
        false
    }
    /// Where what `window` draws is on its monitor. None where the desktop
    /// doesn't say, or it's minimized.
    fn screen_place(&self, _window: &dyn iced::window::Window) -> Option<ScreenPlace> {
        None
    }
    /// Just before `window` goes full screen: a maximized one takes the
    /// whole monitor in one jump. `softly`, a still picture of the monitor
    /// covers the frames about the jump until [`Desktop::lift_curtain`].
    fn cover_screen(&self, _window: &dyn iced::window::Window, _softly: bool) {}
    /// Just before `window` leaves full screen, covered the same way.
    fn leave_screen(&self, _window: &dyn iced::window::Window, _softly: bool) {}
    /// Once it has: one maximized before is again, in one jump.
    fn uncover_screen(&self, _window: &dyn iced::window::Window) {}
    /// A frame at the window's new size was drawn: the still picture fades
    /// out, where there is one, which it says.
    fn lift_curtain(&self) -> bool {
        false
    }
    /// Just before `window`, one beside the main one made hidden, shows: a
    /// still picture of the screen covers its place until
    /// [`Desktop::lift_curtain`], and the desktop's own animation is left out.
    fn window_comes(&self, _window: &dyn iced::window::Window) {}
    /// Once it shows: the desktop animates it again.
    fn window_came(&self, _window: &dyn iced::window::Window) {}
    /// Just before it closes: a still picture of it covers its place, the
    /// same way.
    fn window_goes(&self, _window: &dyn iced::window::Window) {}
    /// The chats hide now, or no longer do: captures leave the still picture
    /// out while they do, as it may show them as they were.
    fn hide_curtain(&self, _hidden: bool) {}
    /// App Lock shuts BACKCORD, or was opened: the still picture goes at once,
    /// and there's none until then.
    fn shut_curtain(&self, _shut: bool) {}
    /// Minimizes `window` or brings it back with the desktop's own animation,
    /// where it can see to that; whether it did.
    fn minimize_window(&self, _window: &dyn iced::window::Window, _minimized: bool) -> bool {
        false
    }
    /// Maximizes `window`, or restores it where it is already, the same way;
    /// whether it did.
    fn toggle_maximize_window(&self, _window: &dyn iced::window::Window) -> bool {
        false
    }
    /// Moves and shrinks a window not yet shown where it must to fit its
    /// monitor's work area.
    fn fit_window(&self, _window: &dyn iced::window::Window) {}
    /// Stream Proof's Blackout Stream: screen captures and shares leave the
    /// window out, where the desktop can; whether it's done. On this screen
    /// the window looks as ever.
    fn hide_from_capture(&self, _window: &dyn iced::window::Window, _hidden: bool) -> bool {
        false
    }
    /// Keeps the game overlay's window above the others, games in a window
    /// or in borderless full screen too, in its corner (`right`,
    /// `bottom`) of the monitor of the app in front, where the desktop
    /// lets it: on Windows, out of Alt+Tab, never activated by a click,
    /// and raised again every second and as another app comes to the front.
    fn hold_overlay(&self, _window: &dyn iced::window::Window, _right: bool, _bottom: bool) {}
    /// Whether a game took the screen in exclusive full screen while the
    /// overlay was open, which hides every other window, the overlay too.
    fn overlay_hidden_by_full_screen(&self) -> bool {
        false
    }
    /// The window's icon where the window carries one (X11), as RGBA.
    fn window_icon(&self) -> Option<(Vec<u8>, u32, u32)> {
        None
    }
    /// Whether BACKCORD starts when the person signs in; none where it can't.
    fn autostart(&self) -> Option<bool> {
        None
    }
    fn set_autostart(&self, _on: bool) -> Result<(), String> {
        Err(backcord_iced_kit::i18n::tr("this build can't start at sign-in").into())
    }
    /// Puts a picture, as it was downloaded, on the clipboard.
    fn copy_picture(&self, _bytes: Vec<u8>) {}
    /// Puts a secret on the clipboard for a minute, out of the clipboard's
    /// history: whether it does, else it's copied as any text.
    fn copy_secret(&self, _text: &str) -> bool {
        false
    }
    /// Gives back memory freed with the window.
    fn release_memory(&self) {}
    fn updates(&self) -> Option<&dyn Updates> {
        None
    }
    /// What looks at another BACKCORD to try, where this one can start it.
    fn programs(&self) -> Option<Programs> {
        None
    }
    /// What reads the files a paste attaches: files copied in a file
    /// manager, or a picture saved to a file; it gives none for text. It
    /// blocks while the copying app sends its data, so it runs off the
    /// window's thread. None where nothing reads them.
    fn paste_reader(&self) -> Option<PasteReader> {
        None
    }
    /// Watches keybinds (push to talk's key and the Keybinds page's) in
    /// every app it can, until what it returns is dropped. It tells
    /// `toggled` of a toggling one's press and `told` where they work each
    /// time that changes, both from the watcher's own threads.
    fn watch_keybinds(
        &self,
        _watched: Vec<Watched>,
        _runtime: &BackgroundRuntime,
        _toggled: Toggled,
        _told: Box<dyn Fn(Status) + Send + Sync>,
    ) -> Option<Box<dyn std::any::Any>> {
        None
    }
    /// Rests keybinds while one is recorded, and lets them work again.
    fn pause_keybinds(&self, _paused: bool) {}
    /// One of the window's own keys went down or up, by its scan code, or
    /// the window lost the focus (none), which lets the keys go: these run
    /// keybinds while nothing else hears the key, in other apps or here.
    fn window_key(&self, _scancode: Option<u32>, _pressed: bool) {}
    /// Whether a card's video can play in the window, in a web view of the
    /// desktop's ([`Desktop::open_web_video`]); else its page opens in the
    /// browser.
    fn web_videos(&self) -> bool {
        false
    }
    /// Opens `page` in a web view inside `window`, hidden until placed,
    /// letting go of any other: whether it opened.
    fn open_web_video(&self, _window: &dyn iced::window::Window, _page: WebPage) -> bool {
        false
    }
    /// Puts the web view at `place`, or hides it (none).
    fn place_web_video(&self, _place: Option<WebPlace>) {}
    /// Whether the pointer is on the web view, which BACKCORD's window
    /// hears only as the pointer leaving it.
    fn web_video_pointed(&self) -> bool {
        false
    }
    /// Lets the web view go.
    fn close_web_video(&self) {}
    /// Whether a Discord Activity can open in a window of its own, in a web
    /// view of the desktop's ([`Desktop::open_activity`]).
    fn activities(&self) -> bool {
        false
    }
    /// Opens an Activity's `page` in a window of its own beside `window`,
    /// letting go of any other: whether it opened.
    fn open_activity(&self, _window: &dyn iced::window::Window, _page: ActivityPage) -> bool {
        false
    }
    /// Closes the Activity's window, if one is open.
    fn close_activity(&self) {}
    /// Opens Discord's captcha page at `url`, served on the loopback
    /// address, in a small window of its own, its web view keeping its data
    /// in `folder`: whether it opened (else it opens in the browser).
    fn open_captcha(&self, _url: &str, _folder: PathBuf) -> bool {
        false
    }
}

/// What an Activity's window opens: its page's address and its origin,
/// where it may go (any other address opens with `open`, in the browser),
/// its title, the script run in it before its own, the folder its web view
/// keeps its data in, and what hears what its page posts, answering through
/// the [`ActivityReply`] given with it.
pub struct ActivityPage {
    pub url: String,
    pub origin: String,
    pub title: String,
    pub script: &'static str,
    pub folder: PathBuf,
    pub open: fn(&str),
    pub heard: ActivityHeard,
}

/// Hears what an Activity's page posts, with what answers it.
pub type ActivityHeard = Arc<dyn Fn(&str, ActivityReply) + Send + Sync>;

/// Posts a message to an Activity's page, or closes its window (None).
pub type ActivityReply = Arc<dyn Fn(Option<String>) + Send + Sync>;

/// What a card's video's web view opens: the page holding its player
/// (`backcord_core::web_video`), the folder the web view keeps its data in
/// (its cache, apart from the browser's), and what opens the links it
/// doesn't follow itself in the browser.
pub struct WebPage {
    pub html: String,
    pub folder: PathBuf,
    pub open: fn(&str),
}

/// Where a card's video's web view goes, in the window's pixels from the
/// top left of its content: its whole place, and of that the part shown
/// (x, y, width, height from the place's corner), as the list it's in
/// shows part of it, less the parts BACKCORD draws something over
/// (`cuts`, the same way), which the web view leaves out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebPlace {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub shown: [i32; 4],
    pub cuts: Vec<[i32; 4]>,
}

/// See [`Desktop::screen_place`]: in pixels, how far the corner of what the
/// window draws is from the monitor's, how large that is, and the monitor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenPlace {
    pub at: [i32; 2],
    pub client: [i32; 2],
    pub screen: [i32; 2],
}

/// See [`Desktop::paste_reader`].
pub type PasteReader = Box<dyn FnOnce() -> Option<PastedFiles> + Send>;

/// The files a paste attaches.
#[derive(Default)]
pub struct PastedFiles {
    pub files: Vec<PathBuf>,
    /// The preview of a picture that came as pixels, made from them: its
    /// file isn't read again for it.
    pub preview: Option<Arc<backcord_core::chat::Picture>>,
}

/// Hears a toggling keybind's press, and a holding one the window runs (the
/// soundboard's) going down and up, from any thread.
pub type Toggled = Arc<dyn Fn(Action, bool) + Send + Sync>;

/// What a build without the root crate's modules has: nothing.
pub struct Nothing;

impl Desktop for Nothing {}

/// The root crate's desktop, set once as the window opens.
static DESKTOP: std::sync::OnceLock<Arc<dyn Desktop>> = std::sync::OnceLock::new();

pub(crate) fn install(desktop: Arc<dyn Desktop>) {
    DESKTOP.set(desktop).ok();
}

/// The desktop's parts, or [`Nothing`].
pub(crate) fn desktop() -> &'static dyn Desktop {
    match DESKTOP.get() {
        Some(desktop) => desktop.as_ref(),
        None => &Nothing,
    }
}
