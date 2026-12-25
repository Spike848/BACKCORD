//! The account's card at the foot of the rail and the sidebar, as Discord
//! Phoenix's: one card holding the call's dock while there's a call, then
//! the account's row: the avatar with its presence, the name and what the
//! account is up to (its username under the pointer), then the mic, the
//! headphones and Settings.

use backcord_core::{
    application::AppState,
    chat::{CustomStatus, Presence},
    voice,
};
use iced::{
    Alignment, Element, Length, Padding, Point, Size,
    widget::{button, column, container, mouse_area, row, tooltip},
};

use crate::{
    app::{App, Message},
    call::lights::lamp,
    controls::{self, bar, lights},
    fonts::BOLD,
    looks::{Status, one_line},
    people::StatusInk,
    pictures::{Face, Icon},
    style::{corners, faded, rounded},
    theme::rgb,
    widgets::{PlateRow, press::key_button},
};
use backcord_iced_kit::widgets::flames::{self, Flame, Tone};

/// The account's row, as Discord Phoenix's, measured.
pub const ROW: f32 = 56.0;
/// The card's height with no call over the row: the row in a 1 px edge.
pub const HEIGHT: f32 = ROW + 2.0;
/// The card's inset from the window's edges.
pub const INSET: f32 = 8.0;
/// The card's corners, and its buttons'.
pub const RADIUS: f32 = 8.0;
/// The room inside the card's edge, each side, so its first and last
/// controls sit 12 px in, as Discord Phoenix's.
pub const PAD: f32 = 11.0;
/// The avatar on the card, and where its presence's 16 px dot goes: at
/// its bottom right.
const AVATAR: f32 = 32.0;
const DOT_AT: f32 = AVATAR - 13.0;
/// The card's buttons, a device's caret beside its toggle, and the room
/// between a device's pair and the next.
const SIDE: f32 = 32.0;
const CARET: f32 = 16.0;
const GAP: f32 = 8.0;

/// What the card shows of the account.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Account {
    pub name: String,
    pub username: String,
    pub avatar: Option<String>,
    pub presence: Option<Presence>,
    pub status: Status,
    /// In a call, and muted or deafened there; out of one, how calls are
    /// joined.
    pub in_call: bool,
    pub muted: bool,
    pub deafened: bool,
    /// The call's voice is through, so its mute and deafen act; while it
    /// leaves they wait.
    pub ready: bool,
    /// The call is still connecting: mute and deafen say how it starts, as
    /// they do out of a call.
    pub joining: bool,
    /// Lit while the microphone carries voice in the call; none out of one,
    /// or while it's muted there.
    pub light: Option<voice::Light>,
    /// This account in the call, and its avatar there: whose profile's
    /// colours its ring takes with Speaking lights in profile colours.
    pub caller: Option<(String, Option<String>)>,
    /// Discord is linked, so the avatar and the name open the status's
    /// popover.
    pub linked: bool,
    /// The dot shown without a Discord presence: the preview's, or whether
    /// the account syncs.
    pub dot: Dot,
}

/// What the dot on an account with no Discord presence says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Dot {
    #[default]
    Preview,
    Online,
    Offline,
}

impl Account {
    /// Mute and deafen say how a call starts: out of one, and while one
    /// connects, which starts as they say once it has.
    pub(crate) fn sets_join(&self) -> bool {
        !self.in_call || self.joining
    }

    /// Shown muted: in a call, as it is; out of one or while one connects,
    /// as calls are joined.
    pub(crate) fn shown_muted(&self, join: (bool, bool)) -> bool {
        if self.sets_join() {
            !join.0 || join.1
        } else {
            self.muted
        }
    }

    pub(crate) fn shown_deafened(&self, join: (bool, bool)) -> bool {
        if self.sets_join() {
            join.1
        } else {
            self.deafened
        }
    }
}

/// Whose mute and deafening are kept ([`crate::layout::Hushed`]): the
/// Discord account's, or with none linked the Matrix one's.
pub(crate) fn whose(state: &AppState) -> Option<&str> {
    state.discord_user.as_deref().or(state.account.as_deref())
}

/// How this account's next call starts: unmuted, and deafened.
pub(crate) fn joins(app: &App) -> (bool, bool) {
    app.layout.joins(whose(app.client.state()))
}

