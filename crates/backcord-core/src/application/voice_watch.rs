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
    /// Notes what changed in voice since the last list.
    #[cfg(feature = "discord")]
    pub(super) fn watch_voice(&mut self) {
        if !crate::extras::voice_watch() {
            self.voice_seen = None;
            return;
        }
        let Some(snapshot) = &self.discord else {
            return;
        };
        let mut now: HashMap<String, Seen> = HashMap::new();
        for (channel, members) in &snapshot.voice {
            for member in members {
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
        let Some(before) = self.voice_seen.replace(now.clone()) else {
            return;
        };
        if before == now {
            return;
        }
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
        for entry in entries {
            self.state.voice_log.push_front(entry);
        }
        self.state.voice_log.truncate(KEPT);
    }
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
