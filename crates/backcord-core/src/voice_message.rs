//! The voice message, or sound file, playing in the conversation view. It
//! plays as it downloads, from its first bytes on, and from wherever it's moved
//! to before the rest is there ([`crate::playback::download`]); what came of it
//! stays for a while to play again ([`crate::played`]). It decodes a packet at
//! a time on a thread of its own as it plays on the speakers chosen for calls,
//! as fast and loud as the person chose. At its end it goes back to the start,
//! kept to play again. One plays at a time;
//! dropping it stops it and lets its recording go. A screen BACKCORD shares
//! with its sound hears it too ([`crate::stream_media`]).

use std::{
    future::Future,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{
            AtomicBool, AtomicU32,
            Ordering::{Relaxed, SeqCst},
        },
        mpsc,
    },
    time::Duration,
};

use anyhow::{Context, Result};
use backcord_discord::api::FilePart;
use futures_util::Stream;
use tokio::{
    sync::mpsc::{UnboundedReceiver, UnboundedSender},
    task::JoinHandle,
};

use crate::{
    audio_io::{LastingOutput, RATE},
    chat::{VoicePlayback, VoiceTuning},
    played::{Played, Reach},
    stream_worker::Control as Arrival,
    video::{Source, Video},
    video_player::{Download, Progress, Resampler},
};

/// How often the time played goes to the UI as it plays.
const REPORT_EVERY: Duration = Duration::from_millis(250);
/// How long it's paused before its speakers rest: past what they have queued,
/// and longer than between the moves of a drag.
const REST_AFTER: Duration = Duration::from_millis(500);
/// The stretch of sound [`Tempo`] moves at once: 30 ms, about a syllable's
/// pitch period many times over.
const WINDOW: usize = RATE as usize * 3 / 100;
/// How far apart its windows overlap in what plays: half a window.
const HOP: usize = WINDOW / 2;
/// How far, either way, a window may move to continue the last: 5 ms, the
/// period of a voice's lowest pitch.
const SEEK: usize = RATE as usize / 200;
/// How much before a time a move starts decoding, for the decoder to settle
/// there: Opus asks for 80 ms.
const PREROLL_MS: u64 = 80;

/// What the player tells its thread.
#[derive(Debug)]
enum Control {
    /// Play on from where it is (true), or pause.
    Play(bool),
    /// Move to this many milliseconds into it, playing or paused as it was.
    Move(u64),
}

/// What the player's download and thread tell it.
#[derive(Debug, PartialEq)]
pub enum Report {
    /// Enough of the recording downloaded to play it; how long it is, when
    /// its file says.
    Loaded(Option<u64>),
    /// It has played this many milliseconds.
    Position(u64),
    /// It moved to this many milliseconds, as the player asked: one for each
    /// move, after which its positions count again.
    Moved(u64),
    /// It played to its end, and waits at the start.
    Finished,
    /// It stopped, for this reason for the person.
    Failed(&'static str),
}

/// How fast and loud it plays, which the person may change as it plays: an
/// [`f32`] each, by its bits; muted, it plays at no volume. And what makes its
/// thread give up waiting for bytes that haven't arrived.
struct Tuning {
    speed: AtomicU32,
    volume: AtomicU32,
    /// Set when it moves elsewhere, or stops.
    interrupt: Arc<AtomicBool>,
    stopped: AtomicBool,
    /// The speakers it plays on, and whether others were chosen since it
    /// last looked.
    speakers: Mutex<Option<String>>,
    switched: AtomicBool,
}

impl Tuning {
    fn new(tuning: VoiceTuning) -> Self {
        Self {
            speed: AtomicU32::new(tuning.speed.to_bits()),
            volume: AtomicU32::new(Self::volume(tuning).to_bits()),
            interrupt: Arc::new(AtomicBool::new(false)),
            stopped: AtomicBool::new(false),
            speakers: Mutex::new(None),
            switched: AtomicBool::new(false),
        }
    }

    fn play_on(&self, speakers: Option<String>) {
        *self.speakers.lock().unwrap_or_else(PoisonError::into_inner) = speakers;
        self.switched.store(true, SeqCst);
    }

    /// The speakers to play on, when others were chosen since the last look.
    fn switched(&self) -> Option<Option<String>> {
        self.switched.swap(false, SeqCst).then(|| self.speakers())
    }

    fn speakers(&self) -> Option<String> {
        let speakers = self.speakers.lock();
        speakers.unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn stop(&self) {
        self.stopped.store(true, SeqCst);
        self.interrupt.store(true, SeqCst);
    }

    fn stopped(&self) -> bool {
        self.stopped.load(SeqCst)
    }

    fn interrupted(&self) -> bool {
        self.interrupt.load(SeqCst)
    }

    /// Lets reads wait again after an interruption, unless it stopped.
    fn resume(&self) {
        self.interrupt.store(false, SeqCst);
        if self.stopped() {
            self.interrupt.store(true, SeqCst);
        }
    }

    fn set(&self, tuning: VoiceTuning) {
        self.speed.store(tuning.speed.to_bits(), Relaxed);
        self.volume.store(Self::volume(tuning).to_bits(), Relaxed);
    }

    fn volume(tuning: VoiceTuning) -> f32 {
        if tuning.muted { 0.0 } else { tuning.volume }
    }

    /// Its speed, kept between half and twice as fast.
    fn speed(&self) -> f32 {
        f32::from_bits(self.speed.load(Relaxed)).clamp(0.5, 2.0)
    }

    /// The gain of its volume slider, squared as the video's is, so its
    /// middle sounds about half as loud.
    fn gain(&self) -> f32 {
        f32::from_bits(self.volume.load(Relaxed))
            .clamp(0.0, 1.0)
            .powi(2)
    }
}

/// A recording to play: a file still downloading, or one on this device.
pub(crate) struct Recording {
    path: PathBuf,
    progress: Arc<Progress>,
    /// What downloads it, and keeps its file.
    download: Option<(Arc<Played>, JoinHandle<()>)>,
}

impl Recording {
    /// The whole file at `path`.
    pub(crate) fn on_disk(path: &Path) -> Result<Self> {
        let size = std::fs::metadata(path)
            .context("could not read the recording")?
            .len();
        Ok(Self {
            path: path.to_path_buf(),
            progress: Arc::new(Progress::whole(size)),
            download: None,
        })
    }

