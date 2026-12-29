//! The call's dock at the top of the account's card, as Discord Phoenix's:
//! the signal's tile, what the connection is doing, its channel and server
//! (which open the call; how it's secured and for how long in their
//! tooltip), noise suppression and leaving; while sharing, that it's live;
//! the camera, share, received quality and soundboard buttons; and what
//! went wrong, with a way to dismiss it.

use std::time::{Duration, Instant};

use backcord_core::voice::{self, Phase};
use iced::{
    Alignment, Color, Element, Length, Padding,
    widget::{button, column, container, mouse_area, row, text, tooltip},
};

use super::{Event, Popup, voice_ready};
use crate::{
    app::{App, Message},
    controls::{self, Kind, lights},
    fonts::{BOLD, SEMIBOLD},
    pictures::Icon,
    settings::call_rules_page::{self, CallRules},
    style::faded,
    widgets::press::key_button,
};
use backcord_iced_kit::widgets::flames::{self, Flame, Tone};

/// The signal's tile, and the dock's left column: the tile and the room
/// after it, where the words start.
const TILE: f32 = 32.0;
pub(crate) const LEAD: f32 = TILE + 8.0;

/// Call Timer is on: the call's length in the dock and each person's time
/// in a voice channel (on unless turned off).
pub fn call_timer(prefs: &crate::layout::Prefs) -> bool {
    prefs.call_timer.unwrap_or(true)
}

/// Call Timer's people: since when each person in a voice channel or DM
/// call has been seen there, by room and then user, taken in only as the
/// room lists change. Someone already there as BACKCORD starts, or as
/// Call Timer is turned on, counts from then.
#[derive(Default)]
pub struct Seen {
    at: std::collections::HashMap<String, std::collections::HashMap<String, Instant>>,
    /// The room lists' count of changes it was taken from.
    changes: Option<u64>,
}

impl Seen {
    /// Takes in who is where now, at `now`: newcomers from now, those
    /// gone forgotten. Nothing is done while the lists are as they were.
    pub fn take(
        &mut self,
        rooms: &[std::sync::Arc<backcord_core::chat::ChatRoom>],
        changes: u64,
        now: Instant,
    ) {
        if self.changes == Some(changes) {
            return;
        }
        self.changes = Some(changes);
        let busy = || rooms.iter().filter(|room| !room.people.is_empty());
        let here: std::collections::HashSet<&str> = busy().map(|room| room.id.as_str()).collect();
        self.at.retain(|id, _| here.contains(id.as_str()));
        for room in busy() {
            let users = match self.at.get_mut(room.id.as_str()) {
                Some(users) => users,
                None => self.at.entry(room.id.clone()).or_default(),
            };
            users.retain(|user, _| room.people.iter().any(|person| person.id == *user));
            for person in &room.people {
                if !users.contains_key(person.id.as_str()) {
                    users.insert(person.id.clone(), now);
                }
            }
        }
    }

    /// Since when `user` has been seen in `room`.
    pub fn since(&self, room: &str, user: &str) -> Option<Instant> {
        self.at.get(room)?.get(user).copied()
    }

    /// Forgets everyone, as Call Timer goes off.
    pub fn clear(&mut self) {
        *self = Seen::default();
    }
}

/// While Call Timer is on, takes in who is in each voice channel.
pub fn time_people(app: &mut App) {
    if !call_timer(&app.layout.prefs) {
        if app.call.seen.changes.is_some() {
            app.call.seen.clear();
        }
        return;
    }
    let state = app.client.state();
    app.call
        .seen
        .take(&state.rooms, state.list_changes, Instant::now());
}

/// How long since `since`, as a clock, read each second as it's drawn.
pub fn clock<'a>(since: Instant) -> crate::widgets::LiveText<'a> {
    crate::widgets::part_text(Duration::from_secs(1), move || elapsed(gone(since)))
}

/// How long a voice channel's call has gone on, as a clock, from when
/// Discord says it `started`, in Unix seconds; none in the tests, as
/// [`clock`].
pub fn call_clock<'a>(started: u64) -> crate::widgets::LiveText<'a> {
    crate::widgets::part_text(Duration::from_secs(1), move || {
        let now = if cfg!(test) {
            started
        } else {
            backcord_core::clock::now_ms() / 1000
        };
        // This computer's clock may be behind Discord's.
        elapsed(Duration::from_secs(now.saturating_sub(started)))
    })
}

