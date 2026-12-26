//! BACKCORD's own media in the sound of a screen it shares: videos and voice
//! messages played in the window reach the stream, while the call's voices,
//! its soundboard and BACKCORD's notification sounds stay out of it.
//!
//! Capturing the system's sound leaves out every BACKCORD process, the call
//! included, so viewers never hear the call echoed back
//! ([`crate::stream_audio`]). What BACKCORD plays as media is handed to the
//! stream's mixer instead, as it goes to the speakers: each player writes
//! what it plays into a lane of a small ring buffer, which the sharing
//! worker reads every 20 ms. Videos play in a worker process of their own
//! ([`crate::video_player`]) and voice messages in BACKCORD itself, so the
//! lanes live in a memory-mapped file, as the video frames do
//! ([`crate::frames`]): BACKCORD creates it when it starts sharing and
//! removes it when sharing stops; nothing is written while the stream
//! doesn't share its sound.
//!
//! Each lane has one writer and one reader, which never wait for each other.
//! Its samples are interleaved stereo at [`RATE`], the rate of the stream's
//! sound and of every player here, kept as atomic words so a writer and the
//! reader in another process never race on them.

use std::{
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicU32, AtomicU64, Ordering},
    },
};

use anyhow::{Context, Result, ensure};
use memmap2::MmapMut;
use tokio::sync::watch;

use crate::audio_io::RATE;

const MAGIC: u32 = u32::from_le_bytes(*b"TKMX");
/// The file's header, then each lane's, are this long.
const HEADER: usize = 64;
/// Samples a lane holds: 250 ms of stereo, past the 200 ms the mixer keeps
/// and the 100 ms a player queues for its speakers at once.
const CAPACITY: usize = RATE as usize / 4 * 2;
const LANES: usize = 3;

/// Which player writes into a lane: one of each plays at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lane {
    /// The video playing in the conversation view.
    Video = 0,
    VoiceMessage = 1,
    /// A video file shared as the screen, played by the sharing worker
    /// itself while a video in the conversation view may play too.
    SharedFile = 2,
}

#[repr(C)]
struct Header {
    magic: u32,
    lanes: u32,
    capacity: u32,
    /// 1 while the stream mixes the lanes in; until then nothing's written.
    listening: AtomicU32,
}

#[repr(C)]
struct LaneHeader {
    /// Samples ever written, and read: the writer moves the first, the
    /// reader the second.
    written: AtomicU64,
    read: AtomicU64,
}

const _: () = assert!(size_of::<Header>() <= HEADER && size_of::<LaneHeader>() <= HEADER);

/// The file's size.
const SIZE: usize = HEADER + LANES * (HEADER + CAPACITY * 4);

/// The lanes, mapped.
pub struct Mix {
    map: MmapMut,
}

impl std::fmt::Debug for Mix {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Mix").finish_non_exhaustive()
    }
}

impl Mix {
    fn map(file: &File) -> Result<Self> {
        // SAFETY: only BACKCORD's own processes open the file, and they touch
        // it through atomics alone.
        let map = unsafe { MmapMut::map_mut(file) }.context("could not map the stream's mix")?;
        ensure!(map.len() >= SIZE, "the stream's mix file is too short");
        let mix = Self { map };
        let header = mix.header();
        ensure!(
            header.magic == MAGIC
                && header.lanes as usize == LANES
                && header.capacity as usize == CAPACITY,
            "not a stream's mix file"
        );
        Ok(mix)
    }

