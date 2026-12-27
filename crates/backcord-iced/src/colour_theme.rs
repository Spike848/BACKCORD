//! Color themes: a blend of a few colours (`theme::blend` in the core)
//! painted once under the whole window, over any theme. The window's
//! grounds become see-through tints over it, so rail, lists, chat and
//! panels read as one; menus, dialogs, fields and buttons are opaque and
//! take a little of its colour. Every text is moved till it reads on all
//! of it. It's one gradient quad and a few colours worked out as it's
//! chosen: nothing runs while it shows, and it asks for no frame. While
//! it's on, the pictures and gradients that otherwise go under the window
//! give way to it. Settings' part is `settings/colour_themes.rs`; see
//! "Color themes" in docs/themes.md.

use std::path::Path;

use backcord_core::theme::{self as palette, Colour, blend::Blend};
use iced::{Background, Color, gradient::Linear};

use crate::{
    app::App,
    layout::Prefs,
    theme::{Theme, contrast, legible, mix},
};

/// How far the blend stays from the text's side of the scale: at least
/// this contrast with white in a dark one, with black in a light one. It
/// leaves room for secondary and faded text that both read and tell apart.
const DARK_LIMIT: f32 = 10.5;
const LIGHT_LIMIT: f32 = 14.0;

/// How solid each ground is over the blend. The chat has none of its own:
/// it is the blend.
const RAIL: f32 = 0.34;
const SIDEBAR: f32 = 0.20;
const PANEL: f32 = 0.30;
const STAGE: f32 = 0.45;

/// A row under the pointer, one chosen and a message under the pointer:
/// how much white, or black in a light blend, lies over them.
const HOVER: f32 = 0.08;
const ACTIVE: f32 = 0.13;
const ROW_HOVER: f32 = 0.05;

/// The blend as the window shows it, and the theme it lies over, to work
/// out from again as either changes.
pub struct Painted {
    base: Theme,
    stops: Vec<Color>,
    angle: u16,
}

impl Painted {
    /// The theme under it, as it was given.
    pub fn base(&self) -> &Theme {
        &self.base
    }
}

/// Whether a color theme shows.
pub fn on(prefs: &Prefs) -> bool {
    prefs.colour_theme.is_some()
}

/// Takes the color theme off for good, as a theme or a background picture
/// is chosen in its place. The window shows it once its theme is shown.
pub fn clear(prefs: &mut Prefs, root: &Path) -> bool {
    let had = prefs.colour_theme.take().is_some();
    if had {
        crate::layout::store(root, "colour_theme", None::<Blend>);
    }
    had
}

/// The theme shown through the color theme kept, as the window opens.
pub fn start(app: &mut App) {
    if on(&app.layout.prefs) {
        let theme = app.themes.shown();
        app.show_theme(theme);
    }
}

/// `theme` in the blend's colours, all of it solid, while one is on.
pub fn restyle(app: &mut App, theme: Theme) -> Theme {
    // The theme editor shows the theme it edits as it is.
    let editing = app
        .win
        .settings
        .get()
        .is_some_and(|settings| settings.preview().is_some());
    // A server's own theme shows as it is too.
    let bare = editing || app.themes.here().is_some();
    let Some(blend) = app.layout.prefs.colour_theme.as_ref().filter(|_| !bare) else {
        app.backdrop.blend = None;
        return theme;
    };
    let (dressed, stops) = dress(blend, theme.clone());
    app.backdrop.blend = Some(Painted {
        base: theme,
        stops,
        angle: blend.angle,
    });
    dressed
}

/// `theme` as the window's own parts show it: their grounds tints over
/// the blend, their washes see-through.
pub fn see_through(app: &App, mut theme: Theme) -> Theme {
    if app.backdrop.blend.is_none() {
        return theme;
    }
    theme.chat.a = 0.0;
    for (ground, solid) in [
        (&mut theme.rail, RAIL),
        (&mut theme.sidebar, SIDEBAR),
        (&mut theme.panel, PANEL),
        (&mut theme.stage, STAGE),
    ] {
        ground.a = solid;
    }
    let far = far(theme.dark);
    for (wash, solid) in [
        (&mut theme.hover, HOVER),
        (&mut theme.active, ACTIVE),
        (&mut theme.row_hover, ROW_HOVER),
    ] {
        *wash = Color { a: solid, ..far };
    }
    theme
}

