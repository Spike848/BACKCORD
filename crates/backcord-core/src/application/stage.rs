//! A Discord stage the call is on, as Discord's client shows it: its topic
//! over the call, its speakers as the call's tiles and its audience under
//! them, with raised hands; this account's place there, with Request to
//! Speak, Move to Audience and an invitation's yes or no; and, for its
//! moderators (Manage Channels, Mute Members and Move Members on it),
//! starting it with a topic (telling @everyone or not), editing it, ending
//! it, inviting someone to speak or moving them to the audience, and
//! letting @everyone ask to speak; who moderates and how new each is; and
//! a live stage as the channel list shows it, and the scheduled event it's
//! of; and the notification of an invitation to speak. A change waits for Discord's
//! answer before it's asked again. See "Stages" in
//! docs/discord/voice.md.

use super::*;
use crate::chat::StageChange;

/// The longest topic Discord takes.
pub const STAGE_TOPIC_LIMIT: usize = 120;

/// Where this account is on a stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageRole {
    Speaker,
    /// In the audience, its hand raised or not.
    Audience {
        hand: bool,
    },
    /// Invited to speak, not yet said yes or no.
    Invited,
}

/// A scheduled event of a stage: its Discord id and its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedEvent {
    pub id: String,
    pub name: String,
}

/// The stage the call is on, as its view shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallStage {
    /// The stage channel's room id.
    pub room: String,
    /// Its topic while it's live; none while nobody started it.
    pub topic: Option<String>,
    /// The scheduled event it's of, while it's live.
    pub event: Option<NamedEvent>,
    /// This account moderates it.
    pub moderator: bool,
    /// This account may ask to speak.
    pub may_request: bool,
    pub role: StageRole,
    /// This account may tell @everyone as it starts the stage: Mention
    /// @everyone on it.
    pub may_notify: bool,
    /// @everyone may ask to speak on it, as the server's and the channel's
    /// permissions say: the moderators' Allow requests to speak from
    /// @everyone.
    pub everyone_requests: bool,
    /// More are on it than its server lets be on a stage showing video
    /// (`max_stage_video_channel_users`, which boosts raise): no camera or
    /// stream may start.
    pub video_full: bool,
}

/// What a stage's audience shows beside someone, as Discord's client
/// tells its moderators who asks to speak.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// Their account was made in the last week.
    NewToDiscord,
    /// A guest, let into the stage alone by a guest invite (the member's
    /// flag `IS_GUEST`): Discord's Visitor (Non-Member).
    Visitor,
    /// They joined the server in the last week.
    NewMember,
    WithRoles,
    Member,
}

/// Someone on the stage the call is on, as its view marks them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StagePerson {
    /// Manage Channels, Mute Members and Move Members on it: a Stage
    /// Moderator.
    pub moderator: bool,
    pub standing: Standing,
}

/// A live stage, as the channel list shows it under its channel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveStage {
    pub topic: String,
    /// The scheduled event it's of.
    pub event: Option<NamedEvent>,
    /// How many speak, and how many listen in its audience.
    pub speakers: usize,
    pub audience: usize,
}

/// A week, in milliseconds: how new an account or a member is "new".
#[cfg_attr(
    not(feature = "discord"),
    allow(dead_code, reason = "only Discord uses it")
)]
const NEW_MS: u64 = 7 * 24 * 60 * 60 * 1000;

/// Starting a stage, or changing its topic, while its dialog is open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TopicEditor {
    pub topic: String,
    /// Starting it, rather than changing a live one's topic.
    pub starting: bool,
    /// Starting it tells @everyone (`send_start_notification`).
    pub notify: bool,
    /// The channel's scheduled event that's due, as it opened to start the
    /// stage, and whether it starts as that event.
    pub due: Option<NamedEvent>,
    pub for_event: bool,
    pub busy: bool,
    pub error: Option<String>,
}

impl TopicEditor {
    pub fn ready(&self) -> bool {
        let length = self.topic.trim().chars().count();
        !self.busy && (1..=STAGE_TOPIC_LIMIT).contains(&length)
    }
}

