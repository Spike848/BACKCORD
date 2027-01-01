//! Pictures made smaller by averaging, pixel for pixel as `image`'s
//! `thumbnail` makes them between [`super::premultiply`] and
//! [`super::unpremultiply`], in about two fifths of the time: a row of the
//! source is added up at a time, with nothing asked for each pixel, and one
//! that's opaque isn't multiplied by its alpha. With AVX2 (`wide.rs`) it
//! takes a fraction of that again.

#[cfg(target_arch = "x86_64")]
mod wide;

/// The pixels that go into each one of a side: its first, and past its last.
type Windows<'a> = &'a [(usize, usize)];

/// Which of `from` pixels each of `to` averages; none when one would have no
/// whole pixel of its own, which `thumbnail` mixes from two.
fn windows(from: u32, to: u32) -> Option<Vec<(usize, usize)>> {
    let ratio = from as f32 / to as f32;
    (0..to)
        .map(|at| {
            let start = at as f32 * ratio;
            let first = (start.ceil() as u32).min(from - 1);
            let end = ((start + ratio).ceil() as u32).clamp(first, from);
            (first < end).then_some((first as usize, end as usize))
        })
        .collect()
}

/// `pixels`, of `N` bytes each (straight RGB or RGBA) and `from` in size, as
/// straight RGBA at `to`, averaged premultiplied; none where [`windows`] has
/// none, or the sizes don't fit.
pub(super) fn averaged<const N: usize>(
    pixels: &[u8],
    from: (u32, u32),
    to: (u32, u32),
) -> Option<Vec<u8>> {
    let (width, height) = (to.0 as usize, to.1 as usize);
    let wide = from.0 as usize;
    if width == 0 || height == 0 || from.0 < to.0 || from.1 < to.1 {
        return None;
    }
    let (across, down) = (windows(from.0, to.0)?, windows(from.1, to.1)?);
    let pixels = pixels.as_chunks::<N>().0;
    if pixels.len() < wide * from.1 as usize {
        return None;
    }
    let mut out = vec![0; width * height * 4];
    #[cfg(target_arch = "x86_64")]
    if wide::averages(pixels, wide, (&across, &down), &mut out) {
        return Some(out);
    }
    one_by_one(pixels, wide, (&across, &down), &mut out);
    Some(out)
}

/// `pixels`, `wide` a row, averaged by the windows across and down into `out`.
fn one_by_one<const N: usize>(
    pixels: &[[u8; N]],
    wide: usize,
    (across, down): (Windows<'_>, Windows<'_>),
    out: &mut [u8],
) {
    let width = across.len();
    let mut sums = vec![[0u32; 4]; width];
    for (&(top, bottom), out) in down.iter().zip(out.chunks_exact_mut(width * 4)) {
        sums.fill([0; 4]);
        for row in pixels[top * wide..bottom * wide].chunks_exact(wide) {
            add_row(row, across, &mut sums);
        }
        for ((&(first, end), sum), out) in across.iter().zip(&sums).zip(out.as_chunks_mut::<4>().0)
        {
            let count = ((end - first) * (bottom - top)) as u32;
            *out = straight(sum.map(|sum| (sum + count / 2) / count));
        }
    }
}

/// A premultiplied pixel as a straight one.
fn straight(pixel: [u32; 4]) -> [u8; 4] {
    let alpha = pixel[3];
    let straight = |value: u32| match alpha {
        0 => 0,
        255 => value as u8,
        _ => ((value * 255 + alpha / 2) / alpha).min(255) as u8,
    };
    [
        straight(pixel[0]),
        straight(pixel[1]),
        straight(pixel[2]),
        alpha as u8,
    ]
}

