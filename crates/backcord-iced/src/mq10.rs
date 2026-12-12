//! What the plug-ins of `settings/pages/mq10_plugins.rs` do in the
//! window: High Contrast Focus's ring (drawn by the kit,
//! `mq10_focus.rs`); Nitro Client Themes' gradient under the window and
//! its tint of the theme; Wallpaper Colours' accent and tint, read from a
//! picture off the UI thread; Window Material's see-through grounds and the
//! desktop's backdrop; Settings Theme's gradient behind Settings; and
//! Controller Navigation's buttons (`mq10_pad.rs` reads the controller).
//! Each does nothing while off. The Black Glass theme takes Window
//! Material's path too: Acrylic under glass grounds, while Window Material
//! itself is off.

use std::{
    path::PathBuf,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    time::{Duration, SystemTime},
};

use backcord_core::{application::Action, voice};
use iced::{
    Background, Color, Element, Length, Subscription, Task,
    gradient::Linear,
    widget::{Space, container},
};

use crate::{
    app::{App, Message},
    ctx::Ctx,
    layout::Prefs,
    settings::mq10_plugins::{self as plugins, Mq10, is_on, text_of},
    shortcuts::Shortcut,
    theme::Theme,
    themes::Themes,
};

/// High Contrast Focus's colour while none is written: a bright yellow.
pub const FOCUS_DEFAULT: &str = "#FFD400";
/// Nitro Client Themes' choice while none is made: the account's, else
/// Chroma Glow.
pub const NITRO_DEFAULT: &str = "account";
const NITRO_FALLBACK: u32 = 9;
/// How often Wallpaper Colours looks whether the wallpaper changed.
const WALL_EVERY: Duration = Duration::from_secs(180);

/// One of Discord's Nitro client themes: its id in the account's settings,
/// its name, whether it's a light one, and its gradient as CSS draws it:
/// an angle in degrees and colours at percentages.
#[derive(Debug, PartialEq)]
pub struct Preset {
    pub id: u32,
    pub name: &'static str,
    pub light: bool,
    pub angle: f32,
    pub stops: &'static [(u32, f32)],
}

const fn p(
    id: u32,
    name: &'static str,
    light: bool,
    angle: f32,
    stops: &'static [(u32, f32)],
) -> Preset {
    Preset {
        id,
        name,
        light,
        angle,
        stops,
    }
}

/// Discord's presets, as its client draws them.
pub const PRESETS: &[Preset] = &[
    p(
        0,
        "Mint Apple",
        true,
        180.0,
        &[(0x56B69F, 6.15), (0x63BC61, 48.7), (0x9ECA67, 93.07)],
    ),
    p(
        1,
        "Citrus Sherbert",
        true,
        180.0,
        &[(0xF3B336, 31.1), (0xEE8558, 67.09)],
    ),
    p(
        2,
        "Retro Raincloud",
        true,
        148.71,
        &[
            (0x3A7CA1, 5.64),
            (0x7F7EB9, 26.38),
            (0x7F7EB9, 49.92),
            (0x3A7CA1, 73.12),
        ],
    ),
    p(
        3,
        "Hanami",
        true,
        38.08,
        &[(0xEFAAB3, 3.56), (0xEFD696, 35.49), (0xA6DAA2, 68.78)],
    ),
    p(
        4,
        "Sunrise",
        true,
        154.19,
        &[(0x9F4175, 8.62), (0xC49064, 48.07), (0xA6953D, 76.04)],
    ),
    p(
        5,
        "Cotton Candy",
        true,
        180.14,
        &[(0xF4ABB8, 8.5), (0xB1C2FC, 94.28)],
    ),
    p(
        6,
        "Lofi Vibes",
        true,
        179.52,
        &[
            (0xA4C0F7, 7.08),
            (0xA9E4E8, 34.94),
            (0xB0E2B8, 65.12),
            (0xCFDFA2, 96.23),
        ],
    ),
    p(
        7,
        "Desert Khaki",
        true,
        38.99,
        &[(0xE7DBD0, 12.92), (0xDFD0B2, 32.92), (0xE0D6A3, 52.11)],
    ),
    p(
        8,
        "Sunset",
        false,
        141.68,
        &[(0x48288C, 27.57), (0xDB7F4B, 71.25)],
    ),
    p(
        9,
        "Chroma Glow",
        false,
        128.92,
        &[
            (0x0EB5BF, 3.94),
            (0x4C0CE0, 26.1),
            (0xA308A7, 39.82),
            (0x9A53FF, 56.89),
            (0x218BE0, 76.45),
        ],
    ),
    p(
        10,
        "Forest",
        false,
        162.27,
        &[
            (0x142215, 11.2),
            (0x2D4D39, 29.93),
            (0x454C32, 48.64),
            (0x5A7C58, 67.85),
            (0xA98E4B, 83.54),
        ],
    ),
    p(
        11,
        "Crimson Moon",
        false,
        64.92,
        &[(0x950909, 16.17), (0x000000, 72.0)],
    ),
    p(
        12,
        "Midnight Blurple",
        false,
        48.17,
        &[(0x5348CA, 11.21), (0x140730, 61.92)],
    ),
    p(
        13,
        "Mars",
        false,
        170.82,
        &[(0x895240, 14.61), (0x8F4343, 74.62)],
    ),
    p(
        14,
        "Dusk",
        false,
        180.0,
        &[(0x665069, 12.84), (0x91A3D1, 85.99)],
    ),
    p(
        15,
        "Under the Sea",
        false,
        179.14,
        &[(0x647962, 1.91), (0x588575, 48.99), (0x6A8482, 96.35)],
    ),
    p(
        16,
        "Easter Egg",
        true,
        180.0,
        &[(0x7289DA, 4.0), (0x4E5D94, 96.0)],
    ),
    p(
        17,
        "Retro Storm",
        false,
        148.71,
        &[
            (0x3A7CA1, 5.64),
            (0x58579A, 26.38),
            (0x58579A, 49.92),
            (0x3A7CA1, 73.12),
        ],
    ),
    p(
        18,
        "Neon Nights",
        false,
        180.0,
        &[(0x01A89E, 0.0), (0x7D60BA, 50.0), (0xB43898, 100.0)],
    ),
    p(
        19,
        "Sepia",
        false,
        69.98,
        &[(0x857664, 14.14), (0x5B4421, 60.35)],
    ),
    p(
        20,
        "Strawberry Lemonade",
        false,
        161.03,
        &[(0xAF1A6C, 18.79), (0xC26B20, 49.76), (0xE7A525, 80.72)],
    ),
    p(
        21,
        "Aurora",
        false,
        239.16,
        &[
            (0x062053, 10.39),
            (0x191FBB, 26.87),
            (0x13929A, 48.31),
            (0x218573, 64.98),
            (0x051A81, 92.5),
        ],
    ),
    p(
        22,
        "Blurple Twilight",
        false,
        47.61,
        &[(0x2C3FE7, 11.18), (0x261D83, 64.54)],
    ),
];

