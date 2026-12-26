//! Emoji Studio's picture work: a picture cropped, zoomed, rotated and
//! flipped into the square an emoji is, 128 pixels across, as Discord's
//! upload dialog does before it sends one. See "Emoji Studio" in
//! docs/discord/server-settings.md.
//!
//! The dialog works on a copy of the picture of at most 1024 pixels
//! ([`EmojiSource::work`]), and a [`Framing`] that says how it's cut as
//! fractions of the picture, so the same framing cuts the full-size frames
//! of a moving picture when it's sent.

use std::{borrow::Cow, io::Cursor, sync::Arc};

use image::{
    AnimationDecoder, Delay, Frame, ImageFormat, RgbaImage,
    codecs::gif::{GifDecoder, GifEncoder, Repeat},
    imageops::{self, FilterType},
};

/// An emoji's side, in pixels.
pub const SIDE: u32 = 128;
/// The longest side of the copy the dialog works on.
const WORK: u32 = 1024;
/// The most the picture zooms in.
pub const MAX_ZOOM: f32 = 4.0;
/// The most frames of a moving picture taken in.
const FRAMES_MOST: usize = 600;
/// A moving emoji's file stays under this, as Discord's limit says.
pub const LIMIT: usize = 256 * 1024;

/// How the picture is cut. The picture is turned `turns` quarter turns
/// clockwise and then flipped, and a square of it is cut: zoom 1 is the
/// largest square that fits and more is smaller, less (down to the whole of
/// a long picture) is larger, with see-through margins. `x` and `y` are
/// the square's middle as fractions of the turned picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Framing {
    pub zoom: f32,
    pub x: f32,
    pub y: f32,
    pub turns: u8,
    pub flip: bool,
}

impl Default for Framing {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            x: 0.5,
            y: 0.5,
            turns: 0,
            flip: false,
        }
    }
}

/// A picture chosen for an emoji, kept while its dialog is open.
#[derive(Clone, Debug)]
pub struct EmojiSource {
    /// The picture, or a moving one's first frame, at most 1024 across.
    pub work: RgbaImage,
    /// The file as read, kept only for a moving picture, whose frames are cut
    /// as it's sent.
    pub file: Option<Arc<[u8]>>,
    /// Its format, for the frames.
    pub format: Option<ImageFormat>,
}

impl EmojiSource {
    pub fn new(work: RgbaImage, moving: Option<(Arc<[u8]>, ImageFormat)>) -> Self {
        let (file, format) = match moving {
            Some((file, format)) => (Some(file), Some(format)),
            None => (None, None),
        };
        Self { work, file, format }
    }

    /// Whether it moves, and goes as a GIF.
    pub fn animated(&self) -> bool {
        self.file.is_some()
    }

    /// The turned picture's size.
    fn size(&self, framing: &Framing) -> (f32, f32) {
        let (width, height) = self.work.dimensions();
        if framing.turns % 2 == 1 {
            (height as f32, width as f32)
        } else {
            (width as f32, height as f32)
        }
    }

    /// The least zoom: the whole of a long picture in the square.
    pub fn min_zoom(&self) -> f32 {
        let (width, height) = self.work.dimensions();
        width.min(height) as f32 / width.max(height) as f32
    }

    /// The square's side in the turned picture's pixels, and its middle,
    /// kept within the picture where it fits.
    fn square(&self, framing: &Framing) -> (f32, f32, f32) {
        let (width, height) = self.size(framing);
        let side = width.min(height) / framing.zoom;
        let middle = |fraction: f32, whole: f32| {
            if side >= whole {
                whole / 2.0
            } else {
                (fraction * whole).clamp(side / 2.0, whole - side / 2.0)
            }
        };
        (side, middle(framing.x, width), middle(framing.y, height))
    }

    /// `framing` made valid: its zoom in range and its middle within the picture.
    pub fn settled(&self, mut framing: Framing) -> Framing {
        framing.turns %= 4;
        framing.zoom = framing.zoom.clamp(self.min_zoom(), MAX_ZOOM);
        let (width, height) = self.size(&framing);
        let (_, x, y) = self.square(&framing);
        framing.x = x / width;
        framing.y = y / height;
        framing
    }