/// How long since `since`. In the tests, none: they compare drawings made
/// one after another, which a clock turning a second between them would
/// tell apart however long the test took.
fn gone(since: Instant) -> Duration {
    #[cfg(test)]
    {
        let _ = since;
        Duration::ZERO
    }
    #[cfg(not(test))]
    since.elapsed()
}

/// The call's clock starts as it connects and stops as it ends, by
/// its room.
pub fn time_call(app: &mut App) {
    let voice = &app.client.state().voice;
    let timed = matches!(voice.phase, Phase::Connected | Phase::Reconnecting)
        .then(|| voice.room.clone())
        .flatten();
    let same = match (&app.call.since, &timed) {
        (Some((room, _)), Some(timed)) => room == timed,
        (None, None) => true,
        _ => false,
    };
    if !same {
        app.call.since = timed.map(|room| (room, Instant::now()));
    }
}

/// `0:42`, `12:05`, or `1:02:03`.
pub(crate) fn elapsed(time: Duration) -> String {
    let seconds = time.as_secs();
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// The dock, while there's a call or what went wrong with the last: the
/// top of the account's card, as Discord Phoenix's.
pub fn view<'a>(ctx: crate::ctx::Ctx<'a>) -> Option<Element<'a, Message>> {
    let state = ctx.state;
    let voice = &state.voice;
    let active = voice.active();
    // Anti-Disconnect waits to join the channel again.
    let rejoining = !active && state.rejoining.is_some();
    if !active && voice.error.is_none() && !rejoining {
        return None;
    }
    let theme = ctx.look.theme;
    let ready = voice_ready(voice);
    let tone = match voice.phase {
        Phase::Connected => crate::style::good(theme),
        Phase::Disconnected if !rejoining => theme.danger,
        _ => theme.accent,
    };
    let status = match voice.phase {
        Phase::Disconnected if rejoining => backcord_iced_kit::i18n::tr("Reconnecting voice..."),
        Phase::Disconnected => backcord_iced_kit::i18n::tr("Voice disconnected"),
        Phase::Joining => backcord_iced_kit::i18n::tr("Joining voice..."),
        Phase::Connected if state.preview => backcord_iced_kit::i18n::tr("Preview voice"),
        // Filming, as Discord's says once its camera's in the call.
        Phase::Connected if voice.camera_phase == backcord_core::voice::CameraPhase::On => {
            backcord_iced_kit::i18n::tr("Video connected")
        }
        Phase::Connected => backcord_iced_kit::i18n::tr("Voice connected"),
        Phase::Reconnecting => backcord_iced_kit::i18n::tr("Reconnecting voice..."),
        Phase::Leaving => backcord_iced_kit::i18n::tr("Leaving voice..."),
    };
    let measured = active && voice.link.is_some() && ready;
    let (icon, ink) = if measured {
        let quality = voice.link_quality;
        (
            super::signal_icon(quality),
            super::signal_ink(theme, quality),
        )
    } else {
        (Icon::Volume, tone)
    };
    // The signal on a tile of its own, darker, in a touch of its colour.
    let (tile_ground, tile_edge) = (
        crate::theme::mix(theme.sunken, ink, 0.9),
        crate::theme::mix(theme.raised, ink, 0.92),
    );
    let tile = container(ctx.look.glyph(icon, 20, ink))
        .center(TILE)
        .style(move |_| container::Style {
            background: Some(tile_ground.into()),
            border: iced::Border {
                color: tile_edge,
                width: 1.0,
                radius: crate::account::RADIUS.into(),
            },
            ..Default::default()
        });
    // Whole-pixel lines, so the dock, and the card's top edge over it,
    // fall on whole pixels, crisp as its foot.
    let head = crate::elide::elide(status)
        .size(14)
        .line_height(18.0)
        .font(SEMIBOLD)
        .color(tone)
        .glow(f32::from(ctx.look.neon) / 100.0)
        .glow_ink(ctx.look.neon_ink(tone));
    // The status, as the signal, opens the connection's details.
    let mut words = column![crate::call::details::link_touch(ctx, head, false)];
    if active {
        words = words.push(detail_line(ctx));
    }
    let mut top = row![
        crate::call::details::link_touch(ctx, tile, false),
        container(words.width(Length::Fill))
            .width(Length::Fill)
            .clip(true),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    // Call Timer: the call's length beside its status, each second.
    if active
        && call_timer(&ctx.layout.prefs)
        && let Some((_, since)) = &ctx.call.since
    {
        top = top.push(clock(*since).figures().size(14).color(theme.secondary));
    }
    let mut ends = row![].spacing(4).align_y(Alignment::Center);
    let discord = voice.room.as_deref().is_some_and(|room| {
        backcord_core::network::Network::of(room) == backcord_core::network::Network::Discord
    });
    if active && discord {
        let on = ctx.layout.voice.noise_suppression != backcord_core::noise::Suppressor::Off;
        // With Flaming buttons, Backy, BACKCORD's mascot, burns before it,
        // the words giving him the room.
        if let Some(moving) = ctx.flames {
            top = top.push(super::backy::backy(moving));
        }
        // Off shows red, so it isn't forgotten.
        ends = ends.push(dock_icon(
            ctx,
            if on {
                Icon::NoiseBars
            } else {
                Icon::NoiseBarsOff
            },
            if on {
                backcord_iced_kit::i18n::tr("Turn off noise suppression")
            } else {
                backcord_iced_kit::i18n::tr("Turn on noise suppression")
            },
            if on { theme.secondary } else { theme.danger },
            false,
            Some(Message::Call(Event::Noise)),
        ));
    }
    if active {
        ends = ends.push(crate::widgets::near::exact(dock_icon(
            ctx,
            Icon::PhoneOff,
            backcord_iced_kit::i18n::tr("Leave voice"),
            theme.secondary,
            true,
            (voice.phase != Phase::Leaving).then_some(Message::Call(Event::Leave)),
        )));
        top = top.push(ends);
    }
    let mut dock = column![top].spacing(12).padding(Padding {
        top: 12.0,
        bottom: 12.0,
        right: crate::account::PAD,
        left: crate::account::PAD,
    });
    if active && let Some(sharing) = &voice.sharing {
        dock = dock.push(sharing_line(ctx, voice, sharing));
    }
    // On a stage, its topic and this account's place there, or the
    // invitation to answer.
    if active && let Some(stage) = super::stage_channel::dock_line(ctx) {
        dock = dock.push(container(stage).padding(Padding {
            left: LEAD,
            ..Padding::ZERO
        }));
    }
    // VC Panel Settings: the volumes and devices, under the call's line.
    if active && ctx.layout.prefs.vc_panel_settings.unwrap_or(false) {
        dock = dock.push(panel_settings(ctx));
    }
    let can_share = crate::call::stage::can_share(ctx);
    let sharing = voice.sharing.is_some();
    // Discord Phoenix's row of four, as wide as each other: the camera,
    // the screen, what's received (where its Activities are) and the
    // soundboard.
    let can_clip = crate::clips::can_clip(ctx);
    let activities_offered = crate::call::activities::offered(voice.room.as_deref());
    let pauses_all = call_rules_page::is_on(&ctx.layout.prefs, CallRules::PauseAllButton);
    if active
        && (voice.can_film
            || can_share
            || sharing
            || voice.soundboard.is_some()
            || can_clip
            || activities_offered
            || pauses_all)
    {
        let mut buttons = row![].spacing(8);
        let when = |message: Message| ready.then_some(message);
        // On a stage no camera or stream may start from the audience, or
        // with more on it than its server's video stages take, as
        // Discord's says.
        let refused = ctx
            .app
            .stage_video_refused()
            .map(backcord_iced_kit::i18n::tr);
        // With Flaming buttons, each in its fire, its icon light on the
        // dark ground; golden while on, crimson while it stops a stream.
        let flame = |tone, key| ctx.flames.map(|moving| Flame::new(tone, moving).seed(key));
        let tone = |on: bool| if on { Tone::On } else { Tone::Rest };
        let face = |icon, on: bool| {
            let ink = match ctx.flames {
                Some(_) => flames::ink(tone(on), theme.danger),
                None if on => theme.text,
                None => theme.secondary,
            };
            ctx.look.lively(icon, 20, ink)
        };
        // Panel Layout: the call panel's buttons it hides.
        let hides = |key| crate::settings::look_plugins::panel_hides(&ctx.layout.prefs, key);
        if voice.can_film && !hides("panel_hide_camera") {
            let on = voice.camera_phase != voice::CameraPhase::Off;
            let label = if let Some(why) = refused.filter(|_| !on) {
                why
            } else if voice.camera_phase == voice::CameraPhase::Starting {
                backcord_iced_kit::i18n::tr("Starting camera...")
            } else if on {
                backcord_iced_kit::i18n::tr("Turn off camera")
            } else {
                backcord_iced_kit::i18n::tr("Turn on camera")
            };
            // As the share button does, it opens a menu: the camera, its
            // quality, and turning it on or off.
            buttons = buttons.push(ctx.spot(controls::dock_button(
                face(if on { Icon::Video } else { Icon::VideoOff }, on),
                label,
                on,
                theme,
                when(Message::Call(Event::Open(Popup::Camera))).filter(|_| on || refused.is_none()),
                flame(tone(on), 1),
            )));
        }
        // While this account streams it's red, as Discord's, and a press
        // stops the stream there and then, without the call or a menu.
        if sharing {
            buttons = buttons.push(ctx.spot(controls::dock_stop_button(
                ctx.look.lively(
                    Icon::ScreenShareOff,
                    20,
                    match ctx.flames {
                        Some(_) => flames::ink(Tone::Danger, theme.danger),
                        None => theme.danger,
                    },
                ),
                backcord_iced_kit::i18n::tr("Stop streaming"),
                theme,
                ready.then_some(Message::Call(Event::StopSharing)),
                flame(Tone::Danger, 2),
            )));
        } else if can_share && !hides("panel_hide_share") {
            buttons = buttons.push(ctx.spot(controls::dock_button(
                face(Icon::ScreenShare, false),
                refused.unwrap_or_else(|| backcord_iced_kit::i18n::tr("Share your screen")),
                false,
                theme,
                when(Message::Call(Event::Open(Popup::Share))).filter(|_| refused.is_none()),
                flame(Tone::Rest, 2),
            )));
        }
        // Discord's Activities, started in the call's channel. The
        // received quality's limit is in the call's own controls.
        if activities_offered && !hides("panel_hide_activities") {
            let open = ctx.call.popup == Some(Popup::Activities);
            buttons = buttons.push(ctx.spot(controls::dock_button(
                face(Icon::Gamepad, open),
                backcord_iced_kit::i18n::tr("Activities"),
                open,
                theme,
                when(Message::Call(Event::Open(Popup::Activities))),
                flame(tone(open), 3),
            )));
        }
        if voice.soundboard.is_some() && !hides("panel_hide_soundboard") {
            buttons = buttons.push(ctx.spot(controls::dock_button(
                face(Icon::Soundboard, false),
                backcord_iced_kit::i18n::tr("Open Soundboard"),
                false,
                theme,
                when(Message::Call(Event::Open(Popup::QuickSounds))),
                flame(Tone::Rest, 4),
            )));
        }
        // Pause Everything Button: lit while something is off by it, which
        // a press puts back.
        if pauses_all {
            let on = ctx.call.paused_all.is_some();
            buttons = buttons.push(ctx.spot(controls::dock_button(
                face(if on { Icon::Play } else { Icon::Pause }, on),
                backcord_iced_kit::i18n::tr(if on {
                    "Go on as before"
                } else {
                    "Pause camera, mic and stream"
                }),
                on,
                theme,
                Some(Message::Call(Event::PauseAll)),
                flame(tone(on), 7),
            )));
        }
        // Save Clip, while clipping is on and a stream is shared or
        // watched, its keybind in its tooltip as Discord's.
        if can_clip {
            let label = match crate::clips::keybind(ctx) {
                Some(keys) => {
                    backcord_iced_kit::i18n::tr("Save Clip ({hotkey})").replace("{hotkey}", &keys)
                }
                None => backcord_iced_kit::i18n::tr("Save Clip").to_owned(),
            };
            buttons = buttons.push(ctx.spot(controls::dock_button(
                face(Icon::Clips, false),
                label,
                false,
                theme,
                when(Message::Clips(crate::clips::Event::Save)),
                flame(Tone::Rest, 5),
            )));
            // Save Screenshot beside it, as Discord's Clips has one.
            let label = match crate::clips::screenshot_keybind(ctx) {
                Some(keys) => format!(
                    "{} ({keys})",
                    backcord_iced_kit::i18n::tr("Save Screenshot")
                ),
                None => backcord_iced_kit::i18n::tr("Save Screenshot").to_owned(),
            };
            buttons = buttons.push(ctx.spot(controls::dock_button(
                face(Icon::Camera, false),
                label,
                false,
                theme,
                when(Message::Clips(crate::clips::Event::Screenshot)),
                flame(Tone::Rest, 6),
            )));
        }
        // Room over the row for its fire's tongues and sparks, clear of the
        // channel's line.
        let above = if ctx.flames.is_some() {
            flames::REACH - 6.0
        } else {
            0.0
        };
        dock = dock.push(container(buttons).padding(Padding {
            top: above,
            ..Padding::ZERO
        }));
    }
    let indent = |child: Element<'static, Message>| {
        container(child).padding(Padding {
            left: LEAD,
            ..Padding::ZERO
        })
    };
    if let Some(error) = &voice.error {
        dock = dock.push(indent(
            text(backcord_iced_kit::i18n::t(error))
                .size(14)
                .line_height(text::LineHeight::Absolute(18.0.into()))
                .color(theme.text)
                .into(),
        ));
        // A timeout takes the account out of voice: say for how long.
        let timeout = voice
            .room
            .as_deref()
            .and_then(|id| state.room(id))
            .and_then(|room| room.timed_out_until)
            .filter(|until| *until > backcord_core::clock::now_ms());
        if let Some(until) = timeout {
            dock = dock.push(indent(
                text(crate::composer::timed_out_line(
                    until,
                    ctx.layout.prefs.twelve_hour_clock,
                ))
                .size(14)
                .line_height(text::LineHeight::Absolute(18.0.into()))
                .color(theme.danger_text)
                .into(),
            ));
        }
    } else if let Some(warning) = &voice.warning {
        dock = dock.push(indent(
            text(backcord_iced_kit::i18n::t(warning))
                .size(14)
                .line_height(text::LineHeight::Absolute(17.0.into()))
                .color(crate::theme::legible(
                    theme.accent,
                    theme.sidebar,
                    theme.text,
                ))
                .into(),
        ));
    }
    if let Some(notice) = super::microphone_notice::view(ctx) {
        dock = dock.push(container(notice).padding(Padding {
            left: LEAD,
            ..Padding::ZERO
        }));
    }
    if let Some(notice) = super::headset_notice::view(ctx) {
        dock = dock.push(container(notice).padding(Padding {
            left: LEAD,
            ..Padding::ZERO
        }));
    }
    if let Some(note) = crate::clips::note_view(ctx) {
        dock = dock.push(note);
    }
    if rejoining {
        dock = dock.push(indent(
            text(backcord_iced_kit::i18n::tr(
                "BACKCORD joins the channel again by itself.",
            ))
            .size(14)
            .line_height(text::LineHeight::Absolute(18.0.into()))
            .color(theme.secondary)
            .into(),
        ));
    }
    if !active {
        let dismiss: Element<'a, Message> = controls::action(
            theme,
            if rejoining {
                backcord_iced_kit::i18n::tr("Stop reconnecting")
            } else {
                backcord_iced_kit::i18n::tr("Dismiss")
            },
            Kind::Ghost,
            Some(Message::Call(Event::DismissError)),
        )
        .small()
        .into();
        dock = dock.push(container(dismiss).padding(Padding {
            left: LEAD,
            ..Padding::ZERO
        }));
    }
    Some(dock.width(Length::Fill).into())
}

