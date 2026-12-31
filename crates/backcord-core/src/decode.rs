//! Decoding a watched Go Live stream: VP8 with libvpx and H264 with FFmpeg,
//! both inside libwebrtc, through native/decode.c; AV1 with libwebrtc's
//! dav1d, through native/av1.c; and H265 with the HEVC decoder of
//! vendor/ffmpeg-src's FFmpeg, through native/hevc.c, where it's built. On
//! Windows the graphics card can take H264, H265 and AV1 instead
//! (`decode/gpu.rs`), a video file's too (`decode/gpu_file.rs`).

use std::{
    ffi::{c_int, c_uchar, c_uint, c_void},
    sync::mpsc::{Receiver, TryRecvError},
    time::Duration,
};

use anyhow::{Result, bail};
use backcord_discord::rtp::Codec;

use crate::picture::Colours;

#[cfg(any(windows, test))]
mod annex_b;
mod av1;
#[cfg(windows)]
mod gpu;
#[cfg(all(windows, hevcdec))]
mod gpu_av1;
#[cfg(windows)]
mod gpu_file;
#[cfg(windows)]
mod gpu_scale;
#[cfg(windows)]
pub(crate) mod proof;

/// Only Windows' cards decode so far, so there's none to check elsewhere.
#[cfg(not(windows))]
pub(crate) mod proof {
    pub(crate) fn look() {}

    pub(crate) fn ask() {}

    pub(crate) fn proved() -> bool {
        false
    }

    pub(crate) fn prove() -> anyhow::Result<()> {
        anyhow::bail!("only Windows' graphics cards decode so far")
    }
}

#[repr(C)]
struct Raw {
    _private: [u8; 0],
}

#[repr(C)]
struct RawPicture {
    width: c_int,
    height: c_int,
    y: *const c_uchar,
    u: *const c_uchar,
    v: *const c_uchar,
    y_stride: c_int,
    u_stride: c_int,
    v_stride: c_int,
}

unsafe extern "C" {
    fn backcord_decoder_new(codec: c_int, threads: c_uint) -> *mut Raw;
    fn backcord_decoder_decode(
        decoder: *mut Raw,
        data: *const c_uchar,
        size: usize,
        picture: *mut RawPicture,
    ) -> c_int;
    fn backcord_decoder_free(decoder: *mut Raw);
    fn backcord_decoder_colour(decoder: *const Raw, matrix: *mut c_int, full_range: *mut c_int);
    fn backcord_av1_new(threads: c_uint) -> *mut Raw;
    fn backcord_av1_decode(
        decoder: *mut Raw,
        data: *const c_uchar,
        size: usize,
        picture: *mut RawPicture,
    ) -> c_int;
    fn backcord_av1_free(decoder: *mut Raw);
}

#[cfg(hevcdec)]
unsafe extern "C" {
    fn backcord_hevc_new(threads: c_uint) -> *mut Raw;
    fn backcord_hevc_decode(
        decoder: *mut Raw,
        data: *const c_uchar,
        size: usize,
        picture: *mut RawPicture,
    ) -> c_int;
    fn backcord_hevc_free(decoder: *mut Raw);
}

type DecodeFn = unsafe extern "C" fn(*mut Raw, *const c_uchar, usize, *mut RawPicture) -> c_int;
type FreeFn = unsafe extern "C" fn(*mut Raw);

/// The codecs a viewer tells Discord it decodes, most wanted first: AV1
/// everywhere, H265 only where FFmpeg's HEVC decoder is built in, on Linux
/// and Windows.
pub const DECODES: &[Codec] = if cfg!(hevcdec) {
    &[Codec::Av1, Codec::H265, Codec::H264, Codec::Vp8]
} else {
    &[Codec::Av1, Codec::H264, Codec::Vp8]
};

/// A picture the graphics card decoded from a video file, as native/video.c
/// has it: planes in 4:2:0, valid until the next call on the card's decoder.
#[repr(C)]
pub(crate) struct CardPlanes {
    pub width: c_int,
    pub height: c_int,
    /// The picture's own height, when the card gave it smaller.
    pub whole_height: c_int,
    /// 8 bits, or 10, a sample then taking two bytes.
    pub depth: c_int,
    pub data: [*const c_uchar; 3],
    /// Bytes a row.
    pub stride: [c_int; 3],
    /// 0 for BT.601's colours, 1 for BT.709's, 2 for BT.2020's, -1 when the
    /// file doesn't say.
    pub matrix: c_int,
    pub full_range: c_int,
    /// The time of the packet it came from, in the stream's units.
    pub pts: i64,
}

/// How native/video.c has the graphics card decode a file's pictures.
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct CardFunctions {
    /// The least the longer side of pictures given to the card.
    pub least_side: c_int,
    /// A decoder for H264 (0), H265 (1) or AV1 (2), by the file's `avcC`,
    /// `hvcC` or `av1C`; null when the card doesn't take it.
    pub open: unsafe extern "C" fn(c_int, *const c_uchar, c_int) -> *mut c_void,
    /// Gives it a packet: its bytes (null at the end), its time in the
    /// stream's units and in 100 ns, whether it's a keyframe, and whether
    /// its picture stays hidden. Negative when it can't go on.
    pub send:
        unsafe extern "C" fn(*mut c_void, *const c_uchar, usize, i64, i64, c_int, c_int) -> c_int,
    /// Its next picture in the order they show: 1 with one, 0 when it wants
    /// a packet or has ended, negative when it can't go on.
    pub receive: unsafe extern "C" fn(*mut c_void, *mut CardPlanes) -> c_int,
    /// Says the size its pictures are drawn at: one much larger may come
    /// smaller, never under it.
    pub shown: unsafe extern "C" fn(*mut c_void, c_int, c_int),
    /// Swaps the last picture's planes for the `Vec<u8>` given, whose room the
    /// next is read into: 1 once done, 0 when they aren't 8-bit ones.
    pub swap: unsafe extern "C" fn(*mut c_void, *mut c_void) -> c_int,
    /// Forgets what it held, after the file moved.
    pub flush: unsafe extern "C" fn(*mut c_void),
    pub free: unsafe extern "C" fn(*mut c_void),
}

/// The graphics card for a video about to play, when it's `wanted`; none
/// anywhere but on Windows.
pub(crate) fn cards_for_files(wanted: bool) -> Option<&'static CardFunctions> {
    #[cfg(windows)]
    let cards = Some(&gpu_file::FUNCTIONS);
    #[cfg(not(windows))]
    let cards = None;
    cards.filter(|_| wanted)
}

/// The graphics card for the tests' small files.
#[cfg(all(test, windows))]
pub(crate) fn cards_for_tests() -> &'static CardFunctions {
    static ANY_SIZE: CardFunctions = gpu_file::ANY_SIZE;
    &ANY_SIZE
}

/// The most frames kept since a live stream's last keyframe, and their bytes:
/// when the graphics card fails so soon, the processor decodes them again and
/// goes on with no picture missing. Later it would fall behind.
const MOST_KEPT: usize = 60;
const MOST_KEPT_BYTES: usize = 4 << 20;

