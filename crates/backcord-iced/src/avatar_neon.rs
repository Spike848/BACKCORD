//! Themes' Avatar neon: a soft, still neon halo round the round avatars
//! on the call's tiles, in one colour (the theme's accent) or in the
//! avatar's own, taken round its edge so each side glows as that side of
//! the picture is (blue on the left of an avatar blue there, red on its
//! right). Worked out once per avatar, size and intensity
//! ([`crate::pictures::Pictures::halos`]) and drawn under the avatar out of
//! the layout: no frame asks for it.

use std::f32::consts::TAU;

use crate::canvas::Canvas;

/// Its intensity unless set, 0 (none) to 100.
pub const DEFAULT: u8 = 60;
/// How many arcs round the circle each take their colour.
const ARCS: usize = 48;

/// How far a halo round an avatar `side` across reaches out from it, in
/// the window's units.
pub fn reach(side: f32) -> f32 {
    (side * 0.16).clamp(6.0, 16.0).round()
}

/// The colours round the edge of a round picture `width` by `height`
/// (straight RGBA, or premultiplied BGRA where `bgra`), an arc each,
/// starting at its right and going round as the angle does (down first,
/// on the screen): each the mean of the opaque pixels in its arc near the
/// edge, smoothed with its neighbours and lit up to read as neon. None
/// for a picture with no opaque pixel there.
pub fn edge_colours(pixels: &[u8], width: u32, height: u32, bgra: bool) -> Option<Vec<[f32; 3]>> {
    if width == 0 || height == 0 || pixels.len() < (width * height * 4) as usize {
        return None;
    }
    let (cx, cy) = (width as f32 / 2.0, height as f32 / 2.0);
    let radius = cx.min(cy);
    let mut arcs = vec![None; ARCS];
    for (arc, slot) in arcs.iter_mut().enumerate() {
        let mut sum = [0.0f32; 3];
        let mut count = 0.0;
        for turn in 0..5 {
            let angle = (arc as f32 + (turn as f32 + 0.5) / 5.0) / ARCS as f32 * TAU;
            for step in 0..8 {
                let distance = radius * (0.62 + 0.04 * step as f32);
                let x = (cx + distance * angle.cos()) as u32;
                let y = (cy + distance * angle.sin()) as u32;
                if x >= width || y >= height {
                    continue;
                }
                let at = ((y * width + x) * 4) as usize;
                let alpha = pixels[at + 3];
                if alpha < 128 {
                    continue;
                }
                let channel = |i: usize| {
                    let value = f32::from(pixels[at + i]) / 255.0;
                    if bgra {
                        (value * 255.0 / f32::from(alpha)).min(1.0)
                    } else {
                        value
                    }
                };
                let rgb = if bgra {
                    [channel(2), channel(1), channel(0)]
                } else {
                    [channel(0), channel(1), channel(2)]
                };
                for (total, value) in sum.iter_mut().zip(rgb) {
                    *total += value;
                }
                count += 1.0;
            }
        }
        if count > 0.0 {
            *slot = Some(sum.map(|total| total / count));
        }
    }
    // An arc without an opaque pixel takes the nearest that has one.
    let found: Vec<usize> = (0..ARCS).filter(|&arc| arcs[arc].is_some()).collect();
    if found.is_empty() {
        return None;
    }
    let filled: Vec<[f32; 3]> = (0..ARCS)
        .map(|arc| {
            arcs[arc].unwrap_or_else(|| {
                let nearest = found
                    .iter()
                    .min_by_key(|&&other| {
                        let apart = arc.abs_diff(other);
                        apart.min(ARCS - apart)
                    })
                    .copied()
                    .unwrap_or(0);
                arcs[nearest].unwrap_or([0.0; 3])
            })
        })
        .collect();
    // Smoothed round the circle, then lit: as bright as it goes, more
    // saturated, a grey left near white.
    let smoothed = (0..ARCS).map(|arc| {
        let mut sum = [0.0f32; 3];
        for offset in 0..5 {
            let other = (arc + ARCS + offset - 2) % ARCS;
            for (total, value) in sum.iter_mut().zip(filled[other]) {
                *total += value / 5.0;
            }
        }
        sum
    });
    Some(smoothed.map(neon).collect())
}

/// A colour lit as neon: more saturated, at full brightness.
pub fn neon([r, g, b]: [f32; 3]) -> [f32; 3] {
    let grey = (r + g + b) / 3.0;
    let saturated = [r, g, b].map(|c| (grey + (c - grey) * 1.4).clamp(0.0, 1.0));
    let top = saturated.iter().copied().fold(0.0f32, f32::max);
    if top <= 0.02 {
        return [0.85; 3];
    }
    saturated.map(|c| (c / top).min(1.0))
}

/// The colour at `angle` (radians, as [`edge_colours`] goes round) of
/// `colours`: one for all, or between the two arcs it falls in.
fn colour_at(colours: &[[f32; 3]], angle: f32) -> [f32; 3] {
    if colours.len() == 1 {
        return colours[0];
    }
    let place = (angle.rem_euclid(TAU) / TAU * colours.len() as f32) - 0.5;
    let place = place.rem_euclid(colours.len() as f32);
    let first = place.floor() as usize % colours.len();
    let second = (first + 1) % colours.len();
    let share = place.fract();
    let [a, b] = [colours[first], colours[second]];
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * share)
}

