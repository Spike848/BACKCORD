//! Message Peek: the DM list shows each DM's latest message under its
//! name. Discord's READY says only each DM's latest message id, so the
//! text comes from the messages the gateway brings, and for the latest DMs
//! with none known yet, from one message each asked for as the list
//! shows; see `service::tracker::Tracker::peeks_wanted`.

#[cfg(not(test))]
static ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

// Each test has its own, as tests run side by side.
#[cfg(test)]
thread_local! {
    static ON: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Turns Message Peek on or off.
pub fn set_on(on: bool) {
    #[cfg(not(test))]
    ON.store(on, std::sync::atomic::Ordering::Relaxed);
    #[cfg(test)]
    ON.set(on);
}

/// Whether DMs keep their latest message to show.
#[cfg(not(test))]
pub fn on() -> bool {
    ON.load(std::sync::atomic::Ordering::Relaxed)
}

#[cfg(test)]
pub fn on() -> bool {
    ON.get()
}

/// How many of the latest DMs, at most, have their latest message asked
/// for, one each: those the list shows first. Others show theirs once a
/// message comes.
pub const ASKED: usize = 15;

/// The most of a DM's latest message kept for its peek, in characters:
/// the row shows one line of it.
pub const KEPT: usize = 120;

/// `text` cut to [`KEPT`] characters.
pub fn kept(mut text: String) -> String {
    if let Some((at, _)) = text.char_indices().nth(KEPT) {
        text.truncate(at);
        text.push('…');
    }
    text
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_long_message_is_kept_short() {
        assert_eq!(super::kept("short".into()), "short");
        let long = "é".repeat(super::KEPT + 5);
        let kept = super::kept(long);
        assert_eq!(kept.chars().count(), super::KEPT + 1);
        assert!(kept.ends_with('…'));
    }
}
