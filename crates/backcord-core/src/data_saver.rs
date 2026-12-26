//! Data Saver, one switch in Settings' Performance: while it's on, pictures
//! in messages come smaller and moving ones as stills, a GIF or a video only
//! once it's clicked, nothing is fetched ahead, and calls ask for cameras no
//! taller than [`CAMERA_HEIGHT`]. It only stands over the person's own
//! choices (Original Images, the received quality limit), and changes none
//! of them: off, they're as they were.
//!
//! A stream comes at its streamer's quality whatever its viewer asks, so
//! nothing is asked of those.

#[cfg(not(test))]
static ON: crate::shared::Shared<bool> = crate::shared::Shared::<bool>::new(false);

#[cfg(test)]
thread_local! {
    /// This crate's tests run side by side in one process: each has its own.
    static ON: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Told as Data Saver is switched, for what waits to be fetched ahead and
/// the open channels, and how many times it was.
#[cfg(feature = "discord")]
static SWITCHED: tokio::sync::Notify = tokio::sync::Notify::const_new();
#[cfg(feature = "discord")]
static SWITCHES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The most lines a camera is asked for at.
pub const CAMERA_HEIGHT: u32 = 360;

/// A preview no larger than this comes at its size: it's small already.
#[cfg(feature = "discord")]
const SMALL: u32 = 128;

pub fn set(on: bool) {
    #[cfg(not(test))]
    ON.store(on);
    #[cfg(test)]
    ON.set(on);
    #[cfg(feature = "discord")]
    {
        SWITCHES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        SWITCHED.notify_waiters();
    }
}

#[cfg(not(test))]
pub fn on() -> bool {
    ON.load()
}

#[cfg(test)]
pub fn on() -> bool {
    ON.get()
}

/// How many times Data Saver was switched so far.
#[cfg(feature = "discord")]
pub(crate) fn switches() -> u64 {
    SWITCHES.load(std::sync::atomic::Ordering::SeqCst)
}

/// Waits until Data Saver is switched again after the `seen` times, and says
/// how many it's now. Cancel safe: a switch meanwhile shows in the count.
#[cfg(feature = "discord")]
pub(crate) async fn switched(seen: u64) -> u64 {
    loop {
        let told = SWITCHED.notified();
        tokio::pin!(told);
        // Listening before the look, so none goes by between the two.
        told.as_mut().enable();
        let now = switches();
        if now != seen {
            return now;
        }
        told.await;
    }
}

/// Waits until Data Saver is off: what's fetched ahead goes on from there.
#[cfg(feature = "discord")]
pub(crate) async fn off() {
    loop {
        let went = SWITCHED.notified();
        tokio::pin!(went);
        // Listening before the look, so it can't go off between the two.
        went.as_mut().enable();
        if !on() {
            return;
        }
        went.await;
    }
}

/// The most lines cameras are asked for at, with the person's own limit
/// `own` (0 for none).
#[cfg(any(feature = "discord", test))]
pub(crate) fn camera_height(own: u32) -> u32 {
    match (on(), own) {
        (false, _) => own,
        (true, 0) => CAMERA_HEIGHT,
        (true, own) => own.min(CAMERA_HEIGHT),
    }
}

/// The address of a lighter copy of the preview at `url`: a still at half
/// its width and height, from Discord's media proxy. None for a picture that
/// isn't the proxy's, or a sticker, which is small.
#[cfg(feature = "discord")]
pub(crate) fn lighter(url: &str) -> Option<String> {
    let host = url.strip_prefix("https://")?.split(['/', '?']).next()?;
    let proxied = host == "discordapp.net" || host.ends_with(".discordapp.net");
    if !proxied || backcord_discord::ready::is_sticker(url) {
        return None;
    }
    let side = |name: &str| -> Option<u32> {
        url.split(['?', '&'])
            .find_map(|part| part.strip_prefix(name))?
            .parse()
            .ok()
    };
    let size = side("width=").zip(side("height=")).map(|(width, height)| {
        if width.max(height) <= SMALL {
            (width, height)
        } else {
            (width.div_ceil(2), height.div_ceil(2))
        }
    });
    let path = url.split('?').next().unwrap_or(url);
    // One without a size is the file as it was sent, as a small GIF is.
    if size.is_none() && !path.to_ascii_lowercase().ends_with(".gif") {
        return None;
    }
    Some(crate::chat::still_webp(url, size))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cameras_are_asked_for_smaller_and_the_own_limit_comes_back() {
        assert_eq!(camera_height(0), 0, "off, nothing changes");
        assert_eq!(camera_height(1080), 1080);
        set(true);
        assert_eq!(camera_height(0), CAMERA_HEIGHT);
        assert_eq!(camera_height(1080), CAMERA_HEIGHT);
        assert_eq!(camera_height(144), 144, "a lower one of theirs stays");
        set(false);
        assert_eq!(camera_height(1080), 1080);
    }

    #[cfg(feature = "discord")]
    #[test]
    fn a_preview_comes_as_a_still_at_half_its_size() {
        let proxy = "https://media.discordapp.net/attachments/1/2";
        assert_eq!(
            lighter(&format!(
                "{proxy}/a.png?ex=1&is=2&hm=3&format=webp&quality=lossless&width=550&height=401"
            ))
            .as_deref(),
            Some(
                "https://media.discordapp.net/attachments/1/2/a.png?ex=1&is=2&hm=3&format=webp&width=275&height=201"
            )
        );
        assert_eq!(
            lighter(&format!("{proxy}/a.gif?ex=1&width=400&height=300")).as_deref(),
            Some(
                "https://media.discordapp.net/attachments/1/2/a.gif?ex=1&format=webp&width=200&height=150"
            ),
            "a GIF's first frame"
        );
        assert_eq!(
            lighter(&format!("{proxy}/a.gif?ex=1")).as_deref(),
            Some("https://media.discordapp.net/attachments/1/2/a.gif?ex=1&format=webp"),
            "one that came as it was sent"
        );
        let thumbnail = lighter(&format!("{proxy}/a.jpg?format=webp&width=80&height=80"));
        assert!(thumbnail.is_some_and(|url| url.ends_with("width=80&height=80")));
        assert_eq!(lighter("https://example.org/a.gif"), None);
        assert_eq!(
            lighter("https://media.discordapp.net/stickers/7.gif?size=320"),
            None
        );
    }

    #[cfg(feature = "discord")]
    #[tokio::test]
    async fn a_switch_is_heard_though_nobody_waited_for_it() {
        let within = std::time::Duration::from_secs(5);
        let seen = switches();
        set(true);
        set(false);
        let now = tokio::time::timeout(within, switched(seen))
            .await
            .expect("told of those before it waited");
        assert!(now >= seen + 2);
        let waiting = tokio::spawn(switched(now));
        tokio::task::yield_now().await;
        set(false);
        let later = tokio::time::timeout(within, waiting).await;
        assert!(later.expect("told as it waits").unwrap() > now);
    }

    #[cfg(feature = "discord")]
    #[tokio::test]
    async fn what_is_fetched_ahead_waits_until_its_off() {
        use std::time::Duration;
        off().await;
        set(true);
        let mut waiting = Box::pin(off());
        assert!(
            tokio::time::timeout(Duration::from_millis(20), &mut waiting)
                .await
                .is_err(),
            "held while it's on"
        );
        set(false);
        tokio::time::timeout(Duration::from_secs(5), waiting)
            .await
            .expect("it goes on");
    }
}
