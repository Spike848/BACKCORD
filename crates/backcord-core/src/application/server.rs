//! What this account may do in a Discord server, and how the server notifies
//! it: what server, channel and member menus ask before offering a choice.
//! Each looks at the server the latest snapshot shares, rather than copying
//! roles and settings into every room or member.

use super::*;
use crate::chat::{
    DiscordCommand, NotificationChange, Notifications, Permission, ServerNotifications,
    ServerPreview, ServerRole, TagServerAnswer,
};

use crate::chat::NotifyLevel;
#[cfg(feature = "discord")]
use backcord_discord::{marked::MarkedServer, notifications::Level, ready::permission};

/// Server Info: what a Discord server's card shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerInfo {
    pub name: String,
    /// When it was made, in Unix milliseconds, from its id.
    pub created: u64,
    /// Its owner's name, else their id, when known.
    pub owner: Option<String>,
    pub owner_id: Option<String>,
    pub members: Option<u64>,
    pub text_channels: usize,
    pub voice_channels: usize,
    pub categories: usize,
    /// Its roles, @everyone left out.
    pub roles: usize,
    pub verified: bool,
    pub community: bool,
}

/// A server's roles as [`Application::server_roles_kept`] last sorted them,
/// for a view that reads them at every rebuild.
#[derive(Clone, Debug, Default)]
pub struct KeptRoles(
    /// The server they're of, which another takes the place of with any
    /// change, and them.
    #[cfg(feature = "discord")]
    Option<(
        std::sync::Weak<backcord_discord::ready::Server>,
        Arc<[ServerRole]>,
    )>,
);

/// The Discord server and, for a room id, the channel or category a place
/// names: a server id or a room id.
#[cfg(feature = "discord")]
fn place(place: &str) -> Option<(&str, Option<&str>)> {
    match discord::parse_room(place) {
        Some((guild, channel)) => Some((guild, Some(channel))),
        None => discord::parse_server(place).map(|guild| (guild, None)),
    }
}

#[cfg(feature = "discord")]
fn level(level: Level) -> NotifyLevel {
    match level {
        Level::All => NotifyLevel::All,
        Level::Mentions => NotifyLevel::Mentions,
        Level::Nothing => NotifyLevel::Nothing,
    }
}

/// A server's or override's own level, "@mentions + Unreads" where its
/// flags say so.
#[cfg(feature = "discord")]
fn own_level(own: Option<Level>, hybrid: bool) -> Option<NotifyLevel> {
    if hybrid {
        Some(NotifyLevel::Hybrid)
    } else {
        own.map(level)
    }
}

