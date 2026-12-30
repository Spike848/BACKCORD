//! The menus of Discord servers, their categories and their channels: what
//! they offer beyond a conversation's menu, by what this account may do
//! there and how the server notifies it. A server's header opens the same
//! choices as its menu in the rail, in the order Discord's dropdown has.

use super::*;
use crate::chat::{ChannelKind, ChannelOverwrite, ChannelSettings, Permission, RoleMember};

/// A Discord thread's state, as its menu and composer show it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ThreadStatus {
    /// Closed, by hand or after its quiet: Discord's `archived`.
    pub archived: bool,
    /// Only moderators write in it or open it again.
    pub locked: bool,
    /// A forum post, which Discord's words call a post.
    pub post: bool,
    /// This account may manage threads there: lock and unlock them, and
    /// open a locked one.
    pub manages: bool,
    /// This account started it.
    pub owns: bool,
}

/// A Discord category as the channel list heads its channels with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListedCategory {
    /// Its room id, which its menu takes.
    pub id: String,
    pub name: String,
    /// No channel sits in it, so it shows as its heading alone.
    pub empty: bool,
}

/// Why Leave thread, or Following on a post, does nothing on a closed one.
const LEAVE_CLOSED_THREAD: &str = "This thread is closed, and Discord lets nobody leave a closed thread. You can leave it once it's open again.";
const LEAVE_CLOSED_POST: &str = "This post is closed, and Discord lets nobody stop following a closed post. You can once it's open again.";

/// How long what Channel Peek read of a room shows again without asking.
const PEEK_FRESH: std::time::Duration = std::time::Duration::from_secs(20);

/// The server menu's choices its header's dropdown lists, in its order.
const HEADER: [MenuChoice; 12] = [
    MenuChoice::Invite,
    MenuChoice::ServerSettings,
    MenuChoice::CreateChannel,
    MenuChoice::CreateCategory,
    MenuChoice::ServerNotifications,
    MenuChoice::PrivacySettings,
    MenuChoice::EditServerProfile,
    MenuChoice::ShowAllChannels,
    MenuChoice::HideMuted,
    MenuChoice::ChannelsRoles,
    MenuChoice::LeaveServer,
    MenuChoice::CopyId,
];

/// Asks before leaving a Discord server or group DM.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveDialog {
    /// The server's or group's id and name.
    pub place: String,
    pub name: String,
    /// A group DM, which its dialog offers to leave `silent`ly, without
    /// telling its other members.
    pub group: bool,
    pub silent: bool,
    /// How many of a group's people this account blocked: leaving is one
    /// way not to share it with them.
    pub blocked: usize,
    pub leaving: bool,
    pub error: Option<String>,
}

/// Asks before a Discord group DM's owner takes another of its people out
/// of it or makes them its owner, as Discord's client does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupMemberDialog {
    /// The group's room id, and the person's user id.
    pub room: String,
    pub user: String,
    /// Their name, and the group's.
    pub name: String,
    pub group: String,
    /// Remove From Group; else Make Group Owner.
    pub remove: bool,
    pub sending: bool,
    pub error: Option<String>,
}

/// Hide After Inactivity's choices, in minutes, as Discord offers them:
/// 1 Hour, 24 Hours, 3 Days and 1 Week; 3 Days is Discord's own default.
pub const ARCHIVE_AFTER: [u32; 4] = [60, 1440, 4320, 10080];
pub const DEFAULT_ARCHIVE_AFTER: u32 = 4320;

/// The slowmodes Discord's channel settings offer, in seconds: off, then
/// 5 seconds to 6 hours.
pub const SLOWMODES: [u32; 14] = [
    0, 5, 10, 15, 30, 60, 120, 300, 600, 900, 1800, 3600, 7200, 21_600,
];
/// The longest name and topic Discord's channel settings take.
pub(super) const CHANNEL_NAME_LIMIT: usize = 100;
pub const CHANNEL_TOPIC_LIMIT: usize = 1024;
/// The longest a forum's or media channel's Post Guidelines, its topic, may
/// be, as Discord's documentation has it.
pub const GUIDELINES_LIMIT: usize = 4096;

/// How long a channel's topic may be: a `forum`'s is its Post Guidelines.
pub fn topic_limit(forum: bool) -> usize {
    if forum {
        GUIDELINES_LIMIT
    } else {
        CHANNEL_TOPIC_LIMIT
    }
}

/// A dialog that makes, changes or deletes a Discord channel or category.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelDialog {
    pub ask: ChannelAsk,
    /// The server's id and name.
    pub server: String,
    pub server_name: String,
    /// The name of what it's about: the channel or category, or for one to
    /// make, the category it goes in; empty for none.
    pub name: String,
    /// What it makes, changes or deletes.
    pub kind: ChannelKind,
    /// Its settings as they stand; none while Discord sends them.
    pub settings: Option<ChannelSettings>,
    pub saving: bool,
    pub error: Option<String>,
    /// A group's new icon, as the file chosen for it, or an empty path to
    /// take away the one it has.
    pub icon: Option<String>,
    /// Who sees one being made.
    pub access: ChannelAccess,
}

/// Who sees a channel or category being made: everyone, or, for a private
/// one, the roles and members its dialog's second step picks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChannelAccess {
    pub private: bool,
    /// The dialog is at that step.
    pub picking: bool,
    /// What's typed in its search, and the members Discord found for it.
    pub query: String,
    pub found: Vec<RoleMember>,
    /// The roles picked, by id, and the members.
    pub roles: Vec<String>,
    pub members: Vec<RoleMember>,
}

/// What the dialog that makes a channel sets of its [`ChannelAccess`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccessInput {
    Private(bool),
    /// Back from picking to the name.
    Back,
    /// Search the server's members, with what's typed.
    Find(String),
    /// Pick this role, by its id, or this member, or no longer.
    Role(String),
    Member(RoleMember),
}

/// What a [`ChannelDialog`] does, with the room id of the channel or
/// category it's about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChannelAsk {
    /// Make one, inside this category, if any.
    Create {
        parent: Option<String>,
    },
    /// Make a copy of this channel.
    Duplicate(String),
    Delete(String),
    /// Set this voice channel's status; the dialog's name is the status.
    Status(String),
    /// Rename a group DM, and change its icon.
    Group(String),
}

/// The most a voice channel's status can say, in characters.
const VOICE_STATUS_LIMIT: usize = 500;

/// How long an invite lasts, in seconds, as Discord's invite dialog offers:
/// 30 minutes, an hour, 6 and 12 hours, a day, 7 days, and for good.
pub const INVITE_AGES: [u32; 7] = [1800, 3600, 21_600, 43_200, 86_400, 604_800, 0];
/// How many times an invite works, any number first.
pub const INVITE_USES: [u32; 7] = [0, 1, 5, 10, 25, 50, 100];
/// What a new invite dialog's link starts with, as in Discord: 7 days, any
/// number of times.
const FIRST_INVITE: (u32, u32) = (604_800, 0);
/// Invite Defaults, in Plugins: how long a new invite dialog's link lasts
/// and how many times it works, in place of [`FIRST_INVITE`].
static INVITE_DEFAULTS: std::sync::RwLock<Option<(u32, u32)>> = std::sync::RwLock::new(None);

/// Sets Invite Defaults: none for Discord's own.
pub fn set_invite_defaults(defaults: Option<(u32, u32)>) {
    *INVITE_DEFAULTS
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = defaults;
}

/// What a new invite dialog's link starts with: Invite Defaults', else
/// Discord's (and always Discord's in tests).
fn first_invite() -> (u32, u32) {
    if cfg!(test) {
        return FIRST_INVITE;
    }
    INVITE_DEFAULTS
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .unwrap_or(FIRST_INVITE)
}

/// Someone the invite dialog lists to send the link to: a friend, or a
/// member of the server known from the open channel's member list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InvitePerson {
    /// Their Discord user id.
    pub id: String,
    pub name: String,
    pub username: Option<String>,
    pub avatar: Option<String>,
    pub friend: bool,
}

/// A group DM someone's Add to group submenu offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupChoice {
    /// Its room id, and its name as the DM list shows it.
    pub room: String,
    pub name: String,
    /// This account is in its call, which adding them rings them for.
    pub in_call: bool,
}

/// An invite dialog: where it invites to, the link Discord made, and the
/// people it lists to send it to, as Discord's.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InviteDialog {
    /// The server's name.
    pub server: String,
    /// The channel the link lands people in, by its room id, and its name.
    pub room: String,
    pub channel: String,
    pub voice: bool,
    /// How long the link lasts, in seconds, 0 for good, and how many times
    /// it works, 0 for any number.
    pub max_age: u32,
    pub max_uses: u32,
    /// Whether those who join with it get only temporary membership.
    pub temporary: bool,
    /// Whether it's a guest invite, which lets whoever takes it only into
    /// its voice channel, for as long as they stay there.
    pub guest: bool,
    /// The link, once Discord made it.
    pub link: Option<String>,
    /// What `link` was made with: `max_age`, `max_uses`, `temporary` and
    /// `guest`, which the dialog goes back to when a new one isn't made.
    pub made: Option<(u32, u32, bool, bool)>,
    pub making: bool,
    pub error: Option<String>,
    /// Friends first, then the server's members, each once; not this
    /// account, bots or anyone blocked.
    pub people: Vec<InvitePerson>,
    /// Those whose invite is on its way, and those it reached.
    pub sending: Vec<String>,
    pub sent: Vec<String>,
    /// An invite to the Activity of this application, by its id, going on
    /// in the voice channel: an invite of Discord's `target_type` 2.
    pub activity: Option<String>,
    /// The scheduled event it invites to, by its id: "Invite friends to
    /// event", whose link ends in `?event=` its id.
    pub event: Option<String>,
}

