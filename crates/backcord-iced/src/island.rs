//! The Dynamic Island: a pill at the top of the window, off unless
//! Appearance turns it on. It shows while this account is in a call, or
//! while Spotify plays something (paused too): the one linked to its
//! Discord, else the one on this PC, as Windows' media controls tell, and
//! nothing otherwise. Its tabs, which a
//! click on its dots or the mouse wheel over it moves between: Spotify's
//! player (the cover, the song and its artists, like, back, play or pause,
//! on), the call's buttons (mute, deafen, hang up) and where the call is.
//! A glow runs round its edge, brightest along its foot. See "Dynamic
//! Island" in docs/chat-ui.md.

use std::{cell::RefCell, rc::Rc, time::Instant};

use backcord_core::{application::Action, chat::SpotifyControl, voice::Phase};
use iced::{
    Alignment, Border, Color, Element, Length, Padding, Rectangle, Shadow, Task, Vector,
    advanced::{Shell, renderer},
    mouse::ScrollDelta,
    widget::{Space, button, column, container, mouse_area, row, text},
    window,
};
use iced_wgpu::swap::Shape;

use backcord_iced_kit::i18n::tr;

use crate::widgets::press::{ByKeys as _, Role, click};
use crate::{
    app::{App, Message},
    fonts::{BOLD, MEDIUM},
    pictures::Icon,
    widgets::{At, Hooks, Inner, Pic, Renderer, Wrap, parts},
};

/// The pill's height, and its cover's side.
pub const HEIGHT: f32 = 44.0;
const COVER: f32 = 30.0;
/// The dots of light in each of the glow's two tails.
const TAIL: usize = 28;

/// The glow's colours offered, besides the theme's accent (none).
pub const GLOWS: [u32; 7] = [
    0x1D_B9_54, 0x00_E5_FF, 0xFF_2E_C4, 0xFF_8A_00, 0xFF_3B_30, 0xA8_55_F7, 0xFF_FF_FF,
];
/// The text's and icons' colours offered, besides white (none).
pub const INKS: [u32; 5] = [0xC8_C8_C8, 0x1D_B9_54, 0x00_E5_FF, 0xFF_2E_C4, 0xFF_D6_0A];

/// Its defaults, until Appearance changes them.
pub const OPACITY: u8 = 75;
pub const GLOW: u8 = 60;
pub const SPEED: u8 = 40;
pub const RADIUS: u8 = 22;
pub const BORDER: u8 = 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Player,
    Controls,
    Status,
}

/// The tab it's on, and how far the wheel turned toward the next.
#[derive(Default)]
pub struct Island {
    pub tab: Tab,
    turned: f32,
}

#[derive(Clone, Debug)]
pub enum Event {
    Tab(Tab),
    /// The wheel over it, in lines.
    Scroll(f32),
    Spotify(SpotifyControl),
    /// A second passed: what the local Spotify plays may have changed.
    Tick,
}

/// How it looks, as Appearance sets it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub oled: bool,
    /// The glass's opacity, the glow's intensity and speed, 0 to 1.
    pub opacity: f32,
    pub intensity: f32,
    pub speed: f32,
    pub glow: Color,
    pub ink: Color,
    pub radius: f32,
    pub border: f32,
}

