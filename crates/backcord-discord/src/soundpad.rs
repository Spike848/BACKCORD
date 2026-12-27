//! SoundPad, in Extra Features: a sound file played into the call through
//! the microphone, as if spoken, mixed with what the microphone hears.
//! The samples wait here, 48 kHz interleaved stereo, and the call takes 20 ms
//! of them with each frame it sends (`mix`). Only a call whose microphone
//! is sending, so not muted, takes them.
//!
//! Parla con Loquendo's speech waits apart (`speak`): one sentence after
//! another rather than in place of the last, and the call takes it even
//! while the voice gate is closed (`take_spoken`), as if pushing to talk,
//! adding it after the microphone's own effects (`add_spoken`): it's
//! clean already, and widening a synthetic voice only makes it phasey.

use std::{
    collections::VecDeque,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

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

/// Counts each sound that plays and each stop, so whoever plays a sound here
/// too knows when to end it ([`over`]).
static TURN: AtomicU64 = AtomicU64::new(0);

/// The call's account is muted or deafened, so SoundPad starts nothing.
static MUTED: AtomicBool = AtomicBool::new(false);

/// Says whether the call's account is muted or deafened now; outside a
/// call it isn't.
pub fn set_muted(muted: bool) {
    MUTED.store(muted, Ordering::Relaxed);
}

/// A call is connected, whose microphone takes what plays.
static CALLING: AtomicBool = AtomicBool::new(false);

/// Says whether a call that takes what plays is connected.
pub fn set_calling(calling: bool) {
    CALLING.store(calling, Ordering::Relaxed);
}

/// The sound of `turn` was played here to its end: outside a call nothing
/// takes it, so its tens of MB aren't kept until the next sound.
pub fn played_here(turn: u64) {
    let mut queue = queue();
    if !CALLING.load(Ordering::Relaxed) && !over(turn) {
        *queue = VecDeque::new();
    }
}

/// Whether the call's account is muted or deafened.
pub fn muted() -> bool {
    MUTED.load(Ordering::Relaxed)
}

/// Stops what plays and gives the next sound its turn, before it's read and
/// decoded: stopped meanwhile, [`play`] leaves it out.
pub fn begin() -> u64 {
    let mut queue = queue();
    // Its memory goes too: a long sound takes tens of MB.
    *queue = VecDeque::new();
    // Under the lock, so the turns go in the sounds' order.
    TURN.fetch_add(1, Ordering::Relaxed) + 1
}

/// As [`begin`], unless the call's account is muted or deafened: nothing of
/// it goes into the call then, and what plays goes on.
pub fn begin_unmuted() -> Option<u64> {
    (!muted()).then(begin)
}

/// Plays these samples, at `volume`, on the `turn` [`begin`] gave; false,
/// playing nothing, when that's [`over`] already.
pub fn play(turn: u64, samples: &[i16], volume: f32) -> bool {
    let mut queue = queue();
    if over(turn) {
        return false;
    }
    queue.clear();
    queue.extend(
        samples
            .iter()
            .take(LONGEST)
            .map(|sample| f32::from(*sample) / 32768.0 * volume),
    );
    true
}

/// Stops what plays, and what's still being read to play.
pub fn stop() {
    begin();
}

/// Whether the sound of `turn` was stopped, or another plays in its place.
pub fn over(turn: u64) -> bool {
    TURN.load(Ordering::Relaxed) != turn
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
    *spoken() = VecDeque::new();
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

/// Puts the next frame of the speech in `speech` (interleaved stereo),
/// silence past its end or with none; says whether there was any. Frames
/// follow one another with nothing dropped or doubled between them.
pub fn take_spoken(speech: &mut [f32]) -> bool {
    let spoke = mix_from(&mut spoken(), speech, false);
    if !spoke {
        speech.fill(0.0);
    }
    spoke
}

/// Adds a frame of `speech` over the call's frame in `pcm`, limited softly.
pub fn add_spoken(pcm: &mut [f32], speech: &[f32]) {
    for (out, spoken) in pcm.iter_mut().zip(speech) {
        *out = crate::spatial::soft_limit(*out + spoken);
    }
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
            crate::spatial::soft_limit(*out + sound)
        } else {
            sound
        };
    }
    // Over: a long sound's tens of MB aren't kept until the next.
    if queue.is_empty() {
        *queue = VecDeque::new();
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sound_goes_frame_by_frame_mixed_or_alone() {
        let _testing = testing();
        assert!(play(begin(), &[16384; 6], 1.0));
        let mut pcm = [0.25; 4];
        assert!(mix(&mut pcm, true));
        assert_eq!(pcm, [0.75; 4]);
        let mut pcm = [0.25; 4];
        assert!(mix(&mut pcm, false));
        assert_eq!(pcm, [0.5, 0.5, 0.0, 0.0]);
        assert_eq!(queue().capacity(), 0, "its memory goes with it");
        assert!(!mix(&mut pcm, false));
        assert!(!playing());
    }

    #[test]
    fn a_sound_is_over_once_stopped_or_replaced() {
        let _testing = testing();
        let first = begin();
        assert!(play(first, &[16384; 2], 1.0) && !over(first));
        let second = begin();
        assert!(over(first) && !over(second));
        // Stopped while it was still being decoded, it never plays.
        stop();
        assert!(over(second) && !play(second, &[16384; 2], 1.0));
        assert!(!playing());
    }

    #[test]
    fn muted_no_sound_gets_a_turn() {
        let _testing = testing();
        let before = begin();
        set_muted(true);
        let turn = begin_unmuted();
        set_muted(false);
        assert_eq!(turn, None);
        assert!(!over(before));
        assert!(begin_unmuted().is_some() && over(before));
    }

    #[test]
    fn a_sound_played_outside_a_call_is_let_go_of() {
        let _testing = testing();
        set_calling(true);
        let turn = begin();
        assert!(play(turn, &[16384; 4], 1.0));
        played_here(turn);
        assert!(playing(), "the call takes the rest");
        set_calling(false);
        played_here(turn - 1);
        assert!(playing(), "an earlier sound's end");
        played_here(turn);
        assert!(!playing());
    }

    #[test]
    fn speech_waits_after_speech_and_stops() {
        let _testing = testing();
        speak(&[16384; 2], 1.0);
        speak(&[-16384; 2], 0.5);
        assert!(speaking());
        let mut pcm = [0.0; 4];
        assert!(take_spoken(&mut pcm));
        assert_eq!(pcm, [0.5, 0.5, -0.25, -0.25]);
        assert!(!speaking());
        speak(&[16384; 8], 1.0);
        stop_speaking();
        assert!(!take_spoken(&mut pcm));
        assert_eq!(pcm, [0.0; 4]);
    }

    #[test]
    fn speech_goes_out_in_whole_frames_with_no_gaps() {
        let _testing = testing();
        stop_speaking();
        // Five frames and a bit of a ramp: what comes out, frame after
        // frame, is the ramp itself and then silence.
        let said: Vec<i16> = (0..960 * 2 * 5 + 300)
            .map(|at| (at % 30_000) as i16)
            .collect();
        speak(&said, 1.0);
        let mut heard = Vec::new();
        let mut frame = vec![0.0; 960 * 2];
        while take_spoken(&mut frame) {
            heard.extend_from_slice(&frame);
        }
        assert_eq!(heard.len(), 960 * 2 * 6);
        for (heard, said) in heard.iter().zip(&said) {
            assert_eq!(*heard, f32::from(*said) / 32768.0);
        }
        assert!(heard[said.len()..].iter().all(|sample| *sample == 0.0));
    }

    #[test]
    fn loud_sums_are_limited_softly() {
        let _testing = testing();
        stop_speaking();
        // Quiet ones add as they are; loud ones bend under 1, never cut.
        let mut pcm = [0.25, -0.25, 0.9, -0.9];
        add_spoken(&mut pcm, &[0.25, -0.25, 0.9, -0.9]);
        assert_eq!(pcm[..2], [0.5, -0.5]);
        assert!(pcm[2] < 1.0 && pcm[2] > 0.95 && pcm[3] == -pcm[2]);
        let mut louder = [0.9];
        add_spoken(&mut louder, &[0.5]);
        assert!(louder[0] < pcm[2], "1.4 bends under 1.8");
    }
}
