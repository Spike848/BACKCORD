//! AI Smoothness (Fluidità IA), from a camera's or stream's menu: between
//! each two of its frames, pictures made by a neural network ([`rife`],
//! on the GPU by [`gpu`]), so a camera filmed at 20 or 30 frames a second
//! moves at the screen's rate. Off unless ticked, beside Upscale and AI
//! Upscale, and with either: the pictures are made at the frames' size
//! and upscaled as they're drawn.
//!
//! A frame waits for the next ([`Pacer`]): when it comes, the one before
//! shows, then the pictures between them at even steps across the time
//! they were filmed apart, then it, by when the next comes. Video shows
//! one frame later than it would; sound doesn't wait. A frame that comes
//! late (one went missing) or at another size, or a camera's decoder
//! starting over at a keyframe, shows at once, with nothing made before
//! it; a picture the network can't make well (a cut) is the nearer real
//! frame ([`gpu::MOST_ERROR`]).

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

/// The most pictures shown for each gap between frames, the real one
/// included: at most 3 made.
pub const MOST_STEPS: u32 = 4;

/// The longest gap between two frames that pictures are made across.
pub const LONGEST_GAP: Duration = Duration::from_millis(200);

/// A gap this many times the usual, in tenths, is a frame gone missing.
const LATE: u32 = 17;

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
    filmed: Instant,
}

/// Two frames shown in turn, with the pictures between them: from
/// `start`, `steps` even steps across `gap`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pair {
    first: Id,
    second: Id,
    start: Instant,
    gap: Duration,
    steps: u32,
}

/// Why a frame shows at once, with nothing made before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skip {
    /// The source's first frame, or its first at a new size.
    First,
    /// Its decoder started over (a keyframe after a loss).
    Restart,
    /// It came long after the one before, or out of order: one went
    /// missing, or the source paused.
    Late,
    /// The frames come as fast as the screen shows them.
    Fast,
}

/// When a source's frames, and the pictures between them, show.
#[derive(Debug, Default)]
pub struct Pacer {
    last: Option<Seen>,
    pair: Option<Pair>,
    /// The last gaps between frames as they were filmed.
    gaps: VecDeque<Duration>,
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
        let seen = Seen { id, size, filmed };
        let Some(last) = self.last.replace(seen) else {
            self.pair = None;
            return Some(Skip::First);
        };
        let gap = filmed
            .checked_duration_since(last.filmed)
            .unwrap_or_default();
        let usual = self.usual();
        if !gap.is_zero() && gap <= LONGEST_GAP {
            if self.gaps.len() == 8 {
                self.gaps.pop_front();
            }
            self.gaps.push_back(gap);
        }
        let skip = if last.size != size {
            Some(Skip::First)
        } else if stamp.is_some_and(|stamp| stamp.restart) {
            Some(Skip::Restart)
        } else if gap.is_zero()
            || gap > LONGEST_GAP
            || usual.is_some_and(|usual| gap * 10 > usual * LATE)
        {
            Some(Skip::Late)
        } else {
            None
        };
        if skip.is_some() {
            self.pair = None;
            return skip;
        }
        let steps = ((gap.as_secs_f64() * f64::from(rate)).round() as u32).clamp(1, MOST_STEPS);
        if steps < 2 {
            self.pair = None;
            return Some(Skip::Fast);
        }
        self.pair = Some(Pair {
            first: last.id,
            second: id,
            start: now,
            gap,
            steps,
        });
        None
    }

    /// What shows at `now`, and when what shows changes next.
    pub fn show(&self, now: Instant) -> (Option<Show>, Option<Instant>) {
        let Some(pair) = self.pair else {
            return (self.last.map(|last| Show::Real(last.id)), None);
        };
        let step = pair.gap / pair.steps;
        let into = now.saturating_duration_since(pair.start);
        let k = (into.as_nanos() / step.as_nanos().max(1)).min(u128::from(pair.steps)) as u32;
        let next = pair.start + step * (k + 1);
        match k {
            0 => (Some(Show::Real(pair.first)), Some(next)),
            k if k >= pair.steps => (Some(Show::Real(pair.second)), None),
            k => (
                Some(Show::Between {
                    first: pair.first,
                    second: pair.second,
                    time: k as f32 / pair.steps as f32,
                }),
                Some(next),
            ),
        }
    }

    /// How much later than it came video shows now: one gap between
    /// frames, while pictures are made between them.
    pub fn delay(&self) -> Option<Duration> {
        self.pair.map(|pair| pair.gap)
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

thread_local! {
    /// Each smoothed source's pacer, by its video's key.
    static PACERS: RefCell<HashMap<String, (Option<Id>, Pacer)>> = RefCell::default();
    /// The sources whose added delay the log has told.
    static TOLD: RefCell<HashSet<String>> = RefCell::default();
}

/// The source `key`'s newest frame is `id` of `size`, as `stamp`
/// says: taken in if it's new. What it shows at `now`.
pub fn shown(key: &str, id: Id, size: (u32, u32), stamp: Option<Stamp>, now: Instant) -> Show {
    PACERS.with_borrow_mut(|pacers| {
        let (newest, pacer) = pacers.entry(key.to_owned()).or_default();
        if *newest != Some(id) {
            *newest = Some(id);
            let skip = pacer.came(id, size, stamp, now, screen_rate());
            if let Some(skip) = skip.filter(|skip| *skip != Skip::First) {
                tracing::trace!(key, ?skip, "AI Smoothness: a frame shown as it came");
            }
            if let Some(delay) = pacer.delay()
                && TOLD.with_borrow_mut(|told| told.insert(key.to_owned()))
            {
                tracing::info!(
                    key,
                    delay_ms = delay.as_millis() as u64,
                    "AI Smoothness: video shown a frame later than it came, sound as it was"
                );
            }
        }
        pacer.show(now).0.unwrap_or(Show::Real(id))
    })
}

/// When the source `key` next shows something else, while it's smoothed.
pub fn next_change(key: &str, now: Instant) -> Option<Instant> {
    PACERS.with_borrow(|pacers| pacers.get(key).and_then(|(_, pacer)| pacer.show(now).1))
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
