//! Moving between servers, DMs and rooms, and starting DMs.

use super::*;
use crate::chat::Muting;

/// What a conversation's or server's menu offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuChoice {
    /// Open in New Tab: a channel or DM in a channel tab of its own. The
    /// window adds it, as its tabs are the window's.
    OpenInNewTab,
    /// Open in New Window: a conversation in a window of its own (Pop Out
    /// Chat). The window adds it, as the windows are its own.
    OpenInNewWindow,
    /// Open beside: a conversation kept beside the open one (Side by Side).
    /// The window adds it, as it knows whether there's room.
    OpenBeside,
    MarkRead,
    JoinVoice,
    /// Join Without Entrance Sound: a Discord server's voice channel, when
    /// a join sound would play there.
    JoinQuietly,
    /// Join with Second Account: a voice channel joined by the second
    /// saved account, in its own window (Double Call). The window adds it,
    /// as Double Call is the window's (`call_tools.rs`).
    JoinWithSecondAccount,
    /// A voice channel's chat, without joining it.
    OpenChat,
    /// The other person's profile, in a one-to-one DM.
    Profile,
    /// Open the DM with someone, starting it if need be.
    Message,
    /// Send someone a Discord friend request, accept theirs, or cancel
    /// this account's.
    AddFriend,
    AcceptFriend,
    CancelFriendRequest,
    /// Keep a DM at the top of the DM list on this device, or stop.
    Pin,
    Unpin,
    /// Put a DM in a new folder of the DM list, on this device, or take it
    /// out of its own; rename or delete a folder. See `dm_folders.rs`.
    NewDmFolder,
    RemoveFromDmFolder,
    RenameDmFolder,
    DeleteDmFolder,
    /// Start a DM's call, or join the one going on.
    Call,
    /// Write this account's note on a Discord DM's other person, or the
    /// nickname it gives them as a friend.
    AddNote,
    AddNickname,
    EditNickname,
    /// Local Nicknames: a name for them only this account sees, here.
    LocalName,
    /// Mark User: their name held as it is and red in voice, ticked while
    /// they're marked.
    MarkUser,
    /// User Notes and User Flags: a note and a label for them only this
    /// account sees, here.
    LocalNote,
    LocalFlag,
    /// User PFP, Edit Users, Disguise and Friend Tags: a look of theirs only
    /// this account sees, here.
    LocalLook(crate::people_plus::LocalLook),
    /// Name History: the names they went by.
    NameHistory,
    /// Status Alerts: choose what of theirs notifies (coming online, going
    /// offline, their status and activities), in a dialog of the window's.
    StatusAlerts,
    /// Local Edits: a server's, channel's or category's name, icon, colour
    /// and emoji as shown here alone, in a dialog of the window's. The
    /// window adds it to their menus while the plug-in is on.
    EditLocally,
    /// Close a one-to-one Discord DM.
    CloseDm,
    /// Leave a Discord group DM, asking first.
    LeaveGroup,
    /// Wait for a spot in a full Discord voice channel: be told when one
    /// frees up, or join then; or stop waiting. See `calls.rs`.
    NotifyWhenFree,
    JoinWhenFree,
    StopWaitingForSpot,
    /// A group DM's name and icon.
    EditGroup,
    /// Cancella tutto: delete every message this account sent in a Discord
    /// DM or server, asking first; or stop the one going on. The window
    /// adds them to a DM's and a server's menu; see `delete_all.rs`.
    DeleteAll,
    StopDeleteAll,
    /// Export Chat: save a Discord channel's, DM's or group's history to a
    /// file. The window adds it to their menus; see `chat_export.rs`.
    ExportChat,
    /// Message Logger: take every deleted message the room on screen still
    /// shows out of its chat, here only. The window adds it to the menu of
    /// a channel, DM or group on screen, greyed while it shows none; see
    /// `ephemeral.rs`.
    RemoveDeleted,
    /// Encrypted Messages: the chat's password, in a dialog of the
    /// window's. Added to a Discord channel's, DM's or group's menu while
    /// it's on.
    EncryptionPassword,
    /// Jump to Date: a calendar under the search box, whose day shows the
    /// conversation from that day's first message. The window adds it to
    /// the menus [`AppState::may_jump_to_date`] allows.
    JumpToDate,
    /// Jump to First Message: the conversation from its very first message,
    /// after Jump to Date in the same menus.
    JumpToFirst,
    /// Mute All Servers: every Discord server muted and marked as read.
    /// The window adds it to a server's menu while the plug-in is on.
    MuteAllServers,
    /// Unmute All Servers: every Discord server unmuted, beside Mute All
    /// Servers in a server's menu.
    UnmuteAllServers,
    /// Server Info: a card of the server's facts, each copied by a click.
    /// The window adds it to a server's menu while the plug-in is on.
    ServerInfo,
    /// Server Copier: a new server of this account's like this one. The
    /// window adds it to a server's menu while the plug-in is on.
    CopyServer,
    /// Auto Translate: turned on or off for a channel or DM. The window adds
    /// it to their menus while the plug-in is on.
    AutoTranslateOn,
    /// Channel Gallery: the conversation's pictures and videos in a grid.
    Gallery,
    /// Media Wall: every picture, video and file of the conversation, by
    /// month.
    MediaWall,
    /// Read Later: the conversation put in the inbox's To do, or taken out.
    ReadLater,
    NotReadLater,
    /// Icon Export: a server's custom emoji copied as a Markdown list.
    CopyEmojiList,
    AutoTranslateOff,
    /// Send someone an invite to one of this account's Discord servers, in
    /// a submenu of them; see `places.rs`.
    InviteToServer,
    /// Add a friend to one of this account's Discord group DMs, in a
    /// submenu of them, the group whose call it's in first; they're rung
    /// for that call. See `places.rs`.
    AddToGroup,
    Unfriend,
    Ignore,
    Unignore,
    Block,
    Unblock,
    /// Report a Discord user to Discord, from their menu: Report User.
    ReportUser,
    /// Mute a Discord DM for one of [`MUTE_TIMES`], or unmute it.
    Mute,
    Unmute,
    /// Run an app's user command on them, from a submenu of those the open
    /// room's command index offers; see `commands.rs`.
    Apps,
    /// Copy a link to it that its network's apps open.
    CopyLink,
    /// Copy its id as its network knows it.
    CopyId,
    /// View Icons: their avatar, or a server's icon, large. The window adds
    /// them while Extra Features turn it on.
    ViewAvatar,
    /// Copy Profile Link, Copy Avatar Image Link and Copy Banner Image
    /// Link: a Discord user's `https://discord.com/users/{id}`, and their
    /// avatar's and banner's pictures at full size. The window adds them to
    /// someone's menu.
    CopyProfileLink,
    CopyAvatarLink,
    CopyBannerLink,
    /// Copy Anything: their name, username and status as text.
    CopyName,
    CopyUsername,
    CopyStatus,
    /// Copy Anything too: their mention (`<@id>`), the first link in their
    /// status, and their profile theme's two colours.
    CopyMention,
    CopyStatusLink,
    CopyProfileColors,
    /// Follow them into voice, or stop, with its box ticked while it
    /// does; the window adds it while Extra Features turn Follow on.
    FollowVoice,
    /// The notification plug-ins' boxes: Message Notifier's (every message
    /// of theirs notifies), Silence Users' and Bypass Do Not Disturb's; the
    /// window adds them to a Discord user's menu while each is on, and
    /// Bypass to a Discord server's, channel's or DM's.
    AlwaysNotify,
    SilencePings,
    BypassDnd,
    /// Voice Alerts' box: they're among its people. The window adds it to a
    /// Discord user's menu while Voice Alerts is on.
    VoiceAlert,
    ViewIcon,
    /// A server's banner, large.
    ViewBanner,
    /// Permissions Viewer: a member's permissions where their menu opens,
    /// or this account's own in a server, channel or category. The window
    /// adds them while Extra Features turn it on; see
    /// `permissions_viewer.rs`.
    Permissions,
    MyPermissions,
    // A Discord server member's; see `members.rs`.
    /// Mention them in the open channel's composer.
    Mention,
    /// Change their nickname in the server, or this account's own.
    ServerNickname,
    /// Give them roles or take them away, in a submenu of the server's.
    Roles,
    /// Open in Mod View: Discord's panel on them for moderators; see
    /// `mod_view.rs`.
    ModView,
    Timeout,
    RemoveTimeout,
    Kick,
    Ban,
    /// Give the server to them, from Members in its settings.
    TransferOwnership,
    /// As a Discord group DM's owner, take another of its people out of
    /// it, or give it to them, asking first.
    RemoveFromGroup,
    MakeGroupOwner,
    // A member's in a voice channel, as its menu there offers them.
    /// Mute someone for this account alone, as a box to tick.
    LocalMute,
    /// Mute the soundboard sounds someone plays, for this account alone,
    /// as a box to tick.
    SoundboardMute,
    /// Stop showing someone's camera, and asking the call for it, for this
    /// account alone: Disable Video, or Enable Video once it's off.
    DisableVideo,
    /// Let someone's voice skip the high-pass, the gate and the compressor,
    /// for this account alone, as a box to tick; the limiter holds it.
    BypassEffects,
    /// This account's own mute and deafen in the call it's in here.
    SelfMute,
    SelfDeafen,
    /// Move them to another voice channel, in a submenu of those.
    MoveTo,
    /// Mute or deafen them for everyone, as boxes to tick, or take them
    /// out of voice.
    ServerMute,
    ServerDeafen,
    Disconnect,
    /// On the stage the call is on: invite a listener to speak, or move a
    /// speaker to the audience.
    InviteToSpeak,
    MoveToAudience,
    // A Discord server channel's or category's notifications: muting it for
    // one of [`MUTE_TIMES`], or unmuting it, and which of its messages notify.
    ChannelMute,
    ChannelNotifications,
    // A Discord server's, category's and channel's own; see `places`.
    /// Mute a Discord server for one of [`MUTE_TIMES`], or unmute it.
    MuteServer,
    UnmuteServer,
    /// A Discord server's notification level and its switches, in a submenu.
    ServerNotifications,
    /// A box to tick that keeps a Discord server's muted channels out of
    /// its channel list.
    HideMuted,
    /// Make an invite link to a Discord server or channel.
    Invite,
    /// Pin a Discord server's channel to the top of its channel list, for
    /// this account wherever it signs in, or unpin it.
    PinChannel,
    UnpinChannel,
    /// Add a Discord server's channel or category to its channel list, or
    /// remove it, while the list shows only those this account follows;
    /// or stop following the category a channel is followed through.
    AddToChannelList,
    RemoveFromChannelList,
    UnfollowCategory,
    /// Show every channel of a Discord server, or only those this account
    /// follows; a checkbox.
    ShowAllChannels,
    /// Make a channel in a Discord server, or one like a channel in its
    /// category; make a category.
    CreateChannel,
    CreateCategory,
    /// Change a Discord channel or category, copy a channel, or delete one.
    EditChannel,
    DuplicateChannel,
    DeleteChannel,
    /// Set a Discord voice channel's status.
    SetChannelStatus,
    /// Leave a Discord server this account doesn't own.
    LeaveServer,
    /// Join a Discord thread this account isn't in, or leave one it is.
    JoinThread,
    LeaveThread,
    /// Close a Discord thread or open it again, lock it or unlock it, as a
    /// moderator may, and its owner close and open it while it isn't
    /// locked; `true` for a forum post, which Discord's menu names so. See
    /// `places.rs`.
    CloseThread(bool),
    OpenThread(bool),
    LockThread(bool),
    UnlockThread(bool),
    /// Change this account's nickname in a Discord server, through a
    /// member's nickname dialog.
    EditServerProfile,
    /// Open a Discord server's settings, to the pages this account may
    /// change.
    ServerSettings,
    /// Whether a Discord server's members can send this account DMs, see
    /// its activity and join it: boxes to tick in a submenu, as Discord's
    /// Privacy Settings.
    PrivacySettings,
    /// Open a Discord Community server's rules and questions for its
    /// members, to answer them again.
    ChannelsRoles,
    /// Name and colour a Discord server folder of the rail, in a dialog
    /// of Discord's preset colours and a colour pad.
    FolderColour,
    /// Add a Discord channel, thread or DM to the account's Favorites, or
    /// take it out, or name it there; make a category of them, rename one, or
    /// delete it. See
    /// `favorites.rs`.
    AddToFavorites,
    RemoveFromFavorites,
    FavoriteNickname,
    CreateFavoriteCategory,
    RenameFavoriteCategory,
    DeleteFavoriteCategory,
    /// Fold every category of a Discord server's channel list, from a
    /// category's menu; close every folder of the rail, from a folder's.
    /// The window keeps both.
    CollapseAllCategories,
    CloseAllFolders,
    /// Hide Servers: the server leaves the rail and the quick switcher
    /// until Settings shows it again. Server Pinner: it stays at the top
    /// of the rail, in the order pinned, or no more. Only the window keeps
    /// them, and offers them in a server's menu.
    HideServer,
    ShowServer,
    PinServer,
    UnpinServer,
}

