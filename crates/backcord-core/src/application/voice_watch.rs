//! Voice Watch, in Plugins: who joins, leaves and moves between the voice
//! channels of every server, and turns their mute, deafen, stream or
//! camera on or off, with when, kept while BACKCORD runs.

use super::*;

/// The most entries kept.
const KEPT: usize = 500;

/// What someone did in voice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VoiceChange {
    Joined,
    Left,
    /// Moved here from the channel named.
    Moved(String),
    Muted(bool),
    Deafened(bool),
    Streaming(bool),
    Camera(bool),
}

/// One thing someone did in voice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoiceLogEntry {
    /// When, in Unix milliseconds.
    pub at: u64,
    pub user: String,
    pub name: String,
    /// The voice channel's room id and name, and its server's name.
    pub room: String,
    pub channel: String,
    pub server: String,
    pub change: VoiceChange,
}

/// Where someone is in voice, and how.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Seen {
    channel: String,
    name: String,
    muted: bool,
    deafened: bool,
    streaming: bool,
    video: bool,
}

impl Application {
    /// Notes what changed in voice since the last list, for Voice Watch's
    /// log; and tells of it as Voice Alerts and Anti Mod say.
    #[cfg(feature = "discord")]
    pub(super) fn watch_voice(&mut self) -> Vec<Effect> {
        let logs = crate::extras::voice_watch();
        let alerts = crate::watch_alerts::voice_alerts();
        let anti_mod = crate::watch_alerts::anti_mod();
        if !logs && alerts.is_none() && !anti_mod {
            self.voice_seen = None;
            return vec![];
        }
        let Some(snapshot) = &self.discord else {
            return vec![];
        };
        // Until Discord says who is in voice, nobody left, and those it then
        // lists as they were before didn't join.
        if snapshot.voice_unknown
            || snapshot.status == backcord_discord::service::Status::Connecting
        {
            return vec![];
        }
        let mut now: HashMap<String, Seen> = HashMap::new();
        for (channel, members) in &snapshot.voice {
            for member in members {
                // A bot may be in voice in several servers: it's followed
                // in the channel it was seen in, else the first by id.
                if let Some(other) = now.get(&member.user_id) {
                    let was = self
                        .voice_seen
                        .as_ref()
                        .and_then(|seen| seen.get(&member.user_id))
                        .map(|seen| seen.channel.as_str());
                    if was == Some(other.channel.as_str())
                        || (was != Some(channel.as_str()) && other.channel < *channel)
                    {
                        continue;
                    }
                }
                now.insert(
                    member.user_id.clone(),
                    Seen {
                        channel: channel.clone(),
                        name: member.name.clone(),
                        muted: member.muted,
                        deafened: member.deafened,
                        streaming: member.streaming,
                        video: member.video,
                    },
                );
            }
        }
        if self.voice_seen.as_ref() == Some(&now) {
            return vec![];
        }
        // Copied only when something changed, which is rarely.
        let Some(before) = self.voice_seen.replace(now.clone()) else {
            return vec![];
        };
        // The rooms and servers by channel id, for names.
        let place = |channel: &str| -> (String, String, String) {
            let room = self
                .discord_index
                .rooms()
                .find(|room| discord::parse_room(&room.id).is_some_and(|(_, id)| id == channel));
            let Some(room) = room else {
                return (String::new(), "a voice channel".to_owned(), String::new());
            };
            let guild = discord::parse_room(&room.id).map(|(guild, _)| guild);
            let server = self
                .state
                .servers
                .iter()
                .find(|server| discord::parse_server(&server.id) == guild)
                .map(|server| server.name.clone())
                .unwrap_or_default();
            (room.id.clone(), room.name.clone(), server)
        };
        let at = crate::clock::now_ms();
        let mut entries = Vec::new();
        let mut note = |user: &str, seen: &Seen, change: VoiceChange| {
            let (room, channel, server) = place(&seen.channel);
            entries.push(VoiceLogEntry {
                at,
                user: user.to_owned(),
                name: seen.name.clone(),
                room,
                channel,
                server,
                change,
            });
        };
        for (user, seen) in &now {
            match before.get(user) {
                None => note(user, seen, VoiceChange::Joined),
                Some(was) if was.channel != seen.channel => {
                    let from = place(&was.channel).1;
                    note(user, seen, VoiceChange::Moved(from));
                }
                Some(was) => {
                    if was.muted != seen.muted {
                        note(user, seen, VoiceChange::Muted(seen.muted));
                    }
                    if was.deafened != seen.deafened {
                        note(user, seen, VoiceChange::Deafened(seen.deafened));
                    }
                    if was.streaming != seen.streaming {
                        note(user, seen, VoiceChange::Streaming(seen.streaming));
                    }
                    if was.video != seen.video {
                        note(user, seen, VoiceChange::Camera(seen.video));
                    }
                }
            }
        }
        for (user, was) in &before {
            if !now.contains_key(user) {
                note(user, was, VoiceChange::Left);
            }
        }
        let mut effects = self.voice_alerts(&entries, alerts.as_ref(), anti_mod);
        if let Some((room, words)) = alerts
            .as_ref()
            .and_then(|alerts| gathering(alerts, &before, &now, place))
            && !self.state.do_not_disturb()
        {
            effects.push(watched("Voice Alerts".to_owned(), words, &room, false));
        }
        if logs {
            for entry in entries {
                self.state.voice_log.push_front(entry);
            }
            self.state.voice_log.truncate(KEPT);
        }
        effects
    }

