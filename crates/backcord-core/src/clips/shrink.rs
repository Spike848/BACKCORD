//! Compress Large Files (Plugins): a picture or a video larger than a
//! channel takes, made smaller until it fits. A picture is made a JPEG,
//! smaller and at a lower quality step by step; a video is decoded and
//! encoded again as H264 at the bitrate its length leaves, at most 30
//! frames a second and no larger than that bitrate shows well, with its
//! sound as stereo Opus at 64 kbps, in an MP4 as BACKCORD's clips are.

use std::{fs::File, io::BufReader, path::Path, sync::Arc, time::Instant};

use anyhow::{Context, Result, anyhow, bail, ensure};
use backcord_discord::rtp::Codec;

use super::{Audio, Frame, Taken};
use crate::video::{Next, Video};

/// What the sound takes of a video's budget.
const SOUND_KBPS: u32 = 64;
/// Fewer than this and a video isn't worth watching: refused.
const LEAST_KBPS: u32 = 80;
/// A picture shown at most this often, in ms: 30 a second.
const FRAME_MS: u64 = 33;
/// Samples of both channels in 20 ms at 48 kHz.
const SOUND_FRAME: usize = 960 * 2;

/// Whether a file, by its name, is a picture this makes smaller.
pub fn is_picture(name: &str) -> bool {
    let name = name.to_lowercase();
    [".png", ".jpg", ".jpeg", ".webp", ".bmp", ".tif", ".tiff"]
        .iter()
        .any(|end| name.ends_with(end))
}

/// Whether a file, by its name, is a video this encodes again.
pub fn is_video(name: &str) -> bool {
    let name = name.to_lowercase();
    [
        ".mp4", ".mov", ".mkv", ".webm", ".avi", ".m4v", ".wmv", ".flv",
    ]
    .iter()
    .any(|end| name.ends_with(end))
}

/// `picture` laid on white: a JPEG has no alpha, and the colour its clear
/// pixels hold, often black, isn't meant to be seen.
fn on_white(picture: &image::RgbaImage) -> image::RgbImage {
    let mut laid = image::RgbImage::new(picture.width(), picture.height());
    for (to, from) in laid.pixels_mut().zip(picture.pixels()) {
        let alpha = u32::from(from[3]);
        for (to, from) in to.0.iter_mut().zip(from.0) {
            let mixed = u32::from(from) * alpha + 255 * (255 - alpha);
            *to = ((mixed + 127) / 255) as u8;
        }
    }
    laid
}

/// A picture as a JPEG of at most `budget` bytes, upright, as the JPEG
/// doesn't say how it's turned.
pub fn picture(data: &[u8], budget: u64) -> Result<Vec<u8>> {
    if moves(|| Some(std::io::Cursor::new(data))).unwrap_or(false) {
        bail!("the picture moves, and would stop");
    }
    let image = crate::still::upright(data, image::Limits::default())
        .context("not a picture BACKCORD can read")?;
    let image = image::DynamicImage::ImageRgb8(if image.color().has_alpha() {
        on_white(&image.into_rgba8())
    } else {
        image.into_rgb8()
    });
    let (width, height) = (image.width(), image.height());
    // Its sides shrink by this much each round once quality can't help.
    let mut scale = 1.0f64;
    for _ in 0..12 {
        let smaller = (scale < 1.0).then(|| {
            image.resize(
                ((f64::from(width) * scale) as u32).max(1),
                ((f64::from(height) * scale) as u32).max(1),
                image::imageops::FilterType::Lanczos3,
            )
        });
        let resized = smaller.as_ref().unwrap_or(&image);
        for quality in [88, 78, 68] {
            let mut out = Vec::new();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality)
                .encode_image(resized)
                .context("could not write the picture")?;
            if out.len() as u64 <= budget {
                return Ok(out);
            }
        }
        scale *= 0.8;
    }
    bail!("the picture doesn't fit even made smaller")
}

/// What a picture waiting to go can be written as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Png,
    Jpeg,
    WebP,
}

impl Format {
    pub const ALL: [Self; 3] = [Self::Png, Self::Jpeg, Self::WebP];

    pub fn name(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Jpeg => "JPEG",
            Self::WebP => "WebP",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::WebP => "webp",
        }
    }

    /// What a file's name says it is.
    pub fn of(name: &str) -> Option<Self> {
        let (_, extension) = name.rsplit_once('.')?;
        match extension.to_lowercase().as_str() {
            "png" => Some(Self::Png),
            "jpg" | "jpeg" => Some(Self::Jpeg),
            "webp" => Some(Self::WebP),
            _ => None,
        }
    }
}

