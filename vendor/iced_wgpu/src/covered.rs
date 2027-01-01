//! BACKCORD port: where what each layer draws shows, as solid boxes drawn
//! after it hide the rest: a wallpaper behind a call over the whole window,
//! the window under Settings' card, a card's ground under its panels'. All of
//! it is prepared as ever, so its pictures, letters and shaders are there the
//! moment they show again, but the graphics card draws it only there. Stock
//! had it fill each of those pixels, then fill it again.
//!
//! It goes by each frame's own boxes, not by what's open: a card on its way
//! in or out, faded or see-through hides nothing, and what's under it is
//! drawn in that same frame.
//!
//! Only what's sure hides anything: a box of a colour that lets nothing
//! through, with no shadow, and of it the pixels it covers whole, within the
//! arcs of its corners. The places are cut on whole pixels and have none in
//! common, so what's drawn in them is what was.

use crate::Layer;
use crate::core::{Rectangle, Size};

/// How many boxes are looked at, the largest: a window's panels are few.
const BOXES: usize = 16;

/// A box smaller than one part in this many of the window hides no layer
/// worth looking for.
const SMALL: u64 = 64;

/// In how many pieces what's left of a layer may be, before it's drawn
/// without looking further.
const PIECES: usize = 64;

/// In how many places a layer is drawn at most, and the pixels each more has
/// to save: every one goes through all that the layer has.
const PLACES: usize = 6;
const PLACE: u64 = 128 * 128;

/// Where a layer is drawn, in the window's pixels.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    /// Solid boxes over it hide all of it.
    pub hidden: bool,
    /// The places it's drawn in, with no pixel in common: together all of
    /// it that may show. None for one hidden, or outside the window.
    pub places: Vec<Rectangle<u32>>,
    /// Its large boxes that others of its own hide in part, in their order.
    pub grounds: Vec<Ground>,
}

/// A box drawn in less of its layer's places than the others.
#[derive(Clone, Debug, PartialEq)]
pub struct Ground {
    /// Its number among the layer's solid quads.
    pub solid: usize,
    /// Where it's drawn; nowhere, maybe.
    pub places: Vec<Rectangle<u32>>,
}

fn area(place: &Rectangle<u32>) -> u64 {
    u64::from(place.width) * u64::from(place.height)
}

/// What both have.
pub(crate) fn common(
    a: &Rectangle<u32>,
    b: &Rectangle<u32>,
) -> Option<Rectangle<u32>> {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    let right = (a.x + a.width).min(b.x + b.width);
    let bottom = (a.y + a.height).min(b.y + b.height);
    (right > x && bottom > y).then(|| Rectangle {
        x,
        y,
        width: right - x,
        height: bottom - y,
    })
}

/// What's left of `place` round the `hole`, which lies in it.
fn round(
    place: Rectangle<u32>,
    hole: Rectangle<u32>,
) -> impl Iterator<Item = Rectangle<u32>> {
    let (right, bottom) = (place.x + place.width, place.y + place.height);
    let (hole_right, hole_bottom) = (hole.x + hole.width, hole.y + hole.height);
    [
        Rectangle {
            height: hole.y - place.y,
            ..place
        },
        Rectangle {
            y: hole_bottom,
            height: bottom - hole_bottom,
            ..place
        },
        Rectangle {
            y: hole.y,
            height: hole.height,
            width: hole.x - place.x,
            ..place
        },
        Rectangle {
            x: hole_right,
            y: hole.y,
            width: right - hole_right,
            height: hole.height,
        },
    ]
    .into_iter()
    .filter(|piece| piece.width > 0 && piece.height > 0)
}

/// Whether `boxes` together have every pixel of `place`.
fn covered(place: Rectangle<u32>, boxes: &[Rectangle<u32>]) -> bool {
    let mut left = vec![place];
    for one in boxes {
        left = left
            .into_iter()
            .flat_map(|piece| {
                let (whole, rest) = match common(&piece, one) {
                    Some(hole) => (None, Some(round(piece, hole))),
                    None => (Some(piece), None),
                };
                whole.into_iter().chain(rest.into_iter().flatten())
            })
            .collect();
        if left.is_empty() {
            return true;
        }
        if left.len() > PIECES {
            return false;
        }
    }
    false
}

fn areas(places: &[Rectangle<u32>]) -> u64 {
    places.iter().map(area).sum()
}