    /// Opens the lanes BACKCORD created at `path`.
    pub fn open(path: &Path) -> Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .context("could not open the stream's mix")?;
        Self::map(&file)
    }

    fn header(&self) -> &Header {
        // SAFETY: the map is at least SIZE bytes, page aligned, and Header is
        // plain integers.
        unsafe { &*self.map.as_ptr().cast::<Header>() }
    }

    /// A lane's counters and samples.
    fn lane(&self, lane: usize) -> (&LaneHeader, &[AtomicU32]) {
        let start = HEADER + lane.min(LANES - 1) * (HEADER + CAPACITY * 4);
        // SAFETY: Mix::map checked the file holds every lane; each starts 64
        // bytes into a page-aligned map, so it's aligned for its atomics, and
        // the map lives as long as the borrow.
        unsafe {
            let at = self.map.as_ptr().add(start);
            (
                &*at.cast::<LaneHeader>(),
                std::slice::from_raw_parts(at.add(HEADER).cast::<AtomicU32>(), CAPACITY),
            )
        }
    }

    /// Whether the stream mixes the lanes in now.
    pub fn listening(&self) -> bool {
        self.header().listening.load(Ordering::Relaxed) == 1
    }

    /// Adds `samples`, interleaved stereo at [`RATE`], to `lane`, while the
    /// stream listens. What doesn't fit, while the stream doesn't read, is
    /// dropped.
    pub fn push(&self, lane: Lane, samples: impl ExactSizeIterator<Item = f32>) {
        if !self.listening() {
            return;
        }
        let (counts, ring) = self.lane(lane as usize);
        let written = counts.written.load(Ordering::Relaxed);
        let read = counts.read.load(Ordering::Acquire);
        let held = written.saturating_sub(read).min(CAPACITY as u64) as usize;
        let fits = (CAPACITY - held).min(samples.len());
        for (at, sample) in (written..).zip(samples.take(fits)) {
            ring[(at % CAPACITY as u64) as usize].store(sample.to_bits(), Ordering::Relaxed);
        }
        counts
            .written
            .store(written + fits as u64, Ordering::Release);
    }
}

/// The stream's side: it mixes the lanes into its sound while it lives.
pub struct Reader {
    mix: Arc<Mix>,
    /// Each lane mixes in once it has [`Reader::mix_into`]'s `primed`
    /// samples waiting, until it runs dry.
    primed: [bool; LANES],
}

impl Reader {
    /// Starts mixing the lanes in: players write from now on, and what they
    /// left from before is dropped.
    pub fn new(mix: Arc<Mix>) -> Self {
        for lane in 0..LANES {
            let (counts, _) = mix.lane(lane);
            counts
                .read
                .store(counts.written.load(Ordering::Acquire), Ordering::Release);
        }
        mix.header().listening.store(1, Ordering::Relaxed);
        Self {
            mix,
            primed: [false; LANES],
        }
    }

    /// Adds the next `out.len()` samples of each lane with at least
    /// `primed` waiting to `out`, keeping at most `backlog` waiting so a
    /// player's clock drifting from the stream's never grows into delay.
    /// True when a lane had sound.
    pub fn mix_into(&mut self, out: &mut [f32], primed: usize, backlog: usize) -> bool {
        let mut heard = false;
        for (lane, ready) in self.primed.iter_mut().enumerate() {
            let (counts, ring) = self.mix.lane(lane);
            let written = counts.written.load(Ordering::Acquire);
            let mut read = counts.read.load(Ordering::Relaxed);
            // A writer gone wrong, or more waiting than kept: on from the
            // newest.
            let keep = backlog.min(CAPACITY) as u64;
            if written < read || written - read > keep {
                read = written.saturating_sub(keep);
            }
            let waiting = (written - read) as usize;
            *ready |= waiting >= primed;
            if !*ready {
                counts.read.store(read, Ordering::Release);
                continue;
            }
            let taken = waiting.min(out.len());
            heard |= taken > 0;
            for (at, mixed) in (read..).zip(out[..taken].iter_mut()) {
                *mixed +=
                    f32::from_bits(ring[(at % CAPACITY as u64) as usize].load(Ordering::Relaxed));
            }
            counts.read.store(read + taken as u64, Ordering::Release);
            // Ran dry: wait to fill up again rather than crackle.
            *ready = taken == out.len();
        }
        heard
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.mix.header().listening.store(0, Ordering::Relaxed);
    }
}

/// The lanes of the screen this BACKCORD shares, for its own players.
static CURRENT: Mutex<Option<Arc<Mix>>> = Mutex::new(None);
/// Where they are, for a video's worker to open.
static PLACE: LazyLock<watch::Sender<Option<PathBuf>>> = LazyLock::new(|| watch::Sender::new(None));

/// The lanes of a screen BACKCORD shares, until dropped: then the file goes,
/// and players stop writing.
pub struct Published {
    mix: Arc<Mix>,
    name: crate::frames::Name,
}

