//! Recording from the microphone, for a voice message or dictation: on a
//! thread of its own, the microphone chosen for calls, 48 kHz mono, until
//! stopped. A voice message's recording is encoded to Opus as it comes and
//! kept as an Ogg Opus file, as Discord's apps send one, with the loudness
//! of each 20 ms for its waveform; dictation keeps the sound itself, at the
//! 16 kHz Whisper reads, instead.

use std::{
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    },
    time::Duration,
};

use anyhow::{Context, Result};

use crate::audio_io::Input;

const RATE: u32 = 48_000;
/// 20 ms at 48 kHz, an Opus frame.
const FRAME: usize = 960;
/// What Opus's encoder holds back at 48 kHz, which a player skips.
const PRE_SKIP: u16 = 312;
/// How fast a voice message's Opus goes, in bits a second.
const BITRATE: i32 = 48_000;
/// A recording stops by itself after this long.
pub const MAX_MS: u64 = 20 * 60 * 1000;
/// The most points a voice message's waveform has, as Discord's apps send.
const WAVEFORM_POINTS: usize = 256;

/// What a recording keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keep {
    /// An Ogg Opus voice message, with its waveform.
    VoiceMessage,
    /// The sound at 16 kHz, for dictation.
    Speech,
}

/// A recording going on, until [`Recording::stop`] or a drop, which throws
/// it away.
pub struct Recording {
    shared: Arc<Shared>,
}

#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    /// How long it has recorded, in ms.
    elapsed: AtomicU64,
    /// The last 20 ms's peak, from 0 to 1, as f32 bits.
    level: AtomicU32,
    failed: AtomicBool,
    /// The microphone stopped with something recorded, which is kept.
    cut: AtomicBool,
    /// What it recorded so far, until [`Recording::stop`] takes it; none
    /// when it never started.
    take: Mutex<Option<Take>>,
}

impl Shared {
    fn take(&self) -> MutexGuard<'_, Option<Take>> {
        self.take.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What a recording has so far. It's kept where stopping can take it at
/// once: waiting for the thread instead held the window up while the
/// microphone was still opening, or had stalled.
struct Take {
    keep: Keep,
    ogg: OggOpus,
    /// Each 20 ms's peak, for the waveform.
    levels: Vec<f32>,
    speech: Vec<f32>,
    /// The 20 ms frames recorded.
    frames: u64,
    /// Why it couldn't record.
    error: Option<anyhow::Error>,
}

impl Take {
    fn new(keep: Keep) -> Self {
        Self {
            keep,
            ogg: OggOpus::new(rand::random()),
            levels: Vec::new(),
            speech: Vec::new(),
            frames: 0,
            error: None,
        }
    }

    fn finish(self) -> Result<Recorded> {
        if let Some(error) = self.error {
            return Err(error);
        }
        Ok(Recorded {
            duration_ms: self.frames * 20,
            ogg: match self.keep {
                Keep::VoiceMessage => self.ogg.finish(),
                Keep::Speech => Vec::new(),
            },
            waveform: waveform(&self.levels),
            speech: self.speech,
        })
    }
}

/// A recording stopped.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Recorded {
    pub duration_ms: u64,
    /// The Ogg Opus file, for a voice message.
    pub ogg: Vec<u8>,
    /// Its loudness along its length, up to 256 points from 0 to 255.
    pub waveform: Vec<u8>,
    /// The sound, mono at 16 kHz from -1 to 1, for dictation.
    pub speech: Vec<f32>,
}