/// What's left of `places` without what `boxes`, the largest first, hide of
/// them: in few places, so one that would leave many is left as if it hid
/// nothing.
fn cut(
    mut places: Vec<Rectangle<u32>>,
    boxes: &[Rectangle<u32>],
) -> Vec<Rectangle<u32>> {
    for one in boxes {
        let mut left = Vec::new();
        for place in &places {
            match common(place, one) {
                Some(hole) => left.extend(round(*place, hole)),
                None => left.push(*place),
            }
        }
        let saved = areas(&places) - areas(&left);
        let more = left.len().saturating_sub(places.len()) as u64;
        if saved > 0
            && (more == 0 || left.len() <= PLACES && saved >= PLACE * more)
        {
            places = left;
        }
    }
    places
}

/// Keeps `seen` among the largest of `boxes`, unless one has all of it.
fn keep(boxes: &mut Vec<Rectangle<u32>>, seen: Rectangle<u32>) {
    if boxes.iter().any(|all| common(all, &seen) == Some(seen)) {
        return;
    }
    boxes.retain(|one| common(one, &seen) != Some(*one));
    let at = boxes.partition_point(|one| area(one) >= area(&seen));
    boxes.insert(at, seen);
    boxes.truncate(BOXES);
}

/// Those of a layer's boxes, by their `extents` in units, that its `solids`
/// after them hide enough of to be drawn in fewer of its `places`.
fn grounds(
    extents: impl Iterator<Item = (usize, Rectangle)>,
    solids: &[(usize, Rectangle<u32>)],
    places: &[Rectangle<u32>],
    least: u64,
    scale: f32,
) -> Vec<Ground> {
    let mut grounds = Vec::new();
    for (solid, extent) in extents {
        let extent = extent * scale;
        // Most are small: no place has more of one than all of it.
        if extent.area() < least as f32 * 0.99 {
            continue;
        }
        // What of it is drawn in those places.
        let pixels = |places: &[Rectangle<u32>]| -> f32 {
            places
                .iter()
                .filter_map(|place| {
                    Rectangle::<f32>::from(*place).intersection(&extent)
                })
                .map(|seen| seen.area())
                .sum()
        };
        let drawn = pixels(places);
        if drawn < least as f32 {
            continue;
        }
        let mut over = Vec::new();
        for (_, after) in solids.iter().filter(|(after, _)| *after > solid) {
            keep(&mut over, *after);
        }
        let left = cut(places.to_vec(), &over);
        if drawn - pixels(&left) >= least as f32 {
            grounds.push(Ground {
                solid,
                places: left,
            });
        }
    }
    grounds
}

