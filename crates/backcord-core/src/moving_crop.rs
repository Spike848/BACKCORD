//! A moving avatar or banner cut to the part framed before it's sent, as
//! Discord's cropper does: a GIF, an animated PNG or a WebP, made into a GIF
//! of that part with all its frames and their times. Pixels that stay as they
//! were go as see-through, so a still ground is written once; and one too
//! large to send is made again smaller rather than lose frames.

use std::borrow::Cow;

use image::RgbaImage;

/// How many times it's made again, smaller, to come under the limit.
const TRIES: usize = 6;
/// The most colours a frame's palette is chosen from: with more, the closest
/// count as one.
const MANY: usize = 1 << 15;

/// A frame ready for the encoder.
struct Cut {
    image: RgbaImage,
    /// In hundredths of a second.
    delay: u16,
    dispose: gif::DisposalMethod,
}

/// Whether the picture in `data` moves and [`cut`] can read it: not one that
/// says it does with a single frame, whose second is broken, or an animated
/// PNG of 16 bits a colour, which the image crate reads only still.
pub fn moves(data: &[u8]) -> bool {
    crate::chat::moving_frames(data)
        .is_some_and(|(_, _, mut frames)| (0..2).all(|_| matches!(frames.next(), Some(Ok(_)))))
}

/// The `part` (left, top, width and height) of each frame of the moving
/// picture in `data`, at most `most` pixels wide and `limit` bytes in all;
/// none for a still, or one that can't be read or made small enough. It may
/// take seconds: not for the window's thread.
pub fn cut(data: &[u8], part: (u32, u32, u32, u32), most: u32, limit: usize) -> Option<Vec<u8>> {
    let (left, top, width, height) = part;
    let (size, _, _) = crate::chat::moving_frames(data)?;
    let within = |start: u32, length: u32, whole: u32| {
        length > 0 && start.checked_add(length).is_some_and(|end| end <= whole)
    };
    if !within(left, width, size.0) || !within(top, height, size.1) {
        return None;
    }
    // The whole of a GIF goes as it is: writing it again gains nothing.
    if part == (0, 0, size.0, size.1)
        && width <= most
        && data.len() <= limit
        && data.starts_with(b"GIF")
    {
        return Some(data.to_vec());
    }
    let mut wide = width.min(most.max(1));
    for _ in 0..TRIES {
        let tall = (f64::from(height) * f64::from(wide) / f64::from(width)).round() as u32;
        match write(data, part, (wide, tall.max(1)), limit)? {
            Ok(file) => return Some(file),
            // Its bytes go about as its pixels do.
            Err(over) => {
                let share = (1.0 / over).sqrt() * 0.92;
                wide = ((f64::from(wide) * share) as u32).max(1);
            }
        }
    }
    None
}

/// The GIF at `size`, or how many times over `limit` it would come out.
fn write(
    data: &[u8],
    (left, top, width, height): (u32, u32, u32, u32),
    size: (u32, u32),
    limit: usize,
) -> Option<Result<Vec<u8>, f64>> {
    let (_, delays, frames) = crate::chat::moving_frames(data)?;
    let sides = (u16::try_from(size.0).ok()?, u16::try_from(size.1).ok()?);
    let mut encoder = gif::Encoder::new(Vec::new(), sides.0, sides.1, &[]).ok()?;
    encoder.set_repeat(gif::Repeat::Infinite).ok()?;
    let threads = std::thread::available_parallelism().map_or(2, |count| count.get().min(8));
    let times = paced(&delays);
    let total = times.iter().flatten().count();
    let mut frames = frames
        .map_while(Result::ok)
        .zip(times)
        .filter_map(|(frame, time)| Some((frame, time?)))
        .map(|(frame, time)| {
            let part =
                image::imageops::crop_imm(frame.buffer(), left, top, width, height).to_image();
            let small = crate::chat::shrink(part, size.0, size.1);
            let mut image = RgbaImage::from_raw(size.0, size.1, small)?;
            crate::gif_converter::clear_faint(&mut image);
            Some((image, time))
        })
        .map_while(|cut| cut);
    let mut held = frames.next()?;
    // What stands on the canvas before the frame held; none when it's clear.
    let mut before: Option<RgbaImage> = None;
    let mut done = 0;
    let mut last = false;
    while !last {
        let mut batch = Vec::with_capacity(threads);
        while batch.len() < threads && !last {
            let next = frames.next();
            // A frame is taken off before one that's clear where it's solid.
            let clears = next
                .as_ref()
                .is_some_and(|(next, _)| uncovers(&held.0, next));
            batch.push(Cut {
                image: changed(&held.0, before.as_ref()).into_owned(),
                delay: held.1,
                dispose: if clears {
                    gif::DisposalMethod::Background
                } else {
                    gif::DisposalMethod::Keep
                },
            });
            match next {
                Some(next) => {
                    let shown = std::mem::replace(&mut held, next).0;
                    before = (!clears).then_some(shown);
                }
                None => last = true,
            }
        }
        done += batch.len();
        for frame in in_colours(batch, sides)? {
            encoder.write_lzw_pre_encoded_frame(&frame).ok()?;
        }
        let bytes = encoder.get_ref().len();
        if bytes > limit {
            let whole = bytes as f64 * total.max(done) as f64 / done as f64;
            return Some(Err(whole / limit as f64));
        }
    }
    let file = encoder.into_inner().ok()?;
    Some(if file.len() > limit {
        Err(file.len() as f64 / limit as f64)
    } else {
        Ok(file)
    })
}

