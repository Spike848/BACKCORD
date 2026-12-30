//! The call's connection in detail: the ping as the signal's tooltip, and a
//! click on the signal (or the dock's status) opens the popout: Connection
//! (a graph of the last five minutes of pings, the average and last ping,
//! the packets lost), Privacy (the voice privacy code, while the call is
//! end-to-end encrypted with someone else in it) and Stream (how this
//! account's screen goes out, while it's live), over how the call is
//! secured.
//!
//! Its Debug button turns it into a wider debug panel, as Discord's call
//! debug panel: Overview (the kbit/s the whole call sends and receives, the
//! ping, the loss, the server, the encryption), Bandwidth (how the camera's
//! and the stream's uplink does, as their congestion controllers measure
//! it), Audio (each speaker's packets as they come in), Incoming (the
//! cameras and streams coming in) and Trace route (the routers on the way
//! to the voice server, pinged as mtr does), with a button that copies all
//! of it. Closing the popout leaves the panel.
//!
//! The call measures all along; what the popout shows is copied out of it
//! only while the popout shows or the pointer is on the signal, again each
//! second of the call's clock.

use backcord_core::{
    stream_limit::{self, Limit},
    trace_route::Trace,
    voice::{LinkStats, Place, Section},
};
use iced::{
    Alignment, Color, Element, Length, Point, Rectangle, Size, Task, Theme,
    advanced::{Layout, Widget, layout, mouse, renderer, widget::Tree},
    widget::{Space, column, container, mouse_area, row, scrollable, stack, text, tooltip},
};

use backcord_core::call_details as words;

use super::{Event, Popup};
use crate::widgets::press::ByKeys as _;
use crate::{
    app::{App, Message},
    controls::{self, Kind},
    fonts::BOLD,
    pictures::Icon,
    style::{faded, rounded},
    widgets::Renderer,
};

/// The popout's width, and its graph's height.
pub const WIDTH: f32 = 320.0;
/// The debug panel's width, narrower where the window is, and its body's
/// most height, shorter where the window is, past which it scrolls.
pub const DEBUG_WIDTH: f32 = 560.0;
const DEBUG_BODY: f32 = 420.0;
/// The debug panel's search field.
const DEBUG_SEARCH: &str = "call-debug-search";
/// The popout and the debug panel, for the window's tests to find.
pub const LINK_CARD: &str = "call-details";
pub const DEBUG_CARD: &str = "call-debug-panel";
const GRAPH_HEIGHT: f32 = 80.0;
/// How long "Copied" shows after the code is copied.
const COPIED_FOR: std::time::Duration = std::time::Duration::from_secs(2);

/// The popout's tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Connection,
    Privacy,
    Stream,
}

/// The debug panel's tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DebugTab {
    /// The whole call's traffic, ping, loss, server and encryption.
    #[default]
    Overview,
    /// The camera's and the stream's uplink.
    Bandwidth,
    /// Each speaker's audio coming in.
    Audio,
    /// The cameras and streams coming in.
    Incoming,
    /// The end-to-end encryption's group.
    Encryption,
    /// How long the call's own work takes.
    Engine,
    /// The routers on the way to the voice server.
    TraceRoute,
}

/// What the details show, while they show.
#[derive(Default)]
pub struct Details {
    pub stats: Option<LinkStats>,
    pub tab: Tab,
    /// The debug panel shows in the popout's place, at its tab, until the
    /// popout closes.
    pub debug: bool,
    pub debug_tab: DebugTab,
    /// What the debug panel's search keeps: rows whose label, in English
    /// or Italian, holds it, whatever the case.
    pub filter: String,
    pub copied: bool,
    /// The pointer is on the signal (or the dock's status).
    pub pointed: bool,
    /// "Copied" shows on the stats' button, or the trace's.
    pub stats_copied: bool,
    pub trace_copied: bool,
    /// The last trace route, as far as it's gone, and the traces started,
    /// so an earlier one's progress isn't taken for the latest's.
    pub trace: Option<Trace>,
    pub traces: u32,
    /// The shorter side of the largest picture each camera and stream coming
    /// in has had while watched, by its video's key: one that comes much smaller since says
    /// its quality dropped.
    pub tallest: std::collections::HashMap<String, u32>,
}

/// What's done in the details.
#[derive(Clone, Debug)]
pub enum LinkEvent {
    Pointed(bool),
    Tab(Tab),
    /// Into the debug panel, or back.
    Debug(bool),
    DebugTab(DebugTab),
    Filter(String),
    Copy,
    CopiedDone,
    /// Copies everything the details show, every tab.
    CopyStats,
    /// Starts a trace route to the voice server, and how trace `.0` goes.
    Trace,
    Traced(u32, Trace),
    CopyTrace,
    /// Someone marked verified by the key their code was made with, or no
    /// longer.
    Verify(String, Option<String>),
}

/// The details, or the signal's tooltip, show, or the stage's tiles read
/// them ([`tiles_read`]).
pub fn link_shown(app: &App) -> bool {
    app.call.popup == Some(Popup::Link) || app.call.details.pointed || tiles_read(app)
}

/// The stage's tiles read what the details measure: a watched stream says
/// when its quality drops, this account's live screen when the network or
/// the encoder holds it back, and a camera or stream under the pointer its
/// size, frame rate and codec.
fn tiles_read(app: &App) -> bool {
    let voice = &app.client.state().voice;
    // Someone's picture or this account's own tile has no figures.
    let cameras = || {
        let mut people = voice.participants.iter();
        people.any(|person| !person.local && person.video.is_some())
    };
    (app.call.pointed.is_some() && cameras())
        || !voice.watching.is_empty()
        || voice
            .sharing
            .as_ref()
            .is_some_and(|sharing| sharing.phase == backcord_core::voice::SharePhase::Live)
}

/// What the stage's tiles draw of the details: the size of each picture
/// coming in, by which one that came smaller is told, this account's live
/// screen's notices, as the network and the encoder give them, with what
/// limits its quality where that shows, and the figures of the tile under
/// the pointer.
#[derive(Clone, Debug, Hash, PartialEq, Eq)]
struct Glance {
    videos: Vec<(String, bool, u32, u32)>,
    sending: Option<(bool, bool)>,
    limit: Option<Limit>,
    pointed: Option<(u32, u32, u32, String)>,
}

impl Glance {
    /// With the tile `pointed` at, by what it shows ([`super::stage`]'s
    /// keys).
    fn of(stats: &LinkStats, limits: bool, pointed: Option<&str>) -> Self {
        Self {
            pointed: pointed.and_then(|key| figures(stats, key)),
            limit: limits.then(|| limit_of(stats)).flatten(),
            videos: stats
                .incoming
                .iter()
                .map(|video| (video.user.clone(), video.stream, video.width, video.height))
                .collect(),
            sending: stats
                .stream
                .as_ref()
                .map(|stream| (held_back(stream), on_the_cpu(stream))),
        }
    }
}

/// The size, frame rate and codec that the tile `key` says under the
/// pointer, as [`sending_info`] and [`incoming_info`] write them; none for
/// one that has none.
fn figures(stats: &LinkStats, key: &str) -> Option<(u32, u32, u32, String)> {
    if key == super::stage::OWN_SCREEN {
        let stream = stats.stream.as_ref()?;
        let codec = stream.codec.clone();
        return Some((stream.width, stream.height, stream.fps, codec));
    }
    let video = stats
        .incoming
        .iter()
        .find(|video| video_key(video) == key)?;
    let codec = video.inbound.as_ref().map(|inbound| inbound.codec.clone());
    Some((
        video.width,
        video.height,
        video.fps,
        codec.unwrap_or_default(),
    ))
}

/// What limits this account's live screen now, if anything does.
fn limit_of(stats: &LinkStats) -> Option<Limit> {
    stream_limit::limit(stats.stream.as_ref()?, &stats.timings)
}

/// The network's estimate is well under what the live screen aims for.
fn held_back(stream: &backcord_core::voice::StreamStats) -> bool {
    stream
        .pacing
        .as_ref()
        .and_then(|pacing| pacing.estimate_kbps)
        .is_some_and(|estimate| estimate * 10 < stream.target_kbps * 8)
}

fn on_the_cpu(stream: &backcord_core::voice::StreamStats) -> bool {
    words::encoder(&stream.engine).ends_with("on the CPU")
}

/// The call whose details show, what the tiles drew of them last, whether
/// they say what limits the live screen, and the tile under the pointer.
#[derive(Clone, Hash)]
struct Reading(
    backcord_core::voice::Link,
    Option<Glance>,
    bool,
    Option<String>,
);

