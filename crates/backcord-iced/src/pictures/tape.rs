//! A pass of a moving picture's frames as drawn, kept small and whole: each
//! frame as what changed since the one before ([`super::packing`]). A picture
//! that loops is decoded and fitted for its first pass alone, and the later
//! ones cost little more than a copy of its pixels ([`super::decoding`]): a
//! decoration or a name plate, mostly see-through or still, comes to a small
//! part of its frames' bytes, and a picture where all of it moves to about a
//! seventh to a half of them.
//!
//! One too long for memory, as most GIFs in a chat are, goes to a file of
//! its own, sealed ([`Spill`]), and is read back from there a frame at a
//! time, mostly out of the system's cache. A thread of its own writes it
//! ([`write_later`]), so a slow disk holds no picture up; what it can't write
//! in time, or at all, is decoded each pass.

use std::{
    cell::RefCell,
    io,
    sync::{
        Arc, Mutex, OnceLock, PoisonError, Weak,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    time::Duration,
};

use backcord_core::spill::{Place, Spill};

use super::packing::{packed, unpack};

/// The most bytes one picture's tape takes in memory; one with more goes to
/// a file.
const MOST: usize = 4 * 1024 * 1024;
/// The most all of them take in memory together: those of a call's tiles
/// and what else moves in a view. One that finds no room goes to a file, as
/// a longer one does, and none is decoded again for it.
const ROOM: usize = 16 * 1024 * 1024;
/// The same with those on their way to a file, which are there for as long
/// as the disk takes.
const ROOM_WRITING: usize = 48 * 1024 * 1024;
/// The most one takes in a file, some 20 seconds of a GIF as wide as a
/// message where all of it moves; one with more decodes each pass.
const MOST_FILED: usize = 128 * 1024 * 1024;
/// The most all of them take in files together.
const ROOM_FILED: usize = 384 * 1024 * 1024;
/// The most of one that waits to be written: a disk slower than that takes
/// none of it.
const WAITING: usize = 2 * MOST;
/// It plays from its file with this much of its end not there yet: that's
/// written long before it's shown.
const NEARLY: usize = 1024 * 1024;
/// After this many frames a pass is measured by those it has: one on its way
/// past [`MOST_FILED`] is given up there, rather than written first, and one
/// past [`MOST`] goes to its file.
const MEASURED: usize = 16;

/// The bytes all tapes take now in memory, and in files.
static TAPED: AtomicUsize = AtomicUsize::new(0);
static FILED: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// A frame as read from its file, for all the tapes a thread plays, one
    /// after the other. It goes with any of them that had a file.
    static READ: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// A tape's part of the room for them all, given back as it drops.
struct Held {
    bytes: usize,
    all: &'static AtomicUsize,
}

impl Held {
    fn memory() -> Self {
        Self {
            bytes: 0,
            all: &TAPED,
        }
    }

    fn file() -> Self {
        Self {
            bytes: 0,
            all: &FILED,
        }
    }

    /// Takes `bytes` more, up to `most` and `room` with all the others;
    /// whether there was room.
    fn grow(&mut self, bytes: usize, most: usize, room: usize) -> bool {
        if self.bytes + bytes > most {
            return false;
        }
        if self.all.fetch_add(bytes, Ordering::Relaxed) + bytes > room {
            self.all.fetch_sub(bytes, Ordering::Relaxed);
            return false;
        }
        self.bytes += bytes;
        true
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.all.fetch_sub(self.bytes, Ordering::Relaxed);
    }
}

/// The frames of a tape, packed.
enum Frames {
    Memory(Vec<Box<[u8]>>, Held),
    Filed(Filed),
}

/// Those that go to a file: how many there are, and how much they take.
struct Filed {
    count: usize,
    file: Arc<InFile>,
    held: Held,
}

/// What the thread that writes shares with the tape.
struct InFile {
    /// Makes the file, on the thread that writes.
    open: fn() -> io::Result<Spill>,
    spill: OnceLock<Spill>,
    /// Those written so far, in order.
    places: Mutex<Vec<Place>>,
    /// The bytes still to be written.
    waiting: AtomicUsize,
    /// No file could be made, or it took no more.
    broken: AtomicBool,
}

impl InFile {
    fn write(&self, bytes: Vec<u8>) -> io::Result<()> {
        let spill = match self.spill.get() {
            Some(spill) => spill,
            None => {
                let made = (self.open)()?;
                self.spill.get_or_init(|| made)
            }
        };
        let place = spill.write(bytes)?;
        let mut places = self.places.lock().unwrap_or_else(PoisonError::into_inner);
        places.push(place);
        Ok(())
    }

    /// Reads the packed frame at `at` into `bytes`; whether it could.
    fn read(&self, at: usize, bytes: &mut Vec<u8>) -> bool {
        let places = self.places.lock().unwrap_or_else(PoisonError::into_inner);
        let place = places.get(at).copied();
        drop(places);
        let (Some(place), Some(spill)) = (place, self.spill.get()) else {
            return false;
        };
        spill
            .read(place, bytes)
            .inspect_err(|error| tracing::debug!(%error, "a moving picture's file went"))
            .is_ok()
    }
}

impl Filed {
    /// Keeps `changed` after the others; whether there was room.
    fn keep(&mut self, changed: Vec<u8>) -> bool {
        let bytes = changed.len();
        let mut memory = Held::memory();
        if self.file.broken.load(Ordering::Relaxed)
            || self.file.waiting.load(Ordering::Relaxed) + bytes > WAITING
            || !memory.grow(bytes, WAITING, ROOM_WRITING)
            || !self.held.grow(bytes, MOST_FILED, ROOM_FILED)
        {
            return false;
        }
        self.count += 1;
        self.file.waiting.fetch_add(bytes, Ordering::Relaxed);
        write_later(Work::Write(Arc::downgrade(&self.file), changed, memory))
    }
}

impl Drop for Filed {
    fn drop(&mut self) {
        // Gone already where the thread itself ends.
        drop(READ.try_with(RefCell::take));
        // The system may take a while to let go of a large file.
        if self.file.spill.get().is_some() {
            write_later(Work::Close(self.file.clone()));
        }
    }
}

/// What the thread that writes is asked for.
enum Work {
    /// A frame for the file of a tape, unless that went meanwhile, and its
    /// part of the memory.
    Write(Weak<InFile>, Vec<u8>, Held),
    Close(Arc<InFile>),
}

/// Has the thread that writes tapes do `work`, after what it was asked for
/// before; whether it will. There's one while there's something to write,
/// and a little longer.
fn write_later(work: Work) -> bool {
    static WRITER: Mutex<Option<mpsc::Sender<Work>>> = Mutex::new(None);
    const IDLE: Duration = Duration::from_secs(5);

    fn run(asked: &mpsc::Receiver<Work>) {
        // On the processor's slow cores where it has them.
        backcord_core::quiet_call::quiet_this_thread(true);
        loop {
            let work = asked.recv_timeout(IDLE).or_else(|_| {
                // Nobody asks while it's locked.
                let mut writer = WRITER.lock().unwrap_or_else(PoisonError::into_inner);
                asked.try_recv().inspect_err(|_| *writer = None)
            });
            match work {
                Ok(Work::Write(file, bytes, memory)) => {
                    let Some(file) = file.upgrade() else {
                        continue;
                    };
                    let length = bytes.len();
                    if !file.broken.load(Ordering::Relaxed)
                        && let Err(error) = file.write(bytes)
                    {
                        tracing::debug!(%error, "a moving picture stays out of its file");
                        file.broken.store(true, Ordering::Relaxed);
                    }
                    drop(memory);
                    file.waiting.fetch_sub(length, Ordering::Release);
                }
                Ok(Work::Close(file)) => drop(file),
                Err(_) => return,
            }
        }
    }

    let mut writer = WRITER.lock().unwrap_or_else(PoisonError::into_inner);
    if writer.is_none() {
        let (ask, asked) = mpsc::channel();
        let started = std::thread::Builder::new()
            .name("backcord-tapes".into())
            .spawn(move || run(&asked));
        if let Err(error) = started {
            tracing::warn!("no thread to write moving pictures in: {error}");
            return false;
        }
        *writer = Some(ask);
    }
    writer.as_ref().is_some_and(|ask| ask.send(work).is_ok())
}

/// Whether a pass that was recorded plays from its tape.
pub(super) enum Whole {
    Yes,
    /// Not until more of it is written.
    NotYet,
    Never,
}

/// What a tape going on to its next frame came to.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Next {
    Frame,
    End,
    /// Its file doesn't have the frame.
    Lost,
}