/// The call's channel and its server, as Discord Phoenix's line under
/// its status; a click opens the call, as Discord's does, underlined
/// while the pointer is on it. How the call is secured and for how long
/// it's run show in its tooltip.
fn detail_line<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let state = ctx.state;
    let voice = &state.voice;
    let server = voice.room.as_deref().and_then(|room| {
        state
            .servers
            .iter()
            .find(|server| server.channels.iter().any(|channel| channel == room))
    });
    let place = match server {
        Some(server) => format!("{} / {}", voice.name, server.name),
        None => voice.name.clone(),
    };
    let secured = if state.preview {
        backcord_iced_kit::i18n::tr("Sample")
    } else if voice.end_to_end {
        backcord_iced_kit::i18n::tr("End-to-end encrypted")
    } else {
        backcord_iced_kit::i18n::tr("Secure connection")
    };
    let (rest, lit) = (theme.secondary, theme.text);
    let said = place.clone();
    let line = button(
        container(
            // Cut short with "…", lit with the line.
            crate::elide::elide(place)
                .size(12)
                .color(if ctx.call.detail_lit { lit } else { rest }),
        )
        .center_y(Length::Fill),
    )
    .padding(0)
    .height(16)
    .on_press(Message::Call(Event::OpenCall))
    .style(move |_, status| iced::widget::button::Style {
        text_color: if lights(status) { lit } else { rest },
        ..Default::default()
    });
    let line = key_button(
        said,
        theme.text,
        2.0,
        Some(Message::Call(Event::OpenCall)),
        line,
    );
    let underline = ctx.call.detail_lit;
    // Under the line's foot, not below it: the dock keeps its height.
    let line: Element<'a, Message> = if underline {
        iced::widget::stack![
            line,
            container(controls::bar(lit, Length::Fill, 1))
                .height(Length::Fill)
                .align_y(Alignment::End)
        ]
        .into()
    } else {
        line
    };
    let mut tip = row![text(secured).size(14).font(BOLD).color(theme.text)]
        .spacing(6)
        .align_y(Alignment::Center);
    // The clock moves by itself, each second: no message, no view.
    if let Some((_, since)) = &ctx.call.since {
        tip = tip.push(clock(*since).size(14).color(theme.muted));
    }
    let tip = container(tip)
        .padding([0, 10])
        .height(32)
        .align_y(Alignment::Center)
        .style(controls::tip_style(theme));
    tooltip(
        mouse_area(line)
            .on_enter(Message::Call(Event::DetailLit(true)))
            .on_exit(Message::Call(Event::DetailLit(false))),
        tip,
        tooltip::Position::Top,
    )
    .gap(6)
    .into()
}

