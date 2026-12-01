//! Discord's announcement channels: Publish, which sends a message to the
//! servers that follow its channel, after asking as Discord's client does;
//! and Follow, which picks a server and a text channel this account
//! manages webhooks in and follows the channel into it. See "Announcement
//! channels" in docs/discord/servers.md.

use super::*;

/// Publish's question, about a message by item, in its room.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublishDialog {
    pub item: String,
    pub room: String,
    pub sending: bool,
    pub error: Option<String>,
}

/// Follow's dialog, for an announcement channel by room id.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FollowDialog {
    pub room: String,
    /// The channel's and its server's names.
    pub name: String,
    pub server_name: String,
    /// The server chosen, by server id, and the channel in it, by room id.
    pub server: Option<String>,
    pub into: Option<String>,
    pub sending: bool,
    pub error: Option<String>,
    /// Discord followed it: the dialog says so until closed.
    pub followed: bool,
}

/// A server or channel Follow offers: its id and name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FollowTarget {
    pub id: String,
    pub name: String,
}

/// What's done with Publish's question.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PublishAction {
    /// Ask before publishing a message, by item.
    Ask(String),
    Confirm,
    Cancel,
}

/// What's done in Follow's dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FollowAction {
    /// Open it for an announcement channel, by room id.
    Open(String),
    /// A server chosen, by server id; a channel in it, by room id.
    Server(String),
    Channel(String),
    Confirm,
    Close,
}

impl Application {
    /// Whether a room is a Discord announcement channel.
    pub fn is_announcement(&self, room: &str) -> bool {
        #[cfg(feature = "discord")]
        if let Some((server, Some(id), _)) = self.discord_place(room) {
            return server
                .server
                .channel(id)
                .is_some_and(|channel| channel.announcement && channel.thread.is_none());
        }
        let _ = room;
        false
    }

    /// The servers Follow offers: those with a text channel this account
    /// may manage webhooks in, in the rail's order.
    pub fn follow_servers(&self) -> Vec<FollowTarget> {
        self.state
            .servers
            .iter()
            .filter(|server| server.discord && !self.follow_channels(&server.id).is_empty())
            .map(|server| FollowTarget {
                id: server.id.clone(),
                name: server.name.clone(),
            })
            .collect()
    }

    /// The text channels of a server, by server id, that Follow may post
    /// into: those this account may manage webhooks in, as Discord's
    /// client lists them.
    pub fn follow_channels(&self, server: &str) -> Vec<FollowTarget> {
        #[cfg(feature = "discord")]
        if let Some((known, None, me)) = self.discord_place(server) {
            use backcord_discord::ready::permission;
            return known
                .server
                .text_channels
                .iter()
                .filter(|channel| channel.thread.is_none() && channel.forum.is_none())
                .filter(|channel| {
                    let held = known.channel_permissions(channel, me, &known.marks.roles);
                    held & permission::VIEW_CHANNEL != 0 && held & permission::MANAGE_WEBHOOKS != 0
                })
                .map(|channel| FollowTarget {
                    id: discord::room_id(&known.id, &channel.id),
                    name: channel.name.clone(),
                })
                .collect();
        }
        let _ = server;
        vec![]
    }

    pub(super) fn publish_action(&mut self, action: PublishAction) -> Vec<Effect> {
        match action {
            PublishAction::Ask(item) => {
                let Some(room) = self
                    .state
                    .message(&item)
                    .filter(|message| message.can_publish)
                    .and(self.state.room_of(&item))
                    .cloned()
                else {
                    return vec![];
                };
                self.state.publish = Some(PublishDialog {
                    item,
                    room,
                    sending: false,
                    error: None,
                });
                vec![]
            }
            PublishAction::Cancel => {
                if self
                    .state
                    .publish
                    .as_ref()
                    .is_some_and(|asked| !asked.sending)
                {
                    self.state.publish = None;
                }
                vec![]
            }
            PublishAction::Confirm => {
                let Some(asked) = self.state.publish.as_mut().filter(|asked| !asked.sending) else {
                    return vec![];
                };
                let Some(message) = asked.item.strip_prefix("d:").map(str::to_owned) else {
                    return vec![];
                };
                asked.sending = true;
                asked.error = None;
                vec![Effect::Backend(Command::Discord(DiscordCommand::Publish {
                    room: asked.room.clone(),
                    message,
                }))]
            }
        }
    }

    pub(super) fn published(&mut self, result: Result<(), String>) {
        let Some(asked) = self.state.publish.as_mut() else {
            return;
        };
        match result {
            Ok(()) => self.state.publish = None,
            Err(error) => {
                asked.sending = false;
                asked.error = Some(error);
            }
        }
    }

    pub(super) fn follow_action(&mut self, action: FollowAction) -> Vec<Effect> {
        if let FollowAction::Open(room) = action {
            if !self.is_announcement(&room) || !self.state.discord_online {
                return vec![];
            }
            let server_name = discord::parse_room(&room)
                .map(|(guild, _)| discord::server_id(guild))
                .and_then(|server| {
                    self.state
                        .servers
                        .iter()
                        .find(|known| known.id == server)
                        .map(|known| known.name.clone())
                })
                .unwrap_or_default();
            self.state.follow = Some(FollowDialog {
                name: self.channel_title(&room),
                server_name,
                room,
                ..Default::default()
            });
            return vec![];
        }
        let offered = match &action {
            FollowAction::Server(server) => self
                .follow_servers()
                .iter()
                .any(|known| known.id == *server),
            FollowAction::Channel(into) => self
                .state
                .follow
                .as_ref()
                .and_then(|dialog| dialog.server.as_deref())
                .is_some_and(|server| {
                    self.follow_channels(server)
                        .iter()
                        .any(|known| known.id == *into)
                }),
            _ => true,
        };
        let Some(dialog) = self.state.follow.as_mut() else {
            return vec![];
        };
        if dialog.sending && action != FollowAction::Close {
            return vec![];
        }
        match action {
            FollowAction::Open(_) => {}
            FollowAction::Server(server) => {
                if offered && dialog.server.as_ref() != Some(&server) {
                    dialog.server = Some(server);
                    dialog.into = None;
                    dialog.error = None;
                }
            }
            FollowAction::Channel(into) => {
                if offered {
                    dialog.into = Some(into);
                    dialog.error = None;
                }
            }
            FollowAction::Confirm => {
                let Some(into) = dialog.into.clone().filter(|_| !dialog.followed) else {
                    return vec![];
                };
                dialog.sending = true;
                dialog.error = None;
                return vec![Effect::Backend(Command::Discord(
                    DiscordCommand::FollowAnnouncements {
                        room: dialog.room.clone(),
                        into,
                    },
                ))];
            }
            FollowAction::Close => {
                if !dialog.sending {
                    self.state.follow = None;
                }
            }
        }
        vec![]
    }

    pub(super) fn followed_announcements(&mut self, result: Result<(), String>) {
        let Some(dialog) = self.state.follow.as_mut() else {
            return;
        };
        dialog.sending = false;
        match result {
            Ok(()) => dialog.followed = true,
            Err(error) => dialog.error = Some(error),
        }
    }
}