/// The preset with Discord's id `id`.
pub fn preset(id: u32) -> Option<&'static Preset> {
    PRESETS.iter().find(|preset| preset.id == id)
}

/// Nitro Client Themes' preset, while it's on.
pub fn nitro(prefs: &Prefs) -> Option<&'static Preset> {
    if !is_on(prefs, Mq10::NitroThemes) {
        return None;
    }
    let chosen = match text_of(prefs, plugins::NITRO_PRESET) {
        "" => NITRO_DEFAULT,
        chosen => chosen,
    };
    let account = || backcord_core::backcord_discord::mq10_client_theme::preset();
    let id = match chosen {
        "account" => account().unwrap_or(NITRO_FALLBACK),
        id => id.parse().unwrap_or(NITRO_FALLBACK),
    };
    preset(id).or_else(|| preset(NITRO_FALLBACK))
}

/// What they keep while BACKCORD runs.
#[derive(Default)]
pub struct State {
    /// The theme as given, before they changed it, to show again as a
    /// setting of theirs changes; none while none is on.
    base: Option<Theme>,
    /// The theme was shown through them once since BACKCORD started.
    applied: bool,
    /// Wallpaper Colours: its settings as last looked at, and the picture
    /// asked for and its time then.
    wall_key: Option<String>,
    wall_asked: Option<(PathBuf, Option<SystemTime>)>,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// Wallpaper Colours: time to look again, and the colour found in a
    /// picture.
    WallDue,
    WallCame(PathBuf, Option<u32>),
    /// Controller Navigation: buttons just pressed, as XInput's bits.
    Pad(u16),
}

/// Wallpaper Colours' colour, as last found: 0xRRGGBB above a flag bit.
static WALL: AtomicU64 = AtomicU64::new(0);
const WALL_FOUND: u64 = 1 << 32;

/// The colour Wallpaper Colours last found.
pub fn wall_colour() -> Option<u32> {
    let kept = WALL.load(Ordering::Relaxed);
    (kept & WALL_FOUND != 0).then_some(kept as u32)
}

fn keep_wall(colour: Option<u32>) {
    WALL.store(
        colour.map_or(0, |colour| WALL_FOUND | u64::from(colour)),
        Ordering::Relaxed,
    );
}

// The theme.

/// Whether one that changes the window's colours is on.
fn tints(prefs: &Prefs) -> bool {
    [
        Mq10::NitroThemes,
        Mq10::WallpaperColours,
        Mq10::WindowMaterial,
    ]
    .into_iter()
    .any(|plugin| is_on(prefs, plugin))
}

/// `theme` as they colour it, before the background makes it see-through:
/// Nitro Client Themes' tint, else Wallpaper Colours'.
pub fn restyle(app: &mut App, theme: Theme) -> Theme {
    let prefs = &app.layout.prefs;
    if !tints(prefs) {
        app.mq10.base = None;
        return theme;
    }
    app.mq10.base = Some(theme.clone());
    if let Some(preset) = nitro(prefs) {
        let theme = if preset.light == theme.dark {
            // A light preset over a light theme, a dark one over a dark.
            let (id, mut core) =
                backcord_core::theme::chosen(Some(app.themes.chosen_id()), &app.themes.custom);
            backcord_core::theme::set_dark(&mut core, !preset.light);
            crate::themes::theme(id, &core)
        } else {
            theme
        };
        return nitro_tint(theme, preset);
    }
    match wall_colour().filter(|_| is_on(prefs, Mq10::WallpaperColours)) {
        Some(colour) => tonal(theme, colour),
        None => theme,
    }
}

