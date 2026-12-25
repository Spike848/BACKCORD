//! Which of the backend's events can wait a moment for others: a snapshot
//! of the account that says no more than what friends are up to, or who
//! came and went in voice channels this account isn't in. With many
//! servers and friends they come all day, and each batch of events builds
//! and draws the whole window again (`message.rs`).

use std::sync::Arc;

use backcord_core::{
    backcord_discord::service::{Conversation, Snapshot, VoiceMember},
    chat::Event,
};

/// Tells the events that can wait, by the snapshot before each.
#[derive(Default)]
pub struct Unhurried {
    last: Option<Arc<Snapshot>>,
}

impl Unhurried {
    /// Whether `event` can wait. To be asked for each, in order.
    pub fn waits(&mut self, event: &Event) -> bool {
        let Event::Discord(now) = event else {
            return false;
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
}