fn rgb(rgb: u32) -> Color {
    Color::from_rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

impl Look {
    pub fn of(prefs: &crate::layout::Prefs, accent: Color) -> Self {
        let percent =
            |value: Option<u8>, default: u8| f32::from(value.unwrap_or(default).min(100)) / 100.0;
        Self {
            oled: prefs.island_style == Some(1),
            opacity: percent(prefs.island_opacity, OPACITY),
            intensity: percent(prefs.island_glow, GLOW),
            speed: percent(prefs.island_speed, SPEED),
            glow: prefs.island_color.map_or(accent, rgb),
            ink: prefs.island_ink.map_or(Color::WHITE, rgb),
            radius: f32::from(prefs.island_radius.unwrap_or(RADIUS)).min(HEIGHT / 2.0),
            border: f32::from(prefs.island_border.unwrap_or(BORDER).min(4)),
        }
    }

    /// Its ground: black for OLED, else tinted glass.
    pub(crate) fn ground(self) -> Color {
        if self.oled {
            Color::BLACK
        } else {
            Color::from_rgba(0.07, 0.07, 0.09, self.opacity.max(0.2))
        }
    }

    /// Its edge: sharp grey on OLED, a thin reflection on glass.
    pub(crate) fn edge(self) -> Color {
        if self.oled {
            Color::from_rgb(0.18, 0.18, 0.18)
        } else {
            Color::from_rgba(1.0, 1.0, 1.0, 0.18)
        }
    }
}

/// The tabs that have something to show: the player while a linked
/// Spotify plays something, the call's two while in one.
pub fn tabs(app: &App) -> Vec<Tab> {
    let state = app.client.state();
    let mut tabs = Vec::new();
    if linked_playing(app) || backcord_core::local_media::now().is_some() {
        tabs.push(Tab::Player);
    }
    if state.voice.active() && state.voice.room.is_some() {
        tabs.extend([Tab::Controls, Tab::Status]);
    }
    tabs
}

/// Whether the Spotify linked to Discord plays something.
fn linked_playing(app: &App) -> bool {
    let state = app.client.state();
    state.spotify_linked && state.spotify.is_some()
}

/// The local Spotify's cover as a picture, 64 pixels square as the linked
/// one's, made once for each cover.
fn cover_handle(bytes: &std::sync::Arc<Vec<u8>>) -> Option<iced::widget::image::Handle> {
    // By a weak hold on the cover's bytes, not their address: the bytes
    // are let go with the song, but their place isn't taken by the next
    // cover's while this holds it.
    type Kept = Option<(std::sync::Weak<Vec<u8>>, iced::widget::image::Handle)>;
    thread_local! {
        static KEPT: std::cell::RefCell<Kept> = const { std::cell::RefCell::new(None) };
    }
    let key = std::sync::Arc::downgrade(bytes);
    KEPT.with_borrow_mut(|kept| {
        if let Some((known, handle)) = kept.as_ref()
            && known.ptr_eq(&key)
        {
            return Some(handle.clone());
        }
        let picture = backcord_core::chat::decode_picture(bytes, 64, 64)?;
        let handle = iced::widget::image::Handle::from_rgba(
            picture.width,
            picture.height,
            picture.rgba.to_vec(),
        );
        *kept = Some((key, handle.clone()));
        Some(handle)
    })
}

/// Whether it shows: turned on, and a tab to show, a call's without a
/// Spotify linked too.
pub fn shown(app: &App) -> bool {
    app.layout.prefs.island == Some(true) && !tabs(app).is_empty()
}

/// The tab shown: the one chosen while it has something, else the first.
fn current(app: &App, tabs: &[Tab]) -> Tab {
    if tabs.contains(&app.island.tab) {
        app.island.tab
    } else {
        tabs.first().copied().unwrap_or_default()
    }
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::Tab(tab) => {
            app.island.tab = tab;
            Task::none()
        }
        Event::Scroll(lines) => {
            app.island.turned += lines;
            if app.island.turned.abs() < 1.0 {
                return Task::none();
            }
            let step: i32 = if app.island.turned > 0.0 { -1 } else { 1 };
            app.island.turned = 0.0;
            let tabs = tabs(app);
            if tabs.len() > 1 {
                let at = tabs
                    .iter()
                    .position(|tab| *tab == current(app, &tabs))
                    .unwrap_or(0);
                let next = (at as i32 + step).rem_euclid(tabs.len() as i32) as usize;
                app.island.tab = tabs[next];
            }
            Task::none()
        }
        // The linked Spotify's through Discord; else the one on this PC,
        // through Windows' media controls.
        Event::Spotify(control) if !linked_playing(app) => {
            use backcord_core::local_media::{Control, control as send};
            match control {
                SpotifyControl::Play => send(Control::Play),
                SpotifyControl::Pause => send(Control::Pause),
                SpotifyControl::Next => send(Control::Next),
                SpotifyControl::Previous => send(Control::Previous),
                SpotifyControl::Like(_) => {}
            }
            Task::none()
        }
        Event::Spotify(control) => {
            app.client.dispatch(Action::Spotify(control));
            app.sync()
        }
        Event::Tick => Task::none(),
    }
}

