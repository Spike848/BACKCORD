//! Whether a theme's texts read on the grounds they're written on, as the
//! theme editor says beside each: the least contrast it has, and with which
//! ground, by WCAG's measure (4.5:1 or more for small text), and the
//! nearest colour that reads on all of them.

use backcord_core::theme::{Colour, DISCORD, DISCORD_LIGHT, Theme};
use iced::Color;

use crate::{
    theme::{READS, contrast, rgb},
    themes::color,
};

/// The colours texts are written in.
const INKS: [&str; 13] = [
    "text",
    "secondary",
    "muted",
    "link",
    "mention",
    "danger_text",
    "code_keyword",
    "code_string",
    "code_comment",
    "code_literal",
    "code_meta",
    "code_added",
    "code_removed",
];

/// The grounds any of them is written on, and the lit rows, where names and
/// messages are.
static GROUNDS: [&str; 9] = [
    "rail", "sidebar", "panel", "chat", "stage", "raised", "field", "sunken", "tooltip",
];
static ROWS: [&str; 3] = ["hover", "active", "row_hover"];

/// The grounds the theme editor and its buttons are on, and the least a
/// text needs there to be made out at all.
const USED: [&str; 10] = [
    "rail",
    "sidebar",
    "panel",
    "chat",
    "stage",
    "raised",
    "field",
    "sunken",
    "button_default",
    "button_default_hover",
];
const SEEN: f32 = 3.0;

/// How many steps the way to white or black is taken in.
const STEPS: u8 = 50;

fn index(name: &str) -> Option<usize> {
    Theme::NAMES.iter().position(|known| *known == name)
}

/// The grounds the ink `name` is written on in `theme`, by their names;
/// none for a colour that's no text's. One see-through, over the desktop or
/// a picture, isn't measured.
fn grounds(theme: &Theme, name: &str) -> Vec<(&'static str, Color)> {
    if !INKS.contains(&name) {
        return Vec::new();
    }
    let rows = if matches!(name, "text" | "secondary") {
        &ROWS[..]
    } else {
        &[]
    };
    opaque(theme, GROUNDS.iter().chain(rows))
}

/// Those of the grounds `names` that are opaque in `theme`.
fn opaque<'a>(
    theme: &Theme,
    names: impl Iterator<Item = &'a &'static str>,
) -> Vec<(&'static str, Color)> {
    names
        .filter_map(|ground| Some((*ground, theme.colour(index(ground)?)?)))
        .filter(|(_, colour)| colour.alpha() == 0xff)
        .map(|(ground, colour)| (ground, color(colour)))
        .collect()
}

/// The ground the ink `name` reads worst on in `theme`, and its contrast
/// with it; none for a colour that's no text's.
pub fn worst(theme: &Theme, name: &str) -> Option<(&'static str, f32)> {
    let ink = color(theme.colour(index(name)?)?);
    grounds(theme, name)
        .into_iter()
        .map(|(ground, colour)| (ground, contrast(ink, colour)))
        .min_by(|one, other| one.1.total_cmp(&other.1))
}

/// Whether a contrast is enough to read small text.
pub fn reads(ratio: f32) -> bool {
    ratio >= READS
}

/// The ink `name` moved towards white on a dark theme, or black on a light
/// one, only as far as it needs to read on every ground it's written on:
/// all the way there where none does.
pub fn readable(theme: &Theme, name: &str) -> Option<Colour> {
    let ink = color(theme.colour(index(name)?)?);
    let grounds = grounds(theme, name);
    if grounds.is_empty() {
        return None;
    }
    let to = far(theme);
    Some(moved(ink, to, &grounds, READS).unwrap_or_else(|| Colour::rgb(rgb(to))))
}

/// Where a theme's texts are moved towards: away from its grounds.
fn far(theme: &Theme) -> Color {
    if theme.dark {
        Color::WHITE
    } else {
        Color::BLACK
    }
}