/// How this account shows muted and deafened: as it is in the call, or how
/// it joins one, while it's in none or the call connects.
pub(crate) fn silenced(app: &App) -> (bool, bool) {
    let join = joins(app);
    (
        app.account.shown_muted(join),
        app.account.shown_deafened(join),
    )
}

/// What a custom status says, and its custom emoji's picture.
fn custom_words(status: &CustomStatus) -> (String, Option<String>) {
    let text = status.text.trim();
    match (&status.emoji, &status.emoji_id) {
        (_, Some(id)) => (
            one_line(text),
            backcord_core::discord::custom_emoji_picture(id, status.emoji_animated),
        ),
        (Some(emoji), None) if text.is_empty() => (emoji.clone(), None),
        (Some(emoji), None) => (one_line(&format!("{emoji} {text}")), None),
        (None, None) => (one_line(text), None),
    }
}

/// The card, from the core's state.
pub fn account(state: &AppState) -> Account {
    // The profile's name, else the account's id with a Matrix id's server
    // left off.
    let id = state.account.as_deref().unwrap_or("Preview");
    // A name that draws nothing (kept from before, or typed so) would leave
    // the card and Settings' column with no name: the username shows there.
    let blank = backcord_core::backcord_discord::ready::blank_name;
    let name = match state.account_name.as_deref() {
        Some(name) if !blank(name) => Some(name),
        Some(_) => state.account_username.as_deref(),
        None => None,
    };
    let name = name.unwrap_or_else(|| {
        id.strip_prefix('@')
            .and_then(|rest| rest.split_once(':'))
            .map_or(id, |(local, _)| local)
    });
    let live = state.online && !state.preview;
    let custom = state
        .custom_status
        .as_ref()
        .filter(|_| live)
        .map(custom_words);
    // The game shown as playing: alone it names the game, before a custom
    // status it adds a bullet.
    let playing = state
        .discord_playing
        .as_ref()
        .filter(|_| live && state.discord_show_game);
    let words = if state.preview {
        backcord_iced_kit::i18n::tr("Local only").to_owned()
    } else if let Some((words, _)) = &custom {
        words.clone()
    } else if let Some(playing) = playing {
        playing.name.clone()
    } else if let Some(status) = &state.account_status {
        backcord_iced_kit::i18n::t(status)
    } else if state.online {
        backcord_iced_kit::i18n::tr("Online").to_owned()
    } else {
        backcord_iced_kit::i18n::tr("Offline, sync paused").to_owned()
    };
    let presence = if cfg!(feature = "matrix") || state.preview {
        None
    } else if !state.discord_online {
        Some(Presence::Offline)
    } else {
        Some(match state.discord_presence.as_deref() {
            Some("idle") => Presence::Idle,
            Some("dnd") => Presence::DoNotDisturb,
            Some("invisible") => Presence::Offline,
            _ => Presence::Online,
        })
    };
    let mut account = Account {
        name: name.to_owned(),
        username: state.account_username.clone().unwrap_or_default(),
        avatar: state.account_avatar.clone(),
        presence,
        status: Status {
            words,
            emoji: custom.and_then(|(_, emoji)| emoji),
            icon: u8::from(playing.is_some()),
            bullet: playing.is_some() && state.custom_status.is_some(),
        },
        in_call: state.voice.active(),
        muted: state.voice.muted,
        deafened: state.voice.deafened,
        ready: matches!(
            state.voice.phase,
            voice::Phase::Connected | voice::Phase::Reconnecting
        ),
        joining: state.voice.phase == voice::Phase::Joining,
        // As the account's own tile in the call rings.
        light: state
            .voice
            .participants
            .iter()
            .find(|person| person.local && state.voice.active())
            .and_then(crate::call::light)
            .cloned(),
        caller: state
            .voice
            .participants
            .iter()
            .find(|person| person.local)
            .map(|person| (person.person.clone(), person.avatar.clone())),
        linked: state.discord_linked || state.servers.iter().any(|server| server.discord),
        dot: if state.preview {
            Dot::Preview
        } else if state.online {
            Dot::Online
        } else {
            Dot::Offline
        },
    };
    // LarpCord: the profile this computer shows the account with.
    crate::larpcord::dress_account(&mut account, state.discord_user.as_deref());
    account
}

