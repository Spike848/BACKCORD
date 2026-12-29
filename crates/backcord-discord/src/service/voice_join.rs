//! Joining a voice channel: the join waits for Discord to say both the
//! voice session and the voice server, or gives up after a while.

use std::pin::Pin;

use anyhow::{Result, anyhow};
use serde_json::Value;
use tokio::{
    sync::oneshot,
    time::{Duration, Instant, Sleep},
};

use super::{VoiceServer, server, tracker::Tracker};
use crate::{event::Event, gateway::Dispatch};

const JOIN_TIMEOUT: Duration = Duration::from_secs(15);

/// What this session last told Discord of this account's voice. A
/// connection may be dead for a while before it's known to be, and what was
/// written into it never came: once the session resumed, what Discord shows
/// otherwise is said again.
#[derive(Default)]
pub(super) struct Said {
    voice: Option<Voice>,
    /// This account's stream it ended last, by its key, until it shares
    /// again.
    stream_ended: Option<String>,
    /// The server left without telling Discord, which showed this session
    /// nowhere there.
    left: Option<String>,
}

/// A voice state as this account asked for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Voice {
    pub(super) guild: String,
    /// Where it is, or none as it left voice.
    pub(super) channel: Option<String>,
    pub(super) mute: bool,
    pub(super) deaf: bool,
    pub(super) video: bool,
}

impl Said {
    pub(super) fn voice(&mut self, voice: Voice) {
        self.left = None;
        self.voice = Some(voice);
    }

    /// Whether Discord was last told just this mute, deafening and camera in
    /// the server, and shows it, or was `asked` for the channel and hasn't
    /// shown it yet.
    pub(super) fn already(&self, voice: &Voice, tracker: &Tracker, asked: bool) -> bool {
        let as_said = (voice.mute, voice.deaf, voice.video);
        self.voice.as_ref().is_some_and(|last| {
            last.guild == voice.guild
                && last.channel.is_some()
                && (last.mute, last.deaf, last.video) == as_said
        }) && (asked
            || tracker
                .own_voice(&voice.guild)
                .is_some_and(|(_, shown)| shown == as_said))
    }

    /// Notes that this account left `guild`, where Discord doesn't show this
    /// session, so nothing was sent.
    pub(super) fn left(&mut self, guild: String) {
        self.left = Some(guild);
    }

    /// The server left that way where Discord shows this session after all,
    /// once: a mute that crossed a moderator's disconnecting joins again.
    /// Never one where another client of this account is.
    pub(super) fn still_in(&mut self, tracker: &Tracker) -> Option<String> {
        self.left.take_if(|guild| tracker.in_voice_here(guild))
    }

    /// Notes that this account shares its screen, or with a key that it
    /// ended the stream of it.
    pub(super) fn stream(&mut self, ended: Option<&str>) {
        self.stream_ended = ended.map(str::to_owned);
    }

    /// The voice state to say again, the events missed all taken in: a
    /// channel left where Discord still has this account, a join still
    /// waited for (`joining`), or another mute, deafening or camera than
    /// shown. Not one for a channel someone moved this account out of.
    pub(super) fn voice_missed(&self, tracker: &Tracker, joining: bool) -> Option<Voice> {
        let said = self.voice.as_ref()?;
        let missed = match &said.channel {
            None => tracker.in_voice_here(&said.guild),
            Some(_) if joining => true,
            Some(channel) => tracker.own_voice(&said.guild).is_some_and(|(at, shown)| {
                at == channel && shown != (said.mute, said.deaf, said.video)
            }),
        };
        missed.then(|| said.clone())
    }

    /// The stream this account ended that Discord still shows live.
    pub(super) fn stream_missed(&self, tracker: &Tracker) -> Option<String> {
        self.stream_ended
            .as_ref()
            .filter(|key| tracker.shares(key))
            .cloned()
    }
}

/// The voice join under way, if any.
pub(super) struct VoiceJoin {
    pending: Option<Pending>,
    deadline: Pin<Box<Sleep>>,
    /// The server and channel last asked for, until Discord shows this
    /// account there.
    asked: Option<(String, String)>,
}

