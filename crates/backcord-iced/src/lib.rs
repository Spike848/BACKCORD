//! BACKCORD's front end, in iced 0.14 (docs/client/README.md). The root
//! crate's `desktop` feature builds it into the executable, and `main.rs`
//! hands it the backend's runtime and the data directory.
//!
//! It drives `backcord-core` through `Action`s, `AppState` and the backend's
//! events ([`client`]), and draws with iced's tiny-skia renderer, patched in
//! `vendor/iced_tiny_skia` (or wgpu, with the `gpu` feature). iced builds
//! the whole view again after every message and lays it out, so what costs
//! is kept out of the view: the lists are virtualized by hand
//! (`widgets::Rows` holds only the rows near each viewport, keyed so their
//! widget state follows them), pictures are the core's own buffers in the
//! renderer's format ([`pictures`]), and moving pictures advance inside
//! their widget on the window's redraws, so a frame costs no message and no
//! rebuild of the view. Meters, clocks and video frames are read as they're
//! drawn and only redraw the window ([`widgets::Gauge`],
//! [`widgets::LiveText`], [`video`]).
//!
//! Where things are: [`app`] holds the window's state, its messages and the
//! view's layers; [`sync`] takes in what changed in the core's state; each
//! part of the window has its module ([`rail`], [`sidebar`], [`header`],
//! [`timeline`], [`composer`], [`members`], [`profile`], [`picker`],
//! [`menus`], [`call`]); [`widgets`], [`field`], [`piece`] and [`video`]
//! are the client's own widgets; [`fonts`], [`pictures`] and [`paint`]
//! what it draws with.

// A task dropped is work that never runs (a sync's pictures, a scroll):
// every task goes back to the runtime.
#![cfg_attr(not(test), warn(clippy::let_underscore_must_use))]

// First, for its macros: they are seen only by the modules after it.
#[macro_use]
mod plugin_batches;

