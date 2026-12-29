//! Go Live's sound. Sharing: what every other application plays, mixed
//! into 20 ms Opus frames for the stream. BACKCORD's own sound is left out, so
//! viewers never hear the call echoed back, as Discord's client and Vesktop
//! do, and so are other Discord clients': their sound is a call too, which a
//! stream would echo back. [`crate::audio_io::others`] hears the applications.
//! The videos and voice messages BACKCORD plays join the mix all the same,
//! handed over as they play ([`crate::stream_media`]).
//! Watching: the streamer's Opus, decoded and played ([`Player`]).

use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use backcord_discord::{
    level, opus,
    stream_connection::{Sound, SoundSender},
    voice::Surplus,
};

use crate::{
    audio_io::{Heard, LastingOutput, RATE},
    stream_media,
    voice_limiter::{Peaks, driven},
};

const CHANNELS: usize = 2;
/// Samples of every channel in one 20 ms frame.
const FRAME: usize = RATE as usize / 50 * CHANNELS;
/// An application's sound joins the mix once this much waits, which
/// absorbs the system delivering it in chunks.
const PRIMED: usize = FRAME * 2;
/// The most kept for an application; older sound is dropped, so clock
/// drift never grows into delay.
const BACKLOG: usize = FRAME * 10;
/// What Discord's client gives a stream's sound.
const BITRATE: i32 = 64_000;
/// The most of a watched stream's frames that wait to play: 320 ms.
const TAKEN: usize = 16;
/// A frame quieter than this, in RMS dBFS, goes unmissed.
const QUIET: f32 = -50.0;
/// The stereo frames a skipped frame fades into the next over: 5 ms.
const SPLICE: usize = RATE as usize / 200;

/// Whether an application, by its name or program, is BACKCORD or a Discord
/// client, whose sound is a call or a stream: BACKCORD's other workers, such as
/// one playing a watched stream, and Discord's own client and those built
/// on it.
fn is_discord_client(name: &str) -> bool {
    if name == "BACKCORD" {
        return true;
    }
    let name = name.to_lowercase();
    [
        "discord", "vesktop", "equibop", "webcord", "legcord", "armcord",
    ]
    .iter()
    .any(|client| name.contains(client))
}

/// Whether a stream's sound leaves out an application: a Discord client, or
/// any but the one chosen ([`crate::volume::stream_app`]).
fn skip(name: &str) -> bool {
    is_discord_client(name)
        || crate::volume::stream_app().is_some_and(|app| !name.eq_ignore_ascii_case(&app))
}

/// The applications playing sound now that a stream could share alone,
/// Discord clients left out.
pub fn playing_apps() -> Vec<String> {
    crate::audio_io::playing_apps()
        .into_iter()
        .filter(|name| !is_discord_client(name))
        .collect()
}

/// One application's sound, waiting to be mixed.
#[derive(Default)]
struct Input {
    samples: VecDeque<f32>,
    primed: bool,
    /// The process playing it, when the system says.
    process: Option<u32>,
}

impl Input {
    fn push(&mut self, samples: impl IntoIterator<Item = f32>) {
        self.samples.extend(samples);
        let excess = self.samples.len().saturating_sub(BACKLOG);
        self.samples.drain(..excess);
    }
}

/// Each monitored application's sound, by the system's number for it.
type Inputs = Arc<Mutex<HashMap<u32, Input>>>;