/// What's done on the card.
#[derive(Clone, Debug)]
pub enum Event {
    Point(bool),
    Mute,
    Deafen,
    /// Offline: connect again now, not when the backend next tries.
    Reconnect,
    /// Mic Test Button: Settings' mic test, from the account card.
    MicTest,
    /// Account Panel Server Profile: this account's profile as the
    /// server open shows it.
    ServerProfile,
}

pub fn update(app: &mut App, event: Event) -> iced::Task<Message> {
    match event {
        Event::Point(pointed) => {
            app.account_pointed = pointed;
            return app.ask();
        }
        // In a call they toggle once its voice is through; out of one
        // they say how the next starts, and while one connects how it does.
        Event::Mute | Event::Deafen if app.account.sets_join() => {
            crate::call::toggle_on_join(app, matches!(event, Event::Deafen));
            return iced::Task::none();
        }
        Event::Mute | Event::Deafen if !app.account.ready => return iced::Task::none(),
        Event::Mute => {
            if app.account.muted {
                crate::call::explain_server(app);
            }
            app.client
                .dispatch(backcord_core::application::Action::Voice(
                    voice::Command::Mute(!app.account.muted),
                ));
        }
        Event::Deafen => {
            if app.account.deafened {
                crate::call::explain_server(app);
            }
            app.client
                .dispatch(backcord_core::application::Action::Voice(
                    voice::Command::Deafen(!app.account.deafened),
                ));
        }
        Event::Reconnect if app.client.state().busy => return iced::Task::none(),
        Event::Reconnect => app
            .client
            .dispatch(backcord_core::application::Action::RetrySync),
        Event::MicTest => {
            let [open, test] = crate::settings::mic_test_messages();
            return app.update(open).chain(iced::Task::done(test));
        }
        Event::ServerProfile => {
            if let Some(me) = app.client.state().discord_user.clone() {
                app.client
                    .dispatch(backcord_core::application::Action::ShowProfile {
                        user: me,
                        large: true,
                    });
            }
        }
    }
    app.sync()
}

/// The card, inset from the rail's and the sidebar's edges, as Discord
/// Phoenix's: on the raised ground in a faint edge, the suggestion of an
/// audio device just plugged in at its top while there's one, the call's
/// dock while there's a call, then the account's row.
pub fn view<'a>(ctx: crate::ctx::Ctx<'a>) -> Element<'a, Message> {
    // Its icons in Neon icons and text's glow, the dock's too.
    let ctx = crate::pictures::lit(ctx);
    let theme = ctx.look.theme;
    let ground = theme.raised;
    let edge = seam(theme);
    let mut body = column![];
    if let Some(suggestion) = crate::call::new_device::view(ctx) {
        body = body.push(suggestion).push(bar(edge, Length::Fill, 1));
    }
    // The Quest bar on the card's side toward the lists, so the account's
    // row stays where what opens from it is placed.
    let quest = crate::quest_bar::view(ctx);
    let top = crate::free_layout::card_top(ctx.layout);
    let (over, under) = if top { (None, quest) } else { (quest, None) };
    if let Some(quest) = over {
        body = body.push(quest).push(bar(edge, Length::Fill, 1));
    }
    // Free Layout may float the dock apart (`free_layout::voice_card`).
    let dock = if crate::free_layout::voice_apart(ctx.layout) {
        None
    } else {
        crate::call::dock::view(ctx)
    };
    let docked = dock.is_some();
    if let Some(dock) = dock {
        body = body.push(dock).push(bar(edge, Length::Fill, 1));
    }
    let mut body = body.push(account_row(ctx, docked));
    if let Some(quest) = under {
        body = body.push(bar(edge, Length::Fill, 1)).push(quest);
    }
    container(
        container(container(body).padding(1).clip(true)).style(move |_| container::Style {
            background: Some(ground.into()),
            border: iced::Border {
                color: edge,
                width: 1.0,
                radius: RADIUS.into(),
            },
            ..Default::default()
        }),
    )
    .padding(Padding {
        left: INSET,
        right: INSET,
        bottom: INSET,
        top: INSET,
    })
    .into()
}

