//! SoundPad, in Extra Features: a sound file played into the call through
//! the microphone, as if spoken, mixed with what the microphone hears.
//! The samples wait here, 48 kHz interleaved stereo, and the call takes 20 ms
//! of them with each frame it sends (`mix`). Only a call whose microphone
//! is sending, so not muted, takes them.
//!
//! Parla con Loquendo's speech waits apart (`speak`): one sentence after
//! another rather than in place of the last, and the call takes it even
//! while the voice gate is closed (`mix_spoken`), as if pushing to talk.

use std::{collections::VecDeque, sync::Mutex};

/// What's left to play, interleaved stereo.
static QUEUE: Mutex<VecDeque<f32>> = Mutex::new(VecDeque::new());
/// Parla con Loquendo's speech still to go, interleaved stereo.
static SPOKEN: Mutex<VecDeque<f32>> = Mutex::new(VecDeque::new());
/// The longest sound that waits: two minutes.
const LONGEST: usize = 48_000 * 2 * 120;

/// Held by the tests that play, as what plays is the process's.
#[cfg(test)]
pub(crate) fn testing() -> std::sync::MutexGuard<'static, ()> {
    static TESTING: Mutex<()> = Mutex::new(());
    TESTING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn queue() -> std::sync::MutexGuard<'static, VecDeque<f32>> {
    QUEUE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn spoken() -> std::sync::MutexGuard<'static, VecDeque<f32>> {
    SPOKEN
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

/// Says these samples into the call at `volume`, after any speech still
/// waiting, up to two minutes of it.
pub fn speak(samples: &[i16], volume: f32) {
    let mut spoken = spoken();
    let room = LONGEST.saturating_sub(spoken.len());
    spoken.extend(
        samples
            .iter()
            .take(room)
            .map(|sample| f32::from(*sample) / 32768.0 * volume),
    );
}

/// Stops the speech, and what waits of it.
pub fn stop_speaking() {
    spoken().clear();
}

/// Whether speech is going into the call.
pub fn speaking() -> bool {
    !spoken().is_empty()
}

/// Puts the next frame of the sound in `pcm` (interleaved stereo), added to
/// what's there when `mixed`, in its place otherwise; the end of a sound
/// fills out with silence. Says whether there was any sound.
pub fn mix(pcm: &mut [f32], mixed: bool) -> bool {
    mix_from(&mut queue(), pcm, mixed)
}

/// As [`mix`], with the speech.
pub fn mix_spoken(pcm: &mut [f32], mixed: bool) -> bool {
    mix_from(&mut spoken(), pcm, mixed)
}

fn mix_from(queue: &mut VecDeque<f32>, pcm: &mut [f32], mixed: bool) -> bool {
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
        let _testing = testing();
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

    #[test]
    fn speech_waits_after_speech_and_stops() {
        let _testing = testing();
        speak(&[16384; 2], 1.0);
        speak(&[-16384; 2], 0.5);
        assert!(speaking());
        let mut pcm = [0.0; 4];
        assert!(mix_spoken(&mut pcm, false));
        assert_eq!(pcm, [0.5, 0.5, -0.25, -0.25]);
        assert!(!speaking());
        speak(&[16384; 8], 1.0);
        stop_speaking();
        assert!(!mix_spoken(&mut pcm, true));
    }
}