    /// Starts downloading what's missing of `file`, as
    /// [`crate::playback::download`] does.
    pub(crate) fn downloading<F, P, S, B>(
        file: Arc<Played>,
        warming: Option<JoinHandle<()>>,
        size: Option<u64>,
        reach: Reach,
        fetch: F,
    ) -> Result<Self>
    where
        F: FnMut(u64, Option<u64>) -> P + Send + 'static,
        P: Future<Output = Result<FilePart<S>>> + Send,
        S: Stream<Item = Result<B>> + Unpin + Send,
        B: std::ops::Deref<Target = [u8]> + Send,
    {
        let (ask, needed) = tokio::sync::mpsc::unbounded_channel();
        let (tell, mut told) = tokio::sync::mpsc::unbounded_channel();
        let size = file.size().or(size);
        let progress = Arc::new(Progress::asking(size, ask));
        let download =
            crate::playback::download(file.clone(), warming, size, reach, fetch, (needed, tell))?;
        let hearing = progress.clone();
        tokio::spawn(async move {
            let mut ended = false;
            while let Some(arrival) = told.recv().await {
                ended |= matches!(arrival, Arrival::Downloaded { .. });
                hearing.hear(&arrival);
            }
            // Stopped before its end: nothing more comes.
            if !ended {
                hearing.hear(&Arrival::Downloaded { size: None });
            }
        });
        Ok(Self {
            path: file.path().to_path_buf(),
            progress,
            download: Some((file, download)),
        })
    }

    /// Opens it, giving up when `tuning` is interrupted. With its length
    /// `known`, its end isn't read for it, which may not be there yet.
    fn open(&self, tuning: &Tuning, known: bool) -> Result<Video<'static>> {
        let hidden = Arc::new(AtomicBool::new(known));
        let video = Video::open_sound(Unsized {
            file: Download::open(&self.path, self.progress.clone(), tuning.interrupt.clone())?,
            hidden: hidden.clone(),
        })
        .context("not a sound BACKCORD can play")?;
        hidden.store(false, Relaxed);
        Ok(video)
    }
}

/// A file whose size isn't told while it's `hidden`: FFmpeg reads an Ogg
/// file's end for its length only when it knows where that is.
struct Unsized {
    file: Download,
    hidden: Arc<AtomicBool>,
}

impl Read for Unsized {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.file.read(buffer)
    }
}

impl Seek for Unsized {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.file.seek(to)
    }
}

impl Source for Unsized {
    fn size(&mut self) -> Option<u64> {
        if self.hidden.load(Relaxed) {
            return None;
        }
        self.file.size()
    }
}

pub struct Player {
    pub playback: VoicePlayback,
    /// Plays, pauses or moves it; dropping it stops it.
    control: mpsc::Sender<Control>,
    tuning: Arc<Tuning>,
    reports: UnboundedReceiver<Report>,
    /// Moves its thread hasn't made yet, whose positions before them are
    /// out of date.
    moves: usize,
    download: Option<(Arc<Played>, JoinHandle<()>)>,
}

impl Drop for Player {
    fn drop(&mut self) {
        self.tuning.stop();
        if let Some((_, download)) = &self.download {
            download.abort();
        }
    }
}

impl Player {
    /// Plays `playback`'s `recording` from the start on `speakers` as it
    /// downloads, tuned as `tuning` says; or with `paused_at`, waits there
    /// paused.
    pub(crate) fn start(
        playback: VoicePlayback,
        speakers: Option<String>,
        tuning: VoiceTuning,
        paused_at: Option<u64>,
        mut recording: Recording,
    ) -> Self {
        let (control, controls) = mpsc::channel();
        let tuning = Arc::new(Tuning::new(tuning));
        tuning.play_on(speakers);
        let tuned = tuning.clone();
        let (reported, reports) = tokio::sync::mpsc::unbounded_channel();
        let download = recording.download.take();
        let known = playback.duration_ms.is_some();
        let failed = reported.clone();
        let started = std::thread::Builder::new()
            .name("backcord-voice-message".into())
            .spawn(move || {
                let open = || recording.open(&tuned, known);
                let failed = || recording.progress.has_failed();
                let played = play_on(open, &failed, &controls, &tuned, &reported, paused_at);
                if let Err(error) = played {
                    tracing::warn!(
                        error = format!("{error:#}"),
                        "could not play a voice message"
                    );
                    let _ = reported.send(Report::Failed(if failed() {
                        "BACKCORD couldn't download this voice message."
                    } else {
                        "BACKCORD couldn't play this voice message."
                    }));
                }
            });
        if let Err(error) = started {
            tracing::warn!(%error, "could not start a voice message");
            let _ = failed.send(Report::Failed("BACKCORD couldn't play this voice message."));
        }
        Self {
            playback: VoicePlayback {
                loading: true,
                playing: paused_at.is_none(),
                position_ms: paused_at.unwrap_or(0),
                error: None,
                ..playback
            },
            control,
            tuning,
            reports,
            moves: 0,
            download,
        }
    }