/// The card's faint edge, and the line between the call and the account:
/// a third of the way from the raised ground to the theme's lines.
pub fn seam(theme: &crate::theme::Theme) -> iced::Color {
    crate::theme::mix(theme.raised, theme.line, 0.65)
}

/// The account's row: the avatar, the name over what it's up to (a
/// speaker first while in a call), the mic's and the headphones' toggles
/// each with its menu's caret, and Settings.
fn account_row<'a>(ctx: crate::ctx::Ctx<'a>, docked: bool) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let account = ctx.account;
    let pointed = ctx.account_pointed;
    let state = ctx.state;
    let ground = theme.raised;
    let decoration = state
        .cosmetics
        .decoration(state.account_decoration.as_deref());
    let face = ctx.face(
        // Round as the ring lit while speaking, whatever avatars' corners.
        Face::new(account.avatar.as_deref(), &account.name, AVATAR)
            .round()
            .ring(speaking_ring(ctx, account).map(|(colours, light)| (colours, lamp(light))))
            .decoration(decoration, true)
            .dot(
                account
                    .presence
                    .map(|presence| (presence, rgb(ground), Point::new(DOT_AT, DOT_AT))),
            ),
    );
    let face = ring_and_dot(ctx, account, face);
    let second: Element<'a, Message> = if pointed && !account.username.is_empty() {
        crate::elide::elide(account.username.as_str())
            .size(12)
            .color(theme.secondary)
            .into()
    } else {
        let words = ctx.status_line(
            &account.status,
            StatusInk {
                ink: theme.secondary,
                // Moving always, not only under the pointer: pointed at,
                // the username takes its place.
                ..StatusInk::under_name(ctx.look.theme, 1.0).playing(true)
            },
        );
        // In a call, Discord's small speaker first, in the call's green.
        if account.in_call {
            row![ctx.look.glyph(Icon::Volume, 12, theme.live), words]
                .spacing(4)
                .align_y(Alignment::Center)
                .into()
        } else {
            words
        }
    };
    let lit = theme.wash(0.08);
    let open = account
        .linked
        .then_some(Message::Status(crate::status::Event::Toggle));
    let names = mouse_area(
        container(
            column![
                crate::elide::elide(account.name.as_str())
                    .size(14)
                    .font(BOLD)
                    .color(theme.text),
                second
            ]
            .spacing(1)
            .width(Length::Fill),
        )
        .padding([0, 4])
        .height(Length::Fill)
        .width(Length::Fill)
        .align_y(Alignment::Center)
        .clip(true)
        .style(move |_| {
            if pointed {
                rounded(lit, 6)
            } else {
                Default::default()
            }
        }),
    )
    .on_enter(Message::Account(Event::Point(true)))
    .on_exit(Message::Account(Event::Point(false)));
    // Account Panel Server Profile: a right click shows the server's view.
    let names = if crate::settings::people_plus::Switch::AccountServerProfile.on(&ctx.layout.prefs)
    {
        names.on_right_press(Message::Account(Event::ServerProfile))
    } else {
        names
    };
    let names = match open.clone() {
        Some(open) => names
            .on_press(open)
            .interaction(iced::mouse::Interaction::Pointer),
        None => names,
    };
    let join = ctx.layout.joins(whose(ctx.state));
    let (mic, mic_label) = if account.shown_muted(join) {
        (
            Icon::MicOff,
            if account.sets_join() {
                backcord_iced_kit::i18n::tr("Join calls unmuted")
            } else {
                backcord_iced_kit::i18n::tr("Unmute")
            },
        )
    } else {
        (
            Icon::Mic,
            if account.sets_join() {
                backcord_iced_kit::i18n::tr("Join calls muted")
            } else {
                backcord_iced_kit::i18n::tr("Mute")
            },
        )
    };
    let (ear, ear_label) = if account.shown_deafened(join) {
        (
            Icon::HeadphoneOff,
            if account.sets_join() {
                backcord_iced_kit::i18n::tr("Join calls undeafened")
            } else {
                backcord_iced_kit::i18n::tr("Undeafen")
            },
        )
    } else {
        (
            Icon::Headphones,
            if account.sets_join() {
                backcord_iced_kit::i18n::tr("Join calls deafened")
            } else {
                backcord_iced_kit::i18n::tr("Deafen")
            },
        )
    };
    let toggles = account.sets_join() || account.ready;
    let toggle = |event| toggles.then_some(Message::Account(event));
    // Panel Layout: Mute and Deafen shown or not, Settings first or last.
    let (show_mic, show_ear, settings_first) =
        crate::settings::look_plugins::panel(&ctx.layout.prefs);
    let settings = || {
        tinted_button(
            ctx,
            Icon::Settings,
            backcord_iced_kit::i18n::tr("Settings"),
            theme.secondary,
            20,
            Some(Message::Settings(crate::settings::Event::Reopen)),
        )
    };
    let mut controls = row![].spacing(GAP).align_y(Alignment::Center);
    if settings_first {
        controls = controls.push(settings());
    }
    if show_mic {
        controls = controls.push(device_pair(
            ctx,
            (mic, mic_label, toggle(Event::Mute)),
            (
                backcord_iced_kit::i18n::tr("Input options"),
                crate::call::Popup::Input,
            ),
            account.shown_muted(join),
        ));
    }
    if show_ear {
        controls = controls.push(device_pair(
            ctx,
            (ear, ear_label, toggle(Event::Deafen)),
            (
                backcord_iced_kit::i18n::tr("Output options"),
                crate::call::Popup::Output,
            ),
            account.shown_deafened(join),
        ));
    }
    // Game Activity Toggle's gamepad, struck through while the game isn't
    // shared.
    let controls = match crate::quick_tools::game_button(ctx, account.linked) {
        Some((icon, label, off, message)) => controls.push(tinted_button(
            ctx,
            icon,
            label,
            if off { theme.danger } else { theme.secondary },
            20,
            Some(message),
        )),
        None => controls,
    };
    // Spotify Activity Toggle's note, struck through while the song is
    // hidden.
    let controls = match crate::status_plugins::spotify_button(ctx, account.linked) {
        Some((icon, label, off, message)) => controls.push(tinted_button(
            ctx,
            icon,
            label,
            if off { theme.danger } else { theme.secondary },
            20,
            Some(message),
        )),
        None => controls,
    };
    // Offline, Reconnect before Settings.
    let controls = if !state.preview && !state.online {
        controls.push(tinted_button(
            ctx,
            Icon::Refresh,
            backcord_iced_kit::i18n::tr("Reconnect"),
            theme.secondary,
            20,
            (!state.busy).then_some(Message::Account(Event::Reconnect)),
        ))
    } else {
        controls
    };
    // Mic Test Button: the mic test, a click away.
    let controls = if ctx.layout.prefs.mic_test_button.unwrap_or(true) {
        controls.push(tinted_button(
            ctx,
            Icon::NoiseBars,
            backcord_iced_kit::i18n::tr("Mic Test"),
            theme.secondary,
            20,
            Some(Message::Account(Event::MicTest)),
        ))
    } else {
        controls
    };
    let controls = if settings_first {
        controls
    } else {
        controls.push(settings())
    };
    let face: Element<'a, Message> = match open {
        Some(open) => mouse_area(face)
            .on_press(open)
            .interaction(iced::mouse::Interaction::Pointer)
            .into(),
        None => face,
    };
    let card = row![
        face,
        container(names).padding([8, 0]).height(Length::Fill),
        controls,
    ]
    // A little more room before the buttons' fire.
    .spacing(if ctx.flames.is_some() { 6 } else { 4 })
    .padding([0.0, PAD])
    .height(ROW)
    .align_y(Alignment::Center);
    // The account's nameplate covers the row to the card's edge, playing,
    // and brighter under the pointer: its foot's corners (and its top's,
    // with no call above it) are those inside the card's edge.
    let inside = inside_edge();
    let top = if docked { 0.0 } else { inside };
    let corners = [top, top, inside, inside];
    let size = Size::new(row_width(ctx.layout), ROW);
    match crate::members::account_plate_covering(ctx, size, corners, pointed, true) {
        Some((plate, palette)) => PlateRow::new(card, Some(plate), palette, ground, 0.0, 1.0)
            .account()
            .corners(corners)
            .into(),
        None => card.into(),
    }
}

