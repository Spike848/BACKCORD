//! What the plug-ins of `settings/pages/look_extras_page.rs` do in the
//! window: High Contrast Focus's ring (drawn by the kit,
//! `high_contrast_focus.rs`); Nitro Client Themes' gradient under the window and
//! its tint of the theme; Wallpaper Colours' accent and tint, read from a
//! picture off the UI thread; Window Material's see-through grounds and the
//! desktop's backdrop; Settings Theme's gradient behind Settings; and
//! Controller Navigation's buttons (`controller.rs` reads the controller).
//! Each does nothing while off. The Black Glass theme takes Window
//! Material's path too, while Window Material itself is off: its grounds
//! glass over the desktop, Acrylic or nothing under them.

use std::{
    path::PathBuf,
    sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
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
    settings::look_extras_page::{self as plugins, LookExtras, is_on, text_of},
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
    // A color theme has its place.
    if !is_on(prefs, LookExtras::NitroThemes) || crate::colour_theme::on(prefs) {
        return None;
    }
    let chosen = match text_of(prefs, plugins::NITRO_PRESET) {
        "" => NITRO_DEFAULT,
        chosen => chosen,
    };
    let account = || backcord_core::backcord_discord::client_theme::preset();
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
    /// Nitro Client Themes' preset the theme was last tinted with.
    nitro: Option<u32>,
    /// Wallpaper Colours: its settings as last looked at, and the picture
    /// asked for and its time then.
    wall_key: Option<String>,
    /// The picture last asked for, as it was, and whether for a dark theme:
    /// Matugen's colours have one for each.
    wall_asked: Option<(PathBuf, Option<SystemTime>, bool)>,
}

#[derive(Clone, Debug)]
pub enum Event {
    /// Wallpaper Colours: time to look again, and the colour found in a
    /// picture.
    WallDue,
    WallCame(PathBuf, Option<u32>),
    /// The desktop's wallpaper and its time, looked up off the window's
    /// thread.
    WallFound(Option<(PathBuf, Option<SystemTime>)>),
    /// The picture written or chosen, and when it last changed.
    WallLooked(PathBuf, Option<SystemTime>),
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
    if crate::colour_theme::on(prefs) {
        return false;
    }
    [
        LookExtras::NitroThemes,
        LookExtras::WallpaperColours,
        LookExtras::WindowMaterial,
    ]
    .into_iter()
    .any(|plugin| is_on(prefs, plugin))
}

/// The theme as given to them, while one of them colours it.
pub fn base(app: &App) -> Option<&Theme> {
    app.look_extras.base.as_ref()
}

