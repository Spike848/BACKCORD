//! The window, which closing to the tray drops and opening makes again, and
//! what keeps BACKCORD running meanwhile: the tray icon, notifications, a
//! later start handing over its link, and zooming the window. The desktop's
//! own parts are the root crate's (`desktop.rs`); this decides when each is
//! used.

use std::time::Duration;

use backcord_core::{
    application::{Action, ChannelInput},
    chat::{Alert, OwnNotice},
    sounds::Sound,
    voice, zoom,
};
use iced::{
    Size, Subscription, Task,
    keyboard::{self, key},
    window,
};

use crate::{
    after,
    app::{App, Message},
    desktop::{self, ABOUT, Heard, Notifier, Tell, Tray, TrayChoice},
};

/// The least size the window lays out in: narrower, the timeline breaks a
/// line at each word and the message box cuts its words short; shorter, the
/// full profile and the profile editor have no room for a frame's top.
pub const MIN_SIZE: Size = Size::new(1000.0, 600.0);
/// The most a side of the window is asked to be, whatever `layout.json`
/// says.
const MOST: f32 = 16384.0;

/// The most conversations whose notifications are followed till read.
const NOTIFIED: usize = 20;

/// How long the zoom level shows after it changes.
const ZOOM_NOTE: Duration = Duration::from_millis(1200);

/// How long after the window closes its memory is given back: iced lets
/// go of the window's last pieces as its event loop goes on.
const RELEASE_AFTER: Duration = Duration::from_millis(500);

/// How long the graphics made ready for a window that may open
/// ([`TrayChoice::Near`]) wait for it.
const AHEAD_FOR: Duration = Duration::from_secs(10);

/// How long after the window opens the speller is made: Windows' takes tens
/// of milliseconds for each language, which the first frame waited for.
const SPELLER_AFTER: Duration = Duration::from_millis(400);

/// How long after the window opens the tray's icon is made: its pictures are
/// drawn and Windows' taskbar is waited for, which the first frame did too.
const TRAY_AFTER: Duration = Duration::from_millis(300);

/// How this start of BACKCORD opens.
pub struct Start {
    /// To the tray, with a saved session, as starting at sign-in does.
    pub background: bool,
    /// A Discord link handed to this start.
    pub link: Option<String>,
    /// This start replaced one whose GPU failed to start.
    pub gpu_failed: bool,
    /// The last start's crash report, not told of yet.
    pub crash_report: Option<std::path::PathBuf>,
    /// That a new version kept failing, so this one is back.
    pub went_back: Option<String>,
    /// The window's size is the test display's, whatever the last was.
    pub fixed_size: bool,
}

/// What the crash banner's buttons do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrashReport {
    OpenFolder,
    Copy,
    Dismiss,
}

/// The window while it's open, and what stays without it.
#[derive(Default)]
pub struct Shell {
    /// The Discord server voice channel this session is in, as last seen,
    /// and whether the one kept from before was joined again: see
    /// [`crate::app::App::rejoin_voice_sync`].
    pub voice_seen: Option<String>,
    pub voice_rejoined: bool,
    /// The call the last start lost with the graphics card, until it's
    /// joined again or no longer worth it ([`crate::app::App::lost_call_sync`]),
    /// and its room while that join connects: nothing is shared in it unasked.
    pub lost_call: Option<crate::layout::LostCall>,
    pub lost_call_back: Option<String>,
    /// The window, while open.
    pub window: Option<window::Id>,
    pub focused: bool,
    /// Whether a screen was over the open conversation as the core last
    /// heard ([`App::follow_cover`]).
    pub covered: bool,
    /// Whether the system was told the window shows ([`App::follow_shown`]).
    pub told_shown: bool,
    /// The window is minimized: open, but nothing of it shows, so what
    /// only redraws it (clocks, moving icons) waits. Windows says so with a
    /// size of nothing.
    pub minimized: bool,
    /// Minimized for [`LONG_MINIMIZED`]: its cameras aren't asked for.
    pub rested: bool,
    /// The window can't be seen, as the desktop said ([`Heard::Unseen`]):
    /// what moves in it asks for no frames (`widgets::unseen`).
    pub unseen: bool,
    /// The computer runs on its battery, or saves it, as the desktop said
    /// ([`Heard::OnBattery`]).
    pub on_battery: bool,
    pub maximized: bool,
    pub full_screen: bool,
    /// The size the window had while it wasn't maximized, which one made
    /// again from the tray takes, and the first what `layout.json` kept.
    pub size: Option<Size>,
    /// How many sizes the window has taken, by which a read of its state
    /// tells whether it was asked at the size it has now.
    pub sized: u32,
    /// Where the window's frame was then, in the desktop's pixels, for
    /// the next window as the size is; none where the desktop doesn't
    /// keep it (`Desktop::window_place`).
    pub position: Option<[i32; 2]>,
    /// The test display sets the window's size: none is kept or read.
    pub fixed_size: bool,
    /// The whole window's size, in the app's units; `App::window` is the
    /// room under the title bar.
    pub frame: Size,
    /// The frame and the level a saved zoom too large for the window came
    /// down from ([`App::fit_zoom`]), until the next size told.
    pub fitted_from: Option<(Size, f32)>,
    pub tray: Option<Box<dyn Tray>>,
    /// How many times the graphics were made ready for a window
    /// ([`App::make_ready`]).
    pub ahead: u64,
    /// Memory was given back with a video or a panel still in a window of its
    /// own: it's given back again once the last of them closes.
    pub release_again: bool,
    /// The tray's icon is still to be made ([`App::start_tray`]).
    pub tray_due: bool,
    /// The number last put on the taskbar's icon (`Desktop::taskbar_badge`).
    pub badge: Option<u64>,
    pub notifier: Option<Box<dyn Notifier>>,
    /// The conversations whose messages notified, and whether they've been
    /// seen unread since: once read, their notifications go.
    pub notified: Vec<(String, bool)>,
    /// The calls whose notification shows, which goes as they stop ringing.
    pub rung: Vec<String>,
    /// The stage whose invitation to speak notified, until it's answered,
    /// taken back or in front.
    pub invited: Option<String>,
    /// Hands the desktop's words to the window's event loop.
    pub tell: Option<Tell>,
    /// A Discord link handed to this start or a later one, kept until
    /// Discord is online and nothing is open over the window.
    pub pending_link: Option<String>,
    /// The activation token the window being made takes the focus with.
    pub token: Option<String>,
    /// How far the whole window is zoomed, as one of `zoom::LEVELS`, and the
    /// level's note while it shows, by its count.
    pub zoom: f32,
    pub zoom_note: Option<u64>,
    /// The level was held to the first window's room, as it opened.
    pub zoom_fitted: bool,
    /// The display's own scale factor, as the window last said, which
    /// the zoom multiplies.
    pub display_scale: Option<f32>,
    /// The scale of the monitor the window is on, where the desktop says
    /// and it may differ from the window's (`Desktop::monitor_scale`).
    pub monitor_scale: Option<f32>,
    /// The window's own title bar is drawn (`window_bar.rs`), its frame left
    /// out.
    pub own_title_bar: bool,
    /// That the GPU failed to start, until the banner is dismissed.
    pub gpu_notice: bool,
    /// What became of a `layout.json` that didn't read, until the banner is
    /// dismissed.
    pub settings_notice: Option<crate::layout::Recovered>,
    /// When the GPU was lost lately ([`crate::app::App::gpu_lost`]).
    pub gpu_losses: Vec<std::time::Instant>,
    /// The windows closed as the GPU was lost, until a graphics card is
    /// there to open them again on.
    pub lost: Option<Lost>,
    /// How the window being made again after that was, till it's open.
    pub back: Option<Back>,
    /// The last start's crash report, while its banner shows.
    pub crash_report: Option<std::path::PathBuf>,
    /// That a new version kept failing, so this one is back, while its
    /// banner shows.
    pub went_back: Option<String>,
    /// The in-app notifications' cards showing, and when one was last read
    /// aloud.
    pub notices: crate::notices::Notices,
    pub spoke: Option<std::time::Instant>,
    /// What the taskbar's menu was last made from (`jump_list.rs`).
    pub jump: Option<crate::jump_list::Made>,
    /// The conversation a screen reader was last told of.
    pub told_place: Option<String>,
    /// Since when this account has been alone in its call, by the count
    /// of the times it was, while Voice's "Leave when alone" is on.
    pub alone: Option<u64>,
    pub alone_count: u64,
}

/// The "conversation" the notification of an invitation to speak on
/// `stage` is of.
fn invitation(stage: &str) -> String {
    format!("{}{stage}", desktop::INVITED)
}

/// Whether an alert flashes the taskbar: `wanted` in Settings, the window
/// isn't in front, and nothing (Focus Mode, Stream Proof, Quiet Hours)
/// holds notifications back. A call rings instead.
pub(crate) fn flashes(focused: bool, call: bool, quiet: bool, wanted: bool) -> bool {
    wanted && !focused && !call && !quiet
}

/// Something the desktop or the window's frame did.
#[derive(Clone, Debug)]
pub enum Event {
    Heard(Heard),
    /// The window was made, and opened.
    Opened(window::Id),
    /// The window's own frame: its close button, its focus, gone.
    CloseRequested(window::Id),
    Focused(window::Id, bool),
    Closed(window::Id),
    /// The still picture over the place of a window that came or went fades
    /// out (`video_windows`).
    Uncover,
    /// The window's memory is due to be given back.
    Release,
    /// The graphics made ready, for the time of this count, waited long
    /// enough for a window ([`App::make_ready`]).
    AheadOver(u64),
    /// The window has shown for a moment: its fields' speller is made.
    Speller,
    /// A moment after the first window opened: the tray's icon is made.
    StartTray,
    /// The zoom level's note is due to go.
    ZoomNoted(u64),
    /// An in-app notification's card was clicked, dismissed, or went.
    Notice(crate::notices::Event),
    /// A minute before leaving a call this account has been alone in, by
    /// the count of that time alone, and the time to leave.
    AloneWarning(u64),
    AloneLeave(u64),
    /// The display's scale factor, as the window opened or moved to
    /// another display.
    Scaled(window::Id, f32),
    /// The window moved or changed size, so it may be on another monitor
    /// and at another place; asked on Windows only, where the monitor's
    /// scale and the window's place are read.
    Placed(window::Id),
    /// Where the window's frame is, as the desktop read it.
    At(window::Id, Option<[i32; 2]>),
    /// A video's own window goes to the next monitor (`video_windows`).
    OtherMonitor(window::Id),
    /// The scale of the monitor the window is on, as the desktop read it.
    MonitorScaled(window::Id, Option<f32>),
    /// The banner that the GPU failed to start, dismissed.
    DismissGpuNotice,
    /// The banner that the settings didn't read, dismissed.
    DismissSettingsNotice,
    /// The banner that the version before is back, dismissed.
    DismissWentBack,
    /// The banner that BACKCORD closed unexpectedly last time: its folder
    /// opened, its report copied, or it dismissed.
    CrashReport(CrashReport),
    /// The window took another size, or opened at one.
    Resized(Size),
    /// A window, by its id, took another size or opened at one: the
    /// main window's is [`Event::Resized`], the popped out video's its own.
    ResizedIn(window::Id, Size),
    /// A key pressed with Ctrl, which may zoom.
    Zoom(keyboard::Key, key::Physical),
    /// Ctrl and the wheel.
    ZoomStep(zoom::Step),
    /// Accessibility's Automatic: the zoom follows the system's text size
    /// again.
    ZoomAutomatic,
    /// Settings' test notification, and Windows' settings for them.
    TestNotification,
    NotificationSettings,
    /// Ctrl+R: BACKCORD starts again, as Discord's client reloads.
    Restart,
    /// The windows close, a moment after the GPU was lost ([`App::gpu_lost`]),
    /// and once they have, these open again.
    CloseLost,
    OpenLost,
    /// The window was minimized a while ago, as it took its size of this
    /// count: if it still is, its renderer gives back its pictures.
    LongMinimized(u32),
    /// A moment after a drag that changes the theme ([`App::settle_theme`]).
    ThemeSettles,
    /// The veil over a theme's turn is down, or up again
    /// ([`App::move_veil`]).
    ThemeVeil,
}