/// Mixes the next frame from every application with enough waiting, and
/// BACKCORD's own media, into `out`, interleaved stereo; what adds up past
/// full scale goes down together in `peaks`. False when none had any, so
/// nothing plays.
fn mix(
    inputs: &mut HashMap<u32, Input>,
    media: Option<&mut stream_media::Reader>,
    peaks: &mut Peaks,
    out: &mut [f32],
) -> bool {
    out.fill(0.0);
    let mut heard = media.is_some_and(|media| media.mix_into(out, PRIMED, BACKLOG));
    for input in inputs.values_mut() {
        input.primed |= input.samples.len() >= PRIMED;
        if !input.primed {
            continue;
        }
        heard = true;
        let taken = input.samples.len().min(out.len());
        for (mixed, sample) in out.iter_mut().zip(input.samples.drain(..taken)) {
            *mixed += sample;
        }
        // Ran dry: wait to fill up again rather than crackle.
        input.primed = taken == out.len();
    }
    if heard {
        // In 16-bit range, as `Peaks` measures.
        let peak = out.iter().fold(0f32, |most, sample| most.max(sample.abs()));
        let peak = peak * f32::from(i16::MAX);
        if let Some(turn) = peaks.take(peak, out.len() / CHANNELS) {
            for (at, both) in out.chunks_exact_mut(CHANNELS).enumerate() {
                let gain = turn.at(at);
                for sample in both {
                    *sample *= gain;
                }
            }
        }
    }
    for sample in out.iter_mut() {
        *sample = sample.clamp(-1.0, 1.0);
    }
    heard
}

/// Hears the other applications into `inputs` until `stop`: only the
/// shared `window`'s, when one is.
fn listen(inputs: Inputs, stop: Arc<AtomicBool>, window: Option<u64>) -> Result<JoinHandle<()>> {
    crate::audio_io::others(
        skip,
        window,
        move |heard| {
            let mut inputs = inputs
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            match heard {
                Heard::Started { source, process } => {
                    inputs.insert(
                        source,
                        Input {
                            process,
                            ..Input::default()
                        },
                    );
                }
                Heard::Samples { source, samples } => {
                    if let Some(input) = inputs.get_mut(&source) {
                        input.push(samples.iter().copied());
                    }
                }
                Heard::Stopped { source } => {
                    if let Some(forgotten) = inputs.remove(&source) {
                        tracing::debug!(
                            process = ?forgotten.process,
                            "stopped capturing an application's sound"
                        );
                    }
                }
            }
        },
        stop,
    )
}

/// Captures and sends the stream's sound until dropped.
pub struct Capture {
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
}

