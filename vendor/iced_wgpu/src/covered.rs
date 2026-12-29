//! BACKCORD port: the layers nothing of which shows, as solid boxes drawn
//! after them hide all of them: a wallpaper behind a call over the whole
//! window. They're prepared as ever, so their pictures, letters and shaders
//! are there the moment they show again, but the graphics card doesn't draw
//! them. Stock had it fill each of their pixels, then fill it again.
//!
//! Only what's sure hides anything: a box of a colour that lets nothing
//! through, with square corners and no shadow, and of it the pixels it
//! covers whole.

use crate::Layer;
use crate::core::{Rectangle, Size};

/// How many boxes are looked at, the topmost first: a window's panels are
/// few.
const BOXES: usize = 16;

/// A box smaller than one part in this many of the window hides no layer
/// worth looking for.
const SMALL: u64 = 64;

/// In how many pieces what's left of a layer may be, before it's drawn
/// without looking further.
const PIECES: usize = 64;

fn area(place: &Rectangle<u32>) -> u64 {
    u64::from(place.width) * u64::from(place.height)
}

/// What both have.
fn common(a: &Rectangle<u32>, b: &Rectangle<u32>) -> Option<Rectangle<u32>> {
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

/// Which of `layers`, the lowest first, show nothing in a window of `size`
/// pixels, `scale` of them a unit.
pub(crate) fn hidden<'a>(
    layers: impl Iterator<Item = &'a Layer>,
    size: Size<u32>,
    scale: f32,
) -> Vec<bool> {
    let window = Rectangle::with_size(size);
    let layers: Vec<&Layer> = layers.collect();
    let mut hidden = vec![false; layers.len()];
    #[cfg(test)]
    if crate::layer::EVERYTHING.get() {
        return hidden;
    }

    let mut boxes: Vec<Rectangle<u32>> = Vec::new();
    for (layer, hidden) in layers.iter().zip(&mut hidden).rev() {
        let Some(shown) = Rectangle::<f32>::from(window)
            .intersection(&(layer.bounds * scale))
            .and_then(Rectangle::snap)
        else {
            continue;
        };
        // Meshes are drawn in passes of their own, counted as they are.
        if !boxes.is_empty()
            && layer.triangles.is_empty()
            && covered(shown, &boxes)
        {
            *hidden = true;
            continue;
        }
        for solid in layer.quads.borrow().opaque(scale) {
            if boxes.len() == BOXES {
                break;
            }
            let Some(seen) = common(&solid, &shown) else {
                continue;
            };
            if area(&seen) * SMALL >= area(&window)
                && !boxes.iter().any(|all| common(all, &seen) == Some(seen))
            {
                boxes.push(seen);
            }
        }
    }
    hidden
}

#[cfg(test)]
mod tests {
    use super::*;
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
        let hidden = hidden(all, size, scale);
        assert_eq!(hidden.last(), Some(&false), "the topmost shows");
        hidden[0]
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
