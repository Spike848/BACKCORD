//! AI Smoothness (Fluidità IA), from a camera's or stream's menu: between
//! each two of its frames, pictures made by a neural network ([`rife`],
//! on the GPU by [`gpu`]), so a camera filmed at 20 or 30 frames a second
//! moves at 60 pictures a second. Off unless ticked, beside Upscale and AI
//! Upscale, and with either: the pictures are made at the frames' size
//! and upscaled as they're drawn.
//!
//! Each frame shows at its time on its source's steady clock (its stamps,
//! evened out) plus a delay ([`Pacer`]): the latest any frame came lately
//! after the one before it, so the next frame is there before the pictures
//! towards it start. While it's smoothed, the source is drawn at every frame
//! of the screen, each draw taken for the screen's frame it's nearest
//! ([`Cadence`]), and shows the picture of the last sixtieth of a second
//! by that frame's time: pictures move
//! at a steady 60 a second ([`MOST_RATE`], frames and pictures together,
//! on any screen of 60 Hz or more), by even steps, however unevenly frames
//! came. Only where the GPU can't make that many for each smoothed source,
//! 30 or 20 a second ([`picture_rate`]). Video shows that delay later; sound
//! doesn't wait. A frame that comes late (the source paused, or frames went
//! missing past three times the usual gap) or at another size, or a camera's
//! decoder starting over at a keyframe, shows at once, with nothing made
//! before it; a picture the network can't make well (a cut) is the nearer
//! real frame ([`gpu::MOST_ERROR`]). The log says every ten seconds how a
//! smoothed source showed: pictures and frames a second, the draws' gaps
//! and how much they varied, the delay.

pub mod gpu;
pub mod rife;

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        OnceLock,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

use backcord_core::picture::Stamp;
use iced::advanced::image::Id;

/// The longest gap between two frames that pictures are made across.
pub const LONGEST_GAP: Duration = Duration::from_millis(200);

/// A gap this many times the usual, in tenths, is the source pausing or
/// frames lost past what the network follows well: the frame after it
/// shows at once. One frame lost (twice the usual) is still smoothed over.
const LATE: u32 = 30;

/// The most frames a source's pacer holds: the two a picture shows
/// between, and those come before their time.
pub const HELD: usize = 4;

/// How long a frame's lateness counts towards the delay.
const REMEMBERED: Duration = Duration::from_secs(2);

/// Added to the latest a frame came lately, so a frame a little later
/// still comes in time.
const MARGIN: Duration = Duration::from_millis(3);

/// How much the delay comes down for each frame once frames come earlier
/// than it allows for: slowly, so pictures don't speed up visibly.
const EASE: Duration = Duration::from_micros(200);

/// A picture this close to a frame, as a share of the gap, is that frame.
const SNAP: f32 = 0.02;

/// How much of a frame's time off its source's steady clock is taken in,
/// and into the clock's pace: a stream stamped as it came, or a camera
/// whose packets came unevenly, moves at an even pace all the same.
const CLOCK_PULL: f64 = 1.0 / 16.0;
const PACE_PULL: f64 = 1.0 / 64.0;

/// How much of each second the GPU may spend making pictures; past it,
/// fewer are made (30 a second, or 20...).
const SHARE: f64 = 0.75;

/// What a source shows now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Show {
    /// A frame as it came.
    Real(Id),
    /// The picture at `time` (0 to 1) between two frames.
    Between { first: Id, second: Id, time: f32 },
}

#[derive(Clone, Copy, Debug)]
struct Seen {
    id: Id,
    size: (u32, u32),
    /// When it was filmed, as its stamp says.
    filmed: Instant,
    /// When it was filmed by its source's steady clock: what it shows by.
    clock: Instant,
}

/// Why a frame shows at once, with nothing made before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skip {
    /// The source's first frame, or its first at a new size.
    First,
    /// Its decoder started over (a keyframe after a loss).
    Restart,
    /// It came long after the one before, or out of order: frames went
    /// missing, or the source paused.
    Late,
    /// The frames come as fast as the screen shows them.
    Fast,
}

