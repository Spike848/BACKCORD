//! BACKCORD port: what this thread's windows had the graphics card draw,
//! counted while the application asks: how many layers, boxes, pictures and
//! texts, how many pixels they fill and what was uploaded for them. Nobody
//! asking costs a look at one flag a frame.

use crate::Layer;
use crate::covered::Shown;
use crate::core::Rectangle;
use crate::graphics::Viewport;

use std::cell::Cell;

/// What the frames since it was last asked for came to.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tally {
    pub frames: u32,
    /// The layers drawn, and those left out as solid boxes hide them.
    pub layers: u32,
    pub hidden: u32,
    pub quads: u32,
    pub pictures: u32,
    pub texts: u32,
    /// Boxes a shader of the application's own draws.
    pub shaders: u32,
    /// The pixels all of them fill in frames drawn whole, but where solid
    /// boxes hide them, those filled more than once as many times, and the
    /// pixels of those frames' windows.
    pub filled: f64,
    pub window: f64,
    /// The bytes that went to the card: pictures, and what changed of the
    /// places of boxes, letters and pictures; the letters' own shapes aren't
    /// counted.
    pub uploaded: u64,
}

thread_local! {
    static WANTED: Cell<bool> = const { Cell::new(false) };
    static TALLY: Cell<Option<Tally>> = const { Cell::new(None) };
}

/// Has the frames from now on counted, or no more.
pub fn want(wanted: bool) {
    if !wanted {
        TALLY.set(None);
    }
    WANTED.set(wanted);
}

/// Whether they are.
pub(crate) fn wanted() -> bool {
    WANTED.get()
}

/// What was counted since this was last asked; none where nothing was drawn
/// or nobody wanted it.
pub fn take() -> Option<Tally> {
    TALLY.take()
}

fn count(add: impl FnOnce(&mut Tally)) {
    if WANTED.get() {
        let mut tally = TALLY.get().unwrap_or_default();
        add(&mut tally);
        TALLY.set(Some(tally));
    }
}

/// So many bytes go to the card.
pub(crate) fn uploads(bytes: u64) {
    count(|tally| tally.uploaded += bytes);
}

/// A frame was presented, of these `layers`.
pub(crate) fn presented<'a>(
    layers: impl Iterator<Item = &'a Layer>,
    shown: &[Shown],
    viewport: &Viewport,
) {
    count(|tally| {
        let window = Rectangle::with_size(viewport.logical_size());
        let scale = f64::from(viewport.scale_factor());
        tally.frames += 1;
        tally.window += f64::from(window.area()) * scale * scale;
        // The pixels something at `at`, in units, fills in those places.
        let pixels = |at: Rectangle, places: &[Rectangle<u32>]| -> f64 {
            let at = at * viewport.scale_factor();
            places
                .iter()
                .filter_map(|place| {
                    Rectangle::<f32>::from(*place).intersection(&at)
                })
                .map(|seen| f64::from(seen.area()))
                .sum()
        };
        for (layer, shown) in layers.zip(shown) {
            if layer.bounds.intersection(&window).is_none() {
                continue;
            }
            if shown.hidden {
                tally.hidden += 1;
                continue;
            }
            for (solid, at) in layer.quads.borrow().solids() {
                let ground =
                    shown.grounds.iter().find(|ground| ground.solid == solid);
                if let Some(ground) = ground {
                    tally.filled += pixels(at, &ground.places);
                    tally.filled -= pixels(at, &shown.places);
                }
            }
            let mut fills = |at: Rectangle| {
                let filled = pixels(at, &shown.places);
                tally.filled += filled;
                u32::from(filled > 0.0)
            };
            let [quads, pictures, texts, shaders] =
                layer.places().map(|places| {
                    places.into_iter().map(&mut fills).sum::<u32>()
                });
            tally.quads += quads;
            tally.pictures += pictures;
            tally.texts += texts;
            tally.shaders += shaders;
            tally.layers += u32::from(quads + pictures + texts + shaders > 0);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::renderer::Quad;
    use crate::core::{Color, Point, Size, Transformation};
    use crate::graphics::Layer as _;

    #[test]
    fn a_frame_is_counted_only_while_it_is_wanted() {
        let mut layer = Layer::with_bounds(Rectangle::new(
            Point::ORIGIN,
            Size::new(100.0, 50.0),
        ));
        for wide in [100.0, 300.0] {
            let quad = Quad {
                bounds: Rectangle::with_size(Size::new(wide, 10.0)),
                ..Quad::default()
            };
            let ink = Color::WHITE.into();
            layer.draw_quad(quad, ink, Transformation::IDENTITY);
        }
        let viewport = Viewport::with_physical_size(Size::new(400, 200), 2.0);
        let frame = |hidden: bool| {
            let mut places = Vec::new();
            if !hidden {
                places.push(Rectangle::with_size(Size::new(200, 100)));
            }
            let shown = Shown {
                hidden,
                places,
                grounds: Vec::new(),
            };
            presented([&layer].into_iter(), &[shown], &viewport);
        };

        frame(false);
        uploads(9);
        assert_eq!(take(), None);

        want(true);
        frame(false);
        uploads(9);
        frame(true);
        let tally = take().expect("counted");
        assert_eq!((tally.frames, tally.layers, tally.hidden), (2, 1, 1));
        assert_eq!((tally.quads, tally.uploaded), (2, 9));
        // Each is cut at the layer's edge; a unit is four pixels.
        assert_eq!(tally.filled, 2.0 * 1000.0 * 4.0);
        assert_eq!(tally.window, 2.0 * 400.0 * 200.0);
        assert_eq!(take(), None);

        want(false);
        frame(false);
        assert_eq!(take(), None);
    }

    /// What solid boxes hide isn't filled.
    #[test]
    fn only_the_places_it_shows_in_are_filled() {
        let mut layer = Layer::with_bounds(Rectangle::with_size(Size::new(
            100.0, 100.0,
        )));
        for _ in 0..2 {
            let quad = Quad {
                bounds: Rectangle::with_size(Size::new(100.0, 100.0)),
                ..Quad::default()
            };
            let ink = Color::WHITE.into();
            layer.draw_quad(quad, ink, Transformation::IDENTITY);
        }
        let viewport = Viewport::with_physical_size(Size::new(100, 100), 1.0);
        let layers = [layer];
        let shown = crate::covered::shown(
            layers.iter(),
            viewport.physical_size(),
            viewport.scale_factor(),
        );
        want(true);
        presented(layers.iter(), &shown, &viewport);
        let tally = take().expect("counted");
        want(false);
        assert_eq!((tally.quads, tally.filled), (2, 10_000.0));
    }
}
