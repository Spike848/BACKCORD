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
    /// Something surely changed; without it, what's the same as the last
    /// snapshot isn't sent: see [`Self::perhaps`].
    sure: bool,
    /// What [`Names::state`] said as the last snapshot went out.
    ///
    /// [`Names::state`]: crate::message::Names::state
    names: Option<(u64, usize)>,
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
            sure: false,
            names: None,
            published: Instant::now(),
            offline: false,
            at: Box::pin(tokio::time::sleep(Duration::ZERO)),
        }
    }

    /// Notes that the account changed, so a snapshot goes out soon.
    pub(super) fn changed(&mut self) {
        self.sure = true;
        self.soon();
    }

    /// Notes that the account may have changed, as with the passive updates
    /// of servers not on screen, most of which tell of messages in channels
    /// already unread or muted, or a voice state said again: as
    /// [`Self::changed`], but a snapshot that shows nothing new isn't sent,
    /// as each one sent has the window made again.
    pub(super) fn perhaps(&mut self) {
        self.soon();
    }

    fn soon(&mut self) {
        if !self.stale || self.unhurried {
            self.stale = true;
            self.unhurried = false;
            self.wait(PUBLISH_GAP);
        }
    }

    /// Notes a change that only shows in the window, as a server's unread
    /// marks do: as [`Self::perhaps`], since a message counted where no
    /// badge shows it changes none, but with the window out of sight it
    /// gathers with those after it for longer.
    pub(super) fn counted(&mut self) {
        if !HIDDEN.load(Ordering::SeqCst) {
            self.soon();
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

    /// Publishes the account as it is now, unless it only may have changed
    /// and shows as it did.
    pub(super) fn publish(&mut self, tracker: &mut Tracker, lists: &MemberLists) {
        let mut snapshot = tracker.snapshot();
        snapshot.listed = lists.listed();
        snapshot.keep_spotify(&self.snapshots.borrow());
        if self.offline {
            let words = crate::network::words().unwrap_or(super::session::RECONNECTING);
            snapshot.status = super::Status::Offline(words.to_owned());
        }
        let names = snapshot.names.read().state();
        let same =
            !self.sure && self.names == Some(names) && snapshot.same(&self.snapshots.borrow());
        if !same {
            self.snapshots.send_replace(Arc::new(snapshot));
            self.names = Some(names);
        }
        self.sure = false;
        self.published = Instant::now();
        self.stale = false;
        self.unhurried = false;
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::{event::Event, member_list::Presence};

    /// Every passive update made the window again, though most say what
    /// already showed.
    #[tokio::test]
    async fn what_only_may_have_changed_goes_out_when_it_did() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "guilds": [{"id": "10", "properties": {"name": "Test"}, "channels": [
                {"id": "11", "name": "general", "type": 0, "position": 0},
                {"id": "12", "name": "Lounge", "type": 2, "position": 0},
            ]}],
        });
        let names = Arc::default();
        let mut tracker = Tracker::from_ready("1".into(), &ready, Arc::clone(&names));
        let (live, _) = tokio::sync::broadcast::channel(8);
        let lists = MemberLists::new(Vec::new(), live, names, Presence::Online);
        let (snapshots, mut watcher) = watch::channel(Arc::new(Snapshot::default()));
        let mut publisher = Publisher::new(snapshots);
        publisher.changed();
        publisher.publish(&mut tracker, &lists);
        assert!(watcher.has_changed().unwrap());

        let mut sent = |tracker: &mut Tracker, update: Value| {
            watcher.mark_unchanged();
            tracker.apply(&Event::PassiveUpdateV2, &update);
            publisher.perhaps();
            assert!(publisher.stale());
            publisher.publish(tracker, &lists);
            assert!(!publisher.stale());
            watcher.has_changed().unwrap()
        };
        let message = |id: &str| json!({"guild_id": "10", "updated_channels": [{"id": "11", "last_message_id": id}]});
        let latest = "9000000000000000000";
        assert!(sent(&mut tracker, message(latest)), "unread now");
        let later = "9000000000000000001";
        assert!(!sent(&mut tracker, message(later)), "unread already");
        let joined = json!({"guild_id": "10", "updated_voice_states": [
            {"user_id": "2", "channel_id": "12", "session_id": "a"},
        ]});
        assert!(sent(&mut tracker, joined.clone()), "someone joined voice");
        assert!(!sent(&mut tracker, joined), "they're there already");
        let member = json!({"guild_id": "10", "updated_members": [
            {"user": {"id": "3", "username": "cid"}, "roles": []},
        ]});
        assert!(sent(&mut tracker, member.clone()), "someone new is known");
        assert!(!sent(&mut tracker, member));

        // So do a voice state said again and a member's change of what
        // nothing shows, which the servers on screen send by themselves.
        let mut applied = |tracker: &mut Tracker, event: Event, data: Value| {
            watcher.mark_unchanged();
            tracker.apply(&event, &data);
            publisher.perhaps();
            publisher.publish(tracker, &lists);
            watcher.has_changed().unwrap()
        };
        let state = |muted: bool| {
            json!({"guild_id": "10", "user_id": "2", "channel_id": "12",
                "session_id": "a", "self_mute": muted})
        };
        assert!(applied(&mut tracker, Event::VoiceStateUpdate, state(true)));
        assert!(!applied(&mut tracker, Event::VoiceStateUpdate, state(true)));
        let member = |nick: &str, pending: bool| {
            json!({"guild_id": "10", "nick": nick, "roles": [], "pending": pending,
                "user": {"id": "3", "username": "cid"}})
        };
        assert!(applied(
            &mut tracker,
            Event::GuildMemberUpdate,
            member("C", true)
        ));
        assert!(!applied(
            &mut tracker,
            Event::GuildMemberUpdate,
            member("C", false)
        ));

        // Counted, a message sends nothing the marks don't show.
        watcher.mark_unchanged();
        publisher.counted();
        assert!(publisher.stale());
        publisher.publish(&mut tracker, &lists);
        assert!(!watcher.has_changed().unwrap(), "no mark changed");

        // What surely changed goes out whatever it shows.
        publisher.changed();
        publisher.publish(&mut tracker, &lists);
        assert!(watcher.has_changed().unwrap());
    }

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