    /// The picture dragged by `dx` and `dy`, fractions of the square shown.
    pub fn pan(&self, framing: Framing, dx: f32, dy: f32) -> Framing {
        let (width, height) = self.size(&framing);
        let (side, x, y) = self.square(&framing);
        self.settled(Framing {
            x: (x - dx * side) / width,
            y: (y - dy * side) / height,
            ..framing
        })
    }

    /// The picture turned a quarter clockwise as it's shown.
    pub fn rotate(&self, framing: Framing) -> Framing {
        let (_, x, y) = self.square(&framing);
        let (width, height) = self.size(&framing);
        let turns = if framing.flip {
            framing.turns + 3
        } else {
            framing.turns + 1
        };
        self.settled(Framing {
            turns: turns % 4,
            x: 1.0 - y / height,
            y: x / width,
            ..framing
        })
    }

    /// The picture flipped left to right as it's shown.
    pub fn flip(&self, framing: Framing) -> Framing {
        let (width, _) = self.size(&framing);
        let (_, x, _) = self.square(&framing);
        self.settled(Framing {
            flip: !framing.flip,
            x: 1.0 - x / width,
            ..framing
        })
    }

    /// The square of the working copy, `SIDE` across.
    pub fn cut(&self, framing: &Framing) -> RgbaImage {
        cut_image(&self.work, framing, SIDE)
    }

    /// A moving picture cut frame by frame into a GIF under Discord's
    /// limit, dropping every other frame if it's over.
    pub fn render_animated(&self, framing: &Framing) -> Result<Vec<u8>, String> {
        let failed = || "Failed to crop the animated image. Please try again.".to_owned();
        let (file, format) = self.file.as_ref().zip(self.format).ok_or_else(failed)?;
        let file = Cursor::new(file.as_ref());
        let frames = match format {
            ImageFormat::Gif => GifDecoder::new(file).map_err(|_| failed())?.into_frames(),
            ImageFormat::WebP => image::codecs::webp::WebPDecoder::new(file)
                .map_err(|_| failed())?
                .into_frames(),
            ImageFormat::Png => image::codecs::png::PngDecoder::new(file)
                .and_then(image::codecs::png::PngDecoder::apng)
                .map_err(|_| failed())?
                .into_frames(),
            _ => return Err(failed()),
        };
        // Each frame is cut as it's read, so only the small squares stay.
        let mut cut: Vec<(RgbaImage, u32)> = Vec::new();
        for frame in frames.take(FRAMES_MOST) {
            let frame = frame.map_err(|_| failed())?;
            let (numer, denom) = frame.delay().numer_denom_ms();
            let millis = (numer / denom.max(1)).max(20);
            let mut image = cut_image(frame.buffer(), framing, SIDE);
            crate::gif_converter::clear_faint(&mut image);
            cut.push((image, millis));
        }
        if cut.is_empty() {
            return Err(failed());
        }
        for round in 0..4 {
            let mut file = Vec::new();
            {
                let mut encoder = GifEncoder::new_with_speed(&mut file, 10);
                encoder.set_repeat(Repeat::Infinite).map_err(|_| failed())?;
                let mut left = 0;
                encoder
                    .encode_frames(cut.iter().map(|(image, millis)| {
                        let millis = crate::gif_converter::in_hundredths(*millis, &mut left);
                        Frame::from_parts(
                            image.clone(),
                            0,
                            0,
                            Delay::from_numer_denom_ms(millis, 1),
                        )
                    }))
                    .map_err(|_| failed())?;
            }
            // Still too large at the last, it's refused by its size, which
            // says so.
            if file.len() <= LIMIT || cut.len() < 4 || round == 3 {
                return Ok(file);
            }
            cut = halved(cut);
        }
        Err(failed())
    }
}

/// Every other frame, a dropped one's time given to the one before.
fn halved(frames: Vec<(RgbaImage, u32)>) -> Vec<(RgbaImage, u32)> {
    let mut kept: Vec<(RgbaImage, u32)> = Vec::with_capacity(frames.len().div_ceil(2));
    for (index, (image, millis)) in frames.into_iter().enumerate() {
        match kept.last_mut() {
            Some((_, shown)) if index % 2 == 1 => *shown = shown.saturating_add(millis),
            _ => kept.push((image, millis)),
        }
    }
    kept
}