/// The windows that were open as the GPU was lost.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lost {
    pub main: bool,
    pub minimized: bool,
    pub focused: bool,
    pub pip: bool,
    pub popouts: Vec<LostPopout>,
    /// The panels out in windows of their own.
    pub panels: Vec<crate::panel_windows::Panel>,
}

/// A video popped out of the call as the GPU was lost: its key, whether it
/// stays on top, and its window's own size and place.
#[derive(Clone, Debug, PartialEq)]
pub struct LostPopout {
    pub key: String,
    pub on_top: bool,
    pub size: Size,
    pub at: Option<[i32; 2]>,
}

/// How a window made again was: it comes back the same, and never over what
/// the person does meanwhile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Back {
    pub minimized: bool,
    pub focused: bool,
}

/// How long the graphics card is waited for once the windows closed: a
/// driver being updated is gone for some seconds. After that BACKCORD
/// starts again on the CPU, as the GPU failed to start.
const CARD_BACK: std::time::Duration = std::time::Duration::from_secs(60);

/// How long the window is minimized before its renderer gives back its
/// pictures: one brought back sooner shows at once.
const LONG_MINIMIZED: std::time::Duration = std::time::Duration::from_secs(10);

/// How long after the GPU was lost the windows close: a driver that only
/// reset is back by then.
const DRIVER_BACK: std::time::Duration = std::time::Duration::from_secs(1);

/// Losing the GPU this many times within this long, BACKCORD starts again
/// on the CPU.
const LOSSES: usize = 3;
const LOSSES_WITHIN: std::time::Duration = std::time::Duration::from_secs(5 * 60);

/// Ends once a graphics card is there to draw on, or [`CARD_BACK`] has
/// passed. On a thread of its own, which quitting doesn't wait for.
fn wait_for_card() -> Task<Message> {
    let (sender, back) = tokio::sync::oneshot::channel();
    let looking = std::thread::Builder::new()
        .name("backcord-gpu-back".to_owned())
        .spawn(move || {
            let there = iced_wgpu::wait_for_card(CARD_BACK);
            if !there {
                tracing::error!("no graphics card came back after the GPU was lost");
            }
            sender.send(there).ok();
        });
    if let Err(error) = looking {
        tracing::warn!(%error, "could not wait for the graphics card");
    }
    // The thread not started, its sender is gone, and this ends at once.
    Task::perform(back, |_| ()).discard()
}

impl App {
    /// The graphics card's driver reset or was updated, and what the
    /// windows draw with is gone. They're made again once the card is back,
    /// on a new one, in the same process: a call goes on, and drafts and
    /// Settings stay. Lost again and again, BACKCORD starts again on the
    /// CPU.
    fn gpu_lost(&mut self) -> Task<Message> {
        let now = std::time::Instant::now();
        let losses = &mut self.shell.gpu_losses;
        losses.retain(|lost| now.duration_since(*lost) < LOSSES_WITHIN);
        losses.push(now);
        if losses.len() >= LOSSES {
            tracing::error!("the GPU was lost again and again; starting again on the CPU");
            crate::exit_for(crate::Exit::UseSoftware(
                "the graphics card's driver kept resetting".to_owned(),
            ));
            return self.quit();
        }
        tracing::warn!("the GPU was lost; making the windows again");
        after(DRIVER_BACK, Message::Shell(Event::CloseLost))
    }

    /// Closes every window, as iced lets go of the GPU only once none is
    /// open and Direct3D 12 makes no other while it's held, then waits for
    /// the card and opens the same again. What the core does goes on.
    fn close_lost(&mut self) -> Task<Message> {
        let lost = Lost {
            main: self.shell.window.is_some(),
            minimized: self.shell.minimized,
            focused: self.shell.focused,
            pip: self.playback.pip.is_some(),
            popouts: self
                .call
                .popouts
                .iter()
                .map(|popout| LostPopout {
                    key: popout.key.clone(),
                    on_top: popout.on_top,
                    size: popout.own_size(),
                    at: popout.at,
                })
                .collect(),
            panels: self.panels.shown(),
        };
        let any = lost.main || lost.pip || !lost.popouts.is_empty() || self.overlay.id.is_some();
        let minimized = lost.minimized;
        self.shell.lost = Some(lost);
        let mut closing: Vec<Task<Message>> = std::mem::take(&mut self.call.popouts)
            .into_iter()
            .map(|popout| popout.id)
            .chain(self.playback.pip.take().map(|pip| pip.id))
            .chain(self.overlay.id.take())
            .map(window::close)
            .collect();
        self.overlay = self.overlay.fresh();
        // Minimized, its frame is nothing: the size it had stays.
        let size = self.shell.size;
        // Those App Lock closed still come back as it opens.
        let locked = std::mem::take(&mut self.panels.back);
        closing.push(self.drop_window_keeping(crate::app::Keep { settings: true }));
        self.panels.back = locked;
        if minimized {
            self.shell.size = size;
        }
        let card = if any { wait_for_card() } else { Task::none() };
        Task::batch(closing)
            .chain(card)
            .chain(Task::done(Message::Shell(Event::OpenLost)))
    }

    /// Opens the windows [`App::close_lost`] closed.
    fn open_lost(&mut self) -> Task<Message> {
        let Some(lost) = self.shell.lost.take() else {
            return Task::none();
        };
        let mut opening = Vec::new();
        if lost.main {
            self.shell.back = Some(Back {
                minimized: lost.minimized,
                focused: lost.focused,
            });
            opening.push(self.open_window());
        }
        for popout in lost.popouts {
            let LostPopout {
                key,
                on_top,
                size,
                at,
            } = popout;
            let open = crate::call::popout::pop_out_at(self, key, size, at);
            let id = self.call.popouts.last().map(|popout| popout.id);
            // Once it's there: iced drops what's asked of a window it
            // hasn't made yet.
            opening.push(match id.filter(|_| on_top) {
                Some(id) => open.chain(crate::call::popout::stay_on_top(self, id, true)),
                None => open,
            });
        }
        if lost.pip {
            opening.push(crate::pip::open(self));
        }
        for panel in lost.panels {
            opening.push(crate::panel_windows::open(self, panel));
        }
        // The overlay comes back with it, as it's wanted.
        opening.push(self.sync());
        Task::batch(opening)
    }

    /// Whether the window shows: open (not in the tray) and not minimized.
    /// What only redraws it ticks only then.
    pub fn window_shows(&self) -> bool {
        self.shell.window.is_some() && !self.shell.minimized
    }

    /// Whether the window may be moved to shake it: not with Reduce motion,
    /// and only while it's a window of its own size, as moving a maximized
    /// one restores it.
    pub fn can_shake(&self) -> bool {
        self.window_shows()
            && !self.shell.maximized
            && !self.shell.full_screen
            && !backcord_iced_kit::widgets::motion::reduce_motion()
    }

    /// Whether a window of BACKCORD's beside the main one is open: the
    /// overlay, Picture in Picture, a video popped out of the call, or a
    /// panel's.
    pub fn others_show(&self) -> bool {
        (self.overlay.id.is_some() && !self.overlay.hidden)
            || self.playback.pip.is_some()
            || !self.call.popouts.is_empty()
            || self.panels.any()
    }

    /// Starts the tray, notifications and listening for later starts, then
    /// opens the window, unless this start goes to the tray.
    pub fn start_shell(&mut self, start: Start) -> Task<Message> {
        let (sender, heard) = tokio::sync::mpsc::unbounded_channel();
        let tell: Tell = std::sync::Arc::new(move |heard| {
            sender.send(heard).ok();
        });
        let desktop = desktop::desktop();
        desktop.start(tell.clone());
        backcord_iced_kit::widgets::motion::set_screen_period(crate::video::screen_period());
        // A chat window has neither: they're the main window's.
        if !crate::chatwin::is_child() {
            self.shell.tray_due = true;
            self.shell.notifier = desktop.notifier(self.client.root(), tell.clone());
        }
        let lost = tell.clone();
        iced_wgpu::on_device_lost(move || lost(Heard::GpuLost));
        let unsaved = tell.clone();
        crate::layout::on_unsaved(move |are| unsaved(Heard::SettingsUnsaved(are)));
        let came = tell.clone();
        backcord_core::backcord_discord::kept_secrets::on_key(move || came(Heard::KeyCame));
        if crate::layout::any_sealed(&mut self.layout.prefs) {
            backcord_core::backcord_discord::kept_secrets::ask_until_given();
        }
        let full = tell.clone();
        backcord_core::backcord_discord::kept_file::on_full(self.client.root(), move || {
            full(Heard::DiskFull);
        });
        let not_kept = tell.clone();
        backcord_core::application::on_not_kept(move |words| not_kept(Heard::Notice(words)));
        let export = tell.clone();
        crate::small_tools::on_voice_failed(move || export(Heard::VoiceExport));
        self.shell.tell = Some(tell);
        // The taskbar's menu asked a BACKCORD that wasn't running: it only
        // opens.
        self.shell.pending_link = start
            .link
            .filter(|link| !link.starts_with(desktop::JUMP_LINK));
        let system_tools_action = crate::system_tools::take_start_action(self);
        self.shell.gpu_notice = start.gpu_failed;
        self.shell.settings_notice = crate::layout::take_recovered(self.client.root());
        self.shell.crash_report = start.crash_report;
        self.shell.went_back = start.went_back;
        self.shell.fixed_size = start.fixed_size;
        self.place_as_kept();
        let chat_window = crate::chatwin::start_child(self);
        crate::uploads::tidy_all();
        // A start with a window makes the icon once it opened.
        if start.background {
            self.start_tray();
        }
        // Once at start with the check on.
        if self.layout.prefs.checks_updates() {
            crate::updates::look_for_updates(self, true);
        }
        let heard = Task::run(
            iced::futures::stream::unfold(heard, |mut heard| async move {
                let next = heard.recv().await?;
                Some((next, heard))
            }),
            |heard| Message::Shell(Event::Heard(heard)),
        );
        // Windows knows at once whether the icon went in. On Linux the bus
        // says a moment later, and without a tray, `Available` opens the
        // window.
        let in_tray = start.background
            && self
                .shell
                .tray
                .as_ref()
                .is_some_and(|tray| !cfg!(windows) || tray.available());
        if in_tray {
            tracing::info!("started in the tray");
            // Nobody is looking, which the core takes for granted otherwise.
            self.client.dispatch(Action::WindowFocused(false));
            return Task::batch([
                heard,
                system_tools_action,
                after(RELEASE_AFTER, Message::Shell(Event::Release)),
            ]);
        }
        Task::batch([heard, chat_window, system_tools_action, self.open_window()])
    }

