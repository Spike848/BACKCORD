//! A moving picture kept to be played forth and back ([`Boomerang`]): a GIF
//! or a video chosen as the window's background or the DM home's icon. Its
//! pictures are decoded once, in order, and kept small (packed, or whole
//! when they're an icon's), as a video can't be decoded backwards; one is
//! then read from any place at once. The first few stay in memory and the
//! rest go to a file of its own ([`Shelf`]), or 12 seconds would take tens
//! of megabytes for as long as BACKCORD runs. It slows to a stop at either
//! end and sets off the other way, so the loop has no jump.

use std::{
    fs::File,
    io::{Read as _, Seek as _, SeekFrom, Write as _},
    path::Path,
    sync::{Mutex, PoisonError},
};

/// The most of it kept, in ms, and how many pictures a second.
const MOST_MS: u32 = 12_000;
/// Over 30, so a GIF at 33 a second keeps each of its own.
const FPS: u32 = 34;
/// Pictures up to this many pixels are kept whole, see-through parts and all.
const WHOLE: u32 = 200 * 200;
const QUALITY: u8 = 88;
/// How long it takes to stop at an end, and to set off again, at the most.
const TURN_MS: f32 = 700.0;

/// The bytes of its pictures kept in memory: all of a short, small one.
const IN_MEMORY: usize = 2 * 1024 * 1024;
/// The most of them in memory where no file can be made: it plays as far as
/// they go.
const WITHOUT_FILE: usize = 64 * 1024 * 1024;

/// Pictures' bytes, one after another.
#[derive(Default)]
struct Shelf {
    kept: Vec<Place>,
    /// Those in memory take this much.
    memory: usize,
    /// The system's temporary folder has it, and it goes as this drops, or
    /// with the process.
    file: Option<Mutex<File>>,
    end: u64,
    /// No file could be made, or it took no more.
    full: bool,
}

enum Place {
    Memory(Box<[u8]>),
    File { at: u64, length: usize },
}

impl Shelf {
    /// Keeps `bytes` after the others; whether there was room.
    fn keep(&mut self, bytes: Vec<u8>) -> bool {
        if self.memory + bytes.len() > IN_MEMORY {
            if !self.full {
                match self.write(&bytes) {
                    Ok(place) => {
                        self.kept.push(place);
                        return true;
                    }
                    Err(error) => {
                        tracing::warn!(%error, "a moving background stays in memory");
                        self.full = true;
                    }
                }
            }
            if self.memory + bytes.len() > WITHOUT_FILE {
                return false;
            }
        }
        self.memory += bytes.len();
        self.kept.push(Place::Memory(bytes.into_boxed_slice()));
        true
    }

    fn write(&mut self, bytes: &[u8]) -> std::io::Result<Place> {
        let file = match &mut self.file {
            Some(file) => file,
            none => none.insert(Mutex::new(tempfile::tempfile()?)),
        };
        let file = file.get_mut().unwrap_or_else(PoisonError::into_inner);
        // Past one cut short, too.
        file.seek(SeekFrom::Start(self.end))?;
        file.write_all(bytes)?;
        let at = self.end;
        self.end += bytes.len() as u64;
        Ok(Place::File {
            at,
            length: bytes.len(),
        })
    }

    fn read(&self, index: usize) -> Option<std::borrow::Cow<'_, [u8]>> {
        match self.kept.get(index)? {
            Place::Memory(bytes) => Some((&**bytes).into()),
            Place::File { at, length } => {
                let mut file = self.file.as_ref()?.lock().ok()?;
                file.seek(SeekFrom::Start(*at)).ok()?;
                let mut bytes = vec![0; *length];
                file.read_exact(&mut bytes).ok()?;
                Some(bytes.into())
            }
        }
    }
}

pub struct Boomerang {
    pub width: u32,
    pub height: u32,
    /// Its pictures: as RGBA when they're `whole`, else each as a JPEG, or
    /// a PNG for one with see-through parts.
    frames: Shelf,
    whole: bool,
    /// When each one's over, in ms from the first's start.
    ends: Vec<u32>,
}

