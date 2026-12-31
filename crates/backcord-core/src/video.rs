//! Video files, through native/video.c: MP4, MOV, WebM and Matroska, with
//! H264, VP8, VP9 or AV1 pictures, and HEVC where vendor/ffmpeg-src builds
//! its decoder, and AAC, Opus, MP3, Vorbis or FLAC sound. Tenor and
//! Giphy GIFs reach Discord as MP4s, which BACKCORD decodes into an animation as
//! it does a GIF's frames; [`crate::video_player`] plays the rest.

use std::{
    ffi::{c_char, c_int, c_uchar, c_uint, c_void},
    io::{Read, Seek, SeekFrom},
};

use anyhow::{Context as _, Result, bail};

pub use crate::chat::fit;
use crate::{
    chat::{Animation, AnimationReader, Picture, Pixels},
    decode::CardFunctions,
};

#[repr(C)]
struct Raw {
    _private: [u8; 0],
}

#[repr(C)]
#[derive(Default)]
struct Info {
    width: c_int,
    height: c_int,
    duration_ms: i64,
    sample_rate: c_int,
    channels: c_int,
    problem: c_int,
    codec: [c_char; 32],
}

impl Info {
    /// Its pictures' codec, as FFmpeg names it; empty when the file
    /// didn't say.
    fn codec(&self) -> String {
        let codec: Vec<u8> = self
            .codec
            .iter()
            .take_while(|&&byte| byte != 0)
            .map(|&byte| byte as u8)
            .collect();
        String::from_utf8_lossy(&codec).into_owned()
    }

    /// Why the file didn't open, from video.c's `PROBLEM_` value.
    fn unplayable(&self) -> Unplayable {
        let codec = self.codec();
        match self.problem {
            1 => Unplayable::Damaged,
            2 => Unplayable::NoDecoder(codec),
            4 => Unplayable::DecodeFailed(codec),
            _ => Unplayable::Unsupported,
        }
    }
}

/// A picture waiting to be drawn: its planes, under half the bytes of its
/// RGBA, or that when it's of a kind only [`Video::picture`] draws.
pub struct Undrawn {
    pub width: u32,
    pub height: u32,
    bytes: Vec<u8>,
    /// video.c's number for its planes' colours; none for RGBA.
    colours: Option<c_int>,
}

impl Undrawn {
    /// The bytes of the planes of a picture: Y, then U and V, each half as
    /// wide and as high, rounded up.
    fn planes(width: u32, height: u32) -> usize {
        let chroma = width.div_ceil(2) as usize * height.div_ceil(2) as usize;
        width as usize * height as usize + 2 * chroma
    }

    /// Writes it as RGBA into `rgba`, which it fills.
    pub fn draw(&self, rgba: &mut [u8]) {
        assert_eq!(
            rgba.len(),
            self.width as usize * self.height as usize * 4,
            "a picture's room"
        );
        let Some(colours) = self.colours else {
            rgba.copy_from_slice(&self.bytes);
            return;
        };
        assert_eq!(self.bytes.len(), Self::planes(self.width, self.height));
        // SAFETY: both hold a picture of this size, as checked.
        let done = unsafe {
            backcord_video_colour(
                self.bytes.as_ptr(),
                self.width as c_int,
                self.height as c_int,
                colours,
                rgba.as_mut_ptr(),
            )
        };
        debug_assert_eq!(done, 0, "libyuv refuses only a picture with no size");
    }

    /// Its room, for another.
    pub fn into_spare(self) -> Vec<u8> {
        self.bytes
    }

    #[cfg(test)]
    pub fn blank(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            bytes: vec![0; width as usize * height as usize * 4],
            colours: None,
        }
    }
}

/// Why a video can't play here, as Discord's own player words it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unplayable {
    /// Its headers can't be read.
    Damaged,
    /// No decoder here takes its pictures' codec (FFmpeg's name), as
    /// ProRes, or an iPhone's HEVC on a build without FFmpeg's decoder.
    NoDecoder(String),
    /// Its pictures are in a form BACKCORD can't show.
    Unsupported,
    /// The decoder for its codec failed on it.
    DecodeFailed(String),
}

impl Unplayable {
    /// A codec as people know it, from FFmpeg's name.
    fn codec(name: &str) -> String {
        match name {
            "h264" => "H.264".into(),
            "hevc" => "HEVC (H.265)".into(),
            "mpeg4" => "MPEG-4".into(),
            "prores" => "ProRes".into(),
            name => name.to_uppercase(),
        }
    }
}

/// What the person reads, as Discord's player has it: a title, and on the
/// line under it, why, when that's known.
impl std::fmt::Display for Unplayable {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        const CANT_PLAY: &str = "This video can't play on this device";
        match self {
            Self::Damaged => formatter.write_str(
                "This video file looks damaged\nIts headers can't be read. Download it to try another app.",
            ),
            Self::NoDecoder(codec) if codec == "hevc" => write!(
                formatter,
                "{CANT_PLAY}\nThis device has no decoder for HEVC (H.265) video."
            ),
            Self::NoDecoder(codec) if !codec.is_empty() => write!(
                formatter,
                "{CANT_PLAY}\nThis device has no decoder for {} video.",
                Self::codec(codec)
            ),
            Self::NoDecoder(_) | Self::Unsupported => formatter.write_str(CANT_PLAY),
            Self::DecodeFailed(codec) if !codec.is_empty() => write!(
                formatter,
                "This video couldn't be played\nThe {} decoder failed on it. Try again, or download it.",
                Self::codec(codec)
            ),
            Self::DecodeFailed(_) => formatter.write_str("This video couldn't be played"),
        }
    }
}

impl std::error::Error for Unplayable {}

type ReadFn = unsafe extern "C" fn(*mut c_void, *mut u8, c_int) -> c_int;
type SeekFn = unsafe extern "C" fn(*mut c_void, i64, c_int) -> i64;

unsafe extern "C" {
    fn backcord_video_open(
        source: *mut c_void,
        read: ReadFn,
        seek: SeekFn,
        threads: c_uint,
        sound: c_int,
        info: *mut Info,
        cards: *const CardFunctions,
    ) -> *mut Raw;
    fn backcord_video_use_processor(video: *mut Raw) -> c_int;
    fn backcord_video_shown_at(video: *mut Raw, width: c_int, height: c_int);
    fn backcord_video_next(video: *mut Raw, time_ms: *mut i64, pictures: c_int) -> c_int;
    fn backcord_video_picture(
        video: *mut Raw,
        rgba: *mut c_uchar,
        width: c_int,
        height: c_int,
    ) -> c_int;
    fn backcord_video_plain(video: *const Raw) -> c_int;
    fn backcord_video_swap(
        video: *mut Raw,
        bytes: *mut c_void,
        width: c_int,
        height: c_int,
    ) -> c_int;
    fn backcord_video_planes(
        video: *mut Raw,
        i420: *mut c_uchar,
        width: c_int,
        height: c_int,
    ) -> c_int;
    fn backcord_video_colour(
        i420: *const c_uchar,
        width: c_int,
        height: c_int,
        colours: c_int,
        rgba: *mut c_uchar,
    ) -> c_int;
    fn backcord_video_sound(
        video: *const Raw,
        frames: *mut c_int,
        rate: *mut c_int,
        channels: *mut c_int,
    ) -> *const f32;
    fn backcord_video_seek(video: *mut Raw, time_ms: i64) -> c_int;
    fn backcord_video_times(video: *mut Raw, times: *mut i64, most: c_int) -> c_int;
    fn backcord_video_free(video: *mut Raw);
}

/// FFmpeg's `AVSEEK_SIZE`: asks for the file's size rather than moving.
const SEEK_SIZE: c_int = 0x10000;

/// video.c's `CARD_FAILED`: the graphics card can't go on with the pictures.
const CARD_FAILED: c_int = -3;

/// video.c's `SOUND_ONLY`: a file's sound, without pictures.
const SOUND_ONLY: c_int = 2;

/// How much of a video becomes an animation; the rest is left out.
const ANIMATION_MS: u64 = 60_000;
/// The most pictures such an animation keeps: a minute at 60 a second.
const ANIMATION_FRAMES: usize = 3600;

/// Whether the bytes start as a video file does: an MP4 or MOV's `ftyp`
/// box, or WebM's EBML header.
pub fn is_video(data: &[u8]) -> bool {
    data.get(4..8) == Some(b"ftyp") || data.starts_with(&[0x1a, 0x45, 0xdf, 0xa3])
}

/// Where a video file is read from: memory, or a file still downloading.
pub trait Source: Read + Seek + Send {
    /// The file's whole size, once it's known.
    fn size(&mut self) -> Option<u64>;
}

impl<T: AsRef<[u8]> + Send> Source for std::io::Cursor<T> {
    fn size(&mut self) -> Option<u64> {
        Some(self.get_ref().as_ref().len() as u64)
    }
}

