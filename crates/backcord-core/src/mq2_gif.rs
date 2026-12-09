//! GIF Converter (the window's `mq2.rs`): a picture or a video on this
//! PC made into a GIF that goes with the next message. A still picture
//! becomes a GIF of one frame; a moving one (GIF, WebP, APNG) or a video
//! keeps its frames, at most a minute of them, shrunk to fit a square of
//! the side asked and thinned to the frames a second asked. The frames are
//! decoded and written one at a time, straight to the GIF's file.

use std::{io::BufWriter, path::Path};

use image::{
    Delay, Frame, RgbaImage,
    codecs::gif::{GifEncoder, Repeat},
};

/// The largest file read.
const MOST: u64 = 300 * 1024 * 1024;
/// The side and the frames a second, when none are asked, and their range.
pub const SIDE: u32 = 480;
pub const FPS: u32 = 15;
const SIDES: std::ops::RangeInclusive<u32> = 32..=1280;
const RATES: std::ops::RangeInclusive<u32> = 1..=50;

/// The side as written in the settings: `SIDE` for none or nonsense.
pub fn side(written: &str) -> u32 {
    written
        .trim()
        .parse()
        .map_or(SIDE, |side: u32| side.clamp(*SIDES.start(), *SIDES.end()))
}

/// The frames a second as written in the settings.
pub fn fps(written: &str) -> u32 {
    written
        .trim()
        .parse()
        .map_or(FPS, |fps: u32| fps.clamp(*RATES.start(), *RATES.end()))
}

/// The GIF's name for a file's: its own with `.gif` in its extension's place.
pub fn name(source: &Path) -> String {
    let stem = source
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty())
        .unwrap_or("converted");
    format!("{stem}.gif")
}

/// How long each of the frames kept shows, so that no more than `fps` show
/// a second: a frame that comes too soon after the last kept is left out
/// (none), and its time goes to the one before.
pub fn thinned(delays: &[u32], fps: u32) -> Vec<Option<u32>> {
    let least = 1000 / fps.max(1);
    let mut kept: Vec<Option<u32>> = Vec::with_capacity(delays.len());
    let mut last: Option<usize> = None;
    for (index, delay) in delays.iter().enumerate() {
        match last {
            Some(before) if kept[before].unwrap_or(0) < least => {
                kept[before] = Some(kept[before].unwrap_or(0) + delay);
                kept.push(None);
            }
            _ => {
                kept.push(Some(*delay));
                last = Some(index);
            }
        }
    }
    kept
}

/// Makes `source` into a GIF at `into`, within `side` pixels each way and
/// `fps` frames a second. The error is in English, for the window to
/// translate.
pub fn convert(source: &Path, into: &Path, side: u32, fps: u32) -> Result<(), String> {
    let size = std::fs::metadata(source)
        .map_err(|_| "BACKCORD couldn't read the file.".to_owned())?
        .len();
    if size > MOST {
        return Err("The file is too large to convert to a GIF.".into());
    }
    let data = std::fs::read(source).map_err(|_| "BACKCORD couldn't read the file.".to_owned())?;
    let picture = decode(&data, side).ok_or_else(|| {
        "This file is neither a picture nor a video BACKCORD can read.".to_owned()
    })?;
    let file = std::fs::File::create(into).map_err(failed)?;
    let mut encoder = GifEncoder::new_with_speed(BufWriter::new(file), 10);
    encoder.set_repeat(Repeat::Infinite).map_err(failed)?;
    let (width, height) = (picture.width, picture.height);
    let frame = |rgba: Vec<u8>, millis: u32| {
        RgbaImage::from_raw(width, height, rgba)
            .map(|image| Frame::from_parts(image, 0, 0, Delay::from_numer_denom_ms(millis, 1)))
            .ok_or_else(|| failed(()))
    };
    match &picture.animation {
        Some(animation) => {
            let shown = thinned(&animation.delays, fps);
            for (rgba, millis) in picture.frames().zip(shown) {
                if let Some(millis) = millis {
                    encoder
                        .encode_frame(frame(rgba, millis.max(20))?)
                        .map_err(failed)?;
                }
            }
        }
        None => encoder
            .encode_frame(frame(picture.rgba.to_vec(), 100)?)
            .map_err(failed)?,
    }
    Ok(())
}