impl Boomerang {
    /// The bytes of its pictures that stay in memory.
    pub fn in_memory(&self) -> usize {
        self.frames.memory
    }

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
            frames: Shelf::default(),
            whole: width * height <= WHOLE,
            ends: Vec::new(),
        };
        let mut end = 0;
        for (mut rgba, delay) in picture.frames().zip(shown) {
            let Some(delay) = delay else {
                continue;
            };
            each(&mut rgba, width, height);
            let bytes = if made.whole {
                rgba
            } else {
                packed(&rgba, width, height)?
            };
            if !made.frames.keep(bytes) {
                break;
            }
            end += delay.clamp(1, 1000);
            made.ends.push(end);
            if end >= MOST_MS {
                break;
            }
        }
        (made.len() > 1).then_some(made)
    }

    pub fn len(&self) -> usize {
        self.frames.kept.len()
    }

    pub fn is_empty(&self) -> bool {
        self.frames.kept.is_empty()
    }

    /// The picture showing `ms` after it began to play.
    pub fn at(&self, ms: u64) -> usize {
        let length = self.ends.last().copied().unwrap_or(1).max(1);
        let place = place(ms, length as f32) as u32;
        let index = self.ends.partition_point(|end| *end <= place);
        index.min(self.len().saturating_sub(1))
    }

    /// The picture at `index`, as RGBA.
    pub fn frame(&self, index: usize) -> Option<Vec<u8>> {
        let bytes = self.frames.read(index)?;
        if self.whole {
            return Some(bytes.into_owned());
        }
        unpacked(&bytes)
    }
}

/// The pixels of a picture as [`packed`], as RGBA. A JPEG's are decoded
/// straight into it: through the `image` crate they'd come without their
/// alpha, in a buffer of their own, to be gone over again, for each picture
/// a moving background shows.
fn unpacked(bytes: &[u8]) -> Option<Vec<u8>> {
    use zune_jpeg::zune_core::{
        bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions,
    };
    if !bytes.starts_with(&[0xff, 0xd8]) {
        let picture = image::load_from_memory(bytes).ok()?;
        return Some(picture.into_rgba8().into_raw());
    }
    // As the `image` crate asks for it, but for the alpha.
    let options = DecoderOptions::default()
        .set_strict_mode(false)
        .jpeg_set_out_colorspace(ColorSpace::RGBA);
    zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(bytes), options)
        .decode()
        .inspect_err(|error| tracing::debug!(%error, "could not read a background's picture"))
        .ok()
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

    /// However long it is, only the first few of its pictures stay in
    /// memory, and each reads back as it was, in any order.
    #[test]
    fn a_long_ones_pictures_go_to_a_file() {
        let mut shelf = Shelf::default();
        let picture = |index: usize| vec![index as u8; IN_MEMORY / 4 + index];
        for index in 0..20 {
            assert!(shelf.keep(picture(index)));
        }
        assert!(shelf.memory <= IN_MEMORY, "{} in memory", shelf.memory);
        for index in (0..20).rev().chain([7, 0, 19]) {
            assert!(shelf.read(index).expect("kept")[..] == picture(index)[..]);
        }
        assert!(shelf.read(20).is_none());
    }

    #[test]
    fn with_no_file_it_stays_in_memory_up_to_its_most() {
        let mut shelf = Shelf {
            full: true,
            ..Shelf::default()
        };
        let mut kept = 0;
        while shelf.keep(vec![0; WITHOUT_FILE / 8]) {
            kept += 1;
        }
        assert_eq!((kept, shelf.memory), (8, WITHOUT_FILE));
    }

    /// Pixels that vary in every way, `alpha` see-through.
    fn varied(width: u32, height: u32, alpha: u8) -> Vec<u8> {
        (0..width * height)
            .flat_map(|at| {
                let (x, y) = (at % width, at / width);
                let grain = (at.wrapping_mul(2_654_435_761) >> 27) as u8;
                [
                    (x * 255 / width) as u8,
                    ((x / 8 + y / 8) % 2 * 200) as u8 + grain,
                    (y * 255 / height) as u8,
                    alpha,
                ]
            })
            .collect()
    }

    /// A picture read straight into RGBA is, to the byte, the one the
    /// `image` crate reads, whatever its width.
    #[test]
    fn a_picture_is_read_as_the_image_crate_reads_it() {
        for (width, height) in [(1280, 720), (640, 360), (359, 201), (17, 9), (7, 5)] {
            for alpha in [255, 100] {
                let data = packed(&varied(width, height, alpha), width, height).expect("packed");
                let picture = image::load_from_memory(&data).expect("read");
                let ours = unpacked(&data).expect("read");
                assert!(ours == picture.into_rgba8().into_raw(), "{width}x{height}");
            }
        }
    }

    /// Measures reading a background's picture both ways.
    /// `cargo test --profile measure -p backcord-core --lib measure_a_background -- --ignored --nocapture`
    #[test]
    #[ignore = "a measurement"]
    fn measure_a_background() {
        let data = packed(&varied(1280, 720, 255), 1280, 720).expect("packed");
        let time = |read: &dyn Fn() -> usize| {
            let began = std::time::Instant::now();
            for _ in 0..200 {
                assert_eq!(std::hint::black_box(read()), 1280 * 720 * 4);
            }
            began.elapsed() / 200
        };
        let image = time(&|| {
            let picture = image::load_from_memory(&data).expect("read");
            picture.into_rgba8().into_raw().len()
        });
        let straight = time(&|| unpacked(&data).expect("read").len());
        println!("a 1280 by 720 picture: {image:?} through image, {straight:?} straight");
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
