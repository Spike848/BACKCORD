//! Upscale, from a camera's or stream's menu: its picture drawn sharper,
//! and larger than it comes with more detail than a plain stretch.
//!
//! On the GPU ([`gpu`]) a frame drawn larger than it comes goes through
//! AMD FidelityFX Super Resolution 1.0, after a light deblocking pass:
//! EASU grows it to the size drawn, following its edges, and RCAS sharpens
//! it as it's drawn. One drawn at its size or smaller is only sharpened by
//! RCAS. On the CPU, cheaper: sharpened at its own size by an unsharp mask
//! kept within each pixel's neighbourhood (no halos), then grown with
//! Lanczos 3, kept within its nearest pixels so edges don't ring. The frame
//! is uploaded at the size it comes (`Feed::grow` off while upscaled), and
//! [`chain`] picks the passes. How strongly either sharpens is the menu's
//! Sharpness slider ([`set_sharpness`]).
//!
//! AI Upscale, the menus' other choice ([`Kind::Ai`]), runs on the GPU
//! only: a frame drawn larger than it comes is deblocked, doubled by a small
//! neural network ([`ai`]), then taken to the size drawn by EASU and
//! sharpened by RCAS as Upscale's is.

pub mod ai;
pub mod gpu;

use std::{
    cell::RefCell,
    collections::HashMap,
    sync::{
        Once,
        atomic::{AtomicU8, Ordering},
    },
};

use iced::advanced::image::{self as raster, Handle};

/// Which Upscale a camera or stream has, chosen in its menu: one at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// FidelityFX Super Resolution on the GPU, Lanczos on the CPU.
    Plain,
    /// AI Upscale: doubled by [`ai`]'s network first, on the GPU only.
    Ai,
}

/// One of Upscale's passes over a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pass {
    /// A 3 by 3 bilateral filter: a compressed frame's blocks smoothed,
    /// its edges kept, before EASU would grow them.
    Deblock,
    /// AI Upscale's network, doubling the frame's luma.
    Cnn,
    /// FSR's edge adaptive upsampling, to the size drawn.
    Easu,
    /// Lanczos 3, kept within the nearest two pixels, to the size drawn.
    Lanczos,
    /// FSR's contrast adaptive sharpening, at the size drawn.
    Rcas,
    /// An unsharp mask kept within each pixel's neighbourhood, at the
    /// frame's own size, so it draws no halo.
    Unsharp,
}

/// The passes a frame of `from` pixels drawn over `to` pixels goes
/// through, by the renderer and whether AI Upscale's network may run:
/// grown on either side, it's made at the size drawn (on the GPU deblocked
/// first, and with `ai` doubled by the network, then taken by EASU to the
/// size drawn unless that's twice its own; on the CPU sharpened first);
/// else only sharpened.
pub fn chain(from: (u32, u32), to: (u32, u32), gpu: bool, ai: bool) -> &'static [Pass] {
    let grows = to.0 > from.0 || to.1 > from.1;
    match (grows, gpu, ai) {
        (true, true, true) if to == (from.0 * 2, from.1 * 2) => {
            &[Pass::Deblock, Pass::Cnn, Pass::Rcas]
        }
        (true, true, true) => &[Pass::Deblock, Pass::Cnn, Pass::Easu, Pass::Rcas],
        (true, true, false) => &[Pass::Deblock, Pass::Easu, Pass::Rcas],
        (true, false, _) => &[Pass::Unsharp, Pass::Lanczos],
        (false, true, _) => &[Pass::Rcas],
        (false, false, _) => &[Pass::Unsharp],
    }
}

/// Says once in the log which passes Upscale runs, the first time each
/// kind of chain is used.
fn log_chain(passes: &'static [Pass], gpu: bool) {
    static LOGGED: [Once; 6] = [const { Once::new() }; 6];
    let ai = passes.contains(&Pass::Cnn);
    let which = usize::from(gpu) * 3 + if ai { 2 } else { usize::from(passes.len() > 1) };
    LOGGED[which].call_once(|| {
        tracing::info!(
            renderer = if gpu { "wgpu" } else { "tiny-skia" },
            ?passes,
            "{}",
            if ai {
                "AI Upscale: drawing through ArtCNN C4F16 and FidelityFX Super Resolution 1.0's passes"
            } else {
                "Upscale: drawing through FidelityFX Super Resolution 1.0's passes"
            }
        );
    });
}