/// The island, over the window at its top, while it shows.
pub fn view(app: &App) -> Option<Element<'_, Message>> {
    // Not over the call full screen, where it covered the stream.
    if !shown(app) || crate::call::stage::full_shown(app) || crate::call::stage::theatre_shown(app)
    {
        return None;
    }
    let tabs = tabs(app);
    let tab = current(app, &tabs);
    let ctx = app.ctx();
    let look = Look::of(&app.layout.prefs, ctx.look.theme.accent);
    let face = match tab {
        Tab::Player => player(ctx, look),
        Tab::Controls => controls(ctx, look),
        Tab::Status => status(ctx, look),
    }?;
    let (ground, edge) = (look.ground(), look.edge());
    let halo = Color {
        a: 0.45 * look.intensity,
        ..look.glow
    };
    let pill = container(face)
        .height(HEIGHT)
        .padding([0, 12])
        .align_y(Alignment::Center)
        .style(move |_| container::Style {
            background: Some(ground.into()),
            border: Border {
                color: edge,
                width: look.border,
                radius: look.radius.into(),
            },
            shadow: Shadow {
                color: halo,
                offset: Vector::new(0.0, 3.0),
                blur_radius: 6.0 + 14.0 * look.intensity,
            },
            ..Default::default()
        });
    let moving = crate::pictures::flames_move(app);
    let pill = mouse_area(Wrap::new(pill, Comet { look, moving })).on_scroll(|delta| {
        Message::Island(Event::Scroll(match delta {
            ScrollDelta::Lines { y, .. } => y,
            ScrollDelta::Pixels { y, .. } => y / 40.0,
        }))
    });
    let mut island = column![pill].spacing(4).align_x(Alignment::Center);
    if tabs.len() > 1 {
        island = island.push(dots(&tabs, tab, look));
    }
    // Over the list: a card's video playing leaves it out.
    Some(
        container(crate::web_video::cover(island))
            .width(Length::Fill)
            .align_x(Alignment::Center)
            .padding(Padding {
                top: 6.0,
                ..Padding::ZERO
            })
            .into(),
    )
}

/// A round button of its own, `side` across: its ground, or a wash while
/// pointed at. To the keys it's `words`, ringed in `ring`.
fn round<'a>(
    face: impl Into<Element<'a, Message>>,
    side: f32,
    ground: Option<Color>,
    (words, ring): (&str, Color),
    message: Message,
) -> Element<'a, Message> {
    let face = button(container(face).center(side))
        .padding(0)
        .on_press(message)
        .style(move |_, status| {
            let lit = matches!(status, button::Status::Hovered | button::Status::Pressed);
            let ground = match ground {
                Some(ground) if lit => Color {
                    a: ground.a * 0.85,
                    ..ground
                },
                Some(ground) => ground,
                None if lit => Color::from_rgba(1.0, 1.0, 1.0, 0.12),
                None => Color::TRANSPARENT,
            };
            button::Style {
                background: Some(ground.into()),
                border: Border::default().rounded(side / 2.0),
                ..Default::default()
            }
        });
    click(words, Role::Button, ring, side / 2.0, true, face)
}

fn spotify(control: SpotifyControl) -> Message {
    Message::Island(Event::Spotify(control))
}