/// `picture` turned and flipped as `framing` says, as it is when it needs
/// neither.
fn oriented<'a>(picture: &'a RgbaImage, framing: &Framing) -> Cow<'a, RgbaImage> {
    let mut turned = match framing.turns % 4 {
        1 => Cow::Owned(imageops::rotate90(picture)),
        2 => Cow::Owned(imageops::rotate180(picture)),
        3 => Cow::Owned(imageops::rotate270(picture)),
        _ => Cow::Borrowed(picture),
    };
    if framing.flip {
        let flipped = imageops::flip_horizontal(turned.as_ref());
        turned = Cow::Owned(flipped);
    }
    turned
}

/// The square of `picture` that `framing` says, `side` pixels across; what
/// lies beyond the picture is see-through.
pub fn cut_image(picture: &RgbaImage, framing: &Framing, side: u32) -> RgbaImage {
    let turned = oriented(picture, framing);
    let (width, height) = (turned.width() as f32, turned.height() as f32);
    let square = (width.min(height) / framing.zoom).max(1.0);
    let middle = |fraction: f32, whole: f32| {
        if square >= whole {
            whole / 2.0
        } else {
            (fraction * whole).clamp(square / 2.0, whole - square / 2.0)
        }
    };
    let (left, top) = (
        middle(framing.x, width) - square / 2.0,
        middle(framing.y, height) - square / 2.0,
    );
    let (x0, y0) = (left.max(0.0), top.max(0.0));
    let (x1, y1) = ((left + square).min(width), (top + square).min(height));
    let mut out = RgbaImage::new(side, side);
    if x1 <= x0 || y1 <= y0 {
        return out;
    }
    let scale = side as f32 / square;
    let (sx, sy) = (x0.floor() as u32, y0.floor() as u32);
    let (sw, sh) = (
        (x1.ceil() as u32).saturating_sub(sx).max(1),
        (y1.ceil() as u32).saturating_sub(sy).max(1),
    );
    let part = imageops::crop_imm(
        turned.as_ref(),
        sx,
        sy,
        sw.min(turned.width() - sx),
        sh.min(turned.height() - sy),
    );
    let (dw, dh) = (
        (((x1 - x0) * scale).round() as u32).clamp(1, side),
        (((y1 - y0) * scale).round() as u32).clamp(1, side),
    );
    let mut part = part.to_image();
    if part.dimensions() != (dw, dh) {
        // Resized as it comes, the colour of its clear pixels, often black,
        // would darken its edges.
        crate::chat::premultiply(&mut part);
        part = imageops::resize(&part, dw, dh, FilterType::CatmullRom);
        crate::chat::unpremultiply(&mut part);
    }
    let (dx, dy) = (
        (((x0 - left) * scale).round() as i64).clamp(0, i64::from(side - dw)),
        (((y0 - top) * scale).round() as i64).clamp(0, i64::from(side - dh)),
    );
    imageops::replace(&mut out, &part, dx, dy);
    out
}

/// A picture of any size as the working copy: shrunk to 1024 across, never
/// enlarged.
pub fn working_copy(decoded: &image::DynamicImage) -> RgbaImage {
    if decoded.width().max(decoded.height()) > WORK {
        fitted(decoded, WORK, FilterType::Triangle).into_rgba8()
    } else {
        decoded.to_rgba8()
    }
}

/// `picture` resized to fit a square of `side`, keeping its shape and, in
/// one with see-through parts, the colour of its edges, as [`cut_image`]
/// does.
pub(crate) fn fitted(
    picture: &image::DynamicImage,
    side: u32,
    filter: FilterType,
) -> image::DynamicImage {
    if !picture.color().has_alpha() || picture.width().max(picture.height()) == side {
        return picture.resize(side, side, filter);
    }
    let mut rgba = picture.to_rgba8();
    crate::chat::premultiply(&mut rgba);
    let mut resized = image::DynamicImage::ImageRgba8(rgba)
        .resize(side, side, filter)
        .into_rgba8();
    crate::chat::unpremultiply(&mut resized);
    image::DynamicImage::ImageRgba8(resized)
}

/// Whether the file at these bytes, in `format`, holds a moving picture.
pub fn moves(data: &[u8], format: ImageFormat) -> bool {
    match format {
        ImageFormat::Gif => GifDecoder::new(Cursor::new(data))
            .map(|decoder| decoder.into_frames().take(2).count() > 1)
            .unwrap_or(false),
        ImageFormat::WebP => image::codecs::webp::WebPDecoder::new(Cursor::new(data))
            .is_ok_and(|decoder| decoder.has_animation()),
        ImageFormat::Png => image::codecs::png::PngDecoder::new(Cursor::new(data))
            .and_then(|decoder| decoder.is_apng())
            .unwrap_or(false),
        _ => false,
    }
}

