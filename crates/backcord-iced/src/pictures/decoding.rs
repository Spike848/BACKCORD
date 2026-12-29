//! The few threads moving pictures decode on, shared by every one playing:
//! a view of thirty previews takes no more threads than one of four. A
//! thread decodes, for each picture it was given, a few frames ahead of the
//! one showing, the picture nearest running out first, and sleeps when all
//! have theirs. None runs before a picture plays, and one left with none
//! ends. A picture that loops is decoded for its first pass alone, where
//! that's small enough for its later ones to come from a [`Tape`] of it.
//!
//! A thread is woken once a picture is down to about half its frames
//! ([`Stream::low`]), with [`SPARE`] of it left at the least, not at each
//! frame shown, and then fills up all of its pictures. One whose frames take
//! long to decode waits until the quick ones have theirs, so none of those
//! comes late for it ([`State::pick`]). And pictures that take little go together on one thread rather
//! than each on its own ([`ENOUGH`]), so a page of avatars wakes one thread
//! a few times a second.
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

use super::tape::{Next, Tape, Whole};

/// The most threads that decode, on a processor with twice as many cores or
/// more; fewer on a smaller one, half its cores.
const MOST_THREADS: usize = 8;
/// How long a thread with nothing to play stays before it ends.
const IDLE: Duration = Duration::from_secs(10);
/// The frames held ready for a picture: as many as fit these bytes, within
/// [`AHEAD`]. A small picture's many cover the time its file takes to open
/// again as it loops, and a large one's three a slow frame among them. A
/// fast one holds as many as last twice [`SPARE`], a large one of them one
/// more than last it once.
const AHEAD_BYTES: usize = 3 * 1024 * 1024;
const AHEAD: usize = 8;
/// How long the frames ready still last, in milliseconds, when more are
/// made, whatever they are: the thread may be at another picture's slow
/// frame just then.
const SPARE: u64 = 80;
/// The fewest frames still ready then.
const SPARE_FRAMES: usize = 2;
/// The frames left behind in one turn by a picture that starts further on:
/// the thread's other pictures get theirs in between. No more once they
/// took [`SLOW`].
const SKIPS: usize = 4;
/// A picture is slow while a frame of it takes this long to make: the
/// thread's quick ones go before it.
const SLOW: Duration = Duration::from_millis(8);
/// The turns the quick ones may take before a slow one gets one all the
/// same: more than filling them all up takes, unless the thread can't keep
/// up with them alone.
const PATIENCE: u64 = 1024;

/// The pixels a second a thread takes to decode before a new picture goes to
/// another: some ten avatars 128 across, about a tenth of a core.
const ENOUGH: u64 = 4_000_000;
/// How many times less than decoding it takes to play a picture from its
/// tape.
const TAPED_COSTS: u64 = 8;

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

/// Runs `run` after `delay`, on one of the threads that decode: one that
/// runs already, asleep most of the time, rather than a new one. Whether it
/// will.
pub(crate) fn later(delay: Duration, run: impl FnOnce() + Send + 'static) -> bool {
    let running = THREADS.iter().find(|worker| worker.state().running);
    let Some(worker) = running.or(THREADS.first()) else {
        return false;
    };
    let mut state = worker.state();
    if !worker.runs(&mut state) {
        return false;
    }
    state.timers.push((Instant::now() + delay, Box::new(run)));
    drop(state);
    worker.wake.notify_one();
    true
}

/// Which thread takes a picture of `own` pixels a second, by what each has:
/// the first with room for it within [`ENOUGH`], else the one with the least.
fn thread_for(loads: &[u64], own: u64) -> Option<usize> {
    loads
        .iter()
        .position(|load| load + own <= ENOUGH)
        .or_else(|| (0..loads.len()).min_by_key(|at| loads[*at]))
}

/// The pixels `picture` takes to decode, a second.
fn weight(picture: &Picture, pace: u64) -> u64 {
    u64::from(picture.width) * u64::from(picture.height) * 1000 / pace
}