/// `theme` as the window shows it after the background had its say: the
/// grounds let Nitro Client Themes' gradient, or Window Material's
/// backdrop, through.
pub fn see_through(app: &App, mut theme: Theme) -> Theme {
    let prefs = &app.layout.prefs;
    if let Some(solid) = material_solid(prefs) {
        for ground in [
            &mut theme.rail,
            &mut theme.sidebar,
            &mut theme.panel,
            &mut theme.chat,
            &mut theme.stage,
        ] {
            ground.a *= solid;
        }
    } else if glass_shown(app, &theme.id) {
        theme = glass(theme, true);
    } else if nitro(prefs).is_some() && !picture_shown(prefs) {
        for (ground, solid) in [
            (&mut theme.rail, 0.7),
            (&mut theme.sidebar, 0.7),
            (&mut theme.panel, 0.8),
            (&mut theme.chat, 0.8),
            (&mut theme.stage, 0.8),
        ] {
            ground.a *= solid;
        }
    }
    theme
}

/// Appearance's custom background is shown: it stays under the window,
/// and the gradient doesn't.
fn picture_shown(prefs: &Prefs) -> bool {
    prefs
        .backdrop
        .as_deref()
        .is_some_and(|file| !file.is_empty())
}

/// Nitro Client Themes' gradient under the window, while on and no
/// picture or material is.
pub fn backdrop(app: &App) -> Option<Element<'_, Message>> {
    let prefs = &app.layout.prefs;
    if picture_shown(prefs) || material_solid(prefs).is_some() || glass_shown(app, &app.theme.id) {
        return None;
    }
    let gradient = gradient(nitro(prefs)?, 0.0);
    Some(
        container(Space::new())
            .width(Length::Fill)
            .height(Length::Fill)
            .style(move |_| container::Style {
                background: Some(gradient),
                ..Default::default()
            })
            .into(),
    )
}

/// `preset`'s gradient, `dim` of the way to black.
fn gradient(preset: &Preset, dim: f32) -> Background {
    linear(preset.angle, preset.stops, dim)
}

fn linear(angle: f32, stops: &[(u32, f32)], dim: f32) -> Background {
    let mut linear = Linear::new(iced::Degrees(angle));
    for (colour, at) in stops.iter().take(8) {
        let colour = crate::theme::mix(Color::BLACK, crate::style::hex(*colour), dim);
        linear = linear.add_stop((at / 100.0).clamp(0.0, 1.0), colour);
    }
    Background::Gradient(linear.into())
}

/// A colour's hue in degrees, saturation and lightness.
fn hsl(colour: Color) -> (f32, f32, f32) {
    let (r, g, b) = (colour.r, colour.g, colour.b);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let light = (max + min) / 2.0;
    let spread = max - min;
    if spread <= f32::EPSILON {
        return (0.0, 0.0, light);
    }
    let saturation = spread / (1.0 - (2.0 * light - 1.0).abs()).max(f32::EPSILON);
    let sector = if max == r {
        ((g - b) / spread).rem_euclid(6.0)
    } else if max == g {
        (b - r) / spread + 2.0
    } else {
        (r - g) / spread + 4.0
    };
    (sector * 60.0, saturation.min(1.0), light)
}

fn from_hsl(hue: f32, saturation: f32, light: f32) -> Color {
    let chroma = (1.0 - (2.0 * light - 1.0).abs()) * saturation;
    let x = chroma * (1.0 - ((hue / 60.0).rem_euclid(2.0) - 1.0).abs());
    let m = light - chroma / 2.0;
    let (r, g, b) = match (hue.rem_euclid(360.0) / 60.0) as u32 {
        0 => (chroma, x, 0.0),
        1 => (x, chroma, 0.0),
        2 => (0.0, chroma, x),
        3 => (0.0, x, chroma),
        4 => (x, 0.0, chroma),
        _ => (chroma, 0.0, x),
    };
    Color::from_rgb(
        (r + m).clamp(0.0, 1.0),
        (g + m).clamp(0.0, 1.0),
        (b + m).clamp(0.0, 1.0),
    )
}

fn luminance(colour: Color) -> f32 {
    0.2126 * colour.r + 0.7152 * colour.g + 0.0722 * colour.b
}

/// The ground and the ink Discord mixes into a theme for `preset`: a
/// near-black (near-white on a light one) of its darker (lighter) end's
/// hue, and a bright (deep) ink of the other's.
pub fn nitro_colours(preset: &Preset) -> (Color, Color) {
    let first = crate::style::hex(preset.stops.first().map_or(0, |stop| stop.0));
    let last = crate::style::hex(preset.stops.last().map_or(0, |stop| stop.0));
    let (lighter, darker) = if luminance(first) > luminance(last) {
        (first, last)
    } else {
        (last, first)
    };
    let dark = !preset.light;
    let (hue, _, _) = hsl(if dark { lighter } else { darker });
    let blueish = (200.0..=300.0).contains(&hue);
    let ink = from_hsl(
        hue,
        1.0,
        match (blueish, dark) {
            (true, true) => 0.8,
            (true, false) => 0.25,
            (false, true) => 0.95,
            (false, false) => 0.15,
        },
    );
    let ground = if dark {
        from_hsl(hsl(darker).0, 1.0, 0.05)
    } else {
        from_hsl(hsl(lighter).0, 1.0, 0.9)
    };
    (ground, ink)
}

