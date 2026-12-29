//! Spotify playing on this PC, as Windows' media controls tell of it (the
//! System Media Transport Controls every player feeds, the ones the volume
//! flyout shows): the song, its artists, its cover and whether it plays,
//! and back, play, pause and next sent to it. The Dynamic Island shows it
//! when no Spotify is linked to the Discord account. Read every second on
//! a thread of its own while asked for; nothing elsewhere.

use std::sync::{
    Arc, LazyLock, Mutex,
    atomic::{AtomicBool, Ordering},
};

use tokio::sync::watch;

/// What the local Spotify plays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Local {
    pub title: String,
    pub artists: String,
    pub playing: bool,
    /// The cover's picture, as the player gave it (PNG or JPEG).
    pub cover: Option<Arc<Vec<u8>>>,
}

/// What may be asked of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Play,
    Pause,
    Next,
    Previous,
}

static NOW: Mutex<Option<Local>> = Mutex::new(None);
/// Counts each change of [`NOW`], and wakes who follows it.
static VERSION: LazyLock<watch::Sender<u64>> = LazyLock::new(|| watch::Sender::new(0));
/// Whether it's watched: the reading thread sleeps while it isn't.
static WANTED: crate::wanted::Wanted = crate::wanted::Wanted::new();
static STARTED: AtomicBool = AtomicBool::new(false);

/// Watches the local Spotify while `on`; off, it's forgotten.
pub fn watch(on: bool) {
    // Asked again after every change of the window: off, only turning it
    // off forgets what played.
    let was = WANTED.get();
    WANTED.set(on);
    if !on {
        if was {
            set(None);
        }
        return;
    }
    // On Linux only System Media Controls reads, over MPRIS (`mpris.rs`).
    let reads = cfg!(windows) || (crate::mpris::SUPPORTED && crate::mpris::on());
    if reads && !STARTED.swap(true, Ordering::Relaxed) {
        let started = std::thread::Builder::new()
            .name("backcord-local-media".into())
            .spawn(imp::run);
        if started.is_err() {
            STARTED.store(false, Ordering::Relaxed);
        }
    }
}