/// The width of the account's row: the card's, across the foot of the
/// rail and the sidebar, inside its edge.
fn row_width(layout: &crate::layout::Layout) -> f32 {
    crate::free_layout::card_column(layout) - 2.0 * INSET - 2.0
}

/// The radius that the renderers, scaling corners by Appearance's Corner
/// roundness, draw as the card's own less its 1 px edge: what fills the
/// card meets the inside of its edge, as round, with no gap and nothing
/// past it.
fn inside_edge() -> f32 {
    let drawn = backcord_iced_kit::renderer::corner(RADIUS, f32::INFINITY);
    if drawn <= 1.0 {
        return 0.0;
    }
    // The renderers scale what they're given by `drawn / RADIUS`.
    (drawn - 1.0) * RADIUS / drawn
}

/// A device's toggle and the caret of its menu, joined as Discord
/// Phoenix's: each lit on its own under the pointer, both on a red wash
/// with the glyphs red while the device is off. The menu opens above the
/// caret.
fn device_pair<'a>(
    ctx: crate::ctx::Ctx<'a>,
    (icon, label, message): (Icon, &'static str, Option<Message>),
    (menu, popup): (&'static str, crate::call::Popup),
    off: bool,
) -> Element<'a, Message> {
    let theme = ctx.look.theme;
    let tone = if off { Tone::Danger } else { Tone::Rest };
    // With Flaming buttons the pair burns as one, on its fire's dark
    // ground, each half a touch lighter under the pointer.
    let (rest, lit, ink) = match ctx.flames {
        Some(_) => (
            None,
            iced::Color::WHITE.scale_alpha(0.08),
            flames::ink(tone, theme.danger),
        ),
        None if off => (
            Some(faded(theme.danger, 0.13)),
            faded(theme.danger, 0.22),
            theme.danger,
        ),
        None => (None, theme.wash(0.1), theme.secondary),
    };
    let enabled = message.is_some();
    let half = |face: Element<'a, Message>,
                width: f32,
                radius: [f32; 4],
                message: Option<Message>,
                label: &'static str| {
        let pressable = message.is_some();
        let pressed = button(container(face).center(Length::Fill))
            .padding(0)
            .width(width)
            .height(SIDE)
            .on_press_maybe(message.clone())
            .style(move |_, status| button::Style {
                background: if pressable && lights(status) {
                    Some(lit.into())
                } else {
                    rest.map(Into::into)
                },
                border: crate::style::round(corners(radius)),
                ..Default::default()
            });
        let pressed = key_button(label, theme.accent, RADIUS, message, pressed);
        tooltip(pressed, controls::tip(theme, label), tooltip::Position::Top).gap(6)
    };
    let glyph = ctx
        .look
        .glyph(icon, 20, if enabled { ink } else { theme.faint });
    let caret = ctx.look.glyph(Icon::ChevronDown, 14, ink);
    let pair = row![
        half(
            glyph.into(),
            SIDE,
            [RADIUS, 0.0, 0.0, RADIUS],
            message,
            label
        ),
        ctx.spot(half(
            caret.into(),
            CARET,
            [0.0, RADIUS, RADIUS, 0.0],
            Some(Message::Call(crate::call::Event::Open(popup))),
            menu,
        )),
    ]
    .spacing(1)
    .align_y(Alignment::Center);
    match ctx.flames {
        Some(moving) => flames::flames(
            pair,
            Flame::new(tone, moving).radius(RADIUS).seed(key(menu)),
        ),
        None => pair.into(),
    }
}

