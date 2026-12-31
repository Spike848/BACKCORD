//! Pictures drawn at another size the way Discord's own client draws a
//! call's video, so a camera or stream shown smaller or larger than it
//! comes looks the same in both.
//!
//! Discord's desktop client (Phoenix, a GPUI app) draws each camera and
//! stream as an NV12 "surface": `discord_surfaces.hlsl` reads the luma
//! and chroma planes through a bilinear sampler (`MIN_MAG_MIP_LINEAR`,
//! clamped, no mipmaps) and averages `taps` samples along each axis,
//! `taps = clamp(ceil(scale / 2), 1, 8)` where `scale` is the picture's
//! pixels per pixel drawn: each tap reads the two texels it falls between,
//! so the taps together cover the picture under the pixel. Shown larger, or
//! less than twice smaller, that's one bilinear sample. Each plane's samples
//! stop half a texel inside its edge. The average is then turned into
//! colour by the stream's matrix (here [`Colours`]), in the limited range,
//! clamped and rounded to bytes, with no linear light and no sharpening.
//!
//! This does the same arithmetic on the CPU, separably: each output pixel's
//! samples along an axis are worked out once per picture size ([`Axis`]),
//! rows are blended first, then columns.

use std::ops::Range;

use crate::picture::{Colours, I420};

#[cfg(target_arch = "x86_64")]
mod wide;

/// The most taps a pixel takes along an axis.
const MOST_TAPS: u32 = 8;

/// Which samples each output pixel reads along one axis, and how much of
/// each.
#[derive(Debug, Default)]
struct Axis {
    /// Each output pixel's samples, as a range of [`Self::samples`].
    spans: Vec<Range<u32>>,
    /// Sample indices in the plane and their weights.
    samples: Vec<(u32, f32)>,
    /// From the lowest sample read to one past the highest.
    reach: Range<u32>,
}

impl Axis {
    /// The output pixels `outputs` of a picture `picture` pixels long
    /// drawn `shown` pixels long, reading a plane `plane` texels long whose
    /// texels each cover `per_texel` of the picture's pixels (2 for 4:2:0
    /// chroma).
    fn new(shown: u32, outputs: Range<u32>, picture: u32, plane: u32, per_texel: f32) -> Self {
        let scale = if shown > 0 {
            picture as f32 / shown as f32
        } else {
            1.0
        };
        let taps = ((scale * 0.5).ceil() as u32).clamp(1, MOST_TAPS);
        let step = scale / taps as f32;
        // The first tap's offset from the pixel's centre: the taps sit evenly
        // across its footprint.
        let offset = 0.5 * step - 0.5 * scale;
        let weight = 1.0 / taps as f32;
        let (low, high) = (0.5, plane.max(1) as f32 - 0.5);
        let last = plane.saturating_sub(1);
        let count = outputs.len();
        let mut axis = Self {
            spans: Vec::with_capacity(count),
            samples: Vec::with_capacity(count * taps as usize * 2),
            reach: 0..0,
        };
        let (mut lowest, mut highest) = (u32::MAX, 0);
        for out in outputs {
            let start = axis.samples.len();
            let centre = (out as f32 + 0.5) * scale + offset;
            for tap in 0..taps {
                // Texel centres sit at half texels; the sampler reads the two
                // around the point, the point kept half a texel inside.
                let at = ((centre + tap as f32 * step) / per_texel).clamp(low, high) - 0.5;
                let first = at.floor();
                let fraction = at - first;
                let first = (first as u32).min(last);
                axis.add(start, first, (1.0 - fraction) * weight);
                if fraction > 0.0 {
                    axis.add(start, (first + 1).min(last), fraction * weight);
                }
            }
            let span = start as u32..axis.samples.len() as u32;
            for &(index, _) in &axis.samples[start..] {
                lowest = lowest.min(index);
                highest = highest.max(index + 1);
            }
            axis.spans.push(span);
        }
        if lowest < highest {
            axis.reach = lowest..highest;
        }
        axis
    }

    /// Adds `weight` of sample `index` to the span starting at `start`.
    fn add(&mut self, start: usize, index: u32, weight: f32) {
        if weight <= 0.0 {
            return;
        }
        match self.samples[start..]
            .iter_mut()
            .find(|(at, _)| *at == index)
        {
            Some((_, sum)) => *sum += weight,
            None => self.samples.push((index, weight)),
        }
    }

    fn span(&self, out: usize) -> &[(u32, f32)] {
        let span = &self.spans[out];
        &self.samples[span.start as usize..span.end as usize]
    }
}

/// Blends the rows `rows` of `plane` (`stride` bytes a row) into
/// `blended`, over the columns `columns` (in bytes).
fn blend_rows(
    blended: &mut [f32],
    plane: &[u8],
    stride: usize,
    rows: &[(u32, f32)],
    columns: Range<usize>,
) {
    blended.fill(0.0);
    for &(row, weight) in rows {
        let at = row as usize * stride;
        let line = &plane[at + columns.start..at + columns.end];
        for (sum, &value) in blended.iter_mut().zip(line) {
            *sum += weight * f32::from(value);
        }
    }
}

