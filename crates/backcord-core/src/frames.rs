//! Video frames from the stream worker to the UI, through a memory-mapped
//! file both processes open. Three slots make a triple buffer: the worker
//! fills its back slot and swaps it into the middle; the UI swaps the middle
//! out when it's newer than what it shows. Neither waits for the other, and
//! neither reads a slot the other is writing.
//!
//! The file lives in the runtime directory, which is memory on Linux, and is
//! removed once the worker has it open, so the memory returns when both
//! processes let go. Windows won't remove a mapped file, so there it's a
//! temporary file, kept in memory while it fits, that goes once the last
//! process closes it.

use std::{
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicU32, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use anyhow::{Context, Result, ensure};
use memmap2::MmapMut;

const MAGIC: u32 = u32::from_le_bytes(*b"TKFR");
const HEADER: usize = 64;
const SLOTS: u32 = 3;
/// Set beside the middle slot's index when the worker put a frame there that
/// the UI hasn't taken.
const FRESH: u32 = 4;

/// The header at the start of the file; slots follow it.
#[repr(C)]
struct Header {
    magic: u32,
    capacity: u32,
    /// The middle slot's index, with [`FRESH`].
    middle: AtomicU32,
    /// The size the UI shows frames at, as [`shown_word`] packs it; 0
    /// while it shows them as they come.
    shown: AtomicU32,
    /// Each slot's frame size, as width and height in pixels.
    sizes: [[AtomicU32; 2]; SLOTS as usize],
    /// When each slot's frame shows in a video file, in milliseconds.
    times: [AtomicU64; SLOTS as usize],
}

const _: () = assert!(size_of::<Header>() <= HEADER);

/// The line a worker writes among its reports after each frame, while the
/// UI asked to be woken for frames ([`crate::picture::set_frame_wake`]):
/// the UI's side reads the slots without a wake of its own, so the reports'
/// pipe brings it.
#[cfg_attr(
    not(feature = "discord"),
    allow(dead_code, reason = "only Discord uses it")
)]
pub(crate) const FRAME_LINE: &str = "\"frame\"";

static TELL: OnceLock<fn()> = OnceLock::new();

/// Calls `tell` after each frame a [`Writer`] shows, from the thread that
/// wrote it.
#[cfg_attr(
    not(feature = "discord"),
    allow(dead_code, reason = "only Discord uses it")
)]
pub(crate) fn tell_each_frame(tell: fn()) {
    let _ = TELL.set(tell);
}

/// Set in [`Header::shown`] while frames shouldn't be made larger than
/// they come.
const KEPT_SMALL: u32 = 1 << 31;

/// A size shown, packed: width in bits 16 to 30, height below.
fn shown_word(size: Option<(u32, u32)>, grow: bool) -> u32 {
    let Some((width, height)) = size
        .filter(|&(width, height)| (1..=0x7fff).contains(&width) && (1..=0xffff).contains(&height))
    else {
        return 0;
    };
    let small = if grow { 0 } else { KEPT_SMALL };
    small | width << 16 | height
}

/// Frames the UI took none of for this long aren't seen: it takes the next
/// only once it drew the last, so the window is minimised or in the tray, or
/// something covers where they show.
const UNSEEN_AFTER: Duration = Duration::from_secs(1);
/// How often a frame is still made while none is seen, so what shows first
/// is recent.
const UNSEEN_EVERY: Duration = Duration::from_secs(1);

/// The frames made since the UI last took one, which tell whether anyone
/// sees them.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Unread {
    /// When the first was made that the UI hasn't taken since, and the last.
    since: Option<Instant>,
    last: Option<Instant>,
}

impl Unread {
    /// The UI took a frame.
    pub(crate) fn taken(&mut self) {
        *self = Self::default();
    }

    /// A frame was made.
    pub(crate) fn made(&mut self, now: Instant) {
        self.since.get_or_insert(now);
        self.last = Some(now);
    }

    /// Whether a frame needn't be made: none is seen, and one was made a
    /// moment ago.
    pub(crate) fn rests(&self, now: Instant) -> bool {
        let within = |at: Option<Instant>, time: Duration| {
            at.is_some_and(|at| now.saturating_duration_since(at) < time)
        };
        self.since.is_some() && !within(self.since, UNSEEN_AFTER) && within(self.last, UNSEEN_EVERY)
    }
}