/// This account's screen in the dock: LIVE, or how it's starting, and
/// whom it streams to; and stopping it.
fn sharing_line<'a>(
    ctx: crate::ctx::Ctx<'a>,
    voice: &'a voice::State,
    sharing: &'a voice::Sharing,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let live = sharing.phase == voice::SharePhase::Live;
    let lead: Element<'a, Message> = if live {
        controls::live_pill(theme, None)
    } else {
        ctx.look.glyph(Icon::ScreenShare, 20, theme.accent).into()
    };
    let watchers = sharing.viewers.len();
    let words = if !live {
        super::stage::share_status(voice).to_owned()
    } else if watchers > 0 {
        backcord_iced_kit::i18n::t(format!("Streaming to {} · {watchers} watching", voice.name))
    } else {
        backcord_iced_kit::i18n::t(format!("Streaming to {}", voice.name))
    };
    row![
        container(lead)
            .width(LEAD)
            .align_x(Alignment::Start)
            .align_y(Alignment::Center),
        column![
            crate::elide::elide(super::stage::own_name(voice))
                .size(14)
                .line_height(18.0)
                .font(BOLD)
                .color(theme.text),
            watchers_tip(ctx, voice, sharing, words),
        ]
        .width(Length::Fill)
        .clip(true),
        dock_icon(
            ctx,
            Icon::ScreenShareOff,
            backcord_iced_kit::i18n::tr("Stop sharing"),
            theme.secondary,
            true,
            Some(Message::Call(Event::StopSharing)),
        ),
    ]
    .align_y(Alignment::Center)
    .into()
}

