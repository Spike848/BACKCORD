//! Go Live's window, as Discord's: tabs for the applications' windows,
//! the screens and the devices, each a card with its picture; under them
//! the stream's mode, a gear for its resolution and frame rate, and Go Live
//! (or, while live, Switch). And the menu the share button opens while
//! live ([`live_menu`]): another window, the stream's quality, stopping.

use crate::widgets::scroll_view;
use std::sync::Arc;

use backcord_core::{
    stream_worker::{Rehearsal, Source},
    voice::{Command, Resolution, StreamQuality},
};
use iced::{
    Alignment, Border, Element, Length, Padding, Task,
    advanced::image::Handle,
    widget::{Space, button, column, container, operation, row, stack, text},
};

use crate::call::{Event, Popup};
use crate::{
    app::{App, Message, NOBODY},
    controls::{self, Check, heading, menu_panel},
    fonts::{BOLD, SEMIBOLD},
    pictures::Icon,
    widgets::press::{Role, press},
};
use backcord_iced_kit::i18n::tr;

/// A screen's or window's picture in the share window, in pixels.
pub(super) const GLANCE: (u32, u32) = (480, 270);
/// The gear's menu's width, and the live menu's.
const GEAR_WIDTH: f32 = 290.0;
pub(super) const LIVE_WIDTH: f32 = 270.0;

/// The share window's tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShareTab {
    Applications,
    Screens,
    Devices,
}

/// The stream's mode, as Discord's gear names them: two kept qualities,
/// and the person's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamMode {
    Gaming,
    Screenshare,
    Custom,
}

impl StreamMode {
    fn of(quality: StreamQuality) -> Self {
        match (quality.resolution, quality.fps) {
            (Resolution::P1080, 60) => Self::Gaming,
            (Resolution::Source, 15) => Self::Screenshare,
            _ => Self::Custom,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Gaming => tr("Game"),
            Self::Screenshare => tr("Screenshare"),
            Self::Custom => tr("Custom"),
        }
    }
}

/// What's shown, for a click to choose the whole quality of: the size, the
/// frame rate and the encoder's effort. The bitrate's cap stays the one
/// the size has, or Stream Bitrate's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Game,
    Film,
    Text,
}

impl Preset {
    const ALL: [Self; 3] = [Self::Game, Self::Film, Self::Text];

    /// Its resolution, frames a second, and whether it's "Higher quality",
    /// which a game doesn't spare the processor for.
    fn choices(self) -> (Resolution, u32, bool) {
        match self {
            Self::Game => (Resolution::P1080, 60, false),
            Self::Film => (Resolution::P1080, 30, true),
            Self::Text => (Resolution::Source, 15, true),
        }
    }

    /// `quality` as this has it; whether the pointer shows stays.
    pub fn over(self, quality: StreamQuality) -> StreamQuality {
        let (resolution, fps, high_quality) = self.choices();
        StreamQuality {
            resolution,
            fps,
            high_quality,
            ..quality
        }
    }

    /// The preset `quality` is, whether chosen here or in the gear.
    fn of(quality: StreamQuality) -> Option<Self> {
        let now = (quality.resolution, quality.fps, quality.high_quality);
        Self::ALL.into_iter().find(|preset| preset.choices() == now)
    }

    fn name(self) -> &'static str {
        match self {
            Self::Game => tr("Game"),
            Self::Film => tr("Film"),
            Self::Text => tr("Text"),
        }
    }

    fn tip(self) -> &'static str {
        match self {
            Self::Game => tr("1080p, 60 fps, light on the computer"),
            Self::Film => tr("1080p, 30 fps, sharper picture"),
            Self::Text => tr("The screen's own size, 15 fps, sharper picture"),
        }
    }
}

/// The encoder tried before going live, at the quality and with the source
/// chosen: choosing others lets go of it.
#[derive(Default)]
pub enum Trial {
    #[default]
    Untried,
    /// Under way; it stops as this goes.
    Running {
        /// Held, never read: it calls the trial off when dropped.
        _calls_off: iced::task::Handle,
    },
    /// How fast it went, or why it couldn't.
    Tried(Result<Rehearsal, String>),
}

/// What a trial was of: the window's listing, the source picked and the
/// quality.
pub type TrialOf = (u64, usize, StreamQuality);

use super::quality::resolution_name;

/// The share window's sources and choices.
pub struct Share {
    /// The screens and the windows with their pictures once taken, the
    /// cameras; then every source in the window's order (screens, windows,
    /// the system's dialog, cameras).
    pub screens: Vec<(String, Option<Handle>)>,
    pub windows: Vec<(String, Option<Handle>)>,
    pub cameras: Vec<String>,
    pub sources: Vec<Source>,
    /// The system's dialog picks a screen or window.
    pub dialog: bool,
    pub pick: usize,
    pub quality: StreamQuality,
    /// It switches what's shared, at the stream's quality.
    pub switching: bool,
    pub tab: ShareTab,
    /// The gear's menu is open.
    pub gear: bool,
    /// "Notify my friends in the server", ticked.
    pub notify: bool,
    /// The call is a server's, where Discord tells friends of a stream.
    pub in_server: bool,
    /// Taking the shown tab's pictures, which stops as this goes.
    pub glancing: Option<iced::task::Handle>,
    /// "Try the encoder", as far as it is.
    pub trial: Trial,
}