/// What the stage's controls keep.
#[derive(Clone, Debug, Default)]
pub struct StageState {
    /// The stage all this is about: on another, none of it holds.
    pub room: Option<String>,
    pub editor: Option<TopicEditor>,
    /// End Stage's question is open.
    pub ending: bool,
    /// The changes Discord hasn't answered yet: none is sent twice.
    pub waiting: Vec<StageChange>,
    /// Why Discord didn't make the last change.
    pub error: Option<String>,
}

/// Something done on a stage.
#[derive(Clone, Debug)]
pub enum StageInput {
    /// Opens the topic's dialog: to start the stage, or change its topic;
    /// `false` closes it.
    EditTopic(bool),
    WriteTopic(String),
    /// Starting it tells @everyone, or doesn't.
    Notify(bool),
    /// Starting it starts the event that's due, or doesn't.
    ForEvent(bool),
    SaveTopic,
    /// Asks whether to end the stage; `false` closes the question.
    AskEnd(bool),
    End,
    Hand(bool),
    Speak,
    ToAudience,
    /// Invite someone in the audience to speak.
    Invite(String),
    /// Move someone speaking to the audience, or lower the hand of someone
    /// in it: a request to speak refused.
    MoveToAudience(String),
    /// Let @everyone ask to speak, or not, as a moderator.
    EveryoneRequests(bool),
    DismissError,
}

impl Application {
    /// The stage the call is on, if it's on one.
    pub fn call_stage(&self) -> Option<CallStage> {
        #[cfg(feature = "discord")]
        {
            let voice = &self.state.voice;
            if !voice.active() {
                return None;
            }
            let room = voice.room.as_deref()?;
            let (server, Some(channel), me) = self.discord_place(room)? else {
                return None;
            };
            server
                .voice_channels
                .iter()
                .find(|found| found.id == channel && found.stage)?;
            let may = |permission| self.may(room, permission);
            use backcord_discord::ready::permission::{MENTION_EVERYONE, REQUEST_TO_SPEAK};
            let held = server
                .server
                .channel(channel)
                .map(|found| {
                    let mine = server.channel_permissions(found, me, &server.marks.roles);
                    // No role and no overwrite of its own: @everyone's.
                    (mine, server.channel_permissions(found, "0", &[]))
                })
                .unwrap_or_default();
            let local = voice.participants.iter().find(|person| person.local);
            let role = match local {
                Some(person) if person.audience => StageRole::Audience {
                    hand: person.requested_to_speak.is_some(),
                },
                Some(person) if person.invited() => StageRole::Invited,
                Some(_) => StageRole::Speaker,
                // Not there yet: whoever joins a stage joins its audience.
                None => StageRole::Audience { hand: false },
            };
            Some(CallStage {
                room: room.to_owned(),
                topic: server.stage(channel).map(|stage| stage.topic.clone()),
                event: server
                    .stage(channel)
                    .and_then(|stage| self.named_event(room, stage.event.as_deref()?)),
                moderator: may(crate::chat::Permission::ManageChannels)
                    && may(crate::chat::Permission::MuteMembers)
                    && may(crate::chat::Permission::MoveMembers),
                may_request: may(crate::chat::Permission::RequestToSpeak),
                role,
                may_notify: held.0 & MENTION_EVERYONE != 0,
                everyone_requests: held.1 & REQUEST_TO_SPEAK != 0,
                video_full: server.stage_video_limit > 0
                    && voice.participants.len() > server.stage_video_limit as usize,
            })
        }
        #[cfg(not(feature = "discord"))]
        None
    }