/// The speaking ring's colours, and the light it shows by, lit while the
/// microphone carries voice: green, or with Speaking lights in profile
/// colours the profile's gradient or colour, as the call's ring takes them.
fn speaking_ring<'a>(
    ctx: crate::ctx::Ctx<'_>,
    account: &'a Account,
) -> Option<((iced::Color, iced::Color), &'a voice::Light)> {
    let light = account.light.as_ref()?;
    let live = ctx.look.theme.live;
    let colours = account
        .caller
        .as_ref()
        .and_then(|(user, avatar)| crate::call::lights::colours(ctx, user, avatar.as_deref()))
        .unwrap_or((live, live));
    Some((colours, light))
}

/// The avatar in the green ring while the microphone carries voice, and,
/// with no Discord presence to show, a dot saying whether the account
/// syncs: the accent in the preview, green online, grey offline.
fn ring_and_dot<'a>(
    ctx: crate::ctx::Ctx<'a>,
    account: &Account,
    face: Element<'a, Message>,
) -> Element<'a, Message> {
    use iced::widget::{Space, pin, stack};
    let theme = ctx.look.theme;
    // The speaking ring's glow under the face; the ring itself is the
    // face's, over the picture's edge and under its decoration.
    let mut layers = stack![];
    if let Some(((top, bottom), light)) = speaking_ring(ctx, account) {
        let [upper, lower] = backcord_iced_kit::style::glows(top, bottom, AVATAR);
        let shadows = if top == bottom {
            vec![upper]
        } else {
            vec![upper, lower]
        };
        for shadow in shadows {
            let light = light.clone();
            layers = layers.push(container(Space::new()).width(AVATAR).height(AVATAR).style(
                move |_| {
                    // Read as it's drawn: nothing is built as it changes.
                    if !crate::call::lights::drawn(&light) {
                        return Default::default();
                    }
                    iced::widget::container::Style {
                        border: iced::Border::default()
                            .rounded(backcord_iced_kit::renderer::ALWAYS_ROUND),
                        shadow,
                        ..Default::default()
                    }
                },
            ));
        }
    }
    layers = layers.push(face);
    if account.presence.is_none() {
        let ink = match account.dot {
            Dot::Preview => theme.accent,
            Dot::Online => crate::style::good(theme),
            Dot::Offline => theme.faint,
        };
        let ground = theme.raised;
        let dot = container(
            container(Space::new())
                .width(10)
                .height(10)
                .style(move |_| rounded(ink, backcord_iced_kit::renderer::ALWAYS_ROUND)),
        )
        .width(16)
        .height(16)
        .center(16)
        .style(move |_| rounded(ground, backcord_iced_kit::renderer::ALWAYS_ROUND));
        layers = layers.push(pin(dot).x(DOT_AT).y(DOT_AT));
    }
    layers.width(AVATAR).height(AVATAR).into()
}