impl std::fmt::Debug for Published {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Published")
            .field("path", &self.path())
            .finish_non_exhaustive()
    }
}

impl Published {
    /// Creates the lanes for a screen about to be shared, which BACKCORD's
    /// players write into from now on, and its workers once told.
    pub fn create() -> Result<Self> {
        let (file, name) = crate::frames::create_file("backcord-mix-")
            .context("could not create the stream's mix")?;
        file.set_len(SIZE as u64)
            .context("could not size the stream's mix")?;
        {
            // SAFETY: the file was just created and no one else has it yet.
            let mut map =
                unsafe { MmapMut::map_mut(&file) }.context("could not map the stream's mix")?;
            map[..4].copy_from_slice(&MAGIC.to_ne_bytes());
            map[4..8].copy_from_slice(&(LANES as u32).to_ne_bytes());
            map[8..12].copy_from_slice(&(CAPACITY as u32).to_ne_bytes());
        }
        // A video's worker runs with fewer rights than BACKCORD.
        #[cfg(windows)]
        if let Err(error) = crate::confine::let_low_write(&name) {
            tracing::warn!(%error, "a video's sound may not reach the shared screen");
        }
        let mix = Arc::new(Mix::map(&file)?);
        *CURRENT
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(mix.clone());
        let published = Self { mix, name };
        PLACE.send_replace(Some(published.path()));
        Ok(published)
    }

    /// Where the sharing worker and a video's worker open the lanes.
    pub fn path(&self) -> PathBuf {
        self.name.to_path_buf()
    }
}

impl Drop for Published {
    fn drop(&mut self) {
        let mut current = CURRENT
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // A share started since keeps its own.
        if current
            .as_ref()
            .is_some_and(|mix| Arc::ptr_eq(mix, &self.mix))
        {
            *current = None;
            PLACE.send_replace(None);
        }
    }
}

/// Where the lanes of the screen this BACKCORD shares are, if it shares one.
pub fn place() -> Option<PathBuf> {
    PLACE.borrow().clone()
}

/// Changes of [`place`], as sharing starts and stops.
pub fn follow() -> watch::Receiver<Option<PathBuf>> {
    PLACE.subscribe()
}