    pub fn shell_event(&mut self, event: Event) -> Task<Message> {
        match event {
            Event::Heard(heard) => self.heard(heard),
            Event::Opened(id) => self.opened(id),
            Event::CloseRequested(id) if self.shell.window == Some(id) => self.close_requested(),
            Event::CloseRequested(id) if crate::call::popout::is_popout(self, id) => {
                crate::call::popout::pop_in(self, id)
            }
            Event::CloseRequested(id) if crate::pip::is_pip(self, id) => crate::pip::close(self),
            Event::CloseRequested(id) if crate::panel_windows::is_panel(self, id) => {
                let back = crate::panel_windows::closed(self, id);
                Task::batch([crate::video_windows::goes(id), back])
            }
            Event::CloseRequested(id) if crate::overlay::is_overlay(self, id) => {
                self.overlay = self.overlay.fresh();
                window::close(id)
            }
            Event::CloseRequested(_) => Task::none(),
            Event::Focused(id, focused) if self.shell.window == Some(id) => {
                // In front, it's seen, whatever was heard last.
                if focused {
                    self.shell.unseen = false;
                }
                self.focus_changed(focused);
                if !focused {
                    crate::ways_around::let_go(self);
                    crate::hardening::window_unfocused(&self.layout.prefs);
                }
                // A call full screen stays over the taskbar only while
                // it's in front, so another app can come over it.
                let level = if self.call.screen.is_some_and(|(made, _)| made == id) {
                    window::set_level(
                        id,
                        if focused {
                            window::Level::AlwaysOnTop
                        } else {
                            window::Level::Normal
                        },
                    )
                } else {
                    Task::none()
                };
                if focused {
                    return Task::batch([
                        crate::panel_windows::entered(self, None),
                        level,
                        self.system_changed(),
                        window::request_user_attention(id, None),
                    ]);
                }
                level
            }
            Event::Focused(id, focused) if crate::panel_windows::is_panel(self, id) => {
                crate::panel_windows::focused(self, id, focused)
            }
            Event::Focused(id, focused) => crate::call::popout::focused(self, id, focused),
            Event::Closed(id) => {
                // Closed by the desktop rather than by BACKCORD.
                if self.shell.window == Some(id) {
                    self.shell.window = None;
                    return self.forget_window(crate::app::Keep::default());
                }
                crate::call::popout::closed(self, id);
                crate::pip::closed(self, id);
                if crate::overlay::is_overlay(self, id) {
                    self.overlay = self.overlay.fresh();
                }
                let closed = crate::panel_windows::closed(self, id);
                Task::batch([closed, self.release_after_last()])
            }
            Event::Uncover => {
                desktop::desktop().lift_curtain();
                Task::none()
            }
            Event::Release => {
                if self.releases() {
                    desktop::desktop().release_memory();
                }
                Task::none()
            }
            Event::AheadOver(count) => {
                if count == self.shell.ahead && self.waits_for_window() && iced_wgpu::let_go_ahead()
                {
                    return after(RELEASE_AFTER, Message::Shell(Event::Release));
                }
                Task::none()
            }
            Event::StartTray => {
                self.start_tray();
                Task::none()
            }
            Event::Speller => {
                let root = self.client.root().to_owned();
                self.composer.spelling.follow(&self.layout.prefs, &root);
                Task::none()
            }
            Event::DismissGpuNotice => {
                self.shell.gpu_notice = false;
                Task::none()
            }
            Event::DismissSettingsNotice => {
                self.shell.settings_notice = None;
                Task::none()
            }
            Event::DismissWentBack => {
                self.shell.went_back = None;
                Task::none()
            }
            Event::CrashReport(act) => crate::banners::crash_report(self, act),
            Event::Notice(event) => crate::notices::update(self, event),
            Event::AloneWarning(count)
                if self.shell.alone == Some(count) && self.layout.prefs.leave_alone_after > 1 =>
            {
                self.shell.notices.note(
                    backcord_iced_kit::i18n::tr("You're alone in this call"),
                    backcord_iced_kit::i18n::tr(
                        "BACKCORD leaves it in a minute unless someone joins.",
                    )
                    .into(),
                )
            }
            Event::AloneLeave(count) if self.shell.alone == Some(count) => {
                self.shell.alone = None;
                let minutes = self.layout.prefs.leave_alone_after;
                self.client.dispatch(Action::LeaveCallByItself);
                let noted = self.shell.notices.note(
                    backcord_iced_kit::i18n::tr("Disconnected"),
                    backcord_iced_kit::i18n::t(format!(
                        "It appears you've been by yourself in this call for more than {minutes} minutes."
                    )),
                );
                Task::batch([noted, self.sync()])
            }
            Event::AloneWarning(_) | Event::AloneLeave(_) => Task::none(),
            Event::ZoomNoted(count) => {
                if self.shell.zoom_note == Some(count) {
                    self.shell.zoom_note = None;
                }
                Task::none()
            }
            Event::Scaled(id, scale) => {
                if self.shell.window != Some(id) {
                    if crate::pip::is_pip(self, id) {
                        crate::pip::rescaled(self, scale);
                    } else if crate::panel_windows::is_panel(self, id) {
                        crate::panel_windows::rescaled(self, id, scale);
                    } else {
                        crate::call::popout::rescaled(self, id, scale);
                    }
                } else if self.shell.display_scale != Some(scale) {
                    self.shell.display_scale = Some(scale);
                    // Frames are made at the window's pixels.
                    crate::call::stage::place_videos(self);
                }
                Task::none()
            }
            Event::Placed(id) => Task::batch([
                Self::read_monitor_scale(id),
                Self::read_place(id),
                crate::web_video::placed(self),
                crate::playback::placed(self),
            ]),
            Event::OtherMonitor(id) => window::run(id, |window| {
                desktop::desktop().to_other_monitor(window);
            })
            .discard(),
            Event::At(id, Some(at)) if self.shell.window != Some(id) => {
                crate::video_windows::placed(self, id, at);
                Task::none()
            }
            Event::At(id, at) => {
                // None while it's maximized, minimized or full screen: the
                // place it goes back to stands.
                if self.shell.window == Some(id)
                    && !self.shell.full_screen
                    && let Some(at) = at
                {
                    self.shell.position = Some(at);
                    self.keep_placement();
                }
                Task::none()
            }
            Event::MonitorScaled(id, scale) => {
                if self.shell.window == Some(id) && self.shell.monitor_scale != scale {
                    tracing::info!(?scale, window = ?self.shell.display_scale, "the monitor's scale");
                    self.shell.monitor_scale = scale;
                    crate::call::stage::place_videos(self);
                }
                Task::none()
            }
            Event::ResizedIn(id, size) if crate::call::popout::is_popout(self, id) => {
                crate::call::popout::resized(self, id, size);
                Task::none()
            }
            Event::ResizedIn(id, size) if crate::pip::is_pip(self, id) => {
                crate::pip::resized(self, size);
                Task::none()
            }
            Event::ResizedIn(id, size) if crate::panel_windows::is_panel(self, id) => {
                crate::panel_windows::resized(self, id, size)
            }
            Event::ResizedIn(id, _) if crate::overlay::is_overlay(self, id) => Task::none(),
            // Another window's, closed by now.
            Event::ResizedIn(id, _) if self.shell.window.is_some_and(|main| main != id) => {
                Task::none()
            }
            Event::ResizedIn(_, size) => self.shell_event(Event::Resized(size)),
            Event::Resized(size) => {
                let minimized = size.width < 1.0 || size.height < 1.0;
                let newly = minimized && !self.shell.minimized;
                let back = !minimized && self.shell.minimized;
                if newly {
                    // Minimized a while, it hands back what it freed.
                    backcord_core::memory::free_unused(std::time::Duration::from_secs(5));
                }
                self.shell.minimized = minimized;
                // As the window opens iced tells its size twice, both in the
                // units of the zoom it opened with.
                let size = match self.shell.fitted_from.take() {
                    Some((opened, level))
                        if (opened.width - size.width).abs() < 0.5
                            && (opened.height - size.height).abs() < 0.5 =>
                    {
                        size * (level / self.shell.zoom)
                    }
                    _ => size,
                };
                self.shell.frame = size;
                self.shell.sized = self.shell.sized.wrapping_add(1);
                self.fit_zoom();
                let long = if newly && crate::renderer::gpu() {
                    let sized = self.shell.sized;
                    after(LONG_MINIMIZED, Message::Shell(Event::LongMinimized(sized)))
                } else {
                    Task::none()
                };
                let refitted = self.refit();
                // A video popped out is made for the larger of its window
                // and its tile, which grew, shrank or went out of sight.
                // Back after a long while, its cameras are asked for again.
                let woke = !minimized && std::mem::take(&mut self.shell.rested);
                if woke || !self.call.popouts.is_empty() {
                    crate::call::stage::place_videos(self);
                }
                let looked = if back {
                    self.seen_again()
                } else {
                    Task::none()
                };
                Task::batch([
                    long,
                    crate::window_bar::read_window_state(self),
                    refitted,
                    crate::look_extras::after_resize(self),
                    looked,
                ])
            }
            Event::Zoom(key, physical) => self.zoom_key(&key, physical).unwrap_or_else(Task::none),
            Event::ZoomStep(step) => self.zoom_step(step),
            Event::ZoomAutomatic => self.zoom_automatic(),
            Event::TestNotification => {
                self.test_notification();
                Task::none()
            }
            Event::NotificationSettings => {
                crate::browser::open_notification_settings();
                Task::none()
            }
            Event::Restart => {
                crate::exit_for(crate::Exit::Restart);
                self.quit()
            }
            Event::CloseLost => self.close_lost(),
            Event::OpenLost => self.open_lost(),
            Event::ThemeSettles => self.settle_theme(),
            Event::ThemeVeil => self.move_veil(),
            Event::LongMinimized(sized) => match self.shell.window {
                // Its picture asked for while it has no pixels, which the
                // vendored renderer takes for giving back what it holds.
                Some(id) if self.long_minimized(sized) => {
                    self.shell.rested = true;
                    crate::call::stage::place_videos(self);
                    let shown = self.pictures_shown(false);
                    self.client.app.window_went(shown);
                    crate::picker::keep_emoji(self, Vec::new(), Vec::new());
                    window::screenshot(id).discard()
                }
                _ => Task::none(),
            },
        }
    }

    /// Whether the window has stayed minimized since it took its size of
    /// this count.
    pub(crate) fn long_minimized(&self, sized: u32) -> bool {
        self.shell.minimized && self.shell.sized == sized
    }

    /// The window took the focus or lost it, or there's no window to have
    /// it. The core hears, which asks Discord for the Activity panel's feed
    /// only while someone may be looking, and counts the open conversation
    /// as read only while the window is in front.
    fn focus_changed(&mut self, focused: bool) {
        if std::mem::replace(&mut self.shell.focused, focused) != focused {
            self.client.dispatch(Action::WindowFocused(focused));
            crate::chatwin::tell_main(self);
            if !focused {
                crate::questify::window_left(self);
            }
            let reads = self.reads();
            self.client.dispatch(Action::Reading(reads));
            crate::call::stage::place_videos(self);
            backcord_iced_kit::widgets::set_game_mode(crate::pictures::game_mode(self));
        }
    }

    /// Keeps Windows from slowing BACKCORD down while a window of its shows,
    /// in front or not, and lets it once nobody sees it.
    pub(crate) fn follow_shown(&mut self) {
        let shown = self.window_shows();
        let any = shown || self.others_show();
        if std::mem::replace(&mut self.shell.told_shown, any) != any {
            backcord_core::quiet_call::window_shown(any);
        }
        crate::call_tools::follow_quiet(self);
        // Told each time, as a start to the tray shows no window first.
        backcord_core::backcord_discord::service::set_window_hidden(!shown);
    }

    /// Whether someone reads the open conversation: its newest message is in
    /// view, the window is in front and no screen, as Settings, is over it.
    /// A message that comes while this is false stays unread. The end of a
    /// window of older messages isn't the newest.
    pub(crate) fn reads(&self) -> bool {
        self.timeline.at_end
            && !self.client.state().detached
            && self.shell.focused
            && !self.lock.locked
            && !crate::call::dm::screen_over(self)
    }

    /// A screen opened over the conversation or closed: the core hears
    /// whether it's read, as with the focus, since the timeline under it
    /// reports nothing.
    pub(crate) fn follow_cover(&mut self) {
        let covered = crate::call::dm::screen_over(self);
        if std::mem::replace(&mut self.shell.covered, covered) != covered {
            let reads = self.reads();
            self.client.dispatch(Action::Reading(reads));
            self.dirty = true;
        }
    }