/// The Sharpness slider's value unless it's been moved, in percent.
pub const DEFAULT_SHARPNESS: u8 = 75;

static SHARPNESS: AtomicU8 = AtomicU8::new(DEFAULT_SHARPNESS);

/// The Sharpness slider's most, in percent: past 100, FSR's sharpening
/// at its most is no longer all; the GPU adds clarity (each pixel's detail
/// against its neighbours two pixels out, pushed further), the CPU's
/// unsharp mask goes up to twice as far. At 100 the picture changed too
/// little to see on a 720p video.
pub const MOST_SHARPNESS: u8 = 200;

/// How strongly Upscale sharpens, in percent (0 to [`MOST_SHARPNESS`]);
/// every upscaled picture follows it from its next frame drawn.
pub fn set_sharpness(percent: u8) {
    SHARPNESS.store(percent.min(MOST_SHARPNESS), Ordering::Relaxed);
}

pub fn sharpness() -> u8 {
    SHARPNESS.load(Ordering::Relaxed)
}

/// How strongly to sharpen, 0 to 2: past 1, clarity too.
fn amount() -> f32 {
    f32::from(sharpness()) / 100.0
}

// ---------------------------------------------------------------------------
// On the CPU

/// The largest picture the CPU's Upscale makes, in pixels.
const CPU_MOST: (u32, u32) = (2560, 1440);

/// An upscaled source's last picture: the frame it was made from, the size
/// and sharpness it was made at, and it.
type Made = (raster::Id, (u32, u32), u8, Handle);

thread_local! {
    /// Each upscaled source's last picture, so each frame is made once.
    static MADE: RefCell<HashMap<String, Made>> = Default::default();
}

/// Lets go of the pictures of sources no longer upscaled.
pub fn keep_upscaled(upscaled: &HashMap<String, Kind>) {
    MADE.with_borrow_mut(|kept| kept.retain(|key, _| upscaled.contains_key(key)));
}

/// On the CPU, `handle`, a frame of `size` from the source `key`, drawn
/// over `to` pixels: sharpened and grown to `to` (at most [`CPU_MOST`],
/// keeping its shape) by Lanczos 3, or only sharpened when it isn't drawn
/// larger. In the window's format, premultiplied BGRA, for
/// the renderer to draw one to one. None when its pixels can't be read.
pub fn cpu(key: &str, handle: &Handle, size: (u32, u32), to: (u32, u32)) -> Option<Handle> {
    let Handle::Rgba { id, pixels, .. } = handle else {
        return None;
    };
    let (width, height) = size;
    if width == 0 || height == 0 || pixels.len() < width as usize * height as usize * 4 {
        return None;
    }
    let shrink = f64::min(
        1.0,
        f64::min(
            f64::from(CPU_MOST.0) / f64::from(to.0.max(1)),
            f64::from(CPU_MOST.1) / f64::from(to.1.max(1)),
        ),
    );
    let to = (
        ((f64::from(to.0) * shrink) as u32).max(1),
        ((f64::from(to.1) * shrink) as u32).max(1),
    );
    let passes = chain(size, to, false, false);
    log_chain(passes, false);
    let to = if passes.contains(&Pass::Lanczos) {
        to
    } else {
        size
    };
    let sharpness = sharpness();
    if let Some(made) = MADE.with_borrow(|made| {
        made.get(key)
            .filter(|(from, at, sharp, _)| from == id && *at == to && *sharp == sharpness)
            .map(|(.., made)| made.clone())
    }) {
        return Some(made);
    }
    let pixels = &pixels[..width as usize * height as usize * 4];
    // Sharpened at its own size, where the mask's neighbours are the
    // frame's own pixels, then grown: the window's BGRA comes out of the
    // last.
    let grows = to != size;
    let mut sharp = vec![0_u8; pixels.len()];
    sharpen(pixels, size, amount(), &mut sharp, !grows);
    let out = if grows {
        lanczos(&sharp, size, to, true)
    } else {
        sharp
    };
    let made = Handle::from_rgba(to.0, to.1, out);
    MADE.with_borrow_mut(|kept| {
        kept.insert(key.to_owned(), (*id, to, sharpness, made.clone()));
    });
    Some(made)
}

