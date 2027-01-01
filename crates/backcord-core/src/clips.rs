//! Clips, as Discord's: the last seconds of a Go Live stream, the one this
//! account shares or one it watches, saved as a video file on a keybind or
//! the call's button. While clipping is on, the stream worker keeps the
//! stream's encoded frames and its Opus sound in a [`Recorder`], as they
//! go out or come in, so a clip at the stream's own quality costs no
//! decoding or encoding: saving writes those frames into an MP4 file
//! ([`mp4`]) on a thread of its own. A lower [`Quality`] chosen in
//! settings decodes them and encodes them again there, as H264.
//! The recorder holds the frames since the last keyframe before the clip's
//! length, and asks for a keyframe when none came for twice that, so what
//! it holds stays near one clip's worth.
//!
//! Only the stream is clipped: its pictures and its own sound. The call's
//! voices aren't recorded, so nobody's voice lands in a clip without their
//! say (Discord asks each person with "Allow my voice to be recorded in
//! Clips").

use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use backcord_discord::rtp::Codec;

pub mod edit;
mod mp4;
pub mod shrink;
mod voice;
pub use voice::{
    allowed as voice_allowed, push as push_voice, recent as recent_voice, set_allowed as set_voice,
};

/// The clip lengths settings offer, in seconds: Discord's, 30 seconds by
/// default up to 2 minutes, then 3 and 5 minutes, which Discord's don't.
pub const LENGTHS: [u32; 5] = [30, 60, 120, 180, 300];
/// The most lines a clip is saved at that settings offer, as Discord's Clip
/// Resolution: 0 for the stream's own.
pub const RESOLUTIONS: [u32; 5] = [0, 480, 720, 1080, 1440];
/// The most frames a second a clip is saved at that settings offer, as
/// Discord's Clip Frame Rate: 0 for the stream's own.
pub const FRAME_RATES: [u32; 4] = [0, 15, 30, 60];
/// What a recorder holds at most, whatever the stream's bitrate: past it,
/// it starts again.
const MOST_BYTES: usize = 768 << 20;

/// The clip length chosen, 0 with clipping off; what a stream worker
/// started from now keeps.
static SECONDS: AtomicU32 = AtomicU32::new(0);

/// Clipping on, keeping this many seconds, or off with 0.
pub fn set_length(seconds: u32) {
    SECONDS.store(seconds, Ordering::Relaxed);
}

/// The seconds a clip holds, 0 with clipping off.
pub fn length() -> u32 {
    SECONDS.load(Ordering::Relaxed)
}

/// Where Auto Clips go while Auto & Manual is on, none with it off.
static AUTO: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Turns Auto Clips on, saving into `folder`, or off with none.
pub fn set_auto(folder: Option<PathBuf>) {
    *lock(&AUTO) = folder;
}

/// Where Auto Clips go, none with them off.
pub fn auto_folder() -> Option<PathBuf> {
    lock(&AUTO).clone()
}

/// An Auto Clip's file name, at the local time `now`.
pub fn auto_name(now: chrono::DateTime<chrono::Local>) -> String {
    format!("Auto Clip {}.mp4", now.format("%Y-%m-%d %H-%M-%S"))
}

/// Whether a file is an Auto Clip, by its name.
pub fn is_auto(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with("Auto Clip "))
}

/// How many voices at once make a moment lively, and for how long they
/// must keep it up.
const LIVELY_VOICES: usize = 3;
const LIVELY_FOR: Duration = Duration::from_millis(1500);
/// The least time between two Auto Clips.
const LIVELY_SPACING: Duration = Duration::from_secs(60);

/// Auto Clips' signal, from a call's voice activity: a stretch where
/// several people speak at once, as in laughter or a cheer. Discord's
/// Auto Clips also watch the game for events and listen for laughter, which
/// BACKCORD has no way to do; this is its voice-activity half.
#[derive(Default)]
pub struct Lively {
    since: Option<Instant>,
    last: Option<Instant>,
}

impl Lively {
    /// `voices` speak at `now`, and a clip is `seconds` long. True when
    /// this is a moment to save: at least [`LIVELY_VOICES`] voices for
    /// [`LIVELY_FOR`], and not within a clip's length (or a minute) of the
    /// last one.
    pub fn voices(&mut self, now: Instant, voices: usize, seconds: u32) -> bool {
        if voices < LIVELY_VOICES {
            self.since = None;
            return false;
        }
        let since = *self.since.get_or_insert(now);
        let spacing = LIVELY_SPACING.max(Duration::from_secs(seconds.into()));
        if now.saturating_duration_since(since) < LIVELY_FOR
            || self
                .last
                .is_some_and(|last| now.saturating_duration_since(last) < spacing)
        {
            return false;
        }
        self.since = None;
        self.last = Some(now);
        true
    }
}

/// How a clip is saved, as Discord's Clip Resolution, Clip Frame Rate and
/// Clip Quality: at most `height` lines and `fps` frames a second (0 for
/// the stream's own), at `percent` of the stream's bitrate. A clip is never
/// sharper or smoother than its stream: at the stream's own of each, its
/// frames go into the file as they came; else they're decoded, scaled and
/// encoded again as H264 when it's saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Quality {
    pub height: u32,
    pub fps: u32,
    pub percent: u32,
}

impl Quality {
    /// The stream's own: its frames as they came.
    pub const SOURCE: Self = Self {
        height: 0,
        fps: 0,
        percent: 100,
    };
}

/// The quality chosen, which the next clip saved takes.
static QUALITY: Mutex<Quality> = Mutex::new(Quality::SOURCE);

/// Clips saved from now on take `quality`.
pub fn set_quality(quality: Quality) {
    *lock(&QUALITY) = quality;
}

/// The quality the next clip saved takes.
pub fn quality() -> Quality {
    *lock(&QUALITY)
}