    /// The first window opens as the last one was left: at its size and
    /// its place, and maximized if it was. The desktop fits a size its
    /// screen has no room for.
    pub(crate) fn place_as_kept(&mut self) {
        let Some(kept) = self.layout.placement.filter(|_| !self.shell.fixed_size) else {
            return;
        };
        let zoom = self.shell.zoom;
        let least = crate::view_extras::min_size(&self.layout.prefs);
        // What the window's settings take: the app's units.
        let size = Size::new(kept.width as f32 / zoom, kept.height as f32 / zoom);
        self.shell.size = Some(Size::new(
            size.width.clamp(least.width, MOST),
            size.height.clamp(least.height, MOST),
        ));
        self.shell.position = kept.position;
        self.shell.maximized = kept.maximized;
    }

    /// Keeps the window's size, its place and whether it's maximized, as
    /// any changed, for the window made again from the tray and for the
    /// next start. Maximized, it keeps the size and place it goes back to;
    /// full screen or minimized, what it had.
    pub fn keep_placement(&mut self) {
        // A chat window keeps its own, for its conversation.
        if crate::chatwin::keeps_placement(self) {
            return;
        }
        let frame = self.shell.frame;
        if self.shell.window.is_none()
            || self.shell.full_screen
            // The screen's size, or on the way there or back.
            || crate::call::flight::switching(self)
            || frame.width < crate::view_extras::min_size(&self.layout.prefs).width
            || frame.height < crate::view_extras::min_size(&self.layout.prefs).height
        {
            return;
        }
        let maximized = self.shell.maximized;
        if !maximized {
            self.shell.size = Some(frame);
        }
        if self.shell.fixed_size {
            return;
        }
        let factor = self.window_factor();
        let now = match self.layout.placement {
            Some(before) if maximized => crate::layout::Placement {
                maximized,
                ..before
            },
            _ => crate::layout::Placement {
                width: (frame.width * factor).round() as u32,
                height: (frame.height * factor).round() as u32,
                position: self.shell.position,
                maximized,
            },
        };
        if self.layout.placement != Some(now) {
            self.layout.placement = Some(now);
            crate::layout::store(self.client.root(), "placement", now);
        }
    }

    /// Reads where window `id`'s frame is on the desktop.
    fn read_place(id: window::Id) -> Task<Message> {
        window::run(id, |window| desktop::desktop().window_place(window))
            .map(move |at| Message::Shell(Event::At(id, at)))
    }

    /// Reads the scale of the monitor window `id` is on.
    fn read_monitor_scale(id: window::Id) -> Task<Message> {
        window::run(id, |window| desktop::desktop().monitor_scale(window))
            .map(move |scale| Message::Shell(Event::MonitorScaled(id, scale)))
    }

    /// The display's own scale: the monitor's where the desktop names it,
    /// else the window's (`zoom::display_scale`).
    fn base_scale(&self) -> f32 {
        zoom::display_scale(
            self.shell.monitor_scale,
            self.shell.display_scale.unwrap_or(1.0),
        )
    }

    /// A window's pixels to the app's units, as [`App::device_scale`], for
    /// one on a display of scale `own`: a video popped out, or Picture in
    /// Picture. Until it's told, the main window's.
    pub(crate) fn scale_in(&self, own: Option<f32>) -> f32 {
        own.map_or_else(|| self.device_scale(), |own| own * self.window_factor())
    }

    /// Asks for the scale factor of the display window `id` is on.
    pub(crate) fn read_scale(id: window::Id) -> Task<Message> {
        window::scale_factor(id).map(move |scale| Message::Shell(Event::Scaled(id, scale)))
    }

    /// The window's pixels to the app's units: the display's scale times
    /// the zoom, which iced draws at.
    pub fn device_scale(&self) -> f32 {
        self.base_scale() * self.shell.zoom
    }

    /// The system's settings may be others now: its light or dark apps,
    /// animations, contrast theme and text size are asked for again, and
    /// followed where the person chose nothing here.
    fn system_changed(&mut self) -> Task<Message> {
        let turned = crate::system_theme::follow(self);
        if !crate::access::reread() {
            return turned;
        }
        crate::access::apply(&self.layout.prefs);
        let zoomed = if self.layout.zoom.is_none() {
            crate::reading::zoom_to(self, crate::access::system_zoom())
        } else {
            Task::none()
        };
        Task::batch([turned, zoomed, self.changed(crate::ctx::Pref::Theme)])
    }

    /// Tells a screen reader which conversation opened, as the window's
    /// controls can't tell it themselves.
    fn tell_place(&mut self) {
        let state = self.client.state();
        if self.shell.told_place == state.selected {
            return;
        }
        self.shell.told_place.clone_from(&state.selected);
        let desktop = desktop::desktop();
        if !self.shell.focused || self.lock.locked || !desktop.reader_listens() {
            return;
        }
        let place = state
            .selected
            .as_deref()
            .and_then(|id| crate::jump_list::place(state, id));
        match place {
            Some((name, Some(server))) => desktop.tell_reader(&format!("{name}, {server}"), true),
            Some((name, None)) => desktop.tell_reader(&name, true),
            None => {}
        }
    }

    fn heard(&mut self, heard: Heard) -> Task<Message> {
        let heard = if self.lock.locked {
            match crate::app_lock::heard(heard) {
                Some(heard) => heard,
                None => return Task::none(),
            }
        } else {
            heard
        };
        match heard {
            Heard::System => self.system_changed(),
            Heard::Left => crate::app_lock::left(self),
            Heard::Locked(locked) => crate::call::on_air::locked(self, locked),
            Heard::Unseen(unseen) => {
                self.shell.unseen = unseen;
                Task::none()
            }
            Heard::OnBattery(on_battery) => {
                self.shell.on_battery = on_battery;
                backcord_iced_kit::widgets::set_sparing(crate::pictures::battery_mode(self));
                Task::none()
            }
            Heard::GpuLost => self.gpu_lost(),
            Heard::SettingsUnsaved(unsaved) => {
                let notice = Some(crate::layout::Recovered::Unsaved);
                if unsaved {
                    self.shell.settings_notice = notice;
                } else if self.shell.settings_notice == notice {
                    self.shell.settings_notice = None;
                }
                Task::none()
            }
            Heard::KeyCame => {
                crate::layout::reopen(self.client.root(), &mut self.layout.prefs);
                crate::mute_topics::apply(&self.layout.prefs);
                self.sync()
            }
            Heard::VoiceExport => {
                crate::small_tools::voice_sync(self);
                Task::none()
            }
            Heard::Notice(words) => {
                self.client.dispatch(Action::Notice(words.to_owned()));
                self.sync()
            }
            Heard::DiskFull => {
                // What it says of the settings matters more.
                self.shell
                    .settings_notice
                    .get_or_insert(crate::layout::Recovered::Full);
                Task::none()
            }
            Heard::Tray(TrayChoice::Open) => {
                self.shell.token = desktop::desktop().tray_token();
                self.open_window()
            }
            Heard::Tray(TrayChoice::Near) => self.make_ready(),
            Heard::Tray(TrayChoice::Disconnect) => {
                self.client.dispatch(Action::Voice(voice::Command::Leave));
                self.sync()
            }
            Heard::Tray(TrayChoice::Quit) => self.quit(),
            Heard::Tray(TrayChoice::Mute) => {
                let toggled = crate::account::update(self, crate::account::Event::Mute);
                Task::batch([toggled, self.sync()])
            }
            Heard::Tray(TrayChoice::Deafen) => {
                let toggled = crate::account::update(self, crate::account::Event::Deafen);
                Task::batch([toggled, self.sync()])
            }
            Heard::Tray(TrayChoice::Sounds) => {
                let on = !self.layout.prefs.disable_all_sounds;
                crate::call::disable_all_sounds(self.client.root(), &mut self.layout.prefs, on);
                self.sync()
            }
            Heard::Tray(TrayChoice::Status(status)) => {
                self.client
                    .dispatch(Action::SetStatus(status.key().to_owned()));
                self.sync()
            }
            Heard::Tray(TrayChoice::Settings) => {
                self.shell.token = desktop::desktop().tray_token();
                let open = self.open_window();
                Task::batch([
                    open,
                    self.update(Message::Settings(crate::settings::Event::Reopen)),
                ])
            }
            Heard::Tray(TrayChoice::Updates) => {
                self.shell.token = desktop::desktop().tray_token();
                let open = self.open_window();
                let about = crate::updates::open_about(self);
                crate::updates::look_for_updates(self, false);
                Task::batch([open, about])
            }
            Heard::Tray(TrayChoice::Available) => {
                let available = self
                    .shell
                    .tray
                    .as_ref()
                    .is_some_and(|tray| tray.available());
                // Without a tray to open it from, the window can't stay closed.
                if self.shell.window.is_none() && !available {
                    tracing::info!("the tray went; opening the window");
                    return self.open_window();
                }
                Task::none()
            }
            Heard::Opened(room) => {
                let open = self.open_window();
                // The notification of a newer release opens About.
                if room == ABOUT {
                    return Task::batch([open, crate::updates::open_about(self)]);
                }
                // A relationship alert about no conversation only shows
                // the window.
                if room.is_empty() || room == crate::app_lock::ROOM {
                    return open;
                }
                let closed = self.close_settings();
                // Break Timer: the chats with something waiting.
                if room == crate::alert_extras::WAITING {
                    let inbox = crate::window_bar::open_unreads(self);
                    return Task::batch([open, closed, inbox]);
                }
                // A server's or a channel's settings cover it as well: they
                // close too, unless they hold changes, which they show.
                // Their own Close counts tries, and the last drops those.
                let state = &mut self.client.app.state;
                let server = state.server_settings.as_mut();
                let server_stays = server.is_some_and(|settings| settings.hold_unsaved());
                let channel = state.channel_settings.as_mut();
                let channel_stays = channel.is_some_and(|settings| settings.hold_unsaved());
                if !server_stays {
                    self.client.dispatch(Action::CloseServerSettings);
                }
                if !channel_stays {
                    self.client
                        .dispatch(Action::ChannelSettings(ChannelInput::Close));
                }
                // An invitation to speak: its stage, where the answers are.
                let action = match room.strip_prefix(desktop::INVITED) {
                    Some(stage) if self.client.app.speak_invitation() == Some(stage) => {
                        Action::GoToCall
                    }
                    Some(stage) => Action::Open(stage.to_owned()),
                    None => Action::OpenChat(room),
                };
                self.client.dispatch(action);
                Task::batch([open, closed, self.sync()])
            }
            // Answered from the notification, the window stays as it is.
            // Secret Guard can't ask over a notification: what it finds
            // isn't sent.
            Heard::Replied { room, text } => {
                let act = match crate::sendguard::unasked_refusal(&self.layout.prefs, &text) {
                    Some(why) => Action::ReplyNotSent {
                        room,
                        text,
                        why: why.to_owned(),
                    },
                    None => Action::ReplyFromNotification { room, text },
                };
                self.client.dispatch(act);
                self.sync()
            }
            Heard::MarkRead(room) => {
                self.client.dispatch(Action::MarkRead(room));
                self.sync()
            }
            Heard::MuteHour(room) => {
                self.client.dispatch(Action::MuteDm {
                    room,
                    muting: backcord_core::chat::Muting::Minutes(60),
                });
                self.sync()
            }
            Heard::Call { room, answer: true } => {
                self.client.dispatch(Action::AcceptCall(room));
                Task::batch([self.open_window(), self.sync()])
            }
            Heard::Call {
                room,
                answer: false,
            } => {
                self.client.dispatch(Action::DeclineCall(room));
                self.sync()
            }
            Heard::FriendRequest { user, accept } => {
                self.client.dispatch(if accept {
                    Action::Befriend(user)
                } else {
                    Action::RemoveFriendRequest(user)
                });
                self.sync()
            }
            Heard::Launched {
                link: Some(link), ..
            } if link.starts_with(desktop::JUMP_LINK) => {
                // The taskbar's menu, as the tray's.
                match desktop::jump_choice(&link[desktop::JUMP_LINK.len()..]) {
                    Some(choice) => self.heard(Heard::Tray(choice)),
                    None => Task::none(),
                }
            }
            Heard::Launched {
                link: Some(link), ..
            } if crate::system_tools::is_action(&link) => {
                // Command-Line Actions: a command, not a window to show.
                crate::system_tools::update(self, crate::system_tools::Event::Run(link))
            }
            Heard::Launched { token, link } => {
                tracing::info!("BACKCORD started again; showing the window");
                if let Some(link) = link {
                    if backcord_core::discord::discord_route(&link).is_some()
                        || backcord_core::discord::discord_email_link(&link)
                    {
                        self.shell.pending_link = Some(link);
                    } else {
                        tracing::warn!("a later start handed BACKCORD a link it can't open");
                    }
                }
                self.shell.token = token;
                Task::batch([self.open_window(), self.open_pending_link()])
            }
            Heard::Updates => crate::updates::updates_heard(self),
            Heard::Drag(drag) => self.dragged(drag),
            Heard::Thumbar(button) => crate::sound_extras::thumbar_clicked(self, button),
        }
    }