/// Whether the picture `open` gives moves, as a PNG or a WebP may; none where
/// it can't be read, or is of another format than [`Format`]'s.
fn moves<R: std::io::BufRead + std::io::Seek>(open: impl Fn() -> Option<R>) -> Option<bool> {
    let format = image::ImageReader::new(open()?)
        .with_guessed_format()
        .ok()?
        .format()?;
    match format {
        image::ImageFormat::Png => image::codecs::png::PngDecoder::new(open()?)
            .ok()?
            .is_apng()
            .ok(),
        image::ImageFormat::WebP => Some(
            image::codecs::webp::WebPDecoder::new(open()?)
                .ok()?
                .has_animation(),
        ),
        image::ImageFormat::Jpeg => Some(false),
        _ => None,
    }
}

/// How large the picture at `path` is, as it shows; none for a file that
/// isn't one of [`Format`]'s, or that moves, which would stop.
pub fn measured(path: &Path) -> Option<(u32, u32)> {
    use image::{ImageDecoder as _, metadata::Orientation};
    let open = || File::open(path).ok().map(BufReader::new);
    let format = image::ImageReader::new(open()?)
        .with_guessed_format()
        .ok()?
        .format()?;
    if moves(open)? {
        return None;
    }
    let mut decoder = image::ImageReader::with_format(open()?, format)
        .into_decoder()
        .ok()?;
    let (width, height) = decoder.dimensions();
    let on_its_side = matches!(
        decoder.orientation(),
        Ok(Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH)
    );
    Some(if on_its_side {
        (height, width)
    } else {
        (width, height)
    })
}

/// `percent` of a side, at least a pixel.
pub fn scaled((width, height): (u32, u32), percent: u32) -> (u32, u32) {
    let side = |side: u32| (u64::from(side) * u64::from(percent) / 100).max(1) as u32;
    (side(width), side(height))
}

/// A picture written again at `percent` of its sides, as `format`: upright
/// and in sRGB, as neither is said in what's written.
pub fn rewritten(data: &[u8], percent: u32, format: Format) -> Result<Vec<u8>> {
    let mut picture = crate::still::whole(data).context("not a picture BACKCORD can read")?;
    let to = scaled(picture.dimensions(), percent);
    if to != picture.dimensions() {
        let filter = image::imageops::FilterType::Lanczos3;
        picture = image::imageops::resize(&picture, to.0, to.1, filter);
    }
    let mut out = Vec::new();
    match format {
        Format::Jpeg => image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90)
            .encode_image(&on_white(&picture)),
        Format::Png => {
            picture.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        }
        Format::WebP => picture.write_to(
            &mut std::io::Cursor::new(&mut out),
            image::ImageFormat::WebP,
        ),
    }
    .context("could not write the picture")?;
    Ok(out)
}

/// The video at `path` as an MP4 of at most `budget` bytes: tried at 90% of
/// what fits, then less, as the encoder can go over. It's read from the disk
/// as it decodes, never whole: a recording can be of gigabytes.
pub fn video(path: &Path, budget: u64) -> Result<Vec<u8>> {
    for share in [0.9, 0.7, 0.5] {
        let out = encoded(path, budget, share)?;
        if out.len() as u64 <= budget {
            return Ok(out);
        }
    }
    bail!("the video doesn't fit even compressed")
}

/// The side of a picture as high as `tallest` at most, from `width` by
/// `height`, never larger, both even.
fn fitted(width: u32, height: u32, tallest: u32) -> (u32, u32) {
    let scale = (f64::from(tallest) / f64::from(width.min(height).max(1))).min(1.0);
    let even = |side: u32| ((f64::from(side) * scale) as u32 & !1).max(2);
    (even(width), even(height))
}