/// Adds the pixels each of `sums` has `across` a row, premultiplied.
fn add_row<const N: usize>(row: &[[u8; N]], across: &[(usize, usize)], sums: &mut [[u32; 4]]) {
    let mut least = 255;
    if N == 4 {
        for pixel in row {
            least = least.min(pixel[3]);
        }
    }
    for (&(first, end), sum) in across.iter().zip(sums) {
        if least == 255 {
            for pixel in &row[first..end] {
                for channel in 0..N {
                    sum[channel] += u32::from(pixel[channel]);
                }
            }
            if N == 3 {
                sum[3] += 255 * (end - first) as u32;
            }
            continue;
        }
        for pixel in &row[first..end] {
            let alpha = u32::from(pixel[3]);
            for channel in 0..3 {
                // Over 255, to the nearest: exact for all there are.
                let value = u32::from(pixel[channel]) * alpha + 127;
                sum[channel] += (value + 1 + (value >> 8)) >> 8;
            }
            sum[3] += alpha;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::averaged;
    use crate::chat::{premultiply, unpremultiply};

    /// Bytes with no order to them, always the same ones.
    fn noise(length: usize) -> Vec<u8> {
        let mut state = 7u32;
        (0..length)
            .map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (state >> 24) as u8
            })
            .collect()
    }

    /// Every size comes out as `image` makes it, to the byte: opaque, clear
    /// in parts, and see-through.
    #[test]
    fn pictures_come_out_as_image_makes_them() {
        for from in [(128, 128), (400, 297), (17, 9), (498, 280), (33, 40)] {
            for to in [
                (1, 1),
                (16, 9),
                (17, 9),
                (12, 8),
                (33, 33),
                (100, 74),
                (90, 280),
            ] {
                if to.0 > from.0 || to.1 > from.1 {
                    continue;
                }
                let length = (from.0 * from.1) as usize;
                let rgb = image::RgbImage::from_raw(from.0, from.1, noise(length * 3)).unwrap();
                let expected =
                    image::DynamicImage::ImageRgb8(image::imageops::thumbnail(&rgb, to.0, to.1));
                let made = averaged::<3>(&rgb, from, to).expect("whole pixels");
                assert!(
                    made == expected.into_rgba8().into_raw(),
                    "{from:?} to {to:?}"
                );
                let mixed = noise(length * 4);
                let mut parted = mixed.clone();
                for pixel in parted.chunks_exact_mut(4) {
                    pixel[3] = match pixel[3] {
                        0..90 => 0,
                        90..170 => 255,
                        alpha => alpha,
                    };
                }
                for rgba in [mixed, parted] {
                    let mut kept =
                        image::RgbaImage::from_raw(from.0, from.1, rgba.clone()).unwrap();
                    premultiply(&mut kept);
                    let mut expected = image::imageops::thumbnail(&kept, to.0, to.1);
                    unpremultiply(&mut expected);
                    let made = averaged::<4>(&rgba, from, to).expect("whole pixels");
                    assert!(made == expected.into_raw(), "{from:?} to {to:?}");
                }
            }
        }
    }

    /// Without AVX2 they come out the same, also where more rows go into one
    /// than the wide sums have room for.
    #[test]
    fn one_by_one_and_wide_are_the_same() {
        fn same<const N: usize>(pixels: &[u8], from: (u32, u32), to: (u32, u32)) {
            let windows = |from, to| super::windows(from, to).expect("whole pixels");
            let (across, down) = (windows(from.0, to.0), windows(from.1, to.1));
            let mut out = vec![0; (to.0 * to.1 * 4) as usize];
            let pixels_of = pixels.as_chunks::<N>().0;
            super::one_by_one(pixels_of, from.0 as usize, (&across, &down), &mut out);
            assert!(
                averaged::<N>(pixels, from, to) == Some(out),
                "{from:?} to {to:?}"
            );
        }
        for (from, to) in [
            ((163, 97), (48, 29)),
            ((64, 2000), (9, 3)),
            ((5000, 7), (1, 2)),
            ((31, 31), (30, 30)),
        ] {
            let mut pixels = noise((from.0 * from.1 * 4) as usize);
            same::<3>(&pixels[..(from.0 * from.1 * 3) as usize], from, to);
            same::<4>(&pixels, from, to);
            // Every kind of run of eight: opaque, clear and both.
            for (at, pixel) in pixels.chunks_exact_mut(4).enumerate() {
                if at / 16 % 3 < 2 {
                    pixel[3] = [0, 255][at / 16 % 3];
                }
            }
            same::<4>(&pixels, from, to);
        }
    }

    /// Run it optimized, alone: `cargo test --release averaged_costs --
    /// --ignored --nocapture`. `fast` splits the code in too many parts for
    /// the vectors' small steps to go in one another: three times slower.
    #[test]
    #[cfg(target_arch = "x86_64")]
    #[ignore = "measures time, for a quiet machine"]
    fn averaged_costs() {
        for (from, to) in [
            ((320, 320), (160, 160)),
            ((498, 280), (400, 225)),
            ((128, 128), (48, 48)),
        ] {
            let (across, down) = (
                super::windows(from.0, to.0).unwrap(),
                super::windows(from.1, to.1).unwrap(),
            );
            let mut pixels = noise((from.0 * from.1 * 4) as usize);
            for opaque in [false, true] {
                if opaque {
                    pixels.chunks_exact_mut(4).for_each(|pixel| pixel[3] = 255);
                }
                let mut out = vec![0; (to.0 * to.1 * 4) as usize];
                let time = |run: &mut dyn FnMut()| {
                    let mut times: Vec<_> = (0..200)
                        .map(|_| {
                            let started = std::time::Instant::now();
                            run();
                            started.elapsed()
                        })
                        .collect();
                    times.sort();
                    times[100]
                };
                let before = time(&mut || {
                    let pixels = pixels.as_chunks::<4>().0;
                    super::one_by_one(pixels, from.0 as usize, (&across, &down), &mut out);
                });
                let after = time(&mut || {
                    let pixels = pixels.as_chunks::<4>().0;
                    let wide = from.0 as usize;
                    assert!(super::wide::averages(
                        pixels,
                        wide,
                        (&across, &down),
                        &mut out
                    ));
                });
                eprintln!("{from:?} to {to:?}, opaque {opaque}: {before:?} -> {after:?}");
            }
        }
    }

    /// A picture that isn't made smaller, or has no pixels, is left to
    /// `image`.
    #[test]
    fn other_sizes_are_left_alone() {
        assert_eq!(averaged::<4>(&noise(64), (4, 4), (5, 4)), None);
        assert_eq!(averaged::<4>(&noise(64), (4, 4), (0, 4)), None);
        assert_eq!(averaged::<4>(&noise(60), (4, 4), (2, 2)), None, "cut short");
    }
}