    /// Opens the window, or brings it to the front: made again as the
    /// closed one was, at its size.
    pub fn open_window(&mut self) -> Task<Message> {
        if let Some(id) = self.shell.window {
            let token = self.shell.token.take();
            // A window full screen, by the desktop or for the call's large
            // tile, comes to the front as it is.
            let shown = if self.shell.full_screen {
                Task::none()
            } else {
                window::set_mode(id, window::Mode::Windowed)
            };
            return Task::batch([
                shown,
                crate::window_bar::minimize(id, false),
                window::gain_focus(id),
                self.activate(id, token),
            ]);
        }
        // The graphics card is waited for: opened now, it would find none.
        if let Some(lost) = &mut self.shell.lost {
            lost.main = true;
            lost.minimized = false;
            lost.focused = true;
            return Task::none();
        }
        let (id, opened) = window::open(self.window_settings());
        self.shell.window = Some(id);
        // A picture being taken of the window as it closed never comes.
        self.backdrop.capturing = false;
        Task::batch([
            opened.map(|id| Message::Shell(Event::Opened(id))),
            self.seen_again(),
        ])
    }

    /// The window shows again: what's open in it and is read on a clock, which
    /// stood still meanwhile, is read now, before it's drawn.
    fn seen_again(&mut self) -> Task<Message> {
        let looks = [
            crate::devtools::seen_again(self),
            crate::memory_table::page_look(self),
            crate::backy::look(self),
            crate::fun_extras::look(self),
            crate::hardening::look(self),
            crate::inspect_tools::stats_look(self),
            crate::system_tools::check_shown(self),
        ];
        Task::batch(looks.into_iter().flatten().map(|look| self.update(look)))
    }

    /// The window as BACKCORD makes it: its size (the test display's, or the
    /// one it had), its frame unless BACKCORD draws its own title bar, and
    /// its icon and app ID, by which the desktop finds its entry. With a
    /// place to be put at or fitted to, it's made hidden, and shown once
    /// it's there (`App::opened`).
    pub(crate) fn window_settings(&self) -> window::Settings {
        let mut settings = window::Settings {
            size: self.shell.size.unwrap_or(self.shell.frame),
            visible: !self.made_hidden(),
            min_size: Some(crate::view_extras::min_size(&self.layout.prefs)),
            decorations: !self.shell.own_title_bar,
            exit_on_close_request: false,
            icon: desktop::desktop()
                .window_icon()
                .and_then(|(pixels, width, height)| {
                    window::icon::from_rgba(pixels, width, height).ok()
                }),
            ..window::Settings::default()
        };
        #[cfg(target_os = "linux")]
        {
            desktop::desktop()
                .app_id()
                .clone_into(&mut settings.platform_specific.application_id);
        }
        // Window Material's or Black Glass's backdrop shows through a
        // see-through window.
        settings.transparent = crate::look_extras::transparent(self);
        crate::chatwin::window_settings(&mut settings);
        settings
    }

    /// Whether the window is made hidden, to be put where the last one was
    /// or, with no place kept, fitted to its monitor, before it shows. The
    /// test display's size stands as it is.
    fn made_hidden(&self) -> bool {
        self.shell.position.is_some()
            || (!self.shell.fixed_size && desktop::desktop().fits_windows())
    }

    /// The window opened: what iced doesn't give it, then the focus with a
    /// later start's token, and what was waiting for it.
    fn opened(&mut self, id: window::Id) -> Task<Message> {
        if self.shell.window != Some(id) {
            return Task::none();
        }
        backcord_core::backcord_discord::startup::window_opened();
        crate::graphics::worked(self.client.root(), &mut self.layout.prefs);
        self.shell.unseen = false;
        // Made again as it was: minimized, or behind another app, it isn't
        // what the person looks at.
        let back = self.shell.back.take().unwrap_or(Back {
            minimized: false,
            focused: true,
        });
        self.focus_changed(back.focused && !back.minimized);
        // Made see-through for Black Glass: its grounds glass from now.
        crate::look_extras::reshow_glass(self);
        crate::look_extras::glass_log(self);
        let tell = self.shell.tell.clone();
        // A window made again starts out in captures: Blackout Stream, still
        // on, leaves it out again.
        let hidden = self.capture_hidden();
        let decorate = window::run(id, move |window| {
            if hidden {
                desktop::desktop().hide_from_capture(window, true);
            }
            if let Some(tell) = tell {
                desktop::desktop().decorate(window, tell);
            }
        })
        .discard();
        let token = self.shell.token.take();
        let mut tasks = vec![
            decorate,
            if back.minimized {
                Task::none()
            } else {
                self.activate(id, token)
            },
            self.open_pending_link(),
            crate::window_bar::read_window_state(self),
            // Rounded as Appearance says; unset, left as the desktop draws it.
            if self.layout.prefs.window_corners.is_some() {
                crate::window_bar::round_window(self)
            } else {
                Task::none()
            },
            Self::read_scale(id),
            crate::look_extras::material_task(self),
            Self::read_monitor_scale(id),
        ];
        let maximize = self.shell.maximized.then(|| window::maximize(id, true));
        let placed = if self.made_hidden() {
            // Put where the last one was, or fitted where it was made,
            // maximized on the monitor that's on, and only then shown.
            let kept = self.shell.position;
            window::run(id, move |window| match kept {
                Some(at) => desktop::desktop().put_window(window, at),
                None => desktop::desktop().fit_window(window),
            })
            .discard()
            .chain(maximize.unwrap_or_else(Task::none))
            .chain(window::set_mode(id, window::Mode::Windowed))
            .chain(Self::read_place(id))
        } else {
            Task::batch([maximize.unwrap_or_else(Task::none), Self::read_place(id)])
        };
        // Last, as maximizing or showing it brings it back.
        tasks.push(if back.minimized {
            placed.chain(window::minimize(id, true))
        } else {
            placed
        });
        if self.lock.locked {
            tasks.push(iced::widget::operation::focus(crate::app_lock::FIELD));
        } else if crate::signin::workspace(self) && self.client.state().shows_text() {
            tasks.push(iced::widget::operation::focus(crate::composer::COMPOSER));
        }
        if self.composer.spelling.speller().is_none() {
            tasks.push(after(SPELLER_AFTER, Message::Shell(Event::Speller)));
        }
        if self.shell.tray_due {
            tasks.push(after(TRAY_AFTER, Message::Shell(Event::StartTray)));
        }
        // The call's videos show again.
        crate::call::stage::place_videos(self);
        Task::batch(tasks)
    }

    /// Brings the window forward with the token a later start or the tray
    /// click brought; without one, Wayland only marks it as asking.
    fn activate(&self, id: window::Id, token: Option<String>) -> Task<Message> {
        match token {
            Some(token) => window::run(id, move |window| {
                desktop::desktop().activate(window, &token);
            })
            .discard(),
            None if cfg!(target_os = "linux") => window::run(id, |window| {
                use window::raw_window_handle::RawDisplayHandle;
                window
                    .display_handle()
                    .is_ok_and(|display| matches!(display.as_raw(), RawDisplayHandle::Wayland(_)))
            })
            .then(move |wayland| {
                if wayland {
                    window::request_user_attention(id, Some(window::UserAttention::Informational))
                } else {
                    Task::none()
                }
            }),
            None => Task::none(),
        }
    }

    /// The window's close button: BACKCORD goes on in the tray, or without a
    /// tray to show it, or with the setting off, quits.
    pub fn close_requested(&mut self) -> Task<Message> {
        crate::chatwin::closing(self);
        // Closed as soon as it opened: it still goes to the tray.
        self.start_tray();
        let to_tray = self.layout.prefs.close_to_tray.unwrap_or(true)
            && self
                .shell
                .tray
                .as_ref()
                .is_some_and(|tray| tray.available());
        if !to_tray {
            // A time set to bring people back ends with BACKCORD.
            if crate::crowd::holds_close(self) {
                return self.sync();
            }
            tracing::info!("window closed without a tray to close to; quitting");
            return self.quit();
        }
        self.close_window()
    }

    /// Whether memory is given back now, as it's due after a window closed. Not
    /// with the main window open again: Windows would take the pages it draws
    /// with, to read each of them back at once.
    pub(crate) fn releases(&mut self) -> bool {
        if self.shell.window.is_some() {
            return false;
        }
        self.shell.release_again = !self.own_windows().is_empty();
        true
    }

    /// The last window open beside a closed main one went, and what the
    /// renderer held for it: given back too.
    fn release_after_last(&mut self) -> Task<Message> {
        if !self.shell.release_again || !self.own_windows().is_empty() {
            return Task::none();
        }
        self.shell.release_again = false;
        after(RELEASE_AFTER, Message::Shell(Event::Release))
    }

    /// Whether the next window opened makes the graphics anew: none is open,
    /// the overlay's neither, nor is a lost card waited for, which readies
    /// them itself.
    pub(crate) fn waits_for_window(&self) -> bool {
        self.own_windows().is_empty() && self.overlay.id.is_none() && self.shell.lost.is_none()
    }

    /// The window may be asked for next, by a click on the tray's icon: the
    /// graphics card's device and pipelines are made ready on a thread, as at
    /// a start, so it shows sooner. Not asked for within [`AHEAD_FOR`], they're
    /// let go of.
    fn make_ready(&mut self) -> Task<Message> {
        if !self.waits_for_window() || !crate::renderer::gpu() {
            return Task::none();
        }
        iced_wgpu::start_ahead(|_| {});
        self.shell.ahead += 1;
        after(
            AHEAD_FOR,
            Message::Shell(Event::AheadOver(self.shell.ahead)),
        )
    }

    /// Closes the window to the tray: iced drops it, its renderer and its
    /// widgets, and the window's own pictures go with them.
    pub fn close_window(&mut self) -> Task<Message> {
        if self.shell.window.is_none() {
            return Task::none();
        }
        let shown = self.pictures_shown(false);
        self.client.app.window_went(shown);
        crate::picker::keep_emoji(self, Vec::new(), Vec::new());
        self.shell.release_again = false;
        Task::batch([
            self.drop_window(),
            after(RELEASE_AFTER, Message::Shell(Event::Release)),
        ])
    }

