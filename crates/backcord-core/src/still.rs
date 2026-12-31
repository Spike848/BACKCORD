//! A still picture as it's meant to be seen: turned as its EXIF says, as a
//! phone writes a photo taken upright, and in the screen's colours
//! (`icc.rs`). Browsers, and Discord's client in one, show it so.

use std::sync::{Condvar, Mutex, PoisonError};

use image::{DynamicImage, ImageDecoder as _, RgbaImage, metadata::Orientation};

use crate::{decode_limits, icc::ToSrgb};

/// A picture whose pixels take more than this as its file has them waits for
/// [`Room`]: about five megapixels, over which only photos and originals are.
const LARGE: u64 = 16 * 1024 * 1024;
/// What the large pictures decoding at once take together: two photos of 12
/// megapixels. One larger than that decodes alone.
const ROOM: u64 = 72 * 1024 * 1024;

/// The bytes the large pictures decoding now take.
static DECODING: Mutex<u64> = Mutex::new(0);
static ROOM_LEFT: Condvar = Condvar::new();

/// A large picture's part of [`ROOM`], from before it's decoded until it's
/// shrunk: ten photos dropped on the window at once would otherwise all be
/// held at their own size.
struct Room(u64);

impl Room {
    /// Room for `bytes`, waiting for it; none is needed for a small picture.
    fn take(bytes: u64) -> Option<Self> {
        if bytes <= LARGE {
            return None;
        }
        let mut taken = DECODING.lock().unwrap_or_else(PoisonError::into_inner);
        while *taken > 0 && *taken + bytes > ROOM {
            taken = ROOM_LEFT
                .wait(taken)
                .unwrap_or_else(PoisonError::into_inner);
        }
        *taken += bytes;
        Some(Self(bytes))
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        *DECODING.lock().unwrap_or_else(PoisonError::into_inner) -= self.0;
        ROOM_LEFT.notify_all();
    }
}

/// A picture as its file has it, and what to do to it.
struct Still {
    picture: DynamicImage,
    /// Whether its file has see-through pixels, or could.
    clear: bool,
    turn: Orientation,
    colours: Option<ToSrgb>,
    /// Kept while `picture` is.
    room: Option<Room>,
}

impl Still {
    fn read(data: &[u8]) -> image::ImageResult<Self> {
        let (mut decoder, turn) = opened(data, decode_limits::sent())?;
        // One that doesn't read is as if it weren't there.
        let colours = decoder
            .icc_profile()
            .ok()
            .flatten()
            .and_then(|icc| ToSrgb::read(&icc));
        let room = Room::take(decoder.total_bytes());
        let clear = decoder.color_type().has_alpha();
        let picture = match faster(data, &decoder) {
            Some(picture) => picture.into(),
            None => DynamicImage::from_decoder(decoder)?,
        };
        Ok(Self {
            picture,
            clear,
            turn,
            colours,
            room,
        })
    }

    /// Whether it's turned by a quarter, which swaps its sides.
    fn on_its_side(&self) -> bool {
        on_its_side(&self.turn)
    }
}

/// The picture in `data`, which `decoder` has read the head of, from Blood's
/// decoders: the same pixels, a JPEG's as libjpeg-turbo's, which the image
/// crate's are within 3 of, and a WebP's in half the time. None for what they
/// don't take, which `decoder` then decodes, and for a [`LARGE`] picture,
/// as they hold it twice for a moment.
fn faster(data: &[u8], decoder: &impl image::ImageDecoder) -> Option<RgbaImage> {
    use image::{ColorType, ImageFormat};
    let ours = matches!(
        image::guess_format(data),
        Ok(ImageFormat::Jpeg | ImageFormat::Png | ImageFormat::WebP)
    ) && matches!(decoder.color_type(), ColorType::Rgb8 | ColorType::Rgba8);
    let (width, height) = decoder.dimensions();
    if !ours || u64::from(width) * u64::from(height) * 4 > LARGE {
        return None;
    }
    let rgba = blood_pictures::picture(data, width, height)?;
    RgbaImage::from_raw(width, height, rgba)
}