impl Share {
    /// Switching where the system's dialog is the only choice, as no
    /// screen, window or camera is listed: the dialog opens with no menu.
    pub fn dialog_alone(&self) -> bool {
        self.switching
            && self.dialog
            && self.screens.is_empty()
            && self.windows.is_empty()
            && self.cameras.is_empty()
    }

    /// Where `tab`'s choices are among the sources.
    fn range(&self, tab: ShareTab) -> std::ops::Range<usize> {
        let screens = self.screens.len();
        let windows = screens + self.windows.len();
        match tab {
            ShareTab::Screens => 0..screens,
            ShareTab::Applications => screens..windows,
            ShareTab::Devices => windows..self.sources.len(),
        }
    }
}

/// What's listed to share, as it comes from the thread that lists it.
pub struct Listing(pub Vec<backcord_core::stream_worker::Shareable>);

impl std::fmt::Debug for Listing {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{} shareable", self.0.len())
    }
}

/// What's done in the share window.
#[derive(Clone, Debug)]
pub enum ShareEvent {
    /// The sources listed, by the listing's count.
    Listed(u64, Arc<Listing>),
    /// A screen's or window's picture, by its id and whether it's a
    /// window.
    Picture(u64, bool, Handle),
    Pick(usize),
    Tab(ShareTab),
    Gear(bool),
    Mode(StreamMode),
    Resolution(Resolution),
    Fps(u32),
    HighQuality,
    /// A preset's whole quality.
    Preset(Preset),
    /// "Try the encoder", and what came of it.
    Rehearse,
    Rehearsed(TrialOf, Result<Rehearsal, String>),
    /// Show the cursor in what's shared, or not.
    Cursor,
    /// "Hide stream preview", ticked or not: the account's setting.
    HidePreview,
    /// "Notify my friends in the server", ticked or not.
    Notify,
    Go,
    /// Devices' "A video file": the system's dialog for one.
    File,
    /// The video file chosen, to share, by the listing's count of the window
    /// it was chosen in; nothing when cancelled.
    FileChosen(u64, Option<std::path::PathBuf>),
    /// Devices' "Whiteboard", to draw on.
    Board,
    /// The stream's title and note.
    Words(crate::call::stream_words::Event),
}

/// Lists what can be shared beside the window, as listing starts a
/// capturer for screens and one for windows and looks at each camera; the
/// menu opens when it's done.
pub(super) fn list_sources(count: u64) -> Task<Message> {
    Task::done(()).then(move |()| {
        let (sender, receiver) = iced::futures::channel::oneshot::channel();
        backcord_core::backcord_discord::threads::on_its_own("backcord-share-list", move || {
            sender.send(backcord_core::stream_worker::shareable()).ok();
        });
        Task::perform(receiver, move |listed| {
            Message::Call(Event::Share(ShareEvent::Listed(
                count,
                Arc::new(Listing(listed.unwrap_or_default())),
            )))
        })
    })
}

/// How often the thread that hands the worker's pictures over looks for one,
/// and whether the window still wants them.
const GLANCE_LOOK: std::time::Duration = std::time::Duration::from_millis(100);

/// The shown tab's pictures, live while it shows, in place of another's.
fn glance_tab(share: &mut Share) -> Task<Message> {
    let (mut screens, mut windows) = (vec![], vec![]);
    for source in &share.sources[share.range(share.tab)] {
        match source {
            Source::Display(id) => screens.push(*id),
            Source::Window(id) => windows.push(*id),
            _ => {}
        }
    }
    let (task, handle) = glance(screens, windows).abortable();
    share.glancing = Some(handle.abort_on_drop());
    task
}

/// Pictures of the screens and windows to share as they change, from a
/// worker, so capturing them takes memory only while they show: it ends
/// once the task is let go of.
fn glance(ids: Vec<u64>, windows: Vec<u64>) -> Task<Message> {
    if ids.is_empty() && windows.is_empty() {
        return Task::none();
    }
    // The worker starts as the task runs, not as it's made.
    Task::done((ids, windows)).then(|(ids, windows)| {
        let (sender, receiver) = iced::futures::channel::mpsc::unbounded();
        backcord_core::backcord_discord::threads::on_its_own("backcord-share-look", move || {
            use backcord_core::stream_worker::{Report, Worker};
            use tokio::sync::mpsc::error::TryRecvError;
            let (_worker, mut reports) = match Worker::glance(ids, windows, GLANCE.0, GLANCE.1) {
                Ok(started) => started,
                Err(error) => {
                    tracing::warn!("no pictures of the screens to share: {error:#}");
                    return;
                }
            };
            while !sender.is_closed() {
                let report = match reports.try_recv() {
                    Ok(report) => report,
                    Err(TryRecvError::Empty) => {
                        std::thread::sleep(GLANCE_LOOK);
                        continue;
                    }
                    Err(TryRecvError::Disconnected) => break,
                };
                match report {
                    Report::Screen {
                        id,
                        window,
                        width,
                        height,
                        rgba,
                    } => {
                        let handle = crate::paint::straight_handle(width, height, rgba);
                        if sender.unbounded_send((id, window, handle)).is_err() {
                            break;
                        }
                    }
                    Report::Ended { error } => {
                        if let Some(error) = error {
                            tracing::warn!("no pictures of the screens to share: {error}");
                        }
                        break;
                    }
                    _ => {}
                }
            }
        });
        Task::run(receiver, |(id, window, handle)| {
            Message::Call(Event::Share(ShareEvent::Picture(id, window, handle)))
        })
    })
}