/// The blend under the whole window, its title bar too, while one is on.
pub fn ground(app: &App) -> Option<Background> {
    let blend = app.backdrop.blend.as_ref()?;
    Some(gradient(&blend.stops, blend.angle))
}

/// A gradient of a blend's own colours, as its tile shows it.
pub fn swatch(colours: impl IntoIterator<Item = Colour>, angle: u16) -> Background {
    let colours: Vec<Color> = colours.into_iter().map(crate::themes::color).collect();
    gradient(&colours, angle)
}

fn gradient(stops: &[Color], angle: u16) -> Background {
    let last = stops.len().saturating_sub(1).max(1) as f32;
    // A gradient has room for eight; a blend has five at most.
    let linear = stops.iter().take(8).enumerate().fold(
        Linear::new(iced::Degrees(f32::from(angle))),
        |linear, (at, colour)| linear.add_stop(at as f32 / last, *colour),
    );
    Background::Gradient(linear.into())
}

/// The text's end of the scale: white over a dark blend, black over a
/// light one.
fn far(dark: bool) -> Color {
    if dark { Color::WHITE } else { Color::BLACK }
}

fn solid(colour: Color) -> Color {
    Color { a: 1.0, ..colour }
}

/// `colour` moved away from the text, to black or to white, only as far as
/// the text needs.
fn held(colour: Color, dark: bool) -> Color {
    let (near, limit) = if dark {
        (Color::BLACK, DARK_LIMIT)
    } else {
        (Color::WHITE, LIGHT_LIMIT)
    };
    let far = far(dark);
    (0..=20u8)
        .map(|step| mix(near, colour, f32::from(step) / 20.0))
        .find(|colour| contrast(*colour, far) >= limit)
        .unwrap_or(near)
}

/// The blend's colours as painted: as strong as its intensity says over
/// `ground`, held where text reads. Two at least, for a gradient.
fn stops(blend: &Blend, ground: Color) -> Vec<Color> {
    let amount = f32::from(blend.amount.min(100)) / 100.0;
    let mut stops: Vec<Color> = blend
        .colours
        .iter()
        .map(|colour| {
            let colour = backcord_iced_kit::access::soften(crate::themes::color(*colour));
            held(mix(colour, ground, amount), blend.dark)
        })
        .collect();
    while stops.len() < 2 {
        stops.push(stops.first().copied().unwrap_or(ground));
    }
    stops
}

/// The middle of `colours`.
fn mean(colours: &[Color]) -> Color {
    let share = 1.0 / colours.len().max(1) as f32;
    let sum = |channel: fn(&Color) -> f32| colours.iter().map(channel).sum::<f32>() * share;
    Color::from_rgb(sum(|c| c.r), sum(|c| c.g), sum(|c| c.b))
}

/// `theme` made dark or light for a blend that is what it isn't: Discord
/// Light's or Discord Phoenix's grounds and inks, with its own accent.
fn turned(theme: &Theme, dark: bool) -> Theme {
    let other = if dark {
        &palette::DISCORD
    } else {
        &palette::DISCORD_LIGHT
    };
    let mut turned = crate::themes::theme(&theme.id, other);
    turned.accent = theme.accent;
    turned.accent_hover = theme.accent_hover;
    turned.on_accent = theme.on_accent;
    turned.accent_soft = theme.accent_soft;
    // Backdoor's fire too, so what's well stays orange (`style::good`).
    if crate::style::burns(theme) {
        turned.live = theme.live;
    }
    turned
}