/// How long [`MenuChoice::Mute`] mutes for, as Discord's client offers.
pub const MUTE_TIMES: [Muting; 6] = [
    Muting::Minutes(15),
    Muting::Minutes(60),
    Muting::Minutes(3 * 60),
    Muting::Minutes(8 * 60),
    Muting::Minutes(24 * 60),
    Muting::Always,
];

impl AppState {
    /// What the menu of a listed server or conversation offers, in order;
    /// nothing for one that isn't listed.
    pub fn menu_choices(&self, id: &str) -> Vec<MenuChoice> {
        if self.servers.iter().any(|server| server.id == id) {
            self.server_choices(id)
        } else if self.is_folder(id) {
            self.folder_choices(id)
        } else if self.is_dm_folder(id) {
            self.dm_folder_choices()
        } else if id == FAVORITES || self.favorite_category(id).is_some() {
            self.favorites_choices(id)
        } else if self.is_category(id) {
            self.notification_choices()
        } else {
            self.room_choices(id)
        }
    }

    /// Whether an id names a category of a listed Discord server: a room id
    /// in the server that names none of its rooms. Only a category's heading
    /// asks for a menu by one.
    pub fn is_category(&self, id: &str) -> bool {
        discord::parse_room(id).is_some_and(|(guild, _)| {
            guild != discord::DM_GUILD
                && self
                    .servers
                    .iter()
                    .any(|server| discord::parse_server(&server.id) == Some(guild))
                && !self.has_room(id)
        })
    }

    /// A Discord server channel's or category's notification choices.
    fn notification_choices(&self) -> Vec<MenuChoice> {
        if self.preview || self.discord_user.is_none() {
            return vec![];
        }
        vec![MenuChoice::ChannelMute, MenuChoice::ChannelNotifications]
    }

    /// What someone's menu offers, by Discord user id or Matrix ID: their
    /// profile when BACKCORD knows them, a DM, Discord friendship and
    /// blocking, never for this account; in their DM, what the DM's menu
    /// offers.
    pub fn person_choices(&self, user: &str) -> Vec<MenuChoice> {
        // In their own DM, someone's menu is the DM's, less what's about it
        // as a conversation in the list; its ID is theirs.
        if let Some(dm) = self
            .selected_room()
            .filter(|room| room.direct && room.person.as_deref() == Some(user))
        {
            let mut choices = self.room_choices(&dm.id);
            choices.retain(|choice| !matches!(choice, MenuChoice::MarkRead | MenuChoice::CopyLink));
            return choices;
        }
        let me =
            self.discord_user.as_deref() == Some(user) || self.account.as_deref() == Some(user);
        let mut choices = vec![];
        // A profile comes from a conversation: the open one, or a friend's DM.
        let listed = self.selected_room().is_some() && self.person(user).is_some();
        let friend = self.friends.iter().any(|friend| friend.id == user)
            && (self.selected.is_some() || self.dm_with(user).is_some());
        if listed || friend {
            choices.push(MenuChoice::Profile);
        }
        if !me && self.can_message(user) {
            choices.push(MenuChoice::Message);
        }
        // Matrix IDs start with `@`; Discord user ids are numbers.
        if !me && !self.preview && !user.starts_with('@') && self.discord_user.is_some() {
            let blocked = self.is_blocked(user);
            match self.relation(user) {
                // Discord takes no request to someone blocked.
                Relation::Stranger if !blocked => choices.push(MenuChoice::AddFriend),
                Relation::Incoming => choices.push(MenuChoice::AcceptFriend),
                Relation::Outgoing => choices.push(MenuChoice::CancelFriendRequest),
                Relation::Stranger | Relation::Friend | Relation::Me | Relation::Bot => {}
            }
            // As a profile's More menu offers it in Discord's client.
            choices.push(if blocked {
                MenuChoice::Unblock
            } else {
                MenuChoice::Block
            });
            if self.may_report_user(user) {
                choices.push(MenuChoice::ReportUser);
            }
        }
        if !self.preview {
            choices.push(MenuChoice::CopyId);
        }
        choices
    }