/// `theme` with `preset`'s ground mixed into its grounds and its ink into
/// its text, as Discord's client theme does.
pub fn nitro_tint(mut theme: Theme, preset: &Preset) -> Theme {
    let (ground, ink) = nitro_colours(preset);
    let mix = crate::theme::mix;
    for colour in [
        &mut theme.rail,
        &mut theme.sidebar,
        &mut theme.panel,
        &mut theme.chat,
        &mut theme.stage,
        &mut theme.raised,
        &mut theme.field,
        &mut theme.sunken,
        &mut theme.tooltip,
        &mut theme.line,
        &mut theme.edge,
    ] {
        *colour = Color {
            a: colour.a,
            ..mix(ground, *colour, 0.33)
        };
    }
    for colour in [&mut theme.text, &mut theme.secondary, &mut theme.muted] {
        *colour = Color {
            a: colour.a,
            ..mix(ink, *colour, 0.27)
        };
    }
    theme.worked_out()
}

/// `theme` in a palette of `seed`'s hue, as Material You makes one: the
/// accent a tone of it that reads on the theme, the grounds tinted by it.
pub fn tonal(theme: Theme, seed: u32) -> Theme {
    let (hue, saturation, _) = hsl(crate::style::hex(seed));
    let saturation = saturation.clamp(0.4, 0.85);
    let accent = from_hsl(hue, saturation, if theme.dark { 0.62 } else { 0.42 });
    let [r, g, b, _] = accent.into_rgba8();
    let mut theme = crate::look_plugins::tinted(
        theme,
        (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b),
    );
    let mix = crate::theme::mix;
    for colour in [
        &mut theme.rail,
        &mut theme.sidebar,
        &mut theme.panel,
        &mut theme.chat,
        &mut theme.stage,
        &mut theme.raised,
        &mut theme.field,
        &mut theme.sunken,
    ] {
        let tone = from_hsl(hue, saturation * 0.6, hsl(*colour).2);
        *colour = Color {
            a: colour.a,
            ..mix(tone, *colour, 0.14)
        };
    }
    theme.worked_out()
}

/// Window Material's grounds, how solid, while it's on.
fn material_solid(prefs: &Prefs) -> Option<f32> {
    if !is_on(prefs, Mq10::WindowMaterial) {
        return None;
    }
    let percent: f32 = text_of(prefs, plugins::MATERIAL_SOLID)
        .parse()
        .unwrap_or(70.0);
    Some((percent / 100.0).clamp(0.1, 1.0))
}

/// Window Material's backdrop for Windows (2 Mica, 3 Acrylic, 4 Tabbed),
/// while it's on.
pub fn material(prefs: &Prefs) -> Option<u8> {
    is_on(prefs, Mq10::WindowMaterial).then(|| match text_of(prefs, plugins::MATERIAL) {
        "acrylic" => 3,
        "tabbed" => 4,
        _ => 2,
    })
}

/// The window was made see-through as BACKCORD started.
static MADE_CLEAR: AtomicBool = AtomicBool::new(false);

/// Whether the main window was made see-through as BACKCORD started.
pub fn made_clear() -> bool {
    MADE_CLEAR.load(Ordering::Relaxed)
}

/// The desktop's backdrop a window asks for: Window Material's own while
/// it's on, which wins, else Acrylic while the theme is Black Glass.
pub fn backdrop_for(material: Option<u8>, glass: bool) -> Option<u8> {
    material.or(glass.then_some(ACRYLIC))
}

/// Whether a window asking for `backdrop` is made see-through: only
/// Windows has the backdrops.
pub fn clear_for(windows: bool, backdrop: Option<u8>) -> bool {
    windows && backdrop.is_some()
}

/// The backdrop the main window asks for, the theme chosen as it's made.
fn window_backdrop(app: &App) -> Option<u8> {
    backdrop_for(
        material(&app.layout.prefs),
        glass_theme(&app.themes, app.themes.chosen_id()),
    )
}

/// Whether the main window is made see-through, for Window Material or
/// Black Glass, as it's made.
pub fn transparent(app: &App) -> bool {
    let clear = clear_for(cfg!(windows), window_backdrop(app));
    MADE_CLEAR.store(clear, Ordering::Relaxed);
    clear
}

/// The window's own ground while the backdrop shows through it: nothing
/// under Window Material, Black Glass's dark veil under its grounds; none
/// while the window shows the theme's own ground.
pub fn clear_ground(app: &App) -> Option<Color> {
    if !made_clear() {
        return None;
    }
    if material(&app.layout.prefs).is_some() {
        return Some(Color::TRANSPARENT);
    }
    // Black, so it reads the same as straight or premultiplied alpha:
    // the clear colour goes to the desktop as it is.
    glass_theme(&app.themes, &app.theme.id).then_some(Color {
        a: GLASS_VEIL,
        ..Color::BLACK
    })
}

/// Asks the desktop for the material on the window just made.
pub fn material_task(app: &App) -> Task<Message> {
    let (Some(id), Some(material)) = (app.shell.window, window_backdrop(app)) else {
        return Task::none();
    };
    if !made_clear() {
        return Task::none();
    }
    let dark = app.theme.dark;
    iced::window::run(id, move |window| {
        crate::desktop::desktop().window_material(window, material, dark);
    })
    .discard()
}