/// Adds what one of this process's players plays to the screen it shares,
/// if it shares one with its sound.
pub fn feed(lane: Lane, samples: impl ExactSizeIterator<Item = f32>) {
    let current = CURRENT
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    if let Some(mix) = current {
        mix.push(lane, samples);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const FRAME: usize = RATE as usize / 50 * 2;

    /// The tests that share a screen, one at a time: BACKCORD shares one.
    static SHARING: Mutex<()> = Mutex::new(());

    pub(crate) fn sharing() -> std::sync::MutexGuard<'static, ()> {
        SHARING
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    #[test]
    fn a_player_reaches_the_stream_only_while_it_listens() {
        let _sharing = sharing();
        let published = Published::create().unwrap();
        let reader_side = Arc::new(Mix::open(&published.path()).unwrap());
        // Another process's view of the same file.
        let player = Mix::open(&published.path()).unwrap();
        player.push(Lane::Video, std::iter::repeat_n(0.5, FRAME * 2));
        let mut reader = Reader::new(reader_side.clone());
        let mut out = vec![0.0; FRAME];
        assert!(
            !reader.mix_into(&mut out, FRAME * 2, FRAME * 10),
            "nothing from before"
        );
        assert!(player.listening());
        player.push(Lane::Video, std::iter::repeat_n(0.5, FRAME * 2));
        feed(Lane::VoiceMessage, std::iter::repeat_n(0.25, FRAME * 2));
        out.fill(0.0);
        assert!(reader.mix_into(&mut out, FRAME * 2, FRAME * 10));
        assert!(
            out.iter().all(|&sample| sample == 0.75),
            "both lanes mix in"
        );
        drop(reader);
        assert!(!player.listening(), "the stream stopped listening");
        player.push(Lane::Video, std::iter::repeat_n(0.5, FRAME));
        let (counts, _) = reader_side.lane(Lane::Video as usize);
        assert_eq!(
            counts.written.load(Ordering::Relaxed),
            FRAME as u64 * 2,
            "nothing's written while it doesn't listen"
        );
    }

    /// A video's worker, lowered, still hands its sound to the shared screen.
    #[cfg(windows)]
    #[test]
    fn a_lowered_worker_reaches_the_stream() {
        let _sharing = sharing();
        let published = Published::create().unwrap();
        let path = published.path();
        let player = crate::confine::at_low(|| Mix::open(&path)).unwrap();
        let mut reader = Reader::new(Arc::new(Mix::open(&path).unwrap()));
        player.push(Lane::Video, std::iter::repeat_n(0.5, FRAME * 2));
        let mut out = vec![0.0; FRAME];
        assert!(reader.mix_into(&mut out, FRAME * 2, FRAME * 10));
        assert!(out.iter().all(|&sample| sample == 0.5));
    }

    #[test]
    fn a_shared_file_and_a_video_in_the_chat_write_lanes_of_their_own() {
        let _sharing = sharing();
        let published = Published::create().unwrap();
        let mix = Arc::new(Mix::open(&published.path()).unwrap());
        let mut reader = Reader::new(mix.clone());
        mix.push(Lane::Video, std::iter::repeat_n(0.5, FRAME * 2));
        mix.push(Lane::SharedFile, std::iter::repeat_n(0.25, FRAME * 2));
        let (video, _) = mix.lane(Lane::Video as usize);
        let (file, _) = mix.lane(Lane::SharedFile as usize);
        assert_eq!(video.written.load(Ordering::Relaxed), FRAME as u64 * 2);
        assert_eq!(file.written.load(Ordering::Relaxed), FRAME as u64 * 2);
        let mut out = vec![0.0; FRAME];
        assert!(reader.mix_into(&mut out, FRAME * 2, FRAME * 10));
        assert!(
            out.iter().all(|&sample| sample == 0.75),
            "neither overwrote the other"
        );
    }

    #[test]
    fn a_lane_keeps_a_bounded_backlog_and_waits_after_running_dry() {
        let _sharing = sharing();
        let published = Published::create().unwrap();
        let mix = Arc::new(Mix::open(&published.path()).unwrap());
        let mut reader = Reader::new(mix.clone());
        // More than the ring holds: the rest is dropped.
        mix.push(Lane::Video, (0..CAPACITY * 2).map(|at| at as f32));
        let (counts, _) = mix.lane(0);
        assert_eq!(counts.written.load(Ordering::Relaxed), CAPACITY as u64);
        let mut out = vec![0.0; FRAME];
        assert!(reader.mix_into(&mut out, FRAME * 2, FRAME * 10));
        // The oldest past the backlog went: it plays from the newest 200 ms.
        assert_eq!(out[0], (CAPACITY - FRAME * 10) as f32);
        // A lane that ran dry waits to fill up again.
        let mut out = vec![0.0; FRAME];
        for _ in 0..9 {
            assert!(reader.mix_into(&mut out, FRAME * 2, FRAME * 10));
        }
        mix.push(Lane::Video, std::iter::repeat_n(1.0, FRAME));
        out.fill(0.0);
        assert!(reader.mix_into(&mut out, FRAME * 2, FRAME * 10));
        mix.push(Lane::Video, std::iter::repeat_n(1.0, FRAME / 2));
        out.fill(0.0);
        assert!(
            reader.mix_into(&mut out, FRAME * 2, FRAME * 10),
            "the last half frame"
        );
        assert_eq!(out[FRAME / 2], 0.0);
        mix.push(Lane::Video, std::iter::repeat_n(1.0, FRAME));
        out.fill(0.0);
        assert!(
            !reader.mix_into(&mut out, FRAME * 2, FRAME * 10),
            "waits for 40 ms"
        );
        assert!(out.iter().all(|&sample| sample == 0.0));
    }

    #[test]
    fn sharing_again_keeps_the_new_lanes() {
        let _sharing = sharing();
        let first = Published::create().unwrap();
        let second = Published::create().unwrap();
        drop(first);
        assert_eq!(place(), Some(second.path()));
        drop(second);
        assert_eq!(place(), None);
    }
}