/// A file on disk, read as FFmpeg asks for it.
impl Source for std::io::BufReader<std::fs::File> {
    fn size(&mut self) -> Option<u64> {
        self.get_ref().metadata().ok().map(|file| file.len())
    }
}

impl Source for AnimationReader {
    fn size(&mut self) -> Option<u64> {
        match self {
            Self::Memory(reader) => reader.size(),
            Self::Disk(reader) => reader.get_ref().metadata().ok().map(|kept| kept.len()),
            Self::Kept(reader) => reader.get_ref().length(),
        }
    }
}

unsafe extern "C" fn read_source(source: *mut c_void, buffer: *mut u8, size: c_int) -> c_int {
    // SAFETY: the source is the Video's, alive while FFmpeg reads; the
    // buffer holds `size` bytes.
    let (source, buffer) = unsafe {
        (
            &mut *source.cast::<Box<dyn Source + '_>>(),
            std::slice::from_raw_parts_mut(buffer, size.max(0) as usize),
        )
    };
    match source.read(buffer) {
        Ok(read) => read as c_int,
        Err(error) => {
            tracing::debug!(%error, "stopped reading a video");
            -1
        }
    }
}

unsafe extern "C" fn seek_source(source: *mut c_void, offset: i64, whence: c_int) -> i64 {
    // SAFETY: as in read_source.
    let source = unsafe { &mut *source.cast::<Box<dyn Source + '_>>() };
    let to = match whence {
        SEEK_SIZE => return source.size().map_or(-1, |size| size as i64),
        0 => SeekFrom::Start(offset.max(0) as u64),
        1 => SeekFrom::Current(offset),
        2 => match source.size() {
            Some(size) => SeekFrom::Start((size as i64 + offset).max(0) as u64),
            None => return -1,
        },
        _ => return -1,
    };
    source.seek(to).map_or(-1, |at| at as i64)
}

/// Decoded sound: interleaved samples, one a channel.
pub struct Sound<'a> {
    pub rate: u32,
    pub channels: usize,
    pub samples: &'a [f32],
}

/// What [`Video::decode`] decoded.
#[derive(Debug, PartialEq, Eq)]
pub enum Next {
    /// A picture, which [`Video::picture`] writes out, showing at this time
    /// in milliseconds, when the file says.
    Picture(Option<u64>),
    /// Sound, which [`Video::sound`] gives, starting at this time.
    Sound(Option<u64>),
    End,
}

/// A video file being decoded.
pub struct Video<'a> {
    raw: *mut Raw,
    /// Boxed twice so FFmpeg holds a thin pointer that stays put.
    source: Box<Box<dyn Source + 'a>>,
    pub width: u32,
    pub height: u32,
    /// How long it plays, when the file says.
    pub duration_ms: Option<u64>,
    /// Its sound's sample rate and channels, when it has sound and BACKCORD was
    /// asked for it.
    pub sound: Option<(u32, usize)>,
    /// Its pictures' codec, as FFmpeg names it.
    pub codec: String,
    /// What it was opened with, to open it again.
    asked: (c_int, usize),
    given: Given,
}

/// How far a video has been given since it last moved, for the processor to
/// go on from there when the graphics card fails.
#[derive(Default)]
struct Given {
    /// Where it moved to.
    moved_to: u64,
    /// The last picture's and sound's time.
    picture: Option<Last>,
    sound: Option<Last>,
    /// The last given before the card failed: up to there, all that comes on
    /// the way from the keyframe was given already.
    pictures_until: Option<Last>,
    sound_until: Option<Last>,
}

/// A time, and how many were given with it: an encoder's first sound may all
/// come at 0.
#[derive(Clone, Copy)]
struct Last {
    time: u64,
    count: u32,
}

impl Given {
    /// Whether something at `time` was given before. The first that wasn't
    /// ends the asking.
    fn again(until: &mut Option<Last>, time: Option<u64>) -> bool {
        if let (Some(last), Some(time)) = (until.as_mut(), time) {
            if time < last.time {
                return true;
            }
            if time == last.time && last.count > 0 {
                last.count -= 1;
                return true;
            }
        }
        *until = None;
        false
    }

    /// Counts one given at `time`.
    fn count(last: &mut Option<Last>, time: Option<u64>) {
        match (last.as_mut(), time) {
            (Some(last), Some(time)) if last.time == time => last.count += 1,
            (_, Some(time)) => *last = Some(Last { time, count: 1 }),
            (_, None) => {}
        }
    }

    /// Starts over from what was given, and says where to read from.
    fn resume(&mut self, sound: bool) -> u64 {
        self.pictures_until = self.picture;
        self.sound_until = self.sound;
        let place = |last: Option<Last>| last.map_or(self.moved_to, |last| last.time);
        if sound {
            place(self.picture).min(place(self.sound))
        } else {
            place(self.picture)
        }
    }
}

// SAFETY: the decoders keep no thread-local state; one thread uses a video at
// a time, and its source is Send.
unsafe impl Send for Video<'_> {}

impl<'a> Video<'a> {
    /// Opens the file's first video, when it has one BACKCORD can decode, and
    /// with `sound`, its sound.
    pub fn open(source: impl Source + 'a, sound: bool) -> Option<Self> {
        Self::try_open(source, sound).ok()
    }

    /// As [`Self::open`], saying why when it can't. Pictures up to 1080p decode
    /// on four threads at most, larger ones on eight; AV1 on three, and four at
    /// 4K.
    pub fn try_open(source: impl Source + 'a, sound: bool) -> Result<Self, Unplayable> {
        Self::open_on(source, sound, None)
    }

    /// As [`Self::try_open`], with `cards` decoding the pictures it takes.
    /// When they fail, at any point, the processor goes on from the picture
    /// after the last one given ([`Self::go_on_without_card`]).
    pub(crate) fn open_on(
        source: impl Source + 'a,
        sound: bool,
        cards: Option<&'static CardFunctions>,
    ) -> Result<Self, Unplayable> {
        let threads = std::thread::available_parallelism().map_or(1, |cores| cores.get().min(8));
        Self::open_as(source, c_int::from(sound), threads, cards)
    }

    /// Says the size its next pictures will be asked for at, so the graphics
    /// card can hand them over smaller. [`Self::picture`] takes any other too.
    pub(crate) fn shown_at(&mut self, width: u32, height: u32) {
        // SAFETY: raw is a live video.
        unsafe { backcord_video_shown_at(self.raw, width as c_int, height as c_int) }
    }

    /// Puts the processor's decoder in the graphics card's place, which failed,
    /// and goes back to the keyframe before what it hasn't given yet. What it
    /// gave doesn't come again.
    fn go_on_without_card(&mut self) -> Result<()> {
        tracing::info!("the processor goes on with the video");
        let from = self.given.resume(self.sound.is_some());
        // SAFETY: raw is a live video.
        let ready = unsafe { backcord_video_use_processor(self.raw) } == 1;
        // SAFETY: as above.
        if ready && unsafe { backcord_video_seek(self.raw, from as i64) } >= 0 {
            return Ok(());
        }
        // One that can't move goes on from its start, opened again.
        let before = self.source.stream_position();
        self.source
            .seek(SeekFrom::Start(0))
            .context("could not start the video over")?;
        let (sound, threads) = self.asked;
        let (raw, _) = Self::open_raw(&mut *self.source, sound, threads, None);
        if raw.is_null() {
            // A read given up on for a move: FFmpeg goes on from where it
            // left the file.
            if let Ok(before) = before {
                self.source.seek(SeekFrom::Start(before)).ok();
            }
            bail!("could not open the video again");
        }
        // SAFETY: the last one is freed once, and nothing points to it.
        unsafe { backcord_video_free(std::mem::replace(&mut self.raw, raw)) };
        Ok(())
    }

    /// Whether the graphics card decodes it still, which this ends.
    #[cfg(test)]
    fn was_on_card(&mut self) -> bool {
        // SAFETY: raw is a live video.
        unsafe { backcord_video_use_processor(self.raw) == 1 }
    }

    /// Opens only the sound of a file, which needn't have pictures, such as
    /// an MP3 or an Ogg file; [`Self::decode_sound`] decodes it.
    pub fn open_sound(source: impl Source + 'a) -> Option<Self> {
        Self::open_as(source, SOUND_ONLY, 1, None).ok()
    }

    /// As [`Self::open`], decoding on up to `threads` threads.
    fn open_with(source: impl Source + 'a, sound: bool, threads: usize) -> Option<Self> {
        Self::open_as(source, c_int::from(sound), threads, None).ok()
    }