/// Spotify's player: the cover, the song and its artists, like, back,
/// play or pause, on.
fn player<'a>(ctx: crate::ctx::Ctx<'a>, look: Look) -> Option<Element<'a, Message>> {
    // The linked Spotify's, else the one playing on this PC.
    let local;
    let (now, handle) = match ctx
        .state
        .spotify
        .as_ref()
        .filter(|_| ctx.state.spotify_linked)
    {
        Some(now) => (
            std::borrow::Cow::Borrowed(now),
            now.cover
                .as_deref()
                .and_then(|url| ctx.picture(url, 64, 64, true)),
        ),
        None => {
            local = backcord_core::local_media::now()?;
            let handle = local.cover.as_ref().and_then(cover_handle);
            (
                std::borrow::Cow::Owned(backcord_core::chat::NowPlaying {
                    title: local.title.clone(),
                    artists: local.artists.clone(),
                    cover: None,
                    playing: local.playing,
                    likeable: false,
                    liked: None,
                }),
                handle,
            )
        }
    };
    let ink = look.ink;
    let cover: Element<'a, Message> = match handle {
        Some(handle) => Pic::square(handle, COVER).radius(6.0).into(),
        None => container(ctx.look.glyph(Icon::Music, 16, ink))
            .center(COVER)
            .style(|_| container::Style {
                background: Some(Color::from_rgba(1.0, 1.0, 1.0, 0.1).into()),
                border: Border::default().rounded(6.0),
                ..Default::default()
            })
            .into(),
    };
    let words = column![
        backcord_iced_kit::elide::elide(now.title.clone())
            .size(14)
            .font(BOLD)
            .color(ink),
        backcord_iced_kit::elide::elide(now.artists.clone())
            .size(12)
            .font(MEDIUM)
            .color(Color { a: 0.6, ..ink }),
    ]
    .width(150);
    let mut face = row![cover, words].spacing(10).align_y(Alignment::Center);
    if now.likeable {
        let liked = now.liked == Some(true);
        let (icon, tint) = if liked {
            (Icon::HeartFilled, look.glow)
        } else {
            (Icon::Heart, Color { a: 0.7, ..ink })
        };
        face = face.push(round(
            ctx.look.glyph(icon, 16, tint),
            28.0,
            None,
            (tr("Like"), look.glow),
            spotify(SpotifyControl::Like(!liked)),
        ));
    }
    let (icon, words, control) = if now.playing {
        (Icon::Pause, tr("Pause"), SpotifyControl::Pause)
    } else {
        (Icon::Play, tr("Play"), SpotifyControl::Play)
    };
    face = face.push(
        row![
            round(
                ctx.look.glyph(Icon::SkipBack, 16, ink),
                28.0,
                None,
                (tr("Previous"), look.glow),
                spotify(SpotifyControl::Previous),
            ),
            round(
                ctx.look.glyph(icon, 16, Color::BLACK),
                32.0,
                Some(ink),
                (words, look.glow),
                spotify(control),
            ),
            round(
                ctx.look.glyph(Icon::SkipForward, 16, ink),
                28.0,
                None,
                (tr("Next"), look.glow),
                spotify(SpotifyControl::Next),
            ),
        ]
        .spacing(4)
        .align_y(Alignment::Center),
    );
    Some(face.into())
}

/// The call's buttons: its channel, then mute, deafen and hang up.
fn controls<'a>(ctx: crate::ctx::Ctx<'a>, look: Look) -> Option<Element<'a, Message>> {
    let voice = &ctx.state.voice;
    let theme = ctx.look.theme;
    let ink = look.ink;
    let wash = Some(Color::from_rgba(1.0, 1.0, 1.0, 0.1));
    let call = |event| Message::Call(event);
    // While the call connects, how it will start.
    let join = ctx.layout.joins(ctx.state.discord_user.as_deref());
    let (mic, mic_ink, mute) = if ctx.account.shown_muted(join) {
        (Icon::MicOff, theme.danger, tr("Unmute"))
    } else {
        (Icon::Mic, ink, tr("Mute"))
    };
    let (ears, ears_ink, deafen) = if ctx.account.shown_deafened(join) {
        (Icon::HeadphoneOff, theme.danger, tr("Undeafen"))
    } else {
        (Icon::Headphones, ink, tr("Deafen"))
    };
    Some(
        row![
            ctx.look.glyph(Icon::Volume, 16, Color { a: 0.7, ..ink }),
            container(
                backcord_iced_kit::elide::elide(voice.name.as_str())
                    .size(14)
                    .font(BOLD)
                    .color(ink)
            )
            .width(120),
            round(
                ctx.look.glyph(mic, 18, mic_ink),
                32.0,
                wash,
                (mute, look.glow),
                call(crate::call::Event::Mute),
            ),
            round(
                ctx.look.glyph(ears, 18, ears_ink),
                32.0,
                wash,
                (deafen, look.glow),
                call(crate::call::Event::Deafen),
            ),
            crate::widgets::near::exact(round(
                ctx.look.glyph(Icon::PhoneOff, 18, Color::WHITE),
                32.0,
                Some(theme.danger),
                (tr("Disconnect"), look.glow),
                call(crate::call::Event::Leave),
            )),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into(),
    )
}

