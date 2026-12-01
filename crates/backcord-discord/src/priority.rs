//! Priority Speaker, as Discord's: while Push to Talk (Priority) or Voice
//! Activity Priority holds, and the call's channel gives this account the
//! Priority Speaker permission, its microphone goes out with op 5's
//! priority flag, and everyone else in the call who isn't sending with
//! priority too is turned down, here as in other clients. Others sending
//! with the flag turn down the rest the same way here. Process-wide
//! atomics, as the call's threads read them every frame.

use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};

/// Op 5's speaking flag for a voice sent with priority.
pub const FLAG: u64 = 4;
/// How loud the others play while someone speaks with priority: about
/// 12 dB down.
pub const DUCK: f32 = 0.25;

static TALK: AtomicBool = AtomicBool::new(false);
static VOICE: AtomicBool = AtomicBool::new(false);
static ALLOWED: AtomicBool = AtomicBool::new(false);
/// The microphone is going out with the flag now.
static TRANSMITTING: AtomicBool = AtomicBool::new(false);
/// Others whose op 5 last carried the flag, by Discord user id.
static SPEAKERS: Mutex<Vec<u64>> = Mutex::new(Vec::new());

fn speakers() -> std::sync::MutexGuard<'static, Vec<u64>> {
    SPEAKERS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Push to Talk (Priority)'s keys held, or let go.
pub fn want_talk(held: bool) {
    TALK.store(held, Ordering::Relaxed);
}

/// Voice Activity Priority's keys held, or let go.
pub fn want_voice(held: bool) {
    VOICE.store(held, Ordering::Relaxed);
}

/// Whether the call's channel gives this account Priority Speaker.
pub fn set_allowed(allowed: bool) {
    ALLOWED.store(allowed, Ordering::Relaxed);
}

/// Whether the microphone, as it sends, carries the priority flag.
pub fn sending() -> bool {
    ALLOWED.load(Ordering::Relaxed)
        && (TALK.load(Ordering::Relaxed) || VOICE.load(Ordering::Relaxed))
}

/// The microphone went out with the flag, or stopped.
pub(crate) fn set_transmitting(on: bool) {
    TRANSMITTING.store(on, Ordering::Relaxed);
}

/// Whether this account is speaking with priority now.
pub fn transmitting() -> bool {
    TRANSMITTING.load(Ordering::Relaxed)
}

/// Someone's op 5, with its speaking flags.
pub(crate) fn heard(user: u64, flags: u64) {
    let mut speakers = speakers();
    let at = speakers.iter().position(|&found| found == user);
    match (flags & FLAG != 0, at) {
        (true, None) => speakers.push(user),
        (false, Some(at)) => {
            speakers.swap_remove(at);
        }
        _ => {}
    }
}

/// Whether `user` sends with priority.
pub fn is_priority(user: u64) -> bool {
    speakers().contains(&user)
}

/// The call ended: nobody speaks with priority.
pub(crate) fn clear() {
    speakers().clear();
    set_transmitting(false);
}

/// How loud `user` plays while `ducking` (someone speaks with priority):
/// [`DUCK`] unless they send with priority too.
pub fn duck(user: u64, ducking: bool) -> f32 {
    if ducking && !is_priority(user) {
        DUCK
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_flag_marks_a_priority_speaker_who_ducks_the_others() {
        heard(901, 1 | FLAG);
        heard(902, 1);
        assert!(is_priority(901));
        assert!(!is_priority(902));
        assert_eq!(duck(902, true), DUCK);
        assert_eq!(duck(901, true), 1.0, "priority isn't ducked");
        assert_eq!(duck(902, false), 1.0);
        heard(901, 0);
        assert!(!is_priority(901), "speaking stopped");
    }

    #[test]
    fn priority_goes_out_only_where_the_channel_allows_it() {
        want_talk(true);
        set_allowed(false);
        assert!(!sending());
        set_allowed(true);
        assert!(sending());
        want_talk(false);
        assert!(!sending());
        set_allowed(false);
    }
}