    /// Plays it as fast and loud as `tuning` says, from its next packet.
    pub fn tune(&self, tuning: VoiceTuning) {
        self.tuning.set(tuning);
    }

    /// Plays it on `speakers` from its next packet, or on the default ones.
    pub fn play_on(&self, speakers: Option<String>) {
        self.tuning.play_on(speakers);
    }

    /// Plays it on from where it paused, or pauses it.
    pub fn set_playing(&mut self, playing: bool) {
        self.playback.playing = playing;
        let _ = self.control.send(Control::Play(playing));
    }

    /// Moves it to `at_ms` into the recording, playing or paused as it was.
    pub fn move_to(&mut self, at_ms: u64) {
        self.playback.position_ms = at_ms;
        self.moves += 1;
        let _ = self.control.send(Control::Move(at_ms));
        // A wait for bytes elsewhere gives way to it; while it still opens,
        // which that would fail, the move is taken once it's open.
        if !self.playback.loading {
            self.tuning.interrupt.store(true, SeqCst);
        }
    }

    /// Waits for news of it. Cancel safe.
    pub async fn wait(&mut self) -> Option<Report> {
        self.reports.recv().await
    }

    /// Takes news of it. False once it stopped, as when it failed.
    pub fn handle(&mut self, report: Option<Report>) -> bool {
        match report {
            Some(Report::Loaded(duration_ms)) => {
                self.playback.loading = false;
                self.playback.duration_ms = duration_ms.or(self.playback.duration_ms);
            }
            Some(Report::Position(position_ms)) if self.moves == 0 => {
                self.playback.position_ms = position_ms;
            }
            Some(Report::Position(_)) => {}
            Some(Report::Moved(position_ms)) => {
                self.moves = self.moves.saturating_sub(1);
                if self.moves == 0 {
                    self.playback.position_ms = position_ms;
                }
            }
            Some(Report::Finished) => {
                self.playback.playing = false;
                self.playback.position_ms = 0;
            }
            None => return false,
            Some(Report::Failed(why)) => {
                self.playback.loading = false;
                self.playback.playing = false;
                self.playback.error = Some(why.into());
                return false;
            }
        }
        true
    }
}

/// Where a voice message's sound goes: the speakers, or a test's buffer.
trait Speakers {
    /// Queues interleaved stereo samples, waiting while the queue is full.
    fn write(&mut self, samples: &[i16]) -> Result<()>;
    /// How long until what's written now is heard.
    fn latency(&self) -> Duration;
    /// Plays on `speakers` from now on, once what's queued was heard.
    fn switch(&mut self, _speakers: Option<String>) {}
    /// It's paused: nothing plays until the next write.
    fn rest(&mut self) {}
}

impl Speakers for LastingOutput<i16> {
    fn write(&mut self, samples: &[i16]) -> Result<()> {
        // Audio Scope draws it.
        crate::audio_scope::feed(samples);
        crate::music_level::hear_i16(samples);
        // A screen shared hears it too.
        crate::stream_media::feed(
            crate::stream_media::Lane::VoiceMessage,
            samples
                .iter()
                .map(|&sample| f32::from(sample) / -f32::from(i16::MIN)),
        );
        // Speakers that go away as it plays, such as headphones, leave it
        // playing on the default ones rather than ending it.
        LastingOutput::write(self, samples);
        Ok(())
    }

    fn latency(&self) -> Duration {
        LastingOutput::latency(self)
    }

    fn switch(&mut self, speakers: Option<String>) {
        self.drain();
        LastingOutput::switch(self, speakers);
    }

    fn rest(&mut self) {
        LastingOutput::rest(self);
    }
}

/// The player's thread: plays what `open` opens, whose download `failed`
/// tells of, from the start each time it's played after its end, or paused
/// where it's moved to then, until the player is dropped. The speakers are open only while it plays or pauses.
fn play_on(
    open: impl Fn() -> Result<Video<'static>>,
    failed: &dyn Fn() -> bool,
    controls: &mpsc::Receiver<Control>,
    tuning: &Tuning,
    reports: &UnboundedSender<Report>,
    mut paused_at: Option<u64>,
) -> Result<()> {
    loop {
        let speakers = tuning.switched().unwrap_or_else(|| tuning.speakers());
        // Little queued, so pausing is heard at once.
        let played = LastingOutput::<i16>::open(
            speakers.as_deref(),
            "Voice message",
            RATE,
            2,
            Some(Duration::from_millis(100)),
        )
        .context("could not open the speakers")
        .and_then(|mut output| {
            let ended = play(&open, &mut output, controls, tuning, reports, paused_at)?;
            if ended {
                output.drain();
                // It ended where its download did.
                anyhow::ensure!(!failed(), "the download failed");
            }
            Ok(ended)
        })?;
        if !played {
            return Ok(());
        }
        let _ = reports.send(Report::Finished);
        paused_at = loop {
            match controls.recv() {
                Ok(Control::Play(true)) => break None,
                Ok(Control::Play(false)) => {}
                Ok(Control::Move(at)) => {
                    let _ = reports.send(Report::Moved(at));
                    break Some(at);
                }
                Err(_) => return Ok(()),
            }
        };
    }
}