mod access;
mod account;
mod active_now;
mod activities;
mod age_gate;
mod alert_extras;
mod all_events;
mod animated;
mod answer_tray;
mod app;
mod arrange;
mod avatar_neon;
mod away;
mod backy;
mod banners;
mod birthdays;
mod bookmark_shelf;
mod boost_ends;
mod boosts_page;
mod bot_select;
#[cfg(test)]
#[path = "../../backcord-discord/src/broken.rs"]
#[allow(
    dead_code,
    reason = "backcord-discord's file, of which these tests need a part"
)]
mod broken;
#[cfg(test)]
mod broken_readers;
mod browse_channels;
mod browser;
mod call;
mod hardening;
mod quote;
use backcord_iced_kit::canvas;
mod channel_settings;
mod chat_export;
mod chatwin;
mod client;
mod clips;
mod colour_theme;
mod commands;
mod components;
mod composer;
mod composing;
mod control_file;
mod quick_tools;
use backcord_iced_kit::controls;
mod automation_extras;
mod bot_tools;
mod call_extras;
mod call_tools;
mod channel_extras;
mod channel_health;
mod channel_templates;
mod code_paste;
mod compose_extras;
mod controller;
mod conversation;
mod crowd;
mod ctx;
mod data_use;
mod desktop;
mod developer_tools;
mod devtools;
mod fun_extras;
mod game_mentions;
mod game_rules;
mod idle_games;
mod image_compare;
mod image_extras;
mod image_lens;
mod image_markup;
mod image_text;
mod inspect_tools;
mod json_tree;
mod latex_preview;
mod look_extras;
mod lyrics_status;
mod mcp_server;
mod mermaid;
mod messenger_skin;
mod music_previews;
mod outside_services;
mod outside_window;
mod plugin_playground;
mod predict;
mod regex_tester;
mod reply_chain;
mod reply_extras;
mod retro_discord;
mod saved_groups;
mod saved_replies;
mod server_archive;
mod shader_background;
mod sleep_parts;
mod slot;
mod small_tools;
mod sound_extras;
mod sysplus_awake;
mod sysplus_safe;
mod system_tools;
mod text_extras;
mod tts_panel;
mod tunnel;
mod web_extras;
mod writing_extras;
use backcord_iced_kit::dialog;
mod dialogs;
mod edit;
// build.rs packs Twemoji with it; Emoji Packs makes the font again of
// another set with it (`emojiplus_packs.rs`), and here its test runs.
mod emoji_font_tables;
mod emojiplus;
mod emojiplus_packs;
mod even_clock;
use backcord_iced_kit::elide;
use backcord_iced_kit::field;
use backcord_iced_kit::fonts;
mod account_keys;
mod account_lock;
mod anonli;
mod app_lock;
mod audio_scope;
mod auto_purge;
mod chat_extras;
mod colour_labels;
mod confetti;
mod custom_icon;
mod eye_glow;
mod favorite_dialog;
mod file_dialog;
mod file_hosts;
mod file_view;
mod first_steps;
mod folder_colour;
mod form;
mod format;
mod forum;
mod forward;
mod found;
mod frame;
mod hide_personal;
mod impersonation;
mod link_check;
mod look_more;
mod look_plugins;
mod mention_shield;
mod message_changes;
mod message_log;
mod message_page;
mod message_tools;
mod mod_undo;
mod mod_view;
mod modify_attachment;
mod moments;
mod moving;
mod pip;
mod risky_tick;
mod secret_chat;
mod sendguard;
mod status_cycler;
mod status_plugins;
mod text_tools;
mod view_extras;
mod ways_around;
mod when_animated;
use backcord_iced_kit::frames;
mod friends;
mod graphics;
mod hangs;
mod header;
mod highlight;
use backcord_iced_kit::icons;
mod backdrop;
mod badge_directory;
mod call_rules;
mod call_summary;
mod henchman_profile;
mod identity;
mod image_viewer;
mod inbox_for_you;
mod inbox_to_do;
mod info_cards;
mod island;
mod jump_list;
mod larpcord;
mod layout;
mod link_dialogs;
mod links;
mod lists_seen;
mod loading_tips;
use backcord_iced_kit::look;
mod bot_modal;
mod crop_step;
mod floating_notes;
mod free_layout;
mod fun;
mod gallery;
mod icon_skins;
mod looks;
mod markdown;
mod media;
mod media_wall;
mod members;
mod memory_table;
mod menu_folds;
mod menus;
mod message;
mod mfa;
mod missed;
mod mod_tools;
mod name_tags;
mod notices;
mod overlay;
mod own_order;
mod paint;
mod palette;
mod panel_windows;
mod people;
mod people_plus;
mod perf;
mod permissions;
mod person_menu;
mod person_wall;
mod picker;
mod picks;
mod pictures;
mod user_colors;
use backcord_iced_kit::piece;
mod mute_topics;
mod place_menus;
mod place_tools;
mod playback;
mod polls;
mod quest_bar;
mod questify;
mod quiet_chats;
use backcord_iced_kit::popover;
use backcord_iced_kit::renderer;
mod header_popovers;
mod profile;
mod rail;
mod reactions;
mod reading;
mod reminders;
mod report;
use backcord_iced_kit::reorder;
mod search;
mod search_filters;
mod search_popout;
mod seasons;
mod server_dialogs;
mod server_plugins;
mod server_settings;
mod server_themes;
mod server_wallpapers;
mod settings;
use backcord_iced_kit::sheet;
mod app_directory;
mod app_launcher;
mod app_purchase;
mod shell;
mod shop;
mod shortcuts;
mod sidebar;
mod signin;
mod spelling;
mod status;
use backcord_iced_kit::style;
mod keybinds;
mod suggest;
mod swaps;
mod switcher;
mod sync;
mod system_theme;
mod table_paste;
mod tabs;
mod tag_card;
mod terminal;
mod theme_kits;
use backcord_iced_kit::theme;
mod themes;
mod thread;
mod translate;
use backcord_iced_kit::tile;
mod icon_viewer;
mod smooth;
mod split;
mod split_cuts;
mod stream_proof;
mod timeline;
mod typed_day;
mod typing;
mod unsent;
mod updates;
mod uploads;
mod upscale;
mod vc_tools;
mod video;
mod video_windows;
mod voice_note;
mod web_video;
use backcord_iced_kit::viewer;
use backcord_iced_kit::widgets;
mod window_bar;
mod word_diff;
mod xs_overlay;