/// How long each frame shows, in hundredths of a second as a GIF counts, so
/// that they play as long as `delays` in all. None shows for less than two,
/// as browsers slow one of 10 ms down to 100: of frames faster than that,
/// some are left out (none).
fn paced(delays: &[u32]) -> Vec<Option<u16>> {
    // How far the GIF is ahead of the picture, in milliseconds.
    let mut ahead = 0;
    let time = |(index, millis): (usize, &u32)| {
        let due = i64::from(*millis) - ahead;
        if index > 0 && due <= 0 {
            ahead = -due;
            return None;
        }
        let shown = due.max(20) / 10;
        ahead = shown * 10 - due;
        Some(u16::try_from(shown).unwrap_or(u16::MAX))
    };
    delays.iter().enumerate().map(time).collect()
}

/// Whether `next` is see-through somewhere `shown` isn't.
fn uncovers(shown: &RgbaImage, next: &RgbaImage) -> bool {
    shown
        .pixels()
        .zip(next.pixels())
        .any(|(shown, next)| shown[3] != 0 && next[3] == 0)
}

/// `image` with what stands `before` it already left see-through.
fn changed<'a>(image: &'a RgbaImage, before: Option<&RgbaImage>) -> Cow<'a, RgbaImage> {
    let Some(before) = before else {
        return Cow::Borrowed(image);
    };
    let mut image = image.clone();
    for (pixel, before) in image.pixels_mut().zip(before.pixels()) {
        if pixel == before {
            pixel.0 = [0; 4];
        }
    }
    Cow::Owned(image)
}

/// Each frame in at most 256 colours of its own and packed, one thread each:
/// it's most of the work.
fn in_colours(batch: Vec<Cut>, (width, height): (u16, u16)) -> Option<Vec<gif::Frame<'static>>> {
    let made = |cut: Cut| {
        let (palette, pixels, clear) = indexed(&cut.image);
        let mut frame = gif::Frame::from_palette_pixels(width, height, pixels, palette, clear);
        frame.delay = cut.delay;
        frame.dispose = cut.dispose;
        frame.make_lzw_pre_encoded();
        frame
    };
    std::thread::scope(|scope| {
        // All of them begin before any is waited for.
        let mut threads = Vec::with_capacity(batch.len());
        for cut in batch {
            threads.push(scope.spawn(move || made(cut)));
        }
        // One missing would leave the next drawn over the wrong picture.
        threads
            .into_iter()
            .map(|thread| thread.join().ok())
            .collect()
    })
}

/// One of an image's colours, or a few close ones: their mean, how many
/// pixels have it, and its place in the list of them.
struct Shade {
    colour: [f64; 3],
    pixels: f64,
    place: usize,
}