impl Capture {
    /// Starts capturing other applications' sound, or a shared window's
    /// application's alone, and sending it as Opus, with what BACKCORD's
    /// players write into `media`; with `media_only`, as a video file
    /// shared is, that alone and no other application.
    /// A clip's recorder keeps the sound too.
    pub fn start(
        sound: SoundSender,
        window: Option<u64>,
        media_only: bool,
        media: Option<Arc<stream_media::Mix>>,
        clips: Option<Arc<crate::clips::Recorder>>,
    ) -> Result<Self> {
        let inputs = Inputs::default();
        let stop = Arc::new(AtomicBool::new(false));
        // On Windows a shared window's application alone is heard, and
        // BACKCORD's own windows can't be shared there; elsewhere every
        // application is.
        let media = media.filter(|_| window.is_none() || !cfg!(windows));
        let others = if media_only {
            Err(anyhow::anyhow!("a video file is shared: its sound alone"))
        } else {
            listen(inputs.clone(), stop.clone(), window)
        };
        let capture = match others {
            Ok(capture) => Some(capture),
            // BACKCORD's media still plays in the stream.
            Err(error) if media.is_some() => {
                tracing::warn!(
                    error = format!("{error:#}"),
                    "sharing BACKCORD's media without other applications' sound"
                );
                None
            }
            Err(error) => return Err(error),
        };
        let mut media = media.map(stream_media::Reader::new);
        let mut encoder = opus::Encoder::new(2, opus::Application::Audio, BITRATE)?;
        let stopping = stop.clone();
        let mixer = std::thread::Builder::new()
            .name("backcord-stream-sound".into())
            .spawn(move || {
                let mut frame = vec![0.0; FRAME];
                let mut opus = vec![0; 4000];
                let mut peaks = Peaks::default();
                let mut timestamp: u32 = rand::random();
                let mut started = Instant::now();
                let mut tick = 0u32;
                while !stopping.load(Ordering::Relaxed) {
                    tick += 1;
                    let mut due = started + Duration::from_millis(20) * tick;
                    // Far behind (the PC slept, the thread starved): the
                    // frames missed are let go and the clock starts again
                    // now, rather than a burst of them catching up.
                    if Instant::now().saturating_duration_since(due) > Duration::from_millis(100) {
                        started = Instant::now();
                        tick = 0;
                        due = started;
                    }
                    if let Some(wait) = due.checked_duration_since(Instant::now()) {
                        std::thread::sleep(wait);
                    }
                    let heard = mix(
                        &mut inputs
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner()),
                        media.as_mut(),
                        &mut peaks,
                        &mut frame,
                    );
                    if heard {
                        crate::music_level::hear(frame.iter().copied());
                        match encoder.encode_float(&frame, &mut opus) {
                            Ok(size) => {
                                if let Some(clips) = &clips {
                                    clips.sound(&opus[..size]);
                                }
                                sound.send(Sound {
                                    opus: opus[..size].to_vec(),
                                    timestamp,
                                });
                            }
                            Err(error) => {
                                tracing::warn!(%error, "could not encode the stream's sound");
                            }
                        }
                    }
                    timestamp = timestamp.wrapping_add((FRAME / CHANNELS) as u32);
                }
            })
            .context("could not start mixing the stream's sound")?;
        Ok(Self {
            stop,
            threads: capture.into_iter().chain([mixer]).collect(),
        })
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

/// Plays a watched stream's sound until its Opus frames end or it's
/// dropped, on the speakers the call uses.
pub struct Player {
    stop: Arc<AtomicBool>,
    moving: Moving,
    thread: Option<JoinHandle<()>>,
}

/// The speakers chosen since the player last looked, none for the default.
type Moving = Arc<std::sync::Mutex<Option<Option<String>>>>;

/// How loud a watched stream plays, which BACKCORD can change while it does.
#[derive(Debug)]
pub struct Volume {
    volume: AtomicU32,
    /// Attenuation: how far down from there while people talk, in percent.
    lowered: AtomicU8,
}

impl Volume {
    pub fn new(volume: f32) -> Self {
        Self {
            volume: AtomicU32::new(volume.to_bits()),
            lowered: AtomicU8::new(0),
        }
    }

    pub fn set(&self, volume: f32) {
        self.volume.store(volume.to_bits(), Ordering::Relaxed);
    }

    pub fn get(&self) -> f32 {
        f32::from_bits(self.volume.load(Ordering::Relaxed))
    }

    /// Plays `by` percent quieter from now on, reached softly; 0 for as
    /// loud as it was.
    pub fn lower(&self, by: u8) {
        self.lowered.store(by, Ordering::Relaxed);
    }

    fn lowered(&self) -> u8 {
        self.lowered.load(Ordering::Relaxed)
    }
}

/// Sets `pcm` to `volume`. Over 100 % its loudest samples bend towards full
/// scale ([`driven`]): a stream's music or game is near it already, where
/// turning the whole down to fit gave all of the volume straight back.
fn scale(pcm: &mut [i16], volume: f32) {
    if volume == 1.0 {
        return;
    }
    for sample in pcm {
        *sample = driven(f32::from(*sample), volume)
            .round()
            .clamp(f32::from(i16::MIN), f32::from(i16::MAX)) as i16;
    }
}

/// Sets `pcm`, stereo, to a volume that goes from `from` to `to` over it,
/// so a fade makes no steps.
fn fade(pcm: &mut [i16], from: f32, to: f32) {
    if from == to {
        scale(pcm, to);
        return;
    }
    let frames = (pcm.len() / CHANNELS).max(1) as f32;
    for (index, frame) in pcm.chunks_exact_mut(CHANNELS).enumerate() {
        scale(frame, from + (to - from) * (index + 1) as f32 / frames);
    }
}

impl Player {
    /// Plays `sounds` on `speakers`, or the default output, at `volume`.
    /// Being muted or deafened in the call doesn't silence a watched
    /// stream: only its own volume and mute do. A clip's recorder keeps the
    /// sound, heard or not.
    pub fn start(
        sounds: std::sync::mpsc::Receiver<Vec<u8>>,
        speakers: Option<String>,
        volume: Arc<Volume>,
        clips: Option<Arc<crate::clips::Recorder>>,
    ) -> Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let moving = Moving::default();
        let thread = play(
            sounds,
            speakers,
            volume,
            clips,
            (stop.clone(), moving.clone()),
        )?;
        Ok(Self {
            stop,
            moving,
            thread: Some(thread),
        })
    }