/// The largest frame `width` by `height` RGBA pixels fit in.
fn capacity(width: u32, height: u32) -> usize {
    width as usize * height as usize * 4
}

struct Mapping {
    map: MmapMut,
    capacity: usize,
}

impl Mapping {
    fn open(file: &File) -> Result<Self> {
        // SAFETY: only BACKCORD's own processes open the file, and they touch the
        // slots through the triple buffer, never the same slot at once.
        let map = unsafe { MmapMut::map_mut(file) }.context("could not map the video frames")?;
        ensure!(map.len() >= HEADER, "the video frames file is too short");
        let mapping = Self { capacity: 0, map };
        ensure!(mapping.header().magic == MAGIC, "not a video frames file");
        let capacity = mapping.header().capacity as usize;
        ensure!(
            mapping.map.len() >= HEADER + SLOTS as usize * capacity,
            "the video frames file is too short"
        );
        Ok(Self {
            capacity,
            ..mapping
        })
    }

    fn header(&self) -> &Header {
        // SAFETY: the map is at least HEADER bytes, page aligned, and Header
        // is plain integers.
        unsafe { &*self.map.as_ptr().cast::<Header>() }
    }

    fn slot(&self, index: u32) -> *mut u8 {
        // SAFETY: Mapping::open checked the file holds every slot.
        unsafe {
            self.map
                .as_ptr()
                .cast_mut()
                .add(HEADER + index as usize * self.capacity)
        }
    }
}

/// The UI's side: it creates the file and shows the newest frame.
pub struct Frames {
    mapping: Mapping,
    /// The slot the UI reads, while it reads it.
    front: Mutex<u32>,
    name: Mutex<Option<Name>>,
}

/// What keeps the file's name until [`Frames::unlink`].
#[cfg(not(windows))]
pub(crate) type Name = tempfile::TempPath;

#[cfg(windows)]
pub(crate) struct Name {
    path: PathBuf,
    /// Opened to delete the file once every process closes it.
    _file: File,
}

#[cfg(windows)]
impl std::ops::Deref for Name {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.path
    }
}

/// Creates a file shared with a worker, its name starting with `prefix`,
/// in the runtime directory.
pub(crate) fn create_file(prefix: &str) -> std::io::Result<(File, Name)> {
    let directory = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|directory| directory.is_dir())
        .unwrap_or_else(std::env::temp_dir);
    create_in(directory, prefix)
}

#[cfg(not(windows))]
fn create_in(directory: PathBuf, prefix: &str) -> std::io::Result<(File, Name)> {
    let file = tempfile::Builder::new()
        .prefix(prefix)
        .tempfile_in(directory)?;
    Ok(file.into_parts())
}