/// `image`'s palette, each pixel's place in it, and the clear ones' if it
/// has any. The clear place is no colour's, and only what's solid counts for
/// the palette: the gif crate's own way (NeuQuant) learns from the clear
/// pixels too, and a frame that's mostly clear, as one that changes little
/// is, came out in the wrong colours. As many colours as fit stay exact.
fn indexed(image: &RgbaImage) -> (Vec<u8>, Vec<u8>, Option<u8>) {
    let solid = |pixel: &image::Rgba<u8>| {
        let [red, green, blue, alpha] = pixel.0;
        (alpha != 0).then(|| u32::from_be_bytes([0, red, green, blue]))
    };
    let mut colours: Vec<u32> = image.pixels().filter_map(solid).collect();
    let clear = colours.len() < image.pixels().len();
    colours.sort_unstable();
    colours.dedup();
    // Each colour without its lowest bits, until there are few enough.
    let mut mask = 0x00ff_ffff;
    while colours.len() > MANY {
        mask = (mask << 1) & 0x00fe_fefe;
        for colour in &mut colours {
            *colour &= mask;
        }
        colours.sort_unstable();
        colours.dedup();
    }

    let mut sums = vec![[0u64; 4]; colours.len()];
    let mut last = (None, 0);
    let places: Vec<Option<u16>> = image
        .pixels()
        .map(|pixel| {
            let colour = solid(pixel)? & mask;
            // Pixels side by side are often the same.
            if last.0 != Some(colour) {
                last = (Some(colour), colours.binary_search(&colour).ok()?);
            }
            let sum = &mut sums[last.1];
            for (sum, value) in sum.iter_mut().zip([pixel[0], pixel[1], pixel[2], 1]) {
                *sum += u64::from(value);
            }
            u16::try_from(last.1).ok()
        })
        .collect();
    let mut shades: Vec<Shade> = sums
        .into_iter()
        .enumerate()
        .map(|(place, [red, green, blue, pixels])| {
            let pixels = pixels as f64;
            Shade {
                colour: [red, green, blue].map(|sum| sum as f64 / pixels),
                pixels,
                place,
            }
        })
        .collect();

    let palette = palette(&mut shades, 256 - usize::from(clear));
    let mut nearest = vec![0; shades.len()];
    for shade in &shades {
        let far = |colour: &[u8; 3]| -> f64 {
            let apart = |axis: usize| f64::from(colour[axis]) - shade.colour[axis];
            (0..3).map(|axis| apart(axis) * apart(axis)).sum()
        };
        let mut best = f64::MAX;
        for (index, colour) in (0..=u8::MAX).zip(&palette) {
            let far = far(colour);
            if far < best {
                best = far;
                nearest[shade.place] = index;
            }
        }
    }
    let mut palette = palette.concat();
    let clear = clear.then(|| {
        let index = (palette.len() / 3) as u8;
        palette.extend([0; 3]);
        index
    });
    let pixels = places
        .into_iter()
        .map(|place| place.map_or(clear.unwrap_or(0), |place| nearest[usize::from(place)]))
        .collect();
    (palette, pixels, clear)
}

/// Shades that get one colour of the palette, unless they're split.
struct Group<'a> {
    shades: &'a mut [Shade],
    mean: [f64; 3],
    /// Of red, green and blue, the one they differ most in, and how much,
    /// each pixel counted.
    axis: usize,
    spread: f64,
}

impl<'a> Group<'a> {
    fn of(shades: &'a mut [Shade]) -> Self {
        let pixels: f64 = shades.iter().map(|shade| shade.pixels).sum();
        let mean = [0, 1, 2].map(|axis: usize| {
            let sum = |shade: &Shade| shade.colour[axis] * shade.pixels;
            shades.iter().map(sum).sum::<f64>() / pixels
        });
        let mut group = Self {
            shades,
            mean,
            axis: 0,
            spread: 0.0,
        };
        // One alone can't be split, whatever rounding makes of its mean.
        if group.shades.len() > 1 {
            for (axis, mean) in mean.into_iter().enumerate() {
                let apart = |shade: &Shade| (shade.colour[axis] - mean).powi(2) * shade.pixels;
                let spread: f64 = group.shades.iter().map(apart).sum();
                if spread > group.spread {
                    (group.axis, group.spread) = (axis, spread);
                }
            }
        }
        group
    }

    /// Those below the mean, and the others.
    fn split(self) -> (Self, Self) {
        let Self {
            shades, mean, axis, ..
        } = self;
        let mut below = 0;
        for at in 0..shades.len() {
            if shades[at].colour[axis] < mean[axis] {
                shades.swap(at, below);
                below += 1;
            }
        }
        let (below, others) = shades.split_at_mut(below);
        (Self::of(below), Self::of(others))
    }
}