    /// Drops the window, keeping its size for the next.
    pub fn drop_window(&mut self) -> Task<Message> {
        self.drop_window_keeping(crate::app::Keep::default())
    }

    /// Drops the window, keeping its size and `keep` for the next.
    pub fn drop_window_keeping(&mut self, keep: crate::app::Keep) -> Task<Message> {
        let Some(id) = self.shell.window.take() else {
            return Task::none();
        };
        self.shell.back = None;
        // Maximized, the next takes the size this one would go back to.
        // Minimized, its frame is nothing: the size it had stays.
        if !self.shell.maximized && !self.shell.full_screen && !self.shell.minimized {
            self.shell.size = Some(self.shell.frame);
        }
        let forgot = self.forget_window(keep);
        tracing::info!("window closed");
        Task::batch([forgot, window::close(id)])
    }

    /// What only the window used goes with it; the core's state stays, so
    /// the next window shows it without asking again. Everything in
    /// `app::Window` is named here, so a field added there says what
    /// becomes of it. Settings close as their own button closes them,
    /// letting go of what they ran, unless `keep` keeps them; the call's
    /// popup goes with the microphone it may have open; the call's videos
    /// stop being made for tiles nobody sees.
    fn forget_window(&mut self, keep: crate::app::Keep) -> Task<Message> {
        use crate::slot::Why;
        self.focus_changed(false);
        // One made again at once keeps the recording going, as Settings.
        let voice = if keep.settings {
            Task::none()
        } else {
            crate::voice_note::out_of_sight(self)
        };
        // The panels in windows of their own close with it.
        let panels = crate::panel_windows::close_all(self);
        crate::widgets::ghost::forget();
        // Its web view is a window inside this one.
        crate::web_video::close(self);
        crate::playback::hide(self);
        // The next window's timeline starts at its end: where this one was
        // read is kept for it.
        self.timeline.left_at = crate::timeline::scroll::reading(self);
        // The call's large tile leaves full screen with the window it made
        // so: the next one opens as a window, the call in its place.
        self.call.full = false;
        self.shell.full_screen = false;
        crate::call::popups::close_popup(self);
        // Its camera filmed on with nothing on screen.
        crate::call::camera_preview::close(self);
        self.call.details.pointed = false;
        self.profiles.card = None;
        let mut cx = crate::ctx::cx!(self);
        let crate::app::Window {
            menu,
            picker,
            tag_card,
            settings,
            // Kept, so Settings open again where they were.
            settings_section: _,
            // Let go of last, once what Settings' close asked is done.
            pictures: _,
            icons: _,
            // Kept, so menus open with the same sections open.
            menu_open: _,
        } = &mut self.win;
        *menu = None;
        picker.close(&mut cx, Why::Window);
        tag_card.close(&mut cx, Why::Window);
        let settings_closed = !keep.settings && settings.close(&mut cx, Why::Window);
        // What Settings' close asked is done before the pictures go, as
        // their own button does it.
        let settled = if settings_closed {
            self.settle()
        } else {
            Task::none()
        };
        crate::call::stage::place_videos(self);
        self.win.pictures.forget();
        self.win.icons.forget();
        crate::picker::forget_made();
        Task::batch([voice, panels, settled])
    }

    /// Ends BACKCORD: the icon goes first, rather than when the desktop next
    /// looks at it.
    pub fn quit(&mut self) -> Task<Message> {
        // A graphics card lost as the computer wakes may end it before the
        // next change is seen to.
        crate::call::mute_after_sleep(self);
        self.shell.tray = None;
        self.shell.tray_due = false;
        // A ringing call's notification would stay up with nothing to answer.
        if let Some(notifier) = &self.shell.notifier {
            for room in self.shell.rung.drain(..) {
                notifier.rung(&room);
            }
            if let Some(stage) = self.shell.invited.take() {
                notifier.read(&invitation(&stage));
            }
        }
        // A volume held as it quits stays where it was heard last.
        self.win.menu = None;
        crate::call::popups::person::keep_left_volume(self);
        crate::call::popups::close_popup(self);
        crate::tunnel::give_up();
        // Plugin Playground's code, kept as its dialog closes.
        if self.fun_extras.panel == Some(crate::fun_extras::Panel::Playground) {
            crate::plugin_playground::closed(self);
        }
        // Undo Send: what it holds goes first, and has a moment to leave.
        if let Some(leaving) = crate::sendguard::quit(self) {
            return leaving;
        }
        iced::exit()
    }

    /// Makes the tray's icon, once a start.
    fn start_tray(&mut self) {
        if !std::mem::take(&mut self.shell.tray_due) {
            return;
        }
        if let Some(tell) = self.shell.tell.clone() {
            self.shell.tray = desktop::desktop().tray(tell);
            self.show_tray();
        }
    }

    /// The tray icon's unread dot, for a mention or an unread DM as Discord
    /// counts them, and Disconnect in its menu during a call.
    pub fn show_tray(&self) {
        let Some(tray) = &self.shell.tray else {
            return;
        };
        let state = self.client.state();
        let join = crate::account::joins(self);
        tray.show(desktop::TrayShown {
            // Enable Unread Message Badge off takes the tray's dot away too.
            unread: self.layout.prefs.unread_badge.unwrap_or(true)
                && self.lists_seen.totals(state).marked,
            call: state.voice.active(),
            muted: self.account.shown_muted(join),
            deafened: self.account.shown_deafened(join),
            sounds_off: self.layout.prefs.disable_all_sounds,
            updates: desktop::desktop().updates().is_some(),
            status: (state.discord_online && !state.preview && !cfg!(feature = "matrix"))
                .then_some(match state.discord_presence.as_deref() {
                    Some("idle") => desktop::TrayStatus::Idle,
                    Some("dnd") => desktop::TrayStatus::DoNotDisturb,
                    Some("invisible") => desktop::TrayStatus::Invisible,
                    _ => desktop::TrayStatus::Online,
                }),
        });
    }

    /// Whether this account shares its screen in the call it's in.
    pub(crate) fn sharing_screen(&self) -> bool {
        let voice = &self.client.state().voice;
        voice.active()
            && voice
                .participants
                .iter()
                .any(|person| person.local && person.streaming)
    }

    /// No DM While Streaming: whether `alert` is a DM's message, which waits
    /// unread, unnoticed, while this account shares its screen. Asked before
    /// App Lock hides whose it is.
    pub(crate) fn held_while_sharing(&self, alert: &Alert) -> bool {
        !alert.call
            && alert.notice.is_none()
            && alert.friend.is_none()
            && self.hides_direct()
            && self
                .client
                .state()
                .rooms
                .iter()
                .any(|room| room.id == alert.room && room.direct)
    }

    /// No DM While Streaming, while this account shares its screen.
    pub(crate) fn hides_direct(&self) -> bool {
        crate::settings::Tweak::NoDmWhileStreaming.on(&self.layout.prefs) && self.sharing_screen()
    }

    /// Whether `alert` tells of a message in the conversation in front,
    /// where it's seen as it comes: nothing sounds or shows for it.
    pub(crate) fn reads_now(&self, alert: &Alert) -> bool {
        self.shell.focused
            && !alert.call
            && alert.notice.is_none()
            && self.client.state().selected.as_ref() == Some(&alert.room)
            && !crate::call::dm::screen_over(self)
    }

    /// Whether Focus Mode, Stream Proof, Quiet Hours' Hide notifications or
    /// the game running keep `alert` quiet.
    pub(crate) fn holds_back(&self, alert: &Alert) -> bool {
        let prefs = &self.layout.prefs;
        // Stream Proof's Hold Back Notifications, as Focus Mode.
        let streaming = self.stream_proof_on()
            && prefs.stream_proof.unwrap_or(true)
            && prefs.stream_proof_quiet.unwrap_or(true);
        // Per-game settings: what the game running holds back, calls too.
        (!alert.call && (prefs.focus_mode || streaming || crate::settings::quiet_now(prefs).1))
            || crate::game_rules::holds(self, alert)
    }

    /// The number on the taskbar's icon, as Discord's unread badge counts
    /// it: each conversation's mentions, and a DM's unread messages unless
    /// it's muted; none with Enable Unread Message Badge off, nor under App
    /// Lock, where the tray's plain dot alone says that something waits.
    pub(crate) fn badge_count(&self) -> u64 {
        if self.lock.locked || !self.layout.prefs.unread_badge.unwrap_or(true) {
            return 0;
        }
        self.lists_seen.totals(self.client.state()).badge
    }

    /// Tells the desktop the taskbar's number when it changes.
    pub(crate) fn show_badge(&mut self) {
        // The taskbar's number is the main window's.
        if crate::chatwin::is_child() {
            return;
        }
        let count = self.badge_count();
        if self.shell.badge.replace(count) != Some(count) {
            desktop::desktop().taskbar_badge(count);
        }
    }

    /// After each change: the tray's icon, the taskbar's badge, the alerts
    /// the core raised, and a link waiting for Discord.
    pub fn shell_sync(&mut self) -> Task<Message> {
        self.show_tray();
        self.show_badge();
        crate::jump_list::sync(self);
        self.tell_place();
        crate::sysplus_awake::sync(self);
        crate::small_tools::voice_sync(self);
        crate::image_extras::uploads_sync(self);
        crate::inspect_tools::sync(self);
        crate::call_extras::sync(self);
        crate::sound_extras::synced(self);
        crate::data_use::follow();
        backcord_iced_kit::widgets::set_game_mode(crate::pictures::game_mode(self));
        backcord_iced_kit::widgets::set_sparing(crate::pictures::battery_mode(self));
        let mut tasks = vec![
            // Before the alerts, which the game running may hold back.
            crate::game_rules::follow(self),
            self.follow_alone(),
            crate::chatwin::sync(self),
            crate::outside_services::sync(self),
            crate::channel_extras::sync(self),
            crate::look_extras::sync(self),
            crate::fun_extras::sync(self),
        ];
        // Once the windows kept are open again.
        crate::chatwin::hear_servers(self);
        // A break or a bundle of notifications that's over, before the new.
        tasks.push(crate::alert_extras::sync(self));
        for alert in self.client.take_alerts() {
            // Alert History, Break Timer and Bundle Alerts, before App Lock
            // hides whose it is.
            let Some(alert) = crate::alert_extras::passes(self, alert, &mut tasks) else {
                continue;
            };
            // App Lock: while shut, only that something came, unless its
            // conversation's own window is in front and tells of it.
            let alert = if self.lock.locked {
                if crate::chatwin::hushes(&alert) || self.held_while_sharing(&alert) {
                    continue;
                }
                crate::app_lock::hidden(alert)
            } else {
                alert
            };
            // A friend's game tells only where Friend Gaming Activity is on.
            if alert.notice == Some(OwnNotice::Game) && !self.layout.prefs.friend_games {
                continue;
            }
            // BUZZ!: a buzz shakes the window.
            tasks.push(crate::compose_extras::buzz_alert(self, &alert));
            // Messenger Skin: a nudge shakes the window (`fun_extras.rs`).
            tasks.push(crate::fun_extras::alerted(self, &alert.room, &alert.body));
            tasks.push(self.alert(alert));
        }
        self.clear_read_notifications();
        tasks.push(self.clear_seen_notices());
        self.clear_answered_calls();
        tasks.push(self.clear_invitation());
        if let Some(bytes) = self.client.take_copied_picture() {
            desktop::desktop().copy_picture(bytes);
        }
        if let Some((link, to)) = self.client.take_renewed_link() {
            tasks.push(crate::links::apply_link(&link, to));
        }
        // An RPC program's ask: discord.com's "Open in app", or an
        // authorization to see.
        if let Some(link) = self.client.take_shown() {
            if link.is_some() {
                self.shell.pending_link = link;
            }
            tasks.push(self.open_window());
        }
        if self.shell.pending_link.is_some() && self.shell.window.is_some() {
            tasks.push(self.open_pending_link());
        }
        Task::batch(tasks)
    }

