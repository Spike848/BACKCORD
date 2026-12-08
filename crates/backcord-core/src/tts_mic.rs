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
    /// Not installed in Windows; `built_in` when this build can install it.
    Missing {
        built_in: bool,
    },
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
        Voice::Missing {
            built_in: crate::narrator::loquendo_built_in(),
        }
    }
}

/// The sentences waiting their turn, and how many stops there were, which
/// ends one being said when it changes.
#[derive(Debug, Default)]
pub struct Queue {
    waiting: VecDeque<Line>,
    stops: u64,
}

impl Queue {
    /// Puts `line` last; says how many wait now.
    pub fn push(&mut self, line: Line) -> usize {
        self.waiting.push_back(line);
        self.waiting.len()
    }

    /// The first waiting, and the stops as it starts.
    pub fn take_next(&mut self) -> Option<(Line, u64)> {
        Some((self.waiting.pop_front()?, self.stops))
    }

    /// Drops what waits and ends what's being said.
    pub fn stop(&mut self) {
        self.waiting.clear();
        self.stops += 1;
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
    if queue().stopped_since(stops) {
        return Ok(());
    }
    let length = Duration::from_secs_f64(samples.len() as f64 / (2.0 * f64::from(RATE)));
    let started = Instant::now();
    if line.into_call {
        backcord_discord::soundpad::speak(&samples, 1.0);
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
            *sample = (f32::from(*value) * MONITOR) as i16;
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
/// never in the script.
#[cfg(windows)]
fn synthesize(text: &str) -> Result<Vec<i16>> {
    use std::os::windows::process::CommandExt;
    /// CREATE_NO_WINDOW: no console flashes up.
    const NO_WINDOW: u32 = 0x0800_0000;
    let file = tempfile::Builder::new()
        .prefix("backcord-loquendo-")
        .suffix(".wav")
        .tempfile()
        .context("could not make the voice's file")?
        .into_temp_path();
    let made = std::process::Command::new(crate::narrator::powershell_32())
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "$ErrorActionPreference = 'Stop'; \
             Add-Type -AssemblyName System.Speech; \
             $voice = New-Object System.Speech.Synthesis.SpeechSynthesizer; \
             $voice.SelectVoice('Roberto'); \
             $voice.Rate = 0; \
             $voice.Volume = 100; \
             $format = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(48000, \
                 [System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen, \
                 [System.Speech.AudioFormat.AudioChannel]::Stereo); \
             $voice.SetOutputToWaveFile($env:BACKCORD_SAY_FILE, $format); \
             $voice.Speak($env:BACKCORD_SAY); \
             $voice.Dispose()",
        ])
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
    let data = std::fs::read(&file).context("could not read the voice's file")?;
    wave(&data)
}

#[cfg(not(windows))]
fn synthesize(_text: &str) -> Result<Vec<i16>> {
    bail!("Loquendo speaks on Windows only")
}

/// A WAV file's 16-bit PCM as 48 kHz interleaved stereo, up to two minutes.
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
                if !matches!(kind, 1 | 0xFFFE) || bits != 16 || channels == 0 || rate == 0 {
                    bail!("the voice's file isn't 16-bit PCM");
                }
                format = Some((channels as usize, rate));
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
    let ((channels, rate), body) = format.zip(samples).context("the WAV file has no sound")?;
    let frames: Vec<[f32; 2]> = body
        .chunks_exact(2 * channels)
        .map(|frame| {
            let sample = |channel: usize| {
                f32::from(i16::from_le_bytes([
                    frame[2 * channel],
                    frame[2 * channel + 1],
                ]))
            };
            if channels == 1 {
                [sample(0); 2]
            } else {
                [sample(0), sample(1)]
            }
        })
        .collect();
    if frames.is_empty() {
        bail!("the voice said nothing");
    }
    // Linear steps to 48 kHz, when the voice gave another rate.
    let longest = LONGEST_SECONDS * RATE as usize;
    let count = ((frames.len() as u64 * u64::from(RATE)) / u64::from(rate)).max(1) as usize;
    let step = f64::from(rate) / f64::from(RATE);
    let mut out = Vec::with_capacity(count.min(longest) * 2);
    for index in 0..count.min(longest) {
        let place = index as f64 * step;
        let first = place.floor() as usize;
        let part = (place - first as f64) as f32;
        let [left, right] = frames[first.min(frames.len() - 1)];
        let [next_left, next_right] = frames[(first + 1).min(frames.len() - 1)];
        out.push((left + (next_left - left) * part).round() as i16);
        out.push((right + (next_right - right) * part).round() as i16);
    }
    Ok(out)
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
        // As asked of Windows: 48 kHz stereo, as it is.
        let stereo = wave(&wav(&[1, 2, 3, 4], 48_000, 2)).unwrap();
        assert_eq!(stereo, [1, 2, 3, 4]);
        // A voice's own 16 kHz mono: three times as many frames, both ears.
        let mono = wave(&wav(&[0, 300, 600, 900], 16_000, 1)).unwrap();
        assert_eq!(mono.len(), 4 * 3 * 2);
        assert_eq!(&mono[..6], &[0, 0, 100, 100, 200, 200]);
        assert!(wave(b"not a sound").is_err());
        assert!(wave(&wav(&[], 48_000, 2)).is_err());
    }

    #[test]
    fn says_where_loquendo_is() {
        #[cfg(not(windows))]
        assert_eq!(voice(), Voice::Elsewhere);
        // Blank lines aren't said.
        say(line("   "));
        assert_eq!(waiting(), 0);
    }
}