/// When a source's frames, and the pictures between them, show: each
/// frame at its time on its source's steady clock plus a delay, the
/// latest any frame came lately past the one before it, so the next
/// frame is always there when the pictures towards it start. What shows
/// at a time is the picture at that time between the frames around it.
#[derive(Debug, Default)]
pub struct Pacer {
    frames: VecDeque<Seen>,
    /// The last gaps between frames as they were filmed.
    gaps: VecDeque<Duration>,
    /// How much later than its clock says each frame shows.
    offset: Duration,
    /// Shown as it came: the source's first frame, after a restart, a
    /// late frame, or frames as fast as the screen.
    at_once: bool,
    /// When each frame lately came, and how long after the one before it
    /// by the clock.
    lateness: VecDeque<(Instant, Duration)>,
    /// The steady clock's gap between frames, in seconds; 0 until known.
    pace: f64,
}

/// `at` moved by `secs`, either way.
fn shift(at: Instant, secs: f64) -> Instant {
    let by = Duration::from_secs_f64(secs.abs());
    if secs >= 0.0 {
        at + by
    } else {
        at.checked_sub(by).unwrap_or(at)
    }
}

/// How far `a` is after `b`, in seconds, either way.
fn after(a: Instant, b: Instant) -> f64 {
    match a.checked_duration_since(b) {
        Some(later) => later.as_secs_f64(),
        None => -b.duration_since(a).as_secs_f64(),
    }
}

impl Pacer {
    /// The usual gap between frames lately: the middle of the last ones.
    fn usual(&self) -> Option<Duration> {
        if self.gaps.len() < 3 {
            return None;
        }
        let mut gaps: Vec<Duration> = self.gaps.iter().copied().collect();
        gaps.sort();
        Some(gaps[gaps.len() / 2])
    }

    /// A new frame `id` of `size` came at `now`, filmed when `stamp`
    /// says (as it came without one), for a screen of `rate` frames a
    /// second. Why it shows at once, if it does.
    pub fn came(
        &mut self,
        id: Id,
        size: (u32, u32),
        stamp: Option<Stamp>,
        now: Instant,
        rate: u32,
    ) -> Option<Skip> {
        let filmed = stamp.map_or(now, |stamp| stamp.filmed);
        let last = self.frames.back().copied();
        let gap = last
            .and_then(|last| filmed.checked_duration_since(last.filmed))
            .unwrap_or_default();
        let usual = self.usual();
        if last.is_some() && !gap.is_zero() && gap <= LONGEST_GAP {
            if self.gaps.len() == 8 {
                self.gaps.pop_front();
            }
            self.gaps.push_back(gap);
        }
        let skip = match last {
            None => Some(Skip::First),
            Some(last) if last.size != size => {
                self.gaps.clear();
                Some(Skip::First)
            }
            _ if stamp.is_some_and(|stamp| stamp.restart) => Some(Skip::Restart),
            _ if gap.is_zero()
                || gap > LONGEST_GAP
                || usual.is_some_and(|usual| gap * 10 > usual * LATE) =>
            {
                Some(Skip::Late)
            }
            // As fast as the pictures shown, or nearly: nothing to make
            // between them.
            _ if usual.unwrap_or(gap).as_secs_f64() * f64::from(rate.max(1)) < 1.1 => {
                Some(Skip::Fast)
            }
            _ => None,
        };
        let (Some(last), None) = (last, skip) else {
            self.start_over(id, size, filmed, now);
            return skip;
        };
        // On the source's steady clock: a usual gap after the frame before,
        // pulled a little towards its stamp; half a gap off it or more (a
        // frame lost, the source's rate changed), by its stamp.
        let step = if self.pace > 0.0 {
            self.pace
        } else {
            usual.unwrap_or(gap).as_secs_f64()
        };
        let predicted = shift(last.clock, step);
        let off = after(filmed, predicted);
        let clock = if off.abs() > step / 2.0 {
            self.pace = usual.unwrap_or(gap).as_secs_f64();
            filmed
        } else {
            self.pace = step + off * PACE_PULL;
            shift(predicted, off * CLOCK_PULL)
        };
        let clock = clock.max(last.clock + Duration::from_millis(1));
        // It must be here by when the frame before it starts towards it.
        self.lateness
            .push_back((now, now.saturating_duration_since(last.clock)));
        while self
            .lateness
            .front()
            .is_some_and(|(came, _)| now.saturating_duration_since(*came) > REMEMBERED)
        {
            self.lateness.pop_front();
        }
        let latest = self
            .lateness
            .iter()
            .map(|(_, late)| *late)
            .max()
            .unwrap_or_default()
            + MARGIN;
        self.offset = if self.at_once || latest > self.offset {
            latest
        } else {
            self.offset - EASE.min(self.offset - latest)
        };
        self.at_once = false;
        self.frames.push_back(Seen {
            id,
            size,
            filmed,
            clock,
        });
        while self.frames.len() > HELD {
            self.frames.pop_front();
        }
        None
    }

