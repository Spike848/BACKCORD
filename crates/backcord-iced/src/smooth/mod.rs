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
//! came, whatever the source's rate (5 a second to 60 and over: a source
//! at 55 or 60 is made over at 60 too) and size. Where the GPU can't make
//! a picture within its budget, the network works coarser
//! ([`gpu::choose_scale`]), never fewer pictures. Video shows that delay
//! later; sound doesn't wait. A frame that comes late (the source paused,
//! or frames went missing past three times the usual gap) or at another
//! size, or a camera's decoder starting over at a keyframe, shows at once,
//! with nothing made before it, and stays on the 60 a second's ticks until
//! the next; a picture the network can't make well (a cut) is the nearer
//! real frame ([`gpu::MOST_ERROR`]). The log says every ten seconds how a
//! smoothed source showed: ticks, pictures and frames a second, the draws'
//! gaps and how much they varied, the delay.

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

/// The longest gap between two frames that pictures are made across: a
/// source at 2 frames a second is still smoothed; past it, the frame
/// before stays until the next.
pub const LONGEST_GAP: Duration = Duration::from_millis(600);

/// The most frames a source's pacer holds: the two a picture shows
/// between, and those come before their time: as many as the delay
/// spans, a fifth of a second at 60 a second, as after the network held
/// a few back and let them go together.
pub const HELD: usize = 14;

/// How long a frame's lateness counts towards the delay: long enough that
/// a network that stalls every half a minute finds the delay still there.
/// Ten seconds let it come down between a camera's stalls 20 to 30 s
/// apart (frames up to 350 ms late), and each next one held the video, 10
/// to 22 times in ten seconds.
const REMEMBERED: Duration = Duration::from_secs(60);

/// Added to the latest a frame came lately, with a quarter of the usual
/// gap, so a frame a little later still comes in time.
const MARGIN: Duration = Duration::from_millis(3);

/// How fast the delay grows towards what frames need, as a share of the
/// time going by: the video plays a tenth slower meanwhile, never back.
const RISE: f64 = 0.1;

/// How fast the delay comes down once frames come earlier than it allows
/// for, as a share of the time going by: slowly, so pictures don't speed
/// up visibly, and so a stall soon after finds most of it still there. At
/// a fiftieth it went from 219 to 18 ms in twenty seconds.
const FALL: f64 = 0.005;

/// A picture this close to a frame, as a share of the gap, is that frame.
const SNAP: f32 = 0.02;

/// How much of a frame's time off its source's steady clock is taken in,
/// and into the clock's pace: a stream stamped as it came, or a camera
/// whose packets came unevenly, moves at an even pace all the same.
const CLOCK_PULL: f64 = 1.0 / 16.0;
const PACE_PULL: f64 = 1.0 / 64.0;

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

/// Whether frames of sizes `a` and `b` have the same shape, within 2%: a
/// sender that films smaller or larger as its network allows (Discord's
/// cameras go from 416×234 to 1280×720 and back within seconds) keeps its
/// shape, and its frames are smoothed across the change, the older made
/// over at the newer's size; they used to start over at each, a frame held
/// and the next shown at once.
pub fn same_shape(a: (u32, u32), b: (u32, u32)) -> bool {
    let (a0, a1, b0, b1) = (
        f64::from(a.0),
        f64::from(a.1),
        f64::from(b.0),
        f64::from(b.1),
    );
    a == b || (a0 * b1 - b0 * a1).abs() <= 0.02 * a0.max(1.0) * b1.max(1.0)
}