/// The still picture in `data`, `width` by `height`, as its file has it: a
/// moving picture's frame, in a file of its own (`chat/moving.rs`).
pub(crate) fn pixels(data: &[u8], width: u32, height: u32) -> Option<RgbaImage> {
    let size = u64::from(width) * u64::from(height);
    // Blood sets up more for a lossless one than a small one takes.
    let small = size < 64 * 64 && data.get(12..16) == Some(b"VP8L");
    if !small
        && size * 4 <= LARGE
        && let Some(rgba) = blood_pictures::picture(data, width, height)
    {
        return RgbaImage::from_raw(width, height, rgba);
    }
    let mut reader = image::ImageReader::new(std::io::Cursor::new(data))
        .with_guessed_format()
        .ok()?;
    reader.limits(decode_limits::sent());
    let picture = reader.decode().ok()?.into_rgba8();
    (picture.dimensions() == (width, height)).then_some(picture)
}

/// Whether `turn` is by a quarter, which swaps a picture's sides.
fn on_its_side(turn: &Orientation) -> bool {
    matches!(
        turn,
        Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH
    )
}

/// The width and height of the picture in `file`, upright, from its head:
/// none for a file that isn't a PNG, JPEG, GIF or WebP, or too large a
/// picture to decode.
#[cfg(feature = "discord")]
pub(crate) fn size_of(file: &std::path::Path) -> Option<(u32, u32)> {
    use image::ImageFormat::{Gif, Jpeg, Png, WebP};
    use std::io::Read as _;
    let mut reader = image::ImageReader::open(file)
        .ok()?
        .with_guessed_format()
        .ok()?;
    match reader.format()? {
        // Its decoder reads the whole file, and its size and its EXIF are at
        // the start.
        Jpeg => {
            let mut head = Vec::new();
            let opened_file = std::fs::File::open(file).ok()?;
            opened_file.take(JPEG_HEAD).read_to_end(&mut head).ok()?;
            if let Ok((decoder, turn)) = opened(&head, decode_limits::sent()) {
                return upright_size(decoder.dimensions(), &turn);
            }
        }
        Png | Gif | WebP => {}
        _ => return None,
    }
    reader.limits(decode_limits::sent());
    let mut decoder = reader.into_decoder().ok()?;
    let turn = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    upright_size(decoder.dimensions(), &turn)
}

/// How much of a JPEG is read for its size, past the thumbnail and the
/// colour profile its head may hold.
#[cfg(feature = "discord")]
const JPEG_HEAD: u64 = 256 * 1024;

/// A picture's sides once turned; none for an empty one.
#[cfg(feature = "discord")]
fn upright_size((width, height): (u32, u32), turn: &Orientation) -> Option<(u32, u32)> {
    let turned = if on_its_side(turn) {
        (height, width)
    } else {
        (width, height)
    };
    (width > 0 && height > 0).then_some(turned)
}

/// The decoder of the picture in `data`, held to `limits`, and how the
/// picture is turned: not at all when that doesn't read.
fn opened(
    data: &[u8],
    mut limits: image::Limits,
) -> image::ImageResult<(impl image::ImageDecoder, Orientation)> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(data)).with_guessed_format()?;
    reader.limits(limits.clone());
    let mut decoder = reader.into_decoder()?;
    // The decoder's own limits don't count the picture made from it.
    limits.reserve(decoder.total_bytes())?;
    decoder.set_limits(limits)?;
    let turn = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    Ok((decoder, turn))
}

/// The picture in `data` turned upright, with its colours and its kind of
/// pixels as the file has them: for one that's written again, as its EXIF
/// doesn't come along to say how it's turned.
pub fn upright(data: &[u8], limits: image::Limits) -> image::ImageResult<DynamicImage> {
    let (decoder, turn) = opened(data, limits)?;
    let mut picture = DynamicImage::from_decoder(decoder)?;
    picture.apply_orientation(turn);
    Ok(picture)
}

/// The picture in `data`, shrunk to fit `width` by `height` when it's larger.
/// It's turned and its colours changed once small, which costs little.
pub(crate) fn fitted(data: &[u8], width: u32, height: u32) -> Option<RgbaImage> {
    let still = Still::read(data).ok()?;
    let (width, height) = if still.on_its_side() {
        (height, width)
    } else {
        (width, height)
    };
    let Still {
        picture,
        clear,
        turn,
        colours,
        room,
    } = still;
    let small = if picture.width() > width || picture.height() > height {
        if clear {
            crate::chat::shrunk(picture, width, height)
        } else {
            picture.thumbnail(width, height).into_rgba8()
        }
    } else {
        picture.into_rgba8()
    };
    drop(room);
    Some(finished(small, turn, colours.as_ref()))
}

