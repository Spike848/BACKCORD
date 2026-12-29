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

/// The most areas of what's shared hidden at once.
pub const MOST_AREAS: usize = 8;

/// An area of what's shared that nobody watching can read, from 0 to 1
/// across and down all of it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Area {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Area {
    pub const WHOLE: Self = Self {
        left: 0.0,
        top: 0.0,
        right: 1.0,
        bottom: 1.0,
    };

    /// Inside the picture, its sides in order; all of it where they're no
    /// numbers, as too much hidden harms nobody.
    pub fn bounded(self) -> Self {
        let sides = [self.left, self.top, self.right, self.bottom];
        if !sides.iter().all(|side| side.is_finite()) {
            return Self::WHOLE;
        }
        let [left, top, right, bottom] = sides.map(|side| side.clamp(0.0, 1.0));
        Self {
            left: left.min(right),
            top: top.min(bottom),
            right: left.max(right),
            bottom: top.max(bottom),
        }
    }

    /// Its left, top, right and bottom in a picture of `size` that shows
    /// `view` of what's shared, none outside it: a little wider, as the part
    /// shown is cut at whole pixels, and even, as colour comes in 2 by 2
    /// blocks.
    pub fn place(self, view: View, size: (u32, u32)) -> Option<[u32; 4]> {
        let (area, view) = (self.bounded(), view.bounded());
        let spare = 2.0 + 4.0 * view.zoom;
        let along = |from: f32, to: f32, middle: f32, length: u32| {
            let whole = length as f32;
            let at = |side: f32| ((side - middle) * view.zoom + 0.5) * whole;
            let start = (at(from) - spare).clamp(0.0, whole) as u32 & !1;
            let end = ((at(to) + spare).clamp(0.0, whole).ceil() as u32).next_multiple_of(2);
            (start, end.min(length))
        };
        let (left, right) = along(area.left, area.right, view.x, size.0);
        let (top, bottom) = along(area.top, area.bottom, view.y, size.1);
        (left < right && top < bottom).then_some([left, top, right, bottom])
    }
}

/// The corner of the outgoing picture this account's camera shows in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    #[default]
    BottomRight,
}

impl Corner {
    pub const ALL: [Self; 4] = [
        Self::TopLeft,
        Self::TopRight,
        Self::BottomLeft,
        Self::BottomRight,
    ];
}

/// This account's camera over its stream: where, and how tall, in percent of
/// the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inset {
    pub corner: Corner,
    pub percent: u8,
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

#[cfg(test)]
mod tests {
    use super::*;

    const BOX: Area = Area {
        left: 0.25,
        top: 0.5,
        right: 0.5,
        bottom: 0.75,
    };

    #[test]
    fn an_area_covers_all_of_what_it_was_drawn_round() {
        let [left, top, right, bottom] = BOX.place(View::WHOLE, (1920, 1080)).unwrap();
        assert!(left <= 480 && right >= 960 && top <= 540 && bottom >= 810);
        assert!(480 - left < 12 && bottom - 810 < 12, "and little more");
        // Drawn from its last corner to its first, it's the same.
        let turned = Area {
            left: BOX.right,
            top: BOX.bottom,
            right: BOX.left,
            bottom: BOX.top,
        };
        assert_eq!(turned.bounded(), BOX);
        // Brought nearer, it covers the same of the source.
        let near = View {
            x: 0.25,
            y: 0.5,
            zoom: 2.0,
        };
        let [left, top, ..] = BOX.place(near, (1920, 1080)).unwrap();
        assert!(left <= 960 && 960 - left < 16 && top <= 540);
        let away = View { x: 0.75, ..near };
        let far = Area { right: 0.3, ..BOX };
        assert_eq!(far.place(away, (1920, 1080)), None, "not in that part");
    }

    #[test]
    fn an_area_that_makes_no_sense_hides_everything() {
        let broken = Area {
            left: f32::NAN,
            ..BOX
        };
        assert_eq!(
            broken.place(View::WHOLE, (641, 361)),
            Some([0, 0, 641, 361])
        );
    }
}