/// Each second the details are read again, while they or the signal's
/// tooltip show ([`link_shown`]). Where only the stage's tiles read them, a
/// second in which nothing they draw changed sends no message, which would
/// build the window again. A smoothed picture's frames are counted apart
/// from the call's figures: with one pointed at, each second does.
pub fn seconds(app: &App) -> iced::Subscription<Message> {
    let every = iced::time::every(std::time::Duration::from_secs(1));
    let details = &app.call.details;
    let figures = app.call.popup == Some(Popup::Link) || details.pointed;
    let limits = app.layout.voice.stream_limit_line;
    let pointed = super::stage::pointed_key(app);
    let smoothed = |key: &String| app.call.smoothed.contains(key);
    match &app.client.state().voice.link {
        Some(link) if !figures && !pointed.as_ref().is_some_and(smoothed) => every
            .with(Reading(
                link.clone(),
                details
                    .stats
                    .as_ref()
                    .map(|stats| Glance::of(stats, limits, pointed.as_deref())),
                limits,
                pointed,
            ))
            .filter_map(|(Reading(link, drawn, limits, pointed), _)| {
                (drawn.as_ref() != Some(&Glance::of(&link.read(), limits, pointed.as_deref())))
                    .then_some(Message::Call(Event::Second))
            }),
        _ => every.map(|_| Message::Call(Event::Second)),
    }
}

/// The details read again from the call, while they show; with Privacy
/// showing, the verification codes not made yet are.
pub(super) fn read_link(app: &mut App) {
    let shown = link_shown(app);
    let link = app.client.state().voice.link.as_ref();
    if shown
        && app.call.popup == Some(Popup::Link)
        && app.call.details.tab == Tab::Privacy
        && let Some(link) = link
    {
        link.make_codes();
    }
    app.call.details.stats = shown.then(|| link.map(|link| link.read())).flatten();
    let details = &mut app.call.details;
    let incoming = details
        .stats
        .as_ref()
        .map_or(&[][..], |stats| &stats.incoming[..]);
    details
        .tallest
        .retain(|key, _| incoming.iter().any(|video| video_key(video) == *key));
    for video in incoming {
        let tallest = details.tallest.entry(video_key(video)).or_default();
        *tallest = (*tallest).max(video.height.min(video.width));
    }
}

/// Forgets how large a stream no longer watched, or a camera now off, came:
/// another it begins may be smaller without being held back. Told here too,
/// as nothing may read the details meanwhile ([`read_link`]).
pub(super) fn forget_ended(app: &mut App) {
    let voice = &app.client.state().voice;
    app.call
        .details
        .tallest
        .retain(|key, _| match key.strip_prefix("stream:") {
            Some(user) => voice.watching.iter().any(|watching| watching.user == user),
            None => voice
                .participants
                .iter()
                .any(|person| person.id == *key && person.video.is_some()),
        });
}

/// The key a camera or stream coming in goes by in the window's videos.
pub fn video_key(video: &backcord_core::voice::IncomingVideo) -> String {
    if video.stream {
        format!("stream:{}", video.user)
    } else {
        video.user.clone()
    }
}

/// What a tile says of the camera or stream `key` coming in: its size,
/// frame rate and codec, as the details measure them, and whether its
/// picture came much smaller than it has been, as when the network holds
/// it back.
pub fn incoming_info(app: &App, key: &str) -> Option<(String, bool)> {
    let details = &app.call.details;
    let video = details
        .stats
        .as_ref()?
        .incoming
        .iter()
        .find(|video| video_key(video) == key)?;
    if video.height == 0 {
        return None;
    }
    let codec = video
        .inbound
        .as_ref()
        .map(|inbound| inbound.codec.as_str())
        .filter(|codec| !codec.is_empty());
    // Smoothed: the frames that came and the pictures shown between them,
    // as they showed in the last second: 60.
    let fps = if app.call.smoothed.contains(key)
        && let Some((frames, made)) = crate::smooth::rates(key, std::time::Instant::now())
    {
        if made > 0 {
            backcord_iced_kit::i18n::t(format!("{} FPS ({} + {} AI)", frames + made, frames, made))
        } else {
            format!("{frames} FPS")
        }
    } else {
        format!("{} FPS", video.fps)
    };
    let mut words = format!("{}×{} · {fps}", video.width, video.height);
    if let Some(codec) = codec {
        words.push_str(" · ");
        words.push_str(codec);
    }
    // By its shorter side, which a phone turned round keeps.
    let short = video.height.min(video.width);
    let tallest = details.tallest.get(key).copied().unwrap_or(short);
    // A quarter shorter than it was, as from 1080p to 720p; not held back
    // when Data Saver asked for it.
    let reduced = short * 4 <= tallest * 3 && !backcord_core::data_saver::on();
    Some((words, reduced))
}

/// What this account's live screen says: its size, frame rate and codec
/// as it goes out, and why its quality is held back, if it is: the
/// network's estimate well under what it aims for, or encoding on the CPU
/// though the GPU's encoder is chosen.
pub fn sending_info(app: &App) -> Option<(String, Vec<&'static str>)> {
    let stream = app.call.details.stats.as_ref()?.stream.as_ref()?;
    let said = format!(
        "{}×{} · {} FPS · {}",
        stream.width, stream.height, stream.fps, stream.codec
    );
    let mut notices = Vec::new();
    if held_back(stream) {
        notices.push(NETWORK_REDUCING);
    }
    if app.layout.voice.gpu_encoding.unwrap_or(true) && on_the_cpu(stream) {
        notices.push(NO_HARDWARE);
    }
    Some((said, notices))
}

/// What limits this account's live screen now, where Settings show it; a
/// viewer's device only while someone watches.
pub fn sending_limit(app: &App) -> Option<Limit> {
    if !app.layout.voice.stream_limit_line {
        return None;
    }
    let sharing = app.client.state().voice.sharing.as_ref()?;
    limit_of(app.call.details.stats.as_ref()?)
        .filter(|limit| *limit != Limit::Viewers || !sharing.viewers.is_empty())
}

/// The line that says so on the live screen's tile.
pub fn limit_words(limit: Limit) -> &'static str {
    use backcord_iced_kit::i18n::tr;
    match limit {
        Limit::Processor => tr("Limited by the processor"),
        Limit::GraphicsCard => tr("Limited by the graphics card"),
        Limit::Line => tr("Limited by your connection"),
        Limit::Viewers => tr("Limited by a viewer's device"),
    }
}

/// What this account's live screen says while the network's estimate
/// holds it back, and while it's encoded on the CPU though the GPU's
/// encoder is chosen, as Discord's stream notices.
pub const NETWORK_REDUCING: &str = "Your network is reducing the stream's quality";
pub const NO_HARDWARE: &str = "Hardware encoding unavailable";

pub(super) fn link_event(app: &mut App, event: LinkEvent) -> Task<Message> {
    match event {
        LinkEvent::Pointed(pointed) => {
            app.call.details.pointed = pointed;
            read_link(app);
        }
        LinkEvent::Tab(tab) => app.call.details.tab = tab,
        LinkEvent::Debug(debug) => {
            if debug {
                backcord_core::backcord_discord::devtools::event(
                    backcord_core::backcord_discord::devtools::Kind::Impression,
                    "debug_panel_opened",
                    "Call details",
                    &[],
                );
            }
            app.call.details.debug = debug;
        }
        LinkEvent::DebugTab(tab) => app.call.details.debug_tab = tab,
        LinkEvent::Filter(filter) => app.call.details.filter = filter,
        LinkEvent::Copy => {
            let Some(code) = privacy_code(app.ctx()) else {
                return Task::none();
            };
            app.call.details.copied = true;
            return copied(code.join(" "));
        }
        LinkEvent::Verify(user, key) => {
            let verified = &mut app.layout.dave_verified;
            match key {
                Some(key) => verified.insert(user, key),
                None => verified.remove(&user),
            };
            crate::layout::store(
                app.client.root(),
                "dave_verified",
                &app.layout.dave_verified,
            );
        }
        LinkEvent::CopiedDone => {
            let details = &mut app.call.details;
            (details.copied, details.stats_copied, details.trace_copied) = (false, false, false);
        }
        LinkEvent::CopyStats => {
            let Some(stats) = app.call.details.stats.as_ref() else {
                return Task::none();
            };
            let extra = local_sections(app.ctx());
            let participants = &app.client.state().voice.participants;
            let text = words::dump(stats, &extra, |user| person(participants, user));
            app.call.details.stats_copied = true;
            return copied(text);
        }
        LinkEvent::Trace => {
            let host = app
                .call
                .details
                .stats
                .as_ref()
                .and_then(|stats| stats.server.as_deref())
                .map(|server| backcord_core::trace_route::host(server).to_owned());
            let details = &mut app.call.details;
            let Some(host) = host.filter(|_| details.trace.as_ref().is_none_or(|trace| trace.done))
            else {
                return Task::none();
            };
            details.traces += 1;
            let run = details.traces;
            details.trace = Some(Trace {
                host: host.clone(),
                ..Trace::default()
            });
            let (sender, receiver) = iced::futures::channel::mpsc::unbounded();
            std::thread::Builder::new()
                .name("backcord-trace-route".into())
                .spawn(move || {
                    backcord_core::trace_route::run(&host, |trace| {
                        sender.unbounded_send(trace.clone()).ok();
                    });
                })
                .ok();
            return Task::run(receiver, move |trace| {
                Message::Call(Event::Link(LinkEvent::Traced(run, trace)))
            });
        }
        LinkEvent::Traced(run, trace) => {
            if run == app.call.details.traces {
                app.call.details.trace = Some(trace);
            }
        }
        LinkEvent::CopyTrace => {
            let Some(trace) = app.call.details.trace.as_ref() else {
                return Task::none();
            };
            let report = backcord_core::trace_route::report(trace);
            app.call.details.trace_copied = true;
            return copied(report);
        }
    }
    Task::none()
}

