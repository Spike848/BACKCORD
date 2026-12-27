//! Rooms and servers as the lists show them, their roles, permissions and
//! notification settings.

use super::*;

#[derive(Clone, PartialEq, Eq, Hash)]
pub struct ChatRoom {
    pub id: String,
    /// The network it's on, which its id names too.
    pub network: Network,
    /// What its network lets BACKCORD do here.
    pub capabilities: Capabilities,
    pub name: String,
    pub direct: bool,
    pub voice: bool,
    pub encrypted: bool,
    pub members: u64,
    /// How many of its members are online, when its network counts them:
    /// a Discord channel whose member list is on screen.
    pub online: Option<u64>,
    pub unread: u64,
    pub mentions: u64,
    /// How many of a Discord channel's messages are unread, as Unread
    /// Count Badge counted them while it's on and the channel is unread,
    /// and whether there are more than that; none when not counted.
    pub unread_count: Option<(u32, bool)>,
    /// Muted in the network's notification settings: a Discord DM.
    pub muted: bool,
    /// Muted with something to read, which `unread` doesn't say: a muted
    /// Discord channel or DM shows no unread mark.
    pub behind: bool,
    /// The timeline item of the last message this account read here, which
    /// may not be loaded: a Discord `d:` item, ordered by its snowflake, or
    /// a Matrix `e:` event from its read receipt.
    pub last_read: Option<String>,
    /// Listed, but this account may not read it, such as a Discord channel
    /// its roles keep it out of.
    pub locked: bool,
    /// A voice channel this account may not join, which Discord lists with
    /// a lock; its chat may still be readable.
    pub join_locked: bool,
    /// Readable, but this account may not send here, such as a Discord
    /// announcement channel.
    pub read_only: bool,
    /// What reacting this account may do here, which a Discord channel
    /// decides apart from sending: a read-only channel may still take
    /// reactions.
    pub reacts: Reacts,
    /// A Discord channel or thread whose slowmode this account waits out
    /// between messages.
    pub slowed: bool,
    /// The seconds between this account's messages in a room it's `slowed`
    /// in, as the channel's `rate_limit_per_user` says; 0 elsewhere.
    pub slowmode: u32,
    /// When this account's timeout in the room's Discord server ends, in
    /// Unix milliseconds, while it lasts.
    pub timed_out_until: Option<u64>,
    /// The Discord category the channel is listed under, or for a message
    /// request "Message requests" or "Spam"; empty for none.
    pub category: String,
    /// The room id of that Discord category, which tells it from others of
    /// the same name; shared by its channels.
    pub category_id: Option<Arc<str>>,
    /// A Discord message request: readable, but answered by accepting or
    /// ignoring it before replying.
    pub request: bool,
    /// The other person in a one-to-one DM: their Discord user id or Matrix ID.
    pub person: Option<String>,
    /// Who is in a Discord voice channel or DM call, known without joining it.
    pub people: Vec<VoicePerson>,
    /// Whom a Discord DM call here is ringing, other than this account.
    pub ringing: Vec<VoicePerson>,
    /// A Discord DM call here is ringing this account.
    pub incoming: bool,
    /// The address of a Discord DM's picture: the other person's avatar or
    /// the group's icon. See [`DiscordCommand::Pictures`].
    pub avatar: Option<String>,
    /// The address of the decoration the other person in a one-to-one DM
    /// wears around their avatar, their nameplate, and how they draw their
    /// name.
    pub decoration: Option<Arc<str>>,
    pub nameplate: Option<Arc<Nameplate>>,
    pub style: Option<Arc<NameStyle>>,
    /// The largest file a message here may carry, in bytes.
    pub upload_limit: u64,
    /// This account may send voice messages here: a Discord DM, or a
    /// channel where it may attach files and send voice messages.
    pub voice_messages: bool,
    /// A one-to-one Discord DM's other person: whether they're around, when
    /// Discord says, and their custom status or what they're doing.
    pub presence: Option<Presence>,
    pub activity: Option<String>,
    /// What they're doing, in full, as their profile shows it.
    pub activities: Activities,
    /// A Discord thread's channel, by room id: the thread lists under it.
    pub parent: Option<String>,
    /// A Discord forum, whose posts show in place of messages.
    pub forum: bool,
    /// What a Discord channel's icon shows besides.
    pub mark: ChannelMark,
    /// A Discord server's text channel its channel list leaves out unless
    /// it's open or mentions this account, as Discord's client does with
    /// Show All Channels off for one this account doesn't follow; or a
    /// thread of one.
    pub unlisted: bool,
    /// The server tag the other person in a one-to-one DM wears by their
    /// name, as the DM list shows it.
    pub tag: Option<ServerTag>,
    /// The other person is Discord's official account, which the DM list marks.
    pub official: bool,
    /// A one-to-one DM with no messages yet, where the DM list offers to wave.
    pub empty: bool,
    /// A Discord message request's latest message, when it's known; who
    /// invites, by id, of a Matrix invitation.
    pub preview: Option<Box<RequestPreview>>,
    /// When the session of a Discord voice channel with people in it
    /// started, in Unix seconds, as Discord says; its row counts from it.
    pub voice_started: Option<u64>,
    /// How many people a Discord voice channel takes at most; 0 for no
    /// limit.
    pub voice_limit: u32,
    /// This account may join the voice channel when it's full, as one who
    /// may move members may in Discord.
    pub voice_moves: bool,
    /// A Discord voice channel's status, the line under its name while
    /// people are in it.
    pub voice_status: Option<Arc<str>>,
    /// The custom emoji in `voice_status`, which shows each as its `:name:`:
    /// that, the address of its picture and whether it moves.
    pub voice_status_emoji: Vec<(String, String, bool)>,
    /// The Activities going on in a Discord voice channel; see
    /// [`backcord_discord::activity::VoiceActivity`].
    pub voice_activities: Vec<backcord_discord::activity::VoiceActivity>,
}

