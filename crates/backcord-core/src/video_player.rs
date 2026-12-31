//! Plays a video file in the stream worker ([`crate::stream_worker::Job::Play`]),
//! so FFmpeg reads files people sent outside BACKCORD's window, and its memory
//! goes when playing stops. The file may still be downloading, in any order
//! ([`crate::playback`]): a read waits for the bytes it needs, and reports
//! where it waits, so the download can go there.
//!
//! Three threads share one [`State`]: the decoder fills queues of pictures
//! and sound, a few hundred milliseconds ahead; the sound thread plays the
//! sound on PulseAudio, matched to the clock, and hands it to a screen
//! BACKCORD shares ([`crate::stream_media`]); and the job's own thread shows
//! each picture when the clock reaches it, takes BACKCORD's controls and reports
//! back. The clock is the system's, held while there's nothing to play, as
//! when the download falls behind.

use std::{
    collections::VecDeque,
    fs::File,
    io::{Read, Seek, SeekFrom},
    sync::{
        Arc, Condvar, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
        mpsc as channel,
    },
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use tokio::sync::mpsc::UnboundedSender;

use crate::{
    audio_io::LastingOutput,
    decode::CardFunctions,
    frames::Writer,
    stream_media::{Lane, Mix},
    stream_worker::{Control, Report},
    video::{Next, Source, Unplayable, Video, fit},
    voice_message::Tempo,
};

/// What the sound plays at: 48 kHz stereo, as BACKCORD's other sound does.
const RATE: u32 = 48_000;
const CHANNELS: usize = 2;
/// How far ahead the decoder fills its queues.
const QUEUED_PICTURES: usize = 8;
const QUEUED_SOUND_MS: u64 = 2_000;
/// How far ahead the decoder keeps sound while the pictures' queue is full.
const SOUND_AHEAD_MS: u64 = 500;
/// How long a paused video sleeps once all of it rests: a control wakes it at
/// once, and so does the job's end, which lets go of the controls' sender.
const SETTLED: Duration = Duration::from_secs(1);
/// How far sound may stray from the clock before it's skipped or waited for.
const SOUND_SLACK_MS: u64 = 80;
/// How long the clock waits for the speakers to open before the video
/// plays on without them; their sound joins once they do.
const SPEAKERS_WAIT: Duration = Duration::from_secs(1);
/// A picture this far behind the clock isn't drawn, up to this many in a row,
/// so a machine that can't keep up spends its time decoding on.
const LATE_MS: u64 = 100;
const MOST_LATE: u32 = 3;
/// Moves this close together are a drag along the video: each shows the
/// keyframe before it at once, while the picture itself is decoded.
const DRAG: Duration = Duration::from_millis(300);
/// What the person reads when the file can't be downloaded.
const NOT_DOWNLOADED: &str = "BACKCORD couldn't download this video.";
/// The slowest and fastest it plays.
const MIN_SPEED: f32 = 0.25;
const MAX_SPEED: f32 = 4.0;

/// A file BACKCORD is still downloading, perhaps out of order: reading reads
/// only the bytes BACKCORD said arrived, and waits for the rest.
pub(crate) struct Download {
    file: File,
    /// Where the next read starts, as the file's own position is.
    at: u64,
    progress: Arc<Progress>,
    /// Set when a read should give up: BACKCORD stops or moves elsewhere.
    interrupt: Arc<AtomicBool>,
}

impl Download {
    pub(crate) fn open(
        path: &std::path::Path,
        progress: Arc<Progress>,
        interrupt: Arc<AtomicBool>,
    ) -> Result<Self> {
        Ok(Self {
            file: File::open(path).context("could not open the file")?,
            at: 0,
            progress,
            interrupt,
        })
    }
}

/// Which bytes of a file are there: sorted, separate, half-open ranges.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Ranges(Vec<(u64, u64)>);

impl Ranges {
    /// Adds the bytes from `from` up to `to`, joining the ranges they touch.
    pub(crate) fn add(&mut self, from: u64, to: u64) {
        if from >= to {
            return;
        }
        // The first range that ends at or after `from`, and the first that
        // starts after `to`: those between join the new one.
        let first = self.0.partition_point(|&(_, end)| end < from);
        let last = self.0.partition_point(|&(start, _)| start <= to);
        let joined = self.0[first..last]
            .iter()
            .fold((from, to), |(from, to), &(start, end)| {
                (from.min(start), to.max(end))
            });
        self.0.splice(first..last, [joined]);
    }

    /// Each range, in order.
    pub(crate) fn iter(&self) -> impl Iterator<Item = (u64, u64)> + '_ {
        self.0.iter().copied()
    }

    /// How many bytes are there in all.
    pub(crate) fn bytes(&self) -> u64 {
        self.iter().map(|(from, to)| to - from).sum()
    }

    /// How many bytes from `at` are there in a row.
    pub(crate) fn run(&self, at: u64) -> u64 {
        let index = self.0.partition_point(|&(_, end)| end <= at);
        match self.0.get(index) {
            Some(&(start, end)) if start <= at => end - at,
            _ => 0,
        }
    }

    /// The first byte from `at` that isn't there, and the next one that is
    /// after it, if any.
    pub(crate) fn gap(&self, at: u64) -> (u64, Option<u64>) {
        let from = at + self.run(at);
        let next = self.0.partition_point(|&(start, _)| start <= from);
        (from, self.0.get(next).map(|&(start, _)| start))
    }
}

/// How a download is going, which BACKCORD tells the worker.
#[derive(Default)]
pub struct Progress {
    state: Mutex<Arrival>,
    arrived: Condvar,
    /// Told the byte a read waits for as it starts to, by a player in the
    /// download's own process.
    ask: Option<UnboundedSender<u64>>,
}

#[derive(Default)]
struct Arrival {
    ranges: Ranges,
    /// The file's size, once known.
    size: Option<u64>,
    failed: bool,
    /// The byte a read waits for, and the one last reported, so each wait
    /// is reported once.
    needed: Option<u64>,
    reported: Option<u64>,
}

impl Progress {
    fn new(size: Option<u64>) -> Self {
        Self {
            state: Mutex::new(Arrival {
                size,
                ..Arrival::default()
            }),
            arrived: Condvar::new(),
            ask: None,
        }
    }

    /// As [`Self::new`], telling `ask` where reads wait.
    pub(crate) fn asking(size: Option<u64>, ask: UnboundedSender<u64>) -> Self {
        Self {
            ask: Some(ask),
            ..Self::new(size)
        }
    }

    /// The progress of a file that's all there.
    pub(crate) fn whole(size: u64) -> Self {
        let progress = Self::new(Some(size));
        progress.downloaded(size);
        progress
    }

    /// Takes what the download says of the file.
    pub(crate) fn hear(&self, control: &Control) {
        match *control {
            Control::Arrived { from, to, size } => self.arrived(from, to, size),
            Control::Downloaded { size: Some(size) } => self.downloaded(size),
            Control::Downloaded { size: None } => self.failed(),
            _ => {}
        }
    }

    /// Whether the download failed.
    pub(crate) fn has_failed(&self) -> bool {
        self.lock().failed
    }

    fn lock(&self) -> MutexGuard<'_, Arrival> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn arrived(&self, from: u64, to: u64, size: Option<u64>) {
        let mut state = self.lock();
        state.ranges.add(from, to);
        state.size = state.size.or(size);
        self.arrived.notify_all();
    }

    fn downloaded(&self, size: u64) {
        self.arrived(0, size, Some(size));
    }

    fn failed(&self) {
        self.lock().failed = true;
        self.arrived.notify_all();
    }

    /// The byte a read waits for, once for each wait.
    fn needed(&self) -> Option<u64> {
        let mut state = self.lock();
        let needed = state.needed.filter(|at| state.reported != Some(*at))?;
        state.reported = Some(needed);
        Some(needed)
    }
}

impl Read for Download {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        let mut state = self.progress.lock();
        loop {
            let run = state.ranges.run(self.at);
            if run > 0 {
                // A wait that's over is reported again when it comes back.
                state.needed = None;
                state.reported = None;
                drop(state);
                let wanted = buffer.len().min(usize::try_from(run).unwrap_or(usize::MAX));
                let read = self.file.read(&mut buffer[..wanted])?;
                self.at += read as u64;
                return Ok(read);
            }
            if state.size.is_some_and(|size| self.at >= size) {
                return Ok(0);
            }
            if state.failed {
                return Err(std::io::Error::other("the download failed"));
            }
            if self.interrupt.load(Ordering::Relaxed) {
                return Err(std::io::ErrorKind::Interrupted.into());
            }
            state.needed = Some(self.at);
            if let Some(ask) = &self.progress.ask
                && state.reported != Some(self.at)
            {
                state.reported = Some(self.at);
                let _ = ask.send(self.at);
            }
            state = self
                .progress
                .arrived
                .wait_timeout(state, Duration::from_millis(20))
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .0;
        }
    }
}