/// `path`, a name given for the time now, or with a number when the last
/// one given was the same: two clips in one second are two files.
pub fn unused(path: PathBuf) -> PathBuf {
    static GIVEN: Mutex<Option<(PathBuf, u32)>> = Mutex::new(None);
    let mut given = lock(&GIVEN);
    let number = match &*given {
        Some((last, number)) if *last == path => number + 1,
        _ => 1,
    };
    *given = Some((path.clone(), number));
    if number == 1 {
        return path;
    }
    let part = |part: Option<&std::ffi::OsStr>| {
        part.map(|part| part.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let (stem, extension) = (part(path.file_stem()), part(path.extension()));
    path.with_file_name(format!("{stem} ({number}).{extension}"))
}

/// A clip's file name, as Discord titles a clip ("Clip from ..."), at the
/// local time `now`, which sorts by when it was taken.
pub fn file_name(now: chrono::DateTime<chrono::Local>) -> String {
    format!("Clip {}.mp4", now.format("%Y-%m-%d %H-%M-%S"))
}

/// A screenshot's file name, titled as a clip is, at the local time `now`.
pub fn screenshot_name(now: chrono::DateTime<chrono::Local>) -> String {
    format!("Screenshot {}.png", now.format("%Y-%m-%d %H-%M-%S"))
}

/// The names [`edited_name`] gave: an export's file takes its own only once
/// whole.
static NAMES_GIVEN: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

/// An edited clip's file name beside `clip`: its own with " (edited)", and
/// a number where that name is taken, or was given to another export.
pub fn edited_name(clip: &Path) -> PathBuf {
    let mut given = NAMES_GIVEN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let stem = clip
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    let folder = clip.parent().unwrap_or_else(|| Path::new(""));
    let mut name = folder.join(format!("{stem} (edited).mp4"));
    let mut number = 2;
    while name.exists() || given.contains(&name) {
        name = folder.join(format!("{stem} (edited {number}).mp4"));
        number += 1;
    }
    given.push(name.clone());
    name
}

/// Where clips go when settings name no folder: the system's videos
/// folder, or the home folder, in a "BACKCORD Clips" folder.
pub fn default_folder() -> Option<PathBuf> {
    let dirs = directories::UserDirs::new()?;
    let base = dirs
        .video_dir()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| dirs.home_dir().to_path_buf());
    Some(base.join("BACKCORD Clips"))
}

/// Where stills of watched streams go: the system's pictures folder, or the
/// home folder, in a "BACKCORD Screenshots" folder.
pub fn stills_folder() -> Option<PathBuf> {
    let dirs = directories::UserDirs::new()?;
    let base = dirs
        .picture_dir()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| dirs.home_dir().to_path_buf());
    Some(base.join("BACKCORD Screenshots"))
}

/// Whether `path` asks for one picture, a PNG, rather than a clip.
pub fn is_still(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("png"))
}

/// A clip saved in a folder: its path, size in bytes and when it was
/// last written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub path: PathBuf,
    pub bytes: u64,
    pub modified: Option<std::time::SystemTime>,
}

/// The clips in `folder`: its MP4 files and screenshots (PNG), newest
/// first.
pub fn list(folder: &Path) -> Vec<Saved> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return vec![];
    };
    let mut clips: Vec<Saved> = entries
        .flatten()
        .filter(|entry| {
            entry.path().extension().is_some_and(|extension| {
                extension.eq_ignore_ascii_case("mp4") || extension.eq_ignore_ascii_case("png")
            })
        })
        .filter_map(|entry| {
            let metadata = entry.metadata().ok()?;
            metadata.is_file().then(|| Saved {
                path: entry.path(),
                bytes: metadata.len(),
                modified: metadata.modified().ok(),
            })
        })
        .collect();
    clips.sort_by(|a, b| {
        b.modified
            .cmp(&a.modified)
            .then_with(|| b.path.cmp(&a.path))
    });
    clips
}

/// A frame as it went out or came in.
#[derive(Clone)]
pub(crate) struct Frame {
    /// When it showed, or was captured.
    pub at: Instant,
    /// Its time on the stream's 90 kHz RTP clock.
    pub rtp: u32,
    pub keyframe: bool,
    pub data: Arc<[u8]>,
}

/// The name of the track of the stream's own sound, and of the one of the
/// account's voice, as Discord's clip editor calls them.
pub const STREAM_AUDIO: &str = "Stream Audio";
pub const SPEAKER: &str = "Speaker";

/// One audio track of a clip: Opus frames, each 20 ms, as they came.
#[derive(Clone)]
pub(crate) struct Audio {
    pub name: String,
    pub frames: Vec<(Instant, Arc<[u8]>)>,
}

/// What a clip is made of: frames from a keyframe on, all in one codec
/// and size, and its audio tracks.
pub(crate) struct Taken {
    pub codec: Codec,
    pub width: u32,
    pub height: u32,
    pub frames: Vec<Frame>,
    pub audio: Vec<Audio>,
}

/// The recorders keeping a stream, whatever their length.
static ACTIVE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// How many streams are being recorded or could be: what the voice waits
/// for before it keeps anything.
fn active() -> usize {
    ACTIVE.load(Ordering::Relaxed)
}

/// The recorders of this process, for [`held`]; those of streams in a worker
/// process are in its own memory.
static RECORDERS: Mutex<Vec<std::sync::Weak<Recorder>>> = Mutex::new(Vec::new());

/// The bytes of the frames and sound kept for clips in this process, and how
/// many streams and voices they're of.
pub(crate) fn held() -> (u64, usize) {
    let recorders: Vec<Arc<Recorder>> = {
        let mut recorders = lock(&RECORDERS);
        recorders.retain(|recorder| recorder.strong_count() > 0);
        recorders
            .iter()
            .filter_map(std::sync::Weak::upgrade)
            .collect()
    };
    let rings: usize = recorders
        .iter()
        .map(|recorder| {
            let ring = lock(&recorder.ring);
            let sound: usize = ring.sound.iter().map(|(_, opus)| opus.len()).sum();
            ring.bytes + sound
        })
        .sum();
    let voice = voice::held();
    let count = recorders.len() + usize::from(voice > 0);
    ((rings + voice) as u64, count)
}

/// Counts a stream recorded in a worker process as active here, where the
/// microphone is, while it lives.
pub(crate) struct Recorded(());

impl Recorded {
    pub(crate) fn new() -> Self {
        ACTIVE.fetch_add(1, Ordering::Relaxed);
        Self(())
    }
}

impl Drop for Recorded {
    fn drop(&mut self) {
        ACTIVE.fetch_sub(1, Ordering::Relaxed);
    }
}

#[derive(Default)]
struct Ring {
    codec: Option<Codec>,
    size: (u32, u32),
    frames: VecDeque<Frame>,
    /// When each keyframe in `frames` showed, in order.
    keyframes: VecDeque<Instant>,
    sound: VecDeque<(Instant, Arc<[u8]>)>,
    bytes: usize,
    /// When a keyframe was last asked for.
    asked: Option<Instant>,
}

impl Ring {
    /// Whether to ask for a keyframe `at`: not within half the clip's
    /// `length` of the last time.
    fn ask(&mut self, at: Instant, length: Duration) -> bool {
        let asked_lately = self
            .asked
            .is_some_and(|asked| at.saturating_duration_since(asked) < length / 2);
        if !asked_lately {
            self.asked = Some(at);
        }
        !asked_lately
    }