#[cfg(test)]
mod tests;

use std::{
    cell::RefCell,
    path::PathBuf,
    sync::{Arc, OnceLock},
};

use backcord_core::{application::Action, runtime::BackgroundRuntime};
use iced::Task;

use crate::{app::App, client::Client};
pub use access::SystemAccess;
pub use app_lock::ROOM as LOCKED_ROOM;
/// Labels in the language BACKCORD shows, for the desktop's own menus and
/// notifications.
pub use backcord_iced_kit::i18n::{t, tr};
/// Whether the client's own animations play: with Phoenix animations on and
/// Reduce motion off. On the window's thread.
pub use backcord_iced_kit::widgets::come::arrivals as windows_move;
/// The window the desktop's parts act on, by its handles.
pub use browser::open as open_in_browser;
/// The environment variable a chat window (Pop Out Chat) is started with.
pub use chatwin::ROOM as CHAT_WINDOW;
pub use custom_icon::{Icon as CustomIcon, custom_icon};
pub use desktop::{
    ActivityPage, ActivityReply, Desktop, Drag, Earlier, Heard, Hold, INVITED, JUMP_LINK, JumpList,
    JumpRow, Leaving, Notifier, Offered, PasteReader, PastedFiles, PointerAt, Program, Programs,
    ScreenPlace, Tell, Thumbar, ThumbarButton, Toggled, Tray, TrayChoice, TrayShown, TrayStatus,
    UpdateChoices, UpdateStatus, Updates, UpdatesShown, WebPage, WebPlace, jump_choice,
};
pub use iced::window::Window;
/// Whether what the windows draw with on the GPU is lost
/// (`App::gpu_lost`), and whether a panic on this thread, now, is only
/// wgpu's over that, which ends nothing.
pub use iced_wgpu::{device_lost as gpu_lost, panic_is_the_devices as gpu_panic};
/// A picture's pixels as a notification's file takes them.
pub use pictures::straight_pixels;
/// BACKCORD's logo, a PNG: the program holds it once.
pub use rail::LOGO;
pub use settings::Build;
/// Notes which version an update took the place of.
pub use updates::{left_behind, program_moved, ran_before};

/// How the window starts.
pub struct Options {
    /// The core's sample conversations, without connecting.
    pub preview: bool,
    /// `--renderer`: the GPU (true) or the CPU for this start, whatever the
    /// GPU setting says; none follows the setting.
    pub renderer: Option<bool>,
    /// Why the GPU failed to start, when this start replaces one whose GPU
    /// failed (`Exit::UseSoftware`): it draws on the CPU and says so. The
    /// second such start in a row turns the GPU setting off.
    pub gpu_failure: Option<String>,
    /// The report of the last start's crash, which no start has told of
    /// yet: the window says BACKCORD closed unexpectedly, with the report.
    pub crash_report: Option<PathBuf>,
    /// That a new version kept failing, so this one is back, in English.
    pub went_back: Option<String>,
    /// Which build this is, as Settings shows it.
    pub build: settings::Build,
    /// `--background`: start in the tray with a saved session, as starting
    /// at sign-in does.
    pub background: bool,
    /// A Discord link handed to this start, as one word.
    pub open_link: Option<String>,
    /// The tray, notifications, links, pastes, keybinds and the rest the
    /// root crate's desktop modules do.
    pub desktop: Arc<dyn Desktop>,
}

/// How the window ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Exit {
    Closed,
    /// An update was downloaded and checked; `main` finishes it.
    Update,
    /// Settings' Restart BACKCORD, for the GPU setting: `main` starts
    /// BACKCORD again, which follows the setting.
    Restart,
    /// Another BACKCORD takes this one's place: `main` starts it, if its file
    /// is still what was looked at (`updates/other.rs`).
    Other(Program),
    /// The GPU failed to start, or was lost again and again, for this
    /// reason: `main` starts BACKCORD again on the CPU, which tells of it.
    UseSoftware(String),
}