/// The longest one of a stream's frames may take the graphics card, time
/// and again: two and a half frames at 60 a second.
const SLOW_STREAM: Duration = Duration::from_millis(40);
/// The same for a camera's: one thread decodes them all.
const SLOW_CAMERA: Duration = Duration::from_millis(8);
/// Cameras go to the graphics card once this many others decode: a few
/// cost the processor little, and each takes the card a trip there and back.
const CAMERAS_FOR_CARD: usize = 2;
/// The least pixels a camera's tile has for it: smaller ones come smaller.
const CAMERA_PIXELS_FOR_CARD: u32 = 480 * 270;

/// A decoder on the graphics card. An error means it can't go on, and isn't
/// used again.
trait Hardware: Send {
    fn engine(&self) -> &'static str;
    /// Decodes a whole frame: whether there's a picture for it. One not
    /// `wanted` needn't be in memory before [`Self::read`].
    fn decode(&mut self, frame: &[u8], wanted: bool) -> Result<bool>;
    /// What the last picture decoded is, read or not.
    fn came(&self) -> Came;
    /// Has the last picture decoded in memory, if it isn't yet.
    fn read(&mut self) -> Result<()>;
    /// The last picture read.
    fn picture(&self) -> Picture<'_>;
}

/// A library's decoder, on the processor.
struct Software {
    raw: *mut Raw,
    decode: DecodeFn,
    free: FreeFn,
    /// The last frame's picture, in the decoder's memory until the next.
    last: Option<RawPicture>,
}

/// The frames the graphics card had since a keyframe, that first: the last,
/// or the one before while pictures from there are still to come; none once
/// they're too many.
#[derive(Default)]
struct Kept {
    frames: Vec<Vec<u8>>,
    bytes: usize,
    /// How many of the last gave no picture.
    unshown: usize,
}

impl Kept {
    fn add(&mut self, codec: Codec, frame: &[u8]) {
        let full = self.frames.len() == MOST_KEPT || self.bytes + frame.len() > MOST_KEPT_BYTES;
        if starts_afresh(codec, frame) {
            // Pictures the card still owes are in the frames before it.
            if self.unshown == 0 || self.frames.is_empty() || full {
                *self = Self::default();
            }
        } else if self.frames.is_empty() || full {
            *self = Self::default();
            return;
        }
        if self.bytes + frame.len() <= MOST_KEPT_BYTES {
            self.bytes += frame.len();
            self.frames.push(frame.to_vec());
        }
    }
}

pub struct Decoder {
    codec: Codec,
    threads: u32,
    /// The graphics card's decoder, until it fails.
    hardware: Option<Box<dyn Hardware>>,
    /// The processor's, from the start or once the card's failed.
    software: Option<Software>,
    /// The processor's took over and hasn't had a keyframe, without which
    /// the frames show only smears.
    waiting: bool,
    /// The graphics card's, opening on a thread of its own while the
    /// processor decodes; then open, for the next keyframe.
    opening: Option<Receiver<Box<dyn Hardware>>>,
    ready: Option<Box<dyn Hardware>>,
    /// The graphics card may take an AV1 stream at any keyframe, given up on
    /// when frames keep taking longer than this: what each keyframe says of
    /// its pictures chooses ([`Self::choose`]).
    card: Option<Duration>,
    /// What the processor starts over from when the card fails.
    kept: Kept,
    /// Pictures the card still owed when it failed between two frames: the
    /// next one lets go of them.
    missed: u32,
}

// SAFETY: no library keeps thread-local state, nor do Windows' decoders,
// which any thread may call; one thread uses the decoder at a time.
unsafe impl Send for Decoder {}

/// Whether `frame` holds a picture decoding can start from: in Annex B,
/// H264's IDR, or H265's random access pictures (types 16 to 21); or AV1's
/// keyframe, with its sequence header.
fn starts_afresh(codec: Codec, frame: &[u8]) -> bool {
    if codec == Codec::Av1 {
        return av1::fresh(frame).is_some();
    }
    // The first slice says it, so the rest isn't read.
    frame
        .windows(4)
        .filter(|bytes| bytes[..3] == [0, 0, 1])
        .find_map(|bytes| match codec {
            Codec::H264 => match bytes[3] & 0x1f {
                5 => Some(true),
                1..=4 => Some(false),
                _ => None,
            },
            Codec::H265 => match (bytes[3] >> 1) & 0x3f {
                16..=21 => Some(true),
                0..=15 => Some(false),
                _ => None,
            },
            Codec::Av1 | Codec::Vp8 => Some(false),
        })
        .unwrap_or(false)
}

/// What a frame's picture is, without its pixels, which [`Decoder::last`]
/// gives.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Came {
    pub width: u32,
    pub height: u32,
    /// As [`Picture`]'s.
    pub said: Option<Colours>,
    pub full_range: bool,
    pub skipped: u32,
}

impl Came {
    fn of(picture: &Picture<'_>) -> Self {
        Self {
            width: picture.width,
            height: picture.height,
            said: picture.said,
            full_range: picture.full_range,
            skipped: picture.skipped,
        }
    }
}

/// A decoded picture, valid until the decoder's next frame.
pub struct Picture<'a> {
    pub width: u32,
    pub height: u32,
    y: &'a [u8],
    u: &'a [u8],
    v: &'a [u8],
    strides: [u32; 3],
    /// The matrix the stream says it was made with, when it says BT.601's
    /// or BT.709's, and whether it says the full range: VP8 and H264's,
    /// the others not read yet.
    pub said: Option<Colours>,
    pub full_range: bool,
    /// Pictures of earlier frames that came along with this one, and were let
    /// go of for it.
    pub skipped: u32,
}

impl Decoder {
    /// A decoder on up to four threads, for a stream shown large.
    pub fn new(codec: Codec) -> Result<Self> {
        Self::with_threads(codec, threads_for_large())
    }

    /// A decoder on the graphics card, where it has one for `codec`: on
    /// Windows, for H264 and H265, and for AV1 from a keyframe whose
    /// pictures are worth it on. Anywhere else, and from the moment it
    /// fails, the processor decodes as with [`Self::new`].
    pub fn on_gpu(codec: Codec) -> Result<Self> {
        if codec == Codec::Av1 {
            return Ok(Self {
                codec,
                threads: threads_for_large(),
                hardware: None,
                software: None,
                waiting: false,
                opening: None,
                ready: None,
                card: Some(SLOW_STREAM),
                kept: Kept::default(),
                missed: 0,
            });
        }
        Self::on_card(codec, threads_for_large(), SLOW_STREAM).map_or_else(|| Self::new(codec), Ok)
    }

    /// A decoder for a camera shown at `shown` while `others` decode: on one
    /// thread, as a tile is small and every thread keeps frames of its own,
    /// or on the graphics card, when Settings let it and there are enough. The
    /// card opens on a thread of its own, as every camera waits for this one,
    /// and takes over at a keyframe ([`Self::wants_keyframe`]).
    pub fn for_camera(codec: Codec, others: usize, shown: (u32, u32)) -> Result<Self> {
        let worth = others >= CAMERAS_FOR_CARD
            && shown.0.saturating_mul(shown.1) >= CAMERA_PIXELS_FOR_CARD
            && matches!(codec, Codec::H264 | Codec::H265)
            && crate::stream_worker::hardware_decoding();
        let mut decoder = Self::with_threads(codec, 1)?;
        if worth {
            decoder.opening = open_aside(codec, SLOW_CAMERA);
        }
        Ok(decoder)
    }

