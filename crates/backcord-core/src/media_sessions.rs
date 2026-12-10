//! SoundCloud Rich Presence's ears: what the SoundCloud app plays on this
//! PC, or with browsers counted what a browser plays, as Windows' media
//! controls tell of it, handed to `backcord_discord::media_presence`. Read
//! every two seconds on a thread of its own while the plug-in is on;
//! nothing elsewhere, where there are no such controls.

use std::sync::atomic::{AtomicBool, Ordering};

use backcord_discord::media_presence::set_local;

/// Whether it's watched: the reading thread sleeps while it isn't.
static WANTED: crate::wanted::Wanted = crate::wanted::Wanted::new();
static BROWSERS: AtomicBool = AtomicBool::new(false);
static STARTED: AtomicBool = AtomicBool::new(false);

/// Watches SoundCloud while `on`, counting browsers' players as `browsers`
/// says; off, what played is forgotten.
pub fn watch(on: bool, browsers: bool) {
    BROWSERS.store(browsers, Ordering::Relaxed);
    WANTED.set(on);
    if !on {
        set_local(None);
        return;
    }
    if cfg!(windows) && !STARTED.swap(true, Ordering::Relaxed) {
        let started = std::thread::Builder::new()
            .name("backcord-soundcloud".into())
            .spawn(imp::run);
        if started.is_err() {
            STARTED.store(false, Ordering::Relaxed);
        }
    }
}

/// Whether the player Windows names `app` (its AppUserModelID) counts: the
/// SoundCloud app's, or with `browsers` a browser's.
pub fn counts(app: &str, browsers: bool) -> bool {
    let app = app.to_lowercase();
    if app.contains("soundcloud") {
        return true;
    }
    // Firefox goes by a hash of its folder.
    const BROWSERS: [&str; 7] = [
        "chrome",
        "msedge",
        "firefox",
        "308046b0af4a39cb",
        "opera",
        "brave",
        "vivaldi",
    ];
    browsers && BROWSERS.iter().any(|browser| app.contains(browser))
}

#[cfg(windows)]
mod imp {
    use std::sync::atomic::Ordering;

    use windows::{
        Media::Control::{
            GlobalSystemMediaTransportControlsSession as Session,
            GlobalSystemMediaTransportControlsSessionManager as Manager,
            GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
        },
        Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx},
    };

    use backcord_discord::media_presence::LocalTrack;

    use super::{BROWSERS, WANTED, counts, set_local};

    fn read(session: &Session) -> Option<LocalTrack> {
        let properties = session.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
        let title = properties.Title().ok()?.to_string();
        if title.trim().is_empty() {
            return None;
        }
        Some(LocalTrack {
            title,
            artist: properties
                .Artist()
                .map(|artist| artist.to_string())
                .unwrap_or_default(),
            playing: session
                .GetPlaybackInfo()
                .and_then(|info| info.PlaybackStatus())
                .is_ok_and(|status| status == Status::Playing),
        })
    }

    /// The first counted player that plays, else the first counted.
    fn now(manager: &Manager) -> Option<LocalTrack> {
        let browsers = BROWSERS.load(Ordering::Relaxed);
        let sessions = manager.GetSessions().ok()?;
        let found: Vec<LocalTrack> = (0..sessions.Size().ok()?)
            .filter_map(|index| sessions.GetAt(index).ok())
            .filter(|session| {
                session
                    .SourceAppUserModelId()
                    .is_ok_and(|id| counts(&id.to_string(), browsers))
            })
            .filter_map(|session| read(&session))
            .collect();
        let playing = found.iter().position(|track| track.playing);
        found.into_iter().nth(playing.unwrap_or(0))
    }

    pub(super) fn run() {
        // SAFETY: this thread's own COM, in the multithreaded apartment the
        // media controls' calls block in.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let mut kept: Option<Manager> = None;
        loop {
            // Unwatched, it sleeps until watched again.
            WANTED.wait();
            if kept.is_none() {
                kept = Manager::RequestAsync()
                    .ok()
                    .and_then(|asked| asked.join().ok());
            }
            set_local(kept.as_ref().and_then(now));
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub(super) fn run() {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_counts_and_browsers_only_when_chosen() {
        assert!(counts("SoundCloud.SoundCloud_abc!App", false));
        assert!(!counts("Chrome", false));
        assert!(counts("Chrome", true));
        assert!(counts("308046B0AF4A39CB", true));
        assert!(!counts("Spotify.exe", true));
    }
}