/// `ink` moved towards `to` only as far as it takes to have the contrast
/// `least` with each of `grounds`; none where all the way there isn't enough.
fn moved(ink: Color, to: Color, grounds: &[(&str, Color)], least: f32) -> Option<Colour> {
    let step = |step: u8| {
        let t = f32::from(step) / f32::from(STEPS);
        let part = |from: f32, to: f32| from + (to - from) * t;
        // As it's kept, in whole parts of 255.
        Colour::rgb(rgb(Color::from_rgb(
            part(ink.r, to.r),
            part(ink.g, to.g),
            part(ink.b, to.b),
        )))
    };
    (0..=STEPS).map(step).find(|colour| {
        grounds
            .iter()
            .all(|(_, ground)| contrast(color(*colour), *ground) >= least)
    })
}

fn set(theme: &mut Theme, name: &str, colour: Colour) {
    if let Some(slot) = index(name).and_then(|index| theme.colour_mut(index)) {
        *slot = colour;
    }
}

/// Moves every text of `theme` but those named in `kept` as far as it needs
/// to read on its grounds: the muted ones and the links on the lit rows too,
/// and the faintest as well as Discord's own does.
pub fn make_readable(theme: &mut Theme, kept: &[&str]) {
    let to = far(theme);
    for name in INKS.into_iter().filter(|name| !kept.contains(name)) {
        let mut grounds = grounds(theme, name);
        if matches!(name, "muted" | "link") {
            grounds.extend(opaque(theme, ROWS.iter()));
        }
        let Some(ink) = index(name).and_then(|index| theme.colour(index)) else {
            continue;
        };
        if !grounds.is_empty() {
            let colour = moved(color(ink), to, &grounds, READS);
            set(theme, name, colour.unwrap_or_else(|| Colour::rgb(rgb(to))));
        }
    }
    if kept.contains(&"faint") {
        return;
    }
    let least = faintest(if theme.dark { &DISCORD } else { &DISCORD_LIGHT });
    let grounds = opaque(theme, GROUNDS.iter());
    if !grounds.is_empty() {
        let colour = moved(color(theme.faint), to, &grounds, least);
        theme.faint = colour.unwrap_or_else(|| Colour::rgb(rgb(to)));
    }
}

/// The least contrast the faint texts of `theme` have with its grounds.
fn faintest(theme: &Theme) -> f32 {
    opaque(theme, GROUNDS.iter())
        .into_iter()
        .map(|(_, ground)| contrast(color(theme.faint), ground))
        .fold(READS, f32::min)
}

/// `top` as it looks over `under`, which is opaque.
fn over(top: Color, under: Color) -> Color {
    let part = |top_part: f32, under: f32| under + (top_part - under) * top.a;
    Color::from_rgb(
        part(top.r, under.r),
        part(top.g, under.g),
        part(top.b, under.b),
    )
}