    /// Whether the graphics card's decoder just opened, and takes over at the
    /// next keyframe: said once, for the caller to ask for one.
    pub fn wants_keyframe(&mut self) -> bool {
        match self.opening.as_ref().map(Receiver::try_recv) {
            Some(Ok(hardware)) => {
                self.ready = Some(hardware);
                self.opening = None;
                true
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.opening = None;
                false
            }
            Some(Err(TryRecvError::Empty)) | None => false,
        }
    }

    /// The graphics card's decoder, given up on for the processor's, on
    /// `threads`, when frames keep taking longer than `slow`.
    fn on_card(codec: Codec, threads: u32, slow: Duration) -> Option<Self> {
        Some(Self {
            codec,
            threads,
            hardware: Some(open_card(codec, slow)?),
            software: None,
            waiting: false,
            opening: None,
            ready: None,
            card: (codec == Codec::Av1).then_some(slow),
            kept: Kept::default(),
            missed: 0,
        })
    }

    /// Chooses what decodes an AV1 stream from this frame on, when it's a
    /// keyframe: the graphics card once the pictures are large enough and of
    /// a kind it takes, then for as long as they're of that kind, so that a
    /// stream whose size goes up and down doesn't go back and forth. Whichever
    /// starts does so from this very frame, and no picture is lost.
    fn choose(&mut self, frame: &[u8]) {
        let Some(slow) = self.card else {
            return;
        };
        let Some(sequence) = av1::fresh(frame) else {
            return;
        };
        if self.hardware.is_some() {
            if !sequence.fits_card() {
                tracing::info!("the graphics card doesn't take the stream's new pictures");
                self.hardware = None;
                self.kept = Kept::default();
            }
        } else if sequence.worth_card() {
            self.hardware = open_card(self.codec, slow);
            if self.hardware.is_some() {
                self.software = None;
                self.waiting = false;
            } else {
                self.card = None;
            }
        }
    }

    /// Whether the processor took over from the graphics card and has had no
    /// keyframe yet: its errors ask for one, and it goes on from there.
    pub fn waits_for_keyframe(&self) -> bool {
        self.waiting
    }

    /// A decoder on `threads` threads; each keeps frames of its own.
    pub fn with_threads(codec: Codec, threads: u32) -> Result<Self> {
        Ok(Self {
            codec,
            threads,
            hardware: None,
            software: Some(Software::open(codec, threads)?),
            waiting: false,
            opening: None,
            ready: None,
            card: None,
            kept: Kept::default(),
            missed: 0,
        })
    }

    /// What decodes: Media Foundation or Direct3D 11 on the graphics card, or
    /// a library on the processor.
    pub fn engine(&self) -> &'static str {
        if let Some(hardware) = &self.hardware {
            return hardware.engine();
        }
        match self.codec {
            Codec::Vp8 => "libvpx",
            Codec::H264 => "FFmpeg H264",
            Codec::H265 => "FFmpeg HEVC",
            Codec::Av1 => "dav1d",
        }
    }

    pub fn codec(&self) -> Codec {
        self.codec
    }

    /// Decodes a whole frame. None while the decoder holds it back. When the
    /// graphics card's decoder fails, the processor's decodes the frames since
    /// the last keyframe again and gives this one's picture. When they were too
    /// many to keep, each frame is an error until a keyframe comes, on which
    /// the caller asks for one.
    pub fn decode(&mut self, frame: &[u8]) -> Result<Option<Picture<'_>>> {
        let Some(came) = self.decode_for(frame, true)? else {
            return Ok(None);
        };
        let skipped = came.skipped;
        Ok(self.last().map(|picture| Picture { skipped, ..picture }))
    }

    /// As [`Self::decode`], giving what the picture is alone. One that isn't
    /// `wanted` isn't read from the graphics card until [`Self::last`] is
    /// asked for it, which most aren't while nobody sees them.
    pub fn decode_for(&mut self, frame: &[u8], wanted: bool) -> Result<Option<Came>> {
        let missed = std::mem::take(&mut self.missed);
        if self.ready.is_some() && starts_afresh(self.codec, frame) {
            self.hardware = self.ready.take();
            self.software = None;
            tracing::info!(engine = self.engine(), "the graphics card takes over");
        }
        self.choose(frame);
        if self.hardware.is_some() {
            self.kept.add(self.codec, frame);
        }
        match self.hardware.as_mut().map(|gpu| gpu.decode(frame, wanted)) {
            Some(Ok(false)) => {
                self.kept.unshown += 1;
                return Ok(None);
            }
            Some(Ok(true)) => {
                self.kept.unshown = 0;
                return Ok(self.hardware.as_ref().map(|gpu| gpu.came()));
            }
            Some(Err(error)) => {
                let kept = self.card_failed(&error);
                if !kept.frames.is_empty() {
                    return self.catch_up(&kept);
                }
                self.waiting = true;
            }
            None => {}
        }
        if self.waiting && !starts_afresh(self.codec, frame) {
            bail!("the processor's decoder waits for a keyframe");
        }
        self.waiting = false;
        if self.software.is_none() {
            self.software = Some(Software::open(self.codec, self.threads)?);
        }
        let Some(software) = self.software.as_mut() else {
            return Ok(None);
        };
        let came = software.decode(self.codec, frame)?;
        let came = came.map(|picture| Came {
            skipped: picture.skipped + missed,
            ..Came::of(&picture)
        });
        if came.is_none() {
            self.missed = missed;
        }
        Ok(came)
    }

    /// Lets go of the graphics card's decoder, and gives the frames the
    /// processor's can start over from.
    fn card_failed(&mut self, error: &anyhow::Error) -> Kept {
        tracing::warn!(
            codec = ?self.codec,
            error = format!("{error:#}"),
            "the graphics card stopped decoding, so the processor does"
        );
        self.hardware = None;
        self.card = None;
        self.software = None;
        std::mem::take(&mut self.kept)
    }

    /// Has the processor decode `kept` again, and gives the last one's picture.
    /// Those before it that never showed count as let go of for it.
    fn catch_up(&mut self, kept: &Kept) -> Result<Option<Came>> {
        // An error leaves it waiting for a keyframe.
        self.waiting = true;
        let Some((last, before)) = kept.frames.split_last() else {
            bail!("no frames were kept");
        };
        let mut software = Software::open(self.codec, self.threads)?;
        let shown = before.len().saturating_sub(kept.unshown);
        let mut skipped = 0;
        for (at, frame) in before.iter().enumerate() {
            let came = software.decode(self.codec, frame)?.is_some();
            skipped += u32::from(came && at >= shown);
        }
        let software = self.software.insert(software);
        let picture = software.decode(self.codec, last)?;
        let came = picture.map(|picture| Came {
            skipped,
            ..Came::of(&picture)
        });
        self.waiting = false;
        Ok(came)
    }

    /// The graphics card failed as its last picture was read: the processor's
    /// decoder makes that again, or waits for a keyframe.
    fn card_failed_reading(&mut self, error: &anyhow::Error) {
        let mut kept = self.card_failed(error);
        if kept.frames.is_empty() {
            self.waiting = true;
            return;
        }
        // The last frame is one of those that gave none, if any did.
        let owed = kept.unshown > 0;
        kept.unshown = kept.unshown.saturating_sub(1);
        match self.catch_up(&kept) {
            Ok(Some(came)) if owed => self.missed = came.skipped + 1,
            Ok(_) => {}
            Err(error) => tracing::warn!(
                error = format!("{error:#}"),
                "the processor couldn't go on from the graphics card's frames"
            ),
        }
    }

    /// The last frame's picture again, as [`Self::decode`] gave it, read from
    /// the graphics card now if it wasn't yet: none when that frame gave none.
    pub fn last(&mut self) -> Option<Picture<'_>> {
        if let Some(Err(error)) = self.hardware.as_mut().map(|gpu| gpu.read()) {
            self.card_failed_reading(&error);
        }
        match (&self.hardware, &self.software) {
            (Some(gpu), _) => Some(gpu.picture()).filter(|picture| picture.width > 0),
            (None, Some(software)) => software.last(self.codec),
            (None, None) => None,
        }
    }
}