/// `text` to the clipboard, and "Copied" for a while.
fn copied(text: String) -> Task<Message> {
    Task::batch([
        iced::clipboard::write(text),
        crate::after(
            COPIED_FOR,
            Message::Call(Event::Link(LinkEvent::CopiedDone)),
        ),
    ])
}

/// A person in the call by their Discord user id, as their name; the id
/// itself for someone not in it.
fn person(participants: &[backcord_core::voice::Participant], user: &str) -> String {
    participants
        .iter()
        .find(|person| person.person == user || person.id == user)
        .map_or_else(|| user.to_owned(), |person| person.user.clone())
}

/// The note under Connection, with the loss's when it's known.
fn connection_note(loss_known: bool) -> String {
    let mut note = "You may notice delayed audio at 250 ms or higher. If the problem persists, disconnect and try again.".to_owned();
    if loss_known {
        note.push_str(" You may sound robotic if your packet loss rate is over 10%.");
    }
    note
}

const STREAM_NOTE: &str = "The bitrate follows what Discord estimates your connection carries. Fast motion at a low bitrate looks blocky to viewers.";
const PRIVACY_NOTE: &str = "A new code is generated when people join or leave this call. Compare it with the others in the call: everyone sees the same numbers.";
const PRIVATE_NOTE: &str = "Only you and the others in this call can hear you. Nobody else, not even Discord, can listen in.";

/// A line of steps drawn across its box (a graph of the call's pings): each
/// step's run at its height, joined by risers, in a box of its own units
/// stretched to the widget's, the line `stroke` px wide whatever the
/// stretch. Its lines are axis-aligned, so they're quads: no path to fill.
pub struct Steps {
    steps: Vec<backcord_core::call_details::Step>,
    units: Size,
    ink: Color,
    stroke: f32,
    height: f32,
}

impl Steps {
    pub fn new(
        steps: Vec<backcord_core::call_details::Step>,
        units: Size,
        ink: Color,
        height: f32,
    ) -> Self {
        Self {
            steps,
            units,
            ink,
            stroke: 2.0,
            height,
        }
    }
}

impl Widget<Message, Theme, Renderer> for Steps {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fixed(self.height))
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.resolve(Length::Fill, self.height, Size::ZERO))
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        let bounds = layout.bounds();
        let (sx, sy) = (
            bounds.width / self.units.width,
            bounds.height / self.units.height,
        );
        let half = self.stroke / 2.0;
        let mut line = |x: f32, y: f32, width: f32, height: f32| {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: Rectangle::new(Point::new(x, y), Size::new(width, height)),
                    ..Default::default()
                },
                self.ink,
            );
        };
        let mut last: Option<f32> = None;
        for step in &self.steps {
            let x0 = bounds.x + step.x0 * sx;
            let x1 = bounds.x + step.x1 * sx;
            let y = bounds.y + step.y * sy;
            if let Some(was) = last {
                let (top, bottom) = (was.min(y), was.max(y));
                line(
                    x0 - half,
                    top - half,
                    self.stroke,
                    bottom - top + self.stroke,
                );
            }
            line(x0 - half, y - half, x1 - x0 + self.stroke, self.stroke);
            last = Some(y);
        }
    }
}

impl<'a> From<Steps> for Element<'a, Message> {
    fn from(steps: Steps) -> Self {
        Element::new(steps)
    }
}

/// The call measures its connection, as a Discord call does: its
/// signal opens the details.
pub fn link_measured(ctx: crate::ctx::Ctx<'_>) -> bool {
    let voice = &ctx.state.voice;
    voice.active() && voice.link.is_some()
}

/// `child` as the signal's touch: the ping as its tooltip, `below` it
/// or above, and a click opens the details from it. Only while the
/// call measures.
pub fn link_touch<'a>(
    ctx: crate::ctx::Ctx<'a>,
    child: impl Into<Element<'a, Message>>,
    below: bool,
) -> Element<'a, Message> {
    let child = child.into();
    if !link_measured(ctx) {
        return child;
    }
    let touch = mouse_area(child)
        .on_enter(Message::Call(Event::Link(LinkEvent::Pointed(true))))
        .on_exit(Message::Call(Event::Link(LinkEvent::Pointed(false))))
        .on_press(Message::Call(Event::Open(Popup::Link)))
        .interaction(iced::mouse::Interaction::Pointer)
        .by_keys(
            backcord_iced_kit::i18n::tr("Connection"),
            ctx.look.theme.text,
        );
    let ping = (ctx.call.popup != Some(Popup::Link))
        .then(|| ctx.call.details.stats.as_ref().and_then(words::last_ping))
        .flatten();
    let touch = ctx.spot(touch);
    match ping {
        Some(ping) => tooltip(
            touch,
            controls::tip(ctx.look.theme, ping),
            if below {
                tooltip::Position::Bottom
            } else {
                tooltip::Position::Top
            },
        )
        .gap(6)
        .into(),
        None => touch,
    }
}

/// The popout, as wide as [`WIDTH`], or the debug panel in its place.
pub(super) fn link_card<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    if ctx.call.details.debug {
        return debug_card(ctx);
    }
    let theme = ctx.look.theme;
    let details = &ctx.call.details;
    let empty = LinkStats::default();
    let stats = details.stats.as_ref().unwrap_or(&empty);
    let code = privacy_code(ctx);
    let streaming = stats.stream.is_some();
    // Connection shows while the one picked isn't there.
    let shown = match details.tab {
        Tab::Privacy if code.is_some() => Tab::Privacy,
        Tab::Stream if streaming => Tab::Stream,
        _ => Tab::Connection,
    };
    let mut card = column![].spacing(10).padding(16);
    if code.is_some() || streaming {
        let tab = |label, tab| {
            tab_button(
                ctx,
                label,
                shown == tab,
                Message::Call(Event::Link(LinkEvent::Tab(tab))),
            )
        };
        let mut tabs = row![tab(
            backcord_iced_kit::i18n::tr("Connection"),
            Tab::Connection
        )]
        .spacing(16);
        if code.is_some() {
            tabs = tabs.push(tab(backcord_iced_kit::i18n::tr("Privacy"), Tab::Privacy));
        }
        if streaming {
            tabs = tabs.push(tab(backcord_iced_kit::i18n::tr("Stream"), Tab::Stream));
        }
        card = card.push(tabs.wrap().vertical_spacing(4));
    }
    card = card.push(match (shown, code) {
        (Tab::Privacy, Some(code)) => privacy_page(ctx, code),
        (Tab::Stream, _) => stream_page(ctx, stats),
        _ => connection_page(ctx, stats),
    });
    let debug = controls::action(
        theme,
        backcord_iced_kit::i18n::tr("Debug"),
        Kind::Ghost,
        Some(Message::Call(Event::Link(LinkEvent::Debug(true)))),
    )
    .small();
    card = card.push(
        row![secured(ctx), debug]
            .spacing(8)
            .align_y(Alignment::Center),
    );
    let (ground, edge) = (theme.raised, theme.edge);
    container(card)
        .id(LINK_CARD)
        .width(WIDTH)
        .style(move |_| crate::style::panel(ground, edge, 8.0))
        .into()
}

/// One of a card's tabs.
fn tab_button<'a>(
    ctx: crate::ctx::Ctx<'a>,
    label: &'a str,
    chosen: bool,
    message: Message,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    controls::tab(
        controls::Tab {
            label,
            chosen,
            ink: theme.text,
            rest: theme.muted,
            bar: theme.accent,
            height: 26.0,
            rest_font: BOLD,
        },
        message,
    )
}