#[cfg(feature = "discord")]
fn bits(permission: Permission) -> u64 {
    match permission {
        Permission::CreateInvite => permission::CREATE_INSTANT_INVITE,
        Permission::Kick => permission::KICK_MEMBERS,
        Permission::Ban => permission::BAN_MEMBERS,
        Permission::Moderate => permission::MODERATE_MEMBERS,
        Permission::ManageRoles => permission::MANAGE_ROLES,
        Permission::ManageChannels => permission::MANAGE_CHANNELS,
        Permission::ManageServer => permission::MANAGE_GUILD,
        Permission::ChangeNickname => permission::CHANGE_NICKNAME,
        Permission::ManageNicknames => permission::MANAGE_NICKNAMES,
        Permission::ViewChannel => permission::VIEW_CHANNEL,
        Permission::SendMessages => permission::SEND_MESSAGES,
        Permission::ReadHistory => permission::READ_MESSAGE_HISTORY,
        Permission::CreatePublicThreads => permission::CREATE_PUBLIC_THREADS,
        Permission::CreatePrivateThreads => permission::CREATE_PRIVATE_THREADS,
        Permission::ManageMessages => permission::MANAGE_MESSAGES,
        Permission::PinMessages => permission::PIN_MESSAGES,
        Permission::SendPolls => permission::SEND_POLLS,
        Permission::ManageThreads => permission::MANAGE_THREADS,
        Permission::Connect => permission::CONNECT,
        Permission::UseActivities => permission::USE_EMBEDDED_ACTIVITIES,
        Permission::SetVoiceStatus => permission::SET_VOICE_CHANNEL_STATUS,
        Permission::Settings => permission::SETTINGS,
        Permission::MuteMembers => permission::MUTE_MEMBERS,
        Permission::DeafenMembers => permission::DEAFEN_MEMBERS,
        Permission::MoveMembers => permission::MOVE_MEMBERS,
        Permission::RequestToSpeak => permission::REQUEST_TO_SPEAK,
        Permission::ViewAuditLog => permission::VIEW_AUDIT_LOG,
        Permission::ViewInsights => permission::VIEW_GUILD_ANALYTICS,
        Permission::ManageExpressions => permission::MANAGE_GUILD_EXPRESSIONS,
        Permission::CreateExpressions => permission::CREATE_GUILD_EXPRESSIONS,
        Permission::UseExternalEmojis => permission::USE_EXTERNAL_EMOJIS,
        Permission::UseExternalStickers => permission::USE_EXTERNAL_STICKERS,
        Permission::CreateEvents => permission::CREATE_EVENTS,
        Permission::ManageEvents => permission::MANAGE_EVENTS,
        Permission::ManageWebhooks => permission::MANAGE_WEBHOOKS,
        Permission::Administrator => permission::ADMINISTRATOR,
    }
}

