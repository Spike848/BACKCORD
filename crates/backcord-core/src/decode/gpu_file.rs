//! A video file's H264 or H265 pictures on the graphics card, for
//! native/video.c, which reads the file and calls this through
//! [`CardFunctions`]. Pictures come in the order they show; each takes its
//! time from the packet it came from. Whatever goes wrong is a failure, on
//! which the player has the processor decode from where it was
//! (`Video::fall_back`).

use std::ffi::{c_int, c_uchar, c_void};

use anyhow::{Context as _, Result, bail};
use backcord_discord::rtp::Codec;

use super::{
    CardFunctions, CardPlanes, Hardware as _, annex_b,
    gpu::{self, GpuDecoder, MOST_TURNS, Output},
};

/// Only pictures this wide or tall go to the card: smaller ones cost the
/// processor little.
const LEAST_SIDE: c_int = 1920;
/// The most packets taken in a row without a picture back, past any order
/// a file keeps its pictures in.
const MOST_HELD: u32 = 64;

pub(super) static FUNCTIONS: CardFunctions = CardFunctions {
    least_side: LEAST_SIDE,
    ..ANY_SIZE
};

/// The same for pictures of any size, which the tests' small files have.
pub(super) const ANY_SIZE: CardFunctions = CardFunctions {
    least_side: 0,
    open,
    send,
    receive,
    shown,
    flush,
    free,
};

/// A packet given whose picture hasn't come back.
struct Waiting {
    /// Its time as the decoder knows it, and in the file's units.
    time: i64,
    pts: i64,
    /// Decoded only for others to build on.
    hidden: bool,
}

struct FileDecoder {
    decoder: GpuDecoder,
    hevc: bool,
    configuration: annex_b::Configuration,
    waiting: Vec<Waiting>,
    held: u32,
    /// The packet being given, in Annex B.
    packet: Vec<u8>,
    ended: bool,
    /// A picture came since the file opened.
    any: bool,
    /// The size pictures are drawn at, once it's known.
    shown: Option<(u32, u32)>,
}

impl FileDecoder {
    fn open(hevc: bool, extradata: &[u8]) -> Result<Self> {
        let configuration = annex_b::configuration(hevc, extradata)
            .context("not 4:2:0 pictures a card decodes, or damaged")?;
        let codec = if hevc { Codec::H265 } else { Codec::H264 };
        Ok(Self {
            decoder: gpu::open_file(codec, configuration.deep)?,
            hevc,
            configuration,
            waiting: Vec::new(),
            held: 0,
            packet: Vec::new(),
            ended: false,
            any: false,
            shown: None,
        })
    }

    fn send(&mut self, data: &[u8], waiting: Waiting, keyframe: bool) -> Result<()> {
        self.packet.clear();
        if keyframe {
            self.packet.extend(&self.configuration.sets);
        }
        let length = self.configuration.length;
        if annex_b::append(self.hevc, length, data, &mut self.packet).is_none() {
            // A damaged packet is skipped, as the processor's decoders do.
            return Ok(());
        }
        self.held += 1;
        if self.held > MOST_HELD {
            bail!("the graphics card's decoder gives no pictures");
        }
        self.decoder.give(&self.packet, waiting.time)?;
        self.waiting.push(waiting);
        Ok(())
    }

    /// The next picture's time in the file's units, once it's in the
    /// decoder's planes; none when it wants a packet, or at the end.
    fn receive(&mut self) -> Result<Option<i64>> {
        let mut idle = 0;
        loop {
            let (picture, shape) = match self.decoder.output()? {
                Output::Picture(picture, shape) => (picture, shape),
                Output::Again => {
                    idle += 1;
                    if idle > MOST_TURNS {
                        bail!("the graphics card's decoder doesn't go on");
                    }
                    continue;
                }
                Output::NeedsFrame => {
                    if self.ended && !self.any && !self.waiting.is_empty() {
                        bail!("the graphics card's decoder gave no picture");
                    }
                    return Ok(None);
                }
            };
            // SAFETY: a live sample.
            let time = unsafe { picture.GetSampleTime() }.context("a picture without its time")?;
            // Windows may round a time: the nearest given is the picture's.
            let nearest = self
                .waiting
                .iter()
                .enumerate()
                .min_by_key(|(_, waiting)| waiting.time.abs_diff(time))
                .map(|(at, _)| at);
            let Some(nearest) = nearest else {
                continue;
            };
            let found = self.waiting.swap_remove(nearest);
            // Those that show before it were left out by the decoder.
            self.waiting.retain(|waiting| waiting.time > found.time);
            self.held = 0;
            self.any = true;
            if found.hidden {
                continue;
            }
            self.decoder.read_back(&picture, shape, self.shown)?;
            return Ok(Some(found.pts));
        }
    }
}

