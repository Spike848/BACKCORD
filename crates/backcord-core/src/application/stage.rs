//! A Discord stage the call is on, as Discord's client shows it: its topic
//! over the call, its speakers as the call's tiles and its audience under
//! them, with raised hands; this account's place there, with Request to
//! Speak, Move to Audience and an invitation's yes or no; and, for its
//! moderators (Manage Channels, Mute Members and Move Members on it),
//! starting it with a topic (telling @everyone or not), editing it, ending
//! it, inviting someone to speak or moving them to the audience, and
//! letting @everyone ask to speak; who moderates and how new each is; and
//! a live stage as the channel list shows it. See "Stages" in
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

/// The stage the call is on, as its view shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallStage {
    /// The stage channel's room id.
    pub room: String,
    /// Its topic while it's live; none while nobody started it.
    pub topic: Option<String>,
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
    pub editor: Option<TopicEditor>,
    /// Why Discord didn't make the last change.
    pub error: Option<String>,
}

/// Something done on a stage.
pub enum StageInput {
    /// Opens the topic's dialog: to start the stage, or change its topic;
    /// `false` closes it.
    EditTopic(bool),
    WriteTopic(String),
    /// Starting it tells @everyone, or doesn't.
    Notify(bool),
    SaveTopic,
    End,
    Hand(bool),
    Speak,
    ToAudience,
    /// Invite someone in the audience to speak.
    Invite(String),
    /// Move someone speaking to the audience.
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
                _ => StageRole::Speaker,
            };
            Some(CallStage {
                room: room.to_owned(),
                topic: server.stage(channel).map(|stage| stage.topic.clone()),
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
            let audience = members.map_or(0, |members| {
                members.iter().filter(|member| member.suppressed).count()
            });
            Some(LiveStage {
                topic: stage.topic.clone(),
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
            self.state.stage.editor = None;
            return vec![];
        };
        let change = match input {
            StageInput::EditTopic(open) => {
                self.state.stage.editor = (open && stage.moderator).then(|| TopicEditor {
                    starting: stage.topic.is_none(),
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
            StageInput::WriteTopic(topic) => {
                if let Some(editor) = self.state.stage.editor.as_mut().filter(|e| !e.busy) {
                    editor.topic = topic.chars().take(STAGE_TOPIC_LIMIT).collect();
                    editor.error = None;
                }
                return vec![];
            }
            StageInput::SaveTopic => {
                let Some(editor) = self.state.stage.editor.as_mut().filter(|e| e.ready()) else {
                    return vec![];
                };
                editor.busy = true;
                let topic = editor.topic.trim().to_owned();
                // Someone else, or a first try refused halfway, may have
                // started it meanwhile: a channel takes one stage.
                editor.starting = stage.topic.is_none();
                if editor.starting {
                    StageChange::Start {
                        topic,
                        notify: editor.notify,
                    }
                } else {
                    StageChange::Topic(topic)
                }
            }
            StageInput::End if stage.moderator && stage.topic.is_some() => StageChange::End,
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
        self.state.stage.error = None;
        vec![Effect::Backend(Command::Discord(DiscordCommand::Stage {
            room: stage.room,
            change,
        }))]
    }

    pub(super) fn stage_changed(&mut self, change: StageChange, result: Result<(), String>) {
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
