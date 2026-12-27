//! What this account's stream may show in place of the whole of what's
//! shared, as the window and the stream's worker tell each other.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// The closest viewers are brought.
pub const MOST_VIEW: f32 = 4.0;

/// What a paused stream shows, and whether it's heard.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Still {
    /// A picture of the person's own; a plain card with a pause sign for
    /// none, or one that can't be read.
    #[serde(default)]
    pub picture: Option<PathBuf>,
    /// The stream's sound goes on.
    #[serde(default)]
    pub heard: bool,
}

/// How long after the last stroke what's drawn over it starts to fade, where
/// it does.
pub const INK_LASTS: std::time::Duration = std::time::Duration::from_secs(5);

/// What's drawn over what's shared, as it changes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ink {
    /// Drawing opens, on nothing.
    Open,
    /// It's over, and all that was drawn goes.
    Close,
    /// What's drawn fades [`INK_LASTS`] after the last stroke, or stays.
    Fades(bool),
    Draw(crate::ink::Edit),
}

/// The part of what's shared that viewers see: its middle, from 0 to 1
/// across and down, and how many times larger than the whole.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct View {
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
}

impl View {
    pub const WHOLE: Self = Self {
        x: 0.5,
        y: 0.5,
        zoom: 1.0,
    };

    /// Kept inside the picture, and no closer than [`MOST_VIEW`].
    pub fn bounded(self) -> Self {
        if !(self.x.is_finite() && self.y.is_finite() && self.zoom.is_finite()) {
            return Self::WHOLE;
        }
        let zoom = self.zoom.clamp(1.0, MOST_VIEW);
        let half = 0.5 / zoom;
        Self {
            x: self.x.clamp(half, 1.0 - half),
            y: self.y.clamp(half, 1.0 - half),
            zoom,
        }
    }

    /// The wheel turned over `at`, from 0 to 1 across and down what's
    /// seen: what's under the pointer stays there.
    pub fn wheeled(self, at: (f32, f32), turns: f32) -> Self {
        let zoom = (self.zoom * 1.15_f32.powf(turns)).clamp(1.0, MOST_VIEW);
        let kept = |middle: f32, at: f32| middle + (at - 0.5) * (1.0 / self.zoom - 1.0 / zoom);
        Self {
            x: kept(self.x, at.0),
            y: kept(self.y, at.1),
            zoom,
        }
        .bounded()
    }

    /// The picture dragged `by` so much of what's seen.
    pub fn dragged(self, by: (f32, f32)) -> Self {
        Self {
            x: self.x - by.0 / self.zoom,
            y: self.y - by.1 / self.zoom,
            zoom: self.zoom,
        }
        .bounded()
    }

    /// On its way to `to`, `turned` of it from 0 to 1.
    pub fn towards(self, to: Self, turned: f32) -> Self {
        let between = |from: f32, to: f32| from + (to - from) * turned;
        Self {
            x: between(self.x, to.x),
            y: between(self.y, to.y),
            zoom: between(self.zoom, to.zoom),
        }
    }

    /// Its left, top, width and height in a picture of `size`, even all
    /// four, as colour comes in 2 by 2 blocks.
    pub fn part(self, size: (u32, u32)) -> (u32, u32, u32, u32) {
        let view = self.bounded();
        let along = |middle: f32, whole: u32| {
            let most = (whole & !1).max(2);
            let length = ((most as f32 / view.zoom) as u32 & !1).clamp(2, most);
            let start = (middle * most as f32 - length as f32 / 2.0).max(0.0) as u32 & !1;
            (start.min(most - length), length)
        };
        let ((left, width), (top, height)) = (along(view.x, size.0), along(view.y, size.1));
        (left, top, width, height)
    }
}