impl Application {
    /// What the menu of a listed server, Discord category or conversation
    /// offers, in order; nothing for one BACKCORD doesn't know. A Discord
    /// server's and its categories' menus offer what this account may do
    /// there, as Discord's do.
    pub fn menu_choices(&self, id: &str) -> Vec<MenuChoice> {
        let listed = self.state.menu_choices(id);
        if self.state.preview {
            return listed;
        }
        if self.discord_server(id) {
            return self.discord_server_choices(id, &listed);
        }
        if self.state.is_category(id) {
            return self.category_choices(id, &listed);
        }
        if self.discord_channel(id) {
            return self.discord_channel_choices(id, &listed);
        }
        let mut listed = listed;
        // A one-to-one Discord DM's menu invites its person, and offers
        // the apps' user commands for them once the DM's index came.
        if let Some(person) = self.state.rooms.iter().find_map(|room| {
            (room.id == id && room.direct && !room.request && room.network == Network::Discord)
                .then_some(room.person.as_deref())
                .flatten()
        }) {
            self.offer_invite(person, &mut listed);
            self.offer_group(person, &mut listed);
            self.offer_apps(id, person, &mut listed);
        }
        listed
    }

    /// What a Discord server's header opens: the choices of its menu that
    /// Discord's dropdown lists, in that order, so the two agree.
    pub fn header_choices(&self, server: &str) -> Vec<MenuChoice> {
        if !self.discord_server(server) {
            return vec![];
        }
        let offered = self.menu_choices(server);
        HEADER
            .into_iter()
            .filter(|choice| offered.contains(choice))
            .collect()
    }

    /// A listed Discord server.
    fn discord_server(&self, id: &str) -> bool {
        self.state
            .servers
            .iter()
            .any(|server| server.discord && server.id == id)
    }

    /// A listed channel of a Discord server.
    fn discord_channel(&self, id: &str) -> bool {
        discord::parse_room(id).is_some_and(|(guild, _)| guild != discord::DM_GUILD)
            && self
                .state
                .rooms
                .iter()
                .any(|room| room.id == id && !room.direct)
    }

    /// The server menu: marking it read, inviting, its notifications, then
    /// copying.
    fn discord_server_choices(&self, id: &str, listed: &[MenuChoice]) -> Vec<MenuChoice> {
        let mut choices = vec![];
        if listed.contains(&MenuChoice::MarkRead) {
            choices.push(MenuChoice::MarkRead);
        }
        if self.state.discord_online && self.invite_channel(id).is_some() {
            choices.push(MenuChoice::Invite);
        }
        // Discord takes changes only while it's connected.
        if self.state.discord_online
            && let Some(notifications) = self.server_notifications(id)
        {
            choices.push(if notifications.own.muted {
                MenuChoice::UnmuteServer
            } else {
                MenuChoice::MuteServer
            });
            choices.push(MenuChoice::ServerNotifications);
            if notifications.show_all.is_some() {
                choices.push(MenuChoice::ShowAllChannels);
            }
            choices.push(MenuChoice::HideMuted);
        }
        if self.state.discord_online
            && self
                .state
                .servers
                .iter()
                .any(|server| server.id == id && server.community)
        {
            choices.push(MenuChoice::ChannelsRoles);
        }
        if self.state.discord_online && !self.settings_sections(id).is_empty() {
            choices.push(MenuChoice::ServerSettings);
        }
        // One's own profile there, which anyone may change something of.
        if self.state.discord_online && self.state.discord_user.is_some() {
            choices.extend([MenuChoice::PrivacySettings, MenuChoice::EditServerProfile]);
        }
        if self.manages(id) {
            choices.extend([MenuChoice::CreateChannel, MenuChoice::CreateCategory]);
        }
        if self.state.discord_online && self.may_leave(id) {
            choices.push(MenuChoice::LeaveServer);
        }
        choices.extend([MenuChoice::CopyLink, MenuChoice::CopyId]);
        choices
    }

    /// Whether this account may leave a Discord server: any but one it
    /// owns, which Discord asks to hand on or delete instead.
    fn may_leave(&self, id: &str) -> bool {
        #[cfg(feature = "discord")]
        if let Some((server, None, me)) = self.discord_place(id) {
            return server.owner_id.as_deref() != Some(me);
        }
        let _ = id;
        false
    }

    /// Asks before leaving a Discord server, from its menu.
    pub(super) fn ask_leave(&mut self, server: String) -> Vec<Effect> {
        if !self
            .menu_choices(&server)
            .contains(&MenuChoice::LeaveServer)
        {
            return vec![];
        }
        let name = self
            .state
            .servers
            .iter()
            .find(|known| known.id == server)
            .map(|known| known.name.clone())
            .unwrap_or_default();
        self.state.leave = Some(LeaveDialog {
            place: server,
            name,
            group: false,
            silent: false,
            blocked: 0,
            leaving: false,
            error: None,
        });
        vec![]
    }

    /// Leaves the server or group DM the dialog asked about. A server's
    /// GUILD_DELETE takes it out of the list, and BACKCORD to the DMs if it
    /// was open; a group's CHANNEL_DELETE takes it out of the DM list.
    pub(super) fn leave(&mut self) -> Vec<Effect> {
        let Some(dialog) = self.state.leave.as_mut().filter(|dialog| !dialog.leaving) else {
            return vec![];
        };
        dialog.leaving = true;
        dialog.error = None;
        let place = dialog.place.clone();
        let command = if dialog.group {
            DiscordCommand::LeaveGroup {
                room: place,
                silent: dialog.silent,
            }
        } else {
            DiscordCommand::LeaveServer { server: place }
        };
        vec![Effect::Backend(Command::Discord(command))]
    }

    pub(super) fn left(&mut self, place: String, result: Result<(), String>) {
        if result.is_err() {
            self.forget_own_removal(&place);
        }
        let Some(dialog) = self
            .state
            .leave
            .as_mut()
            .filter(|dialog| dialog.leaving && dialog.place == place)
        else {
            return;
        };
        match result {
            Ok(()) => self.state.leave = None,
            Err(error) => {
                dialog.leaving = false;
                dialog.error = Some(error);
            }
        }
    }

    /// Whether this account may create a channel in a category, for the "+" on
    /// its heading.
    pub fn may_create_channel(&self, category: &str) -> bool {
        !category.is_empty()
            && !self.state.preview
            && self.state.is_category(category)
            && self.manages(category)
    }

    /// Whether this account may make, change and delete channels in a
    /// Discord server, category or channel, while Discord takes it.
    fn manages(&self, place: &str) -> bool {
        self.state.discord_online && self.may(place, Permission::ManageChannels)
    }

    /// Whether a channel's or category's settings have a page this account
    /// may change: Overview with Manage Channels, Permissions with Manage
    /// Permissions there.
    fn edits(&self, place: &str) -> bool {
        !self.channel_sections(place).is_empty()
    }

    /// A Discord channel's menu: a conversation's, with inviting to it and
    /// pinning it before its link, and its notifications after, as in
    /// Discord's menu.
    fn discord_channel_choices(&self, id: &str, listed: &[MenuChoice]) -> Vec<MenuChoice> {
        let mut choices = listed.to_vec();
        // A thread is neither invited to nor managed as a channel is. Its
        // menu joins or leaves it, after marking it read, as Discord's does.
        if self
            .state
            .rooms
            .iter()
            .any(|room| room.id == id && room.parent.is_some())
        {
            if let Some(joined) = self.thread_followed(id) {
                let at = usize::from(choices.first() == Some(&MenuChoice::MarkRead));
                choices.insert(
                    at,
                    if joined {
                        MenuChoice::LeaveThread
                    } else {
                        MenuChoice::JoinThread
                    },
                );
                // Its own notifications, which only a thread this account
                // is in has, after leaving it, as Discord's menu has them.
                if joined {
                    choices.splice(
                        at + 1..at + 1,
                        [MenuChoice::ChannelMute, MenuChoice::ChannelNotifications],
                    );
                }
            }
            // Closing and locking it go before its link, as in Discord's
            // menu.
            let at = choices
                .iter()
                .position(|choice| *choice == MenuChoice::CopyLink)
                .unwrap_or(choices.len());
            choices.splice(at..at, self.thread_state_choices(id));
            return choices;
        }
        if self.state.discord_online
            && self.invite_channel(id).is_some()
            && let Some(at) = choices
                .iter()
                .position(|choice| *choice == MenuChoice::CopyLink)
        {
            choices.insert(at, MenuChoice::Invite);
        }
        // Pinning it goes between inviting to it and its link, as in
        // Discord's menu; Discord takes it only while connected.
        if self.state.discord_online
            && let Some(at) = choices
                .iter()
                .position(|choice| *choice == MenuChoice::CopyLink)
        {
            choices.insert(
                at,
                if self.channel_pinned(id) {
                    MenuChoice::UnpinChannel
                } else {
                    MenuChoice::PinChannel
                },
            );
        }
        // A voice channel's status goes after its link, as in Discord's menu.
        if self.may_set_voice_status(id)
            && let Some(at) = choices
                .iter()
                .position(|choice| *choice == MenuChoice::CopyLink)
        {
            choices.insert(at + 1, MenuChoice::SetChannelStatus);
        }
        // Then adding it to the channel list or taking it off, while the
        // list shows only the channels followed.
        if let Some(choice) = self.list_choice(id)
            && let Some(at) = choices
                .iter()
                .position(|choice| *choice == MenuChoice::CopyLink)
        {
            choices.insert(at, choice);
        }
        let notifying: Vec<MenuChoice> = choices
            .extract_if(.., |choice| {
                matches!(
                    choice,
                    MenuChoice::ChannelMute | MenuChoice::ChannelNotifications
                )
            })
            .collect();
        let at = choices
            .iter()
            .position(|choice| *choice == MenuChoice::CopyLink)
            .map_or(choices.len(), |at| at + 1);
        choices.splice(at..at, notifying);
        // Managing it goes after its notifications, before its id.
        let mut managing = vec![];
        if self.edits(id) {
            managing.push(MenuChoice::EditChannel);
        }
        if self.manages(id) {
            managing.push(MenuChoice::DuplicateChannel);
        }
        let around = self
            .category_of(id)
            .or_else(|| discord::parse_room(id).map(|(guild, _)| discord::server_id(guild)));
        if around.is_some_and(|place| self.manages(&place)) {
            managing.push(MenuChoice::CreateChannel);
        }
        if self.manages(id) {
            managing.push(MenuChoice::DeleteChannel);
        }
        let at = choices
            .iter()
            .position(|choice| *choice == MenuChoice::CopyId)
            .unwrap_or(choices.len());
        choices.splice(at..at, managing);
        choices
    }

