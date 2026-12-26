//! How many bytes this process downloaded, for Settings' Performance to show:
//! pictures and files, Discord's answers, the gateway's events as they come
//! compressed, and the calls' and streams' media ([`crate::traffic`]). An
//! answer counts by its length once unpacked, so the sum is a little over
//! what went through the wire. Only counted here, never sent anywhere.

use std::sync::atomic::{AtomicU64, Ordering};

static CAME: AtomicU64 = AtomicU64::new(0);

/// `bytes` more came, over HTTP or the gateway, or to a stream's worker,
/// which is a process of its own.
pub fn came(bytes: u64) {
    CAME.fetch_add(bytes, Ordering::Relaxed);
}

/// What came since BACKCORD started.
pub fn session() -> u64 {
    CAME.load(Ordering::Relaxed)
        .saturating_add(crate::traffic::totals().received)
}

#[cfg(test)]
mod tests {
    #[test]
    fn what_came_adds_up() {
        let before = super::session();
        super::came(3 << 40);
        // Other tests may count theirs meanwhile.
        assert!(super::session() >= before + (3 << 40));
    }
}