impl Recording {
    /// Starts recording from `microphone`, none for the default, keeping
    /// what `keep` says.
    pub fn start(microphone: Option<&str>, keep: Keep) -> Self {
        let shared = Arc::new(Shared::default());
        // Hardening's Allow microphone: refused, nothing records.
        if crate::hardening::refusal(crate::hardening::Device::Microphone).is_some() {
            shared.failed.store(true, Ordering::Relaxed);
            return Self { shared };
        }
        *shared.take() = Some(Take::new(keep));
        let microphone = microphone.map(str::to_owned);
        let worker = shared.clone();
        let thread = std::thread::Builder::new()
            .name("backcord-recording".into())
            .spawn(move || {
                if let Err(error) = record(microphone.as_deref(), keep, &worker) {
                    tracing::warn!(error = format!("{error:#}"), "could not record");
                    if let Some(take) = worker.take().as_mut() {
                        take.error = Some(error);
                    }
                    worker.failed.store(true, Ordering::Relaxed);
                }
            });
        if thread.is_err() {
            *shared.take() = None;
            shared.failed.store(true, Ordering::Relaxed);
        }
        Self { shared }
    }

    /// How long it has recorded, in ms.
    pub fn elapsed_ms(&self) -> u64 {
        self.shared.elapsed.load(Ordering::Relaxed)
    }