    /// Voice Alerts' and Anti Mod's notifications for what changed in
    /// voice: none in Do Not Disturb, nor of this account.
    #[cfg(feature = "discord")]
    fn voice_alerts(
        &self,
        entries: &[VoiceLogEntry],
        alerts: Option<&crate::watch_alerts::VoiceAlerts>,
        anti_mod: bool,
    ) -> Vec<Effect> {
        if self.state.do_not_disturb() {
            return vec![];
        }
        let here = self
            .state
            .voice
            .active()
            .then_some(self.state.voice.room.as_deref())
            .flatten();
        let mut effects = Vec::new();
        for entry in entries {
            let relation = self.state.relation(&entry.user);
            if relation == Relation::Me {
                continue;
            }
            let moves = matches!(
                entry.change,
                VoiceChange::Joined | VoiceChange::Left | VoiceChange::Moved(_)
            );
            if moves
                && alerts
                    .is_some_and(|alerts| alerts.wants(&entry.user, relation == Relation::Friend))
            {
                effects.push(watched(
                    "Voice Alerts".to_owned(),
                    entry.words(),
                    &entry.room,
                    false,
                ));
            }
            let arrived = matches!(entry.change, VoiceChange::Joined | VoiceChange::Moved(_));
            if anti_mod
                && arrived
                && here == Some(entry.room.as_str())
                && self.staff(&entry.room, &entry.user).is_some()
            {
                effects.push(watched(
                    "Anti Mod".to_owned(),
                    format!(
                        "{} joined {} and can moderate it.",
                        entry.name, entry.channel
                    ),
                    &entry.room,
                    true,
                ));
            }
        }
        effects
    }
}

/// A notification of what was seen in voice; a click opens `room`.
#[cfg(feature = "discord")]
fn watched(title: String, body: String, room: &str, mention: bool) -> Effect {
    Effect::Notify(chat::Alert {
        room: room.to_owned(),
        title,
        body,
        picture: None,
        call: false,
        mention,
        relationship: false,
        friend: None,
        event: false,
        notice: Some(chat::OwnNotice::Watched),
        english_body: true,
    })
}

/// The room to open and what to say as the people Voice Alerts lists are
/// all together now and weren't before; `place` gives a channel's room and
/// names. The room is where the last of them came.
#[cfg(feature = "discord")]
fn gathering(
    alerts: &crate::watch_alerts::VoiceAlerts,
    before: &HashMap<String, Seen>,
    now: &HashMap<String, Seen>,
    place: impl Fn(&str) -> (String, String, String),
) -> Option<(String, String)> {
    let together = |people: &HashMap<String, Seen>| {
        alerts.gathered(|id| people.get(id).map(|seen| seen.channel.as_str()))
    };
    if !together(now) || together(before) {
        return None;
    }
    let came = alerts.people.iter().find_map(|id| {
        let seen = now.get(id)?;
        let stayed = before
            .get(id)
            .is_some_and(|was| was.channel == seen.channel);
        (!stayed).then_some(seen)
    })?;
    let (room, name, _) = place(&came.channel);
    let names: Vec<&str> = alerts
        .people
        .iter()
        .filter_map(|id| now.get(id))
        .map(|seen| seen.name.as_str())
        .collect();
    let names = names.join(", ");
    let words = match alerts.together? {
        crate::watch_alerts::Together::SameChannel => {
            format!("Everyone you chose is in {name}: {names}")
        }
        crate::watch_alerts::Together::Anywhere => {
            format!("Everyone you chose is now in voice: {names}")
        }
    };
    Some((room, words))
}

impl VoiceLogEntry {
    /// What it says, in English for the window to translate, with the
    /// person's name and the channel's put in.
    pub fn words(&self) -> String {
        let (name, channel) = (&self.name, &self.channel);
        match &self.change {
            VoiceChange::Joined => format!("{name} joined {channel}"),
            VoiceChange::Left => format!("{name} left {channel}"),
            VoiceChange::Moved(from) => format!("{name} moved from {from} to {channel}"),
            VoiceChange::Muted(true) => format!("{name} muted in {channel}"),
            VoiceChange::Muted(false) => format!("{name} unmuted in {channel}"),
            VoiceChange::Deafened(true) => format!("{name} deafened in {channel}"),
            VoiceChange::Deafened(false) => format!("{name} undeafened in {channel}"),
            VoiceChange::Streaming(true) => format!("{name} went live in {channel}"),
            VoiceChange::Streaming(false) => format!("{name} stopped streaming in {channel}"),
            VoiceChange::Camera(true) => format!("{name} turned their camera on in {channel}"),
            VoiceChange::Camera(false) => format!("{name} turned their camera off in {channel}"),
        }
    }
}

