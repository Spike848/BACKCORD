//! The few threads moving pictures decode on, shared by every one playing:
//! a view of thirty previews takes no more threads than one of four. A
//! thread decodes, for each picture it was given, a few frames ahead of the
//! one showing, the picture nearest running out first, and sleeps when all
//! have theirs. None runs before a picture plays, and one left with none
//! ends. A picture that loops is decoded for its first pass alone, where
//! that's small enough for its later ones to come from a [`Tape`] of it.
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

use super::tape::Tape;

/// The most threads that decode, on a processor with twice as many cores or
/// more; fewer on a smaller one, half its cores.
const MOST_THREADS: usize = 8;
/// How long a thread with nothing to play stays before it ends.
const IDLE: Duration = Duration::from_secs(10);
/// The frames held ready for a picture: as many as fit these bytes, within
/// [`AHEAD`]. A small picture's many cover the time its file takes to open
/// again as it loops, and a large one's three a slow frame among them.
const AHEAD_BYTES: usize = 3 * 1024 * 1024;
const AHEAD: std::ops::RangeInclusive<usize> = 3..=8;
/// How long the frames held ready last for a picture that plays from its
/// tape, in milliseconds, within the same bounds: none waits for a file to
/// open or decode, so it needs no more.
const TAPED_AHEAD: u64 = 100;
/// The frames left behind in one turn by a picture that starts further on:
/// the thread's other pictures get theirs in between.
const SKIPS: usize = 4;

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

/// How many threads there are to decode on.
pub(crate) fn threads() -> usize {
    THREADS.len()
}

