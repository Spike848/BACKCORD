//! The clock the window's animations step by: even, where frames follow one
//! another. The screen shows a frame each time it refreshes, but BACKCORD
//! begins one when the last was handed over: a message handled between two
//! begins the next some milliseconds later and the one after sooner. The
//! frames waiting for the screen hide that; stepped by when each began, what
//! moves would still go unevenly.

use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

/// The frames the time between two is taken over, and the fewest that say.
const OVER: usize = 16;
const FEWEST: usize = 4;

#[derive(Default)]
pub struct EvenClock {
    /// The last frame as it came and as it was stepped to.
    last: Option<(Instant, Instant)>,
    /// The time between each of the last frames.
    gaps: VecDeque<Duration>,
}

impl EvenClock {
    /// The time the frame that came at `now` steps to: `follows` says the
    /// last one asked for it at once.
    pub fn step(&mut self, now: Instant, follows: bool) -> Instant {
        let Some((came, stepped)) = self.last.filter(|_| follows) else {
            return self.begin(now);
        };
        // iced asks again within a frame whose layout changed.
        if came == now {
            return stepped;
        }
        let gap = now.saturating_duration_since(came);
        let mean = self.mean();
        // Held up for longer than waiting frames hide: from here anew.
        if mean.is_some_and(|mean| gap > mean * 3) {
            return self.begin(now);
        }
        if self.gaps.len() == OVER {
            self.gaps.pop_front();
        }
        self.gaps.push_back(gap);
        let next = match mean {
            Some(mean) => {
                let next = stepped + mean;
                // Back to the time it is, a little with each frame.
                if now >= next {
                    next + (now - next) / 8
                } else {
                    next - ((next - now) / 8).min(mean / 2)
                }
            }
            None => now.max(stepped),
        };
        self.last = Some((now, next));
        next
    }

    fn begin(&mut self, now: Instant) -> Instant {
        self.gaps.clear();
        self.last = Some((now, now));
        now
    }

    fn mean(&self) -> Option<Duration> {
        (self.gaps.len() >= FEWEST)
            .then(|| self.gaps.iter().sum::<Duration>() / self.gaps.len() as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How far each frame of these times, in tenths of a millisecond, steps.
    fn steps(at: &[u64]) -> Vec<f64> {
        let start = Instant::now();
        let mut clock = EvenClock::default();
        let stepped: Vec<Instant> = at
            .iter()
            .map(|at| clock.step(start + Duration::from_micros(at * 100), true))
            .collect();
        stepped
            .windows(2)
            .map(|pair| (pair[1] - pair[0]).as_secs_f64() * 1000.0)
            .collect()
    }

    #[test]
    fn a_frame_begun_late_moves_things_no_farther() {
        let mut at: Vec<u64> = (0..40).map(|frame| frame * 60).collect();
        at[20] += 40;
        let steps = steps(&at);
        assert!(
            steps.iter().all(|step| (step - 6.0).abs() < 0.7),
            "{steps:?}"
        );
    }

    #[test]
    fn a_long_wait_is_caught_up_with_at_once_and_time_never_goes_back() {
        let at: Vec<u64> = (0..20)
            .map(|frame| frame * 60 + if frame > 10 { 900 } else { 0 })
            .collect();
        let steps = steps(&at);
        assert!((steps[10] - 96.0).abs() < 1.0, "{steps:?}");
        assert!(steps.iter().all(|step| *step >= 0.0), "{steps:?}");
    }

    #[test]
    fn a_frame_nothing_waited_for_is_when_it_came() {
        let start = Instant::now();
        let mut clock = EvenClock::default();
        for frame in 0..10 {
            clock.step(start + Duration::from_millis(frame * 6), true);
        }
        let later = start + Duration::from_millis(70);
        assert_eq!(clock.step(later, false), later);
    }
}