struct Pending {
    guild: String,
    channel: String,
    reply: oneshot::Sender<Result<VoiceServer>>,
    session_id: Option<String>,
    server: Option<(String, String)>,
}

impl Pending {
    /// Whether a voice state or voice server event is about this join: in
    /// its server, or for a DM call, its channel, as those carry no server.
    fn answers(&self, data: &Value) -> bool {
        match server(&self.guild) {
            Some(guild) => data["guild_id"] == guild,
            None => data["guild_id"].is_null() && data["channel_id"] == self.channel.as_str(),
        }
    }
}

impl VoiceJoin {
    pub(super) fn new() -> Self {
        Self {
            pending: None,
            deadline: Box::pin(tokio::time::sleep(JOIN_TIMEOUT)),
            asked: None,
        }
    }

    /// Waits for the server of a join just asked for, replacing any other.
    pub(super) fn start(
        &mut self,
        guild: String,
        channel: String,
        reply: oneshot::Sender<Result<VoiceServer>>,
    ) {
        self.deadline.as_mut().reset(Instant::now() + JOIN_TIMEOUT);
        self.asked = Some((guild.clone(), channel.clone()));
        let pending = Pending {
            guild,
            channel,
            reply,
            session_id: None,
            server: None,
        };
        if let Some(previous) = self.pending.replace(pending) {
            let _ = previous
                .reply
                .send(Err(anyhow!("Another voice join replaced this one.")));
        }
    }

    /// Stops waiting for a join in `guild`, which this account left;
    /// returns whether one was under way.
    pub(super) fn leave(&mut self, guild: &str) -> bool {
        self.asked.take_if(|(asked, _)| asked == guild);
        let joining = self
            .pending
            .as_ref()
            .is_some_and(|pending| pending.guild == guild);
        if joining {
            self.pending = None;
        }
        joining
    }

    pub(super) fn waiting(&self) -> bool {
        self.pending.is_some()
    }

    /// Whether a channel of `guild` was asked for and Discord doesn't show
    /// this account there yet.
    pub(super) fn asks_in(&self, guild: &str) -> bool {
        self.asked.as_ref().is_some_and(|(asked, _)| asked == guild)
    }