// Black Glass.

/// The built-in theme whose window is glass over the desktop.
pub const GLASS_THEME: &str = "black-glass";

/// Windows' Acrylic backdrop: what's behind the window, blurred.
const ACRYLIC: u8 = 3;

/// How solid Black Glass's grounds are over the Acrylic. The rail and
/// the sidebar, mostly names and icons, 0.72; the side panels 0.78,
/// denser, as they hold profiles and lists of small text; the chat, the
/// widest, 0.66, so the desktop shows most there; a call's stage 0.8, so
/// tiles and video stand out. Menus, popups, tooltips, fields and dialogs
/// stay solid. With [`GLASS_VEIL`] under them, text and secondary text keep
/// WCAG AA (4.5:1) on every ground even over a white desktop, and muted
/// text over a mid-grey one (`glass_text_reads_over_any_desktop`).
const GLASS_RAIL: f32 = 0.72;
const GLASS_SIDEBAR: f32 = 0.72;
const GLASS_PANEL: f32 = 0.78;
const GLASS_CHAT: f32 = 0.66;
const GLASS_STAGE: f32 = 0.8;
/// The dark veil over the whole backdrop, under the grounds: a bright
/// desktop is dimmed by it first, so it can't wash the text out.
const GLASS_VEIL: f32 = 0.3;

/// Whether `id` is Black Glass, or a theme of the person's own copied from
/// it (Appearance copies a built-in theme as one changes a colour).
pub fn glass_theme(themes: &Themes, id: &str) -> bool {
    id == GLASS_THEME
        || themes
            .custom
            .iter()
            .any(|custom| custom.id == id && custom.base == GLASS_THEME)
}

/// Black Glass's grounds are glass now: the theme `id` is it, the window
/// was made see-through, Window Material is off (its own grounds win),
/// and no picture of Appearance's covers the window.
fn glass_shown(app: &App, id: &str) -> bool {
    let prefs = &app.layout.prefs;
    made_clear()
        && material(prefs).is_none()
        && !picture_shown(prefs)
        && glass_theme(&app.themes, id)
}

/// `theme` with Black Glass's grounds glass over the desktop while the
/// window is `clear`; as it is while it isn't, so a window made solid
/// shows the same palette, opaque.
pub fn glass(mut theme: Theme, clear: bool) -> Theme {
    if !clear {
        return theme;
    }
    for (ground, solid) in [
        (&mut theme.rail, GLASS_RAIL),
        (&mut theme.sidebar, GLASS_SIDEBAR),
        (&mut theme.panel, GLASS_PANEL),
        (&mut theme.chat, GLASS_CHAT),
        (&mut theme.stage, GLASS_STAGE),
    ] {
        ground.a *= solid;
    }
    theme
}

/// Whether Appearance says a restart makes Black Glass see-through: it's
/// chosen on Windows, and the window wasn't made see-through.
pub fn glass_waits(windows: bool, glass: bool, clear: bool) -> bool {
    windows && glass && !clear
}

/// [`glass_waits`] for the theme chosen in `themes`.
pub fn glass_needs_restart(themes: &Themes) -> bool {
    glass_waits(
        cfg!(windows),
        glass_theme(themes, themes.chosen_id()),
        made_clear(),
    )
}

// Settings Theme.

/// Settings Theme's ground behind Settings, while it's on: Nitro Client
/// Themes' gradient, else the profile's theme colours, else the accent
/// down to the chat's ground; dimmed as it says.
pub fn settings_ground(cx: Ctx<'_>) -> Option<Background> {
    let prefs = &cx.layout.prefs;
    if !is_on(prefs, Mq10::SettingsTheme) {
        return None;
    }
    let dim: f32 = text_of(prefs, plugins::SETTINGS_DIM).parse().unwrap_or(0.0);
    let dim = (dim / 100.0).clamp(0.0, 0.9);
    if let Some(preset) = nitro(prefs) {
        return Some(gradient(preset, dim));
    }
    let profile = cx
        .state
        .discord_user
        .as_ref()
        .and_then(|me| cx.state.profile_themes.get(me));
    Some(match profile {
        Some([top, bottom]) => linear(180.0, &[(*top, 0.0), (*bottom, 100.0)], dim),
        None => {
            let theme = cx.look.theme;
            let rgb = |colour: Color| {
                let [r, g, b, _] = colour.into_rgba8();
                (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)
            };
            linear(
                160.0,
                &[(rgb(theme.accent), 0.0), (rgb(theme.chat), 100.0)],
                dim,
            )
        }
    })
}

/// A ground of Settings over Settings Theme's gradient.
pub fn over_ground(ground: Color, themed: bool) -> Color {
    if themed {
        Color {
            a: ground.a * 0.72,
            ..ground
        }
    } else {
        ground
    }
}

// Following the settings.

/// After each change: High Contrast Focus's ring, the theme shown through
/// them once they're on as BACKCORD starts, and Wallpaper Colours' picture.
pub fn sync(app: &mut App) -> Task<Message> {
    let prefs = &app.layout.prefs;
    backcord_iced_kit::mq10_focus::set(wanted_ring(prefs));
    if !app.mq10.applied && tints(prefs) {
        app.mq10.applied = true;
        reshow(app);
    }
    wall_look(app, false)
}