/// The words for how the call is secured.
fn secured_words(ctx: crate::ctx::Ctx<'_>) -> &'static str {
    if ctx.state.voice.end_to_end {
        backcord_iced_kit::i18n::tr("End-to-end encrypted")
    } else {
        backcord_iced_kit::i18n::tr("Secure connection")
    }
}

/// How the call is secured, in its banner.
fn secured<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    let live = ctx.look.theme.live;
    container(
        row![
            ctx.look.glyph(Icon::Lock, 16, live),
            text(secured_words(ctx))
                .size(14)
                .font(BOLD)
                .color(live)
                .width(Length::Fill)
                .wrapping(text::Wrapping::WordOrGlyph)
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .padding(8)
    .style(move |_| rounded(faded(live, 0.12), 6))
    .into()
}

/// The debug panel: its tabs, a button that copies everything, and one back
/// to the popout, over the tab's page, which scrolls when it's long. As
/// wide as [`DEBUG_WIDTH`] where the window has room, and never taller
/// than the window.
fn debug_card<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let details = &ctx.call.details;
    let empty = LinkStats::default();
    let stats = details.stats.as_ref().unwrap_or(&empty);
    let paced = stats.stream.is_some() || stats.camera.is_some();
    let incoming = !stats.incoming.is_empty();
    let traceable = stats.server.is_some() || details.trace.is_some();
    let encrypted = stats
        .sections
        .iter()
        .any(|section| section.place == Place::Encryption);
    // Overview shows while the one picked isn't there.
    let shown = match details.debug_tab {
        DebugTab::Bandwidth if paced => DebugTab::Bandwidth,
        DebugTab::Audio => DebugTab::Audio,
        DebugTab::Encryption if encrypted => DebugTab::Encryption,
        DebugTab::Engine => DebugTab::Engine,
        DebugTab::Incoming if incoming => DebugTab::Incoming,
        DebugTab::TraceRoute if traceable => DebugTab::TraceRoute,
        _ => DebugTab::Overview,
    };
    let tab = |label, tab| {
        tab_button(
            ctx,
            label,
            shown == tab,
            Message::Call(Event::Link(LinkEvent::DebugTab(tab))),
        )
    };
    let mut tabs = row![tab(
        backcord_iced_kit::i18n::tr("Overview"),
        DebugTab::Overview
    )]
    .spacing(16);
    if paced {
        tabs = tabs.push(tab(
            backcord_iced_kit::i18n::tr("Bandwidth"),
            DebugTab::Bandwidth,
        ));
    }
    tabs = tabs.push(tab(backcord_iced_kit::i18n::tr("Audio"), DebugTab::Audio));
    if incoming {
        tabs = tabs.push(tab(
            backcord_iced_kit::i18n::tr("Incoming"),
            DebugTab::Incoming,
        ));
    }
    if encrypted {
        tabs = tabs.push(tab(
            backcord_iced_kit::i18n::tr("E2EE"),
            DebugTab::Encryption,
        ));
    }
    tabs = tabs.push(tab(backcord_iced_kit::i18n::tr("Engine"), DebugTab::Engine));
    if traceable {
        tabs = tabs.push(tab(
            backcord_iced_kit::i18n::tr("Trace route"),
            DebugTab::TraceRoute,
        ));
    }
    let mut header = row![
        text(backcord_iced_kit::i18n::tr("Debug"))
            .size(16)
            .font(BOLD)
            .color(theme.text)
            .width(Length::Fill)
            .wrapping(text::Wrapping::WordOrGlyph)
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    if details.stats.is_some() {
        header = header.push(
            controls::action(
                theme,
                if details.stats_copied {
                    backcord_iced_kit::i18n::tr("Copied")
                } else {
                    backcord_iced_kit::i18n::tr("Copy stats")
                },
                Kind::Plain,
                Some(Message::Call(Event::Link(LinkEvent::CopyStats))),
            )
            .small()
            .icon(ctx.look.icon(Icon::Copy, 16, crate::theme::rgb(theme.text))),
        );
    }
    header = header.push(
        controls::action(
            theme,
            backcord_iced_kit::i18n::tr("Back"),
            Kind::Ghost,
            Some(Message::Call(Event::Link(LinkEvent::Debug(false)))),
        )
        .small(),
    );
    let page = match shown {
        DebugTab::Overview => overview_page(ctx, stats),
        DebugTab::Bandwidth => bandwidth_page(ctx, stats),
        DebugTab::Audio => audio_page(ctx, stats),
        DebugTab::Incoming => incoming_page(ctx, stats),
        DebugTab::Encryption => sections_page(ctx, stats, Place::Encryption),
        DebugTab::Engine => engine_page(ctx, stats),
        DebugTab::TraceRoute => trace_page(ctx, stats),
    };
    let search = controls::field(
        theme,
        iced::widget::Id::new(DEBUG_SEARCH),
        backcord_iced_kit::i18n::tr("Search fields and tables"),
        &details.filter,
        false,
        true,
    )
    .size(14)
    .padding([5, 8])
    .width(Length::Fill)
    .on_input(|filter| Message::Call(Event::Link(LinkEvent::Filter(filter))));
    let body = scrollable(container(page).padding(iced::Padding::ZERO.right(12)))
        .width(Length::Fill)
        .height(Length::Shrink)
        .direction(scrollable::Direction::Vertical(crate::widgets::no_bar()));
    let card = column![
        header,
        search,
        tabs.wrap().vertical_spacing(4),
        container(body).max_height(DEBUG_BODY),
    ]
    .spacing(10)
    .padding(16);
    let (ground, edge) = (theme.raised, theme.edge);
    // The card fills what room the window gives it up to its width; the
    // padding keeps it the popout's margin from the window's right edge
    // when the window is narrower.
    container(
        container(card)
            .id(DEBUG_CARD)
            .width(Length::Fill)
            .max_width(DEBUG_WIDTH)
            .clip(true)
            .style(move |_| crate::style::panel(ground, edge, 8.0)),
    )
    .padding(iced::Padding::ZERO.right(16))
    .into()
}

/// The whole call at a glance, for the debug panel.
fn overview_page<'a>(ctx: crate::ctx::Ctx<'a>, stats: &LinkStats) -> Element<'a, Message> {
    let mut lines = vec![(
        "Average ping:",
        words::average(&stats.pings).map_or_else(
            || backcord_iced_kit::i18n::tr("Unknown").to_owned(),
            words::milliseconds,
        ),
    )];
    if let Some(ping) = words::last_ping(stats) {
        lines.push(("Last ping:", ping));
    }
    if let Some(loss) = words::loss(stats) {
        lines.push(("Outbound packet loss rate:", loss));
    }
    let totals = words::totals(stats);
    if totals.is_empty() {
        lines.push((
            "Total sent:",
            backcord_iced_kit::i18n::tr("Measuring…").to_owned(),
        ));
    }
    lines.extend(totals);
    if let Some(endpoint) = &stats.server {
        lines.push(("Voice server:", endpoint.clone()));
        if let (_, Some(city)) = backcord_core::backcord_discord::voice_regions::place(endpoint) {
            lines.push(("Region:", backcord_iced_kit::i18n::tr(city).to_owned()));
        }
    }
    lines.push(("Encryption:", secured_words(ctx).to_owned()));
    let page = rows(ctx, column![].spacing(8), lines);
    let local = local_sections(ctx);
    sections(
        ctx,
        page,
        stats
            .sections
            .iter()
            .chain(&local)
            .filter(|section| section.place == Place::Overview && section.title != "Engine"),
    )
    .into()
}

/// What's searched, trimmed and in lower case.
fn filter(ctx: crate::ctx::Ctx<'_>) -> String {
    ctx.call.details.filter.trim().to_lowercase()
}

/// Whether the debug panel's search keeps a row `label`: it's empty, or
/// the label holds it in English or in Italian.
fn kept(ctx: crate::ctx::Ctx<'_>, label: &'static str) -> bool {
    let filter = filter(ctx);
    !ctx.call.details.debug
        || filter.is_empty()
        || label.to_lowercase().contains(&filter)
        || backcord_iced_kit::i18n::tr(label)
            .to_lowercase()
            .contains(&filter)
}

/// Whether the debug panel's search is on.
fn searching(ctx: crate::ctx::Ctx<'_>) -> bool {
    ctx.call.details.debug && !filter(ctx).is_empty()
}