#[cfg(windows)]
fn create_in(directory: PathBuf, prefix: &str) -> std::io::Result<(File, Name)> {
    use std::{os::windows::fs::OpenOptionsExt, sync::atomic::AtomicUsize};

    const FILE_ATTRIBUTE_TEMPORARY: u32 = 0x100;
    const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
    static CREATED: AtomicUsize = AtomicUsize::new(0);
    loop {
        let path = directory.join(format!(
            "{prefix}{}-{}",
            std::process::id(),
            CREATED.fetch_add(1, Ordering::Relaxed)
        ));
        // The worker opens it with the standard library's sharing, which lets
        // it be deleted.
        let opened = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .attributes(FILE_ATTRIBUTE_TEMPORARY)
            .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
            .open(&path);
        match opened {
            Ok(file) => {
                let name = file.try_clone()?;
                return Ok((file, Name { path, _file: name }));
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
}

impl std::fmt::Debug for Frames {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Frames")
            .field("capacity", &self.mapping.capacity)
            .finish_non_exhaustive()
    }
}

impl Frames {
    /// Creates a file for frames up to `width` by `height` pixels.
    pub fn create(width: u32, height: u32) -> Result<Self> {
        let (file, name) =
            create_file("backcord-frames-").context("could not create the video frames file")?;
        let capacity = capacity(width, height);
        file.set_len((HEADER + SLOTS as usize * capacity) as u64)
            .context("could not size the video frames file")?;
        {
            // SAFETY: the file was just created and no one else has it yet.
            let mut map =
                unsafe { MmapMut::map_mut(&file) }.context("could not map the video frames")?;
            map[..4].copy_from_slice(&MAGIC.to_ne_bytes());
            map[4..8].copy_from_slice(&u32::try_from(capacity)?.to_ne_bytes());
            // The worker starts with slot 0 and the UI with slot 2.
            map[8..12].copy_from_slice(&1u32.to_ne_bytes());
        }
        Ok(Self {
            mapping: Mapping::open(&file)?,
            front: Mutex::new(2),
            name: Mutex::new(Some(name)),
        })
    }

    /// Opens the reading side of frames another process made, whose own it
    /// never takes any of.
    #[cfg(feature = "discord")]
    pub(crate) fn join(path: &Path) -> Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .context("could not open the video frames file")?;
        Ok(Self {
            mapping: Mapping::open(&file)?,
            front: Mutex::new(2),
            name: Mutex::new(None),
        })
    }

    /// Where the worker opens the file, until [`Self::unlink`].
    pub fn path(&self) -> Option<PathBuf> {
        self.name
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .as_deref()
            .map(Path::to_owned)
    }

    /// Removes the file's name once the worker has it open. On Windows the
    /// name stays until both processes close the file.
    pub fn unlink(&self) {
        self.name
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
    }

    /// The UI shows the frames at `size` in the window's pixels, larger
    /// than they come too where `grow`, so the worker makes them at that
    /// size, as Discord draws a call's video; or as they come (None).
    pub fn show_at(&self, size: Option<(u32, u32)>, grow: bool) {
        self.mapping
            .header()
            .shown
            .store(shown_word(size, grow), Ordering::Relaxed);
    }

    /// Calls `show` with the newest frame's width, height and RGBA pixels,
    /// if one arrived since the last call.
    pub fn take<T>(&self, show: impl FnOnce(u32, u32, &[u8]) -> T) -> Option<T> {
        self.take_timed(show).map(|(shown, _)| shown)
    }

    /// As [`Self::take`], with when the frame shows in a video file.
    pub fn take_timed<T>(&self, show: impl FnOnce(u32, u32, &[u8]) -> T) -> Option<(T, u64)> {
        let header = self.mapping.header();
        if header.middle.load(Ordering::Acquire) & FRESH == 0 {
            return None;
        }
        let mut front = self
            .front
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // The worker decodes what others send, so what it writes isn't
        // believed: with a slot there isn't, the frame is passed over.
        let taken = header.middle.swap(*front, Ordering::AcqRel) & !FRESH;
        if taken >= SLOTS {
            return None;
        }
        *front = taken;
        let [width, height] = &header.sizes[*front as usize];
        let (width, height) = (
            width.load(Ordering::Relaxed),
            height.load(Ordering::Relaxed),
        );
        // Nor is a size that doesn't fit its slot.
        let length = u64::from(width)
            .checked_mul(u64::from(height))
            .and_then(|pixels| pixels.checked_mul(4))
            .and_then(|bytes| usize::try_from(bytes).ok())
            .filter(|&bytes| bytes > 0 && bytes <= self.mapping.capacity)?;
        // SAFETY: the worker no longer writes this slot: it's the UI's front
        // until the UI swaps it back.
        let pixels = unsafe { std::slice::from_raw_parts(self.mapping.slot(*front), length) };
        let time = header.times[*front as usize].load(Ordering::Relaxed);
        Some((show(width, height, pixels), time))
    }
}

/// Marks a frame's time as when a stream's frame was filmed, in
/// microseconds on its source's clock, apart from a video file's
/// milliseconds.
const FILMED: u64 = 1 << 63;
/// Its source's clock started over at it, or jumped.
const RESTARTED: u64 = 1 << 62;

/// A stream frame's time: filmed at `micros` on its source's clock, the
/// clock started over or jumped at it if `restart`.
pub fn filmed(micros: u64, restart: bool) -> u64 {
    FILMED | if restart { RESTARTED } else { 0 } | (micros & (RESTARTED - 1))
}

/// When a frame was filmed, if its time says so ([`filmed`]): microseconds on
/// its source's clock, and whether the clock started over at it.
pub fn when_filmed(time: u64) -> Option<(u64, bool)> {
    (time & FILMED != 0).then_some((time & (RESTARTED - 1), time & RESTARTED != 0))
}

/// The worker's side: it fills frames.
pub struct Writer {
    mapping: Mapping,
    back: u32,
    unread: Unread,
}

impl Writer {
    pub fn open(path: &Path) -> Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .context("could not open the video frames file")?;
        Ok(Self {
            mapping: Mapping::open(&file)?,
            back: 0,
            unread: Unread::default(),
        })
    }

    /// The size the UI shows frames at, and whether they may be made
    /// larger than they come; none while it takes them as they come.
    pub fn shown(&self) -> Option<((u32, u32), bool)> {
        let word = self.mapping.header().shown.load(Ordering::Relaxed);
        (word != 0).then_some((
            ((word >> 16) & 0x7fff, word & 0xffff),
            word & KEPT_SMALL == 0,
        ))
    }

    /// Whether the next frame needn't be made: the UI has taken none for a
    /// while, so nobody sees them, and the last is recent. False again as
    /// soon as the UI takes one.
    pub fn unseen(&self) -> bool {
        self.unseen_at(Instant::now())
    }

    fn unseen_at(&self, now: Instant) -> bool {
        self.mapping.header().middle.load(Ordering::Acquire) & FRESH != 0 && self.unread.rests(now)
    }

    /// As if the UI had taken none for a while, the last made just now.
    #[cfg(test)]
    pub(crate) fn unread_for(&mut self, time: Duration) {
        let now = Instant::now();
        self.unread = Unread {
            since: now.checked_sub(time),
            last: Some(now),
        };
    }

    /// The largest frame, in pixels, that fits.
    pub fn fits(&self, width: u32, height: u32) -> bool {
        capacity(width, height) <= self.mapping.capacity
    }

    /// Writes a frame with `fill`, which gets its RGBA pixels, then shows it.
    pub fn write(&mut self, width: u32, height: u32, fill: impl FnOnce(&mut [u8])) {
        self.write_timed(width, height, 0, fill);
    }

    /// As [`Self::write`], for a stream's frame filmed at `micros` on its
    /// source's clock ([`filmed`]).
    pub fn write_filmed(
        &mut self,
        width: u32,
        height: u32,
        (micros, restart): (u64, bool),
        fill: impl FnOnce(&mut [u8]),
    ) {
        self.write_timed(width, height, filmed(micros, restart), fill);
    }

    /// As [`Self::write`], for a frame of a video file showing at `time_ms`.
    pub fn write_timed(
        &mut self,
        width: u32,
        height: u32,
        time_ms: u64,
        fill: impl FnOnce(&mut [u8]),
    ) {
        assert!(self.fits(width, height), "a frame larger than its slot");
        // SAFETY: the back slot is the worker's alone until it's swapped in.
        let pixels = unsafe {
            std::slice::from_raw_parts_mut(self.mapping.slot(self.back), capacity(width, height))
        };
        fill(pixels);
        let header = self.mapping.header();
        let [w, h] = &header.sizes[self.back as usize];
        w.store(width, Ordering::Relaxed);
        h.store(height, Ordering::Relaxed);
        header.times[self.back as usize].store(time_ms, Ordering::Relaxed);
        let before = header.middle.swap(self.back | FRESH, Ordering::AcqRel);
        self.back = before & !FRESH;
        if before & FRESH == 0 {
            self.unread.taken();
        }
        self.unread.made(Instant::now());
        if let Some(tell) = TELL.get() {
            tell();
        }
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_streams_film_time_reads_back_apart_from_a_videos() {
        assert_eq!(when_filmed(filmed(123_456, false)), Some((123_456, false)));
        assert_eq!(when_filmed(filmed(7, true)), Some((7, true)));
        assert_eq!(when_filmed(90_000), None, "a video file's milliseconds");
        assert_eq!(when_filmed(0), None);
    }
    use super::*;

    #[test]
    fn frames_pass_from_writer_to_reader() {
        let frames = Frames::create(4, 2).unwrap();
        let path = frames.path().unwrap();
        let mut writer = Writer::open(&path).unwrap();
        frames.unlink();
        assert!(frames.path().is_none());
        if cfg!(not(windows)) {
            assert!(!path.exists());
        }
        assert!(frames.take(|_, _, _| ()).is_none(), "nothing yet");
        assert!(writer.fits(2, 4) && !writer.fits(5, 2));

        writer.write(2, 1, |pixels| pixels.fill(1));
        writer.write(4, 2, |pixels| pixels.fill(2));
        let newest = frames.take(|width, height, pixels| (width, height, pixels.to_vec()));
        assert_eq!(newest, Some((4, 2, vec![2; 32])), "only the newest");
        assert!(frames.take(|_, _, _| ()).is_none(), "taken once");

        // Many frames while the UI holds one: it never sees a partial frame.
        for value in 3..10 {
            writer.write(1, 1, |pixels| pixels.fill(value));
        }
        assert_eq!(
            frames.take(|_, _, pixels| pixels.to_vec()),
            Some(vec![9; 4])
        );

        // A video's frames carry their time.
        writer.write_timed(1, 1, 1234, |pixels| pixels.fill(0));
        assert_eq!(frames.take_timed(|_, _, _| ()), Some(((), 1234)));

        // The size the UI shows them at reaches the worker.
        assert_eq!(writer.shown(), None);
        frames.show_at(Some((1720, 968)), true);
        assert_eq!(writer.shown(), Some(((1720, 968), true)));
        frames.show_at(Some((640, 360)), false);
        assert_eq!(writer.shown(), Some(((640, 360), false)));
        frames.show_at(None, true);
        assert_eq!(writer.shown(), None);

        drop((writer, frames));
        assert!(!path.exists(), "gone once both let go");
    }

    /// A minimised window takes no frames: they're made once a second, and
    /// each again from the moment it takes one.
    #[test]
    fn frames_nobody_takes_are_made_once_a_second() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut unread = Unread::default();
        assert!(!unread.rests(at(0)), "the first is always made");
        let mut made = vec![];
        for frame in 0..300u64 {
            let now = frame * 1000 / 60;
            if !unread.rests(at(now)) {
                unread.made(at(now));
                made.push(now);
            }
        }
        let (seen, unseen): (Vec<u64>, Vec<u64>) = made.into_iter().partition(|now| *now < 1000);
        assert_eq!(seen.len(), 60, "a second goes by before it rests");
        assert_eq!(unseen.len(), 4, "{unseen:?}");
        unread.taken();
        assert!(!unread.rests(at(5001)));

        // The same through the file: the window's taking one says it's back.
        let frames = Frames::create(1, 1).unwrap();
        let mut writer = Writer::open(&frames.path().unwrap()).unwrap();
        writer.write(1, 1, |pixels| pixels.fill(1));
        assert!(!writer.unseen());
        let first = writer.unread.since.unwrap();
        writer.unread.last = Some(first + UNSEEN_AFTER);
        let later = first + UNSEEN_AFTER + Duration::from_millis(10);
        assert!(writer.unseen_at(later));
        assert_eq!(frames.take(|_, _, pixels| pixels[0]), Some(1));
        assert!(!writer.unseen_at(later), "taken: the next is made");
        writer.write(1, 1, |pixels| pixels.fill(2));
        assert!(writer.unread.since.unwrap() > first, "counted anew");
    }

    /// Nor does a slot there isn't stop the window.
    #[test]
    fn a_frame_in_no_slot_is_passed_over() {
        let frames = Frames::create(4, 2).unwrap();
        let mut writer = Writer::open(&frames.path().unwrap()).unwrap();
        for slot in [SLOTS, !FRESH] {
            let middle = &frames.mapping.header().middle;
            middle.store(slot | FRESH, Ordering::Relaxed);
            assert!(frames.take(|_, _, _| ()).is_none());
        }
        writer.write(4, 2, |pixels| pixels.fill(2));
        assert_eq!(
            frames.take(|_, _, pixels| pixels.to_vec()),
            Some(vec![2; 32])
        );
    }

    /// A worker taken over by what it decoded can write any size.
    #[test]
    fn a_frame_larger_than_its_slot_is_passed_over() {
        let frames = Frames::create(4, 2).unwrap();
        let path = frames.path().unwrap();
        let mut writer = Writer::open(&path).unwrap();
        for (width, height) in [(5, 2), (u32::MAX, u32::MAX), (0, 2)] {
            writer.write(4, 2, |pixels| pixels.fill(1));
            let header = frames.mapping.header();
            let shown = header.middle.load(Ordering::Relaxed) & !FRESH;
            let [w, h] = &header.sizes[shown as usize];
            w.store(width, Ordering::Relaxed);
            h.store(height, Ordering::Relaxed);
            assert!(frames.take(|_, _, _| ()).is_none());
        }
        writer.write(4, 2, |pixels| pixels.fill(2));
        assert_eq!(
            frames.take(|_, _, pixels| pixels.to_vec()),
            Some(vec![2; 32])
        );
    }
}