/// `theme` as they colour it, before the background makes it see-through:
/// Nitro Client Themes' tint, else Wallpaper Colours'.
pub fn restyle(app: &mut App, theme: Theme) -> Theme {
    let prefs = &app.layout.prefs;
    if !tints(prefs) {
        app.look_extras.base = None;
        app.look_extras.nitro = None;
        return theme;
    }
    app.look_extras.base = Some(theme.clone());
    app.look_extras.nitro = nitro(prefs).map(|preset| preset.id);
    if let Some(preset) = nitro(prefs) {
        let theme = if preset.light == theme.dark {
            // A light preset over a light theme, a dark one over a dark: the
            // theme being edited, as it's edited, or the one chosen.
            let edited = app
                .win
                .settings
                .get()
                .and_then(|settings| settings.editor.as_ref())
                .filter(|editor| editor.editing.as_deref().unwrap_or("editing") == theme.id)
                .map(|editor| editor.theme);
            let (id, mut core) = match edited {
                Some(edited) => (theme.id.as_str(), edited),
                None => {
                    backcord_core::theme::chosen(Some(app.themes.shown_id()), &app.themes.custom)
                }
            };
            backcord_core::theme::set_dark(&mut core, !preset.light);
            crate::themes::theme(id, &core)
        } else {
            theme
        };
        return nitro_tint(theme, preset);
    }
    match wall_colour().filter(|_| is_on(prefs, LookExtras::WallpaperColours)) {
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
        let darkmatter = theme.id == GLASS_THEME;
        theme = glass(theme, glass_opacity(prefs), darkmatter);
        let header = Glass::of(glass_opacity(prefs)).sidebar;
        GLASS_HEADER.store(header.to_bits(), Ordering::Relaxed);
        GLASS_ON.store(true, Ordering::Relaxed);
        return theme;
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
    GLASS_ON.store(false, Ordering::Relaxed);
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

/// Window Material's grounds, how solid, while it's on and the window was
/// made see-through (else nothing would show through them).
fn material_solid(prefs: &Prefs) -> Option<f32> {
    if !is_on(prefs, LookExtras::WindowMaterial) || !made_clear() || crate::colour_theme::on(prefs)
    {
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
    is_on(prefs, LookExtras::WindowMaterial).then(|| match text_of(prefs, plugins::MATERIAL) {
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

/// The desktop's backdrop a window asks for as it's made: Window
/// Material's own while it's on, which wins, else for Black Glass none
/// (its blur, BACKCORD's own or Acrylic, is set once the window is open:
/// [`material_task`]).
pub fn backdrop_for(material: Option<u8>, glass: bool) -> Option<u8> {
    material.or(glass.then_some(NO_BACKDROP))
}

/// Whether a window asking for `backdrop` is made see-through: only
/// Windows has the backdrops, and only the GPU's surface carries the
/// window's alpha to the desktop (tiny-skia's goes through GDI, opaque).
pub fn clear_for(windows: bool, gpu: bool, backdrop: Option<u8>) -> bool {
    windows && gpu && backdrop.is_some()
}

/// The backdrop the main window asks for, the theme chosen as it's made.
fn window_backdrop(app: &App) -> Option<u8> {
    let prefs = &app.layout.prefs;
    backdrop_for(
        material(prefs),
        glass_theme(&app.themes, app.themes.chosen_id()),
    )
}

/// Whether the main window is made see-through, for Window Material or
/// Black Glass, as it's made.
pub fn transparent(app: &App) -> bool {
    let backdrop = window_backdrop(app);
    let gpu = backcord_iced_kit::renderer::gpu();
    let clear = clear_for(cfg!(windows), gpu, backdrop);
    MADE_CLEAR.store(clear, Ordering::Relaxed);
    if glass_theme(&app.themes, app.themes.chosen_id()) {
        tracing::info!(
            target: LOG,
            transparent = clear,
            windows = cfg!(windows),
            renderer = if gpu { "wgpu" } else { "tiny-skia" },
            backdrop = backdrop_name(backdrop),
            "Black Glass: making the window"
        );
    }
    clear
}

/// The target of Black Glass's lines: the window's own (`backcord_iced`)
/// don't reach `backcord.log`, which keeps BACKCORD's (`logging.rs`).
const LOG: &str = "backcord::black_glass";

fn backdrop_name(backdrop: Option<u8>) -> &'static str {
    match backdrop {
        None => "none asked (window opaque)",
        Some(NO_BACKDROP) => "none (Black Glass: the desktop through the window)",
        Some(2) => "Mica",
        Some(3) => "Acrylic",
        Some(4) => "Tabbed",
        Some(_) => "other",
    }
}

/// The window's own ground while the backdrop shows through it: nothing
/// under Window Material; under Black Glass its dark veil, as solid as its
/// glass opacity says, lighter over Acrylic as Glass blur says
/// ([`glass_veil`]), under the whole window (the chat draws no ground of
/// its own, and every other ground is a faint tint on it); none while
/// the window shows the theme's own ground. `iced_wgpu` premultiplies it,
/// as the desktop composes it.
pub fn clear_ground(app: &App) -> Option<Color> {
    if !made_clear() {
        return None;
    }
    let prefs = &app.layout.prefs;
    if material(prefs).is_some() {
        return Some(Color::TRANSPARENT);
    }
    glass_shown(app, &app.theme.id).then(|| Color {
        a: glass_veil(glass_opacity(prefs), glass_blur(prefs)),
        ..crate::style::hex(GLASS_BLACK)
    })
}

/// Sets the window's backdrop, on the window just made and again as the
/// theme or Glass blur changes: Window Material's own while it's on; under
/// Black Glass, Acrylic while Glass blur is above 0, else none (the
/// desktop sharp); with neither, none. Each is set in place, both ways,
/// the window staying see-through.
pub fn material_task(app: &App) -> Task<Message> {
    let Some(id) = app.shell.window else {
        return Task::none();
    };
    if !made_clear() {
        return Task::none();
    }
    let dark = app.theme.dark;
    let prefs = &app.layout.prefs;
    let glass = glass_theme(&app.themes, app.themes.chosen_id());
    let backdrop = material(prefs).unwrap_or(if glass && glass_blur(prefs) > 0 {
        ACRYLIC
    } else {
        NO_BACKDROP
    });
    let own_title_bar = app.shell.own_title_bar;
    iced::window::run(id, move |window| {
        crate::desktop::desktop().window_material(window, backdrop, dark, own_title_bar);
    })
    .discard()
}

/// After the window was resized (maximized or restored among it): the
/// backdrop set again while one stretches the frame, which Windows may
/// have dropped with the frame's change.
pub fn after_resize(app: &App) -> Task<Message> {
    let prefs = &app.layout.prefs;
    let stretched = material(prefs).is_some()
        || (glass_theme(&app.themes, app.themes.chosen_id()) && glass_blur(prefs) > 0);
    if stretched {
        material_task(app)
    } else {
        Task::none()
    }
}

/// Black Glass's line in `backcord.log` once the window is open: its
/// clear colour, backdrop, blur, renderer and how its surface presents.
pub fn glass_log(app: &App) {
    if !glass_theme(&app.themes, app.themes.chosen_id()) {
        return;
    }
    let clear = clear_ground(app).unwrap_or(Color::TRANSPARENT);
    let blur = glass_blur(&app.layout.prefs);
    tracing::info!(
        target: LOG,
        "Black Glass: window clear={:.2},{:.2},{:.2} alpha {:.2}, backdrop={}, blur={} ({}), renderer={}, alpha mode={}",
        clear.r,
        clear.g,
        clear.b,
        clear.a,
        backdrop_name(window_backdrop(app).filter(|_| made_clear())),
        blur,
        if blur > 0 {
            "Windows' Acrylic, the veil lightened over it"
        } else {
            "none, the desktop sharp"
        },
        if backcord_iced_kit::renderer::gpu() { "wgpu" } else { "tiny-skia" },
        iced_wgpu::PRESENTS
            .lock()
            .map(|presents| presents.clone())
            .unwrap_or_default(),
    );
}

// Black Glass.

/// The built-in theme whose window is glass over the desktop.
pub const GLASS_THEME: &str = "black-glass";

/// Windows' backdrops Black Glass asks for (`DWMWA_SYSTEMBACKDROP_TYPE`):
/// none (`DWMSBT_NONE`), the desktop seen sharp through the window, at
/// Glass blur 0; Acrylic (`DWMSBT_TRANSIENTWINDOW`), its blur fixed, above.
const NO_BACKDROP: u8 = 1;
const ACRYLIC: u8 = 3;

/// "Glass opacity" unless set, and its least and most, in percent.
pub const GLASS_OPACITY: u8 = 73;
pub const GLASS_LEAST: u8 = 5;
pub const GLASS_MOST: u8 = 95;

/// Black Glass over the desktop, as DarkMatter lays its glass over its
/// picture: one dark veil, the window's own clear ground, under the whole
/// window, as solid as the glass opacity (73% unless set: the desktop
/// seen strongly dimmed through the chat), and every ground on it a tint
/// of its black, so the window reads as one tinted glass, the lists a
/// little darker: the rail (and the title bar on it), the channel and DM
/// lists and the side panels (member list, profile) 26%, seen 80% solid
/// with the veil, and the conversation's header as they (`glass_header`);
/// cards (the account's among them) and a call's stage 10% (its tiles
/// solid, in their own colours); wells 15%; the chat and the composer's
/// bar none, the veil alone. Tints laid on one another (a card
/// on the list) stay short of solid. Menus, popups, tooltips and dialogs,
/// drawn over the window, stay solid.
const GLASS_RAIL: f32 = 0.26;
const GLASS_SIDEBAR: f32 = 0.26;
const GLASS_PANEL: f32 = 0.26;
const GLASS_CARD: f32 = 0.10;
const GLASS_STAGE: f32 = 0.10;
const GLASS_SUNKEN: f32 = 0.15;
/// Black Glass's veil and tints: DarkMatter's black, a breath toward its
/// darker ground `#0c0e12`.
const GLASS_BLACK: u32 = 0x030405;

/// Black Glass is shown as glass now, for what draws its own grounds
/// outside the theme (a call's tiles).
static GLASS_ON: AtomicBool = AtomicBool::new(false);

/// The tint of the conversation's header under Black Glass, as the
/// lists' (`f32` bits): the header seen as solid as they are.
static GLASS_HEADER: AtomicU32 = AtomicU32::new(0);

/// The conversation's header's own ground: Black Glass's tint while it's
/// shown as glass, none otherwise (the header lies on the chat's ground).
pub fn glass_header() -> Color {
    if !GLASS_ON.load(Ordering::Relaxed) {
        return Color::TRANSPARENT;
    }
    Color {
        a: f32::from_bits(GLASS_HEADER.load(Ordering::Relaxed)),
        ..crate::style::hex(GLASS_BLACK)
    }
}

/// Whether `theme` is Black Glass's glass, as the window's own parts
/// take it: what opens over the window takes its solid theme.
pub fn is_glass(theme: &Theme) -> bool {
    GLASS_ON.load(Ordering::Relaxed) && theme.chat.a <= f32::EPSILON
}

/// A card's ground in the chat or a panel (an embed, a file, an invite,
/// a poll, a code block, a forwarded message): `colour`, or under Black
/// Glass its cards' tint, so cards laid in a list or one on another stay
/// glass.
pub fn glass_card(theme: &Theme, colour: Color) -> Color {
    if is_glass(theme) {
        theme.raised
    } else {
        colour
    }
}

/// How much of a profile's banner colour Black Glass keeps where the
/// banner has no picture: enough to tell the colour, the desktop still
/// showing through it.
pub const GLASS_BANNER: f32 = 0.35;

/// A profile banner's colour in the window as Black Glass shows it: at
/// most [`GLASS_BANNER`] solid; as it is otherwise. The picture over it
/// stays solid.
pub fn glass_banner(theme: &Theme, colour: Color) -> Color {
    if is_glass(theme) {
        banner_through(colour)
    } else {
        colour
    }
}

/// `colour` at most [`GLASS_BANNER`] solid.
fn banner_through(colour: Color) -> Color {
    Color {
        a: colour.a.min(GLASS_BANNER),
        ..colour
    }
}

/// How light Black Glass's veil gets over Acrylic at Glass blur 100.
const FROST_VEIL: f32 = 0.25;

/// Black Glass's veil at its glass `opacity` and Glass `blur`. Windows'
/// Acrylic, under the window while the blur is above 0, blurs at one fixed
/// strength; what the slider sets is how much of it shows through the
/// veil: at 1 the veil as the opacity says, the blur only just seen; up to
/// 100 the veil lightened to [`FROST_VEIL`] (never darker than it was), the
/// blurred desktop plain, frosted and milky. Acrylic's own dark layer keeps
/// text readable over it (`glass_text_reads_over_any_desktop`).
pub fn glass_veil(opacity: u8, blur: u8) -> f32 {
    let veil = Glass::of(opacity).veil;
    if blur == 0 {
        return veil;
    }
    let floor = veil.min(FROST_VEIL);
    veil - (veil - floor) * f32::from(blur.min(100)) / 100.0
}

/// Black Glass's "Glass opacity", 5 to 95 %.
pub fn glass_opacity(prefs: &Prefs) -> u8 {
    prefs
        .glass_opacity
        .unwrap_or(GLASS_OPACITY)
        .clamp(GLASS_LEAST, GLASS_MOST)
}

/// Black Glass's blur, 0 to 100 ([`glass_veil`]); none unless set, so the
/// desktop shows sharp, as under DarkMatter.
pub fn glass_blur(prefs: &Prefs) -> u8 {
    prefs.glass_blur.unwrap_or(0).min(100)
}

/// How solid Black Glass's veil is, and each ground's tint on it: the
/// veil the glass opacity itself, the tints theirs scaled alike (73%
/// gives them as they are).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glass {
    pub veil: f32,
    pub rail: f32,
    pub sidebar: f32,
    pub panel: f32,
    pub card: f32,
    pub stage: f32,
    pub sunken: f32,
}

impl Glass {
    pub fn of(opacity: u8) -> Self {
        let scale = f32::from(opacity) / f32::from(GLASS_OPACITY);
        let tint = |at: f32| (at * scale).clamp(0.0, 1.0);
        Self {
            veil: (f32::from(opacity) / 100.0).clamp(0.0, 1.0),
            rail: tint(GLASS_RAIL),
            sidebar: tint(GLASS_SIDEBAR),
            panel: tint(GLASS_PANEL),
            card: tint(GLASS_CARD),
            stage: tint(GLASS_STAGE),
            sunken: tint(GLASS_SUNKEN),
        }
    }
}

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
/// and no picture or color theme of Appearance's covers the window.
pub fn glass_shown(app: &App, id: &str) -> bool {
    let prefs = &app.layout.prefs;
    made_clear()
        && material(prefs).is_none()
        && !picture_shown(prefs)
        && !crate::colour_theme::on(prefs)
        && glass_theme(&app.themes, id)
}

/// The theme shown again once the window was made see-through: the first
/// theme was worked out before the window was made, its grounds solid.
pub fn reshow_glass(app: &mut App) {
    if glass_shown(app, app.themes.chosen_id()) {
        reshow(app);
    }
}

/// `theme` with Black Glass's grounds glass over the desktop: the chat's
/// none of its own, the veil under the window (`clear_ground`) its
/// ground; the rail, the lists, the side panels, the stage, cards and
/// wells a faint tint as [`Glass`] says, buttons, fields and the composer
/// faint too. For Black Glass itself (`darkmatter`) the tints are
/// DarkMatter's black and its washes its own: a pointed row darkened
/// (black at 25%), a pointed item and the chosen channel lit (white at 5%
/// and 7%), fields and the composer white at 4%, buttons at 6% (10%
/// pointed). A copy tints in its own colours, its washes half as solid.
/// Tooltips, and what opens over the window (`theme_over`), stay solid.
pub fn glass(mut theme: Theme, opacity: u8, darkmatter: bool) -> Theme {
    let glass = Glass::of(opacity);
    let white = |a| Color { a, ..Color::WHITE };
    if darkmatter {
        let black = crate::style::hex(GLASS_BLACK);
        for ground in [
            &mut theme.rail,
            &mut theme.sidebar,
            &mut theme.panel,
            &mut theme.chat,
            &mut theme.stage,
            &mut theme.raised,
            &mut theme.sunken,
        ] {
            *ground = black;
        }
        theme.hover = white(0.05);
        theme.active = white(0.07);
        theme.row_hover = Color {
            a: 0.25,
            ..Color::BLACK
        };
        theme.field = white(0.04);
        theme.button_default = white(0.06);
        theme.button_default_hover = white(0.10);
    } else {
        for wash in [
            &mut theme.hover,
            &mut theme.active,
            &mut theme.row_hover,
            &mut theme.button_default,
            &mut theme.button_default_hover,
        ] {
            wash.a *= 0.5;
        }
        theme.field.a *= 0.3;
    }
    theme.composer = theme.field;
    theme.chat.a = 0.0;
    for (ground, tint) in [
        (&mut theme.rail, glass.rail),
        (&mut theme.sidebar, glass.sidebar),
        (&mut theme.panel, glass.panel),
        (&mut theme.stage, glass.stage),
        (&mut theme.raised, glass.card),
        (&mut theme.sunken, glass.sunken),
    ] {
        ground.a = tint;
    }
    theme
}

/// Whether Appearance says a restart makes Black Glass see-through: it's
/// chosen on Windows, drawn with the GPU, and the window wasn't made
/// see-through.
pub fn glass_waits(windows: bool, gpu: bool, glass: bool, clear: bool) -> bool {
    windows && gpu && glass && !clear
}

/// [`glass_waits`] for the theme chosen in `themes`.
pub fn glass_needs_restart(themes: &Themes) -> bool {
    glass_waits(
        cfg!(windows),
        backcord_iced_kit::renderer::gpu(),
        glass_theme(themes, themes.chosen_id()),
        made_clear(),
    )
}

/// Whether Appearance says Black Glass needs the GPU: it's chosen on
/// Windows, and BACKCORD draws on the processor, whose window is opaque.
pub fn glass_needs_gpu(themes: &Themes) -> bool {
    cfg!(windows) && !backcord_iced_kit::renderer::gpu() && glass_theme(themes, themes.chosen_id())
}

// Settings Theme.

/// Settings Theme's ground behind Settings, while it's on: Nitro Client
/// Themes' gradient, else the profile's theme colours, else the accent
/// down to the chat's ground; dimmed as it says.
pub fn settings_ground(cx: Ctx<'_>) -> Option<Background> {
    let prefs = &cx.layout.prefs;
    if !is_on(prefs, LookExtras::SettingsTheme) {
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
    backcord_iced_kit::high_contrast_focus::set(wanted_ring(prefs));
    // The account's own preset comes with Discord's READY, after the first
    // look, and may change later: the tint follows it as the gradient does.
    let preset = nitro(prefs).map(|preset| preset.id);
    if (!app.look_extras.applied && tints(prefs)) || app.look_extras.nitro != preset {
        app.look_extras.applied = true;
        reshow(app);
    }
    wall_look(app, false)
}

/// High Contrast Focus's ring, while it's on.
pub fn wanted_ring(prefs: &Prefs) -> Option<(Color, f32)> {
    is_on(prefs, LookExtras::FocusRing).then(|| focus_ring(prefs))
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
    let base = app
        .look_extras
        .base
        .clone()
        .unwrap_or_else(|| crate::look_plugins::to_show(app));
    app.show_theme(base);
}

/// Wallpaper Colours' clock, while on, and Controller Navigation's reads,
/// while the window is in front: elsewhere its buttons are another program's.
pub fn subscriptions(app: &App) -> Vec<Subscription<Message>> {
    let prefs = &app.layout.prefs;
    let mut subscriptions = Vec::new();
    if is_on(prefs, LookExtras::WallpaperColours) {
        subscriptions
            .push(iced::time::every(WALL_EVERY).map(|_| Message::LookExtras(Event::WallDue)));
    }
    if is_on(prefs, LookExtras::Controller) && app.shell.focused && !crate::chatwin::is_child() {
        subscriptions.push(
            Subscription::run(crate::controller::presses)
                .map(|pressed| Message::LookExtras(Event::Pad(pressed))),
        );
    }
    subscriptions
}

/// The picture Wallpaper Colours reads: the one written, else
/// Appearance's background; with neither, the desktop's wallpaper
/// ([`desktop_wallpaper`]), looked up off the window's thread.
fn wall_written(prefs: &Prefs) -> Option<PathBuf> {
    let written = text_of(prefs, plugins::WALL_SOURCE).trim();
    if !written.is_empty() {
        return Some(PathBuf::from(written));
    }
    prefs
        .backdrop
        .as_deref()
        .filter(|file| !file.is_empty())
        .map(PathBuf::from)
}

/// When the file at `path` last changed.
fn modified(path: &std::path::Path) -> Option<SystemTime> {
    std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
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
            let path = PathBuf::from(
                <std::ffi::OsString as std::os::unix::ffi::OsStringExt>::from_vec(uri_path(&said)),
            );
            if !path.as_os_str().is_empty() && path.is_file() {
                return Some(path);
            }
        }
        None
    }
}

/// The path in gsettings' answer for a picture: quoted, `file://` before
/// it, and its spaces and other characters percent-encoded, as bytes.
#[cfg(not(windows))]
fn uri_path(said: &str) -> Vec<u8> {
    let path = said.trim().trim_matches('\'').trim_start_matches("file://");
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let escaped = (bytes[at] == b'%')
            .then(|| path.get(at + 1..at + 3))
            .flatten()
            .filter(|hex| hex.bytes().all(|digit| digit.is_ascii_hexdigit()))
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        if let Some(byte) = escaped {
            out.push(byte);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    out
}

/// Asks for the picture's colour again when it's another picture, or it
/// changed (`again`, on the clock); forgets it while off.
fn wall_look(app: &mut App, again: bool) -> Task<Message> {
    let prefs = &app.layout.prefs;
    if !is_on(prefs, LookExtras::WallpaperColours) {
        app.look_extras.wall_key = None;
        if app.look_extras.wall_asked.take().is_some() {
            keep_wall(None);
        }
        return Task::none();
    }
    // Looked at again as its settings change, and on the clock.
    let key = format!(
        "{}\n{}\n{}",
        text_of(prefs, plugins::WALL_SOURCE),
        prefs.backdrop.as_deref().unwrap_or_default(),
        app.theme_solid.dark
    );
    if !again && app.look_extras.wall_key.as_deref() == Some(key.as_str()) {
        return Task::none();
    }
    app.look_extras.wall_key = Some(key);
    if let Some(source) = wall_written(prefs) {
        // Off the window's thread: it may be on a slow network share.
        return Task::perform(
            async move {
                let path = source.clone();
                let modified = tokio::task::spawn_blocking(move || modified(&path))
                    .await
                    .ok()
                    .flatten();
                (source, modified)
            },
            |(source, modified)| Message::LookExtras(Event::WallLooked(source, modified)),
        );
    }
    // The desktop's: gsettings runs off the window's thread.
    Task::perform(
        async {
            tokio::task::spawn_blocking(|| {
                let found = desktop_wallpaper()?;
                let modified = modified(&found);
                Some((found, modified))
            })
            .await
            .ok()
            .flatten()
        },
        |found| Message::LookExtras(Event::WallFound(found)),
    )
}

/// Asks for the colour of `source`, changed at `modified`, unless it was
/// the picture last asked for.
fn wall_ask(app: &mut App, source: PathBuf, modified: Option<SystemTime>) -> Task<Message> {
    let dark = app.theme_solid.dark;
    let asked = Some((source.clone(), modified, dark));
    if app.look_extras.wall_asked == asked {
        return Task::none();
    }
    app.look_extras.wall_asked = asked;
    Task::perform(
        async move {
            let path = source.clone();
            let colour = tokio::task::spawn_blocking(move || read_colour(&path, dark))
                .await
                .ok()
                .flatten();
            (source, colour)
        },
        |(source, colour)| Message::LookExtras(Event::WallCame(source, colour)),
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
        Event::WallFound(found) => {
            // Still the desktop's that's wanted: on, and nothing written
            // or chosen since.
            let prefs = &app.layout.prefs;
            match found {
                Some((source, modified))
                    if is_on(prefs, LookExtras::WallpaperColours)
                        && wall_written(prefs).is_none() =>
                {
                    wall_ask(app, source, modified)
                }
                _ => Task::none(),
            }
        }
        Event::WallLooked(source, modified) => {
            let prefs = &app.layout.prefs;
            if is_on(prefs, LookExtras::WallpaperColours)
                && wall_written(prefs).as_ref() == Some(&source)
            {
                wall_ask(app, source, modified)
            } else {
                Task::none()
            }
        }
        Event::WallCame(source, colour) => {
            let current = app.look_extras.wall_asked.as_ref().map(|(path, ..)| path);
            if current == Some(&source)
                && is_on(&app.layout.prefs, LookExtras::WallpaperColours)
                && colour != wall_colour()
            {
                keep_wall(colour);
                reshow(app);
            }
            Task::none()
        }
        Event::Pad(pressed) => {
            if !is_on(&app.layout.prefs, LookExtras::Controller) || !app.shell.focused {
                return Task::none();
            }
            let tasks: Vec<Task<Message>> = crate::controller::acts(pressed)
                .into_iter()
                .map(|act| pad_act(app, act))
                .collect();
            Task::batch(tasks)
        }
    }
}

/// What a controller's button does.
fn pad_act(app: &mut App, act: crate::controller::Act) -> Task<Message> {
    use crate::controller::Act;
    // App Lock leaves the call's own buttons.
    if app.lock.locked && !matches!(act, Act::Mute | Act::Deafen | Act::Leave) {
        return Task::none();
    }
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

    /// GNOME's wallpaper address is read as the file's path, its escapes
    /// undone.
    #[cfg(not(windows))]
    #[test]
    fn gnome_wallpaper_addresses_are_percent_decoded() {
        assert_eq!(
            uri_path("'file:///home/a/My%20Walls/caf%C3%A9.jpg'\n"),
            "/home/a/My Walls/café.jpg".as_bytes()
        );
        assert_eq!(uri_path("'/plain/path.png'"), b"/plain/path.png");
        assert_eq!(
            uri_path("'file:///odd%2'"),
            b"/odd%2",
            "a broken escape stays"
        );
    }

    /// Window Material's grounds stay solid while the window wasn't made
    /// see-through, as nothing would show through them.
    #[test]
    fn window_material_leaves_the_grounds_solid_in_an_opaque_window() {
        let mut prefs = Prefs::default();
        prefs
            .mq10_on
            .insert(LookExtras::WindowMaterial.key().to_owned(), true);
        assert!(!made_clear(), "tests draw an opaque window");
        assert_eq!(material_solid(&prefs), None);
    }

    /// Matugen's file has a colour for a dark theme and one for a light one:
    /// it's read again as the theme goes from one to the other.
    #[test]
    fn a_picture_is_asked_for_again_as_the_theme_turns_light() {
        let (mut app, _folder) = crate::tests::preview();
        let picture = PathBuf::from("wall.json");
        app.theme_solid.dark = true;
        let _ = wall_ask(&mut app, picture.clone(), None);
        assert_eq!(
            app.look_extras.wall_asked,
            Some((picture.clone(), None, true))
        );
        app.theme_solid.dark = false;
        let _ = wall_ask(&mut app, picture.clone(), None);
        assert_eq!(app.look_extras.wall_asked, Some((picture, None, false)));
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

    /// Black Glass asks for no system backdrop (its blur is the window's
    /// accent) and a see-through window on Windows with the GPU, and
    /// nowhere else; Window Material's own choice, while on, wins.
    #[test]
    fn black_glass_asks_for_no_backdrop_unless_window_material_chose() {
        assert_eq!(backdrop_for(None, true), Some(NO_BACKDROP));
        assert!(clear_for(true, true, backdrop_for(None, true)));
        assert!(
            !clear_for(false, true, backdrop_for(None, true)),
            "Windows only"
        );
        assert!(
            !clear_for(true, false, backdrop_for(None, true)),
            "tiny-skia's window is opaque"
        );
        assert_eq!(backdrop_for(None, false), None);
        assert!(!clear_for(true, true, backdrop_for(None, false)));
        let mut prefs = Prefs::default();
        assert_eq!(glass_opacity(&prefs), GLASS_OPACITY);
        assert_eq!(glass_blur(&prefs), 0, "sharp unless set");
        prefs.glass_opacity = Some(100);
        assert_eq!(glass_opacity(&prefs), GLASS_MOST);
        prefs.glass_opacity = Some(0);
        assert_eq!(glass_opacity(&prefs), GLASS_LEAST);
        prefs
            .mq10_on
            .insert(LookExtras::WindowMaterial.key().to_owned(), true);
        prefs
            .mq10_text
            .insert(plugins::MATERIAL.to_owned(), "mica".to_owned());
        assert_eq!(backdrop_for(material(&prefs), true), Some(2), "theirs wins");
        prefs
            .mq10_text
            .insert(plugins::MATERIAL.to_owned(), "tabbed".to_owned());
        assert_eq!(backdrop_for(material(&prefs), false), Some(4));
    }

    /// Glass blur lightens the veil over Acrylic, from the opacity's at 1
    /// to its lightest at 100, never darker; at 0 the veil is the
    /// opacity's.
    #[test]
    fn the_blur_lets_more_of_acrylic_through_the_veil() {
        let veil = Glass::of(GLASS_OPACITY).veil;
        assert!((glass_veil(GLASS_OPACITY, 0) - veil).abs() < f32::EPSILON);
        assert!((glass_veil(GLASS_OPACITY, 1) - veil).abs() < 0.01);
        assert!((glass_veil(GLASS_OPACITY, 100) - FROST_VEIL).abs() < f32::EPSILON);
        let mut last = veil;
        for blur in 1..=100 {
            let now = glass_veil(GLASS_OPACITY, blur);
            assert!(now <= last);
            last = now;
        }
        // A veil lighter than the frost's stays as it is.
        let light = Glass::of(GLASS_LEAST).veil;
        assert!((glass_veil(GLASS_LEAST, 100) - light).abs() < f32::EPSILON);
    }

    /// Glass blur was a switch once: on reads as 100, off as 0.
    #[test]
    fn an_older_layouts_blur_switch_reads_as_a_level() {
        // An older layout's switch reads as a level.
        let read = |json: &str| {
            serde_json::from_str::<Prefs>(json)
                .expect("prefs")
                .glass_blur
        };
        assert_eq!(read(r#"{"glass_blur": true}"#), Some(100));
        assert_eq!(read(r#"{"glass_blur": false}"#), Some(0));
        assert_eq!(read(r#"{"glass_blur": 30}"#), Some(30));
        assert_eq!(read(r#"{"glass_blur": null}"#), None);
        assert_eq!(read("{}"), None);
    }

    /// Black Glass, or a theme copied from it, is glass; another isn't.
    #[test]
    fn a_copy_of_black_glass_is_glass_too() {
        let mut themes = Themes {
            custom: Vec::new(),
            chosen: Some(GLASS_THEME.to_owned()),
            here: None,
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
        assert!(
            glass_waits(true, true, true, false),
            "a restart makes it glass"
        );
        assert!(!glass_waits(true, true, true, true), "already glass");
        assert!(!glass_waits(false, true, true, false), "never on Linux");
        assert!(!glass_waits(true, false, true, false), "never on the CPU");
        assert!(!glass_waits(true, true, false, false));
    }

    /// At the glass opacity's default (73%) the veil under the window is
    /// 73% solid and the lists' tints on it make them 80%; cards, the stage
    /// and wells fainter; the slider sets the veil and scales the tints
    /// alike. Two tints laid on each other stay short of solid.
    #[test]
    fn the_glass_opacity_sets_one_veil_and_tints() {
        let glass = Glass::of(GLASS_OPACITY);
        let close = |a: f32, b: f32| (a - b).abs() < 0.01;
        let seen = |tint: f32| 1.0 - (1.0 - glass.veil) * (1.0 - tint);
        assert!(close(glass.veil, 0.73));
        for tint in [glass.rail, glass.sidebar, glass.panel] {
            assert!(close(seen(tint), 0.80), "{}", seen(tint));
        }
        assert!(close(glass.card, 0.10) && close(glass.stage, 0.10));
        assert!(close(glass.sunken, 0.15));
        let thin = Glass::of(GLASS_LEAST);
        assert!(thin.veil < 0.06 && thin.rail < 0.02);
        // A card on the list, over the veil.
        let stacked = 1.0 - (1.0 - glass.veil) * (1.0 - glass.sidebar) * (1.0 - glass.card);
        assert!(stacked < 0.85, "{stacked}");
    }

    /// Black Glass's grounds, cards and wells tints of DarkMatter's
    /// black, the chat's left to the veil; tooltips and inks solid; washes,
    /// buttons, fields and the composer DarkMatter's see-through white and
    /// black.
    #[test]
    fn black_glass_grounds_are_glass_and_the_rest_solid() {
        let solid = crate::themes::theme(GLASS_THEME, &backcord_core::theme::BLACK_GLASS);
        let clear = glass(solid.clone(), GLASS_OPACITY, true);
        assert!(
            clear.chat.a.abs() < f32::EPSILON,
            "drawn by the clear ground"
        );
        let black = crate::style::hex(GLASS_BLACK);
        for ground in [
            clear.rail,
            clear.sidebar,
            clear.panel,
            clear.stage,
            clear.raised,
            clear.sunken,
        ] {
            assert!(ground.a <= 0.26 + 1e-5, "{ground:?}");
            assert_eq!((ground.r, ground.g, ground.b), (black.r, black.g, black.b));
        }
        for colour in [clear.tooltip, clear.text, clear.accent] {
            assert!((colour.a - 1.0).abs() < f32::EPSILON, "{colour:?}");
        }
        assert_eq!(clear.accent, solid.accent);
        let white = |a| Color { a, ..Color::WHITE };
        assert_eq!(
            [clear.hover, clear.active, clear.field, clear.composer],
            [white(0.05), white(0.07), white(0.04), white(0.04)]
        );
        assert_eq!(
            clear.row_hover,
            Color {
                a: 0.25,
                ..Color::BLACK
            }
        );
        // A copy keeps its colours, its washes half as solid.
        let copy = glass(solid.clone(), GLASS_OPACITY, false);
        assert_eq!((copy.rail.r, copy.rail.g), (solid.rail.r, solid.rail.g));
        assert!((copy.hover.a - solid.hover.a * 0.5).abs() < f32::EPSILON);
    }

    #[test]
    fn a_banners_colour_lets_the_desktop_through_and_keeps_its_hue() {
        let black = banner_through(Color::BLACK);
        assert!((black.a - GLASS_BANNER).abs() < f32::EPSILON);
        let red = banner_through(Color::from_rgb(0.9, 0.1, 0.1));
        assert_eq!((red.r, red.g, red.b), (0.9, 0.1, 0.1));
        // Fainter already, it stays as it is.
        let faint = Color::from_rgba(0.2, 0.3, 0.4, 0.1);
        assert_eq!(banner_through(faint), faint);
        // A solid theme's banner is untouched.
        let solid = crate::themes::theme(GLASS_THEME, &backcord_core::theme::BLACK_GLASS);
        assert!(solid.chat.a > 0.5);
        assert_eq!(glass_banner(&solid, Color::BLACK), Color::BLACK);
    }

    /// Black Glass's inks over each glass ground and a desktop behind, at
    /// the default glass opacity. Clear glass, as it starts, keeps text
    /// WCAG AA (4.5:1) over a white, grey or black desktop. With the blur at
    /// its most, the veil at its lightest, Windows' dark Acrylic lies
    /// between, taken here as the desktop 80% of the way to its tint
    /// `#2c2c2c` (it's more: its luminosity layer is 96% solid): text keeps
    /// AA over a white, grey or black desktop, secondary text 3:1. Every
    /// ratio is printed (`--nocapture`); muted text is only printed.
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
        let shown = glass(theme.clone(), GLASS_OPACITY, true);
        let tint = crate::style::hex(0x2c2c2c);
        for blur in [true, false] {
            let veil = glass_veil(GLASS_OPACITY, if blur { 100 } else { 0 });
            for desktop in [1.0, 0.5, 0.0] {
                let behind = Color::from_rgb(desktop, desktop, desktop);
                let behind = if blur {
                    over(tint, 0.8, behind)
                } else {
                    behind
                };
                let chat = over(crate::style::hex(GLASS_BLACK), veil, behind);
                // The chat's own ground is the veil alone.
                for (name, ground) in [
                    ("chat", None),
                    ("lists", Some(shown.sidebar)),
                    ("panels", Some(shown.panel)),
                    ("rail", Some(shown.rail)),
                    ("stage", Some(shown.stage)),
                ] {
                    let seen = ground.map_or(chat, |ground| over(ground, ground.a, chat));
                    let [text, secondary, muted] =
                        [theme.text, theme.secondary, theme.muted].map(|ink| ratio(ink, seen));
                    println!(
                        "blur {blur}, desktop {desktop}, {name}: text {text:.2}, secondary {secondary:.2}, muted {muted:.2}"
                    );
                    if blur {
                        assert!(text >= 4.5 && secondary >= 3.0, "{name} over {desktop}");
                    } else {
                        assert!(text >= 4.5, "{name} over {desktop}");
                    }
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