    /// Shows the frame `id` at once, and paces from it.
    fn start_over(&mut self, id: Id, size: (u32, u32), filmed: Instant, now: Instant) {
        self.frames.clear();
        self.frames.push_back(Seen {
            id,
            size,
            filmed,
            clock: filmed,
        });
        self.offset = now.saturating_duration_since(filmed);
        self.lateness.clear();
        self.pace = 0.0;
        self.at_once = true;
    }

    /// When a frame shows.
    fn due(&self, seen: &Seen) -> Instant {
        seen.clock + self.offset
    }

    /// What shows at `time`: the picture between the frames around it, a
    /// frame as it came, or the newest while none comes after it.
    pub fn show(&self, time: Instant) -> Option<Show> {
        let newest = self.frames.back()?;
        if self.at_once {
            return Some(Show::Real(newest.id));
        }
        let first = self.frames.front()?;
        if time < self.due(first) {
            return Some(Show::Real(first.id));
        }
        for (a, b) in self.frames.iter().zip(self.frames.iter().skip(1)) {
            let (from, to) = (self.due(a), self.due(b));
            if time >= from && time < to {
                let at = (after(time, from) / after(to, from).max(1e-6)) as f32;
                return Some(if at < SNAP {
                    Show::Real(a.id)
                } else if at > 1.0 - SNAP {
                    Show::Real(b.id)
                } else {
                    Show::Between {
                        first: a.id,
                        second: b.id,
                        time: at,
                    }
                });
            }
        }
        Some(Show::Real(newest.id))
    }

    /// Whether what shows still changes after `time`: the newest frame's
    /// time hasn't come.
    pub fn ahead(&self, time: Instant) -> bool {
        !self.at_once
            && self.frames.len() > 1
            && self
                .frames
                .back()
                .is_some_and(|newest| time < self.due(newest))
    }

    /// How much later than it came video shows now: the delay, while
    /// pictures are made between frames.
    pub fn delay(&self) -> Option<Duration> {
        (!self.at_once && !self.frames.is_empty()).then_some(self.offset)
    }
}

/// The screen's frames as a source's pictures are drawn: the draws keep
/// time with the screen, a little early or late each; each is taken for
/// the screen's frame it's nearest, on a clock that follows them slowly,
/// and shows the picture of the last tick of a steady clock of pictures
/// (60 a second) by then: the pictures move by even steps, exactly as
/// many a second as asked, whatever the screen's rate.
#[derive(Debug, Default)]
pub struct Cadence {
    anchor: Option<Instant>,
    period: Duration,
    picture: Duration,
    /// The last picture's place among the screen's frames, and its time:
    /// the same for every draw of it, so it's made once, though the clock
    /// moves a little at each draw.
    last: Option<(f64, Instant)>,
}

