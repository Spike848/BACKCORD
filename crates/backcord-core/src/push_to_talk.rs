//! Push-to-talk: in this input mode a call sends the microphone only while a
//! key is held, and for a short release delay after, rather than when the
//! voice gate hears speech. A push-to-mute key, held, sends nothing in either
//! mode. The desktop watches the keys and calls [`hold`] and [`hold_mute`];
//! Discord's microphone asks [`sending`] each 10 ms block, and a Matrix call
//! waits on [`changed`]. Both read atomics, so a block allocates nothing.
use std::{
    sync::{
        LazyLock,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use tokio::sync::watch;

/// How long the microphone keeps sending after the key comes up unless
/// changed, in milliseconds, as Discord's own default.
pub const DEFAULT_RELEASE_DELAY: u32 = 20;
/// The longest release delay Discord's slider offers, in milliseconds.
pub const MOST_RELEASE_DELAY: u32 = 2000;

static ON: AtomicBool = AtomicBool::new(false);
/// The call's channel denies Use Voice Activity, so push to talk is required
/// there, as Discord's client makes it.
static REQUIRED: AtomicBool = AtomicBool::new(false);
/// No Push To Talk: a channel's requirement is ignored and voice activation
/// still works there.
static IGNORE_REQUIRED: AtomicBool = AtomicBool::new(true);
static HELD: AtomicBool = AtomicBool::new(false);
/// Push to Talk (Priority)'s keys, held: they talk as [`HELD`]'s do.
static HELD_PRIORITY: AtomicBool = AtomicBool::new(false);
static MUTING: AtomicBool = AtomicBool::new(false);
static DELAY: AtomicU32 = AtomicU32::new(DEFAULT_RELEASE_DELAY);
/// When the key last came up, and last went down, in milliseconds since
/// [`START`]. [`NEVER`] until a key comes up, and after one held past the
/// time limit: the release delay sends nothing then.
static RELEASED: AtomicU64 = AtomicU64::new(NEVER);
const NEVER: u64 = u64::MAX;
static PRESSED: AtomicU64 = AtomicU64::new(0);
/// Hardening's push-to-talk time limit, in seconds: held longer, the key
/// sends no more until it comes up and goes down again.
static LIMIT: AtomicU32 = AtomicU32::new(DEFAULT_LIMIT);
/// The time limit unless changed, and the shortest and longest offered,
/// in seconds.
pub const DEFAULT_LIMIT: u32 = 60;
pub const FEWEST_LIMIT: u32 = 5;
pub const MOST_LIMIT: u32 = 600;
static START: LazyLock<Instant> = LazyLock::new(Instant::now);
/// Ticks whenever the mode or the key changes, for a call that waits on it.
static CHANGES: LazyLock<watch::Sender<()>> = LazyLock::new(|| watch::channel(()).0);

/// Chooses push-to-talk, or voice activation, for every call; a call going on
/// switches at once.
pub fn set_on(on: bool) {
    if ON.swap(on, Ordering::Relaxed) != on {
        CHANGES.send_replace(());
    }
}

/// Whether calls are in push-to-talk: chosen, or required by the call's
/// channel unless No Push To Talk ignores that.
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
        || (REQUIRED.load(Ordering::Relaxed) && !IGNORE_REQUIRED.load(Ordering::Relaxed))
}

/// Notes whether the call's channel requires push to talk.
pub fn set_required(required: bool) {
    if REQUIRED.swap(required, Ordering::Relaxed) != required {
        CHANGES.send_replace(());
    }
}

/// No Push To Talk: whether a channel's requirement is ignored.
pub fn set_ignore_required(ignore: bool) {
    if IGNORE_REQUIRED.swap(ignore, Ordering::Relaxed) != ignore {
        CHANGES.send_replace(());
    }
}

/// While a call holds it, its channel's requirement stands; dropped as the
/// call ends, it no longer does.
#[derive(Default)]
pub struct Required;

impl Drop for Required {
    fn drop(&mut self) {
        set_required(false);
    }
}

/// Sets how long the microphone keeps sending after the key comes up, in
/// milliseconds, up to [`MOST_RELEASE_DELAY`].
pub fn set_release_delay(milliseconds: u32) {
    DELAY.store(milliseconds.min(MOST_RELEASE_DELAY), Ordering::Relaxed);
}

fn release_delay() -> Duration {
    Duration::from_millis(DELAY.load(Ordering::Relaxed).into())
}

/// The key went down or came up. Repeats change nothing.
pub fn hold(held: bool) {
    hold_key(&HELD, held);
}

/// Push to Talk (Priority)'s keys went down or came up: they talk as push
/// to talk's do, and while they hold the call sends with Priority Speaker
/// where the channel allows it, lowering the others.
pub fn hold_priority(held: bool) {
    hold_key(&HELD_PRIORITY, held);
    #[cfg(feature = "discord")]
    backcord_discord::priority::want_talk(held);
}

/// Voice Activity Priority's keys went down or came up: while they hold,
/// what voice activity sends goes with Priority Speaker where the channel
/// allows it.
pub fn hold_voice_priority(held: bool) {
    #[cfg(feature = "discord")]
    backcord_discord::priority::want_voice(held);
    #[cfg(not(feature = "discord"))]
    let _ = held;
}

/// One push-to-talk key, of either kind, went down or came up; the release
/// delay starts as the last comes up, the time limit as the first goes down.
fn hold_key(key: &AtomicBool, held: bool) {
    let before = down();
    hold_key_at(key, held, START.elapsed().as_millis() as u64);
    // A push-to-mute key held keeps talking quiet.
    if on() && down() != before && !muting() {
        crate::sounds::talk(!before);
    }
}

/// [`hold_key`] at `now`, in milliseconds since [`START`].
fn hold_key_at(key: &AtomicBool, held: bool, now: u64) {
    let before = down();
    if key.swap(held, Ordering::Relaxed) == held {
        return;
    }
    if before && !down() {
        // Held past the time limit, it had stopped talking: coming up
        // doesn't open the microphone again for the delay.
        let held_for = now.saturating_sub(PRESSED.load(Ordering::Relaxed));
        let talked = within_limit(Duration::from_millis(held_for), limit());
        RELEASED.store(if talked { now } else { NEVER }, Ordering::Relaxed);
    }
    if !before && down() {
        PRESSED.store(now, Ordering::Relaxed);
    }
    CHANGES.send_replace(());
}

/// Sets the push-to-talk time limit, in seconds, from [`FEWEST_LIMIT`] to
/// [`MOST_LIMIT`].
pub fn set_limit(seconds: u32) {
    LIMIT.store(seconds.clamp(FEWEST_LIMIT, MOST_LIMIT), Ordering::Relaxed);
    CHANGES.send_replace(());
}

fn limit() -> Duration {
    Duration::from_secs(LIMIT.load(Ordering::Relaxed).into())
}

/// Whether a push-to-talk key, of either kind, is down now.
fn down() -> bool {
    HELD.load(Ordering::Relaxed) || HELD_PRIORITY.load(Ordering::Relaxed)
}

/// Whether a key held `for` this long still talks, within `limit`.
fn within_limit(held_for: Duration, limit: Duration) -> bool {
    held_for < limit
}

/// Whether a push-to-talk key, of either kind, is down now and talks: held
/// past the time limit, it doesn't until it comes up and goes down again.
pub fn held() -> bool {
    down() && within_limit(held_for(), limit())
}

/// How long since a push-to-talk key last went down.
fn held_for() -> Duration {
    let pressed = Duration::from_millis(PRESSED.load(Ordering::Relaxed));
    START.elapsed().saturating_sub(pressed)
}

/// A push-to-mute key went down or came up. While one is held the microphone
/// sends nothing, in push-to-talk or voice activation, as Discord's Push to
/// Mute; it comes back with no release delay.
pub fn hold_mute(held: bool) {
    if MUTING.swap(held, Ordering::Relaxed) != held {
        CHANGES.send_replace(());
    }
}

/// Whether a push-to-mute key is down now.
pub fn muting() -> bool {
    MUTING.load(Ordering::Relaxed)
}

/// Whether the microphone sends now: no push-to-mute key is held, and the
/// push-to-talk key is down, or came up less than the release delay ago.
/// Outside push-to-talk the voice gate decides when nothing mutes it.
pub fn sending() -> bool {
    if muting() {
        return false;
    }
    if !on() {
        return true;
    }
    transmits(held(), since_released(), release_delay())
}

/// How long ago the key came up; [`Duration::MAX`] if it never did since
/// it last talked.
fn since_released() -> Duration {
    match RELEASED.load(Ordering::Relaxed) {
        NEVER => Duration::MAX,
        released => START
            .elapsed()
            .saturating_sub(Duration::from_millis(released)),
    }
}

/// Whether to send with the key `held`, or released `since` ago.
fn transmits(held: bool, since: Duration, delay: Duration) -> bool {
    held || since < delay
}

/// A receiver that sees each change of mode or keys from now on.
pub fn changes() -> watch::Receiver<()> {
    CHANGES.subscribe()
}

/// Waits until [`sending`] may have changed: the mode or the key changed, or
/// the release delay ran out.
pub async fn changed(changes: &mut watch::Receiver<()>) {
    let on = on();
    let left = if on && !down() {
        release_delay().checked_sub(since_released())
    } else if on && held() {
        // The time limit runs out while the key is down.
        limit().checked_sub(held_for())
    } else {
        None
    };
    match left {
        Some(left) => {
            tokio::select! {
                _ = changes.changed() => {}
                () = tokio::time::sleep(left) => {}
            }
        }
        None => {
            // The sender is static, so this never ends with an error.
            let _ = changes.changed().await;
        }
    }
}

/// Push-to-talk for Discord's microphone, block by block: whether each 10 ms
/// block is sent. It counts blocks rather than reading the clock, so the
/// release delay is in the microphone's own time.
#[cfg(feature = "discord")]
#[derive(Default)]
pub(crate) struct Talk {
    /// Blocks still to send after the key came up.
    left: u32,
}

#[cfg(feature = "discord")]
impl Talk {
    /// One 10 ms block with the key `held` or not; whether to send it.
    pub(crate) fn block(&mut self, held: bool, delay_ms: u32) -> bool {
        if held {
            // The block the key comes up in counts toward the delay.
            self.left = delay_ms.div_ceil(10);
            return true;
        }
        if self.left == 0 {
            return false;
        }
        self.left -= 1;
        true
    }
}

/// The release delay in milliseconds, for [`Talk`].
#[cfg(feature = "discord")]
pub(crate) fn release_delay_ms() -> u32 {
    DELAY.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(feature = "discord")]
    fn holding_past_the_time_limit_stops_talking() {
        let limit = Duration::from_secs(DEFAULT_LIMIT.into());
        assert!(within_limit(Duration::ZERO, limit));
        assert!(within_limit(limit - Duration::from_millis(1), limit));
        assert!(!within_limit(limit, limit));
        assert!(!within_limit(Duration::from_secs(600), limit));
    }

    #[test]
    fn the_time_limit_stays_within_its_bounds() {
        let _keys = KEYS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        set_limit(1);
        assert_eq!(limit(), Duration::from_secs(FEWEST_LIMIT.into()));
        set_limit(100_000);
        assert_eq!(limit(), Duration::from_secs(MOST_LIMIT.into()));
        set_limit(DEFAULT_LIMIT);
        assert_eq!(limit(), Duration::from_secs(60));
    }

    #[test]
    #[cfg(feature = "discord")]
    fn the_key_sends_while_held_and_for_the_delay_after() {
        let mut talk = Talk::default();
        assert!(!talk.block(false, 200), "nothing before the key");
        for _ in 0..5 {
            assert!(talk.block(true, 200));
        }
        // 200 ms is 20 more blocks after the key comes up, then silence.
        for index in 0..20 {
            assert!(talk.block(false, 200), "{index}");
        }
        assert!(!talk.block(false, 200));
        assert!(!talk.block(false, 200));
    }

    #[test]
    #[cfg(feature = "discord")]
    fn pressing_again_in_the_delay_keeps_sending_and_starts_it_over() {
        let mut talk = Talk::default();
        talk.block(true, 100);
        for _ in 0..7 {
            assert!(talk.block(false, 100));
        }
        assert!(talk.block(true, 100));
        for index in 0..10 {
            assert!(talk.block(false, 100), "{index}");
        }
        assert!(!talk.block(false, 100));
    }

    #[test]
    #[cfg(feature = "discord")]
    fn no_delay_stops_with_the_key_and_a_part_block_rounds_up() {
        let mut talk = Talk::default();
        assert!(talk.block(true, 0));
        assert!(!talk.block(false, 0));
        talk.block(true, 25);
        assert_eq!(
            (0..4).filter(|_| talk.block(false, 25)).count(),
            3,
            "25 ms is three blocks"
        );
    }

    /// The tests that set the process-wide keys, one at a time.
    static KEYS: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn push_to_mute_stops_sending_in_either_mode() {
        let _keys = KEYS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        hold_mute(false);
        set_on(false);
        assert!(sending());
        let mut changes = changes();
        changes.mark_unchanged();
        hold_mute(true);
        assert!(changes.has_changed().unwrap(), "a call hears it at once");
        assert!(!sending(), "voice activity");
        set_on(true);
        hold(true);
        assert!(!sending(), "push to talk with its key held too");
        hold_mute(false);
        assert!(sending());
        hold(false);
        set_on(false);
    }

    #[test]
    fn priority_talks_as_push_to_talk_and_both_hold_until_both_are_up() {
        let _keys = KEYS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        hold_mute(false);
        set_on(true);
        set_release_delay(0);
        assert!(!sending());
        hold_priority(true);
        assert!(held() && sending(), "Push to Talk (Priority) talks");
        hold(true);
        hold_priority(false);
        assert!(held() && sending(), "the other key still holds");
        hold(false);
        assert!(!held());
        assert!(!sending());
        set_release_delay(DEFAULT_RELEASE_DELAY);
        set_on(false);
    }

    #[test]
    fn no_release_delay_before_any_key_or_after_one_held_past_the_limit() {
        let _keys = KEYS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        hold_mute(false);
        set_on(true);
        set_release_delay(MOST_RELEASE_DELAY);
        set_limit(DEFAULT_LIMIT);
        RELEASED.store(NEVER, Ordering::Relaxed);
        assert!(!sending(), "no key has come up yet");
        let limit_ms = u64::from(DEFAULT_LIMIT) * 1000;
        hold_key_at(&HELD, true, 0);
        hold_key_at(&HELD, false, limit_ms + 1);
        assert_eq!(RELEASED.load(Ordering::Relaxed), NEVER);
        assert!(!sending(), "held past the limit, it stays closed");
        hold_key_at(&HELD, true, limit_ms + 2);
        hold_key_at(&HELD, false, limit_ms + 3);
        assert_eq!(RELEASED.load(Ordering::Relaxed), limit_ms + 3);
        set_release_delay(DEFAULT_RELEASE_DELAY);
        set_on(false);
    }

    #[test]
    fn the_clock_sends_while_held_and_within_the_delay() {
        let delay = Duration::from_millis(20);
        assert!(transmits(true, Duration::ZERO, delay));
        assert!(transmits(true, Duration::from_secs(5), delay));
        assert!(transmits(false, Duration::from_millis(19), delay));
        assert!(!transmits(false, delay, delay));
        assert!(!transmits(false, Duration::from_millis(5), Duration::ZERO));
    }
}
