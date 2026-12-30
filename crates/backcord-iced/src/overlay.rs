//! The game overlay, as Discord's: who is in the call and who speaks, and
//! text chat notifications, over whatever is in front, games included.
//! Discord injects its overlay into a game; BACKCORD draws a window of its
//! own instead, transparent, undecorated, above every other, out of the
//! taskbar and out of screen captures, that the pointer goes through while
//! it's locked. So it shows over games in a window or borderless full
//! screen, not over exclusive full screen, which hides every other window;
//! and on Wayland the desktop may not keep it above. On Windows the desktop
//! raises it again over a game in front, and says when a game in exclusive
//! full screen hid it (`Desktop::hold_overlay`, `src/overlay_window.rs`).
//!
//! It's off unless Settings turn it on (Game Overlay); then it opens as a
//! call starts and closes as it ends. Toggle Overlay hides it and shows it
//! again; Toggle Overlay Lock lets the pointer onto it, to move it, and
//! back through it. Unlocked, its bar has Mute, Deafen and Disconnect: a
//! small call window above everything else.

mod lit;

use std::collections::VecDeque;

use iced::{
    Alignment, Background, Border, Color, Element, Length, Point, Size, Task,
    widget::{Space, column, container, mouse_area, row, text},
    window,
};

use self::lit::Lit;
use crate::{
    app::{App, Message},
    controls::{self, Kind},
    pictures::Icon,
    widgets::press::ByKeys as _,
};

/// The name the overlay's theme goes by, which gives its window a
/// transparent ground (`App::window_style`).
pub const THEME: &str = "BACKCORD Overlay";

/// Its window's size: the voice widget's column and the notifications under
/// it.
const SIZE: Size = Size::new(300.0, 460.0);
/// From the screen's edges.
const MARGIN: f32 = 16.0;
/// Notifications shown at once, and for how long.
const NOTES: usize = 3;
const NOTE_FOR: std::time::Duration = std::time::Duration::from_secs(8);

/// Which corner of the screen it keeps to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Corner {
    #[default]
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Corner {
    pub const ALL: [Corner; 4] = [
        Corner::TopLeft,
        Corner::TopRight,
        Corner::BottomLeft,
        Corner::BottomRight,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Corner::TopLeft => "Top Left",
            Corner::TopRight => "Top Right",
            Corner::BottomLeft => "Bottom Left",
            Corner::BottomRight => "Bottom Right",
        }
    }

    /// Where its window goes on a monitor, as iced asks: plain functions,
    /// one a corner.
    fn position(self) -> window::Position {
        fn left_top(_: Size, _: Size) -> Point {
            Point::new(MARGIN, MARGIN)
        }
        fn right_top(window: Size, monitor: Size) -> Point {
            Point::new(monitor.width - window.width - MARGIN, MARGIN)
        }
        fn left_bottom(window: Size, monitor: Size) -> Point {
            Point::new(MARGIN, monitor.height - window.height - MARGIN * 4.0)
        }
        fn right_bottom(window: Size, monitor: Size) -> Point {
            Point::new(
                monitor.width - window.width - MARGIN,
                monitor.height - window.height - MARGIN * 4.0,
            )
        }
        window::Position::SpecificWith(match self {
            Corner::TopLeft => left_top,
            Corner::TopRight => right_top,
            Corner::BottomLeft => left_bottom,
            Corner::BottomRight => right_bottom,
        })
    }

    fn bottom(self) -> bool {
        matches!(self, Corner::BottomLeft | Corner::BottomRight)
    }

    fn right(self) -> bool {
        matches!(self, Corner::TopRight | Corner::BottomRight)
    }
}

/// Display Names and Display Users, as Discord's voice widget offers them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Display {
    #[default]
    Always,
    OnlyWhileSpeaking,
    Never,
}

impl Display {
    pub fn label(self) -> &'static str {
        match self {
            Display::Always => "Always",
            Display::OnlyWhileSpeaking => "Only While Speaking",
            Display::Never => "Never",
        }
    }

    /// The light it comes and goes with, if it does.
    fn follows(self, light: &backcord_core::voice::Light) -> Option<backcord_core::voice::Light> {
        (self == Display::OnlyWhileSpeaking).then(|| light.clone())
    }
}