/// Makes a theme someone else made usable, if its text can't be made out
/// where the theme editor is, so whoever tries it finds Cancel: those grounds
/// opaque, and the texts moved till they read on them. Any other theme stays
/// as it is.
pub fn make_usable(theme: &mut Theme) {
    // What a see-through ground may have under it: the worst for its texts.
    let behind = if theme.dark {
        Color::BLACK
    } else {
        Color::WHITE
    };
    let chat = over(color(theme.chat), behind);
    let mut grounds: Vec<(&'static str, Color)> = USED
        .iter()
        .filter_map(|name| {
            let ground = color(theme.colour(index(name)?)?);
            let under = if name.starts_with("button") {
                chat
            } else {
                behind
            };
            Some((*name, over(ground, under)))
        })
        .collect();
    let text = color(theme.text);
    if grounds
        .iter()
        .all(|(_, ground)| contrast(over(text, *ground), *ground) >= SEEN)
    {
        return;
    }
    // White or black, one of them always reads on the chat; a ground it
    // doesn't on becomes the chat's.
    let light = contrast(Color::WHITE, chat) >= contrast(Color::BLACK, chat);
    let to = if light { Color::WHITE } else { Color::BLACK };
    for (name, ground) in &mut grounds {
        if !reads(contrast(to, *ground)) {
            *ground = chat;
        }
        set(theme, name, Colour::rgb(rgb(*ground)));
    }
    theme.dark = light;
    theme.text = moved(Color { a: 1.0, ..text }, to, &grounds, READS)
        .unwrap_or_else(|| Colour::rgb(rgb(to)));
    make_readable(theme, &["text"]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use backcord_core::theme::BUILT_IN;

    fn least(theme: &Theme, ink: Colour, names: &[&'static str]) -> f32 {
        names
            .iter()
            .filter_map(|name| theme.colour(index(name)?))
            .map(|ground| contrast(color(ink), color(ground)))
            .fold(21.0, f32::min)
    }

    #[test]
    fn a_theme_made_to_hide_its_buttons_shows_them_and_others_stay() {
        for built in &BUILT_IN {
            let mut theme = built.theme;
            make_usable(&mut theme);
            assert_eq!(theme, built.theme, "{}", built.id);
        }
        let all = |colour: Colour, dark: bool| {
            let mut theme = DISCORD;
            theme.dark = dark;
            for index in 0..Theme::NAMES.len() {
                *theme.colour_mut(index).expect("a colour") = colour;
            }
            theme
        };
        let mut button = DISCORD;
        button.button_default = button.text;
        let mut clear = all(Colour::rgba(0xffff_ff00), true);
        clear.text = Colour::rgb(0);
        let mut unseen = DISCORD;
        unseen.text = Colour::rgba(0xffff_ff00);
        for mut theme in [
            all(Colour::rgb(0), true),
            all(Colour::rgb(0), false),
            all(Colour::rgb(0xff_ff_ff), true),
            all(Colour::rgb(0x77_77_77), true),
            button,
            clear,
            unseen,
        ] {
            make_usable(&mut theme);
            assert_eq!(theme.text.alpha(), 0xff);
            assert!(reads(least(&theme, theme.text, &USED)), "{theme:?}");
            let opaque = |name: &&str| {
                let ground = index(name).and_then(|index| theme.colour(index));
                ground.is_some_and(|ground| ground.alpha() == 0xff)
            };
            assert!(USED.iter().all(opaque));
        }
    }

    /// What was chosen by hand stays; the rest reads on the lit rows too,
    /// and the faint texts as well as Discord's.
    #[test]
    fn a_made_themes_texts_read_on_the_rows_and_the_kept_ones_stay() {
        for base in [DISCORD, DISCORD_LIGHT] {
            let mut theme = base;
            theme.muted = theme.active;
            theme.link = theme.active;
            theme.faint = theme.chat;
            theme.secondary = theme.chat;
            make_readable(&mut theme, &["secondary"]);
            assert_eq!(theme.secondary, base.chat, "kept");
            for ink in [theme.muted, theme.link] {
                assert!(reads(least(&theme, ink, &ROWS)));
                assert!(reads(least(&theme, ink, &GROUNDS)));
            }
            assert!(least(&theme, theme.faint, &GROUNDS) >= faintest(&base));
        }
    }

    #[test]
    fn only_texts_are_measured() {
        assert!(worst(&DISCORD, "chat").is_none());
        assert!(readable(&DISCORD, "accent").is_none());
        let (_, ratio) = worst(&DISCORD, "text").expect("a text");
        assert!(reads(ratio), "{ratio}");
    }

    #[test]
    fn a_text_too_near_its_ground_is_moved_till_it_reads_everywhere() {
        let mut theme = DISCORD;
        theme.secondary = theme.active;
        let (ground, ratio) = worst(&theme, "secondary").expect("a text");
        assert_eq!((ground, reads(ratio)), ("active", false));
        theme.secondary = readable(&theme, "secondary").expect("a text");
        let (_, ratio) = worst(&theme, "secondary").expect("a text");
        assert!(reads(ratio), "{ratio}");
        assert_eq!(
            readable(&theme, "secondary"),
            Some(theme.secondary),
            "it stays once it reads"
        );
    }
}