    /// Someone on the stage `room` is: whether they moderate it, and how
    /// new they are to it, as its audience marks them.
    pub fn stage_person(&self, room: &str, user: &str) -> Option<StagePerson> {
        #[cfg(feature = "discord")]
        {
            use backcord_discord::ready::permission::{
                MANAGE_CHANNELS, MOVE_MEMBERS, MUTE_MEMBERS,
            };
            let (server, Some(channel), _) = self.discord_place(room)? else {
                return None;
            };
            let channel = server.server.channel(channel)?;
            let names = self.discord.as_ref()?.names.read();
            let roles = names.roles(&server.id, user);
            let wanted = MANAGE_CHANNELS | MUTE_MEMBERS | MOVE_MEMBERS;
            let moderator = server.channel_permissions(channel, user, roles) & wanted == wanted;
            let now = crate::clock::now_ms();
            let standing =
                if now.saturating_sub(backcord_discord::message::snowflake_ms(user)) < NEW_MS {
                    Standing::NewToDiscord
                } else if names.is_guest(&server.id, user) {
                    Standing::Visitor
                } else if names
                    .joined_at(&server.id, user)
                    .is_some_and(|joined| now.saturating_sub(joined) < NEW_MS)
                {
                    Standing::NewMember
                } else if roles.is_empty() {
                    Standing::Member
                } else {
                    Standing::WithRoles
                };
            Some(StagePerson {
                moderator,
                standing,
            })
        }
        #[cfg(not(feature = "discord"))]
        {
            let _ = (room, user);
            None
        }
    }

    /// Whether someone in the Discord server of `place` is a guest there,
    /// whom a guest invite let into one voice channel: their name says
    /// (Guest) in its call, as Discord's client says it.
    pub fn discord_guest(&self, place: &str, user: &str) -> bool {
        #[cfg(feature = "discord")]
        {
            self.discord_place(place).is_some_and(|(server, _, _)| {
                self.discord
                    .as_ref()
                    .is_some_and(|snapshot| snapshot.names.read().is_guest(&server.id, user))
            })
        }
        #[cfg(not(feature = "discord"))]
        {
            let _ = (place, user);
            false
        }
    }

    /// The stage live on the stage channel `room`, with who is on it,
    /// known without joining.
    pub fn live_stage(&self, room: &str) -> Option<LiveStage> {
        #[cfg(feature = "discord")]
        {
            let (server, Some(channel), _) = self.discord_place(room)? else {
                return None;
            };
            let stage = server.stage(channel)?;
            let members = self.discord.as_ref()?.voice.get(channel);
            let all = members.map_or(0, Vec::len);
            // One invited listens on until they say yes.
            let audience = members.map_or(0, |members| {
                members
                    .iter()
                    .filter(|member| member.suppressed || member.requested_to_speak.is_some())
                    .count()
            });
            Some(LiveStage {
                topic: stage.topic.clone(),
                event: stage
                    .event
                    .as_deref()
                    .and_then(|event| self.named_event(room, event)),
                speakers: all - audience,
                audience,
            })
        }
        #[cfg(not(feature = "discord"))]
        {
            let _ = room;
            None
        }
    }