/// The overlay as Settings keep it, under `overlay` in `layout.json`.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct OverlayPrefs {
    /// Enable Overlay: off unless turned on.
    pub enabled: bool,
    /// Avatar Size: large, or small.
    pub large_avatars: bool,
    pub names: Display,
    /// Display Users: always or only while speaking (never isn't offered).
    pub users: Display,
    pub corner: Corner,
    /// Opacity of its ground, 0 to 1.
    pub opacity: f32,
    /// Show text chat notifications.
    pub notifications: bool,
}

impl Default for OverlayPrefs {
    fn default() -> Self {
        Self {
            enabled: false,
            large_avatars: true,
            names: Display::Always,
            users: Display::Always,
            corner: Corner::TopLeft,
            opacity: 0.8,
            notifications: true,
        }
    }
}

/// A text chat notification shown on it.
struct Note {
    number: u64,
    title: String,
    body: String,
}

/// Its window while open, and what it shows.
#[derive(Default)]
pub struct Overlay {
    pub id: Option<window::Id>,
    /// Toggle Overlay hid it: its window stays, empty.
    pub hidden: bool,
    /// The pointer goes through it to what's under.
    pub locked: bool,
    /// It was hidden as a game's own setting closed it: it's back hidden.
    kept_hidden: bool,
    theme: Option<iced::Theme>,
    notes: VecDeque<Note>,
    counted: u64,
}

impl Overlay {
    /// The account was left: the messages it was told of go.
    pub(crate) fn account_left(&mut self) {
        self.notes.clear();
    }

    /// Closed, keeping the count of notifications: an Expire of one shown
    /// before can't close a new one.
    pub(crate) fn fresh(&self) -> Overlay {
        Overlay {
            counted: self.counted,
            ..Overlay::default()
        }
    }
}

#[derive(Clone, Debug)]
pub enum Event {
    /// Toggle Overlay.
    Toggle,
    /// Toggle Overlay Lock.
    ToggleLock,
    /// A press on it while unlocked, which moves it.
    Drag,
    /// The notification with this number has been shown long enough.
    Expire(u64),
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    let Some(id) = app.overlay.id else {
        return Task::none();
    };
    match event {
        Event::Toggle => {
            app.overlay.hidden = !app.overlay.hidden;
            if app.overlay.hidden && !app.overlay.locked {
                return lock(app, true);
            }
            Task::none()
        }
        Event::ToggleLock => {
            if app.overlay.hidden {
                return Task::none();
            }
            let locked = !app.overlay.locked;
            lock(app, locked)
        }
        Event::Drag => window::drag(id),
        Event::Expire(number) => {
            app.overlay.notes.retain(|note| note.number != number);
            Task::none()
        }
    }
}

/// The pointer goes through it, or comes onto it, which takes the focus
/// so a game under lets go of the pointer.
fn lock(app: &mut App, locked: bool) -> Task<Message> {
    let Some(id) = app.overlay.id else {
        return Task::none();
    };
    app.overlay.locked = locked;
    if locked {
        window::enable_mouse_passthrough(id)
    } else {
        Task::batch([
            window::disable_mouse_passthrough(id),
            window::gain_focus(id),
        ])
    }
}

/// Whether `id` is the overlay's window.
pub fn is_overlay(app: &App, id: window::Id) -> bool {
    app.overlay.id == Some(id)
}

/// The theme of the overlay's window, whose name gives it a transparent
/// ground.
pub fn theme(app: &App) -> iced::Theme {
    app.overlay.theme.clone().unwrap_or_else(|| app.theme())
}

/// After the call or Settings changed: the overlay opens as a call starts
/// with it on, and closes as the call ends or it's turned off. A game with a
/// setting of its own for it (`game_rules.rs`) shows it or takes it away
/// while it runs.
pub fn sync(app: &mut App) -> Task<Message> {
    // Not while the graphics card is waited for: it opens once it's back.
    let calling = app.client.state().voice.active();
    let wanted = crate::game_rules::overlay(app) && calling && app.shell.lost.is_none();
    match (wanted, app.overlay.id) {
        (true, None) => open(app),
        (false, Some(id)) => {
            tracing::info!("the overlay closes");
            let kept_hidden = app.overlay.hidden && calling && put_away(app);
            app.overlay = Overlay {
                kept_hidden,
                ..app.overlay.fresh()
            };
            window::close(id)
        }
        (false, None) => {
            app.overlay.kept_hidden &= calling && put_away(app);
            Task::none()
        }
        _ => Task::none(),
    }
}

/// Whether only the game running keeps it away: on in Settings, it's back
/// after.
fn put_away(app: &App) -> bool {
    app.layout.overlay.enabled && crate::game_rules::hides_overlay(app)
}

