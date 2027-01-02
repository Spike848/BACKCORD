//! BACKCORD port (patches 20 and 40): what of a region needn't be drawn, as
//! something opaque drawn after it hides it.
//!
//! What's under the last opaque quad that covers a region isn't drawn: the
//! layers before its own, the quads before it in it, and the clear. A video
//! under Settings' card was drawn, and the call round it, for every frame the
//! card hid. An opaque picture hides what's under it likewise, and the region
//! is cut round it: a moving GIF had the wallpaper, its glows and the panels
//! over them drawn again under each of its frames.

use crate::Layer;
use crate::core::{self, Background, Rectangle};
use crate::graphics::Image;

/// Where the drawing of a part starts, in its first layer: what's before is
/// hidden.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum First {
    /// At the window's own colour, under every layer.
    Ground,
    /// At this quad.
    Quad(usize),
    /// At this picture, past the layer's quads and meshes.
    Image(usize),
}

/// A part of a region, in whole pixels of the frame, and where its drawing
/// starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    pub region: Rectangle,
    pub first_layer: usize,
    pub first: First,
}

/// What looking through the layers for one more part costs, as the pixels
/// that take as long to draw; as `window::compositor::walk` has it.
fn walk(layers: &[Layer]) -> f32 {
    let items: usize = layers.iter().map(Layer::items).sum();
    (items as f32 * 4.0).clamp(2_000.0, 20_000.0)
}

#[cfg(test)]
thread_local! {
    /// Nothing counts as hidden, for the tests to compare with.
    static EVERYTHING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// `region`, whole pixels, in parts with no pixel in common: each drawn from
/// the last thing that hides all that's under it there. `opaque` tells whether
/// a picture is opaque all over.
pub fn parts(
    layers: &[Layer],
    region: Rectangle,
    scale: f32,
    mut opaque: impl FnMut(&core::Image) -> bool,
) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut left = vec![region];
    #[cfg(test)]
    let layers = if EVERYTHING.get() { &[] } else { layers };
    let walk = walk(layers);
    // A turned picture's pixels round otherwise with where it's cut.
    let turned = layers.iter().flat_map(|layer| &layer.images).any(|image| {
        matches!(image, Image::Raster { image: core::Image { rotation, .. }, bounds, .. }
            if f32::from(*rotation) != 0.0
                && (*bounds * scale).rotate(*rotation).intersects(&region))
    });
    for (first_layer, layer) in layers.iter().enumerate().rev() {
        if left.is_empty() {
            break;
        }
        let bounds = layer.bounds * scale;
        let images = if turned { &[] } else { layer.images.as_slice() };
        for (number, image) in images.iter().enumerate().rev() {
            let Image::Raster { image, bounds: at, clip_bounds } = image else {
                continue;
            };
            // Patch 42: it hides only what its own clip lets it draw over.
            let Some(solid) =
                crate::engine::picture_clip(*at * scale, *clip_bounds * scale, bounds)
                    .and_then(|shows| within(solid(image, *at, scale)?, shows))
            else {
                continue;
            };
            let pays = |piece: &Rectangle| {
                piece.intersection(&solid).filter(|hidden| {
                    hidden.area() >= walk * round(*piece, *hidden).count() as f32
                })
            };
            if !left.iter().any(|piece| pays(piece).is_some()) || !opaque(image) {
                continue;
            }
            let mut rest = Vec::with_capacity(left.len() + 3);
            for piece in left {
                match pays(&piece) {
                    Some(hidden) => {
                        rest.extend(round(piece, hidden));
                        parts.push(Part {
                            region: hidden,
                            first_layer,
                            first: First::Image(number),
                        });
                    }
                    None => rest.push(piece),
                }
            }
            left = rest;
        }
        left.retain(|piece| {
            // A layer clips what's in it: one that leaves part of the region
            // out can't cover it.
            if !piece.is_within(&bounds) {
                return true;
            }
            let covers = layer.quads.iter().rposition(|(quad, background)| {
                solid_colour(background)
                    && within_corners(
                        *piece,
                        quad.bounds * scale,
                        <[f32; 4]>::from(quad.border.radius).map(|radius| radius * scale),
                    )
            });
            parts.extend(covers.map(|quad| Part {
                region: *piece,
                first_layer,
                first: First::Quad(quad),
            }));
            covers.is_none()
        });
    }
    parts.extend(left.into_iter().map(|region| Part {
        region,
        first_layer: 0,
        first: First::Ground,
    }));
    parts
}