/// Where the call is: its signal, its channel and server, and how it's
/// connected.
fn status<'a>(ctx: crate::ctx::Ctx<'a>, look: Look) -> Option<Element<'a, Message>> {
    let state = ctx.state;
    let voice = &state.voice;
    let room = voice.room.as_deref()?;
    let ink = look.ink;
    let server = crate::profile::look::room_server(state, room)
        .map(|server| server.name.clone())
        .unwrap_or_else(|| backcord_iced_kit::i18n::tr("Direct Messages").to_owned());
    let phase = match voice.phase {
        Phase::Connected => backcord_iced_kit::i18n::tr("Voice connected"),
        Phase::Joining => backcord_iced_kit::i18n::tr("Joining voice..."),
        Phase::Reconnecting => backcord_iced_kit::i18n::tr("Reconnecting voice..."),
        Phase::Leaving => backcord_iced_kit::i18n::tr("Leaving voice..."),
        Phase::Disconnected => backcord_iced_kit::i18n::tr("Voice disconnected"),
    };
    let theme = ctx.look.theme;
    let signal = ctx.look.glyph(
        crate::call::signal_icon(voice.link_quality),
        18,
        crate::call::signal_ink(theme, voice.link_quality),
    );
    Some(
        row![
            signal,
            column![
                backcord_iced_kit::elide::elide(server)
                    .size(14)
                    .font(BOLD)
                    .color(ink),
                backcord_iced_kit::elide::elide(voice.name.as_str())
                    .size(12)
                    .font(MEDIUM)
                    .color(Color { a: 0.6, ..ink }),
            ]
            .width(170),
            text(phase)
                .size(12)
                .font(MEDIUM)
                .color(theme.live)
                .wrapping(text::Wrapping::None),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .into(),
    )
}

/// The tabs' dots under the pill, the one shown in the glow's colour.
fn dots<'a>(tabs: &[Tab], shown: Tab, look: Look) -> Element<'a, Message> {
    let mut dots = row![].spacing(6).align_y(Alignment::Center);
    for tab in tabs {
        let lit = *tab == shown;
        let ink = if lit {
            look.glow
        } else {
            Color::from_rgba(1.0, 1.0, 1.0, 0.35)
        };
        dots = dots.push(
            button(Space::new().width(6).height(6))
                .padding(0)
                .on_press(Message::Island(Event::Tab(*tab)))
                .style(move |_, _| button::Style {
                    background: Some(ink.into()),
                    border: Border::default().rounded(3.0),
                    ..Default::default()
                })
                .by_keys(
                    match tab {
                        Tab::Player => tr("Player"),
                        Tab::Controls => tr("Controls"),
                        Tab::Status => tr("Status"),
                    },
                    look.glow,
                ),
        );
    }
    dots.into()
}

/// The glow running round the pill's edge: two tails of light, brighter
/// along its foot, a lap each 12 s at the slowest and 1.5 s at the
/// fastest; still, at the foot's middle, at speed 0. It only draws, so the
/// pill's buttons take their clicks. It holds still where it is, asking for
/// no redraws, while the flames would: the window minimized, Game Mode,
/// or animations off.
struct Comet {
    look: Look,
    moving: bool,
}

/// How far round the tails are, from 0 to 1, and when they were last moved
/// on, while they move.
#[derive(Default)]
struct CometState {
    phase: Option<f64>,
    last: Option<Instant>,
}

impl CometState {
    /// A frame at `now`, a lap taking `lap` seconds: they go on by the
    /// time since the last, from where they are, so they neither jump
    /// after resting nor as their speed is changed. A pill made again as
    /// the view around it changes starts by the window's one clock, where
    /// the last was.
    fn frame(&mut self, now: Instant, lap: f64) {
        // A frame of their own may have been drawn a little early.
        let now = self.last.map_or(now, |last| now.max(last));
        let phase = match (self.phase, self.last) {
            (Some(phase), Some(last)) => {
                phase + now.saturating_duration_since(last).as_secs_f64() / lap
            }
            (Some(phase), None) => phase,
            (None, _) => crate::video::loop_time(now).as_secs_f64() / lap,
        };
        self.phase = Some(phase.fract());
        self.last = Some(now);
    }

    /// How far round they're drawn.
    fn along(&self) -> f32 {
        self.phase.unwrap_or(0.0) as f32
    }

    /// They hold still where they are.
    fn rest(&mut self) {
        self.last = None;
    }
}

/// The tails, and what has them painted without the rest of the window.
#[derive(Default)]
struct Tails {
    key: parts::Key,
    at: Rc<RefCell<CometState>>,
}

/// How long a lap takes at `speed`, in seconds.
fn lap(speed: f32) -> f64 {
    12.0 - 10.5 * f64::from(speed)
}

