//! How long the window's work takes, written to the log every
//! [`EVERY`] it works: redraws a second, and building the view, laying it
//! out, stepping its animations and drawing it, on average and at worst,
//! with the moving pictures' frames that weren't decoded in time, and what
//! had the window drawn whole ([`Cause`]). For finding what makes a frame
//! late or heavy; it changes nothing on screen.
//!
//! What made a frame late is worked out here for the log and, with
//! Performance's Note slow frames on, for `backcord_core::slow_frames`, which
//! keeps a week of it.

use std::{
    cell::{Cell, RefCell},
    sync::atomic::{AtomicU32, Ordering},
    time::{Duration, Instant},
};

use backcord_core::slow_frames::{self, Cause as Slow};
use iced::{
    Element,
    advanced::Shell,
    window::{self, RedrawRequest},
};

use crate::widgets::{At, Hooks, Inner, Renderer, Stateless, Wrap, parts::cost};

/// What the window drawn whole is called among what each thing that moves
/// costs (`widgets::parts::cost`).
pub const WHOLE_WINDOW: &str = "The whole window";

/// How often a summary is written while the window works.
const EVERY: Duration = Duration::from_secs(2);

/// A redraw asked for within this is of something that moves.
const SOON: Duration = Duration::from_millis(100);

/// A wait longer than this is of a window that wasn't shown.
const HIDDEN: Duration = Duration::from_secs(5);

/// The time between a 60 Hz screen's frames, where too few were seen to say.
const FRAME: Duration = Duration::from_micros(16_667);

/// Frames of a moving picture asked for before its thread had them.
pub static NOT_READY: AtomicU32 = AtomicU32::new(0);

/// One kind of work's count, total and worst.
#[derive(Default, Clone, Copy)]
struct Phase {
    count: u32,
    total: Duration,
    worst: Duration,
}

impl Phase {
    fn add(&mut self, took: Duration) {
        self.count += 1;
        self.total += took;
        self.worst = self.worst.max(took);
    }

    fn said(&self) -> String {
        if self.count == 0 {
            return "-".into();
        }
        format!(
            "{}x avg {:.1}ms max {:.1}ms",
            self.count,
            self.total.as_secs_f64() * 1000.0 / f64::from(self.count),
            self.worst.as_secs_f64() * 1000.0
        )
    }
}

/// Why the main window was drawn whole, rather than for its pictures and
/// parts alone ([`crate::swaps`]). Of several at once, the first here that
/// holds counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cause {
    /// Its pictures alone asked, and all of it is drawn now and then while
    /// something moves.
    Again,
    /// Its pictures alone asked, and one couldn't be drawn by itself.
    Pictures,
    /// A message: the view was built again.
    View,
    /// A widget that moves asked, for the next frame or one soon after.
    Moving,
    /// A widget asked for this time, a while ago: a meter.
    Timer,
    /// A widget asked as it heard of an event: the pointer over a button.
    Input,
    /// No widget asked, but an event came, after which nothing is drawn
    /// alone: the pointer moved, and then a picture's frame was due.
    AfterInput,
    /// Anything else: who speaks changed, the system asked, a menu over
    /// the window heard an event.
    Other,
}

/// How many times each [`Cause`] drew the window, in the order of
/// [`CAUSES`].
type Whole = [u32; CAUSES.len()];

/// Every cause, with what it's called in the log.
const CAUSES: [(Cause, &str); 8] = [
    (Cause::Again, "the frame each second"),
    (Cause::Pictures, "a picture"),
    (Cause::View, "the view built"),
    (Cause::Moving, "something moving"),
    (Cause::Timer, "a widget's timer"),
    (Cause::Input, "the pointer or a key"),
    (Cause::AfterInput, "what came after one"),
    (Cause::Other, "anything else"),
];

