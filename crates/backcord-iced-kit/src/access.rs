//! What Settings' Accessibility changes in how things are drawn: links
//! always underlined, marks on the switches, colours less saturated, and
//! greens in a colour that's told from red without seeing either.
//! One for each thread, as the window updates and draws on one, so each
//! window test has its own.

use std::cell::Cell;

use iced::Color;

thread_local! {
    static UNDERLINE_LINKS: Cell<bool> = const { Cell::new(false) };
    static SWITCH_MARKS: Cell<bool> = const { Cell::new(false) };
    static COLOUR_SAFE: Cell<bool> = const { Cell::new(false) };
    /// Percent of the colours' own saturation.
    static SATURATION: Cell<u8> = const { Cell::new(100) };
}

/// Links in messages underlined always, not only under the pointer.
pub fn set_underline_links(on: bool) {
    UNDERLINE_LINKS.set(on);
}

pub fn underline_links() -> bool {
    UNDERLINE_LINKS.get()
}

/// A line on each switch that's on and a ring on each that's off, so they
/// tell apart without their colour.
pub fn set_switch_marks(on: bool) {
    SWITCH_MARKS.set(on);
}

pub fn switch_marks() -> bool {
    SWITCH_MARKS.get()
}

/// Colour-blind mode: what's green or red to tell two things apart takes
/// colours that differ to every eye.
pub fn set_colour_safe(on: bool) {
    COLOUR_SAFE.set(on);
}

pub fn colour_safe() -> bool {
    COLOUR_SAFE.get()
}

/// How saturated the theme's and the roles' colours are, 0 to 100.
pub fn set_saturation(percent: u8) {
    SATURATION.set(percent.min(100));
}

pub fn saturation() -> u8 {
    SATURATION.get()
}

/// `color` as saturated as chosen: at 0 the grey that's as light.
pub fn soften(color: Color) -> Color {
    let kept = f32::from(saturation()) / 100.0;
    if kept >= 1.0 {
        return color;
    }
    let grey = 0.2126 * color.r + 0.7152 * color.g + 0.0722 * color.b;
    let towards = |channel: f32| grey + (channel - grey) * kept;
    Color {
        r: towards(color.r),
        g: towards(color.g),
        b: towards(color.b),
        a: color.a,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saturation_goes_down_to_grey_and_keeps_the_alpha() {
        let red = Color::from_rgba(1.0, 0.0, 0.0, 0.5);
        set_saturation(100);
        assert_eq!(soften(red), red);
        set_saturation(0);
        let grey = soften(red);
        assert!((grey.r - grey.g).abs() < 0.001 && (grey.g - grey.b).abs() < 0.001);
        assert!((grey.a - 0.5).abs() < f32::EPSILON);
        set_saturation(100);
    }
}