pub(super) struct Tape {
    frames: Frames,
    /// The frame it's at, whole, and how many pixels wide it is.
    now: Vec<u8>,
    width: usize,
    /// The next frame's place, as it plays.
    at: usize,
    /// How many frames its pass has.
    pass: usize,
    /// The bytes of the first one, which is all of it.
    first: usize,
    open: fn() -> io::Result<Spill>,
}

impl Tape {
    /// An empty one, for a pass of `pass` frames of `size` each.
    pub(super) fn new((width, height): (u32, u32), pass: usize) -> Self {
        Self {
            pass,
            frames: Frames::Memory(Vec::new(), Held::memory()),
            now: vec![0; width as usize * height as usize * 4],
            width: width as usize,
            at: 0,
            first: 0,
            open: Spill::sealed,
        }
    }

    /// Keeps `frame` after those before it; whether there was room.
    pub(super) fn record(&mut self, frame: &[u8]) -> bool {
        if frame.len() != self.now.len() {
            return false;
        }
        let changed = packed(&self.now, frame, self.width);
        self.now.copy_from_slice(frame);
        let frames = match &mut self.frames {
            Frames::Filed(filed) => return filed.keep(changed),
            Frames::Memory(frames, _) if frames.is_empty() => {
                self.first = changed.len();
                frames
            }
            Frames::Memory(frames, _) => frames,
        };
        let bytes = changed.len();
        frames.push(changed.into_boxed_slice());
        let count = frames.len();
        let Frames::Memory(_, held) = &mut self.frames else {
            return false;
        };
        let kept = held.grow(bytes, MOST, ROOM);
        let heading = if count == MEASURED {
            let each = (held.bytes - self.first) / (MEASURED - 1);
            self.first + each * self.pass.saturating_sub(1)
        } else {
            0
        };
        if heading > MOST_FILED {
            return false;
        }
        (kept && heading <= MOST) || self.spilled()
    }