    /// Whether BACKCORD can open a DM with someone: one that's listed, or a new
    /// one with a Matrix user or any other Discord user, by their id. Discord
    /// makes a DM with anyone, wherever their menu opens (a mention in the
    /// inbox, a voice list, a server's settings) and whether or not the open
    /// channel knows them; one it refuses to make comes back as a notice.
    pub(super) fn can_message(&self, user: &str) -> bool {
        self.dm_with(user).is_some()
            || (!self.preview
                && (user.starts_with('@')
                    || self.discord_user.as_deref().is_some_and(|me| {
                        me != user
                            && !user.is_empty()
                            && user.bytes().all(|byte| byte.is_ascii_digit())
                    })))
    }

    /// Whether the open conversation is a Discord server's channel.
    #[cfg_attr(
        not(feature = "discord"),
        allow(dead_code, reason = "only Discord uses it")
    )]
    pub(super) fn discord_server_open(&self) -> bool {
        self.selected
            .as_deref()
            .and_then(discord::parse_room)
            .is_some_and(|(guild, _)| guild != discord::DM_GUILD)
    }

    /// Whether joining a Discord server's voice channel `room` would play a
    /// join sound: the account's settings give one for its server or every
    /// server.
    fn join_sound_plays(&self, room: &ChatRoom) -> bool {
        let Some((guild, _)) = discord::parse_room(&room.id).filter(|_| !room.direct) else {
            return false;
        };
        self.join_sounds
            .iter()
            .any(|join| join.server.as_deref().is_none_or(|server| server == guild))
    }

    /// The listed one-to-one DM with someone.
    pub(super) fn dm_with(&self, user: &str) -> Option<&ChatRoom> {
        self.rooms
            .iter()
            .map(Arc::as_ref)
            .find(|room| room.direct && room.person.as_deref() == Some(user))
    }

    /// What a listed conversation's menu offers. The preview's rooms have no
    /// network to read them on or link to.
    fn room_choices(&self, id: &str) -> Vec<MenuChoice> {
        let Some(room) = self.rooms.iter().find(|room| room.id == id) else {
            return vec![];
        };
        let mut choices = vec![];
        if !self.preview && to_read(room) {
            choices.push(MenuChoice::MarkRead);
        }
        let connected = self.voice.active() && self.voice.room.as_deref() == Some(id);
        if room.voice && !connected && self.can_join_voice(id) {
            choices.push(MenuChoice::JoinVoice);
            if self.join_sound_plays(room) {
                choices.push(MenuChoice::JoinQuietly);
            }
        }
        // A full one may be waited on.
        if room.voice && !connected && !self.preview && self.voice_full(id) {
            if self.spot_wait.as_ref().is_some_and(|wait| wait.room == id) {
                choices.push(MenuChoice::StopWaitingForSpot);
            } else {
                choices.extend([MenuChoice::NotifyWhenFree, MenuChoice::JoinWhenFree]);
            }
        }
        if room.voice_chat() {
            choices.push(MenuChoice::OpenChat);
        }
        if room.person.is_some() {
            choices.push(MenuChoice::Profile);
        }
        if room.direct && !room.request && !self.preview {
            choices.push(if self.pinned.contains(&room.id) {
                MenuChoice::Unpin
            } else {
                MenuChoice::Pin
            });
        }
        if room.direct && self.dm_folder_of(&room.id).is_some() {
            choices.push(MenuChoice::RemoveFromDmFolder);
        }
        if room.direct && !connected && self.can_join_voice(id) {
            choices.push(MenuChoice::Call);
        }
        let discord = room.network == Network::Discord
            && room.direct
            && !self.preview
            && self.discord_user.is_some();
        if discord && let Some(person) = &room.person {
            choices.push(MenuChoice::AddNote);
            let friend = self.friends.iter().find(|friend| &friend.id == person);
            match friend.map(|friend| friend.nickname.is_some()) {
                Some(false) => choices.push(MenuChoice::AddNickname),
                Some(true) => choices.push(MenuChoice::EditNickname),
                None => {}
            }
            if crate::extras::local_nicknames() {
                choices.push(MenuChoice::LocalName);
            }
            if crate::extras::mark_users() {
                choices.push(MenuChoice::MarkUser);
            }
            if crate::localedit_status::on() {
                choices.push(MenuChoice::StatusAlerts);
            }
            if crate::extras::user_notes() {
                choices.push(MenuChoice::LocalNote);
            }
            if crate::extras::user_flags() {
                choices.push(MenuChoice::LocalFlag);
            }
            choices.extend(crate::people_plus::menu_choices());
            #[cfg(feature = "discord")]
            if backcord_discord::name_history::on() {
                choices.push(MenuChoice::NameHistory);
            }
            if !room.request {
                choices.push(MenuChoice::CloseDm);
            }
            choices.extend(self.relationship_choices(person));
        }
        if discord && !room.request {
            choices.push(if room.muted {
                MenuChoice::Unmute
            } else {
                MenuChoice::Mute
            });
        }
        // After muting, as in Discord's menu; Discord takes it only while
        // connected.
        if discord && room.person.is_none() && !room.request && self.discord_online {
            choices.push(MenuChoice::EditGroup);
            choices.push(MenuChoice::LeaveGroup);
        }
        // A thread's notifications are its own, which its thread member
        // keeps: `Application::discord_channel_choices` adds them.
        if room.network == Network::Discord
            && !room.direct
            && !room.voice
            && !room.locked
            && room.parent.is_none()
        {
            choices.extend(self.notification_choices());
        }
        if !self.preview {
            choices.extend([MenuChoice::CopyLink, MenuChoice::CopyId]);
        }
        choices
    }

    /// How a DM's or a server member's menu changes how this Discord
    /// account stands with someone: friendship, ignoring and blocking.
    pub(super) fn relationship_choices(&self, person: &str) -> Vec<MenuChoice> {
        let has = |list: &[String]| list.iter().any(|listed| listed == person);
        let blocked = self.is_blocked(person);
        let friendship = match self.relation(person) {
            Relation::Friend => Some(MenuChoice::Unfriend),
            // Discord takes no request to someone blocked.
            Relation::Stranger if !blocked => Some(MenuChoice::AddFriend),
            Relation::Incoming => Some(MenuChoice::AcceptFriend),
            Relation::Outgoing => Some(MenuChoice::CancelFriendRequest),
            Relation::Stranger | Relation::Me | Relation::Bot => None,
        };
        let ignore = if has(&self.discord_ignored) {
            MenuChoice::Unignore
        } else {
            MenuChoice::Ignore
        };
        let block = if blocked {
            MenuChoice::Unblock
        } else {
            MenuChoice::Block
        };
        friendship
            .into_iter()
            .chain([ignore, block])
            .chain(
                self.may_report_user(person)
                    .then_some(MenuChoice::ReportUser),
            )
            .collect()
    }

    /// What a listed server's menu offers.
    fn server_choices(&self, id: &str) -> Vec<MenuChoice> {
        let mut choices = vec![];
        if self.preview {
            return choices;
        }
        if self.unread_channels(id).next().is_some() {
            choices.push(MenuChoice::MarkRead);
        }
        choices.extend([MenuChoice::CopyLink, MenuChoice::CopyId]);
        choices
    }

    /// Whether an id names a folder of servers on the rail.
    fn is_folder(&self, id: &str) -> bool {
        self.folder_servers(id).next().is_some()
    }

    /// The servers in a rail folder.
    fn folder_servers(&self, id: &str) -> impl Iterator<Item = &ChatServer> {
        self.servers
            .iter()
            .map(Arc::as_ref)
            .filter(move |server| server.folder.as_ref().is_some_and(|folder| folder.id == id))
    }

    /// What a rail folder's menu offers: marking its servers read, as
    /// Discord's does, while there's something to read, and its name and
    /// colour.
    fn folder_choices(&self, id: &str) -> Vec<MenuChoice> {
        if self.preview {
            return vec![];
        }
        let mut choices = Vec::new();
        if self.unread_in_folder(id).next().is_some() {
            choices.push(MenuChoice::MarkRead);
        }
        choices.push(MenuChoice::FolderColour);
        choices.push(MenuChoice::CloseAllFolders);
        choices
    }

    /// The channels of a folder's servers with messages to read.
    fn unread_in_folder(&self, id: &str) -> impl Iterator<Item = &ChatRoom> {
        self.folder_servers(id)
            .flat_map(|server| self.unread_channels(&server.id))
    }

    /// The server's channels with messages to read.
    fn unread_channels(&self, id: &str) -> impl Iterator<Item = &ChatRoom> {
        let channels = self
            .servers
            .iter()
            .find(|server| server.id == id)
            .map(|server| server.channels.as_slice())
            .unwrap_or_default();
        self.rooms
            .iter()
            .map(Arc::as_ref)
            .filter(move |room| channels.contains(&room.id) && unread(room))
    }
}