    /// Opens what `sound` asks for, as video.c's `backcord_video_open` takes it.
    fn open_as(
        source: impl Source + 'a,
        sound: c_int,
        threads: usize,
        cards: Option<&'static CardFunctions>,
    ) -> Result<Self, Unplayable> {
        let mut source: Box<Box<dyn Source + 'a>> = Box::new(Box::new(source));
        let (raw, info) = Self::open_raw(&mut *source, sound, threads, cards);
        if raw.is_null() {
            return Err(info.unplayable());
        }
        let codec = info.codec();
        Ok(Self {
            raw,
            source,
            width: info.width as u32,
            height: info.height as u32,
            duration_ms: u64::try_from(info.duration_ms).ok(),
            sound: (info.sample_rate > 0 && info.channels > 0)
                .then_some((info.sample_rate as u32, info.channels as usize)),
            codec,
            asked: (sound, threads),
            given: Given::default(),
        })
    }

    /// Opens the file `source` is at the start of, which stays put, and lives
    /// as long as what this gives; null when it can't.
    fn open_raw(
        source: *mut Box<dyn Source + 'a>,
        sound: c_int,
        threads: usize,
        cards: Option<&'static CardFunctions>,
    ) -> (*mut Raw, Info) {
        let mut info = Info::default();
        // SAFETY: the source stays boxed in the video for as long as FFmpeg reads it.
        let raw = unsafe {
            backcord_video_open(
                source.cast(),
                read_source,
                seek_source,
                threads as c_uint,
                sound,
                &mut info,
                cards.map_or(std::ptr::null(), std::ptr::from_ref),
            )
        };
        (raw, info)
    }

    /// Decodes up to the next picture or sound, in the order the file has them.
    pub fn decode(&mut self) -> Result<Next> {
        self.next(true).map(|next| next.expect("pictures come"))
    }

    /// Decodes up to the next sound, reading past pictures and keeping them
    /// for [`Self::decode`]: in a file, sound can trail the pictures it plays
    /// with by a second. None at the end of the sound, or when no more
    /// pictures can be kept.
    pub fn decode_sound(&mut self) -> Result<Option<Option<u64>>> {
        Ok(self.next(false)?.map(|next| match next {
            Next::Sound(time) => time,
            _ => unreachable!("only sound comes"),
        }))
    }

    fn next(&mut self, pictures: bool) -> Result<Option<Next>> {
        loop {
            let mut time_ms = -1;
            // SAFETY: raw is a live video.
            let got = unsafe { backcord_video_next(self.raw, &mut time_ms, c_int::from(pictures)) };
            let time = u64::try_from(time_ms).ok();
            let given = &mut self.given;
            match got {
                1 if Given::again(&mut given.pictures_until, time) => {}
                1 => {
                    Given::count(&mut given.picture, time);
                    return Ok(Some(Next::Picture(time)));
                }
                2 if Given::again(&mut given.sound_until, time) => {}
                2 => {
                    Given::count(&mut given.sound, time);
                    return Ok(Some(Next::Sound(time)));
                }
                0 => return Ok(Some(Next::End)),
                3 => return Ok(None),
                CARD_FAILED => self.go_on_without_card()?,
                -2 => return Err(Unplayable::Unsupported.into()),
                _ => bail!("could not decode the video ({got})"),
            }
        }
    }

    /// The times of up to `most` of its pictures, in the order they show,
    /// from the file's packets: none is decoded, so they come at once. It's
    /// read to its end, so it decodes nothing after. None when a picture's
    /// time isn't in the file.
    fn picture_times(&mut self, most: usize) -> Option<Vec<u64>> {
        let mut times = vec![0_i64; most];
        // SAFETY: raw is a live video, and times holds `most`.
        let count = unsafe {
            backcord_video_times(self.raw, times.as_mut_ptr(), c_int::try_from(most).ok()?)
        };
        times.truncate(usize::try_from(count).ok()?);
        times
            .into_iter()
            .map(|time| u64::try_from(time).ok())
            .collect()
    }

    /// Writes the picture [`Self::decode`] gave last into `rgba` at `width` by
    /// `height`.
    pub fn picture(&mut self, rgba: &mut [u8], width: u32, height: u32) -> Result<()> {
        if rgba.len() < width as usize * height as usize * 4 || width == 0 || height == 0 {
            bail!(
                "a {width}×{height} picture doesn't fit {} bytes",
                rgba.len()
            );
        }
        // SAFETY: rgba holds `height` rows of `width * 4` bytes.
        let done = unsafe {
            backcord_video_picture(self.raw, rgba.as_mut_ptr(), width as c_int, height as c_int)
        };
        if done < 0 {
            bail!("could not convert the video's picture");
        }
        Ok(())
    }

    /// The picture [`Self::decode`] gave last at `width` by `height`, to draw
    /// later, in the room of `spare` when it fits. Asked for once a picture:
    /// its planes may be the caller's from then on.
    pub fn undrawn(&mut self, spare: Option<Vec<u8>>, width: u32, height: u32) -> Result<Undrawn> {
        if width == 0 || height == 0 {
            bail!("a {width}×{height} picture has no pixels");
        }
        let sized = |spare: Vec<u8>, length: usize| {
            if spare.len() == length {
                spare
            } else {
                vec![0; length]
            }
        };
        let spare = spare.unwrap_or_default();
        let made = |bytes, colours| Undrawn {
            width,
            height,
            bytes,
            colours,
        };
        // SAFETY: raw is a live video.
        let colours = unsafe { backcord_video_plain(self.raw) };
        if colours < 0 {
            let mut bytes = sized(spare, width as usize * height as usize * 4);
            self.picture(&mut bytes, width, height)?;
            return Ok(made(bytes, None));
        }
        let length = Undrawn::planes(width, height);
        let (across, down) = (width as c_int, height as c_int);
        let mut bytes = spare;
        // SAFETY: bytes is a Vec<u8>, which the card's decoder swaps its own
        // with during the call.
        let swapped =
            unsafe { backcord_video_swap(self.raw, (&raw mut bytes).cast(), across, down) };
        if swapped != 0 {
            if bytes.len() != length {
                bail!("the graphics card's picture isn't {width}×{height}");
            }
            return Ok(made(bytes, Some(colours)));
        }
        let mut bytes = sized(bytes, length);
        // SAFETY: bytes holds the planes of a picture of this size.
        if unsafe { backcord_video_planes(self.raw, bytes.as_mut_ptr(), across, down) } < 0 {
            bail!("could not take the video's picture");
        }
        Ok(made(bytes, Some(colours)))
    }

    /// The sound [`Self::decode`] gave last. Its rate and channels can
    /// differ from what the file said when it opened.
    pub fn sound(&self) -> Sound<'_> {
        let (mut frames, mut rate, mut channels) = (0, 0, 0);
        // SAFETY: the samples stay in the video until the next call on it,
        // which borrowing self forbids meanwhile, and hold `frames` of
        // `channels` each.
        unsafe {
            let samples = backcord_video_sound(self.raw, &mut frames, &mut rate, &mut channels);
            if samples.is_null() || frames <= 0 || rate <= 0 || channels <= 0 {
                return Sound {
                    rate: 0,
                    channels: 0,
                    samples: &[],
                };
            }
            Sound {
                rate: rate as u32,
                channels: channels as usize,
                samples: std::slice::from_raw_parts(samples, frames as usize * channels as usize),
            }
        }
    }

    /// Moves to the last keyframe at or before `time_ms`; what comes before
    /// that time is for the caller to skip.
    pub fn seek(&mut self, time_ms: u64) -> Result<()> {
        self.given = Given {
            moved_to: time_ms,
            ..Given::default()
        };
        // SAFETY: raw is a live video.
        if unsafe { backcord_video_seek(self.raw, time_ms as i64) } < 0 {
            bail!("could not move to {time_ms} ms in the video");
        }
        Ok(())
    }
}

impl Drop for Video<'_> {
    fn drop(&mut self) {
        // SAFETY: raw came from backcord_video_open and is freed once, before its source.
        unsafe { backcord_video_free(self.raw) };
    }
}

/// A video as an animation that fits `width` by `height`, as a GIF is:
/// silent, looping, at most a minute of it. Each picture shows until the
/// next one's time, and the last until the video's end, as a GIF's often
/// lingers; any without a time, and a last the file gives no end, as long as
/// the one before. A video that fails partway shows what came before.
pub fn decode_animation(data: &[u8], width: u32, height: u32) -> Option<Picture> {
    decode_kept_animation(data, width, height, None)
}

/// [`decode_animation`], reading the frames from `kept` when it's `data`'s
/// file, rather than from a copy of `data`.
pub(crate) fn decode_kept_animation(
    data: &[u8],
    width: u32,
    height: u32,
    kept: Option<&std::path::Path>,
) -> Option<Picture> {
    timed_animation(data, width, height, kept)
        .or_else(|| decoded_animation(data, width, height, kept))
}