/// Tries the encoder as if going live with `source` at the quality in
/// `of`, in a worker that ends once the task is let go of.
fn rehearse(of: TrialOf, source: Source) -> Task<Message> {
    // The worker starts as the task runs, not as it's made.
    Task::done(source).then(move |source| {
        let (sender, receiver) = iced::futures::channel::mpsc::unbounded();
        backcord_core::backcord_discord::threads::on_its_own("backcord-share-try", move || {
            if let Some(told) = rehearsed(source, of.2, &|| sender.is_closed()) {
                sender.unbounded_send(told).ok();
            }
        });
        Task::run(receiver, move |told| {
            share_message(ShareEvent::Rehearsed(of, told))
        })
    })
}

/// What the worker trying the encoder says; none once the window is `gone`.
fn rehearsed(
    source: Source,
    quality: StreamQuality,
    gone: &dyn Fn() -> bool,
) -> Option<Result<Rehearsal, String>> {
    use backcord_core::stream_worker::{Report, Worker};
    use tokio::sync::mpsc::error::TryRecvError;
    let (_worker, mut reports) = match Worker::rehearse(source, quality) {
        Ok(started) => started,
        Err(error) => return Some(Err(format!("{error:#}"))),
    };
    while !gone() {
        let ended = match reports.try_recv() {
            Ok(Report::Rehearsed(rehearsal)) => return Some(Ok(rehearsal)),
            Ok(Report::Ended { error }) => error,
            Ok(_) => continue,
            Err(TryRecvError::Empty) => {
                std::thread::sleep(GLANCE_LOOK);
                continue;
            }
            Err(TryRecvError::Disconnected) => None,
        };
        return Some(Err(
            ended.unwrap_or_else(|| "The encoder stopped unexpectedly.".to_owned())
        ));
    }
    None
}