    /// Whether this account is in a Discord thread, by its room id; none for
    /// a room that isn't a thread BACKCORD knows.
    /// Whether this account is in a Discord thread, and whether it's
    /// archived; none for a room that isn't a thread.
    pub(super) fn thread_state(&self, room: &str) -> Option<(bool, bool)> {
        #[cfg(feature = "discord")]
        {
            let (guild, channel) = discord::parse_room(room)?;
            let snapshot = self.discord.as_ref()?;
            let server = snapshot.servers.iter().find(|server| server.id == guild)?;
            server
                .channel(channel)?
                .thread
                .as_ref()
                .map(|thread| (thread.joined, thread.archived))
        }
        #[cfg(not(feature = "discord"))]
        {
            let _ = room;
            None
        }
    }

    /// Whether this account follows a Discord thread, by its room id, where
    /// it may join or leave it now: nothing while Discord is away.
    pub fn thread_followed(&self, room: &str) -> Option<bool> {
        self.thread_state(room)
            .map(|(joined, _)| joined)
            .filter(|_| self.state.discord_online)
    }

    /// A Discord thread's state, by its room id, as its menu and composer
    /// show it; none for a room that isn't a thread.
    pub fn thread_status(&self, room: &str) -> Option<ThreadStatus> {
        #[cfg(feature = "discord")]
        {
            let (server, Some(id), me) = self.discord_place(room)? else {
                return None;
            };
            let channel = server.server.channel(id)?;
            let thread = channel.thread.as_deref()?;
            let post = channel
                .parent
                .as_deref()
                .and_then(|parent| server.server.channel(parent))
                .is_some_and(|parent| parent.forum.is_some());
            Some(ThreadStatus {
                archived: thread.archived,
                locked: thread.locked,
                post,
                manages: self.may(room, Permission::ManageThreads),
                owns: thread.owner.as_deref() == Some(me),
            })
        }
        #[cfg(not(feature = "discord"))]
        {
            let _ = room;
            None
        }
    }

    /// Closing a Discord thread or opening it, then locking or unlocking
    /// it, as its menu offers them, by its room id, while Discord takes
    /// them: a moderator all four, its owner closing it and opening it
    /// again while it isn't locked.
    pub fn thread_state_choices(&self, room: &str) -> Vec<MenuChoice> {
        let Some(status) = self
            .thread_status(room)
            .filter(|_| self.state.discord_online && !self.state.preview)
        else {
            return vec![];
        };
        let ThreadStatus {
            archived,
            locked,
            post,
            manages,
            owns,
        } = status;
        let mut choices = vec![];
        if manages || owns && !locked {
            choices.push(if archived {
                MenuChoice::OpenThread(post)
            } else {
                MenuChoice::CloseThread(post)
            });
        }
        if manages {
            choices.push(if locked {
                MenuChoice::UnlockThread(post)
            } else {
                MenuChoice::LockThread(post)
            });
        }
        choices
    }