#[cfg(all(test, feature = "discord"))]
mod tests {
    use backcord_discord::service::{Snapshot, Status, VoiceMember};

    use super::*;

    fn show(app: &mut Application, status: Status, voice_unknown: bool, people: &[&str]) {
        let member = |id: &&str| VoiceMember {
            user_id: (*id).into(),
            name: (*id).into(),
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
        };
        app.apply(Event::Discord(Arc::new(Snapshot {
            status,
            user_id: Some("1".into()),
            voice: [("11".to_owned(), people.iter().map(member).collect())].into(),
            voice_unknown,
            ..Default::default()
        })));
    }

    /// A bot in voice in two servers was logged as moving between them each
    /// time anyone's voice changed.
    #[test]
    fn a_bot_in_two_servers_moves_in_neither() {
        crate::extras::set_voice_watch(true);
        let mut app = Application::default();
        for round in 0..40 {
            show(&mut app, Status::Online, false, &["bot"]);
            let mut snapshot = Snapshot::clone(app.discord.as_ref().expect("a snapshot"));
            let here = snapshot.voice["11"].clone();
            let mut voice: HashMap<_, _> = HashMap::new();
            voice.insert("11".to_owned(), here.clone());
            voice.insert("21".to_owned(), here);
            snapshot.voice = voice.into();
            snapshot.user_id = Some(format!("{round}"));
            app.apply(Event::Discord(Arc::new(snapshot)));
        }
        let moved = app
            .state
            .voice_log
            .iter()
            .filter(|entry| matches!(entry.change, VoiceChange::Moved(_)))
            .count();
        assert_eq!(moved, 0);
    }

    /// Three people listed tell once, as the last of them comes, and again
    /// only after one of them left.
    #[test]
    fn people_listed_tell_once_as_they_are_all_there() {
        use crate::watch_alerts::{Together, VoiceAlerts};
        let seen = |places: &[(&str, &str)]| -> HashMap<String, Seen> {
            places
                .iter()
                .map(|(user, channel)| {
                    let seen = Seen {
                        channel: (*channel).to_owned(),
                        name: user.to_uppercase(),
                        muted: false,
                        deafened: false,
                        streaming: false,
                        video: false,
                    };
                    ((*user).to_owned(), seen)
                })
                .collect()
        };
        let place = |id: &str| (format!("room:{id}"), format!("#{id}"), String::new());
        let mut alerts = VoiceAlerts {
            friends: false,
            people: vec!["a".into(), "b".into(), "c".into()],
            together: Some(Together::SameChannel),
        };
        let two = seen(&[("a", "1"), ("b", "1")]);
        let apart = seen(&[("a", "1"), ("b", "1"), ("c", "2")]);
        let all = seen(&[("a", "1"), ("b", "1"), ("c", "1"), ("d", "2")]);
        assert_eq!(gathering(&alerts, &two, &apart, place), None);
        assert_eq!(
            gathering(&alerts, &apart, &all, place),
            Some((
                "room:1".to_owned(),
                "Everyone you chose is in #1: A, B, C".to_owned()
            ))
        );
        assert_eq!(gathering(&alerts, &all, &all, place), None, "told already");
        alerts.together = Some(Together::Anywhere);
        let told = gathering(&alerts, &two, &apart, place).expect("all in voice");
        assert_eq!(told.0, "room:2", "where the last came");
        assert_eq!(told.1, "Everyone you chose is now in voice: A, B, C");
        assert_eq!(gathering(&alerts, &apart, &all, place), None);
        alerts.together = None;
        assert_eq!(gathering(&alerts, &two, &all, place), None);
    }

    /// Starting, and each new session, logged everyone in voice as joining,
    /// and losing the connection as leaving.
    #[test]
    fn a_connection_lost_and_back_logs_only_who_really_joined() {
        crate::extras::set_voice_watch(true);
        let mut app = Application::default();
        show(&mut app, Status::Connecting, false, &[]);
        show(&mut app, Status::Online, true, &[]);
        show(&mut app, Status::Online, false, &["ann"]);
        assert!(app.state.voice_log.is_empty(), "there first");
        show(&mut app, Status::Offline("Lost".into()), true, &[]);
        show(&mut app, Status::Connecting, true, &[]);
        show(&mut app, Status::Online, true, &[]);
        show(&mut app, Status::Online, false, &["ann", "bob"]);
        let log: Vec<_> = app
            .state
            .voice_log
            .iter()
            .map(|entry| (entry.user.as_str(), &entry.change))
            .collect();
        assert_eq!(log, [("bob", &VoiceChange::Joined)]);
    }
}