pub(in crate::call) fn share_event(app: &mut App, event: ShareEvent) -> Task<Message> {
    // Of another quality or source, a trial says nothing any more.
    if matches!(
        event,
        ShareEvent::Pick(_)
            | ShareEvent::Tab(_)
            | ShareEvent::FileChosen(_, Some(_))
            | ShareEvent::Board
            | ShareEvent::Mode(_)
            | ShareEvent::Resolution(_)
            | ShareEvent::Fps(_)
            | ShareEvent::HighQuality
            | ShareEvent::Preset(_)
            | ShareEvent::Cursor
    ) && let Some(share) = &mut app.call.share
    {
        share.trial = Trial::Untried;
    }
    match event {
        ShareEvent::Listed(count, listing) => {
            // Only the listing the window waits for, in a call.
            if app.call.share_listing != Some(count) || !app.client.state().voice.active() {
                return Task::none();
            }
            app.call.share_listing = None;
            let (mut screens, mut windows, mut cameras) = (vec![], vec![], vec![]);
            for listed in &listing.0 {
                match listed.source {
                    Source::Display(_) => screens.push(listed),
                    Source::Camera(_) => cameras.push(listed),
                    _ => windows.push(listed),
                }
            }
            // Where the system's dialog picks a screen or window, it's a
            // device's choice, before the cameras.
            let dialog = backcord_core::stream_worker::portal_picks();
            let sources = screens
                .iter()
                .chain(&windows)
                .map(|listed| listed.source.clone())
                .chain(dialog.then_some(Source::Screen))
                .chain(cameras.iter().map(|listed| listed.source.clone()))
                .collect();
            // Per-game settings: at the running game's preset.
            let quality = crate::game_rules::offered(app);
            let state = app.client.state();
            let voice = &state.voice;
            let in_server = voice.room.as_ref().is_some_and(|room| {
                state
                    .rooms
                    .iter()
                    .any(|found| &found.id == room && !found.direct)
            });
            let mut share = Share {
                screens: screens
                    .iter()
                    .map(|listed| (listed.title.clone(), None))
                    .collect(),
                windows: windows
                    .iter()
                    .map(|listed| (listed.title.clone(), None))
                    .collect(),
                cameras: cameras.iter().map(|listed| listed.title.clone()).collect(),
                sources,
                dialog,
                pick: 0,
                quality,
                switching: voice.sharing.is_some(),
                tab: ShareTab::Applications,
                gear: false,
                notify: app.call.notify_friends,
                in_server,
                glancing: None,
                trial: Trial::Untried,
            };
            // The first tab with something in it, its first chosen.
            share.tab = [ShareTab::Applications, ShareTab::Screens, ShareTab::Devices]
                .into_iter()
                .find(|tab| !share.range(*tab).is_empty())
                .unwrap_or(ShareTab::Screens);
            share.pick = share.range(share.tab).start;
            if share.dialog_alone() {
                app.call.share = Some(share);
                return share_event(app, ShareEvent::Go);
            }
            let pictures = glance_tab(&mut share);
            app.call.share = Some(share);
            app.call.popup = Some(Popup::Share);
            return Task::batch([pictures, operation::focus(NOBODY)]);
        }
        ShareEvent::Picture(id, window, handle) => {
            if let Some(share) = &mut app.call.share {
                let source = if window {
                    Source::Window(id)
                } else {
                    Source::Display(id)
                };
                let at = share.sources.iter().position(|listed| *listed == source);
                let screens = share.screens.len();
                let picture = match at {
                    Some(at) if at < screens => share.screens.get_mut(at),
                    Some(at) => share.windows.get_mut(at - screens),
                    None => None,
                };
                if let Some((_, picture)) = picture {
                    *picture = Some(handle);
                }
            }
        }
        ShareEvent::File => {
            let count = app.call.listings;
            return Task::perform(
                async {
                    crate::file_dialog::new()
                        .set_title(tr("Share a video file"))
                        .add_filter(
                            tr("Video"),
                            &[
                                "mp4", "mkv", "webm", "mov", "avi", "m4v", "wmv", "flv", "gif",
                            ],
                        )
                        .pick_file()
                        .await
                        .map(|file| file.path().to_owned())
                },
                move |chosen| share_message(ShareEvent::FileChosen(count, chosen)),
            );
        }
        ShareEvent::FileChosen(count, Some(path)) => {
            // A share window opened since doesn't take it.
            if count == app.call.listings
                && let Some(share) = &mut app.call.share
            {
                // Listed with the devices, and picked.
                let name = path
                    .file_name()
                    .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
                share.cameras.push(name);
                share.sources.push(Source::File(path));
                share.pick = share.sources.len() - 1;
                share.tab = ShareTab::Devices;
                share.glancing = None;
            }
        }
        ShareEvent::FileChosen(_, None) => {}
        ShareEvent::Board => {
            if let Some(share) = &mut app.call.share {
                // Listed with the devices once, and picked.
                let listed = share.sources.iter().position(|at| *at == Source::Board);
                if listed.is_none() {
                    share.cameras.push(tr("Whiteboard").to_owned());
                    share.sources.push(Source::Board);
                }
                share.pick = listed.unwrap_or(share.sources.len() - 1);
                share.tab = ShareTab::Devices;
                share.glancing = None;
            }
        }
        ShareEvent::Pick(pick) => {
            if let Some(share) = &mut app.call.share {
                share.pick = pick;
            }
        }
        ShareEvent::Tab(tab) => {
            if let Some(share) = &mut app.call.share
                && share.tab != tab
            {
                share.tab = tab;
                let range = share.range(tab);
                if !range.contains(&share.pick) && !range.is_empty() {
                    share.pick = range.start;
                }
                return glance_tab(share);
            }
        }
        ShareEvent::Gear(open) => {
            if let Some(share) = &mut app.call.share {
                share.gear = open;
            }
        }
        ShareEvent::Mode(mode) => {
            if let Some(share) = &mut app.call.share {
                match mode {
                    StreamMode::Gaming => {
                        share.quality.resolution = Resolution::P1080;
                        share.quality.fps = 60;
                    }
                    StreamMode::Screenshare => {
                        share.quality.resolution = Resolution::Source;
                        share.quality.fps = 15;
                    }
                    // Its own resolution and rate, chosen below.
                    StreamMode::Custom => {}
                }
            }
        }
        ShareEvent::Resolution(resolution) => {
            if let Some(share) = &mut app.call.share {
                share.quality.resolution = resolution;
            }
        }
        ShareEvent::Fps(fps) => {
            if let Some(share) = &mut app.call.share {
                share.quality.fps = fps;
            }
        }
        ShareEvent::HighQuality => {
            if let Some(share) = &mut app.call.share {
                share.quality.high_quality = !share.quality.high_quality;
            }
        }
        ShareEvent::Preset(preset) => {
            if let Some(share) = &mut app.call.share {
                share.quality = preset.over(share.quality);
            }
        }
        ShareEvent::Rehearse => {
            let count = app.call.listings;
            if let Some(share) = &mut app.call.share
                && !matches!(share.trial, Trial::Running { .. })
            {
                let source = share.sources.get(share.pick).cloned();
                let of = (count, share.pick, share.quality);
                let (task, handle) = rehearse(of, source.unwrap_or(Source::Screen)).abortable();
                share.trial = Trial::Running {
                    _calls_off: handle.abort_on_drop(),
                };
                return task;
            }
        }
        ShareEvent::Rehearsed(of, told) => {
            let count = app.call.listings;
            if let Some(share) = &mut app.call.share
                && matches!(share.trial, Trial::Running { .. })
                && of == (count, share.pick, share.quality)
            {
                share.trial = Trial::Tried(told);
            }
        }
        ShareEvent::Cursor => {
            if let Some(share) = &mut app.call.share {
                share.quality.cursor = !share.quality.cursor;
            }
        }
        ShareEvent::HidePreview => {
            let hidden = app.client.state().stream_previews_hidden;
            app.client
                .dispatch(backcord_core::application::Action::HideStreamPreviews(
                    !hidden,
                ));
            return app.sync();
        }
        ShareEvent::Notify => {
            if let Some(share) = &mut app.call.share {
                share.notify = !share.notify;
            }
        }
        ShareEvent::Words(event) => return crate::call::stream_words::update(app, event),
        ShareEvent::Go => {
            let Some(share) = app.call.share.take() else {
                return Task::none();
            };
            let picked = share.sources.get(share.pick).cloned();
            let board = picked == Some(Source::Board);
            // The stream may have ended while the window was open: what's
            // picked goes live then, rather than nothing.
            let live = app.client.state().voice.sharing.is_some();
            let command = if share.switching && live {
                Command::SwitchLive
            } else {
                app.call.notify_friends = share.notify;
                Command::GoLive(share.quality, share.notify && share.in_server)
            };
            crate::call::popups::close_popup(app);
            // It goes once no chat shows on the screen it may share.
            let picked = picked.or_else(|| (!share.switching || !live).then_some(Source::Screen));
            let shares = app.share_hidden(command, picked);
            if board {
                crate::call::board::started(app);
                // Its keys undo there, rather than in a field.
                return Task::batch([shares, app.sync(), crate::call::board::no_field()]);
            }
            return Task::batch([shares, app.sync(), crate::composer::refocus(app)]);
        }
    }
    Task::none()
}