    /// How loud the last 20 ms were, their peak from 0 to 1.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.shared.level.load(Ordering::Relaxed))
    }

    /// The microphone wouldn't open or stopped.
    pub fn failed(&self) -> bool {
        self.shared.failed.load(Ordering::Relaxed)
    }

    /// It stopped by itself, at [`MAX_MS`] or as the microphone went, with
    /// what it recorded to take.
    pub fn full(&self) -> bool {
        self.elapsed_ms() >= MAX_MS || self.shared.cut.load(Ordering::Relaxed)
    }

    /// Stops it and gives what it recorded, at once: its thread lets go of
    /// the microphone by itself, after its last read.
    pub fn stop(self) -> Result<Recorded> {
        self.shared.stop.store(true, Ordering::Relaxed);
        let take = self.shared.take().take();
        take.context("the recording didn't start")?.finish()
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        // Thrown away: its thread ends after its last read.
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

/// The taps of [`Third`]'s low-pass.
const TAPS: usize = 47;

/// 48 kHz to 16 kHz, for dictation: one sample in three, after a low-pass
/// at 7 kHz. What's over 8 kHz, as an "s" is, would come out as a lower
/// sound that was never said.
struct Third {
    taps: [f32; TAPS],
    /// The last samples of the frame before, then this one's.
    samples: Vec<f32>,
}

impl Default for Third {
    fn default() -> Self {
        // A windowed sinc, with a Hamming window, of unit gain at 0 Hz.
        let middle = (TAPS / 2) as f32;
        let mut taps: [f32; TAPS] = std::array::from_fn(|at| {
            let from = at as f32 - middle;
            let turn = std::f32::consts::TAU * 7_000.0 / 48_000.0 * from;
            let sinc = if from == 0.0 { 1.0 } else { turn.sin() / turn };
            let window = std::f32::consts::PI * from / middle;
            sinc * (0.54 + 0.46 * window.cos())
        });
        let sum: f32 = taps.iter().sum();
        for tap in &mut taps {
            *tap /= sum;
        }
        Self {
            taps,
            samples: vec![0.0; TAPS - 1],
        }
    }
}

impl Third {
    /// Adds a frame, of a multiple of three samples, to `out`.
    fn run(&mut self, frame: &[f32], out: &mut Vec<f32>) {
        self.samples.extend_from_slice(frame);
        out.extend(self.samples.windows(TAPS).step_by(3).map(|window| {
            let both = window.iter().zip(&self.taps);
            both.map(|(sample, tap)| sample * tap).sum::<f32>()
        }));
        self.samples.drain(..frame.len());
    }
}

/// Records into `shared`'s take until it's stopped or full.
fn record(microphone: Option<&str>, keep: Keep, shared: &Shared) -> Result<()> {
    let mut input = Input::<f32>::open(microphone, "Recording", RATE, 1, Duration::from_millis(20))
        .or_else(|_| Input::<f32>::open(None, "Recording", RATE, 1, Duration::from_millis(20)))
        .context("could not open the microphone")?;
    let mut encoder = match keep {
        Keep::VoiceMessage => Some(backcord_discord::opus::Encoder::new(
            1,
            backcord_discord::opus::Application::Voice,
            BITRATE,
        )?),
        Keep::Speech => None,
    };
    let mut frame = vec![0f32; FRAME];
    let mut packet = vec![0u8; 4000];
    let mut third = Third::default();
    let mut frames = 0u64;
    while !shared.stop.load(Ordering::Relaxed) && frames * 20 < MAX_MS {
        if let Err(error) = input.read(&mut frame) {
            if frames == 0 {
                return Err(error);
            }
            // What came before the microphone went is kept.
            tracing::warn!(error = format!("{error:#}"), "the microphone stopped");
            shared.cut.store(true, Ordering::Relaxed);
            break;
        }
        frames += 1;
        let peak = frame
            .iter()
            .fold(0f32, |most, sample| most.max(sample.abs()))
            .min(1.0);
        let encoded = match &mut encoder {
            Some(encoder) => Some(encoder.encode_float(&frame, &mut packet)?),
            None => None,
        };
        let mut take = shared.take();
        // Stopped meanwhile, with what came before.
        let Some(take) = take.as_mut() else {
            break;
        };
        take.frames = frames;
        match encoded {
            Some(length) => {
                take.ogg.push(&packet[..length]);
                take.levels.push(peak);
            }
            None => third.run(&frame, &mut take.speech),
        }
        shared.level.store(peak.to_bits(), Ordering::Relaxed);
        shared.elapsed.store(frames * 20, Ordering::Relaxed);
    }
    Ok(())
}

/// Sound made here, mono at 48 kHz from -1 to 1, as an Ogg Opus file: a
/// whole number of 20 ms frames, the last filled out with silence.
pub fn from_samples(mono: &[f32]) -> Result<Recorded> {
    let mut encoder = backcord_discord::opus::Encoder::new(
        1,
        backcord_discord::opus::Application::Audio,
        BITRATE,
    )?;
    let mut take = Take::new(Keep::VoiceMessage);
    let mut packet = vec![0u8; 4000];
    let mut frame = [0f32; FRAME];
    for samples in mono.chunks(FRAME) {
        frame.fill(0.0);
        frame[..samples.len()].copy_from_slice(samples);
        let length = encoder.encode_float(&frame, &mut packet)?;
        take.ogg.push(&packet[..length]);
        take.levels.push(
            frame
                .iter()
                .fold(0f32, |most, sample| most.max(sample.abs()))
                .min(1.0),
        );
        take.frames += 1;
    }
    take.finish()
}

/// A sound file of any format BACKCORD plays made a voice message, as a
/// recording is: mono at 48 kHz in Ogg Opus, with its waveform. Longer than
/// [`MAX_MS`], it's refused. It's read as it's decoded, never whole.
pub fn from_file<'a>(source: impl crate::video::Source + 'a) -> Result<Recorded> {
    let mut file =
        crate::video::Video::open_sound(source).context("not a sound BACKCORD can play")?;
    let (rate, channels) = file.sound.context("the file has no sound")?;
    let mut resampler = crate::video_player::Resampler::new(rate, channels);
    let mut encoder = backcord_discord::opus::Encoder::new(
        1,
        backcord_discord::opus::Application::Voice,
        BITRATE,
    )?;
    let mut ogg = OggOpus::new(rand::random());
    let mut levels = Vec::new();
    let mut mono: Vec<f32> = Vec::new();
    let mut packet = vec![0u8; 4000];
    let mut frames = 0u64;
    let mut finished = false;
    while !finished {
        if file.decode_sound()?.is_some() {
            let sound = file.sound();
            resampler.follow(sound.rate, sound.channels);
            let stereo = resampler.run(sound.samples);
            mono.extend(stereo.chunks_exact(2).map(|both| (both[0] + both[1]) / 2.0));
        } else {
            finished = true;
            // The last frame filled out with silence.
            mono.resize(mono.len().next_multiple_of(FRAME), 0.0);
        }
        while mono.len() >= FRAME {
            let frame: Vec<f32> = mono.drain(..FRAME).collect();
            let length = encoder.encode_float(&frame, &mut packet)?;
            ogg.push(&packet[..length]);
            levels.push(
                frame
                    .iter()
                    .fold(0f32, |most, sample| most.max(sample.abs()))
                    .min(1.0),
            );
            frames += 1;
            anyhow::ensure!(frames * 20 <= MAX_MS, "longer than a voice message may be");
        }
    }
    Ok(Recorded {
        duration_ms: frames * 20,
        ogg: ogg.finish(),
        waveform: waveform(&levels),
        speech: Vec::new(),
    })
}