    /// Plays on `speakers` from the next sound on, or the default output.
    pub fn move_to(&self, speakers: Option<String>) {
        *self
            .moving
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(speakers);
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// A watched stream's Opus frames between the network and the speakers.
/// Frames come as fast as they play, so those a stall of the network sent
/// all at once would wait for ever, the sound that far behind the picture:
/// while some wait to spare, one a second is skipped, a quiet one unless
/// many wait.
#[derive(Default)]
struct Late {
    waiting: VecDeque<Vec<u8>>,
    surplus: Surplus,
    /// The start of the frame just skipped, which fades into the next.
    skipped: Vec<i16>,
}

impl Late {
    /// The next frame, waiting for one a moment at most.
    fn next(
        &mut self,
        sounds: &std::sync::mpsc::Receiver<Vec<u8>>,
    ) -> Result<Vec<u8>, std::sync::mpsc::RecvTimeoutError> {
        // The network's queue holds as many again: all of it is taken, and
        // the oldest let go of, so the two together never wait for longer.
        self.waiting.extend(sounds.try_iter().take(TAKEN));
        let excess = self.waiting.len().saturating_sub(TAKEN);
        self.waiting.drain(..excess);
        match self.waiting.pop_front() {
            Some(sound) => Ok(sound),
            None => sounds.recv_timeout(Duration::from_millis(100)),
        }
    }

    /// Whether `pcm`, the frame just decoded, is skipped for the next. One
    /// that plays starts from where a skipped one did, so nothing clicks.
    fn skips(&mut self, pcm: &mut [i16]) -> bool {
        self.surplus.note(self.waiting.len());
        // A longer frame would skip more than is late.
        let skips = pcm.len() == FRAME && self.surplus.skips(|| level::dbfs_i16(pcm).0 < QUIET);
        if skips {
            self.skipped.clear();
            self.skipped.extend_from_slice(&pcm[..SPLICE * CHANNELS]);
            return true;
        }
        let gone = self.skipped.chunks_exact(CHANNELS);
        for (at, (both, gone)) in pcm.chunks_exact_mut(CHANNELS).zip(gone).enumerate() {
            let share = (at + 1) as f32 / SPLICE as f32;
            for (sample, gone) in both.iter_mut().zip(gone) {
                *sample = (f32::from(*gone) * (1.0 - share) + f32::from(*sample) * share) as i16;
            }
        }
        self.skipped.clear();
        false
    }
}

fn play(
    sounds: std::sync::mpsc::Receiver<Vec<u8>>,
    speakers: Option<String>,
    volume: Arc<Volume>,
    clips: Option<Arc<crate::clips::Recorder>>,
    (stop, moving): (Arc<AtomicBool>, Moving),
) -> Result<JoinHandle<()>> {
    use std::sync::mpsc;
    std::thread::Builder::new()
        .name("backcord-stream-player".into())
        .spawn(move || {
            // About 100 ms queued, which rides out the network's jitter. With
            // no speakers yet, as while a headset connects, it plays once
            // some open: it used to stay silent until watched again.
            let mut output = LastingOutput::<i16>::open_or_wait(
                speakers.as_deref(),
                "Stream sound",
                RATE,
                CHANNELS as u16,
                Some(Duration::from_millis(100)),
            );
            let mut decoder = match opus::Decoder::new(2) {
                Ok(decoder) => decoder,
                Err(error) => {
                    tracing::warn!(%error, "could not start the Opus decoder");
                    return;
                }
            };
            // Opus's longest frame, 120 ms.
            let mut pcm = vec![0i16; RATE as usize / 1000 * 120 * CHANNELS];
            // Attenuation: down while people in the call talk.
            let mut lowered = crate::attenuation::Fade::default();
            // The volume the last sound played at, which a new one is
            // reached from over the next.
            let mut played = volume.get();
            let mut late = Late::default();
            while !stop.load(Ordering::Relaxed) {
                let opus = match late.next(&sounds) {
                    Ok(opus) => opus,
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                };
                let moved = moving
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .take();
                if let Some(speakers) = moved {
                    output.switch(speakers);
                }
                if let Some(clips) = &clips {
                    clips.sound(&opus);
                }
                match decoder.decode(&opus, &mut pcm, false) {
                    Ok(samples) => {
                        let pcm = &mut pcm[..samples * CHANNELS];
                        if late.skips(pcm) {
                            continue;
                        }
                        let length =
                            Duration::from_micros(samples as u64 * 1_000_000 / u64::from(RATE));
                        let from = played * lowered.gain();
                        played = volume.get();
                        let lowered = lowered.stream(volume.lowered(), length);
                        fade(pcm, from, played * lowered);
                        crate::music_level::hear_i16(pcm);
                        output.write(pcm);
                    }
                    Err(error) => tracing::debug!(%error, "a stream sound frame didn't decode"),
                }
            }
        })
        .context("could not start playing the stream's sound")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// [`super::mix`] with nothing turned down before.
    fn mix(
        inputs: &mut HashMap<u32, Input>,
        media: Option<&mut stream_media::Reader>,
        out: &mut [f32],
    ) -> bool {
        super::mix(inputs, media, &mut Peaks::default(), out)
    }

    /// A game and a song, each loud: their sum was cut flat at full scale,
    /// which viewers heard as a crackle.
    #[test]
    fn two_loud_applications_keep_their_waves_shape() {
        // 480 Hz, both ears alike.
        let tone = |frames: usize| {
            (0..FRAME / CHANNELS * frames).flat_map(|at| {
                let turn = at as f32 / 100.0 * std::f32::consts::TAU;
                [turn.sin() * 0.9; CHANNELS]
            })
        };
        let mut inputs = HashMap::new();
        for source in [1, 2] {
            let mut input = Input::default();
            input.push(tone(3));
            inputs.insert(source, input);
        }
        let mut peaks = Peaks::default();
        let mut out = vec![0.0; FRAME];
        for _ in 0..2 {
            assert!(super::mix(&mut inputs, None, &mut peaks, &mut out));
        }
        let flat = out.iter().filter(|sample| sample.abs() > 0.9999).count();
        // Only each wave's very top, twenty tops in both ears.
        assert!(flat <= 80, "{flat} samples cut flat");
        assert!(out.iter().any(|sample| *sample > 0.99), "as loud as fits");
    }

    /// The network stood still, then sent 240 ms at once: the sound stayed
    /// that far behind the picture until the stream was watched again.
    #[test]
    fn a_streams_sound_catches_up_after_a_stall() {
        let left = |loud: i16| {
            let (send, sounds) = std::sync::mpsc::sync_channel(TAKEN);
            for _ in 0..12 {
                send.try_send(vec![0]).unwrap();
            }
            let mut late = Late::default();
            for _ in 0..50 * 20 {
                late.next(&sounds).unwrap();
                // Another comes while one plays.
                if !late.skips(&mut [loud; FRAME]) {
                    send.try_send(vec![0]).unwrap();
                }
            }
            late.waiting.len()
        };
        assert!(left(10_000) <= 5, "loud, it's under 100 ms behind");
        assert!(left(0) <= 2, "quiet, it's on time");
    }

    /// The speakers stood still while the network's queue filled, twice:
    /// both queues full would play 640 ms late.
    #[test]
    fn a_streams_two_queues_wait_for_no_longer_than_one() {
        let (send, sounds) = std::sync::mpsc::sync_channel(TAKEN);
        let mut late = Late::default();
        let mut played = Vec::new();
        for from in [0, TAKEN] {
            for at in from..from + TAKEN {
                send.try_send(vec![at as u8]).unwrap();
            }
            played.push(late.next(&sounds).unwrap());
        }
        // The second time 31 wait: the 15 oldest go.
        assert_eq!(played, [vec![0], vec![TAKEN as u8]]);
        assert_eq!(late.waiting.len(), TAKEN - 1);
        assert!(sounds.try_recv().is_err());
    }

    #[test]
    fn a_skipped_frame_fades_into_the_next() {
        let mut late = Late {
            skipped: vec![8000; SPLICE * CHANNELS],
            ..Late::default()
        };
        let mut pcm = [0i16; FRAME];
        assert!(!late.skips(&mut pcm));
        assert!(pcm[0] > 7900 && pcm[SPLICE] < 5000);
        assert!(pcm[SPLICE * CHANNELS..].iter().all(|sample| *sample == 0));
        // The one after plays as it comes.
        let mut pcm = [500i16; FRAME];
        assert!(!late.skips(&mut pcm));
        assert_eq!(pcm, [500; FRAME]);
    }

    #[test]
    fn one_application_chosen_leaves_out_the_others() {
        crate::volume::set_stream_app(Some("Spotify".into()));
        assert!(!skip("spotify"));
        assert!(skip("chrome") && skip("Discord"));
        crate::volume::set_stream_app(None);
        assert!(!skip("chrome") && skip("Discord"));
    }

    #[test]
    fn mixes_applications_once_each_has_enough() {
        let mut inputs = HashMap::new();
        let mut out = vec![0.0; FRAME];
        let mut music = Input::default();
        music.push(std::iter::repeat_n(0.25, PRIMED));
        inputs.insert(1, music);
        let mut late = Input::default();
        late.push(std::iter::repeat_n(0.5, FRAME));
        inputs.insert(2, late);
        assert!(mix(&mut inputs, None, &mut out));
        assert_eq!(out[0], 0.25, "the late one waits to fill up");
        inputs
            .get_mut(&2)
            .unwrap()
            .push(std::iter::repeat_n(0.5, FRAME));
        assert!(mix(&mut inputs, None, &mut out));
        assert_eq!(out[0], 0.75);
        // The first ran dry: it waits again, and loud sums clip.
        inputs
            .get_mut(&2)
            .unwrap()
            .push(std::iter::repeat_n(0.9, FRAME * 3));
        assert!(mix(&mut inputs, None, &mut out));
        assert_eq!(out[0], 0.5);
        inputs
            .get_mut(&1)
            .unwrap()
            .push(std::iter::repeat_n(0.9, PRIMED));
        assert!(mix(&mut inputs, None, &mut out));
        assert_eq!(out[0], 1.0);
        inputs.clear();
        assert!(!mix(&mut inputs, None, &mut out), "silence sends nothing");
    }

    /// Plays a quiet tone with paplay and hears it through the monitor:
    /// `BACKCORD_TEST_AUDIO=1 BACKCORD_TONE=/path/to/tone.wav cargo test --
    /// --ignored captures_`, on a private PulseAudio.
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore]
    fn captures_what_another_application_plays() {
        let tone = std::env::var("BACKCORD_TONE").expect("BACKCORD_TONE names a WAV file");
        let inputs = Inputs::default();
        let stop = Arc::new(AtomicBool::new(false));
        let capture = listen(inputs.clone(), stop.clone(), None).unwrap();
        let mut player = std::process::Command::new("paplay")
            .args(["--volume=100", &tone])
            .spawn()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let loudest = loop {
            let loudest = inputs
                .lock()
                .unwrap()
                .values()
                .flat_map(|input| input.samples.iter().copied())
                .fold(0.0f32, |loudest, sample| loudest.max(sample.abs()));
            if loudest > 0.0 || Instant::now() > deadline {
                break loudest;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let _ = player.wait();
        stop.store(true, Ordering::Relaxed);
        capture.join().unwrap();
        assert!(loudest > 0.0, "heard nothing");
    }

    /// Plays a quiet tone from this process, as BACKCORD plays a call, and hears
    /// none of it.
    /// With `BACKCORD_TEST_AUDIO=1`, on a private PulseAudio.
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore]
    fn leaves_out_backcords_own_sound() {
        let inputs = Inputs::default();
        let stop = Arc::new(AtomicBool::new(false));
        let capture = listen(inputs.clone(), stop.clone(), None).unwrap();
        let mut player =
            crate::audio_io::Output::<f32>::open(None, "Discord voice", RATE, 2, None).unwrap();
        // A second of a 440 Hz tone at about -56 dB.
        let tone: Vec<f32> = (0..RATE)
            .flat_map(|at| {
                let level =
                    0.0016 * (at as f32 * 440.0 * std::f32::consts::TAU / RATE as f32).sin();
                [level, level]
            })
            .collect();
        player.write(&tone).unwrap();
        player.drain().unwrap();
        let ours = inputs
            .lock()
            .unwrap()
            .values()
            .filter(|input| input.process == Some(std::process::id()))
            .count();
        let others = inputs.lock().unwrap().len();
        stop.store(true, Ordering::Relaxed);
        capture.join().unwrap();
        assert_eq!(ours, 0, "BACKCORD's own playback was captured");
        eprintln!("monitored {others} other applications' streams");
    }

    #[test]
    fn leaves_out_other_discord_clients() {
        for client in [
            "BACKCORD",
            "Discord",
            "DiscordCanary",
            ".Discord-wrapped",
            "vesktop",
            "Equibop",
            "WebCord",
            "legcord",
        ] {
            assert!(is_discord_client(client), "{client}");
        }
        for other in [
            "Firefox",
            "mpv",
            "electron",
            "Spotify",
            "steam",
            "talkative",
        ] {
            assert!(!is_discord_client(other), "{other}");
        }
    }

    /// Plays 400 ms of Opus silence on the default speakers, then ends with
    /// the sound.
    #[test]
    fn plays_a_stream_at_its_volume() {
        let volume = Volume::new(0.5);
        let pcm = [1000i16, -1000, 30_000];
        let mut scaled = pcm;
        scale(&mut scaled, volume.get());
        assert_eq!(scaled, [500, -500, 15_000]);
        volume.set(2.0);
        let mut scaled = pcm;
        scale(&mut scaled, volume.get());
        assert_eq!(scaled[..2], [2000, -2000]);
        assert!(scaled[2] > 32_000, "louder, and within full scale");
        // Fading, each stereo frame a step further.
        let mut faded = [1000i16; 8];
        fade(&mut faded, 1.0, 0.6);
        assert_eq!(faded, [900, 900, 800, 800, 700, 700, 600, 600]);
    }

    /// The top of the volume's slider did nothing for a stream of music: it
    /// was turned down again by as much as it was turned up.
    #[test]
    fn a_loud_stream_follows_its_volume_all_the_way() {
        let song: Vec<i16> = (0..960)
            .flat_map(|at| [((at as f32 * 0.05).sin() * 32_000.0) as i16; 2])
            .collect();
        let played = |slider: f32| {
            let gain = crate::volume::from_slider(slider);
            let mut pcm = song.clone();
            fade(&mut pcm, gain, gain);
            pcm
        };
        assert_eq!(played(100.0), song, "as it came");
        let levels = [50.0, 100.0, 150.0, 200.0, 300.0, 400.0].map(|slider| {
            let squares = played(slider)
                .iter()
                .map(|sample| f64::from(*sample).powi(2))
                .sum::<f64>();
            (squares / song.len() as f64).sqrt()
        });
        for two in levels.windows(2) {
            assert!(two[1] > two[0] * 1.02, "{levels:?}");
        }
    }

    /// The player's process hears none of the call: it goes down as it's
    /// told to, and comes back up.
    #[test]
    fn a_watched_stream_goes_down_as_told_and_comes_back() {
        let volume = Volume::new(0.5);
        let mut lowered = crate::attenuation::Fade::default();
        let second = Duration::from_secs(1);
        assert_eq!(lowered.stream(volume.lowered(), second), 1.0);
        volume.lower(80);
        assert!((lowered.stream(volume.lowered(), second) - 0.2).abs() < 1e-6);
        assert_eq!(volume.get(), 0.5, "its own volume stays");
        volume.lower(0);
        assert_eq!(lowered.stream(volume.lowered(), second), 1.0);
    }

    /// With `BACKCORD_TEST_AUDIO=1`, on a private PulseAudio.
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore]
    fn plays_a_streams_sound_until_it_ends() {
        let (sounds, heard) = std::sync::mpsc::sync_channel(32);
        for _ in 0..20 {
            sounds.send(vec![0xf8, 0xff, 0xfe]).unwrap();
        }
        drop(sounds);
        let started = Instant::now();
        let mut player = Player::start(heard, None, Arc::new(Volume::new(1.0)), None).unwrap();
        player.thread.take().unwrap().join().unwrap();
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    /// A video BACKCORD plays, in its worker, and a voice message, in
    /// BACKCORD itself, reach the stream with another application's sound;
    /// the call's voices, played on the same speakers, don't.
    #[test]
    fn mixes_backcords_media_but_not_the_call() {
        let _sharing = stream_media::tests::sharing();
        let published = stream_media::Published::create().unwrap();
        let mut media = stream_media::Reader::new(Arc::new(
            stream_media::Mix::open(&published.path()).unwrap(),
        ));
        let mut inputs = HashMap::new();
        let mut out = vec![0.0; FRAME];
        let mut music = Input::default();
        music.push(std::iter::repeat_n(0.125, PRIMED));
        inputs.insert(1, music);
        // The call plays a voice: on the speakers, never to the stream.
        let mut call =
            crate::audio_io::Output::<i16>::open(None, "Discord voice", RATE, 2, None).unwrap();
        call.write(&[8000; FRAME]).unwrap();
        let video = stream_media::Mix::open(&published.path()).unwrap();
        video.push(stream_media::Lane::Video, std::iter::repeat_n(0.25, PRIMED));
        stream_media::feed(
            stream_media::Lane::VoiceMessage,
            std::iter::repeat_n(0.5, PRIMED),
        );
        assert!(mix(&mut inputs, Some(&mut media), &mut out));
        assert!(out.iter().all(|&sample| sample == 0.875), "{}", out[0]);
        // The application ends; the video goes on alone.
        inputs.clear();
        assert!(mix(&mut inputs, Some(&mut media), &mut out));
        assert_eq!(out[0], 0.75);
        assert!(
            !mix(&mut inputs, Some(&mut media), &mut out),
            "silence sends nothing"
        );
    }

    #[test]
    fn keeps_a_bounded_backlog() {
        let mut input = Input::default();
        input.push(std::iter::repeat_n(0.1, BACKLOG * 3));
        assert_eq!(input.samples.len(), BACKLOG);
    }
}