    /// Voice's "Leave when alone": as this account is left alone in a call,
    /// a warning a minute before the time and leaving at it; anyone
    /// joining, or the call ending, starts the count again.
    fn follow_alone(&mut self) -> Task<Message> {
        let minutes = self.layout.prefs.leave_alone_after;
        let voice = &self.client.state().voice;
        let alone = minutes > 0 && crate::call::voice_ready(voice) && voice.participants.len() <= 1;
        if !alone {
            self.shell.alone = None;
            return Task::none();
        }
        if self.shell.alone.is_some() {
            return Task::none();
        }
        self.shell.alone_count += 1;
        let count = self.shell.alone_count;
        self.shell.alone = Some(count);
        let total = Duration::from_secs(u64::from(minutes) * 60);
        let warning = total.saturating_sub(Duration::from_secs(60));
        Task::batch([
            after(warning, Message::Shell(Event::AloneWarning(count))),
            after(total, Message::Shell(Event::AloneLeave(count))),
        ])
    }

    /// A new message the core says to tell of: it sounds unless it's in the
    /// conversation in front (a call rings instead); while BACKCORD isn't in
    /// front, the taskbar flashes and a notification shows, as the settings
    /// allow.
    pub(crate) fn alert(&mut self, alert: Alert) -> Task<Message> {
        // Pop Out Chat: a chat window tells nothing itself, and what's read
        // in one in front isn't told here.
        if crate::chatwin::hushes(&alert) {
            return Task::none();
        }
        // Relationship Notifier's come in English, and tell of what shows
        // nowhere else but the inbox, so they notify in front too.
        // So does a friend request's.
        // An awaited event's start, too, translated whole.
        let alert = if alert.event {
            Alert {
                title: backcord_iced_kit::i18n::t(&alert.title),
                body: backcord_iced_kit::i18n::t(&alert.body),
                ..alert
            }
        } else if alert.relationship || alert.friend.is_some() {
            Alert {
                body: backcord_iced_kit::i18n::t(&alert.body),
                ..alert
            }
        } else {
            // BACKCORD's own notices, and an activity invite's words.
            Alert {
                title: if alert.notice.is_some() {
                    backcord_iced_kit::i18n::t(&alert.title)
                } else {
                    alert.title
                },
                body: if alert.english_body {
                    backcord_iced_kit::i18n::t(&alert.body)
                } else {
                    alert.body
                },
                ..alert
            }
        };
        if self.held_while_sharing(&alert) {
            return Task::none();
        }
        let focused = self.shell.focused;
        // A spot that opened up tells even in front of its channel, and so
        // do a reminder, which the conversation says nothing of, and what a
        // watching plug-in saw.
        let open = focused
            && !matches!(
                alert.notice,
                Some(OwnNotice::Spot | OwnNotice::Watched | OwnNotice::Status)
            )
            && alert.notice != Some(OwnNotice::Reminder)
            && self.client.state().selected.as_ref() == Some(&alert.room);
        // Under Settings or another screen of its own, nobody sees it.
        let reading = open && !crate::call::dm::screen_over(self);
        // Auto Jump to Message: what's told of opens, unless it's open.
        crate::server_plugins::auto_jump(self, &alert, open);
        // Focus Mode holds back what Do Not Disturb does, but a call rings.
        // Quiet Hours hold back a message's sound, and with Hide
        // notifications too, the notification.
        let hushed = !alert.call && crate::settings::quiet_now(&self.layout.prefs).0;
        let quiet = self.holds_back(&alert);
        // Questify's: the sound chosen for it, and a notification if chosen.
        let quest = crate::questify::told(alert.notice);
        let sound_only =
            quest.is_some_and(|kind| !crate::questify::notifies(&self.layout.prefs, kind));
        // Messages show on the game overlay too, translated and held back
        // as the desktop's are (Focus Mode, Stream Proof, Quiet Hours); calls
        // ring in the window.
        let overlaid = if !alert.call
            && !alert.relationship
            && alert.friend.is_none()
            && !self.lock.locked
            && !quiet
            && !reading
            && !sound_only
        {
            crate::overlay::noted(self, &alert.title, &alert.body)
        } else {
            Task::none()
        };
        if let Some(kind) = quest {
            if !quiet {
                crate::questify::play(self, kind);
            }
            if sound_only {
                return Task::none();
            }
        }
        // Status Alerts' sound only where its settings leave it on.
        let sounds = alert.notice != Some(OwnNotice::Status)
            || self.layout.prefs.status_alerts_sound.unwrap_or(true);
        if !alert.call && !reading && !quiet && !hushed && quest.is_none() && sounds {
            let sound = if alert.mention {
                Sound::Mention
            } else {
                Sound::Message
            };
            // Place Sounds: a word's of the message, else the person's, the
            // channel's or the server's own.
            let own = alert.notice.is_none()
                && (crate::sound_extras::play_word(self, &alert, sound)
                    || crate::sound_extras::play_for(self, &alert.room, sound));
            if !own {
                crate::call::play(self, sound);
            }
        }
        let alert = if alert.notice == Some(OwnNotice::Invited)
            && !reading
            && alert.room != crate::app_lock::ROOM
        {
            let room = invitation(&alert.room);
            self.shell.invited = Some(alert.room);
            Alert { room, ..alert }
        } else {
            alert
        };
        let prefs = &self.layout.prefs;
        let mut task = Task::none();
        if focused
            && !reading
            && !quiet
            && !alert.call
            && !alert.relationship
            && !alert.event
            && prefs.in_app_notifications.unwrap_or(true)
            && self.shell.window.is_some()
        {
            task = self.shell.notices.show(&alert);
            // The desktop's own the reader says itself.
            let desktop = desktop::desktop();
            if desktop.reader_listens() {
                desktop.tell_reader(&crate::notices::spoken(&alert), false);
            }
        }
        // Read notifications aloud: as a message's sound plays, by Voice
        // Narrator's voice, quieter in a call.
        let now = std::time::Instant::now();
        if self.layout.prefs.speak_notifications
            && !alert.call
            && !reading
            && !quiet
            && !hushed
            && !self.layout.prefs.disable_all_sounds
            && !self.lock.locked
            && self
                .shell
                .spoke
                .is_none_or(|last| now.duration_since(last) >= crate::notices::SPEAKS_AGAIN)
        {
            self.shell.spoke = Some(now);
            backcord_core::narrator::say(
                crate::notices::spoken(&alert),
                self.client.state().voice.active(),
            );
        }
        let prefs = &self.layout.prefs;
        let wanted = prefs.taskbar_flashing.unwrap_or(true);
        if flashes(focused, alert.call, quiet, wanted)
            && let Some(id) = self.shell.window
        {
            task = window::request_user_attention(id, Some(window::UserAttention::Informational));
        }
        // XSOverlay: shown in VR too, as it would be on the desktop.
        if !quiet && !reading && crate::settings::Tweak::XsOverlay.on(prefs) {
            crate::xs_overlay::send(&alert.title, &alert.body);
        }
        // One that failed to send tells unless its conversation is in front.
        let unsent = alert.notice == Some(OwnNotice::Unsent) && !reading;
        if prefs.notifications.unwrap_or(true)
            && !quiet
            && (!focused || alert.relationship || alert.event || unsent)
            && let Some(notifier) = &self.shell.notifier
        {
            // A message's go once its conversation is read.
            if !alert.call
                && alert.notice.is_none()
                && alert.friend.is_none()
                && !alert.event
                && !alert.room.is_empty()
                && !self
                    .shell
                    .notified
                    .iter()
                    .any(|(room, _)| *room == alert.room)
            {
                if self.shell.notified.len() == NOTIFIED {
                    self.shell.notified.remove(0);
                }
                self.shell.notified.push((alert.room.clone(), false));
            }
            if alert.call && alert.room != crate::app_lock::ROOM {
                self.shell.rung.push(alert.room.clone());
            }
            // Four and six seconds are Windows' own time for one.
            notifier.show(alert, true, crate::access::notice_choice(prefs) > 1);
        }
        Task::batch([overlaid, task])
    }

    /// Takes the notifications of conversations read since from the
    /// notification center: those seen unread, now read here or elsewhere,
    /// or in front.
    fn clear_read_notifications(&mut self) {
        if self.shell.notified.is_empty() {
            return;
        }
        let state = self.client.state();
        let front = (self.shell.focused && !crate::call::dm::screen_over(self))
            .then_some(state.selected.as_deref())
            .flatten();
        let notifier = self.shell.notifier.as_deref();
        self.shell.notified.retain_mut(|(room, seen)| {
            let unread = state
                .rooms
                .iter()
                .find(|known| known.id == *room)
                .is_some_and(|known| known.unread > 0 || known.mentions > 0);
            *seen |= unread;
            let read = Some(room.as_str()) == front || *seen && !unread;
            if read && let Some(notifier) = notifier {
                notifier.read(room);
            }
            !read
        });
    }

    /// Lets go of the in-app card of the conversation in front, however it
    /// was opened: it has been read.
    fn clear_seen_notices(&mut self) -> Task<Message> {
        if !self.shell.focused || crate::call::dm::screen_over(self) {
            return Task::none();
        }
        let Some(front) = self.client.state().selected.as_deref() else {
            return Task::none();
        };
        self.shell.notices.seen(front)
    }

    /// Takes away the notifications of calls that stopped ringing here:
    /// answered, declined, or given up.
    fn clear_answered_calls(&mut self) {
        if self.shell.rung.is_empty() {
            return;
        }
        let state = self.client.state();
        let notifier = self.shell.notifier.as_deref();
        self.shell.rung.retain(|room| {
            let rings = crate::call::ringing(state).any(|ringing| ringing.id == *room);
            if !rings && let Some(notifier) = notifier {
                notifier.rung(room);
            }
            rings
        });
    }

    /// Takes away the notification of an invitation to speak that was
    /// answered or taken back, or whose stage is in front.
    fn clear_invitation(&mut self) -> Task<Message> {
        let Some(stage) = &self.shell.invited else {
            return Task::none();
        };
        let front = self.shell.focused
            && self.client.state().selected.as_ref() == Some(stage)
            && !crate::call::dm::screen_over(self);
        if !front && self.client.app.speak_invitation() == Some(stage.as_str()) {
            return Task::none();
        }
        let room = invitation(stage);
        self.shell.invited = None;
        if let Some(notifier) = &self.shell.notifier {
            notifier.read(&room);
        }
        self.shell.notices.gone(&room)
    }

    /// Opens a Discord link a start handed over, once Discord is online and
    /// nothing is open over the window that would hide where it goes.
    fn open_pending_link(&mut self) -> Task<Message> {
        // Under App Lock it waits.
        if self.lock.locked {
            return Task::none();
        }
        // A link from one of Discord's emails, such as a password reset's,
        // opens on the sign-in's recovery screens; with an account linked,
        // on Discord's page in the browser.
        if self.shell.window.is_some()
            && let Some(link) = self
                .shell
                .pending_link
                .take_if(|link| backcord_core::discord::discord_email_link(link))
        {
            if self.client.state().discord_linked {
                crate::browser::open(&link);
                return Task::none();
            }
            return Task::done(Message::SignIn(crate::signin::Event::EmailLink(link)));
        }
        let state = self.client.state();
        if !state.discord_online || state.dialog_open() || self.shell.window.is_none() {
            return Task::none();
        }
        let Some(link) = self.shell.pending_link.take() else {
            return Task::none();
        };
        let middle = iced::Point::new(self.window.width / 2.0, self.window.height / 3.0);
        crate::links::follow_link(self, &link, middle)
    }

