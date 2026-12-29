//! How loud the music BACKCORD plays, or captures already for a shared
//! screen, is just now, for Animated Background's Follow the music (the
//! window's `shader_background.rs`). It opens nothing: whoever has the sound
//! in hand hands it over as it goes. Off, nothing is measured or kept.

use std::sync::{
    LazyLock,
    atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
};
use std::time::Instant;

use tokio::sync::Notify;

/// Quieter than this (about -48 dB) is silence.
const FLOOR: f32 = 0.004;
/// How long a level takes to fall to about a third, in milliseconds.
const FALLS: f32 = 300.0;
/// How long after the last sound it's silent, in milliseconds: a rest in a
/// song isn't its end.
const SILENT: u64 = 1500;

static ON: AtomicBool = AtomicBool::new(false);
static METER: Meter = Meter::new();
/// The first sound after a silence.
static BEGAN: Notify = Notify::const_new();

/// The last level taken in, and when; times are in milliseconds and never 0.
struct Meter {
    level: AtomicU32,
    at: AtomicU64,
}

impl Meter {
    const fn new() -> Self {
        Self {
            level: AtomicU32::new(0),
            at: AtomicU64::new(0),
        }
    }

    /// The level at `now`, from 0 to 1; none once it's silent.
    fn level(&self, now: u64) -> Option<f32> {
        let at = self.at.load(Ordering::Relaxed);
        let since = now.saturating_sub(at);
        if at == 0 || since >= SILENT {
            return None;
        }
        let level = f32::from_bits(self.level.load(Ordering::Relaxed));
        Some(level * (-(since as f32) / FALLS).exp())
    }

    /// Takes in a piece of sound at `now`; whether it ends a silence. Of
    /// several playing at once the loudest shows.
    fn hear(&self, samples: impl Iterator<Item = f32>, now: u64) -> bool {
        let (sum, count) = samples.fold((0f32, 0u32), |(sum, count), sample| {
            (sum + sample * sample, count + 1)
        });
        let loud = (sum / count.max(1) as f32).sqrt();
        if loud.is_nan() || loud < FLOOR {
            return false;
        }
        let before = self.level(now);
        let was = before.unwrap_or(0.0);
        // Music's loudness is mostly between 0.05 and 0.3 of full scale.
        let target = (loud * 3.0).min(1.0).sqrt();
        // It rises over a few pieces, so a beat swells rather than jumps.
        let level = if target > was {
            was + (target - was) * 0.4
        } else {
            was
        };
        self.level.store(level.to_bits(), Ordering::Relaxed);
        self.at.store(now, Ordering::Relaxed);
        before.is_none()
    }
}

fn now() -> u64 {
    static START: LazyLock<Instant> = LazyLock::new(Instant::now);
    START.elapsed().as_millis() as u64 + 1
}

/// Measures what plays from now on, or no more.
pub fn set_on(on: bool) {
    if ON.swap(on, Ordering::Relaxed) && !on {
        METER.at.store(0, Ordering::Relaxed);
    }
}

/// A piece of what the speakers or a shared screen get, from -1 to 1.
pub fn hear(samples: impl IntoIterator<Item = f32>) {
    if ON.load(Ordering::Relaxed) && METER.hear(samples.into_iter(), now()) {
        BEGAN.notify_one();
    }
}

/// [`hear`] for 16-bit samples.
pub fn hear_i16(samples: &[i16]) {
    hear(
        samples
            .iter()
            .map(|sample| f32::from(*sample) / -f32::from(i16::MIN)),
    );
}

/// The level now, from 0 to 1; none while nothing plays.
pub fn level() -> Option<f32> {
    METER.level(now())
}

/// Waits for the first sound after a silence.
pub async fn began() {
    BEGAN.notified().await;
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOUD: [f32; 480] = [0.3; 480];

    #[test]
    fn it_rises_with_the_music_falls_after_it_and_ends_in_silence() {
        let meter = Meter::new();
        assert_eq!(meter.level(1), None, "nothing played yet");
        assert!(meter.hear(LOUD.into_iter(), 10), "the silence ends");
        let first = meter.level(10).expect("a level");
        let mut last = first;
        for at in 1..20 {
            assert!(!meter.hear(LOUD.into_iter(), 10 + at * 10), "goes on");
            last = meter.level(10 + at * 10).expect("a level");
        }
        assert!(first < 0.5 && last > 0.85 && last <= 1.0, "{first} {last}");
        // A quiet piece lets it fall, no faster than by itself.
        meter.hear([0.01; 480].into_iter(), 210);
        let quiet = meter.level(400).expect("a rest in the song");
        assert!(quiet < last * 0.7, "{quiet}");
        assert_eq!(meter.level(210 + SILENT), None);
        assert!(meter.hear(LOUD.into_iter(), 5000), "it begins again");
    }

    #[test]
    fn silence_and_no_numbers_are_no_sound() {
        let meter = Meter::new();
        assert!(!meter.hear([0.0; 480].into_iter(), 10));
        assert!(!meter.hear([0.001; 480].into_iter(), 20));
        assert!(!meter.hear([f32::NAN; 480].into_iter(), 30));
        assert!(!meter.hear(std::iter::empty(), 40));
        assert_eq!(meter.level(41), None);
    }

    /// One test, as this one is the process's.
    #[test]
    fn off_nothing_is_measured() {
        set_on(false);
        hear(LOUD);
        assert_eq!(level(), None);
        set_on(true);
        hear_i16(&[9000; 960]);
        assert!(level().is_some_and(|level| level > 0.0));
        set_on(false);
        assert_eq!(level(), None);
    }
}