impl Seek for Download {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let to = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
            SeekFrom::End(by) => self
                .size()
                .ok_or(std::io::ErrorKind::Unsupported)?
                .checked_add_signed(by),
        }
        .ok_or(std::io::ErrorKind::InvalidInput)?;
        self.at = self.file.seek(SeekFrom::Start(to))?;
        Ok(self.at)
    }
}

impl Source for Download {
    fn size(&mut self) -> Option<u64> {
        self.progress.lock().size
    }
}

/// The time in the video, which runs while it plays, `speed` times as
/// fast as the system's.
#[derive(Clone, Copy)]
struct Clock {
    at_ms: u64,
    since: Option<Instant>,
    speed: f64,
}

impl Clock {
    fn now(&self) -> u64 {
        self.at_ms
            + self.since.map_or(0, |since| {
                (since.elapsed().as_secs_f64() * self.speed * 1000.0) as u64
            })
    }

    /// Runs on from now at `speed`.
    fn set_speed(&mut self, speed: f64) {
        self.at_ms = self.now();
        if self.since.is_some() {
            self.since = Some(Instant::now());
        }
        self.speed = speed;
    }

    fn run(&mut self, running: bool) {
        if running != self.since.is_some() {
            self.at_ms = self.now();
            self.since = running.then(Instant::now);
        }
    }

    fn set(&mut self, at_ms: u64) {
        self.at_ms = at_ms;
        if self.since.is_some() {
            self.since = Some(Instant::now());
        }
    }
}

struct Picture {
    time: u64,
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

/// Sound at [`RATE`] in [`CHANNELS`], from `time`; `at` frames of it played.
struct Sound {
    time: u64,
    samples: Vec<f32>,
    at: usize,
}

impl Sound {
    /// When its next frame plays.
    fn next_time(&self) -> u64 {
        self.time + (self.at / CHANNELS) as u64 * 1000 / u64::from(RATE)
    }