/// The halo round an avatar `side` pixels across, `pad` wider each side,
/// in `colours` round it ([`edge_colours`], or one colour): brightest at
/// the circle's edge and fading out to nothing before its picture's edge,
/// stronger with `level` (1 to 10), none inside the circle (the avatar
/// covers it). Premultiplied BGRA, as a [`Canvas`] is.
pub fn halo(colours: &[[f32; 3]], side: u32, pad: u32, level: u8) -> Canvas {
    let whole = side + 2 * pad;
    let mut canvas = Canvas::new(whole, whole);
    if colours.is_empty() || pad == 0 {
        return canvas;
    }
    let centre = whole as f32 / 2.0;
    let radius = side as f32 / 2.0;
    let reach = pad as f32;
    let gain = (0.3 + 0.07 * f32::from(level.clamp(1, 10))).min(1.0);
    for y in 0..whole {
        for x in 0..whole {
            let (dx, dy) = (x as f32 + 0.5 - centre, y as f32 + 0.5 - centre);
            let out = (dx * dx + dy * dy).sqrt() - radius;
            if !(-1.5..reach).contains(&out) {
                continue;
            }
            let beyond = out.max(0.0) / reach;
            let fade = (-(beyond * 2.2).powi(2)).exp() * (1.0 - beyond);
            let alpha = (fade * gain).clamp(0.0, 0.9);
            if alpha <= 0.0 {
                continue;
            }
            let [r, g, b] = colour_at(colours, dy.atan2(dx));
            let at = ((y * whole + x) * 4) as usize;
            let scale = |c: f32| (c * alpha * 255.0).round() as u8;
            canvas.pixels[at..at + 4].copy_from_slice(&[
                scale(b),
                scale(g),
                scale(r),
                (alpha * 255.0).round() as u8,
            ]);
        }
    }
    canvas
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A round picture blue on its left half and red on its right, straight
    /// RGBA.
    fn two_sided(side: u32) -> Vec<u8> {
        let mut pixels = vec![0; (side * side * 4) as usize];
        for y in 0..side {
            for x in 0..side {
                let at = ((y * side + x) * 4) as usize;
                let colour = if x < side / 2 {
                    [20, 60, 230, 255]
                } else {
                    [220, 30, 40, 255]
                };
                pixels[at..at + 4].copy_from_slice(&colour);
            }
        }
        pixels
    }

    /// The halo's straight colour at (x, y), from its premultiplied BGRA.
    fn at(canvas: &Canvas, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * canvas.width + x) * 4) as usize;
        let p = &canvas.pixels[i..i + 4];
        [p[2], p[1], p[0], p[3]]
    }

    #[test]
    fn the_halo_glows_blue_on_the_left_and_red_on_the_right_of_a_two_sided_avatar() {
        let side = 64;
        let colours = edge_colours(&two_sided(side), side, side, false).expect("colours");
        let canvas = halo(&colours, side, 8, 6);
        let middle = canvas.width / 2;
        let left = at(&canvas, 6, middle);
        let right = at(&canvas, canvas.width - 7, middle);
        assert!(
            left[3] > 20 && right[3] > 20,
            "it glows: {left:?} {right:?}"
        );
        assert!(left[2] > left[0] * 2, "blue on the left: {left:?}");
        assert!(right[0] > right[2] * 2, "red on the right: {right:?}");
        // Nothing inside the circle, nor at the picture's corners.
        assert_eq!(at(&canvas, middle, middle)[3], 0);
        assert_eq!(at(&canvas, 0, 0)[3], 0);
        // The same from premultiplied BGRA.
        let mut bgra = two_sided(side);
        for pixel in bgra.chunks_exact_mut(4) {
            pixel.swap(0, 2);
        }
        assert_eq!(edge_colours(&bgra, side, side, true), Some(colours));
    }

    #[test]
    fn one_colour_glows_alike_all_round_and_stronger_with_its_level() {
        let canvas = halo(&[[0.2, 0.9, 0.4]], 40, 8, 5);
        let middle = canvas.width / 2;
        let (left, right) = (
            at(&canvas, 5, middle),
            at(&canvas, canvas.width - 6, middle),
        );
        let (top, bottom) = (
            at(&canvas, middle, 5),
            at(&canvas, middle, canvas.width - 6),
        );
        for side in [right, top, bottom] {
            for i in 0..4 {
                assert!(side[i].abs_diff(left[i]) <= 2, "{left:?} {side:?}");
            }
        }
        assert!(left[1] > left[0] && left[1] > left[2], "green: {left:?}");
        let sum = |canvas: &Canvas| canvas.pixels.iter().map(|&c| u32::from(c)).sum::<u32>();
        assert!(sum(&halo(&[[1.0; 3]], 40, 8, 10)) > sum(&halo(&[[1.0; 3]], 40, 8, 1)));
    }

    #[test]
    fn a_picture_without_opaque_pixels_has_no_colours() {
        assert_eq!(edge_colours(&[0; 16 * 16 * 4], 16, 16, false), None);
    }
}