    fn clear(&mut self) {
        let asked = self.asked;
        *self = Self {
            asked,
            ..Self::default()
        };
    }
}

/// What a save came to: the clip's path, or why it failed.
pub type Outcome = std::result::Result<PathBuf, String>;

/// The last seconds of one stream, kept for a clip, and the clips it
/// saved. Shared by the threads that send or receive the stream and its
/// sound.
pub struct Recorder {
    seconds: AtomicU32,
    ring: Mutex<Ring>,
    /// What each save came to, until the stream's loop reports it.
    results: Mutex<Vec<Outcome>>,
    /// The account's voice for the next clip, handed over by the process
    /// with the microphone ([`Self::give_voice`]).
    voice: Mutex<Option<voice::Frames>>,
    /// The threads saving, waited for as the stream ends ([`Self::finish`]).
    saving: Mutex<Vec<std::thread::JoinHandle<()>>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Drop for Recorder {
    fn drop(&mut self) {
        ACTIVE.fetch_sub(1, Ordering::Relaxed);
    }
}

impl Recorder {
    /// A recorder keeping `seconds`, or nothing with 0.
    pub fn new(seconds: u32) -> Arc<Self> {
        ACTIVE.fetch_add(1, Ordering::Relaxed);
        let recorder = Arc::new(Self {
            seconds: AtomicU32::new(seconds),
            ring: Mutex::default(),
            results: Mutex::default(),
            voice: Mutex::default(),
            saving: Mutex::default(),
        });
        let mut recorders = lock(&RECORDERS);
        recorders.retain(|recorder| recorder.strong_count() > 0);
        recorders.push(Arc::downgrade(&recorder));
        drop(recorders);
        recorder
    }

    /// Notes the thread a save goes on, or why it couldn't start.
    fn started(&self, thread: std::io::Result<std::thread::JoinHandle<()>>) {
        match thread {
            Ok(thread) => {
                let mut saving = lock(&self.saving);
                saving.retain(|thread| !thread.is_finished());
                saving.push(thread);
            }
            Err(error) => lock(&self.results).push(Err(error.to_string())),
        }
    }

    /// Waits for what's still being saved, then gives what came of it, as
    /// [`Self::results`]: the stream ended, and its worker with it.
    pub fn finish(&self) -> Vec<Outcome> {
        let saving = std::mem::take(&mut *lock(&self.saving));
        for thread in saving {
            let _ = thread.join();
        }
        self.results()
    }

    /// Keeps `seconds` from now on; 0 lets go of what it held.
    pub fn set_seconds(&self, seconds: u32) {
        self.seconds.store(seconds, Ordering::Relaxed);
        if seconds == 0 {
            lock(&self.ring).clear();
        }
    }

    pub fn seconds(&self) -> u32 {
        self.seconds.load(Ordering::Relaxed)
    }

    /// Keeps a frame of the stream, `width` by `height`, shown `at`.
    /// True when it would like a keyframe: none came for twice the
    /// clip's length, so it holds more than it needs.
    pub fn frame(
        &self,
        codec: Codec,
        (width, height): (u32, u32),
        (rtp, keyframe): (u32, bool),
        at: Instant,
        data: &[u8],
    ) -> bool {
        let seconds = self.seconds();
        if seconds == 0 {
            return false;
        }
        let length = Duration::from_secs(seconds.into());
        let mut ring = lock(&self.ring);
        if ring.codec != Some(codec) || ring.size != (width, height) {
            ring.clear();
            ring.codec = Some(codec);
            ring.size = (width, height);
        }
        // A clip starts on a keyframe: with none kept yet, one is asked for.
        if ring.frames.is_empty() && !keyframe {
            return ring.ask(at, length);
        }
        if ring.bytes + data.len() > MOST_BYTES {
            ring.clear();
            return false;
        }
        ring.bytes += data.len();
        if keyframe {
            ring.keyframes.push_back(at);
        }
        ring.frames.push_back(Frame {
            at,
            rtp,
            keyframe,
            data: data.into(),
        });
        // Drops everything before the last keyframe that's still before
        // the clip's start.
        if let Some(cutoff) = at.checked_sub(length) {
            while ring.keyframes.len() >= 2 && ring.keyframes[1] <= cutoff {
                ring.keyframes.pop_front();
                if let Some(first) = ring.frames.pop_front() {
                    ring.bytes -= first.data.len();
                }
                while ring.frames.front().is_some_and(|frame| !frame.keyframe) {
                    if let Some(dropped) = ring.frames.pop_front() {
                        ring.bytes -= dropped.data.len();
                    }
                }
            }
        }
        let first = ring.frames.front().map_or(at, |frame| frame.at);
        while ring
            .sound
            .front()
            .is_some_and(|(heard, _)| *heard + Duration::from_secs(1) < first)
        {
            ring.sound.pop_front();
        }
        let stale = at.saturating_duration_since(first) > length * 2;
        stale && ring.ask(at, length)
    }

    /// Keeps an Opus frame of the stream's sound, heard now.
    pub fn sound(&self, opus: &[u8]) {
        self.sound_at(Instant::now(), opus);
    }

    fn sound_at(&self, at: Instant, opus: &[u8]) {
        if self.seconds() == 0 {
            return;
        }
        let mut ring = lock(&self.ring);
        // Before the first frame, only the last few seconds matter.
        if ring.frames.is_empty() {
            while ring.sound.front().is_some_and(|(heard, _)| {
                at.saturating_duration_since(*heard) > Duration::from_secs(2)
            }) {
                ring.sound.pop_front();
            }
        }
        // Pictures that stopped coming no longer trim it: past any clip's
        // length it goes by itself.
        let most = Duration::from_secs(self.seconds().into()) * 3;
        while ring
            .sound
            .front()
            .is_some_and(|(heard, _)| at.saturating_duration_since(*heard) > most)
        {
            ring.sound.pop_front();
        }
        ring.sound.push_back((at, opus.into()));
    }

    /// The account's voice for the next clip, as [`recent_voice`] gave it
    /// in the process with the microphone.
    pub fn give_voice(&self, recent: &[(u64, String)]) {
        *lock(&self.voice) = Some(voice::from_recent(Instant::now(), recent));
    }