/// High Contrast Focus's ring, while it's on.
pub fn wanted_ring(prefs: &Prefs) -> Option<(Color, f32)> {
    is_on(prefs, Mq10::FocusRing).then(|| focus_ring(prefs))
}

/// High Contrast Focus's colour and width.
pub fn focus_ring(prefs: &Prefs) -> (Color, f32) {
    let written = text_of(prefs, plugins::FOCUS_COLOUR).trim();
    let colour = parse_hex(written)
        .or_else(|| parse_hex(FOCUS_DEFAULT))
        .unwrap_or(Color::WHITE);
    let width: f32 = text_of(prefs, plugins::FOCUS_WIDTH).parse().unwrap_or(3.0);
    (colour, width.clamp(1.0, 8.0))
}

/// `#rrggbb` (or without the `#`) as a colour.
pub fn parse_hex(written: &str) -> Option<Color> {
    let digits = written.trim().trim_start_matches('#');
    (digits.len() == 6)
        .then(|| u32::from_str_radix(digits, 16).ok())
        .flatten()
        .map(crate::style::hex)
}

/// The theme shown again through them, from what was given.
fn reshow(app: &mut App) {
    let base = app.mq10.base.clone().unwrap_or_else(|| app.themes.shown());
    app.show_theme(base);
}

/// Wallpaper Colours' clock, while on.
pub fn subscriptions(app: &App) -> Vec<Subscription<Message>> {
    let prefs = &app.layout.prefs;
    let mut subscriptions = Vec::new();
    if is_on(prefs, Mq10::WallpaperColours) {
        subscriptions.push(iced::time::every(WALL_EVERY).map(|_| Message::Mq10(Event::WallDue)));
    }
    if is_on(prefs, Mq10::Controller) && !crate::chatwin::is_child() {
        subscriptions.push(
            Subscription::run(crate::mq10_pad::presses)
                .map(|pressed| Message::Mq10(Event::Pad(pressed))),
        );
    }
    subscriptions
}

/// The picture Wallpaper Colours reads: the one written, else
/// Appearance's background, else the desktop's wallpaper.
fn wall_source(prefs: &Prefs) -> Option<PathBuf> {
    let written = text_of(prefs, plugins::WALL_SOURCE).trim();
    if !written.is_empty() {
        return Some(PathBuf::from(written));
    }
    if let Some(file) = prefs.backdrop.as_deref().filter(|file| !file.is_empty()) {
        return Some(PathBuf::from(file));
    }
    desktop_wallpaper()
}

/// The desktop's wallpaper: the copy Windows keeps of it, or GNOME's.
fn desktop_wallpaper() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("APPDATA").map(|roaming| {
            PathBuf::from(roaming)
                .join("Microsoft")
                .join("Windows")
                .join("Themes")
                .join("TranscodedWallpaper")
        })
    }
    #[cfg(not(windows))]
    {
        for key in ["picture-uri-dark", "picture-uri"] {
            let Ok(out) = std::process::Command::new("gsettings")
                .args(["get", "org.gnome.desktop.background", key])
                .output()
            else {
                return None;
            };
            let said = String::from_utf8_lossy(&out.stdout);
            let path = said.trim().trim_matches('\'').trim_start_matches("file://");
            if !path.is_empty() && std::path::Path::new(path).is_file() {
                return Some(PathBuf::from(path));
            }
        }
        None
    }
}

/// Asks for the picture's colour again when it's another picture, or it
/// changed (`again`, on the clock); forgets it while off.
fn wall_look(app: &mut App, again: bool) -> Task<Message> {
    let prefs = &app.layout.prefs;
    if !is_on(prefs, Mq10::WallpaperColours) {
        app.mq10.wall_key = None;
        if app.mq10.wall_asked.take().is_some() {
            keep_wall(None);
        }
        return Task::none();
    }
    // Looked at again as its settings change, and on the clock.
    let key = format!(
        "{}\n{}",
        text_of(prefs, plugins::WALL_SOURCE),
        prefs.backdrop.as_deref().unwrap_or_default()
    );
    if !again && app.mq10.wall_key.as_deref() == Some(key.as_str()) {
        return Task::none();
    }
    app.mq10.wall_key = Some(key);
    let Some(source) = wall_source(prefs) else {
        return Task::none();
    };
    let modified = std::fs::metadata(&source)
        .and_then(|meta| meta.modified())
        .ok();
    let asked = Some((source.clone(), modified));
    if app.mq10.wall_asked == asked {
        return Task::none();
    }
    app.mq10.wall_asked = asked;
    let dark = app.theme_solid.dark;
    Task::perform(
        async move {
            let path = source.clone();
            let colour = tokio::task::spawn_blocking(move || read_colour(&path, dark))
                .await
                .ok()
                .flatten();
            (source, colour)
        },
        |(source, colour)| Message::Mq10(Event::WallCame(source, colour)),
    )
}

