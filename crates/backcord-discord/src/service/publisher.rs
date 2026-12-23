//! Publishing snapshots of the account: the first change after a quiet
//! spell goes out at once, and a burst of them together.

use std::{
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use tokio::{
    sync::{Notify, watch},
    time::{Duration, Instant, Sleep},
};

use super::{Snapshot, member_lists::MemberLists, tracker::Tracker};

/// Snapshots go out at most this often: about one frame, so a burst of
/// changes still shows as it comes, as in Discord's client.
const PUBLISH_GAP: Duration = Duration::from_millis(16);

/// How far apart they go while the window is minimized or in the tray and
/// only counts changed, which nobody sees.
const HIDDEN_GAP: Duration = Duration::from_millis(250);

/// The window is minimized or in the tray.
static HIDDEN: AtomicBool = AtomicBool::new(false);
/// The window came back: what waited goes out.
static SHOWN: Notify = Notify::const_new();

/// Tells the connection whether the window is out of sight. Back in sight,
/// a snapshot that waited for it goes out at once.
pub fn set_window_hidden(hidden: bool) {
    if HIDDEN.swap(hidden, Ordering::SeqCst) && !hidden {
        SHOWN.notify_waiters();
    }
}

pub(super) struct Publisher {
    snapshots: watch::Sender<Arc<Snapshot>>,
    /// The account changed since the last snapshot; one goes out when `at`
    /// comes, [`PUBLISH_GAP`] after the last.
    stale: bool,
    /// What changed can wait for the window: `at` is [`HIDDEN_GAP`] after
    /// the last snapshot, and the window's return is sooner.
    unhurried: bool,
    published: Instant,
    /// The connection is lost while the session waits to resume, for long
    /// enough to say so.
    pub(super) offline: bool,
    at: Pin<Box<Sleep>>,
}

impl Publisher {
    pub(super) fn new(snapshots: watch::Sender<Arc<Snapshot>>) -> Self {
        Self {
            snapshots,
            stale: false,
            unhurried: false,
            published: Instant::now(),
            offline: false,
            at: Box::pin(tokio::time::sleep(Duration::ZERO)),
        }
    }

    /// Notes that the account changed, so a snapshot goes out soon.
    pub(super) fn changed(&mut self) {
        if !self.stale || self.unhurried {
            self.stale = true;
            self.unhurried = false;
            self.wait(PUBLISH_GAP);
        }
    }

    /// Notes a change that only shows in the window, as a server's unread
    /// marks do: as [`Self::changed`], but with the window out of sight it
    /// gathers with those after it for longer.
    pub(super) fn counted(&mut self) {
        if !HIDDEN.load(Ordering::SeqCst) {
            self.changed();
        } else if !self.stale {
            self.stale = true;
            self.unhurried = true;
            self.wait(HIDDEN_GAP);
        }
    }

    /// The next snapshot goes `gap` after the last, or now.
    fn wait(&mut self, gap: Duration) {
        self.at
            .as_mut()
            .reset((self.published + gap).max(Instant::now()));
    }

    pub(super) fn stale(&self) -> bool {
        self.stale
    }

    /// Waits until the next snapshot is due.
    pub(super) async fn due(&mut self) {
        if !self.unhurried {
            self.at.as_mut().await;
            return;
        }
        // Made before the look, so a return in between still wakes it.
        let shown = SHOWN.notified();
        if !HIDDEN.load(Ordering::SeqCst) {
            return;
        }
        tokio::select! {
            () = self.at.as_mut() => {}
            () = shown => {}
        }
    }

    /// Publishes the account as it is now.
    pub(super) fn publish(&mut self, tracker: &mut Tracker, lists: &MemberLists) {
        let mut snapshot = tracker.snapshot();
        snapshot.listed = lists.listed();
        snapshot.keep_spotify(&self.snapshots.borrow());
        if self.offline {
            let words = crate::network::words().unwrap_or(super::session::RECONNECTING);
            snapshot.status = super::Status::Offline(words.to_owned());
        }
        self.snapshots.send_replace(Arc::new(snapshot));
        self.published = Instant::now();
        self.stale = false;
        self.unhurried = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How long the next snapshot is from now.
    fn left(publisher: &Publisher) -> Duration {
        publisher
            .at
            .deadline()
            .saturating_duration_since(Instant::now())
    }

    /// One test, as the window's state is the process's.
    #[tokio::test]
    async fn counts_wait_only_while_the_window_is_out_of_sight() {
        let (snapshots, _watcher) = watch::channel(Arc::new(Snapshot::default()));
        let mut publisher = Publisher::new(snapshots);

        publisher.counted();
        assert!(!publisher.unhurried, "in sight, at once");

        set_window_hidden(true);
        publisher.stale = false;
        publisher.published = Instant::now() + Duration::from_secs(60);
        publisher.counted();
        assert!(publisher.stale() && publisher.unhurried);
        assert!(left(&publisher) > Duration::from_secs(60));

        // Something that can't wait takes what waited along.
        publisher.changed();
        assert!(!publisher.unhurried);
        assert!(left(&publisher) < Duration::from_secs(60) + HIDDEN_GAP);
        publisher.counted();
        assert!(!publisher.unhurried, "and isn't put off again");

        // The window's return ends the wait.
        publisher.stale = false;
        publisher.counted();
        assert!(publisher.unhurried);
        let back = async {
            tokio::time::sleep(Duration::from_millis(20)).await;
            set_window_hidden(false);
        };
        let waited = tokio::time::timeout(Duration::from_secs(10), async {
            tokio::join!(publisher.due(), back);
        });
        assert!(waited.await.is_ok(), "sent as the window came back");
    }
}