    /// What a clip now would hold; none before a keyframe came.
    fn take(&self) -> Option<Taken> {
        let ring = lock(&self.ring);
        let codec = ring.codec?;
        let first = ring.frames.front()?.at;
        let mut audio = vec![Audio {
            name: STREAM_AUDIO.to_owned(),
            frames: ring
                .sound
                .iter()
                .filter(|(heard, _)| *heard >= first)
                .cloned()
                .collect(),
        }];
        let voice = lock(&self.voice)
            .take()
            .or_else(|| voice_allowed().then(|| voice::take(first)));
        if let Some(mut frames) = voice {
            frames.retain(|(at, _)| *at >= first);
            audio.push(Audio {
                name: SPEAKER.to_owned(),
                frames,
            });
        }
        Some(Taken {
            codec,
            width: ring.size.0,
            height: ring.size.1,
            frames: ring.frames.iter().cloned().collect(),
            audio,
        })
    }

    /// The frames from the last keyframe on, the newest picture a
    /// decoder can make.
    fn take_tail(&self) -> Option<Taken> {
        let ring = lock(&self.ring);
        let codec = ring.codec?;
        let start = ring.frames.iter().rposition(|frame| frame.keyframe)?;
        Some(Taken {
            codec,
            width: ring.size.0,
            height: ring.size.1,
            frames: ring.frames.iter().skip(start).cloned().collect(),
            audio: vec![],
        })
    }

    /// Saves the newest picture of the stream as a PNG at `path`, on a
    /// thread of its own, as [`Self::save`] does.
    fn screenshot(self: &Arc<Self>, path: PathBuf) {
        let Some(taken) = self.take_tail() else {
            lock(&self.results).push(Err("Nothing to clip yet".to_owned()));
            return;
        };
        let recorder = self.clone();
        let spawned = std::thread::Builder::new()
            .name("backcord-screenshot".into())
            .spawn(move || {
                let result = still(&taken, &path)
                    .map(|()| path)
                    .map_err(|error| told(&error));
                match &result {
                    Ok(path) => tracing::info!(path = %path.display(), "saved a screenshot"),
                    Err(error) => tracing::warn!(error, "could not save a screenshot"),
                }
                lock(&recorder.results).push(result);
            });
        self.started(spawned);
    }

    /// Saves `picture`, already decoded, as a PNG at `path`, whether or not
    /// anything is kept for clips; what came of it waits in
    /// [`Self::results`], as [`Self::save`]'s.
    pub fn save_still(self: &Arc<Self>, picture: &crate::picture::I420<'_>, path: PathBuf) {
        let (width, height) = (picture.width, picture.height);
        let colours = crate::encode::Colours::of_stream(height);
        let mut rgba = vec![0u8; width as usize * height as usize * 4];
        picture.to_rgba_as(&mut rgba, width, height, colours);
        let recorder = self.clone();
        let spawned = std::thread::Builder::new()
            .name("backcord-still".into())
            .spawn(move || {
                let result = write_png(&rgba, (width, height), &path)
                    .map(|()| path)
                    .map_err(|error| told(&error));
                lock(&recorder.results).push(result);
            });
        self.started(spawned);
    }

    /// Saves what it holds to `path`, on a thread of its own; what came
    /// of it waits in [`Self::results`]. A path ending in `.png` saves
    /// the newest picture instead, as a screenshot.
    pub fn save(self: &Arc<Self>, path: PathBuf) {
        if is_still(&path) {
            return self.screenshot(path);
        }
        let Some(taken) = self.take() else {
            lock(&self.results).push(Err("Nothing to clip yet".to_owned()));
            return;
        };
        let recorder = self.clone();
        let quality = quality();
        let spawned = std::thread::Builder::new()
            .name("backcord-clip".into())
            .spawn(move || {
                let taken = match encoded(&taken, quality) {
                    Ok(Some(encoded)) => encoded,
                    Ok(None) => taken,
                    Err(error) => {
                        tracing::warn!(error = %format!("{error:#}"), "could not encode a clip at its quality; it keeps the stream's");
                        taken
                    }
                };
                let result = write(&taken, &path)
                    .map(|()| path)
                    .map_err(|error| told(&error));
                match &result {
                    Ok(path) => tracing::info!(path = %path.display(), "saved a clip"),
                    Err(error) => tracing::warn!(error, "could not save a clip"),
                }
                lock(&recorder.results).push(result);
            });
        self.started(spawned);
    }

    /// The clips saved, or that failed, since last asked.
    pub fn results(&self) -> Vec<Outcome> {
        std::mem::take(&mut *lock(&self.results))
    }
}

/// Why a clip or a screenshot wasn't saved, as a person reads it: the
/// causes, with their paths and numbers, go to the log.
fn told(error: &anyhow::Error) -> String {
    use std::io::ErrorKind;
    tracing::warn!(
        error = format!("{error:#}"),
        "a clip or a screenshot failed"
    );
    let kind = error
        .chain()
        .find_map(|cause| cause.downcast_ref::<std::io::Error>())
        .map(std::io::Error::kind);
    match kind {
        Some(ErrorKind::StorageFull) => "The disk is full. Free some space, then try again.".into(),
        Some(ErrorKind::PermissionDenied) => {
            "BACKCORD can't write in the clips' folder. Choose another one in Settings.".into()
        }
        Some(_) => "The file couldn't be written. Try again.".into(),
        None => error.to_string(),
    }
}

/// Decodes `taken`'s frames and writes the last picture as a PNG at
/// `path`, through a file beside it that takes its name once whole.
fn still(taken: &Taken, path: &Path) -> Result<()> {
    let mut decoder = crate::decode::Decoder::with_threads(taken.codec, 1)?;
    let (width, height) = (taken.width, taken.height);
    let colours = crate::encode::Colours::of_stream(height);
    let mut rgba = vec![0u8; width as usize * height as usize * 4];
    let mut decoded = false;
    for frame in &taken.frames {
        if let Ok(Some(picture)) = decoder.decode(&frame.data) {
            picture.i420().to_rgba_as(&mut rgba, width, height, colours);
            decoded = true;
        }
    }
    anyhow::ensure!(decoded, "no picture of the stream could be decoded");
    write_png(&rgba, (width, height), path)
}

/// Writes an RGBA picture as a PNG at `path`, through a file beside it that
/// takes its name once whole.
fn write_png(rgba: &[u8], (width, height): (u32, u32), path: &Path) -> Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)
            .with_context(|| format!("could not make {}", folder.display()))?;
    }
    let partial = path.with_extension("png.part");
    let written = image::save_buffer_with_format(
        &partial,
        rgba,
        width,
        height,
        image::ColorType::Rgba8,
        image::ImageFormat::Png,
    )
    .with_context(|| format!("could not write {}", partial.display()));
    name_whole(&partial, path, written)
}

/// Gives a file `written` at `partial` its name, or deletes what's there of
/// one that couldn't be: a full disk would keep each try's.
fn name_whole(partial: &Path, path: &Path, written: Result<()>) -> Result<()> {
    let named = written.and_then(|()| {
        std::fs::rename(partial, path)
            .with_context(|| format!("could not write {}", path.display()))
    });
    if named.is_err() {
        let _ = std::fs::remove_file(partial);
    }
    named
}