/// `theme` in `blend`'s colours, solid, and the colours to paint under it.
fn dress(blend: &Blend, theme: Theme) -> (Theme, Vec<Color>) {
    let dark = blend.dark;
    let mut theme = if theme.dark == dark {
        theme
    } else {
        turned(&theme, dark)
    };
    let far = far(dark);
    let stops = stops(blend, held(solid(theme.chat), dark));
    let mean = mean(&stops);
    // Each ground takes some of the blend and keeps some of its own.
    for (ground, share) in [
        (&mut theme.rail, 0.35),
        (&mut theme.sidebar, 0.4),
        (&mut theme.panel, 0.45),
        (&mut theme.chat, 0.45),
        (&mut theme.stage, 0.3),
        (&mut theme.raised, 0.5),
        (&mut theme.field, 0.4),
        (&mut theme.sunken, 0.35),
        (&mut theme.tooltip, 0.4),
        (&mut theme.button_default, 0.5),
    ] {
        *ground = held(mix(mean, solid(*ground), share), dark);
    }
    let over = |ground: Color, share: f32| mix(far, ground, share);
    theme.hover = over(theme.chat, HOVER);
    theme.active = over(theme.chat, ACTIVE);
    theme.row_hover = over(theme.chat, ROW_HOVER);
    theme.button_default_hover = over(theme.button_default, 0.1);
    theme.line = over(theme.raised, 0.14);
    theme.edge = over(theme.raised, 0.12);
    theme.outline = over(theme.raised, 0.22);
    theme.outline_chat = over(theme.chat, 0.14);
    theme.outline_field = over(theme.field, 0.2);
    theme.reply_spine = over(theme.chat, 0.35);
    // The menus' and the composer's grounds, worked out from those.
    let mut theme = theme.worked_out();
    // The hardest of them all to read on, and of them with a row lit.
    let grounds = grounds(&theme, &stops);
    let hardest = |grounds: &mut dyn Iterator<Item = Color>| {
        grounds
            .min_by(|one, other| contrast(*one, far).total_cmp(&contrast(*other, far)))
            .unwrap_or(mean)
    };
    let bare = hardest(&mut grounds.iter().copied());
    let lit = hardest(&mut grounds.iter().map(|ground| over(*ground, ACTIVE)));
    for ink in [&mut theme.text, &mut theme.secondary] {
        *ink = legible(*ink, lit, far);
    }
    for ink in [
        &mut theme.muted,
        &mut theme.link,
        &mut theme.mention,
        &mut theme.danger_text,
        &mut theme.code_keyword,
        &mut theme.code_string,
        &mut theme.code_comment,
        &mut theme.code_literal,
        &mut theme.code_meta,
        &mut theme.code_added,
        &mut theme.code_removed,
    ] {
        *ink = legible(*ink, bare, far);
    }
    theme.faint = mix(theme.muted, bare, 0.65);
    (theme.worked_out(), stops)
}

/// Every ground text is written on: along the blend, bare and under each
/// tint, and the solid ones.
fn grounds(theme: &Theme, stops: &[Color]) -> Vec<Color> {
    let mut grounds = vec![
        theme.rail,
        theme.sidebar,
        theme.panel,
        theme.chat,
        theme.stage,
        theme.raised,
        theme.field,
        theme.sunken,
        theme.tooltip,
        theme.button_default,
        theme.menu,
        theme.composer,
    ];
    for pair in stops.windows(2) {
        for step in 0..=4u8 {
            let bare = mix(pair[1], pair[0], f32::from(step) / 4.0);
            // The lists lie on the rail's ground.
            let rail = mix(theme.rail, bare, RAIL);
            grounds.extend([
                bare,
                rail,
                mix(theme.sidebar, bare, SIDEBAR),
                mix(theme.sidebar, rail, SIDEBAR),
                mix(theme.panel, bare, PANEL),
                mix(theme.stage, bare, STAGE),
            ]);
        }
    }
    grounds
}

#[cfg(test)]
mod tests {
    use backcord_core::theme::blend::{READY, surprise};

    use super::*;
    use crate::theme::READS;