/// The picture in `data` at its own size, such as to copy it.
pub fn whole(data: &[u8]) -> image::ImageResult<RgbaImage> {
    let still = Still::read(data)?;
    Ok(finished(
        still.picture.into_rgba8(),
        still.turn,
        still.colours.as_ref(),
    ))
}

fn finished(mut picture: RgbaImage, turn: Orientation, colours: Option<&ToSrgb>) -> RgbaImage {
    if let Some(colours) = colours {
        colours.apply(&mut picture);
    }
    if matches!(turn, Orientation::NoTransforms) {
        return picture;
    }
    let mut picture = DynamicImage::ImageRgba8(picture);
    picture.apply_orientation(turn);
    picture.into_rgba8()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A JPEG of `picture` with `segments` after its first marker.
    fn jpeg(picture: &image::RgbImage, segments: &[u8]) -> Vec<u8> {
        let mut data = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut data, 100)
            .encode_image(picture)
            .expect("a JPEG");
        data.splice(2..2, segments.iter().copied());
        data
    }

    /// An EXIF segment that only says how the picture is turned.
    fn exif(turn: u8) -> Vec<u8> {
        let mut segment = vec![0xFF, 0xE1, 0, 34];
        segment.extend(b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01");
        segment.extend([0, turn, 0, 0, 0, 0, 0, 0]);
        segment
    }

    fn sideways() -> image::RgbImage {
        image::RgbImage::from_fn(64, 32, |x, _| {
            image::Rgb(if x < 32 { [250, 10, 10] } else { [10, 10, 250] })
        })
    }

    /// A photo taken upright, red over blue and 32 by 64, which the phone
    /// wrote on its side (6: turn it a quarter clockwise).
    pub(crate) fn phone_photo() -> Vec<u8> {
        jpeg(&sideways(), &exif(6))
    }

    /// It stands up, fitted by its sides as it shows.
    #[test]
    fn a_phone_photo_stands_upright() {
        let data = phone_photo();
        for (picture, size) in [
            (whole(&data).expect("decoded"), (32, 64)),
            (fitted(&data, 16, 100).expect("decoded"), (16, 32)),
        ] {
            assert_eq!(picture.dimensions(), size);
            let top = picture.get_pixel(size.0 / 2, 2);
            let bottom = picture.get_pixel(size.0 / 2, size.1 - 3);
            assert!(top[0] > 200 && top[2] < 60, "{top:?}");
            assert!(bottom[2] > 200 && bottom[0] < 60, "{bottom:?}");
        }
        let plain = whole(&jpeg(&sideways(), &[])).expect("decoded");
        assert_eq!(plain.dimensions(), (64, 32));
    }

    /// A photo in Display P3 shows the colours it was taken in.
    #[test]
    fn a_wide_photo_is_shown_in_srgb() {
        let profile = crate::icc::tests::display_p3();
        let mut segment = vec![0xFF, 0xE2];
        segment.extend((profile.len() as u16 + 16).to_be_bytes());
        segment.extend(b"ICC_PROFILE\0\x01\x01");
        segment.extend(&profile);
        let red = image::RgbImage::from_pixel(16, 16, image::Rgb([234, 51, 35]));
        let shown = fitted(&jpeg(&red, &segment), 16, 16).expect("decoded");
        let pixel = shown.get_pixel(8, 8);
        assert!(
            pixel[0] >= 250 && pixel[1] < 25 && pixel[2] < 25,
            "{pixel:?}"
        );
        let plain = fitted(&jpeg(&red, &[]), 16, 16).expect("decoded");
        assert!(plain.get_pixel(8, 8)[1] > 40, "without one it stays");
    }

    /// Whichever decoder read it: Blood's give an opaque picture as RGBA.
    #[test]
    fn an_opaque_picture_shrinks_the_same_with_alpha_or_without() {
        let rgb = image::RgbImage::from_fn(97, 61, |x, y| {
            image::Rgb([(x * 7 + y) as u8, (y * 11) as u8, (x * y) as u8])
        });
        let small = |picture: DynamicImage| picture.thumbnail(40, 40).into_rgba8();
        let with = small(DynamicImage::ImageRgb8(rgb.clone()).into_rgba8().into());
        assert!(small(rgb.into()) == with);
    }

    /// Blood's decoders, where they're built, against the image crate's: a
    /// JPEG, a PNG and a WebP of see-through and of opaque pixels. Blood's
    /// JPEGs are libjpeg-turbo's to the byte, from which zune-jpeg 0.5.15
    /// rounds up to 3 away.
    #[test]
    fn bloods_decoders_give_the_same_pixels() {
        let clear = RgbaImage::from_fn(97, 61, |x, y| {
            image::Rgba([
                (x * 7 + y) as u8,
                (y * 11) as u8,
                (x * y) as u8,
                (x * 3) as u8,
            ])
        });
        let opaque = DynamicImage::ImageRgba8(clear.clone()).into_rgb8();
        let mut files = vec![jpeg(&opaque, &[])];
        for format in [image::ImageFormat::Png, image::ImageFormat::WebP] {
            for picture in [DynamicImage::from(clear.clone()), opaque.clone().into()] {
                let mut data = std::io::Cursor::new(Vec::new());
                picture.write_to(&mut data, format).expect("written");
                files.push(data.into_inner());
            }
        }
        for data in files {
            let (decoder, _) = opened(&data, decode_limits::sent()).expect("opened");
            let blood = faster(&data, &decoder);
            let ours = DynamicImage::from_decoder(decoder).expect("decoded");
            if let Some(blood) = blood {
                let format = image::guess_format(&data).expect("known");
                let most = if format == image::ImageFormat::Jpeg {
                    3
                } else {
                    0
                };
                let ours = ours.into_rgba8();
                let apart = blood.iter().zip(ours.iter());
                let apart = apart.map(|(a, b)| a.abs_diff(*b)).max();
                assert!(apart <= Some(most), "{format:?}: {apart:?}");
            }
        }
    }

    /// Photos dropped on the window together were all decoded at once, each
    /// held at its own size.
    #[test]
    fn large_pictures_decode_a_few_at_a_time_and_small_ones_at_once() {
        let file = |side: u32| {
            let mut data = std::io::Cursor::new(Vec::new());
            image::RgbImage::new(side, side)
                .write_to(&mut data, image::ImageFormat::Bmp)
                .expect("a picture");
            data.into_inner()
        };
        let (small, large) = (file(64), file(2400));
        let others = Room::take(ROOM).expect("a large one's");
        let (done, decoded) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || {
            done.send(fitted(&small, 16, 16).is_some()).expect("sent");
            done.send(fitted(&large, 16, 16).is_some()).expect("sent");
        });
        let long = std::time::Duration::from_secs(60);
        assert_eq!(decoded.recv_timeout(long), Ok(true), "a small one goes");
        let short = std::time::Duration::from_millis(100);
        assert!(decoded.recv_timeout(short).is_err(), "a large one waits");
        drop(others);
        assert_eq!(decoded.recv_timeout(long), Ok(true));
        thread.join().expect("ended");
    }

    /// A JPEG's size comes from its head alone, and from the whole file when
    /// what's before it is longer.
    #[cfg(feature = "discord")]
    #[test]
    fn a_files_size_is_the_one_it_decodes_at() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join("a.jpg");
        let size = |data: &[u8]| {
            std::fs::write(&path, data).expect("written");
            size_of(&path)
        };
        let mut photo = phone_photo();
        assert_eq!(size(&photo), Some((32, 64)));
        photo.resize(JPEG_HEAD as usize * 2, 0);
        assert_eq!(size(&photo), Some((32, 64)));
        // Five comments of 64 KB before the picture.
        let mut comment = vec![0xFF, 0xFE, 0xFF, 0xFF];
        comment.resize(2 + 0xFFFF, b' ');
        let late = jpeg(&sideways(), &comment.repeat(5));
        assert!(late.len() > JPEG_HEAD as usize);
        assert_eq!(size(&late), Some((64, 32)));
        assert_eq!(size(b"not a picture"), None);
        let mut bitmap = std::io::Cursor::new(Vec::new());
        sideways()
            .write_to(&mut bitmap, image::ImageFormat::Bmp)
            .expect("a bitmap");
        assert_eq!(size(bitmap.get_ref()), None, "Discord shows it as a file");
    }

    #[test]
    fn what_is_no_picture_gives_none() {
        assert!(fitted(b"", 10, 10).is_none());
        assert!(fitted(b"not a picture", 10, 10).is_none());
        assert!(whole(&[0xFF, 0xD8, 0xFF]).is_err());
    }
}
