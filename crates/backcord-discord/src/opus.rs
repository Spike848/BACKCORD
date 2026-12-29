//! Opus, from the libopus inside BACKCORD's libwebrtc archive, which every BACKCORD
//! build links already. A second libopus, such as `opus2` builds, would put
//! the same symbols in the binary twice.

use std::{ffi::c_int, ptr::NonNull};

use anyhow::{Result, bail};
// The libopus these call is in libwebrtc, which this crate links.
use webrtc_sys as _;

#[repr(C)]
struct RawEncoder {
    _private: [u8; 0],
}

#[repr(C)]
struct RawDecoder {
    _private: [u8; 0],
}

unsafe extern "C" {
    fn opus_encoder_create(
        rate: i32,
        channels: c_int,
        application: c_int,
        error: *mut c_int,
    ) -> *mut RawEncoder;
    fn opus_encoder_destroy(encoder: *mut RawEncoder);
    fn opus_encode_float(
        encoder: *mut RawEncoder,
        pcm: *const f32,
        frame_size: c_int,
        data: *mut u8,
        max_data_bytes: i32,
    ) -> i32;
    fn opus_encoder_ctl(encoder: *mut RawEncoder, request: c_int, ...) -> c_int;
    fn opus_decoder_create(rate: i32, channels: c_int, error: *mut c_int) -> *mut RawDecoder;
    fn opus_decoder_get_size(channels: c_int) -> c_int;
    fn opus_decoder_destroy(decoder: *mut RawDecoder);
    fn opus_decode(
        decoder: *mut RawDecoder,
        data: *const u8,
        len: i32,
        pcm: *mut i16,
        frame_size: c_int,
        decode_fec: c_int,
    ) -> c_int;
}

const RATE: i32 = 48_000;
const APPLICATION_VOIP: c_int = 2048;
const APPLICATION_AUDIO: c_int = 2049;
const SET_BITRATE: c_int = 4002;
const SET_COMPLEXITY: c_int = 4010;
const SET_BANDWIDTH: c_int = 4008;
const SET_SIGNAL: c_int = 4024;
const SET_FORCE_CHANNELS: c_int = 4022;
const SET_INBAND_FEC: c_int = 4012;
const SET_PACKET_LOSS_PERC: c_int = 4014;

const BANDWIDTH_FULLBAND: c_int = 1105;
const AUTO: c_int = -1000;
const SIGNAL_VOICE: c_int = 3001;
const SIGNAL_MUSIC: c_int = 3002;

static STUDIO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Studio mode: the microphone goes out untouched, at the most Opus can give.
pub fn set_studio(on: bool) {
    STUDIO.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn studio() -> bool {
    STUDIO.load(std::sync::atomic::Ordering::Relaxed)
}

/// Studio mode's bit rate when none is chosen, in kbit/s.
pub const STUDIO_KBPS: i32 = 320;

/// Studio mode's bit rate, in bit/s.
static STUDIO_BITRATE: std::sync::atomic::AtomicI32 =
    std::sync::atomic::AtomicI32::new(STUDIO_KBPS * 1000);

/// Sets studio mode's bit rate, in kbit/s, from 1 to 510 (the most Discord
/// takes); a call going on takes it at its next block.
pub fn set_studio_bitrate(kbps: i32) {
    STUDIO_BITRATE.store(
        kbps.clamp(1, 510) * 1000,
        std::sync::atomic::Ordering::Relaxed,
    );
}

/// Studio mode's bit rate, in bit/s.
pub fn studio_bitrate() -> i32 {
    STUDIO_BITRATE.load(std::sync::atomic::Ordering::Relaxed)
}

/// What an encoder is tuned for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Application {
    /// Speech, as a microphone sends.
    Voice,
    /// Anything else, such as a shared screen's sound.
    Audio,
}

/// An Opus encoder at 48 kHz.
pub struct Encoder {
    raw: NonNull<RawEncoder>,
    channels: usize,
}

// SAFETY: an encoder is used from one thread at a time, through `&mut`.
unsafe impl Send for Encoder {}

impl Encoder {
    pub fn new(channels: u16, application: Application, bitrate: i32) -> Result<Self> {
        let mut error = 0;
        let application = match application {
            Application::Voice => APPLICATION_VOIP,
            Application::Audio => APPLICATION_AUDIO,
        };
        // SAFETY: valid arguments; `error` is written before returning.
        let raw =
            unsafe { opus_encoder_create(RATE, c_int::from(channels), application, &mut error) };
        let Some(raw) = NonNull::new(raw).filter(|_| error == 0) else {
            bail!("could not start the Opus encoder ({error})");
        };
        let encoder = Self {
            raw,
            channels: usize::from(channels),
        };
        // SAFETY: requests that take one int, as libopus's macros pass it.
        unsafe { opus_encoder_ctl(encoder.raw.as_ptr(), SET_BITRATE, bitrate as c_int) };
        if application == APPLICATION_VOIP {
            // Forward error correction lets a receiver rebuild a lost packet
            // from the next one; it costs bits only when loss is expected.
            // SAFETY: requests that take one int, as libopus's macros pass it.
            unsafe {
                opus_encoder_ctl(encoder.raw.as_ptr(), SET_INBAND_FEC, 1 as c_int);
                opus_encoder_ctl(encoder.raw.as_ptr(), SET_PACKET_LOSS_PERC, 5 as c_int);
            }
        }
        Ok(encoder)
    }