/// The graphics card's decoder, or none when it doesn't take `codec`.
#[cfg(windows)]
fn open_card(codec: Codec, slow: Duration) -> Option<Box<dyn Hardware>> {
    match gpu::open(codec, slow) {
        Ok(hardware) => {
            tracing::info!(engine = hardware.engine(), "the graphics card decodes");
            Some(hardware)
        }
        Err(error) => {
            tracing::info!(
                ?codec,
                error = format!("{error:#}"),
                "decoding on the processor"
            );
            None
        }
    }
}

/// Only Windows' cards decode so far.
#[cfg(not(windows))]
fn open_card(_: Codec, _: Duration) -> Option<Box<dyn Hardware>> {
    None
}

/// Opens the graphics card's decoder on a thread of its own. Nothing comes
/// when it doesn't open.
#[cfg(windows)]
fn open_aside(codec: Codec, slow: Duration) -> Option<Receiver<Box<dyn Hardware>>> {
    let (opened, opening) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("backcord-card-opens".into())
        .spawn(move || match gpu::open(codec, slow) {
            Ok(hardware) => {
                let _ = opened.send(hardware);
            }
            Err(error) => tracing::info!(
                ?codec,
                error = format!("{error:#}"),
                "decoding on the processor"
            ),
        })
        .ok()?;
    Some(opening)
}

/// Only Windows' cards decode so far.
#[cfg(not(windows))]
fn open_aside(_: Codec, _: Duration) -> Option<Receiver<Box<dyn Hardware>>> {
    None
}

/// The threads a stream shown large decodes on: up to four.
fn threads_for_large() -> u32 {
    std::thread::available_parallelism().map_or(1, |cores| cores.get().min(4)) as u32
}

impl Software {
    fn open(codec: Codec, threads: u32) -> Result<Self> {
        let threads = threads.max(1) as c_uint;
        // Null means the codec couldn't start.
        let (raw, decode, free): (_, DecodeFn, FreeFn) = match codec {
            Codec::Vp8 => (
                // SAFETY: plain values.
                unsafe { backcord_decoder_new(0, threads) },
                backcord_decoder_decode,
                backcord_decoder_free,
            ),
            Codec::H264 => (
                // SAFETY: plain values.
                unsafe { backcord_decoder_new(1, threads) },
                backcord_decoder_decode,
                backcord_decoder_free,
            ),
            #[cfg(hevcdec)]
            Codec::H265 => (
                // SAFETY: plain values.
                unsafe { backcord_hevc_new(threads) },
                backcord_hevc_decode,
                backcord_hevc_free,
            ),
            // Not in DECODES, so Discord sends this viewer H264.
            #[cfg(not(hevcdec))]
            Codec::H265 => bail!("this build of BACKCORD can't decode H265"),
            Codec::Av1 => (
                // SAFETY: plain values.
                unsafe { backcord_av1_new(threads) },
                backcord_av1_decode,
                backcord_av1_free,
            ),
        };
        if raw.is_null() {
            bail!("could not start the {codec:?} decoder");
        }
        Ok(Self {
            raw,
            decode,
            free,
            last: None,
        })
    }

    /// What the last picture decoded said of its colours: its matrix, when
    /// BT.601's or BT.709's, and whether it's in the full range.
    fn colour(&self, codec: Codec) -> (Option<Colours>, bool) {
        if !matches!(codec, Codec::Vp8 | Codec::H264) {
            return (None, false);
        }
        let (mut matrix, mut full_range) = (-1, 0);
        // SAFETY: a decoder native/decode.c made, still live.
        unsafe { backcord_decoder_colour(self.raw, &mut matrix, &mut full_range) };
        let said = match matrix {
            1 => Some(Colours::Bt709),
            0 => Some(Colours::Bt601),
            _ => None,
        };
        (said, full_range != 0)
    }

    /// Decodes a whole frame. None while the decoder holds it back.
    fn decode(&mut self, codec: Codec, frame: &[u8]) -> Result<Option<Picture<'_>>> {
        let mut raw = RawPicture {
            width: 0,
            height: 0,
            y: std::ptr::null(),
            u: std::ptr::null(),
            v: std::ptr::null(),
            y_stride: 0,
            u_stride: 0,
            v_stride: 0,
        };
        // The call lets go of the last one.
        self.last = None;
        // SAFETY: the frame outlives the call; the picture points into the
        // decoder, which `Picture` borrows.
        let decoded = unsafe { (self.decode)(self.raw, frame.as_ptr(), frame.len(), &mut raw) };
        match decoded {
            ..0 => bail!("could not decode a {codec:?} frame ({decoded})"),
            0 => Ok(None),
            _ => {
                if raw.width <= 0
                    || raw.height <= 0
                    || raw.y_stride <= 0
                    || raw.u_stride <= 0
                    || raw.v_stride <= 0
                {
                    bail!("the {codec:?} decoder gave an empty picture");
                }
                self.last = Some(raw);
                Ok(self.last(codec))
            }
        }
    }

    /// The last frame's picture; none when it gave none.
    fn last(&self, codec: Codec) -> Option<Picture<'_>> {
        let raw = self.last.as_ref()?;
        let (width, height) = (raw.width as u32, raw.height as u32);
        let chroma = height.div_ceil(2) as usize;
        let (said, full_range) = self.colour(codec);
        // SAFETY: the decoder's planes hold `height` rows of luma and half as
        // many of each chroma plane, at these strides, checked positive as
        // they came, and stay until its next frame, before which `decode`
        // forgets them.
        let plane = |data: *const c_uchar, stride: c_int, rows: usize| unsafe {
            std::slice::from_raw_parts(data, stride as usize * rows)
        };
        Some(Picture {
            width,
            height,
            y: plane(raw.y, raw.y_stride, height as usize),
            u: plane(raw.u, raw.u_stride, chroma),
            v: plane(raw.v, raw.v_stride, chroma),
            strides: [
                raw.y_stride as u32,
                raw.u_stride as u32,
                raw.v_stride as u32,
            ],
            said,
            full_range,
            skipped: 0,
        })
    }
}