/// The frames a second `frames` came at, from the first to the last.
fn frame_rate(frames: &[Frame]) -> f64 {
    match (frames.first(), frames.last()) {
        (Some(first), Some(last)) if frames.len() > 1 => {
            let seconds = last.at.saturating_duration_since(first.at).as_secs_f64();
            if seconds > 0.0 {
                (frames.len() - 1) as f64 / seconds
            } else {
                0.0
            }
        }
        _ => 0.0,
    }
}

/// `taken` at `quality`, encoded again as H264: smaller, fewer frames a
/// second, or a smaller share of its bitrate. None when the quality asks
/// for nothing less than the stream's own, so it's saved as it came.
///
/// The bitrate aimed for is the stream's over the clip, times the share
/// chosen, times the share of its pixels a second kept.
fn encoded(taken: &Taken, quality: Quality) -> Result<Option<Taken>> {
    use crate::encode::{Colours, Effort, Encoder};
    let (width, height) = (taken.width, taken.height);
    let size = if quality.height > 0 && quality.height < height {
        crate::picture::fit(width, height, (width, quality.height))
    } else {
        (width, height)
    };
    let source_fps = frame_rate(&taken.frames);
    // A little over, as frames come a little early or late.
    let fewer = quality.fps > 0 && source_fps > f64::from(quality.fps) * 1.1;
    let percent = quality.percent.clamp(1, 100);
    if size == (width, height) && !fewer && percent == 100 {
        return Ok(None);
    }
    let (Some(first), Some(last)) = (taken.frames.first(), taken.frames.last()) else {
        return Ok(None);
    };
    let fps = if fewer {
        quality.fps
    } else {
        source_fps.round().max(1.0) as u32
    };
    let seconds = last
        .at
        .saturating_duration_since(first.at)
        .as_secs_f64()
        .max(1.0 / f64::from(fps));
    let bytes: usize = taken.frames.iter().map(|frame| frame.data.len()).sum();
    let source_kbps = bytes as f64 * 8.0 / 1000.0 / seconds;
    let pixels = f64::from(size.0 * size.1) / f64::from((width * height).max(1));
    let frames = if fewer {
        f64::from(fps) / source_fps
    } else {
        1.0
    };
    let kbps = (source_kbps * f64::from(percent) / 100.0 * pixels * frames).max(150.0) as u32;
    // One thread, so each frame decodes at once rather than a few later.
    let mut decoder = crate::decode::Decoder::with_threads(taken.codec, 1)?;
    let mut encoder = Encoder::new(
        backcord_discord::rtp::Codec::H264,
        size.0,
        size.1,
        fps,
        kbps,
        Effort::Light,
        false,
        // As a stream's, so the editor decodes it as the clips saved as
        // they came.
        Colours::of_stream(size.1),
    )?;
    let source_colours = Colours::of_stream(height);
    let interval = Duration::from_secs_f64(1.0 / f64::from(fps));
    let mut rgba = vec![0u8; size.0 as usize * size.1 as usize * 4];
    let mut out: Vec<Frame> = Vec::new();
    let mut due = first.at;
    let mut last_key: Option<Instant> = None;
    for frame in &taken.frames {
        let picture = match decoder.decode(&frame.data) {
            Ok(Some(picture)) => picture,
            Ok(None) => continue,
            Err(error) => {
                tracing::debug!(%error, "a clip's frame didn't decode");
                continue;
            }
        };
        if fewer {
            // Within a quarter of a frame of when the next is due.
            if frame.at + interval / 4 < due {
                continue;
            }
            due += interval;
            if due < frame.at {
                due = frame.at + interval;
            }
        }
        picture
            .i420()
            .to_rgba_as(&mut rgba, size.0, size.1, source_colours);
        let keyframe = last_key
            .is_none_or(|key| frame.at.saturating_duration_since(key) >= Duration::from_secs(2));
        let pts = u64::from(frame.rtp.wrapping_sub(first.rtp));
        let Some(encoded) = encoder.encode(&rgba, pts, keyframe)? else {
            continue;
        };
        if out.is_empty() && !encoded.keyframe {
            continue;
        }
        if encoded.keyframe {
            last_key = Some(frame.at);
        }
        out.push(Frame {
            at: frame.at,
            rtp: frame.rtp,
            keyframe: encoded.keyframe,
            data: encoded.data.into(),
        });
    }
    if out.is_empty() {
        anyhow::bail!("no frame of the clip could be encoded again");
    }
    Ok(Some(Taken {
        codec: backcord_discord::rtp::Codec::H264,
        width: size.0,
        height: size.1,
        frames: out,
        audio: taken.audio.clone(),
    }))
}

/// Writes `taken` as an MP4 file at `path`, its folder made if missing,
/// through a file beside it that takes its name once whole.
fn write(taken: &Taken, path: &Path) -> Result<()> {
    write_with(path, |out| mp4::write(taken, out))
}