/// [`decode_kept_animation`] with the pictures' times read from the file's
/// packets and only the first picture decoded: a GIF that's a video shows
/// as soon as it arrives, rather than once each of its pictures decoded.
/// None when the file doesn't say each picture's time, or has one picture.
fn timed_animation(
    data: &[u8],
    width: u32,
    height: u32,
    kept: Option<&std::path::Path>,
) -> Option<Picture> {
    let mut scan = Video::open_with(std::io::Cursor::new(data), false, 1)?;
    let duration_ms = scan.duration_ms;
    // One past the most kept says whether the file ends there.
    let times = scan.picture_times(ANIMATION_FRAMES + 1)?;
    drop(scan);
    if times.len() < 2 {
        return None;
    }
    let mut video = Video::open_with(std::io::Cursor::new(data), false, 1)?;
    let (width, height) = fit(video.width, video.height, width, height);
    loop {
        match video.decode().ok()? {
            Next::Picture(_) => break,
            Next::Sound(_) => {}
            Next::End => return None,
        }
    }
    let mut rgba = vec![0; width as usize * height as usize * 4];
    video.picture(&mut rgba, width, height).ok()?;
    // As `decoded_animation` times them.
    let mut delays = Vec::new();
    let mut delay = 100;
    let mut before = times[0];
    let mut ended = true;
    for &time in &times[1..] {
        if time > before {
            delay = (time - before).min(10_000) as u32;
        }
        delays.push(delay);
        before = time.max(before);
        if before >= ANIMATION_MS || delays.len() >= ANIMATION_FRAMES {
            ended = false;
            break;
        }
    }
    delays.push(match duration_ms {
        Some(end) if ended && end > before => (end - before).min(10_000) as u32,
        _ => delay,
    });
    Some(Picture {
        width,
        height,
        rgba: Pixels::new(width, height, rgba),
        animation: Some(Animation::video(data, kept, delays)),
    })
}

/// [`decode_kept_animation`] decoding each picture for its time.
fn decoded_animation(
    data: &[u8],
    width: u32,
    height: u32,
    kept: Option<&std::path::Path>,
) -> Option<Picture> {
    let mut video = Video::open(std::io::Cursor::new(data), false)?;
    let (width, height) = fit(video.width, video.height, width, height);
    let mut first = None;
    let mut delays = Vec::new();
    let (mut start, mut delay) = (None::<u64>, 100);
    let mut ended = false;
    loop {
        let time = match video.decode() {
            Ok(Next::Picture(time)) => time,
            Ok(Next::Sound(_)) => continue,
            Ok(Next::End) => {
                ended = true;
                break;
            }
            Err(error) => {
                tracing::debug!(%error, "could not decode a video's picture");
                break;
            }
        };
        if first.is_none() {
            let mut rgba = vec![0; width as usize * height as usize * 4];
            video.picture(&mut rgba, width, height).ok()?;
            first = Some(rgba);
        }
        let shows = match start {
            None => time.unwrap_or(0),
            Some(before) => {
                let time = time.unwrap_or(before + u64::from(delay));
                if time > before {
                    delay = (time - before).min(10_000) as u32;
                }
                delays.push(delay);
                time.max(before)
            }
        };
        start = Some(shows);
        // Pictures whose times don't move on would otherwise run to the end
        // of the file.
        if shows >= ANIMATION_MS || delays.len() >= ANIMATION_FRAMES {
            break;
        }
    }
    let last = start?;
    delays.push(match video.duration_ms {
        Some(end) if ended && end > last => (end - last).min(10_000) as u32,
        _ => delay,
    });
    let rgba = first?;
    let animation = (delays.len() > 1).then(|| Animation::video(data, kept, delays));
    Some(Picture {
        width,
        height,
        rgba: Pixels::new(width, height, rgba),
        animation,
    })
}