    /// The scheduled event `event` of the server the room `room` is in, by its
    /// Discord id; none once it has ended.
    #[cfg_attr(
        not(feature = "discord"),
        allow(dead_code, reason = "only Discord uses it")
    )]
    fn named_event(&self, room: &str, event: &str) -> Option<NamedEvent> {
        self.state
            .servers
            .iter()
            .find(|server| server.channels.iter().any(|known| known == room))?
            .events
            .iter()
            .find(|known| known.id == event)
            .map(|known| NamedEvent {
                id: known.id.clone(),
                name: known.name.clone(),
            })
    }

    /// The scheduled event of the stage channel `room` that's due, from
    /// [`EVENT_UPCOMING`] before its start, when this account may start it.
    fn event_due(&self, room: &str) -> Option<NamedEvent> {
        let now = i64::try_from(crate::clock::now_ms() / 1000).unwrap_or(i64::MAX);
        let server = self
            .state
            .servers
            .iter()
            .find(|server| server.channels.iter().any(|known| known == room))?;
        server
            .events
            .iter()
            .filter(|event| {
                !event.active
                    && event.kind == EVENT_STAGE
                    && event.room.as_deref() == Some(room)
                    && now >= event.start - EVENT_UPCOMING
                    && self.may_manage_event(&server.id, event)
            })
            .min_by_key(|event| event.start)
            .map(|event| NamedEvent {
                id: event.id.clone(),
                name: event.name.clone(),
            })
    }

    /// The stage this account is invited to speak on, by its room id, until
    /// it answers or the invitation is taken back.
    pub fn speak_invitation(&self) -> Option<&str> {
        self.speak_invited.as_ref().map(|(room, _)| room.as_str())
    }

    /// The call changed: an invitation to speak on its stage notifies once,
    /// unless in Do Not Disturb. Discord doesn't say who invited. While the
    /// call reconnects its people are unknown, and the invitation stands.
    pub(super) fn tell_invitation(&mut self) -> Vec<Effect> {
        let voice = &self.state.voice;
        let Some(room) = voice.room.clone().filter(|_| voice.active()) else {
            self.speak_invited = None;
            return vec![];
        };
        let Some(me) = voice.participants.iter().find(|person| person.local) else {
            if self.speak_invitation().is_some_and(|told| told != room) {
                self.speak_invited = None;
            }
            return vec![];
        };
        let asked = me.requested_to_speak.filter(|_| me.invited());
        let Some(at) = asked.filter(|_| self.is_stage(&room)) else {
            self.speak_invited = None;
            return vec![];
        };
        let invitation = Some((room, at));
        if self.speak_invited == invitation {
            return vec![];
        }
        self.speak_invited = invitation;
        self.standing_invitation()
            .map(Effect::Notify)
            .into_iter()
            .collect()
    }

    /// The notification of the invitation to speak that stands, if any, as
    /// it's told, and again once App Lock opens, which took it away; none in
    /// Do Not Disturb.
    pub fn standing_invitation(&self) -> Option<chat::Alert> {
        let state = &self.state;
        let (room, _) = self.speak_invited.as_ref()?;
        if state.do_not_disturb() {
            return None;
        }
        let name = state
            .rooms
            .iter()
            .find(|known| known.id == *room)
            .map_or_else(String::new, |known| known.name.clone());
        let server = state
            .servers
            .iter()
            .find(|server| server.channels.contains(room));
        let body = match server {
            Some(server) => format!("{name} ({})", server.name),
            None => name,
        };
        Some(chat::Alert {
            room: room.clone(),
            title: "You're invited to speak.".into(),
            body,
            picture: None,
            call: false,
            mention: false,
            relationship: false,
            friend: None,
            event: false,
            notice: Some(chat::OwnNotice::Invited),
            english_body: false,
        })
    }

    /// The first live stage of the Discord server `server` this account sees
    /// and isn't on, by its room id, with its topic: the channel list's top
    /// says it.
    pub fn stage_to_hear(&self, server: &str) -> Option<(String, String)> {
        #[cfg(feature = "discord")]
        {
            let (server, _, _) = self.discord_place(server)?;
            let voice = &self.state.voice;
            let here = voice.room.as_deref().filter(|_| voice.active());
            server.stages.iter().find_map(|stage| {
                let room = crate::discord::room_id(&server.id, &stage.channel);
                let seen = self
                    .state
                    .rooms
                    .iter()
                    .any(|known| known.id == room && !known.locked);
                (seen && here != Some(room.as_str())).then(|| (room, stage.topic.clone()))
            })
        }
        #[cfg(not(feature = "discord"))]
        {
            let _ = server;
            None
        }
    }

    /// Why this account may start no camera nor stream on the stage the
    /// call is on: only its speakers may, and none while more are on it than
    /// its server's video stages take.
    fn stage_video_refused(&self) -> Option<&'static str> {
        let stage = self.call_stage()?;
        if stage.role != StageRole::Speaker {
            Some("Only speakers can share video on a Stage.")
        } else if stage.video_full {
            Some(
                "This Stage has reached its audience limit for Video Stages. To enable Video and Go Live, upgrade to the next Boost level.",
            )
        } else {
            None
        }
    }

    /// Why this account may start no camera nor stream in the call: the
    /// stage's reasons, or a server's channel that doesn't give it Video,
    /// where Discord would only refuse once asked. A DM's call always takes
    /// them, and so does a channel not known yet.
    pub fn video_refused(&self) -> Option<&'static str> {
        #[cfg(feature = "discord")]
        {
            use backcord_discord::ready::permission::STREAM;
            let voice = &self.state.voice;
            let held = voice
                .room
                .as_deref()
                .filter(|_| voice.active())
                .and_then(|room| self.discord_place(room))
                .and_then(|(server, channel, me)| {
                    let found = server.server.channel(channel?)?;
                    Some(server.channel_permissions(found, me, &server.marks.roles))
                });
            if held.is_some_and(|held| held & STREAM == 0) {
                return Some("You need the Video permission to use your camera or go live here.");
            }
        }
        self.stage_video_refused()
    }

    /// What someone's menu offers on the stage `place` the call is on:
    /// Invite to Speak for a listener or Move to Audience for a speaker (or
    /// one invited, taking the invitation back), as a moderator; Move to
    /// Audience for this account as it speaks.
    #[cfg_attr(
        not(feature = "discord"),
        allow(dead_code, reason = "only Discord uses it")
    )]
    pub(super) fn stage_choice(&self, place: &str, user: &str) -> Option<MenuChoice> {
        let stage = self.call_stage().filter(|stage| stage.room == place)?;
        let person = self
            .state
            .voice
            .participants
            .iter()
            .find(|person| person.id == user)?;
        if person.local {
            (stage.role == StageRole::Speaker).then_some(MenuChoice::MoveToAudience)
        } else if !stage.moderator {
            None
        } else if person.audience {
            Some(MenuChoice::InviteToSpeak)
        } else {
            Some(MenuChoice::MoveToAudience)
        }
    }

    /// The change that lets @everyone ask to speak on the stage `room`, or
    /// not: their overwrite there, with Request to Speak allowed or denied
    /// and the rest kept.
    fn everyone_overwrite(&self, room: &str, allow: bool) -> Option<StageChange> {
        #[cfg(feature = "discord")]
        {
            use backcord_discord::ready::permission::REQUEST_TO_SPEAK;
            let (server, Some(channel), _) = self.discord_place(room)? else {
                return None;
            };
            let (allowed, denied) = server
                .server
                .channel(channel)?
                .overwrites
                .iter()
                .find(|overwrite| !overwrite.member && overwrite.id == server.id)
                .map_or((0, 0), |overwrite| (overwrite.allow, overwrite.deny));
            Some(if allow {
                StageChange::EveryoneRequests {
                    allow: allowed | REQUEST_TO_SPEAK,
                    deny: denied & !REQUEST_TO_SPEAK,
                }
            } else {
                StageChange::EveryoneRequests {
                    allow: allowed & !REQUEST_TO_SPEAK,
                    deny: denied | REQUEST_TO_SPEAK,
                }
            })
        }
        #[cfg(not(feature = "discord"))]
        {
            let _ = (room, allow);
            None
        }
    }

    pub(super) fn stage_input(&mut self, input: StageInput) -> Vec<Effect> {
        let Some(stage) = self.call_stage() else {
            self.state.stage = StageState::default();
            return vec![];
        };
        if self.state.stage.room.as_deref() != Some(stage.room.as_str()) {
            self.state.stage = StageState {
                room: Some(stage.room.clone()),
                ..StageState::default()
            };
        }
        let change = match input {
            StageInput::AskEnd(ask) => {
                self.state.stage.ending = ask && stage.moderator && stage.topic.is_some();
                return vec![];
            }
            StageInput::EditTopic(open) => {
                let starting = stage.topic.is_none();
                let due = (open && starting)
                    .then(|| self.event_due(&stage.room))
                    .flatten();
                self.state.stage.editor = (open && stage.moderator).then(|| TopicEditor {
                    starting,
                    due,
                    topic: stage.topic.clone().unwrap_or_default(),
                    ..TopicEditor::default()
                });
                return vec![];
            }
            StageInput::Notify(notify) => {
                if let Some(editor) = self.state.stage.editor.as_mut().filter(|e| !e.busy) {
                    editor.notify = notify && stage.may_notify;
                }
                return vec![];
            }
            // Its name is the topic, unless one is written already.
            StageInput::ForEvent(on) => {
                if let Some(editor) = self.state.stage.editor.as_mut().filter(|e| !e.busy)
                    && let Some(due) = &editor.due
                {
                    if on && editor.topic.trim().is_empty() {
                        editor.topic = due.name.chars().take(STAGE_TOPIC_LIMIT).collect();
                    }
                    editor.for_event = on;
                    editor.error = None;
                }
                return vec![];
            }
            StageInput::WriteTopic(topic) => {
                if let Some(editor) = self.state.stage.editor.as_mut().filter(|e| !e.busy) {
                    editor.topic = topic.chars().take(STAGE_TOPIC_LIMIT).collect();
                    editor.error = None;
                }
                return vec![];
            }
            StageInput::SaveTopic => {
                // As it is now: deleted, moved or started since the dialog
                // opened, the stage starts without it.
                let due = self.event_due(&stage.room);
                let Some(editor) = self.state.stage.editor.as_mut().filter(|e| e.ready()) else {
                    return vec![];
                };
                editor.busy = true;
                let topic = editor.topic.trim().to_owned();
                // Someone else, or a first try refused halfway, may have
                // started it meanwhile: a channel takes one stage.
                editor.starting = stage.topic.is_none();
                if editor.due.as_ref().map(|event| &event.id) != due.as_ref().map(|event| &event.id)
                {
                    editor.due = None;
                    editor.for_event = false;
                }
                if editor.starting {
                    StageChange::Start {
                        topic,
                        notify: editor.notify,
                        event: editor
                            .due
                            .as_ref()
                            .filter(|_| editor.for_event)
                            .map(|due| due.id.clone()),
                    }
                } else {
                    StageChange::Topic(topic)
                }
            }
            // Only as its question's answer: one asked on another stage,
            // whose dialog closed as the call moved, ends nothing here.
            StageInput::End
                if self.state.stage.ending && stage.moderator && stage.topic.is_some() =>
            {
                self.state.stage.ending = false;
                self.ended_event = stage.event.as_ref().map(|event| event.id.clone());
                StageChange::End
            }
            StageInput::Hand(raise)
                if matches!(stage.role, StageRole::Audience { .. })
                    && (stage.may_request || !raise) =>
            {
                StageChange::Hand(raise)
            }
            // Saying yes, or a moderator stepping up.
            StageInput::Speak
                if stage.role == StageRole::Invited
                    || (stage.moderator && stage.role != StageRole::Speaker) =>
            {
                StageChange::Speak
            }
            StageInput::ToAudience if stage.role != (StageRole::Audience { hand: false }) => {
                StageChange::Audience
            }
            StageInput::Invite(user) if stage.moderator => StageChange::Invite(user),
            StageInput::MoveToAudience(user) if stage.moderator => StageChange::ToAudience(user),
            StageInput::EveryoneRequests(allow)
                if stage.moderator && allow != stage.everyone_requests =>
            {
                match self.everyone_overwrite(&stage.room, allow) {
                    Some(change) => change,
                    None => return vec![],
                }
            }
            StageInput::DismissError => {
                self.state.stage.error = None;
                return vec![];
            }
            _ => return vec![],
        };
        if self.state.stage.waiting.contains(&change) {
            return vec![];
        }
        self.state.stage.waiting.push(change.clone());
        self.state.stage.error = None;
        vec![Effect::Backend(Command::Discord(DiscordCommand::Stage {
            room: stage.room,
            change,
        }))]
    }

    /// Discord's answer to a change on the stage `room`: one nothing here
    /// waits for, as after the call moved to another stage, says nothing.
    pub(super) fn stage_changed(
        &mut self,
        room: &str,
        change: StageChange,
        result: Result<(), String>,
    ) {
        // The stage goes on, and its event.
        if change == StageChange::End && result.is_err() {
            self.ended_event = None;
        }
        let kept = &mut self.state.stage;
        if kept.room.as_deref() != Some(room) || !kept.waiting.contains(&change) {
            return;
        }
        kept.waiting.retain(|asked| *asked != change);
        let topic = matches!(change, StageChange::Start { .. } | StageChange::Topic(_));
        match result {
            Ok(()) if topic => self.state.stage.editor = None,
            Ok(()) => {}
            Err(error) => match self.state.stage.editor.as_mut().filter(|_| topic) {
                Some(editor) => {
                    editor.busy = false;
                    editor.error = Some(error);
                }
                None => self.state.stage.error = Some(error),
            },
        }
    }
}