/// Whether the search keeps a table titled `title` with `heads`: its
/// title or one of its columns' holds what's searched.
fn table_kept(ctx: crate::ctx::Ctx<'_>, title: &'static str, heads: &[&'static str]) -> bool {
    std::iter::once(&title)
        .chain(heads)
        .any(|label| kept(ctx, label))
}

/// The sections as headed groups of rows, after what `page` has: a section
/// shows whole when the search holds its title, else only its rows the
/// search keeps, and not at all without one.
fn sections<'a, 's>(
    ctx: crate::ctx::Ctx<'a>,
    page: iced::widget::Column<'a, Message, Theme, Renderer>,
    sections: impl Iterator<Item = &'s Section>,
) -> iced::widget::Column<'a, Message, Theme, Renderer> {
    sections.fold(page, |page, section| {
        let whole = searching(ctx) && kept(ctx, section.title);
        let lines: Vec<_> = section
            .lines
            .iter()
            .filter(|(label, _)| whole || kept(ctx, label))
            .map(|(label, value)| (*label, backcord_iced_kit::i18n::t(value)))
            .collect();
        if lines.is_empty() {
            return page;
        }
        let page = page.push(heading(
            ctx,
            backcord_iced_kit::i18n::tr(section.title).to_owned(),
        ));
        lines.into_iter().fold(page, |page, (label, value)| {
            page.push(detail_row(ctx, backcord_iced_kit::i18n::tr(label), value))
        })
    })
}

/// The sections of one tab.
fn sections_page<'a>(
    ctx: crate::ctx::Ctx<'a>,
    stats: &LinkStats,
    place: Place,
) -> Element<'a, Message> {
    sections(
        ctx,
        column![].spacing(8),
        stats
            .sections
            .iter()
            .filter(|section| section.place == place),
    )
    .into()
}

/// What only the window knows of the call: the audio devices and their
/// processing, and the build and its encoding setting.
fn local_sections(ctx: crate::ctx::Ctx<'_>) -> Vec<Section> {
    let voice = &ctx.state.voice;
    let named = |devices: &[backcord_core::voice::Device], chosen: &Option<String>| {
        chosen
            .as_ref()
            .and_then(|id| devices.iter().find(|device| &device.id == id))
            .map_or_else(
                || "Default".to_owned(),
                |device| match device.name.strip_prefix("default: ") {
                    Some(name) => format!("Default ({name})"),
                    None => device.name.clone(),
                },
            )
    };
    let noise = match backcord_core::noise::chosen() {
        backcord_core::noise::Suppressor::DeepFilterNet => "DeepFilterNet",
        backcord_core::noise::Suppressor::RNNoise => "RNNoise",
        backcord_core::noise::Suppressor::Off => "Off",
    };
    let detected = voice
        .participants
        .iter()
        .any(|person| person.local && person.speaking.told());
    vec![
        words::audio_setup(
            &named(&voice.microphones, &voice.microphone),
            &named(&voice.speakers, &voice.speaker),
            noise,
            backcord_core::noise::echo(),
            backcord_core::windows_effects(),
            detected,
            (
                backcord_core::backcord_discord::level::MICROPHONE_IN.read(),
                backcord_core::backcord_discord::level::MICROPHONE_OUT.read(),
            ),
        ),
        engine_section(ctx),
    ]
}

/// The build and its encoding setting, which the Engine tab shows alone.
/// Apart from the audio's, whose reading of this account's own light would
/// build the whole view again as they start and stop speaking.
fn engine_section(ctx: crate::ctx::Ctx<'_>) -> Section {
    Section {
        title: "Engine",
        place: Place::Overview,
        lines: vec![
            ("BACKCORD version:", ctx.build.version.clone()),
            (
                "GPU encoding for streams:",
                if ctx.layout.voice.gpu_encoding.unwrap_or(true) {
                    "On".to_owned()
                } else {
                    "Off".to_owned()
                },
            ),
        ],
    }
}

/// How long the call's own work takes, task by task, and how late its
/// timers fire, a row each: turns, mean, longest, slow.
fn engine_page<'a>(ctx: crate::ctx::Ctx<'a>, stats: &LinkStats) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let local = engine_section(ctx);
    let mut page = sections(ctx, column![].spacing(8), std::iter::once(&local));
    for (timers, title, head) in [
        (false, "Tasks", "Task"),
        (true, "Timers, how late", "Timer"),
    ] {
        let rows = stats
            .timings
            .iter()
            .filter(|task| task.timer == timers)
            .map(|task| (task.name.clone(), words::timing(task)));
        page = timing_table(ctx, page, title, head, rows);
    }
    if !searching(ctx) {
        page = page.push(detail_note(
            backcord_iced_kit::i18n::tr(ENGINE_NOTE).to_owned(),
            theme.muted,
        ));
    }
    page.into()
}

/// The Engine tables' columns' shares of their width.
const ENGINE_COLUMNS: [u16; 2] = [1, 1];

/// What the Engine tab's numbers are.
const ENGINE_NOTE: &str = "Over about the last ten seconds: how many turns each task took, their mean and longest time, and how many took 10 ms or more; for timers, how late they fired.";

fn connection_page<'a>(ctx: crate::ctx::Ctx<'a>, stats: &LinkStats) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let (steps, top) = words::graph(&stats.pings);
    let (line, muted) = (theme.line, theme.muted);
    let rule = move |y: f32| {
        controls::placed(
            container(Space::new())
                .width(Length::Fill)
                .height(1)
                .style(move |_| rounded(line, 0)),
            0.0,
            y,
        )
    };
    let label =
        move |words: String, y: f32| controls::placed(text(words).size(12).color(muted), 6.0, y);
    let units = Size::new(words::GRAPH.0, words::GRAPH.1);
    let graph = container(
        stack![
            Steps::new(steps, units, theme.link, GRAPH_HEIGHT),
            rule(0.0),
            rule(GRAPH_HEIGHT / 2.0),
            label(words::milliseconds(top), 4.0),
            label(words::milliseconds(top / 2), GRAPH_HEIGHT / 2.0 + 4.0),
        ]
        .width(Length::Fill)
        .height(GRAPH_HEIGHT),
    )
    .width(Length::Fill)
    .height(GRAPH_HEIGHT)
    .clip(true)
    .style({
        let sunken = theme.sunken;
        move |_| rounded(sunken, 6)
    });
    let average = words::average(&stats.pings).map(words::milliseconds);
    let mut page = column![
        graph,
        detail_row(
            ctx,
            backcord_iced_kit::i18n::tr("Average ping:"),
            average.unwrap_or_else(|| backcord_iced_kit::i18n::tr("Unknown").to_owned())
        )
    ]
    .spacing(8);
    if let Some(ping) = words::last_ping(stats) {
        page = page.push(detail_row(
            ctx,
            backcord_iced_kit::i18n::tr("Last ping:"),
            ping,
        ));
    }
    if let Some(endpoint) = &stats.server {
        let (short, city) = backcord_core::backcord_discord::voice_regions::place(endpoint);
        let shown = match city {
            Some(city) => format!("{} ({short})", backcord_iced_kit::i18n::tr(city)),
            None => short,
        };
        page = page.push(detail_row(
            ctx,
            backcord_iced_kit::i18n::tr("Voice server:"),
            shown,
        ));
    }
    let loss = words::loss(stats);
    let known = loss.is_some();
    if let Some(loss) = loss {
        page = page.push(detail_row(
            ctx,
            backcord_iced_kit::i18n::tr("Outbound packet loss rate:"),
            loss,
        ));
    }
    page.push(detail_note(
        backcord_iced_kit::i18n::t(connection_note(known)),
        theme.muted,
    ))
    .into()
}

fn stream_page<'a>(ctx: crate::ctx::Ctx<'a>, stats: &LinkStats) -> Element<'a, Message> {
    let Some(stream) = &stats.stream else {
        return Space::new().into();
    };
    rows(ctx, column![].spacing(8), words::stream(stream))
        .push(detail_note(
            backcord_iced_kit::i18n::tr(STREAM_NOTE).to_owned(),
            ctx.look.theme.muted,
        ))
        .into()
}

/// The lines as the popout's rows, after what `page` has.
fn rows<'a>(
    ctx: crate::ctx::Ctx<'a>,
    page: iced::widget::Column<'a, Message, Theme, Renderer>,
    lines: Vec<words::Line>,
) -> iced::widget::Column<'a, Message, Theme, Renderer> {
    lines
        .into_iter()
        .filter(|(label, _)| kept(ctx, label))
        .fold(page, |page, (label, value)| {
            page.push(detail_row(ctx, backcord_iced_kit::i18n::tr(label), value))
        })
}