/// A video animation's pictures from the first, at `width` by `height`, each
/// decoded as it's taken. One thread decodes them: they're small, and come
/// one at a time.
pub(crate) fn frames(
    file: AnimationReader,
    width: u32,
    height: u32,
) -> Box<dyn Iterator<Item = Vec<u8>>> {
    let Some(mut video) = Video::open_with(file, false, 1) else {
        return Box::new(std::iter::empty());
    };
    Box::new(std::iter::from_fn(move || {
        loop {
            match video.decode().ok()? {
                Next::Picture(_) => {
                    let mut rgba = vec![0; width as usize * height as usize * 4];
                    video.picture(&mut rgba, width, height).ok()?;
                    return Some(rgba);
                }
                Next::Sound(_) => {}
                Next::End => return None,
            }
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file whose headers can't be read is damaged; why the others can't
    /// play reads as Discord's player has it.
    #[test]
    fn a_video_that_cant_play_says_why() {
        let mut damaged = b"\0\0\0\x18ftypisom\0\0\0\0isom".to_vec();
        damaged.resize(4096, 0xff);
        let why = Video::try_open(std::io::Cursor::new(damaged), true)
            .err()
            .expect("it doesn't open");
        assert_eq!(why, Unplayable::Damaged);
        assert_eq!(
            why.to_string(),
            "This video file looks damaged\nIts headers can't be read. Download it to try another app."
        );
        assert_eq!(
            Unplayable::NoDecoder("hevc".into()).to_string(),
            "This video can't play on this device\nThis device has no decoder for HEVC (H.265) video."
        );
        assert_eq!(
            Unplayable::DecodeFailed("h264".into()).to_string(),
            "This video couldn't be played\nThe H.264 decoder failed on it. Try again, or download it."
        );
        let Ok(opened) = Video::try_open(std::io::Cursor::new(fixture("video-aac.mp4")), false)
        else {
            panic!("it opens");
        };
        assert_eq!(opened.codec, "h264");
    }

    fn fixture(name: &str) -> Vec<u8> {
        std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../testing/fixtures")
                .join(name),
        )
        .unwrap()
    }

    #[test]
    fn recognises_video_files() {
        assert!(is_video(b"\0\0\0\x20ftypisom"));
        assert!(is_video(&[0x1a, 0x45, 0xdf, 0xa3, 1]));
        assert!(!is_video(b"GIF89a"));
        assert!(!is_video(b"\x89PNG\r\n\x1a\n"));
    }

    #[test]
    fn fits_without_enlarging() {
        assert_eq!(fit(498, 280, 360, 270), (360, 202));
        assert_eq!(fit(100, 50, 360, 270), (100, 50));
    }

    #[test]
    fn decodes_videos_into_animations() {
        // An animated AVIF, as vxtwitter makes of a GIF, is an AV1 video too.
        for name in [
            "gif-h264.mp4",
            "gif-vp9.webm",
            "gif-av1.mp4",
            "gif-animated.avif",
        ] {
            let data = fixture(name);
            let picture =
                crate::chat::decode_picture(&data, 32, 32).unwrap_or_else(|| panic!("{name}"));
            assert_eq!((picture.width, picture.height), (32, 18), "{name}");
            assert_eq!(
                picture.animation.as_ref().unwrap().delays,
                [100; 10],
                "{name}"
            );
            let frames: Vec<_> = picture.frames().collect();
            assert_eq!(frames.len(), 10, "{name}");
            assert_eq!(frames[0], *picture.rgba, "{name}");
            // The test pattern moves, so the pictures differ.
            assert_ne!(frames[0], frames[5], "{name}");
            assert!(picture.rgba.chunks_exact(4).all(|pixel| pixel[3] == 255));
        }
        assert!(decode_animation(b"\0\0\0\x20ftypisom not really", 32, 32).is_none());
    }

    /// The pictures' times read from the packets are those decoding each
    /// gives, with the same first picture, B-frames and sound too, and far
    /// sooner.
    #[test]
    fn times_an_animation_from_its_packets_as_decoding_would() {
        let mut names = vec![
            "gif-animated.avif",
            "gif-av1-10bit.mp4",
            "gif-av1.mp4",
            "gif-h264.mp4",
            "gif-h264-444.mp4",
            "gif-mandelbrot.mp4",
            "gif-vp9.webm",
            "gif-vp9-alpha.webm",
            "video-aac.mp4",
            "video-clip.mp4",
            "video-fragmented.mp4",
            "video-h264.mkv",
            "video-opus.webm",
        ];
        if cfg!(hevcdec) {
            names.extend(["gif-hevc.mp4", "gif-hevc-10bit.mov", "video-hevc.mov"]);
        }
        use std::time::{Duration, Instant};
        let (mut timing, mut decoding) = (Duration::ZERO, Duration::ZERO);
        for name in names {
            let data = fixture(name);
            let started = Instant::now();
            let timed = timed_animation(&data, 64, 64, None).unwrap_or_else(|| panic!("{name}"));
            timing += started.elapsed();
            let started = Instant::now();
            let decoded = decoded_animation(&data, 64, 64, None).unwrap();
            decoding += started.elapsed();
            assert_eq!(
                timed.animation.as_ref().unwrap().delays,
                decoded.animation.as_ref().unwrap().delays,
                "{name}"
            );
            assert_eq!(*timed.rgba, *decoded.rgba, "{name}");
        }
        assert!(
            timing < decoding,
            "{timing:?} timing, {decoding:?} decoding"
        );
    }

    /// A picture larger than BACKCORD decodes, in a file that says it's small,
    /// ends the video before anything is allocated for it.
    #[test]
    fn a_picture_larger_than_its_file_says_isnt_decoded() {
        let file = fixture("gif-vp9.webm");
        // The first keyframe's start code, a byte into its packet.
        let at = file
            .windows(3)
            .position(|bytes| bytes == [0x49, 0x83, 0x42])
            .expect("a VP9 keyframe");
        // 16384 by 16384: each side less one, in 16 bits, half a byte along.
        let mut vp9 = file.clone();
        vp9[at + 3] = vp9[at + 3] & 0xf0 | 0x3;
        vp9[at + 4..at + 7].copy_from_slice(&[0xff, 0xf3, 0xff]);
        vp9[at + 7] = vp9[at + 7] & 0x0f | 0xf0;
        // 16383 by 16383, as VP8 says it.
        let mut vp8 = file;
        let codec = vp8
            .windows(5)
            .position(|bytes| bytes == b"V_VP9")
            .expect("its codec");
        vp8[codec + 4] = b'8';
        vp8[at - 1..at + 9]
            .copy_from_slice(&[0x10, 0, 0, 0x9d, 0x01, 0x2a, 0xff, 0x3f, 0xff, 0x3f]);
        for (name, data) in [("VP9", vp9), ("VP8", vp8)] {
            let mut video = Video::open(std::io::Cursor::new(data.as_slice()), false)
                .unwrap_or_else(|| panic!("{name} opens"));
            assert!(video.width < 8192 && video.height < 8192);
            assert!(video.decode().is_err(), "{name}");
            assert!(crate::chat::decode_picture(&data, 32, 32).is_none());
        }
    }

    #[test]
    fn keeps_a_webms_transparency() {
        // The left half of each picture is see-through, the right half solid.
        let data = fixture("gif-vp9-alpha.webm");
        let picture = crate::chat::decode_picture(&data, 32, 18).unwrap();
        for frame in picture.frames() {
            let alpha = |x: usize, y: usize| frame[(y * 32 + x) * 4 + 3];
            assert!(alpha(4, 9) < 8, "left {}", alpha(4, 9));
            assert!(alpha(28, 9) > 247, "right {}", alpha(28, 9));
        }
    }

    /// Where [`BREAKING_CARD`] fails.
    #[derive(Clone, Copy, Debug)]
    enum Breaks {
        Opening,
        /// At the packet that many others came before.
        Packet(usize),
        /// Giving a picture, when that many were given.
        Picture(usize),
        /// Told that the file ended.
        End,
    }

    thread_local! {
        static BREAKS: std::cell::Cell<Breaks> =
            const { std::cell::Cell::new(Breaks::Packet(0)) };
    }

    /// A made-up card: grey pictures in the order they show, a few held back
    /// as a card does.
    struct GreyCard {
        waiting: Vec<i64>,
        sent: usize,
        given: usize,
        ended: bool,
        grey: Vec<u8>,
    }

    /// A graphics card that takes a file and fails where [`BREAKS`] says.
    static BREAKING_CARD: CardFunctions = {
        /// More than its pictures wait for in the tests' files.
        const HELD: usize = 5;
        unsafe extern "C" fn open(_: c_int, _: *const c_uchar, _: c_int) -> *mut c_void {
            if matches!(BREAKS.get(), Breaks::Opening) {
                return std::ptr::null_mut();
            }
            Box::into_raw(Box::new(GreyCard {
                waiting: vec![],
                sent: 0,
                given: 0,
                ended: false,
                grey: vec![128; 160 * 90],
            }))
            .cast()
        }
        unsafe extern "C" fn send(
            card: *mut c_void,
            data: *const c_uchar,
            _: usize,
            pts: i64,
            _: i64,
            _: c_int,
            hidden: c_int,
        ) -> c_int {
            // SAFETY: `open`'s, used from this thread alone.
            let card = unsafe { &mut *card.cast::<GreyCard>() };
            if data.is_null() {
                card.ended = true;
                return -c_int::from(matches!(BREAKS.get(), Breaks::End));
            }
            if matches!(BREAKS.get(), Breaks::Packet(at) if at == card.sent) {
                return -1;
            }
            card.sent += 1;
            if hidden == 0 {
                card.waiting.push(pts);
            }
            0
        }
        unsafe extern "C" fn receive(
            card: *mut c_void,
            planes: *mut crate::decode::CardPlanes,
        ) -> c_int {
            // SAFETY: as in `send`.
            let card = unsafe { &mut *card.cast::<GreyCard>() };
            if card.waiting.is_empty() || !card.ended && card.waiting.len() <= HELD {
                return 0;
            }
            if matches!(BREAKS.get(), Breaks::Picture(at) if at == card.given) {
                return -1;
            }
            card.given += 1;
            card.waiting.sort_unstable();
            let grey = card.grey.as_ptr();
            let made = crate::decode::CardPlanes {
                width: 160,
                height: 90,
                whole_height: 90,
                depth: 8,
                data: [grey; 3],
                stride: [160, 80, 80],
                matrix: -1,
                full_range: 0,
                pts: card.waiting.remove(0),
            };
            // SAFETY: video.c's own planes; the grey stays with the card.
            unsafe { planes.write(made) };
            1
        }
        unsafe extern "C" fn shown(_: *mut c_void, _: c_int, _: c_int) {}
        unsafe extern "C" fn swap(_: *mut c_void, _: *mut c_void) -> c_int {
            0
        }
        unsafe extern "C" fn flush(card: *mut c_void) {
            // SAFETY: as in `send`.
            let card = unsafe { &mut *card.cast::<GreyCard>() };
            card.waiting.clear();
            card.ended = false;
        }
        unsafe extern "C" fn free(card: *mut c_void) {
            // SAFETY: `open`'s, freed once.
            drop(unsafe { Box::from_raw(card.cast::<GreyCard>()) });
        }
        CardFunctions {
            least_side: 0,
            open,
            send,
            receive,
            shown,
            swap,
            flush,
            free,
        }
    };

    /// `file`, an MP4 or MOV, with its video track's matrix saying to turn it
    /// a quarter clockwise, as a phone's says.
    fn filmed_on_its_side(file: &[u8]) -> Vec<u8> {
        let mut file = file.to_vec();
        let upright: Vec<u8> = [0x10000u32, 0, 0, 0, 0x10000, 0, 0, 0, 0x4000_0000]
            .iter()
            .flat_map(|number| number.to_be_bytes())
            .collect();
        let turned: Vec<u8> = [0, 0x10000u32, 0, 0xffff_0000, 0, 0, 0, 0, 0x4000_0000]
            .iter()
            .flat_map(|number| number.to_be_bytes())
            .collect();
        let mut found = 0;
        for at in 0..file.len() - 4 {
            if &file[at..at + 4] != b"tkhd" {
                continue;
            }
            // Its version says how long its times are; the matrix follows.
            let matrix = at + if file[at + 4] == 1 { 56 } else { 44 };
            assert_eq!(file[matrix..matrix + 36], upright);
            file[matrix..matrix + 36].copy_from_slice(&turned);
            found += 1;
        }
        assert!(found > 0, "no track");
        file
    }

    #[test]
    fn a_video_filmed_on_its_side_stands_upright() {
        let data = fixture("video-aac.mp4");
        let first = |data: &[u8]| {
            let mut video = Video::open(std::io::Cursor::new(data.to_vec()), false).unwrap();
            assert!(matches!(video.decode().unwrap(), Next::Picture(_)));
            let (width, height) = (video.width as usize, video.height as usize);
            let mut rgba = vec![0; width * height * 4];
            video.picture(&mut rgba, video.width, video.height).unwrap();
            (width, height, rgba)
        };
        let (width, height, flat) = first(&data);
        let (turned_width, turned_height, turned) = first(&filmed_on_its_side(&data));
        assert_eq!((turned_width, turned_height), (height, width));
        // The top left goes to the top right, and the bottom left to the top
        // left.
        for (x, y) in [
            (0, 0),
            (0, height - 1),
            (width - 1, 0),
            (width / 3, height / 4),
        ] {
            let from = (y * width + x) * 4;
            let to = (x * turned_width + (turned_width - 1 - y)) * 4;
            assert_eq!(flat[from..from + 4], turned[to..to + 4], "{x},{y}");
        }
    }

    /// Wherever the card fails, every picture and all the sound come once, in
    /// order, from the start and after a move.
    #[test]
    fn the_processor_goes_on_with_a_file_the_card_fails_on() {
        let mut places = vec![Breaks::Opening, Breaks::End];
        places.extend([0, 1, 2, 7, 9].map(Breaks::Packet));
        places.extend([0, 1, 4, 9].map(Breaks::Picture));
        for name in [
            "gif-av1.mp4",
            "video-av1.mp4",
            "video-aac.mp4",
            "video-h264.mkv",
        ] {
            let data = fixture(name);
            let open =
                |cards| Video::open_on(std::io::Cursor::new(&data[..]), true, cards).unwrap();
            for &place in &places {
                BREAKS.set(place);
                for from in [None, Some(500)] {
                    let (mut card, mut processor) = (open(Some(&BREAKING_CARD)), open(None));
                    if let Some(from) = from {
                        card.seek(from).unwrap();
                        processor.seek(from).unwrap();
                    }
                    assert_eq!(
                        timeline(&mut card),
                        timeline(&mut processor),
                        "{name}, failing {place:?}, from {from:?}"
                    );
                    assert!(!card.was_on_card(), "{name}, {place:?}");
                }
            }
            // One that doesn't fail plays to the end.
            BREAKS.set(Breaks::Packet(usize::MAX));
            let mut card = open(Some(&BREAKING_CARD));
            assert_eq!(timeline(&mut card), timeline(&mut open(None)), "{name}");
            assert!(card.was_on_card(), "{name}");
        }
    }

    /// The big-endian number at `at` in an MP4.
    fn number_at(file: &[u8], at: usize) -> u32 {
        u32::from_be_bytes(file[at..at + 4].try_into().unwrap())
    }

    fn set_number(file: &mut [u8], at: usize, number: u32) {
        file[at..at + 4].copy_from_slice(&number.to_be_bytes());
    }

    /// Where the first box of `kind` starts in an MP4: its size, then its kind.
    fn box_at(file: &[u8], kind: &[u8; 4]) -> usize {
        file.windows(4)
            .position(|bytes| bytes == kind)
            .expect("the box")
            - 4
    }

    /// Where each of an MP4's samples is, all in one chunk.
    fn samples(file: &[u8]) -> Vec<std::ops::Range<usize>> {
        let (sizes, chunks) = (box_at(file, b"stsz"), box_at(file, b"stco"));
        let mut at = number_at(file, chunks + 16) as usize;
        (0..number_at(file, sizes + 16) as usize)
            .map(|index| {
                let start = at;
                at += number_at(file, sizes + 20 + index * 4) as usize;
                start..at
            })
            .collect()
    }

    /// The pictures a trimmed file's sender cut off its start are decoded for
    /// the ones after them, and never show.
    #[test]
    fn what_was_trimmed_off_a_video_stays_hidden() {
        let mut names = vec!["gif-h264.mp4", "gif-av1.mp4"];
        if cfg!(hevcdec) {
            names.push("gif-hevc.mp4");
        }
        for name in names {
            let mut data = fixture(name);
            // Its edit list starts four pictures of 1024 units later.
            let start = box_at(&data, b"elst") + 20;
            let later = number_at(&data, start) + 4 * 1024;
            set_number(&mut data, start, later);
            let mut video = Video::open(std::io::Cursor::new(&data[..]), false).unwrap();
            assert_eq!(
                timeline(&mut video).0,
                [0, 100, 200, 300, 400, 500],
                "{name}"
            );
            // As many come as an animation has times for.
            let picture = decode_animation(&data, 32, 32).unwrap();
            assert_eq!(picture.frames().count(), 6, "{name}");
            assert_eq!(picture.animation.unwrap().delays.len(), 6, "{name}");
        }
    }

    /// HEVC pictures that come with a configuration other than the file's
    /// first, as in joined clips, are decoded with their own.
    #[cfg(hevcdec)]
    #[test]
    fn joined_hevc_clips_decode_with_their_own_configuration() {
        let plain = fixture("gif-hevc.mp4");
        let other = fixture("video-hevc.mov");
        let configuration = |file: &[u8]| {
            let at = box_at(file, b"hvcC");
            at..at + number_at(file, at) as usize
        };
        // Before the entry its pictures use goes one with another file's
        // configuration, as large. The pictures come before the index, so
        // they don't move.
        let mut joined = plain.clone();
        let entry = box_at(&plain, b"hvc1");
        let size = number_at(&plain, entry);
        let mut first = plain[entry..entry + size as usize].to_vec();
        let (ours, theirs) = (configuration(&plain), configuration(&other));
        assert_eq!(ours.len(), theirs.len());
        first[ours.start - entry..ours.end - entry].copy_from_slice(&other[theirs]);
        let entries = box_at(&plain, b"stsd") + 12;
        set_number(&mut joined, entries, 2);
        let used = box_at(&plain, b"stsc") + 24;
        set_number(&mut joined, used, 2);
        for kind in [b"moov", b"trak", b"mdia", b"minf", b"stbl", b"stsd"] {
            let at = box_at(&plain, kind);
            set_number(&mut joined, at, number_at(&plain, at) + size);
        }
        joined.splice(entry..entry, first);
        let drawn = |data: &[u8]| -> Vec<Vec<u8>> {
            let mut video = Video::open(std::io::Cursor::new(data), false).unwrap();
            let mut drawn = Vec::new();
            while let Next::Picture(_) = video.decode().unwrap() {
                let mut rgba = vec![0; 64 * 36 * 4];
                video.picture(&mut rgba, 64, 36).unwrap();
                drawn.push(rgba);
            }
            drawn
        };
        let expected = drawn(&plain);
        assert_eq!(expected.len(), 10);
        assert!(drawn(&joined) == expected, "the same pictures");
    }

    /// A damaged AV1 packet is skipped, as the other codecs' are; a file of
    /// nothing else fails rather than going on forever.
    #[test]
    fn an_av1_video_goes_on_past_a_damaged_packet() {
        let whole = fixture("gif-av1.mp4");
        let samples = samples(&whole);
        let mut damaged = whole.clone();
        damaged[samples[7].clone()].fill(0xff);
        let mut video = Video::open(std::io::Cursor::new(&damaged[..]), false).unwrap();
        let (pictures, _, _) = timeline(&mut video);
        assert!(pictures.len() < 10, "one is missing");
        assert_eq!(pictures.last(), Some(&900), "to the end");

        let mut ruined = whole;
        for sample in samples {
            ruined[sample].fill(0xff);
        }
        let mut video = Video::open(std::io::Cursor::new(&ruined[..]), false).unwrap();
        assert!(video.decode().is_err());
    }

    /// Every picture from `from` to the end: its time, and it as RGBA.
    #[cfg(windows)]
    fn pictures(video: &mut Video<'_>, from: Option<u64>) -> Vec<(Option<u64>, Vec<u8>)> {
        if let Some(from) = from {
            video.seek(from).unwrap();
        }
        let mut found = Vec::new();
        loop {
            match video.decode().unwrap() {
                Next::Picture(time) => {
                    let (width, height) = (video.width, video.height);
                    let mut rgba = vec![0; (width * height * 4) as usize];
                    video.picture(&mut rgba, width, height).unwrap();
                    found.push((time, rgba));
                }
                Next::Sound(_) => {}
                Next::End => return found,
            }
        }
    }

    /// Files' pictures from the graphics card are the processor's, at the
    /// same times, from the start and after moving. On Windows, from the
    /// test program alone:
    /// `backcord_core-<hash>.exe the_card_plays --ignored --nocapture --test-threads=1`
    #[cfg(windows)]
    #[test]
    #[ignore = "needs a graphics card that decodes video"]
    fn the_card_plays_files_as_the_processor_does() {
        let files: [(&str, &[u8]); 6] = [
            (
                "video-h264.mkv",
                include_bytes!("../../../testing/fixtures/video-h264.mkv"),
            ),
            (
                "video-clip.mp4",
                include_bytes!("../../../testing/fixtures/video-clip.mp4"),
            ),
            (
                "video-aac.mp4",
                include_bytes!("../../../testing/fixtures/video-aac.mp4"),
            ),
            (
                "video-hevc.mov",
                include_bytes!("../../../testing/fixtures/video-hevc.mov"),
            ),
            // With pictures decoded ahead of their turn, and shown later.
            (
                "video-av1.mp4",
                include_bytes!("../../../testing/fixtures/video-av1.mp4"),
            ),
            // Smaller than NVIDIA's cards decode, 128 by 128: the card refuses
            // its first packet, and the processor has it from there.
            (
                "gif-av1.mp4",
                include_bytes!("../../../testing/fixtures/gif-av1.mp4"),
            ),
        ];
        let mut on_card = 0;
        for (name, data) in files {
            let cards = Some(crate::decode::cards_for_tests());
            let mut card = Video::open_on(std::io::Cursor::new(data), false, cards).unwrap();
            let mut processor = Video::open(std::io::Cursor::new(data), false).unwrap();
            let middle = processor.duration_ms.map(|duration| duration / 2);
            for from in [None, middle, Some(0)] {
                let (theirs, ours) = (pictures(&mut card, from), pictures(&mut processor, from));
                let times = |list: &[(Option<u64>, Vec<u8>)]| -> Vec<Option<u64>> {
                    list.iter().map(|(time, _)| *time).collect()
                };
                assert_eq!(times(&theirs), times(&ours), "{name} from {from:?}");
                let largest = theirs
                    .iter()
                    .zip(&ours)
                    .flat_map(|((_, a), (_, b))| a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)))
                    .max();
                eprintln!(
                    "{name} from {from:?}: {} pictures, largest difference {largest:?}",
                    ours.len()
                );
                assert!(largest.is_some_and(|most| most <= 3), "{name}");
            }
            // Asked for smaller, it may come smaller from the card: the same
            // picture, but for how each takes its pixels together.
            let half = (card.width / 2, card.height / 2);
            let small = |video: &mut Video<'_>| {
                video.seek(0).unwrap();
                video.shown_at(half.0, half.1);
                assert!(matches!(video.decode().unwrap(), Next::Picture(_)));
                let mut rgba = vec![0; (half.0 * half.1 * 4) as usize];
                video.picture(&mut rgba, half.0, half.1).unwrap();
                rgba
            };
            let (theirs, ours) = (small(&mut card), small(&mut processor));
            let apart: u64 = theirs
                .iter()
                .zip(&ours)
                .map(|(a, b)| u64::from(a.abs_diff(*b)))
                .sum();
            let apart = apart as f64 / ours.len() as f64;
            eprintln!("{name} at half its size: {apart:.2} levels apart on average");
            assert!(apart < 4.0, "{name} at half its size");
            let used = card.was_on_card();
            eprintln!(
                "{name}: {}",
                if used {
                    "on the card"
                } else {
                    "NOT on the card"
                }
            );
            on_card += u32::from(used);
        }
        assert!(on_card > 0, "the card took none of them");
    }

    /// The player gives the pixels of a picture shown to the next one
    /// (`video_player.rs`): nothing of what they held may stay.
    #[test]
    fn a_picture_covers_whatever_its_pixels_held() {
        let folder =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing/fixtures");
        let (mut drawn, mut plain, mut other) = (0, 0, 0);
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let video = ["mp4", "webm", "avif", "mov", "mkv"];
            if !path
                .extension()
                .is_some_and(|kind| video.iter().any(|video| kind == *video))
            {
                continue;
            }
            let data = std::fs::read(&path).unwrap();
            // Without the decoder a build leaves out, or not a whole file.
            let Some(mut video) = Video::open(std::io::Cursor::new(&data[..]), false) else {
                continue;
            };
            if !matches!(video.decode(), Ok(Next::Picture(_))) {
                continue;
            }
            for (width, height) in [(video.width, video.height), (48, 26), (131, 77)] {
                let pixels = width as usize * height as usize * 4;
                let (mut clean, mut held) = (vec![0; pixels], vec![0xa5; pixels]);
                video.picture(&mut clean, width, height).unwrap();
                video.picture(&mut held, width, height).unwrap();
                assert!(clean == held, "{} at {width}x{height}", path.display());
                // Kept as planes and drawn later, it's the same.
                let kept = video.undrawn(None, width, height).unwrap();
                let spare = vec![0xa5; kept.bytes.len()];
                let kept = [kept, video.undrawn(Some(spare), width, height).unwrap()];
                for kept in kept {
                    held.fill(0x5a);
                    kept.draw(&mut held);
                    assert!(clean == held, "{} kept", path.display());
                    plain += u32::from(kept.colours.is_some());
                    other += u32::from(kept.colours.is_none());
                }
                drawn += 1;
            }
        }
        assert!(drawn >= 30, "only {drawn} drawn");
        assert!(plain >= 30 && other >= 6, "{plain} plain, {other} not");
    }

    #[test]
    fn shows_deeper_and_less_subsampled_pictures() {
        let frames = |name: &str| -> Vec<Vec<u8>> {
            let data = fixture(name);
            let picture =
                crate::chat::decode_picture(&data, 32, 32).unwrap_or_else(|| panic!("{name}"));
            assert_eq!((picture.width, picture.height), (32, 18), "{name}");
            picture.frames().collect()
        };
        // At its own size, a picture isn't scaled first.
        let first = |name: &str| -> Vec<u8> {
            let data = fixture(name);
            let mut video = Video::open(std::io::Cursor::new(&data[..]), false).unwrap();
            assert!(
                matches!(video.decode().unwrap(), Next::Picture(_)),
                "{name}"
            );
            let mut rgba = vec![0; 64 * 36 * 4];
            video.picture(&mut rgba, 64, 36).unwrap();
            rgba
        };
        let mean_difference = |a: &[u8], b: &[u8]| -> f64 {
            let sum: u64 = a
                .iter()
                .zip(b)
                .map(|(a, b)| u64::from(a.abs_diff(*b)))
                .sum();
            sum as f64 / a.len() as f64
        };
        // Each made from gif-h264.mp4, so it should look the same as the
        // first file named with it, within the difference named. Made 4:2:2
        // or 4:4:4, its colours spread a little, so it's checked against the
        // H264 of its layout, which is checked loosely against the original.
        let mut files = vec![
            ("gif-av1-10bit.mp4", "gif-h264.mp4", 3.0),
            ("gif-av1-12bit.mp4", "gif-h264.mp4", 3.0),
            ("gif-vp9-10bit.webm", "gif-h264.mp4", 3.0),
            ("gif-h264-10bit.mp4", "gif-h264.mp4", 3.0),
            ("gif-h264-422.mp4", "gif-h264.mp4", 8.0),
            ("gif-h264-444.mp4", "gif-h264.mp4", 12.0),
            ("gif-vp9-422.webm", "gif-h264-422.mp4", 3.0),
            ("gif-av1-422-10bit.mp4", "gif-h264-422.mp4", 3.0),
            ("gif-vp9-444-10bit.webm", "gif-h264-444.mp4", 3.0),
            ("gif-av1-444.mp4", "gif-h264-444.mp4", 3.0),
        ];
        // An iPhone's HEVC, at 8 or 10 bits, its B-frames shown in order,
        // where ffmpeg-src builds the decoder.
        if cfg!(hevcdec) {
            files.push(("gif-hevc.mp4", "gif-h264.mp4", 3.0));
            files.push(("gif-hevc-10bit.mov", "gif-h264.mp4", 3.0));
        }
        for (name, like, within) in files {
            let (pictures, expected) = (frames(name), frames(like));
            assert_eq!(pictures.len(), expected.len(), "{name}");
            for (picture, expected) in pictures.iter().zip(&expected) {
                let mean = mean_difference(picture, expected);
                assert!(mean < within, "{name}: off by {mean} a channel");
            }
            let mean = mean_difference(&first(name), &first(like));
            assert!(
                mean < within,
                "{name} at its own size: off by {mean} a channel"
            );
        }
    }

    /// Each picture's and sound's time, to the end, and how many samples
    /// of each channel the sound held.
    fn timeline(video: &mut Video<'_>) -> (Vec<u64>, Vec<u64>, usize) {
        let (mut pictures, mut sounds, mut samples) = (vec![], vec![], 0);
        let channels = video.sound.map_or(1, |(_, channels)| channels);
        loop {
            match video.decode().unwrap() {
                Next::Picture(time) => {
                    let mut rgba = vec![0; 16 * 9 * 4];
                    video.picture(&mut rgba, 16, 9).unwrap();
                    pictures.push(time.unwrap());
                }
                Next::Sound(time) => {
                    sounds.push(time.unwrap());
                    samples += video.sound().samples.len() / channels;
                }
                Next::End => return (pictures, sounds, samples),
            }
        }
    }

    #[test]
    fn plays_pictures_and_sound_and_moves_back() {
        let mut files = vec![
            ("video-aac.mp4", 44_100, 2),
            ("video-opus.webm", 48_000, 1),
            ("video-h264.mkv", 44_100, 2),
        ];
        if cfg!(hevcdec) {
            files.push(("video-hevc.mov", 44_100, 2));
        }
        for (name, rate, channels) in files {
            let data = fixture(name);
            let mut video = Video::open(std::io::Cursor::new(&data[..]), true).unwrap();
            assert_eq!((video.width, video.height), (160, 90), "{name}");
            assert_eq!(video.sound, Some((rate, channels)), "{name}");
            assert!(
                video
                    .duration_ms
                    .is_some_and(|ms| (1900..=2100).contains(&ms)),
                "{name}"
            );
            let (pictures, sounds, samples) = timeline(&mut video);
            assert_eq!(pictures.len(), 50, "{name}: 2 s at 25 fps");
            assert!(
                pictures.windows(2).all(|pair| pair[1] - pair[0] == 40),
                "{name}: in order"
            );
            assert!(sounds.windows(2).all(|pair| pair[0] < pair[1]), "{name}");
            let seconds = samples as f64 / f64::from(rate);
            assert!(
                (1.9..2.2).contains(&seconds),
                "{name}: {seconds} s of sound"
            );
            // Back to a second in, from its keyframe, the first: before the
            // second picture (a Matroska file's B-frames may give it a
            // guessed time a few milliseconds in).
            video.seek(1000).unwrap();
            let (again, _, _) = timeline(&mut video);
            assert!(
                again.first().is_some_and(|first| *first < 40),
                "{name}: from the keyframe before, not {:?}",
                again.first()
            );
            assert_eq!(again.last(), pictures.last(), "{name}");
        }
        // Without sound asked for, there's none.
        let data = fixture("video-aac.mp4");
        let mut silent = Video::open(std::io::Cursor::new(&data[..]), false).unwrap();
        assert_eq!(silent.sound, None);
        assert_eq!(timeline(&mut silent).1, Vec::<u64>::new());
    }

    #[test]
    fn reads_on_to_sound_keeping_the_pictures() {
        // A second of pictures, then the second's sound.
        let data = fixture("video-fragmented.mp4");
        let mut video = Video::open(std::io::Cursor::new(&data[..]), true).unwrap();
        let (mut sounds, mut samples) = (vec![], 0);
        while let Some(time) = video.decode_sound().unwrap() {
            sounds.push(time.unwrap());
            samples += video.sound().samples.len() / 2;
        }
        assert!(sounds.windows(2).all(|pair| pair[0] < pair[1]));
        let seconds = samples as f64 / 44_100.0;
        assert!((1.9..2.2).contains(&seconds), "{seconds} s of sound");
        // The pictures kept come after, every one, in order.
        let (pictures, later, _) = timeline(&mut video);
        assert_eq!(pictures.len(), 50);
        assert!(pictures.windows(2).all(|pair| pair[1] - pair[0] == 40));
        assert_eq!(later, Vec::<u64>::new());
        // A move lets go of what was kept.
        video.seek(0).unwrap();
        for _ in 0..5 {
            video.decode_sound().unwrap().unwrap();
        }
        video.seek(0).unwrap();
        let (again, _, _) = timeline(&mut video);
        assert_eq!(again, pictures);
        // Without sound, there's none to read on to.
        let mut silent = Video::open(std::io::Cursor::new(&data[..]), false).unwrap();
        assert_eq!(silent.decode_sound().unwrap(), None);
        assert_eq!(timeline(&mut silent).0, pictures);
    }

    /// Threads change how soon AV1's pictures come, never what they are or
    /// when they show.
    #[test]
    fn av1_pictures_are_the_same_on_any_number_of_threads() {
        for name in ["gif-av1.mp4", "gif-av1-10bit.mp4"] {
            let data = fixture(name);
            let drawn = |threads: usize| {
                let source = std::io::Cursor::new(&data[..]);
                let mut video = Video::open_with(source, false, threads).unwrap();
                let (width, height) = (video.width, video.height);
                let mut drawn = Vec::new();
                while let Next::Picture(time) = video.decode().unwrap() {
                    let mut rgba = vec![0; width as usize * height as usize * 4];
                    video.picture(&mut rgba, width, height).unwrap();
                    drawn.push((time, rgba));
                }
                drawn
            };
            let one = drawn(1);
            assert_eq!(one.len(), 10, "{name}");
            for threads in [2, 3, 8] {
                assert!(drawn(threads) == one, "{name} on {threads} threads");
            }
        }
    }

    /// How long the files [`measure_video_files`] makes last.
    const MEASURED_SECONDS: u32 = 5;

    /// Makes a 1080p file with ffmpeg at `path`: detail that moves, under
    /// film grain, `rate` pictures a second.
    fn make_measured(path: &std::path::Path, rate: u32, codec: &[&str]) {
        let ffmpeg = std::env::var_os("BACKCORD_FFMPEG").unwrap_or_else(|| "ffmpeg".into());
        let source = format!(
            "mandelbrot=s=1920x1080:r={rate}:end_scale=0.05,noise=alls=15:allf=t,format=yuv420p"
        );
        let pictures = (rate * MEASURED_SECONDS).to_string();
        let bits = if rate > 30 { "12M" } else { "8M" };
        let made = std::process::Command::new(ffmpeg)
            .args([
                "-v", "error", "-nostdin", "-y", "-f", "lavfi", "-i", &source,
            ])
            .args(["-frames:v", &pictures, "-g", "120", "-b:v", bits])
            .args(codec)
            .arg(path)
            .status()
            .expect("ffmpeg, in the PATH or at BACKCORD_FFMPEG");
        assert!(made.success(), "ffmpeg couldn't make {}", path.display());
    }

    /// Plays `data` to its end, drawing each picture with `draw`, at the
    /// file's own pace or as fast as it goes, and prints what it took.
    fn measure(
        what: &str,
        data: &[u8],
        rate: u32,
        draw: bool,
        paced: bool,
        cards: Option<&'static CardFunctions>,
    ) {
        let cpu = || crate::quiet_call::cpu_time().expect("the processor time");
        let memory = || crate::memory_ceiling::read().expect("the memory").now;
        let mib = |now: u64, before: u64| (now as f64 - before as f64) / f64::from(1 << 20);
        let (cpu_before, memory_before) = (cpu(), memory());
        let mut most = memory_before;
        let mut video = Video::open_on(std::io::Cursor::new(data), false, cards).unwrap();
        let mut rgba = vec![0; video.width as usize * video.height as usize * 4];
        let mut pictures = 0;
        let began = std::time::Instant::now();
        while let Next::Picture(_) = video.decode().unwrap() {
            if draw {
                let (width, height) = (video.width, video.height);
                video.picture(&mut rgba, width, height).unwrap();
            }
            pictures += 1;
            if pictures % 15 == 0 {
                most = most.max(memory());
            }
            if paced {
                let due = std::time::Duration::from_secs(1) * pictures / rate;
                std::thread::sleep(due.saturating_sub(began.elapsed()));
            }
        }
        let took = began.elapsed().as_secs_f64();
        let busy = (cpu() - cpu_before).as_secs_f64();
        // Asked for the card, whether it decoded to the end.
        let on = match cards {
            Some(_) if video.was_on_card() => "card",
            _ => "processor",
        };
        drop((video, rgba));
        // glibc's free pages go back, to see what the decoder itself kept.
        if cfg!(not(windows)) {
            crate::memory::trim();
        }
        eprintln!(
            "  {what:<16} {on:<9} {:>6.0} pictures a second, {:>6.2} ms of processor time each ({:>5.1}% of a core), {:>+7.1} MiB at most, {:>+6.1} MiB once closed",
            f64::from(pictures) / took,
            busy * 1000.0 / f64::from(pictures),
            busy / took * 100.0,
            mib(most, memory_before),
            mib(memory(), memory_before),
        );
        assert_eq!(pictures, rate * MEASURED_SECONDS, "{what}: every picture");
    }

    /// Pictures a second, processor time and memory of 1080p files, which
    /// ffmpeg makes first. They stay in the folder BACKCORD_VIDEO_BENCH names,
    /// for another build or Windows to play the same ones.
    /// `cargo test --profile measure -p backcord-core --lib measure_video_files -- --ignored --nocapture`
    #[test]
    #[ignore = "a measurement, which needs ffmpeg"]
    fn measure_video_files() {
        let temporary = tempfile::tempdir().unwrap();
        let folder = std::env::var_os("BACKCORD_VIDEO_BENCH")
            .map_or_else(|| temporary.path().to_owned(), std::path::PathBuf::from);
        std::fs::create_dir_all(&folder).unwrap();
        // AV1 in one tile, which a single thread decodes, and in four.
        let codecs: [(&str, &str, &[&str]); 4] = [
            ("av1", "mp4", &["-c:v", "libsvtav1", "-preset", "10"]),
            (
                "av1-tiles",
                "mp4",
                &[
                    "-c:v",
                    "libsvtav1",
                    "-preset",
                    "10",
                    "-svtav1-params",
                    "tile-columns=2",
                ],
            ),
            ("h264", "mp4", &["-c:v", "libx264", "-preset", "veryfast"]),
            (
                "vp9",
                "webm",
                &[
                    "-c:v",
                    "libvpx-vp9",
                    "-deadline",
                    "realtime",
                    "-cpu-used",
                    "8",
                ],
            ),
        ];
        for (name, extension, codec) in codecs {
            for rate in [30, 60] {
                let path = folder.join(format!("{name}-1080p{rate}.{extension}"));
                if !path.exists() {
                    make_measured(&path, rate, codec);
                }
                let data = std::fs::read(&path).unwrap();
                eprintln!("{name} 1080p{rate}, {} kB", data.len() / 1000);
                measure("decoded", &data, rate, false, false, None);
                measure("and drawn", &data, rate, true, false, None);
                measure("at its own pace", &data, rate, true, true, None);
                #[cfg(windows)]
                for paced in [false, true]
                    .into_iter()
                    .filter(|_| matches!(name, "h264" | "av1"))
                {
                    let what = if paced {
                        "at its own pace"
                    } else {
                        "and drawn"
                    };
                    let cards = Some(crate::decode::cards_for_tests());
                    measure(what, &data, rate, true, paced, cards);
                }
            }
        }
    }
}