impl Application {
    /// The Discord server a place names, its channel or category if it
    /// names one, and this account's id.
    #[cfg(feature = "discord")]
    pub(super) fn discord_place<'a>(
        &'a self,
        at: &'a str,
    ) -> Option<(&'a MarkedServer, Option<&'a str>, &'a str)> {
        let snapshot = self.discord.as_ref()?;
        let (guild, channel) = place(at)?;
        let server = snapshot.servers.iter().find(|server| server.id == guild)?;
        Some((server, channel, snapshot.user_id.as_deref()?))
    }

    /// The name of the Discord channel or thread `room`, listed in the
    /// sidebar or not: Discord also tells of threads this account isn't in.
    pub fn channel_name(&self, room: &str) -> Option<String> {
        #[cfg(feature = "discord")]
        if let Some((server, Some(channel), _)) = self.discord_place(room) {
            return server
                .server
                .channel(channel)
                .map(|found| found.name.clone())
                .filter(|name| !name.is_empty());
        }
        let _ = room;
        None
    }

    /// Whether the Discord channel or thread `room` is age-restricted
    /// (NSFW), its channel's for a thread.
    pub fn channel_nsfw(&self, room: &str) -> bool {
        #[cfg(feature = "discord")]
        if let Some((server, Some(channel), _)) = self.discord_place(room)
            && let Some(found) = server.server.channel(channel)
        {
            if found.nsfw {
                return true;
            }
            return found
                .thread
                .as_ref()
                .and(found.parent.as_deref())
                .and_then(|parent| server.server.channel(parent))
                .is_some_and(|parent| parent.nsfw);
        }
        let _ = room;
        false
    }

    /// Server Info: the card of the Discord server `id`, when it's known.
    pub fn server_info(&self, id: &str) -> Option<ServerInfo> {
        #[cfg(feature = "discord")]
        if let Some((server, None, _)) = self.discord_place(id) {
            /// When Discord's snowflakes start, in Unix milliseconds.
            const DISCORD_EPOCH: u64 = 1_420_070_400_000;
            let created = server
                .id
                .parse::<u64>()
                .map_or(0, |snowflake| (snowflake >> 22) + DISCORD_EPOCH);
            let owner = server.owner_id.as_deref().map(|owner| {
                let facts = self.author_facts(id, owner);
                match (facts.display, facts.username) {
                    (Some(display), Some(username)) if display != username => {
                        format!("{display} ({username})")
                    }
                    (_, Some(username)) => username,
                    (Some(display), None) => display,
                    (None, None) => owner.to_owned(),
                }
            });
            return Some(ServerInfo {
                name: server.name.clone(),
                created,
                owner,
                owner_id: server.owner_id.clone(),
                members: server.member_count,
                text_channels: server.text_channels.len(),
                voice_channels: server.voice_channels.len(),
                categories: server.categories.len(),
                roles: server.roles.len().saturating_sub(1),
                verified: server.verified,
                community: server.community,
            });
        }
        let _ = id;
        None
    }

    /// The user id of the owner of the Discord server a place is in, when
    /// it's known.
    pub fn server_owner(&self, place: &str) -> Option<String> {
        #[cfg(feature = "discord")]
        if let Some((server, _, _)) = self.discord_place(place) {
            return server.owner_id.clone();
        }
        // A group DM's creator, whom its member list crowns, as Discord's does.
        #[cfg(feature = "discord")]
        if let Some((_, Some(channel))) = self::place(place)
            && let Some(snapshot) = self.discord.as_ref()
        {
            return snapshot
                .conversations
                .iter()
                .find(|conversation| conversation.id == channel && conversation.group)
                .and_then(|conversation| conversation.owner.clone());
        }
        let _ = place;
        None
    }

    /// [`Self::server_roles`], as `kept` has them while the server didn't
    /// change since.
    pub fn server_roles_kept(&self, place: &str, kept: &mut KeptRoles) -> Arc<[ServerRole]> {
        #[cfg(feature = "discord")]
        if let Some((listed, ..)) = self.discord_place(place) {
            let server = Arc::downgrade(&listed.server);
            if let Some((of, roles)) = &kept.0
                && of.ptr_eq(&server)
            {
                return roles.clone();
            }
            let roles: Arc<[ServerRole]> = self.server_roles(place).into();
            kept.0 = Some((server, roles.clone()));
            return roles;
        }
        let _ = kept;
        self.server_roles(place).into()
    }

    /// A Discord server's roles, highest first, without @everyone; empty for
    /// a place that isn't one, or a server whose roles aren't known.
    pub fn server_roles(&self, place: &str) -> Vec<ServerRole> {
        #[cfg(feature = "discord")]
        if let Some((server, _, _)) = self.discord_place(place) {
            let mut roles: Vec<ServerRole> = server
                .role_names
                .iter()
                .filter(|(id, _)| **id != server.id)
                .map(|(id, name)| ServerRole {
                    id: id.clone(),
                    name: name.clone(),
                    position: server.role_positions.get(id).copied().unwrap_or_default(),
                    color: server.role_colors.get(id).map(|(_, color)| *color),
                    managed: server.managed_roles.contains(id),
                    icon: server
                        .role_icons_allowed
                        .then(|| server.role_icons.get(id).map(|url| url.to_string()))
                        .flatten(),
                    emoji: server
                        .role_icons_allowed
                        .then(|| server.role_emoji.get(id).cloned())
                        .flatten(),
                    gradient: server.role_gradients.get(id).copied(),
                })
                .collect();
            roles.sort_by(|a, b| b.position.cmp(&a.position).then_with(|| a.id.cmp(&b.id)));
            return roles;
        }
        let _ = place;
        vec![]
    }

    /// A gradient or holographic role's other colours for a member with
    /// `roles` in the Discord server `place` names: their highest coloured
    /// role's second colour and, holographic, its third.
    pub fn role_gradient(&self, place: &str, roles: &[String]) -> Option<(u32, Option<u32>)> {
        #[cfg(feature = "discord")]
        if let Some((server, _, _)) = self.discord_place(place) {
            return server.server.gradient(roles);
        }
        let _ = (place, roles);
        None
    }

    /// Whether this account may do what `permission` names in a Discord
    /// server, by its server id, or in a channel or category of it, by its
    /// room id, as its roles and the channel's overwrites say.
    pub fn may(&self, place: &str, permission: Permission) -> bool {
        #[cfg(feature = "discord")]
        if let Some((server, id, me)) = self.discord_place(place) {
            let roles = &server.marks.roles;
            let channel = id.and_then(|id| server.server.channel(id));
            let held = match (channel, id) {
                (Some(channel), _) => server.channel_permissions(channel, me, roles),
                // A category, or a channel BACKCORD doesn't know.
                (None, Some(id)) => server
                    .category_permissions(id, me, roles)
                    .unwrap_or_else(|| server.server_permissions(me, roles)),
                (None, None) => server.server_permissions(me, roles),
            };
            return held & bits(permission) != 0;
        }
        let _ = (place, permission);
        false
    }

    /// Whether the open room lets this account use another server's emoji or
    /// stickers, as `permission` names them: anywhere outside a server, as a
    /// DM is, and in a server's channel as its roles and overwrites say,
    /// which Discord's client asks even of Nitro. Until the server's roles
    /// are known, it may.
    pub(super) fn may_use_external(&self, permission: Permission) -> bool {
        self.may_use_external_in(self.state.selected.as_deref(), permission)
    }

    /// [`Self::may_use_external`] in `room`, the selected one or another.
    pub(super) fn may_use_external_in(&self, room: Option<&str>, permission: Permission) -> bool {
        let Some(room) = room else {
            return true;
        };
        #[cfg(feature = "discord")]
        if let Some((server, Some(_), _)) = self.discord_place(room) {
            return server.roles.is_empty() || self.may(room, permission);
        }
        let _ = (room, permission);
        true
    }

    /// Whether this account may do what `permission` names in the Discord
    /// server a place is in, whatever that channel's overwrites say, as
    /// Discord's member menu asks for Manage Roles.
    pub fn may_in_server(&self, place: &str, permission: Permission) -> bool {
        #[cfg(feature = "discord")]
        if let Some((server, _, _)) = self.discord_place(place) {
            return self.may(&discord::server_id(&server.id), permission);
        }
        self.may(place, permission)
    }

    /// Whether this account outranks `user`, holding `roles`, in the Discord
    /// server a place names, as kicking, banning, timing out, renaming or
    /// changing the roles of someone requires; see
    /// [`backcord_discord::ready::Server::outranks`].
    pub fn outranks(&self, place: &str, user: &str, roles: &[String]) -> bool {
        #[cfg(feature = "discord")]
        if let Some((server, _, me)) = self.discord_place(place) {
            return server.outranks(me, &server.marks.roles, user, roles);
        }
        let _ = (place, user, roles);
        false
    }

    /// The boost level of the Discord server a place names: 0 to 3.
    pub fn premium_tier(&self, place: &str) -> u8 {
        #[cfg(feature = "discord")]
        if let Some((server, _, _)) = self.discord_place(place) {
            return server.premium_tier;
        }
        let _ = place;
        0
    }

    /// Whether this account may give `role` to someone, or take it, in the
    /// Discord server a place names.
    pub fn may_grant(&self, place: &str, role: &str) -> bool {
        #[cfg(feature = "discord")]
        if let Some((server, _, me)) = self.discord_place(place) {
            return server.may_grant(me, &server.marks.roles, role);
        }
        let _ = (place, role);
        false
    }

    /// How a Discord server, by its server id, or a channel or category in
    /// it, by its room id, notifies this account.
    pub fn notifications(&self, place: &str) -> Option<Notifications> {
        #[cfg(feature = "discord")]
        if let Some((server, channel, _)) = self.discord_place(place) {
            let settings = &server.marks.notifications;
            let now = crate::clock::now_ms();
            let server_level = own_level(settings.level, settings.hybrid())
                .unwrap_or_else(|| level(server.default_level));
            // A thread's are its own, from this account's thread member;
            // without a level of its own it notifies as its channel does.
            if let Some(known) = channel.and_then(|channel| server.server.channel(channel))
                && let Some(thread) = known.thread.as_ref()
            {
                let inherited = known
                    .parent
                    .as_deref()
                    .map(|parent| discord::room_id(&server.id, parent))
                    .and_then(|parent| self.notifications(&parent))
                    .map_or(server_level, |parent| {
                        parent.level.unwrap_or(parent.inherited)
                    });
                return Some(Notifications {
                    muted: thread.mute.active(now),
                    muted_until: thread.mute.until.filter(|_| thread.mute.active(now)),
                    level: thread.level.map(level),
                    inherited,
                });
            }
            return Some(match channel {
                Some(channel) => {
                    let own = settings.of(channel);
                    let category = server
                        .text_channels
                        .iter()
                        .chain(&server.voice_channels)
                        .find(|known| known.id == channel)
                        .and_then(|known| known.parent.as_deref());
                    let inherited = category
                        .map(|category| settings.of(category))
                        .and_then(|category| own_level(category.level, category.hybrid()))
                        .unwrap_or(server_level);
                    Notifications {
                        muted: own.mute.active(now),
                        muted_until: own.mute.until.filter(|_| own.mute.active(now)),
                        level: own_level(own.level, own.hybrid()),
                        inherited,
                    }
                }
                None => Notifications {
                    muted: settings.mute.active(now),
                    muted_until: settings.mute.until.filter(|_| settings.mute.active(now)),
                    level: own_level(settings.level, settings.hybrid()),
                    inherited: level(server.default_level),
                },
            });
        }
        let _ = place;
        None
    }

    /// The room id of the category a Discord channel, by its room id, is
    /// listed under, for the menu of the category's heading.
    pub fn category_of(&self, room: &str) -> Option<String> {
        #[cfg(feature = "discord")]
        if let Some((server, Some(channel), _)) = self.discord_place(room) {
            return server
                .text_channels
                .iter()
                .chain(&server.voice_channels)
                .find(|known| known.id == channel)
                .and_then(|known| known.parent.as_deref())
                .filter(|parent| server.categories.contains_key(*parent))
                .map(|parent| discord::room_id(&server.id, parent));
        }
        let _ = room;
        None
    }

    /// How a Discord server notifies this account, with its switches.
    pub fn server_notifications(&self, server: &str) -> Option<ServerNotifications> {
        let own = self.notifications(server)?;
        #[cfg(feature = "discord")]
        if let Some((known, None, _)) = self.discord_place(server) {
            let settings = &known.marks.notifications;
            return Some(ServerNotifications {
                own,
                suppress_everyone: settings.suppress_everyone,
                suppress_roles: settings.suppress_roles,
                hide_muted: settings.hide_muted_channels,
                show_all: known.community.then_some(!settings.follows_only()),
                suppress_highlights: settings.suppress_highlights,
                mute_events: settings.mute_events,
                mobile_push: settings.mobile_push,
            });
        }
        let _ = own;
        None
    }

    /// Asks Discord to change a server's, channel's or category's
    /// notification settings; snapshots show it once Discord confirms it.
    /// A server's own switches change only for a server, and only while
    /// Discord is connected.
    pub(super) fn change_notifications(
        &self,
        place: String,
        change: NotificationChange,
    ) -> Vec<Effect> {
        let server_only = matches!(
            change,
            NotificationChange::HideMuted(_)
                | NotificationChange::SuppressEveryone(_)
                | NotificationChange::SuppressRoles(_)
                | NotificationChange::SuppressHighlights(_)
                | NotificationChange::MuteEvents(_)
                | NotificationChange::MobilePush(_)
        );
        let known = discord::parse_room(&place)
            .filter(|(guild, _)| *guild != discord::DM_GUILD)
            .map(|_| false)
            .or_else(|| discord::parse_server(&place).map(|_| true));
        // A thread's go to its thread member, while this account is in it,
        // which has no default to follow, nor a server's switches.
        if let Some((joined, _)) = self.thread_state(&place) {
            let ours = matches!(
                change,
                NotificationChange::Mute(_) | NotificationChange::Level(Some(_))
            ) && change != NotificationChange::Level(Some(NotifyLevel::Hybrid));
            if !(joined && ours && self.state.discord_online) {
                return vec![];
            }
            return vec![Effect::Backend(Command::Discord(
                DiscordCommand::ThreadNotifications {
                    room: place,
                    change,
                },
            ))];
        }
        let channel_only = change == NotificationChange::Clear;
        match known {
            Some(server)
                if self.state.discord_online
                    && (server || !server_only)
                    && !(server && channel_only) =>
            {
                let flags = self.notification_flags(&place, change);
                vec![Effect::Backend(Command::Discord(
                    DiscordCommand::Notifications {
                        place,
                        change,
                        flags,
                    },
                ))]
            }
            _ => vec![],
        }
    }

    /// The server's or override's flags to write with a change of level or
    /// an override taken off: unreads on every message for "@mentions +
    /// Unreads", else neither unread flag, the rest as they are.
    fn notification_flags(&self, place: &str, change: NotificationChange) -> Option<u64> {
        let hybrid = match change {
            NotificationChange::Level(level) => level == Some(NotifyLevel::Hybrid),
            NotificationChange::Clear => false,
            _ => return None,
        };
        #[cfg(feature = "discord")]
        if let Some((server, channel, _)) = self.discord_place(place) {
            let settings = &server.marks.notifications;
            return Some(match channel {
                Some(channel) => settings.of(channel).preset_flags(hybrid),
                None => settings.preset_flags(hybrid),
            });
        }
        let _ = (place, hybrid);
        None
    }

    /// Asks Discord what a server's card shows, for the card an emoji of it
    /// opens: how many of its members are online, and whether Discover lists
    /// it. A server's answer stands, so a card opened again asks nothing.
    pub(super) fn preview_server(&self, server: String) -> Vec<Effect> {
        if self.state.preview
            || !self.state.discord_online
            || self.state.server_previews.contains_key(&server)
            || Network::of(&server) != Network::Discord
        {
            return vec![];
        }
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::ServerPreview { server },
        ))]
    }

    /// Keeps what Discord said a server's card shows, for the cards that open
    /// again, or says it didn't answer.
    pub(super) fn show_server_preview(
        &mut self,
        server: String,
        result: Result<ServerPreview, String>,
    ) {
        match result {
            Ok(preview) => {
                self.state.server_previews.insert(server, preview);
            }
            Err(error) => {
                tracing::warn!(%error, "could not show what a server's card shows");
            }
        }
    }

    /// Asks Discord for the profile of the server a tag is from, for the
    /// tag's card, which loads until it answers; opened again after a
    /// failure, it tries again. Discord's service answers from what it
    /// fetched in the last minute, so a card opened again soon asks Discord
    /// nothing.
    pub(super) fn open_server_tag(&mut self, server: String) -> Vec<Effect> {
        if self.state.preview || Network::of(&server) != Network::Discord {
            return vec![];
        }
        self.tag_asked = Some(server.clone());
        if !self.state.discord_online {
            let failed = Err("Discord is out of reach".to_owned());
            self.state.tag_server = Some((server, failed));
            return vec![];
        }
        if self
            .state
            .tag_server
            .as_ref()
            .is_some_and(|(asked, answer)| *asked == server && answer.is_err())
        {
            self.state.tag_server = None;
        }
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::TagServer { server },
        ))]
    }

    /// Keeps what Discord said of a tag's server, for its card, unless
    /// another's card opened since. A failure leaves what an earlier answer
    /// for the same server said.
    pub(super) fn show_tag_server(&mut self, server: String, result: TagServerAnswer) {
        if self.tag_asked.as_ref() != Some(&server) {
            return;
        }
        if let Err(error) = &result {
            tracing::debug!(%error, "Discord didn't show a server tag's server");
            if self
                .state
                .tag_server
                .as_ref()
                .is_some_and(|(shown, answer)| *shown == server && answer.is_ok())
            {
                return;
            }
        }
        self.state.tag_server = Some((server, result));
    }
}
