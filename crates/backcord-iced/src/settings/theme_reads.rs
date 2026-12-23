//! Whether a theme's texts read on the grounds they're written on, as the
//! theme editor says beside each: the least contrast it has, and with which
//! ground, by WCAG's measure (4.5:1 or more for small text), and the
//! nearest colour that reads on all of them.

use backcord_core::theme::{Colour, Theme};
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
    GROUNDS
        .iter()
        .chain(rows)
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
    let to = if theme.dark {
        Color::WHITE
    } else {
        Color::BLACK
    };
    let grounds = grounds(theme, name);
    if grounds.is_empty() {
        return None;
    }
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
    let found = (0..=STEPS).map(step).find(|colour| {
        grounds
            .iter()
            .all(|(_, ground)| reads(contrast(color(*colour), *ground)))
    });
    Some(found.unwrap_or_else(|| step(STEPS)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use backcord_core::theme::DISCORD;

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