/// What's said when the GIF can't be written, whatever went wrong.
fn failed<E>(_: E) -> String {
    "BACKCORD couldn't write the GIF.".to_owned()
}

/// The file as a picture: a picture's own decoder first, then a video's.
fn decode(data: &[u8], side: u32) -> Option<crate::chat::Picture> {
    if let Some(picture) = crate::chat::decode_picture(data, side, side) {
        return Some(picture);
    }
    #[cfg(feature = "discord")]
    {
        crate::video::decode_animation(data, side, side)
    }
    #[cfg(not(feature = "discord"))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::AnimationDecoder;

    #[test]
    fn frames_too_close_give_their_time_to_the_one_before() {
        // 100 a second thinned to 10: one frame in ten stays, each 100 ms.
        let kept = thinned(&[10; 30], 10);
        assert_eq!(kept.iter().flatten().count(), 3);
        assert!(kept.iter().flatten().all(|millis| *millis == 100));
        // Slow ones all stay as they are.
        assert_eq!(thinned(&[200, 300], 15), [Some(200), Some(300)]);
        assert_eq!(thinned(&[], 15), []);
    }

    #[test]
    fn the_settings_fall_back_and_stay_in_range() {
        assert_eq!(
            (side(""), side("abc"), side("9999"), side("200")),
            (SIDE, SIDE, 1280, 200)
        );
        assert_eq!((fps(""), fps("0"), fps("24")), (FPS, 1, 24));
        assert_eq!(name(Path::new("/x/holiday.final.mp4")), "holiday.final.gif");
        assert_eq!(name(Path::new("")), "converted.gif");
    }

    #[test]
    fn a_png_becomes_a_gif_of_one_frame_and_a_moving_gif_keeps_its_frames() {
        let folder = tempfile::tempdir().unwrap();
        let png = folder.path().join("still.png");
        image::RgbaImage::from_pixel(64, 32, image::Rgba([200, 30, 30, 255]))
            .save(&png)
            .unwrap();
        let made = folder.path().join("still.gif");
        convert(&png, &made, 32, 15).unwrap();
        let read = |path: &Path| {
            let file = std::io::BufReader::new(std::fs::File::open(path).unwrap());
            let frames = image::codecs::gif::GifDecoder::new(file)
                .unwrap()
                .into_frames()
                .collect_frames()
                .unwrap();
            let size = frames[0].buffer().dimensions();
            (frames.len(), size)
        };
        assert_eq!(read(&made), (1, (32, 16)), "shrunk to fit, its shape kept");
        // A GIF of six fast frames at 5 a second: fewer frames, as long.
        let moving = folder.path().join("moving.gif");
        {
            let file = std::fs::File::create(&moving).unwrap();
            let mut encoder = GifEncoder::new(file);
            for index in 0..6u8 {
                let shade = image::Rgba([index * 40, 0, 0, 255]);
                encoder
                    .encode_frame(Frame::from_parts(
                        RgbaImage::from_pixel(16, 16, shade),
                        0,
                        0,
                        Delay::from_numer_denom_ms(100, 1),
                    ))
                    .unwrap();
            }
        }
        let made = folder.path().join("made.gif");
        convert(&moving, &made, 480, 5).unwrap();
        assert_eq!(read(&made), (3, (16, 16)));
        // What's no picture says so.
        let text = folder.path().join("notes.txt");
        std::fs::write(&text, "hello").unwrap();
        assert!(convert(&text, &made, 480, 15).is_err());
    }
}