/// The stream's line under Your screen; while people watch, their names
/// in its tooltip.
fn watchers_tip<'a>(
    ctx: crate::ctx::Ctx<'a>,
    voice: &'a voice::State,
    sharing: &'a voice::Sharing,
    words: String,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let line = crate::elide::elide(words)
        .size(14)
        .line_height(16.0)
        .color(theme.muted);
    let names = watcher_names(voice, sharing);
    if names.is_empty() {
        return line.into();
    }
    iced::widget::tooltip(
        line,
        controls::tip(
            theme,
            backcord_iced_kit::i18n::t(format!("Watching: {}", names.join(", "))),
        ),
        iced::widget::tooltip::Position::Top,
    )
    .gap(6)
    .into()
}

/// Who watches this account's stream, by name as the call lists them.
pub fn watcher_names<'a>(voice: &'a voice::State, sharing: &voice::Sharing) -> Vec<&'a str> {
    voice
        .participants
        .iter()
        .filter(|person| !person.local && sharing.viewers.contains(&person.id))
        .map(|person| person.user.as_str())
        .collect()
}

/// VC Panel Settings: for the microphone and then the speakers, the device
/// in use, which opens its device menu as the account card's arrow does,
/// and the volume's slider, as that menu has it.
fn panel_settings<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let voice = &ctx.state.voice;
    let side = |input: bool| -> Element<'a, Message> {
        let (devices, chosen, icon, popup, label) = if input {
            (
                &voice.microphones,
                voice.microphone.as_deref(),
                Icon::Mic,
                Popup::Input,
                backcord_iced_kit::i18n::tr("Input options"),
            )
        } else {
            (
                &voice.speakers,
                voice.speaker.as_deref(),
                Icon::Headphones,
                Popup::Output,
                backcord_iced_kit::i18n::tr("Output options"),
            )
        };
        let (rows, current) = super::popups::device_rows(devices, chosen);
        let name = current
            .and_then(|current| rows.into_iter().nth(current))
            .unwrap_or_else(|| backcord_iced_kit::i18n::tr("System default").to_owned());
        let (rest, lit) = (theme.secondary, theme.text);
        let device = button(
            row![
                ctx.look.glyph(icon, 16, rest),
                crate::elide::elide(name).size(12).color(rest),
                ctx.look.glyph(Icon::ChevronDown, 14, rest),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .padding([2, 4])
        .width(Length::Fill)
        .on_press(Message::Call(Event::Open(popup)))
        .style(move |_, status| iced::widget::button::Style {
            text_color: if lights(status) { lit } else { rest },
            border: crate::style::round(4),
            ..Default::default()
        });
        let device = key_button(
            label,
            theme.text,
            4.0,
            Some(Message::Call(Event::Open(popup))),
            device,
        );
        let device = tooltip(
            ctx.spot(device),
            controls::tip(theme, label),
            tooltip::Position::Top,
        )
        .gap(6);
        column![device, super::popups::device::volume_slider(ctx, input)]
            .spacing(2)
            .into()
    };
    column![side(true), side(false)].spacing(8).into()
}