/// A waveform of up to [`WAVEFORM_POINTS`] from each 20 ms's peak: each
/// point the loudest of its stretch, the loudest of all at 255.
pub fn waveform(levels: &[f32]) -> Vec<u8> {
    if levels.is_empty() {
        return Vec::new();
    }
    let points = levels.len().min(WAVEFORM_POINTS);
    let stretch = levels.len() as f64 / points as f64;
    let peaks: Vec<f32> = (0..points)
        .map(|point| {
            let from = (point as f64 * stretch) as usize;
            let to = (((point + 1) as f64 * stretch) as usize).clamp(from + 1, levels.len());
            levels[from..to]
                .iter()
                .fold(0f32, |most, level| most.max(*level))
        })
        .collect();
    let loudest = peaks.iter().fold(0f32, |most, peak| most.max(*peak));
    if loudest <= 0.0 {
        return vec![0; points];
    }
    peaks
        .iter()
        .map(|peak| (peak / loudest * 255.0).round() as u8)
        .collect()
}

/// An Ogg Opus file being written: its headers, then pages of up to a
/// second of packets, as RFC 7845 lays them out.
struct OggOpus {
    serial: u32,
    pages: Vec<u8>,
    sequence: u32,
    /// The packets waiting for the next page, and each one's length.
    waiting: Vec<u8>,
    lengths: Vec<usize>,
    /// Samples written, past the pre-skip.
    samples: u64,
}

impl OggOpus {
    /// Packets to a page: a second of 20 ms frames.
    const PACKETS: usize = 50;

    fn new(serial: u32) -> Self {
        let mut ogg = Self {
            serial,
            pages: Vec::new(),
            sequence: 0,
            waiting: Vec::new(),
            lengths: Vec::new(),
            samples: 0,
        };
        let mut head = b"OpusHead".to_vec();
        head.push(1);
        head.push(1);
        head.extend_from_slice(&PRE_SKIP.to_le_bytes());
        head.extend_from_slice(&RATE.to_le_bytes());
        head.extend_from_slice(&0i16.to_le_bytes());
        head.push(0);
        ogg.page(&head, &[head.len()], 0, 0x02);
        let vendor = b"BACKCORD";
        let mut tags = b"OpusTags".to_vec();
        tags.extend_from_slice(&(vendor.len() as u32).to_le_bytes());
        tags.extend_from_slice(vendor);
        tags.extend_from_slice(&0u32.to_le_bytes());
        ogg.page(&tags, &[tags.len()], 0, 0);
        ogg
    }

    fn push(&mut self, packet: &[u8]) {
        self.waiting.extend_from_slice(packet);
        self.lengths.push(packet.len());
        self.samples += FRAME as u64;
        if self.lengths.len() == Self::PACKETS {
            self.flush(0);
        }
    }

    fn finish(mut self) -> Vec<u8> {
        self.flush(0x04);
        self.pages
    }

    fn flush(&mut self, flags: u8) {
        if self.lengths.is_empty() && flags & 0x04 == 0 {
            return;
        }
        let (data, lengths) = (
            std::mem::take(&mut self.waiting),
            std::mem::take(&mut self.lengths),
        );
        let granule = self.samples + u64::from(PRE_SKIP);
        self.page(&data, &lengths, granule, flags);
    }

