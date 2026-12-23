//! BACKCORD port: a group fade. What's drawn while it's set below 1 (a
//! card coming in with all that's on it) takes that much of its own
//! alpha: quads with their borders and shadows, words and pictures, in one
//! place for the whole window. Each is faded by itself, so where two lie
//! over each other the lower one shows through a little; a fade is a few
//! frames long. Words whose spans have colours of their own keep them on
//! the GPU, which only takes a text's default colour. Meshes and cached
//! groups are drawn as they are.

use std::cell::Cell;

use crate::core::{self, Background, Color};

thread_local! {
    /// How much of its alpha what's drawn now keeps. One for each thread,
    /// as a window draws on one.
    static FADE: Cell<f32> = const { Cell::new(1.0) };
}

/// Draws what follows at `alpha` of its own, 1 for as it is.
pub fn set_fade(alpha: f32) {
    FADE.set(alpha.clamp(0.0, 1.0));
}

/// How much of its alpha what's drawn now keeps.
pub(crate) fn fade() -> f32 {
    FADE.get()
}

pub(crate) fn color(color: Color) -> Color {
    Color {
        a: color.a * fade(),
        ..color
    }
}

pub(crate) fn background(background: Background) -> Background {
    if fade() >= 1.0 {
        return background;
    }
    match background {
        Background::Color(own) => Background::Color(color(own)),
        Background::Gradient(core::Gradient::Linear(mut linear)) => {
            for stop in linear.stops.iter_mut().flatten() {
                stop.color = color(stop.color);
            }
            Background::Gradient(core::Gradient::Linear(linear))
        }
    }
}
