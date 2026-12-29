//! Which of the backend's events can wait a moment for others: a snapshot
//! of the account that says no more than what friends are up to, or who
//! came and went in voice channels this account isn't in. With many
//! servers and friends they come all day, and each batch of events builds
//! and draws the whole window again (`message.rs`). The member list's rows
//! can wait too while it's closed.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::SeqCst},
    },
    time::Duration,
};

use tokio::sync::Notify;

use backcord_core::{
    backcord_discord::service::{Conversation, Snapshot, VoiceMember},
    chat::Event,
};

use super::App;

/// The least time between two batches when the second holds nothing but
/// what can wait: as long as the presences of the member list on screen
/// gather. Anything else that comes ends the wait.
const PAUSE: Duration = Duration::from_millis(150);

/// The same while nobody looks at the window ([`looked_at`]).
const UNSEEN_PAUSE: Duration = Duration::from_millis(500);

static SEEN: Seen = Seen::new();

/// Whether someone may be looking at the window: it, or a panel's own
/// (`panel_windows`), is in front, and nothing
/// hides it. Minimized, in the tray or behind other programs' windows it
/// isn't, and each batch of what friends are up to would build and draw all
/// of it.
pub fn looked_at(app: &App) -> bool {
    (app.shell.focused || app.panels.focused().is_some())
        && !(app.shell.unseen && !app.others_show())
}

/// What can be seen.
struct Seen {
    unseen: AtomicBool,
    /// The window is looked at again: what waited longer for it goes on.
    back: Notify,
    /// The member list is closed, so its rows show nowhere.
    members_closed: AtomicBool,
}

impl Seen {
    const fn new() -> Self {
        Self {
            unseen: AtomicBool::new(false),
            back: Notify::const_new(),
            members_closed: AtomicBool::new(false),
        }
    }

    fn set(&self, unseen: bool, members: bool) {
        self.members_closed.store(!members, SeqCst);
        if self.unseen.swap(unseen, SeqCst) && !unseen {
            self.back.notify_waiters();
        }
    }

    fn pause(&self) -> Duration {
        if self.unseen.load(SeqCst) {
            UNSEEN_PAUSE
        } else {
            PAUSE
        }
    }
}

/// Notes what can be seen, after each message.
pub fn set_seen(unseen: bool, members: bool) {
    SEEN.set(unseen, members);
}

/// How long what can wait does now.
pub fn pause() -> Duration {
    SEEN.pause()
}

/// Ends as the window is looked at again after this was asked for.
pub fn back() -> impl Future<Output = ()> {
    SEEN.back.notified()
}

/// Tells the events that can wait, by the snapshot before each.
#[derive(Default)]
pub struct Unhurried {
    last: Option<Arc<Snapshot>>,
}

impl Unhurried {
    /// Whether `event` can wait. To be asked for each, in order.
    pub fn waits(&mut self, event: &Event) -> bool {
        self.waits_as(event, &SEEN)
    }

    fn waits_as(&mut self, event: &Event, seen: &Seen) -> bool {
        let now = match event {
            Event::Discord(now) => now,
            // A list that couldn't be read says so at once.
            Event::Members { members: Ok(_), .. } => return seen.members_closed.load(SeqCst),
            _ => return false,
        };
        let before = self.last.replace(now.clone());
        before.is_some_and(|before| only_around(&before, now))
    }
}

/// Whether nothing changed from `before` to `now` but what goes on around
/// this account. Messages, unread marks, requests, its own call and all
/// that answers what it did are never among it. Every field is named, so
/// one added says here which it is.
fn only_around(before: &Snapshot, now: &Snapshot) -> bool {
    let Snapshot {
        status,
        session,
        user_id,
        account,
        servers,
        folders,
        favorites,
        conversations,
        friends,
        // What friends are up to: who they are is in `friends`.
        friend_list: _,
        blocked,
        blocked_list,
        ignored,
        presence,
        custom_status,
        show_game,
        status_settings,
        status_until,
        privacy,
        playing,
        game_running,
        now_playing,
        spotify_linked,
        own_activities,
        soundboard_volume,
        stream_previews_hidden,
        clips_voice_allowed,
        join_sounds,
        friend_requests,
        voice,
        voice_unknown,
        voice_started: _,
        voice_status,
        voice_activities: _,
        // How many of its people are around may wait, not which it is.
        listed,
        viewing,
        // Shared with the service, so the same one always.
        names: _,
    } = now;
    *status == before.status
        && *session == before.session
        && *user_id == before.user_id
        && *account == before.account
        && servers.len() == before.servers.len()
        && servers.iter().zip(&before.servers).all(|(now, before)| {
            Arc::ptr_eq(&now.server, &before.server) && Arc::ptr_eq(&now.marks, &before.marks)
        })
        && *folders == before.folders
        && *favorites == before.favorites
        && conversations.len() == before.conversations.len()
        && conversations
            .iter()
            .zip(&before.conversations)
            .all(|(now, before)| Arc::ptr_eq(now, before) || same_but_presence(before, now))
        && *friends == before.friends
        && *blocked == before.blocked
        && *blocked_list == before.blocked_list
        && *ignored == before.ignored
        && *presence == before.presence
        && *custom_status == before.custom_status
        && *show_game == before.show_game
        && *status_settings == before.status_settings
        && *status_until == before.status_until
        && Arc::ptr_eq(privacy, &before.privacy)
        && *playing == before.playing
        && *game_running == before.game_running
        && *now_playing == before.now_playing
        && *spotify_linked == before.spotify_linked
        && *own_activities == before.own_activities
        && *soundboard_volume == before.soundboard_volume
        && *stream_previews_hidden == before.stream_previews_hidden
        && *clips_voice_allowed == before.clips_voice_allowed
        && *join_sounds == before.join_sounds
        && *friend_requests == before.friend_requests
        && (voice.same(&before.voice) || own_call(now) == own_call(before))
        && *voice_unknown == before.voice_unknown
        && *voice_status == before.voice_status
        && listed.as_ref().map(|listed| &listed.channel)
            == before.listed.as_ref().map(|listed| &listed.channel)
        && *viewing == before.viewing
}

