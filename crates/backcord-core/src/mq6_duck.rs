//! Voice Priority Ducking: each person in a call has a priority, from 0 to
//! [`HIGHEST`], and while someone of a higher one speaks, the voices of
//! those under them play lower, by [`Config::step`] for each level between
//! them. The window sets it ([`set`]); a Discord call's mixer asks a
//! [`Ducker`] how loud each voice plays in each 20 ms frame.

use std::{
    collections::HashMap,
    sync::{
        LazyLock, RwLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// The priority of someone given none, and the highest.
pub const DEFAULT: u8 = 5;
pub const HIGHEST: u8 = 10;
/// How much lower a voice plays for each level under the highest one
/// speaking, in percent: what's chosen unless set, and its range.
pub const STEP: u8 = 15;
pub const STEP_RANGE: (u8, u8) = (5, 50);
/// The lowest a voice is turned down to: it's never silenced.
const FLOOR: f32 = 0.05;
/// Someone counts as speaking for this long after their last loud frame,
/// so the others don't come up between their words.
const HOLD: Duration = Duration::from_millis(600);
/// How long a voice not heard keeps its gain: Discord sends nothing while
/// someone's silent, and their next words start where the last left off.
const FORGET: Duration = Duration::from_secs(5);
/// How far a voice's gain moves in a frame: down fast, up slowly.
const DOWN: f32 = 0.12;
const UP: f32 = 0.03;

#[derive(Default)]
struct Config {
    /// Each level's cut, from 0 to 1.
    step: f32,
    levels: HashMap<u64, u8>,
}

static ON: AtomicBool = AtomicBool::new(false);
static CONFIG: LazyLock<RwLock<Config>> = LazyLock::new(RwLock::default);

/// Turns it on or off, with each level's cut in percent and the
/// priorities given, by Discord user id.
pub fn set(on: bool, step: u8, levels: impl IntoIterator<Item = (u64, u8)>) {
    let mut config = CONFIG.write().unwrap();
    config.step = f32::from(step.clamp(STEP_RANGE.0, STEP_RANGE.1)) / 100.0;
    config.levels = levels
        .into_iter()
        .map(|(user, level)| (user, level.min(HIGHEST)))
        .collect();
    ON.store(on, Ordering::Relaxed);
}

/// Whether it's on: the mixer asks a [`Ducker`] only then.
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// How loud a voice of priority own plays while the highest priority
/// speaking is top, each level between them cutting step.
pub fn target(own: u8, top: u8, step: f32) -> f32 {
    (1.0 - step * f32::from(top.saturating_sub(own))).clamp(FLOOR, 1.0)
}

/// A call's voices' gains, moved a little each frame towards where their
/// priorities put them.
#[derive(Default)]
pub struct Ducker {
    /// Who was loud last, and when.
    loud: HashMap<u64, Instant>,
    /// The gains of those not at 1, and when each was last heard.
    gains: HashMap<u64, (f32, Instant)>,
}

impl Ducker {
    /// A frame: loud are those speaking in it, of the heard in the call.
    /// Each of the heard's gain, for those turned down.
    pub fn frame(&mut self, heard: &[u64], loud: &[u64], now: Instant) -> Vec<(u64, f32)> {
        let config = CONFIG.read().unwrap();
        self.frame_with(heard, loud, now, config.step, &config.levels)
    }

    fn frame_with(
        &mut self,
        heard: &[u64],
        loud: &[u64],
        now: Instant,
        step: f32,
        levels: &HashMap<u64, u8>,
    ) -> Vec<(u64, f32)> {
        for user in loud {
            self.loud.insert(*user, now);
        }
        self.loud
            .retain(|_, at| now.saturating_duration_since(*at) < HOLD);
        let level = |user: &u64| levels.get(user).copied().unwrap_or(DEFAULT);
        let top = self.loud.keys().map(level).max();
        for user in heard {
            if let Some((_, last)) = self.gains.get_mut(user) {
                *last = now;
            }
        }
        // Those silent a while, or gone, are forgotten.
        self.gains
            .retain(|_, (_, last)| now.saturating_duration_since(*last) < FORGET);
        // Each heard, and each silent between their words, moves on.
        let silent: Vec<u64> = self
            .gains
            .keys()
            .filter(|user| !heard.contains(user))
            .copied()
            .collect();
        let mut gains = Vec::new();
        for (user, is_heard) in heard
            .iter()
            .map(|user| (*user, true))
            .chain(silent.into_iter().map(|user| (user, false)))
        {
            let wanted = top.map_or(1.0, |top| target(level(&user), top, step));
            let (gain, last) = self.gains.get(&user).copied().unwrap_or((1.0, now));
            let gain = if gain > wanted {
                (gain - DOWN).max(wanted)
            } else {
                (gain + UP).min(wanted)
            };
            if gain < 1.0 {
                self.gains.insert(user, (gain, last));
                if is_heard {
                    gains.push((user, gain));
                }
            } else {
                self.gains.remove(&user);
            }
        }
        gains
    }
}

/// gains' for user: 1 for someone not turned down.
pub fn gain(gains: &[(u64, f32)], user: u64) -> f32 {
    gains
        .iter()
        .find(|(ducked, _)| *ducked == user)
        .map_or(1.0, |(_, gain)| *gain)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_cuts_its_step_and_never_silences() {
        assert_eq!(target(5, 5, 0.15), 1.0);
        assert_eq!(target(8, 5, 0.15), 1.0, "over the one speaking");
        assert!((target(3, 5, 0.15) - 0.7).abs() < 1e-6);
        assert_eq!(target(0, 10, 0.5), FLOOR);
    }

    #[test]
    fn the_lower_voice_goes_down_while_the_higher_speaks_and_comes_back() {
        let levels = HashMap::from([(1, 8), (2, 4)]);
        let mut ducker = Ducker::default();
        let start = Instant::now();
        let frame = |n: u32| start + Duration::from_millis(20) * n;
        // Alone, the lower one plays as loud as ever.
        assert!(
            ducker
                .frame_with(&[1, 2], &[2], frame(0), 0.2, &levels)
                .is_empty()
        );
        // The higher one speaks over them: down a little each frame, to
        // four levels' cut.
        let first = ducker.frame_with(&[1, 2], &[1, 2], frame(1), 0.2, &levels);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].0, 2);
        assert!((first[0].1 - (1.0 - DOWN)).abs() < 1e-6);
        let mut last = first;
        for n in 2..10 {
            last = ducker.frame_with(&[1, 2], &[1, 2], frame(n), 0.2, &levels);
        }
        assert!((gain(&last, 2) - 0.2).abs() < 1e-6);
        assert_eq!(gain(&last, 1), 1.0, "the higher one isn't touched");
        // The higher one stops: held for a while, then back up slowly.
        let held = ducker.frame_with(&[1, 2], &[2], frame(20), 0.2, &levels);
        assert!((gain(&held, 2) - 0.2).abs() < 1e-6);
        let mut n = 10 + 31;
        let rising = ducker.frame_with(&[1, 2], &[2], frame(n), 0.2, &levels);
        assert!(gain(&rising, 2) > 0.2);
        while !ducker
            .frame_with(&[1, 2], &[2], frame(n), 0.2, &levels)
            .is_empty()
        {
            n += 1;
            assert!(n < 200, "it comes back");
        }
        // Someone who left is forgotten, after a while.
        ducker.frame_with(&[1, 2], &[1, 2], frame(n + 1), 0.2, &levels);
        let later = frame(n + 2) + FORGET;
        assert!(
            ducker
                .frame_with(&[1], &[1], later, 0.2, &levels)
                .is_empty()
        );
        assert!(ducker.gains.is_empty());
    }

    #[test]
    fn a_ducked_voice_keeps_its_gain_between_its_words() {
        let levels = HashMap::from([(1, 8), (2, 4)]);
        let mut ducker = Ducker::default();
        let start = Instant::now();
        let frame = |n: u32| start + Duration::from_millis(20) * n;
        let mut last = vec![];
        for n in 0..10 {
            last = ducker.frame_with(&[1, 2], &[1, 2], frame(n), 0.2, &levels);
        }
        assert!((gain(&last, 2) - 0.2).abs() < 1e-6);
        // A pause: Discord sends nothing for them, while the higher one
        // goes on speaking.
        for n in 10..20 {
            ducker.frame_with(&[1], &[1], frame(n), 0.2, &levels);
        }
        let back = ducker.frame_with(&[1, 2], &[1, 2], frame(20), 0.2, &levels);
        assert!(
            (gain(&back, 2) - 0.2).abs() < 1e-6,
            "their next words start low, not at full volume"
        );
    }

    #[test]
    fn someone_given_no_priority_has_the_default() {
        let levels = HashMap::from([(1, DEFAULT + 1)]);
        let mut ducker = Ducker::default();
        let gains = ducker.frame_with(&[1, 2], &[1], Instant::now(), 0.1, &levels);
        assert_eq!(gains.len(), 1);
        assert_eq!(gains[0].0, 2);
    }
}
