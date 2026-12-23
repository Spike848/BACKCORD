//! The few threads moving pictures decode on, shared by every one playing:
//! a view of thirty previews takes no more threads than one of four. A
//! thread decodes, for each picture it was given, a few frames ahead of the
//! one showing, the picture nearest running out first, and sleeps when all
//! have theirs. None runs before a picture plays, and one left with none
//! ends.
//!
//! A picture stays with the thread it started on, as its decoder can't move
//! between threads.

use std::{
    collections::{HashMap, VecDeque},
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc, Condvar, LazyLock, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use backcord_core::chat::Picture;

/// The most threads that decode, on a processor with twice as many cores or
/// more; fewer on a smaller one, half its cores.
const MOST_THREADS: usize = 4;
/// How long a thread with nothing to play stays before it ends.
const IDLE: Duration = Duration::from_secs(10);
/// The frames held ready for a picture: as many as fit these bytes, within
/// [`AHEAD`]. A small picture's many cover the time its file takes to open
/// again as it loops.
const AHEAD_BYTES: usize = 2 * 1024 * 1024;
const AHEAD: std::ops::RangeInclusive<usize> = 2..=6;

static THREADS: LazyLock<Vec<Worker>> = LazyLock::new(|| {
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
    (0..(cores / 2).clamp(1, MOST_THREADS))
        .map(|_| Worker::default())
        .collect()
});

/// The time every thread spent decoding so far, in microseconds, which the
/// budget over all moving pictures reads ([`super::budget`]).
static SPENT: AtomicU64 = AtomicU64::new(0);

/// [`SPENT`] now.
pub(crate) fn spent() -> u64 {
    SPENT.load(Ordering::Relaxed)
}

/// What a picture's next frame is.
pub(super) enum Ready {
    /// As drawn: in the renderer's byte order, at the size drawn; and how
    /// many of the file's frames it stands for, itself and those left out
    /// after it ([`Decoding::show_every`]).
    Frame(Vec<u8>, usize),
    /// The pass through its frames ended.
    Ended,
    /// It's still being decoded.
    NotYet,
    /// No more come: its file is gone, or doesn't decode.
    Broken,
}

/// A picture being decoded; it stops as this drops.
pub(super) struct Decoding {
    worker: &'static Worker,
    id: u64,
}

impl Decoding {
    /// Starts decoding `picture`'s frames, each drawn at `to`, cut to
    /// cover it with `cover`; pass after pass with `loops`, else one until
    /// [`Self::again`]. None when no thread can start.
    pub(super) fn start(
        picture: &Arc<Picture>,
        to: (u32, u32),
        cover: bool,
        loops: bool,
    ) -> Option<Self> {
        let worker = THREADS.iter().min_by_key(|worker| worker.load())?;
        let mut state = worker.state();
        if !state.running {
            // It waits for the lock held here.
            std::thread::Builder::new()
                .name("backcord-frames".into())
                .spawn(move || worker.run())
                .inspect_err(|error| {
                    tracing::warn!("no thread to decode moving pictures in: {error}");
                })
                .ok()?;
            state.running = true;
        }
        let id = state.next;
        state.next += 1;
        let bytes = to.0 as usize * to.1 as usize * 4;
        state.streams.insert(
            id,
            Stream {
                job: Job {
                    picture: picture.clone(),
                    to,
                    cover,
                    every: 1,
                },
                ready: VecDeque::new(),
                ahead: (AHEAD_BYTES / bytes.max(1)).clamp(*AHEAD.start(), *AHEAD.end()),
                loops,
                rests: false,
                broken: false,
                served: 0,
            },
        );
        drop(state);
        worker.wake.notify_one();
        Some(Self { worker, id })
    }

    /// Takes the next frame, if it's ready.
    pub(super) fn take(&self) -> Ready {
        let mut state = self.worker.state();
        let Some(stream) = state.streams.get_mut(&self.id) else {
            return Ready::Broken;
        };
        let taken = match stream.ready.pop_front() {
            Some(Some((frame, stands))) => Ready::Frame(frame, stands),
            Some(None) => Ready::Ended,
            None if stream.broken => return Ready::Broken,
            None => return Ready::NotYet,
        };
        drop(state);
        self.worker.wake.notify_one();
        taken
    }

    /// From the next frame decoded on, one in `every` is made as drawn: the
    /// others are only decoded, as those after them are drawn over them.
    pub(super) fn show_every(&self, every: usize) {
        if let Some(stream) = self.worker.state().streams.get_mut(&self.id) {
            stream.job.every = every.max(1);
        }
    }

    /// Another pass is wanted, and those after it, from one started to stop
    /// after the first.
    pub(super) fn again(&self) {
        let mut state = self.worker.state();
        let Some(stream) = state.streams.get_mut(&self.id) else {
            return;
        };
        stream.loops = true;
        if std::mem::take(&mut stream.rests) {
            drop(state);
            self.worker.wake.notify_one();
        }
    }

    /// Whether nothing more is decoded until a frame is taken.
    #[cfg(test)]
    pub(super) fn settled(&self) -> bool {
        self.worker
            .state()
            .streams
            .get(&self.id)
            .is_none_or(|stream| !stream.wants())
    }
}

impl Drop for Decoding {
    fn drop(&mut self) {
        let stream = self.worker.state().streams.remove(&self.id);
        self.worker.wake.notify_one();
        // Its frames are let go of with the lock free.
        drop(stream);
    }
}

/// What a stream decodes.
#[derive(Clone)]
struct Job {
    picture: Arc<Picture>,
    to: (u32, u32),
    cover: bool,
    /// One frame in this many is made as drawn.
    every: usize,
}

/// A picture's frames on their way to its player.
struct Stream {
    job: Job,
    /// Frames as drawn, each with how many of the file's it stands for;
    /// none ends a pass.
    ready: VecDeque<Option<(Vec<u8>, usize)>>,
    /// How many it holds ready.
    ahead: usize,
    loops: bool,
    /// Its pass ended, and no other is wanted yet.
    rests: bool,
    broken: bool,
    /// When a frame was last decoded for it, in the thread's turns.
    served: u64,
}

impl Stream {
    fn wants(&self) -> bool {
        !self.broken && !self.rests && self.frames() < self.ahead
    }

    /// The frames ready to show. A pass's end isn't one: counted, a large
    /// picture would reach its end with nothing of the next pass ready, and
    /// stop there while its file opens again.
    fn frames(&self) -> usize {
        self.ready.iter().flatten().count()
    }
}

#[derive(Default)]
struct State {
    running: bool,
    /// The next stream's id.
    next: u64,
    turns: u64,
    streams: HashMap<u64, Stream>,
}

impl State {
    /// What to decode next: for the picture with the fewest frames ready,
    /// and of those the one served longest ago.
    fn pick(&mut self) -> Option<(u64, Job)> {
        let (id, stream) = self
            .streams
            .iter_mut()
            .filter(|(_, stream)| stream.wants())
            .min_by_key(|(_, stream)| (stream.frames(), stream.served))?;
        self.turns += 1;
        stream.served = self.turns;
        Some((*id, stream.job.clone()))
    }
}

#[derive(Default)]
struct Worker {
    state: Mutex<State>,
    wake: Condvar,
}

/// A pass through a picture's frames.
struct Pass {
    frames: Box<dyn Iterator<Item = Vec<u8>>>,
    any: bool,
}

impl Pass {
    fn next(&mut self, job: &Job) -> Ready {
        let from = (job.picture.width, job.picture.height);
        match self.frames.next() {
            Some(frame) => {
                self.any = true;
                let left_out = self.frames.by_ref().take(job.every - 1).count();
                Ready::Frame(super::drawn(frame, from, job.to, job.cover), 1 + left_out)
            }
            None if self.any => Ready::Ended,
            None => Ready::Broken,
        }
    }
}

impl Worker {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The pixels a frame of each of its pictures takes to decode.
    fn load(&self) -> u64 {
        self.state()
            .streams
            .values()
            .map(|stream| {
                u64::from(stream.job.picture.width) * u64::from(stream.job.picture.height)
            })
            .sum()
    }

    fn run(&self) {
        let mut passes: HashMap<u64, Pass> = HashMap::new();
        let mut state = self.state();
        loop {
            // The decoders of players gone go, with the lock free.
            let gone: Vec<u64> = passes
                .keys()
                .filter(|id| !state.streams.contains_key(*id))
                .copied()
                .collect();
            if !gone.is_empty() {
                drop(state);
                for id in gone {
                    passes.remove(&id);
                }
                state = self.state();
                continue;
            }
            let Some((id, job)) = state.pick() else {
                if state.streams.is_empty() {
                    let (woken, waited) = self
                        .wake
                        .wait_timeout(state, IDLE)
                        .unwrap_or_else(PoisonError::into_inner);
                    state = woken;
                    if waited.timed_out() && state.streams.is_empty() {
                        state.running = false;
                        return;
                    }
                } else {
                    state = self
                        .wake
                        .wait(state)
                        .unwrap_or_else(PoisonError::into_inner);
                }
                continue;
            };
            drop(state);
            let began = Instant::now();
            // A decoder that panics stops its own picture, not the others.
            let made = catch_unwind(AssertUnwindSafe(|| {
                passes
                    .entry(id)
                    .or_insert_with(|| Pass {
                        // Leaving frames out may reach the end first.
                        frames: Box::new(job.picture.frames().fuse()),
                        any: false,
                    })
                    .next(&job)
            }))
            .unwrap_or(Ready::Broken);
            SPENT.fetch_add(began.elapsed().as_micros() as u64, Ordering::Relaxed);
            if !matches!(made, Ready::Frame(..)) {
                passes.remove(&id);
            }
            drop(job);
            state = self.state();
            if let Some(stream) = state.streams.get_mut(&id) {
                match made {
                    Ready::Frame(frame, stands) => stream.ready.push_back(Some((frame, stands))),
                    Ready::Ended => {
                        stream.ready.push_back(None);
                        stream.rests = !stream.loops;
                    }
                    Ready::NotYet | Ready::Broken => stream.broken = true,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(width: u32, height: u32) -> Arc<Picture> {
        let gif = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testing/fixtures/gifs/hello.gif"
        );
        Arc::new(
            backcord_core::chat::decode_picture_at(std::path::Path::new(gif), width, height)
                .expect("decoded"),
        )
    }

    fn settle(decoding: &Decoding) {
        let started = Instant::now();
        while !decoding.settled() {
            assert!(started.elapsed() < Duration::from_secs(10), "it decodes");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Thirty previews at once, as the Shop plays, all get their frames in
    /// order from a few threads, each holding only a few ready.
    #[test]
    fn many_pictures_share_a_few_threads() {
        assert!((1..=MOST_THREADS).contains(&THREADS.len()));
        let picture = picture(60, 45);
        let size = (picture.width, picture.height);
        let expected: Vec<Vec<u8>> = picture
            .frames()
            .map(|frame| super::super::drawn(frame, size, size, false))
            .collect();
        let all: Vec<Decoding> = (0..30)
            .map(|_| Decoding::start(&picture, size, false, true).expect("a thread"))
            .collect();
        for decoding in &all {
            for frame in expected.iter().map(Some).chain([None]) {
                settle(decoding);
                match (decoding.take(), frame) {
                    (Ready::Frame(came, 1), Some(frame)) => assert!(came == *frame),
                    (Ready::Ended, None) => {}
                    _ => panic!("not the frame that comes next"),
                }
            }
        }
    }

    /// Told to show one frame in three, it leaves out the others and says
    /// how many each stands for, the last ones of the pass too.
    #[test]
    fn frames_left_out_are_counted_with_the_one_before_them() {
        let picture = picture(60, 45);
        let size = (picture.width, picture.height);
        let frames: Vec<Vec<u8>> = picture
            .frames()
            .map(|frame| super::super::drawn(frame, size, size, false))
            .collect();
        let decoding = Decoding::start(&picture, size, false, false).expect("a thread");
        // Those made before it was told are as they were.
        decoding.show_every(3);
        let mut at = 0;
        loop {
            settle(&decoding);
            match decoding.take() {
                Ready::Frame(came, stands) => {
                    assert!(came == frames[at], "the frame at its place");
                    assert!((1..=3).contains(&stands));
                    at += stands;
                }
                Ready::Ended => break,
                _ => panic!("a frame or the end"),
            }
        }
        assert_eq!(at, frames.len(), "none unaccounted for");
    }

    /// A large picture, which holds the fewest frames ahead, has the first
    /// of its next pass ready behind its last, so it loops without a stop.
    #[test]
    fn the_next_pass_is_ready_before_this_one_ends() {
        let picture = picture(60, 45);
        let frames = picture.animation.as_ref().unwrap().delays.len();
        let decoding = Decoding::start(&picture, (900, 675), false, true).expect("a thread");
        for _ in 0..frames - 1 {
            settle(&decoding);
            assert!(matches!(decoding.take(), Ready::Frame(..)));
        }
        settle(&decoding);
        // Nothing more is decoded from here on but what's already held.
        let state = decoding.worker.state();
        let stream = &state.streams[&decoding.id];
        let held: Vec<bool> = stream.ready.iter().map(Option::is_some).collect();
        assert_eq!(stream.ahead, 2);
        assert_eq!(
            held,
            [true, false, true],
            "a frame, the end, the next first"
        );
    }

    /// One asked for a single pass decodes no frame of the next until it's
    /// asked again.
    #[test]
    fn a_single_pass_rests_at_its_end() {
        let picture = picture(60, 45);
        let decoding = Decoding::start(&picture, (30, 22), false, false).expect("a thread");
        let frames = picture.animation.as_ref().unwrap().delays.len();
        for _ in 0..frames {
            settle(&decoding);
            assert!(matches!(decoding.take(), Ready::Frame(..)));
        }
        settle(&decoding);
        assert!(matches!(decoding.take(), Ready::Ended));
        settle(&decoding);
        assert!(matches!(decoding.take(), Ready::NotYet), "it rests");
        decoding.again();
        settle(&decoding);
        assert!(matches!(decoding.take(), Ready::Frame(..)));
    }
}