/// How long `picture`'s frames show on average, in milliseconds.
fn pace(picture: &Picture) -> u64 {
    picture.animation.as_ref().map_or(100, |animation| {
        let pass: u64 = animation.delays.iter().map(|delay| u64::from(*delay)).sum();
        (pass / animation.delays.len().max(1) as u64).max(10)
    })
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
    /// Starts decoding `picture`'s frames from the one after the first
    /// `skip`, each drawn at `to`, cut to cover it with `cover`; pass after
    /// pass with `loops`, else one until [`Self::again`]. None when no
    /// thread can start.
    pub(super) fn start(
        picture: &Arc<Picture>,
        to: (u32, u32),
        cover: bool,
        loops: bool,
        skip: usize,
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
                    skip,
                    tape: loops,
                },
                pace: pace(picture),
                held: 0,
                ready: VecDeque::new(),
                ahead: (AHEAD_BYTES / bytes.max(1)).clamp(*AHEAD.start(), *AHEAD.end()),
                taped: false,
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

    /// The bytes held for it: its frames ready, its decoder's and its tape.
    pub(super) fn bytes(&self) -> usize {
        let state = self.worker.state();
        state.streams.get(&self.id).map_or(0, |stream| {
            let ready = stream.ready.iter().flatten();
            ready.map(|(frame, _)| frame.len()).sum::<usize>() + stream.held
        })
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
    /// The frames its first pass leaves behind.
    skip: usize,
    /// Its passes are kept as a [`Tape`], to play again from.
    tape: bool,
}

/// A picture's frames on their way to its player.
struct Stream {
    job: Job,
    /// Frames as drawn, each with how many of the file's it stands for;
    /// none ends a pass.
    ready: VecDeque<Option<(Vec<u8>, usize)>>,
    /// How long one shows on average, in milliseconds.
    pace: u64,
    /// The bytes its pass holds ([`Pass::bytes`]).
    held: usize,
    /// How many it holds ready.
    ahead: usize,
    /// Its passes come from its tape from now on ([`TAPED_AHEAD`]).
    taped: bool,
    loops: bool,
    /// Its pass ended, and no other is wanted yet.
    rests: bool,
    broken: bool,
    /// When a frame was last decoded for it, in the thread's turns.
    served: u64,
}

impl Stream {
    fn wants(&self) -> bool {
        !self.broken && !self.rests && self.frames() < self.most()
    }

    /// How many frames it holds ready now.
    fn most(&self) -> usize {
        if !self.taped {
            return self.ahead;
        }
        let lasting = TAPED_AHEAD.div_ceil(self.pace.max(1)) as usize;
        lasting.clamp(*AHEAD.start(), self.ahead)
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
    /// What to decode next: for the picture whose frames ready run out
    /// first, and of those with none the one served longest ago.
    fn pick(&mut self) -> Option<(u64, Job)> {
        let (id, stream) = self
            .streams
            .iter_mut()
            .filter(|(_, stream)| stream.wants())
            .min_by_key(|(_, stream)| (stream.frames() as u64 * stream.pace, stream.served))?;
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

/// A picture's passes, one after another.
struct Pass {
    /// Its decoder, while it's in the middle of a pass it decodes.
    frames: Option<Box<dyn Iterator<Item = Vec<u8>>>>,
    /// This pass gave a frame.
    any: bool,
    /// The frames this pass still leaves behind, and whether it left any:
    /// it isn't whole then, and isn't kept.
    skip: usize,
    partial: bool,
    taping: Taping,
}

/// What's kept of a picture's passes.
enum Taping {
    /// Nothing: they take too much, or one is all that's wanted.
    Off,
    /// The pass it's at, as it's decoded.
    Recording(Tape),
    /// A whole pass, which every later one comes from.
    Whole(Tape),
}

impl Taping {
    /// Keeps `frame` of a pass being recorded; one that takes too much is
    /// let go of.
    fn record(&mut self, frame: &[u8]) {
        if let Self::Recording(tape) = self
            && !tape.record(frame)
        {
            *self = Self::Off;
        }
    }
}

impl Pass {
    fn new(job: &Job) -> Self {
        Self {
            frames: None,
            any: false,
            skip: job.skip,
            partial: job.skip > 0,
            taping: if job.tape {
                Taping::Recording(Tape::new(job.to.0 as usize * job.to.1 as usize * 4))
            } else {
                Taping::Off
            },
        }
    }

    /// The bytes it holds: a decoder's about two of the picture's frames.
    fn bytes(&self, job: &Job) -> usize {
        let decoder = if self.frames.is_some() {
            job.picture.rgba.len() * 2
        } else {
            0
        };
        decoder
            + match &self.taping {
                Taping::Off => 0,
                Taping::Recording(tape) | Taping::Whole(tape) => tape.bytes(),
            }
    }

    fn next(&mut self, job: &Job) -> Ready {
        if let Taping::Whole(tape) = &mut self.taping {
            if !tape.advance() {
                tape.rewind();
                return Ready::Ended;
            }
            let frame = tape.frame();
            let mut stands = 1;
            while stands < job.every && tape.advance() {
                stands += 1;
            }
            return Ready::Frame(frame, stands);
        }
        let from = (job.picture.width, job.picture.height);
        // Leaving frames out may reach the end first.
        let frames = self
            .frames
            .get_or_insert_with(|| Box::new(job.picture.frames().fuse()));
        if self.skip > 0 {
            for _ in 0..self.skip.min(SKIPS) {
                self.any |= frames.next().is_some();
                self.skip -= 1;
            }
            // The thread goes on to the picture that needs it most.
            return Ready::NotYet;
        }
        match frames.next() {
            Some(frame) => {
                self.any = true;
                let shown = super::drawn(frame, from, job.to, job.cover);
                if !self.partial {
                    self.taping.record(&shown);
                }
                let mut stands = 1;
                while stands < job.every
                    && let Some(left_out) = frames.next()
                {
                    // Kept all the same: later passes may show it.
                    if !self.partial && matches!(self.taping, Taping::Recording(_)) {
                        self.taping
                            .record(&super::drawn(left_out, from, job.to, job.cover));
                    }
                    stands += 1;
                }
                Ready::Frame(shown, stands)
            }
            None if self.any => {
                self.frames = None;
                self.any = false;
                if !std::mem::take(&mut self.partial) {
                    self.taping = match std::mem::replace(&mut self.taping, Taping::Off) {
                        Taping::Recording(mut tape) => {
                            tape.rewind();
                            Taping::Whole(tape)
                        }
                        taping => taping,
                    };
                }
                Ready::Ended
            }
            None => Ready::Broken,
        }
    }
}

impl Worker {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The pixels its pictures take to decode, a second.
    fn load(&self) -> u64 {
        self.state()
            .streams
            .values()
            .map(|stream| {
                let picture = &stream.job.picture;
                u64::from(picture.width) * u64::from(picture.height) * 1000 / stream.pace
            })
            .sum()
    }

    fn run(&self) {
        // As the window's thread: pictures arriving don't hold its frames up.
        backcord_core::mr1_quiet::raise_window_thread();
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
                    .or_insert_with(|| Pass::new(&job))
                    .next(&job)
            }))
            .unwrap_or(Ready::Broken);
            SPENT.fetch_add(began.elapsed().as_micros() as u64, Ordering::Relaxed);
            if matches!(made, Ready::Broken) {
                passes.remove(&id);
            }
            let pass = passes.get(&id);
            let held = pass.map_or(0, |pass| pass.bytes(&job));
            let taped = pass.is_some_and(|pass| matches!(pass.taping, Taping::Whole(_)));
            drop(job);
            state = self.state();
            if let Some(stream) = state.streams.get_mut(&id) {
                stream.held = held;
                stream.taped = taped;
                match made {
                    Ready::Frame(frame, stands) => stream.ready.push_back(Some((frame, stands))),
                    Ready::Ended => {
                        stream.ready.push_back(None);
                        stream.rests = !stream.loops;
                    }
                    // Still on its way to the frame it starts at.
                    Ready::NotYet => {}
                    Ready::Broken => stream.broken = true,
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
            .map(|_| Decoding::start(&picture, size, false, true, 0).expect("a thread"))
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
        let decoding = Decoding::start(&picture, size, false, false, 0).expect("a thread");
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
        let decoding = Decoding::start(&picture, (900, 675), false, true, 0).expect("a thread");
        for _ in 0..frames - 1 {
            settle(&decoding);
            assert!(matches!(decoding.take(), Ready::Frame(..)));
        }
        settle(&decoding);
        // Nothing more is decoded from here on but what's already held.
        let state = decoding.worker.state();
        let stream = &state.streams[&decoding.id];
        let held: Vec<bool> = stream.ready.iter().map(Option::is_some).collect();
        assert_eq!(stream.ahead, 3);
        assert_eq!(
            held,
            [true, false, true, true],
            "a frame, the end, the next pass's first two"
        );
    }

    /// The job a pass is asked for by hand, with no thread.
    fn job(picture: &Arc<Picture>, every: usize, skip: usize) -> Job {
        Job {
            picture: picture.clone(),
            to: (picture.width, picture.height),
            cover: false,
            every,
            skip,
            tape: true,
        }
    }

    /// The frames of a pass, and how many each stands for, to its end.
    fn played(pass: &mut Pass, job: &Job) -> Vec<(Vec<u8>, usize)> {
        let mut frames = Vec::new();
        loop {
            match pass.next(job) {
                Ready::Frame(frame, stands) => frames.push((frame, stands)),
                Ready::NotYet => {}
                Ready::Ended => return frames,
                Ready::Broken => panic!("it decodes"),
            }
        }
    }

    /// Every frame of `picture` as drawn, each standing for itself.
    fn whole(picture: &Picture) -> Vec<(Vec<u8>, usize)> {
        let size = (picture.width, picture.height);
        picture
            .frames()
            .map(|frame| (super::super::drawn(frame, size, size, false), 1))
            .collect()
    }

    /// The decoder goes after the first pass, frames left out in it or not,
    /// and the later ones are the same frames.
    #[test]
    fn a_loop_is_decoded_once() {
        let picture = picture(60, 45);
        let expected = whole(&picture);
        let all = job(&picture, 1, 0);
        for every in [1, 3] {
            let first = job(&picture, every, 0);
            let mut pass = Pass::new(&first);
            let shown = played(&mut pass, &first);
            assert_eq!(shown.len(), expected.len().div_ceil(every));
            assert!(matches!(pass.taping, Taping::Whole(_)));
            assert!(played(&mut pass, &all) == expected);
            assert!(played(&mut pass, &all) == expected);
            assert!(pass.frames.is_none(), "nothing decoded again");
        }
    }

    /// One that goes on from a frame further on has that one first, then
    /// whole passes, of which it keeps the first.
    #[test]
    fn a_picture_starts_at_the_frame_asked_for() {
        let picture = picture(60, 45);
        let expected = whole(&picture);
        let skip = expected.len() - 1;
        let job = job(&picture, 1, skip);
        let mut pass = Pass::new(&job);
        assert!(played(&mut pass, &job) == expected[skip..]);
        assert!(matches!(pass.taping, Taping::Recording(_)), "not whole");
        assert!(played(&mut pass, &job) == expected);
        assert!(matches!(pass.taping, Taping::Whole(_)));
    }

    /// Of two pictures the one whose frames ready run out first is decoded
    /// next, not the one with fewer of them.
    #[test]
    fn the_picture_that_runs_out_first_goes_first() {
        let picture = picture(60, 45);
        let stream = |ready: usize, pace: u64| Stream {
            job: job(&picture, 1, 0),
            ready: (0..ready).map(|_| Some((Vec::new(), 1))).collect(),
            pace,
            held: 0,
            ahead: 8,
            taped: false,
            loops: true,
            rests: false,
            broken: false,
            served: 0,
        };
        let mut state = State::default();
        state.streams.insert(1, stream(1, 100));
        state.streams.insert(2, stream(3, 16));
        assert_eq!(state.pick().map(|(id, _)| id), Some(2), "48 ms against 100");
    }

    /// Played from its tape, a small picture holds fewer frames ready than
    /// while it's decoded.
    #[test]
    fn a_taped_picture_holds_fewer_frames_ready() {
        let picture = picture(60, 45);
        let decoding = Decoding::start(&picture, (picture.width, picture.height), false, true, 0)
            .expect("a thread");
        let held = || {
            settle(&decoding);
            let state = decoding.worker.state();
            let stream = &state.streams[&decoding.id];
            (stream.taped, stream.frames())
        };
        // Its eight frames, before its first pass is known to have ended.
        assert_eq!(held(), (false, 8));
        for _ in 0..24 {
            settle(&decoding);
            assert!(!matches!(decoding.take(), Ready::Broken | Ready::NotYet));
        }
        // They show for 120 ms each: the least.
        assert_eq!(held(), (true, 3));
    }

    /// A fast one keeps a tenth of a second ready, within what a decoded one
    /// of its size does.
    #[test]
    fn a_fast_taped_picture_keeps_more_ready() {
        let picture = picture(60, 45);
        let most = |pace: u64, ahead: usize| {
            Stream {
                job: job(&picture, 1, 0),
                ready: VecDeque::new(),
                pace,
                held: 0,
                ahead,
                taped: true,
                loops: true,
                rests: false,
                broken: false,
                served: 0,
            }
            .most()
        };
        assert_eq!(most(16, 8), 7);
        assert_eq!(most(10, 8), 8);
        assert_eq!(most(16, 3), 3, "a large one");
    }

    /// One asked for a single pass decodes no frame of the next until it's
    /// asked again.
    #[test]
    fn a_single_pass_rests_at_its_end() {
        let picture = picture(60, 45);
        let decoding = Decoding::start(&picture, (30, 22), false, false, 0).expect("a thread");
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