/// What the local Spotify plays, while watched and it plays something.
pub fn now() -> Option<Local> {
    NOW.lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

/// Changes each time [`now`] does.
pub fn version() -> u64 {
    *VERSION.borrow()
}

/// Returns the [`version`] once it's another than `shown`: at once when it
/// already is, else as it changes, with no look now and then.
pub async fn changed_from(shown: u64) -> u64 {
    other_than(VERSION.subscribe(), shown).await
}

async fn other_than(mut version: watch::Receiver<u64>, shown: u64) -> u64 {
    let other = version.wait_for(|version| *version != shown).await;
    let other = other.map(|version| *version).ok();
    match other {
        Some(version) => version,
        // Nothing will change any more.
        None => std::future::pending().await,
    }
}

fn set(local: Option<Local>) {
    let mut now = NOW.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if *now != local {
        *now = local;
        VERSION.send_modify(|version| *version += 1);
    }
}

/// Sends `control` to the local Spotify, and shows it at once.
pub fn control(control: Control) {
    {
        let mut now = NOW.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(now) = now.as_mut() {
            match control {
                Control::Play => now.playing = true,
                Control::Pause => now.playing = false,
                _ => {}
            }
            VERSION.send_modify(|version| *version += 1);
        }
    }
    let _ = std::thread::Builder::new()
        .name("backcord-local-media-control".into())
        .spawn(move || imp::send(control));
}

#[cfg(windows)]
mod imp {
    use std::sync::Arc;

    use windows::{
        Media::Control::{
            GlobalSystemMediaTransportControlsSession as Session,
            GlobalSystemMediaTransportControlsSessionManager as Manager,
            GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
        },
        Storage::Streams::DataReader,
        Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx},
    };

    use super::{Control, Local, WANTED, set};

    /// The most read of a cover.
    const COVER_MOST: u32 = 4 << 20;

    fn manager() -> Option<Manager> {
        Manager::RequestAsync().ok()?.join().ok()
    }

    /// Spotify's session, the desktop app's or the Store's.
    fn spotify(manager: &Manager) -> Option<Session> {
        let sessions = manager.GetSessions().ok()?;
        (0..sessions.Size().ok()?)
            .filter_map(|index| sessions.GetAt(index).ok())
            .find(|session| {
                session
                    .SourceAppUserModelId()
                    .is_ok_and(|id| id.to_string().to_lowercase().contains("spotify"))
            })
    }

    fn cover(
        properties: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties,
    ) -> Option<Arc<Vec<u8>>> {
        let stream = properties
            .Thumbnail()
            .ok()?
            .OpenReadAsync()
            .ok()?
            .join()
            .ok()?;
        let size = u32::try_from(stream.Size().ok()?).ok()?.min(COVER_MOST);
        if size == 0 {
            return None;
        }
        let reader = DataReader::CreateDataReader(&stream).ok()?;
        let read = reader.LoadAsync(size).ok()?.join().ok()?;
        let mut bytes = vec![0; read as usize];
        reader.ReadBytes(&mut bytes).ok()?;
        Some(Arc::new(bytes))
    }

    /// What it plays, keeping `last`'s cover while the song is the same.
    fn read(session: &Session, last: Option<&Local>) -> Option<Local> {
        let properties = session.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
        let title = properties.Title().ok()?.to_string();
        if title.trim().is_empty() {
            return None;
        }
        let artists = properties
            .Artist()
            .map(|artist| artist.to_string())
            .unwrap_or_default();
        let playing = session
            .GetPlaybackInfo()
            .and_then(|info| info.PlaybackStatus())
            .is_ok_and(|status| status == Status::Playing);
        let cover = match last {
            Some(last)
                if last.title == title && last.artists == artists && last.cover.is_some() =>
            {
                last.cover.clone()
            }
            _ => cover(&properties),
        };
        Some(Local {
            title,
            artists,
            playing,
            cover,
        })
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
                kept = manager();
            }
            match &kept {
                Some(manager) => {
                    let last = super::now();
                    let local = spotify(manager).and_then(|session| read(&session, last.as_ref()));
                    set(local);
                }
                None => set(None),
            }
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    }

    pub(super) fn send(control: Control) {
        // SAFETY: as in `run`, this thread's own COM.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let Some(session) = manager().and_then(|manager| spotify(&manager)) else {
            return;
        };
        let sent = match control {
            Control::Play => session.TryPlayAsync(),
            Control::Pause => session.TryPauseAsync(),
            Control::Next => session.TrySkipNextAsync(),
            Control::Previous => session.TrySkipPreviousAsync(),
        };
        if let Err(error) = sent.and_then(|asked| asked.join()) {
            tracing::debug!(%error, "Spotify didn't take a control");
        }
    }
}

/// System Media Controls' reader: whichever player MPRIS tells of, each
/// second while watched and the plug-in is on.
#[cfg(target_os = "linux")]
mod imp {
    pub(super) fn run() {
        let mut bus = crate::mpris::Bus::default();
        loop {
            // Unwatched, it sleeps until watched again.
            super::WANTED.wait();
            let local = if crate::mpris::on() {
                let last = super::now();
                bus.read(last.as_ref())
            } else {
                None
            };
            super::set(local);
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    }

    pub(super) fn send(control: super::Control) {
        if crate::mpris::on() {
            crate::mpris::send(control);
        }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod imp {
    pub(super) fn run() {}
    pub(super) fn send(_control: super::Control) {}
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    /// The window looked each second whether another song played.
    #[test]
    fn who_follows_what_plays_hears_of_each_change_and_nothing_else() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        runtime.block_on(async {
            let version = watch::Sender::new(3);
            let other = |shown| other_than(version.subscribe(), shown);
            let soon = Duration::from_millis(50);
            assert_eq!(other(2).await, 3, "behind already");
            assert!(tokio::time::timeout(soon, other(3)).await.is_err());
            // The Island and the dialog may both wait.
            let both = async { tokio::join!(other(3), other(3)) };
            let changes = async { version.send_modify(|version| *version += 1) };
            let (heard, ()) = tokio::join!(both, changes);
            assert_eq!(heard, (4, 4));
        });
    }
}