fn share_message(event: ShareEvent) -> Message {
    Message::Call(Event::Share(event))
}

/// The share window: its tabs, the chosen tab's cards two to a row, and
/// under them the stream's mode, the gear and Go Live; the gear's menu
/// over its corner while open.
pub(super) fn share_menu<'a>(ctx: crate::ctx::Ctx<'a>, share: &'a Share) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let window = ctx.look.window;
    let width = (window.width - 64.0).clamp(360.0, 900.0);
    let height = (window.height - 64.0).clamp(320.0, 680.0);
    // The tabs, as Discord's: a strip, the chosen one lifted.
    let (raised, sunken, accent, secondary, hover) = (
        theme.raised,
        theme.sunken,
        theme.accent,
        theme.secondary,
        theme.hover,
    );
    let tab_button = |tab: ShareTab, label: &'static str, icon: Icon| -> Element<'a, Message> {
        let chosen = share.tab == tab;
        let ink = if chosen { accent } else { secondary };
        let keys = press(
            label,
            Role::Page { selected: chosen },
            theme.text,
            Some(share_message(ShareEvent::Tab(tab))),
        );
        let face = button(
            container(
                row![
                    ctx.look.glyph(icon, 16, ink),
                    text(label).size(14).font(SEMIBOLD).color(ink)
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .center_x(Length::Fill),
        )
        .padding([8, 12])
        .width(Length::Fill)
        .on_press(share_message(ShareEvent::Tab(tab)))
        .style(move |_, status| button::Style {
            background: if chosen {
                Some(raised.into())
            } else if controls::lights(status) {
                Some(hover.into())
            } else {
                None
            },
            border: crate::style::round(8),
            ..Default::default()
        });
        keys.round(8.0, -1.0).wrap(face)
    };
    let tabs = container(
        row![
            tab_button(ShareTab::Applications, tr("Applications"), Icon::Gamepad),
            tab_button(ShareTab::Screens, tr("Entire Screen"), Icon::ScreenShare),
            tab_button(ShareTab::Devices, tr("Devices"), Icon::Video),
        ]
        .spacing(4),
    )
    .padding(4)
    .style(move |_| crate::style::rounded(sunken, 10));
    // The cards.
    let inner = width - 32.0;
    let card = ((inner - 12.0) / 2.0).floor();
    let mut cards: Vec<Element<'a, Message>> = Vec::new();
    for at in share.range(share.tab) {
        let pick = share_message(ShareEvent::Pick(at));
        let chosen = share.pick == at;
        let screens = share.screens.len();
        let windows = screens + share.windows.len();
        let shown = if at < screens {
            let (title, picture) = &share.screens[at];
            source_card(
                ctx,
                title,
                picture.as_ref(),
                Icon::ScreenShare,
                card,
                chosen,
                pick,
            )
        } else if at < windows {
            let (title, picture) = &share.windows[at - screens];
            source_card(
                ctx,
                title,
                picture.as_ref(),
                Icon::Gamepad,
                card,
                chosen,
                pick,
            )
        } else if share.dialog && at == windows {
            source_card(
                ctx,
                tr("Screen or window"),
                None,
                Icon::ScreenShare,
                card,
                chosen,
                pick,
            )
        } else {
            let camera = at - windows - usize::from(share.dialog);
            let title = share.cameras.get(camera).map_or("", String::as_str);
            let icon = if share.sources[at] == Source::Board {
                Icon::Pencil
            } else {
                Icon::Video
            };
            source_card(ctx, title, None, icon, card, chosen, pick)
        };
        cards.push(shown);
    }
    // A video file to share, with its sound alone.
    if share.tab == ShareTab::Devices {
        cards.push(source_card(
            ctx,
            tr("A video file…"),
            None,
            Icon::File,
            card,
            false,
            share_message(ShareEvent::File),
        ));
        // Listed above once it's picked.
        if !share.sources.contains(&Source::Board) {
            cards.push(source_card(
                ctx,
                tr("Whiteboard"),
                None,
                Icon::Pencil,
                card,
                false,
                share_message(ShareEvent::Board),
            ));
        }
    }
    let mut grid = column![].spacing(12);
    if cards.is_empty() {
        grid = grid.push(
            container(
                text(tr("Nothing to share here."))
                    .size(14)
                    .color(theme.muted),
            )
            .center_x(Length::Fill)
            .padding(40),
        );
    }
    let mut cards = cards.into_iter();
    while let Some(first) = cards.next() {
        grid = grid.push(match cards.next() {
            Some(second) => row![first, second].spacing(12),
            None => row![first],
        });
    }
    // The stream's title and note stand over the foot; in a window too low
    // for that they scroll with the cards.
    let low = height < 460.0;
    if low && !share.switching {
        grid = grid.push(crate::call::stream_words::fields(ctx));
    }
    let grid = scroll_view(grid.padding(Padding::ZERO.right(12))).height(Length::Fill);
    // The foot: the stream's mode and quality, the gear, Go Live.
    let mut foot = row![].spacing(12).align_y(Alignment::Center);
    if share.switching {
        foot = foot.push(Space::new().width(Length::Fill));
    } else {
        let quality = share.quality;
        foot = foot.push(
            column![
                text(match Preset::of(quality) {
                    // The other two are the modes' own.
                    Some(Preset::Film) => Preset::Film.name(),
                    _ => StreamMode::of(quality).name(),
                })
                .size(16)
                .font(BOLD)
                .color(theme.text),
                text(backcord_iced_kit::i18n::t(format!(
                    "{} \u{b7} {} fps",
                    resolution_name(quality.resolution),
                    quality.fps
                )))
                .size(14)
                .color(theme.muted),
            ]
            .spacing(2)
            .width(Length::Fill),
        );
        // The stream's sound, shared or not, beside the gear.
        let sound = !ctx.layout.voice.stream_without_sound;
        let (sound_lit, sound_hover) = (theme.raised, theme.hover);
        let keys = press(
            tr("Sound"),
            Role::Switch(sound),
            theme.text,
            Some(Message::Call(Event::StreamSound(!sound))),
        );
        foot = foot.push(
            keys.round(8.0, -1.0).wrap(
                button(
                    row![
                        ctx.look.glyph(
                            if sound { Icon::Volume } else { Icon::VolumeOff },
                            18,
                            theme.secondary,
                        ),
                        text(if sound {
                            tr("Sound on")
                        } else {
                            tr("Sound off")
                        })
                        .size(14)
                        .font(SEMIBOLD)
                        .color(theme.secondary),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center)
                    .height(Length::Fill),
                )
                .padding([0, 12])
                .height(40)
                .on_press(Message::Call(Event::StreamSound(!sound)))
                .style(move |_, status| button::Style {
                    background: Some(
                        if controls::lights(status) {
                            sound_hover
                        } else {
                            sound_lit
                        }
                        .into(),
                    ),
                    border: crate::style::round(8),
                    ..Default::default()
                }),
            ),
        );
        let gear_open = share.gear;
        let lit = if gear_open {
            theme.active
        } else {
            theme.raised
        };
        let hover = theme.hover;
        let gear = button(
            container(ctx.look.glyph(Icon::Settings, 20, theme.secondary)).center(Length::Fill),
        )
        .padding(0)
        .width(40)
        .height(40)
        .on_press(share_message(ShareEvent::Gear(!gear_open)))
        .style(move |_, status| button::Style {
            background: Some(if controls::lights(status) { hover } else { lit }.into()),
            border: crate::style::round(8),
            ..Default::default()
        });
        let gear = press(
            tr("Stream settings"),
            Role::Button,
            theme.text,
            Some(share_message(ShareEvent::Gear(!gear_open))),
        )
        .round(8.0, -1.0)
        .wrap(gear);
        foot = foot.push(
            iced::widget::tooltip(
                gear,
                controls::tip(theme, tr("Stream settings")),
                iced::widget::tooltip::Position::Top,
            )
            .gap(6),
        );
    }
    let label = if share.switching {
        tr("Switch")
    } else {
        tr("Go Live")
    };
    let can_go = share.range(share.tab).contains(&share.pick);
    foot = foot.push(
        controls::action(
            theme,
            label,
            controls::Kind::Primary,
            can_go.then(|| share_message(ShareEvent::Go)),
        )
        .icon(
            ctx.look
                .icon(Icon::ScreenShare, 18, crate::theme::rgb(theme.on_accent)),
        ),
    );
    let mut body = column![tabs, grid]
        .spacing(16)
        .padding(16)
        .width(width)
        .height(height);
    if !share.switching {
        if !low {
            body = body.push(crate::call::stream_words::fields(ctx));
        }
        body = body.push(comforts(ctx, share));
    }
    let body = body.push(foot);
    let panel = theme.panel;
    let edge = theme.line;
    let body = container(body).style(move |_| crate::style::panel(panel, edge, 12.0));
    if !share.gear || share.switching {
        return body.into();
    }
    stack![
        body,
        container(iced::widget::opaque(gear_menu(ctx, share)))
            .width(width)
            .height(height)
            .padding(Padding {
                bottom: 72.0,
                right: 16.0,
                ..Padding::ZERO
            })
            .align_x(Alignment::End)
            .align_y(Alignment::End),
    ]
    .into()
}

/// Over the foot: the presets, "Try the encoder", and what came of trying.
fn comforts<'a>(ctx: crate::ctx::Ctx<'a>, share: &Share) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let current = Preset::of(share.quality);
    let mut line = row![].spacing(8).align_y(Alignment::Center);
    for preset in Preset::ALL {
        let chosen = current == Some(preset);
        let (lit, hover) = (
            if chosen { theme.accent } else { theme.raised },
            theme.hover,
        );
        let ink = if chosen {
            theme.accent_ink()
        } else {
            theme.text
        };
        let message = share_message(ShareEvent::Preset(preset));
        let face = button(text(preset.name()).size(14).font(SEMIBOLD).color(ink))
            .padding([5, 12])
            .on_press(message.clone())
            .style(move |_, status| button::Style {
                background: Some(
                    if !chosen && controls::lights(status) {
                        hover
                    } else {
                        lit
                    }
                    .into(),
                ),
                border: crate::style::round(6),
                ..Default::default()
            });
        let keys = press(
            preset.name(),
            Role::Option { chosen },
            theme.text,
            Some(message),
        );
        line = line.push(
            iced::widget::tooltip(
                keys.round(6.0, -1.0).wrap(face),
                controls::tip(theme, preset.tip()),
                iced::widget::tooltip::Position::Top,
            )
            .gap(6),
        );
    }
    let running = matches!(share.trial, Trial::Running { .. });
    line = line.push(
        controls::action(
            theme,
            if running {
                tr("Trying the encoder…")
            } else {
                tr("Try the encoder")
            },
            controls::Kind::Ghost,
            (!running).then(|| share_message(ShareEvent::Rehearse)),
        )
        .small(),
    );
    let mut all = column![line.wrap().vertical_spacing(8)].spacing(6);
    if let Trial::Tried(told) = &share.trial {
        let ink = if matches!(told, Ok(made) if made.fps >= share.quality.fps) {
            theme.secondary
        } else {
            theme.text
        };
        all = all.push(
            text(trial_words(told, share.quality.fps))
                .size(13)
                .color(ink),
        );
        if told.is_ok() {
            all = all.push(
                text(tr(
                    "Only the encoder was tried: your upload is measured once you're live, and the quality follows it.",
                ))
                .size(12)
                .color(theme.muted),
            );
        }
    }
    all.into()
}