/// As [`blend_rows`] for two planes at once, interleaved into `pairs`.
fn blend_pairs(
    pairs: &mut [f32],
    planes: (&[u8], &[u8]),
    strides: (usize, usize),
    rows: &[(u32, f32)],
    columns: Range<usize>,
) {
    pairs.fill(0.0);
    for &(row, weight) in rows {
        let (one, other) = (row as usize * strides.0, row as usize * strides.1);
        let one = &planes.0[one + columns.start..one + columns.end];
        let other = &planes.1[other + columns.start..other + columns.end];
        for ((pair, &a), &b) in pairs.as_chunks_mut::<2>().0.iter_mut().zip(one).zip(other) {
            pair[0] += weight * f32::from(a);
            pair[1] += weight * f32::from(b);
        }
    }
}

/// A byte from a value in 0 to 1, rounded as a GPU writes a UNORM target.
fn byte(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// The matrix from Y'CbCr codes to R'G'B' in 0 to 1: Discord's table,
/// `ycbcr_to_rgb`'s rows for luma, Cb and Cr and the offset, over 255.
struct Matrix {
    y: f32,
    cb_g: f32,
    cb_b: f32,
    cr_r: f32,
    cr_g: f32,
    offset: [f32; 3],
}

impl Matrix {
    fn of(colours: Colours) -> Self {
        // Phoenix's limited range rows, as its renderer keeps them.
        let (y, cb_g, cb_b, cr_r, cr_g, offset) = match colours {
            Colours::Bt601 => (
                1.164_384,
                -0.391_762,
                2.017_232,
                1.596_027,
                -0.812_968,
                [-0.874_202, 0.531_668, -1.085_631],
            ),
            Colours::Bt709 => (
                1.164_384,
                -0.213_249,
                2.112_402,
                1.792_741,
                -0.532_909,
                [-0.972_945, 0.301_483, -1.133_402],
            ),
        };
        let code = 1.0 / 255.0;
        Self {
            y: y * code,
            cb_g: cb_g * code,
            cb_b: cb_b * code,
            cr_r: cr_r * code,
            cr_g: cr_g * code,
            offset,
        }
    }

    /// The same matrix giving codes 0 to 255 with half a code added, so
    /// clamping and truncating rounds.
    fn in_codes(&self) -> Self {
        Self {
            y: self.y * 255.0,
            cb_g: self.cb_g * 255.0,
            cb_b: self.cb_b * 255.0,
            cr_r: self.cr_r * 255.0,
            cr_g: self.cr_g * 255.0,
            offset: self.offset.map(|offset| offset * 255.0 + 0.5),
        }
    }
}

/// One axis's samples as runs of the same length: each output pixel reads
/// `width` texels from its first, most of them weighted, the rest zero, so
/// the loop over them has a fixed length.
struct Runs {
    width: usize,
    /// Each output pixel's first texel, from the axis's reach.
    first: Vec<usize>,
    /// `width` weights each.
    weights: Vec<f32>,
}

impl Runs {
    fn of(axis: &Axis) -> Self {
        let span = |index: usize| {
            let samples = axis.span(index);
            let low = samples.iter().map(|&(at, _)| at).min().unwrap_or(0);
            let high = samples.iter().map(|&(at, _)| at).max().unwrap_or(0);
            (low, high)
        };
        let count = axis.spans.len();
        let longest = (0..count)
            .map(|index| {
                let (low, high) = span(index);
                (high - low + 1) as usize
            })
            .max()
            .unwrap_or(1);
        // The lengths the loops are made for.
        let width = [1, 2, 3, 4, 6, 8]
            .into_iter()
            .find(|&width| width >= longest)
            .unwrap_or(longest);
        let mut runs = Self {
            width,
            first: Vec::with_capacity(count),
            weights: vec![0.0; count * width],
        };
        for index in 0..count {
            let (low, _) = span(index);
            runs.first.push((low - axis.reach.start) as usize);
            for &(at, weight) in axis.span(index) {
                runs.weights[index * width + (at - low) as usize] += weight;
            }
        }
        runs
    }

    /// Each output pixel's weighted sum of `row` (which reaches `width`
    /// past the axis's reach) into `into`.
    fn gather(&self, into: &mut [f32], row: &[f32]) {
        match self.width {
            1 => self.gather_by::<1>(into, row),
            2 => self.gather_by::<2>(into, row),
            3 => self.gather_by::<3>(into, row),
            4 => self.gather_by::<4>(into, row),
            6 => self.gather_by::<6>(into, row),
            8 => self.gather_by::<8>(into, row),
            width => {
                for ((sum, &first), weights) in into
                    .iter_mut()
                    .zip(&self.first)
                    .zip(self.weights.chunks_exact(width))
                {
                    *sum = row[first..first + width]
                        .iter()
                        .zip(weights)
                        .map(|(value, weight)| value * weight)
                        .sum();
                }
            }
        }
    }

    /// Whether each output pixel is its own texel, whole: a row drawn at
    /// its own width.
    fn is_identity(&self) -> bool {
        self.width == 1
            && self
                .first
                .iter()
                .enumerate()
                .all(|(index, &first)| first == index)
            && self.weights.iter().all(|&weight| weight == 1.0)
    }

    /// As [`Self::gather`] for two rows interleaved in `pairs` (Cb and Cr),
    /// into `one` and `other`.
    fn gather_pairs(&self, one: &mut [f32], other: &mut [f32], pairs: &[f32]) {
        match self.width {
            1 => self.gather_pairs_by::<1>(one, other, pairs),
            2 => self.gather_pairs_by::<2>(one, other, pairs),
            3 => self.gather_pairs_by::<3>(one, other, pairs),
            4 => self.gather_pairs_by::<4>(one, other, pairs),
            6 => self.gather_pairs_by::<6>(one, other, pairs),
            8 => self.gather_pairs_by::<8>(one, other, pairs),
            width => {
                for (((one, other), &first), weights) in one
                    .iter_mut()
                    .zip(other.iter_mut())
                    .zip(&self.first)
                    .zip(self.weights.chunks_exact(width))
                {
                    let (mut a, mut b) = (0.0, 0.0);
                    for (pair, weight) in pairs[first * 2..(first + width) * 2]
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .zip(weights)
                    {
                        a += pair[0] * weight;
                        b += pair[1] * weight;
                    }
                    (*one, *other) = (a, b);
                }
            }
        }
    }

    fn gather_pairs_by<const WIDTH: usize>(
        &self,
        one: &mut [f32],
        other: &mut [f32],
        pairs: &[f32],
    ) {
        let weights = self.weights.as_chunks::<WIDTH>().0;
        for (((one, other), &first), weights) in one
            .iter_mut()
            .zip(other.iter_mut())
            .zip(&self.first)
            .zip(weights)
        {
            let Some(values) = pairs.get(first * 2..(first + WIDTH) * 2) else {
                continue;
            };
            let (mut a, mut b) = (0.0, 0.0);
            for index in 0..WIDTH {
                a += values[2 * index] * weights[index];
                b += values[2 * index + 1] * weights[index];
            }
            (*one, *other) = (a, b);
        }
    }

    fn gather_by<const WIDTH: usize>(&self, into: &mut [f32], row: &[f32]) {
        let weights = self.weights.as_chunks::<WIDTH>().0;
        for ((sum, &first), weights) in into.iter_mut().zip(&self.first).zip(weights) {
            let Some(values) = row.get(first..first + WIDTH) else {
                continue;
            };
            let mut total = 0.0;
            for index in 0..WIDTH {
                total += values[index] * weights[index];
            }
            *sum = total;
        }
    }
}

/// Writes `picture` drawn at `width` by `height` into `rgba`, `width * 4`
/// bytes a row, as Discord draws a call's video at that size.
pub fn i420_to_rgba(
    picture: &I420<'_>,
    rgba: &mut [u8],
    width: u32,
    height: u32,
    colours: Colours,
) {
    let (pw, ph) = (picture.width, picture.height);
    let (cw, ch) = (pw.div_ceil(2), ph.div_ceil(2));
    assert!(rgba.len() >= width as usize * height as usize * 4);
    let luma_x = Axis::new(width, 0..width, pw, pw, 1.0);
    let chroma_x = Axis::new(width, 0..width, pw, cw, 2.0);
    let luma_y = Axis::new(height, 0..height, ph, ph, 1.0);
    let chroma_y = Axis::new(height, 0..height, ph, ch, 2.0);
    let (luma_runs, chroma_runs) = (Runs::of(&luma_x), Runs::of(&chroma_x));
    let codes = Matrix::of(colours).in_codes();
    let luma_columns = luma_x.reach.start as usize..luma_x.reach.end as usize;
    let chroma_columns = chroma_x.reach.start as usize..chroma_x.reach.end as usize;
    let out_width = width as usize;
    let luma_whole = luma_runs.is_identity();
    let pixels = &mut rgba[..width as usize * height as usize * 4];
    #[cfg(target_arch = "x86_64")]
    if wide::able() && tests_allow_wide() {
        let made_with = wide::Rows::of(&luma_runs, &chroma_runs, codes);
        let [ys, us, vs] = picture.strides.map(|stride| stride as usize);
        let planes = [(picture.y, ys), (picture.u, us), (picture.v, vs)];
        let columns = [luma_columns, chroma_columns];
        let rows = |band: Range<usize>, out: &mut [u8]| {
            let samples = |row| [luma_y.span(row), chroma_y.span(row)];
            // SAFETY: the processor has AVX2, as just checked.
            unsafe { made_with.draw(band, out, out_width, planes, samples, columns.clone()) };
        };
        let read = picture.width as usize * picture.height as usize;
        let most = read.max(pixels.len() / 4);
        banded(pixels, width, height, most.div_ceil(WIDE_BAND), rows);
        return;
    }
    let rows = |band: Range<usize>, out: &mut [u8]| {
        // Blended rows, with room for a run past their end; Cb and Cr
        // interleaved, so one pass reads both.
        let mut y = vec![0.0f32; luma_columns.len() + luma_runs.width];
        let mut uv = vec![0.0f32; (chroma_columns.len() + chroma_runs.width) * 2];
        let (mut luma, mut cb, mut cr) = (
            vec![0.0f32; out_width],
            vec![0.0f32; out_width],
            vec![0.0f32; out_width],
        );
        let [ys, us, vs] = picture.strides.map(|stride| stride as usize);
        let (luma_length, chroma_length) = (luma_columns.len(), chroma_columns.len());
        for (row, line) in band.zip(out.chunks_exact_mut(out_width * 4)) {
            if luma_whole {
                // Drawn at its own width: the blended row is the luma.
                blend_rows(
                    &mut luma,
                    picture.y,
                    ys,
                    luma_y.span(row),
                    luma_columns.clone(),
                );
            } else {
                blend_rows(
                    &mut y[..luma_length],
                    picture.y,
                    ys,
                    luma_y.span(row),
                    luma_columns.clone(),
                );
                luma_runs.gather(&mut luma, &y);
            }
            blend_pairs(
                &mut uv[..chroma_length * 2],
                (picture.u, picture.v),
                (us, vs),
                chroma_y.span(row),
                chroma_columns.clone(),
            );
            chroma_runs.gather_pairs(&mut cb, &mut cr, &uv);
            // In place: luma becomes red, Cb blue and Cr green, in codes
            // with the rounding's half added, each loop one the compiler
            // runs four or eight pixels at a time.
            for ((y, cb), cr) in luma.iter_mut().zip(cb.iter_mut()).zip(cr.iter_mut()) {
                let (l, b, r) = (*y * codes.y, *cb, *cr);
                *y = l + codes.cr_r * r + codes.offset[0];
                *cr = l + codes.cb_g * b + codes.cr_g * r + codes.offset[1];
                *cb = l + codes.cb_b * b + codes.offset[2];
            }
            for (((pixel, &red), &green), &blue) in line
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(&luma)
                .zip(&cr)
                .zip(&cb)
            {
                *pixel = [
                    red.clamp(0.0, 255.0) as u8,
                    green.clamp(0.0, 255.0) as u8,
                    blue.clamp(0.0, 255.0) as u8,
                    255,
                ];
            }
        }
    };
    let bands = (pixels.len() / 4).div_ceil(BAND);
    banded(pixels, width, height, bands, rows);
}

/// The most pixels a thread makes before another is worth starting, which each
/// frame does anew: a quarter of a 720p picture. With AVX2, which needs a
/// third of the time or less, the most it makes or reads: a 1440p picture.
const BAND: usize = 1280 * 720 / 4;
#[cfg(target_arch = "x86_64")]
const WIDE_BAND: usize = 2560 * 1440;

/// Whether [`wide`] may be used, which a test of the rest says no to.
#[cfg(target_arch = "x86_64")]
fn tests_allow_wide() -> bool {
    #[cfg(test)]
    return !tests::NARROW.get();
    #[cfg(not(test))]
    true
}

/// Runs `rows` over `pixels`' rows (`width` 4-byte pixels each), in bands
/// on as many of the processor's threads, `bands` at the most.
fn banded(
    pixels: &mut [u8],
    width: u32,
    height: u32,
    bands: usize,
    rows: impl Fn(Range<usize>, &mut [u8]) + Sync,
) {
    let line = width as usize * 4;
    let height = height as usize;
    let threads = std::thread::available_parallelism()
        .map_or(1, std::num::NonZero::get)
        .clamp(1, 8)
        .min(bands);
    #[cfg(test)]
    let threads = if tests::ONE_THREAD.load(std::sync::atomic::Ordering::Relaxed) {
        1
    } else {
        threads
    };
    if threads <= 1 || height < 2 * threads {
        rows(0..height, pixels);
        return;
    }
    let band = height.div_ceil(threads);
    let rows = &rows;
    std::thread::scope(|scope| {
        for (index, chunk) in pixels.chunks_mut(band * line).enumerate() {
            let first = index * band;
            let count = chunk.len() / line;
            scope.spawn(move || rows(first..first + count, chunk));
        }
    });
}

/// Draws `source`, an RGBA picture of `size` (`size.0 * 4` bytes a row),
/// scaled to `drawn` with its corner at `corner` in `target`, a BGRA
/// window `stride` bytes a row, writing only the `clip` rectangle (x, y,
/// width, height), which lies inside both. Sampled as
/// [`i420_to_rgba`] samples a picture's luma.
pub fn rgba_into_bgra(
    source: &[u8],
    size: (u32, u32),
    target: &mut [u8],
    stride: usize,
    drawn: (u32, u32),
    corner: (i32, i32),
    clip: [u32; 4],
) {
    let [clip_x, clip_y, clip_width, clip_height] = clip;
    let inner_x = (clip_x as i32 - corner.0).max(0) as u32;
    let inner_y = (clip_y as i32 - corner.1).max(0) as u32;
    let columns = inner_x..(inner_x + clip_width).min(drawn.0);
    let lines = inner_y..(inner_y + clip_height).min(drawn.1);
    if columns.is_empty() || lines.is_empty() || size.0 == 0 || size.1 == 0 {
        return;
    }
    let x = Axis::new(drawn.0, columns.clone(), size.0, size.0, 1.0);
    let y = Axis::new(drawn.1, lines.clone(), size.1, size.1, 1.0);
    let reach = x.reach.start as usize * 4..x.reach.end as usize * 4;
    let mut blended = vec![0.0f32; reach.len()];
    let first = x.reach.start;
    let row_bytes = size.0 as usize * 4;
    for (index, _) in lines.enumerate() {
        blend_rows(
            &mut blended,
            source,
            row_bytes,
            y.span(index),
            reach.clone(),
        );
        let at = (clip_y as usize + index) * stride + clip_x as usize * 4;
        let line = &mut target[at..at + columns.len() * 4];
        for (column, pixel) in line.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let mut sum = [0.0f32; 4];
            for &(at, weight) in x.span(column) {
                let at = (at - first) as usize * 4;
                for (channel, value) in sum.iter_mut().zip(&blended[at..at + 4]) {
                    *channel += weight * value;
                }
            }
            let [r, g, b, a] = sum.map(|value| byte(value / 255.0));
            *pixel = [b, g, r, a];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Set by [`timing`] to measure one thread's work.
    pub(super) static ONE_THREAD: std::sync::atomic::AtomicBool =
        std::sync::atomic::AtomicBool::new(false);

    thread_local! {
        /// Has this thread's pictures made without [`wide`].
        pub(super) static NARROW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    /// With AVX2 a picture comes out the same to the byte, at every length a
    /// pixel's run of texels has and at widths that end within a block.
    #[test]
    fn eight_pixels_at_a_time_are_the_same_to_the_byte() {
        let pictures: [(u32, u32); 5] = [(1920, 1080), (442, 958), (97, 61), (16, 16), (3, 2)];
        let drawn = |(width, height): (u32, u32)| {
            let by =
                |part: u32, of: u32| ((width * part).div_ceil(of), (height * part).div_ceil(of));
            [
                (width, height),
                (width, height.div_ceil(3)),
                by(1, 2),
                by(2, 3),
                by(5, 4),
                by(9, 5),
                by(2, 7),
                by(1, 5),
                by(1, 13),
                (1, 1),
                (203, 77),
            ]
        };
        for picture in pictures {
            let room = (picture.0 + 7, picture.1 + 3);
            let room = (room.0.next_multiple_of(2), room.1.next_multiple_of(2));
            let [y, u, v] = busy(picture, room);
            let planes = I420 {
                width: picture.0,
                height: picture.1,
                y: &y,
                u: &u,
                v: &v,
                strides: [room.0, room.0 / 2, room.0 / 2],
            };
            for (width, height) in drawn(picture) {
                for colours in [Colours::Bt601, Colours::Bt709] {
                    let make = |narrow: bool| {
                        NARROW.set(narrow);
                        let mut rgba = vec![7u8; width as usize * height as usize * 4];
                        i420_to_rgba(&planes, &mut rgba, width, height, colours);
                        NARROW.set(false);
                        rgba
                    };
                    assert!(make(true) == make(false), "{picture:?} at {width}x{height}");
                }
            }
        }
    }

    /// Discord's surface shader, as its HLSL and its renderer's CPU side
    /// work it out, in doubles: `texture` texels wide and high (the picture
    /// may fill only part of it), drawn `drawn` pixels.
    fn reference(
        planes: [(&[u8], usize); 3],
        picture: (u32, u32),
        texture: (u32, u32),
        drawn: (u32, u32),
        colours: Colours,
    ) -> Vec<u8> {
        struct Side {
            extent: f64,
            taps: u32,
            step: f64,
            offset: f64,
            luma: (f64, f64),
            chroma: (f64, f64),
        }
        // discord_surfaces.rs's per axis numbers (0x15130e792 in Discord.exe).
        let side = |picture: u32, texture: u32, drawn: u32| {
            let texture = f64::from(texture.max(1));
            let picture_f = f64::from(picture);
            let scale = if drawn > 0 {
                picture_f / f64::from(drawn)
            } else {
                1.0
            };
            let taps = ((scale * 0.5).ceil() as u32).clamp(1, 8);
            let per = scale / texture;
            let step = per / f64::from(taps);
            Side {
                extent: picture_f / texture,
                taps,
                step,
                offset: step * 0.5 - per * 0.5,
                luma: (0.5 / texture, (picture_f - 0.5) / texture),
                chroma: (
                    1.0 / texture,
                    (2.0 * f64::from(picture.div_ceil(2)) - 1.0) / texture,
                ),
            }
        };
        let sx = side(picture.0, texture.0, drawn.0);
        let sy = side(picture.1, texture.1, drawn.1);
        // A bilinear, clamped sample of a plane `width` by `height` texels.
        let sample = |(plane, stride): (&[u8], usize), width: u32, height: u32, u: f64, v: f64| {
            let x = u * f64::from(width) - 0.5;
            let y = v * f64::from(height) - 0.5;
            let (x0, y0) = (x.floor(), y.floor());
            let (fx, fy) = (x - x0, y - y0);
            let at = |x: f64, y: f64| {
                let x = (x.max(0.0) as u32).min(width - 1) as usize;
                let y = (y.max(0.0) as u32).min(height - 1) as usize;
                f64::from(plane[y * stride + x])
            };
            let top = at(x0, y0) * (1.0 - fx) + at(x0 + 1.0, y0) * fx;
            let bottom = at(x0, y0 + 1.0) * (1.0 - fx) + at(x0 + 1.0, y0 + 1.0) * fx;
            top * (1.0 - fy) + bottom * fy
        };
        let m = Matrix::of(colours);
        let mut out = vec![0u8; drawn.0 as usize * drawn.1 as usize * 4];
        let (tw, th) = texture;
        for oy in 0..drawn.1 {
            for ox in 0..drawn.0 {
                let u = sx.extent * (f64::from(ox) + 0.5) / f64::from(drawn.0);
                let v = sy.extent * (f64::from(oy) + 0.5) / f64::from(drawn.1);
                let (mut y, mut cb, mut cr) = (0.0, 0.0, 0.0);
                for j in 0..sy.taps {
                    for i in 0..sx.taps {
                        let tu = u + sx.offset + f64::from(i) * sx.step;
                        let tv = v + sy.offset + f64::from(j) * sy.step;
                        let (lu, lv) = (
                            tu.clamp(sx.luma.0, sx.luma.1),
                            tv.clamp(sy.luma.0, sy.luma.1),
                        );
                        let (cu, cv) = (
                            tu.clamp(sx.chroma.0, sx.chroma.1),
                            tv.clamp(sy.chroma.0, sy.chroma.1),
                        );
                        y += sample(planes[0], tw, th, lu, lv);
                        cb += sample(planes[1], tw / 2, th / 2, cu, cv);
                        cr += sample(planes[2], tw / 2, th / 2, cu, cv);
                    }
                }
                let n = f64::from(sx.taps * sy.taps);
                let (y, cb, cr) = (y / n, cb / n, cr / n);
                let channel = |value: f64| (value.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                let luma = f64::from(m.y) * y;
                let at = (oy as usize * drawn.0 as usize + ox as usize) * 4;
                out[at..at + 4].copy_from_slice(&[
                    channel(luma + f64::from(m.cr_r) * cr + f64::from(m.offset[0])),
                    channel(
                        luma + f64::from(m.cb_g) * cb
                            + f64::from(m.cr_g) * cr
                            + f64::from(m.offset[1]),
                    ),
                    channel(luma + f64::from(m.cb_b) * cb + f64::from(m.offset[2])),
                    255,
                ]);
            }
        }
        out
    }

    /// A busy picture: gradients, a checkerboard of single pixels, thin
    /// lines and some noise, in planes of `texture` size whose part outside
    /// the picture is garbage the sampler must never reach.
    fn busy(picture: (u32, u32), texture: (u32, u32)) -> [Vec<u8>; 3] {
        let (tw, th) = (texture.0 as usize, texture.1 as usize);
        let (pw, ph) = (picture.0 as usize, picture.1 as usize);
        let mut seed = 0x1234_5678u32;
        let mut noise = move || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed % 23) as usize
        };
        let mut y = vec![255u8; tw * th];
        for row in 0..ph {
            for column in 0..pw {
                let value = if row % 7 == 0 || column % 11 == 0 {
                    20
                } else if (row / 3 + column / 3) % 2 == 0 && column < pw / 3 {
                    if (row + column) % 2 == 0 { 235 } else { 16 }
                } else {
                    16 + (column * 200 / pw + row * 19 / ph.max(1) + noise()) % 220
                };
                y[row * tw + column] = value as u8;
            }
        }
        let (cw, ch) = (tw / 2, th / 2);
        let mut u = vec![0u8; cw * ch];
        let mut v = vec![0u8; cw * ch];
        for row in 0..ph.div_ceil(2) {
            for column in 0..pw.div_ceil(2) {
                u[row * cw + column] =
                    (40 + (column * 170 / pw.div_ceil(2).max(1)) + noise()) as u8;
                v[row * cw + column] = (230 - (row * 180 / ph.div_ceil(2).max(1)) - noise()) as u8;
            }
        }
        [y, u, v]
    }

    fn compare(picture: (u32, u32), texture: (u32, u32), drawn: (u32, u32), colours: Colours) {
        let [y, u, v] = busy(picture, texture);
        let (tw, cw) = (texture.0 as usize, texture.0 as usize / 2);
        let wanted = reference(
            [(&y, tw), (&u, cw), (&v, cw)],
            picture,
            texture,
            drawn,
            colours,
        );
        let planes = I420 {
            width: picture.0,
            height: picture.1,
            y: &y,
            u: &u,
            v: &v,
            strides: [texture.0, texture.0 / 2, texture.0 / 2],
        };
        let mut got = vec![0u8; wanted.len()];
        planes.to_rgba_as(&mut got, drawn.0, drawn.1, colours);
        let worst = got
            .iter()
            .zip(&wanted)
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap_or(0);
        let off = got.iter().zip(&wanted).filter(|(a, b)| a != b).count();
        assert!(
            worst <= 1 && off * 100 <= got.len(),
            "{picture:?} drawn at {drawn:?}: worst {worst}, {off} of {} bytes off",
            got.len()
        );
    }

    #[test]
    fn a_picture_drawn_smaller_matches_discords_shader() {
        // Less than twice smaller: one bilinear sample.
        compare((320, 180), (320, 192), (256, 144), Colours::Bt709);
        // Three times: two taps each way.
        compare((384, 216), (384, 224), (128, 72), Colours::Bt601);
        // Four times, a stream's 1440p in a small tile.
        compare((512, 288), (512, 288), (128, 72), Colours::Bt709);
        // Far smaller than eight taps cover: they spread out.
        compare((640, 360), (640, 368), (30, 17), Colours::Bt709);
        // Odd sizes, and a different scale each way.
        compare((321, 179), (322, 180), (100, 77), Colours::Bt601);
    }

    #[test]
    fn a_picture_drawn_larger_matches_discords_shader() {
        compare((160, 90), (160, 96), (430, 242), Colours::Bt709);
        compare((97, 55), (98, 56), (301, 170), Colours::Bt601);
        // Larger one way, smaller the other.
        compare((120, 200), (120, 200), (300, 60), Colours::Bt601);
    }

    #[test]
    fn a_picture_at_its_own_size_matches_discords_shader() {
        // Chroma interpolated between its samples, colours in floating
        // point: libyuv's fixed point clips BT.709's blue and showed it up
        // to 12 codes darker.
        compare((322, 180), (324, 180), (322, 180), Colours::Bt709);
        compare((322, 180), (322, 184), (322, 180), Colours::Bt601);
    }

    #[test]
    fn a_flat_picture_stays_flat_at_any_size() {
        let (y, u, v) = (
            vec![126u8; 64 * 36],
            vec![128u8; 32 * 18],
            vec![128u8; 32 * 18],
        );
        let planes = I420 {
            width: 64,
            height: 36,
            y: &y,
            u: &u,
            v: &v,
            strides: [64, 32, 32],
        };
        for (width, height) in [(7, 5), (64, 36), (200, 111)] {
            let mut rgba = vec![0u8; width * height * 4];
            i420_to_rgba(
                &planes,
                &mut rgba,
                width as u32,
                height as u32,
                Colours::Bt601,
            );
            assert!(
                rgba.as_chunks::<4>()
                    .0
                    .iter()
                    .all(|pixel| *pixel == [128, 128, 128, 255])
            );
        }
    }

    #[test]
    fn an_rgba_frame_scales_into_the_window_inside_its_clip() {
        // A 6 by 4 RGBA picture of distinct pixels, drawn at 15 by 10 with
        // its corner at (2, 1) in a 20 by 12 BGRA window, clipped to a part.
        let source: Vec<u8> = (0..24u8)
            .flat_map(|n| [n * 10, 255 - n * 10, n * 5, 255])
            .collect();
        let (stride, clip) = (20 * 4, [4, 3, 9, 6]);
        let mut target = vec![7u8; stride * 12];
        rgba_into_bgra(&source, (6, 4), &mut target, stride, (15, 10), (2, 1), clip);
        // As the luma of a picture: the reference with R, G and B as luma.
        let scaled = |channel: usize| {
            let plane: Vec<u8> = source.chunks(4).map(|pixel| pixel[channel]).collect();
            let x = Axis::new(15, 0..15, 6, 6, 1.0);
            let y = Axis::new(10, 0..10, 4, 4, 1.0);
            move |ox: usize, oy: usize| {
                let mut sum = 0.0;
                for &(row, wy) in y.span(oy) {
                    for &(column, wx) in x.span(ox) {
                        sum += wy * wx * f32::from(plane[row as usize * 6 + column as usize]);
                    }
                }
                byte(sum / 255.0)
            }
        };
        let (r, g, b) = (scaled(0), scaled(1), scaled(2));
        for row in 0..12 {
            for column in 0..20 {
                let at = row * stride + column * 4;
                let inside = (4..13).contains(&column) && (3..9).contains(&row);
                let pixel = &target[at..at + 4];
                if inside {
                    let (ox, oy) = (column - 2, row - 1);
                    assert_eq!(
                        pixel,
                        [b(ox, oy), g(ox, oy), r(ox, oy), 255],
                        "({column}, {row})"
                    );
                } else {
                    assert_eq!(pixel, [7; 4], "outside the clip ({column}, {row})");
                }
            }
        }
    }

    unsafe extern "C" {
        /// libyuv's, from BACKCORD's libwebrtc archive.
        fn ARGBScale(
            source: *const u8,
            source_stride: std::ffi::c_int,
            source_width: std::ffi::c_int,
            source_height: std::ffi::c_int,
            target: *mut u8,
            target_stride: std::ffi::c_int,
            target_width: std::ffi::c_int,
            target_height: std::ffi::c_int,
            filtering: std::ffi::c_int,
        ) -> std::ffi::c_int;
    }

    /// Times a frame each way, old and new, at the sizes a call shows:
    /// `cargo test --profile fast -p backcord-core picture_scale::tests::timing -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measurement, not a check"]
    fn timing() {
        let cases = [
            ("camera 720p in a small tile", (1280, 720), (640, 360)),
            ("camera 720p in a focused tile", (1280, 720), (1720, 968)),
            ("camera 1080p in a grid tile", (1920, 1080), (840, 472)),
            ("stream 1440p in the stage", (2560, 1440), (1720, 968)),
            (
                "stream 1440p focused full width",
                (2560, 1440),
                (3440, 1440),
            ),
            ("stream 1080p full window", (1920, 1080), (2560, 1440)),
            ("stream 4K in the stage", (3840, 2160), (1720, 968)),
        ];
        for (name, picture, drawn) in cases {
            let drawn = crate::picture::fit_shown(picture.0, picture.1, drawn, true);
            let [y, u, v] = busy(picture, picture);
            let planes = I420 {
                width: picture.0,
                height: picture.1,
                y: &y,
                u: &u,
                v: &v,
                strides: [picture.0, picture.0 / 2, picture.0 / 2],
            };
            let mut rgba = vec![0u8; drawn.0 as usize * drawn.1 as usize * 4];
            let mut scratch = vec![];
            let mut native = vec![0u8; picture.0 as usize * picture.1 as usize * 4];
            let mut window = vec![0u8; drawn.0 as usize * drawn.1 as usize * 4];
            let time = |f: &mut dyn FnMut()| {
                f();
                let start = std::time::Instant::now();
                for _ in 0..20 {
                    f();
                }
                start.elapsed().as_secs_f64() * 1000.0 / 20.0
            };
            let new =
                time(&mut || i420_to_rgba(&planes, &mut rgba, drawn.0, drawn.1, Colours::Bt709));
            // Before: libyuv's box (bilinear growing) straight to the size,
            // where it shrinks; growing, converted at its own size and then
            // stretched by the window's hook.
            let old = time(&mut || {
                if drawn.0 <= picture.0 {
                    planes.libyuv_rgba(&mut scratch, &mut rgba, drawn.0, drawn.1, Colours::Bt709);
                } else {
                    planes.libyuv_rgba(
                        &mut scratch,
                        &mut native,
                        picture.0,
                        picture.1,
                        Colours::Bt709,
                    );
                    // SAFETY: both pictures are whole, at their sizes.
                    unsafe {
                        ARGBScale(
                            native.as_ptr(),
                            (picture.0 * 4) as _,
                            picture.0 as _,
                            picture.1 as _,
                            window.as_mut_ptr(),
                            (drawn.0 * 4) as _,
                            drawn.0 as _,
                            drawn.1 as _,
                            3,
                        );
                    }
                }
            });
            NARROW.set(true);
            let narrow = time(&mut || {
                i420_to_rgba(&planes, &mut rgba, drawn.0, drawn.1, Colours::Bt709);
            });
            ONE_THREAD.store(true, std::sync::atomic::Ordering::Relaxed);
            let narrow_alone = time(&mut || {
                i420_to_rgba(&planes, &mut rgba, drawn.0, drawn.1, Colours::Bt709);
            });
            NARROW.set(false);
            let alone = time(&mut || {
                i420_to_rgba(&planes, &mut rgba, drawn.0, drawn.1, Colours::Bt709);
            });
            ONE_THREAD.store(false, std::sync::atomic::Ordering::Relaxed);
            println!(
                "{name}: {picture:?} -> {drawn:?}: before {old:.2} ms, now {new:.2} ms ({alone:.2} ms on one thread), without AVX2 {narrow:.2} ms ({narrow_alone:.2} ms)"
            );
        }
    }
}