/// The two tails round `bounds`, `phase` of a lap on: as many dots each time.
fn tails(look: Look, bounds: Rectangle, phase: f32) -> Vec<Shape> {
    // At speed 0 both tails meet at the foot's middle.
    let phase = if look.speed > 0.0 { phase } else { 0.0 };
    let edge = Edge::new(bounds, look.radius);
    let foot = if look.speed > 0.0 {
        0.0
    } else {
        edge.foot_middle()
    };
    let mut dots = Vec::with_capacity(2 * TAIL);
    for head in [phase, phase + 0.5] {
        for dot in 0..TAIL {
            let behind = dot as f32 / TAIL as f32;
            let along = (foot + head - behind * 0.3).rem_euclid(1.0);
            let point = edge.at(along * edge.length);
            // The foot is the brightest: up to half again.
            let low = ((point.y - bounds.y) / bounds.height).clamp(0.0, 1.0);
            let fade = (1.0 - behind) * (1.0 - behind);
            let alpha = (look.intensity * fade * (0.7 + 0.5 * low)).min(1.0);
            let side = (look.border * 2.0 + 2.5) * (1.0 - 0.5 * behind);
            let quad = renderer::Quad {
                bounds: Rectangle {
                    x: point.x - side / 2.0,
                    y: point.y - side / 2.0,
                    width: side,
                    height: side,
                },
                border: Border::default().rounded(side / 2.0),
                shadow: Shadow {
                    color: Color {
                        a: alpha * 0.8,
                        ..look.glow
                    },
                    offset: Vector::ZERO,
                    blur_radius: 4.0 + 10.0 * look.intensity,
                },
                ..Default::default()
            };
            let ink = Color {
                a: alpha,
                ..look.glow
            };
            dots.push(Shape::Quad(quad, ink.into()));
        }
    }
    dots
}

impl Hooks<Message> for Comet {
    type State = Tails;

    fn update(
        &mut self,
        state: &mut Tails,
        event: &iced::Event,
        _: At,
        shell: &mut Shell<'_, Message>,
        child: &mut Inner<'_, '_, Message>,
    ) {
        if let iced::Event::Window(window::Event::RedrawRequested(now)) = event {
            if self.moving && self.look.intensity > 0.0 && self.look.speed > 0.0 {
                state.at.borrow_mut().frame(*now, lap(self.look.speed));
                parts::asks(&state.key, shell, *now, crate::video::next_frame(*now));
            } else {
                state.at.borrow_mut().rest();
            }
        }
        child.update(shell);
    }

    fn draw(
        &self,
        state: &Tails,
        renderer: &mut Renderer,
        at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        child(renderer);
        let (look, bounds) = (self.look, at.bounds);
        if look.intensity <= 0.0 {
            return;
        }
        let shapes = tails(look, bounds, state.at.borrow().along());
        parts::draw(&state.key, renderer, shapes, || {
            let at = Rc::clone(&state.at);
            Rc::new(move |now| {
                let mut at = at.borrow_mut();
                at.frame(now, lap(look.speed));
                parts::Painted {
                    shapes: tails(look, bounds, at.along()),
                    due: parts::due(now, crate::video::next_frame(now)),
                }
            })
        });
    }
}

/// A rounded rectangle's edge, walked clockwise from its top's left end.
struct Edge {
    bounds: Rectangle,
    radius: f32,
    length: f32,
}

impl Edge {
    fn new(bounds: Rectangle, radius: f32) -> Self {
        let radius = radius
            .min(bounds.width / 2.0)
            .min(bounds.height / 2.0)
            .max(0.0);
        let straight = 2.0 * (bounds.width - 2.0 * radius) + 2.0 * (bounds.height - 2.0 * radius);
        Self {
            bounds,
            radius,
            length: straight + std::f32::consts::TAU * radius,
        }
    }

    /// Where the foot's middle is along it, from 0 to 1.
    fn foot_middle(&self) -> f32 {
        let (w, h, r) = (self.bounds.width, self.bounds.height, self.radius);
        let quarter = std::f32::consts::FRAC_PI_2 * r;
        ((w - 2.0 * r) + quarter + (h - 2.0 * r) + quarter + (w - 2.0 * r) / 2.0) / self.length
    }