/// The voice channel this account is in, and who is there.
fn own_call(snapshot: &Snapshot) -> Option<(&String, &Vec<VoiceMember>)> {
    let me = snapshot.user_id.as_ref()?;
    snapshot
        .voice
        .iter()
        .find(|(_, people)| people.iter().any(|person| person.user_id == *me))
}

/// Whether a DM changed in nothing but what its person is up to.
fn same_but_presence(before: &Conversation, now: &Conversation) -> bool {
    let as_now = Conversation {
        presence: now.presence,
        activity: now.activity.clone(),
        activities: now.activities.clone(),
        ..before.clone()
    };
    as_now == *now
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn member(user: &str) -> VoiceMember {
        VoiceMember {
            user_id: user.into(),
            name: user.into(),
            avatar: String::new(),
            decoration: None,
            muted: false,
            deafened: false,
            server_muted: false,
            server_deafened: false,
            streaming: false,
            video: false,
            suppressed: false,
            requested_to_speak: None,
            elsewhere: false,
            session: None,
            tag: None,
            style: None,
            color: None,
        }
    }

    /// "me" in the channel "ours", and others in "theirs".
    fn account(ours: &[&str], theirs: &[&str]) -> Snapshot {
        let people = |people: &[&str]| people.iter().map(|user| member(user)).collect::<Vec<_>>();
        Snapshot {
            user_id: Some("me".into()),
            conversations: vec![Arc::new(Conversation {
                id: "dm".into(),
                name: "Riley".into(),
                ..Conversation::default()
            })],
            voice: HashMap::from([
                ("ours".to_owned(), people(ours)),
                ("theirs".to_owned(), people(theirs)),
            ])
            .into(),
            ..Snapshot::default()
        }
    }

    #[test]
    fn what_goes_on_around_the_account_waits_and_the_rest_does_not() {
        let mut unhurried = Unhurried::default();
        let mut waits =
            |snapshot: &Snapshot| unhurried.waits(&Event::Discord(Arc::new(snapshot.clone())));
        let mut now = account(&["me", "ann"], &["bob"]);
        assert!(!waits(&now), "the first");
        assert!(waits(&now), "nothing changed");
        now.voice = account(&["me", "ann"], &["bob", "cat"]).voice;
        assert!(waits(&now), "someone joined another channel");
        now.voice = account(&["me"], &["bob", "cat"]).voice;
        assert!(!waits(&now), "someone left this account's");
        let dm = Arc::make_mut(&mut now.conversations[0]);
        dm.activity = Some("Playing chess".into());
        assert!(waits(&now), "what a friend is up to");
        Arc::make_mut(&mut now.conversations[0]).mentions = 1;
        assert!(!waits(&now), "a DM came");
        now.viewing = vec!["general".into()];
        assert!(!waits(&now), "a channel opened");
        assert!(!unhurried.waits(&Event::Error("no".into())));
    }

    #[test]
    fn the_member_list_waits_while_closed_and_all_waits_longer_unseen() {
        use iced::futures::FutureExt;
        let seen = Seen::new();
        let rows = Event::Members {
            room: "general".into(),
            readers: None,
            members: Ok(Vec::new()),
        };
        let mut unhurried = Unhurried::default();
        seen.set(true, false);
        assert!(unhurried.waits_as(&rows, &seen));
        assert_eq!(seen.pause(), UNSEEN_PAUSE);
        let back = seen.back.notified();
        seen.set(false, true);
        assert!(back.now_or_never().is_some(), "the longer wait ends");
        assert!(!unhurried.waits_as(&rows, &seen), "on screen, at once");
        assert_eq!(seen.pause(), PAUSE);
    }
}