impl Cadence {
    /// The time of the picture shown on the screen's frame drawn at `now`,
    /// the screen showing one every `period`, a picture every `picture`.
    pub fn tick(&mut self, now: Instant, period: Duration, picture: Duration) -> Instant {
        let Some(anchor) = self
            .anchor
            .filter(|_| self.period == period && self.picture == picture)
        else {
            self.anchor = Some(now);
            self.period = period;
            self.picture = picture;
            self.last = Some((0.0, now));
            return now;
        };
        let frame = period.as_secs_f64().max(1e-4);
        let since = after(now, anchor);
        let n = (since / frame).round();
        // The clock follows the draws by a sixteenth of how far off each is.
        self.anchor = Some(shift(anchor, (since - n * frame) / 16.0));
        // The last of the pictures' ticks by this frame of the screen; a
        // hair over, for a tick on the frame itself.
        let step = picture.as_secs_f64().max(frame);
        let group = (n * frame / step + 1e-6).floor();
        match self.last {
            Some((last, time)) if last == group => time,
            _ => {
                let time = shift(anchor, group * step);
                self.last = Some((group, time));
                time
            }
        }
    }
}

// ---------------------------------------------------------------------------
// The window's sources

/// The screen's rate, frames a second, unless the system says (60).
pub const DEFAULT_RATE: u32 = 60;

static RATE: AtomicU32 = AtomicU32::new(0);

/// The rate the screen shows at: the system's, asked once, or
/// [`DEFAULT_RATE`].
pub fn screen_rate() -> u32 {
    match RATE.load(Ordering::Relaxed) {
        0 => {
            let rate = crate::desktop::desktop()
                .display_rate()
                .filter(|rate| (24..=1000).contains(rate))
                .unwrap_or(DEFAULT_RATE);
            static SAID: OnceLock<()> = OnceLock::new();
            SAID.get_or_init(|| tracing::info!(rate, "AI Smoothness: the screen's rate"));
            RATE.store(rate, Ordering::Relaxed);
            rate
        }
        rate => rate,
    }
}

/// What one picture cost the GPU, in microseconds: the most of the sizes
/// timed.
static COST: AtomicU32 = AtomicU32::new(0);

/// A picture at some size was timed at `cost`.
pub fn timed(cost: Duration) {
    let micros = u32::try_from(cost.as_micros()).unwrap_or(u32::MAX);
    COST.fetch_max(micros, Ordering::Relaxed);
}

/// How many pictures a second a smoothed video shows, frames that came
/// and pictures made together, whatever the screen's rate: exactly this
/// many, so the GPU never works harder for little to see.
pub const MOST_RATE: u32 = 60;

/// How many pictures a second a smoothed video shows on a screen of
/// `rate` frames a second, for `sources` smoothed at `cost` a picture:
/// [`MOST_RATE`] on any screen as fast (60 at 60, 75, 120, 144, 165 or
/// 240 Hz), the screen's own on a slower one; a half, a third... of it
/// only while making them would take more than [`SHARE`] of each second.
pub fn picture_rate(rate: u32, cost: Duration, sources: usize) -> u32 {
    let most = MOST_RATE.min(rate.max(1));
    let needed = cost.as_secs_f64() * sources.max(1) as f64 * f64::from(most);
    let fewer = ((needed / SHARE).ceil() as u32).clamp(1, 6);
    most / fewer
}

/// How often the log says how a smoothed source showed.
const REPORT: Duration = Duration::from_secs(10);

/// How a smoothed source showed since the log last said.
#[derive(Debug, Default)]
struct Report {
    since: Option<Instant>,
    frames: u32,
    skipped: u32,
    pictures: u32,
    last: Option<Show>,
    draws: u32,
    last_draw: Option<Instant>,
    /// The gaps between draws, in seconds: their sum and their squares'.
    gaps: (f64, f64),
    /// Draws while no frame had come for the newest's time to end.
    starved: u32,
}