/// Decodes what `open` opens a packet at a time into `speakers`, pausing,
/// playing and moving as `controls` says, at the speed and volume `tuning`
/// has at each packet; with `paused_at`, it starts there paused. True once it played to
/// its end; false when the player was dropped.
fn play<'a>(
    open: impl Fn() -> Result<Video<'a>>,
    speakers: &mut impl Speakers,
    controls: &mpsc::Receiver<Control>,
    tuning: &Tuning,
    reports: &UnboundedSender<Report>,
    paused_at: Option<u64>,
) -> Result<bool> {
    let mut file = loop {
        tuning.resume();
        match open() {
            Ok(file) => break file,
            Err(_) if tuning.stopped() => return Ok(false),
            // A move came as it opened; it's made once it's open.
            Err(_) if tuning.interrupted() => {}
            Err(error) => return Err(error),
        }
    };
    let (rate, channels) = file.sound.context("the file has no sound")?;
    let mut resampler = Resampler::new(rate, channels);
    let mut tempo = Tempo::new();
    let _ = reports.send(Report::Loaded(file.duration_ms));
    // How far into the recording what was written reaches, in frames: at
    // another speed, more or less than was written.
    let mut through = 0.0f64;
    let mut reported = 0;
    let mut frames = Vec::new();
    let mut samples = Vec::new();
    let millis = |frames: f64| (frames.max(0.0) * 1000.0 / f64::from(RATE)) as u64;
    let mut playing = paused_at.is_none();
    let mut moving = paused_at;
    // Since a move, the time before which what's decoded is left out.
    let mut from = None;
    // Whether another move, or stopping, interrupted a move.
    let mut astray = false;
    loop {
        if let Some(mut at) = moving.take() {
            tuning.resume();
            // Only the last of several moves, as dragging makes, is worth
            // going to: the seek below waits for its bytes to download, and
            // the moves waiting here would no longer interrupt it.
            while let Ok(control) = controls.try_recv() {
                match control {
                    Control::Play(play) => playing = play,
                    Control::Move(next) => {
                        let _ = reports.send(Report::Moved(next));
                        at = next;
                    }
                }
            }
            astray = false;
            if let Err(error) = file.seek(at.saturating_sub(PREROLL_MS)) {
                if !tuning.interrupted() {
                    return Err(error);
                }
                astray = true;
            }
            resampler.reset();
            tempo = Tempo::new();
            through = at as f64 * f64::from(RATE) / 1000.0;
            reported = at;
            from = Some(at);
        }
        let decoded = file.decode_sound();
        if tuning.stopped() {
            return Ok(false);
        }
        let interrupted = astray || (tuning.interrupted() && !matches!(decoded, Ok(Some(_))));
        let time = match decoded {
            _ if interrupted => None,
            Ok(Some(time)) => time,
            Ok(None) => break,
            Err(error) => return Err(error),
        };
        // Paused, it waits until told to play on: what's queued, 100 ms at
        // most, plays out. A move goes there before anything more.
        while moving.is_none() {
            let control = match controls.try_recv() {
                Ok(control) => control,
                Err(mpsc::TryRecvError::Empty) if playing => break,
                Err(mpsc::TryRecvError::Empty) => {
                    let _ = reports.send(Report::Position(millis(through)));
                    match paused(controls, speakers) {
                        Some(control) => control,
                        None => return Ok(false),
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => return Ok(false),
            };
            match control {
                Control::Play(play) => playing = play,
                Control::Move(at) => {
                    let _ = reports.send(Report::Moved(at));
                    moving = Some(at);
                }
            }
        }
        // Interrupted by a move made already, it goes on from where it was.
        if interrupted && moving.is_none() {
            moving = Some(millis(through));
        }
        if moving.is_some() {
            continue;
        }
        let sound = file.sound();
        resampler.follow(sound.rate, sound.channels);
        let mut sound = resampler.run(sound.samples);
        if let Some(at) = from {
            let early = time.map_or(0, |time| at.saturating_sub(time) * u64::from(RATE) / 1000);
            let early = (early as usize * 2).min(sound.len());
            if early == sound.len() {
                continue;
            }
            sound.drain(..early);
            from = None;
        }
        let speed = tuning.speed();
        frames.clear();
        through += tempo.run(&sound, speed, &mut frames);
        louder(&frames, tuning.gain(), &mut samples);
        if let Some(chosen) = tuning.switched() {
            speakers.switch(chosen);
        }
        // The time stretcher gives nothing while it fills its first window,
        // and PulseAudio refuses an empty write.
        if !samples.is_empty() {
            speakers.write(&samples).context("could not play")?;
        }
        // What's queued is heard later, and stands for more or less of the
        // recording at another speed.
        let queued = speakers.latency().as_secs_f64() * f64::from(RATE) * f64::from(speed);
        let played = millis(through - queued);
        if played >= reported + REPORT_EVERY.as_millis() as u64 {
            reported = played;
            let _ = reports.send(Report::Position(played));
        }
    }
    frames.clear();
    tempo.finish(tuning.speed(), &mut frames);
    louder(&frames, tuning.gain(), &mut samples);
    if !samples.is_empty() {
        speakers.write(&samples).context("could not play")?;
    }
    Ok(true)
}

/// Waits, paused, for what it's told next, its speakers resting meanwhile;
/// none once the player was dropped.
fn paused(controls: &mpsc::Receiver<Control>, speakers: &mut impl Speakers) -> Option<Control> {
    match controls.recv_timeout(REST_AFTER) {
        Ok(control) => Some(control),
        Err(mpsc::RecvTimeoutError::Disconnected) => None,
        Err(mpsc::RecvTimeoutError::Timeout) => {
            speakers.rest();
            controls.recv().ok()
        }
    }
}

/// Puts stereo frames into `samples` at `gain`, as the speakers take them.
fn louder(frames: &[[f32; 2]], gain: f32, samples: &mut Vec<i16>) {
    samples.clear();
    samples.extend(
        frames
            .iter()
            .flatten()
            .map(|sample| ((sample * gain).clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16),
    );
}

/// Plays interleaved stereo sound faster or slower at the same pitch, as
/// FFmpeg's `atempo` does, by WSOLA: windows of it, taken a speed's worth of
/// hops apart, overlap in what plays a hop apart, each moved a little to
/// where it best continues the one before, so a voice doesn't warble. At
/// the normal speed each window continues the last exactly, and the sound
/// comes out as it went in.
pub(crate) struct Tempo {
    /// Sound still needed, from where the oldest window may start.
    input: Vec<[f32; 2]>,
    /// Where the next window is taken from, around, in `input`.
    next: f64,
    /// Where the sound after the last window's first half is, which the
    /// next window should sound like.
    follows: Option<usize>,
    /// The last window's second half, which the next one's first overlaps.
    tail: Vec<[f32; 2]>,
    /// A Hann window, whose halves add to 1 when overlapped a hop apart.
    window: Vec<f32>,
}

impl Tempo {
    pub(crate) fn new() -> Self {
        Self {
            input: Vec::new(),
            next: 0.0,
            follows: None,
            tail: vec![[0.0; 2]; HOP],
            window: (0..WINDOW)
                .map(|at| 0.5 - 0.5 * (std::f32::consts::TAU * at as f32 / WINDOW as f32).cos())
                .collect(),
        }
    }

    /// Takes interleaved stereo sound and adds to `output` what plays at
    /// `speed`; returns how many frames of the sound that stands for.
    pub(crate) fn run(&mut self, sound: &[f32], speed: f32, output: &mut Vec<[f32; 2]>) -> f64 {
        self.input
            .extend(sound.chunks_exact(2).map(|frame| [frame[0], frame[1]]));
        let mut through = 0.0;
        loop {
            let around = self.next.round() as usize;
            if self.input.len() < around + SEEK + WINDOW {
                return through;
            }
            let start = match self.follows {
                Some(follows) if follows != around => self.best(around, follows),
                _ => around,
            };
            // Its first half overlaps the last's second, read before its own
            // second half takes that one's place.
            let frames = self.input[start..start + WINDOW].iter().zip(&self.window);
            for (at, (frame, weight)) in frames.enumerate() {
                let frame = [frame[0] * weight, frame[1] * weight];
                if at < HOP {
                    let tail = self.tail[at];
                    output.push([tail[0] + frame[0], tail[1] + frame[1]]);
                } else {
                    self.tail[at - HOP] = frame;
                }
            }
            self.follows = Some(start + HOP);
            let hop = HOP as f64 * f64::from(speed);
            self.next += hop;
            through += hop;
            // What no window can reach any more goes, a few windows at once.
            let gone = (self.next as usize).saturating_sub(SEEK).min(start + HOP);
            if gone > WINDOW * 4 {
                self.input.drain(..gone);
                self.next -= gone as f64;
                self.follows = Some(start + HOP - gone);
            }
        }
    }

    /// Where near `around` a window starts that sounds most like the sound at
    /// `follows`, over the hop they overlap, by their correlation. Every
    /// fourth frame of each, in mono, is enough to tell.
    fn best(&self, around: usize, follows: usize) -> usize {
        let mono = |frame: &[f32; 2]| frame[0] + frame[1];
        let target: Vec<f32> = self.input[follows..follows + HOP]
            .iter()
            .step_by(4)
            .map(mono)
            .collect();
        let likeness = |start: usize| {
            let (mut together, mut energy) = (0.0f32, 1e-9f32);
            for (frame, wanted) in self.input[start..].iter().step_by(4).zip(&target) {
                let sample = mono(frame);
                together += sample * wanted;
                energy += sample * sample;
            }
            together / energy.sqrt()
        };
        (around.saturating_sub(SEEK)..=around + SEEK)
            .map(|start| (likeness(start), start))
            .max_by(|one, other| one.0.total_cmp(&other.0))
            .map_or(around, |(_, start)| start)
    }

    /// Adds to `output` what's left at the sound's end: windows over the
    /// last of it, which no whole window reached, with silence after, then
    /// the last window's fading half.
    fn finish(&mut self, speed: f32, output: &mut Vec<[f32; 2]>) {
        if self.input.is_empty() {
            return;
        }
        // Enough for windows a half hop apart, the slowest, to pass its end.
        let silence = [0.0; 2].repeat(2 * WINDOW + SEEK);
        self.run(&silence, speed, output);
        output.append(&mut self.tail);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plays `data`, all there.
    fn play(
        data: &[u8],
        speakers: &mut impl Speakers,
        controls: &mpsc::Receiver<Control>,
        tuning: &Tuning,
        reports: &UnboundedSender<Report>,
        paused_at: Option<u64>,
    ) -> Result<bool> {
        let open = || Video::open_sound(std::io::Cursor::new(data)).context("not a sound");
        super::play(open, speakers, controls, tuning, reports, paused_at)
    }

    /// What the player tells next, which it does within seconds.
    fn next(reports: &mut UnboundedReceiver<Report>) -> Report {
        for _ in 0..1_000 {
            if let Ok(report) = reports.try_recv() {
                return report;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("the player told nothing");
    }

    /// The recording as a file of which only `there` bytes arrived, and the
    /// bytes it's waited for at.
    fn arriving(there: u64) -> (tempfile::NamedTempFile, Recording, UnboundedReceiver<u64>) {
        let file = tempfile::NamedTempFile::new().unwrap();
        let data = recording();
        std::fs::write(file.path(), &data).unwrap();
        let (ask, asked) = tokio::sync::mpsc::unbounded_channel();
        let size = Some(data.len() as u64);
        let progress = Arc::new(Progress::asking(size, ask));
        progress.hear(&Arrival::Arrived {
            from: 0,
            to: there,
            size,
        });
        let recording = Recording {
            path: file.path().to_path_buf(),
            progress,
            download: None,
        };
        (file, recording, asked)
    }

    /// Plays `recording`, its length known, on a thread of its own: whether
    /// it ended, and how many samples played.
    fn playing(
        recording: Recording,
        controls: mpsc::Receiver<Control>,
        tuning: Arc<Tuning>,
        reported: UnboundedSender<Report>,
    ) -> std::thread::JoinHandle<(bool, usize)> {
        std::thread::spawn(move || {
            let mut speakers = Kept::default();
            let open = || recording.open(&tuning, true);
            let ended = super::play(open, &mut speakers, &controls, &tuning, &reported, None);
            (ended.unwrap(), speakers.0.len())
        })
    }

    #[test]
    fn plays_before_its_file_is_whole_and_stops_as_it_waits() {
        let size = recording().len() as u64;
        for whole in [true, false] {
            let (_file, recording, _asked) = arriving(size * 3 / 4);
            let progress = recording.progress.clone();
            let (_control, controls) = mpsc::channel();
            let (reported, mut reports) = tokio::sync::mpsc::unbounded_channel();
            let tuning = Arc::new(normal());
            let thread = playing(recording, controls, tuning.clone(), reported);
            assert!(matches!(next(&mut reports), Report::Loaded(_)));
            assert!(
                matches!(next(&mut reports), Report::Position(_)),
                "it plays with part of its file"
            );
            if whole {
                progress.hear(&Arrival::Downloaded { size: Some(size) });
                let (ended, samples) = thread.join().unwrap();
                assert!(ended && samples > RATE as usize * 3, "{samples}");
            } else {
                tuning.stop();
                assert!(!thread.join().unwrap().0);
            }
        }
    }

    #[test]
    fn moves_as_it_waits_for_its_file() {
        let size = recording().len() as u64;
        let (_file, recording, mut asked) = arriving(size * 3 / 4);
        let progress = recording.progress.clone();
        let (control, controls) = mpsc::channel();
        let (reported, mut reports) = tokio::sync::mpsc::unbounded_channel();
        let tuning = Arc::new(normal());
        let thread = playing(recording, controls, tuning.clone(), reported);
        assert!(asked.blocking_recv().is_some());
        control.send(Control::Move(1500)).unwrap();
        tuning.interrupt.store(true, SeqCst);
        // It takes the move before the rest of the file comes.
        while next(&mut reports) != Report::Moved(1500) {}
        progress.hear(&Arrival::Downloaded { size: Some(size) });
        assert!(thread.join().unwrap().0);
    }

    /// Speakers that keep what they're given, at once.
    #[derive(Default)]
    struct Kept(Vec<i16>);

    impl Speakers for Kept {
        fn write(&mut self, samples: &[i16]) -> Result<()> {
            // As PulseAudio does.
            anyhow::ensure!(!samples.is_empty(), "Invalid argument");
            self.0.extend_from_slice(samples);
            Ok(())
        }

        fn latency(&self) -> Duration {
            Duration::ZERO
        }
    }

    fn normal() -> Tuning {
        Tuning::new(VoiceTuning::default())
    }

    /// The volume slider's gain, squared, reaches the samples as it
    /// changes; muted, none does, and its level is kept.
    #[test]
    fn the_volume_turns_the_samples_down_and_muted_silences_them() {
        let tuning = normal();
        assert!((tuning.gain() - 1.0).abs() < 1e-6, "fully, unless turned");
        let half = VoiceTuning {
            volume: 0.5,
            ..VoiceTuning::default()
        };
        tuning.set(half);
        assert!((tuning.gain() - 0.25).abs() < 1e-6);
        let mut samples = Vec::new();
        louder(&[[0.8, -0.4]], tuning.gain(), &mut samples);
        let full = f32::from(i16::MAX);
        assert!(
            (f32::from(samples[0]) - 0.2 * full).abs() <= 1.0,
            "{samples:?}"
        );
        assert!(
            (f32::from(samples[1]) + 0.1 * full).abs() <= 1.0,
            "{samples:?}"
        );
        tuning.set(VoiceTuning {
            muted: true,
            ..half
        });
        louder(&[[0.8, -0.4]], tuning.gain(), &mut samples);
        assert_eq!(samples, [0, 0]);
    }

    /// How many times a second the left channel crosses zero: its pitch,
    /// for a tone.
    fn crossings(samples: &[i16]) -> f32 {
        let left: Vec<i16> = samples.iter().step_by(2).copied().collect();
        let crossed = left
            .windows(2)
            .filter(|pair| (pair[0] < 0) != (pair[1] < 0))
            .count();
        crossed as f32 / (left.len() as f32 / RATE as f32)
    }

    fn recording() -> Vec<u8> {
        std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../testing/fixtures/voice-tone.ogg"),
        )
        .unwrap()
    }

    #[test]
    fn plays_a_recording_to_its_end_telling_how_far_it_got() {
        let (_control, controls) = mpsc::channel();
        let (reported, mut reports) = tokio::sync::mpsc::unbounded_channel();
        let mut speakers = Kept::default();
        assert!(
            play(
                &recording(),
                &mut speakers,
                &controls,
                &normal(),
                &reported,
                None
            )
            .unwrap()
        );
        // Two seconds of 48 kHz stereo.
        let seconds = speakers.0.len() as f32 / 2.0 / RATE as f32;
        assert!((seconds - 2.0).abs() < 0.1, "played {seconds} s");
        let reports: Vec<Report> = std::iter::from_fn(|| reports.try_recv().ok()).collect();
        assert!(matches!(reports[0], Report::Loaded(_)));
        let positions: Vec<u64> = reports[1..]
            .iter()
            .map(|report| match report {
                Report::Position(at) => *at,
                other => panic!("{other:?}"),
            })
            .collect();
        assert!(positions.len() >= 6, "{positions:?}");
        assert!(positions.is_sorted());
        assert!(*positions.last().unwrap() >= 1750, "{positions:?}");
    }

    #[test]
    fn pauses_until_told_to_play_and_stops_once_dropped() {
        let (control, controls) = mpsc::channel();
        let (reported, mut reports) = tokio::sync::mpsc::unbounded_channel();
        // Paused before it starts, then played, it plays everything.
        control.send(Control::Play(false)).unwrap();
        control.send(Control::Play(true)).unwrap();
        let mut speakers = Kept::default();
        assert!(
            play(
                &recording(),
                &mut speakers,
                &controls,
                &normal(),
                &reported,
                None
            )
            .unwrap()
        );
        assert!(speakers.0.len() > RATE as usize * 3);
        let not_sound = play(
            b"not a sound",
            &mut Kept::default(),
            &controls,
            &normal(),
            &reported,
            None,
        );
        assert!(not_sound.is_err());
        while reports.try_recv().is_ok() {}

        // Paused at the start, it says where it waits; dropped, it plays
        // nothing more.
        control.send(Control::Play(false)).unwrap();
        let playing = std::thread::spawn(move || {
            let mut speakers = Kept::default();
            let ended = play(
                &recording(),
                &mut speakers,
                &controls,
                &normal(),
                &reported,
                None,
            )
            .unwrap();
            (ended, speakers.0.len())
        });
        assert!(matches!(reports.blocking_recv(), Some(Report::Loaded(_))));
        assert_eq!(reports.blocking_recv(), Some(Report::Position(0)));
        drop(control);
        assert_eq!(playing.join().unwrap(), (false, 0));
    }

    /// Speakers that note how often they rested and where they moved.
    #[derive(Default)]
    struct Noting {
        kept: Kept,
        rested: Arc<AtomicU32>,
        moved: Vec<Option<String>>,
    }

    impl Speakers for Noting {
        fn write(&mut self, samples: &[i16]) -> Result<()> {
            self.kept.write(samples)
        }

        fn latency(&self) -> Duration {
            Duration::ZERO
        }

        fn switch(&mut self, speakers: Option<String>) {
            self.moved.push(speakers);
        }

        fn rest(&mut self) {
            self.rested.fetch_add(1, SeqCst);
        }
    }

    /// Paused a while, its speakers rest; played on, nothing of it is lost.
    /// Others chosen meanwhile are moved to, once.
    #[test]
    fn paused_its_speakers_rest_and_it_plays_on_on_those_chosen() {
        let (control, controls) = mpsc::channel();
        let (reported, _reports) = tokio::sync::mpsc::unbounded_channel();
        let mut whole = Kept::default();
        play(
            &recording(),
            &mut whole,
            &controls,
            &normal(),
            &reported,
            None,
        )
        .unwrap();
        control.send(Control::Play(false)).unwrap();
        let tuning = Arc::new(normal());
        let rested = Arc::new(AtomicU32::new(0));
        let playing = {
            let (tuning, rested) = (tuning.clone(), rested.clone());
            std::thread::spawn(move || {
                let mut speakers = Noting {
                    rested,
                    ..Noting::default()
                };
                let ended = play(
                    &recording(),
                    &mut speakers,
                    &controls,
                    &tuning,
                    &reported,
                    None,
                );
                (ended.unwrap(), speakers)
            })
        };
        for _ in 0..1_000 {
            if rested.load(SeqCst) > 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(rested.load(SeqCst), 1, "they rest");
        tuning.play_on(Some("headphones".into()));
        control.send(Control::Play(true)).unwrap();
        let (ended, speakers) = playing.join().unwrap();
        assert!(ended);
        assert_eq!(speakers.moved, [Some("headphones".to_owned())]);
        assert!(speakers.kept.0 == whole.0, "every sample, once");
    }

    #[test]
    fn moves_through_it_playing_or_paused() {
        let (control, controls) = mpsc::channel();
        let (reported, mut reports) = tokio::sync::mpsc::unbounded_channel();
        let mut whole = Kept::default();
        play(
            &recording(),
            &mut whole,
            &controls,
            &normal(),
            &reported,
            None,
        )
        .unwrap();
        while reports.try_recv().is_ok() {}
        let whole = whole.0.len() as f32 / 2.0 / RATE as f32;
        // Moved to 1.5 s as it starts, it plays what's after, and tells
        // times from there.
        control.send(Control::Move(1500)).unwrap();
        let mut speakers = Kept::default();
        assert!(
            play(
                &recording(),
                &mut speakers,
                &controls,
                &normal(),
                &reported,
                None
            )
            .unwrap()
        );
        let seconds = speakers.0.len() as f32 / 2.0 / RATE as f32;
        assert!(
            (seconds - (whole - 1.5)).abs() < 0.01,
            "played {seconds} of {whole} s"
        );
        let told: Vec<Report> = std::iter::from_fn(|| reports.try_recv().ok()).collect();
        assert!(matches!(
            told[..2],
            [Report::Loaded(_), Report::Moved(1500)]
        ));
        assert!(
            told[2..]
                .iter()
                .all(|report| matches!(report, Report::Position(at) if *at >= 1500)),
            "{told:?}"
        );

        // Started paused at 1 s, it waits there, then plays what's after.
        let playing = std::thread::spawn(move || {
            let mut speakers = Kept::default();
            let ended = play(
                &recording(),
                &mut speakers,
                &controls,
                &normal(),
                &reported,
                Some(1000),
            );
            (ended.unwrap(), speakers.0.len())
        });
        assert!(matches!(reports.blocking_recv(), Some(Report::Loaded(_))));
        assert_eq!(reports.blocking_recv(), Some(Report::Position(1000)));
        control.send(Control::Play(true)).unwrap();
        let (ended, samples) = playing.join().unwrap();
        let seconds = samples as f32 / 2.0 / RATE as f32;
        assert!(
            ended && (seconds - (whole - 1.0)).abs() < 0.01,
            "played {seconds} of {whole} s"
        );
    }

    #[test]
    fn keeps_the_recordings_end() {
        // A steady tone 2.3 windows long, which no whole number of windows
        // covers: its last frames still play, at full level, at 1x.
        let frames = WINDOW * 23 / 10;
        let sound: Vec<f32> = [0.5; 2].repeat(frames);
        let mut tempo = Tempo::new();
        let mut output = Vec::new();
        tempo.run(&sound, 1.0, &mut output);
        tempo.finish(1.0, &mut output);
        assert!(
            output.len() >= frames,
            "{} of {frames} frames",
            output.len()
        );
        for frame in &output[HOP..frames] {
            assert!((frame[0] - 0.5).abs() < 1e-3, "{frame:?}");
        }
    }

    #[test]
    fn plays_twice_as_fast_at_the_same_pitch_and_silent_muted() {
        let (_control, controls) = mpsc::channel();
        let (reported, mut reports) = tokio::sync::mpsc::unbounded_channel();
        let mut normal_speed = Kept::default();
        play(
            &recording(),
            &mut normal_speed,
            &controls,
            &normal(),
            &reported,
            None,
        )
        .unwrap();
        while reports.try_recv().is_ok() {}
        let tuning = Tuning::new(VoiceTuning {
            speed: 2.0,
            ..VoiceTuning::default()
        });
        let mut fast = Kept::default();
        assert!(play(&recording(), &mut fast, &controls, &tuning, &reported, None).unwrap());
        // Half the frames, at the same pitch.
        let seconds = fast.0.len() as f32 / 2.0 / RATE as f32;
        assert!((seconds - 1.0).abs() < 0.1, "played {seconds} s");
        let (pitch, was) = (crossings(&fast.0), crossings(&normal_speed.0));
        assert!(
            (pitch / was - 1.0).abs() < 0.1,
            "{pitch} crossings a second, not {was}"
        );
        // The time it tells is the recording's.
        let last = std::iter::from_fn(|| reports.try_recv().ok())
            .filter_map(|report| match report {
                Report::Position(at) => Some(at),
                _ => None,
            })
            .last();
        assert!(last.is_some_and(|at| at >= 1750), "{last:?}");

        tuning.set(VoiceTuning {
            speed: 1.5,
            volume: 0.5,
            muted: true,
        });
        let mut silent = Kept::default();
        assert!(
            play(
                &recording(),
                &mut silent,
                &controls,
                &tuning,
                &reported,
                None
            )
            .unwrap()
        );
        assert!(!silent.0.is_empty());
        assert!(silent.0.iter().all(|sample| *sample == 0));
    }
}