    /// Files dragged over the window, as the desktop follows them where
    /// winit doesn't (Wayland).
    fn dragged(&mut self, drag: desktop::Drag) -> Task<Message> {
        use crate::uploads::Event;
        match drag {
            desktop::Drag::Entered => crate::uploads::update(self, Event::Hovered),
            desktop::Drag::Moved(x, y) => {
                let zoom = self.shell.zoom;
                crate::uploads::update(
                    self,
                    Event::Moved(iced::Point::new(
                        (x / f64::from(zoom)) as f32,
                        (y / f64::from(zoom)) as f32,
                    )),
                )
            }
            desktop::Drag::Left => crate::uploads::update(self, Event::Left),
            desktop::Drag::Dropped(files) => {
                let tasks: Vec<_> = files
                    .into_iter()
                    .map(|file| crate::uploads::update(self, Event::Dropped(file)))
                    .collect();
                Task::batch(tasks)
            }
        }
    }

    /// Each window's view: BACKCORD's, and a video popped out of the call.
    pub fn view_of(&self, id: window::Id) -> iced::Element<'_, Message> {
        // App Lock: the main window has the lock, the others nothing.
        if self.lock.locked && self.shell.window != Some(id) {
            return iced::widget::Space::new().into();
        }
        if crate::call::popout::is_popout(self, id) {
            return crate::video_windows::told(crate::call::popout::popout_view(self, id));
        }
        if crate::overlay::is_overlay(self, id) {
            return crate::overlay::view(self);
        }
        if crate::pip::is_pip(self, id) {
            return crate::video_windows::told(crate::pip::view(self));
        }
        if crate::panel_windows::is_panel(self, id) {
            return crate::video_windows::told(crate::panel_windows::view(self, id));
        }
        if self.shell.window == Some(id) {
            let start = std::time::Instant::now();
            let view = self.view();
            crate::perf::viewed(start.elapsed());
            crate::perf::timed(view)
        } else {
            iced::widget::Space::new().into()
        }
    }

    /// The window's title, counting the mentions waiting, as a browser
    /// tab's does; every message in a DM counts as one.
    pub fn title(&self, id: window::Id) -> String {
        // App Lock: no conversation's name, nor how many wait.
        if self.lock.locked {
            return backcord_iced_kit::i18n::tr("BACKCORD").to_owned();
        }
        if crate::call::popout::is_popout(self, id) {
            return crate::call::popout::title(self, id);
        }
        if crate::overlay::is_overlay(self, id) {
            return backcord_iced_kit::i18n::tr("BACKCORD Overlay").to_owned();
        }
        if crate::pip::is_pip(self, id) {
            return crate::pip::title();
        }
        if let Some(title) = crate::panel_windows::title(self, id) {
            return title;
        }
        if let Some(title) = crate::chatwin::title(self) {
            return title;
        }
        let waiting = self.lists_seen.totals(self.client.state()).mentions;
        // Window Title: the person's own words in place of the name.
        let name = backcord_core::tweaks::Tweak::WindowTitle
            .text_if_on()
            .map(|title| title.trim().to_owned());
        let name = name.as_deref().unwrap_or("BACKCORD");
        let title = match waiting {
            0 if name == "BACKCORD" => backcord_iced_kit::i18n::tr("BACKCORD").to_owned(),
            0 => name.to_owned(),
            1..=99 => format!("({waiting}) {name}"),
            _ => format!("(99+) {name}"),
        };
        // Upload Details: the share sent of the files going leads it.
        crate::image_extras::titled(self, title)
    }

    /// The zoom, which iced multiplies the window's own scale by, and the
    /// monitor's scale over the window's where they differ.
    pub fn scale_factor(&self, _: window::Id) -> f32 {
        // iced hands a touchpad's moves on in the window's pixels; asked
        // for as each view is laid out, so this follows both scales.
        crate::widgets::set_pixel_scale(self.device_scale());
        if !cfg!(test) {
            backcord_core::chat::set_preview_scale(self.device_scale());
        }
        self.window_factor()
    }

    /// What iced multiplies the window's own scale by: the zoom, and the
    /// monitor's scale over the window's.
    pub fn window_factor(&self) -> f32 {
        let window = self.shell.display_scale.unwrap_or(1.0);
        self.shell.zoom * self.base_scale() / window
    }

    /// Ctrl with + or - steps the zoom, Ctrl+0 returns to 100% (the core's
    /// `zoom.rs`).
    pub fn zoom_key(
        &mut self,
        key: &keyboard::Key,
        physical: key::Physical,
    ) -> Option<Task<Message>> {
        let text = match key {
            keyboard::Key::Character(text) => Some(text.as_str()),
            _ => None,
        };
        let place = match physical {
            key::Physical::Code(key::Code::NumpadAdd) => zoom::KeyPlace::NumpadAdd,
            key::Physical::Code(key::Code::NumpadSubtract) => zoom::KeyPlace::NumpadSubtract,
            key::Physical::Code(key::Code::Digit0 | key::Code::Numpad0) => zoom::KeyPlace::Zero,
            _ => zoom::KeyPlace::Other,
        };
        let step = zoom::key_step(text, place)?;
        Some(self.zoom_step(step))
    }

    /// Zooms a step, no further in than the window's room allows, keeps the
    /// level, and shows it a moment: also a level the step couldn't change,
    /// which says where the zoom stands.
    pub fn zoom_step(&mut self, step: zoom::Step) -> Task<Message> {
        let level = self.shell.zoom;
        let next = zoom::stepped(level, step, self.zoom_most());
        let mut refitted = Task::none();
        if (next - level).abs() >= f32::EPSILON {
            self.shell.zoom = next;
            // The layout gets fewer logical pixels to fill, in the same
            // frame as the new scale: what's laid out by the window's room
            // follows now, not a frame later.
            self.shell.frame = self.shell.frame * (level / next);
            refitted = self.refit();
            crate::call::stage::place_videos(self);
            if !crate::reading::zoomed(self, next) {
                crate::layout::store(self.client.root(), "zoom", next);
                // Chosen by hand: the system's text size no longer decides
                // it.
                self.layout.zoom = Some(next);
                crate::view_extras::zoomed(self, next);
            }
        }
        Task::batch([refitted, self.note_zoom()])
    }

    /// Shows the zoom's level a moment.
    fn note_zoom(&mut self) -> Task<Message> {
        let count = self.shell.zoom_note.map_or(0, |count| count + 1);
        self.shell.zoom_note = Some(count);
        after(ZOOM_NOTE, Message::Shell(Event::ZoomNoted(count)))
    }

    /// Lets go of the level chosen by hand: the zoom is what the system's
    /// text size asks for, now and as it changes.
    fn zoom_automatic(&mut self) -> Task<Message> {
        crate::layout::forget(self.client.root(), "zoom");
        self.layout.zoom = None;
        let zoomed = crate::reading::zoom_to(self, crate::access::system_zoom());
        let level = crate::reading::usual_zoom(self);
        crate::view_extras::zoomed(self, level);
        Task::batch([zoomed, self.note_zoom()])
    }

    /// Shows a notification as a message's would, whatever the settings
    /// here say, and has Settings say how it went.
    fn test_notification(&mut self) {
        use crate::settings::NoticeTest;
        let went = match &self.shell.notifier {
            None => NoticeTest::Missing,
            Some(notifier) => {
                notifier.show(
                    backcord_core::chat::Alert {
                        room: String::new(),
                        title: "BACKCORD".into(),
                        body: backcord_iced_kit::i18n::tr("Notifications from BACKCORD show here.")
                            .into(),
                        picture: None,
                        call: false,
                        mention: false,
                        relationship: false,
                        friend: None,
                        event: false,
                        notice: None,
                        english_body: false,
                    },
                    true,
                    crate::access::notice_choice(&self.layout.prefs) > 1,
                );
                if desktop::desktop().notifications_off() {
                    NoticeTest::Off
                } else {
                    NoticeTest::Sent
                }
            }
        };
        if let Some(settings) = self.win.settings.get_mut() {
            settings.notice_test = Some(went);
        }
    }

    /// Zooms to `level`, as far as the window's room allows, without
    /// keeping it: Zoom per Account's, for the account switched to.
    pub(crate) fn zoom_to(&mut self, wanted: f32) -> Task<Message> {
        let level = self.shell.zoom;
        let next = self.zoom_room(wanted);
        if (next - level).abs() < f32::EPSILON {
            return Task::none();
        }
        self.set_zoom(next);
        let refitted = self.refit();
        crate::call::stage::place_videos(self);
        refitted
    }

    /// The window's room changed, by a resize or a zoom: the room under the
    /// title bar, and the Activity panel of the Friends screen, which is
    /// made only while it has room, follow; its pictures are asked for.
    fn refit(&mut self) -> Task<Message> {
        let fitted = crate::active_now::active_now_fits(self.ctx());
        crate::window_bar::fit_window(self);
        let file = crate::file_view::refit(self);
        if crate::active_now::active_now_fits(self.ctx()) == fitted {
            return file;
        }
        crate::active_now::active_now_sync(self);
        Task::batch([file, self.ask()])
    }

    /// The first window's size is known: a level kept from a larger
    /// screen comes down to what its room allows. Not kept: the next start
    /// on the larger screen zooms as before.
    pub fn fit_zoom(&mut self) {
        if std::mem::replace(&mut self.shell.zoom_fitted, true) {
            return;
        }
        let level = self.shell.zoom;
        let fitted = self.zoom_room(level);
        if fitted < level {
            tracing::info!(level, fitted, "the saved zoom doesn't fit the window");
            self.shell.fitted_from = Some((self.shell.frame, level));
            self.set_zoom(fitted);
            crate::window_bar::fit_window(self);
        }
    }

    /// `wanted` as far as the window's room allows, and no less than the
    /// smallest level.
    fn zoom_room(&self, wanted: f32) -> f32 {
        wanted.min(self.zoom_most()).max(zoom::LEVELS[0])
    }

    /// The furthest the window's room lets it zoom in. A chat window shows a
    /// conversation alone and may be smaller: held to the main window's
    /// room, it opened zoomed out, and smaller each time.
    fn zoom_most(&self) -> f32 {
        // The window's size before any zoom, in the display's own pixels.
        let size = self.shell.frame * self.shell.zoom;
        if crate::chatwin::is_child() {
            let least = crate::chatwin::LEAST;
            return (size.width / least.width).min(size.height / least.height);
        }
        zoom::most(size.width as u32, size.height as u32, 1.0)
    }

    /// Zooms to `next`, the frame in the new level's units.
    fn set_zoom(&mut self, next: f32) {
        let level = std::mem::replace(&mut self.shell.zoom, next);
        self.shell.frame = self.shell.frame * (level / next);
    }

    /// What the window's frame says: its close button, its focus, gone.
    pub fn shell_subscription() -> Subscription<Message> {
        iced::event::listen_with(|event, _, id| match event {
            iced::Event::Window(window::Event::CloseRequested) => {
                Some(Message::Shell(Event::CloseRequested(id)))
            }
            iced::Event::Window(window::Event::Focused) => {
                Some(Message::Shell(Event::Focused(id, true)))
            }
            iced::Event::Window(window::Event::Unfocused) => {
                Some(Message::Shell(Event::Focused(id, false)))
            }
            iced::Event::Window(window::Event::Closed) => Some(Message::Shell(Event::Closed(id))),
            iced::Event::Window(window::Event::Rescaled(scale)) => {
                Some(Message::Shell(Event::Scaled(id, scale)))
            }
            // A window held to one display's density, as by Windows'
            // HIGHDPIAWARE setting, is told no change of scale on the others,
            // so a move or a resize may already mean another monitor.
            iced::Event::Window(window::Event::Moved(_) | window::Event::Resized(_))
                if cfg!(windows) =>
            {
                Some(Message::Shell(Event::Placed(id)))
            }
            _ => None,
        })
    }
}