/// How the window ended, set as it ends.
static EXIT: std::sync::Mutex<Exit> = std::sync::Mutex::new(Exit::Closed);

/// How long BACKCORD, its window gone, waits at most for the account to be
/// saved. One of tens of megabytes takes a fraction of it.
const LAST_SAVE: std::time::Duration = std::time::Duration::from_secs(1);

/// How long it waits at most for the call it was in to be left: Discord's
/// takes a fraction of it, a Matrix one's a few web requests.
const LAST_CALL: std::time::Duration = std::time::Duration::from_secs(2);

pub(crate) fn exit_for(exit: Exit) {
    *EXIT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = exit;
}

/// Which build this is, set once as the window opens.
static BUILD: OnceLock<settings::Build> = OnceLock::new();

/// Appearance's Corner roundness, which every drawing reads. A test that
/// sets it holds it until it ends (`tests::hold_shapes`), so the others
/// neither draw at its roundness nor set theirs under it.
pub(crate) fn set_corners(percent: u32) {
    #[cfg(test)]
    tests::hold_shapes();
    backcord_iced_kit::renderer::set_corners(percent);
}

/// Appearance's Roundness of avatars and icons, held as [`set_corners`].
pub(crate) fn set_rounds(percent: u32) {
    #[cfg(test)]
    tests::hold_shapes();
    backcord_iced_kit::renderer::set_rounds(percent);
}

pub(crate) fn build() -> settings::Build {
    BUILD.get().cloned().unwrap_or_default()
}

/// Twemoji's pictures as a font, which `build.rs` packs.
///
/// A `static`, as the other large files are: a `const` can be stored again
/// by each part of the program that uses it.
pub(crate) static TWEMOJI: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/twemoji.ttf"));

/// The window's size when the private test display doesn't set one.
const SIZE: (u32, u32) = (1120, 760);