/// Writes an MP4 file at `path` with `write`, its folder made if missing,
/// through a file beside it that takes its name once whole.
fn write_with(
    path: &Path,
    write: impl FnOnce(&mut std::io::BufWriter<std::fs::File>) -> Result<()>,
) -> Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)
            .with_context(|| format!("could not make {}", folder.display()))?;
    }
    let partial = path.with_extension("mp4.part");
    let file = std::fs::File::create(&partial)
        .with_context(|| format!("could not write {}", partial.display()))?;
    let mut out = std::io::BufWriter::new(file);
    let written = write(&mut out).and_then(|()| {
        use std::io::Write;
        out.flush()?;
        Ok(())
    });
    drop(out);
    name_whole(&partial, path, written)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encode::{Colours, Effort, Encoder};

    /// Two seconds of moving colour at 30 a second, a keyframe every half
    /// second, and Opus sound beside it for the first one and a half,
    /// kept by a recorder of `seconds`.
    fn record(codec: Codec, seconds: u32) -> Arc<Recorder> {
        let recorder = Recorder::new(seconds);
        let (width, height) = (128, 72);
        let mut encoder = Encoder::new(
            codec,
            width,
            height,
            30,
            800,
            Effort::Light,
            false,
            Colours::Bt601,
        )
        .unwrap();
        let mut opus = backcord_discord::opus::Encoder::new(
            2,
            backcord_discord::opus::Application::Audio,
            96_000,
        )
        .unwrap();
        let tone: Vec<f32> = (0..1920)
            .map(|at| ((at / 2) as f32 * 0.05).sin() * 0.2)
            .collect();
        let mut packet = vec![0; 4000];
        let start = Instant::now();
        let mut rgba = vec![0u8; (width * height * 4) as usize];
        for frame in 0..60u64 {
            for (index, pixel) in rgba.chunks_exact_mut(4).enumerate() {
                pixel.copy_from_slice(&[(index as u64 + frame * 8) as u8, 90, 200, 255]);
            }
            let pts = frame * 3000;
            let encoded = encoder
                .encode(&rgba, pts, frame % 15 == 0)
                .unwrap()
                .unwrap();
            let at = start + Duration::from_millis(frame * 1000 / 30);
            recorder.frame(
                codec,
                (width, height),
                (pts as u32, encoded.keyframe),
                at,
                encoded.data,
            );
            // The rest is a gap the clip fills with silence.
            if frame < 45 && frame % 2 == 0 {
                for _ in 0..3 {
                    let size = opus.encode_float(&tone, &mut packet).unwrap();
                    recorder.sound_at(at, &packet[..size]);
                }
            }
        }
        recorder
    }

    fn saved(recorder: &Arc<Recorder>) -> PathBuf {
        let folder = tempfile::tempdir().unwrap().keep();
        recorder.save(folder.join("clip.mp4"));
        for _ in 0..500 {
            if let Some(result) = recorder.results().pop() {
                return result.unwrap();
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("the clip wasn't saved");
    }

    /// Opens the clip as BACKCORD plays a video: its size, how long it
    /// plays, its sound, and how many pictures decode.
    fn played(path: &Path) -> (u32, u32, u64, Option<(u32, usize)>, usize) {
        let bytes = std::fs::read(path).unwrap();
        assert!(crate::video::is_video(&bytes));
        let mut video = crate::video::Video::open(std::io::Cursor::new(bytes), true).unwrap();
        let mut pictures = 0;
        loop {
            match video.decode().unwrap() {
                crate::video::Next::Picture(_) => pictures += 1,
                crate::video::Next::Sound(_) => {}
                crate::video::Next::End => break,
            }
        }
        (
            video.width,
            video.height,
            video.duration_ms.unwrap_or_default(),
            video.sound,
            pictures,
        )
    }

    #[test]
    fn an_h264_clip_plays_with_its_sound() {
        let recorder = record(Codec::H264, 30);
        let path = saved(&recorder);
        let (width, height, duration, sound, pictures) = played(&path);
        assert_eq!((width, height), (128, 72));
        assert!((1900..=2100).contains(&duration), "{duration} ms");
        assert_eq!(sound, Some((48_000, 2)));
        assert_eq!(pictures, 60);
        assert!(!path.with_extension("mp4.part").exists());
    }

    /// The recorded AV1 stream, 320 by 180, a temporal unit a frame at 30
    /// a second, the first a keyframe, kept by a recorder.
    fn record_av1() -> Arc<Recorder> {
        let file = std::fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing/fixtures/stream-av1.obu"),
        )
        .unwrap();
        let mut units: Vec<Vec<u8>> = vec![];
        let mut rest = &file[..];
        while let Some(&header) = rest.first() {
            let (mut size, mut used) = (0usize, 0);
            while rest[1 + used] & 0x80 != 0 {
                size |= usize::from(rest[1 + used] & 0x7f) << (7 * used);
                used += 1;
            }
            size |= usize::from(rest[1 + used]) << (7 * used);
            let length = 2 + used + size;
            // A temporal delimiter (type 2) starts each unit.
            if (header >> 3) & 0x0f == 2 {
                units.push(vec![]);
            }
            units.last_mut().unwrap().extend_from_slice(&rest[..length]);
            rest = &rest[length..];
        }
        let recorder = Recorder::new(30);
        let start = Instant::now();
        for (index, unit) in units.iter().enumerate() {
            let at = start + Duration::from_millis(index as u64 * 1000 / 30);
            recorder.frame(
                Codec::Av1,
                (320, 180),
                (index as u32 * 3000, index == 0),
                at,
                unit,
            );
        }
        recorder
    }

    #[test]
    fn the_editor_shows_and_redraws_an_av1_clip() {
        let path = saved(&record_av1());
        let clip = edit::Clip::open(&path).unwrap();
        assert!(clip.can_redraw());
        let (width, height, rgba) = clip.preview(&edit::Edit::default(), 500, 640).unwrap();
        assert_eq!((width, height), (320, 180));
        assert_eq!(rgba.len(), 320 * 180 * 4);
        let cropped = edit::Edit {
            crop: edit::Crop::Ratio(1, 1),
            ..edit::Edit::default()
        };
        let (width, height, _) = clip.preview(&cropped, 500, 640).unwrap();
        assert_eq!((width, height), (180, 180));
        let drawn = path.with_file_name("drawn.mp4");
        clip.export(&cropped, &drawn).unwrap();
        let (width, height, _, _, pictures) = played(&drawn);
        assert_eq!((width, height), (180, 180));
        assert!(pictures > 0);
    }

    #[test]
    fn a_vp8_clip_plays() {
        let recorder = record(Codec::Vp8, 30);
        let (width, height, _, sound, pictures) = played(&saved(&recorder));
        assert_eq!((width, height, sound.is_some()), (128, 72, true));
        assert_eq!(pictures, 60);
    }

    #[test]
    fn a_clip_is_saved_at_the_quality_chosen() {
        let recorder = record(Codec::Vp8, 30);
        let taken = recorder.take().unwrap();
        assert!(encoded(&taken, Quality::SOURCE).unwrap().is_none());
        // Larger than the stream: still the stream's own.
        let larger = Quality {
            height: 1080,
            fps: 60,
            percent: 100,
        };
        assert!(encoded(&taken, larger).unwrap().is_none());
        let lower = Quality {
            height: 36,
            fps: 15,
            percent: 50,
        };
        let smaller = encoded(&taken, lower).unwrap().unwrap();
        assert_eq!(smaller.codec, Codec::H264);
        assert_eq!((smaller.width, smaller.height), (64, 36));
        assert!(smaller.frames[0].keyframe);
        assert!(
            (29..=31).contains(&smaller.frames.len()),
            "{}",
            smaller.frames.len()
        );
        // Written as a save writes it, without the quality every test's
        // saves share.
        let path = tempfile::tempdir().unwrap().keep().join("clip.mp4");
        write(&smaller, &path).unwrap();
        let (width, height, duration, sound, pictures) = played(&path);
        assert_eq!((width, height), (64, 36));
        assert!((1900..=2100).contains(&duration), "{duration} ms");
        assert_eq!(sound, Some((48_000, 2)));
        assert_eq!(pictures, smaller.frames.len());
    }

    /// A clip encoded again keeps the colours of a stream its height: the
    /// editor, which can't tell it from one saved as it came, decodes it so.
    #[test]
    fn a_clip_encoded_again_keeps_its_colours() {
        let recorder = Recorder::new(30);
        let (width, height) = (640, 480);
        let colours = Colours::of_stream(height);
        let mut encoder = Encoder::new(
            Codec::H264,
            width,
            height,
            30,
            2000,
            Effort::Light,
            false,
            colours,
        )
        .unwrap();
        let rgba: Vec<u8> = [200u8, 40, 40, 255].repeat((width * height) as usize);
        let start = Instant::now();
        for frame in 0..30u64 {
            let pts = frame * 3000;
            let encoded = encoder.encode(&rgba, pts, frame == 0).unwrap().unwrap();
            let at = start + Duration::from_millis(frame * 1000 / 30);
            recorder.frame(
                Codec::H264,
                (width, height),
                (pts as u32, encoded.keyframe),
                at,
                encoded.data,
            );
        }
        let taken = recorder.take().unwrap();
        let fewer = Quality {
            height: 0,
            fps: 10,
            percent: 100,
        };
        let again = encoded(&taken, fewer).unwrap().unwrap();
        assert_eq!((again.width, again.height), (width, height));
        let mut decoder = crate::decode::Decoder::with_threads(Codec::H264, 1).unwrap();
        let mut out = vec![0u8; rgba.len()];
        for frame in &again.frames {
            if let Some(picture) = decoder.decode(&frame.data).unwrap() {
                picture.i420().to_rgba_as(&mut out, width, height, colours);
            }
        }
        let middle = ((height / 2 * width + width / 2) * 4) as usize;
        for (channel, (&got, &sent)) in out[middle..middle + 3].iter().zip(&rgba[..3]).enumerate() {
            assert!(
                got.abs_diff(sent) <= 6,
                "channel {channel}: {got} for {sent}"
            );
        }
    }

    #[test]
    fn a_clip_starts_at_the_last_keyframe_before_its_length() {
        // A second's clip of two seconds: the keyframes came every half
        // second, so it keeps from the one at 0.5 s.
        let recorder = record(Codec::H264, 1);
        let ring = lock(&recorder.ring);
        assert!(ring.frames.front().unwrap().keyframe);
        assert_eq!(ring.frames.len(), 45);
        assert_eq!(ring.keyframes.len(), 3);
        drop(ring);
        let (_, _, duration, _, pictures) = played(&saved(&recorder));
        assert_eq!(pictures, 45);
        assert!((1400..=1600).contains(&duration), "{duration} ms");
    }

    /// A stream that ends while its clip is saved waits for it.
    #[test]
    fn finishing_waits_for_the_clip_being_saved() {
        let recorder = record(Codec::H264, 30);
        let path = tempfile::tempdir().unwrap().keep().join("clip.mp4");
        recorder.save(path.clone());
        assert_eq!(recorder.finish(), vec![Ok(path.clone())]);
        assert!(path.exists());
        assert!(recorder.finish().is_empty(), "said once");
    }

    #[test]
    fn off_it_keeps_nothing_and_saves_nothing() {
        let recorder = record(Codec::H264, 0);
        assert_eq!(lock(&recorder.ring).frames.len(), 0);
        recorder.save(PathBuf::from("never.mp4"));
        assert_eq!(
            recorder.results(),
            vec![Err("Nothing to clip yet".to_owned())]
        );
        let recorder = record(Codec::H264, 30);
        recorder.set_seconds(0);
        assert_eq!(lock(&recorder.ring).bytes, 0);
    }

    #[test]
    fn asks_for_a_keyframe_when_none_came_for_twice_its_length() {
        let recorder = Recorder::new(1);
        let start = Instant::now();
        let frame = |ms: u64, keyframe: bool| {
            recorder.frame(
                Codec::H264,
                (16, 16),
                (0, keyframe),
                start + Duration::from_millis(ms),
                &[0, 0, 0, 1, 0x65],
            )
        };
        assert!(!frame(0, true));
        assert!(!frame(1500, false));
        assert!(frame(2100, false));
        // Not again at once.
        assert!(!frame(2200, false));
        assert!(!frame(2300, true));
    }

    #[test]
    fn asks_for_a_keyframe_while_it_has_none_to_start_from() {
        let recorder = Recorder::new(2);
        let start = Instant::now();
        let frame = |ms: u64, keyframe: bool| {
            recorder.frame(
                Codec::H264,
                (16, 16),
                (0, keyframe),
                start + Duration::from_millis(ms),
                &[0, 0, 0, 1, 0x41],
            )
        };
        assert!(frame(0, false), "joined between keyframes");
        assert!(!frame(500, false), "not again at once");
        assert!(frame(1000, false), "again after half its length");
        assert!(!frame(1100, true));
        assert!(!frame(1200, false), "one came");
    }

    /// A still needs nothing kept for clips, and makes its folder.
    #[test]
    fn a_still_is_saved_with_clips_off() {
        let recorder = Recorder::new(0);
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("stills").join("one.png");
        let (y, u, v) = (
            vec![235u8; 64 * 36],
            vec![128u8; 32 * 18],
            vec![128u8; 32 * 18],
        );
        let picture = crate::picture::I420 {
            width: 64,
            height: 36,
            y: &y,
            u: &u,
            v: &v,
            strides: [64, 32, 32],
        };
        recorder.save_still(&picture, path.clone());
        assert_eq!(recorder.finish(), [Ok(path.clone())]);
        let still = image::open(&path).unwrap().to_rgba8();
        assert_eq!(still.dimensions(), (64, 36));
        assert!(still.get_pixel(30, 20).0[..3].iter().all(|&c| c > 245));
    }

    #[test]
    fn a_screenshot_is_the_newest_picture_as_a_png() {
        let recorder = record(Codec::H264, 30);
        let path = tempfile::tempdir().unwrap().keep().join("still.png");
        recorder.save(path.clone());
        for _ in 0..500 {
            if let Some(result) = recorder.results().pop() {
                assert_eq!(result.unwrap(), path);
                let still = image::open(&path).unwrap();
                assert_eq!((still.width(), still.height()), (128, 72));
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("the screenshot wasn't saved");
    }

    #[test]
    fn the_voice_is_a_track_of_its_own_and_an_edit_trims_and_mutes() {
        set_length(30);
        set_voice(true);
        let recorder = record(Codec::H264, 30);
        let first = recorder.take().unwrap().frames[0].at;
        let tone: Vec<f32> = (0..480).map(|at| (at as f32 * 0.1).sin() * 0.3).collect();
        for block in 0..200u32 {
            voice::feed_for_test(first + Duration::from_millis(u64::from(block) * 10), &tone);
        }
        let path = saved(&recorder);
        set_voice(false);
        set_length(0);
        let clip = edit::Clip::open(&path).unwrap();
        assert_eq!(clip.tracks(), [STREAM_AUDIO, SPEAKER]);
        assert!(
            (1900..=2100).contains(&clip.length_ms()),
            "{}",
            clip.length_ms()
        );
        assert_eq!(clip.size(), (128, 72));

        // Trimmed to the keyframe at half a second, the voice muted: no
        // decoding.
        let folder = tempfile::tempdir().unwrap().keep();
        let trimmed = folder.join("trimmed.mp4");
        let cut = edit::Edit {
            start_ms: 600,
            end_ms: 1600,
            muted: vec![1],
            ..edit::Edit::default()
        };
        clip.export(&cut, &trimmed).unwrap();
        let again = edit::Clip::open(&trimmed).unwrap();
        assert_eq!(again.tracks(), [STREAM_AUDIO]);
        assert!(
            (1000..=1600).contains(&again.length_ms()),
            "{}",
            again.length_ms()
        );
        let (_, _, _, sound, pictures) = played(&trimmed);
        assert_eq!(sound, Some((48_000, 2)));
        assert!((30..=48).contains(&pictures), "{pictures}");

        // A crop and a picture over it: drawn again from H264.
        let drawn = folder.join("drawn.mp4");
        let red: Arc<[u8]> = [255, 0, 0, 255].repeat(16).into();
        let redraw = edit::Edit {
            start_ms: 0,
            end_ms: 1000,
            crop: edit::Crop::Ratio(9, 16),
            overlays: vec![edit::Overlay {
                width: 4,
                height: 4,
                rgba: red,
                x: 0.5,
                y: 0.5,
                scale: 0.5,
            }],
            ..edit::Edit::default()
        };
        let (width, height, rgba) = clip.preview(&redraw, 500, 640).unwrap();
        assert_eq!((width, height), (40, 72));
        let middle = ((height / 2 * width + width / 2) * 4) as usize;
        assert_eq!(&rgba[middle..middle + 3], [255, 0, 0]);
        clip.export(&redraw, &drawn).unwrap();
        let (width, height, duration, sound, pictures) = played(&drawn);
        assert_eq!((width, height), (40, 72));
        assert!((900..=1100).contains(&duration), "{duration} ms");
        assert!(sound.is_some());
        assert!((28..=32).contains(&pictures), "{pictures}");
        let again = edit::Clip::open(&drawn).unwrap();
        assert_eq!(again.tracks(), [STREAM_AUDIO, SPEAKER]);

        // Starting after its end is refused.
        let nothing = edit::Edit {
            start_ms: 5000,
            ..edit::Edit::default()
        };
        assert!(clip.export(&nothing, &folder.join("never.mp4")).is_err());
        assert!(!folder.join("never.mp4").exists());
    }

    /// The stream's recorder is in a worker process, the microphone in
    /// BACKCORD's: the voice handed over is the clip's Speaker track.
    #[test]
    fn a_voice_handed_over_is_in_the_clip() {
        use base64::Engine;
        let recorder = record(Codec::H264, 30);
        let opus = base64::engine::general_purpose::STANDARD.encode([0xfc, 1, 2]);
        recorder.give_voice(&[(0, opus), (3_600_000, "not base64".into())]);
        let taken = recorder.take().unwrap();
        let speaker = taken.audio.iter().find(|track| track.name == SPEAKER);
        assert_eq!(speaker.unwrap().frames.len(), 1);
        assert_eq!(&*speaker.unwrap().frames[0].1, [0xfc, 1, 2]);
    }

    #[test]
    fn auto_clips_wait_for_several_voices_and_spacing() {
        let mut lively = Lively::default();
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        assert!(!lively.voices(at(0), 2, 30));
        assert!(!lively.voices(at(100), 3, 30));
        assert!(!lively.voices(at(1000), 3, 30));
        // A pause in the voices starts the count again.
        assert!(!lively.voices(at(1200), 1, 30));
        assert!(!lively.voices(at(1300), 4, 30));
        assert!(lively.voices(at(2900), 4, 30));
        // Not again within the clip's length.
        assert!(!lively.voices(at(3000), 3, 30));
        assert!(!lively.voices(at(5000), 3, 30));
        assert!(!lively.voices(at(40_000), 3, 30));
        assert!(lively.voices(at(63_000), 3, 30));
        assert!(is_auto(Path::new("x/Auto Clip 2026-12-02 09-05-07.mp4")));
        assert!(!is_auto(Path::new("x/Clip 2026-12-02 09-05-07.mp4")));
    }

    #[test]
    fn an_edited_clip_is_named_beside_its_own() {
        let folder = tempfile::tempdir().unwrap();
        let clip = folder.path().join("Clip a.mp4");
        assert_eq!(
            edited_name(&clip),
            folder.path().join("Clip a (edited).mp4")
        );
        // The first may still be on its way to the disk.
        assert_eq!(
            edited_name(&clip),
            folder.path().join("Clip a (edited 2).mp4")
        );
        std::fs::write(folder.path().join("Clip a (edited 3).mp4"), b"x").unwrap();
        assert_eq!(
            edited_name(&clip),
            folder.path().join("Clip a (edited 4).mp4")
        );
    }

    #[test]
    fn clips_are_named_and_listed_newest_first() {
        use chrono::TimeZone;
        let at = chrono::Local
            .with_ymd_and_hms(2026, 12, 2, 9, 5, 7)
            .unwrap();
        assert_eq!(file_name(at), "Clip 2026-12-02 09-05-07.mp4");
        let path = PathBuf::from("/clips").join(file_name(at));
        assert_eq!(unused(path.clone()), path);
        assert_eq!(
            unused(path.clone()),
            path.with_file_name("Clip 2026-12-02 09-05-07 (2).mp4")
        );
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("Clip a.mp4"), b"12").unwrap();
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(folder.path().join("Clip b.MP4"), b"1234").unwrap();
        std::fs::write(folder.path().join("notes.txt"), b"x").unwrap();
        let listed = list(folder.path());
        let names: Vec<_> = listed
            .iter()
            .map(|clip| {
                clip.path
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert_eq!(names, ["Clip b.MP4", "Clip a.mp4"]);
        assert_eq!(listed[0].bytes, 4);
        assert!(list(&folder.path().join("missing")).is_empty());
    }
}
