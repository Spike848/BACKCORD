//! Parla con Loquendo: what's typed in its panel, said by Loquendo's
//! Roberto at the voice's own speed (not Voice Narrator's quicker one),
//! into the call through the microphone as SoundPad's sounds go, even
//! while the voice gate is closed, and heard here too, as SoundPad's are.
//! One sentence after another: those typed while one is said wait their
//! turn, and Stop ends it and drops them. Nothing is kept on disk but the
//! moment the voice's file is written and read.

use std::{
    collections::VecDeque,
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};

use crate::audio_io::RATE;

/// How loud the speech plays here beside the call, as SoundPad's sounds.
pub const MONITOR: f32 = 0.5;
/// The longest a sentence is said for.
const LONGEST_SECONDS: usize = 120;

/// A sentence to say, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    /// Into the call through the microphone, besides here.
    pub into_call: bool,
    /// The speakers to hear it on; the default ones for none.
    pub speaker: Option<String>,
}

/// Whether Loquendo's voice can speak here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Voice {
    Ready,
    /// Not installed in Windows.
    Missing,
    /// Loquendo speaks on Windows only.
    Elsewhere,
}

/// Whether Loquendo's Roberto is there to speak.
pub fn voice() -> Voice {
    if !cfg!(windows) {
        Voice::Elsewhere
    } else if crate::narrator::roberto_installed() {
        Voice::Ready
    } else {
        Voice::Missing
    }
}

/// The sentences waiting their turn, and how many stops there were, which
/// ends one being said when it changes.
#[derive(Debug, Default)]
pub struct Queue {
    waiting: VecDeque<Line>,
    stops: u64,
    /// The last one taken goes into the call.
    into_call: bool,
}

impl Queue {
    /// Puts `line` last; says how many wait now.
    pub fn push(&mut self, line: Line) -> usize {
        self.waiting.push_back(line);
        self.waiting.len()
    }

    /// The first waiting, and the stops as it starts.
    pub fn take_next(&mut self) -> Option<(Line, u64)> {
        let line = self.waiting.pop_front()?;
        self.into_call = line.into_call;
        Some((line, self.stops))
    }

    /// Drops what waits and ends what's being said.
    pub fn stop(&mut self) {
        self.waiting.clear();
        self.stops += 1;
    }

    /// As [`Self::stop`], for what goes into the call alone: what's only
    /// heard here goes on.
    pub fn stop_call(&mut self) {
        self.waiting.retain(|line| !line.into_call);
        if self.into_call {
            self.stops += 1;
        }
    }

    /// Whether Stop came since `stops`.
    pub fn stopped_since(&self, stops: u64) -> bool {
        self.stops != stops
    }

    pub fn len(&self) -> usize {
        self.waiting.len()
    }

    pub fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }
}

static QUEUE: Mutex<Queue> = Mutex::new(Queue {
    waiting: VecDeque::new(),
    stops: 0,
    into_call: false,
});
/// The thread that says them runs; it ends once none wait.
static RUNNING: AtomicBool = AtomicBool::new(false);
/// A sentence is being made or said.
static SAYING: AtomicBool = AtomicBool::new(false);

fn queue() -> MutexGuard<'static, Queue> {
    QUEUE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Says `line` once those before it are said; blank ones are left out.
pub fn say(line: Line) {
    if line.text.trim().is_empty() {
        return;
    }
    let mut waiting = queue();
    waiting.push(line);
    // Under the lock, as the thread ends under it once none wait.
    if RUNNING.swap(true, Ordering::AcqRel) {
        return;
    }
    drop(waiting);
    let started = std::thread::Builder::new()
        .name("backcord-loquendo".into())
        .spawn(run);
    if let Err(error) = started {
        RUNNING.store(false, Ordering::Release);
        tracing::warn!(%error, "could not start Parla con Loquendo");
    }
}

/// Ends what's being said and drops what waits.
pub fn stop() {
    queue().stop();
    backcord_discord::soundpad::stop_speaking();
}