/// A heading over a part of a page, as a person's name over their numbers.
fn heading<'a>(ctx: crate::ctx::Ctx<'a>, words: String) -> Element<'a, Message> {
    text(words)
        .size(14)
        .font(BOLD)
        .color(ctx.look.theme.text)
        .width(Length::Fill)
        .wrapping(text::Wrapping::WordOrGlyph)
        .into()
}

/// How the camera's and the stream's uplink does, as their controllers
/// measure it.
fn bandwidth_page<'a>(ctx: crate::ctx::Ctx<'a>, stats: &LinkStats) -> Element<'a, Message> {
    let mut parts: Vec<Element<'a, Message>> = Vec::new();
    let mut part = |title: &'static str, lines: Vec<words::Line>| {
        let whole = searching(ctx) && kept(ctx, title);
        let lines: Vec<_> = lines
            .into_iter()
            .filter(|(label, _)| whole || kept(ctx, label))
            .collect();
        if lines.is_empty() {
            return;
        }
        let shown = lines.into_iter().fold(
            column![heading(ctx, backcord_iced_kit::i18n::tr(title).to_owned())].spacing(8),
            |part, (label, value)| {
                part.push(detail_row(ctx, backcord_iced_kit::i18n::tr(label), value))
            },
        );
        parts.push(shown.width(Length::Fill).into());
    };
    if let Some(camera) = &stats.camera {
        part("Camera", words::bandwidth(Some(camera), None));
    }
    if let Some(stream) = &stats.stream {
        part(
            "Stream",
            words::bandwidth(stream.pacing.as_ref(), Some(stream)),
        );
    }
    let mut page = sections(
        ctx,
        column![].spacing(8),
        stats
            .sections
            .iter()
            .filter(|section| section.place == Place::VideoOut),
    )
    .push(iced::widget::Row::with_children(parts).spacing(16));
    for (prefix, title) in [
        ("camera: ", "Camera stages"),
        ("stream out: ", "Stream stages"),
    ] {
        let rows = words::stages(&stats.timings, prefix);
        page = timing_table(ctx, page, title, "Stage##step", rows);
    }
    if !searching(ctx) {
        page = page.push(detail_note(
            backcord_iced_kit::i18n::tr(BANDWIDTH_NOTE).to_owned(),
            ctx.look.theme.muted,
        ));
    }
    page.into()
}

/// What the Bandwidth tab's numbers are.
const BANDWIDTH_NOTE: &str = "The encoder aims where the congestion controller says: lower when the server's receiver reports show loss or a growing round trip, or its estimate (REMB) is lower. The stages are timed over about the last ten seconds; picture to sent runs from when the picture reached BACKCORD to its frame's last packet sent.";

/// A table's cell, `portion` of its row's width, its words wrapped inside.
fn cell<'a>(words: String, portion: u16, ink: Color, bold: bool) -> Element<'a, Message> {
    let mut words = text(words)
        .size(12)
        .color(ink)
        .wrapping(text::Wrapping::WordOrGlyph);
    if bold {
        words = words.font(BOLD);
    }
    container(words).width(Length::FillPortion(portion)).into()
}

/// A table's row of cells, each `portion` of its width.
/// A table of timings under its `title`: its rows, each a name and how
/// it ran, those a search leaves; nothing when none is left.
fn timing_table<'a>(
    ctx: crate::ctx::Ctx<'a>,
    page: iced::widget::Column<'a, Message, Theme, Renderer>,
    title: &'static str,
    head: &'static str,
    rows: impl IntoIterator<Item = (String, String)>,
) -> iced::widget::Column<'a, Message, Theme, Renderer> {
    let theme = ctx.look.theme;
    let searched = filter(ctx);
    let heads = [head, "Turns · mean · max · slow"];
    let whole = !searching(ctx) || table_kept(ctx, title, &heads);
    let shown: Vec<_> = rows
        .into_iter()
        .filter(|(name, _)| whole || name.to_lowercase().contains(&searched))
        .collect();
    if shown.is_empty() {
        return page;
    }
    let mut lines = vec![table_row(
        heads
            .iter()
            .zip(ENGINE_COLUMNS)
            .map(|(head, portion)| (backcord_iced_kit::i18n::tr(head).to_owned(), portion))
            .collect(),
        theme.secondary,
        true,
    )];
    for (name, timing) in shown {
        lines.push(table_row(
            vec![(name, ENGINE_COLUMNS[0]), (timing, ENGINE_COLUMNS[1])],
            theme.text,
            false,
        ));
    }
    page.push(heading(ctx, backcord_iced_kit::i18n::tr(title).to_owned()))
        .push(table(ctx, lines))
}

fn table_row<'a>(cells: Vec<(String, u16)>, ink: Color, bold: bool) -> Element<'a, Message> {
    cells
        .into_iter()
        .fold(row![].spacing(4), |line, (words, portion)| {
            line.push(cell(words, portion, ink, bold))
        })
        .into()
}

/// A table's rows on the sunken ground.
fn table<'a>(ctx: crate::ctx::Ctx<'a>, rows: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    let sunken = ctx.look.theme.sunken;
    container(iced::widget::Column::with_children(rows).spacing(3))
        .width(Length::Fill)
        .padding(6)
        .style(move |_| rounded(sunken, 6))
        .into()
}

/// The Audio table's columns' shares of its width: the person, then each
/// number as [`words::speaker`] lists them.
const AUDIO_COLUMNS: [u16; 13] = [4, 2, 3, 2, 2, 3, 2, 2, 2, 3, 2, 2, 3];

/// The Audio table's headings, as [`AUDIO_COLUMNS`].
const AUDIO_HEADS: [&str; 13] = [
    "Person", "Recv.", "Lost", "Late", "Dup.", "Bytes", "Buf.", "Target", "Rebuf.", "dBFS",
    "Conc.", "FEC", "kbit/s",
];

/// How the microphone goes out and what it's set to, over each speaker's
/// audio as it comes in, a row each.
fn audio_page<'a>(ctx: crate::ctx::Ctx<'a>, stats: &LinkStats) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let local = local_sections(ctx);
    let mut page = sections(
        ctx,
        column![].spacing(8),
        stats
            .sections
            .iter()
            .chain(&local)
            .filter(|section| section.place == Place::AudioOut),
    );
    let heads = AUDIO_HEADS;
    if stats.speakers.is_empty() || (searching(ctx) && !table_kept(ctx, "Audio in", &heads)) {
        return page.into();
    }
    let participants = &ctx.state.voice.participants;
    let mut lines = vec![table_row(
        heads
            .iter()
            .zip(AUDIO_COLUMNS)
            .map(|(head, portion)| (backcord_iced_kit::i18n::tr(head).to_owned(), portion))
            .collect(),
        theme.secondary,
        true,
    )];
    for heard in &stats.speakers {
        let values = std::iter::once(person(participants, &heard.user))
            .chain(words::speaker(heard).into_iter().map(|(_, value)| value));
        lines.push(table_row(
            values.zip(AUDIO_COLUMNS).collect(),
            theme.text,
            false,
        ));
    }
    page = page
        .push(heading(
            ctx,
            backcord_iced_kit::i18n::tr("Audio in").to_owned(),
        ))
        .push(table(ctx, lines));
    if !searching(ctx) {
        page = page.push(detail_note(
            backcord_iced_kit::i18n::tr(AUDIO_NOTE).to_owned(),
            theme.muted,
        ));
    }
    page.into()
}

/// What the Audio tab's numbers are.
const AUDIO_NOTE: &str = "Since each person was first heard on this connection. Buf. is the audio waiting to play and Target what the buffer aims to keep, which grows when packets come late (Rebuf.); concealed frames were made up for packets lost or late, some from the next packet's error correction (FEC).";