impl ChatRoom {
    /// It has messages: every room but a Matrix voice room, as a Discord
    /// voice channel has a chat beside its call.
    pub fn has_text(&self) -> bool {
        !self.voice || self.network == Network::Discord
    }

    /// A voice channel with a chat beside its call that this account may
    /// read.
    pub fn voice_chat(&self) -> bool {
        self.voice && self.has_text() && !self.locked
    }

    /// A call here is end-to-end encrypted: Discord's always are, by DAVE,
    /// and a Matrix room's when the room is.
    pub fn call_encrypted(&self) -> bool {
        self.network == Network::Discord || self.encrypted
    }
}

/// What reacting an account may do in a room, as Discord's client works it
/// out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reacts {
    /// None, as while timed out, or in an archived thread it may not open
    /// again.
    None,
    /// Only add to a reaction someone added already, or take its own back,
    /// as a Discord channel allows without Add Reactions.
    Existing,
    /// Add any reaction too.
    Any,
}

/// What a Discord channel's icon shows besides its being text, voice, a
/// forum or a thread, as Discord's client draws it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ChannelMark {
    pub kind: MarkKind,
    /// @everyone may not see it, or may not connect to a voice channel,
    /// which a lock on the icon shows.
    pub private: bool,
    /// Age-restricted, which a warning sign on the icon shows.
    pub age_restricted: bool,
    /// Marked as a spoiler, which asks before it's shown.
    pub spoiler: bool,
}

/// The kinds of Discord channel with an icon of their own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MarkKind {
    #[default]
    Plain,
    Announcement,
    /// A media channel, a forum of pictures and videos.
    Media,
    Stage,
    /// The server's rules channel, whatever its kind.
    Rules,
}