impl Report {
    #[allow(clippy::too_many_arguments, reason = "what the log says")]
    fn drawn(
        &mut self,
        key: &str,
        now: Instant,
        show: Show,
        starved: bool,
        delay: Option<Duration>,
        pictures: u32,
        rate: u32,
    ) {
        let since = *self.since.get_or_insert(now);
        if let Some(last) = self.last_draw.replace(now) {
            let gap = after(now, last);
            self.gaps.0 += gap;
            self.gaps.1 += gap * gap;
            self.draws += 1;
        }
        if self.last != Some(show) {
            self.last = Some(show);
            self.pictures += 1;
        }
        self.starved += u32::from(starved);
        let took = now.saturating_duration_since(since);
        if took < REPORT {
            return;
        }
        let secs = took.as_secs_f64();
        let draws = f64::from(self.draws.max(1));
        let mean = self.gaps.0 / draws;
        let spread = (self.gaps.1 / draws - mean * mean).max(0.0).sqrt();
        tracing::info!(
            key,
            shown_fps = format!("{:.1}", f64::from(self.pictures) / secs),
            frames_fps = format!("{:.1}", f64::from(self.frames) / secs),
            draw_ms = format!("{:.2}", mean * 1000.0),
            draw_jitter_ms = format!("{:.2}", spread * 1000.0),
            delay_ms = delay.map_or(0, |delay| delay.as_millis() as u64),
            starved = self.starved,
            skipped = self.skipped,
            pictures,
            rate,
            "AI Smoothness: how the video showed"
        );
        *self = Self {
            since: Some(now),
            last: self.last,
            last_draw: self.last_draw,
            ..Self::default()
        };
    }
}

/// A smoothed source: its newest frame, its pacer, the screen's frames
/// it's drawn at, and what the log will say of it.
#[derive(Debug, Default)]
struct Paced {
    newest: Option<Id>,
    pacer: Pacer,
    cadence: Cadence,
    report: Report,
    /// What showed lately: each new picture's time on the pictures'
    /// clock, and whether it was a frame as it came.
    shown: VecDeque<(Instant, bool)>,
    /// When each of its frames came lately.
    came: VecDeque<Instant>,
    /// When it was last drawn, and at how many pictures a second.
    drawn: Option<(Instant, u32)>,
    /// The pictures' last tick, and what it showed.
    ticked: Option<(Instant, Show)>,
    last: Option<Show>,
}

/// Over how long [`rates`] counts what showed.
const COUNTED: Duration = Duration::from_secs(1);

/// How many of the source `key`'s frames came in the last second, and
/// how many pictures made between them showed besides: what its tile's
/// frame rate says while it's smoothed, together the pictures it showed
/// (60 while it's smoothed at 60). None while it isn't drawn smoothed.
pub fn rates(key: &str, now: Instant) -> Option<(u32, u32)> {
    PACERS.with_borrow(|pacers| {
        let paced = pacers.get(key)?;
        let (drawn, pictures) = paced.drawn?;
        let (newest, _) = paced.shown.back()?;
        if now.saturating_duration_since(drawn) > COUNTED {
            return None;
        }
        // A second of the pictures' clock, by their ticks: half a tick
        // short of it, so the tick a second before isn't counted too.
        let half = Duration::from_secs_f64(0.5 / f64::from(pictures.max(1)));
        let recent: Vec<bool> = paced
            .shown
            .iter()
            .filter(|(at, _)| newest.saturating_duration_since(*at) < COUNTED - half)
            .map(|(_, real)| *real)
            .collect();
        let total = recent.len() as u32;
        if recent.iter().all(|real| *real) {
            return Some((total, 0));
        }
        let came = paced
            .came
            .iter()
            .filter(|at| now.saturating_duration_since(**at) <= COUNTED)
            .count() as u32;
        let frames = came.min(total);
        Some((frames, total - frames))
    })
}