    /// The point `s` along it.
    fn at(&self, s: f32) -> iced::Point {
        use std::f32::consts::FRAC_PI_2;
        let Rectangle {
            x,
            y,
            width: w,
            height: h,
        } = self.bounds;
        let r = self.radius;
        let (across, down, quarter) = (w - 2.0 * r, h - 2.0 * r, FRAC_PI_2 * r);
        let arc = |cx: f32, cy: f32, from: f32, left: f32| {
            let angle = from + if r > 0.0 { left / r } else { 0.0 };
            iced::Point::new(cx + r * angle.cos(), cy + r * angle.sin())
        };
        let mut s = s.rem_euclid(self.length.max(f32::EPSILON));
        if s < across {
            return iced::Point::new(x + r + s, y);
        }
        s -= across;
        if s < quarter {
            return arc(x + w - r, y + r, -FRAC_PI_2, s);
        }
        s -= quarter;
        if s < down {
            return iced::Point::new(x + w, y + r + s);
        }
        s -= down;
        if s < quarter {
            return arc(x + w - r, y + h - r, 0.0, s);
        }
        s -= quarter;
        if s < across {
            return iced::Point::new(x + w - r - s, y + h);
        }
        s -= across;
        if s < quarter {
            return arc(x + r, y + h - r, FRAC_PI_2, s);
        }
        s -= quarter;
        if s < down {
            return iced::Point::new(x, y + h - r - s);
        }
        s -= down;
        arc(x + r, y + r, std::f32::consts::PI, s)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn the_tails_go_on_evenly_from_where_they_rested() {
        let (start, lap) = (Instant::now(), lap(1.0));
        assert_eq!(lap, 1.5, "the fastest");
        let mut state = CometState {
            phase: Some(0.0),
            last: Some(start),
        };
        // A quarter of a lap at 240 frames a second, each as far on.
        let step = Duration::from_micros(4167);
        let mut before = 0.0;
        for frame in 1..=90 {
            state.frame(start + step * frame, lap);
            let phase = state.phase.expect("moving");
            assert!((phase - before - step.as_secs_f64() / lap).abs() < 1e-9);
            before = phase;
        }
        assert!((before - 0.25).abs() < 1e-3);
        // Held still for a minute: they go on from there.
        state.rest();
        let later = start + Duration::from_secs(60);
        state.frame(later, lap);
        assert_eq!(state.phase, Some(before), "no jump");
        state.frame(later + step, lap);
        assert!(state.phase.expect("moving") > before);
        // Slowed down, they're where they were too.
        let fast = state.phase;
        state.frame(later + step, super::lap(0.0));
        assert_eq!(state.phase, fast);
    }

    /// The tails run with nothing else of the window drawn; at rest they ask
    /// for no frame.
    #[test]
    fn the_glow_runs_with_no_whole_frame() {
        crate::tests::install_fonts();
        use crate::widgets::parts::rehearsal::Rehearsal;

        let mut window = Rehearsal::default();
        let mut drawn = |moving| {
            let look = Look::of(&crate::layout::Prefs::default(), Color::WHITE);
            let pill = Space::new().width(200).height(HEIGHT);
            let pill: Wrap<'_, Comet, Message> = Wrap::new(pill, Comet { look, moving });
            let played = window.draws(pill, iced::Size::new(300.0, 100.0), None);
            assert_eq!(played.whole, window::RedrawRequest::Wait);
            played.parts.map(|due| {
                let after = due + Duration::from_millis(100);
                window.frame(after).expect("no whole frame")
            })
        };
        let (new, next) = drawn(true).expect("they move");
        assert_eq!((new.len(), new[0].len()), (1, 2 * TAIL));
        assert!(next.is_some(), "they go on");
        assert!(drawn(false).is_none(), "held still");
    }

    #[test]
    fn the_edge_goes_round_the_pill_and_back() {
        let edge = Edge::new(
            Rectangle::new(iced::Point::new(10.0, 20.0), iced::Size::new(200.0, 44.0)),
            22.0,
        );
        let start = edge.at(0.0);
        assert_eq!((start.x, start.y), (32.0, 20.0), "the top's left end");
        let foot = edge.at(edge.foot_middle() * edge.length);
        assert!(
            (foot.x - 110.0).abs() < 0.01 && (foot.y - 64.0).abs() < 0.01,
            "{foot:?}"
        );
        let back = edge.at(edge.length);
        assert!((back.x - start.x).abs() < 0.01 && (back.y - start.y).abs() < 0.01);
        for step in 0..100 {
            let point = edge.at(edge.length * step as f32 / 100.0);
            assert!(point.x >= 9.99 && point.x <= 210.01 && point.y >= 19.99 && point.y <= 64.01);
        }
    }
}