/// Where each of `layers`, the lowest first, is drawn in a window of `size`
/// pixels, `scale` of them a unit.
pub fn shown<'a>(
    layers: impl Iterator<Item = &'a Layer>,
    size: Size<u32>,
    scale: f32,
) -> Vec<Shown> {
    let window = Rectangle::with_size(size);
    let least = area(&window).div_ceil(SMALL).max(1);
    let layers: Vec<&Layer> = layers.collect();
    let mut all = vec![Shown::default(); layers.len()];

    let mut boxes: Vec<Rectangle<u32>> = Vec::new();
    for (layer, shown) in layers.iter().zip(&mut all).rev() {
        let Some(at) = Rectangle::<f32>::from(window)
            .intersection(&(layer.bounds * scale))
            .and_then(Rectangle::snap)
        else {
            continue;
        };
        shown.places = vec![at];
        #[cfg(test)]
        if crate::layer::EVERYTHING.get() {
            continue;
        }
        // Meshes are drawn in passes of their own, counted as they are.
        let whole = !layer.triangles.is_empty();
        if !whole && !boxes.is_empty() {
            if covered(at, &boxes) {
                shown.hidden = true;
                shown.places.clear();
                continue;
            }
            shown.places = cut(vec![at], &boxes);
        }
        let quads = layer.quads.borrow();
        let solids: Vec<_> = quads
            .opaque(scale, least)
            .filter_map(|(solid, seen)| Some((solid, common(&seen, &at)?)))
            .filter(|(_, seen)| area(seen) >= least)
            .collect();
        if !whole && !solids.is_empty() {
            shown.grounds =
                grounds(quads.solids(), &solids, &shown.places, least, scale);
        }
        for (_, seen) in solids {
            keep(&mut boxes, seen);
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::border::Radius;
    use crate::core::renderer::Quad;
    use crate::core::{Border, Color, Point, Shadow, Transformation, Vector};
    use crate::graphics::Layer as _;

    const WINDOW: Size<u32> = Size::new(1000, 600);

    fn at(x: f32, y: f32, width: f32, height: f32) -> Rectangle {
        Rectangle::new(Point::new(x, y), Size::new(width, height))
    }

    fn boxed(bounds: Rectangle) -> Quad {
        Quad {
            bounds,
            snap: true,
            ..Quad::default()
        }
    }

    /// A layer over the whole window with these boxes in one colour.
    fn layer(quads: &[Quad], ink: Color) -> Layer {
        let mut layer = Layer::with_bounds(at(0.0, 0.0, 1000.0, 600.0));
        for quad in quads {
            layer.draw_quad(*quad, ink.into(), Transformation::IDENTITY);
        }
        layer
    }

    fn under(over: &[Layer], scale: f32) -> bool {
        let whole = boxed(at(0.0, 0.0, 1000.0, 600.0));
        let wallpaper = layer(&[whole], Color::WHITE);
        let size = Size::new(
            (WINDOW.width as f32 * scale) as u32,
            (WINDOW.height as f32 * scale) as u32,
        );
        let all = std::iter::once(&wallpaper).chain(over);
        let shown = shown(all, size, scale);
        assert!(!shown[shown.len() - 1].hidden, "the topmost shows");
        shown[0].hidden
    }

    #[test]
    fn a_solid_panel_over_all_of_it_hides_the_wallpaper() {
        let whole = at(0.0, 0.0, 1000.0, 600.0);
        assert!(under(&[layer(&[boxed(whole)], Color::BLACK)], 1.0));
        let clear = Color {
            a: 0.99,
            ..Color::BLACK
        };
        assert!(!under(&[layer(&[boxed(whole)], clear)], 1.0));
        let short = at(0.0, 0.0, 1000.0, 599.0);
        assert!(!under(&[layer(&[boxed(short)], Color::BLACK)], 1.0));
        // Its own layer shows less of it.
        let mut cut = layer(&[boxed(whole)], Color::BLACK);
        cut.resize(at(0.0, 0.0, 900.0, 600.0));
        assert!(!under(&[cut], 1.0));
    }

    #[test]
    fn what_a_box_may_let_through_hides_nothing() {
        let whole = boxed(at(0.0, 0.0, 1000.0, 600.0));
        let hides = |quad| under(&[layer(&[quad], Color::BLACK)], 1.0);
        assert!(!hides(Quad {
            border: Border::default().rounded(8.0),
            ..whole
        }));
        assert!(!hides(Quad {
            border: Border::default()
                .width(1.0)
                .color(Color::from_rgba(1.0, 1.0, 1.0, 0.5)),
            ..whole
        }));
        assert!(!hides(Quad {
            shadow: Shadow {
                color: Color::BLACK,
                offset: Vector::new(0.0, 4.0),
                blur_radius: 8.0,
            },
            ..whole
        }));
        assert!(hides(Quad {
            border: Border::default().width(1.0).color(Color::WHITE),
            ..whole
        }));
    }

    /// Side by side, the panels hide it together, at any scale where their
    /// edges meet on a pixel; a line between two shows it.
    #[test]
    fn panels_side_by_side_hide_it_together() {
        let panels = |gap: f32| {
            [
                layer(&[boxed(at(0.0, 0.0, 72.0, 600.0))], Color::BLACK),
                layer(
                    &[
                        boxed(at(72.0, 0.0, 240.0, 600.0)),
                        boxed(at(312.0 + gap, 0.0, 688.0 - gap, 300.0)),
                        boxed(at(312.0 + gap, 300.0, 688.0 - gap, 300.0)),
                    ],
                    Color::BLACK,
                ),
            ]
        };
        for scale in [1.0, 1.25, 1.5, 2.0] {
            assert!(under(&panels(0.0), scale), "{scale}");
            assert!(!under(&panels(1.0), scale), "{scale}");
        }
    }

    /// Edges between two pixels: a box that isn't put on the nearest leaves
    /// that pixel half clear.
    #[test]
    fn half_a_pixel_shows_it() {
        let half = |snap| {
            let halves = [
                Quad {
                    snap,
                    ..boxed(at(0.0, 0.0, 500.5, 600.0))
                },
                Quad {
                    snap,
                    ..boxed(at(500.5, 0.0, 499.5, 600.0))
                },
            ];
            under(&[layer(&halves, Color::BLACK)], 1.0)
        };
        assert!(half(true));
        assert!(!half(false));
    }

    fn pixels(x: u32, y: u32, width: u32, height: u32) -> Rectangle<u32> {
        Rectangle {
            x,
            y,
            width,
            height,
        }
    }

    /// Settings: a card with round corners over the window dimmed, and its
    /// two panels over the card's ground.
    #[test]
    fn a_card_leaves_the_window_only_round_it() {
        let card = |x: f32, width: f32, [left, right]: [f32; 2]| Quad {
            border: Border::default().rounded(Radius {
                top_left: left,
                bottom_left: left,
                top_right: right,
                bottom_right: right,
            }),
            ..boxed(at(x, 100.0, width, 400.0))
        };
        let quads = [
            card(100.0, 800.0, [10.0, 10.0]),
            card(100.0, 300.0, [10.0, 0.0]),
            card(400.0, 500.0, [0.0, 10.0]),
        ];
        let whole = boxed(at(0.0, 0.0, 1000.0, 600.0));
        let layers =
            [layer(&[whole], Color::WHITE), layer(&quads, Color::BLACK)];
        let all = shown(layers.iter(), WINDOW, 1.0);

        // A third of the radius in from the edges, past the corners' arcs.
        assert_eq!(
            all[0].places,
            [
                pixels(0, 0, 1000, 103),
                pixels(0, 497, 1000, 103),
                pixels(0, 103, 103, 394),
                pixels(897, 103, 103, 394),
            ]
        );
        assert_eq!(all[1].places, [pixels(0, 0, 1000, 600)]);
        let [ground] = all[1].grounds.as_slice() else {
            panic!("the card's ground alone: {:?}", all[1].grounds);
        };
        assert_eq!(ground.solid, 0);
        assert_eq!(ground.places, all[0].places, "but what shows round them");

        // As it comes in or goes it's faded: all of the window is there.
        let faded = Color {
            a: 0.99,
            ..Color::BLACK
        };
        let layers = [layer(&[whole], Color::WHITE), layer(&quads, faded)];
        let all = shown(layers.iter(), WINDOW, 1.0);
        assert_eq!(all[0].places, [pixels(0, 0, 1000, 600)]);
        assert!(all[1].grounds.is_empty());
    }

    /// The places have none in common, and with the boxes all of the layer.
    #[test]
    fn the_places_are_apart_and_few() {
        let mut next = 7_u64;
        let mut up_to = |most: u32| {
            next = next.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (next >> 33) as u32 % most
        };
        for _ in 0..60 {
            let mut boxes = Vec::new();
            for _ in 0..up_to(12) {
                let (x, y) = (up_to(180), up_to(180));
                let (width, height) = (1 + up_to(200 - x), 1 + up_to(200 - y));
                // Large enough for what's cut to be worth it.
                keep(&mut boxes, pixels(x * 9, y * 9, width * 9, height * 9));
            }
            let all = pixels(0, 0, 1800, 1800);
            let places = cut(vec![all], &boxes);
            assert!(places.len() <= PLACES, "{places:?}");
            for x in (0..1800).step_by(9) {
                for y in (0..1800).step_by(9) {
                    let at = pixels(x, y, 1, 1);
                    let has =
                        |one: &&Rectangle<u32>| common(one, &at).is_some();
                    let drawn = places.iter().filter(has).count();
                    let hidden = boxes.iter().any(|one| has(&one));
                    assert!(drawn == 1 || drawn == 0 && hidden, "{x}, {y}");
                }
            }
        }
    }

    /// Many small panels over a page don't keep its card from being seen.
    #[test]
    fn the_largest_boxes_are_the_ones_looked_at() {
        let mut quads = vec![boxed(at(0.0, 0.0, 1000.0, 600.0))];
        quads.extend((0..40).map(|card| {
            let (row, column) = (card / 5, card % 5);
            boxed(at(200.0 * column as f32, 75.0 * row as f32, 150.0, 70.0))
        }));
        let (page, cards) = quads.split_at(1);
        let over = [layer(page, Color::BLACK), layer(cards, Color::WHITE)];
        assert!(under(&over, 1.0));
    }

    /// A window with nothing solid in it has every layer drawn, and one
    /// outside of it isn't looked at.
    #[test]
    fn small_boxes_and_what_is_outside_change_nothing() {
        let small: Vec<Quad> = (0..40)
            .map(|row| boxed(at(0.0, 15.0 * row as f32, 90.0, 15.0)))
            .collect();
        assert!(!under(&[layer(&small, Color::BLACK)], 1.0));
        let mut away = layer(&[boxed(at(2e3, 0.0, 1e3, 6e2))], Color::BLACK);
        away.resize(at(2000.0, 0.0, 1000.0, 600.0));
        assert!(!under(&[away], 1.0));
    }
}