/// The trace route to the voice server: start it, see it go, copy it.
fn trace_page<'a>(ctx: crate::ctx::Ctx<'a>, stats: &LinkStats) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let details = &ctx.call.details;
    let trace = details.trace.as_ref();
    let host = trace.map(|trace| trace.host.clone()).or_else(|| {
        stats
            .server
            .as_deref()
            .map(|server| backcord_core::trace_route::host(server).to_owned())
    });
    let mut page = column![].spacing(8);
    if let Some(host) = &host {
        page = page.push(heading(
            ctx,
            backcord_iced_kit::i18n::t(format!("Trace route to {host}")),
        ));
    }
    let running = trace.is_some_and(|trace| !trace.done);
    let start = controls::action(
        theme,
        if running {
            backcord_iced_kit::i18n::tr("Running…")
        } else if trace.is_some() {
            backcord_iced_kit::i18n::tr("Run again")
        } else {
            backcord_iced_kit::i18n::tr("Start")
        },
        Kind::Primary,
        (!running && stats.server.is_some())
            .then_some(Message::Call(Event::Link(LinkEvent::Trace))),
    )
    .small();
    let mut buttons = row![start].spacing(8);
    if trace.is_some_and(|trace| !trace.hops.is_empty()) {
        buttons = buttons.push(
            controls::action(
                theme,
                if details.trace_copied {
                    backcord_iced_kit::i18n::tr("Copied")
                } else {
                    backcord_iced_kit::i18n::tr("Copy report")
                },
                Kind::Plain,
                Some(Message::Call(Event::Link(LinkEvent::CopyTrace))),
            )
            .small()
            .icon(ctx.look.icon(Icon::Copy, 16, crate::theme::rgb(theme.text))),
        );
    }
    page = page.push(buttons);
    let Some(trace) = trace else {
        return page
            .push(detail_note(
                backcord_iced_kit::i18n::tr(TRACE_NOTE).to_owned(),
                theme.muted,
            ))
            .into();
    };
    if !trace.done {
        let doing = if trace.pinging {
            "Pinging each router…"
        } else {
            "Finding the routers on the way…"
        };
        page = page.push(detail_note(
            backcord_iced_kit::i18n::tr(doing).to_owned(),
            theme.secondary,
        ));
    }
    if !trace.hops.is_empty() {
        page = page.push(trace_table(ctx, trace));
    }
    if let Some(error) = &trace.error {
        page = page.push(detail_note(backcord_iced_kit::i18n::t(error), theme.muted));
    }
    page.into()
}

/// What the trace route does.
const TRACE_NOTE: &str = "Finds the routers between you and the voice server with tracert, then pings each a few times for its loss and round trips, as mtr does. It takes a minute or so.";

/// The trace table's columns' shares of its width: the router's number,
/// its address, its loss and its round trips.
const TRACE_COLUMNS: [u16; 7] = [1, 5, 2, 2, 2, 2, 2];

/// The trace's routers in columns: their number, address, loss and round
/// trips, the last, the average, the best and the worst.
fn trace_table<'a>(ctx: crate::ctx::Ctx<'a>, trace: &Trace) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let line = |cells: [String; 7], ink: Color, bold: bool| {
        table_row(cells.into_iter().zip(TRACE_COLUMNS).collect(), ink, bold)
    };
    let mut lines = vec![line(
        [
            "#".to_owned(),
            backcord_iced_kit::i18n::tr("Address").to_owned(),
            backcord_iced_kit::i18n::tr("Loss").to_owned(),
            backcord_iced_kit::i18n::tr("Last").to_owned(),
            backcord_iced_kit::i18n::tr("Avg").to_owned(),
            backcord_iced_kit::i18n::tr("Best").to_owned(),
            backcord_iced_kit::i18n::tr("Worst").to_owned(),
        ],
        theme.secondary,
        true,
    )];
    let ms = |trip: Option<u32>| trip.map_or_else(|| "-".to_owned(), |trip| trip.to_string());
    for hop in &trace.hops {
        let loss = if hop.pinged || hop.address.is_none() {
            hop.loss()
                .map_or_else(|| "-".to_owned(), |loss| format!("{loss:.0}%"))
        } else {
            "…".to_owned()
        };
        lines.push(line(
            [
                hop.number.to_string(),
                hop.address.clone().unwrap_or_else(|| "* * *".to_owned()),
                loss,
                ms(hop.last),
                ms(hop.average()),
                ms(hop.best),
                ms(hop.worst),
            ],
            theme.text,
            false,
        ));
    }
    table(ctx, lines)
}

/// Each camera and stream coming in: whose, which, and as it comes.
fn incoming_page<'a>(ctx: crate::ctx::Ctx<'a>, stats: &LinkStats) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let participants = &ctx.state.voice.participants;
    let name = |user: &str| person(participants, user);
    let mut page = column![].spacing(8);
    let whole = !searching(ctx) || kept(ctx, "Incoming");
    for video in &stats.incoming {
        let what = if video.stream {
            backcord_iced_kit::i18n::tr("stream")
        } else {
            backcord_iced_kit::i18n::tr("camera")
        };
        let who = name(&video.user);
        // The whole video when searched by whose or which it is, else the
        // rows the search keeps.
        let all = whole
            || format!("{who} {what}")
                .to_lowercase()
                .contains(&filter(ctx));
        let lines: Vec<_> = words::incoming_lines(video)
            .into_iter()
            .filter(|(label, _)| all || kept(ctx, label))
            .collect();
        if !all && lines.is_empty() {
            continue;
        }
        let mut part = column![heading(ctx, format!("{who} · {what}"))].spacing(8);
        if !searching(ctx) {
            part = part.push(
                text(backcord_iced_kit::i18n::t(words::incoming(video)))
                    .size(14)
                    .color(theme.secondary)
                    .width(Length::Fill)
                    .wrapping(text::Wrapping::WordOrGlyph),
            );
        }
        for (label, value) in lines {
            part = part.push(detail_row(
                ctx,
                backcord_iced_kit::i18n::tr(label),
                backcord_iced_kit::i18n::t(value),
            ));
        }
        page = page.push(part);
    }
    if searching(ctx) {
        return page.into();
    }
    page.push(detail_note(
        backcord_iced_kit::i18n::tr(INCOMING_NOTE).to_owned(),
        theme.muted,
    ))
    .into()
}

/// What the Incoming tab's numbers are.
const INCOMING_NOTE: &str = "As it reaches you, measured each second: the size decoded, frames a second and the bitrate of the video alone. A freeze is a picture shown 200 ms or more after the last, and three times the usual gap; packets lost are those given up on after asking again (NACK); counts are since the video was first seen.";

fn privacy_page<'a>(ctx: crate::ctx::Ctx<'a>, code: Vec<String>) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let copied = ctx.call.details.copied;
    let copy = controls::action(
        theme,
        if copied {
            backcord_iced_kit::i18n::tr("Copied")
        } else {
            backcord_iced_kit::i18n::tr("Copy")
        },
        Kind::Plain,
        Some(Message::Call(Event::Link(LinkEvent::Copy))),
    )
    .small()
    .icon(ctx.look.icon(Icon::Copy, 16, crate::theme::rgb(theme.text)));
    column![
        text(backcord_iced_kit::i18n::tr("Voice Privacy Code"))
            .size(16)
            .font(BOLD)
            .color(theme.text),
        detail_note(
            backcord_iced_kit::i18n::tr(PRIVACY_NOTE).to_owned(),
            theme.secondary
        ),
        code_box(ctx, &code),
        container(copy).center_x(Length::Fill),
        controls::bar(theme.line, Length::Fill, 1.0),
        detail_note(
            backcord_iced_kit::i18n::tr(PRIVATE_NOTE).to_owned(),
            theme.secondary
        ),
        stream_codes(ctx),
        peers(ctx),
    ]
    .spacing(10)
    .into()
}

/// A privacy code's groups of digits, three a line, in a sunken box.
fn code_box<'a>(ctx: crate::ctx::Ctx<'a>, code: &[String]) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let mut rows = column![].spacing(6).padding(10);
    for groups in code.chunks(3) {
        let mut line = row![];
        for group in groups {
            line = line.push(
                container(text(group.clone()).size(18).font(BOLD).color(theme.text))
                    .center_x(Length::Fill),
            );
        }
        rows = rows.push(line);
    }
    let sunken = theme.sunken;
    container(rows)
        .width(Length::Fill)
        .style(move |_| rounded(sunken, 6))
        .into()
}

/// The code of each stream watched and of this account's own, as Discord's
/// Stream Privacy Code: a stream is encrypted apart from its call, among
/// its streamer and viewers. Nothing without a stream.
fn stream_codes<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let tr = backcord_iced_kit::i18n::tr;
    let Some(stats) = ctx.call.details.stats.as_ref() else {
        return column![].into();
    };
    let voice = &ctx.state.voice;
    let own = stats
        .stream
        .as_ref()
        .and_then(|stream| stream.privacy_code.as_deref())
        .map(|code| (super::stage::own_name(voice).to_owned(), code));
    let watched = stats
        .incoming
        .iter()
        .filter(|video| video.stream)
        .filter_map(|video| {
            let code = video.inbound.as_ref()?.privacy_code.as_deref()?;
            let watching = voice.watching.iter().find(|one| one.user == video.user)?;
            let name = backcord_iced_kit::i18n::t(format!("{}'s screen", watching.name));
            Some((name, code))
        });
    let mut list = column![].spacing(10);
    let mut any = false;
    for (name, code) in own.into_iter().chain(watched) {
        if !any {
            any = true;
            list = list
                .push(controls::bar(theme.line, Length::Fill, 1.0))
                .push(
                    text(tr("Stream Privacy Code"))
                        .size(16)
                        .font(BOLD)
                        .color(theme.text),
                )
                .push(detail_note(
                    tr(STREAM_CODE_NOTE).to_owned(),
                    theme.secondary,
                ));
        }
        list = list
            .push(
                text(name)
                    .size(14)
                    .font(BOLD)
                    .color(theme.text)
                    .wrapping(text::Wrapping::WordOrGlyph),
            )
            .push(code_box(ctx, &words::groups(code)));
    }
    list.into()
}

