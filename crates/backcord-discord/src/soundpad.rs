//! SoundPad, in Extra Features: a sound file played into the call through
//! the microphone, as if spoken, mixed with what the microphone hears.
//! The samples wait here, 48 kHz interleaved stereo, and the call takes 20 ms
//! of them with each frame it sends (`mix`). Only a call whose microphone
//! is sending, so not muted, takes them.

use std::{collections::VecDeque, sync::Mutex};

/// What's left to play, interleaved stereo.
static QUEUE: Mutex<VecDeque<f32>> = Mutex::new(VecDeque::new());
/// The longest sound that waits: two minutes.
const LONGEST: usize = 48_000 * 2 * 120;

fn queue() -> std::sync::MutexGuard<'static, VecDeque<f32>> {
    QUEUE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Plays these samples, at `volume`, in place of any still playing.
pub fn play(samples: &[i16], volume: f32) {
    let mut queue = queue();
    queue.clear();
    queue.extend(
        samples
            .iter()
            .take(LONGEST)
            .map(|sample| f32::from(*sample) / 32768.0 * volume),
    );
}

/// Stops what plays.
pub fn stop() {
    queue().clear();
}

/// Whether a sound is playing.
pub fn playing() -> bool {
    !queue().is_empty()
}

/// Puts the next frame of the sound in `pcm` (interleaved stereo), added to
/// what's there when `mixed`, in its place otherwise; the end of a sound
/// fills out with silence. Says whether there was any sound.
pub fn mix(pcm: &mut [f32], mixed: bool) -> bool {
    let mut queue = queue();
    if queue.is_empty() {
        return false;
    }
    let take = pcm.len().min(queue.len());
    for (index, out) in pcm.iter_mut().enumerate() {
        let sound = if index < take {
            queue.pop_front().unwrap_or(0.0)
        } else {
            0.0
        };
        *out = if mixed {
            (*out + sound).clamp(-1.0, 1.0)
        } else {
            sound
        };
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sound_goes_frame_by_frame_mixed_or_alone() {
        play(&[16384; 6], 1.0);
        let mut pcm = [0.25; 4];
        assert!(mix(&mut pcm, true));
        assert_eq!(pcm, [0.75; 4]);
        let mut pcm = [0.25; 4];
        assert!(mix(&mut pcm, false));
        assert_eq!(pcm, [0.5, 0.5, 0.0, 0.0]);
        assert!(!mix(&mut pcm, false));
        assert!(!playing());
    }
}
