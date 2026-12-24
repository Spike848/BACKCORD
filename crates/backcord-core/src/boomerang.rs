//! A moving picture kept to be played forth and back ([`Boomerang`]): a GIF
//! or a video chosen as the window's background or the DM home's icon. Its
//! pictures are decoded once, in order, and kept small (packed, or whole
//! when they're an icon's), as a video can't be decoded backwards; one is
//! then read from any place at once. It slows to a stop at either end and
//! sets off the other way, so the loop has no jump.

use std::path::Path;

/// The most of it kept, in ms, and how many pictures a second.
const MOST_MS: u32 = 12_000;
/// Over 30, so a GIF at 33 a second keeps each of its own.
const FPS: u32 = 34;
/// Pictures up to this many pixels are kept whole, see-through parts and all.
const WHOLE: u32 = 200 * 200;
const QUALITY: u8 = 88;
/// How long it takes to stop at an end, and to set off again, at the most.
const TURN_MS: f32 = 700.0;

enum Kept {
    Whole(Vec<u8>),
    /// As a JPEG, or a PNG for one with see-through parts.
    Packed(Vec<u8>),
}

pub struct Boomerang {
    pub width: u32,
    pub height: u32,
    frames: Vec<Kept>,
    /// When each one's over, in ms from the first's start.
    ends: Vec<u32>,
}

impl Boomerang {
    /// The pictures of `file`, within `width` by `height`, each changed by
    /// `each` (as RGBA, with its size); none for a still, or what can't be
    /// read. It takes seconds: not for the window's thread.
    pub fn read(
        file: &Path,
        width: u32,
        height: u32,
        each: impl Fn(&mut Vec<u8>, u32, u32),
    ) -> Option<Self> {
        let picture = crate::chat::decode_picture_at(file, width, height)?;
        let delays = &picture.animation.as_ref()?.delays;
        let shown = crate::mq2_gif::thinned(delays, FPS);
        let (width, height) = (picture.width, picture.height);
        let mut made = Self {
            width,
            height,
            frames: Vec::new(),
            ends: Vec::new(),
        };
        let mut end = 0;
        for (mut rgba, delay) in picture.frames().zip(shown) {
            let Some(delay) = delay else {
                continue;
            };
            each(&mut rgba, width, height);
            made.frames.push(if width * height <= WHOLE {
                Kept::Whole(rgba)
            } else {
                Kept::Packed(packed(&rgba, width, height)?)
            });
            end += delay.clamp(1, 1000);
            made.ends.push(end);
            if end >= MOST_MS {
                break;
            }
        }
        (made.frames.len() > 1).then_some(made)
    }

    pub fn len(&self) -> usize {
        self.frames.len()
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    /// The picture showing `ms` after it began to play.
    pub fn at(&self, ms: u64) -> usize {
        let length = self.ends.last().copied().unwrap_or(1).max(1);
        let place = place(ms, length as f32) as u32;
        let index = self.ends.partition_point(|end| *end <= place);
        index.min(self.frames.len().saturating_sub(1))
    }

    /// The picture at `index`, as RGBA.
    pub fn frame(&self, index: usize) -> Option<Vec<u8>> {
        match self.frames.get(index)? {
            Kept::Whole(rgba) => Some(rgba.clone()),
            Kept::Packed(data) => {
                let picture = image::load_from_memory(data).ok()?;
                Some(picture.into_rgba8().into_raw())
            }
        }
    }
}

fn packed(rgba: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    if rgba.chunks_exact(4).any(|pixel| pixel[3] != 255) {
        use image::ImageEncoder as _;
        image::codecs::png::PngEncoder::new(&mut data)
            .write_image(rgba, width, height, image::ExtendedColorType::Rgba8)
            .ok()?;
        return Some(data);
    }
    let rgb: Vec<u8> = rgba
        .chunks_exact(4)
        .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
        .collect();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut data, QUALITY)
        .encode(&rgb, width, height, image::ExtendedColorType::Rgb8)
        .ok()?;
    Some(data)
}

/// Where along its `length` it is `ms` after it began, both in ms: forth,
/// then back, at its own pace but round the ends, where it slows and sets
/// off evenly.
fn place(ms: u64, length: f32) -> f32 {
    let turn = TURN_MS.min(length / 2.0);
    let leg = length + turn;
    let along = (ms as f64 % (2.0 * f64::from(leg))) as f32;
    let (along, back) = if along < leg {
        (along, false)
    } else {
        (along - leg, true)
    };
    let gone = if along < turn {
        along * along / (2.0 * turn)
    } else if along < length {
        along - turn / 2.0
    } else {
        length - (leg - along).powi(2) / (2.0 * turn)
    };
    let gone = gone.clamp(0.0, length);
    if back { length - gone } else { gone }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_goes_forth_and_back_with_no_jump_and_slows_at_the_ends() {
        let length = 4000.0;
        let round = 2 * (4000 + 700);
        assert!(place(0, length) < 0.01 && place(round, length) < 0.01);
        assert!((place(round / 2, length) - length).abs() < 0.01);
        let mut last = 0.0;
        for ms in (0..=round).step_by(10) {
            let now = place(ms, length);
            assert!((now - last).abs() <= 10.1, "at {ms}: {last} to {now}");
            last = now;
        }
        assert!(place(100, length) < 10.0, "it sets off slowly");
        // Its own pace in between.
        assert!((place(2100, length) - place(2000, length) - 100.0).abs() < 0.1);
        // One shorter than two turns still gets to its end.
        assert!((place(150, 100.0) - 100.0).abs() < 0.01);
    }

    #[test]
    fn a_gif_is_kept_whole_and_read_from_any_place() {
        let gif = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testing/fixtures/gifs/hello.gif"
        );
        let kept = Boomerang::read(Path::new(gif), 120, 120, |_, _, _| {}).expect("it moves");
        assert!(kept.len() > 1);
        let pixels = (kept.width * kept.height * 4) as usize;
        for index in [kept.len() - 1, 0] {
            assert_eq!(kept.frame(index).expect("a picture").len(), pixels);
        }
        assert_eq!(kept.at(0), 0);
        let still = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../packaging/themes/discord.png"
        );
        assert!(Boomerang::read(Path::new(still), 120, 120, |_, _, _| {}).is_none());
    }

    #[cfg(feature = "discord")]
    #[test]
    fn a_video_is_kept_as_small_pictures() {
        let video = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testing/fixtures/video-clip.mp4"
        );
        let kept = Boomerang::read(Path::new(video), 1280, 720, |rgba, _, _| rgba.fill(255))
            .expect("it moves");
        let white = kept.frame(kept.len() - 1).expect("its last picture");
        assert_eq!(white.len(), (kept.width * kept.height * 4) as usize);
        assert!(white.iter().all(|value| *value > 250), "each was changed");
    }
}