/// Opens the window, or starts in the tray, and runs until BACKCORD quits.
pub fn run(
    runtime: Arc<BackgroundRuntime>,
    root: PathBuf,
    options: Options,
) -> anyhow::Result<Exit> {
    backcord_core::quiet_call::raise_window_thread();
    // The fonts are read from the program's file beside all that follows,
    // until the window's first words need them.
    let read_fonts = || {
        fonts::install(TWEMOJI);
        backcord_core::backcord_discord::startup::fonts_ready();
    };
    let fonts_read = std::thread::Builder::new()
        .name("backcord-fonts".into())
        .spawn(read_fonts);
    iced_runtime::work::on_presented(backcord_core::backcord_discord::startup::presented);
    // What another PC changed is taken before they're read.
    if !options.preview {
        settings::backup::shared::before_start(&root);
    }
    // The settings are read once for all of the start.
    let kept = layout::Layout::read(&root);
    // The renderer first: each picture is made in its format.
    let plan = graphics::plan(&root, &kept.prefs, options.renderer, options.gpu_failure);
    custom_icon::load(kept.prefs.custom_icon.as_deref());
    // The interface's words, beside what's read here: the first label asks.
    let language = settings::language(&kept.prefs);
    let words = std::thread::Builder::new()
        .name("backcord-words".into())
        .spawn(move || backcord_iced_kit::i18n::read_ahead(language));
    if let Err(error) = words {
        tracing::debug!(%error, "the interface's words are read as they show");
    }
    // A GPU that failed changed them, so the window reads them again.
    if !plan.failed {
        kept.hand_over(&root);
    }
    renderer::choose(plan.gpu);
    // The graphics driver starts beside what's read here, for the window.
    // In the tray there's none yet.
    if !options.background {
        iced_wgpu::start_ahead(|step| {
            use backcord_core::backcord_discord::startup;
            match step {
                iced_wgpu::Step::Found => startup::card_found(),
                iced_wgpu::Step::Device => startup::device_made(),
                iced_wgpu::Step::Ready => startup::graphics_ready(),
            }
        });
    }
    BUILD.set(options.build).ok();
    desktop::install(options.desktop);
    pictures::install();
    video::install();
    swaps::install();
    frames::install();
    if !options.preview {
        hangs::install(&root);
    }
    EXECUTOR
        .set(runtime.block_on(async { tokio::runtime::Handle::current() }))
        .ok();
    // What's restored connects only once `App::new` set how: the proxy, the
    // encrypted DNS, the request firewall and the platform.
    let _held = backcord_core::backcord_discord::net::hold();
    // It starts on the preview, a saved session, or the sign-in screen.
    let restore = !options.preview && backcord_core::chat::can_restore(&root);
    let mut client = Client::new(runtime, root.clone());
    if options.preview {
        client.dispatch(Action::Preview);
    } else if restore {
        client.dispatch(Action::Restore);
    }
    // Beside the account's files, which are being read from here on.
    if !fonts_read.is_ok_and(|reading| reading.join().is_ok()) {
        read_fonts();
    }
    let test_size = test_size();
    let size = test_size.unwrap_or(SIZE);
    // iced calls `boot` once; the client goes into the window then. It runs
    // as a daemon, which goes on without a window: closing to the tray drops
    // the window, its renderer and its widgets.
    let start = shell::Start {
        // A link handed to the start is for someone to see: the window opens.
        background: options.background
            && !options.preview
            && restore
            && options
                .open_link
                .as_deref()
                .is_none_or(crate::system_tools::is_action),
        link: options.open_link.filter(|_| !options.preview),
        gpu_failed: plan.failed,
        crash_report: options.crash_report.filter(|_| !options.preview),
        went_back: options.went_back,
        fixed_size: test_size.is_some(),
    };
    if start.background {
        backcord_core::backcord_discord::startup::in_tray();
    }
    let client = RefCell::new(Some((client, start)));
    let boot = move || {
        let (client, start) = client
            .borrow_mut()
            .take()
            .expect("iced boots the window once");
        let (mut app, task) = App::new(client, size);
        let shell = app.start_shell(start);
        // Safe Mode, or the culprit finder where a restart left it.
        let safe = sysplus_safe::boot(&mut app);
        backcord_core::backcord_discord::startup::settings_read();
        (app, Task::batch([task, shell, safe]))
    };
    tracing::info!(
        background = options.background,
        gpu = plan.gpu,
        "starting the iced window"
    );
    let ran = iced::daemon(boot, App::update, App::view_of)
        .executor::<Exec>()
        .subscription(App::subscription)
        .title(App::title)
        .default_font(fonts::REGULAR)
        .style(App::window_style)
        .theme(|app: &App, id| {
            if crate::overlay::is_overlay(app, id) {
                crate::overlay::theme(app)
            } else {
                app.theme()
            }
        })
        .scale_factor(App::scale_factor)
        .run();
    backcord_core::microphone_vst::save_edited();
    // The start on the CPU that follows joins the call going on again.
    let on_the_cpu = match &ran {
        Ok(()) => matches!(
            *EXIT
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
            Exit::UseSoftware(_)
        ),
        Err(error) => plan.gpu && matches!(error, iced::Error::GraphicsCreationFailed(_)),
    };
    if on_the_cpu && !chatwin::is_child() {
        sync::keep_lost_call(&root);
    }
    save_last();
    // The app is gone, and leaves the call on a thread of its own.
    backcord_core::voice::finish_calls(LAST_CALL);
    // A chat window is opened again on the CPU by the main one.
    if on_the_cpu && sync::hand_on_lost_call() {
        tracing::error!("this chat window lost the GPU; the main window opens it on the CPU");
        return Ok(Exit::Closed);
    }
    match ran {
        Ok(()) => {}
        // Only the GPU may start when it's chosen (`renderer::choose`): the
        // next start draws on the CPU.
        Err(iced::Error::GraphicsCreationFailed(error)) if plan.gpu => {
            let reason = error.to_string();
            tracing::error!(%reason, "the GPU failed to start; starting again on the CPU");
            return Ok(Exit::UseSoftware(reason));
        }
        Err(error) => anyhow::bail!("the iced window failed: {error}"),
    }
    Ok(EXIT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone())
}