    /// Closes a Discord thread, opens it, locks or unlocks it, as `choice`
    /// names, where its menu offers it. Discord changes an archived thread
    /// only while opening it, so locking or unlocking a closed one opens it
    /// too. It shows once Discord's THREAD_UPDATE comes.
    pub(super) fn change_thread(&self, room: String, choice: MenuChoice) -> Vec<Effect> {
        let archived = self
            .thread_status(&room)
            .is_some_and(|status| status.archived);
        if !self.thread_state_choices(&room).contains(&choice) {
            return vec![];
        }
        let reopen = archived.then_some(false);
        let (archived, locked) = match choice {
            MenuChoice::CloseThread(_) => (Some(true), None),
            MenuChoice::OpenThread(_) => (Some(false), None),
            MenuChoice::LockThread(_) => (reopen, Some(true)),
            MenuChoice::UnlockThread(_) => (reopen, Some(false)),
            _ => return vec![],
        };
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::ThreadState {
                room,
                archived,
                locked,
            },
        ))]
    }

    /// What a Discord thread header's More menu offers, by its room id, as
    /// Discord's does: the thread's menu, less marking it read.
    pub fn thread_more_choices(&self, room: &str) -> Vec<MenuChoice> {
        let mut choices = self.menu_choices(room);
        choices.retain(|choice| *choice != MenuChoice::MarkRead);
        choices
    }

    /// Joins a Discord thread from a menu, or leaves it. It lists, or
    /// stops listing, once Discord confirms it; one left stays open, as in
    /// Discord's client. A closed one opens as it's joined, where this
    /// account may open it: Discord lets nobody join it closed, nor leave
    /// it. Leaving doesn't open it, which would bring it back in everyone's
    /// list for nothing: it says why it can't.
    pub(super) fn join_thread(
        &mut self,
        room: String,
        join: bool,
        location: &'static str,
    ) -> Vec<Effect> {
        let choice = if join {
            MenuChoice::JoinThread
        } else {
            MenuChoice::LeaveThread
        };
        if !self.menu_choices(&room).contains(&choice) {
            return vec![];
        }
        let closed = self.thread_status(&room).filter(|status| status.archived);
        if let Some(status) = &closed
            && !join
        {
            self.state.notice = Some(
                if status.post {
                    LEAVE_CLOSED_POST
                } else {
                    LEAVE_CLOSED_THREAD
                }
                .into(),
            );
            return vec![];
        }
        let reopen = closed.is_some_and(|status| !status.locked || status.manages);
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::JoinThread {
                room,
                join,
                reopen,
                location,
            },
        ))]
    }

    /// What a Discord channel's or category's menu, by its room id, offers
    /// for the channel list while it shows only the channels this account
    /// follows, as Discord's client offers it: to stop following the
    /// category a channel is followed through, else to add the channel or
    /// category, or to remove it. None while Discord is away, and for a
    /// thread.
    fn list_choice(&self, id: &str) -> Option<MenuChoice> {
        #[cfg(feature = "discord")]
        if self.state.discord_online
            && let Some((server, Some(channel), _)) = self.discord_place(id)
            && server.follows_only()
        {
            let known = server.server.channel(channel);
            if known.is_some_and(|known| known.thread.is_some()) {
                return None;
            }
            let settings = &server.marks.notifications;
            let category = known.and_then(|known| known.parent.as_deref());
            return Some(
                if category.is_some_and(|category| settings.of(category).followed()) {
                    MenuChoice::UnfollowCategory
                } else if settings.of(channel).followed() {
                    MenuChoice::RemoveFromChannelList
                } else {
                    MenuChoice::AddToChannelList
                },
            );
        }
        let _ = id;
        None
    }

    /// Asks Discord to add a channel or category to the channel list that
    /// shows only those this account follows, or to remove it, from its
    /// menu: its override's flags, as Discord's client writes them. The
    /// list changes when Discord confirms it.
    pub(super) fn follow_channel(&self, room: String, follow: bool) -> Vec<Effect> {
        let choice = if follow {
            MenuChoice::AddToChannelList
        } else {
            MenuChoice::RemoveFromChannelList
        };
        if self.list_choice(&room) != Some(choice) {
            return vec![];
        }
        #[cfg(feature = "discord")]
        if let Some((server, Some(channel), _)) = self.discord_place(&room) {
            let flags = server.marks.notifications.of(channel).follow_flags(follow);
            return vec![Effect::Backend(Command::Discord(
                DiscordCommand::FollowChannel { room, flags },
            ))];
        }
        vec![]
    }

    /// Asks Discord to show every channel of a server in its channel list,
    /// or only those this account follows, from the server's menu. Turning
    /// Show All Channels off with nothing followed follows every channel
    /// this account sees, as Discord's client does, so the list doesn't
    /// empty. The list changes when Discord confirms it.
    pub(super) fn show_all_channels(&self, server: String, show: bool) -> Vec<Effect> {
        if !self
            .menu_choices(&server)
            .contains(&MenuChoice::ShowAllChannels)
            || self
                .server_notifications(&server)
                .and_then(|known| known.show_all)
                == Some(show)
        {
            return vec![];
        }
        #[cfg(feature = "discord")]
        if let Some((known, None, _)) = self.discord_place(&server) {
            let settings = &known.marks.notifications;
            let flags = settings.show_all_flags(show);
            let follow = if show || settings.follows_any() {
                vec![]
            } else {
                known
                    .text_channels()
                    .chain(known.voice_channels())
                    .filter(|channel| {
                        channel.marks.access != backcord_discord::ready::Access::Hidden
                    })
                    .map(|channel| {
                        let flags = settings.of(&channel.id).follow_flags(true);
                        (channel.id.clone(), flags)
                    })
                    .collect()
            };
            return vec![Effect::Backend(Command::Discord(
                DiscordCommand::ShowAllChannels {
                    server,
                    flags,
                    follow,
                },
            ))];
        }
        vec![]
    }

    /// Whether this account pinned a Discord channel, by its room id, to
    /// the top of its server's channel list.
    pub fn channel_pinned(&self, room: &str) -> bool {
        self.state
            .servers
            .iter()
            .any(|server| server.pinned.iter().any(|pinned| pinned == room))
    }

    /// Asks Discord to pin a channel to the top of its server's channel
    /// list, or to unpin it, from its menu: its override's flags with the
    /// pin set or cleared, as Discord's client writes them. The list
    /// changes when Discord confirms it.
    pub(super) fn pin_channel(&self, room: String, pin: bool) -> Vec<Effect> {
        let choice = if pin {
            MenuChoice::PinChannel
        } else {
            MenuChoice::UnpinChannel
        };
        if !self.menu_choices(&room).contains(&choice) {
            return vec![];
        }
        #[cfg(feature = "discord")]
        if let Some((server, Some(channel), _)) = self.discord_place(&room) {
            let flags = server.marks.notifications.of(channel).pin_flags(pin);
            return vec![Effect::Backend(Command::Discord(
                DiscordCommand::PinChannel { room, flags },
            ))];
        }
        vec![]
    }

    /// The channel an invite from a Discord server's or channel's menu
    /// lands people in, by its room id: the channel itself, or for the
    /// server the open channel (a thread's own channel, as Discord makes no
    /// invite to a thread), else the first in Discord's order, as Discord's
    /// client picks; each only if this account may invite there.
    pub fn invite_channel(&self, place: &str) -> Option<String> {
        let invitable = |room: &str| {
            self.may(room, chat::Permission::ViewChannel)
                && self.may(room, chat::Permission::CreateInvite)
                && !self.state.is_category(room)
        };
        let server = self
            .state
            .servers
            .iter()
            .find(|server| server.discord && server.id == place);
        let Some(server) = server else {
            return invitable(place).then(|| place.to_owned());
        };
        self.state
            .selected_room()
            .filter(|open| server.channels.contains(&open.id))
            .map(|open| open.parent.as_ref().unwrap_or(&open.id))
            .into_iter()
            .chain(&server.channels)
            .find(|room| invitable(room))
            .cloned()
    }

    pub(super) fn open_invite(&mut self, place: String) -> Vec<Effect> {
        self.open_invite_to(place, None)
    }

    /// The invite dialog for a place, to an Activity there by its
    /// application id or to the place itself.
    fn open_invite_to(&mut self, place: String, activity: Option<String>) -> Vec<Effect> {
        if !self.menu_choices(&place).contains(&MenuChoice::Invite) {
            return vec![];
        }
        let Some(room) = self.invite_channel(&place) else {
            return vec![];
        };
        self.start_invite(room, activity, None)
    }

    /// The channel an invite to a server's scheduled event lands people
    /// in: the event's own channel when this account may invite there, else
    /// the server's, as [`Self::invite_channel`] picks.
    pub fn event_invite_channel(&self, server: &str, event: &chat::ServerEvent) -> Option<String> {
        event
            .room
            .as_deref()
            .and_then(|room| self.invite_channel(room))
            .or_else(|| self.invite_channel(server))
    }

    /// Opens the invite dialog on a link to a server's scheduled event.
    pub(super) fn open_event_invite(&mut self, server: &str, event: &str) -> Vec<Effect> {
        let room = self
            .state
            .servers
            .iter()
            .find(|known| known.id == server)
            .and_then(|known| {
                let event = known.events.iter().find(|known| known.id == event)?;
                self.event_invite_channel(server, event)
            });
        let Some(room) = room else {
            return vec![];
        };
        self.start_invite(room, None, Some(event.to_owned()))
    }

    /// The invite dialog on `room`, its first link on its way.
    fn start_invite(
        &mut self,
        room: String,
        activity: Option<String>,
        event: Option<String>,
    ) -> Vec<Effect> {
        let listed = self.state.rooms.iter().find(|known| known.id == room);
        let server = self
            .state
            .servers
            .iter()
            .find(|server| server.channels.contains(&room));
        self.state.invite = Some(InviteDialog {
            server: server.map(|server| server.name.clone()).unwrap_or_default(),
            channel: listed.map(|room| room.name.clone()).unwrap_or_default(),
            voice: listed.is_some_and(|room| room.voice),
            room,
            max_age: first_invite().0,
            max_uses: first_invite().1,
            temporary: false,
            guest: false,
            link: None,
            made: None,
            making: false,
            error: None,
            people: self.invite_people(server.map(|server| server.channels.as_slice())),
            sending: vec![],
            sent: vec![],
            activity,
            event,
        });
        let (max_age, max_uses) = first_invite();
        self.make_invite(max_age, max_uses, false, false)
    }

    /// Opens the invite dialog for an Activity, by its application id,
    /// going on in a Discord server's voice channel, by its room id, as
    /// Discord's "Invite friends to" an Activity: it makes a link to the
    /// Activity at once. Where this account can't use it, the notice says
    /// why instead, in Discord's words.
    pub(super) fn open_activity_invite(
        &mut self,
        room: String,
        application: String,
    ) -> Vec<Effect> {
        if let Some(refusal) = self.activity_refusal(&room) {
            self.state.notice = Some(refusal.to_owned());
            return vec![];
        }
        if !self.discord_channel(&room) || !self.may(&room, chat::Permission::CreateInvite) {
            return vec![];
        }
        self.open_invite_to(room, Some(application))
    }

    /// Joins an Activity going on in a conversation, by its room id, as
    /// BACKCORD can: it opens the conversation in Discord in the browser,
    /// where the Activity runs. Where this account can't use it, the
    /// notice says why instead, in Discord's words.
    pub(super) fn join_activity(&mut self, room: String) -> Vec<Effect> {
        if let Some(refusal) = self.activity_refusal(&room) {
            self.state.notice = Some(refusal.to_owned());
            return vec![];
        }
        vec![Effect::OpenPage(network_link(&room))]
    }

    /// Why this account can't use an Activity in a conversation, by its
    /// room id, in Discord's words, as far as BACKCORD can tell: a thread,
    /// an age-restricted channel, or a channel of a server whose roles don't
    /// let it connect or use Activities there. Discord itself refuses an
    /// Activity for the account's age or region, which only it knows.
    pub fn activity_refusal(&self, room: &str) -> Option<&'static str> {
        let listed = self.state.rooms.iter().find(|known| known.id == room)?;
        if listed.parent.is_some() {
            return Some("Activities cannot be launched in Threads at this time");
        }
        if listed.mark.age_restricted {
            return Some("You cannot launch activities in age-restricted channels.");
        }
        if !self.discord_channel(room) {
            return None;
        }
        if listed.voice && !self.may(room, chat::Permission::Connect) {
            return Some("You do not have permissions to join this Voice Channel.");
        }
        if !self.may(room, chat::Permission::UseActivities) {
            return Some("You do not have permissions to use Activities in this channel.");
        }
        None
    }

    /// Who the invite dialog lists: friends, then the members of the open
    /// channel when it's in the server, as Discord's lists them.
    fn invite_people(&self, channels: Option<&[String]>) -> Vec<InvitePerson> {
        let state = &self.state;
        let invitable = |id: &str| {
            !id.starts_with('@')
                && !matches!(state.relation(id), Relation::Me | Relation::Bot)
                && !state.is_blocked(id)
        };
        let mut people: Vec<InvitePerson> = state
            .friends
            .iter()
            .filter(|friend| invitable(&friend.id))
            .map(|friend| InvitePerson {
                id: friend.id.clone(),
                name: friend.name.clone(),
                username: None,
                avatar: friend.avatar.clone(),
                friend: true,
            })
            .collect();
        let in_server = state
            .selected
            .as_ref()
            .is_some_and(|open| channels.is_some_and(|channels| channels.contains(open)));
        if in_server && let Some(Ok(members)) = &state.members {
            for member in members.iter() {
                if member.bot || !invitable(&member.id) {
                    continue;
                }
                if let Some(friend) = people.iter_mut().find(|known| known.id == member.id) {
                    friend.username.clone_from(&member.username);
                    continue;
                }
                people.push(InvitePerson {
                    id: member.id.clone(),
                    name: member.name.clone(),
                    username: member.username.clone(),
                    avatar: member.avatar.clone(),
                    friend: false,
                });
            }
        }
        people
    }

    /// Sends someone the invite dialog lists an invite to its channel.
    pub(super) fn invite_from_dialog(&mut self, user: String) -> Vec<Effect> {
        let Some(invite) = self.state.invite.as_mut() else {
            return vec![];
        };
        let listed = invite.people.iter().any(|person| person.id == user);
        if !listed || invite.sending.contains(&user) || invite.sent.contains(&user) {
            return vec![];
        }
        // An Activity's link goes as it is, once Discord made it, and so
        // does one for guests or temporary members: an invite made for them
        // alone would let them in for good.
        let limited = invite.temporary || invite.guest;
        if invite.activity.is_some() || limited {
            let link = invite.link.clone().filter(|_| !(limited && invite.making));
            let Some(link) = link else {
                return vec![];
            };
            invite.sending.push(user.clone());
            return vec![Effect::Backend(Command::Discord(
                DiscordCommand::SendInviteLink {
                    user,
                    room: invite.room.clone(),
                    link,
                },
            ))];
        }
        invite.sending.push(user.clone());
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::SendInvite {
                user,
                room: invite.room.clone(),
                event: invite.event.clone(),
            },
        ))]
    }

    /// Asks Discord for a new link for the invite dialog, unless one is on
    /// its way or the choices are none Discord's dialog offers.
    pub(super) fn make_invite(
        &mut self,
        max_age: u32,
        max_uses: u32,
        temporary: bool,
        guest: bool,
    ) -> Vec<Effect> {
        let offered = INVITE_AGES.contains(&max_age) && INVITE_USES.contains(&max_uses);
        let Some(invite) = self
            .state
            .invite
            .as_mut()
            .filter(|invite| !invite.making && offered)
        else {
            return vec![];
        };
        invite.max_age = max_age;
        invite.max_uses = max_uses;
        invite.temporary = temporary;
        // Only a voice channel takes guests.
        invite.guest = guest && invite.voice;
        invite.making = true;
        invite.error = None;
        self.invite_asks += 1;
        let ask = self.invite_asks;
        if let Some(application) = invite.activity.clone() {
            invite.temporary = false;
            invite.guest = false;
            return vec![Effect::Backend(Command::Discord(
                DiscordCommand::CreateActivityInvite {
                    room: invite.room.clone(),
                    application,
                    max_age,
                    max_uses,
                    ask,
                },
            ))];
        }
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::CreateInvite {
                room: invite.room.clone(),
                max_age,
                max_uses,
                temporary,
                guest: invite.guest,
                ask,
            },
        ))]
    }

    /// The link the invite dialog asked for last, or why there's none: one
    /// asked for before the dialog closed and opened again isn't it.
    pub(super) fn invite_made(&mut self, room: &str, ask: u64, result: Result<String, String>) {
        if ask != self.invite_asks {
            return;
        }
        let Some(invite) = self
            .state
            .invite
            .as_mut()
            .filter(|invite| invite.room == room && invite.making)
        else {
            return;
        };
        invite.making = false;
        match result {
            Ok(code) => {
                invite.link = Some(match &invite.event {
                    Some(event) => format!("https://discord.gg/{code}?event={event}"),
                    None => format!("https://discord.gg/{code}"),
                });
                invite.made = Some((
                    invite.max_age,
                    invite.max_uses,
                    invite.temporary,
                    invite.guest,
                ));
            }
            Err(error) => {
                invite.error = Some(error);
                // The link still there is the one made before.
                if let Some(made) = invite.made {
                    (
                        invite.max_age,
                        invite.max_uses,
                        invite.temporary,
                        invite.guest,
                    ) = made;
                }
            }
        }
    }

    /// The Discord servers someone's Invite to server submenu lists, in the
    /// rail's order, as Discord's client lists them: those where this
    /// account may create invites, and has a channel to invite to, or that
    /// have a Custom Invite Link, but not
    /// the server whose member they're shown as. Discord doesn't leave out
    /// other servers they're in. None for oneself, a bot, or someone
    /// blocked or ignored. Built when their menu opens.
    pub fn invite_servers(&self, user: &str) -> Vec<&ChatServer> {
        #[cfg(feature = "discord")]
        {
            let state = &self.state;
            let listed = |list: &[String]| list.iter().any(|listed| listed == user);
            let bot = self
                .discord
                .as_ref()
                .is_some_and(|snapshot| snapshot.names.read().is_bot(user));
            let person = !state.preview
                && state.discord_online
                && !user.starts_with('@')
                && state.relation(user) != Relation::Me
                && !bot
                && !state.is_blocked(user)
                && !listed(&state.discord_ignored);
            if !person {
                return vec![];
            }
            let shown_in = self
                .member_place(user)
                .and_then(discord::parse_room)
                .map(|(guild, _)| guild);
            state
                .servers
                .iter()
                .map(Arc::as_ref)
                .filter(|server| server.discord && !server.unavailable)
                .filter(|server| discord::parse_server(&server.id) != shown_in)
                .filter(|server| {
                    self.may(&server.id, chat::Permission::CreateInvite)
                        && self.person_invite_channel(&server.id).is_some()
                        || self.vanity(&server.id).is_some()
                })
                .collect()
        }
        #[cfg(not(feature = "discord"))]
        {
            let _ = user;
            vec![]
        }
    }

    /// Puts Invite to server in someone's menu where Discord's has it,
    /// before how this account stands with them, when it lists a server.
    pub(super) fn offer_invite(&self, user: &str, choices: &mut Vec<MenuChoice>) {
        if self.invite_servers(user).is_empty() {
            return;
        }
        let at = choices
            .iter()
            .position(|choice| {
                matches!(
                    choice,
                    MenuChoice::AddFriend
                        | MenuChoice::AcceptFriend
                        | MenuChoice::CancelFriendRequest
                        | MenuChoice::Unfriend
                        | MenuChoice::Ignore
                        | MenuChoice::Unignore
                        | MenuChoice::Block
                        | MenuChoice::Unblock
                        | MenuChoice::CopyId
                )
            })
            .unwrap_or(choices.len());
        choices.insert(at, MenuChoice::InviteToServer);
    }

    /// The Discord group DMs a friend may be added to: those this account
    /// is in that they aren't, with room for one more of the
    /// [`GROUP_LIMIT`]. The group whose call this account is in comes
    /// first, then the DM list's order. Discord lets only friends be
    /// added, so for anyone else there are none.
    pub fn group_choices(&self, user: &str) -> Vec<GroupChoice> {
        #[cfg(feature = "discord")]
        {
            let Some(snapshot) = self.discord.as_ref() else {
                return vec![];
            };
            if !self.state.discord_online
                || snapshot.user_id.as_deref() == Some(user)
                || !snapshot.friends.iter().any(|friend| friend == user)
            {
                return vec![];
            }
            let voice = &self.state.voice;
            let mut groups: Vec<GroupChoice> = snapshot
                .conversations
                .iter()
                .filter(|dm| dm.group && !dm.request && dm.people < GROUP_LIMIT)
                .filter(|dm| !dm.recipients.iter().any(|known| known == user))
                .map(|dm| {
                    let room = discord::room_id(backcord_discord::ready::PRIVATE, &dm.id);
                    let name = self
                        .state
                        .rooms
                        .iter()
                        .find(|known| known.id == room)
                        .map_or_else(|| dm.name.clone(), |known| known.name.clone());
                    GroupChoice {
                        in_call: voice.active() && voice.room.as_deref() == Some(room.as_str()),
                        room,
                        name,
                    }
                })
                .collect();
            groups.sort_by_key(|group| !group.in_call);
            groups
        }
        #[cfg(not(feature = "discord"))]
        {
            let _ = user;
            vec![]
        }
    }

    /// Puts Add to group in someone's menu after Invite to server, when
    /// there's a group to add them to.
    pub(super) fn offer_group(&self, user: &str, choices: &mut Vec<MenuChoice>) {
        if self.group_choices(user).is_empty() {
            return;
        }
        let at = choices
            .iter()
            .position(|choice| {
                matches!(
                    choice,
                    MenuChoice::AddFriend
                        | MenuChoice::AcceptFriend
                        | MenuChoice::CancelFriendRequest
                        | MenuChoice::Unfriend
                        | MenuChoice::Ignore
                        | MenuChoice::Unignore
                        | MenuChoice::Block
                        | MenuChoice::Unblock
                        | MenuChoice::CopyId
                )
            })
            .unwrap_or(choices.len());
        choices.insert(at, MenuChoice::AddToGroup);
    }

    /// What a Discord group DM's owner may do with another of its people, by
    /// the group's room id, as Discord's client offers it: Remove From Group
    /// and Make Group Owner, while Discord takes it. Nothing for anyone
    /// else's group, for this account itself, for someone not in it, or in
    /// any other room.
    pub fn group_owner_choices(&self, room: &str, user: &str) -> Vec<MenuChoice> {
        #[cfg(feature = "discord")]
        {
            let Some(snapshot) = self.discord.as_ref() else {
                return vec![];
            };
            let Some((discord::DM_GUILD, channel)) = discord::parse_room(room) else {
                return vec![];
            };
            let Some(me) = snapshot.user_id.as_deref() else {
                return vec![];
            };
            let owned = snapshot.conversations.iter().any(|dm| {
                dm.id == channel
                    && dm.group
                    && !dm.request
                    && dm.owner.as_deref() == Some(me)
                    && dm.recipients.iter().any(|known| known == user)
            });
            if !owned || user == me || self.state.preview || !self.state.discord_online {
                return vec![];
            }
            vec![MenuChoice::RemoveFromGroup, MenuChoice::MakeGroupOwner]
        }
        #[cfg(not(feature = "discord"))]
        {
            let _ = (room, user);
            vec![]
        }
    }

    /// Puts what a group DM's owner may do with someone in their menu
    /// there, before Invite to server and how this account stands with
    /// them.
    pub(super) fn offer_group_owner(&self, room: &str, user: &str, choices: &mut Vec<MenuChoice>) {
        let offered = self.group_owner_choices(room, user);
        if offered.is_empty() {
            return;
        }
        let at = choices
            .iter()
            .position(|choice| {
                matches!(
                    choice,
                    MenuChoice::InviteToServer
                        | MenuChoice::AddToGroup
                        | MenuChoice::AddFriend
                        | MenuChoice::AcceptFriend
                        | MenuChoice::CancelFriendRequest
                        | MenuChoice::Unfriend
                        | MenuChoice::Ignore
                        | MenuChoice::Unignore
                        | MenuChoice::Block
                        | MenuChoice::Unblock
                        | MenuChoice::CopyId
                )
            })
            .unwrap_or(choices.len());
        choices.splice(at..at, offered);
    }

    /// Asks before Remove From Group (`remove`) or Make Group Owner, from
    /// someone's menu in a group DM or its call, as Discord's client does.
    pub(super) fn ask_group_member(
        &mut self,
        room: String,
        user: String,
        remove: bool,
    ) -> Vec<Effect> {
        let choice = if remove {
            MenuChoice::RemoveFromGroup
        } else {
            MenuChoice::MakeGroupOwner
        };
        if !self.group_owner_choices(&room, &user).contains(&choice) {
            return vec![];
        }
        let group = self
            .state
            .rooms
            .iter()
            .find(|known| known.id == room)
            .map(|known| known.name.clone())
            .unwrap_or_default();
        let name = self
            .state
            .person(&user)
            .map(|person| person.name)
            .or_else(|| {
                self.state
                    .voice
                    .participants
                    .iter()
                    .find(|person| person.person == user)
                    .map(|person| person.user.clone())
            })
            .unwrap_or_else(|| user.clone());
        self.state.group_member = Some(GroupMemberDialog {
            room,
            user,
            name,
            group,
            remove,
            sending: false,
            error: None,
        });
        vec![]
    }

    /// Carries out what the group member dialog asked about, while this
    /// account still owns the group and they're still in it.
    pub(super) fn answer_group_member(&mut self) -> Vec<Effect> {
        let Some(dialog) = self
            .state
            .group_member
            .as_ref()
            .filter(|dialog| !dialog.sending)
        else {
            return vec![];
        };
        let (room, user, remove) = (dialog.room.clone(), dialog.user.clone(), dialog.remove);
        if self.group_owner_choices(&room, &user).is_empty() {
            self.state.group_member = None;
            return vec![];
        }
        if let Some(dialog) = self.state.group_member.as_mut() {
            dialog.sending = true;
            dialog.error = None;
        }
        let command = if remove {
            DiscordCommand::RemoveFromGroup { room, user }
        } else {
            DiscordCommand::MakeGroupOwner { room, user }
        };
        vec![Effect::Backend(Command::Discord(command))]
    }

    /// Discord answered the group member dialog: it closes, or says why not.
    pub(super) fn group_member_changed(
        &mut self,
        room: String,
        user: String,
        result: Result<(), String>,
    ) {
        let Some(dialog) = self
            .state
            .group_member
            .as_mut()
            .filter(|dialog| dialog.sending && dialog.room == room && dialog.user == user)
        else {
            return;
        };
        match result {
            Ok(()) => self.state.group_member = None,
            Err(error) => {
                dialog.sending = false;
                dialog.error = Some(error);
            }
        }
    }

    /// Adds a friend to a group DM its submenu offers, ringing them when
    /// this account is in the group's call.
    pub(super) fn add_to_group(&self, user: String, room: String) -> Vec<Effect> {
        let Some(group) = self
            .group_choices(&user)
            .into_iter()
            .find(|group| group.room == room)
        else {
            return vec![];
        };
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::AddToGroup {
                room: Some(group.room),
                users: vec![user],
                ring: group.in_call,
            },
        ))]
    }

    /// The channel an invite from someone's menu lands them in, as Discord's
    /// client picks it: of the text and announcement channels this account
    /// may see and invite to, the first by position, else such a voice
    /// channel. Not the server's order in the channel list, which goes by
    /// category first.
    #[cfg(feature = "discord")]
    fn person_invite_channel<'a>(
        &'a self,
        server: &'a str,
    ) -> Option<&'a backcord_discord::ready::Channel> {
        use backcord_discord::ready::permission::{CREATE_INSTANT_INVITE, VIEW_CHANNEL};
        let (server, None, me) = self.discord_place(server)? else {
            return None;
        };
        let wanted = VIEW_CHANNEL | CREATE_INSTANT_INVITE;
        let first = |channels: &'a [backcord_discord::ready::Channel]| {
            channels
                .iter()
                .filter(|channel| {
                    server.channel_permissions(channel, me, &server.marks.roles) & wanted == wanted
                })
                .min_by_key(|channel| (channel.position, &channel.id))
        };
        first(&server.text_channels).or_else(|| first(&server.voice_channels))
    }

    /// The code of a server's Custom Invite Link, when it has one.
    #[cfg(feature = "discord")]
    fn vanity<'a>(&'a self, server: &'a str) -> Option<&'a str> {
        self.discord_place(server)?.0.server.vanity.as_deref()
    }

    /// Sends someone an invite to a server their menu's submenu lists: one
    /// made for them, or the server's Custom Invite Link where this account
    /// may not make one.
    pub(super) fn invite_to_server(&self, user: String, server: String) -> Vec<Effect> {
        #[cfg(feature = "discord")]
        if self
            .invite_servers(&user)
            .iter()
            .any(|listed| listed.id == server)
            && let Some(guild) = discord::parse_server(&server)
        {
            let channel = self
                .person_invite_channel(&server)
                .filter(|_| self.may(&server, chat::Permission::CreateInvite));
            let Some(channel) = channel else {
                return self
                    .vanity(&server)
                    .map(|code| {
                        Effect::Backend(Command::Discord(DiscordCommand::SendInviteLink {
                            link: format!("https://discord.gg/{code}"),
                            room: server.clone(),
                            user,
                        }))
                    })
                    .into_iter()
                    .collect();
            };
            let room = discord::room_id(guild, &channel.id);
            return vec![Effect::Backend(Command::Discord(
                DiscordCommand::SendInvite {
                    user,
                    room,
                    event: None,
                },
            ))];
        }
        let _ = (user, server);
        vec![]
    }

    /// Says why an invite didn't go. One that went shows in the DM, which
    /// lists it, as Discord's client shows it.
    /// The invite dialog marks it Sent, or says why not.
    pub(super) fn invite_sent(&mut self, user: &str, room: &str, result: Result<(), String>) {
        let dialog = self
            .state
            .invite
            .as_mut()
            .filter(|invite| invite.room == room && invite.sending.iter().any(|id| id == user));
        if let Some(invite) = dialog {
            invite.sending.retain(|id| id != user);
            match result {
                Ok(()) => invite.sent.push(user.to_owned()),
                Err(error) => invite.error = Some(error),
            }
            return;
        }
        if let Err(error) = result {
            self.state.notice = Some(error);
        }
    }

    /// A category's menu: marking its channels read, then its notification
    /// choices, then copying its id, as Discord's has them.
    fn category_choices(&self, id: &str, listed: &[MenuChoice]) -> Vec<MenuChoice> {
        let mut choices = vec![];
        if !self.unread_in_category(id).is_empty() {
            choices.push(MenuChoice::MarkRead);
        }
        // Following it comes before its notifications, as in Discord's menu.
        choices.extend(self.list_choice(id));
        choices.push(MenuChoice::CollapseAllCategories);
        choices.extend_from_slice(listed);
        if self.edits(id) {
            choices.push(MenuChoice::EditChannel);
        }
        if self.manages(id) {
            choices.push(MenuChoice::DeleteChannel);
        }
        choices.push(MenuChoice::CopyId);
        choices
    }

    /// The room ids of a Discord category's listed channels, and of the
    /// threads under them, with messages to read.
    pub(super) fn unread_in_category(&self, id: &str) -> Vec<String> {
        #[cfg(feature = "discord")]
        if let Some((server, Some(category), _)) = self.discord_place(id) {
            let inside: HashSet<String> = server
                .text_channels
                .iter()
                .chain(&server.voice_channels)
                .filter(|channel| channel.parent.as_deref() == Some(category))
                .map(|channel| discord::room_id(&server.id, &channel.id))
                .collect();
            return self
                .state
                .rooms
                .iter()
                .filter(|room| {
                    let listed = inside.contains(&room.id)
                        || room
                            .parent
                            .as_ref()
                            .is_some_and(|parent| inside.contains(parent));
                    listed && rooms::unread(room)
                })
                .map(|room| room.id.clone())
                .collect();
        }
        let _ = id;
        vec![]
    }

    /// A Discord server's categories this account may see, in Discord's
    /// order; none for any other server.
    pub fn categories(&self, server: &str) -> Vec<ListedCategory> {
        #[cfg(feature = "discord")]
        if let Some((known, None, me)) = self.discord_place(server) {
            let roles = &known.marks.roles;
            let mut categories: Vec<_> = known
                .categories
                .iter()
                .filter(|(id, _)| {
                    known
                        .category_permissions(id, me, roles)
                        .is_some_and(|held| {
                            held & backcord_discord::ready::permission::VIEW_CHANNEL != 0
                        })
                })
                .collect();
            categories.sort_by_key(|(id, category)| (category.position, id.as_str()));
            return categories
                .into_iter()
                .map(|(id, category)| ListedCategory {
                    id: discord::room_id(&known.id, id),
                    name: category.name.clone(),
                    empty: !known
                        .text_channels
                        .iter()
                        .chain(&known.voice_channels)
                        .any(|channel| channel.parent.as_ref() == Some(id)),
                })
                .collect();
        }
        let _ = server;
        vec![]
    }

    /// Opens the dialog that makes a channel of `kind` from a Discord
    /// server's menu, or from a channel's, one like it in its category.
    pub(super) fn new_channel(&mut self, place: String, kind: ChannelKind) -> Vec<Effect> {
        let choice = if kind == ChannelKind::Category {
            MenuChoice::CreateCategory
        } else {
            MenuChoice::CreateChannel
        };
        // A category's "+" makes a channel in it, as Discord's does; its
        // menu doesn't offer it.
        let in_category = kind != ChannelKind::Category && self.state.is_category(&place);
        let allowed = if in_category {
            self.may_create_channel(&place)
        } else {
            self.menu_choices(&place).contains(&choice)
        };
        if !allowed {
            return vec![];
        }
        // In the category it's in, or the category itself.
        let parent = self
            .category_of(&place)
            .or_else(|| in_category.then(|| place.clone()));
        let name = parent
            .as_deref()
            .and_then(|category| {
                self.categories(&self.server_of(category)?)
                    .into_iter()
                    .find(|known| known.id == category)
            })
            .map(|category| category.name)
            .unwrap_or_default();
        let kind = match self.state.rooms.iter().find(|room| room.id == place) {
            Some(room) if room.voice => ChannelKind::Voice,
            Some(_) => ChannelKind::Text,
            None => kind,
        };
        self.open_channel_dialog(
            &place,
            ChannelAsk::Create { parent },
            name,
            kind,
            Some(ChannelSettings::default()),
        );
        vec![]
    }

    /// Whether this account may set a Discord voice channel's status, as
    /// Discord lets it: with Set Voice Channel Status (which the owner and
    /// administrators hold) from inside the channel, even without Connect,
    /// and from outside only with Manage Channels as well.
    pub fn may_set_voice_status(&self, id: &str) -> bool {
        let connected_here =
            self.state.voice.active() && self.state.voice.room.as_deref() == Some(id);
        self.state.discord_online
            && self.state.rooms.iter().any(|room| {
                room.id == id && room.voice && !room.direct && room.network == Network::Discord
            })
            && self.may(id, Permission::SetVoiceStatus)
            && (connected_here || self.may(id, Permission::ManageChannels))
    }

    /// The voice channel whose row offers its status to set, under its
    /// name, as Discord's channel list does: the one this account is
    /// connected to, where it may set it. A click there opens the same
    /// dialog as Set channel status in its menu.
    pub fn voice_status_offered(&self) -> Option<&str> {
        let room = self
            .state
            .voice
            .active()
            .then_some(self.state.voice.room.as_deref())
            .flatten()?;
        self.may_set_voice_status(room).then_some(room)
    }

    /// Opens a Discord channel's or category's dialog from its menu: to
    /// copy it, or to make sure before deleting it, or to set a voice
    /// channel's status, which starts as the one it has unless that holds
    /// custom emoji, which the field would only write as their names.
    pub(super) fn ask_channel(&mut self, ask: ChannelAsk) -> Vec<Effect> {
        let (room, choice) = match &ask {
            ChannelAsk::Duplicate(room) => (room.clone(), MenuChoice::DuplicateChannel),
            ChannelAsk::Delete(room) => (room.clone(), MenuChoice::DeleteChannel),
            ChannelAsk::Status(room) => (room.clone(), MenuChoice::SetChannelStatus),
            ChannelAsk::Group(room) => (room.clone(), MenuChoice::EditGroup),
            ChannelAsk::Create { .. } => return vec![],
        };
        if !self.menu_choices(&room).contains(&choice) {
            return vec![];
        }
        let kind = self.channel_kind(&room);
        let name = self.channel_title(&room);
        let settings = ChannelSettings {
            name: match &ask {
                ChannelAsk::Delete(_) => String::new(),
                ChannelAsk::Status(room) => self
                    .state
                    .rooms
                    .iter()
                    .find(|known| &known.id == room && known.voice_status_emoji.is_empty())
                    .and_then(|known| known.voice_status.as_deref())
                    .unwrap_or_default()
                    .to_owned(),
                _ => name.clone(),
            },
            ..Default::default()
        };
        self.open_channel_dialog(&room, ask, name, kind, Some(settings));
        vec![]
    }

    /// The server id of the Discord server a room id names.
    fn server_of(&self, room: &str) -> Option<String> {
        discord::parse_room(room).map(|(guild, _)| discord::server_id(guild))
    }

    fn open_channel_dialog(
        &mut self,
        place: &str,
        ask: ChannelAsk,
        name: String,
        kind: ChannelKind,
        settings: Option<ChannelSettings>,
    ) {
        // One saving stays until Discord answers it.
        if self
            .state
            .channel_dialog
            .as_ref()
            .is_some_and(|dialog| dialog.saving)
        {
            return;
        }
        let server = self.server_of(place).unwrap_or_else(|| place.to_owned());
        let server_name = self
            .state
            .servers
            .iter()
            .find(|known| known.id == server)
            .map(|known| known.name.clone())
            .unwrap_or_default();
        self.state.channel_dialog = Some(ChannelDialog {
            ask,
            server,
            server_name,
            name,
            kind,
            settings,
            saving: false,
            error: None,
            icon: None,
            access: ChannelAccess::default(),
        });
    }

    /// The roles that see a private category, by its room id, by theirs;
    /// none for one @everyone sees.
    pub fn private_category(&self, category: &str) -> Option<Vec<String>> {
        use backcord_discord::ready::permission::VIEW_CHANNEL;
        let (guild, _) = discord::parse_room(category)?;
        let overwrites = self.snapshot_overwrites(category)?;
        let everyone = |known: &ChannelOverwrite| !known.member && known.id == guild;
        if !overwrites
            .iter()
            .any(|known| everyone(known) && known.deny & VIEW_CHANNEL != 0)
        {
            return None;
        }
        let roles = self.server_roles(&discord::server_id(guild));
        Some(
            overwrites
                .into_iter()
                .filter(|known| !known.member && !everyone(known))
                .filter(|known| known.allow & VIEW_CHANNEL != 0)
                .filter(|known| roles.iter().any(|role| role.id == known.id))
                .map(|known| known.id)
                .collect(),
        )
    }

    /// Takes who sees the channel being made, as its dialog sets it. A
    /// private one in a private category starts with the category's roles.
    pub(super) fn channel_access(&mut self, input: AccessInput) -> Vec<Effect> {
        let parent = match self.state.channel_dialog.as_ref().map(|dialog| &dialog.ask) {
            Some(ChannelAsk::Create { parent }) if input == AccessInput::Private(true) => {
                parent.as_deref()
            }
            _ => None,
        };
        let theirs = parent.and_then(|parent| self.private_category(parent));
        let Some(dialog) = self
            .state
            .channel_dialog
            .as_mut()
            .filter(|dialog| !dialog.saving && matches!(dialog.ask, ChannelAsk::Create { .. }))
        else {
            return vec![];
        };
        dialog.error = None;
        let access = &mut dialog.access;
        match input {
            AccessInput::Private(on) => {
                access.private = on;
                if let Some(roles) = theirs
                    && access.roles.is_empty()
                    && access.members.is_empty()
                {
                    access.roles = roles;
                }
            }
            AccessInput::Back => access.picking = false,
            AccessInput::Find(query) => {
                access.query.clone_from(&query);
                access.found.clear();
                if !query.trim().is_empty() {
                    return vec![Effect::Backend(Command::Discord(
                        DiscordCommand::RoleAction {
                            server: dialog.server.clone(),
                            action: crate::chat::RoleAction::FindMembers(query),
                        },
                    ))];
                }
            }
            AccessInput::Role(role) => {
                let picked = access.roles.len();
                access.roles.retain(|known| *known != role);
                if access.roles.len() == picked {
                    access.roles.push(role);
                }
            }
            AccessInput::Member(member) => {
                let picked = access.members.len();
                access.members.retain(|known| known.id != member.id);
                if access.members.len() == picked {
                    access.members.push(member);
                }
            }
        }
        vec![]
    }

    /// Takes members found for a private channel being made, if its dialog
    /// is still asking for them. Whether it was.
    pub(super) fn access_candidates(
        &mut self,
        server: &str,
        query: &str,
        members: &[RoleMember],
    ) -> bool {
        let Some(dialog) = self.state.channel_dialog.as_mut().filter(|dialog| {
            dialog.server == server && dialog.access.picking && dialog.access.query == query
        }) else {
            return false;
        };
        dialog.access.found = members.to_vec();
        true
    }

    /// The overwrites the channel being made starts with: none, or for a
    /// private one, those that keep everyone out of it but the roles and
    /// members picked and this account, which an administrator needs none
    /// for. None at all while the server isn't known, as a private channel
    /// would be made public.
    fn new_overwrites(&self, kind: ChannelKind) -> Option<Vec<ChannelOverwrite>> {
        let dialog = self.state.channel_dialog.as_ref()?;
        if !dialog.access.private {
            return Some(vec![]);
        }
        #[cfg(feature = "discord")]
        if let Some((server, _, me)) = self.discord_place(&dialog.server) {
            use backcord_discord::ready::permission;
            // What reaches it: a voice channel or stage is joined too.
            let joined = dialog.kind != ChannelKind::Category
                && matches!(kind, ChannelKind::Voice | ChannelKind::Stage);
            let access = if joined {
                permission::VIEW_CHANNEL | permission::CONNECT
            } else {
                permission::VIEW_CHANNEL
            };
            let allowed = |id: &str, member| ChannelOverwrite {
                id: id.to_owned(),
                member,
                allow: access,
                deny: 0,
            };
            let mut overwrites = vec![ChannelOverwrite {
                id: server.id.clone(),
                member: false,
                allow: 0,
                deny: access,
            }];
            if server.server_permissions(me, &server.marks.roles) != permission::ALL {
                overwrites.push(allowed(me, true));
            }
            overwrites.extend(dialog.access.roles.iter().map(|role| allowed(role, false)));
            overwrites.extend(
                dialog
                    .access
                    .members
                    .iter()
                    .filter(|member| member.id != me)
                    .map(|member| allowed(&member.id, true)),
            );
            return Some(overwrites);
        }
        let _ = kind;
        None
    }

    /// Asks Discord for the inbox's messages: those that mention this
    /// account, as the Mentions tab's filters say, or the unread ones of the
    /// rooms the inbox lists, unmuted. Without `all_servers`, the mentions
    /// are the open room's server's, or all of them from a DM.
    pub(super) fn load_inbox(
        &mut self,
        mentions: bool,
        everyone: bool,
        roles: bool,
        all_servers: bool,
    ) -> Vec<Effect> {
        let filter = crate::chat::MentionFilter {
            everyone,
            roles,
            server: (!all_servers)
                .then(|| {
                    self.state
                        .selected
                        .as_deref()
                        .and_then(stickers::room_server)
                })
                .flatten(),
        };
        let rooms: Vec<(String, Option<String>)> = if mentions {
            Vec::new()
        } else {
            self.state
                .rooms
                .iter()
                .filter(|room| !room.request && !room.unlisted)
                .filter(|room| room.mentions > 0 || (room.unread > 0 && !room.muted))
                // The rows the inbox shows, of which Discord's are asked about.
                .take(crate::chat::INBOX_ROOMS)
                .filter(|room| room.network == Network::Discord)
                .map(|room| (room.id.clone(), room.last_read.clone()))
                .collect()
        };
        let inbox = &mut self.state.inbox;
        if inbox.mentions != mentions || (mentions && inbox.filter != filter) {
            // The other list shows as it was left, until its answer comes.
            let left = std::mem::take(&mut inbox.messages);
            if inbox.mentions {
                self.put_aside.mentions = Some((inbox.filter.clone(), left));
            } else {
                self.put_aside.unreads = left;
            }
            inbox.messages = if mentions {
                let mut kept = self
                    .put_aside
                    .mentions
                    .take()
                    .filter(|(of, _)| *of == filter)
                    .map_or_else(Vec::new, |(_, messages)| messages);
                kept.retain(|message| !inbox.dismissed.contains(&message.id));
                kept
            } else {
                std::mem::take(&mut self.put_aside.unreads)
            };
        }
        if !mentions {
            // What was read since isn't unread any more.
            let snowflake = |id: &str| id.parse::<u64>().ok();
            let read: HashMap<&str, Option<u64>> = rooms
                .iter()
                .map(|(room, last)| {
                    let last = last.as_deref().and_then(|item| item.strip_prefix("d:"));
                    (room.as_str(), last.and_then(snowflake))
                })
                .collect();
            inbox.messages.retain(|message| {
                read.get(message.room.as_str())
                    .is_some_and(|last| snowflake(&message.id) > *last)
            });
        }
        inbox.mentions = mentions;
        inbox.filter = filter.clone();
        inbox.loading = true;
        inbox.error = None;
        // The rest of an earlier ask isn't waited for.
        let wait = self.inbox_wait.insert(crate::chat::Wait::default());
        vec![Effect::Backend(Command::Discord(DiscordCommand::Inbox {
            mentions,
            rooms,
            filter,
            wanted: wait.wanted(),
        }))]
    }

    /// The inbox's Unreads closed, or another of its tabs shows: chats not
    /// asked about yet aren't. What came stays, for the next time.
    pub(super) fn leave_unreads(&mut self) -> Vec<Effect> {
        let inbox = &mut self.state.inbox;
        if !inbox.mentions && inbox.loading {
            inbox.loading = false;
            self.inbox_wait = None;
        }
        vec![]
    }

    /// One of the unread rooms answered, before the rest: its card shows
    /// its messages at once.
    pub(super) fn inbox_room_came(&mut self, room: &str, came: Vec<crate::chat::InboxMessage>) {
        let inbox = &mut self.state.inbox;
        if inbox.mentions || !inbox.loading {
            return;
        }
        inbox.messages.retain(|message| message.room != room);
        inbox.messages.extend(came);
    }

    /// Channel Peek looks into `room`, or lets go of the one it shows. Only
    /// its newest messages are read: it isn't opened, and nothing tells
    /// Discord that anything was seen. One looked into a moment ago shows
    /// what came then.
    pub(super) fn peek(&mut self, room: Option<String>) -> Vec<Effect> {
        let Some(room) = room else {
            if let Some(peek) = &mut self.state.peek {
                peek.shown = false;
            }
            return vec![];
        };
        if let Some(peek) = &mut self.state.peek
            && peek.room == room
            && !matches!(peek.messages, Some(Err(_)))
            && peek.asked.elapsed() < PEEK_FRESH
        {
            peek.shown = true;
            return vec![];
        }
        self.state.peek = None;
        let readable = discord::parse_room(&room).is_some()
            && !self.age_gated(&room)
            && self
                .state
                .room(&room)
                .is_some_and(|room| !room.locked && !room.forum && !room.request);
        if !readable {
            return vec![];
        }
        self.state.peek = Some(Peek {
            room: room.clone(),
            messages: None,
            shown: true,
            asked: std::time::Instant::now(),
        });
        vec![Effect::Backend(Command::Discord(DiscordCommand::Peek {
            room,
        }))]
    }

    /// What Channel Peek asked for came: left if it's another room's by now.
    pub(super) fn peeked(
        &mut self,
        room: &str,
        result: Result<Vec<crate::chat::InboxMessage>, String>,
    ) {
        if let Some(peek) = &mut self.state.peek
            && peek.room == room
        {
            peek.messages = Some(result);
        }
    }

    /// The inbox's Mentions marks a message read: it leaves the list at
    /// once, and Discord's recent mentions.
    pub(super) fn mark_mention_read(&mut self, message: String) -> Vec<Effect> {
        let messages = &mut self.state.inbox.messages;
        let before = messages.len();
        messages.retain(|known| known.id != message);
        if messages.len() == before || !self.state.inbox.mentions {
            return vec![];
        }
        self.state.inbox.dismissed.push(message.clone());
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::DeleteRecentMention { message },
        ))]
    }

    /// The file chosen as the group's new icon in its dialog.
    pub(super) fn group_icon(&mut self, icon: Option<String>) -> Vec<Effect> {
        if let Some(dialog) = self
            .state
            .channel_dialog
            .as_mut()
            .filter(|dialog| matches!(dialog.ask, ChannelAsk::Group(_)) && !dialog.saving)
        {
            dialog.icon = icon;
            dialog.error = None;
        }
        vec![]
    }

    /// Carries out the channel dialog with what it was given: of `kind` for
    /// a channel it makes. A private one goes on to who sees it first.
    pub(super) fn save_channel(
        &mut self,
        kind: ChannelKind,
        settings: ChannelSettings,
    ) -> Vec<Effect> {
        let overwrites = self.new_overwrites(kind);
        let community = self
            .state
            .channel_dialog
            .as_ref()
            .is_some_and(|dialog| self.community_server(&dialog.server));
        let Some(dialog) = self
            .state
            .channel_dialog
            .as_mut()
            .filter(|dialog| !dialog.saving && dialog.settings.is_some())
        else {
            return vec![];
        };
        let kind = match dialog.ask {
            // Making a channel chooses its kind; a category stays one, and
            // a channel stays what it was.
            ChannelAsk::Create { .. } if dialog.kind != ChannelKind::Category => {
                if kind == ChannelKind::Category {
                    ChannelKind::Text
                } else {
                    kind
                }
            }
            _ => dialog.kind,
        };
        let mut settings = settings;
        settings.name.truncate(settings.name.trim_end().len());
        let leading = settings.name.len() - settings.name.trim_start().len();
        settings.name.drain(..leading);
        // A group keeps its name as written, or goes by its members' with none.
        if let ChannelAsk::Group(room) = dialog.ask.clone() {
            if settings.name.chars().count() > CHANNEL_NAME_LIMIT {
                dialog.error = Some(format!(
                    "Names can be up to {CHANNEL_NAME_LIMIT} characters."
                ));
                return vec![];
            }
            dialog.saving = true;
            dialog.error = None;
            // The dialog starts with the group's title, which for one with
            // no name is its members' names: left as it was, the name is
            // left alone rather than made that.
            let name = (settings.name != dialog.name).then_some(settings.name);
            return vec![Effect::Backend(Command::Discord(
                DiscordCommand::EditGroup {
                    room,
                    name,
                    icon: dialog.icon.clone(),
                },
            ))];
        }
        // Discord's text channel names are lower case, with dashes for
        // spaces, a forum's and an announcement channel's too.
        let text = matches!(
            kind,
            ChannelKind::Text | ChannelKind::Forum | ChannelKind::Announcement
        );
        if text {
            settings.name = settings
                .name
                .to_lowercase()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join("-");
        }
        let deleting = matches!(dialog.ask, ChannelAsk::Delete(_));
        let status = matches!(dialog.ask, ChannelAsk::Status(_));
        let problem = if deleting {
            None
        } else if status {
            (settings.name.chars().count() > VOICE_STATUS_LIMIT)
                .then(|| format!("Statuses can be up to {VOICE_STATUS_LIMIT} characters."))
        } else if settings.name.is_empty() {
            Some("Give it a name.".to_owned())
        } else if settings.name.chars().count() > CHANNEL_NAME_LIMIT {
            Some(format!(
                "Names can be up to {CHANNEL_NAME_LIMIT} characters."
            ))
        } else if settings.topic.chars().count() > topic_limit(kind == ChannelKind::Forum) {
            Some(format!(
                "Topics can be up to {} characters.",
                topic_limit(kind == ChannelKind::Forum)
            ))
        } else if !SLOWMODES.contains(&settings.slowmode) {
            Some("Pick one of the slowmodes.".to_owned())
        } else if matches!(kind, ChannelKind::Announcement | ChannelKind::Stage) && !community {
            Some("Only Community servers have channels of this type.".to_owned())
        } else {
            None
        };
        if let Some(problem) = problem {
            dialog.error = Some(problem);
            return vec![];
        }
        dialog.error = None;
        let creating = matches!(dialog.ask, ChannelAsk::Create { .. });
        if creating && dialog.access.private && !dialog.access.picking {
            dialog.kind = kind;
            dialog.access.picking = true;
            return vec![];
        }
        let Some(overwrites) = overwrites else {
            dialog.error = Some("Sorry, something went wrong.".to_owned());
            return vec![];
        };
        dialog.saving = true;
        let command = match dialog.ask.clone() {
            ChannelAsk::Create { parent } => DiscordCommand::CreateChannel {
                server: dialog.server.clone(),
                kind,
                parent,
                copy_of: None,
                settings: Box::new(settings),
                overwrites,
            },
            ChannelAsk::Duplicate(room) => DiscordCommand::CreateChannel {
                server: dialog.server.clone(),
                kind,
                parent: None,
                copy_of: Some(room),
                settings: Box::new(settings),
                overwrites: vec![],
            },
            ChannelAsk::Delete(room) => DiscordCommand::DeleteChannel { room },
            ChannelAsk::Status(room) => DiscordCommand::SetVoiceStatus {
                room,
                status: settings.name,
            },
            ChannelAsk::Group(_) => return vec![],
        };
        dialog.kind = kind;
        vec![Effect::Backend(Command::Discord(command))]
    }

    /// Closes the channel dialog once Discord did what it asked, opening a
    /// text channel it made, as Discord's client does; or says why not.
    pub(super) fn channel_saved(&mut self, result: Result<Option<String>, String>) {
        let Some(dialog) = self
            .state
            .channel_dialog
            .as_mut()
            .filter(|dialog| dialog.saving)
        else {
            return;
        };
        match result {
            Ok(made) => {
                if matches!(
                    dialog.kind,
                    ChannelKind::Text | ChannelKind::Forum | ChannelKind::Announcement
                ) {
                    self.pending_open = made;
                }
                self.state.channel_dialog = None;
            }
            Err(error) => {
                dialog.saving = false;
                dialog.error = Some(error);
            }
        }
    }
}
