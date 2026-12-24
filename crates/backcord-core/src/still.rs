//! A still picture as it's meant to be seen: turned as its EXIF says, as a
//! phone writes a photo taken upright, and in the screen's colours
//! (`icc.rs`). Browsers, and Discord's client in one, show it so.

use image::{DynamicImage, ImageDecoder as _, RgbaImage, metadata::Orientation};

use crate::{decode_limits, icc::ToSrgb};

/// A picture as its file has it, and what to do to it.
struct Still {
    picture: DynamicImage,
    turn: Orientation,
    colours: Option<ToSrgb>,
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
        Ok(Self {
            picture: DynamicImage::from_decoder(decoder)?,
            turn,
            colours,
        })
    }

    /// Whether it's turned by a quarter, which swaps its sides.
    fn on_its_side(&self) -> bool {
        matches!(
            self.turn,
            Orientation::Rotate90
                | Orientation::Rotate270
                | Orientation::Rotate90FlipH
                | Orientation::Rotate270FlipH
        )
    }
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
        turn,
        colours,
    } = still;
    let small = if picture.width() > width || picture.height() > height {
        crate::chat::shrunk(picture, width, height)
    } else {
        picture.into_rgba8()
    };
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

    #[test]
    fn what_is_no_picture_gives_none() {
        assert!(fitted(b"", 10, 10).is_none());
        assert!(fitted(b"not a picture", 10, 10).is_none());
        assert!(whole(&[0xFF, 0xD8, 0xFF]).is_err());
    }
}