    /// Has the frames it has go to a file, and those after them; whether
    /// there was room.
    fn spilled(&mut self) -> bool {
        let mut filed = Filed {
            count: 0,
            file: Arc::new(InFile {
                open: self.open,
                spill: OnceLock::new(),
                places: Mutex::default(),
                waiting: AtomicUsize::new(0),
                broken: AtomicBool::new(false),
            }),
            held: Held::file(),
        };
        let none = Frames::Memory(Vec::new(), Held::memory());
        let Frames::Memory(frames, held) = std::mem::replace(&mut self.frames, none) else {
            return false;
        };
        // Each takes its own from now on.
        drop(held);
        let kept = frames
            .into_iter()
            .all(|changed| filed.keep(changed.into_vec()));
        self.frames = Frames::Filed(filed);
        kept
    }

    /// Whether its pass, which ended, plays from it.
    pub(super) fn whole(&self) -> Whole {
        let Frames::Filed(filed) = &self.frames else {
            return Whole::Yes;
        };
        let waiting = filed.file.waiting.load(Ordering::Acquire);
        if filed.file.broken.load(Ordering::Relaxed) {
            Whole::Never
        } else if waiting <= NEARLY {
            Whole::Yes
        } else {
            Whole::NotYet
        }
    }

    /// Back before its first frame.
    pub(super) fn rewind(&mut self) {
        self.at = 0;
        self.now.fill(0);
    }

    /// Goes on to its next frame.
    pub(super) fn advance(&mut self) -> Next {
        match &self.frames {
            Frames::Memory(frames, _) => match frames.get(self.at) {
                Some(changed) => unpack(changed, &mut self.now, self.width),
                None => return Next::End,
            },
            Frames::Filed(filed) if self.at == filed.count => return Next::End,
            Frames::Filed(filed) => {
                let read = READ.with_borrow_mut(|read| {
                    let could = filed.file.read(self.at, read);
                    if could {
                        unpack(read, &mut self.now, self.width);
                    }
                    could
                });
                if !read {
                    return Next::Lost;
                }
            }
        }
        self.at += 1;
        Next::Frame
    }