/// The whole pixels a picture covers at `bounds`, clear of the rows its round
/// corners are in; none for a faded one.
fn solid(image: &core::Image, bounds: Rectangle, scale: f32) -> Option<Rectangle> {
    if image.opacity < 1.0 {
        return None;
    }
    let (left, top, right, bottom) = crate::raster::whole_span(
        bounds,
        tiny_skia::Transform::from_scale(scale, scale),
    );
    let radius = image.border_radius;
    let rows = |one: f32, other: f32| (one.max(other).max(0.0) * scale).ceil() as i32;
    let top = top + rows(radius.top_left, radius.top_right);
    let bottom = bottom - rows(radius.bottom_left, radius.bottom_right);
    (left < right && top < bottom).then(|| Rectangle {
        x: left as f32,
        y: top as f32,
        width: (right - left) as f32,
        height: (bottom - top) as f32,
    })
}

/// The whole pixels of `solid` that lie wholly in `bounds`.
fn within(solid: Rectangle, bounds: Rectangle) -> Option<Rectangle> {
    let (x, y) = (bounds.x.ceil(), bounds.y.ceil());
    solid.intersection(&Rectangle {
        x,
        y,
        width: ((bounds.x + bounds.width).floor() - x).max(0.0),
        height: ((bounds.y + bounds.height).floor() - y).max(0.0),
    })
}

/// What's left of `piece` round the `hole`, which lies in it.
fn round(piece: Rectangle, hole: Rectangle) -> impl Iterator<Item = Rectangle> {
    let (right, bottom) = (piece.x + piece.width, piece.y + piece.height);
    let (hole_right, hole_bottom) = (hole.x + hole.width, hole.y + hole.height);
    [
        Rectangle { height: hole.y - piece.y, ..piece },
        Rectangle { y: hole_bottom, height: bottom - hole_bottom, ..piece },
        Rectangle { width: hole.x - piece.x, ..Rectangle { x: piece.x, ..hole } },
        Rectangle { x: hole_right, width: right - hole_right, ..hole },
    ]
    .into_iter()
    .filter(|piece| piece.width > 0.0 && piece.height > 0.0)
}

/// Opaque all over inside its corners, whatever its border (drawn over
/// its edge) and its shadow (drawn outside it).
fn solid_colour(background: &Background) -> bool {
    match background {
        Background::Color(color) => color.a >= 1.0,
        Background::Gradient(core::Gradient::Linear(linear)) => {
            linear.stops.iter().flatten().all(|stop| stop.color.a >= 1.0)
        }
    }
}