/// Why a frame shows at once, with nothing made before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skip {
    /// The source's first frame, or its first of a new shape (a phone
    /// turned). A new size of the same shape (a sender filming smaller or
    /// larger as its network allows) is smoothed across, the frames before
    /// it made over at its size ([`same_shape`]).
    First,
    /// Its decoder started over (a keyframe after a loss).
    Restart,
    /// It came long after the one before, or out of order: frames went
    /// missing, or the source paused.
    Late,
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
    /// How much later than its clock frames need to show, so the next
    /// frame is there when the pictures towards it start: what the delay
    /// moves towards.
    offset: Duration,
    /// How much later than its clock each frame shows now, in seconds: it
    /// follows `offset` evenly, and grows while no frame comes, the
    /// newest held, so the video never steps back nor jumps.
    delay: f64,
    /// The time last shown, and the place on the clock it showed.
    played: Option<(Instant, Instant)>,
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
    /// The usual gap between frames lately: the middle of the last ones,
    /// each taken with the next, so frames that come in bursts (two close
    /// together, then none for two gaps) have the gap they average, and a
    /// frame lost now and then doesn't count.
    fn usual(&self) -> Option<Duration> {
        if self.gaps.len() < 3 {
            return None;
        }
        let mut pairs: Vec<Duration> = self
            .gaps
            .iter()
            .zip(self.gaps.iter().skip(1))
            .map(|(a, b)| (*a + *b) / 2)
            .collect();
        pairs.sort();
        Some(pairs[pairs.len() / 2])
    }

    /// A new frame `id` of `size` came at `now`, filmed when `stamp`
    /// says (as it came without one). Why it shows at once, if it does.
    pub fn came(
        &mut self,
        id: Id,
        size: (u32, u32),
        stamp: Option<Stamp>,
        now: Instant,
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
            Some(last) if !same_shape(last.size, size) => {
                self.gaps.clear();
                Some(Skip::First)
            }
            _ if stamp.is_some_and(|stamp| stamp.restart) => Some(Skip::Restart),
            // Frames late or lost are smoothed across, up to the longest
            // gap: the newest held while none comes, then on from it.
            _ if gap.is_zero() || gap > LONGEST_GAP => Some(Skip::Late),
            _ => None,
        };
        let (Some(last), None) = (last, skip) else {
            self.start_over(id, size, filmed, now);
            return skip;
        };
        // On the source's steady clock: a usual gap after the frame before,
        // pulled a little towards its stamp; half a gap later or more (a
        // frame lost, the source's rate changed), by its stamp. Early by up
        // to two gaps (frames coming in bursts, stamped as they came), it
        // keeps its place on the clock.
        let step = if self.pace > 0.0 {
            self.pace
        } else {
            usual.unwrap_or(gap).as_secs_f64()
        };
        let predicted = shift(last.clock, step);
        let off = after(filmed, predicted);
        // Stamped by its source's clock (a camera's or a stream's RTP
        // time), a frame is where its stamp says: frames the source never
        // sent (a game streamed at 60 that makes 40) leave their gap, and
        // the pictures across it move as the film did.
        let clock = if stamp.is_some() {
            filmed
        } else if off > 1.5 * step || off < -2.0 * step {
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
            + MARGIN
            + usual.unwrap_or_default() / 4;
        self.offset = latest;
        if self.played.is_none() {
            // Nothing shown yet: the delay starts where frames need it.
            self.delay = latest.as_secs_f64();
        }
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
        self.delay = self.offset.as_secs_f64();
        self.played = None;
        // How late frames came is the network's, not the frames': kept
        // across a camera turned or its decoder starting over, so the next
        // frames start at the delay they needed. Cleared, a camera turned
        // at 16:36 started at 30 ms and its next stall held the video 1.7 s.
        self.pace = 0.0;
        self.at_once = true;
    }

    /// When a frame shows.
    fn due(&self, seen: &Seen) -> Instant {
        shift(seen.clock, self.delay)
    }

    /// The place on the clock shown at `time`: the delay moved towards
    /// what frames need by the time gone by since the last, and grown to
    /// hold the newest frame while no later one has come.
    fn play(&mut self, time: Instant) -> Option<Instant> {
        let newest = self.frames.back()?.clock;
        let target = self.offset.as_secs_f64();
        let gone = self.played.map_or(0.0, |(at, _)| after(time, at).max(0.0));
        self.delay = if self.delay < target {
            (self.delay + gone * RISE).min(target)
        } else {
            (self.delay - gone * FALL).max(target)
        };
        let mut play = shift(time, -self.delay);
        if play > newest {
            play = newest;
            self.delay = after(time, newest);
        }
        // Never back: a time asked again, or before, shows what it showed.
        if let Some((_, played)) = self.played
            && play < played
        {
            play = played;
        }
        self.played = Some((time, play));
        Some(play)
    }

    /// What shows at `time`: the picture between the frames around it, a
    /// frame as it came, or the newest while none comes after it. Asked
    /// once for each tick, in turn.
    pub fn show(&mut self, time: Instant) -> Option<Show> {
        let newest = self.frames.back()?.id;
        if self.at_once {
            return Some(Show::Real(newest));
        }
        let play = self.play(time)?;
        let first = self.frames.front()?;
        if play <= first.clock {
            return Some(Show::Real(first.id));
        }
        for (a, b) in self.frames.iter().zip(self.frames.iter().skip(1)) {
            let (from, to) = (a.clock, b.clock);
            if play >= from && play < to {
                let at = (after(play, from) / after(to, from).max(1e-6)) as f32;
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
        Some(Show::Real(newest))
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
        (!self.at_once && !self.frames.is_empty())
            .then(|| Duration::from_secs_f64(self.delay.max(0.0)))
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

/// How many pictures a second a smoothed video shows, frames that came
/// and pictures made together, whatever the screen's rate: exactly this
/// many, so the GPU never works harder for little to see.
pub const MOST_RATE: u32 = 60;

/// How many pictures a second a smoothed video shows on a screen of
/// `rate` frames a second: [`MOST_RATE`] on any screen as fast (60 at 60,
/// 75, 120, 144, 165 or 240 Hz), the screen's own on a slower one. However
/// many sources are smoothed and whatever a picture costs: where the GPU
/// would take too long, the network works coarser instead
/// ([`gpu::choose_scale`]).
pub fn picture_rate(rate: u32) -> u32 {
    MOST_RATE.min(rate.max(1))
}

/// How often the log says how a smoothed source showed.
const REPORT: Duration = Duration::from_secs(10);

/// How a smoothed source showed since the log last said.
#[derive(Debug, Default)]
struct Report {
    since: Option<Instant>,
    /// The pictures' clock's ticks drawn: what showed at 60 a second.
    ticks: u32,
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
        (show, tick): (Show, bool),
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
        self.ticks += u32::from(tick);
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
            output_fps = format!("{:.1}", f64::from(self.ticks) / secs),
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
    /// The pictures' clock's ticks lately, each drawn once or more: what
    /// showed at 60 a second, a frame, a picture made, or a frame held.
    shown: VecDeque<Instant>,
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
/// how many pictures showed besides: what its tile's frame rate says while
/// it's smoothed, together the ticks of its pictures' clock drawn in that
/// second (60 while it's smoothed at 60), whether each was a picture made
/// between frames or a frame held a tick longer (the passes still being
/// built, a frame late, a cut). None while it isn't drawn smoothed.
pub fn rates(key: &str, now: Instant) -> Option<(u32, u32)> {
    PACERS.with_borrow(|pacers| {
        let paced = pacers.get(key)?;
        let (drawn, pictures) = paced.drawn?;
        let newest = *paced.shown.back()?;
        if now.saturating_duration_since(drawn) > COUNTED {
            return None;
        }
        // A second of the pictures' clock, by their ticks: half a tick
        // short of it, so the tick a second before isn't counted too.
        let half = Duration::from_secs_f64(0.5 / f64::from(pictures.max(1)));
        let total = paced
            .shown
            .iter()
            .filter(|at| newest.saturating_duration_since(**at) < COUNTED - half)
            .count() as u32;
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
    shown_on(key, id, size, stamp, now, screen_rate())
}

/// As [`shown`], on a screen of `rate` frames a second.
fn shown_on(
    key: &str,
    id: Id,
    size: (u32, u32),
    stamp: Option<Stamp>,
    now: Instant,
    rate: u32,
) -> Show {
    PACERS.with_borrow_mut(|pacers| {
        let paced = pacers.entry(key.to_owned()).or_default();
        let pictures = picture_rate(rate);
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
            let skip = paced.pacer.came(id, size, stamp, now);
            if let Some(skip) = skip.filter(|skip| *skip != Skip::First) {
                paced.report.skipped += 1;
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
        let tick = paced.ticked.is_none_or(|(at, _)| at != time);
        let show = match paced.ticked {
            Some((at, show)) if at == time => show,
            _ => paced.pacer.show(time).unwrap_or(Show::Real(id)),
        };
        paced.ticked = Some((time, show));
        let starved = !paced.pacer.at_once && !paced.pacer.ahead(time);
        let delay = paced.pacer.delay();
        paced
            .report
            .drawn(key, now, (show, tick), starved, delay, pictures, rate);
        paced.last = Some(show);
        if tick {
            paced.shown.push_back(time);
            while paced
                .shown
                .front()
                .is_some_and(|at| time.saturating_duration_since(*at) > COUNTED)
            {
                paced.shown.pop_front();
            }
        }
        show
    })
}

/// Whether the source `key` is drawn smoothed: it's drawn again at the
/// screen's next frame, so each tick of its pictures' clock shows, a
/// frame, a picture or a frame held, whether or not a frame comes.
pub fn paced(key: &str) -> bool {
    PACERS.with_borrow(|pacers| pacers.contains_key(key))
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