/// Writes what changed last, before BACKCORD ends: its window gone, or, on
/// any thread, Windows signing out or shutting down (`src/session_end.rs`),
/// which ends the process without closing its window.
pub fn save_last() {
    inbox_to_do::keep_reached();
    status_plugins::keep_last();
    data_use::keep();
    backcord_core::slow_frames::save();
    layout::flush_all();
    layout::finish_notes();
    layout::finish_last();
    system_tools::finish_copy();
    settings::backup::copies::finish();
    settings::backup::shared::finish();
    chatwin::flush();
    predict::flush();
    backcord_core::backcord_discord::name_history::flush();
    backcord_core::backcord_discord::changes::finish();
    backcord_core::presence_lab::flush();
    // The backend does these as it ends, which it may not get to as Windows
    // signs out.
    backcord_core::discord_text::flush_drafts();
    backcord_core::discord_text::flush_waiting();
    backcord_core::message_log::flush();
    backcord_core::send_trail::flush();
    backcord_core::alert_history::flush();
    backcord_core::mutual_scanner::flush();
    backcord_core::account_counts::flush();
    small_tools::voice_ended();
    // The account too, saved off this thread. Nobody waits for it but the
    // process.
    backcord_core::backcord_discord::cache::finish_saving(LAST_SAVE);
    // Last, as it may wait for a busy disk.
    backcord_core::stalking::flush();
}

/// The size the private test display asks for.
fn test_size() -> Option<(u32, u32)> {
    if std::env::var("BACKCORD_FRAMEWORK_ISOLATED_DISPLAY").as_deref() != Ok("1") {
        return None;
    }
    let size = std::env::var("BACKCORD_UI_TEST_SIZE").ok()?;
    let (width, height) = size.split_once('x')?;
    let size = (width.parse().ok()?, height.parse().ok()?);
    (size.0 >= 800 && size.1 >= 560).then_some(size)
}

/// The backend's runtime, which iced's futures run on.
static EXECUTOR: OnceLock<tokio::runtime::Handle> = OnceLock::new();

/// Runs iced's futures (the event stream, timers, the video and control
/// tasks) on the backend's Tokio runtime rather than on threads of iced's
/// own. iced wants one of its executor features on even so (`tokio`); its
/// runtime is never made.
struct Exec(tokio::runtime::Handle);

impl iced::Executor for Exec {
    fn new() -> Result<Self, iced::futures::io::Error> {
        EXECUTOR
            .get()
            .cloned()
            .map(Self)
            .ok_or_else(|| iced::futures::io::Error::other("the backend's runtime isn't set"))
    }

    fn spawn(&self, future: impl Future<Output = ()> + Send + 'static) {
        self.0.spawn(future);
    }

    fn block_on<T>(&self, future: impl Future<Output = T>) -> T {
        self.0.block_on(future)
    }

    fn enter<R>(&self, f: impl FnOnce() -> R) -> R {
        let _guard = self.0.enter();
        f()
    }
}

pub(crate) use backcord_iced_kit::timer::after;

/// Puts a password, a key, a token or a webhook's address on the clipboard:
/// for a minute and out of its history, where the desktop can.
pub(crate) fn copy_secret<M: Send + 'static>(text: String) -> iced::Task<M> {
    if desktop::desktop().copy_secret(&text) {
        iced::Task::none()
    } else {
        iced::clipboard::write(text)
    }
}

/// `--repair`: Startup Integrity Check's checked copy of `layout.json`
/// put back in `root` (`system_tools.rs`).
pub fn system_tools_repair(root: &std::path::Path) -> Result<(), String> {
    system_tools::repair(root)
}

/// What a command-line action is handed to the running BACKCORD as, its
/// action's name after it (Command-Line Actions, `system_tools.rs`).
pub const MQ11_ACTION_LINK: &str = system_tools::ACTION_LINK;
