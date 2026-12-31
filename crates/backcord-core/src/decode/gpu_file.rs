//! A video file's H264, H265 or AV1 pictures on the graphics card, for
//! native/video.c, which reads the file and calls this through
//! [`CardFunctions`]. Pictures come in the order they show; each takes its
//! time from the packet it came from. Whatever goes wrong is a failure, on
//! which the player has the processor decode from where it was
//! (`Video::go_on_without_card`).

use std::ffi::{c_int, c_uchar, c_void};

use anyhow::{Context as _, Result, bail};
use backcord_discord::rtp::Codec;

use super::{
    CardFunctions, CardPlanes, Hardware as _, annex_b, av1,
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
    swap,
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

/// How a file keeps its packets, with what goes before each keyframe.
enum Kept {
    Nal {
        hevc: bool,
        configuration: annex_b::Configuration,
    },
    /// AV1's are as the decoder takes them; the file's sequence header, in
    /// the OBUs here, is what the decoder forgets as the file moves.
    Av1(Vec<u8>),
}

struct FileDecoder {
    decoder: GpuDecoder,
    kept: Kept,
    waiting: Vec<Waiting>,
    held: u32,
    /// The packet being given, as the decoder takes it.
    packet: Vec<u8>,
    ended: bool,
    /// A picture came since the file opened.
    any: bool,
    /// The size pictures are drawn at, once it's known.
    shown: Option<(u32, u32)>,
}

impl FileDecoder {
    fn open(codec: Codec, extradata: &[u8]) -> Result<Self> {
        const NOT_ITS: &str = "not 4:2:0 pictures a card decodes, or damaged";
        let (kept, deep) = if codec == Codec::Av1 {
            let (sequence, units) = av1::configuration(extradata).context(NOT_ITS)?;
            if !sequence.fits_card() {
                bail!(NOT_ITS);
            }
            (Kept::Av1(units.to_vec()), false)
        } else {
            let hevc = codec == Codec::H265;
            let configuration = annex_b::configuration(hevc, extradata).context(NOT_ITS)?;
            let deep = configuration.deep;
            let kept = Kept::Nal {
                hevc,
                configuration,
            };
            (kept, deep)
        };
        Ok(Self {
            decoder: gpu::open_file(codec, deep)?,
            kept,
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
        match &self.kept {
            Kept::Nal {
                hevc,
                configuration,
            } => {
                if keyframe {
                    self.packet.extend(&configuration.sets);
                }
                let length = configuration.length;
                if annex_b::append(*hevc, length, data, &mut self.packet).is_none() {
                    // A damaged packet is skipped, as the processor's
                    // decoders do.
                    return Ok(());
                }
            }
            Kept::Av1(units) => {
                if keyframe {
                    self.packet.extend(units);
                }
                self.packet.extend(data);
            }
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
                    // At the end every one must have come: the processor may
                    // still have those the card kept.
                    let missing = self.waiting.iter().any(|waiting| !waiting.hidden);
                    if self.ended && (missing || !self.any && !self.waiting.is_empty()) {
                        bail!("the graphics card's decoder kept pictures back");
                    }
                    return Ok(None);
                }
            };
            let time = picture.time().context("a picture without its time")?;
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

unsafe extern "C" fn open(codec: c_int, extradata: *const c_uchar, size: c_int) -> *mut c_void {
    if extradata.is_null() || size <= 0 {
        return std::ptr::null_mut();
    }
    // SAFETY: video.c's extradata holds `size` bytes for this call.
    let extradata = unsafe { std::slice::from_raw_parts(extradata, size as usize) };
    let codec = match codec {
        0 => Codec::H264,
        1 => Codec::H265,
        _ => Codec::Av1,
    };
    match FileDecoder::open(codec, extradata) {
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

unsafe extern "C" fn swap(card: *mut c_void, bytes: *mut c_void) -> c_int {
    // SAFETY: as in `send`; `bytes` is the Vec video.rs lends for this call.
    let (decoder, bytes) = unsafe {
        (
            &mut *card.cast::<FileDecoder>(),
            &mut *bytes.cast::<Vec<u8>>(),
        )
    };
    c_int::from(decoder.decoder.swap_planes(bytes))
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
