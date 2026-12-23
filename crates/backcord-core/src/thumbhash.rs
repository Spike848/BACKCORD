//! Thumbhashes: the 25 bytes or so Discord sends with a picture (its
//! `placeholder`), which decode to a tiny blurred copy of it to show while
//! the picture downloads.

use std::{array::from_fn, f32::consts::PI};

use base64::Engine;

use crate::chat::{Picture, Pixels};

/// The longer side of the copy, in pixels.
const SIDE: f32 = 32.0;
/// The most cosine terms a channel has along a side.
const TERMS: usize = 7;

/// One channel's cosine terms after its mean, in the order they're packed:
/// those of an `across` by `down` grid above its diagonal, four bits each.
struct Terms {
    across: usize,
    down: usize,
    levels: Vec<f32>,
}

impl Terms {
    /// Where each term is, by its column and row.
    fn places(across: usize, down: usize) -> impl Iterator<Item = (usize, usize)> {
        (0..down).flat_map(move |y| {
            (usize::from(y == 0)..across)
                .take_while(move |x| x * down < across * (down - y))
                .map(move |x| (x, y))
        })
    }

    fn read(
        nibbles: &mut impl Iterator<Item = u8>,
        across: usize,
        down: usize,
        scale: f32,
    ) -> Option<Self> {
        let levels = Self::places(across, down)
            .map(|_| Some((f32::from(nibbles.next()?) / 7.5 - 1.0) * scale))
            .collect::<Option<_>>()?;
        Some(Self {
            across,
            down,
            levels,
        })
    }

    /// What they add to the mean at a pixel, from its cosines.
    fn at(&self, x: &[f32; TERMS], y: &[f32; TERMS]) -> f32 {
        Self::places(self.across, self.down)
            .zip(&self.levels)
            .map(|((column, row), level)| level * x[column] * y[row] * 2.0)
            .sum()
    }
}

/// The picture `hash`, a thumbhash in base64, stands for: at most 32 pixels
/// a side, of about the original's shape. None when it isn't one.
pub fn decode(hash: &str) -> Option<Picture> {
    let bytes = base64::engine::general_purpose::STANDARD_NO_PAD
        .decode(hash.trim_end_matches('='))
        .ok()?;
    let [a, b, c, d, e, rest @ ..] = bytes.as_slice() else {
        return None;
    };
    let colours = u32::from_le_bytes([*a, *b, *c, 0]);
    let shape = u32::from_le_bytes([*d, *e, 0, 0]);
    // The `bits` bits of `from` at `shift`, from 0 to 1.
    let part = |from: u32, shift: u32, bits: u32| {
        let most = (1 << bits) - 1;
        ((from >> shift) & most) as f32 / most as f32
    };
    let see_through = colours >> 23 != 0;
    let landscape = shape >> 15 != 0;
    let long = if see_through { 5 } else { TERMS };
    let short = (shape & 7) as usize;
    let (across, down) = if landscape {
        (long, short)
    } else {
        (short, long)
    };
    let light = part(colours, 0, 6);
    let yellow_blue = part(colours, 6, 6) * 2.0 - 1.0;
    let red_green = part(colours, 12, 6) * 2.0 - 1.0;
    let (alpha, alpha_scale, rest) = if see_through {
        let (first, rest) = rest.split_first()?;
        let first = u32::from(*first);
        (part(first, 0, 4), part(first, 4, 4), rest)
    } else {
        (1.0, 0.0, rest)
    };
    let mut nibbles = rest.iter().flat_map(|byte| [byte & 15, byte >> 4]);
    let light_terms = Terms::read(
        &mut nibbles,
        across.max(3),
        down.max(3),
        part(colours, 18, 5),
    )?;
    // The colours' terms are packed as weaker than they were.
    let yellow_blue_terms = Terms::read(&mut nibbles, 3, 3, part(shape, 3, 6) * 1.25)?;
    let red_green_terms = Terms::read(&mut nibbles, 3, 3, part(shape, 9, 6) * 1.25)?;
    let alpha_terms = if see_through {
        Some(Terms::read(&mut nibbles, 5, 5, alpha_scale)?)
    } else {
        None
    };

    let ratio = across.max(1) as f32 / down.max(1) as f32;
    let width = (SIDE * ratio.min(1.0)).round() as u32;
    let height = (SIDE / ratio.max(1.0)).round() as u32;
    let cosines = |at: u32, of: u32| -> [f32; TERMS] {
        from_fn(|term| (PI / of as f32 * (at as f32 + 0.5) * term as f32).cos())
    };
    let columns: Vec<_> = (0..width).map(|x| cosines(x, width)).collect();
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        let row = cosines(y, height);
        for column in &columns {
            let light = light + light_terms.at(column, &row);
            let yellow_blue = yellow_blue + yellow_blue_terms.at(column, &row);
            let red_green = red_green + red_green_terms.at(column, &row);
            let alpha = match &alpha_terms {
                Some(terms) => alpha + terms.at(column, &row),
                None => alpha,
            };
            let blue = light - yellow_blue * 2.0 / 3.0;
            let red = (3.0 * light - blue + red_green) / 2.0;
            let green = red - red_green;
            pixels.extend(
                [red, green, blue, alpha].map(|level| (level.clamp(0.0, 1.0) * 255.0) as u8),
            );
        }
    }
    Some(Picture {
        width,
        height,
        rgba: Pixels::new(width, height, pixels),
        animation: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encoded(bytes: &[u8]) -> String {
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    #[test]
    fn a_thumbhash_decodes_to_a_small_copy_of_its_shape_and_colour() {
        // A tall picture of middling dark grey: a mean lightness of a third
        // and next to no colour.
        let picture = decode("1QcSHQRnh493V4dIh4eXh1h4kJUI").expect("a thumbhash");
        assert_eq!((picture.width, picture.height), (23, 32));
        let pixels: Vec<&[u8]> = picture.rgba.chunks_exact(4).collect();
        assert_eq!(pixels.len(), 23 * 32);
        assert!(pixels.iter().all(|pixel| pixel[3] == 255), "opaque");
        for channel in 0..3 {
            let sum: usize = pixels.iter().map(|pixel| usize::from(pixel[channel])).sum();
            let mean = sum / pixels.len();
            assert!((60..=115).contains(&mean), "{channel}: {mean}");
        }
    }

    #[test]
    fn flat_and_see_through_thumbhashes_decode() {
        // White, landscape (4 terms down), every term's scale nothing.
        let mut hash = vec![0x3F, 0x08, 0x02, 0x04, 0x80];
        hash.resize(30, 0);
        let white = decode(&encoded(&hash)).unwrap();
        assert_eq!((white.width, white.height), (32, 18));
        assert!(white.rgba.iter().all(|level| *level >= 245));
        // The same with an alpha channel of nothing.
        hash[2] |= 0x80;
        let clear = decode(&encoded(&hash)).unwrap();
        assert!(clear.rgba.chunks_exact(4).all(|pixel| pixel[3] == 0));
    }

    #[test]
    fn what_isnt_a_thumbhash_decodes_to_nothing() {
        for hash in ["", "not base64!", "1QcS", "1QcSHQRn"] {
            assert!(decode(hash).is_none(), "{hash}");
        }
    }
}