/// A Discord message request's latest message, as the requests list shows
/// it; with Message Peek on, any DM's.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct RequestPreview {
    /// Plain text on one line, its custom emoji as text, and those emoji.
    pub text: String,
    pub emoji: Vec<CustomEmoji>,
    /// How many files it carries, said when it has no text.
    pub files: usize,
    /// When it came, in Unix milliseconds.
    pub at: u64,
    /// This account wrote it: Message Peek's "You: ".
    pub own: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct VoicePerson {
    pub id: String,
    pub name: String,
    /// The address of their avatar; see [`DiscordCommand::Pictures`].
    pub avatar: Option<String>,
    /// The address of the decoration they wear around it, on Discord.
    pub decoration: Option<Arc<str>>,
    /// Muted or deafened, by themselves or by a Discord server.
    pub muted: bool,
    pub deafened: bool,
    /// Muted or deafened by the Discord server, which shows in red.
    pub server_muted: bool,
    pub server_deafened: bool,
    /// Sharing their screen.
    pub streaming: bool,
    /// Their camera is on.
    pub video: bool,
    /// This account, in the call on another client, as Discord shows it:
    /// dimmed, without its icons.
    pub elsewhere: bool,
    /// The server tag they wear beside their name, on Discord.
    pub tag: Option<ServerTag>,
    /// The display name style they draw their name with, on Discord.
    pub style: Option<Arc<NameStyle>>,
    /// Their name's colour on the server, their highest coloured role's,
    /// which Role Colors Everywhere shows.
    pub color: Option<u32>,
}

#[derive(Clone, Default, PartialEq, Eq, Hash)]
pub struct ChatServer {
    pub id: String,
    pub name: String,
    pub channels: Vec<String>,
    /// A Discord server, reached through the linked Discord account.
    pub discord: bool,
    /// Its unread messages don't mark it in the rail; mentions still do.
    pub muted: bool,
    /// Out of reach in a Discord outage, shown as last known until it's back.
    pub unavailable: bool,
    /// The address of the server's icon; see [`DiscordCommand::Pictures`].
    pub icon: Option<String>,
    /// The tag its members can wear, if it offers one.
    pub tag: Option<ServerTag>,
    /// The folder it sits in on the rail. A folder's servers come one after
    /// another in [`RoomIndex::servers`].
    pub folder: Option<ServerFolder>,
    /// Its muted channels stay out of the channel list, as this account's
    /// Discord notification settings for it say.
    pub hide_muted: bool,
    /// A Discord Community server, whose channel list opens Browse
    /// Channels.
    pub community: bool,
    /// The room id of its inactive (AFK) voice channel, which the rail
    /// leaves out of who is in voice, as Discord's server list does.
    pub afk_channel: Option<String>,
    /// The room ids of the channels this account pinned to the top of its
    /// channel list, a Discord server's, in the order they show there.
    pub pinned: Vec<String>,
    /// The address of its banner, which tops its channel list.
    pub banner: Option<String>,
    /// Verified or partnered, which its name carries a tick for.
    pub verified: bool,
    /// Its scheduled events that haven't ended, soonest first, which its
    /// channel list counts in an "N Events" row.
    pub events: Vec<ServerEvent>,
    /// How many boosts it has, when its owner shows the boost progress bar
    /// above its channels.
    pub boosts: Option<u32>,
    /// Its boost level, 1 to 3, which its header shows as a badge; none
    /// below level 1.
    pub premium_tier: Option<u8>,
}

/// Where a Discord channel or category goes in its server's channel list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelPlacement {
    pub room: String,
    /// Its position among those it lists with.
    pub position: i64,
    /// For a channel moving to another category, that category's room id,
    /// none for none.
    pub parent: Option<Option<String>>,
}

/// A Discord server's role, as a roles menu lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerRole {
    pub id: String,
    pub name: String,
    /// Higher roles list first, and outrank lower ones.
    pub position: i64,
    /// Its RGB colour, if it has one.
    pub color: Option<u32>,
    /// An integration such as a bot or boosting gives it; nobody grants or
    /// takes it by hand.
    pub managed: bool,
    /// The address of its picture, or the emoji it shows instead, where
    /// the server may give roles icons.
    pub icon: Option<String>,
    pub emoji: Option<String>,
    /// A gradient role's second colour, and a holographic one's third.
    pub gradient: Option<(u32, Option<u32>)>,
}