/// What Stream Privacy Code says of the codes.
const STREAM_CODE_NOTE: &str = "Each stream has a code of its own, which changes as viewers come and go. The streamer and everyone watching see the same numbers.";

/// How far the people's codes go before they scroll.
const PEERS_HEIGHT: f32 = 260.0;

/// Where someone stands with this device: verified by the key they have
/// now, verified once by another key, or not verified.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verified {
    Yes,
    KeyChanged,
    No,
}

/// Whether `peer` is verified on this device by the key they have now.
pub fn verified(layout: &crate::layout::Layout, peer: &backcord_core::voice::PeerCode) -> Verified {
    match layout.dave_verified.get(&peer.user) {
        Some(key) if *key == peer.key => Verified::Yes,
        Some(_) => Verified::KeyChanged,
        None => Verified::No,
    }
}

/// Everyone else in the end-to-end encryption's group, as Discord's
/// person menu has their verification: their name, their code of 45
/// digits once made, which they compare with what their client shows for
/// this account, and Mark as Verified, which this device remembers with
/// their key, or Verified with Unverify; a key changed since it was
/// verified says so.
fn peers<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let tr = backcord_iced_kit::i18n::tr;
    let Some(stats) = ctx.call.details.stats.as_ref() else {
        return column![].into();
    };
    if stats.peers.is_empty() {
        return column![].into();
    }
    let participants = &ctx.state.voice.participants;
    let mut list = column![].spacing(12);
    for peer in &stats.peers {
        let standing = verified(ctx.layout, peer);
        let name = text(person(participants, &peer.user))
            .size(14)
            .font(BOLD)
            .color(theme.text)
            .width(Length::Fill);
        let badge: Element<'a, Message> = match standing {
            Verified::Yes => text(tr("Verified"))
                .size(12)
                .font(BOLD)
                .color(crate::style::good(theme))
                .into(),
            Verified::KeyChanged => text(tr("Key changed"))
                .size(12)
                .font(BOLD)
                .color(theme.danger_text)
                .into(),
            Verified::No => Space::new().into(),
        };
        let code = match peer.code.as_deref() {
            Some(code) => words::groups(code).join(" "),
            None => tr("Making the code...").to_owned(),
        };
        let button = match standing {
            Verified::Yes => controls::action(
                theme,
                tr("Unverify"),
                Kind::Ghost,
                Some(Message::Call(Event::Link(LinkEvent::Verify(
                    peer.user.clone(),
                    None,
                )))),
            ),
            Verified::KeyChanged | Verified::No => controls::action(
                theme,
                tr("Mark as Verified"),
                Kind::Plain,
                peer.code.as_ref().map(|_| {
                    Message::Call(Event::Link(LinkEvent::Verify(
                        peer.user.clone(),
                        Some(peer.key.clone()),
                    )))
                }),
            ),
        }
        .small();
        let mut entry = column![
            row![name, badge].spacing(8).align_y(Alignment::Center),
            text(code)
                .size(13)
                .color(theme.secondary)
                .wrapping(text::Wrapping::Word),
        ]
        .spacing(4);
        if standing == Verified::KeyChanged {
            entry = entry.push(detail_note(tr(KEY_CHANGED).to_owned(), theme.danger_text));
        }
        list = list.push(entry.push(button));
    }
    column![
        controls::bar(theme.line, Length::Fill, 1.0),
        text(tr("Verify People"))
            .size(16)
            .font(BOLD)
            .color(theme.text),
        detail_note(tr(PEERS_NOTE).to_owned(), theme.secondary),
        container(crate::widgets::scroll_view(list)).max_height(PEERS_HEIGHT),
    ]
    .spacing(10)
    .into()
}

/// What Verify People says of the codes.
const PEERS_NOTE: &str = "Compare each person's code with the one their Discord shows for you. If they match, your call with them is end-to-end encrypted with no one in between.";
/// What a key changed since it was verified says.
const KEY_CHANGED: &str = "Their key has changed since you verified them, as when they join from another device. Compare the code again.";

/// A label and its value in bold, as the popout's rows are.
fn detail_row<'a>(ctx: crate::ctx::Ctx<'a>, label: &'a str, value: String) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    // The label's share, then the value's, each wrapped inside its own.
    row![
        text(label)
            .size(14)
            .color(theme.secondary)
            .width(Length::FillPortion(2))
            .wrapping(text::Wrapping::Word),
        text(value)
            .size(14)
            .font(BOLD)
            .color(theme.text)
            .width(Length::FillPortion(3))
            .wrapping(text::Wrapping::WordOrGlyph),
    ]
    .spacing(8)
    .into()
}

fn detail_note<'a>(note: String, ink: iced::Color) -> Element<'a, Message> {
    text(note)
        .size(14)
        .color(ink)
        .width(Length::Fill)
        .wrapping(text::Wrapping::WordOrGlyph)
        .into()
}

/// The privacy code's groups, only while others are in the call to
/// compare it with, as Discord's client shows it.
fn privacy_code(ctx: crate::ctx::Ctx<'_>) -> Option<Vec<String>> {
    let others = ctx.state.voice.participants.len() > 1;
    let code = ctx.call.details.stats.as_ref()?.privacy_code.as_deref()?;
    (others && !code.is_empty()).then(|| words::groups(code))
}

#[cfg(test)]
mod tests {
    use super::*;
    use backcord_core::voice::{IncomingVideo, Pacing, StreamStats};

    /// The figures that change each second built the window again though no
    /// tile showed them.
    #[test]
    fn only_what_the_tiles_draw_changes_a_glance() {
        let stats = |height, fps, estimate| {
            let stats = LinkStats {
                incoming: vec![IncomingVideo {
                    user: "bob".into(),
                    stream: true,
                    width: 1280,
                    height,
                    fps,
                    kbps: fps * 100,
                    ..Default::default()
                }],
                stream: Some(StreamStats {
                    fps,
                    target_kbps: 4000,
                    pacing: Some(Pacing {
                        estimate_kbps: Some(estimate),
                        ..Default::default()
                    }),
                    ..Default::default()
                }),
                ..Default::default()
            };
            Glance::of(&stats, false, None)
        };
        let drawn = stats(720, 30, 6000);
        assert_eq!(stats(720, 28, 5900), drawn, "figures no tile shows");
        assert_ne!(stats(480, 30, 6000), drawn, "it came smaller");
        assert_ne!(stats(720, 30, 2000), drawn, "the network holds it back");
    }

    /// The tile under the pointer says its own figures: another's, and what
    /// it doesn't write, change nothing.
    #[test]
    fn only_the_pointed_tiles_figures_change_its_glance() {
        let stats = |bob: u32, ann: u32, own: u32, codec: &str| {
            let video = |user: &str, fps: u32| IncomingVideo {
                user: user.into(),
                stream: true,
                width: 1280,
                height: 720,
                fps,
                kbps: fps * 100,
                ..Default::default()
            };
            LinkStats {
                incoming: vec![video("bob", bob), video("ann", ann)],
                stream: Some(StreamStats {
                    fps: own,
                    codec: codec.into(),
                    ..Default::default()
                }),
                ..Default::default()
            }
        };
        let glance = |stats: &LinkStats, key| Glance::of(stats, false, key);
        let was = stats(30, 30, 60, "H264");
        let bob = Some("stream:bob");
        assert_eq!(glance(&stats(30, 25, 50, "H264"), bob), glance(&was, bob));
        assert_ne!(glance(&stats(29, 30, 60, "H264"), bob), glance(&was, bob));
        let own = Some(crate::call::stage::OWN_SCREEN);
        assert_eq!(glance(&stats(20, 20, 60, "H264"), own), glance(&was, own));
        assert_ne!(glance(&stats(30, 30, 59, "H264"), own), glance(&was, own));
        assert_ne!(glance(&stats(30, 30, 60, "AV1"), own), glance(&was, own));
        // Someone's picture has none.
        assert_eq!(
            glance(&stats(1, 2, 3, "AV1"), Some("cat")),
            glance(&was, Some("cat"))
        );
    }
}