/// An icon button of the card's, 32 px with its corners, its glyph in
/// `ink`; greyed without a message.
fn tinted_button<'a>(
    ctx: crate::ctx::Ctx<'a>,
    icon: Icon,
    label: &'static str,
    ink: iced::Color,
    glyph: u32,
    message: Option<Message>,
) -> Element<'a, Message> {
    let Some(moving) = ctx.flames else {
        let face = ctx.look.glyph(icon, glyph, ink);
        return ctx
            .look
            .face_button(face, SIDE, label, message)
            .radius(RADIUS)
            .into();
    };
    // In its fire, its icon light on the fire's dark ground.
    let theme = ctx.look.theme;
    let enabled = message.is_some();
    let ink = flames::ink(Tone::Rest, theme.danger);
    let face = ctx
        .look
        .glyph(icon, glyph, if enabled { ink } else { faded(ink, 0.5) });
    let pressed = button(container(face).center(Length::Fill))
        .padding(0)
        .width(SIDE)
        .height(SIDE)
        .on_press_maybe(message.clone())
        .style(move |_, status| button::Style {
            background: (enabled && lights(status))
                .then(|| iced::Color::WHITE.scale_alpha(0.08).into()),
            border: crate::style::round(RADIUS),
            ..Default::default()
        });
    let pressed = key_button(label, theme.accent, RADIUS, message, pressed);
    let burning = flames::flames(
        pressed,
        Flame::new(Tone::Rest, moving)
            .radius(RADIUS)
            .seed(key(label))
            .enabled(enabled),
    );
    tooltip(burning, controls::tip(theme, label), tooltip::Position::Top)
        .gap(6)
        .into()
}

/// A button's own key for its fire's cracks, from words of its that
/// don't change with its state.
fn key(words: &str) -> u32 {
    words.bytes().fold(17u32, |key, byte| {
        key.wrapping_mul(31).wrapping_add(u32::from(byte))
    })
}