    /// Keeps both channels apart at any bitrate, or lets Opus fold them
    /// into one when it judges them alike enough.
    pub fn force_stereo(&mut self, on: bool) {
        let channels = if on { 2 } else { AUTO };
        // SAFETY: a request that takes one int, as libopus's macros pass it.
        unsafe { opus_encoder_ctl(self.raw.as_ptr(), SET_FORCE_CHANNELS, channels) };
    }

    /// Encodes both channels as one, for a sound that's the same in both,
    /// until [`Self::force_stereo`].
    pub fn fold(&mut self) {
        // SAFETY: a request that takes one int, as libopus's macros pass it.
        unsafe { opus_encoder_ctl(self.raw.as_ptr(), SET_FORCE_CHANNELS, 1 as c_int) };
    }

    /// Tunes the encoder for the highest quality, or back to how a call
    /// normally sends: fullband, music signal, no error correction, the
    /// slowest and best analysis. With a `loss`, the percent of packets
    /// that don't arrive, it sends for speech with forward error correction,
    /// from which a listener rebuilds a lost packet out of the next.
    pub fn tune(&mut self, studio: bool, bitrate: i32, loss: u8) {
        let (complexity, bandwidth, signal) = if studio {
            (10, BANDWIDTH_FULLBAND, SIGNAL_MUSIC)
        } else if loss > 0 {
            // Only Opus's speech mode carries the correction.
            (9, AUTO, SIGNAL_VOICE)
        } else {
            (9, AUTO, AUTO)
        };
        // SAFETY: requests that take one int, as libopus's macros pass it.
        unsafe {
            let raw = self.raw.as_ptr();
            opus_encoder_ctl(raw, SET_BITRATE, bitrate as c_int);
            opus_encoder_ctl(raw, SET_COMPLEXITY, complexity as c_int);
            opus_encoder_ctl(raw, SET_BANDWIDTH, bandwidth);
            opus_encoder_ctl(raw, SET_SIGNAL, signal);
            opus_encoder_ctl(raw, SET_INBAND_FEC, c_int::from(loss > 0));
            opus_encoder_ctl(raw, SET_PACKET_LOSS_PERC, c_int::from(loss));
        }
    }

    /// Encodes one frame of interleaved samples into `out`, returning the
    /// packet's length.
    pub fn encode_float(&mut self, pcm: &[f32], out: &mut [u8]) -> Result<usize> {
        let frame = pcm.len() / self.channels;
        // SAFETY: `pcm` holds `frame` samples per channel and `out` its length.
        let length = unsafe {
            opus_encode_float(
                self.raw.as_ptr(),
                pcm.as_ptr(),
                frame as c_int,
                out.as_mut_ptr(),
                out.len().min(i32::MAX as usize) as i32,
            )
        };
        if length < 0 {
            bail!("Opus couldn't encode a frame ({length})");
        }
        Ok(length as usize)
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: made by opus_encoder_create, destroyed once.
        unsafe { opus_encoder_destroy(self.raw.as_ptr()) };
    }
}

/// An Opus decoder at 48 kHz.
pub struct Decoder {
    raw: NonNull<RawDecoder>,
    channels: usize,
}

// SAFETY: as for the encoder.
unsafe impl Send for Decoder {}

impl Decoder {
    pub fn new(channels: u16) -> Result<Self> {
        let mut error = 0;
        // SAFETY: valid arguments; `error` is written before returning.
        let raw = unsafe { opus_decoder_create(RATE, c_int::from(channels), &mut error) };
        let Some(raw) = NonNull::new(raw).filter(|_| error == 0) else {
            bail!("could not start the Opus decoder ({error})");
        };
        Ok(Self {
            raw,
            channels: usize::from(channels),
        })
    }

    /// The memory libopus takes for it.
    pub fn bytes(&self) -> usize {
        // SAFETY: it only works a size out, of the channels it was made with.
        let bytes = unsafe { opus_decoder_get_size(self.channels as c_int) };
        usize::try_from(bytes).unwrap_or(0)
    }