fn failed(error: &anyhow::Error) -> c_int {
    tracing::warn!(
        error = format!("{error:#}"),
        "the graphics card stopped decoding a video, so the processor does"
    );
    -1
}

unsafe extern "C" fn open(hevc: c_int, extradata: *const c_uchar, size: c_int) -> *mut c_void {
    if extradata.is_null() || size <= 0 {
        return std::ptr::null_mut();
    }
    // SAFETY: video.c's extradata holds `size` bytes for this call.
    let extradata = unsafe { std::slice::from_raw_parts(extradata, size as usize) };
    match FileDecoder::open(hevc != 0, extradata) {
        Ok(decoder) => {
            tracing::info!(
                engine = decoder.decoder.engine(),
                "the graphics card decodes a video"
            );
            Box::into_raw(Box::new(decoder)).cast()
        }
        Err(error) => {
            tracing::info!(
                error = format!("{error:#}"),
                "decoding a video on the processor"
            );
            std::ptr::null_mut()
        }
    }
}

unsafe extern "C" fn send(
    card: *mut c_void,
    data: *const c_uchar,
    size: usize,
    pts: i64,
    time: i64,
    keyframe: c_int,
    hidden: c_int,
) -> c_int {
    // SAFETY: `card` came from `open`, and video.c uses it from one thread.
    let decoder = unsafe { &mut *card.cast::<FileDecoder>() };
    let sent = if data.is_null() {
        decoder.ended = true;
        decoder.decoder.end()
    } else {
        // SAFETY: the packet holds `size` bytes for this call.
        let data = unsafe { std::slice::from_raw_parts(data, size) };
        let waiting = Waiting {
            time,
            pts,
            hidden: hidden != 0,
        };
        decoder.send(data, waiting, keyframe != 0)
    };
    sent.map_or_else(|error| failed(&error), |()| 0)
}

unsafe extern "C" fn receive(card: *mut c_void, planes: *mut CardPlanes) -> c_int {
    // SAFETY: as in `send`.
    let decoder = unsafe { &mut *card.cast::<FileDecoder>() };
    match decoder.receive() {
        Ok(Some(pts)) => {
            let made = decoder.decoder.card_planes(pts);
            // SAFETY: video.c's own planes, which point into the decoder
            // until its next call.
            unsafe { planes.write(made) };
            1
        }
        Ok(None) => 0,
        Err(error) => failed(&error),
    }
}

unsafe extern "C" fn shown(card: *mut c_void, width: c_int, height: c_int) {
    // SAFETY: as in `send`.
    let decoder = unsafe { &mut *card.cast::<FileDecoder>() };
    decoder.shown = u32::try_from(width).ok().zip(u32::try_from(height).ok());
}

unsafe extern "C" fn flush(card: *mut c_void) {
    // SAFETY: as in `send`.
    let decoder = unsafe { &mut *card.cast::<FileDecoder>() };
    // One that can't forget fails at its next packet or picture.
    decoder.decoder.flush().ok();
    decoder.waiting.clear();
    decoder.held = 0;
    decoder.ended = false;
}

unsafe extern "C" fn free(card: *mut c_void) {
    // SAFETY: `card` came from `open`, and is freed once.
    drop(unsafe { Box::from_raw(card.cast::<FileDecoder>()) });
}