    /// An empty one that goes to a file from its first frame.
    #[cfg(test)]
    pub(super) fn in_file(size: (u32, u32)) -> Self {
        let mut tape = Self::new(size, 0);
        assert!(tape.spilled());
        tape
    }

    /// Waits for its frames to be in its file.
    #[cfg(test)]
    pub(super) fn written(&self) {
        let Frames::Filed(filed) = &self.frames else {
            return;
        };
        let began = std::time::Instant::now();
        while filed.file.waiting.load(Ordering::Acquire) > 0 {
            assert!(began.elapsed() < Duration::from_secs(20), "it's written");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Its file loses all it has.
    #[cfg(test)]
    pub(super) fn lose(&self) {
        if let Frames::Filed(filed) = &self.frames
            && let Some(spill) = filed.file.spill.get()
        {
            spill.lose();
        }
    }

    /// How many of its frames it played since its start.
    pub(super) fn played(&self) -> usize {
        self.at
    }

    /// The frame it's at.
    pub(super) fn frame(&self) -> Vec<u8> {
        self.now.clone()
    }

    /// The bytes it takes in memory, without what its thread reads into.
    pub(super) fn bytes(&self) -> usize {
        let frames = match &self.frames {
            Frames::Memory(_, held) => held.bytes,
            Frames::Filed(filed) => filed.file.waiting.load(Ordering::Relaxed),
        };
        frames + self.now.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame of 40 pixels, all `ground` but those given.
    fn frame(ground: u8, changed: &[(usize, u8)]) -> Vec<u8> {
        let mut frame = vec![ground; 160];
        for (at, value) in changed {
            frame[at * 4..at * 4 + 4].fill(*value);
        }
        frame
    }

    #[test]
    fn a_tape_plays_the_very_frames_it_was_given_pass_after_pass() {
        let frames = [
            frame(0, &[(3, 9), (39, 1)]),
            frame(0, &[(3, 9), (39, 1)]),
            frame(7, &[(0, 1), (2, 1), (5, 1), (20, 4)]),
            frame(7, &[]),
        ];
        let mut tape = Tape::new((8, 5), frames.len());
        for frame in &frames {
            assert!(tape.record(frame));
        }
        for _ in 0..2 {
            tape.rewind();
            for frame in &frames {
                assert_eq!(tape.advance(), Next::Frame);
                assert_eq!(tape.frame(), *frame);
            }
            assert_eq!(tape.advance(), Next::End);
        }
    }

    /// Bytes with no order to them, always the same ones.
    fn noise(seed: u32, length: usize) -> Vec<u8> {
        let mut state = seed;
        (0..length)
            .map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (state >> 24) as u8
            })
            .collect()
    }

    /// An avatar's frame, `side` across, where all of it moves softly.
    fn soft(at: usize, side: usize) -> Vec<u8> {
        (0..side * side)
            .flat_map(|pixel| {
                let (x, y) = (pixel % side, pixel / side);
                let light = ((x + at * 3) * 2 + y) % 256;
                let grain = (x * 7 + y * 13 + at * 5) % 4;
                [
                    light as u8 / 2 + grain as u8,
                    (light / 3) as u8,
                    (y + at) as u8,
                    255,
                ]
            })
            .collect()
    }

    /// An avatar 128 across that moves all over for 100 frames, 6.25 MiB as
    /// drawn, is kept, so it's decoded once.
    #[test]
    fn a_long_avatars_pass_is_kept() {
        let mut tape = Tape::new((128, 128), 100);
        for at in 0..100 {
            assert!(tape.record(&soft(at, 128)), "frame {at}");
        }
        assert!(matches!(&tape.frames, Frames::Memory(_, held) if held.bytes < MOST));
        tape.rewind();
        for at in 0..100 {
            assert_eq!(tape.advance(), Next::Frame);
            assert!(tape.frame() == soft(at, 128));
        }
    }

    #[test]
    fn a_frame_of_another_size_isnt_kept() {
        assert!(!Tape::new((2, 1), 1).record(&[1; 4]));
    }

    /// A pass of 40 frames too long for memory, on its way to a file `open`
    /// makes, and whether each was kept.
    fn long(open: fn() -> io::Result<Spill>) -> (Tape, bool) {
        let mut tape = Tape {
            open,
            ..Tape::new((200, 200), 40)
        };
        let kept = (0..40).all(|at| {
            let kept = tape.record(&noise(at, LONG));
            if matches!(tape.frames, Frames::Filed(_)) {
                tape.written();
            }
            kept
        });
        (tape, kept)
    }

    const LONG: usize = 200 * 200 * 4;

    /// A pass too long for memory plays from its file, over and over, with
    /// only the frame it's at in memory.
    #[test]
    fn a_long_pass_plays_from_a_file() {
        let (mut tape, kept) = long(Spill::sealed);
        assert!(kept);
        assert!(matches!(tape.whole(), Whole::Yes));
        for _ in 0..2 {
            tape.rewind();
            for at in 0..40 {
                assert_eq!(tape.advance(), Next::Frame);
                assert!(tape.frame() == noise(at, LONG), "frame {at}");
            }
            assert_eq!(tape.advance(), Next::End);
        }
        assert!(tape.bytes() < LONG * 4, "{} bytes", tape.bytes());
    }

    /// Where no file can be made, on a full disk say, there's no tape, and
    /// one whose file goes says so at the frame it has not.
    #[test]
    fn a_tape_without_its_file_says_so() {
        let (tape, kept) = long(|| Err(io::Error::other("the disk is full")));
        assert!(!kept);
        assert!(matches!(tape.whole(), Whole::Never));
        let (mut tape, kept) = long(Spill::sealed);
        assert!(kept);
        tape.rewind();
        assert_eq!(tape.advance(), Next::Frame);
        tape.lose();
        assert_eq!(tape.advance(), Next::Lost);
        assert_eq!(tape.played(), 1);
    }

    /// One that will never fit is given up early, not once it's full.
    #[test]
    fn a_pass_far_too_long_is_given_up_early() {
        let bytes = 64 * 64 * 4;
        let mut tape = Tape::new((64, 64), 10_000);
        let kept = (0..10_000).take_while(|at| tape.record(&noise(*at, bytes)));
        assert_eq!(kept.count(), MEASURED - 1);
        assert!(matches!(tape.frames, Frames::Memory(..)), "never written");
    }

    /// Those a call's tiles play don't stay in memory past [`ROOM`]: the next
    /// one goes to a file whole and plays the very same frames, though it
    /// would fit by itself.
    #[test]
    fn a_tape_that_finds_no_room_goes_to_a_file() {
        // The others', on a count of its own: tests run beside each other.
        static FULL: AtomicUsize = AtomicUsize::new(ROOM);
        let held = Held {
            bytes: 0,
            all: &FULL,
        };
        let mut tape = Tape {
            frames: Frames::Memory(Vec::new(), held),
            ..Tape::new((128, 128), 100)
        };
        for at in 0..100 {
            assert!(tape.record(&soft(at, 128)), "frame {at}");
        }
        assert!(matches!(tape.frames, Frames::Filed(_)));
        tape.written();
        assert!(matches!(tape.whole(), Whole::Yes));
        assert_eq!(tape.bytes(), 128 * 128 * 4, "the frame it's at");
        tape.rewind();
        for at in 0..100 {
            assert_eq!(tape.advance(), Next::Frame);
            assert!(tape.frame() == soft(at, 128));
        }
    }

    /// No tape takes more than its part, nor all of them more than theirs,
    /// and each gives its own back.
    #[test]
    fn tapes_take_no_more_than_their_room() {
        static ALL: AtomicUsize = AtomicUsize::new(0);
        let held = || Held {
            bytes: 0,
            all: &ALL,
        };
        let (mut one, mut other) = (held(), held());
        assert!(one.grow(60, 60, 100));
        assert!(!one.grow(1, 60, 100), "its own part");
        assert!(!other.grow(41, 60, 100), "all of them");
        drop(one);
        assert!(other.grow(41, 60, 100));
        assert_eq!(ALL.load(Ordering::Relaxed), 41);
    }
}