/// Its window in Settings' corner again, after the corner changed.
pub fn reopen(app: &mut App) -> Task<Message> {
    let closing = match app.overlay.id.take() {
        Some(id) => window::close(id),
        None => Task::none(),
    };
    app.overlay = app.overlay.fresh();
    Task::batch([closing, sync(app)])
}

fn open(app: &mut App) -> Task<Message> {
    let mut settings = window::Settings {
        size: SIZE,
        position: app.layout.overlay.corner.position(),
        visible: true,
        resizable: false,
        decorations: false,
        transparent: true,
        level: window::Level::AlwaysOnTop,
        exit_on_close_request: false,
        ..window::Settings::default()
    };
    #[cfg(windows)]
    {
        settings.platform_specific.skip_taskbar = true;
    }
    #[cfg(target_os = "linux")]
    {
        crate::desktop::desktop()
            .app_id()
            .clone_into(&mut settings.platform_specific.application_id);
    }
    let _ = &mut settings;
    let corner = app.layout.overlay.corner;
    let (id, opened) = window::open(settings);
    tracing::info!("the overlay opens");
    let palette = app.theme().palette();
    app.overlay = Overlay {
        id: Some(id),
        // Not for a game that asks for it.
        hidden: app.overlay.kept_hidden && !crate::game_rules::shows_overlay(app),
        locked: true,
        theme: Some(iced::Theme::custom(THEME, palette)),
        ..app.overlay.fresh()
    };
    let main = app.shell.window;
    let focused = app.shell.focused;
    Task::batch([
        // Once it's there: iced drops what's asked of a window it hasn't
        // made yet.
        opened.then(move |id| {
            Task::batch([
                window::enable_mouse_passthrough(id),
                // Out of screen captures, as Discord keeps its overlay out
                // of a stream of the game; and kept above the game.
                window::run(id, move |window| {
                    let desktop = crate::desktop::desktop();
                    desktop.hide_from_capture(window, true);
                    desktop.hold_overlay(window, corner.right(), corner.bottom());
                })
                .discard(),
            ])
        }),
        // Opening it took the focus from BACKCORD's window.
        match main {
            Some(main) if focused => window::gain_focus(main),
            _ => Task::none(),
        },
    ])
}

/// A text message's notification, shown on it a while with Show text chat
/// notifications on.
pub fn noted(app: &mut App, title: &str, body: &str) -> Task<Message> {
    if app.overlay.id.is_none() || !app.layout.overlay.notifications {
        return Task::none();
    }
    app.overlay.counted += 1;
    let number = app.overlay.counted;
    app.overlay.notes.push_back(Note {
        number,
        title: title.chars().take(80).collect(),
        body: body.chars().take(160).collect(),
    });
    while app.overlay.notes.len() > NOTES {
        app.overlay.notes.pop_front();
    }
    crate::after(NOTE_FOR, Message::Overlay(Event::Expire(number)))
}