/// Runs `each` over `target`'s rows of `stride` bytes in bands, one per
/// thread (up to 8), with the band's first row.
fn in_bands(target: &mut [u8], stride: usize, each: impl Fn(usize, &mut [u8]) + Sync) {
    let rows = target.len() / stride.max(1);
    if rows == 0 {
        return;
    }
    let threads = std::thread::available_parallelism()
        .map_or(1, std::num::NonZero::get)
        .clamp(1, 8);
    let band = rows.div_ceil(threads).max(1);
    let each = &each;
    std::thread::scope(|scope| {
        for (index, rows) in target.chunks_mut(band * stride).enumerate() {
            scope.spawn(move || each(index * band, rows));
        }
    });
}

/// Lanczos 3's taps for growing `from` samples to `to`: for each output
/// sample, where its six source samples start in a line padded with three
/// copies of its end samples at each end, their weights in 1/16384ths, and
/// its two nearest, which it's kept between, in the padded line too.
fn lanczos_taps(from: usize, to: usize) -> Vec<(usize, [i32; 6], [usize; 2])> {
    let sinc = |x: f64| {
        if x.abs() < 1e-9 {
            1.0
        } else {
            let px = std::f64::consts::PI * x;
            px.sin() / px
        }
    };
    // In the padded line, sample `at` is at `at + 3`, clamped to its padding.
    let padded = |at: isize| (at + 3).clamp(0, from as isize + 5) as usize;
    (0..to)
        .map(|out| {
            let centre = (out as f64 + 0.5) * from as f64 / to as f64 - 0.5;
            let first = (centre.floor() as isize - 2).clamp(-3, from as isize - 3);
            let mut weights = [0.0; 6];
            for (tap, weight) in weights.iter_mut().enumerate() {
                let x = centre - (first + tap as isize) as f64;
                *weight = if x.abs() < 3.0 {
                    sinc(x) * sinc(x / 3.0)
                } else {
                    0.0
                };
            }
            let sum: f64 = weights.iter().sum();
            let mut fixed = weights.map(|weight| (weight / sum * 16384.0).round() as i32);
            // Rounding's remainder on the largest, so a flat picture stays.
            let off = 16384 - fixed.iter().sum::<i32>();
            let largest = (0..6).max_by_key(|&tap| fixed[tap]).unwrap_or(2);
            fixed[largest] += off;
            let near = (centre.floor() as isize).clamp(-1, from as isize - 1);
            (
                padded(first),
                fixed,
                [
                    padded(near.max(0)),
                    padded((near + 1).min(from as isize - 1)),
                ],
            )
        })
        .collect()
}

/// `pixels`, RGBA of `size`, grown to `to` by Lanczos 3, a row then a
/// column at a time, each sample kept between its two nearest so edges
/// don't ring. The fourth byte comes out opaque; red and blue swap places
/// where `bgra`.
fn lanczos(pixels: &[u8], size: (u32, u32), to: (u32, u32), bgra: bool) -> Vec<u8> {
    let (width, height) = (size.0 as usize, size.1 as usize);
    let (out_width, out_height) = (to.0 as usize, to.1 as usize);
    let across = lanczos_taps(width, out_width);
    let down = lanczos_taps(height, out_height);
    // Rows first: `height` rows of `out_width`. Each source row is padded
    // with its end pixels, so every output pixel's six taps lie side by
    // side.
    let mut wide = vec![0_u8; out_width * height * 4];
    in_bands(&mut wide, out_width * 4, |first, rows| {
        let mut padded = vec![0_u8; (width + 6) * 4];
        for (offset, row) in rows.chunks_exact_mut(out_width * 4).enumerate() {
            let line = &pixels[(first + offset) * width * 4..][..width * 4];
            padded[12..12 + width * 4].copy_from_slice(line);
            for pad in 0..3 {
                padded.copy_within(12..16, pad * 4);
                let end = (width + 3 + pad) * 4;
                padded.copy_within((width + 2) * 4..(width + 3) * 4, end);
            }
            for (out, (start, weights, near)) in row.chunks_exact_mut(4).zip(&across) {
                let Some(taps) = padded.get(start * 4..start * 4 + 24) else {
                    continue;
                };
                // All four bytes at once, so it vectorizes.
                let mut sum = [8192_i32; 4];
                for (tap, weight) in weights.iter().enumerate() {
                    for (channel, sum) in sum.iter_mut().enumerate() {
                        *sum += i32::from(taps[tap * 4 + channel]) * weight;
                    }
                }
                let (a, b) = (&padded[near[0] * 4..][..4], &padded[near[1] * 4..][..4]);
                for channel in 0..3 {
                    let to = if bgra { 2 - channel } else { channel };
                    out[to] = (sum[channel] >> 14).clamp(
                        i32::from(a[channel].min(b[channel])),
                        i32::from(a[channel].max(b[channel])),
                    ) as u8;
                }
                out[3] = 255;
            }
        }
    });
    let mut grown = vec![0_u8; out_width * out_height * 4];
    let stride = out_width * 4;
    let wide = &wide;
    in_bands(&mut grown, stride, |first, rows| {
        for (offset, row) in rows.chunks_exact_mut(stride).enumerate() {
            let (start, weights, near) = &down[first + offset];
            // Unpadded: the taps' rows, clamped at the ends.
            let line = |tap: usize| {
                let at = (start + tap).saturating_sub(3).min(height - 1);
                &wide[at * stride..][..stride]
            };
            // Each as long as the row, so the loop vectorizes.
            let length = row.len();
            let lines = [0, 1, 2, 3, 4, 5].map(|tap| &line(tap)[..length]);
            let (a, b) = (
                &line(near[0] - start)[..length],
                &line(near[1] - start)[..length],
            );
            for at in 0..length {
                let mut sum = 8192;
                for (line, weight) in lines.iter().zip(weights) {
                    sum += i32::from(line[at]) * weight;
                }
                let (low, high) = (a[at].min(b[at]), a[at].max(b[at]));
                row[at] = (sum >> 14).clamp(i32::from(low), i32::from(high)) as u8;
            }
        }
    });
    grown
}