thread_local! {
    /// Each smoothed source's pacing, by its video's key.
    static PACERS: RefCell<HashMap<String, Paced>> = RefCell::default();
    /// The sources whose added delay the log has told.
    static TOLD: RefCell<HashSet<String>> = RefCell::default();
}

/// The source `key`'s newest frame is `id` of `size`, as `stamp`
/// says: taken in if it's new. What it shows on the screen's frame drawn
/// at `now`.
pub fn shown(key: &str, id: Id, size: (u32, u32), stamp: Option<Stamp>, now: Instant) -> Show {
    PACERS.with_borrow_mut(|pacers| {
        let sources = pacers.len().max(1);
        let paced = pacers.entry(key.to_owned()).or_default();
        let rate = screen_rate();
        let cost = Duration::from_micros(u64::from(COST.load(Ordering::Relaxed)));
        let pictures = picture_rate(rate, cost, sources);
        if paced.newest != Some(id) {
            paced.newest = Some(id);
            paced.report.frames += 1;
            paced.came.push_back(now);
            while paced
                .came
                .front()
                .is_some_and(|at| now.saturating_duration_since(*at) > COUNTED)
            {
                paced.came.pop_front();
            }
            // Frames as fast as the pictures shown need none between them.
            let skip = paced.pacer.came(id, size, stamp, now, pictures);
            if let Some(skip) = skip.filter(|skip| *skip != Skip::First) {
                paced.report.skipped += u32::from(skip != Skip::Fast);
                tracing::trace!(key, ?skip, "AI Smoothness: a frame shown as it came");
            }
            if let Some(delay) = paced.pacer.delay()
                && TOLD.with_borrow_mut(|told| told.insert(key.to_owned()))
            {
                tracing::info!(
                    key,
                    delay_ms = delay.as_millis() as u64,
                    "AI Smoothness: video shown later than it came, by the latest a frame came lately, sound as it was"
                );
            }
        }
        let period = Duration::from_secs_f64(1.0 / f64::from(rate.max(1)));
        let picture = Duration::from_secs_f64(1.0 / f64::from(pictures.max(1)));
        let time = paced.cadence.tick(now, period, picture);
        paced.drawn = Some((now, pictures));
        // A picture shows the same at each draw of it, though a frame came
        // or the delay eased between them: it's made once, and the
        // pictures stay as many as the clock's ticks.
        let show = match paced.ticked {
            Some((at, show)) if at == time => show,
            _ => paced.pacer.show(time).unwrap_or(Show::Real(id)),
        };
        paced.ticked = Some((time, show));
        let starved = !paced.pacer.at_once && !paced.pacer.ahead(time);
        let delay = paced.pacer.delay();
        paced
            .report
            .drawn(key, now, show, starved, delay, pictures, rate);
        if paced.last != Some(show) {
            paced.last = Some(show);
            // A picture between frames counts as made only where the GPU
            // makes it; else the nearer frame shows in its place.
            let real = matches!(show, Show::Real(_)) || !gpu::makes(size);
            paced.shown.push_back((time, real));
            while paced
                .shown
                .front()
                .is_some_and(|(at, _)| time.saturating_duration_since(*at) > COUNTED)
            {
                paced.shown.pop_front();
            }
        }
        show
    })
}

/// Whether the source `key` shows something else after `now`, while
/// it's smoothed: it's drawn again at the screen's next frame.
pub fn ahead(key: &str, now: Instant) -> bool {
    PACERS.with_borrow(|pacers| pacers.get(key).is_some_and(|paced| paced.pacer.ahead(now)))
}

/// Lets go of the pacers of sources no longer smoothed.
pub fn keep_smoothed(smoothed: &HashSet<String>) {
    PACERS.with_borrow_mut(|pacers| pacers.retain(|key, _| smoothed.contains(key)));
    TOLD.with_borrow_mut(|told| told.retain(|key| smoothed.contains(key)));
}

#[cfg(test)]
mod reference;
#[cfg(test)]
mod tests;