/// A still square as a PNG, which keeps its see-through parts.
pub fn png(picture: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut file = Cursor::new(Vec::new());
    picture
        .write_to(&mut file, ImageFormat::Png)
        .map_err(|_| "Please select a different image, this one is not valid.".to_owned())?;
    Ok(file.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    /// A picture whose left half is red and right half blue, `width` by
    /// `height`.
    fn halves(width: u32, height: u32) -> RgbaImage {
        RgbaImage::from_fn(width, height, |x, _| {
            if x < width / 2 {
                Rgba([255, 0, 0, 255])
            } else {
                Rgba([0, 0, 255, 255])
            }
        })
    }

    fn source(width: u32, height: u32) -> EmojiSource {
        EmojiSource::new(halves(width, height), None)
    }

    /// A white disc on clear black.
    fn disc(side: u32) -> RgbaImage {
        let middle = side as f32 / 2.0;
        RgbaImage::from_fn(side, side, |x, y| {
            let (x, y) = (x as f32 + 0.5 - middle, y as f32 + 0.5 - middle);
            if x.hypot(y) < middle * 0.8 {
                Rgba([255; 4])
            } else {
                Rgba([0; 4])
            }
        })
    }

    fn assert_no_rim(picture: &RgbaImage) {
        assert!(picture.pixels().any(|pixel| pixel[3] == 0));
        for pixel in picture.pixels().filter(|pixel| pixel[3] > 0) {
            assert!(pixel[0] > 240, "{pixel:?}");
        }
    }

    #[test]
    fn a_see_through_picture_gets_no_dark_rim() {
        assert_no_rim(&cut_image(&disc(500), &Framing::default(), SIDE));
        let large = image::DynamicImage::ImageRgba8(disc(1500));
        assert_no_rim(&working_copy(&large));
        assert_no_rim(&fitted(&large, 320, FilterType::Lanczos3).into_rgba8());
        // One at its size already isn't touched.
        let faint = RgbaImage::from_pixel(SIDE, SIDE, Rgba([200, 100, 50, 3]));
        assert_eq!(cut_image(&faint, &Framing::default(), SIDE), faint);

        let mut file = Vec::new();
        GifEncoder::new(&mut file)
            .encode_frames([Frame::new(disc(500)), Frame::new(disc(500))])
            .unwrap();
        let source = EmojiSource::new(disc(500), Some((file.into(), ImageFormat::Gif)));
        let gif = source.render_animated(&Framing::default()).unwrap();
        for frame in GifDecoder::new(Cursor::new(&gif)).unwrap().into_frames() {
            assert_no_rim(frame.unwrap().buffer());
        }
    }

    #[test]
    fn a_dropped_frames_time_goes_to_the_one_before() {
        let frames = [100, 100, 100, 3000].map(|millis| (RgbaImage::new(1, 1), millis));
        let delays: Vec<u32> = halved(frames.into())
            .into_iter()
            .map(|(_, millis)| millis)
            .collect();
        assert_eq!(delays, [200, 3100], "the last one's hold stays");
    }

    #[test]
    fn a_moving_picture_keeps_its_length() {
        let file = crate::gif_converter::tests::thirty_a_second();
        let source = EmojiSource::new(halves(32, 32), Some((file.into(), ImageFormat::Png)));
        let gif = source.render_animated(&Framing::default()).unwrap();
        assert_eq!(crate::gif_converter::tests::length(&gif), 990);
    }

    #[test]
    fn the_default_cut_is_the_middle_square() {
        let source = source(300, 100);
        let cut = source.cut(&Framing::default());
        assert_eq!(cut.dimensions(), (SIDE, SIDE));
        // The middle 100 by 100 of 300: the red half's last 50 and the blue's first 50.
        assert_eq!(cut.get_pixel(10, 64).0, [255, 0, 0, 255]);
        assert_eq!(cut.get_pixel(118, 64).0, [0, 0, 255, 255]);
    }

    #[test]
    fn zooming_out_shows_the_whole_picture_with_see_through_margins() {
        let source = source(200, 100);
        let framing = Framing {
            zoom: source.min_zoom(),
            ..Framing::default()
        };
        let cut = source.cut(&source.settled(framing));
        // The picture fills the width and the middle half of the height.
        assert_eq!(cut.get_pixel(5, 64).0, [255, 0, 0, 255]);
        assert_eq!(cut.get_pixel(122, 64).0, [0, 0, 255, 255]);
        assert_eq!(cut.get_pixel(64, 5).0[3], 0);
        assert_eq!(cut.get_pixel(64, 122).0[3], 0);
    }

    #[test]
    fn zooming_in_and_dragging_move_the_square_within_the_picture() {
        let source = source(200, 200);
        let zoomed = source.settled(Framing {
            zoom: 2.0,
            ..Framing::default()
        });
        // Dragging the picture right shows more of its left: red.
        let dragged = source.pan(zoomed, 10.0, 0.0);
        assert!((dragged.x - 0.25).abs() < 1e-4, "{dragged:?}");
        assert_eq!(source.cut(&dragged).get_pixel(120, 64).0, [255, 0, 0, 255]);
        // Zoom 2 on a 200 picture is a 100 square: the middle can't leave it.
        assert!((source.pan(zoomed, -10.0, 0.0).x - 0.75).abs() < 1e-4);
        // The zoom stays in its range.
        assert_eq!(
            source
                .settled(Framing {
                    zoom: 99.0,
                    ..zoomed
                })
                .zoom,
            MAX_ZOOM
        );
    }

    #[test]
    fn rotating_and_flipping_as_shown_match_cutting_the_turned_picture() {
        let picture = RgbaImage::from_fn(60, 40, |x, y| Rgba([x as u8 * 4, y as u8 * 6, 7, 255]));
        let source = EmojiSource::new(picture, None);
        let mut framing = Framing {
            zoom: 1.5,
            x: 0.3,
            y: 0.6,
            ..Framing::default()
        };
        framing = source.settled(framing);
        // Whatever order they come in, the square shown is the square of the
        // picture as it's shown: turning and flipping it by hand and cutting
        // the same place must give the same pixels.
        for steps in ["r", "f", "rf", "fr", "rrr", "frfr", "rfrrf"] {
            let mut now = framing;
            let mut shown = source.cut(&now);
            for step in steps.chars() {
                now = if step == 'r' {
                    shown = imageops::rotate90(&shown);
                    source.rotate(now)
                } else {
                    shown = imageops::flip_horizontal(&shown);
                    source.flip(now)
                };
                let cut = source.cut(&now);
                let wrong = cut
                    .pixels()
                    .zip(shown.pixels())
                    .filter(|(a, b)| {
                        a.0.iter()
                            .zip(&b.0)
                            .any(|(a, b)| (i32::from(*a) - i32::from(*b)).abs() > 40)
                    })
                    .count();
                assert!(wrong < 300, "{steps} at {step}: {wrong} pixels differ");
            }
        }
    }

    #[test]
    fn a_moving_picture_is_cut_frame_by_frame_into_a_gif() {
        let frame = |shade: u8| {
            Frame::from_parts(
                RgbaImage::from_pixel(300, 150, Rgba([shade, 0, 0, 255])),
                0,
                0,
                Delay::from_numer_denom_ms(100, 1),
            )
        };
        let mut file = Vec::new();
        {
            let mut encoder = GifEncoder::new(&mut file);
            encoder
                .encode_frames([frame(30), frame(120), frame(220)])
                .unwrap();
        }
        assert!(moves(&file, ImageFormat::Gif));
        assert!(!moves(&png(&halves(8, 8)).unwrap(), ImageFormat::Png));
        let work = halves(300, 150);
        let source = EmojiSource::new(work, Some((file.into(), ImageFormat::Gif)));
        assert!(source.animated());
        let gif = source.render_animated(&Framing::default()).unwrap();
        let frames: Vec<_> = GifDecoder::new(Cursor::new(&gif))
            .unwrap()
            .into_frames()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(frames.len(), 3);
        assert_eq!(frames[0].buffer().dimensions(), (SIDE, SIDE));
        assert_eq!(frames[0].delay().numer_denom_ms(), (100, 1));
        assert!(gif.len() < LIMIT);
    }
}