pub(super) fn unread(room: &ChatRoom) -> bool {
    room.unread > 0 || room.mentions > 0
}

/// Whether reading `room` has something to tell its network: it's unread,
/// or muted with something to read, which shows no mark. Untold, that came
/// back as unread once the mute ended, and stayed so on other devices.
pub(super) fn to_read(room: &ChatRoom) -> bool {
    unread(room) || room.behind
}

/// A link to a room or server that its network's apps open: Discord's own,
/// or matrix.to's, through the server a Matrix id names when it names one.
pub fn network_link(id: &str) -> String {
    match id.strip_prefix(discord::PREFIX) {
        Some(discord) => format!(
            "https://discord.com/channels/{}",
            discord.replacen(':', "/", 1)
        ),
        None => match id.split_once(':') {
            Some((_, server)) => format!("https://matrix.to/#/{id}?via={server}"),
            None => format!("https://matrix.to/#/{id}"),
        },
    }
}

/// A room's or server's id as its network knows it: a Discord channel's or
/// server's, or a Matrix room's or Space's.
pub fn network_id(id: &str) -> &str {
    match id.strip_prefix(discord::PREFIX) {
        Some(discord) => discord.rsplit(':').next().unwrap_or(discord),
        None => id,
    }
}

impl Application {
    pub(super) fn navigate(&mut self, navigation: Navigation) -> Vec<Effect> {
        if self.state.navigation == navigation {
            return vec![];
        }
        if let Navigation::Server(id) = &navigation
            && !self.state.servers.iter().any(|server| &server.id == id)
        {
            return vec![];
        }
        self.state.navigation = navigation;
        // A room restored records the screen it replaces in the history, so
        // they go once it has.
        let effects = self.restore_selection();
        self.state.dm_screen = None;
        self.state.add_friend = None;
        self.state.browse = None;
        self.state.boosts_page = None;
        effects
    }

    /// Where a conversation is listed: in the Favorites, one of them opens
    /// there.
    fn listed_under(&self, room: &ChatRoom) -> Option<Navigation> {
        if self.state.navigation == Navigation::Favorites && self.state.is_favorite(&room.id) {
            Some(Navigation::Favorites)
        } else if room.direct {
            Some(Navigation::DirectMessages)
        } else {
            self.state
                .servers
                .iter()
                .find(|server| server.channels.contains(&room.id))
                .map(|server| Navigation::Server(server.id.clone()))
        }
    }

    /// A chat window (`chatwin` in backcord-iced) opens on its own
    /// conversation as soon as it's listed, the list kept on this computer
    /// too. Until then nothing is open in it: the first DM, which another
    /// window opens on, would be loaded here, and even marked read, though
    /// nobody asked to see it. None once it showed something, and in any
    /// other window.
    fn open_window_room(&mut self) -> Option<Vec<Effect>> {
        if self.window_room_shown || self.state.preview {
            return None;
        }
        let id = scheduled::window_room()?;
        let Some(room) = self.state.rooms.iter().find(|room| room.id == id) else {
            return Some(vec![]);
        };
        // No other conversation of its server is restored on the way.
        if let Some(navigation) = self.listed_under(room) {
            self.state.navigation = navigation;
        }
        // A thread asked for that has listed opens here, once.
        self.pending_open
            .take_if(|pending| *pending == id && self.pending_jump.is_none());
        Some(self.select_showing(id, true))
    }

    /// Goes to wherever a conversation is listed and shows it; with `chat`,
    /// a voice channel's chat rather than its call.
    pub(super) fn open(&mut self, id: String, chat: bool) -> Vec<Effect> {
        let Some(room) = self.state.rooms.iter().find(|room| room.id == id) else {
            // The one conversation of a chat window: nothing shows in its
            // place, so it says why.
            let own = scheduled::window_room().as_ref() == Some(&id);
            let effects = self.open_thread(id, false);
            if own && effects.is_empty() && self.state.discord_online && !self.state.preview {
                self.state.notice = Some(
                    "BACKCORD can't open that conversation. It may be closed, or in a server you left."
                        .into(),
                );
            }
            return effects;
        };
        let navigation = self.listed_under(room);
        // Crossing to another server or the direct messages restores a
        // conversation there first, which is no stop of its own: the history
        // notes the one that gives way to this conversation instead.
        let crossing = !self.state.nav_walking
            && navigation
                .as_ref()
                .is_some_and(|navigation| *navigation != self.state.navigation);
        if crossing {
            let previous = self.state.place();
            self.state
                .record_visit(previous, &HistoryPlace::Room(id.clone()));
            self.state.nav_walking = true;
        }
        let mut effects = navigation
            .map(|navigation| self.dispatch(Action::Navigate(navigation)))
            .unwrap_or_default();
        effects.extend(self.select_showing(id, chat));
        if crossing {
            self.state.nav_walking = false;
        }
        effects
    }

    /// Opens the quick switcher with nothing searched for, unless a dialog
    /// has the keyboard, or closes it.
    pub(super) fn toggle_switcher(&mut self) -> Vec<Effect> {
        self.state.switcher_people.clear();
        if self.state.switcher.take().is_some() || self.state.dialog_open() {
            return vec![];
        }
        self.state.switcher = Some(String::new());
        backcord_discord::devtools::event(
            backcord_discord::devtools::Kind::Impression,
            "quick_switcher_opened",
            "Quick switcher",
            &[],
        );
        // It ranks places by how much they're used, which Discord's
        // settings count, and lists those with a draft.
        if self.state.discord_linked {
            let mut effects = self.ask_places_used();
            effects.extend(self.ask_drafts());
            return effects;
        }
        vec![]
    }

    /// Opens the quick switcher, as Find or start a conversation does in
    /// Discord's DMs, unless it's open already.
    pub(super) fn find_conversation(&mut self) -> Vec<Effect> {
        if self.state.switcher.is_some() {
            return vec![];
        }
        self.toggle_switcher()
    }

    /// Goes where the quick switcher found: to a server's channel shown
    /// last, to a conversation, or where a Discord link pasted in it goes.
    pub(super) fn switch_to(&mut self, id: String) -> Vec<Effect> {
        // A Discord link pasted: where it goes.
        let link = (id == super::place_search::SWITCHER_LINK)
            .then(|| self.state.switcher_link())
            .flatten();
        self.state.switcher = None;
        self.state.switcher_people.clear();
        // Someone found on Discord: their DM, opened if it isn't. Found in
        // a server in common, they can be written to as from their profile
        // there.
        if let Some(link) = link {
            return self.follow_switcher_link(link);
        }
        if let Some(user) = id.strip_prefix(super::place_search::SWITCHER_PERSON) {
            if let Some(room) = self.state.dm_with(user) {
                let room = room.id.clone();
                return self.open(room, false);
            }
            if self.state.preview {
                return vec![];
            }
            self.starting_dm = true;
            return vec![Effect::Backend(Command::StartDm {
                id: user.to_owned(),
                discord: true,
            })];
        }
        if self.state.servers.iter().any(|server| server.id == id) {
            self.navigate(Navigation::Server(id))
        } else {
            self.open(id, false)
        }
    }