    /// Decodes a packet into interleaved samples, returning the samples per
    /// channel. `fec` reads the forward error correction a packet carries
    /// for the one before it.
    pub fn decode(&mut self, packet: &[u8], pcm: &mut [i16], fec: bool) -> Result<usize> {
        self.run(Some(packet), pcm, fec)
    }

    /// Conceals a lost packet, filling all of `pcm`: a frame's worth of
    /// sound that carries on from the last.
    pub fn conceal(&mut self, pcm: &mut [i16]) -> Result<usize> {
        self.run(None, pcm, false)
    }

    fn run(&mut self, packet: Option<&[u8]>, pcm: &mut [i16], fec: bool) -> Result<usize> {
        let (data, length) = packet.map_or((std::ptr::null(), 0), |packet| {
            (packet.as_ptr(), packet.len() as i32)
        });
        // SAFETY: `pcm` holds this many samples per channel; a null packet
        // asks for concealment.
        let samples = unsafe {
            opus_decode(
                self.raw.as_ptr(),
                data,
                length,
                pcm.as_mut_ptr(),
                (pcm.len() / self.channels) as c_int,
                c_int::from(fec),
            )
        };
        if samples < 0 {
            bail!("Opus couldn't decode a packet ({samples})");
        }
        Ok(samples as usize)
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        // SAFETY: made by opus_decoder_create, destroyed once.
        unsafe { opus_decoder_destroy(self.raw.as_ptr()) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Folded, a packet says it's mono and still fills both of a stereo
    /// decoder's channels; no longer folded, the next one is stereo.
    #[test]
    fn a_folded_encoder_sends_one_channel_until_told_otherwise() {
        let mut encoder = Encoder::new(2, Application::Audio, 128_000).unwrap();
        let mut decoder = Decoder::new(2).unwrap();
        let mut packet = [0u8; 1500];
        let mut pcm = [0i16; 960 * 2];
        let tone: Vec<f32> = (0..960)
            .flat_map(|at| {
                let sample = (at as f32 * 450.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.5;
                [sample, sample]
            })
            .collect();
        encoder.fold();
        for _ in 0..5 {
            let length = encoder.encode_float(&tone, &mut packet).unwrap();
            assert_eq!(packet[0] & 0x04, 0, "mono");
            decoder.decode(&packet[..length], &mut pcm, false).unwrap();
        }
        assert!(pcm.iter().any(|sample| sample.unsigned_abs() > 8_000));
        assert!(pcm.chunks_exact(2).all(|pair| pair[0] == pair[1]));
        encoder.force_stereo(true);
        encoder.encode_float(&tone, &mut packet).unwrap();
        assert_eq!(packet[0] & 0x04, 0x04, "stereo");
    }

    #[test]
    fn a_lossy_calls_encoder_sends_speech_mode_and_goes_back() {
        let mut encoder = Encoder::new(2, Application::Audio, 128_000).unwrap();
        let pcm: Vec<f32> = (0..960)
            .flat_map(|at| [(at as f32 * 0.05).sin() * 0.3; 2])
            .collect();
        let mut packet = [0; 1500];
        // Whether the last of a second of packets is in the mode that can
        // carry the correction: the first byte's top five bits under 16.
        let mut speech = |encoder: &mut Encoder| {
            for _ in 0..50 {
                encoder.encode_float(&pcm, &mut packet).unwrap();
            }
            packet[0] >> 3 < 16
        };
        encoder.tune(false, 128_000, 0);
        assert!(!speech(&mut encoder));
        encoder.tune(false, 64_000, 10);
        assert!(speech(&mut encoder));
        encoder.tune(false, 128_000, 0);
        assert!(!speech(&mut encoder));
    }

    #[test]
    fn a_tone_survives_encoding_and_loss() {
        let mut encoder = Encoder::new(1, Application::Voice, 64_000).unwrap();
        let mut decoder = Decoder::new(2).unwrap();
        let mut packet = [0u8; 1500];
        let mut pcm = [0i16; 960 * 2];
        let mut loudest = 0;
        for frame in 0..10 {
            let tone: Vec<f32> = (0..960)
                .map(|at| {
                    ((frame * 960 + at) as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin()
                        * 0.5
                })
                .collect();
            let length = encoder.encode_float(&tone, &mut packet).unwrap();
            assert!(length > 3, "a real packet");
            assert_eq!(
                decoder.decode(&packet[..length], &mut pcm, false).unwrap(),
                960
            );
            loudest = loudest.max(
                pcm.iter()
                    .map(|sample| sample.unsigned_abs())
                    .max()
                    .unwrap(),
            );
        }
        assert!(loudest > 8_000, "the tone came through: {loudest}");
        assert_eq!(
            decoder.conceal(&mut pcm).unwrap(),
            960,
            "a lost frame fills in"
        );
    }
}