/// What a Discord server's roles may let this account do, as Discord names
/// it: [`crate::application::Application::may`] asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    CreateInvite,
    Kick,
    Ban,
    /// Time members out.
    Moderate,
    ManageRoles,
    ManageChannels,
    ManageServer,
    /// Change its own nickname.
    ChangeNickname,
    ManageNicknames,
    ViewChannel,
    SendMessages,
    /// Read a channel's earlier messages, which its list of threads needs
    /// for the archived ones and its search, and starting a public thread.
    ReadHistory,
    CreatePublicThreads,
    CreatePrivateThreads,
    /// Remove others' reactions, among more.
    ManageMessages,
    /// Pin messages and unpin them.
    PinMessages,
    /// Post polls, besides sending messages.
    SendPolls,
    /// Manage threads and forum posts, and give posts a forum's moderated
    /// tags.
    ManageThreads,
    /// Join a voice channel.
    Connect,
    /// Start and join Activities: Discord's Use Activities.
    UseActivities,
    /// Set the status of a voice channel this account is connected to.
    SetVoiceStatus,
    /// Any permission that opens the server's settings: Manage Server,
    /// Manage Roles, Ban Members and more, as Discord's client has them.
    Settings,
    /// Mute, deafen, and move or disconnect members in voice channels.
    MuteMembers,
    DeafenMembers,
    MoveMembers,
    ViewAuditLog,
    /// Server Insights: Discord's View Server Insights.
    ViewInsights,
    /// Change and delete any of a server's emoji and stickers, and add
    /// them and change one's own.
    ManageExpressions,
    CreateExpressions,
    /// Using another server's emoji here, in a message or a reaction.
    UseExternalEmojis,
    /// Sending another server's stickers here.
    UseExternalStickers,
    /// Create scheduled events, as Discord's client asks before showing its
    /// Events row: managing them all isn't enough on its own.
    CreateEvents,
    /// Ask to speak on a stage.
    RequestToSpeak,
    /// Change, start, end, cancel and delete anyone's scheduled events.
    ManageEvents,
    /// Make, change and delete the server's webhooks.
    ManageWebhooks,
    /// Every permission; Enable Community takes it.
    Administrator,
}

/// Which messages notify, in a Discord server or channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotifyLevel {
    All,
    /// Discord's "@mentions + Unreads": only mentions notify, and every
    /// message marks it unread. A thread hasn't it.
    Hybrid,
    Mentions,
    Nothing,
}

/// How a Discord server, channel or category notifies this account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Notifications {
    /// Muted itself, at least till `muted_until`. A channel in a muted
    /// category shows muted too ([`ChatRoom::muted`]), but isn't itself.
    pub muted: bool,
    /// When the mute ends, in Unix milliseconds; none while it lasts until
    /// unmuted.
    pub muted_until: Option<u64>,
    /// Its own level; none to follow its category, or for a server, the
    /// server's default.
    pub level: Option<NotifyLevel>,
    /// The level that applies when `level` is none, as a menu's subtitle
    /// shows it.
    pub inherited: NotifyLevel,
}

/// How a Discord server notifies this account, and its switches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ServerNotifications {
    pub own: Notifications,
    /// @everyone and @here don't call on this account.
    pub suppress_everyone: bool,
    /// Role mentions don't call on this account.
    pub suppress_roles: bool,
    /// See [`ChatServer::hide_muted`].
    pub hide_muted: bool,
    /// Its channel list shows every channel, not only those this account
    /// follows; none where it can't choose, outside a Community server.
    pub show_all: Option<bool>,
    /// Discord's highlights from it are turned off.
    pub suppress_highlights: bool,
    /// Its new scheduled events don't notify.
    pub mute_events: bool,
    /// Its notifications reach this account's phone too.
    pub mobile_push: bool,
}