impl Picture<'_> {
    /// The picture's planes, as a feed's sink takes them.
    pub fn i420(&self) -> crate::picture::I420<'_> {
        crate::picture::I420 {
            width: self.width,
            height: self.height,
            y: self.y,
            u: self.u,
            v: self.v,
            strides: self.strides,
        }
    }

    /// Writes the picture as RGBA, `width * 4` bytes a row: the tests'
    /// check of what decoded, the app drawing through [`Self::i420`].
    #[cfg(test)]
    pub fn to_rgba(&self, out: &mut [u8]) {
        // libyuv's ABGR is R, G, B, A in memory.
        livekit::webrtc::native::yuv_helper::i420_to_abgr(
            self.y,
            self.strides[0],
            self.u,
            self.strides[1],
            self.v,
            self.strides[2],
            out,
            self.width * 4,
            self.width as i32,
            self.height as i32,
        );
    }
}

impl Drop for Software {
    fn drop(&mut self) {
        // SAFETY: raw came from the constructor `free` belongs with, and
        // is freed once.
        unsafe { (self.free)(self.raw) };
    }
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    use super::proof::{difference, moving};
    use super::*;

    fn fixture(name: &str) -> Vec<u8> {
        std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../testing/fixtures")
                .join(name),
        )
        .unwrap()
    }

    fn check(codec: Codec, frame: &[u8]) {
        let mut decoder = Decoder::new(codec).unwrap();
        let picture = decoder
            .decode(frame)
            .unwrap()
            .expect("a picture from a keyframe");
        assert_eq!((picture.width, picture.height), (320, 180), "{codec:?}");
        let mut rgba = vec![0; 320 * 180 * 4];
        picture.to_rgba(&mut rgba);
        // The same again until the next frame, and gone once that fails.
        let mut again = vec![0; 320 * 180 * 4];
        let last = decoder.last().expect("the last picture");
        assert_eq!((last.width, last.height), (320, 180));
        last.to_rgba(&mut again);
        assert!(again == rgba, "{codec:?}'s last picture is the same");
        assert!(rgba.chunks_exact(4).all(|pixel| pixel[3] == 255));
        let colours: std::collections::HashSet<_> =
            rgba.chunks_exact(4).map(|pixel| pixel[0] / 32).collect();
        assert!(
            colours.len() > 3,
            "{codec:?} decoded to a picture, not a flat colour"
        );
        assert!(decoder.decode(b"not video").is_err() || codec != Codec::Vp8);
        assert!(codec != Codec::Vp8 || decoder.last().is_none());
    }

    /// A graphics card that decodes `good` frames, then fails; the last
    /// `held` of them give no picture.
    #[derive(Default)]
    struct Card {
        good: u32,
        held: u32,
        grey: Vec<u8>,
        /// The last picture isn't read yet; how many were, and whether
        /// reading one fails.
        unread: bool,
        reads: std::sync::Arc<std::sync::atomic::AtomicU32>,
        unreadable: bool,
    }

    impl Hardware for Card {
        fn engine(&self) -> &'static str {
            "a card"
        }

        fn decode(&mut self, _: &[u8], wanted: bool) -> Result<bool> {
            if self.good == 0 {
                bail!("the card went away");
            }
            self.good -= 1;
            let came = self.good >= self.held;
            self.unread |= came;
            if wanted {
                self.read()?;
            }
            Ok(came)
        }

        fn came(&self) -> Came {
            Came::of(&self.picture())
        }

        fn read(&mut self) -> Result<()> {
            if std::mem::take(&mut self.unread) {
                if self.unreadable {
                    bail!("the card went away");
                }
                self.reads
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
            Ok(())
        }

        fn picture(&self) -> Picture<'_> {
            Picture {
                width: 2,
                height: 2,
                y: &self.grey[..4],
                u: &self.grey[4..5],
                v: &self.grey[5..],
                strides: [2, 1, 1],
                said: None,
                full_range: false,
                skipped: 0,
            }
        }
    }

    /// When the graphics card fails, the processor goes on from the next
    /// keyframe, the very frame it failed on if that's one; the frames
    /// before it are errors, so the watcher asks for one.
    #[test]
    fn the_processor_takes_over_from_a_failing_card() {
        let with = |good| Decoder {
            codec: Codec::H264,
            threads: 1,
            hardware: Some(Box::new(Card {
                good,
                grey: vec![128; 6],
                ..Card::default()
            })),
            software: None,
            waiting: false,
            opening: None,
            ready: None,
            card: None,
            kept: Kept::default(),
            missed: 0,
        };
        let recording = fixture("stream-h264.h264");
        let keyframe = first_unit(&recording, 9);
        assert!(starts_afresh(Codec::H264, keyframe));
        let later = [0, 0, 0, 1, 0x41, 0x9a];
        assert!(!starts_afresh(Codec::H264, &later));

        let mut decoder = with(1);
        assert_eq!(decoder.engine(), "a card");
        assert_eq!(decoder.decode(&later).unwrap().unwrap().width, 2);
        assert!(decoder.decode(&later).is_err(), "no keyframe yet");
        assert_eq!(decoder.engine(), "FFmpeg H264");
        assert!(decoder.decode(&later).is_err(), "still none");
        assert_eq!(decoder.decode(keyframe).unwrap().unwrap().width, 320);

        let mut decoder = with(0);
        assert_eq!(decoder.decode(keyframe).unwrap().unwrap().width, 320);
    }

    /// A card that opens while the processor decodes asks for a keyframe
    /// once, and takes over at the next one.
    #[test]
    fn the_card_takes_over_at_a_keyframe() {
        let recording = fixture("stream-h264.h264");
        let keyframe = first_unit(&recording, 9);
        let mut decoder = Decoder::with_threads(Codec::H264, 1).unwrap();
        let (opened, opening) = std::sync::mpsc::channel();
        decoder.opening = Some(opening);
        assert!(!decoder.wants_keyframe(), "still opening");
        opened
            .send(Box::new(Card {
                good: 5,
                grey: vec![128; 6],
                ..Card::default()
            }) as Box<dyn Hardware>)
            .unwrap();
        assert!(decoder.wants_keyframe());
        assert!(!decoder.wants_keyframe(), "said once");
        let _ = decoder.decode(&[0, 0, 0, 1, 0x41, 0x9a]);
        assert_eq!(decoder.engine(), "FFmpeg H264");
        assert_eq!(decoder.decode(keyframe).unwrap().unwrap().width, 2);
        assert_eq!(decoder.engine(), "a card");
    }

    /// The recorded AV1 stream's temporal units.
    fn av1_units() -> Vec<Vec<u8>> {
        let recording = fixture("stream-av1.obu");
        let (mut units, mut at) = (vec![], 0);
        while at < recording.len() {
            // The last has no delimiter after it to end at.
            let ended = [&recording[at..], &[0x12, 0]].concat();
            let unit = first_temporal_unit(&ended);
            at += unit.len();
            units.push(unit);
        }
        units
    }

    fn on_card_for_av1(good: u32, held: u32) -> Decoder {
        Decoder {
            hardware: Some(Box::new(Card {
                good,
                held,
                grey: vec![128; 6],
                ..Card::default()
            })),
            ..Decoder::on_gpu(Codec::Av1).unwrap()
        }
    }

    /// An AV1 stream whose card fails at any frame goes on in dav1d at that
    /// very frame, as if dav1d had decoded from the start. Long after the last
    /// keyframe, it waits for the next, every frame between an error.
    #[test]
    fn dav1d_takes_over_from_a_failing_card() {
        let units = av1_units();
        assert!(starts_afresh(Codec::Av1, &units[0]));
        assert!(!starts_afresh(Codec::Av1, &units[1]));

        let drawn = |picture: Picture<'_>| {
            let mut rgba = vec![0; 320 * 180 * 4];
            assert_eq!((picture.width, picture.height), (320, 180));
            picture.to_rgba(&mut rgba);
            rgba
        };
        // Failing at each, with none held back, and with the last two.
        for fails in 0..units.len() {
            for held in [0, fails.min(2)] {
                let mut decoder = on_card_for_av1(fails as u32, held as u32);
                let mut dav1d = Decoder::with_threads(Codec::Av1, 1).unwrap();
                for (at, unit) in units.iter().enumerate() {
                    let ours = drawn(dav1d.decode(unit).unwrap().unwrap());
                    let theirs = decoder.decode(unit).unwrap();
                    if at < fails {
                        assert_eq!(theirs.is_some(), at < fails - held, "{at} of {fails}");
                        continue;
                    }
                    let theirs = theirs.expect("a picture");
                    let skipped = if at == fails { held as u32 } else { 0 };
                    assert_eq!(theirs.skipped, skipped, "{at} of {fails}");
                    assert!(drawn(theirs) == ours, "{at}, failing at {fails}");
                }
                assert_eq!(decoder.engine(), "dav1d");
                assert!(decoder.card.is_none(), "it isn't tried again");
            }
        }

        let mut decoder = on_card_for_av1(MOST_KEPT as u32, 0);
        decoder.decode(&units[0]).unwrap();
        for _ in 1..MOST_KEPT {
            assert_eq!(decoder.decode(&units[1]).unwrap().unwrap().width, 2);
        }
        assert!(decoder.decode(&units[1]).is_err(), "too many to go over");
        assert!(decoder.waits_for_keyframe());
        assert!(decoder.decode(&units[1]).is_err(), "still none");
        assert_eq!(decoder.decode(&units[0]).unwrap().unwrap().width, 320);
        assert!(!decoder.waits_for_keyframe());
    }

    /// Of a second of pictures nobody wants none is read from the card, and
    /// the last is once it's asked for, however often: each was before.
    #[test]
    fn a_picture_nobody_wants_is_read_only_once_asked_for() {
        let units = av1_units();
        let reads = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
        let counted = || reads.load(std::sync::atomic::Ordering::Relaxed);
        let mut decoder = Decoder {
            hardware: Some(Box::new(Card {
                good: 120,
                grey: vec![128; 6],
                reads: reads.clone(),
                ..Card::default()
            })),
            ..Decoder::on_gpu(Codec::Av1).unwrap()
        };
        for _ in 0..60 {
            let came = decoder.decode_for(&units[1], false).unwrap().unwrap();
            assert_eq!((came.width, came.height), (2, 2), "its size is known");
        }
        assert_eq!(counted(), 0);
        for _ in 0..3 {
            assert_eq!(decoder.last().unwrap().width, 2);
        }
        assert_eq!(counted(), 1);
        for _ in 0..60 {
            decoder.decode(&units[1]).unwrap().unwrap();
        }
        assert_eq!(counted(), 61, "each one wanted is");
    }

    /// A card that fails only as a picture is read, when it's asked for, gives
    /// dav1d's of that very frame, and what it owed counts as let go of.
    #[test]
    fn a_picture_the_card_loses_unread_is_made_again() {
        let units = av1_units();
        let lossy = |good, held| Decoder {
            hardware: Some(Box::new(Card {
                good,
                held,
                grey: vec![128; 6],
                unreadable: true,
                ..Card::default()
            })),
            ..Decoder::on_gpu(Codec::Av1).unwrap()
        };
        let drawn = |picture: Picture<'_>| {
            let mut rgba = vec![0; 320 * 180 * 4];
            assert_eq!((picture.width, picture.height), (320, 180));
            picture.to_rgba(&mut rgba);
            rgba
        };
        assert!(units.len() > 3);
        for held in [0, 1, 2] {
            let mut decoder = lossy(3, held);
            let mut dav1d = Decoder::with_threads(Codec::Av1, 1).unwrap();
            let mut ours = Vec::new();
            for (at, unit) in units[..3].iter().enumerate() {
                let came = decoder.decode_for(unit, false).unwrap();
                assert_eq!(came.is_some(), at < 3 - held as usize);
                ours = drawn(dav1d.decode(unit).unwrap().unwrap());
            }
            assert!(drawn(decoder.last().unwrap()) == ours, "{held} owed");
            assert_eq!(decoder.engine(), "dav1d");
            let next = decoder.decode_for(&units[3], false).unwrap().unwrap();
            assert_eq!(next.skipped, held, "frames whose picture never came");
            let ours = drawn(dav1d.decode(&units[3]).unwrap().unwrap());
            assert!(drawn(decoder.last().unwrap()) == ours, "it goes on");
        }

        // Too long after a keyframe there's nothing to make it from.
        let mut decoder = lossy(200, 0);
        for at in 0..=MOST_KEPT {
            decoder.decode_for(&units[at.min(1)], false).unwrap();
        }
        assert!(decoder.last().is_none());
        assert!(decoder.waits_for_keyframe());
        assert!(decoder.decode_for(&units[1], true).is_err());
        assert_eq!(decoder.decode(&units[0]).unwrap().unwrap().width, 320);
    }

    /// A small AV1 stream starts in dav1d, and leaves the card where it is
    /// once one decodes it.
    #[test]
    fn a_small_av1_stream_stays_where_it_decodes() {
        let units = av1_units();
        let mut decoder = Decoder::on_gpu(Codec::Av1).unwrap();
        for unit in &units {
            assert_eq!(decoder.decode(unit).unwrap().unwrap().width, 320);
        }
        assert!(decoder.hardware.is_none());
        assert_eq!(decoder.engine(), "dav1d");
        assert!(decoder.card.is_some(), "a larger one may still go to it");

        let mut decoder = on_card_for_av1(9, 0);
        assert_eq!(decoder.decode(&units[0]).unwrap().unwrap().width, 2);
        assert_eq!(decoder.engine(), "a card");
    }

    #[test]
    fn a_recorded_h265_stream_starts_afresh() {
        let recording = fixture("stream-h265.h265");
        assert!(starts_afresh(Codec::H265, first_unit(&recording, 35 << 1)));
        // A trailing picture, type 1.
        assert!(!starts_afresh(Codec::H265, &[0, 0, 1, 2, 1, 0xd0]));
    }

    /// The processor time this process has taken, on all its threads, and
    /// the memory only it holds, in MiB.
    #[cfg(windows)]
    fn used() -> (Duration, f64) {
        use windows::Win32::{
            Foundation::FILETIME,
            System::{
                ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
                Threading::{GetCurrentProcess, GetProcessTimes},
            },
        };
        let mut times = [FILETIME::default(); 4];
        let [made, ended, kernel, user] = &mut times;
        let mut counters = PROCESS_MEMORY_COUNTERS {
            cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
            ..Default::default()
        };
        // SAFETY: this process's own handle, and places that outlive the
        // calls, the counters of the size they say.
        unsafe {
            GetProcessTimes(GetCurrentProcess(), made, ended, kernel, user).unwrap();
            GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb).unwrap();
        }
        let ticks =
            |time: FILETIME| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
        (
            Duration::from_nanos((ticks(times[2]) + ticks(times[3])) * 100),
            counters.PagefileUsage as f64 / f64::from(1 << 20),
        )
    }

    /// Decodes `frames`, one each `pace` or as fast as it goes, and prints
    /// how long each took and the processor time.
    #[cfg(windows)]
    fn measure(what: &str, decoder: &mut Decoder, frames: &[Vec<u8>], pace: Option<Duration>) {
        measure_for(what, decoder, frames, pace, true);
    }

    /// The same of pictures that are `wanted`, or that nobody sees.
    #[cfg(windows)]
    fn measure_for(
        what: &str,
        decoder: &mut Decoder,
        frames: &[Vec<u8>],
        pace: Option<Duration>,
        wanted: bool,
    ) {
        let (mut took, mut worst, mut pictures) = (Duration::ZERO, Duration::ZERO, 0);
        let (before, _) = used();
        let started = std::time::Instant::now();
        for (at, frame) in frames.iter().enumerate() {
            if let Some(pace) = pace {
                std::thread::sleep((pace * at as u32).saturating_sub(started.elapsed()));
            }
            let began = std::time::Instant::now();
            pictures += u32::from(decoder.decode_for(frame, wanted).unwrap().is_some());
            let one = began.elapsed();
            took += one;
            worst = worst.max(one);
        }
        let (after, _) = used();
        let each = |time: Duration| time.as_secs_f64() * 1000.0 / frames.len() as f64;
        eprintln!(
            "  {what:<28} {:>6.2} ms a frame (worst {:>6.2}), {:>6.2} ms of processor time a frame, {pictures} pictures",
            each(took),
            worst.as_secs_f64() * 1000.0,
            each(after - before),
        );
    }

    /// The graphics card's pictures are the processor's, within 3 levels,
    /// and what each costs. On Windows, from the test program alone, no
    /// files needed:
    /// `backcord_core-<hash>.exe the_card_decodes --ignored --nocapture --test-threads=1`
    #[cfg(windows)]
    #[test]
    #[ignore = "needs a graphics card that decodes video"]
    fn the_card_decodes_as_the_processor_does() {
        const FRAMES: usize = 180;
        const SIXTY: Option<Duration> = Some(Duration::from_micros(16_667));
        for (codec, size) in [
            (Codec::H264, (1920, 1080)),
            (Codec::H265, (1920, 1080)),
            (Codec::H264, (1280, 720)),
            #[cfg(hevcdec)]
            (Codec::Av1, (1920, 1080)),
            #[cfg(hevcdec)]
            (Codec::Av1, (1280, 720)),
            #[cfg(hevcdec)]
            (Codec::Av1, (640, 360)),
        ] {
            let Some((encoder, frames)) = moving(codec, size, FRAMES) else {
                eprintln!("{codec:?}: NOT MEASURED, no encoder here makes it");
                continue;
            };
            let bytes: usize = frames.iter().map(Vec::len).sum();
            eprintln!(
                "{codec:?} {}x{}, {} frames of {} kB by {encoder}",
                size.0,
                size.1,
                frames.len(),
                bytes / frames.len() / 1000
            );
            let card = || {
                Decoder::on_card(codec, 1, Duration::from_secs(1))
                    .unwrap_or_else(|| panic!("the card doesn't open for {codec:?}"))
            };
            let mut first = card();
            measure("card", &mut first, &frames, None);
            measure("card, 60 a second", &mut first, &frames, SIXTY);
            // The difference is what not reading back saves; then what the
            // return to view waits.
            measure_for(
                "card, unseen, 60 a second",
                &mut first,
                &frames,
                SIXTY,
                false,
            );
            let began = std::time::Instant::now();
            assert!(first.last().is_some());
            eprintln!("  the last picture, read late: {:?}", began.elapsed());
            assert!(first.hardware.is_some(), "it never fell back");
            drop(first);
            for threads in [1, threads_for_large()] {
                let name = format!("processor, {threads} threads");
                let mut processor = Decoder::with_threads(codec, threads).unwrap();
                measure(&name, &mut processor, &frames, None);
                measure(
                    &format!("{name}, 60 a second"),
                    &mut processor,
                    &frames,
                    SIXTY,
                );
            }
            // The same pictures.
            let (mut on_card, mut processor) = (card(), Decoder::with_threads(codec, 1).unwrap());
            let mut largest = 0;
            for (at, frame) in frames.iter().enumerate() {
                let theirs = on_card.decode(frame).unwrap();
                let theirs = theirs.unwrap_or_else(|| panic!("no picture for frame {at}"));
                let ours = processor.decode(frame).unwrap();
                let ours = ours.unwrap_or_else(|| panic!("no picture for frame {at}"));
                if at == 0 {
                    eprintln!(
                        "  colours: card {:?} full {}, processor {:?} full {}",
                        theirs.said, theirs.full_range, ours.said, ours.full_range
                    );
                }
                largest = largest.max(difference(&ours, &theirs));
            }
            eprintln!("  largest difference: {largest} levels");
            assert!(largest <= 3, "{codec:?} differs by {largest} levels");
            drop((on_card, processor));
            assert!(!gpu::in_use(), "the card is let go of");
            // What one more decoder costs, on the one device they share.
            let (_, mut before) = used();
            let mut open = Vec::new();
            for count in 1..=4 {
                let mut one = card();
                for frame in &frames[..10] {
                    one.decode(frame).unwrap();
                }
                open.push(one);
                let (_, after) = used();
                eprintln!("  decoder {count} on the card: {:+.1} MiB", after - before);
                before = after;
            }
        }
    }

    /// A picture read from the card once it's asked for is the one read as it
    /// was decoded, byte for byte, whatever came unread before it, another
    /// size too. By hand, as `the_card_decodes_as_the_processor_does`.
    #[cfg(windows)]
    #[test]
    #[ignore = "needs a graphics card that decodes video"]
    fn a_picture_read_late_from_the_card_is_the_same() {
        let whole = |picture: Picture<'_>| {
            let planes = [picture.y, picture.u, picture.v].map(<[u8]>::to_vec);
            (picture.width, picture.height, planes, picture.strides)
        };
        for codec in [
            Codec::H264,
            Codec::H265,
            #[cfg(hevcdec)]
            Codec::Av1,
        ] {
            let made = [(1920, 1080), (1280, 720)].map(|size| moving(codec, size, 20));
            let [Some((_, mut frames)), Some((_, smaller))] = made else {
                eprintln!("{codec:?}: NOT CHECKED, no encoder here makes it");
                continue;
            };
            frames.extend(smaller);
            let card = || Decoder::on_card(codec, 1, Duration::from_secs(1)).unwrap();
            let (mut at_once, mut late) = (card(), card());
            for (at, frame) in frames.iter().enumerate() {
                let ours = at_once.decode(frame).unwrap().map(whole);
                let came = late.decode_for(frame, false).unwrap();
                assert_eq!(
                    came.map(|came| (came.width, came.height)),
                    ours.as_ref().map(|ours| (ours.0, ours.1)),
                    "{codec:?}, frame {at}"
                );
                // Those between are never read.
                if at % 7 == 6 || at + 1 == frames.len() {
                    let theirs = late.last().map(whole);
                    assert!(theirs == ours, "{codec:?}, frame {at}");
                }
            }
            assert!(late.hardware.is_some(), "it never fell back");
        }
    }

    /// The recordings' colours as their decoders read them: in the limited
    /// range, whatever matrix they say.
    fn check_said(codec: Codec, frame: &[u8]) {
        let mut decoder = Decoder::new(codec).unwrap();
        let picture = decoder.decode(frame).unwrap().unwrap();
        assert!(!picture.full_range, "{codec:?}");
        eprintln!("{codec:?} says {:?}", picture.said);
    }

    /// The first access unit of an Annex B recording: up to its second
    /// delimiter, whose NAL header starts with `delimiter`.
    fn first_unit(file: &[u8], delimiter: u8) -> &[u8] {
        let second = (1..file.len() - 4)
            .find(|&at| file[at..at + 5] == [0, 0, 0, 1, delimiter])
            .unwrap();
        &file[..second]
    }

    /// The first temporal unit of an AV1 recording: its OBUs, each giving
    /// its size, up to the second temporal delimiter (type 2).
    fn first_temporal_unit(file: &[u8]) -> Vec<u8> {
        let mut at = 0;
        loop {
            let (mut size, mut used) = (0, 0);
            while file[at + 1 + used] & 0x80 != 0 {
                size |= usize::from(file[at + 1 + used] & 0x7f) << (7 * used);
                used += 1;
            }
            size |= usize::from(file[at + 1 + used]) << (7 * used);
            let next = at + 2 + used + size;
            if at > 0 && (file[at] >> 3) & 0x0f == 2 {
                return file[..at].to_vec();
            }
            at = next;
        }
    }

    /// Frames that a network damaged, one after another into decoders that
    /// go on. See backcord-discord's broken.rs.
    #[test]
    fn broken_data_streams_draw_or_not() {
        use crate::broken::{MIB, throw};
        let vp8 = fixture("stream-vp8.ivf");
        let header = usize::from(u16::from_le_bytes([vp8[6], vp8[7]]));
        let size = u32::from_le_bytes(vp8[header..header + 4].try_into().unwrap()) as usize;
        let streams = [
            (
                "vp8 frames",
                Codec::Vp8,
                vp8[header + 12..header + 12 + size].to_vec(),
            ),
            (
                "h264 frames",
                Codec::H264,
                first_unit(&fixture("stream-h264.h264"), 9).to_vec(),
            ),
            (
                "h265 frames",
                Codec::H265,
                first_unit(&fixture("stream-h265.h265"), 0x46).to_vec(),
            ),
            (
                "av1 frames",
                Codec::Av1,
                first_temporal_unit(&fixture("stream-av1.obu")),
            ),
        ];
        for (name, codec, frame) in streams {
            let mut decoder = Decoder::new(codec).unwrap();
            let mut came = 0;
            throw(name, vec![frame], 256 * MIB, move |data| {
                came += 1;
                // As after a stream's codec changed.
                if came % 200 == 0 {
                    decoder = Decoder::new(codec).unwrap();
                }
                if let Ok(Some(picture)) = decoder.decode(data) {
                    let pixels = picture.width as usize * picture.height as usize;
                    // Drawing the largest again and again would be the test's time.
                    if pixels <= 1 << 20 {
                        picture.to_rgba(&mut vec![0; pixels * 4]);
                    }
                }
            });
        }
    }

    /// The parameter sets and pictures of an MP4's H264 and H265.
    #[test]
    fn broken_data_parameter_sets_are_read_or_left() {
        use crate::broken::{MIB, throw};
        let avc = [&[
            1, 0x42, 0xc0, 0x1f, 0xff, 0xe1, 0, 4, 0x67, 1, 2, 3, 1, 0, 2, 0x68, 1,
        ][..]];
        let mut hevc = vec![1; 22];
        hevc.extend([3, 0x20, 0, 1, 0, 2, 0x40, 1, 0x21, 0, 1, 0, 2, 0x42, 1]);
        let samples = vec![
            avc.concat(),
            hevc,
            vec![0, 0, 0, 3, 0x65, 1, 2, 0, 0, 0, 1, 9],
        ];
        throw("parameter sets", samples, 4 * MIB, |data| {
            for hevc in [false, true] {
                annex_b::configuration(hevc, data);
                for length in [1, 2, 4] {
                    let _ = annex_b::append(hevc, length, data, &mut Vec::new());
                }
            }
        });
    }

    #[test]
    fn decodes_the_recorded_streams() {
        let vp8 = fixture("stream-vp8.ivf");
        let header = usize::from(u16::from_le_bytes([vp8[6], vp8[7]]));
        let size = u32::from_le_bytes(vp8[header..header + 4].try_into().unwrap()) as usize;
        check(Codec::Vp8, &vp8[header + 12..header + 12 + size]);
        check(Codec::H264, first_unit(&fixture("stream-h264.h264"), 9));
        check_said(Codec::H264, first_unit(&fixture("stream-h264.h264"), 9));
        // AV1 as it comes, and as DAVE leaves it, the last OBU without its
        // size.
        let unit = first_temporal_unit(&fixture("stream-av1.obu"));
        check(Codec::Av1, &unit);
        let elements = backcord_discord::rtp::obu_elements(&unit).unwrap();
        let last = elements.last().unwrap();
        // Its header, then a size of one LEB128 byte, or two from 128 on.
        let sized_last = 1 + last.len() + usize::from(last.len() > 128);
        check(
            Codec::Av1,
            &[&unit[..unit.len() - sized_last], last.as_slice()].concat(),
        );
        // H265's delimiter is NAL type 35.
        if cfg!(hevcdec) {
            check(
                Codec::H265,
                first_unit(&fixture("stream-h265.h265"), 35 << 1),
            );
        }
    }
}