/// How long `picture`'s frames show on average, in milliseconds.
fn pace(picture: &Picture) -> u64 {
    picture.animation.as_ref().map_or(100, |animation| {
        let pass: u64 = animation.delays.iter().map(|delay| u64::from(*delay)).sum();
        (pass / animation.delays.len().max(1) as u64).max(10)
    })
}

/// How many frames last [`SPARE`], wherever among `delays` they start.
fn spare(delays: &[u32]) -> usize {
    let lasting = |from: usize| {
        let (mut lasted, mut frames) = (0, 0);
        while lasted < SPARE {
            lasted += u64::from(delays[(from + frames) % delays.len()].max(super::LEAST_DELAY));
            frames += 1;
        }
        frames
    };
    let most = (0..delays.len()).map(lasting).max();
    most.unwrap_or(0).max(SPARE_FRAMES)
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
    /// `skip`, one in `every` made as drawn from the first on
    /// ([`Self::show_every`]), each drawn at `to`, cut to cover it with
    /// `cover`; pass after pass with `loops`, else one until
    /// [`Self::again`]. None when no thread can start.
    pub(super) fn start(
        picture: &Arc<Picture>,
        to: (u32, u32),
        cover: bool,
        loops: bool,
        every: usize,
        skip: usize,
    ) -> Option<Self> {
        let pace = pace(picture);
        let loads: Vec<u64> = THREADS.iter().map(Worker::load).collect();
        let worker = &THREADS[thread_for(&loads, weight(picture, pace))?];
        let mut state = worker.state();
        if !worker.runs(&mut state) {
            return None;
        }
        let id = state.next;
        state.next += 1;
        let job = Job {
            picture: picture.clone(),
            to,
            cover,
            every: every.max(1),
            skip,
            tape: loops,
        };
        let stream = Stream {
            served: state.turns,
            ..Stream::new(job, loops)
        };
        state.streams.insert(id, stream);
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
        let low = stream.runs_low();
        drop(state);
        if low {
            self.worker.wake.notify_one();
        }
        taken
    }

    /// Whether [`Self::take`] gives a frame.
    pub(super) fn ready(&self) -> bool {
        let state = self.worker.state();
        let stream = state.streams.get(&self.id);
        stream.is_some_and(|stream| matches!(stream.ready.front(), Some(Some(_))))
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

    /// Whether it holds all the frames it may; its thread fills it up if
    /// not, however many it has.
    #[cfg(test)]
    pub(super) fn settled(&self) -> bool {
        let mut state = self.worker.state();
        if state
            .streams
            .get(&self.id)
            .is_none_or(|stream| !stream.wants())
        {
            return true;
        }
        state.filling = true;
        drop(state);
        self.worker.wake.notify_one();
        false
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
    /// How many it holds ready, at the most.
    ahead: usize,
    /// How many of them last [`SPARE`].
    spare: usize,
    /// Its passes come from its tape from now on.
    taped: bool,
    /// How long its frames took to make lately, the longest counting most;
    /// zero before the first.
    took: Duration,
    /// It held all it may once: it plays on from there.
    filled: bool,
    loops: bool,
    /// Its pass ended, and no other is wanted yet.
    rests: bool,
    broken: bool,
    /// When a frame was last decoded for it, in the thread's turns.
    served: u64,
}

impl Stream {
    fn new(job: Job, loops: bool) -> Self {
        let bytes = job.to.0 as usize * job.to.1 as usize * 4;
        let animation = job.picture.animation.as_ref();
        let spare = animation.map_or(SPARE_FRAMES, |animation| spare(&animation.delays));
        Self {
            pace: pace(&job.picture),
            job,
            ready: VecDeque::new(),
            held: 0,
            ahead: (AHEAD_BYTES / bytes.max(1)).clamp(spare + 1, AHEAD.max(spare * 2)),
            spare,
            taped: false,
            took: Duration::ZERO,
            filled: false,
            loops,
            rests: false,
            broken: false,
            served: 0,
        }
    }

    /// Its frames are known to take no time to speak of.
    fn quick(&self) -> bool {
        !self.took.is_zero() && self.took < SLOW
    }

    fn slow(&self) -> bool {
        self.took >= SLOW
    }

    fn wants(&self) -> bool {
        !self.broken && !self.rests && self.frames() < self.most()
    }

    /// Whether its thread is woken for it.
    fn runs_low(&self) -> bool {
        self.wants() && self.frames() <= self.low()
    }

    /// How few frames ready wake its thread: half of them, and as many as
    /// last [`SPARE`] at the least.
    fn low(&self) -> usize {
        self.most().div_ceil(2).max(self.spare)
    }

    /// The most frames it holds ready now: from its tape, twice those that
    /// last [`SPARE`], as none waits for a file to open or decode, unless
    /// the tape's own is on a disk that takes long.
    fn most(&self) -> usize {
        if self.taped && !self.slow() {
            self.ahead.min(self.spare * 2)
        } else {
            self.ahead
        }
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
    /// A picture ran low: all of them are being filled up.
    filling: bool,
    /// What runs later, and when ([`later`]).
    timers: Vec<(Instant, Box<dyn FnOnce() + Send>)>,
}

impl State {
    /// What to decode next: for the picture whose frames ready run out
    /// first, and of those with none the one served longest ago. Nothing
    /// until one of them runs low ([`Stream::runs_low`]); then all of them
    /// until each is full.
    ///
    /// The thread can do nothing else while it makes a frame, so before one
    /// of a slow picture the quick ones are all filled up, and before the
    /// first of one not known yet, those that play and run low.
    fn pick(&mut self) -> Option<(u64, Job)> {
        if !self.filling && !self.streams.values().any(Stream::runs_low) {
            return None;
        }
        let next = self.first(|_| true);
        self.filling = next.is_some();
        let mut id = next?;
        let stream = self.streams.get(&id)?;
        if !stream.quick() && self.turns.saturating_sub(stream.served) < PATIENCE {
            let slow = stream.slow();
            let quick = self
                .first(|stream| stream.quick() && (slow || (stream.filled && stream.runs_low())));
            id = quick.unwrap_or(id);
        }
        self.turns += 1;
        let stream = self.streams.get_mut(&id)?;
        stream.served = self.turns;
        Some((id, stream.job.clone()))
    }

    /// The picture that runs out first, among those `of` says that want
    /// frames.
    fn first(&self, of: impl Fn(&Stream) -> bool) -> Option<u64> {
        self.streams
            .iter()
            .filter(|(_, stream)| stream.wants() && of(stream))
            .min_by_key(|(_, stream)| (stream.frames() as u64 * stream.pace, stream.served))
            .map(|(id, _)| *id)
    }

    /// What a turn for the picture of `id` `made`, and how long it `took`.
    fn made(&mut self, id: u64, made: Ready, took: Duration, held: usize, taped: bool) {
        let Some(stream) = self.streams.get_mut(&id) else {
            return;
        };
        // A tape's frames take nothing like the decoder's before them.
        let before = if taped == stream.taped {
            stream.took
        } else {
            Duration::ZERO
        };
        stream.took = took.max(before * 7 / 8).max(Duration::from_nanos(1));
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
        stream.filled |= !stream.wants();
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
    /// A whole pass, of which too much is still on its way to the tape's
    /// file: the picture is decoded for one more.
    Written(Tape),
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

    /// A pass ended, whole: what's kept is played from now on, if it's all
    /// there.
    fn ended(&mut self) {
        *self = match std::mem::replace(self, Self::Off) {
            Self::Recording(mut tape) | Self::Written(mut tape) => match tape.whole() {
                Whole::Yes => {
                    tape.rewind();
                    Self::Whole(tape)
                }
                Whole::NotYet => Self::Written(tape),
                Whole::Never => Self::Off,
            },
            kept => kept,
        };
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
                let animation = job.picture.animation.as_ref();
                Taping::Recording(Tape::new(
                    job.to,
                    animation.map_or(0, |animation| animation.delays.len()),
                ))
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
                Taping::Recording(tape) | Taping::Written(tape) | Taping::Whole(tape) => {
                    tape.bytes()
                }
            }
    }

    fn next(&mut self, job: &Job) -> Ready {
        if let Taping::Whole(tape) = &mut self.taping {
            match tape.advance() {
                Next::Frame => {
                    let frame = tape.frame();
                    let mut stands = 1;
                    while stands < job.every && tape.advance() == Next::Frame {
                        stands += 1;
                    }
                    return Ready::Frame(frame, stands);
                }
                Next::End => {
                    tape.rewind();
                    return Ready::Ended;
                }
                // Decoded from now on, from the frame it was to give.
                Next::Lost => {
                    self.skip = tape.played();
                    self.partial = true;
                    self.any = false;
                    self.taping = Taping::Off;
                }
            }
        }
        let from = (job.picture.width, job.picture.height);
        // Leaving frames out may reach the end first.
        let frames = self
            .frames
            .get_or_insert_with(|| Box::new(job.picture.frames().fuse()));
        if self.skip > 0 {
            let began = Instant::now();
            for _ in 0..self.skip.min(SKIPS) {
                self.any |= frames.next().is_some();
                self.skip -= 1;
                if began.elapsed() >= SLOW {
                    break;
                }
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
                    self.taping.ended();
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

    /// The pixels its pictures take to decode, a second; those that play
    /// from their tapes, what comes to as much. A slow one is as much as a
    /// thread takes: no other joins it while another thread has room.
    fn load(&self) -> u64 {
        self.state()
            .streams
            .values()
            .map(|stream| {
                let weight = weight(&stream.job.picture, stream.pace);
                if stream.slow() {
                    weight.max(ENOUGH)
                } else if stream.taped {
                    weight / TAPED_COSTS
                } else {
                    weight
                }
            })
            .sum()
    }

    /// Starts its thread unless it runs, with its `state` locked, which the
    /// thread waits for. Whether it runs.
    fn runs(&'static self, state: &mut State) -> bool {
        if !state.running {
            state.running = std::thread::Builder::new()
                .name("backcord-frames".into())
                .spawn(move || self.run())
                .inspect_err(|error| {
                    tracing::warn!("no thread to decode moving pictures in: {error}");
                })
                .is_ok();
        }
        state.running
    }

    fn run(&self) {
        // As the window's thread: pictures arriving don't hold its frames up.
        backcord_core::quiet_call::raise_window_thread();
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
            let now = Instant::now();
            if let Some(at) = state.timers.iter().position(|(due, _)| *due <= now) {
                let (_, run) = state.timers.swap_remove(at);
                drop(state);
                // Whatever it does, the pictures play on.
                drop(catch_unwind(AssertUnwindSafe(run)));
                state = self.state();
                continue;
            }
            let Some((id, job)) = state.pick() else {
                if let Some(due) = state.timers.iter().map(|(due, _)| *due).min() {
                    (state, _) = self
                        .wake
                        .wait_timeout(state, due.saturating_duration_since(now))
                        .unwrap_or_else(PoisonError::into_inner);
                } else if state.streams.is_empty() {
                    let (woken, waited) = self
                        .wake
                        .wait_timeout(state, IDLE)
                        .unwrap_or_else(PoisonError::into_inner);
                    state = woken;
                    if waited.timed_out() && state.streams.is_empty() && state.timers.is_empty() {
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
            let took = began.elapsed();
            SPENT.fetch_add(took.as_micros() as u64, Ordering::Relaxed);
            if matches!(made, Ready::Broken) {
                passes.remove(&id);
            }
            let pass = passes.get(&id);
            let held = pass.map_or(0, |pass| pass.bytes(&job));
            let taped = pass.is_some_and(|pass| matches!(pass.taping, Taping::Whole(_)));
            drop(job);
            state = self.state();
            state.made(id, made, took, held, taped);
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
            .map(|_| Decoding::start(&picture, size, false, true, 1, 0).expect("a thread"))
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
        let decoding = Decoding::start(&picture, size, false, false, 1, 0).expect("a thread");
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
        let decoding = Decoding::start(&picture, (900, 675), false, true, 1, 0).expect("a thread");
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

    /// Measures what a frame of an avatar 128 across takes, decoded and
    /// kept, then played from its tape, and what the tape takes.
    /// `cargo test --profile measure -p backcord-iced --lib measure_a_tape -- --ignored --nocapture`
    #[test]
    #[ignore = "a measurement"]
    fn measure_a_tape() {
        for name in ["hello.gif", "dance.webp", "party.webp", "spin.webp"] {
            let file = format!(
                "{}/../../testing/fixtures/gifs/{name}",
                env!("CARGO_MANIFEST_DIR")
            );
            let picture = Arc::new(
                backcord_core::chat::decode_picture_at(std::path::Path::new(&file), 128, 128)
                    .expect("decoded"),
            );
            let job = job(&picture, 1, 0);
            let mut pass = Pass::new(&job);
            let began = Instant::now();
            let frames = played(&mut pass, &job).len();
            let decoded = began.elapsed() / frames as u32;
            let began = Instant::now();
            for _ in 0..20 {
                played(&mut pass, &job);
            }
            let taped = began.elapsed() / (20 * frames as u32);
            println!(
                "{name}: {frames} frames, each {decoded:?} decoded and kept, {taped:?} from the \
                 tape; {} bytes of tape for {} as drawn",
                pass.bytes(&job),
                frames * picture.rgba.len()
            );
        }
    }

    /// Measures what a second of a GIF takes, stage by stage, for the files
    /// in the folder `BACKCORD_CLIPS` names, drawn at the sizes measured.
    /// `cargo test --profile measure -p backcord-iced --lib measure_moving_pictures -- --ignored --nocapture`
    #[test]
    #[ignore = "a measurement"]
    fn measure_moving_pictures() {
        let folder = std::env::var("BACKCORD_CLIPS").expect("a folder of clips");
        let mut files: Vec<_> = std::fs::read_dir(folder)
            .expect("read")
            .filter_map(|entry| Some(entry.ok()?.path()))
            .filter(|path| path.extension().is_some_and(|end| end != "mkv"))
            .collect();
        files.sort();
        for file in files {
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            let to = if name.starts_with('a') {
                (400, 297)
            } else {
                (280, 300)
            };
            let picture = backcord_core::chat::decode_picture_at(&file, 550, 450).expect("decoded");
            let from = (picture.width, picture.height);
            let pass: u32 = picture
                .animation
                .as_ref()
                .expect("moves")
                .delays
                .iter()
                .sum();
            let time = |run: &mut dyn FnMut()| {
                let began = Instant::now();
                run();
                began.elapsed()
            };
            let mut frames = Vec::new();
            let run = &mut || drop(std::hint::black_box(picture.frames().last()));
            time(run);
            let decode = time(run);
            frames.extend(picture.frames());
            let count = frames.len() as u32;
            let mut shown = Vec::new();
            let fit = time(&mut || {
                shown = frames
                    .iter()
                    .map(|frame| super::super::drawn(frame.clone(), from, to, true))
                    .collect();
            });
            let whole = (0.0, 0.0, from.0 as f32, from.1 as f32);
            let fit_before = time(&mut || {
                for frame in &frames {
                    std::hint::black_box(crate::paint::smaller_before(
                        frame, from, to, whole, true,
                    ));
                }
            });
            let copy = time(&mut || {
                for frame in &frames {
                    std::hint::black_box(frame.clone());
                }
            });
            let mut pack = Vec::new();
            let packing = time(&mut || {
                let mut before = vec![0; shown[0].len()];
                for frame in &shown {
                    pack.push(super::super::packing::packed(&before, frame, to.0 as usize));
                    before.copy_from_slice(frame);
                }
            });
            let mut now = vec![0; shown[0].len()];
            let unpacking = time(&mut || {
                for packed in &pack {
                    super::super::packing::unpack(packed, &mut now, to.0 as usize);
                    std::hint::black_box(now.clone());
                }
            });
            let bytes: usize = pack.iter().map(Vec::len).sum();
            // As it plays: its first pass, then ten from its tape.
            let job = Job {
                to,
                cover: true,
                ..job(&Arc::new(picture), 1, 0)
            };
            let mut playing = Pass::new(&job);
            let first = time(&mut || assert_eq!(played(&mut playing, &job).len(), frames.len()));
            let Taping::Whole(tape) = &playing.taping else {
                panic!("it's kept");
            };
            tape.written();
            let later = time(&mut || {
                for _ in 0..10 {
                    played(&mut playing, &job);
                }
            }) / 10;
            let each = |took: Duration| took.as_secs_f64() * 1000.0 / f64::from(count);
            let core = |took: Duration| took.as_secs_f64() * 100_000.0 / f64::from(pass);
            println!(
                "{name:8} {from:?} to {to:?}, {count} in {pass} ms; a frame, in ms: decoded {:.2}, \
                 fitted {:.2} (was {:.2}), packed {:.2}, unpacked {:.2}; of a core: decoded each \
                 pass {:.1}%, first pass {:.1}%, later ones {:.2}%; {} KB a frame of {}, {:.1} MiB \
                 a pass, {} KB in memory",
                each(decode),
                each(fit.saturating_sub(copy)),
                each(fit_before),
                each(packing),
                each(unpacking),
                core(decode + fit_before),
                core(first),
                core(later),
                bytes / 1024 / count as usize,
                shown[0].len() / 1024,
                bytes as f64 / 1024.0 / 1024.0,
                playing.bytes(&job) / 1024,
            );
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

    /// One whose tape's file goes as it plays from it is decoded again from
    /// the very frame it was at: none is missed or shown twice.
    #[test]
    fn a_picture_whose_tape_is_lost_goes_on() {
        let picture = picture(60, 45);
        let expected = whole(&picture);
        let job = job(&picture, 1, 0);
        for lost in [0, 3] {
            let mut pass = Pass::new(&job);
            pass.taping = Taping::Recording(Tape::in_file((picture.width, picture.height)));
            assert!(played(&mut pass, &job) == expected);
            let Taping::Whole(tape) = &pass.taping else {
                panic!("it's kept");
            };
            tape.written();
            assert!(played(&mut pass, &job) == expected, "from the file");
            assert!(pass.frames.is_none(), "nothing decoded again");
            let mut frames = Vec::new();
            for index in 0.. {
                if index == lost
                    && let Taping::Whole(tape) = &pass.taping
                {
                    tape.lose();
                }
                match pass.next(&job) {
                    Ready::Frame(frame, stands) => frames.push((frame, stands)),
                    Ready::NotYet => {}
                    Ready::Ended => break,
                    Ready::Broken => panic!("it decodes"),
                }
            }
            assert!(frames == expected, "lost at {lost}");
            assert!(matches!(pass.taping, Taping::Off));
            assert!(played(&mut pass, &job) == expected);
        }
    }

    /// Of two pictures the one whose frames ready run out first is decoded
    /// next, not the one with fewer of them.
    #[test]
    fn the_picture_that_runs_out_first_goes_first() {
        let picture = picture(60, 45);
        let stream = |ready: usize, pace: u64| Stream {
            ready: (0..ready).map(|_| Some((Vec::new(), 1))).collect(),
            pace,
            ..Stream::new(job(&picture, 1, 0), true)
        };
        let mut state = State::default();
        state.streams.insert(1, stream(1, 100));
        state.streams.insert(2, stream(3, 16));
        assert_eq!(state.pick().map(|(id, _)| id), Some(2), "48 ms against 100");
    }

    /// Frames shown one by one wake nothing until a picture is down to half
    /// of its own; then each of the thread's is filled up in the one go.
    #[test]
    fn a_thread_refills_all_its_pictures_at_once() {
        let picture = picture(60, 45);
        let stream = |ready: usize| Stream {
            ready: (0..ready).map(|_| Some((Vec::new(), 1))).collect(),
            pace: 40,
            ..Stream::new(job(&picture, 1, 0), true)
        };
        let mut state = State::default();
        state.streams.insert(1, stream(5));
        state.streams.insert(2, stream(7));
        assert!(state.pick().is_none(), "both have enough");
        state.streams.insert(1, stream(4));
        let mut made = 0;
        while let Some((id, _)) = state.pick() {
            let stream = state.streams.get_mut(&id).expect("its picture");
            stream.ready.push_back(Some((Vec::new(), 1)));
            made += 1;
        }
        assert_eq!(made, 4 + 1);
        state.streams.insert(2, stream(7));
        assert!(state.pick().is_none(), "asleep again");
    }

    /// Plays every picture of `state` on a clock of the test's own for ten
    /// seconds, from one second on: how many of the frames of each came late.
    /// `cost` is how long the thread takes to make one of each.
    fn late(state: &mut State, cost: impl Fn(u64) -> Duration) -> HashMap<u64, usize> {
        let ms = Duration::from_millis;
        let mut due: HashMap<u64, Duration> = state
            .streams
            .keys()
            .map(|id| (*id, ms(1000 + id * 3)))
            .collect();
        let mut late: HashMap<u64, usize> = due.keys().map(|id| (*id, 0)).collect();
        // What the thread makes now, and when it's done.
        let mut making: Option<(u64, Duration)> = None;
        let mut now = Duration::ZERO;
        while now < ms(11_000) {
            if making.is_none() {
                making = state.pick().map(|(id, _)| (id, now + cost(id)));
            }
            let shows = due.values().min().copied();
            let made = making.map(|(_, at)| at);
            now = shows.into_iter().chain(made).min().expect("one plays");
            if let Some((id, at)) = making
                && at == now
            {
                making = None;
                let taped = state.streams[&id].taped;
                state.made(id, Ready::Frame(Vec::new(), 1), cost(id), 0, taped);
            }
            for (id, due) in &mut due {
                if *due != now {
                    continue;
                }
                let stream = state.streams.get_mut(id).expect("its picture");
                if stream.ready.pop_front().is_some() {
                    *due += ms(stream.pace);
                } else {
                    *late.entry(*id).or_default() += 1;
                    *due += super::super::NOT_READY;
                }
            }
        }
        late
    }

    /// Two very large pictures, which take the thread 60 ms a frame and more
    /// than all of its time, beside twenty small ones: not one frame of
    /// those is late, decoded or from their tapes, at 25 a second or 100, nor
    /// where the large ones play from their files on a disk as slow as that.
    #[test]
    fn slow_pictures_make_no_quick_one_late() {
        let picture = picture(60, 45);
        for (pace, taped, filed) in [
            (40, false, false),
            (40, true, false),
            (20, true, false),
            (10, true, false),
            (20, true, true),
        ] {
            let mut state = State::default();
            for id in 0..22 {
                let mut stream = Stream::new(job(&picture, 1, 0), true);
                stream.pace = if id < 20 { pace } else { 50 };
                stream.taped = if id < 20 { taped } else { filed };
                stream.spare = spare(&[stream.pace as u32]);
                stream.ahead = if id < 20 {
                    AHEAD.max(stream.spare * 2)
                } else {
                    stream.spare + 1
                };
                state.streams.insert(id, stream);
            }
            let slow = Duration::from_millis(60);
            let late = late(&mut state, |id| {
                if id < 20 {
                    Duration::from_micros(300)
                } else {
                    slow
                }
            });
            let quick: usize = (0..20).map(|id| late[&id]).sum();
            assert_eq!(quick, 0, "every {pace} ms, taped: {taped}");
            for id in 20..22 {
                // It goes on too, as far as the thread's time goes.
                let stream = &state.streams[&id];
                assert!(stream.slow() && stream.most() == stream.ahead);
                assert!(state.turns - state.streams[&id].served < PATIENCE * 2);
            }
        }
    }

    /// Whatever its pace, large or small, a picture that plays has 80 ms of
    /// frames ready, and two of them, when more are made.
    #[test]
    fn frames_are_made_with_time_to_spare() {
        assert_eq!(spare(&[40]), 2);
        assert_eq!(spare(&[16, 17, 17]), 5);
        assert_eq!(spare(&[500]), 2, "two at the least");
        assert_eq!(spare(&[0; 4]), 8, "shown for 10 each");
        assert_eq!(spare(&[1000, 20, 20, 20, 20, 20]), 4, "its fast part");
        let picture = picture(60, 45);
        for spare in 2..=8 {
            for large in [false, true] {
                for taped in [false, true] {
                    let mut stream = Stream::new(job(&picture, 1, 0), true);
                    stream.spare = spare;
                    stream.ahead = if large {
                        spare + 1
                    } else {
                        AHEAD.max(spare * 2)
                    };
                    stream.taped = taped;
                    assert!(stream.low() >= spare && stream.low() < stream.most());
                }
            }
        }
    }

    /// Small pictures share a thread; one past what it takes goes to the
    /// next, and past what all take, to the one with the least.
    #[test]
    fn pictures_that_take_little_share_a_thread() {
        let avatar = 128 * 128 * 25;
        assert_eq!(thread_for(&[0, 0], avatar), Some(0));
        assert_eq!(thread_for(&[avatar * 8, 0], avatar), Some(0));
        assert_eq!(thread_for(&[ENOUGH, 0], avatar), Some(1));
        assert_eq!(thread_for(&[ENOUGH * 2, ENOUGH], avatar), Some(1));
        assert_eq!(thread_for(&[0, 0], ENOUGH * 3), Some(0), "a large one");
    }

    #[test]
    fn what_is_asked_for_later_runs_by_itself() {
        let (ran, runs) = std::sync::mpsc::channel();
        let asked = Instant::now();
        assert!(later(Duration::from_millis(30), move || {
            let _ = ran.send(Instant::now());
        }));
        let at = runs
            .recv_timeout(Duration::from_secs(10))
            .expect("nothing else wakes it");
        assert!(at - asked >= Duration::from_millis(30));
    }

    /// Played from its tape, a small picture holds fewer frames ready than
    /// while it's decoded.
    #[test]
    fn a_taped_picture_holds_fewer_frames_ready() {
        let picture = picture(60, 45);
        let decoding =
            Decoding::start(&picture, (picture.width, picture.height), false, true, 1, 0)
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
        // They show for 120 ms each: twice the least.
        assert_eq!(held(), (true, 4));
    }

    /// A fast one keeps more frames ready, within what a decoded one of its
    /// size does.
    #[test]
    fn a_fast_taped_picture_keeps_more_ready() {
        let picture = picture(60, 45);
        let most = |pace: u32, ahead: usize| {
            Stream {
                spare: spare(&[pace]),
                ahead,
                taped: true,
                ..Stream::new(job(&picture, 1, 0), true)
            }
            .most()
        };
        assert_eq!(most(40, 8), 4);
        assert_eq!(most(16, 10), 10);
        assert_eq!(most(10, 16), 16);
        assert_eq!(most(16, 6), 6, "a large one");
    }

    /// One asked for a single pass decodes no frame of the next until it's
    /// asked again.
    #[test]
    fn a_single_pass_rests_at_its_end() {
        let picture = picture(60, 45);
        let decoding = Decoding::start(&picture, (30, 22), false, false, 1, 0).expect("a thread");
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