/// What trying the encoder for `fps` frames a second came to.
fn trial_words(told: &Result<Rehearsal, String>, fps: u32) -> String {
    let made = match told {
        Ok(made) => made,
        Err(why) => {
            return backcord_iced_kit::i18n::t(format!("The encoder couldn't be tried: {why}"));
        }
    };
    let words = [
        backcord_iced_kit::i18n::t(backcord_core::call_details::encoder(&made.engine)),
        made.fps.to_string(),
        format!("{}×{}", made.width, made.height),
        fps.to_string(),
    ];
    // Going live, the capture and whatever is shared take their part too.
    let said = if made.fps < fps {
        "With a test picture, {} made {} fps at {}: too few for {} fps. Choose a lower quality."
    } else if made.fps * 2 < fps * 3 {
        "With a test picture, {} made {} fps at {}: little room over {} fps while the computer is busy."
    } else {
        "With a test picture, {} made {} fps at {}: enough for {} fps."
    };
    backcord_iced_kit::i18n::tf(said, &words)
}

/// The gear's menu: the stream's mode, its resolution and frame rate, and
/// the encoder's effort.
fn gear_menu<'a>(ctx: crate::ctx::Ctx<'a>, share: &Share) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let quality = share.quality;
    let mut rows = column![].spacing(2);
    rows = rows.push(heading(theme, tr("STREAM MODE"), 4.0));
    let mode = StreamMode::of(quality);
    for (each, words) in [
        (StreamMode::Gaming, tr("Smoother video (1080p, 60fps)")),
        (StreamMode::Screenshare, tr("Clearer text (Source, 15fps)")),
        (StreamMode::Custom, tr("Your own resolution and frame rate")),
    ] {
        rows = rows.push(crate::call::popups::popup_row(
            ctx,
            each.name(),
            Some(words.into()),
            None,
            if mode == each {
                Check::Current
            } else {
                Check::None
            },
            Some(share_message(ShareEvent::Mode(each))),
        ));
    }
    rows = rows.push(controls::menu_separator(theme));
    rows = rows.push(super::quality::quality_picker(
        ctx,
        quality.resolution,
        quality.fps,
        |resolution| share_message(ShareEvent::Resolution(resolution)),
        |fps| share_message(ShareEvent::Fps(fps)),
    ));
    rows = rows.push(crate::call::popups::popup_row(
        ctx,
        tr("Higher quality"),
        Some(tr("Sharper, at twice the CPU").into()),
        None,
        Check::Box(quality.high_quality),
        Some(share_message(ShareEvent::HighQuality)),
    ));
    rows = rows.push(crate::call::popups::popup_row(
        ctx,
        tr("Show cursor"),
        Some(tr("Your pointer shows in the stream").into()),
        None,
        Check::Box(quality.cursor),
        Some(share_message(ShareEvent::Cursor)),
    ));
    // Discord's stream options: the account's preview setting, and
    // telling friends, which only a server's stream can.
    rows = rows.push(controls::menu_separator(theme));
    rows = rows.push(crate::call::popups::popup_row(
        ctx,
        tr("Hide stream preview"),
        None,
        None,
        Check::Box(ctx.state.stream_previews_hidden),
        Some(share_message(ShareEvent::HidePreview)),
    ));
    if share.in_server {
        rows = rows.push(crate::call::popups::popup_row(
            ctx,
            tr("Notify my friends in the server"),
            None,
            None,
            Check::Box(share.notify),
            Some(share_message(ShareEvent::Notify)),
        ));
    }
    // The frosted window under its see-through ground, as the menus'.
    backcord_iced_kit::widgets::frost::Frost::new(
        [8.0; 4],
        container(rows)
            .padding(6)
            .width(GEAR_WIDTH)
            .style(menu_panel(theme)),
    )
    .into()
}