/// The colour of the picture at `path`, or Matugen's primary in a
/// `.json` of its colours.
fn read_colour(path: &std::path::Path, dark: bool) -> Option<u32> {
    let bytes = std::fs::read(path).ok()?;
    if path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
    {
        return matugen_primary(&bytes, dark);
    }
    backcord_core::look_tools::picture_accent(&bytes)
}

/// Matugen's `primary` for the dark or light scheme, in either of its
/// JSON shapes: `colors.primary.dark` (a string or `{color}`) or
/// `colors.dark.primary`.
pub fn matugen_primary(bytes: &[u8], dark: bool) -> Option<u32> {
    let json: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let scheme = if dark { "dark" } else { "light" };
    let colours = &json["colors"];
    let found = [
        &colours["primary"][scheme],
        &colours[scheme]["primary"],
        &colours["primary"]["default"],
    ]
    .into_iter()
    .find_map(|value| value.as_str().or_else(|| value["color"].as_str()))?;
    let digits = found.trim().trim_start_matches('#');
    u32::from_str_radix(digits.get(..6)?, 16).ok()
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    match event {
        Event::WallDue => wall_look(app, true),
        Event::WallCame(source, colour) => {
            let current = app.mq10.wall_asked.as_ref().map(|(path, _)| path);
            if current == Some(&source)
                && is_on(&app.layout.prefs, Mq10::WallpaperColours)
                && colour != wall_colour()
            {
                keep_wall(colour);
                reshow(app);
            }
            Task::none()
        }
        Event::Pad(pressed) => {
            if !is_on(&app.layout.prefs, Mq10::Controller) || !app.shell.focused {
                return Task::none();
            }
            let tasks: Vec<Task<Message>> = crate::mq10_pad::acts(pressed)
                .into_iter()
                .map(|act| pad_act(app, act))
                .collect();
            Task::batch(tasks)
        }
    }
}