/// What the overlay's window shows: the voice widget and the notifications,
/// in Settings' corner; nothing while hidden.
pub fn view(app: &App) -> Element<'_, Message> {
    if app.overlay.hidden {
        return Space::new().into();
    }
    let prefs = &app.layout.overlay;
    let theme = &app.theme;
    let tr = backcord_iced_kit::i18n::tr;
    // It shows over a game while the main window is minimized.
    let motion = &app.layout.prefs;
    let ctx = crate::ctx::Ctx {
        plays: crate::when_animated::everywhere(
            motion.animate,
            motion.reduce_motion == Some(true),
            false,
            app.shell.focused,
        ),
        ..app.ctx()
    };
    let ground = Color {
        a: prefs.opacity.clamp(0.0, 1.0),
        ..Color::from_rgb8(0x11, 0x12, 0x14)
    };
    let panel = move |_: &iced::Theme| container::Style {
        background: Some(Background::Color(ground)),
        border: Border {
            radius: 8.0.into(),
            ..Border::default()
        },
        ..container::Style::default()
    };
    let voice = &app.client.state().voice;
    let size = if prefs.large_avatars { 32.0 } else { 24.0 };
    let mut people = Lit::column(4.0);
    for person in &voice.participants {
        // Who shows only while speaking and hasn't spoken yet isn't built, so
        // their picture isn't fetched for nothing: their first word has the
        // view made again, and what follows only laid out ([`Lit`]).
        let light = &person.speaking;
        let unheard = || light.ended() == 0 && !light.told();
        if prefs.users == Display::Never || (prefs.users == Display::OnlyWhileSpeaking && unheard())
        {
            continue;
        }
        // Their ring round their avatar, drawn again alone as they speak.
        let across = size + 4.0;
        let ring =
            backcord_iced_kit::tile::Ring::new(2.0, across / 2.0, Some((theme.live, theme.live)))
                .lamp(crate::call::lights::lamp(&person.speaking));
        let avatar = ctx.avatar(
            person.avatar.as_deref(),
            &person.user,
            size,
            size / 2.0,
            1.0,
        );
        let face = iced::widget::stack![
            container(ring).width(across).height(across),
            container(avatar).padding(2),
        ];
        let mut line = Lit::row(8.0).push(None, face);
        if prefs.names != Display::Never {
            line = line.push(
                prefs.names.follows(light),
                container(
                    crate::elide::elide(person.user.as_str())
                        .size(if prefs.large_avatars { 14 } else { 12 })
                        .color(crate::call::stage::marked_ink(person).unwrap_or(Color::WHITE))
                        // The mic's or headphones' mark after it.
                        .reserve(if person.deafened || person.muted {
                            22.0
                        } else {
                            0.0
                        }),
                )
                .width(Length::Shrink)
                .padding([2, 6])
                .style(panel),
            );
        }
        if person.deafened {
            line = line.push(None, ctx.look.glyph(Icon::HeadphoneOff, 14, theme.danger));
        } else if person.muted {
            line = line.push(None, ctx.look.glyph(Icon::MicOff, 14, theme.danger));
        }
        people = people.push(prefs.users.follows(light), line);
    }
    let mut body = column![].spacing(8).width(Length::Fill);
    if !app.overlay.locked {
        // Unlocked, it's a small call window too: mute, deafen and leave,
        // over whatever is in front.
        let (muted, deafened) = crate::account::silenced(app);
        let button = |icon: Icon, on: bool, tip: &'static str, press: Message| {
            iced::widget::tooltip(
                iced::widget::button(ctx.look.glyph(
                    icon,
                    16,
                    if on { theme.danger } else { Color::WHITE },
                ))
                .padding(4)
                .on_press(press)
                .style(|_, _| iced::widget::button::Style::default())
                .by_keys(tr(tip), Color::WHITE),
                controls::tip(theme, tr(tip).to_owned()),
                iced::widget::tooltip::Position::Bottom,
            )
        };
        let bar = row![
            text(tr("Overlay unlocked")).size(12).color(Color::WHITE),
            Space::new().width(Length::Fill),
            button(
                if muted { Icon::MicOff } else { Icon::Mic },
                muted,
                if muted { "Unmute" } else { "Mute" },
                Message::Account(crate::account::Event::Mute),
            ),
            button(
                if deafened {
                    Icon::HeadphoneOff
                } else {
                    Icon::Headphones
                },
                deafened,
                if deafened { "Undeafen" } else { "Deafen" },
                Message::Account(crate::account::Event::Deafen),
            ),
            button(
                Icon::PhoneOff,
                true,
                "Disconnect",
                Message::Call(crate::call::Event::Leave),
            ),
            controls::action(
                theme,
                tr("Lock"),
                Kind::Plain,
                Some(Message::Overlay(Event::ToggleLock)),
            )
            .small(),
        ]
        .align_y(Alignment::Center);
        body = body.push(
            mouse_area(container(bar).padding(6).style(panel))
                .on_press(Message::Overlay(Event::Drag)),
        );
    }
    let mut notes = column![].spacing(6);
    for note in &app.overlay.notes {
        notes = notes.push(
            container(
                column![
                    text(note.title.as_str()).size(13).color(Color::WHITE),
                    text(note.body.as_str())
                        .size(12)
                        .color(Color::from_rgb8(0xdb, 0xde, 0xe1)),
                ]
                .spacing(2),
            )
            .padding(8)
            .width(Length::Fill)
            .style(panel),
        );
    }
    if prefs.corner.bottom() {
        body = body.push(notes).push(people);
    } else {
        body = body.push(people).push(notes);
    }
    let placed = container(body).width(Length::Fill).height(Length::Fill);
    let placed = if prefs.corner.bottom() {
        placed.align_bottom(Length::Fill)
    } else {
        placed
    };
    let placed = if prefs.corner.right() {
        placed.align_right(Length::Fill)
    } else {
        placed
    };
    placed.into()
}