/// At most `most` colours for `shades`: the group that differs most is split
/// in two until there are as many, or each shade has its own.
fn palette(shades: &mut [Shade], most: usize) -> Vec<[u8; 3]> {
    if shades.is_empty() {
        return Vec::new();
    }
    let mut groups = vec![Group::of(shades)];
    while groups.len() < most {
        let widest = (0..groups.len())
            .max_by(|a, b| groups[*a].spread.total_cmp(&groups[*b].spread))
            .filter(|widest| groups[*widest].spread > 0.0);
        let Some(widest) = widest else {
            break;
        };
        let (below, others) = groups.swap_remove(widest).split();
        groups.extend([below, others]);
    }
    groups
        .iter()
        .map(|group| group.mean.map(|value| value.round() as u8))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Delay, Frame, Rgba, codecs::gif::GifEncoder};

    const RED: Rgba<u8> = Rgba([250, 0, 0, 255]);
    const BLUE: Rgba<u8> = Rgba([0, 0, 250, 255]);
    const CLEAR: Rgba<u8> = Rgba([0; 4]);

    /// A GIF 40 by 20 of four frames, 70 ms each: a blue column that steps
    /// right by ten from the left edge, over `ground`.
    fn walking(ground: Rgba<u8>) -> Vec<u8> {
        let mut data = Vec::new();
        let mut encoder = GifEncoder::new(&mut data);
        for step in 0..4 {
            let image =
                RgbaImage::from_fn(40, 20, |x, _| if x / 10 == step { BLUE } else { ground });
            let delay = Delay::from_numer_denom_ms(70, 1);
            encoder
                .encode_frame(Frame::from_parts(image, 0, 0, delay))
                .unwrap();
        }
        drop(encoder);
        data
    }

    fn frames(data: &[u8]) -> (Vec<u32>, Vec<RgbaImage>) {
        let (_, delays, frames) = crate::chat::moving_frames(data).expect("it moves");
        (
            delays,
            frames.map(|frame| frame.unwrap().into_buffer()).collect(),
        )
    }

    #[test]
    fn a_cut_gif_keeps_its_frames_times_and_colours() {
        for ground in [RED, CLEAR] {
            let made = cut(&walking(ground), (20, 0, 20, 20), 1024, 1 << 20).expect("cut");
            let (delays, frames) = frames(&made);
            assert_eq!(delays, [70; 4]);
            for (step, frame) in frames.iter().enumerate() {
                assert_eq!(frame.dimensions(), (20, 20));
                for (at, x) in [(2, 5), (3, 15)] {
                    let wanted = if step == at { BLUE } else { ground };
                    assert_eq!(*frame.get_pixel(x, 10), wanted, "frame {step} at {x}");
                }
            }
        }
    }

    #[test]
    fn a_whole_gif_goes_as_it_is_and_a_large_one_shrinks() {
        let gif = walking(RED);
        assert_eq!(cut(&gif, (0, 0, 40, 20), 1024, 1 << 20), Some(gif.clone()));
        let small = cut(&gif, (0, 0, 40, 20), 10, 1 << 20).expect("cut");
        assert_eq!(frames(&small).1[0].dimensions(), (10, 5));
        assert_eq!(cut(&gif, (30, 0, 20, 20), 1024, 1 << 20), None, "beyond it");
        assert_eq!(cut(&gif, (u32::MAX, 0, 20, 20), 1024, 1 << 20), None);
    }

    #[test]
    fn one_over_the_limit_loses_size_not_frames() {
        let mut data = Vec::new();
        let mut encoder = GifEncoder::new(&mut data);
        let mut seed = 7u32;
        for _ in 0..3 {
            let image = RgbaImage::from_fn(128, 128, |_, _| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let [red, green, blue, _] = seed.to_be_bytes();
                Rgba([red, green, blue, 255])
            });
            encoder.encode_frame(Frame::new(image)).unwrap();
        }
        drop(encoder);
        let limit = 20 * 1024;
        let made = cut(&data, (0, 0, 128, 128), 1024, limit).expect("cut");
        assert!(made.len() <= limit);
        let (_, frames) = frames(&made);
        assert_eq!(frames.len(), 3);
        assert!(frames[0].width() < 128);
    }

    /// Whether each of `shown`'s pixels is within `most` of `meant`'s, in
    /// each of its colours.
    fn close(shown: &RgbaImage, meant: &RgbaImage, most: u8) -> bool {
        shown.pixels().zip(meant.pixels()).all(|(shown, meant)| {
            (0..4).all(|channel| shown[channel].abs_diff(meant[channel]) <= most)
        })
    }

    fn apng(images: &[RgbaImage], delay: (u16, u16)) -> Vec<u8> {
        let mut data = Vec::new();
        let (width, height) = images[0].dimensions();
        let mut encoder = png::Encoder::new(&mut data, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_animated(images.len() as u32, 0).unwrap();
        let mut writer = encoder.write_header().unwrap();
        for image in images {
            writer.set_frame_delay(delay.0, delay.1).unwrap();
            writer.write_image_data(image.as_raw()).unwrap();
        }
        writer.finish().unwrap();
        data
    }

    /// Where only a corner changes, the rest being clear doesn't take its
    /// colours away.
    #[test]
    fn a_small_change_keeps_its_colours() {
        let still = RgbaImage::from_pixel(128, 128, RED);
        let mut changed = still.clone();
        for (x, y) in (0..20).flat_map(|x| (0..20).map(move |y| (x, y))) {
            changed.put_pixel(x, y, Rgba([x as u8 * 12, y as u8 * 12, 60, 255]));
        }
        let data = apng(&[still.clone(), changed.clone()], (7, 100));
        let made = cut(&data, (0, 0, 128, 128), 1024, 1 << 20).expect("cut");
        let (_, frames) = frames(&made);
        assert_eq!(frames[0], still);
        assert!(close(&frames[1], &changed, 8));
    }

    /// 256 new colours beside a pixel that stays: only the closest two go
    /// together, and black isn't taken for clear.
    #[test]
    fn a_full_palette_stays_beside_whats_clear() {
        let white = Rgba([255; 4]);
        let still = RgbaImage::from_pixel(257, 1, white);
        let changed = RgbaImage::from_fn(257, 1, |x, _| match u8::try_from(x) {
            Ok(shade) => Rgba([shade, shade.wrapping_mul(7), shade / 2, 255]),
            Err(_) => white,
        });
        let data = apng(&[still, changed.clone()], (7, 100));
        let made = cut(&data, (0, 0, 257, 1), 1024, 1 << 20).expect("cut");
        let (_, frames) = frames(&made);
        assert!(close(&frames[1], &changed, 5));
        let same = |(shown, meant): &(&Rgba<u8>, &Rgba<u8>)| shown == meant;
        let kept = frames[1].pixels().zip(changed.pixels()).filter(same);
        assert!(kept.count() >= 255);
    }

    #[test]
    fn many_colours_are_told_apart_and_none_is_no_matter() {
        // More than are gone through one by one.
        let image = RgbaImage::from_fn(256, 256, |x, y| Rgba([x as u8, y as u8, 90, 255]));
        let (palette, pixels, clear) = indexed(&image);
        assert_eq!((palette.len(), clear), (3 * 256, None));
        let shown = RgbaImage::from_fn(256, 256, |x, y| {
            let at = 3 * usize::from(pixels[(y * 256 + x) as usize]);
            Rgba([palette[at], palette[at + 1], palette[at + 2], 255])
        });
        assert!(close(&shown, &image, 16));
        let (palette, pixels, clear) = indexed(&RgbaImage::new(2, 1));
        assert_eq!((palette, pixels, clear), (vec![0; 3], vec![0; 2], Some(0)));
    }

    /// A picture at 60 frames a second isn't slowed to the 50 a GIF shows.
    #[test]
    fn it_plays_as_long_as_its_source() {
        let shades: Vec<_> = (0..60)
            .map(|shade| RgbaImage::from_pixel(4, 4, Rgba([shade * 4, 0, 0, 255])))
            .collect();
        let made = cut(&apng(&shades, (1, 60)), (0, 0, 2, 2), 1024, 1 << 20).expect("cut");
        let (delays, _) = frames(&made);
        assert!(delays.iter().all(|delay| *delay >= 20));
        assert!(delays.iter().sum::<u32>().abs_diff(1000) <= 20);
        assert!(delays.len() >= 49);
        // A GIF's own times stay as they are, and none is too long.
        assert_eq!(paced(&[70, 20, 100]), [Some(7), Some(2), Some(10)]);
        assert_eq!(paced(&[u32::MAX, 20]).len(), 2);
    }

    #[test]
    fn an_animated_png_of_one_frame_doesnt_move() {
        let image = RgbaImage::from_pixel(8, 8, RED);
        assert!(!moves(&apng(std::slice::from_ref(&image), (7, 100))));
        assert!(moves(&apng(&[image.clone(), image], (7, 100))));
        assert!(moves(&walking(RED)));
    }

    #[test]
    fn a_still_isnt_cut_here() {
        let mut data = Vec::new();
        GifEncoder::new(&mut data)
            .encode_frame(Frame::new(RgbaImage::from_pixel(8, 8, RED)))
            .unwrap();
        assert_eq!(cut(&data, (0, 0, 4, 4), 1024, 1 << 20), None);
    }
}