    /// What of `theme` reads worst on what the blend gives it, by name.
    fn worst(theme: &Theme, stops: &[Color]) -> (f32, &'static str) {
        let far = far(theme.dark);
        let mut worst = (f32::MAX, "");
        for ground in grounds(theme, stops) {
            for (name, ink) in [
                ("text", theme.text),
                ("secondary", theme.secondary),
                ("muted", theme.muted),
                ("link", theme.link),
                ("mention", theme.mention),
                ("danger_text", theme.danger_text),
                ("code_keyword", theme.code_keyword),
                ("code_string", theme.code_string),
                ("code_comment", theme.code_comment),
                ("code_literal", theme.code_literal),
                ("code_meta", theme.code_meta),
                ("code_added", theme.code_added),
                ("code_removed", theme.code_removed),
            ] {
                let ratio = contrast(ink, ground);
                if ratio < worst.0 {
                    worst = (ratio, name);
                }
            }
            for wash in [HOVER, ACTIVE, ROW_HOVER] {
                let lit = mix(far, ground, wash);
                for (name, ink) in [
                    ("text on a lit row", theme.text),
                    ("secondary on a lit row", theme.secondary),
                ] {
                    let ratio = contrast(ink, lit);
                    if ratio < worst.0 {
                        worst = (ratio, name);
                    }
                }
            }
        }
        worst
    }

    /// Text reads at 4.5:1 or more on every blend built in, over every
    /// theme, at any intensity, and on ones made at random.
    #[test]
    fn text_reads_on_every_blend_over_every_theme() {
        let made = (0..40).map(|seed| ("a surprise", surprise(seed, seed % 2 == 0)));
        let blends: Vec<(&str, Blend)> = READY
            .iter()
            .map(|ready| (ready.name, ready.blend()))
            .chain(made)
            .collect();
        for built_in in &palette::BUILT_IN {
            let base = crate::themes::theme(built_in.id, &built_in.theme);
            for (name, blend) in &blends {
                for amount in [0, 40, blend.amount, 100] {
                    let blend = Blend {
                        amount,
                        ..blend.clone()
                    };
                    let (theme, stops) = dress(&blend, base.clone());
                    assert_eq!(theme.dark, blend.dark);
                    let (ratio, ink) = worst(&theme, &stops);
                    assert!(
                        ratio >= READS - 0.01,
                        "{name} at {amount} over {}: {ink} is {ratio:.2}:1",
                        built_in.id
                    );
                }
            }
        }
    }

    /// Menus, dialogs, fields and buttons stay opaque, and the theme keeps
    /// its id and its accent.
    #[test]
    fn a_dressed_theme_is_solid_and_keeps_its_accent() {
        let base = crate::themes::theme("backdoor", &palette::BACKDOOR);
        for ready in &READY {
            let (theme, stops) = dress(&ready.blend(), base.clone());
            assert_eq!((&theme.id, theme.accent), (&base.id, base.accent));
            for ground in [
                theme.menu,
                theme.raised,
                theme.chat,
                theme.panel,
                theme.sidebar,
                theme.field,
                theme.tooltip,
                theme.button_default,
                theme.composer,
            ] {
                assert!(ground.a > 0.999, "{}", ready.name);
            }
            assert!(stops.len() >= 2);
        }
    }

    /// Backdoor has no green under any blend, a light one's turned theme too.
    #[test]
    fn backdoor_keeps_its_orange_under_a_light_blend() {
        let base = crate::themes::theme("backdoor", &palette::BACKDOOR);
        for ready in &READY {
            let (theme, _) = dress(&ready.blend(), base.clone());
            let good = crate::style::good(&theme);
            assert!(good.r > good.g, "{}: {good:?}", ready.name);
        }
    }

    /// No intensity leaves the theme's own ground; a strong one, the
    /// blend's colours apart from each other.
    #[test]
    fn the_intensity_sets_how_much_of_the_blend_shows() {
        let ground = Color::BLACK;
        let mut blend = READY[11].blend();
        blend.amount = 0;
        assert!(stops(&blend, ground).iter().all(|stop| *stop == ground));
        blend.amount = 100;
        let strong = stops(&blend, ground);
        assert_ne!(strong[0], strong[2]);
        blend.colours.truncate(1);
        assert_eq!(stops(&blend, ground).len(), 2, "a gradient of one colour");
    }
}