/// One of the dock's 32 px icon buttons: `ink` at rest, the text's under
/// the pointer, or the danger colour on its faint wash for a `danger` one.
fn dock_icon<'a>(
    ctx: crate::ctx::Ctx<'a>,
    icon: Icon,
    label: &'static str,
    ink: Color,
    danger: bool,
    message: Option<Message>,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let enabled = message.is_some();
    let rest = if enabled { ink } else { theme.faint };
    let lit_ink = if danger { theme.danger } else { theme.text };
    let lit = if danger {
        faded(theme.danger, 0.16)
    } else {
        crate::theme::mix(theme.panel, theme.overlay, 0.9)
    };
    // The icon in both inks, the lit one shown under the pointer.
    let faces = iced::widget::stack![ctx.look.glyph(icon, 20, rest).boxed(32),];
    // The lit one plays its move as the pointer comes on.
    let lit_face = container(ctx.look.lively(icon, 20, lit_ink)).center(32);
    let face = crate::widgets::Hover::new(faces, lit_face);
    let face = button(face)
        .padding(0)
        .width(32)
        .height(32)
        .on_press_maybe(message.clone())
        .style(move |_, status| iced::widget::button::Style {
            background: (enabled && lights(status)).then(|| lit.into()),
            border: crate::style::round(crate::account::RADIUS),
            ..Default::default()
        });
    let face = key_button(label, theme.text, crate::account::RADIUS, message, face);
    iced::widget::tooltip(
        face,
        controls::tip(theme, label),
        iced::widget::tooltip::Position::Top,
    )
    .gap(6)
    .into()
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_call_time_reads_as_a_clock() {
        use std::time::Duration;
        assert_eq!(super::elapsed(Duration::from_secs(42)), "0:42");
        assert_eq!(super::elapsed(Duration::from_secs(725)), "12:05");
        assert_eq!(super::elapsed(Duration::from_secs(3723)), "1:02:03");
    }
}