    /// Writes one page of `data`, its packets `lengths` long.
    fn page(&mut self, data: &[u8], lengths: &[usize], granule: u64, flags: u8) {
        let mut lacing = Vec::new();
        for length in lengths {
            lacing.extend(std::iter::repeat_n(255u8, length / 255));
            lacing.push((length % 255) as u8);
        }
        let start = self.pages.len();
        self.pages.extend_from_slice(b"OggS");
        self.pages.push(0);
        self.pages.push(flags);
        self.pages.extend_from_slice(&granule.to_le_bytes());
        self.pages.extend_from_slice(&self.serial.to_le_bytes());
        self.pages.extend_from_slice(&self.sequence.to_le_bytes());
        self.pages.extend_from_slice(&[0; 4]);
        self.pages.push(lacing.len() as u8);
        self.pages.extend_from_slice(&lacing);
        self.pages.extend_from_slice(data);
        let crc = crc(&self.pages[start..]);
        self.pages[start + 22..start + 26].copy_from_slice(&crc.to_le_bytes());
        self.sequence += 1;
    }
}

/// Ogg's CRC-32: polynomial 0x04C11DB7, not reflected, from 0.
fn crc(data: &[u8]) -> u32 {
    let mut crc = 0u32;
    for byte in data {
        crc ^= u32::from(*byte) << 24;
        for _ in 0..8 {
            crc = if crc & 0x8000_0000 != 0 {
                (crc << 1) ^ 0x04C1_1DB7
            } else {
                crc << 1
            };
        }
    }
    crc
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A WAV file of `seconds` of a tone, 16-bit stereo at 44.1 kHz.
    fn wav(seconds: u32) -> Vec<u8> {
        let rate = 44_100u32;
        let samples: Vec<i16> = (0..rate * seconds)
            .flat_map(|at| {
                let value = ((at as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin()
                    * 12_000.0) as i16;
                [value, value]
            })
            .collect();
        let data = samples.len() as u32 * 2;
        let mut file = Vec::new();
        file.extend_from_slice(b"RIFF");
        file.extend_from_slice(&(36 + data).to_le_bytes());
        file.extend_from_slice(b"WAVEfmt ");
        file.extend_from_slice(&16u32.to_le_bytes());
        file.extend_from_slice(&1u16.to_le_bytes());
        file.extend_from_slice(&2u16.to_le_bytes());
        file.extend_from_slice(&rate.to_le_bytes());
        file.extend_from_slice(&(rate * 4).to_le_bytes());
        file.extend_from_slice(&4u16.to_le_bytes());
        file.extend_from_slice(&16u16.to_le_bytes());
        file.extend_from_slice(b"data");
        file.extend_from_slice(&data.to_le_bytes());
        for sample in samples {
            file.extend_from_slice(&sample.to_le_bytes());
        }
        file
    }

    /// A 12 kHz hiss came out of dictation's recording as a loud 4 kHz tone.
    #[test]
    fn dictation_hears_no_sound_that_wasnt_there() {
        let heard = |hertz: f32| {
            let tone: Vec<f32> = (0..FRAME * 5)
                .map(|at| (at as f32 * hertz * std::f32::consts::TAU / 48_000.0).sin())
                .collect();
            let (mut third, mut out) = (Third::default(), Vec::new());
            for frame in tone.chunks_exact(FRAME) {
                third.run(frame, &mut out);
            }
            assert_eq!(out.len(), FRAME * 5 / 3);
            // Past the start, where the low-pass fills.
            let kept = &out[FRAME / 3..];
            (kept.iter().map(|one| one * one).sum::<f32>() / kept.len() as f32).sqrt()
        };
        let whole = std::f32::consts::FRAC_1_SQRT_2;
        assert!((heard(1_000.0) - whole).abs() < 0.02, "speech stays");
        assert!(heard(12_000.0) < 0.01);
    }

    #[test]
    fn a_sound_file_becomes_a_voice_message() {
        let made = from_file(std::io::Cursor::new(wav(2))).expect("a voice message");
        assert!(
            (1960..=2060).contains(&made.duration_ms),
            "{}",
            made.duration_ms
        );
        assert!(made.ogg.starts_with(b"OggS"));
        assert_eq!(made.waveform.len(), 100);
        assert!(made.waveform.iter().any(|&point| point > 200));
        // What it made plays as a voice message.
        let back =
            crate::video::Video::open_sound(std::io::Cursor::new(made.ogg)).expect("Ogg Opus");
        assert!(back.sound.is_some());
        assert!(from_file(std::io::Cursor::new(b"not a sound")).is_err());
        // From the disk, as the window gives one, the same.
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join("tone.wav");
        std::fs::write(&path, wav(2)).expect("written");
        let opened = std::fs::File::open(&path).expect("opens");
        let read = from_file(std::io::BufReader::new(opened)).expect("a voice message");
        assert_eq!(read.duration_ms, made.duration_ms);
    }

    #[test]
    fn stopping_takes_what_was_recorded_without_its_thread() {
        // No thread behind it, as one stuck on its microphone.
        let recording = |take| Recording {
            shared: Arc::new(Shared {
                take: Mutex::new(take),
                ..Shared::default()
            }),
        };
        let mut take = Take::new(Keep::Speech);
        take.frames = 3;
        take.speech = vec![0.5; 960];
        let shared = recording(Some(take));
        let worker = shared.shared.clone();
        let recorded = shared.stop().expect("what was recorded");
        assert_eq!(recorded.duration_ms, 60);
        assert_eq!(recorded.speech.len(), 960);
        assert!(recorded.ogg.is_empty());
        // Its thread, back at last, finds it stopped and nothing to add to.
        assert!(worker.stop.load(Ordering::Relaxed));
        assert!(worker.take().is_none());

        let recorded = recording(Some(Take::new(Keep::VoiceMessage)))
            .stop()
            .expect("an empty recording");
        assert_eq!(recorded.duration_ms, 0);
        assert!(recorded.ogg.starts_with(b"OggS"));

        let mut failed = Take::new(Keep::VoiceMessage);
        failed.error = Some(anyhow::anyhow!("no microphone"));
        assert!(recording(Some(failed)).stop().is_err());
        assert!(recording(None).stop().is_err());
    }

    #[test]
    fn an_ogg_opus_file_plays_for_as_long_as_was_encoded() {
        let mut encoder = backcord_discord::opus::Encoder::new(
            1,
            backcord_discord::opus::Application::Voice,
            BITRATE,
        )
        .unwrap();
        let mut ogg = OggOpus::new(7);
        let mut packet = vec![0u8; 4000];
        // Three seconds of a tone, more than a page.
        for frame in 0..150 {
            let pcm: Vec<f32> = (0..FRAME)
                .map(|at| (((frame * FRAME + at) as f32) * 0.05).sin() * 0.5)
                .collect();
            let length = encoder.encode_float(&pcm, &mut packet).unwrap();
            ogg.push(&packet[..length]);
        }
        let file = ogg.finish();
        let video = crate::video::Video::open_sound(std::io::Cursor::new(file)).expect("opens");
        assert_eq!(video.sound.map(|(rate, _)| rate), Some(48_000));
        let duration = video.duration_ms.expect("a duration");
        assert!((2_950..=3_050).contains(&duration), "{duration}");
    }

    #[test]
    fn the_crc_is_oggs() {
        // libogg's check value: CRC-32 with Ogg's polynomial, from 0, with
        // no reflection and no final xor.
        assert_eq!(crc(b"123456789"), 0x89A1_897F);
        assert_eq!(crc(b""), 0);
    }

    #[test]
    fn a_waveform_has_up_to_256_points_and_its_loudest_at_255() {
        assert!(waveform(&[]).is_empty());
        assert_eq!(waveform(&[0.0, 0.5, 0.25]), [0, 255, 128]);
        let long: Vec<f32> = (0..3000).map(|at| (at % 100) as f32 / 100.0).collect();
        let points = waveform(&long);
        assert_eq!(points.len(), 256);
        assert_eq!(points.iter().max(), Some(&255));
        assert_eq!(waveform(&[0.0; 10]), [0; 10], "silence");
    }
}