/// A screen, window or device in the share window: its picture (or its
/// glyph till one comes, or for a device), ringed when chosen, over its
/// name.
fn source_card<'a>(
    ctx: crate::ctx::Ctx<'a>,
    title: &'a str,
    picture: Option<&Handle>,
    glyph: Icon,
    width: f32,
    chosen: bool,
    press: Message,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let inner = width - 16.0;
    let height = (inner * 9.0 / 16.0).round();
    let shown: Element<'a, Message> = match picture {
        Some(handle) => iced::widget::image(handle.clone())
            .width(Length::Fill)
            .height(Length::Fill)
            .content_fit(iced::ContentFit::Contain)
            .into(),
        None => container(ctx.look.glyph(glyph, 32, theme.faint))
            .center(Length::Fill)
            .into(),
    };
    let (sunken, edge) = (
        theme.sunken,
        if chosen {
            theme.accent
        } else {
            iced::Color::TRANSPARENT
        },
    );
    let frame = container(shown)
        .width(inner)
        .height(height)
        .clip(true)
        .style(move |_| container::Style {
            background: Some(sunken.into()),
            border: Border {
                color: edge,
                width: if chosen { 3.0 } else { 0.0 },
                radius: 8.0.into(),
            },
            ..Default::default()
        });
    let ink = if chosen { theme.text } else { theme.secondary };
    let name = row![
        ctx.look.glyph(glyph, 16, ink),
        // A long window's title is cut short rather than running over the
        // card beside.
        crate::elide::elide(title)
            .size(14)
            .font(if chosen {
                SEMIBOLD
            } else {
                crate::fonts::REGULAR
            })
            .color(ink),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    let (active, hover) = (theme.active, theme.hover);
    let keys = crate::widgets::press::press(
        title,
        Role::Option { chosen },
        theme.text,
        Some(press.clone()),
    );
    let face = button(column![frame, name].spacing(8))
        .padding(8)
        .width(width)
        .on_press(press)
        .style(move |_, status| button::Style {
            background: if chosen {
                Some(active.into())
            } else if controls::lights(status) {
                Some(hover.into())
            } else {
                None
            },
            border: crate::style::round(10),
            ..Default::default()
        });
    keys.round(10.0, -1.0).wrap(face)
}