/// A change to a Discord server's, channel's or category's notification
/// settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationChange {
    Mute(Muting),
    /// Which messages notify; none to follow the category's or the server's.
    Level(Option<NotifyLevel>),
    /// A channel's or category's own level and mute taken off, as
    /// Notification Overrides' X does.
    Clear,
    /// The rest are a server's alone.
    HideMuted(bool),
    SuppressEveryone(bool),
    SuppressRoles(bool),
    SuppressHighlights(bool),
    MuteEvents(bool),
    MobilePush(bool),
}

/// What a Discord channel is: a text or voice channel, or a category. One
/// being made may be a forum, an announcement channel or a stage too;
/// once made, a forum and an announcement channel count as text and a
/// stage as voice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChannelKind {
    #[default]
    Text,
    Voice,
    Category,
    Forum,
    Announcement,
    Stage,
}

/// What a Discord channel's dialog sets: its name, and for a text channel
/// its topic, how many seconds its slowmode makes each person wait between
/// messages, whether it's age-restricted, and after how many minutes of
/// quiet its new threads hide (Discord's Hide After Inactivity), 0 while
/// it has none of its own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChannelSettings {
    pub name: String,
    pub topic: String,
    pub slowmode: u32,
    pub nsfw: bool,
    /// Whether a text channel is an announcement channel; none for a
    /// channel of another kind, such as a forum or a voice channel.
    pub announcement: Option<bool>,
    /// A voice channel's: how many people it takes, 0 for no limit; its
    /// bitrate in bits per second; the voice region it's set to, none for
    /// Automatic; and its camera quality, 1 for Auto or 2 for 720p.
    pub user_limit: u32,
    pub bitrate: u32,
    pub region: Option<String>,
    pub video_quality: u8,
    pub archive_after: u32,
    /// Discord's channel flags, all of them, one marking it a spoiler, one
    /// asking a forum's posts for a tag.
    pub flags: u64,
    /// What a forum chooses for its posts; none for another channel.
    pub forum: Option<ForumDefaults>,
}

/// What a forum's settings choose for its posts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ForumDefaults {
    /// A media channel, always a gallery.
    pub media: bool,
    /// The emoji a post without reactions offers to react with.
    pub reaction: Option<PickedEmoji>,
    /// Its posts sort by when they were made, rather than by their latest
    /// message, and show as a gallery, until the person looking chooses.
    pub by_creation: bool,
    pub gallery: bool,
    /// How many seconds each member waits between messages in a new post;
    /// the channel's own slowmode is between posts.
    pub post_slowmode: u32,
}

/// An emoji picked for a forum: a custom one's id and its name, or a
/// Unicode one as its name; and as it shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PickedEmoji {
    pub id: Option<String>,
    pub name: String,
    pub shown: ShownEmoji,
}

/// A voice region a Discord voice channel may be set to: its id and name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VoiceRegion {
    pub id: String,
    pub name: String,
}

/// A folder of servers on the rail, as Discord's server list keeps them.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ServerFolder {
    /// Unique across networks, such as `discord-folder:7`.
    pub id: String,
    /// Its name; none when it has none, and the rail names it by its servers.
    pub name: Option<String>,
    /// Its colour as RGB; none for the default.
    pub color: Option<u32>,
}

/// A channel, DM or thread among the Discord account's Favorites, or a
/// category of them, as Discord's settings keep them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Favorite {
    /// Discord's id: the channel's, or the category's own.
    pub id: String,
    pub category: bool,
    /// A category's name; a channel's nickname, empty for none.
    pub name: String,
    /// The category it's in, by Discord's id.
    pub parent: Option<String>,
    /// A category folded.
    pub collapsed: bool,
    /// Discord's type of the channel, kept as its client wrote it.
    pub channel_type: Option<u32>,
}

pub struct RoomIndex {
    pub rooms: Vec<ChatRoom>,
    pub servers: Vec<ChatServer>,
}