    /// Whether a voice server update is the one this join waits for, rather
    /// than one moving a call under way.
    pub(super) fn awaits(&self, data: &Value) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|pending| pending.answers(data))
    }

    /// Takes in a dispatch, and answers the join once Discord said all it
    /// needs. Only a voice state of this gateway session answers it, not
    /// one of this account's other clients.
    pub(super) fn apply(&mut self, tracker: &Tracker, event: &Dispatch) {
        if event.event == Event::VoiceStateUpdate && event.data["user_id"] == tracker.me.as_str() {
            self.asked.take_if(|(guild, channel)| {
                server(guild).is_some_and(|guild| event.data["guild_id"] == guild)
                    && event.data["channel_id"] == channel.as_str()
            });
        }
        let Some(waiting) = self.pending.as_mut() else {
            return;
        };
        let (me, data) = (tracker.me.as_str(), &event.data);
        match event.event {
            Event::VoiceStateUpdate
                if data["user_id"] == me
                    && waiting.answers(data)
                    && tracker
                        .session
                        .as_deref()
                        .is_none_or(|session| data["session_id"] == session) =>
            {
                waiting.session_id = data["session_id"].as_str().map(str::to_owned);
            }
            // The endpoint is null while Discord is still allocating a server.
            Event::VoiceServerUpdate if waiting.answers(data) => {
                if let (Some(token), Some(endpoint)) =
                    (data["token"].as_str(), data["endpoint"].as_str())
                {
                    waiting.server = Some((token.into(), endpoint.into()));
                }
            }
            _ => {}
        }
        if let (Some(session_id), Some((token, endpoint))) = (&waiting.session_id, &waiting.server)
        {
            let server = VoiceServer {
                user_id: me.to_owned(),
                session_id: session_id.clone(),
                token: token.clone(),
                endpoint: endpoint.clone(),
            };
            if let Some(done) = self.pending.take() {
                let _ = done.reply.send(Ok(server));
            }
        }
    }

    /// The channel a mute, a deafening or the camera of the call in `channel`
    /// is said for: in a server, where Discord last had this account, as
    /// naming the channel someone just moved it out of would take it back
    /// there. One asked for goes first until Discord shows it. None where
    /// Discord shows this session nowhere: naming a channel would join it,
    /// as after a moderator disconnected this account.
    pub(super) fn place(&self, tracker: &Tracker, guild: &str, channel: String) -> Option<String> {
        if self.asks_in(guild) {
            return Some(channel);
        }
        let (at, _) = tracker.own_voice(guild)?;
        Some(server(guild).map_or(channel, |_| at.to_owned()))
    }

    /// Gives up on the join once Discord took too long to assign a server.
    pub(super) async fn timed_out(&mut self) {
        self.deadline.as_mut().await;
        self.fail("Discord didn't assign a voice server. Try again.");
    }

    pub(super) fn fail(&mut self, message: &str) {
        self.asked = None;
        if let Some(pending) = self.pending.take() {
            let _ = pending.reply.send(Err(anyhow!("{message}")));
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::ready::PRIVATE;

    #[tokio::test]
    async fn takes_this_sessions_voice_session_not_another_clients() {
        let tracker = Tracker::from_ready(
            "1".into(),
            &json!({"session_id": "here", "user": {"id": "1"}}),
            Default::default(),
        );
        let (reply, mut answer) = oneshot::channel();
        let mut join = VoiceJoin::new();
        join.start("10".into(), "11".into(), reply);
        let dispatch = |event, data| Dispatch { event, data };
        let state = |session: &str| json!({"guild_id": "10", "user_id": "1", "channel_id": "11", "session_id": session});
        join.apply(&tracker, &dispatch(Event::VoiceStateUpdate, state("phone")));
        join.apply(
            &tracker,
            &dispatch(
                Event::VoiceServerUpdate,
                json!({"guild_id": "10", "token": "t", "endpoint": "e"}),
            ),
        );
        assert!(join.waiting(), "the phone's voice state doesn't answer it");
        join.apply(&tracker, &dispatch(Event::VoiceStateUpdate, state("here")));
        let server = answer.try_recv().unwrap().unwrap();
        assert_eq!(server.session_id, "here");
        assert!(!join.leave("10"), "nothing is under way once answered");
    }

    /// Muted just as someone moves it, this account isn't taken back to the
    /// channel it left; one asked for still counts until Discord shows it.
    #[tokio::test]
    async fn a_mute_is_said_where_discord_has_the_account() {
        let mut tracker = Tracker::from_ready(
            "1".into(),
            &json!({"session_id": "here", "user": {"id": "1"}, "guilds": [
                {"id": "10", "properties": {"name": "Test"}, "channels": []},
            ]}),
            Default::default(),
        );
        let mut join = VoiceJoin::new();
        let place = |join: &VoiceJoin, tracker: &Tracker, guild: &str, channel: &str| {
            join.place(tracker, guild, channel.into())
                .unwrap_or_default()
        };
        assert_eq!(place(&join, &tracker, "10", "11"), "", "in none");
        assert_eq!(place(&join, &tracker, PRIVATE, "20"), "", "nor a DM's");
        let shown = |join: &mut VoiceJoin, tracker: &mut Tracker, channel: &str| {
            let dispatch = Dispatch {
                event: Event::VoiceStateUpdate,
                data: json!({"guild_id": "10", "user_id": "1", "channel_id": channel, "session_id": "here"}),
            };
            join.apply(tracker, &dispatch);
            tracker.apply(&dispatch.event, &dispatch.data);
        };
        shown(&mut join, &mut tracker, "12");
        assert_eq!(place(&join, &tracker, "10", "11"), "12", "moved");

        let (reply, _answer) = oneshot::channel();
        join.start("10".into(), "13".into(), reply);
        assert_eq!(place(&join, &tracker, "10", "13"), "13", "asked for");
        shown(&mut join, &mut tracker, "12");
        assert_eq!(place(&join, &tracker, "10", "13"), "13", "not yet");
        shown(&mut join, &mut tracker, "13");
        shown(&mut join, &mut tracker, "14");
        assert_eq!(place(&join, &tracker, "10", "13"), "14", "moved on");

        let (reply, _answer) = oneshot::channel();
        join.start("10".into(), "15".into(), reply);
        join.fail("no answer");
        assert_eq!(place(&join, &tracker, "10", "15"), "14", "given up");
        let (reply, _answer) = oneshot::channel();
        join.start(PRIVATE.into(), "20".into(), reply);
        assert_eq!(place(&join, &tracker, PRIVATE, "20"), "20", "a DM's");
    }

    /// Joined unmuted, saying so again tells Discord nothing, wherever a bot
    /// moved the account meanwhile; another mute does, and one Discord
    /// doesn't show.
    #[test]
    fn what_discord_was_told_already_isnt_said_again() {
        let tracker = |channel: &str, muted: bool| {
            let mut tracker = Tracker::from_ready(
                "1".into(),
                &json!({"session_id": "here", "user": {"id": "1"}, "guilds": [
                    {"id": "10", "properties": {"name": "Test"}, "channels": []},
                ]}),
                Default::default(),
            );
            let state = json!({"guild_id": "10", "user_id": "1", "channel_id": channel, "session_id": "here", "self_mute": muted});
            tracker.apply(&Event::VoiceStateUpdate, &state);
            tracker
        };
        let voice = |channel: &str, mute: bool| Voice {
            guild: "10".into(),
            channel: Some(channel.into()),
            mute,
            deaf: false,
            video: false,
        };
        let mut said = Said::default();
        let open = tracker("11", false);
        assert!(
            !said.already(&voice("11", false), &open, true),
            "never said"
        );
        said.voice(voice("11", false));
        assert!(said.already(&voice("11", false), &open, false));
        assert!(
            said.already(&voice("12", false), &tracker("12", false), false),
            "moved"
        );
        assert!(
            !said.already(&voice("11", true), &open, false),
            "muted since"
        );
        let muted = tracker("11", true);
        assert!(
            said.already(&voice("11", false), &muted, true),
            "on its way"
        );
        assert!(!said.already(&voice("11", false), &muted, false), "lost");
    }

    /// Left while Discord showed this session nowhere, it leaves once more
    /// if a voice state shows it there after all; not for another client's,
    /// nor once it joined again.
    #[test]
    fn a_call_left_unsaid_is_left_once_discord_shows_it() {
        let tracker = |session: &str| {
            let mut tracker = Tracker::from_ready(
                "1".into(),
                &json!({"session_id": "here", "user": {"id": "1"}, "guilds": [
                    {"id": "10", "properties": {"name": "Test"}, "channels": []},
                ]}),
                Default::default(),
            );
            let state = json!({"guild_id": "10", "user_id": "1", "channel_id": "11", "session_id": session});
            tracker.apply(&Event::VoiceStateUpdate, &state);
            tracker
        };
        let mut said = Said::default();
        assert_eq!(said.still_in(&tracker("here")), None, "never left");
        said.left("10".into());
        assert_eq!(said.still_in(&tracker("phone")), None, "another client's");
        assert_eq!(said.still_in(&tracker("here")).as_deref(), Some("10"));
        assert_eq!(said.still_in(&tracker("here")), None, "once");
        said.left("10".into());
        said.voice(Voice {
            guild: "10".into(),
            channel: Some("11".into()),
            mute: true,
            deaf: false,
            video: false,
        });
        assert_eq!(said.still_in(&tracker("here")), None, "joined again");
    }

    #[test]
    fn answers_a_dm_join_by_its_channel() {
        let (reply, _) = oneshot::channel();
        let waiting = Pending {
            guild: PRIVATE.into(),
            channel: "20".into(),
            reply,
            session_id: None,
            server: None,
        };
        assert!(waiting.answers(&json!({"guild_id": null, "channel_id": "20"})));
        assert!(!waiting.answers(&json!({"guild_id": null, "channel_id": "21"})));
        assert!(!waiting.answers(&json!({"guild_id": "10", "channel_id": "20"})));
    }
}