/// The video encoded once, for `share` of `budget`.
fn encoded(path: &Path, budget: u64, share: f64) -> Result<Vec<u8>> {
    use crate::encode::{Colours, Effort, Encoder};
    let file = File::open(path).context("could not read the video")?;
    let mut video = Video::try_open(BufReader::new(file), true)
        .map_err(|why| anyhow!("not a video BACKCORD can read ({why:?})"))?;
    let duration = video
        .duration_ms
        .filter(|&ms| ms > 0)
        .context("the video doesn't say how long it is")?;
    let seconds = duration as f64 / 1000.0;
    let sound = video.sound.is_some();
    let total = budget as f64 * 8.0 / 1000.0 / seconds * share;
    let kbps = (total - f64::from(if sound { SOUND_KBPS } else { 0 })).max(0.0) as u32;
    ensure!(kbps >= LEAST_KBPS, "the video is too long to fit");
    let tallest = match kbps {
        2500.. => 1080,
        1200.. => 720,
        600.. => 480,
        _ => 360,
    };
    let (width, height) = fitted(video.width, video.height, tallest);
    let mut encoder = Encoder::new(
        Codec::H264,
        width,
        height,
        30,
        kbps,
        Effort::High,
        false,
        Colours::Bt601,
    )?;
    let mut opus = backcord_discord::opus::Encoder::new(
        2,
        backcord_discord::opus::Application::Audio,
        SOUND_KBPS as i32 * 1000,
    )?;
    let mut resampler = video
        .sound
        .map(|(rate, channels)| crate::video_player::Resampler::new(rate, channels));
    let base = Instant::now();
    let at = |ms: u64| base + std::time::Duration::from_millis(ms);
    let mut rgba = vec![0u8; width as usize * height as usize * 4];
    let mut frames: Vec<Frame> = Vec::new();
    let (mut last_shown, mut last_key): (Option<u64>, Option<u64>) = (None, None);
    let mut pcm: Vec<f32> = Vec::new();
    let mut packet = vec![0u8; 4000];
    let mut sounds = Vec::new();
    let mut sound_start: Option<u64> = None;
    loop {
        match video.decode()? {
            Next::Picture(time) => {
                let ms = time.unwrap_or_else(|| last_shown.map_or(0, |last| last + FRAME_MS));
                if last_shown.is_some_and(|last| ms < last + FRAME_MS) {
                    continue;
                }
                last_shown = Some(ms);
                video.picture(&mut rgba, width, height)?;
                let keyframe = last_key.is_none_or(|last| ms >= last + 2000);
                let pts = ms * 90;
                let Some(made) = encoder.encode(&rgba, pts, keyframe)? else {
                    continue;
                };
                if frames.is_empty() && !made.keyframe {
                    continue;
                }
                if made.keyframe {
                    last_key = Some(ms);
                }
                frames.push(Frame {
                    at: at(ms),
                    rtp: pts as u32,
                    keyframe: made.keyframe,
                    data: Arc::from(made.data),
                });
            }
            Next::Sound(time) => {
                let Some(resampler) = resampler.as_mut() else {
                    continue;
                };
                let start = *sound_start.get_or_insert(time.unwrap_or(0));
                let heard = video.sound();
                resampler.follow(heard.rate, heard.channels);
                pcm.extend(resampler.run(heard.samples));
                while pcm.len() >= SOUND_FRAME {
                    let frame: Vec<f32> = pcm.drain(..SOUND_FRAME).collect();
                    let length = opus.encode_float(&frame, &mut packet)?;
                    let slot = sounds.len() as u64;
                    sounds.push((at(start + slot * 20), Arc::<[u8]>::from(&packet[..length])));
                }
            }
            Next::End => break,
        }
    }
    ensure!(
        !frames.is_empty(),
        "no picture of the video could be encoded"
    );
    let taken = Taken {
        codec: Codec::H264,
        width,
        height,
        frames,
        audio: if sounds.is_empty() {
            Vec::new()
        } else {
            vec![Audio {
                name: "Sound".into(),
                frames: sounds,
            }]
        },
    };
    let mut out = Vec::new();
    super::mp4::write(&taken, &mut out)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    /// A picture written again has the size and the format chosen; its clear
    /// parts go white in a JPEG and stay clear in the others.
    #[test]
    fn a_picture_is_written_at_the_size_and_format_chosen() {
        let clear = image::RgbaImage::from_pixel(40, 21, image::Rgba([0, 0, 0, 0]));
        let mut png = Vec::new();
        clear
            .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        for format in Format::ALL {
            let made = rewritten(&png, 50, format).unwrap();
            let folder = tempfile::tempdir().unwrap();
            let path = folder.path().join(format!("a.{}", format.extension()));
            std::fs::write(&path, &made).unwrap();
            assert_eq!(measured(&path), Some((20, 10)), "{format:?}");
            assert_eq!(Format::of("a.b.PNG"), Some(Format::Png));
            let pixel = image::load_from_memory(&made).unwrap().into_rgba8();
            let [red, .., alpha] = pixel.get_pixel(5, 5).0;
            if format == Format::Jpeg {
                assert!(red > 250 && alpha == 255);
            } else {
                assert_eq!(alpha, 0, "{format:?}");
            }
        }
        assert_eq!(scaled((3, 1), 25), (1, 1));
        assert!(rewritten(b"text", 100, Format::Png).is_err());
    }

    #[test]
    fn a_picture_gets_under_its_budget() {
        let mut noisy = image::RgbImage::new(800, 600);
        for (x, y, pixel) in noisy.enumerate_pixels_mut() {
            *pixel = image::Rgb([
                (x * 7 % 256) as u8,
                (y * 13 % 256) as u8,
                ((x ^ y) % 256) as u8,
            ]);
        }
        let mut png = Vec::new();
        image::DynamicImage::ImageRgb8(noisy)
            .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let budget = png.len() as u64 / 4;
        let made = picture(&png, budget).expect("smaller");
        assert!(made.len() as u64 <= budget);
        assert!(image::load_from_memory(&made).is_ok());
        assert!(picture(&png, 100).is_err(), "never smaller than can be");
    }

    #[test]
    fn a_phone_photo_gets_smaller_upright() {
        let made = picture(&crate::still::tests::phone_photo(), 100_000).expect("made");
        let made = image::load_from_memory(&made).unwrap().into_rgb8();
        assert_eq!(made.dimensions(), (32, 64));
        let (top, bottom) = (made.get_pixel(16, 2), made.get_pixel(16, 61));
        assert!(top[0] > 200 && top[2] < 60, "{top:?}");
        assert!(bottom[2] > 200 && bottom[0] < 60, "{bottom:?}");
    }

    /// Too large for the channel, one that moves went as a still JPEG of its
    /// first picture, and nothing said so.
    #[test]
    fn a_moving_picture_isnt_made_a_still_one() {
        let mut moving = Vec::new();
        let mut encoder = png::Encoder::new(&mut moving, 16, 16);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_animated(2, 0).unwrap();
        let mut writer = encoder.write_header().unwrap();
        for shade in [0, 200] {
            writer.set_frame_delay(100, 1000).unwrap();
            writer.write_image_data(&[shade; 16 * 16 * 4]).unwrap();
        }
        writer.finish().unwrap();
        assert!(picture(&moving, 100_000).is_err());
    }

    /// Laid over a clip, a phone's photo lay on its side.
    #[test]
    fn a_phone_photo_lies_upright_over_a_clip() {
        let laid = crate::clips::edit::image_overlay(&crate::still::tests::phone_photo())
            .expect("a picture");
        assert_eq!((laid.width, laid.height), (32, 64));
    }

    #[test]
    fn clear_parts_turn_white_not_black() {
        let mut png = Vec::new();
        image::RgbaImage::new(32, 32)
            .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let made = picture(&png, 100_000).expect("made");
        let made = image::load_from_memory(&made).unwrap().into_rgb8();
        let pixel = made.get_pixel(16, 16);
        assert!(pixel.0.iter().all(|channel| *channel > 250), "{pixel:?}");
    }

    /// Two seconds of moving noise, 640 by 480 at 30 a second, as an MP4.
    fn movie() -> Vec<u8> {
        use crate::encode::{Colours, Effort, Encoder};
        let (width, height) = (640u32, 480u32);
        let mut encoder = Encoder::new(
            Codec::H264,
            width,
            height,
            30,
            6000,
            Effort::Light,
            false,
            Colours::Bt601,
        )
        .unwrap();
        let base = Instant::now();
        let mut frames = Vec::new();
        for index in 0..60u64 {
            let rgba: Vec<u8> = (0..width * height * 4)
                .map(|at| ((u64::from(at) * 2654435761 + index * 97) >> 7) as u8)
                .collect();
            let ms = index * 33;
            if let Some(made) = encoder.encode(&rgba, ms * 90, index == 0).unwrap() {
                frames.push(Frame {
                    at: base + std::time::Duration::from_millis(ms),
                    rtp: (ms * 90) as u32,
                    keyframe: made.keyframe,
                    data: Arc::from(made.data),
                });
            }
        }
        let taken = Taken {
            codec: Codec::H264,
            width,
            height,
            frames,
            audio: Vec::new(),
        };
        let mut out = Vec::new();
        super::super::mp4::write(&taken, &mut out).unwrap();
        out
    }

    /// It's read from its file: a 2 GB recording used to take 2 GB of
    /// memory for as long as it was compressed.
    #[test]
    fn a_video_gets_under_its_budget() {
        let original = movie();
        let budget = original.len() as u64 / 3;
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("movie.mp4");
        std::fs::write(&path, &original).unwrap();
        let made = video(&path, budget).expect("smaller");
        assert!(made.len() as u64 <= budget, "{} > {budget}", made.len());
        let back = Video::try_open(Cursor::new(made.as_slice()), false).expect("it plays");
        assert!(back.width <= 640 && back.height <= 480);
    }

    #[test]
    fn sides_fit_never_grow_and_stay_even() {
        assert_eq!(fitted(1920, 1080, 720), (1280, 720));
        assert_eq!(fitted(641, 359, 720), (640, 358));
        assert_eq!(fitted(1080, 1920, 480), (480, 852));
    }

    #[test]
    fn files_are_told_apart_by_name() {
        assert!(is_picture("Cat.PNG") && is_video("clip.mov"));
        assert!(!is_picture("song.mp3") && !is_video("cat.gif"));
    }
}
