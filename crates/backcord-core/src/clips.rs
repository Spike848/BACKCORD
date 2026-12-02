//! Clips, as Discord's: the last seconds of a Go Live stream, the one this
//! account shares or one it watches, saved as a video file on a keybind or
//! the call's button. While clipping is on, the stream worker keeps the
//! stream's encoded frames and its Opus sound in a [`Recorder`], as they
//! go out or come in, so a clip costs no decoding or encoding: saving
//! writes those frames into an MP4 file ([`mp4`]) on a thread of its own.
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

mod mp4;

/// The clip lengths settings offer, in seconds, as Discord's: 30 seconds
/// by default, up to 2 minutes.
pub const LENGTHS: [u32; 3] = [30, 60, 120];
/// What a recorder holds at most, whatever the stream's bitrate: past it,
/// it starts again.
const MOST_BYTES: usize = 384 << 20;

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

/// A clip's file name, as Discord titles a clip ("Clip from ..."), at the
/// local time `now`, which sorts by when it was taken.
pub fn file_name(now: chrono::DateTime<chrono::Local>) -> String {
    format!("Clip {}.mp4", now.format("%Y-%m-%d %H-%M-%S"))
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

/// A clip saved in a folder: its path, size in bytes and when it was
/// last written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub path: PathBuf,
    pub bytes: u64,
    pub modified: Option<std::time::SystemTime>,
}

/// The clips in `folder`: its MP4 files, newest first.
pub fn list(folder: &Path) -> Vec<Saved> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return vec![];
    };
    let mut clips: Vec<Saved> = entries
        .flatten()
        .filter(|entry| {
            entry
                .path()
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("mp4"))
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

/// What a clip is made of: frames from a keyframe on, all in one codec
/// and size, and the stream's Opus frames, each 20 ms, as they came.
pub(crate) struct Taken {
    pub codec: Codec,
    pub width: u32,
    pub height: u32,
    pub frames: Vec<Frame>,
    pub sound: Vec<(Instant, Arc<[u8]>)>,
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
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Recorder {
    /// A recorder keeping `seconds`, or nothing with 0.
    pub fn new(seconds: u32) -> Arc<Self> {
        Arc::new(Self {
            seconds: AtomicU32::new(seconds),
            ring: Mutex::default(),
            results: Mutex::default(),
        })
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
        let mut ring = lock(&self.ring);
        if ring.codec != Some(codec) || ring.size != (width, height) {
            ring.clear();
            ring.codec = Some(codec);
            ring.size = (width, height);
        }
        // A clip starts on a keyframe.
        if ring.frames.is_empty() && !keyframe {
            return false;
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
        let length = Duration::from_secs(seconds.into());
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
        let asked_lately = ring
            .asked
            .is_some_and(|asked| at.saturating_duration_since(asked) < length / 2);
        if stale && !asked_lately {
            ring.asked = Some(at);
            return true;
        }
        false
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
        ring.sound.push_back((at, opus.into()));
    }

    /// What a clip now would hold; none before a keyframe came.
    fn take(&self) -> Option<Taken> {
        let ring = lock(&self.ring);
        let codec = ring.codec?;
        let first = ring.frames.front()?.at;
        Some(Taken {
            codec,
            width: ring.size.0,
            height: ring.size.1,
            frames: ring.frames.iter().cloned().collect(),
            sound: ring
                .sound
                .iter()
                .filter(|(heard, _)| *heard >= first)
                .cloned()
                .collect(),
        })
    }

    /// Saves what it holds to `path`, on a thread of its own; what came
    /// of it waits in [`Self::results`].
    pub fn save(self: &Arc<Self>, path: PathBuf) {
        let Some(taken) = self.take() else {
            lock(&self.results).push(Err("Nothing to clip yet".to_owned()));
            return;
        };
        let recorder = self.clone();
        let spawned = std::thread::Builder::new()
            .name("backcord-clip".into())
            .spawn(move || {
                let result = write(&taken, &path)
                    .map(|()| path)
                    .map_err(|error| format!("{error:#}"));
                match &result {
                    Ok(path) => tracing::info!(path = %path.display(), "saved a clip"),
                    Err(error) => tracing::warn!(error, "could not save a clip"),
                }
                lock(&recorder.results).push(result);
            });
        if let Err(error) = spawned {
            lock(&self.results).push(Err(error.to_string()));
        }
    }

    /// The clips saved, or that failed, since last asked.
    pub fn results(&self) -> Vec<Outcome> {
        std::mem::take(&mut *lock(&self.results))
    }
}

/// Writes `taken` as an MP4 file at `path`, its folder made if missing,
/// through a file beside it that takes its name once whole.
fn write(taken: &Taken, path: &Path) -> Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)
            .with_context(|| format!("could not make {}", folder.display()))?;
    }
    let partial = path.with_extension("mp4.part");
    let file = std::fs::File::create(&partial)
        .with_context(|| format!("could not write {}", partial.display()))?;
    let mut out = std::io::BufWriter::new(file);
    let written = mp4::write(taken, &mut out).and_then(|()| {
        use std::io::Write;
        out.flush()?;
        Ok(())
    });
    drop(out);
    if let Err(error) = written {
        let _ = std::fs::remove_file(&partial);
        return Err(error);
    }
    std::fs::rename(&partial, path).with_context(|| format!("could not write {}", path.display()))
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

    #[test]
    fn a_vp8_clip_plays() {
        let recorder = record(Codec::Vp8, 30);
        let (width, height, _, sound, pictures) = played(&saved(&recorder));
        assert_eq!((width, height, sound.is_some()), (128, 72, true));
        assert_eq!(pictures, 60);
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
    fn clips_are_named_and_listed_newest_first() {
        use chrono::TimeZone;
        let at = chrono::Local
            .with_ymd_and_hms(2026, 12, 2, 9, 5, 7)
            .unwrap();
        assert_eq!(file_name(at), "Clip 2026-12-02 09-05-07.mp4");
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