/// Ends and drops what goes into the call, as it's muted, deafened or left;
/// what's only heard here goes on.
pub(crate) fn stop_call() {
    queue().stop_call();
    backcord_discord::soundpad::stop_speaking();
}

/// Whether a sentence is being made or said.
pub fn saying() -> bool {
    SAYING.load(Ordering::Acquire)
}

/// How many sentences wait their turn.
pub fn waiting() -> usize {
    queue().len()
}

fn run() {
    loop {
        let (line, stops) = {
            let mut waiting = queue();
            match waiting.take_next() {
                // Under the lock, so it's never neither waiting nor said.
                Some(next) => {
                    SAYING.store(true, Ordering::Release);
                    next
                }
                None => {
                    RUNNING.store(false, Ordering::Release);
                    return;
                }
            }
        };
        if let Err(error) = say_now(&line, stops) {
            tracing::warn!(error = format!("{error:#}"), "Loquendo couldn't speak");
        }
        SAYING.store(false, Ordering::Release);
    }
}

/// Makes `line` and plays it, into the call too when it goes there, until
/// it's over or stopped.
fn say_now(line: &Line, stops: u64) -> Result<()> {
    let samples = synthesize(&line.text)?;
    let length = Duration::from_secs_f64(samples.len() as f64 / (2.0 * f64::from(RATE)));
    let started = Instant::now();
    {
        // Under the lock: a stop comes before the call is handed any of it,
        // or after, and takes it all back.
        let queue = queue();
        if queue.stopped_since(stops) {
            return Ok(());
        }
        if line.into_call {
            backcord_discord::soundpad::speak(&samples, 1.0);
        }
    }
    let stopped = || queue().stopped_since(stops);
    if crate::sounds::silenced() || play_here(&samples, line.speaker.as_deref(), &stopped).is_err()
    {
        // Heard nowhere here: the turn lasts as long all the same.
        while started.elapsed() < length && !stopped() {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    // The call takes it a frame at a time: the next waits until it has,
    // or gives up once it's well past, as when the call ended meanwhile.
    if line.into_call {
        let latest = length + Duration::from_secs(1);
        while backcord_discord::soundpad::speaking() && !stopped() {
            if started.elapsed() > latest {
                backcord_discord::soundpad::stop_speaking();
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        // Stopped just as it was handed to the call: it's silenced here.
        if stopped() {
            backcord_discord::soundpad::stop_speaking();
        }
    }
    Ok(())
}

/// Plays interleaved stereo `samples` on `speaker` at [`MONITOR`] until
/// they end or `stopped`.
fn play_here(samples: &[i16], speaker: Option<&str>, stopped: &dyn Fn() -> bool) -> Result<()> {
    let mut output =
        crate::audio_io::Output::<i16>::open_or_default(speaker, "Loquendo", RATE, 2, None)
            .context("could not open the speakers")?;
    let mut chunk = [0i16; RATE as usize / 50 * 2];
    for part in samples.chunks(chunk.len()) {
        if stopped() {
            return Ok(());
        }
        for (sample, value) in chunk.iter_mut().zip(part) {
            *sample = (f32::from(*value) * MONITOR).round() as i16;
        }
        output
            .write(&chunk[..part.len()])
            .context("could not play")?;
    }
    output.drain().context("could not finish playing")?;
    Ok(())
}

/// `text` said by Roberto at its own speed, 48 kHz interleaved stereo:
/// Windows' speech writes it to a file through the 32-bit PowerShell,
/// which sees Loquendo's 32-bit voice, the text going in the environment,
/// never in the script. The voice is asked for its own format first, as
/// Windows' own conversion to 48 kHz stereo is a rough one and [`wave`]
/// does it better; only if that can't be read is Windows asked for 48 kHz.
#[cfg(windows)]
fn synthesize(text: &str) -> Result<Vec<i16>> {
    match speak_to_file(text, false).and_then(|data| wave(&data)) {
        Ok(samples) => Ok(samples),
        Err(error) => {
            tracing::debug!(
                error = format!("{error:#}"),
                "Loquendo's own format didn't do; asking for 48 kHz"
            );
            wave(&speak_to_file(text, true)?)
        }
    }
}

/// The WAV file Windows' speech makes of `text`, in the voice's own format
/// or, `converted`, at 48 kHz 16-bit stereo.
#[cfg(windows)]
fn speak_to_file(text: &str, converted: bool) -> Result<Vec<u8>> {
    use std::os::windows::process::CommandExt;
    /// CREATE_NO_WINDOW: no console flashes up.
    const NO_WINDOW: u32 = 0x0800_0000;
    let file = tempfile::Builder::new()
        .prefix("backcord-loquendo-")
        .suffix(".wav")
        .tempfile()
        .context("could not make the voice's file")?
        .into_temp_path();
    let output = if converted {
        "$format = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(48000, \
             [System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen, \
             [System.Speech.AudioFormat.AudioChannel]::Stereo); \
         $voice.SetOutputToWaveFile($env:BACKCORD_SAY_FILE, $format);"
    } else {
        "$voice.SetOutputToWaveFile($env:BACKCORD_SAY_FILE);"
    };
    let script = format!(
        "$ErrorActionPreference = 'Stop'; \
         Add-Type -AssemblyName System.Speech; \
         $voice = New-Object System.Speech.Synthesis.SpeechSynthesizer; \
         $voice.SelectVoice('Roberto'); \
         $voice.Rate = 0; \
         $voice.Volume = 100; \
         {output} \
         $voice.Speak($env:BACKCORD_SAY); \
         $voice.Dispose()"
    );
    let made = std::process::Command::new(crate::system_program::powershell_32())
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .env("BACKCORD_SAY", text)
        .env("BACKCORD_SAY_FILE", &*file)
        .creation_flags(NO_WINDOW)
        .output()
        .context("could not start Windows' speech")?;
    if !made.status.success() {
        bail!(
            "Windows' speech failed: {}",
            String::from_utf8_lossy(&made.stderr).trim()
        );
    }
    std::fs::read(&file).context("could not read the voice's file")
}

#[cfg(not(windows))]
fn synthesize(_text: &str) -> Result<Vec<i16>> {
    bail!("Loquendo speaks on Windows only")
}

/// The loudest the speech goes into the call, about -3 dBFS: room for the
/// microphone and SoundPad beside it, and for the widener's phase turns,
/// which raise a voice's peaks, before anything has to be limited.
const HEADROOM: f32 = 0.708;
/// How long the speech fades in and out, so it never starts or ends on a
/// click: 5 ms.
const FADE: usize = RATE as usize / 200;

/// The rates a voice's file may have.
const RATES: std::ops::RangeInclusive<u32> = 1_000..=768_000;

/// A WAV file's 8- or 16-bit PCM as 48 kHz interleaved stereo, up to two
/// minutes: resampled band-limited when the voice gave another rate, its
/// DC taken off, faded in and out, and no louder than [`HEADROOM`].
pub fn wave(data: &[u8]) -> Result<Vec<i16>> {
    if data.len() < 12 || &data[..4] != b"RIFF" || &data[8..12] != b"WAVE" {
        bail!("not a WAV file");
    }
    let mut at = 12;
    let mut format = None;
    let mut samples = None;
    while at + 8 <= data.len() {
        let id = &data[at..at + 4];
        let size =
            u32::from_le_bytes([data[at + 4], data[at + 5], data[at + 6], data[at + 7]]) as usize;
        let body = &data[at + 8..(at + 8).saturating_add(size).min(data.len())];
        match id {
            b"fmt " if body.len() >= 16 => {
                let kind = u16::from_le_bytes([body[0], body[1]]);
                let channels = u16::from_le_bytes([body[2], body[3]]);
                let rate = u32::from_le_bytes([body[4], body[5], body[6], body[7]]);
                let bits = u16::from_le_bytes([body[14], body[15]]);
                // PCM, or WAVE_FORMAT_EXTENSIBLE around it.
                if !matches!(kind, 1 | 0xFFFE)
                    || !matches!(bits, 8 | 16)
                    || channels == 0
                    || rate == 0
                {
                    bail!("the voice's file isn't 8- or 16-bit PCM");
                }
                // A file can say any rate, and at one a second a few
                // kilobytes would come to gigabytes.
                if !RATES.contains(&rate) {
                    bail!("the voice's file has no rate a sound has");
                }
                format = Some((channels as usize, rate, bits as usize / 8));
            }
            b"data" => samples = Some(body),
            _ => {}
        }
        // Chunks are padded to an even length.
        at = at
            .saturating_add(8)
            .saturating_add(size)
            .saturating_add(size & 1);
    }
    let ((channels, rate, bytes), body) =
        format.zip(samples).context("the WAV file has no sound")?;
    // No more than two minutes are kept, so no more are resampled.
    let most = LONGEST_SECONDS * rate as usize + 1;
    let sample = |frame: &[u8], channel: usize| -> f32 {
        if bytes == 1 {
            (f32::from(frame[channel]) - 128.0) / 128.0
        } else {
            f32::from(i16::from_le_bytes([
                frame[2 * channel],
                frame[2 * channel + 1],
            ])) / 32768.0
        }
    };
    let frames = body.chunks_exact(bytes * channels).take(most);
    let left: Vec<f32> = frames.clone().map(|frame| sample(frame, 0)).collect();
    if left.is_empty() {
        bail!("the voice said nothing");
    }
    let mut left = resample(&left, rate, RATE);
    // A voice is one channel: the other ear is its copy.
    let mut right = if channels == 1 {
        None
    } else {
        let right: Vec<f32> = frames.map(|frame| sample(frame, 1)).collect();
        Some(resample(&right, rate, RATE))
    };
    let longest = LONGEST_SECONDS * RATE as usize;
    left.truncate(longest);
    if let Some(right) = &mut right {
        right.truncate(left.len());
    }
    finish(&mut left);
    if let Some(right) = &mut right {
        finish(right);
    }
    // Both ears down by the same, so the louder fits.
    let peak = left
        .iter()
        .chain(right.iter().flatten())
        .fold(0f32, |peak, sample| peak.max(sample.abs()));
    let gain = if peak > HEADROOM {
        HEADROOM / peak
    } else {
        1.0
    };
    let to_i16 = |sample: f32| (sample * gain * 32768.0).round().clamp(-32768.0, 32767.0) as i16;
    let right = right.as_deref().unwrap_or(&left);
    Ok(left
        .iter()
        .zip(right)
        .flat_map(|(left, right)| [to_i16(*left), to_i16(*right)])
        .collect())
}

/// Takes the DC off one ear's speech and fades it in and out.
fn finish(samples: &mut [f32]) {
    let mean = samples.iter().map(|sample| f64::from(*sample)).sum::<f64>() / samples.len() as f64;
    for sample in samples.iter_mut() {
        *sample -= mean as f32;
    }
    let fade = FADE.min(samples.len() / 2);
    let length = samples.len();
    for at in 0..fade {
        let gain = (std::f32::consts::FRAC_PI_2 * at as f32 / fade as f32)
            .sin()
            .powi(2);
        samples[at] *= gain;
        samples[length - 1 - at] *= gain;
    }
}

/// Zero crossings of the resampling filter on either side, at the lower
/// of the two rates: 48 taps a sample, sharp enough to leave next to
/// nothing of the voice's mirror images above its own band.
const ZEROS: usize = 24;
/// Where the filter cuts, as a share of the lower rate's Nyquist frequency.
const CUTOFF: f64 = 0.95;
/// Kaiser's window's shape: about 90 dB down outside the band.
const BETA: f64 = 9.0;
/// Steps the filter is worked out at between two input samples; read
/// between them linearly.
const PHASES: usize = 256;

/// `input` at `from` Hz resampled to `to` Hz through a Kaiser-windowed
/// sinc, band-limited both ways: no mirror images going up, no aliases
/// going down, where linear steps leave both.
fn resample(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || input.is_empty() {
        return input.to_vec();
    }
    // Going down, the filter cuts below the new rate's Nyquist frequency.
    let scale = (f64::from(to) / f64::from(from)).min(1.0);
    let cutoff = CUTOFF * scale;
    let half = (ZEROS as f64 / scale).ceil() as usize;
    let window_scale = bessel_i0(BETA);
    let table: Vec<f32> = (0..half * PHASES + 2)
        .map(|at| {
            let distance = at as f64 / PHASES as f64;
            if distance >= half as f64 {
                return 0.0;
            }
            let ratio = distance / half as f64;
            let window = bessel_i0(BETA * (1.0 - ratio * ratio).sqrt()) / window_scale;
            let angle = std::f64::consts::PI * cutoff * distance;
            let sinc = if distance == 0.0 {
                1.0
            } else {
                angle.sin() / angle
            };
            (cutoff * sinc * window) as f32
        })
        .collect();
    let count = (input.len() as u64 * u64::from(to) / u64::from(from)).max(1) as usize;
    let step = f64::from(from) / f64::from(to);
    let last = input.len() as isize - 1;
    (0..count)
        .map(|index| {
            let place = index as f64 * step;
            let first = place.floor() as isize;
            let low = (first - half as isize + 1).max(0);
            let high = (first + half as isize).min(last);
            let mut sum = 0f32;
            for at in low..=high {
                let distance = (place - at as f64).abs() * PHASES as f64;
                let entry = distance as usize;
                let part = (distance - entry as f64) as f32;
                let weight = table[entry] + (table[entry + 1] - table[entry]) * part;
                sum += input[at as usize] * weight;
            }
            sum
        })
        .collect()
}

/// The modified Bessel function of the first kind, order zero, as Kaiser's
/// window wants it.
fn bessel_i0(x: f64) -> f64 {
    let half = x / 2.0;
    let (mut sum, mut term) = (1.0, 1.0);
    for k in 1..64 {
        term *= (half / k as f64).powi(2);
        sum += term;
        if term < sum * 1e-12 {
            break;
        }
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str) -> Line {
        Line {
            text: text.into(),
            into_call: true,
            speaker: None,
        }
    }

    #[test]
    fn sentences_wait_their_turn_and_stop_drops_them() {
        let mut queue = Queue::default();
        assert_eq!(queue.push(line("uno")), 1);
        assert_eq!(queue.push(line("due")), 2);
        let (first, stops) = queue.take_next().unwrap();
        assert_eq!(first.text, "uno");
        assert_eq!(queue.len(), 1);
        assert!(!queue.stopped_since(stops));
        queue.push(line("tre"));
        queue.stop();
        assert!(queue.stopped_since(stops), "what's being said ends");
        assert!(queue.is_empty() && queue.take_next().is_none());
        queue.push(line("quattro"));
        let (next, stops) = queue.take_next().unwrap();
        assert_eq!(next.text, "quattro");
        assert!(!queue.stopped_since(stops));
    }

    /// A few bytes at one sample a second came to gigabytes at 48 kHz.
    #[test]
    fn a_wav_of_an_impossible_rate_is_refused() {
        let wav = |rate: u32| {
            let mut wav = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
            wav.extend(rate.to_le_bytes());
            wav.extend([0, 0, 0, 0, 1, 0, 8, 0]);
            wav.extend(b"data\x40\0\0\0");
            wav.extend([200; 64]);
            wav
        };
        assert!(wave(&wav(24_000)).is_ok());
        for rate in [0, 1, 999, u32::MAX] {
            assert!(wave(&wav(rate)).is_err(), "{rate}");
        }
    }

    /// Held by the tests of the process's own queue.
    static QUEUED: Mutex<()> = Mutex::new(());

    /// One only heard here, as while muted.
    fn here(text: &str) -> Line {
        Line {
            into_call: false,
            ..line(text)
        }
    }

    /// Muting, deafening and a call's end drop the sentences that wait too:
    /// each went into the call, or the next one, at its turn. One only heard
    /// here stays.
    #[test]
    fn silencing_the_call_drops_the_sentences_waiting() {
        let _queued = QUEUED
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        queue().push(line("uno"));
        queue().push(here("due"));
        queue().push(line("tre"));
        backcord_discord::soundpad::speak(&[1; 4], 1.0);
        crate::discord_voice::silence_played();
        let left = queue().take_next().map(|(line, _)| line.text);
        assert_eq!(left.as_deref(), Some("due"));
        assert_eq!(waiting(), 0);
        assert!(!backcord_discord::soundpad::speaking());
    }

    #[test]
    fn silencing_the_call_ends_what_goes_into_it_alone() {
        let mut queue = Queue::default();
        queue.push(line("uno"));
        queue.push(here("due"));
        let (_, stops) = queue.take_next().unwrap();
        queue.stop_call();
        assert!(queue.stopped_since(stops), "it was going into the call");
        let (second, stops) = queue.take_next().unwrap();
        assert_eq!(second.text, "due");
        queue.push(line("tre"));
        queue.stop_call();
        assert!(!queue.stopped_since(stops), "it's only heard here");
        assert!(queue.is_empty());
    }

    /// A WAV file of `samples` at `rate` with `channels`.
    fn wav(samples: &[i16], rate: u32, channels: u16) -> Vec<u8> {
        let mut data = Vec::new();
        let body: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        data.extend(b"RIFF");
        data.extend((36 + body.len() as u32).to_le_bytes());
        data.extend(b"WAVEfmt ");
        data.extend(16u32.to_le_bytes());
        data.extend(1u16.to_le_bytes());
        data.extend(channels.to_le_bytes());
        data.extend(rate.to_le_bytes());
        data.extend((rate * u32::from(channels) * 2).to_le_bytes());
        data.extend((channels * 2).to_le_bytes());
        data.extend(16u16.to_le_bytes());
        // A chunk to pass over, of odd length.
        data.extend(b"LIST");
        data.extend(3u32.to_le_bytes());
        data.extend([1, 2, 3, 0]);
        data.extend(b"data");
        data.extend((body.len() as u32).to_le_bytes());
        data.extend(body);
        data
    }

    #[test]
    fn reads_the_voices_file_as_48_khz_stereo() {
        // As asked of Windows: 48 kHz stereo, as many frames.
        let stereo = wave(&wav(&[1000, -1000, 2000, -2000], 48_000, 2)).unwrap();
        assert_eq!(stereo.len(), 4);
        // A voice's own 16 kHz mono: three times as many frames, both ears.
        let tone: Vec<i16> = (0..1600)
            .map(|at| ((at as f32 * 0.3).sin() * 8000.0) as i16)
            .collect();
        let mono = wave(&wav(&tone, 16_000, 1)).unwrap();
        assert_eq!(mono.len(), 1600 * 3 * 2);
        assert!(mono.chunks(2).all(|frame| frame[0] == frame[1]));
        // Eight bits too.
        let mut eight = wav(&[], 16_000, 1);
        eight[34] = 8;
        eight.extend([128u8, 200, 60, 128]);
        let size = 4u32.to_le_bytes();
        let data = eight.len() - 8;
        eight[data..data + 4].copy_from_slice(&size);
        assert_eq!(wave(&eight).unwrap().len(), 4 * 3 * 2);
        assert!(wave(b"not a sound").is_err());
        assert!(wave(&wav(&[], 48_000, 2)).is_err());
    }

    /// A tone of `pitch` Hz, `seconds` long at `rate`, at `level` of the loudest.
    fn tone(pitch: f64, rate: u32, seconds: f64, level: f64) -> Vec<i16> {
        (0..(f64::from(rate) * seconds) as usize)
            .map(|at| {
                let phase = std::f64::consts::TAU * pitch * at as f64 / f64::from(rate);
                (phase.sin() * level * 32767.0).round() as i16
            })
            .collect()
    }

    /// The power of `pitch` in one ear of `samples` (48 kHz stereo), Hann
    /// windowed, by Goertzel's algorithm.
    fn power(samples: &[i16], pitch: f64) -> f64 {
        let ear: Vec<f64> = samples.chunks(2).map(|frame| f64::from(frame[0])).collect();
        let length = ear.len() as f64;
        let coefficient = 2.0 * (std::f64::consts::TAU * pitch / 48_000.0).cos();
        let (mut last, mut before) = (0.0, 0.0);
        for (at, sample) in ear.iter().enumerate() {
            let window = 0.5 - 0.5 * (std::f64::consts::TAU * at as f64 / length).cos();
            let next = sample * window + coefficient * last - before;
            before = last;
            last = next;
        }
        last * last + before * before - coefficient * last * before
    }

    #[test]
    fn going_up_to_48_khz_leaves_no_mirror_images() {
        // A 5 kHz tone at 16 kHz mirrors at 11, 21, 27 and 37 kHz when it's
        // stepped up linearly; band-limited, the images are gone.
        let up = wave(&wav(&tone(5_000.0, 16_000, 1.0, 0.5), 16_000, 1)).unwrap();
        let tone_power = power(&up, 5_000.0);
        for image in [11_000.0, 21_000.0] {
            let down = 10.0 * (power(&up, image) / tone_power).log10();
            assert!(down < -70.0, "{image} Hz only {down} dB down");
        }
        // And it's the same tone, as loud, where it isn't fading.
        let level = 0.5 * 32767.0;
        let ideal = tone(5_000.0, 48_000, 1.0, 0.5);
        let worst = up
            .chunks(2)
            .zip(&ideal)
            .skip(1_000)
            .take(46_000)
            .map(|(frame, ideal)| (f64::from(frame[0]) - f64::from(*ideal)).abs())
            .fold(0f64, f64::max);
        assert!(worst / level < 0.01, "off by {worst}");
    }

    #[test]
    fn the_speech_fades_in_and_out_without_dc_and_with_headroom() {
        // Near full scale, with some DC: the loudest is brought down to the
        // headroom, the DC taken off, and the ends are silent.
        let loud: Vec<i16> = tone(440.0, 48_000, 0.5, 0.95)
            .into_iter()
            .map(|sample| sample.saturating_add(1_500))
            .collect();
        let said = wave(&wav(&loud, 48_000, 1)).unwrap();
        let peak = said
            .iter()
            .map(|sample| sample.unsigned_abs())
            .max()
            .unwrap();
        assert!(f32::from(peak) <= HEADROOM * 32768.0 + 1.0, "peak {peak}");
        assert!(peak > 20_000, "not brought down too far: {peak}");
        let mean = said.iter().map(|sample| f64::from(*sample)).sum::<f64>() / said.len() as f64;
        assert!(mean.abs() < 50.0, "DC left: {mean}");
        assert_eq!(&said[..2], &[0, 0]);
        assert_eq!(&said[said.len() - 2..], &[0, 0]);
        // A click's worth in: still fading.
        let early = said[2 * (FADE / 4)].unsigned_abs();
        assert!(early < 8_000, "{early} a millisecond in");
    }

    #[test]
    fn says_where_loquendo_is() {
        #[cfg(not(windows))]
        assert_eq!(voice(), Voice::Elsewhere);
        // Blank lines aren't said.
        let _queued = QUEUED
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        say(line("   "));
        assert_eq!(waiting(), 0);
    }
}