/// What a controller's button does.
fn pad_act(app: &mut App, act: crate::mq10_pad::Act) -> Task<Message> {
    use crate::mq10_pad::Act;
    match act {
        Act::Channel(down) => app.shortcut(Shortcut::Channel(down)),
        Act::Unread(down) => app.shortcut(Shortcut::Unread(down)),
        Act::Server(down) => app.shortcut(Shortcut::Server(down)),
        Act::FirstUnread => app.shortcut(Shortcut::JumpToFirstUnread),
        Act::Back => app.escape(),
        Act::Mute => {
            let toggled = crate::account::update(app, crate::account::Event::Mute);
            Task::batch([toggled, app.sync()])
        }
        Act::Deafen => {
            let toggled = crate::account::update(app, crate::account::Event::Deafen);
            Task::batch([toggled, app.sync()])
        }
        Act::Leave => {
            app.client.dispatch(Action::Voice(voice::Command::Leave));
            app.sync()
        }
        Act::Inbox => app.shortcut(Shortcut::Inbox),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_preset_has_an_id_of_its_own_and_at_most_eight_colours() {
        let mut ids: Vec<u32> = PRESETS.iter().map(|preset| preset.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), PRESETS.len());
        assert!(
            PRESETS
                .iter()
                .all(|preset| (1..=8).contains(&preset.stops.len()))
        );
        assert_eq!(preset(18).map(|preset| preset.name), Some("Neon Nights"));
    }

    #[test]
    fn a_dark_preset_mixes_a_near_black_ground_and_a_bright_ink() {
        let (ground, ink) = nitro_colours(preset(9).unwrap());
        assert!(luminance(ground) < 0.1, "{ground:?}");
        assert!(luminance(ink) > 0.5, "{ink:?}");
        let (ground, ink) = nitro_colours(preset(5).unwrap());
        assert!(luminance(ground) > 0.7, "{ground:?}");
        assert!(luminance(ink) < 0.4, "{ink:?}");
    }

    #[test]
    fn hues_go_there_and_back() {
        for colour in [0xFF0000, 0x00FF00, 0x2050C0, 0x808080] {
            let (hue, saturation, light) = hsl(crate::style::hex(colour));
            let [r, g, b, _] = from_hsl(hue, saturation, light).into_rgba8();
            let back = (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b);
            assert_eq!(back, colour);
        }
    }

    #[test]
    fn matugen_colours_are_read_in_both_shapes() {
        let new = br##"{"colors": {"primary": {"dark": "#d0bcff", "light": "#6750a4"}}}"##;
        assert_eq!(matugen_primary(new, true), Some(0xD0BCFF));
        assert_eq!(matugen_primary(new, false), Some(0x6750A4));
        let old = br##"{"colors": {"dark": {"primary": "#aabbcc"}}}"##;
        assert_eq!(matugen_primary(old, true), Some(0xAABBCC));
        let nested = br##"{"colors": {"primary": {"dark": {"color": "#112233"}}}}"##;
        assert_eq!(matugen_primary(nested, true), Some(0x112233));
        assert_eq!(matugen_primary(b"{}", true), None);
    }

    /// Black Glass asks for Acrylic and a see-through window on Windows,
    /// and nowhere else; Window Material's own choice, while on, wins.
    #[test]
    fn black_glass_asks_for_acrylic_unless_window_material_chose() {
        assert_eq!(backdrop_for(None, true), Some(ACRYLIC));
        assert!(clear_for(true, backdrop_for(None, true)));
        assert!(!clear_for(false, backdrop_for(None, true)), "Windows only");
        assert_eq!(backdrop_for(None, false), None);
        assert!(!clear_for(true, backdrop_for(None, false)));
        let mut prefs = Prefs::default();
        prefs
            .mq10_on
            .insert(Mq10::WindowMaterial.key().to_owned(), true);
        prefs
            .mq10_text
            .insert(plugins::MATERIAL.to_owned(), "mica".to_owned());
        assert_eq!(backdrop_for(material(&prefs), true), Some(2), "theirs wins");
        prefs
            .mq10_text
            .insert(plugins::MATERIAL.to_owned(), "tabbed".to_owned());
        assert_eq!(backdrop_for(material(&prefs), false), Some(4));
    }

    /// Black Glass, or a theme copied from it, is glass; another isn't.
    #[test]
    fn a_copy_of_black_glass_is_glass_too() {
        let mut themes = Themes {
            custom: Vec::new(),
            chosen: Some(GLASS_THEME.to_owned()),
        };
        assert!(glass_theme(&themes, GLASS_THEME));
        assert!(!glass_theme(&themes, "frost-blue"));
        let copy = |id: &str, base| backcord_core::theme::Custom {
            id: id.to_owned(),
            name: "Mine".to_owned(),
            base,
            theme: backcord_core::theme::BLACK_GLASS,
        };
        themes.custom = vec![copy("custom:1", GLASS_THEME), copy("custom:2", "backdoor")];
        assert!(glass_theme(&themes, "custom:1"));
        assert!(!glass_theme(&themes, "custom:2"));
        assert!(glass_waits(true, true, false), "a restart makes it glass");
        assert!(!glass_waits(true, true, true), "already glass");
        assert!(!glass_waits(false, true, false), "never on Linux");
        assert!(!glass_waits(true, false, false));
    }

    /// Only a window made see-through lowers Black Glass's grounds, and
    /// only those: menus, fields and tooltips stay solid.
    #[test]
    fn black_glass_grounds_are_glass_only_in_a_clear_window() {
        let solid = crate::themes::theme(GLASS_THEME, &backcord_core::theme::BLACK_GLASS);
        assert_eq!(glass(solid.clone(), false), solid);
        let clear = glass(solid.clone(), true);
        for (ground, was) in [
            (clear.rail, solid.rail),
            (clear.sidebar, solid.sidebar),
            (clear.panel, solid.panel),
            (clear.chat, solid.chat),
            (clear.stage, solid.stage),
        ] {
            assert!(ground.a < was.a && ground.a >= 0.6, "{ground:?}");
            assert_eq!((ground.r, ground.g, ground.b), (was.r, was.g, was.b));
        }
        for colour in [clear.raised, clear.field, clear.tooltip, clear.text] {
            assert!((colour.a - 1.0).abs() < f32::EPSILON, "{colour:?}");
        }
    }

    /// Black Glass's text over each glass ground, its veil and a desktop
    /// behind: text and secondary text at WCAG AA (4.5:1) over a black,
    /// grey or white desktop; muted text over black and grey.
    #[test]
    fn glass_text_reads_over_any_desktop() {
        fn channel(c: f32) -> f32 {
            if c <= 0.039_28 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        }
        fn lum(c: Color) -> f32 {
            0.2126 * channel(c.r) + 0.7152 * channel(c.g) + 0.0722 * channel(c.b)
        }
        fn ratio(a: Color, b: Color) -> f32 {
            let (a, b) = (lum(a), lum(b));
            (a.max(b) + 0.05) / (a.min(b) + 0.05)
        }
        // `top` drawn `solid` over `under`, as the window blends: in sRGB.
        let over = |top: Color, solid: f32, under: Color| Color {
            r: top.r * solid + under.r * (1.0 - solid),
            g: top.g * solid + under.g * (1.0 - solid),
            b: top.b * solid + under.b * (1.0 - solid),
            a: 1.0,
        };
        let theme = crate::themes::theme(GLASS_THEME, &backcord_core::theme::BLACK_GLASS);
        for (ground, solid) in [
            (theme.rail, GLASS_RAIL),
            (theme.sidebar, GLASS_SIDEBAR),
            (theme.panel, GLASS_PANEL),
            (theme.chat, GLASS_CHAT),
            (theme.stage, GLASS_STAGE),
        ] {
            for (desktop, light) in [(0.0, false), (0.5, false), (1.0, true)] {
                let desktop = Color::from_rgb(desktop, desktop, desktop);
                let veiled = over(Color::BLACK, GLASS_VEIL, desktop);
                let seen = over(ground, solid, veiled);
                for ink in [theme.text, theme.secondary] {
                    assert!(ratio(ink, seen) >= 4.5, "{ink:?} on {seen:?}");
                }
                if !light {
                    assert!(ratio(theme.muted, seen) >= 4.5, "muted on {seen:?}");
                }
            }
        }
    }

    #[test]
    fn a_colour_is_written_with_or_without_its_hash() {
        assert_eq!(
            parse_hex("#FFD400").map(Color::into_rgba8),
            Some([0xff, 0xd4, 0, 0xff])
        );
        assert_eq!(
            parse_hex("00ff00").map(Color::into_rgba8),
            Some([0, 0xff, 0, 0xff])
        );
        assert_eq!(parse_hex("nope"), None);
    }
}