    fn frames_left(&self) -> usize {
        (self.samples.len() - self.at) / CHANNELS
    }
}

/// What the file is, once the decoder opened it.
struct Opened {
    duration_ms: Option<u64>,
    width: u32,
    height: u32,
    sound: bool,
}

struct State {
    /// Bumped by each move, so what was queued before it goes.
    generation: u64,
    pictures: VecDeque<Picture>,
    /// The pixels of a picture shown, for the next one decoded: 8 MB at
    /// 1080p, which the system would else hand out and clear for each.
    spare: Option<Vec<u8>>,
    sound: VecDeque<Sound>,
    /// Frames of sound queued.
    sound_frames: usize,
    /// The decoder reached the end of the file.
    ended: bool,
    /// The picture showing is the last one, drawn again at another size:
    /// Play starts over, as it does at the end.
    at_end: bool,
    /// No speakers opened: the video plays on without its sound.
    sound_lost: bool,
    /// The speakers are opening: the clock waits for them until then.
    speakers_opening: Option<Instant>,
    /// A move the decoder hasn't made yet.
    seek: Option<u64>,
    /// The decoder waits for room, or for a move: it reads nothing, asks the
    /// download for nothing and can't fail. Whether it would read on to the
    /// sound of the pictures it has ([`reads`]).
    resting: Option<bool>,
    /// After a move, the next picture shows even while paused.
    show_next: bool,
    /// When the person last moved, and whether they're dragging along the
    /// video, with no keyframe shown for this move yet.
    moved: Option<Instant>,
    dragging: bool,
    /// That keyframe, to show until the picture moved to comes.
    glimpse: Option<Picture>,
    /// The largest pictures are drawn.
    size: (u32, u32),
    /// When the picture showing shows in the file.
    shown: Option<u64>,
    playing: bool,
    clock: Clock,
    volume: f32,
    /// The speakers chosen since, for its sound to move to.
    speakers: Option<Option<String>>,
    /// The lanes of a screen BACKCORD shares, which its sound goes to too.
    media: Option<Arc<Mix>>,
    stop: bool,
    opened: Option<Opened>,
    failed: Option<String>,
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    interrupt: Arc<AtomicBool>,
}

impl Shared {
    fn new(size: (u32, u32), volume: f32, interrupt: Arc<AtomicBool>) -> Self {
        Self {
            state: Mutex::new(State {
                generation: 0,
                pictures: VecDeque::new(),
                spare: None,
                sound: VecDeque::new(),
                sound_frames: 0,
                ended: false,
                at_end: false,
                sound_lost: false,
                speakers_opening: None,
                seek: None,
                resting: None,
                show_next: true,
                moved: None,
                dragging: false,
                glimpse: None,
                size,
                shown: None,
                playing: true,
                clock: Clock {
                    at_ms: 0,
                    since: None,
                    speed: 1.0,
                },
                volume,
                speakers: None,
                media: None,
                stop: false,
                opened: None,
                failed: None,
            }),
            changed: Condvar::new(),
            interrupt,
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// What the job needs besides its file.
pub struct Playing {
    pub path: std::path::PathBuf,
    /// The file's size, when BACKCORD knows it before it's downloaded.
    pub size: Option<u64>,
    /// Pictures are drawn to fit this.
    pub width: u32,
    pub height: u32,
    /// Whether to play its sound, on these speakers or the default ones.
    pub sound: bool,
    pub speakers: Option<String>,
    pub volume: f32,
    /// Where its sound goes to a screen BACKCORD shares, while it does
    /// ([`crate::stream_media`]).
    pub media: Option<std::path::PathBuf>,
    /// Whether the graphics card may decode it.
    pub hardware: bool,
}

/// Plays the video until BACKCORD stops it, reporting what it does.
pub fn play(
    job: Playing,
    mut writer: Writer,
    controls: channel::Receiver<Control>,
    stop: &AtomicBool,
    report: &mut dyn FnMut(Report),
) -> Result<()> {
    let progress = Arc::new(Progress::new(job.size));
    let interrupt = Arc::new(AtomicBool::new(false));
    let download = Download::open(&job.path, progress.clone(), interrupt.clone())?;
    let shared = Arc::new(Shared::new((job.width, job.height), job.volume, interrupt));
    shared.lock().media = job.media.as_deref().and_then(open_media);
    // The speakers open while the file does: the first picture shows as
    // soon as it's decoded, and the clock waits for the speakers, a while.
    if job.sound {
        shared.lock().speakers_opening = Some(Instant::now() + SPEAKERS_WAIT);
    }
    let decoder = {
        let shared = shared.clone();
        let sound = job.sound;
        let cards = crate::decode::cards_for_files(job.hardware);
        std::thread::Builder::new()
            .name("backcord-video-decoder".into())
            .spawn(move || decode(download, sound, cards, &shared))
            .context("could not start decoding the video")?
    };
    let speaker = if job.sound {
        let shared = shared.clone();
        let speakers = job.speakers;
        Some(
            std::thread::Builder::new()
                .name("backcord-video-sound".into())
                .spawn(move || {
                    // About 100 ms queued: enough to ride out a busy moment.
                    let output = LastingOutput::<f32>::open(
                        speakers.as_deref(),
                        "Video",
                        RATE,
                        CHANNELS as u16,
                        Some(Duration::from_millis(100)),
                    )
                    .context("could not open the speakers");
                    shared.lock().speakers_opening = None;
                    shared.changed.notify_all();
                    match output {
                        Ok(output) => play_sound(output, &shared),
                        Err(error) => {
                            tracing::warn!(
                                error = format!("{error:#}"),
                                "playing the video silently"
                            );
                            lose_sound(&shared);
                        }
                    }
                })
                .context("could not start the video's sound")?,
        )
    } else {
        None
    };
    let result = show(&shared, &mut writer, &controls, &progress, stop, report);
    shared.lock().stop = true;
    shared.interrupt.store(true, Ordering::Relaxed);
    shared.changed.notify_all();
    let _ = decoder.join();
    if let Some(speaker) = speaker {
        let _ = speaker.join();
    }
    result
}

/// The job's own thread: shows pictures as the clock reaches them and takes
/// BACKCORD's controls, until it stops.
fn show(
    shared: &Shared,
    writer: &mut Writer,
    controls: &channel::Receiver<Control>,
    progress: &Progress,
    stop: &AtomicBool,
    report: &mut dyn FnMut(Report),
) -> Result<()> {
    let mut opened = false;
    let mut finished = false;
    // What plays ran out as it played: the clock waits for enough to play on
    // without stopping again at once. A move starts afresh.
    let mut starved = false;
    let mut generation = 0;
    // Held while it plays: Windows' usual 15.6 ms timer shows pictures late.
    let mut speed = None;
    while !stop.load(Ordering::Relaxed) {
        let wait = {
            let state = shared.lock();
            match state.pictures.front() {
                // Paused, the picture moved to still shows as soon as it comes.
                _ if !state.playing && (!state.show_next || state.ended) => {
                    if opened && settled(&state) {
                        SETTLED
                    } else {
                        Duration::from_millis(100)
                    }
                }
                Some(picture) => Duration::from_millis(
                    picture.time.saturating_sub(state.clock.now()).clamp(1, 20),
                ),
                None => Duration::from_millis(10),
            }
        };
        match controls.recv_timeout(wait) {
            Ok(control) => {
                finished &= !matches!(control, Control::Seek(_) | Control::Play);
                take(shared, progress, control);
            }
            Err(channel::RecvTimeoutError::Timeout) => {}
            Err(channel::RecvTimeoutError::Disconnected) => break,
        }
        let mut state = shared.lock();
        if let Some(error) = state.failed.take() {
            anyhow::bail!(error);
        }
        if let Some(at) = progress.needed() {
            report(Report::Needs { at });
        }
        if !opened && let Some(file) = &state.opened {
            opened = true;
            report(Report::Opened {
                duration_ms: file.duration_ms,
                width: file.width,
                height: file.height,
                sound: file.sound,
            });
        }
        // Speakers slow to open: what they'd have played by now goes, or the
        // sound queued would fill up, stop the decoder and hold the clock.
        if state
            .speakers_opening
            .is_some_and(|until| Instant::now() >= until)
            && drop_passed(&mut state)
        {
            shared.changed.notify_all();
        }
        // The clock waits while there's nothing to play.
        let now = state.clock.now();
        let empty = state.pictures.is_empty()
            && !state.ended
            && !state.sound.iter().any(|sound| sound.next_time() >= now);
        let moved = std::mem::replace(&mut generation, state.generation) != state.generation;
        starved = !moved
            && if empty {
                starved || state.clock.since.is_some()
            } else {
                starved && !refilled(&state)
            };
        let waiting = empty
            || starved
            || state
                .speakers_opening
                .is_some_and(|until| Instant::now() < until);
        let running = state.playing && !waiting;
        state.clock.run(running);
        let now = state.clock.now();
        if let Some(picture) = state.glimpse.take()
            && state.pictures.is_empty()
            && writer.fits(picture.width, picture.height)
        {
            writer.write_timed(picture.width, picture.height, picture.time, |pixels| {
                pixels.copy_from_slice(&picture.rgba);
            });
        }
        let mut shown = false;
        while let Some(picture) = state.pictures.front() {
            let due = state.show_next || (state.playing && picture.time <= now);
            if !due {
                break;
            }
            // A picture whose successor is due too came too late to show.
            let late =
                !state.show_next && state.pictures.get(1).is_some_and(|next| next.time <= now);
            let picture = state.pictures.pop_front().expect("a picture");
            shown = true;
            if !late && writer.fits(picture.width, picture.height) {
                state.show_next = false;
                state.shown = Some(picture.time);
                writer.write_timed(picture.width, picture.height, picture.time, |pixels| {
                    pixels.copy_from_slice(&picture.rgba);
                });
            }
            // Nothing more is drawn once the file ended.
            state.spare = (!state.ended).then_some(picture.rgba);
        }
        if shown {
            shared.changed.notify_all();
        }
        if played_out(&state) && state.playing {
            state.playing = false;
            state.clock.run(false);
            shared.changed.notify_all();
            if !finished {
                finished = true;
                report(Report::Finished);
            }
        }
        drop(state);
        if running != speed.is_some() {
            speed = running.then(crate::audio_io::FullSpeed::hold);
        }
    }
    Ok(())
}

/// Applies one of BACKCORD's controls.
fn take(shared: &Shared, progress: &Progress, control: Control) {
    let mut state = shared.lock();
    match control {
        Control::Play => {
            if state.at_end || played_out(&state) {
                move_to(shared, &mut state, 0);
            }
            state.playing = true;
        }
        Control::Pause => {
            state.playing = false;
            state.clock.run(false);
        }
        Control::Seek(time_ms) => {
            move_to(shared, &mut state, time_ms);
            let before = state.moved.replace(Instant::now());
            state.dragging = before.is_some_and(|before| before.elapsed() < DRAG);
        }
        Control::Speed(speed) => state
            .clock
            .set_speed(f64::from(speed.clamp(MIN_SPEED, MAX_SPEED))),
        Control::Volume(volume) => state.volume = volume,
        Control::Speakers(speakers) => state.speakers = Some(speakers),
        Control::Media(path) => state.media = path.as_deref().and_then(open_media),
        Control::Size { width, height } => {
            if state.size != (width, height) {
                state.size = (width, height);
                // A still picture is drawn again at the new size. Playing,
                // the next pictures come at it: moving back to the one
                // showing would decode again from the keyframe before it on
                // each change, holding the video while the window resizes.
                if let Some(shown) = state.shown.filter(|_| !state.playing || state.ended) {
                    let at_end = state.at_end || played_out(&state);
                    move_to(shared, &mut state, shown);
                    state.at_end = at_end;
                }
            }
        }
        Control::Arrived { .. } | Control::Downloaded { .. } => progress.hear(&control),
        Control::Send(_)
        | Control::Switch(_)
        | Control::Quality { .. }
        | Control::Blur(_)
        | Control::Hold(_)
        | Control::View(_)
        | Control::Board(_)
        | Control::Areas(_)
        | Control::Camera(_)
        | Control::Ink(_)
        | Control::Sound(_)
        | Control::Eyes(_)
        | Control::Limit { .. }
        | Control::Lower(_)
        | Control::Freeze(_)
        | Control::ClipLength(_)
        | Control::ClipWith { .. }
        | Control::Clip(_) => {}
    }
    shared.changed.notify_all();
}

/// Drops the queued sound that ends before the clock; whether any went.
fn drop_passed(state: &mut State) -> bool {
    let now = state.clock.now();
    let mut dropped = false;
    while let Some(sound) = state.sound.front() {
        let frames = sound.frames_left();
        if sound.next_time() + frames as u64 * 1000 / u64::from(RATE) >= now {
            break;
        }
        state.sound_frames = state.sound_frames.saturating_sub(frames);
        state.sound.pop_front();
        dropped = true;
    }
    dropped
}

/// Whether the decoder has more to read, and if so sound alone: it reads on
/// to sound that trails its pictures in the file (`sound_on`).
fn reads(state: &State, sound_on: bool) -> Option<bool> {
    let sound_ms = state.sound_frames as u64 * 1000 / u64::from(RATE);
    if state.ended || sound_ms >= QUEUED_SOUND_MS {
        return None;
    }
    if state.pictures.len() < QUEUED_PICTURES {
        return Some(false);
    }
    (sound_on && sound_ms < SOUND_AHEAD_MS).then_some(true)
}

/// Whether a paused video has nothing left to do or to tell until a control
/// comes: the decoder waits, and not for what it has only just been given.
fn settled(state: &State) -> bool {
    let waits = |sound_on| state.seek.is_none() && reads(state, sound_on).is_none();
    state.resting.is_some_and(waits)
        && state.failed.is_none()
        && state.speakers_opening.is_none()
        && state.glimpse.is_none()
        && (!state.show_next || state.pictures.is_empty())
}

/// Whether enough is queued to play on after it ran out: all the decoder keeps
/// ahead, or half a second of sound with a picture.
fn refilled(state: &State) -> bool {
    let sound_ms = state.sound_frames as u64 * 1000 / u64::from(RATE);
    state.ended
        || state.pictures.len() >= QUEUED_PICTURES
        || sound_ms >= QUEUED_SOUND_MS
        || (sound_ms >= SOUND_AHEAD_MS && !state.pictures.is_empty())
}

/// Whether the video has played to its end, with nothing left to show or
/// hear.
fn played_out(state: &State) -> bool {
    state.ended && state.pictures.is_empty() && state.sound.is_empty()
}

/// Moves to `time_ms`: what's queued goes, and the decoder starts again from
/// the keyframe before it.
fn move_to(shared: &Shared, state: &mut State, time_ms: u64) {
    state.generation += 1;
    state.seek = Some(time_ms);
    state.pictures.clear();
    state.sound.clear();
    state.sound_frames = 0;
    state.ended = false;
    state.at_end = false;
    state.show_next = true;
    state.dragging = false;
    state.clock.set(time_ms);
    // A read in progress gives way to the move; while the video still opens
    // its reads aren't interrupted, which would fail the open, and the
    // move is taken once it's open.
    if state.opened.is_some() {
        shared.interrupt.store(true, Ordering::Relaxed);
    }
}

/// The decoder's thread: opens the file, then keeps the queues filled.
fn decode(download: Download, sound: bool, cards: Option<&'static CardFunctions>, shared: &Shared) {
    let progress = download.progress.clone();
    let mut video = match Video::open_on(download, sound, cards) {
        Ok(video) => video,
        Err(why) => {
            let mut state = shared.lock();
            // A download that failed isn't the file's fault.
            if progress.has_failed() {
                state.failed = Some(NOT_DOWNLOADED.to_owned());
            } else if !state.stop {
                tracing::info!(?why, "a video can't play");
                state.failed = Some(why.to_string());
            }
            return;
        }
    };
    // Whether any picture came since it opened: an error before one means
    // the video can't play, rather than that it ended early.
    let mut any_picture = false;
    let mut resampler = video
        .sound
        .map(|(rate, channels)| Resampler::new(rate, channels));
    shared.lock().opened = Some(Opened {
        duration_ms: video.duration_ms,
        width: video.width,
        height: video.height,
        sound: resampler.is_some(),
    });
    // Pictures and sound before a move's time are decoded, not shown.
    let mut skip_until = 0;
    let mut sound_until = 0;
    let mut last_picture = 0;
    // Since the last move, the last picture skipped, and whether one came
    // to show.
    let mut skipped = None;
    let mut queued = false;
    // Reading on to sound held back all the pictures it may; it goes on
    // once some are taken.
    let mut held = false;
    // Pictures in a row too late to draw.
    let mut late = 0;
    loop {
        let (generation, size, sound_only) = {
            let mut state = shared.lock();
            let sound_only = loop {
                if state.stop {
                    return;
                }
                if let Some(time_ms) = state.seek.take() {
                    // Under the lock: a stop or another move asked for from
                    // here on interrupts again, and isn't cleared.
                    shared.interrupt.store(false, Ordering::Relaxed);
                    drop(state);
                    if let Err(error) = video.seek(time_ms) {
                        tracing::debug!(
                            error = format!("{error:#}"),
                            "could not move in the video"
                        );
                    }
                    if let Some(resampler) = resampler.as_mut() {
                        resampler.reset();
                    }
                    skip_until = time_ms;
                    sound_until = time_ms;
                    skipped = None;
                    queued = false;
                    held = false;
                    state = shared.lock();
                    continue;
                }
                let sound_on = resampler.is_some() && !held;
                if let Some(sound_only) = reads(&state, sound_on) {
                    break sound_only;
                }
                state.resting = Some(sound_on);
                state = shared
                    .changed
                    .wait(state)
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                state.resting = None;
            };
            (state.generation, state.size, sound_only)
        };
        let next = if sound_only {
            match video.decode_sound() {
                Ok(Some(time)) => Ok(Next::Sound(time)),
                Ok(None) => {
                    held = true;
                    continue;
                }
                Err(error) => Err(error),
            }
        } else {
            held = false;
            let (width, height) = fit(video.width, video.height, size.0, size.1);
            video.shown_at(width, height);
            video.decode()
        };
        // The keyframe a move starts from.
        let first = !queued && skipped.is_none() && matches!(next, Ok(Next::Picture(_)));
        let mut state = shared.lock();
        if state.generation != generation || state.seek.is_some() {
            // A drag moved on meanwhile. It still shows, or a drag faster
            // than the decoder would show nothing till it stops.
            if first && state.dragging {
                drop(state);
                glimpse(&mut video, size, shared);
            }
            continue;
        }
        match next {
            Ok(Next::Picture(time)) => {
                let time = time.unwrap_or(last_picture + 40);
                last_picture = time;
                if time < skip_until {
                    skipped = Some(time);
                    if first && std::mem::take(&mut state.dragging) {
                        drop(state);
                        glimpse(&mut video, size, shared);
                    }
                    continue;
                }
                queued = true;
                any_picture = true;
                if late < MOST_LATE
                    && state.playing
                    && !state.show_next
                    && state.clock.since.is_some()
                    && time + LATE_MS < state.clock.now()
                {
                    late += 1;
                    continue;
                }
                late = 0;
                let spare = state.spare.take();
                drop(state);
                let (width, height) = fit(video.width, video.height, size.0, size.1);
                // The picture covers all of it, whatever it held.
                let bytes = width as usize * height as usize * 4;
                let mut rgba = spare
                    .filter(|spare| spare.len() == bytes)
                    .unwrap_or_else(|| vec![0; bytes]);
                if let Err(error) = video.picture(&mut rgba, width, height) {
                    tracing::debug!(
                        error = format!("{error:#}"),
                        "could not draw a video picture"
                    );
                    continue;
                }
                let mut state = shared.lock();
                if state.generation == generation {
                    state.pictures.push_back(Picture {
                        time,
                        width,
                        height,
                        rgba,
                    });
                }
            }
            Ok(Next::Sound(time)) => {
                if state.sound_lost {
                    resampler = None;
                }
                let Some(resampler) = resampler.as_mut() else {
                    continue;
                };
                let sound = video.sound();
                resampler.follow(sound.rate, sound.channels);
                let samples = resampler.run(sound.samples);
                let time = time.unwrap_or_else(|| {
                    state.sound.back().map_or(sound_until, |sound| {
                        sound.time
                            + sound.samples.len() as u64 / CHANNELS as u64 * 1000 / u64::from(RATE)
                    })
                });
                let length = samples.len() / CHANNELS;
                let end = time + length as u64 * 1000 / u64::from(RATE);
                if length == 0 || end <= sound_until {
                    continue;
                }
                state.sound_frames += length;
                state.sound.push_back(Sound {
                    time,
                    samples,
                    at: 0,
                });
            }
            // A move past the last picture shows the last one.
            Ok(Next::End) if !queued && skipped.is_some() => state.seek = skipped.take(),
            Ok(Next::End) => state.ended = true,
            // A read a move or stop interrupted; the loop takes the move.
            Err(_) if shared.interrupt.load(Ordering::Relaxed) => {}
            Err(error) => {
                tracing::debug!(error = format!("{error:#}"), "the video stopped decoding");
                if progress.has_failed() {
                    state.failed = Some(NOT_DOWNLOADED.to_owned());
                } else if !any_picture {
                    let why = error
                        .downcast_ref::<Unplayable>()
                        .cloned()
                        .unwrap_or_else(|| Unplayable::DecodeFailed(video.codec.clone()));
                    state.failed = Some(why.to_string());
                }
                state.ended = true;
            }
        }
    }
}

/// Has the picture `video` decoded last show until the one moved to does.
fn glimpse(video: &mut Video<'_>, size: (u32, u32), shared: &Shared) {
    let (width, height) = fit(video.width, video.height, size.0, size.1);
    let mut rgba = vec![0; width as usize * height as usize * 4];
    if video.picture(&mut rgba, width, height).is_err() {
        return;
    }
    let mut state = shared.lock();
    state.glimpse = state.show_next.then(|| Picture {
        // Where the person moved to, which the seek bar follows.
        time: state.clock.now(),
        width,
        height,
        rgba,
    });
    drop(state);
    shared.changed.notify_all();
}

/// The lanes of a screen BACKCORD shares at `path`, for the video's sound.
fn open_media(path: &std::path::Path) -> Option<Arc<Mix>> {
    Mix::open(path)
        .inspect_err(|error| {
            tracing::warn!(
                error = format!("{error:#}"),
                "the video's sound won't reach the shared screen"
            );
        })
        .ok()
        .map(Arc::new)
}

/// The sound thread: plays queued sound when the clock reaches it; at
/// another speed, stretched to it at the same pitch ([`Tempo`]). Speakers
/// that go away, such as headphones, leave it playing on the default ones.
fn play_sound(mut output: LastingOutput<f32>, shared: &Shared) {
    // 10 ms at a time.
    let frames = RATE as usize / 100;
    let mut generation = None;
    let mut flushed = true;
    let mut rested = true;
    let mut chunk = Vec::with_capacity(frames * CHANNELS);
    // At another speed: the sound taken at the clock, what the stretcher
    // made of it not yet played, and the stretcher with its speed.
    let mut taken = Vec::new();
    let mut stretched: Vec<[f32; 2]> = Vec::new();
    let mut tempo: Option<(Tempo, f64)> = None;
    loop {
        let latency = output.latency().as_millis() as u64;
        let mut state = shared.lock();
        if state.stop {
            return;
        }
        if let Some(speakers) = state.speakers.take() {
            drop(state);
            // It goes on there from the clock.
            output.flush();
            output.switch(speakers);
            continue;
        }
        let same = generation == Some(state.generation);
        if !state.playing || state.clock.since.is_none() || !same {
            generation = Some(state.generation);
            tempo = None;
            stretched.clear();
            if !flushed {
                // Played to its end, the last of it is still to be heard.
                let ended = same && !state.playing && played_out(&state);
                drop(state);
                if ended {
                    output.drain();
                } else {
                    output.flush();
                }
                flushed = true;
                continue;
            }
            if !state.playing && !rested {
                drop(state);
                output.rest();
                rested = true;
                continue;
            }
            if !state.playing {
                drop(rest(shared, state));
                continue;
            }
            if state.clock.since.is_none() {
                let _ = shared
                    .changed
                    .wait_timeout(state, Duration::from_millis(100));
                continue;
            }
        }
        flushed = false;
        rested = false;
        let speed = state.clock.speed;
        // What's written now is heard after the speakers' latency, which
        // stands for more or less of the video at another speed.
        let target = state.clock.now() + (latency as f64 * speed) as u64;
        if speed == 1.0 {
            tempo = None;
            stretched.clear();
            take_sound(&mut state, target, frames, &mut chunk);
        } else {
            if tempo.as_ref().is_none_or(|(_, was)| *was != speed) {
                tempo = Some((Tempo::new(), speed));
            }
            let (stretcher, _) = tempo.as_mut().expect("a stretcher");
            // 10 ms of the video at this speed for each 10 ms played.
            let wanted = ((frames as f64 * speed).round() as usize).max(1);
            let mut at = target;
            while stretched.len() < frames {
                take_sound(&mut state, at, wanted, &mut taken);
                stretcher.run(&taken, speed as f32, &mut stretched);
                at += wanted as u64 * 1000 / u64::from(RATE);
            }
            chunk.clear();
            chunk.extend(stretched.drain(..frames).flatten());
        }
        let volume = state.volume;
        let media = state.media.clone();
        drop(state);
        shared.changed.notify_all();
        if volume != 1.0 {
            for sample in &mut chunk {
                *sample *= volume;
            }
        }
        // A screen shared hears what the speakers do; silence it isn't sent.
        if let Some(media) = media.filter(|_| chunk.iter().any(|&sample| sample != 0.0)) {
            media.push(Lane::Video, chunk.iter().copied());
        }
        crate::music_level::hear(chunk.iter().copied());
        output.write(&chunk);
    }
}

/// Paused, or played to its end, the sound's thread sleeps until something
/// changes, with no look now and then: a paused video wakes it for nothing.
/// Whatever has it do something (Play, a move, other speakers, the end) is
/// changed under the lock, and told of after.
fn rest<'a>(shared: &'a Shared, state: MutexGuard<'a, State>) -> MutexGuard<'a, State> {
    shared
        .changed
        .wait(state)
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// No speakers opened: the sound queued goes and no more is decoded, so
/// the pictures, which wait on it, play on silently.
fn lose_sound(shared: &Shared) {
    let mut state = shared.lock();
    state.sound_lost = true;
    state.sound.clear();
    state.sound_frames = 0;
    drop(state);
    shared.changed.notify_all();
}

/// Takes `wanted` frames of queued sound into `chunk`, as it plays at
/// `target` in the video: sound behind it is skipped, and silence stands
/// for sound not due yet or not there.
fn take_sound(state: &mut State, target: u64, wanted: usize, chunk: &mut Vec<f32>) {
    chunk.clear();
    while chunk.len() < wanted * CHANNELS {
        let wanted = wanted - chunk.len() / CHANNELS;
        let Some(sound) = state.sound.front_mut() else {
            break;
        };
        let time = sound.next_time();
        if time + SOUND_SLACK_MS < target {
            // Behind the clock: skip to it.
            let behind = ((target - time) * u64::from(RATE) / 1000) as usize;
            let skipped = behind.min(sound.frames_left());
            sound.at += skipped * CHANNELS;
            state.sound_frames -= skipped;
        } else if time > target + SOUND_SLACK_MS {
            // Ahead of it: silence until it's due, which the end fills in.
            break;
        } else {
            let taken = wanted.min(sound.frames_left());
            chunk.extend_from_slice(&sound.samples[sound.at..sound.at + taken * CHANNELS]);
            sound.at += taken * CHANNELS;
            state.sound_frames -= taken;
        }
        if state
            .sound
            .front()
            .is_some_and(|sound| sound.frames_left() == 0)
        {
            state.sound.pop_front();
        }
    }
    // Nothing to play keeps the speakers fed, so their latency holds.
    chunk.resize(wanted * CHANNELS, 0.0);
}

/// How many input frames each side of an output frame it's made from, at the
/// rate of the slower of the two; and the places between two input frames the
/// filter is worked out for, the others mixed from the nearest two.
const SIDE: usize = 32;
const PHASES: usize = 256;
/// Where the filter cuts, of the highest pitch both rates hold: just under it,
/// so what's past it, which would fold back as noise, is gone.
const CUT: f64 = 0.95;
/// The shape of its Kaiser window: 80 dB down past the cut.
const KAISER: f64 = 8.0;

/// Input frames for each output frame of sound at `rate`. A file can say any
/// rate, up to billions, and the filter's size and the output's go with it:
/// past those sound has, it's taken as the nearest, and plays wrong rather than
/// fill the memory.
fn step(rate: u32) -> f64 {
    f64::from(rate.clamp(1_000, 768_000)) / f64::from(RATE)
}

/// Turns sound of any rate and channels into [`RATE`] stereo, through a
/// windowed sinc filter, which keeps music's treble where drawing lines between
/// the samples dulled it and added pitches of its own. Sound at [`RATE`]
/// passes as it is.
pub(crate) struct Resampler {
    channels: usize,
    /// Input frames for each output frame.
    step: f64,
    /// Input still needed, from the first frame the next output is made from.
    input: Vec<[f32; 2]>,
    /// Where the next output frame falls in `input`.
    position: f64,
    /// The filter at each of [`PHASES`] places and one more, a row each; made
    /// once it's needed.
    filter: Vec<f32>,
}

impl Resampler {
    pub(crate) fn new(rate: u32, channels: usize) -> Self {
        Self {
            channels,
            step: step(rate),
            input: Vec::new(),
            position: 0.0,
            filter: Vec::new(),
        }
    }

    pub(crate) fn reset(&mut self) {
        self.input.clear();
        self.position = 0.0;
    }

    /// Half the filter's length, in input frames.
    fn side(&self) -> usize {
        (SIDE as f64 * self.step.max(1.0)).ceil() as usize
    }

    /// The filter's rows, each `2 * side` weights that add to 1.
    fn made(&self, side: usize) -> Vec<f32> {
        let cut = CUT / self.step.max(1.0);
        let mut filter = Vec::with_capacity((PHASES + 1) * 2 * side);
        for phase in 0..=PHASES {
            let from = 1.0 - side as f64 - phase as f64 / PHASES as f64;
            let row: Vec<f64> = (0..2 * side)
                .map(|at| {
                    let away = from + at as f64;
                    let turn = std::f64::consts::PI * cut * away;
                    let sinc = if turn == 0.0 { 1.0 } else { turn.sin() / turn };
                    let across = away / side as f64;
                    sinc * bessel(KAISER * (1.0 - across * across).max(0.0).sqrt())
                })
                .collect();
            let sum: f64 = row.iter().sum();
            filter.extend(row.iter().map(|weight| (weight / sum) as f32));
        }
        filter
    }

    /// Takes sound at `rate` with `channels` from now on, as a file's
    /// decoder can change them partway.
    pub(crate) fn follow(&mut self, rate: u32, channels: usize) {
        let step = step(rate);
        if rate > 0 && step != self.step {
            self.step = step;
            self.filter.clear();
            self.reset();
        }
        if channels > 0 {
            self.channels = channels;
        }
    }

    pub(crate) fn run(&mut self, input: &[f32]) -> Vec<f32> {
        let mut frames = input.chunks_exact(self.channels.max(1)).map(stereo);
        if self.step == 1.0 {
            return frames.flatten().collect();
        }
        let side = self.side();
        if self.filter.is_empty() {
            self.filter = self.made(side);
        }
        if self.input.is_empty() {
            // At the start, the first frame stands in for those before it.
            let Some(first) = frames.next() else {
                return Vec::new();
            };
            self.input.resize(side + 1, first);
            self.position = side as f64;
        }
        self.input.extend(frames);
        let taps = 2 * side;
        let ready = (self.input.len() as f64 - self.position).max(0.0);
        let mut output = Vec::with_capacity((ready / self.step) as usize * 2 + 4);
        while self.position as usize + side < self.input.len() {
            let at = self.position as usize;
            let phase = (self.position - at as f64) * PHASES as f64;
            let row = phase as usize;
            let part = (phase - row as f64) as f32;
            let weights = self.filter[row * taps..(row + 2) * taps].split_at(taps);
            let (mut left, mut right) = (0.0, 0.0);
            for ((frame, one), next) in self.input[at + 1 - side..]
                .iter()
                .zip(weights.0)
                .zip(weights.1)
            {
                let weight = one + (next - one) * part;
                left += frame[0] * weight;
                right += frame[1] * weight;
            }
            output.extend([left, right]);
            self.position += self.step;
        }
        // What no output needs any more goes.
        let gone = (self.position as usize + 1 - side).min(self.input.len());
        self.input.drain(..gone);
        self.position -= gone as f64;
        output
    }
}

/// The modified Bessel function of the first kind, order 0, which a Kaiser
/// window is made from.
fn bessel(at: f64) -> f64 {
    let half = at / 2.0;
    let mut term = 1.0;
    let mut sum = 1.0;
    for order in 1..32 {
        term *= (half / f64::from(order)).powi(2);
        sum += term;
    }
    sum
}

/// One frame of any channels as stereo: surround's centre goes to both sides.
fn stereo(frame: &[f32]) -> [f32; 2] {
    match frame {
        [mono] => [*mono, *mono],
        [left, right] => [*left, *right],
        [left, right, centre, rest @ ..] => {
            let (back_left, back_right) = match rest {
                [_, back_left, back_right, ..] => (*back_left, *back_right),
                _ => (0.0, 0.0),
            };
            [
                (left + 0.7 * centre + 0.7 * back_left) * 0.6,
                (right + 0.7 * centre + 0.7 * back_right) * 0.6,
            ]
        }
        [] => [0.0, 0.0],
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn a_rate_no_sound_has_doesnt_fill_the_memory() {
        let mut fast = Resampler::new(i32::MAX as u32, 1);
        fast.run(&[0.5; 64]);
        assert!(fast.filter.len() < 1_000_000, "{}", fast.filter.len());
        let mut slow = Resampler::new(48_000, 1);
        slow.follow(1, 1);
        assert!(slow.run(&[0.5; 1024]).len() < 200_000);
        assert_eq!(step(48_000), 1.0);
    }

    #[test]
    fn resamples_to_48_khz_stereo() {
        // A tone at each rate, in uneven parts, comes out as the same tone at
        // 48 kHz, continuing across them, on both sides.
        for rate in [8_000u32, 24_000, 44_100, 96_000] {
            let turn = |at: usize, rate: u32| {
                (std::f64::consts::TAU * 1_000.0 * at as f64 / f64::from(rate)).sin() as f32
            };
            let input: Vec<f32> = (0..rate as usize / 5).map(|at| turn(at, rate)).collect();
            let mut resampler = Resampler::new(rate, 1);
            let mut output = Vec::new();
            for part in input.chunks(1_151) {
                output.extend(resampler.run(part));
            }
            let frames: Vec<&[f32]> = output.chunks_exact(2).collect();
            // All but the last few milliseconds, which wait for what follows.
            assert!(
                (9_300..=9_600).contains(&frames.len()),
                "{rate}: {}",
                frames.len()
            );
            for (at, frame) in frames.iter().enumerate().skip(400) {
                assert_eq!(frame[0], frame[1]);
                let wanted = turn(at, 48_000);
                assert!((frame[0] - wanted).abs() < 2e-3, "{rate} at {at}");
            }
        }
        // A pitch 48 kHz can't hold goes, rather than coming back as another.
        let shrill: Vec<f32> = (0..19_200)
            .map(|at| (std::f64::consts::TAU * 30_000.0 * f64::from(at) / 96_000.0).sin() as f32)
            .collect();
        let output = Resampler::new(96_000, 1).run(&shrill);
        assert!(output[1_000..].iter().all(|sample| sample.abs() < 2e-3));
        assert!(Resampler::new(44_100, 2).run(&[]).is_empty());
        let same = Resampler::new(48_000, 2).run(&[0.1, 0.2, 0.3, 0.4]);
        assert_eq!(same, [0.1, 0.2, 0.3, 0.4]);
    }

    /// A stereo sound's two sides stay apart and as loud against each other,
    /// however it comes in parts.
    #[test]
    fn resampling_keeps_each_side_its_own() {
        for rate in [24_000u32, 44_100, 96_000] {
            let sound = |at: usize| (at as f32 * 0.05).sin();
            let input = |share: f32| -> Vec<f32> {
                (0..rate as usize / 5)
                    .flat_map(|at| [sound(at), sound(at) * share])
                    .collect()
            };
            for share in [0.0, 0.25, -1.0] {
                let mut resampler = Resampler::new(rate, 2);
                let mut heard = 0;
                for part in input(share).chunks(2 * 577) {
                    for frame in resampler.run(part).chunks_exact(2) {
                        heard += 1;
                        assert!(
                            (frame[0] * share - frame[1]).abs() < 1e-5,
                            "{rate}, {share}: {frame:?}"
                        );
                    }
                }
                assert!(heard > 9_000, "{rate}: {heard} frames");
            }
        }
    }

    #[test]
    fn surround_folds_into_stereo() {
        assert_eq!(stereo(&[0.5]), [0.5, 0.5]);
        assert_eq!(stereo(&[0.1, 0.2]), [0.1, 0.2]);
        let [left, right] = stereo(&[1.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        assert!(left > 0.0 && right == 0.0);
    }

    #[test]
    fn the_clock_runs_at_its_speed() {
        let mut clock = Clock {
            at_ms: 1_000,
            since: None,
            speed: 1.0,
        };
        clock.run(true);
        clock.set_speed(2.0);
        std::thread::sleep(Duration::from_millis(50));
        let ran = clock.now() - 1_000;
        assert!((100..200).contains(&ran), "{ran} ms at twice the speed");
        clock.set_speed(0.5);
        let at = clock.now();
        std::thread::sleep(Duration::from_millis(40));
        let ran = clock.now() - at;
        assert!((20..40).contains(&ran), "{ran} ms at half the speed");
    }

    #[test]
    fn the_clock_holds_while_paused() {
        let mut clock = Clock {
            at_ms: 0,
            since: None,
            speed: 1.0,
        };
        assert_eq!(clock.now(), 0);
        clock.run(true);
        std::thread::sleep(Duration::from_millis(30));
        clock.run(false);
        let paused = clock.now();
        assert!(paused >= 30);
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(clock.now(), paused);
        clock.set(5_000);
        assert_eq!(clock.now(), 5_000);
    }

    /// A screen BACKCORD shares with its sound hears the video's, once
    /// told where.
    #[test]
    fn its_sound_reaches_a_shared_screen() {
        let _sharing = crate::stream_media::tests::sharing();
        let published = crate::stream_media::Published::create().unwrap();
        let mut stream =
            crate::stream_media::Reader::new(Arc::new(Mix::open(&published.path()).unwrap()));
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing/fixtures/video-aac.mp4");
        let size = std::fs::metadata(&path).unwrap().len();
        let frames = crate::frames::Frames::create(160, 90).unwrap();
        let writer = Writer::open(&frames.path().unwrap()).unwrap();
        let (controls, received) = channel::channel();
        controls
            .send(Control::Downloaded { size: Some(size) })
            .unwrap();
        controls
            .send(Control::Media(Some(published.path())))
            .unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let job = Playing {
            path,
            size: Some(size),
            width: 80,
            height: 80,
            sound: true,
            speakers: None,
            volume: 1.0,
            media: None,
            hardware: false,
        };
        let player = {
            let stop = stop.clone();
            std::thread::spawn(move || play(job, writer, received, &stop, &mut |_| {}))
        };
        let frame = RATE as usize / 50 * CHANNELS;
        let started = Instant::now();
        let mut loudest = 0.0f32;
        while loudest < 0.01 && started.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
            let mut out = vec![0.0; frame];
            stream.mix_into(&mut out, frame * 2, frame * 10);
            loudest = out
                .iter()
                .fold(loudest, |loudest, sample| loudest.max(sample.abs()));
        }
        stop.store(true, Ordering::Relaxed);
        player.join().unwrap().unwrap();
        assert!(loudest >= 0.01, "the stream heard {loudest}");
    }

    /// Plays a fixture as the worker does, the file arriving after a moment.
    #[test]
    fn plays_a_video_as_it_downloads() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("video.mp4");
        let video = std::fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing/fixtures/video-aac.mp4"),
        )
        .unwrap();
        std::fs::write(&path, &video[..video.len() / 2]).unwrap();
        let frames = crate::frames::Frames::create(160, 90).unwrap();
        let writer = Writer::open(&frames.path().unwrap()).unwrap();
        let (controls, received) = channel::channel();
        controls
            .send(Control::Arrived {
                from: 0,
                to: video.len() as u64 / 2,
                size: None,
            })
            .unwrap();
        let (reports, reported) = channel::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let job = Playing {
            path: path.clone(),
            size: Some(video.len() as u64),
            width: 80,
            height: 80,
            sound: false,
            speakers: None,
            volume: 1.0,
            media: None,
            hardware: false,
        };
        let player = {
            let stop = stop.clone();
            std::thread::spawn(move || {
                play(job, writer, received, &stop, &mut |report| {
                    let _ = reports.send(report);
                })
            })
        };
        let report = || reported.recv_timeout(Duration::from_secs(5)).unwrap();
        // Pictures after the first half wait for the rest of the file.
        let started = Instant::now();
        std::thread::sleep(Duration::from_millis(300));
        std::fs::write(&path, &video).unwrap();
        controls
            .send(Control::Downloaded {
                size: Some(video.len() as u64),
            })
            .unwrap();
        assert!(matches!(
            report(),
            Report::Opened {
                width: 160,
                height: 90,
                duration_ms: Some(1900..=2100),
                ..
            }
        ));
        let mut times = vec![];
        while !matches!(reported.try_recv(), Ok(Report::Finished)) {
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "it plays to the end"
            );
            if let Some(((width, height), time)) =
                frames.take_timed(|width, height, _| (width, height))
            {
                assert_eq!((width, height), (80, 45), "fit to the size asked for");
                times.push(time);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        // The last picture comes with the end.
        times.extend(frames.take_timed(|_, _, _| ()).map(|(_, time)| time));
        // About two seconds, in order, mostly every picture.
        assert!(
            started.elapsed() >= Duration::from_millis(1900),
            "{:?}",
            started.elapsed()
        );
        assert!(times.windows(2).all(|pair| pair[0] < pair[1]), "{times:?}");
        assert!(
            times.len() > 25 && *times.last().unwrap() >= 1900,
            "{times:?}"
        );

        // Moving while it waits at the end shows the picture there; playing
        // goes on from it.
        controls.send(Control::Seek(1000)).unwrap();
        let shown = || {
            let waiting = Instant::now();
            loop {
                if let Some((_, time)) = frames.take_timed(|_, _, _| ()) {
                    return time;
                }
                assert!(
                    waiting.elapsed() < Duration::from_secs(5),
                    "a picture shows"
                );
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        assert_eq!(shown(), 1000);
        std::thread::sleep(Duration::from_millis(200));
        assert!(
            frames.take_timed(|_, _, _| ()).is_none(),
            "paused at the end"
        );
        controls.send(Control::Play).unwrap();
        let mut last = shown();
        assert!(last > 1000);
        // Resizing while it plays, as while dragging the window's edge,
        // doesn't hold it back: pictures go on at the new size.
        let mut times = vec![last];
        for step in 0..20 {
            controls
                .send(Control::Size {
                    width: 80 + step % 2 * 20,
                    height: 80,
                })
                .unwrap();
            std::thread::sleep(Duration::from_millis(10));
            times.extend(frames.take_timed(|_, _, _| ()).map(|(_, time)| time));
        }
        assert!(times.windows(2).all(|pair| pair[0] < pair[1]), "{times:?}");
        assert!(*times.last().unwrap() >= last + 100, "{times:?}");
        last = *times.last().unwrap();
        controls.send(Control::Pause).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        if let Some((_, time)) = frames.take_timed(|_, _, _| ()) {
            last = time;
        }
        std::thread::sleep(Duration::from_millis(200));
        assert!(frames.take_timed(|_, _, _| ()).is_none(), "paused");

        // Larger, as in the viewer: the picture showing is drawn again at
        // the new size, and it stays paused.
        controls
            .send(Control::Size {
                width: 160,
                height: 160,
            })
            .unwrap();
        let redrawn = loop {
            if let Some(redrawn) = frames.take_timed(|width, height, _| (width, height)) {
                break redrawn;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(redrawn, ((160, 90), last));
        std::thread::sleep(Duration::from_millis(200));
        assert!(frames.take_timed(|_, _, _| ()).is_none(), "still paused");
        // Moving past the last picture shows the last one.
        controls.send(Control::Seek(60_000)).unwrap();
        assert!(shown() >= 1900);
        stop.store(true, Ordering::Relaxed);
        player.join().unwrap().unwrap();
    }

    /// In a file, sound trails the pictures it plays with, by up to a
    /// second. With pictures queued and none shown yet, the decoder still
    /// reads on to the sound that plays with them.
    #[test]
    fn sound_keeps_ahead_while_pictures_wait() {
        // As a phone or a fragmented MP4 has it: a second of pictures, then
        // the second's sound.
        for name in ["video-fragmented.mp4", "video-aac.mp4", "video-opus.webm"] {
            let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../testing/fixtures")
                .join(name);
            let progress = Arc::new(Progress::new(None));
            progress.downloaded(std::fs::metadata(&path).unwrap().len());
            let interrupt = Arc::new(AtomicBool::new(false));
            let download = Download {
                file: File::open(&path).unwrap(),
                at: 0,
                progress,
                interrupt: interrupt.clone(),
            };
            let shared = Arc::new(Shared::new((80, 80), 1.0, interrupt));
            let decoder = {
                let shared = shared.clone();
                std::thread::spawn(move || decode(download, true, None, &shared))
            };
            let started = Instant::now();
            while shared.lock().pictures.len() < QUEUED_PICTURES {
                assert!(started.elapsed() < Duration::from_secs(5), "{name}");
                std::thread::sleep(Duration::from_millis(5));
            }
            // Until it rests.
            std::thread::sleep(Duration::from_millis(200));
            {
                let state = shared.lock();
                let sound_ms = state.sound_frames as u64 * 1000 / u64::from(RATE);
                assert!(sound_ms >= SOUND_AHEAD_MS, "{name}: {sound_ms} ms of sound");
                assert_eq!(state.pictures.len(), QUEUED_PICTURES, "{name}");
            }
            shared.lock().stop = true;
            shared.changed.notify_all();
            decoder.join().unwrap();
        }
    }

    /// Speakers that fail leave the sound queued unplayed; the pictures,
    /// which wait on it, play on without it.
    #[test]
    fn pictures_play_on_once_the_sound_is_lost() {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing/fixtures/video-aac.mp4");
        let progress = Arc::new(Progress::new(None));
        progress.downloaded(std::fs::metadata(&path).unwrap().len());
        let interrupt = Arc::new(AtomicBool::new(false));
        let download = Download {
            file: File::open(&path).unwrap(),
            at: 0,
            progress,
            interrupt: interrupt.clone(),
        };
        let shared = Arc::new(Shared::new((80, 80), 1.0, interrupt));
        let decoder = {
            let shared = shared.clone();
            std::thread::spawn(move || decode(download, true, None, &shared))
        };
        lose_sound(&shared);
        let started = Instant::now();
        let mut pictures = 0;
        while pictures < QUEUED_PICTURES * 3 {
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "{pictures} pictures"
            );
            let mut state = shared.lock();
            assert!(state.sound.is_empty(), "no sound is queued");
            if state.pictures.pop_front().is_some() {
                pictures += 1;
                drop(state);
                shared.changed.notify_all();
            } else if state.ended {
                break;
            } else {
                drop(state);
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        assert!(pictures > QUEUED_PICTURES, "{pictures} pictures");
        shared.lock().stop = true;
        shared.changed.notify_all();
        decoder.join().unwrap();
    }

    /// Speakers slow to open leave the sound queued behind the clock: it
    /// goes, so the decoder reads on and the clock isn't held for good.
    #[test]
    fn sound_passed_while_the_speakers_open_goes() {
        let shared = Shared::new((80, 80), 1.0, Arc::new(AtomicBool::new(false)));
        let mut state = shared.lock();
        let frames = RATE as usize / 10;
        for time in [0, 100, 200] {
            state.sound.push_back(Sound {
                time,
                samples: vec![0.0; frames * CHANNELS],
                at: 0,
            });
            state.sound_frames += frames;
        }
        state.clock.set(150);
        assert!(drop_passed(&mut state));
        assert_eq!(state.sound.len(), 2, "the one playing now stays");
        assert_eq!(state.sound_frames, 2 * frames);
        assert!(!drop_passed(&mut state));
    }

    #[test]
    fn play_starts_over_after_the_last_picture_is_drawn_again() {
        let shared = Shared::new((80, 80), 1.0, Arc::new(AtomicBool::new(false)));
        let progress = Progress::new(None);
        {
            let mut state = shared.lock();
            state.ended = true;
            state.playing = false;
            state.shown = Some(9_000);
        }
        for width in [100, 120] {
            take(&shared, &progress, Control::Size { width, height: 80 });
            assert_eq!(shared.lock().seek, Some(9_000), "the last picture again");
            // The decoder redraws it, with the sound after it.
            let mut state = shared.lock();
            state.seek = None;
            state.ended = true;
            state.sound.push_back(Sound {
                time: 9_000,
                samples: vec![0.0; 4],
                at: 0,
            });
        }
        take(&shared, &progress, Control::Play);
        let state = shared.lock();
        assert_eq!(state.seek, Some(0), "from the start");
        assert!(state.playing);
    }

    /// Speakers chosen as it plays wait for the sound's thread, which moves
    /// there; the last chosen counts, the default ones too.
    #[test]
    fn speakers_chosen_as_it_plays_are_moved_to() {
        let shared = Shared::new((80, 80), 1.0, Arc::new(AtomicBool::new(false)));
        let progress = Progress::new(None);
        take(&shared, &progress, Control::Speakers(Some("one".into())));
        take(&shared, &progress, Control::Speakers(None));
        let mut state = shared.lock();
        assert_eq!(state.speakers.take(), Some(None));
        assert!(state.playing && state.generation == 0, "it plays on");
    }

    /// Paused, the sound's thread looked ten times a second for nothing.
    #[test]
    fn the_sounds_thread_sleeps_while_paused_and_wakes_as_it_plays() {
        let shared = Arc::new(Shared::new((80, 80), 1.0, Arc::new(AtomicBool::new(false))));
        let progress = Progress::new(None);
        take(&shared, &progress, Control::Pause);
        let (woke, wakes) = std::sync::mpsc::channel();
        let (about, ready) = std::sync::mpsc::channel();
        let sleeper = {
            let shared = shared.clone();
            std::thread::spawn(move || {
                let state = shared.lock();
                // Told of under the lock, which only the wait lets go of.
                about.send(()).unwrap();
                let state = rest(&shared, state);
                woke.send(state.playing).unwrap();
            })
        };
        ready.recv().unwrap();
        assert!(
            wakes.recv_timeout(Duration::from_millis(400)).is_err(),
            "nothing changed"
        );
        take(&shared, &progress, Control::Play);
        assert_eq!(wakes.recv_timeout(Duration::from_secs(5)), Ok(true));
        sleeper.join().unwrap();
    }

    /// Paused, its own thread looked ten times a second. It looks once a second
    /// when nothing can come by itself, and as before in every other case.
    #[test]
    fn a_paused_video_is_settled_only_while_its_decoder_waits() {
        let shared = Shared::new((80, 80), 1.0, Arc::new(AtomicBool::new(false)));
        let mut state = shared.lock();
        let picture = || Picture {
            time: 0,
            width: 2,
            height: 2,
            rgba: vec![0; 16],
        };
        state.playing = false;
        state.show_next = false;
        assert!(!settled(&state), "the decoder is still at work");
        state.resting = Some(true);
        assert!(!settled(&state), "it has room, and is about to go on");
        state
            .pictures
            .extend(std::iter::repeat_with(picture).take(QUEUED_PICTURES));
        assert!(!settled(&state), "their sound is still to be read");
        state.resting = Some(false);
        assert!(settled(&state));
        state.seek = Some(0);
        assert!(!settled(&state), "a move it hasn't begun");
        state.seek = None;
        state.failed = Some("why".into());
        assert!(!settled(&state), "a failure to tell");
        state.failed = None;
        state.speakers_opening = Some(Instant::now());
        assert!(!settled(&state), "the speakers are waited for");
        state.speakers_opening = None;
        state.show_next = true;
        state.ended = true;
        assert!(!settled(&state), "a picture to show");
        state.pictures.clear();
        assert!(settled(&state), "at its end, with none left");
        state.ended = false;
        assert!(!settled(&state), "a move back: more to read");
    }

    #[test]
    fn it_plays_on_once_enough_is_queued() {
        let shared = Shared::new((80, 80), 1.0, Arc::new(AtomicBool::new(false)));
        let mut state = shared.lock();
        let picture = || Picture {
            time: 0,
            width: 2,
            height: 2,
            rgba: vec![0; 16],
        };
        assert!(!refilled(&state));
        state.pictures.push_back(picture());
        assert!(!refilled(&state), "one picture would run out at once");
        state.sound_frames = RATE as usize;
        assert!(refilled(&state), "with a second of sound");
        state.sound_frames = 0;
        state
            .pictures
            .extend(std::iter::repeat_with(picture).take(QUEUED_PICTURES));
        assert!(refilled(&state));
        state.pictures.clear();
        state.ended = true;
        assert!(refilled(&state), "nothing more comes");
    }

    #[test]
    fn ranges_join_and_tell_their_gaps() {
        let mut ranges = Ranges::default();
        ranges.add(10, 20);
        ranges.add(30, 40);
        assert_eq!((ranges.run(5), ranges.run(10), ranges.run(15)), (0, 10, 5));
        assert_eq!(ranges.run(20), 0);
        assert_eq!(ranges.gap(0), (0, Some(10)));
        assert_eq!(ranges.gap(12), (20, Some(30)));
        assert_eq!(ranges.gap(35), (40, None));
        ranges.add(20, 30);
        assert_eq!(ranges, Ranges(vec![(10, 40)]), "touching ranges join");
        assert_eq!(ranges.bytes(), 30);
        ranges.add(0, 5);
        ranges.add(3, 50);
        assert_eq!(ranges, Ranges(vec![(0, 50)]));
        ranges.add(7, 7);
        assert_eq!(ranges, Ranges(vec![(0, 50)]), "nothing added");
    }

    #[test]
    fn reading_waits_for_the_download() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("video");
        // Bytes in the file count once BACKCORD says they arrived: until
        // then, they may be a hole the download hasn't filled.
        std::fs::write(&path, b"abcdef").unwrap();
        let progress = Arc::new(Progress::new(None));
        progress.arrived(0, 3, None);
        let mut download = Download {
            file: File::open(&path).unwrap(),
            at: 0,
            progress: progress.clone(),
            interrupt: Arc::new(AtomicBool::new(false)),
        };
        assert_eq!(download.size(), None);
        let reader = std::thread::spawn(move || {
            let mut read = Vec::new();
            download.read_to_end(&mut read).unwrap();
            (read, download.size())
        });
        // It reports the byte it waits for, once.
        let started = Instant::now();
        let needed = loop {
            if let Some(needed) = progress.needed() {
                break needed;
            }
            assert!(started.elapsed() < Duration::from_secs(5), "it waits");
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(needed, 3);
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(progress.needed(), None, "reported once");
        progress.downloaded(6);
        let (read, size) = reader.join().unwrap();
        assert_eq!(read, b"abcdef");
        assert_eq!(size, Some(6));
    }

    /// An MP4 whose index comes last, as OBS and many recorders write them,
    /// opens from its last bytes, before the rest arrives: its read past
    /// the pictures reports the byte it needs.
    #[test]
    fn opens_from_an_index_at_the_end() {
        let video = std::fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing/fixtures/gif-av1.mp4"),
        )
        .unwrap();
        // Its boxes: ftyp, free, mdat, moov. A megabyte of `free` before the
        // moov stands for a long video's pictures, leaving their offsets as
        // they are.
        let mut at = 0;
        let mut moov = None;
        while at + 8 <= video.len() {
            let size = u32::from_be_bytes(video[at..at + 4].try_into().unwrap()) as usize;
            if &video[at + 4..at + 8] == b"moov" {
                moov = Some(at);
            }
            at += size;
        }
        let moov = moov.expect("an index at the end");
        let padding = 1 << 20;
        let mut file = video[..moov].to_vec();
        file.extend_from_slice(&(padding as u32 + 8).to_be_bytes());
        file.extend_from_slice(b"free");
        file.resize(file.len() + padding, 0);
        let index = file.len() as u64;
        file.extend_from_slice(&video[moov..]);
        let size = file.len() as u64;

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("video.mp4");
        std::fs::write(&path, &file).unwrap();
        let frames = crate::frames::Frames::create(160, 90).unwrap();
        let writer = Writer::open(&frames.path().unwrap()).unwrap();
        let (controls, received) = channel::channel();
        let (reports, reported) = channel::channel();
        let stop = Arc::new(AtomicBool::new(false));
        // The start, as FFmpeg probes its first 2 KB, then the pictures.
        controls
            .send(Control::Arrived {
                from: 0,
                to: moov as u64 + 4096,
                size: Some(size),
            })
            .unwrap();
        let job = Playing {
            path,
            size: Some(size),
            width: 80,
            height: 80,
            sound: false,
            speakers: None,
            volume: 1.0,
            media: None,
            hardware: false,
        };
        let player = {
            let stop = stop.clone();
            std::thread::spawn(move || {
                play(job, writer, received, &stop, &mut |report| {
                    let _ = reports.send(report);
                })
            })
        };
        let report = || reported.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(report(), Report::Needs { at: index });
        controls
            .send(Control::Arrived {
                from: index,
                to: size,
                size: Some(size),
            })
            .unwrap();
        assert!(matches!(report(), Report::Opened { .. }), "opened");
        controls
            .send(Control::Downloaded { size: Some(size) })
            .unwrap();
        let started = Instant::now();
        while frames.take_timed(|_, _, _| ()).is_none() {
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "a picture shows"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        stop.store(true, Ordering::Relaxed);
        player.join().unwrap().unwrap();
    }
}
