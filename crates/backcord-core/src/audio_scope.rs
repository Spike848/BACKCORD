//! Audio Scope's tap (the window's `audio_scope.rs`): the last moment of
//! what a voice message or a sound file plays, as a few points the window
//! draws as an oscilloscope. Nothing is kept while it's off.

use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};

/// How many points the trace has, and how many frames apart they're taken
/// at most: about a fiftieth of a second of sound across the trace.
pub const POINTS: usize = 96;
const STEP: usize = 10;

static ON: AtomicBool = AtomicBool::new(false);
static WAVE: Mutex<[i16; POINTS]> = Mutex::new([0; POINTS]);

/// Turns the tap on or off; off, the trace goes flat.
pub fn set_on(on: bool) {
    if ON.swap(on, Ordering::Relaxed) && !on {
        clear();
    }
}

/// The trace goes flat, as before a sound plays.
pub fn clear() {
    if let Ok(mut wave) = WAVE.lock() {
        *wave = [0; POINTS];
    }
}

/// What the speakers are given now: interleaved stereo samples, whose end
/// becomes the trace's.
pub fn feed(samples: &[i16]) {
    if !ON.load(Ordering::Relaxed) {
        return;
    }
    let frames = samples.len() / 2;
    if frames == 0 {
        return;
    }
    let step = (frames / POINTS).clamp(1, STEP);
    let count = (frames / step).min(POINTS);
    let first = frames - count * step;
    let Ok(mut wave) = WAVE.lock() else {
        return;
    };
    wave.copy_within(count.., 0);
    for point in 0..count {
        let frame = first + point * step;
        let (left, right) = (
            i32::from(samples[frame * 2]),
            i32::from(samples[frame * 2 + 1]),
        );
        wave[POINTS - count + point] = i16::try_from((left + right) / 2).unwrap_or(0);
    }
}

/// The trace, oldest point first.
pub fn wave() -> [i16; POINTS] {
    WAVE.lock().map_or([0; POINTS], |wave| *wave)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One test, as the tap is the process's.
    #[test]
    fn the_trace_follows_what_plays_only_while_on() {
        set_on(false);
        feed(&[1000; 4000]);
        assert_eq!(wave(), [0; POINTS], "off, nothing is kept");
        set_on(true);
        // A long chunk fills the trace with its end.
        let mut chunk = vec![0i16; 4000];
        chunk[3998] = 200;
        chunk[3999] = 400;
        feed(&chunk);
        let kept = wave();
        assert_eq!(
            kept[POINTS - 1],
            0,
            "the last point is a step before the end"
        );
        assert!(kept.iter().all(|point| *point == 0));
        feed(&[600, 800].repeat(2000));
        assert_eq!(wave(), [700; POINTS], "both channels, halved");
        // A short one moves the trace along.
        feed(&[100, 100, 100, 100]);
        let kept = wave();
        assert_eq!(kept[POINTS - 2..], [100, 100]);
        assert_eq!(kept[POINTS - 3], 700);
        set_on(false);
        assert_eq!(wave(), [0; POINTS], "flat once off");
    }
}