/// Whether `region` is inside `bounds` and clear of its rounded corners,
/// each a square of its radius (`[top left, top right, bottom right,
/// bottom left]`): a region along an edge, between its corners, is covered.
fn within_corners(region: Rectangle, bounds: Rectangle, radii: [f32; 4]) -> bool {
    let (right, bottom) = (bounds.x + bounds.width, bounds.y + bounds.height);
    let corners = [
        (bounds.x, bounds.y),
        (right - radii[1], bounds.y),
        (right - radii[2], bottom - radii[2]),
        (bounds.x, bottom - radii[3]),
    ];
    region.is_within(&bounds)
        && corners.into_iter().zip(radii).all(|((x, y), radius)| {
            radius <= 0.0
                || region
                    .intersection(&Rectangle { x, y, width: radius, height: radius })
                    .is_none_or(|part| part.width <= 0.0 || part.height <= 0.0)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::image::{Handle, Image as Picture};
    use crate::core::renderer::Quad;
    use crate::core::{
        Border, Color, Font, Pixels, Renderer as _, Shadow, Size, Vector,
        image::Renderer as _,
    };
    use crate::graphics::Viewport;

    fn rect(x: f32, y: f32, width: f32, height: f32) -> Rectangle {
        Rectangle { x, y, width, height }
    }

    fn picture(width: u32, height: u32, alpha: u8, shade: u8) -> Handle {
        let pixels = (0..width * height)
            .flat_map(|at| {
                let level = ((at * 7 + u32::from(shade)) % 251) as u8;
                let level = level.min(alpha);
                [level, level / 2, shade.min(alpha), alpha]
            })
            .collect::<Vec<u8>>();
        Handle::from_rgba(width, height, pixels)
    }

    /// Pictures of every kind over a glow and see-through panels, one of
    /// them under a card, drawn a region at a time with what's hidden left
    /// out, are what they are with everything drawn.
    #[test]
    fn what_is_left_out_is_hidden() {
        let handles = [
            picture(180, 140, 255, 40),
            picture(180, 140, 200, 90),
            picture(90, 70, 255, 130),
        ];
        let scene = |renderer: &mut crate::Renderer, turned: f32| {
            renderer.reset(rect(0.0, 0.0, 600.0, 400.0));
            let glow = Quad {
                bounds: rect(250.0, 150.0, 20.0, 20.0),
                border: Border { radius: 10.0.into(), ..Border::default() },
                shadow: Shadow {
                    color: Color::from_rgba(1.0, 0.1, 0.1, 0.8),
                    offset: Vector::new(3.0, 5.0),
                    blur_radius: 150.0,
                },
                ..Quad::default()
            };
            renderer.fill_quad(glow, Color::from_rgb(0.9, 0.0, 0.0));
            let panel = Quad { bounds: rect(30.0, 20.0, 500.0, 350.0), ..Quad::default() };
            renderer.fill_quad(panel, Color::from_rgba(0.1, 0.2, 0.3, 0.5));
            let draw = |renderer: &mut crate::Renderer, which: usize, at: Rectangle, radius: f32, opacity: f32, turned: f32| {
                let image = Picture {
                    border_radius: radius.into(),
                    opacity,
                    rotation: core::Radians(turned),
                    ..Picture::new(handles[which].clone())
                };
                renderer.draw_image(image, at, at);
            };
            renderer.with_layer(rect(20.5, 10.25, 480.0, 380.0), |renderer| {
                draw(renderer, 0, rect(10.0, 30.0, 180.0, 140.0), 8.0, 1.0, 0.0);
                draw(renderer, 1, rect(200.0, 30.0, 180.0, 140.0), 0.0, 1.0, 0.0);
                draw(renderer, 2, rect(330.0, 20.0, 180.0, 140.0), 0.0, 1.0, 0.0);
                draw(renderer, 0, rect(30.0, 200.0, 180.0, 140.0), 12.0, 0.6, 0.0);
                draw(renderer, 0, rect(240.0, 210.0, 180.0, 140.0), 0.0, 1.0, turned);
            });
            renderer.with_layer(rect(0.0, 0.0, 600.0, 400.0), |renderer| {
                draw(renderer, 0, rect(100.0, 90.0, 180.0, 140.0), 20.0, 1.0, 0.0);
                let card = Quad {
                    bounds: rect(380.0, 100.0, 200.0, 260.0),
                    border: Border { radius: 12.0.into(), ..Border::default() },
                    ..Quad::default()
                };
                renderer.fill_quad(card, Color::from_rgb(0.2, 0.2, 0.25));
            });
        };
        for scale in [1.0, 1.25, 1.5] {
            let size = Size::new((600.0 * scale) as u32, (400.0 * scale) as u32);
            let viewport = Viewport::with_physical_size(size, scale);
            let draw = |everything: bool, regions: &[Rectangle]| {
                EVERYTHING.set(everything);
                let mut renderer = crate::Renderer::new(Font::default(), Pixels(16.0));
                let mut frame = vec![0x5a_u8; (size.width * size.height * 4) as usize];
                // Three times: a glow is kept from the second on.
                for _ in 0..3 {
                    scene(&mut renderer, 0.0);
                    let mut pixels =
                        tiny_skia::PixmapMut::from_bytes(&mut frame, size.width, size.height)
                            .expect("a frame");
                    renderer.draw(&mut pixels, &viewport, regions, Color::BLACK);
                }
                EVERYTHING.set(false);
                frame
            };
            let whole = [rect(0.0, 0.0, 600.0, 400.0)];
            let moving = [
                rect(20.5, 30.0, 170.0, 140.0),
                rect(200.0, 20.0, 310.0, 150.0),
                rect(90.0, 170.0, 250.0, 190.0),
                rect(350.0, 170.0, 100.0, 60.0),
            ];
            for regions in [&whole[..], &moving[..]] {
                assert!(
                    draw(true, regions) == draw(false, regions),
                    "{} regions at {scale}",
                    regions.len()
                );
            }
        }
        // And something was left out: the last layer's picture hides all
        // but its corners' rows.
        let mut renderer = crate::Renderer::new(Font::default(), Pixels(16.0));
        scene(&mut renderer, 0.0);
        renderer.layers.flush();
        let region = rect(100.0, 90.0, 180.0, 140.0);
        let found = parts(renderer.layers.as_slice(), region, 1.0, |_| true);
        assert_eq!(found[0].region, rect(100.0, 110.0, 180.0, 100.0));
        assert!(matches!(found[0].first, First::Image(_)), "{found:?}");
        let area: f32 = found.iter().map(|part| part.region.area()).sum();
        assert_eq!(area, region.area(), "all of it, once");
        // Nothing's cut where a turned picture shows.
        scene(&mut renderer, 0.3);
        renderer.layers.flush();
        let whole = rect(0.0, 0.0, 600.0, 400.0);
        let found = parts(renderer.layers.as_slice(), whole, 1.0, |_| true);
        let all = Part { region: whole, first_layer: 0, first: First::Ground };
        assert_eq!(found, [all]);
    }

    /// A picture larger than its clip (a cropped background, a zoomed one)
    /// shows inside the clip alone, whether it's drawn at its own size,
    /// scaled or turned, and hides nothing outside it.
    #[test]
    fn a_picture_keeps_to_its_clip() {
        let clip = rect(40.0, 32.0, 100.0, 80.0);
        let size = Size::new(200, 160);
        let viewport = Viewport::with_physical_size(size, 1.0);
        for (at, turned) in [
            (rect(10.0, 10.0, 180.0, 140.0), 0.0),
            (rect(5.0, 5.0, 190.0, 150.0), 0.0),
            (rect(10.0, 10.0, 180.0, 140.0), 0.2),
        ] {
            let mut renderer = crate::Renderer::new(Font::default(), Pixels(16.0));
            renderer.reset(rect(0.0, 0.0, 200.0, 160.0));
            let image = Picture {
                rotation: core::Radians(turned),
                ..Picture::new(Handle::from_rgba(180, 140, vec![255; 180 * 140 * 4]))
            };
            renderer.draw_image(image, at, clip);
            let mut frame = vec![0x5a_u8; 200 * 160 * 4];
            let mut pixels =
                tiny_skia::PixmapMut::from_bytes(&mut frame, 200, 160).expect("a frame");
            let whole = [rect(0.0, 0.0, 200.0, 160.0)];
            renderer.draw(&mut pixels, &viewport, &whole, Color::BLACK);
            for (number, pixel) in frame.chunks_exact(4).enumerate() {
                let (x, y) = (number % 200, number / 200);
                let inside = (40..140).contains(&x) && (32..112).contains(&y);
                let wanted = if inside { 255 } else { 0 };
                assert_eq!(pixel[0], wanted, "{x}, {y} of {at:?} turned {turned}");
            }
        }
    }

    #[test]
    fn a_region_along_an_edge_between_the_corners_is_within_them() {
        let card = rect(100.0, 100.0, 400.0, 300.0);
        let radii = [12.0, 8.0, 16.0, 0.0];
        // Along the right edge, clear of both right corners.
        assert!(within_corners(rect(300.0, 108.0, 200.0, 276.0), card, radii));
        // Into the top right corner's square, or the bottom right's.
        assert!(!within_corners(rect(300.0, 107.0, 200.0, 50.0), card, radii));
        assert!(!within_corners(rect(300.0, 300.0, 200.0, 85.0), card, radii));
        // A square corner is no corner; outside the card isn't covered.
        assert!(within_corners(rect(100.0, 300.0, 50.0, 100.0), card, radii));
        assert!(!within_corners(rect(90.0, 200.0, 50.0, 50.0), card, radii));
    }
}