/// `pixels`, RGBA of `size`, sharpened by an unsharp mask kept within each
/// pixel's 3 by 3 neighbourhood, into `out`, opaque, red and blue swapped
/// where `bgra`: each byte moves away from its neighbourhood's average by
/// `amount` times 1.5 of the difference, but no further than the
/// neighbourhood's darkest or lightest, so an edge steepens without the
/// halo a plain unsharp mask draws beside it. The edge pixels stay.
fn sharpen(pixels: &[u8], size: (u32, u32), amount: f32, out: &mut [u8], bgra: bool) {
    let (width, height) = (size.0 as usize, size.1 as usize);
    let stride = width * 4;
    // In 144ths: 1.5 at 100%, 3 at the most, over the 9 pixels' sum.
    let strength = (amount.clamp(0.0, 2.0) * 24.0).round() as i32;
    in_bands(out, stride, |first, rows| {
        for (offset, row) in rows.chunks_exact_mut(stride).enumerate() {
            let y = first + offset;
            let line = |y: usize| &pixels[y * stride..][..stride];
            let (up, here, down) = (
                line(y.saturating_sub(1)),
                line(y),
                line((y + 1).min(height - 1)),
            );
            row.copy_from_slice(here);
            if width >= 3 {
                // Each byte between the first and last pixel, with its
                // eight neighbours' bytes side by side, so it vectorizes.
                let inner = stride - 8;
                fn parts(line: &[u8], inner: usize) -> [&[u8]; 3] {
                    [&line[..inner], &line[4..4 + inner], &line[8..8 + inner]]
                }
                let [up_left, up_middle, up_right] = parts(up, inner);
                let [left, middle, right] = parts(here, inner);
                let [down_left, down_middle, down_right] = parts(down, inner);
                for (at, out) in row[4..4 + inner].iter_mut().enumerate() {
                    let around = [
                        up_left[at],
                        up_middle[at],
                        up_right[at],
                        left[at],
                        right[at],
                        down_left[at],
                        down_middle[at],
                        down_right[at],
                    ];
                    let centre = middle[at];
                    let mut sum = i32::from(centre);
                    let (mut low, mut high) = (centre, centre);
                    for value in around {
                        sum += i32::from(value);
                        low = low.min(value);
                        high = high.max(value);
                    }
                    let centre = i32::from(centre);
                    let moved = centre + (strength * (9 * centre - sum)) / 144;
                    *out = moved.clamp(i32::from(low), i32::from(high)) as u8;
                }
            }
            for pixel in row.chunks_exact_mut(4) {
                pixel[3] = 255;
                if bgra {
                    pixel.swap(0, 2);
                }
            }
        }
    });
}

#[cfg(test)]
mod tests;
