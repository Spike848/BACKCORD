//! Twitch Emotes' pictures: the three services' CDNs, which BACKCORD may
//! download an emote from while the plug-in is on. Nothing of Discord's is
//! sent with a file's request.

use std::sync::atomic::{AtomicBool, Ordering};

static ALLOWED: AtomicBool = AtomicBool::new(false);

/// Lets emotes' pictures be downloaded, or not, as the plug-in turns.
pub fn allow(on: bool) {
    ALLOWED.store(on, Ordering::Relaxed);
}

/// Whether `url` is on 7TV's, BetterTTV's or FrankerFaceZ's CDN.
pub fn emote_host(url: &str) -> bool {
    url.strip_prefix("https://")
        .and_then(|rest| rest.split_once('/'))
        .is_some_and(|(host, _)| {
            matches!(
                host,
                "cdn.7tv.app" | "cdn.betterttv.net" | "cdn.frankerfacez.com"
            )
        })
}

/// Whether `url` is an emote's picture BACKCORD may download now.
pub fn picture_allowed(url: &str) -> bool {
    ALLOWED.load(Ordering::Relaxed) && emote_host(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_three_cdns_are_emote_hosts() {
        assert!(emote_host("https://cdn.7tv.app/emote/01A/2x.webp"));
        assert!(emote_host("https://cdn.betterttv.net/emote/54fa/2x.webp"));
        assert!(emote_host("https://cdn.frankerfacez.com/emote/9/2"));
        assert!(!emote_host("https://cdn.7tv.app.evil.example/emote/1"));
        assert!(!emote_host("http://cdn.7tv.app/emote/1"));
        assert!(!emote_host("https://example.com/cdn.7tv.app/"));
    }
}