/// The causes that counted, the most frequent first, each called what
/// `called` makes of its name.
fn said_whole(whole: &Whole, called: fn(&'static str) -> &'static str) -> String {
    let mut counted: Vec<(u32, &'static str)> = whole
        .iter()
        .zip(CAUSES)
        .filter(|(count, _)| **count > 0)
        .map(|(count, (_, name))| (*count, name))
        .collect();
    if counted.is_empty() {
        return "-".into();
    }
    counted.sort_by_key(|(count, _)| std::cmp::Reverse(*count));
    let said: Vec<String> = counted
        .into_iter()
        .map(|(count, name)| format!("{} {count}", called(name)))
        .collect();
    said.join(", ")
}

/// What happened to the main window since it was last drawn whole, to tell
/// why it is again.
struct Since {
    /// That frame.
    drawn: Option<Instant>,
    /// When its widgets asked for the next, and whether for something that
    /// moves.
    next: Option<(Instant, bool)>,
    /// The view was built.
    built: bool,
    /// An event came, and whether a widget asked for a frame at it.
    heard: Option<bool>,
    /// The window whose pictures alone were to be drawn, and weren't:
    /// because all of it is now and then, or not.
    fell: Option<(window::Id, bool)>,
}

impl Since {
    const fn new() -> Self {
        Self {
            drawn: None,
            next: None,
            built: false,
            heard: None,
            fell: None,
        }
    }

    /// Why `window` is drawn whole at `now`; none when it was told of the
    /// same frame, as iced does again after a message or another layout.
    fn cause(&mut self, now: Instant, window: Option<window::Id>) -> Option<Cause> {
        let built = std::mem::take(&mut self.built);
        if self.drawn.replace(now) == Some(now) {
            return None;
        }
        let (next, heard, fell) = (self.next.take(), self.heard.take(), self.fell.take());
        let fell = fell.filter(|(id, _)| Some(*id) == window);
        Some(match (fell, next, heard) {
            (Some((_, true)), ..) => Cause::Again,
            (Some((_, false)), ..) => Cause::Pictures,
            _ if built => Cause::View,
            (_, Some((due, true)), _) if due <= now => Cause::Moving,
            (_, Some((due, false)), _) if due <= now => Cause::Timer,
            (_, _, Some(true)) => Cause::Input,
            (_, _, Some(false)) => Cause::AfterInput,
            (_, _, None) => Cause::Other,
        })
    }

    /// The widgets `asked` for a frame, at the one of `now`.
    fn asks(&mut self, now: Instant, asked: RedrawRequest) {
        self.next = match asked {
            RedrawRequest::NextFrame => Some((now, true)),
            RedrawRequest::At(at) => Some((at, at <= now + SOON)),
            RedrawRequest::Wait => None,
        };
    }

    /// An event came at `now`, and the widgets `asked` for a frame at it.
    fn hears(&mut self, now: Instant, asked: RedrawRequest) {
        let at_once = asked == RedrawRequest::NextFrame;
        self.heard = Some(at_once || self.heard == Some(true));
        // iced waits for the time asked for last.
        if let RedrawRequest::At(_) = asked {
            self.asks(now, asked);
        }
    }
}

/// Whether `event`, at which the widgets `asked` for a frame, may have the
/// next one drawn whole: not a move of the pointer none of them answered
/// (`vendor/iced_winit`).
fn tells(event: &iced::Event, asked: RedrawRequest) -> bool {
    let moved = matches!(
        event,
        iced::Event::Mouse(iced::mouse::Event::CursorMoved { .. })
    );
    !moved || asked != RedrawRequest::Wait
}

struct Stats {
    since: Instant,
    view: Phase,
    layout: Phase,
    update: Phase,
    draw: Phase,
    /// Pictures copied to another size while the view was built.
    fit: Phase,
    /// Frames of new pictures alone ([`crate::swaps`]).
    swaps: Phase,
    /// Frames of all of the window, by why.
    whole: Whole,
}

/// Something done on the way to a frame, in words written in the program: a
/// message by its kind, or a part of the window's work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Task {
    Message(&'static str),
    Part(&'static str),
}

/// What the parts of a late frame are called in what's kept of it: the parts
/// this file times, then the renderer's (`iced_wgpu::timing`).
pub const PARTS: [(&str, &str); 13] = [
    ("the view", "Building the view"),
    ("the picker's view", "Building the view"),
    ("the layout", "Laying out"),
    ("the animations", "Stepping animations"),
    ("drawing", "Drawing"),
    ("boxes", "Preparing boxes"),
    ("shapes", "Preparing shapes"),
    ("shaders", "Preparing effects"),
    ("pictures", "Preparing pictures"),
    ("letters", "Preparing text"),
    ("handing over", "Handing over to the graphics card"),
    ("waiting for the GPU", "Waiting for the graphics card"),
    ("showing", "Showing a frame"),
];

impl Task {
    fn said(self) -> String {
        match self {
            Self::Message(kind) => format!("message {kind}"),
            Self::Part(what) => what.to_owned(),
        }
    }

    fn slow(self) -> Slow {
        match self {
            Self::Message(kind) => Slow::Message(kind),
            Self::Part(what) => PARTS
                .iter()
                .find(|(part, _)| *part == what)
                .map_or(Slow::Part(slow_frames::ELSE), |&(_, name)| Slow::Part(name)),
        }
    }
}

/// The most things done that are remembered between two frames, past which
/// the older half goes: a window nobody sees isn't redrawn for hours.
const MOST_DONE: usize = 512;

/// What was done since the frame on screen was begun: what, how long it took
/// and when it ended.
#[derive(Default)]
struct Work(Vec<(Task, Duration, Instant)>);

impl Work {
    fn add(&mut self, what: Task, took: Duration, ended: Instant) {
        if self.0.len() >= MOST_DONE {
            self.0.drain(..MOST_DONE / 2);
        }
        self.0.push((what, took, ended));
    }

    /// Each thing done with all of its times together, the longest first.
    fn longest(&self) -> Vec<(Task, Duration)> {
        let mut sums: Vec<(Task, Duration)> = Vec::new();
        for (what, took, _) in &self.0 {
            match sums.iter_mut().find(|(task, _)| task == what) {
                Some((_, all)) => *all += *took,
                None => sums.push((*what, *took)),
            }
        }
        sums.sort_by_key(|(_, took)| std::cmp::Reverse(*took));
        sums
    }

    /// The longest time until `now` that nothing was at work, and what it
    /// came after.
    fn gap(&mut self, now: Instant) -> Option<(Task, Duration)> {
        self.0
            .sort_by_key(|(_, took, ended)| ended.checked_sub(*took).unwrap_or(*ended));
        let mut last: Option<(Task, Instant)> = None;
        let mut gap: Option<(Task, Duration)> = None;
        let mut waits = |last: Option<(Task, Instant)>, then: Instant| {
            if let Some((after, ended)) = last {
                let long = then.saturating_duration_since(ended);
                if gap.is_none_or(|(_, longest)| long > longest) {
                    gap = Some((after, long));
                }
            }
        };
        for (what, took, ended) in &self.0 {
            waits(last, ended.checked_sub(*took).unwrap_or(*ended));
            if last.is_none_or(|(_, before)| *ended >= before) {
                last = Some((*what, *ended));
            }
        }
        waits(last, now);
        gap
    }

    /// What held the frame drawn at `now` up most: the longest thing done, or
    /// something else when nothing was at work for longer than that.
    fn cause(&mut self, now: Instant) -> Slow {
        let gap = self.gap(now).map_or(Duration::ZERO, |(_, long)| long);
        match self.longest().first() {
            Some((what, took)) if *took >= gap => what.slow(),
            _ => Slow::Part(slow_frames::ELSE),
        }
    }

    /// The four longest things done and the longest time nothing was, for
    /// the log.
    fn said(&mut self, now: Instant) -> String {
        let ms = |time: Duration| time.as_secs_f64() * 1000.0;
        let mut parts: Vec<String> = self
            .longest()
            .into_iter()
            .take(4)
            .map(|(what, took)| format!("{} {:.1}", what.said(), ms(took)))
            .collect();
        if let Some((after, long)) = self.gap(now) {
            parts.push(format!(
                "nothing for {:.1} after {}",
                ms(long),
                after.said()
            ));
        }
        parts.join(", ")
    }
}

thread_local! {
    /// The last summary, as DevTools' Performance section shows it.
    static LAST: RefCell<Vec<(&'static str, String)>> = const { RefCell::new(Vec::new()) };
    static STATS: RefCell<Stats> = RefCell::new(Stats::fresh());
    static PACE: RefCell<Pace> = const { RefCell::new(Pace::new()) };
    /// Something in the window moved as it was last redrawn.
    static MOVING: Cell<bool> = const { Cell::new(false) };
    /// What happened since the main window was last drawn whole.
    static SINCE: RefCell<Since> = const { RefCell::new(Since::new()) };
    /// What was done since the frame on screen was begun, for what's said of
    /// the next if it's late.
    static DONE: RefCell<Work> = RefCell::default();
    /// What the window's animations step by, and whether the last frame asked
    /// for the next at once.
    static CLOCK: RefCell<crate::even_clock::EvenClock> = RefCell::default();
    static NEXT: Cell<bool> = const { Cell::new(false) };
    /// When DevTools last read the summary.
    static READ: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// Whether something in the window moved as it was last redrawn: a widget
/// asked to be drawn again soon.
pub fn moving() -> bool {
    MOVING.get()
}

/// Whether anyone reads the measurements: the log's debug lines are on, or
/// DevTools' Performance section shows.
fn read() -> bool {
    tracing::enabled!(tracing::Level::DEBUG)
        || READ
            .get()
            .is_some_and(|read| read.elapsed() < Duration::from_secs(3))
}

/// Whether anyone is told what a late frame was held up by: the log, or the
/// week's record of them.
fn told() -> bool {
    slow_frames::on() || tracing::enabled!(tracing::Level::DEBUG)
}

/// `what` took `took`, on the way to the next frame.
fn done(what: Task, took: Duration) {
    if told() {
        DONE.with_borrow_mut(|work| work.add(what, took, Instant::now()));
    }
}

/// A message of this `kind`, the name of its variant and nothing it holds,
/// was handled in `took`.
pub fn handled(kind: &'static str, took: Duration) {
    done(Task::Message(kind), took);
}

/// The picker's view, itself a part of the window's, was built in `took`.
pub fn picker_viewed(took: Duration) {
    done(Task::Part("the picker's view"), took);
}

/// Whether no window is there to see: the system then draws them as seldom as
/// it likes, and no frame is late.
pub fn set_unseen(unseen: bool) {
    PACE.with_borrow_mut(|pace| {
        pace.unseen = unseen;
        if unseen {
            pace.due = None;
        }
    });
}

/// The frame that came at `now`, for one that was due how long it `waited`
/// past that: with one more than half a frame late, says what held it up.
/// What was done for it is forgotten.
fn say_slow(now: Instant, waited: Option<Duration>) {
    let drawn = iced_wgpu::timing::take();
    let waited = waited.filter(|waited| *waited < HIDDEN);
    let late = waited.filter(|waited| *waited > crate::video::screen_period() * 3 / 2);
    DONE.with_borrow_mut(|work| {
        if late.is_some() && told() {
            for (what, took, ended) in drawn {
                work.add(Task::Part(what), took, ended);
            }
        }
        if let Some(late) = late
            && tracing::enabled!(tracing::Level::DEBUG)
        {
            tracing::debug!(
                "late frame: {:.1}ms: {}",
                late.as_secs_f64() * 1000.0,
                work.said(now)
            );
        }
        if waited.is_some() && slow_frames::on() {
            slow_frames::frame(
                late.map(|late| (late, work.cause(now))),
                crate::smooth::screen_rate(),
            );
        }
        // The room it took stays for the next frame's.
        work.0.clear();
    });
}

/// When the frame after `now` is due, if what's drawn moves; and whether
/// that's at once.
fn due(now: Instant, asked: RedrawRequest) -> Option<(Instant, bool)> {
    match asked {
        RedrawRequest::NextFrame => Some((now, true)),
        RedrawRequest::At(at) if at <= now + SOON => Some((at.max(now), false)),
        RedrawRequest::At(_) | RedrawRequest::Wait => None,
    }
}

/// How evenly frames follow each other while something moves.
struct Pace {
    /// The frame on screen, and when the one after it is due.
    drawn: Option<Instant>,
    due: Option<(Instant, bool)>,
    /// No window is there to see ([`set_unseen`]).
    unseen: bool,
    /// How long after it was due each frame came, and whether it was due
    /// at once: those say the screen's own rate.
    waits: Vec<(Duration, bool)>,
}

/// What a [`Pace`] comes to.
#[derive(Debug, PartialEq)]
struct Paced {
    late: usize,
    frames: usize,
    worst: Duration,
    /// The time between two frames as most come.
    frame: Duration,
}

impl Pace {
    const fn new() -> Self {
        Self {
            drawn: None,
            due: None,
            unseen: false,
            waits: Vec::new(),
        }
    }

    /// The window is redrawn at `now`, and its widgets `asked` for the
    /// next.
    fn came(&mut self, now: Instant, asked: RedrawRequest) {
        // iced asks again within a frame whose layout changed.
        if self.drawn != Some(now)
            && let Some((due, at_once)) = self.due
        {
            let waited = now.saturating_duration_since(due);
            if waited < HIDDEN {
                self.waits.push((waited, at_once));
            }
            say_slow(now, Some(waited));
        } else if self.drawn != Some(now) {
            say_slow(now, None);
        }
        self.drawn = Some(now);
        self.due = due(now, asked).filter(|_| !self.unseen);
    }

    /// The frames since this was last asked: one is late when it came more
    /// than half a frame after the screen could have shown it.
    fn take(&mut self) -> Paced {
        let waits = std::mem::take(&mut self.waits);
        let mut steady: Vec<Duration> = waits
            .iter()
            .filter(|(_, at_once)| *at_once)
            .map(|(waited, _)| *waited)
            .collect();
        steady.sort_unstable();
        // A quarter up: late frames don't move it, nor does an odd early one.
        let frame = match steady.get(steady.len() / 4) {
            Some(frame) if steady.len() >= 8 => *frame,
            _ => FRAME,
        };
        Paced {
            late: waits
                .iter()
                .filter(|(waited, _)| *waited > frame * 3 / 2)
                .count(),
            frames: waits.len(),
            worst: waits
                .iter()
                .map(|(waited, _)| *waited)
                .max()
                .unwrap_or_default(),
            frame,
        }
    }
}

impl Paced {
    fn said(&self) -> String {
        if self.frames == 0 {
            return "-".into();
        }
        let ms = |time: Duration| time.as_secs_f64() * 1000.0;
        format!(
            "{} / {}, max {:.1}ms, {:.1}ms each",
            self.late,
            self.frames,
            ms(self.worst),
            ms(self.frame)
        )
    }
}

impl Stats {
    /// Nothing measured yet, from now.
    fn fresh() -> Self {
        Stats {
            since: Instant::now(),
            view: Phase::default(),
            layout: Phase::default(),
            update: Phase::default(),
            draw: Phase::default(),
            fit: Phase::default(),
            swaps: Phase::default(),
            whole: Whole::default(),
        }
    }
}

/// What the graphics card draws in a frame, on average.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Drawn {
    layers: f64,
    hidden: f64,
    boxes: f64,
    pictures: f64,
    texts: f64,
    /// How many times over all of them fill the window.
    filled: f64,
    uploaded: f64,
}

/// `english` with `words` in it, as the log has it.
fn plain(english: &'static str, words: &[String]) -> String {
    let mut said = english.to_owned();
    for (at, word) in words.iter().enumerate() {
        said = said.replace(&format!("{{{at}}}"), word);
    }
    said
}

impl Drawn {
    fn of(tally: &iced_wgpu::tally::Tally) -> Self {
        let frames = f64::from(tally.frames.max(1));
        let each = |count: u32| f64::from(count) / frames;
        Self {
            layers: each(tally.layers),
            hidden: each(tally.hidden),
            boxes: each(tally.quads + tally.shaders),
            pictures: each(tally.pictures),
            texts: each(tally.texts),
            filled: tally.filled / tally.window.max(1.0),
            uploaded: tally.uploaded as f64 / frames,
        }
    }

    fn said(&self, with: fn(&'static str, &[String]) -> String) -> String {
        with(
            "{0} layers and {1} hidden, {2} boxes, {3} pictures, {4} texts; {5} times the window; {6} KB sent",
            &[
                format!("{:.0}", self.layers),
                format!("{:.0}", self.hidden),
                format!("{:.0}", self.boxes),
                format!("{:.0}", self.pictures),
                format!("{:.0}", self.texts),
                format!("{:.1}", self.filled),
                format!("{:.1}", self.uploaded / 1024.0),
            ],
        )
    }
}

fn note(phase: impl FnOnce(&mut Stats) -> &mut Phase, took: Duration) {
    STATS.with(|stats| {
        let mut stats = stats.borrow_mut();
        phase(&mut stats).add(took);
        let elapsed = stats.since.elapsed();
        if elapsed < EVERY {
            return;
        }
        let seconds = elapsed.as_secs_f64();
        let late = NOT_READY.swap(0, Ordering::Relaxed);
        // The GPU renderer's alone: none when the CPU draws.
        let (prepared, kept) = iced_wgpu::text_layers();
        let paced = PACE.with_borrow_mut(Pace::take).said();
        let drawn = iced_wgpu::tally::take().map(|tally| Drawn::of(&tally));
        iced_wgpu::tally::want(read());
        LAST.with(|last| {
            *last.borrow_mut() = vec![
                (
                    "Redraws a second:",
                    format!("{:.0}", f64::from(stats.draw.count) / seconds),
                ),
                ("Building the view:", stats.view.said()),
                ("Layout:", stats.layout.said()),
                ("Updates:", stats.update.said()),
                ("Drawing:", stats.draw.said()),
                ("Pictures fitted:", stats.fit.said()),
                (
                    "Frames of pictures alone, a second:",
                    format!("{:.0}", f64::from(stats.swaps.count) / seconds),
                ),
                (
                    "Drawn whole for:",
                    said_whole(&stats.whole, backcord_iced_kit::i18n::tr),
                ),
                ("Frames late:", late.to_string()),
                ("Late while moving:", paced.clone()),
            ];
            if prepared + kept > 0 {
                last.borrow_mut().push((
                    "Text layers prepared:",
                    format!("{prepared} / {}", prepared + kept),
                ));
            }
            if let Some(drawn) = &drawn {
                last.borrow_mut()
                    .push(("Drawn each frame:", drawn.said(backcord_iced_kit::i18n::tf)));
            }
        });
        tracing::debug!(
            "perf: {:.0} redraws/s | view {} | layout {} | update {} | draw {} | fits in view {} | pictures alone {} | whole for {} | frames late {} | late while moving {paced} | text layers {prepared} prepared, {kept} kept | drawn each frame {}",
            f64::from(stats.draw.count) / seconds,
            stats.view.said(),
            stats.layout.said(),
            stats.update.said(),
            stats.draw.said(),
            stats.fit.said(),
            stats.swaps.said(),
            said_whole(&stats.whole, |name| name),
            late,
            drawn.map_or_else(|| "-".to_owned(), |drawn| drawn.said(plain)),
        );
        *stats = Stats::fresh();
    });
}

/// The last two seconds' measurements the window took while it worked, for
/// DevTools' Performance section: empty until it has worked that long.
pub fn last() -> Vec<(&'static str, String)> {
    READ.set(Some(Instant::now()));
    let mut last = LAST.with(|last| last.borrow().clone());
    if let Some(held) = iced_wgpu::gpu_memory() {
        last.push(("GPU memory:", held));
    }
    last
}

/// A picture was copied to another size while the view was built, taking
/// `took`.
pub fn fitted_in_view(took: Duration) {
    note(|stats| &mut stats.fit, took);
}

/// New pictures were put in the window alone, found in `took`.
pub fn swapped(took: Duration) {
    note(|stats| &mut stats.swaps, took);
}

/// The pictures of `window` alone were to be drawn, and all of it is:
/// `again` if only because it is now and then while something moves.
pub fn fell_back(window: window::Id, again: bool) {
    SINCE.with_borrow_mut(|since| since.fell = Some((window, again)));
}

/// How many pictures this thread copied while building views since the
/// last summary.
#[cfg(test)]
pub fn fits_in_view() -> u32 {
    STATS.with(|stats| stats.borrow().fit.count)
}

/// Building the view took `took`.
pub fn viewed(took: Duration) {
    done(Task::Part("the view"), took);
    cost::add(WHOLE_WINDOW, 0, took);
    SINCE.with_borrow_mut(|since| since.built = true);
    note(|stats| &mut stats.view, took);
}

/// The window's whole view, its layout, redraws' updates and drawing
/// timed, and what moves in it stepped evenly ([`crate::even_clock`]).
pub fn timed<'a, M: 'a>(root: impl Into<Element<'a, M>>) -> Element<'a, M> {
    Wrap::new(root, Timed).into()
}

struct Timed;

impl<M> Hooks<M> for Timed {
    type State = Stateless;

    fn layout(
        &mut self,
        limits: &iced::advanced::layout::Limits,
        child: &mut dyn FnMut(&iced::advanced::layout::Limits) -> iced::advanced::layout::Node,
    ) -> iced::advanced::layout::Node {
        let start = Instant::now();
        let node = child(limits);
        done(Task::Part("the layout"), start.elapsed());
        cost::add(WHOLE_WINDOW, 0, start.elapsed());
        note(|stats| &mut stats.layout, start.elapsed());
        node
    }

    fn update(
        &mut self,
        _state: &mut Stateless,
        event: &iced::Event,
        _at: At,
        shell: &mut Shell<'_, M>,
        child: &mut Inner<'_, '_, M>,
    ) {
        if let iced::Event::Window(iced::window::Event::RedrawRequested(now)) = event {
            let window = iced_runtime::pictures::window().map(|(id, _)| id);
            if let Some(cause) = SINCE.with_borrow_mut(|since| since.cause(*now, window)) {
                STATS.with_borrow_mut(|stats| stats.whole[cause as usize] += 1);
            }
            let start = Instant::now();
            let even = CLOCK.with_borrow_mut(|clock| clock.step(*now, NEXT.get()));
            child.redraw(even, shell);
            SINCE.with_borrow_mut(|since| since.asks(*now, shell.redraw_request()));
            // With what its pictures asked for by themselves.
            let asked = match iced_runtime::pictures::due() {
                Some(due) if iced_runtime::pictures::window().is_some() => {
                    shell.redraw_request().min(RedrawRequest::At(due))
                }
                _ => shell.redraw_request(),
            };
            NEXT.set(asked == RedrawRequest::NextFrame);
            MOVING.set(due(*now, asked).is_some());
            if slow_frames::on() || read() {
                PACE.with_borrow_mut(|pace| {
                    pace.came(*now, asked);
                    // Only those who read empty them.
                    if !read() {
                        pace.waits.clear();
                    }
                });
            } else {
                PACE.with_borrow_mut(|pace| *pace = Pace::new());
            }
            done(Task::Part("the animations"), start.elapsed());
            cost::add(WHOLE_WINDOW, 0, start.elapsed());
            note(|stats| &mut stats.update, start.elapsed());
        } else {
            child.update(shell);
            let asked = shell.redraw_request();
            if tells(event, asked) {
                SINCE.with_borrow_mut(|since| since.hears(Instant::now(), asked));
            }
        }
    }

    fn draw(
        &self,
        _state: &Stateless,
        renderer: &mut Renderer,
        _at: At,
        child: &mut dyn FnMut(&mut Renderer),
    ) {
        let start = Instant::now();
        child(renderer);
        done(Task::Part("drawing"), start.elapsed());
        cost::add(WHOLE_WINDOW, 1, start.elapsed());
        note(|stats| &mut stats.draw, start.elapsed());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    /// Two frames' tally is said for one of them.
    #[test]
    fn what_the_card_draws_is_said_for_a_frame() {
        let tally = iced_wgpu::tally::Tally {
            frames: 2,
            layers: 10,
            hidden: 2,
            quads: 400,
            pictures: 60,
            texts: 80,
            shaders: 2,
            filled: 500.0,
            window: 200.0,
            uploaded: 6144,
        };
        assert_eq!(
            Drawn::of(&tally).said(plain),
            "5 layers and 1 hidden, 201 boxes, 30 pictures, 40 texts; \
             2.5 times the window; 3.0 KB sent"
        );
    }

    /// Frames drawn at `at`, in ms, each asking for the next at once.
    fn moving_at(at: &[u32]) -> Paced {
        let start = Instant::now();
        let mut pace = Pace::new();
        for at in at {
            pace.came(start + MS * *at, RedrawRequest::NextFrame);
        }
        pace.take()
    }

    #[test]
    fn a_frame_missed_while_something_moves_is_late() {
        let mut at: Vec<u32> = (0..=20).map(|frame| frame * 10).collect();
        let even = moving_at(&at);
        assert_eq!((even.late, even.frames, even.frame), (0, 20, MS * 10));
        // One frame's place left empty.
        at.remove(10);
        let missed = moving_at(&at);
        assert_eq!((missed.late, missed.frames), (1, 19));
        assert_eq!((missed.worst, missed.frame), (MS * 20, MS * 10));
    }

    /// A window drawn whole at `start`, whose widgets `asked` for the next.
    fn drawn(start: Instant, asked: RedrawRequest) -> Since {
        let mut since = Since::new();
        since.cause(start, None);
        since.asks(start, asked);
        since
    }

    #[test]
    fn a_move_nothing_answered_has_no_frame_drawn_whole() {
        let moved = iced::Event::Mouse(iced::mouse::Event::CursorMoved {
            position: iced::Point::ORIGIN,
        });
        let left = iced::Event::Mouse(iced::mouse::Event::CursorLeft);
        assert!(!tells(&moved, RedrawRequest::Wait));
        assert!(tells(&moved, RedrawRequest::NextFrame));
        assert!(tells(&left, RedrawRequest::Wait));
    }

    #[test]
    fn a_whole_frame_is_told_by_what_asked_for_it() {
        let start = Instant::now();
        let next = start + MS * 500;
        let blinks = RedrawRequest::At(next);
        assert_eq!(
            drawn(start, RedrawRequest::NextFrame).cause(next, None),
            Some(Cause::Moving)
        );
        assert_eq!(drawn(start, blinks).cause(next, None), Some(Cause::Timer));
        assert_eq!(
            drawn(start, blinks).cause(start + MS * 90, None),
            Some(Cause::Other),
            "before the caret's time"
        );

        let mut since = drawn(start, RedrawRequest::Wait);
        since.hears(start + MS, RedrawRequest::NextFrame);
        since.hears(start + MS * 2, RedrawRequest::Wait);
        assert_eq!(since.cause(next, None), Some(Cause::Input));
        since.hears(next + MS, RedrawRequest::Wait);
        assert_eq!(since.cause(next + MS * 2, None), Some(Cause::AfterInput));
        assert_eq!(since.cause(next + MS * 3, None), Some(Cause::Other));

        let mut since = drawn(start, RedrawRequest::NextFrame);
        since.built = true;
        assert_eq!(since.cause(next, None), Some(Cause::View));
        // Told of the same frame again once a message built the view.
        since.built = true;
        assert_eq!(since.cause(next, None), None);
        assert_eq!(since.cause(next + MS, None), Some(Cause::Other));
    }

    #[test]
    fn pictures_that_could_not_be_drawn_alone_count_for_their_own_window() {
        let start = Instant::now();
        let (main, other) = (window::Id::unique(), window::Id::unique());
        for (again, cause) in [(true, Cause::Again), (false, Cause::Pictures)] {
            let mut since = drawn(start, RedrawRequest::Wait);
            since.fell = Some((main, again));
            assert_eq!(since.cause(start + MS, Some(main)), Some(cause));
        }
        let mut since = drawn(start, RedrawRequest::Wait);
        since.fell = Some((other, true));
        assert_eq!(since.cause(start + MS, Some(main)), Some(Cause::Other));
    }

    #[test]
    fn the_causes_are_said_the_most_frequent_first() {
        let mut whole = Whole::default();
        assert_eq!(said_whole(&whole, |name| name), "-");
        for (at, (cause, _)) in CAUSES.into_iter().enumerate() {
            assert_eq!(cause as usize, at, "its place in the list");
        }
        whole[Cause::Timer as usize] = 4;
        whole[Cause::Moving as usize] = 120;
        assert_eq!(
            said_whole(&whole, |name| name),
            "something moving 120, a widget's timer 4"
        );
    }

    #[test]
    fn the_longest_time_nothing_was_done_is_told() {
        let start = Instant::now();
        let mut work = Work::default();
        assert_eq!(work.gap(start), None);
        // The renderer's parts are told last, whenever they were.
        work.add(Task::Part("the view"), MS * 2, start + MS * 4);
        work.add(Task::Part("showing"), MS, start + MS * 20);
        work.add(Task::Part("the layout"), MS, start + MS * 6);
        let now = start + MS * 22;
        assert_eq!(work.gap(now), Some((Task::Part("the layout"), MS * 13)));
        assert_eq!(work.cause(now), Slow::Part(slow_frames::ELSE));
        assert!(work.said(now).starts_with("the view 2.0, "));
        assert!(
            work.said(now)
                .ends_with("nothing for 13.0 after the layout")
        );
    }

    /// The longest thing gives a late frame its cause, a kind of message with
    /// all of its times.
    #[test]
    fn a_late_frame_goes_under_what_took_longest() {
        let start = Instant::now();
        let at = |ms: u32| start + MS * ms;
        let mut work = Work::default();
        work.add(Task::Message("Timeline"), MS * 15, at(15));
        work.add(Task::Part("the view"), MS * 20, at(35));
        assert_eq!(work.cause(at(35)), Slow::Part("Building the view"));
        work.add(Task::Message("Timeline"), MS * 15, at(50));
        assert_eq!(work.cause(at(50)), Slow::Message("Timeline"));
        work.add(Task::Part("waiting for the GPU"), MS * 40, at(90));
        assert_eq!(
            work.cause(at(90)),
            Slow::Part("Waiting for the graphics card")
        );
        for _ in 0..MOST_DONE * 3 {
            work.add(Task::Message("Events"), MS, at(90));
        }
        assert!(work.0.len() <= MOST_DONE);
    }

    /// What the renderer times is known here by name, or its frames would go
    /// under something else.
    #[test]
    fn every_part_of_drawing_has_a_name() {
        let renderer = concat!(env!("CARGO_MANIFEST_DIR"), "/../../vendor/iced_wgpu/src/");
        let mut found = 0;
        for file in ["lib.rs", "window/compositor.rs"] {
            let text = std::fs::read_to_string(format!("{renderer}{file}")).expect("the source");
            for after in text.split("timing::add(\"").skip(1) {
                let what = after.split('"').next().unwrap_or_default();
                assert!(PARTS.iter().any(|(part, _)| *part == what), "{what}");
                found += 1;
            }
        }
        assert!(found > 0);
    }

    /// With nobody told, nothing is kept of what a frame was made of.
    #[test]
    fn nothing_is_noted_while_nobody_is_told() {
        assert!(!told());
        handled("Timeline", MS);
        DONE.with_borrow(|work| {
            assert_eq!(work.0.capacity(), 0);
        });
    }

    #[test]
    fn a_frame_after_the_window_was_out_of_sight_is_not_late() {
        let start = Instant::now();
        let came = |ms: u32| {
            PACE.with_borrow_mut(|pace| pace.came(start + MS * ms, RedrawRequest::NextFrame));
        };
        came(0);
        set_unseen(true);
        // As the system has it: about once a second.
        came(900);
        came(1_900);
        set_unseen(false);
        came(2_900);
        assert_eq!(PACE.with_borrow_mut(Pace::take).frames, 0);
        came(2_910);
        assert_eq!(PACE.with_borrow_mut(Pace::take).frames, 1, "seen again");
    }

    /// What a frame costs with the slow ones noted, a tenth of them late, and
    /// without: `cargo test -p backcord-iced --profile fast --lib
    /// noting_cost -- --ignored --nocapture`.
    #[test]
    #[ignore = "measures what noting slow frames costs; run it alone by name"]
    fn noting_cost() {
        const FRAMES: u32 = 100_000;
        let folder = tempfile::tempdir().expect("a folder");
        slow_frames::start(folder.path(), "test".into(), String::new);
        let run = || {
            let mut pace = Pace::new();
            let mut now = Instant::now();
            let began = Instant::now();
            for frame in 0..FRAMES {
                for part in ["the animations", "the view", "the layout", "drawing"] {
                    done(Task::Part(part), MS);
                }
                for kind in ["Timeline", "Events", "Shell", "Settings"] {
                    handled(kind, MS);
                }
                now += if frame % 10 == 0 { MS * 60 } else { MS * 10 };
                if told() {
                    pace.came(now, RedrawRequest::NextFrame);
                    pace.waits.clear();
                }
            }
            began.elapsed() / FRAMES
        };
        let off = run();
        slow_frames::set_on(true);
        let on = run();
        slow_frames::set_on(false);
        println!("a frame: {off:?} off, {on:?} on");
        assert!(on < Duration::from_micros(5), "{on:?}");
    }

    #[test]
    fn a_still_window_is_never_late() {
        let start = Instant::now();
        let mut pace = Pace::new();
        pace.came(start, RedrawRequest::Wait);
        pace.came(start + MS * 900, RedrawRequest::At(start + MS * 1900));
        pace.came(start + MS * 1950, RedrawRequest::Wait);
        assert_eq!(pace.take().frames, 0);
    }

    #[test]
    fn a_timed_frame_is_late_from_when_it_was_due() {
        let start = Instant::now();
        let mut pace = Pace::new();
        pace.came(start, RedrawRequest::At(start + MS * 40));
        // The same frame asked again counts once.
        pace.came(start, RedrawRequest::At(start + MS * 40));
        pace.came(start + MS * 45, RedrawRequest::At(start + MS * 80));
        pace.came(start + MS * 120, RedrawRequest::Wait);
        let paced = pace.take();
        assert_eq!((paced.late, paced.frames, paced.worst), (1, 2, MS * 40));
    }
}