    /// Goes to the call this account is in, as the channel line of Discord's
    /// voice panel does, unless it's what shows already: a voice channel's
    /// chat counts, as it's beside the same call in Discord.
    pub(super) fn go_to_call(&mut self) -> Vec<Effect> {
        let state = &self.state;
        let Some(id) = state.voice.room.clone().filter(|_| state.voice.active()) else {
            return vec![];
        };
        if self.showing(&id) {
            return vec![];
        }
        self.open(id, false)
    }

    /// Switches the selected voice channel between its chat and its call.
    pub(super) fn show_voice_chat(&mut self, chat: bool) -> Vec<Effect> {
        match self.state.selected.clone() {
            Some(id) if self.state.voice_chat != chat => self.show_room(id, chat),
            _ => vec![],
        }
    }

    /// Opens a Discord thread that isn't listed, as a message's link to it
    /// or a notification from it does, in place of the open room or
    /// `beside` it: Discord tells a user account only of the threads it's
    /// in, so BACKCORD asks for it, and opens it once it lists.
    pub(super) fn open_thread(&mut self, id: String, beside: bool) -> Vec<Effect> {
        let in_server = discord::parse_room(&id).is_some_and(|(guild, _)| {
            guild != discord::DM_GUILD
                && self
                    .state
                    .servers
                    .iter()
                    .any(|server| server.id == discord::server_id(guild))
        });
        if !in_server || self.state.preview || !self.state.discord_online {
            return vec![];
        }
        if beside {
            self.pending_aside = Some(id.clone());
        } else {
            self.pending_open = Some(id.clone());
            self.pending_jump = None;
        }
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::OpenThread { room: id, beside },
        ))]
    }

    /// The thread [`Self::open_thread`] asked for couldn't be had.
    pub(super) fn thread_opened(&mut self, room: String, result: Result<(), String>) {
        if let Err(error) = result {
            let opening = self.pending_open.take_if(|pending| *pending == room);
            let beside = self.pending_aside.take_if(|pending| *pending == room);
            if opening.is_some() || beside.is_some() {
                self.state.notice = Some(error);
            }
        }
    }

    /// A click on a conversation in the list. Clicking a voice channel joins
    /// it, or asks before leaving another call, and leaves what's on screen
    /// as it is, as Discord's client does: the call shows in the voice dock
    /// until the channel is clicked again, or the dock's channel name. A
    /// voice channel whose chat mentions you opens on its chat as it joins,
    /// as Discord's does, a stage opens on its stage, and one that can't be
    /// joined shows. Restoring a selection, for example on navigation, never
    /// joins.
    pub(super) fn select_room(&mut self, id: String) -> Vec<Effect> {
        backcord_discord::devtools::event(
            backcord_discord::devtools::Kind::Event,
            "channel_opened",
            "Sidebar",
            &[("channel_id", id.clone())],
        );
        let voice = &self.state.voice;
        let in_call = voice.active() && voice.room.as_ref() == Some(&id);
        let joins = self
            .state
            .rooms
            .iter()
            .find(|room| room.id == id && room.voice && self.state.in_scope(room))
            .filter(|_| !in_call && self.state.can_join_voice(&id))
            .map(|room| room.mentions > 0 && room.voice_chat());
        let Some(chat) = joins else {
            return self.select(id);
        };
        let mut effects = if chat {
            self.select_showing(id.clone(), true)
        } else {
            vec![]
        };
        effects.extend(self.dispatch(Action::JoinAndShow(id)));
        effects
    }

    /// Shows the stage `id` as it's joined, as Discord's client does, unless
    /// it shows already: its chat stays open. Nothing for any other room, or
    /// one that can't be joined.
    pub(super) fn show_stage(&mut self, id: &str) -> Vec<Effect> {
        if !self.is_stage(id) || !self.state.can_join_voice(id) || self.showing(id) {
            return vec![];
        }
        self.open(id.to_owned(), false)
    }

    /// Whether the room `id` is what's on screen, its call or its chat.
    fn showing(&self, id: &str) -> bool {
        let state = &self.state;
        state
            .selected_room()
            .is_some_and(|room| room.id == id && state.in_scope(room))
            && state.dm_screen.is_none()
            && state.browse.is_none()
            && state.boosts_page.is_none()
    }

    pub(super) fn message_person(&mut self, user: String) -> Vec<Effect> {
        if let Some(room) = self.state.dm_with(&user) {
            let room = room.id.clone();
            let mut effects = self.uncover_chat();
            effects.extend(self.dispatch(Action::Open(room)));
            return effects;
        }
        if !self.state.can_message(&user) {
            return vec![];
        }
        let mut effects = self.uncover_chat();
        self.starting_dm = true;
        let discord = !user.starts_with('@');
        effects.push(Effect::Backend(Command::StartDm { id: user, discord }));
        effects
    }

    /// What covers the chat goes as a DM opens or starts from someone's menu,
    /// as in Discord's client: a profile card, who reacted, Mod View and a
    /// server's settings, which stay only while they hold unsaved changes.
    fn uncover_chat(&mut self) -> Vec<Effect> {
        self.state.profile = None;
        self.state.reactions = None;
        self.state.mod_view = None;
        self.close_server_settings()
    }

    /// DM by User ID: as [`Self::message_person`], for anyone on Discord.
    pub(super) fn message_by_id(&mut self, user: String) -> Vec<Effect> {
        if let Some(room) = self.state.dm_with(&user) {
            let room = room.id.clone();
            return self.dispatch(Action::Open(room));
        }
        if self.state.preview || self.state.discord_user.is_none() {
            return vec![];
        }
        self.starting_dm = true;
        vec![Effect::Backend(Command::StartDm {
            id: user,
            discord: true,
        })]
    }

    pub(super) fn message_from_profile(&mut self, user: String, text: String) -> Vec<Effect> {
        if text.trim().is_empty()
            || !self
                .state
                .person_choices(&user)
                .contains(&MenuChoice::Message)
        {
            return vec![];
        }
        self.state.profile = None;
        self.pending_message = Some(PendingMessage {
            user: user.clone(),
            text,
            shown: false,
        });
        self.message_person(user)
    }

    /// Sends what [`Action::MessageFromProfile`] holds once its DM is open
    /// and ready to send. Once something else shows after it, or it can't
    /// go, it waits in the DM's composer.
    pub(super) fn send_pending_message(&mut self) -> Vec<Effect> {
        let mut effects = self.keep_unsent_messages();
        let Some(pending) = &mut self.pending_message else {
            return effects;
        };
        let dm = self
            .state
            .dm_with(&pending.user)
            .map(|room| room.id.clone());
        let Some(room) = dm.filter(|dm| self.state.selected.as_ref() == Some(dm)) else {
            if pending.shown {
                self.drop_pending_message();
                effects.extend(self.keep_unsent_messages());
            }
            return effects;
        };
        pending.shown = true;
        if !self.state.room_ready || self.state.sending.is_some() {
            return effects;
        }
        let Some(pending) = self.pending_message.take() else {
            return effects;
        };
        let sent = self.send_text_in(room, pending.text.clone());
        // Too long, say: the notice tells why.
        if sent.is_empty() && self.state.sending.is_none() {
            self.unsent_messages.push((pending.user, pending.text));
            effects.extend(self.keep_unsent_messages());
        }
        effects.extend(sent);
        effects
    }

    /// The message a profile's card was to send won't go: it's kept for the
    /// composer of that person's DM.
    pub(super) fn drop_pending_message(&mut self) {
        if let Some(pending) = self.pending_message.take() {
            self.unsent_messages.push((pending.user, pending.text));
        }
    }

    /// Puts the messages that didn't go in their DMs' composers, after what
    /// is written there; one without a DM waits for it.
    fn keep_unsent_messages(&mut self) -> Vec<Effect> {
        let mut effects = vec![];
        for (user, text) in std::mem::take(&mut self.unsent_messages) {
            let Some(room) = self.state.dm_with(&user).map(|room| room.id.clone()) else {
                self.unsent_messages.push((user, text));
                continue;
            };
            let body = match self.state.drafts.get(&room) {
                Some(written) if !written.trim().is_empty() => format!("{written}\n{text}"),
                _ => text,
            };
            self.state.drafts.insert(room.clone(), body.clone());
            effects.push(Effect::Backend(Command::SaveDraft { room, body }));
        }
        effects
    }

    /// Marks a conversation read, or every conversation of a server, a
    /// folder of servers or a Discord category. The open conversation's
    /// unread banner goes with it, as Discord's does.
    pub(super) fn mark_read(&mut self, id: String) -> Vec<Effect> {
        if self.state.selected.as_deref() == Some(id.as_str()) {
            self.state.caught_up = true;
        }
        if !self.menu_choices(&id).contains(&MenuChoice::MarkRead) {
            return vec![];
        }
        let sync = self.state.sync_discord_reads;
        let rooms: Vec<String> = if self.state.servers.iter().any(|server| server.id == id) {
            self.state
                .unread_channels(&id)
                .map(|room| room.id.clone())
                .collect()
        } else if self.state.is_folder(&id) {
            self.state
                .unread_in_folder(&id)
                .map(|room| room.id.clone())
                .collect()
        } else if self.state.is_category(&id) {
            self.unread_in_category(&id)
        } else {
            vec![id]
        };
        // Read by hand, it's no longer held unread.
        self.held_unread.take_if(|held| rooms.contains(held));
        if rooms
            .iter()
            .any(|room| self.state.selected.as_deref() == Some(room.as_str()))
        {
            self.state.caught_up = true;
        }
        rooms
            .into_iter()
            .map(|room| Effect::Backend(Command::MarkRead { room, sync }))
            .collect()
    }

    /// Marks every unread conversation read: each server's channels and the
    /// DMs, as their own menus do one by one. A message request stays as it
    /// is: reading one is for whoever opens it.
    pub(super) fn mark_all_read(&mut self) -> Vec<Effect> {
        let sync = self.state.sync_discord_reads;
        let mut rooms: Vec<String> = self
            .state
            .servers
            .iter()
            .flat_map(|server| self.state.unread_channels(&server.id))
            .map(|room| room.id.clone())
            .collect();
        rooms.extend(
            self.state
                .rooms
                .iter()
                .filter(|room| room.direct && !room.request && unread(room))
                .map(|room| room.id.clone()),
        );
        rooms.sort();
        rooms.dedup();
        self.held_unread.take_if(|held| rooms.contains(held));
        if rooms
            .iter()
            .any(|room| self.state.selected.as_deref() == Some(room.as_str()))
        {
            self.state.caught_up = true;
        }
        rooms
            .into_iter()
            .map(|room| Effect::Backend(Command::MarkRead { room, sync }))
            .collect()
    }

    /// Pins a listed DM to the top of the DM list, or unpins it.
    pub(super) fn pin(&mut self, room: String, pinned: bool) -> Vec<Effect> {
        let choice = if pinned {
            MenuChoice::Pin
        } else {
            MenuChoice::Unpin
        };
        if self.state.menu_choices(&room).contains(&choice) {
            self.state.pinned.retain(|id| *id != room);
            if pinned {
                // Pinned, it leaves its folder.
                self.state.leave_dm_folders(std::slice::from_ref(&room));
                self.state.pinned.push(room);
            }
            self.state.people_changed();
        }
        vec![]
    }

    pub(super) fn close_dm(&self, room: String) -> Vec<Effect> {
        if !self
            .state
            .menu_choices(&room)
            .contains(&MenuChoice::CloseDm)
        {
            return vec![];
        }
        // Its pin and folder go once Discord closed it (`removed`).
        vec![Effect::Backend(Command::Discord(DiscordCommand::CloseDm {
            room,
        }))]
    }

    /// Asks before leaving a Discord group DM, from its menu, as Discord's
    /// client does.
    pub(super) fn ask_leave_group(&mut self, room: String) -> Vec<Effect> {
        if !self
            .state
            .menu_choices(&room)
            .contains(&MenuChoice::LeaveGroup)
        {
            return vec![];
        }
        let name = self
            .state
            .rooms
            .iter()
            .find(|known| known.id == room)
            .map(|known| known.name.clone())
            .unwrap_or_default();
        let blocked = self.blocked_in_group(&room);
        self.state.leave = Some(LeaveDialog {
            place: room,
            name,
            group: true,
            silent: false,
            blocked,
            leaving: false,
            error: None,
        });
        vec![]
    }

    pub(super) fn mute_dm(&self, room: String, muting: Muting) -> Vec<Effect> {
        let choice = if muting == Muting::Off {
            MenuChoice::Unmute
        } else {
            MenuChoice::Mute
        };
        if !self.state.menu_choices(&room).contains(&choice) {
            return vec![];
        }
        vec![Effect::Backend(Command::Discord(DiscordCommand::Mute {
            room,
            muting,
        }))]
    }

    pub(super) fn open_new_dm(&mut self) -> Vec<Effect> {
        if self.state.preview {
            return vec![];
        }
        self.state.new_dm = Some(NewDm::default());
        vec![Effect::Backend(Command::FindPeople {
            query: String::new(),
        })]
    }

    pub(super) fn start_dm(&mut self, contact: Contact) -> Vec<Effect> {
        let Some(new_dm) = self.state.new_dm.as_mut().filter(|new_dm| !new_dm.starting) else {
            return vec![];
        };
        new_dm.starting = true;
        new_dm.error = None;
        // A call whose DM never opened doesn't ring as this one opens.
        self.pending_call = None;
        vec![Effect::Backend(Command::StartDm {
            id: contact.id,
            discord: contact.discord,
        })]
    }

    /// Ticks a friend in New message, or unticks them, as far as a group DM
    /// has room: Discord makes groups of friends only.
    pub(super) fn tick_new_dm(&mut self, contact: Contact) -> Vec<Effect> {
        let friend = self
            .state
            .friends
            .iter()
            .any(|friend| friend.id == contact.id);
        let Some(new_dm) = self.state.new_dm.as_mut().filter(|new_dm| !new_dm.starting) else {
            return vec![];
        };
        if new_dm.has_chosen(&contact.id) {
            new_dm.chosen.retain(|person| person.id != contact.id);
        } else if friend && contact.discord && new_dm.room_left() > 0 {
            new_dm.chosen.push(contact);
        }
        new_dm.error = None;
        vec![]
    }

    /// Messages those ticked: one in their DM, more in a new group DM,
    /// which opens once it's listed.
    pub(super) fn start_ticked(&mut self) -> Vec<Effect> {
        let Some(new_dm) = self.state.new_dm.as_mut().filter(|new_dm| !new_dm.starting) else {
            return vec![];
        };
        match new_dm.chosen.as_slice() {
            [] => vec![],
            [one] => {
                let one = one.clone();
                self.start_dm(one)
            }
            several => {
                let users = several.iter().map(|person| person.id.clone()).collect();
                new_dm.starting = true;
                new_dm.error = None;
                vec![Effect::Backend(Command::Discord(
                    DiscordCommand::AddToGroup {
                        room: None,
                        users,
                        ring: false,
                    },
                ))]
            }
        }
    }

    pub(super) fn load_pictures(&mut self, urls: Vec<String>) -> Vec<Effect> {
        let wanted: Vec<String> = urls
            .into_iter()
            .filter(|url| {
                let pictures = &self.state.pictures;
                let lost = pictures.get(url).is_some_and(|picture| picture.take_lost());
                self.requested_pictures.insert(url.clone()) || lost
            })
            .collect();
        for url in &wanted {
            self.let_go_emoji.remove(url);
        }
        if wanted.is_empty() || self.state.preview {
            vec![]
        } else {
            vec![Effect::Backend(Command::Discord(DiscordCommand::Pictures(
                wanted,
            )))]
        }
    }

    /// Asks for `urls` that aren't in memory, those already asked for too, so
    /// the download of each moves ahead of what was asked for since.
    pub(super) fn load_pictures_first(&mut self, urls: Vec<String>) -> Vec<Effect> {
        let wanted: Vec<String> = urls
            .into_iter()
            .filter(|url| !url.is_empty() && !self.state.pictures.contains_key(url))
            .collect();
        if wanted.is_empty() || self.state.preview {
            return vec![];
        }
        for url in &wanted {
            self.let_go_emoji.remove(url);
        }
        self.requested_pictures.extend(wanted.iter().cloned());
        vec![Effect::Backend(Command::Discord(DiscordCommand::Pictures(
            wanted,
        )))]
    }

    /// Steps back or forward through the places visited, to the next one
    /// still there.
    pub(super) fn walk_history(&mut self, back: bool) -> Vec<Effect> {
        let state = &mut self.state;
        let current = state.place();
        let target = loop {
            let stack = if back {
                &mut state.nav_back
            } else {
                &mut state.nav_forward
            };
            let Some(place) = stack.pop() else {
                return vec![];
            };
            if Some(&place) != current.as_ref() && state.place_exists(&place) {
                break place;
            }
        };
        if let Some(current) = current {
            let other = if back {
                &mut state.nav_forward
            } else {
                &mut state.nav_back
            };
            other.push(current);
        }
        state.nav_walking = true;
        let effects = self.show_place(target);
        self.state.nav_walking = false;
        effects
    }

    /// Shows a place, going to the server or the direct messages it belongs to.
    fn show_place(&mut self, place: HistoryPlace) -> Vec<Effect> {
        match place {
            HistoryPlace::Room(id) => self.open(id, false),
            HistoryPlace::Dm(screen) => {
                let mut effects = self.navigate(Navigation::DirectMessages);
                effects.extend(self.open_dm_screen(screen));
                effects
            }
            HistoryPlace::Browse(server) => {
                let mut effects = self.navigate(Navigation::Server(server));
                effects.extend(self.open_browse());
                effects
            }
            HistoryPlace::Boosts(server) => {
                let mut effects = self.navigate(Navigation::Server(server));
                effects.extend(self.open_boosts());
                effects
            }
        }
    }

    pub(super) fn select(&mut self, id: String) -> Vec<Effect> {
        self.select_showing(id, false)
    }

    /// Selects a room; with `chat`, a voice channel shows its chat rather
    /// than its call.
    fn select_showing(&mut self, id: String, chat: bool) -> Vec<Effect> {
        // Recent DM Switcher's order.
        crate::tool_track::visited(&id);
        // A thread beside the channel goes when another room shows.
        let changes = self.state.selected.as_ref() != Some(&id)
            && self
                .state
                .rooms
                .iter()
                .any(|room| room.id == id && self.state.in_scope(room));
        // A conversation kept beside (Side by Side) stays, unless it's the
        // one that opens; `settle_split` hides it where it has no place.
        let stays = self.state.split_shown() && self.state.split.as_ref() != Some(&id);
        let mut effects = if changes && !stays {
            self.close_aside()
        } else {
            vec![]
        };
        if changes {
            if stays {
                self.pending_aside = None;
                self.first_message = None;
            }
            // As in Discord's client, a failed control's line goes with
            // the channel.
            self.state.interaction_failed = None;
            // Undo Send: what it holds goes before the room does.
            effects.extend(self.sendguard_flush());
        }
        effects.extend(self.show_room(id, chat));
        effects.extend(self.ask_activity());
        // The open server's emoji and stickers, which its messages and
        // pickers show.
        effects.extend(self.cache_emoji_pictures());
        effects.extend(self.prefetch_stickers());
        effects
    }

    fn show_room(&mut self, id: String, chat: bool) -> Vec<Effect> {
        let Some(room) = self
            .state
            .rooms
            .iter()
            .find(|room| room.id == id && self.state.in_scope(room))
        else {
            return vec![];
        };
        // A voice channel shows its call, or with `chat` its messages.
        let chat = chat && room.voice_chat();
        let voice_room = room.voice && !chat;
        let locked = room.locked;
        let forum = room.forum;
        // Where the "New" divider goes, from before showing the room reads it.
        let read_marker = (room.unread > 0 || room.mentions > 0)
            .then(|| room.last_read.clone())
            .flatten();
        // Messages after the last one read are new.
        let seen = room.last_read.clone();
        self.held_unread.take_if(|held| *held != id);
        // Where the history goes back to, before the room replaces a screen.
        if !self.state.nav_walking {
            let previous = self.state.place();
            self.state
                .record_visit(previous, &HistoryPlace::Room(id.clone()));
        }
        self.remember_view();
        self.last_selected
            .insert(self.state.navigation.clone(), id.clone());
        self.state.dm_screen = None;
        self.state.add_friend = None;
        self.state.browse = None;
        self.state.boosts_page = None;
        // Showing another room forgets a stream to watch in another call.
        self.state.pending_watch.take_if(|(room, _)| *room != id);
        // Discord's client counts each conversation opened.
        if self.state.selected.as_ref() != Some(&id) {
            self.state.places_used.visit(&id, crate::clock::now_ms());
        }
        self.state.selected = Some(id.clone());
        self.window_room_shown = true;
        self.state.voice_chat = chat;
        self.state.confirm_delete = None;
        self.state.confirm_end_poll = None;
        self.forget_asked();
        self.state.file_previews.clear();
        self.state.poll_draft = None;
        self.state.forwarding = None;
        self.state.viewer = None;
        self.state.video = None;
        self.state.voice_message = None;
        self.state.profile = None;
        self.state.room_ready = self.state.preview || voice_room;
        self.state.newest_loaded = false;
        self.state.loading_history = false;
        // The preview's samples are all there is.
        self.state.history_start = self.state.preview;
        self.state.history_failed = false;
        self.state.detached = false;
        self.state.loading_later = false;
        self.state.later_failed = false;
        self.state.jump = None;
        self.seeking = None;
        self.focusing = false;
        self.state.first_unread = None;
        self.state.caught_up = false;
        self.read_marker = read_marker.map(|marker| (marker, false));
        self.divider_waits = false;
        self.state.seen = seen;
        self.placing_seen = true;
        self.state.notice = None;
        self.state.messages = Arc::new(vec![]);
        self.visible_messages.clear();
        self.state.members = None;
        self.readers = None;
        // A voice channel's call leaves its chat's messages for later.
        if !self.state.preview
            && !voice_room
            && let Some(index) = self.shown.iter().position(|shown| shown.room == id)
        {
            let shown = self.shown.remove(index);
            self.state.messages = shown.messages;
            self.state.members = shown.members;
            self.readers = shown.readers;
            self.state.room_ready = true;
            tracing::debug!(room = %id, "a channel showed at once from memory");
            // Its commands' rows as they are now, not as they were.
            self.show_sent_commands();
        }
        self.state.selection_version = self.state.selection_version.wrapping_add(1);
        // Typing is kept for every conversation, for the channel list's
        // dots: each room's ends on its own as its typers' time runs out.
        self.state.mention_query = None;
        self.state.mention_groups.clear();
        self.state.found_members.clear();
        self.state.role = None;
        self.state.permissions = None;
        self.close_pins();
        self.state.reply_chain = None;
        // A server's search stays open in its channels.
        if self.state.search.is_some() && self.state.search_shown().is_none() {
            self.state.search = None;
        }
        self.state.add_people = None;
        self.state.topic = None;
        self.searched.clear();
        // The list of threads goes, as the popout does in Discord's client,
        // and so does a new thread's form, unless Discord is making its
        // thread: it stays, out of sight, for its first message, which had
        // left the channel's draft. Dropped, that message used to be lost.
        let mut effects = self.close_threads();
        effects.extend(self.close_forum());
        if !self
            .state
            .new_thread
            .as_ref()
            .is_some_and(|form| form.starting)
        {
            effects.extend(self.drop_new_thread());
        }
        if self.state.preview {
            if !voice_room {
                self.state.messages = Arc::new(self.samples.get(&id).cloned().unwrap_or_default());
                self.state.members = Some(Ok(Arc::new(preview_members(&id))));
            }
        } else if voice_room {
            effects.push(Effect::Backend(Command::CloseRoom));
            effects.extend(self.view_server(&id));
        } else if forum && !locked {
            // Its posts show in place of messages, which it has none of.
            self.state.room_ready = true;
            effects.push(Effect::Backend(Command::CloseRoom));
            effects.extend(self.show_forum(id));
            effects.extend(self.mark_discord_read());
        } else if locked {
            // Discord would refuse its messages, and refusals count against
            // the account, so BACKCORD doesn't ask.
            self.state.room_ready = true;
            self.state.notice =
                Some("Your roles on this Discord server don't let you read this channel.".into());
            effects.push(Effect::Backend(Command::CloseRoom));
            effects.extend(self.view_server(&id));
        } else {
            effects.push(Effect::Backend(Command::Open(id.clone())));
            if !self.state.room_ready {
                self.opening = Some(Opening {
                    room: id,
                    asked: std::time::Instant::now(),
                    came: 0,
                });
            }
            // An unread Discord channel that shows nothing yet opens at its
            // last read message: the messages around it load beside the
            // newest, rather than once those showed they don't reach it.
            // The backend answers from what it kept when that reaches it.
            if self.state.messages.is_empty()
                && let Some((marker, false)) = self.read_marker.clone()
                && discord::item_order(&marker).is_some()
            {
                self.read_marker = Some((marker.clone(), true));
                effects.extend(self.focus(marker));
            }
            if let Some(room) = self.state.selected.clone() {
                effects.extend(self.slash_again(&room));
            }
        }
        effects
    }

    /// The Discord server of `room`, one of its channels listed; none for a
    /// DM, another network's room or the preview.
    fn channel_server<'a>(&self, room: &'a str) -> Option<&'a str> {
        let listed = self
            .state
            .rooms
            .iter()
            .any(|listed| listed.id == room && !listed.direct);
        if !listed || self.state.preview || Network::of(room) != Network::Discord {
            return None;
        }
        discord::parse_room(room).map(|(guild, _)| guild)
    }

    /// Tells Discord the server of `room`, a channel that opens no messages,
    /// is on screen: without it, a server only ever shown with a voice
    /// channel's call heard of its calls now and then, summed up, so a
    /// voice channel a bot made or deleted showed late, empty or without
    /// its status.
    fn view_server(&self, room: &str) -> Option<Effect> {
        self.channel_server(room)?;
        Some(Effect::Backend(Command::Discord(
            DiscordCommand::ViewServer {
                room: room.to_owned(),
            },
        )))
    }

    /// Hears of the calls of `room`'s server live, as one pointed at on the
    /// rail does, for a call joined there: Discord's client subscribes to
    /// the server of a voice channel as it's selected, even when the call
    /// starts from elsewhere, and what's on screen stays.
    pub(super) fn peek_channel_server(&self, room: &str) -> Option<Effect> {
        let guild = self.channel_server(room)?;
        Some(Effect::Backend(Command::Discord(
            DiscordCommand::PeekServer {
                server: discord::server_id(guild),
            },
        )))
    }

    /// The member list on screen is scrolled to its row `first`: Discord
    /// sends a big server's rows only as they're asked for.
    pub(super) fn scroll_members(&self, first: usize) -> Vec<Effect> {
        let Some(room) = self
            .state
            .selected
            .as_deref()
            .filter(|room| self.state.discord_online && self.channel_server(room).is_some())
        else {
            return vec![];
        };
        vec![Effect::Backend(Command::Discord(
            DiscordCommand::ScrollMembers {
                room: room.to_owned(),
                first,
            },
        ))]
    }

    pub(super) fn restore_selection(&mut self) -> Vec<Effect> {
        if let Some(effects) = self.open_window_room() {
            return effects;
        }
        let remembered = self.last_selected.get(&self.state.navigation);
        let next = self
            .state
            .rooms
            .iter()
            .map(Arc::as_ref)
            .find(|room| Some(&room.id) == remembered && self.state.in_scope(room))
            // As Discord's client does, a server opens on its first text
            // channel, on a voice one only when it has no other. A message
            // request opens only when chosen, and so does a channel this
            // account can't read, which Show Hidden Channels lists, while
            // there's another.
            .or_else(|| {
                self.state
                    .scoped_rooms()
                    .find(|room| !room.request && !room.locked && !room.voice)
            })
            .or_else(|| {
                self.state
                    .scoped_rooms()
                    .find(|room| !room.request && !room.locked)
            })
            .or_else(|| self.state.scoped_rooms().find(|room| !room.request))
            .map(|room| room.id.clone());
        if let Some(id) = next {
            self.select(id)
        } else {
            self.deselect()
        }
    }

    /// Closes the conversation on screen, leaving none selected.
    pub(super) fn deselect(&mut self) -> Vec<Effect> {
        let mut effects = self.close_aside();
        effects.extend(self.close_room());
        effects
    }

    /// Leaving a channel or thread marked unread lets it be read again.
    pub(super) fn let_go_unread(&mut self) {
        let aside = self.state.aside.as_ref().map(|aside| &aside.room);
        let selected = self.state.selected.as_ref();
        self.held_unread
            .take_if(|held| Some(&*held) != selected && Some(&*held) != aside);
    }

    fn close_room(&mut self) -> Vec<Effect> {
        self.held_unread = None;
        let mut effects = self.close_threads();
        effects.extend(self.close_forum());
        self.remember_view();
        self.state.selected = None;
        self.state.confirm_delete = None;
        self.state.confirm_end_poll = None;
        self.forget_asked();
        self.state.file_previews.clear();
        self.state.poll_draft = None;
        self.state.forwarding = None;
        self.state.viewer = None;
        self.state.video = None;
        self.state.voice_message = None;
        self.state.room_ready = false;
        self.state.newest_loaded = false;
        self.state.loading_history = false;
        self.state.history_start = false;
        self.state.history_failed = false;
        self.state.detached = false;
        self.state.loading_later = false;
        self.state.later_failed = false;
        self.seeking = None;
        self.focusing = false;
        self.state.first_unread = None;
        self.read_marker = None;
        self.divider_waits = false;
        self.state.seen = None;
        self.placing_seen = false;
        self.state.notice = None;
        self.state.messages = Arc::new(vec![]);
        self.visible_messages.clear();
        self.state.members = None;
        self.readers = None;
        self.state.topic = None;
        // What was open over it goes too, as when another room is selected.
        self.state.jump = None;
        self.state.mention_query = None;
        self.state.mention_groups.clear();
        self.state.found_members.clear();
        self.state.role = None;
        self.state.permissions = None;
        self.close_pins();
        self.state.reply_chain = None;
        self.state.add_people = None;
        self.state.selection_version = self.state.selection_version.wrapping_add(1);
        if !self.state.preview {
            effects.push(Effect::Backend(Command::CloseRoom));
        }
        effects
    }

    /// Shows the Matrix and Discord lists together, leaving a server or
    /// conversation that disappeared.
    pub(super) fn show_lists(&mut self) -> Vec<Effect> {
        let open = self.open_about();
        let servers = self.state.servers.len();
        let mut effects = self.show_lists_only();
        effects.extend(self.close_gone(open));
        if self.state.servers.len() < servers {
            self.forget_left();
        }
        self.end_stage_asks();
        effects.extend(self.follow_into_voice());
        effects.extend(self.unmute_myself());
        effects.extend(self.keep_voice_status());
        effects.extend(self.leave_group_calls());
        effects.extend(self.watch_spot());
        effects.extend(self.voice_automations());
        effects
    }

    fn show_lists_only(&mut self) -> Vec<Effect> {
        #[cfg(feature = "discord")]
        let (discord_rooms, discord_servers) =
            (self.discord_index.rooms(), self.discord_index.servers());
        #[cfg(not(feature = "discord"))]
        let (discord_rooms, discord_servers) = (std::iter::empty(), std::iter::empty());
        let rooms = chat::sync_list(
            &mut self.state.rooms,
            self.matrix_rooms.iter().chain(discord_rooms),
        );
        let servers = chat::sync_list(
            &mut self.state.servers,
            self.matrix_servers.iter().chain(discord_servers),
        );
        if rooms || servers {
            self.state.list_changes = self.state.list_changes.wrapping_add(1);
        }
        if let Navigation::Server(id) = &self.state.navigation
            && !self.state.servers.iter().any(|server| &server.id == id)
        {
            self.state.navigation = Navigation::DirectMessages;
        }
        if let Some(effects) = self.open_window_room() {
            return effects;
        }
        // An account switched back to shows where it was left.
        if let Some(effects) = self.return_to_place() {
            return effects;
        }
        // A screen of the DM list stands in for a conversation, as Browse
        // Channels does for a server's.
        if self.state.dm_screen.is_some() && self.state.navigation == Navigation::DirectMessages {
            return vec![];
        }
        match &self.state.browse {
            Some(browse) if Navigation::Server(browse.server.clone()) == self.state.navigation => {
                return vec![];
            }
            Some(_) => self.state.browse = None,
            None => {}
        }
        match &self.state.boosts_page {
            Some(page) if Navigation::Server(page.server.clone()) == self.state.navigation => {
                return vec![];
            }
            Some(_) => self.state.boosts_page = None,
            None => {}
        }
        if !self
            .state
            .rooms
            .iter()
            .any(|room| Some(&room.id) == self.state.selected.as_ref() && self.state.in_scope(room))
        {
            return self.restore_selection();
        }
        vec![]
    }
}