/// What the share button opens while live: another window to share, the
/// stream's resolution and frame rate and the encoder's effort (which
/// change at once, the stream going on), and stopping it.
pub(super) fn live_menu<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let quality = ctx.state.voice.quality;
    let live = |quality: StreamQuality| Some(Message::Call(Event::LiveQuality(quality)));
    let mut rows = column![].spacing(2);
    rows = rows.push(crate::call::popups::popup_row(
        ctx,
        tr("Change windows"),
        None,
        Some(Icon::ScreenShare),
        Check::None,
        Some(Message::Call(Event::Open(Popup::Share))),
    ));
    rows = rows.extend(crate::call::stream_words::line(ctx));
    rows = rows.extend(crate::call::on_air::rows(ctx));
    rows = rows.push(super::quality::quality_picker(
        ctx,
        quality.resolution,
        quality.fps,
        |resolution| {
            Message::Call(Event::LiveQuality(StreamQuality {
                resolution,
                ..quality
            }))
        },
        |fps| Message::Call(Event::LiveQuality(StreamQuality { fps, ..quality })),
    ));
    let sound = !ctx.layout.voice.stream_without_sound;
    rows = rows.push(crate::call::popups::popup_row(
        ctx,
        tr("Share sound"),
        Some(tr("Others hear your computer's sound with the stream").into()),
        None,
        Check::Box(sound),
        Some(Message::Call(Event::StreamSound(!sound))),
    ));
    // Whose sound: every application's, or one alone.
    if sound {
        let chosen = ctx.layout.voice.stream_app.as_deref();
        rows = rows.push(crate::call::popups::popup_row(
            ctx,
            tr("Sound from"),
            Some(chosen.unwrap_or(tr("Every app")).into()),
            None,
            Check::Submenu,
            Some(Message::Call(Event::StreamApps)),
        ));
        if let Some(apps) = &ctx.call.stream_apps {
            for app in std::iter::once(None).chain(apps.iter().map(|name| Some(name.as_str()))) {
                rows = rows.push(crate::call::popups::popup_row(
                    ctx,
                    app.unwrap_or(tr("Every app")),
                    None,
                    None,
                    if app == chosen {
                        Check::Current
                    } else {
                        Check::None
                    },
                    Some(Message::Call(Event::StreamApp(app.map(str::to_owned)))),
                ));
            }
            if apps.is_empty() {
                rows = rows.push(
                    text(tr("No other app is playing sound right now."))
                        .size(13)
                        .color(theme.muted),
                );
            }
        }
    }
    rows = rows.push(crate::call::popups::popup_row(
        ctx,
        tr("Higher quality"),
        Some(tr("Sharper, at twice the CPU").into()),
        None,
        Check::Box(quality.high_quality),
        live(StreamQuality {
            high_quality: !quality.high_quality,
            ..quality
        }),
    ));
    // The capture starts again with the cursor or without, the stream going
    // on; the system's dialog would ask again, so there it waits.
    rows = rows.push(crate::call::popups::popup_row(
        ctx,
        tr("Show cursor"),
        Some(
            if backcord_core::stream_worker::portal_picks() {
                tr("From the next time you go live")
            } else {
                tr("Your pointer shows in the stream")
            }
            .into(),
        ),
        None,
        Check::Box(quality.cursor),
        live(StreamQuality {
            cursor: !quality.cursor,
            ..quality
        }),
    ));
    let stop: Element<'a, Message> = controls::action(
        theme,
        tr("Stop streaming"),
        controls::Kind::Danger,
        Some(Message::Call(Event::StopSharing)),
    )
    .icon(
        ctx.look
            .icon(Icon::ScreenShareOff, 18, crate::theme::rgb(theme.on_danger)),
    )
    .wide(36.0)
    .into();
    column![
        rows,
        container(stop).padding(Padding {
            top: 10.0,
            left: 4.0,
            right: 4.0,
            bottom: 4.0,
        }),
    ]
    .padding(6)
    .into()
}
