//! BACKCORD's Discord connection: one gateway session kept open while BACKCORD runs.
//! It tracks the account's servers, their channels and who is in voice,
//! passes on live message events, and hands the voice server details for a
//! join to the voice worker.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, RwLock},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc, oneshot, watch};

use crate::{
    activity, activity_feed,
    api::{self, Api, Span},
    auto_bump, cache, commands, forum, gift, guild, interactions, invite, limits,
    marked::MarkedServer,
    member_list::{ListedMember, Presence},
    message::{self, Message, Names, Page, Reply},
    mfa,
    notifications::Change,
    oauth,
    profile::{self, Badge, Profile},
    profile_effect,
    ready::{self, PRIVATE, Server},
    scheduled_event, search, server_settings,
    settings::{self, CustomStatus},
    soundboard,
    stream::StreamServer,
};

mod app_commands;
mod auto_delete;
pub mod automate;
pub mod automations;
mod badge_farm;
#[cfg(test)]
mod bench;
mod billing;
mod botlogin_members;
#[cfg(test)]
mod broken_events;
mod calls;
mod channels;
mod client_state;
mod community;
mod downloads;
mod invites;
mod keep_nick;
mod kept_settings;
mod live;
mod marks;
mod member_harvest;
mod member_lists;
mod member_search;
mod messages;
mod new_servers;
mod own_account;
mod own_in_servers;
pub mod own_people;
mod people;
mod pickers;
mod profiles;
mod publisher;
mod purging;
mod quests;
mod read_acks;
mod searching;
mod servers;
mod session;
mod shopping;
mod stream_openings;
mod tracker;
mod unnamed;
mod voice_join;

#[cfg(test)]
pub(crate) use auto_delete::AS_CHAT_WINDOW;
pub(crate) use auto_delete::{
    Waiting as AutoDeleteWaiting, chat_window, key_came as auto_delete_key_came,
};
pub use auto_delete::{
    arm_timed, arm_timed_for, disarm_timed, disarm_timed_for, set_auto_delete,
    set_edit_before_delete,
};
pub use channels::{ChannelSettings, Starters, ThreadPage, VoiceRegion};
pub use client_state::ClientState;
pub use keep_nick::set_keep_nickname;
pub use messages::Reactor;
pub use new_servers::{NewServerSettings, set_new_server_settings};
pub use own_in_servers::{AnotherAccount, OwnCount, OwnDone, StillIndexing};
pub use people::FoundPerson;
pub use pickers::keep_favorite_gifs;
pub use publisher::set_window_hidden;
pub use purging::{KindPurged, Purged, Setback, setback};
pub use searching::{Found, Searched};
pub use servers::{GuildSound, JoinRequest, Webhook};
pub use session::stale_after;

use calls::EFFECTS;
use channels::{DEFAULT_ARCHIVE, FeedPlace};
use downloads::SOUND_FILE_LIMIT;
use member_lists::MemberLists;
use own_account::StatusWrites;
use people::{NEW_DM_SPAN, NEW_DMS};
use profiles::{Frames, Kept, KeptServer, Notes, keep_note};
use purging::{
    PURGE_GAP, PURGE_PATIENCE, Purge, indexing_wait, purge_pause, purge_wait, refused_here, slowed,
    wipe_turn,
};
use searching::{SEARCH_RETRY, index_wait};
use servers::overwrite_body;
use session::Shared;

/// Why the session stopped when Discord refused the saved login (4004):
/// it was signed out, so only signing in again brings it back, which the
/// window takes the person to at once.
pub const REFUSED_LOGIN: &str = "Discord ended this device's login (signed out from Devices, a new password, or a security check). Sign in again.";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Connecting,
    Online,
    /// Disconnected, with a reason a person can act on.
    Offline(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoiceMember {
    pub user_id: String,
    pub name: String,
    /// The address of the avatar Discord shows for them on this server.
    pub avatar: String,
    /// The address of the decoration they wear around it: the one they set
    /// for this server, else their own.
    pub decoration: Option<Arc<str>>,
    /// Muted or deafened, by themselves or by the server.
    pub muted: bool,
    pub deafened: bool,
    /// Muted or deafened by the server, which a moderator chose, and
    /// Discord's client shows in red.
    pub server_muted: bool,
    pub server_deafened: bool,
    /// Sharing their screen with Go Live.
    pub streaming: bool,
    /// Their camera is on.
    pub video: bool,
    /// On a stage, in its audience: not allowed to speak. One not
    /// suppressed who asked to speak, [`Self::requested_to_speak`], was
    /// invited to and hasn't said yes yet.
    pub suppressed: bool,
    /// When they asked to speak on a stage, or were invited to, in Unix
    /// milliseconds.
    pub requested_to_speak: Option<u64>,
    /// This account, in the call on another client, such as Discord's app
    /// on a phone, rather than on this gateway session.
    pub elsewhere: bool,
    /// This account's voice session there, which tells another client's from
    /// the one this client had before; none for anyone else.
    pub session: Option<String>,
    /// The server tag they wear beside their name, if they do.
    pub tag: Option<crate::message::Tag>,
    /// The display name style they draw their name with, if they have one.
    pub style: Option<crate::collectibles::Style>,
    /// Their name's colour on the server, their highest coloured role's,
    /// once their roles are known.
    pub color: Option<u32>,
}

/// Who is in each voice channel, by channel id and then by name, as
/// [`Snapshot::voice`]. The tracker shares one between snapshots while
/// nobody in voice changes, so a snapshot copies none of it and the core
/// can tell an unchanged one by its address ([`Self::same`]). It reads as
/// the map it holds; changing it copies the map first while a snapshot
/// still shares it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VoiceMap(Arc<HashMap<String, Vec<VoiceMember>>>);

impl VoiceMap {
    /// Whether `other` is this very map, shared rather than only equal.
    pub fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl std::ops::Deref for VoiceMap {
    type Target = HashMap<String, Vec<VoiceMember>>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for VoiceMap {
    fn deref_mut(&mut self) -> &mut Self::Target {
        Arc::make_mut(&mut self.0)
    }
}

impl From<HashMap<String, Vec<VoiceMember>>> for VoiceMap {
    fn from(map: HashMap<String, Vec<VoiceMember>>) -> Self {
        Self(Arc::new(map))
    }
}

impl<const N: usize> From<[(String, Vec<VoiceMember>); N]> for VoiceMap {
    fn from(channels: [(String, Vec<VoiceMember>); N]) -> Self {
        Self(Arc::new(HashMap::from(channels)))
    }
}

impl FromIterator<(String, Vec<VoiceMember>)> for VoiceMap {
    fn from_iter<I: IntoIterator<Item = (String, Vec<VoiceMember>)>>(channels: I) -> Self {
        Self(Arc::new(channels.into_iter().collect()))
    }
}

impl<'a> IntoIterator for &'a VoiceMap {
    type Item = (&'a String, &'a Vec<VoiceMember>);
    type IntoIter = std::collections::hash_map::Iter<'a, String, Vec<VoiceMember>>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

/// [`Account::premium_group`] of the account that pays for its Nitro
/// Squad, and of one its plan gives Nitro to: Discord's premium
/// subscription group roles.
pub const SQUAD_OWNER: u8 = 1;
pub const SQUAD_MEMBER: u8 = 2;

/// The linked account, as Discord shows it outside any server.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Account {
    pub name: String,
    /// Its username, such as `derfayberr`, which the account card shows
    /// under the pointer; empty while unknown.
    #[serde(default)]
    pub username: String,
    /// The address of its avatar.
    pub avatar: String,
    /// The decoration it wears around its avatar, and its nameplate.
    #[serde(default)]
    pub decoration: Option<Arc<str>>,
    #[serde(default)]
    pub nameplate: Option<crate::collectibles::Nameplate>,
    /// Its Nitro: 0 none, 1 Nitro Classic, 2 Nitro, 3 Nitro Basic; see
    /// [`crate::api::upload_limit`].
    pub premium_type: u8,
    /// Its place in a Nitro Squad, Discord's group plan, as READY's
    /// `premium_state` gives it when its Nitro comes from one
    /// (`premium_source` 4): [`SQUAD_OWNER`], who pays for it, or
    /// [`SQUAD_MEMBER`]; 0 when it isn't in one.
    #[serde(default)]
    pub premium_group: u8,
    /// It has two-factor authentication on, which a server owner needs to
    /// change whether moderators do.
    #[serde(default)]
    pub mfa_enabled: bool,
    /// It has an email address, to which Discord sends the code that gives
    /// a server away when two-factor authentication is off; only whether,
    /// not the address.
    #[serde(default)]
    pub has_email: bool,
    /// Its email address is verified, so changing it takes a code Discord
    /// emails there first.
    #[serde(default)]
    pub email_verified: bool,
    /// What Discord asks of the account before it may go on using Discord,
    /// as READY's `required_action` names it, such as
    /// `REQUIRE_VERIFIED_PHONE` or `AGREEMENTS`; USER_REQUIRED_ACTION_UPDATE
    /// changes it, null once done.
    #[serde(default)]
    pub required_action: Option<String>,
    /// Its custom typing indicator (Nitro), as READY's and USER_UPDATE's
    /// `typing_indicator_style` say; none for Discord's own line.
    #[serde(default)]
    pub typing_style: Option<crate::typing_style::TypingStyle>,
    /// The hash of this login's session, as READY gives it, which marks
    /// this device among [`Discord::devices`].
    #[serde(default)]
    pub auth_session: Option<String>,
    /// Discord lets it see age-restricted content, as its `nsfw_allowed`
    /// says: an adult's, by the birthday it gave. Apps' age-restricted
    /// commands are offered to no other.
    #[serde(default)]
    pub nsfw_allowed: bool,
    /// Its settings offer apps' age-restricted commands in DMs.
    #[serde(default)]
    pub nsfw_commands_in_dms: bool,
    /// Which reactions to its messages notify it, as its settings say:
    /// `settings::REACTIONS_ALL`, `REACTIONS_ONLY_DMS` or `REACTIONS_NEVER`.
    #[serde(default)]
    pub reaction_notifications: u8,
    /// Its settings convert emoticons in its messages to emoji, as
    /// Discord's client does unless turned off.
    #[serde(default = "converts_emoticons")]
    pub convert_emoticons: bool,
}

/// Discord's default for [`Account::convert_emoticons`].
fn converts_emoticons() -> bool {
    true
}

/// A DM or group DM, as the DM list shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Conversation {
    pub id: String,
    pub name: String,
    /// The other person's avatar in a DM, or a group DM's icon.
    pub avatar: Option<String>,
    /// The decoration the other person in a DM wears around their avatar.
    #[serde(default)]
    pub decoration: Option<Arc<str>>,
    /// The nameplate the other person in a DM equips.
    #[serde(default)]
    pub nameplate: Option<crate::collectibles::Nameplate>,
    /// The display name style of the other person in a DM.
    #[serde(default)]
    pub style: Option<crate::collectibles::Style>,
    pub group: bool,
    /// The server tag the other person in a DM wears by their name.
    #[serde(default)]
    pub tag: Option<crate::message::Tag>,
    /// The other person is Discord's own account, which is marked as official.
    #[serde(default)]
    pub official: bool,
    /// A one-to-one DM nobody has written in yet, where the DM list offers to
    /// wave.
    #[serde(default)]
    pub empty: bool,
    /// Everyone in it, this account included.
    pub people: usize,
    /// A group DM's people besides this account, by user id; none in a DM.
    #[serde(default)]
    pub recipients: Vec<String>,
    /// Who made a group DM; its member list crowns them.
    #[serde(default)]
    pub owner: Option<String>,
    /// A message request, waiting to be accepted or ignored. Requests count
    /// no mentions, and spam isn't unread either.
    pub request: bool,
    /// A request Discord thinks is spam.
    pub spam: bool,
    /// The other person in a DM; none in a group.
    pub person: Option<String>,
    pub unread: bool,
    /// Unread messages, as every message in a DM counts as a mention.
    pub mentions: u64,
    /// The snowflake of the last message this account read here, or 0.
    #[serde(default)]
    pub last_read: u64,
    /// The snowflake of the last message here, or 0 when none was ever
    /// sent: Clean Up Inactive Group DMs reads how long it has been quiet.
    #[serde(default)]
    pub last_message: u64,
    /// Muted in this account's notification settings, for now or for good.
    #[serde(default)]
    pub muted: bool,
    /// Muted with something to read, which `unread` doesn't say.
    #[serde(default)]
    pub behind: bool,
    /// A call is going on here. Who is in it is in [`Snapshot::voice`].
    pub call: bool,
    /// Whom Discord is ringing for the call, this account perhaps among them.
    #[serde(skip)]
    pub ringing: Vec<VoiceMember>,
    /// A one-to-one DM's other person: whether they're around, when Discord
    /// says so of a friend, and their custom status or what they're doing.
    /// Not saved, since it's stale by the next start.
    #[serde(skip)]
    pub presence: Option<Presence>,
    #[serde(skip)]
    pub activity: Option<String>,
    #[serde(skip)]
    pub activities: crate::activity::Activities,
    /// A message request's latest message, as the requests list shows it;
    /// with Message Peek on, any DM's, when it's known.
    #[serde(default)]
    pub preview: Option<Preview>,
}

/// A message request's latest message, in short.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Preview {
    /// Its snowflake, which says when it came.
    pub id: String,
    /// Discord Markdown, its mentions as names.
    pub text: String,
    /// The custom emoji its text names as `:name:`: name, id and whether it
    /// moves.
    #[serde(default)]
    pub emoji: Vec<(String, String, bool)>,
    /// How many files it carries, said when it has no text.
    pub files: usize,
    /// This account wrote it, which Message Peek says.
    #[serde(default)]
    pub own: bool,
}

/// A friend request, sent to this account or by it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FriendRequest {
    pub user_id: String,
    pub name: String,
    /// Their username, such as `ann`, when their name is a display name.
    #[serde(default)]
    pub username: Option<String>,
    pub avatar: String,
    /// Sent to this account, rather than by it.
    pub incoming: bool,
    /// Discord took it for spam.
    pub spam: bool,
    /// When it was sent, in Unix milliseconds, when Discord says.
    #[serde(default)]
    pub since: Option<u64>,
}

/// Someone this account blocked, as the blocked list shows them.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct BlockedUser {
    pub user_id: String,
    pub name: String,
    /// Their username, such as `ann`, when their name is a display name.
    pub username: Option<String>,
    pub avatar: String,
}

/// A friend as the friends list shows them.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Friend {
    pub user_id: String,
    /// The nickname this account gave them, else their name.
    pub name: String,
    pub avatar: String,
    /// The address of the decoration they wear around their avatar.
    #[serde(default)]
    pub decoration: Option<Arc<str>>,
    /// The nickname this account gave them.
    #[serde(default)]
    pub nickname: Option<String>,
    /// When they became friends, in Unix milliseconds, from the
    /// relationship's `since`.
    #[serde(default)]
    pub since: Option<u64>,
    /// Whether they're around and their custom status or what they're doing,
    /// when Discord says. Not saved, since it's stale by the next start.
    #[serde(skip)]
    pub presence: Option<Presence>,
    #[serde(skip)]
    pub activity: Option<String>,
    #[serde(skip)]
    pub activities: crate::activity::Activities,
}

/// Someone this account can start a DM with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub avatar: String,
    /// A Discord friend, rather than someone known from a server or a message.
    pub friend: bool,
}

/// What the account looks like now. [`crate::cache`] keeps all but the live
/// parts, the connection and voice, to show on the next start.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Snapshot {
    #[serde(skip)]
    pub status: Status,
    /// The gateway session's id, new with each READY: a resume keeps it,
    /// with what came meanwhile sent again, while a new one says nothing of
    /// what READY leaves out.
    #[serde(skip)]
    pub session: Option<String>,
    pub user_id: Option<String>,
    pub account: Option<Account>,
    /// Each server and this account's marks in it, each shared between
    /// snapshots while unchanged, so a change of the marks alone copies
    /// none of the server.
    pub servers: Vec<MarkedServer>,
    /// The folders in the account's server list. Their servers sit together
    /// in [`Self::servers`], in the folder's order. Shared between
    /// snapshots while they stay the same.
    #[serde(default)]
    pub folders: Arc<[settings::Folder]>,
    /// The account's Favorites: channels and DMs from any server, and its
    /// categories of them.
    #[serde(default)]
    pub favorites: Arc<crate::favorites::Favorites>,
    /// DMs and group DMs, the latest conversation first. Each DM, and each
    /// list of people below, is shared between snapshots while it stays the
    /// same.
    pub conversations: Vec<Arc<Conversation>>,
    /// The account's friends, by user id.
    pub friends: Arc<[String]>,
    /// The same friends by name, as the friends list shows them.
    #[serde(default)]
    pub friend_list: Arc<[Friend]>,
    /// Those this account blocked, by user id. Their messages show collapsed,
    /// and they don't notify.
    pub blocked: Arc<[String]>,
    /// The same people by name, as the blocked list shows them.
    #[serde(default)]
    pub blocked_list: Arc<[BlockedUser]>,
    /// Those this account ignores, by user id.
    #[serde(default)]
    pub ignored: Arc<[String]>,
    /// This account's status: `online`, `idle`, `dnd` or `invisible`.
    pub presence: String,
    /// This account's custom status, until it ends.
    pub custom_status: Option<CustomStatus>,
    /// Whether this account shares the game it plays, as its settings say:
    /// not before Discord has said.
    #[serde(default)]
    pub show_game: bool,
    /// The settings' `status` as Discord last sent it, its protobuf bytes:
    /// what this account's next change to it starts from. Not kept, as
    /// READY sends it again.
    #[serde(skip)]
    pub status_settings: Option<Arc<[u8]>>,
    /// When the status ends by itself and goes back to online, in Unix
    /// milliseconds: none when it stays until changed.
    #[serde(skip)]
    pub status_until: Option<u64>,
    /// The privacy and safety settings, as Discord last sent them.
    #[serde(skip)]
    pub privacy: Arc<crate::privacy::Privacy>,
    /// The game this account shows it plays now.
    #[serde(skip)]
    pub playing: Option<Arc<crate::own_activity::Playing>>,
    /// Whether a game plays, as far as sharing shows it, even under the
    /// Custom Activity; see `own_activity::start`.
    #[serde(skip)]
    pub game_running: bool,
    /// What the linked Spotify plays, paused or not, and whether a Spotify
    /// that shares what it plays is linked at all.
    #[serde(skip)]
    pub now_playing: Option<Arc<crate::NowPlaying>>,
    #[serde(skip)]
    pub spotify_linked: bool,
    /// What this account shows it's doing, here and on its other devices, as
    /// its own profile shows it.
    #[serde(skip)]
    pub own_activities: crate::activity::Activities,
    /// The soundboard's volume, from 0 to 100 on the power curve of the
    /// other volumes, and the sounds that play as this account joins
    /// voice, as its settings keep them; the volume is none until they say,
    /// which is [`soundboard::DEFAULT_VOLUME`].
    #[serde(skip)]
    pub soundboard_volume: Option<f32>,
    /// This account's streams send no preview, as its settings'
    /// `disable_stream_previews` says (Show Stream Previews off).
    #[serde(skip)]
    pub stream_previews_hidden: bool,
    /// This account's voice may be in Clips, as its settings'
    /// `clips.allow_voice_recording` says (Allow my voice to be recorded in
    /// Clips): on unless they say otherwise.
    #[serde(skip)]
    pub clips_voice_allowed: bool,
    #[serde(skip)]
    pub join_sounds: Arc<[soundboard::JoinSound]>,
    /// Friend requests waiting for an answer: those sent to this account
    /// first, then those it sent, the newest first in each.
    pub friend_requests: Arc<[FriendRequest]>,
    /// Who is in each voice channel, by channel id and then by name; shared
    /// between snapshots while nobody in voice changes.
    #[serde(skip)]
    pub voice: VoiceMap,
    /// Discord hasn't said who is in voice since the last session ended:
    /// [`Self::voice`] is empty, or short, without anyone having left.
    #[serde(skip)]
    pub voice_unknown: bool,
    /// When each busy server voice channel's session started, in Unix
    /// seconds, by channel id, as Discord says: the time its first person
    /// joined, which a channel's row counts from.
    #[serde(skip)]
    pub voice_started: Arc<HashMap<String, u64>>,
    /// The status of each server voice channel that has one, by channel id:
    /// the line Discord shows under its name, emoji written in it.
    #[serde(skip)]
    pub voice_status: Arc<HashMap<String, Arc<str>>>,
    /// The Activities going on in voice channels, by channel id, as their
    /// embedded activity instances say; see [`crate::activity::VoiceActivity`].
    #[serde(skip)]
    pub voice_activities: Arc<HashMap<String, Vec<crate::activity::VoiceActivity>>>,
    /// The channel whose member list is on screen, and how many people can
    /// read it and are online.
    #[serde(skip)]
    pub listed: Option<Listed>,
    /// The server channel or thread on screen, and a thread beside it, by
    /// id: a thread this account isn't in lists while it shows.
    #[serde(skip)]
    pub viewing: Vec<String>,
    /// Who is who, as the service knows them; see [`SharedNames`].
    #[serde(skip)]
    pub names: SharedNames,
}

/// The channel whose member list is on screen, with its counts, as
/// [`Snapshot::listed`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listed {
    pub channel: String,
    /// How many people can read it.
    pub count: u64,
    /// How many of them are online, once Discord has said; see
    /// [`MemberList::online`](crate::member_list::MemberList::online).
    pub online: Option<u64>,
}

/// The service's [`Names`], shared with each snapshot rather than copied
/// into it, so a menu can read a member's roles and timeout when it opens.
#[derive(Clone, Default)]
pub struct SharedNames(Arc<RwLock<Names>>);

impl SharedNames {
    pub fn new(names: Arc<RwLock<Names>>) -> Self {
        Self(names)
    }

    pub fn read(&self) -> std::sync::RwLockReadGuard<'_, Names> {
        self.0
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl std::fmt::Debug for SharedNames {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("SharedNames")
    }
}

/// What a program on this computer asks of the window through the local
/// RPC server (`rpc.rs`), which [`Live::Rpc`] carries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RpcAsk {
    /// "Open in app" on discord.com: open this Discord link, the window
    /// coming forward.
    OpenLink(String),
    /// Show the authorization of the application this query names, in the
    /// dialog of an authorization link, and answer with
    /// [`Discord::rpc_answer`] and `id`: the code Discord gives, or why not.
    Authorize {
        id: u64,
        query: String,
    },
    /// Ask whether this application, by its id and name, may send game
    /// invites from the account, and answer with [`Discord::rpc_answer`]
    /// and `id`: any answer but an error lets it.
    Invites {
        id: u64,
        application: String,
        name: String,
    },
    /// Join this voice channel, in this server or none for a DM's call;
    /// with no channel, leave the call.
    SelectVoice {
        guild: Option<String>,
        channel: Option<String>,
    },
    Mute(bool),
    Deafen(bool),
}

/// The call as the window has it, for RPC programs: what the gateway
/// doesn't say.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RpcVoice {
    pub mute: bool,
    pub deaf: bool,
    /// Who speaks in this account's call now, by Discord user id.
    pub speaking: Vec<String>,
}

/// How joining a game from a Rich Presence invite went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameJoin {
    /// The game has its join secret.
    Joined,
    /// Its sender no longer plays it.
    Ended,
    /// No game of its application runs here, subscribed to ACTIVITY_JOIN.
    NotRunning,
}

/// The snapshot a READY gives, for tests outside this module.
#[cfg(test)]
pub(crate) fn snapshot_of_ready(ready: &Value) -> Snapshot {
    let me = ready["user"]["id"].as_str().unwrap_or_default().to_owned();
    tracker::Tracker::from_ready(me, ready, Default::default()).snapshot()
}

/// Between the local RPC server and the window: its asks, their answers,
/// and the call's state.
pub(crate) struct RpcBridge {
    live: broadcast::Sender<Live>,
    /// Weak, so the session ends once its `Discord`s are gone: the RPC
    /// tasks keep the bridge until the session does.
    requests: mpsc::WeakUnboundedSender<Request>,
    answers: Mutex<HashMap<u64, oneshot::Sender<Result<String, String>>>>,
    next: std::sync::atomic::AtomicU64,
    pub(crate) voice: watch::Sender<RpcVoice>,
    /// The games subscribed to ACTIVITY_JOIN, by application, latest last:
    /// where a Rich Presence invite's join secret goes.
    joiners: Mutex<Vec<(String, mpsc::UnboundedSender<String>)>>,
}

impl RpcBridge {
    /// The most questions waiting for an answer at once.
    const WAITING: usize = 16;

    pub(crate) fn ask(&self, ask: RpcAsk) {
        let _ = self.live.send(Live::Rpc(ask));
    }

    /// Asks the person to authorize the query's application; none when too
    /// many wait already.
    pub(crate) fn authorize(
        &self,
        query: String,
    ) -> Option<oneshot::Receiver<Result<String, String>>> {
        self.question(|id| RpcAsk::Authorize { id, query })
    }

    /// Asks the person whether an application may send game invites; none
    /// when too many questions wait already.
    pub(crate) fn may_invite(
        &self,
        application: String,
        name: String,
    ) -> Option<oneshot::Receiver<Result<String, String>>> {
        self.question(|id| RpcAsk::Invites {
            id,
            application,
            name,
        })
    }

    /// Asks what `ask` makes of the question's id, answered with it.
    fn question(
        &self,
        ask: impl FnOnce(u64) -> RpcAsk,
    ) -> Option<oneshot::Receiver<Result<String, String>>> {
        let (reply, answer) = oneshot::channel();
        let id = self.next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        {
            let mut answers = self.answers.lock().unwrap_or_else(|p| p.into_inner());
            answers.retain(|_, waiting| !waiting.is_closed());
            if answers.len() >= Self::WAITING {
                return None;
            }
            answers.insert(id, reply);
        }
        self.ask(ask(id));
        Some(answer)
    }

    /// Where the join secrets for `application`'s game come, while the
    /// receiver is kept.
    pub(crate) fn joiner(&self, application: &str) -> mpsc::UnboundedReceiver<String> {
        let (sender, receiver) = mpsc::unbounded_channel();
        let mut joiners = self.joiners.lock().unwrap_or_else(|p| p.into_inner());
        joiners.retain(|(_, sender)| !sender.is_closed());
        joiners.push((application.to_owned(), sender));
        receiver
    }

    /// Whether a game of `application`'s waits for join secrets.
    pub(crate) fn joinable(&self, application: &str) -> bool {
        let joiners = self.joiners.lock().unwrap_or_else(|p| p.into_inner());
        joiners
            .iter()
            .any(|(id, sender)| id == application && !sender.is_closed())
    }

    /// Hands a join secret to the game of `application`'s that subscribed
    /// last; whether one took it.
    pub(crate) fn join(&self, application: &str, secret: String) -> bool {
        let joiners = self.joiners.lock().unwrap_or_else(|p| p.into_inner());
        joiners
            .iter()
            .rev()
            .filter(|(id, _)| id == application)
            .any(|(_, sender)| sender.send(secret.clone()).is_ok())
    }

    /// Gateway events from now on.
    pub(crate) fn live(&self) -> broadcast::Receiver<Live> {
        self.live.subscribe()
    }

    /// Stream Deck: asks for these servers' soundboard sounds, which come
    /// as [`Live::SoundboardSounds`]; false with no server or no session.
    pub(crate) fn request_soundboard(&self, guilds: Vec<String>) -> bool {
        !guilds.is_empty()
            && self
                .requests
                .upgrade()
                .is_some_and(|requests| requests.send(Request::Soundboard { guilds }).is_ok())
    }

    /// The gateway session's id, which a Rich Presence invite names.
    pub(crate) async fn session(&self) -> Option<String> {
        let (reply, answer) = oneshot::channel();
        self.requests
            .upgrade()?
            .send(Request::Session(reply))
            .ok()?;
        answer.await.ok().flatten()
    }
}

/// A message event from the gateway, for any channel.
#[derive(Clone, Debug)]
pub enum Live {
    /// A program on this computer asks something of the window.
    Rpc(RpcAsk),
    /// INTERACTION_CREATE: Discord passed this account's interaction to its
    /// app, which gave it `id`. A message that answers it names that id in
    /// its `interaction_metadata`.
    InteractionCreated {
        nonce: String,
        id: String,
    },
    /// INTERACTION_MODAL_CREATE: an app answered with a form, as Discord
    /// sends it, with the interaction's `nonce`.
    InteractionModal(Value),
    /// INTERACTION_IFRAME_MODAL_CREATE: an app answered with a web page to
    /// show in a window, as Discord sends it. BACKCORD doesn't show those.
    InteractionPage(Value),
    /// INTERACTION_FAILURE, with Discord's `reason_code`; see
    /// [`interactions::failure_reason`].
    InteractionFailure {
        nonce: String,
        reason: u64,
    },
    /// INTERACTION_SUCCESS: the app answered.
    InteractionSuccess {
        nonce: String,
    },
    /// APPLICATION_COMMAND_AUTOCOMPLETE_RESPONSE: an app's choices for the
    /// option being typed, as Discord sends them; [`Discord::autocomplete`]
    /// waits for its own.
    AutocompleteChoices {
        nonce: String,
        choices: Value,
    },
    /// Kept command indexes are out of date, which
    /// [`Discord::command_index`] then fetches again: a new gateway
    /// session's, GUILD_APPLICATION_COMMAND_INDEX_UPDATE's or
    /// USER_APPLICATION_UPDATE's.
    CommandIndexStale(commands::Stale),
    /// The Activity panel's feed has something new, to fetch after this long.
    ActivityFeedStale {
        refresh_after_ms: Option<u64>,
    },
    /// SAVED_MESSAGE_CREATE: a message was bookmarked, or given a reminder,
    /// here or on another of the account's devices: Discord's saved
    /// message, its `message` and `save_data`.
    SavedMessage(Value),
    /// USER_UPDATE carried Family Center's links, one of which may have
    /// changed: the page reads them again if it's open.
    FamilyLinks,
    /// USER_CONNECTIONS_UPDATE: the account's connections, as they are now.
    Connections(Vec<crate::connections::Connection>),
    /// SAVED_MESSAGE_DELETE: a bookmark or reminder was taken away.
    SavedMessageDeleted {
        channel: String,
        message: String,
    },
    /// Shared, as in the two below: every listener gets a copy of the event.
    Created(Arc<Message>),
    /// A new message that should notify this account, by its notification settings,
    /// in a server or, with none, a DM; or that only says a keyword of
    /// Keyword Notify, for its list. `verdict` says which, and why
    /// ([`crate::notify_rules`]).
    Notify {
        guild: Option<String>,
        message: Arc<Message>,
        verdict: crate::notify_rules::Verdict,
    },
    Updated(Arc<Message>),
    /// Someone reacted to this account's message, which notifies it by its
    /// settings' reaction notifications: in a server or, with none, a DM.
    ReactionNotify {
        guild: Option<String>,
        channel: String,
        user: String,
        /// Their name as the reaction's `member` carries it, if it does.
        name: Option<String>,
        /// The emoji as text: itself, or a custom one's `:name:`.
        emoji: String,
    },
    Deleted {
        channel: String,
        id: String,
    },
    Reaction {
        channel: String,
        message: String,
        key: String,
        emoji: String,
        /// The emoji is a custom one that moves.
        animated: bool,
        me: bool,
        added: bool,
        /// A super reaction, with the colours it glows in; none for a plain
        /// one.
        burst: Option<Vec<String>>,
    },
    /// Someone voted for an answer of a poll, or took their vote back.
    Vote {
        channel: String,
        message: String,
        answer: u64,
        me: bool,
        added: bool,
    },
    /// Every reaction, or every one with `emoji`, was removed.
    ReactionsCleared {
        channel: String,
        message: String,
        /// The one cleared, in the API's form; none for them all.
        emoji: Option<String>,
    },
    /// Someone else started typing; it lasts about ten seconds unless they type on.
    Typing {
        guild: Option<String>,
        channel: String,
        user: String,
        name: String,
        /// Their custom typing indicator, as the event carries it.
        style: Option<crate::typing_style::TypingStyle>,
    },
    /// Names were learned, so mentions and authors may render differently.
    Names,
    /// The member list of the channel last viewed, as it stands now.
    Members {
        channel: String,
        /// The server, and Discord's id for who can read the channel
        /// ([`crate::ready::Server::readers`]): channels with the same have
        /// the same list. None for a group DM's.
        readers: Option<(String, String)>,
        /// Shared: every listener of [`Live`] gets a copy of the event.
        members: Arc<[ListedMember]>,
    },
    /// The account's favourite GIFs, all of them, as another client or this
    /// one changed them.
    FavoriteGifs(Vec<crate::gifs::Favorite>),
    /// The servers and channels this account used, as another client counted
    /// them; see [`crate::frecency`].
    PlacesUsed(Vec<(String, crate::frecency::Uses)>),
    /// The app commands this account used, as another client counted them;
    /// see [`crate::frecency::read_commands`].
    CommandsUsed(Vec<(String, crate::frecency::Uses)>),
    /// The account's favourite emoji and the emoji it uses, as another
    /// client changed them; see [`crate::frecency::Emojis`].
    Emojis(crate::frecency::Emojis),
    /// Who watches a stream this account is in, and whether it's paused.
    StreamUpdated {
        stream_key: String,
        viewers: Vec<String>,
        paused: bool,
    },
    /// FRIEND_SUGGESTION_CREATE: Discord suggests someone as a friend.
    FriendSuggested(Box<own_people::FriendSuggestion>),
    /// FRIEND_SUGGESTION_DELETE: it no longer suggests them, by user id.
    FriendSuggestionGone(String),
    /// QUESTS_USER_STATUS_UPDATE: this account's progress in a quest, its
    /// `user_status` as Discord sends it.
    QuestStatus(Arc<Value>),
    /// QUESTS_USER_COMPLETION_UPDATE: when this account may accept quests
    /// again, as Discord sends it; none when it may now.
    QuestsBlocked(Option<String>),
    /// This account's boosts, or a subscription that pays for them, changed.
    BoostsChanged,
    /// GUILD_POWERUP_ENTITLEMENTS_CREATE and _DELETE: what this server's
    /// boosts are spent on changed, by guild id.
    PowerUpsChanged(String),
    /// A stream this account shared or watched ended, with Discord's reason
    /// such as "user_requested" or "stream_full".
    StreamEnded {
        stream_key: String,
        reason: Option<String>,
    },
    /// This account is in `channel`, a voice channel of `guild`: where it
    /// joined, or where someone such as a bot moved it.
    VoiceChannel {
        guild: String,
        channel: String,
    },
    /// This account joined voice in `guild`, or with [`PRIVATE`] a DM call,
    /// on another client, such as Discord's app on a phone. That takes over
    /// from a call BACKCORD has, which ends without leaving: leaving would end
    /// the other client's call too.
    VoiceElsewhere {
        guild: String,
    },
    /// This account left voice in `guild` from this client without asking:
    /// someone such as a moderator disconnected it.
    VoiceLeft {
        guild: String,
    },
    /// Discord moved this account's call in `guild`, or with [`PRIVATE`] its
    /// DM call, to another voice server, which the call connects to.
    VoiceMoved {
        guild: String,
        server: VoiceServer,
    },
    /// Discord moved a stream this account shares or watches to another
    /// server.
    StreamMoved(StreamServer),
    /// Discord holds a request back until this account confirms with
    /// two-factor authentication, by one of `methods`; the prompt is
    /// answered by [`Discord::finish_mfa`] or [`Discord::cancel_mfa`] with
    /// its id.
    MfaRequired {
        id: u64,
        methods: Vec<mfa::Method>,
    },
    /// The request a prompt of [`Live::MfaRequired`] was for was given up:
    /// nothing waits on it any more.
    MfaGone(u64),
    /// A server's settings changed, as GUILD_UPDATE gives them, for its
    /// settings' pages while they're open.
    ServerSettings {
        guild: String,
        settings: Box<server_settings::GuildSettings>,
    },
    /// A list on a page of a server's settings changed, which the page
    /// fetches again while it's open.
    SettingsListStale {
        guild: String,
        list: SettingsList,
    },
    /// A role was made or changed, as GUILD_ROLE_CREATE and
    /// GUILD_ROLE_UPDATE give it, for Roles while it's open.
    ServerRole {
        guild: String,
        role: Box<server_settings::Role>,
    },
    /// A role was deleted, by id.
    ServerRoleDeleted {
        guild: String,
        role: String,
    },
    /// A thread was deleted, by id, as THREAD_DELETE says, for a list of
    /// threads that holds an archived one the snapshot doesn't.
    ThreadDeleted {
        guild: String,
        thread: String,
    },
    /// Someone was banned, as GUILD_BAN_ADD gives them, without a reason,
    /// or unbanned, for Bans while it's open.
    ServerBan {
        guild: String,
        ban: Box<server_settings::Ban>,
        banned: bool,
    },
    /// An application to join a server changed, as GUILD_JOIN_REQUEST_*
    /// say, for Member Applications while it's open: its status, and
    /// itself; neither for one taken back.
    ServerJoinRequest {
        guild: String,
        id: String,
        status: Option<String>,
        request: Option<Box<JoinRequest>>,
        /// It was just made.
        created: bool,
    },
    /// Someone left a server, was kicked or was banned, as
    /// GUILD_MEMBER_REMOVE says, for what lists its members to leave them out.
    ServerMemberLeft {
        guild: String,
        user: String,
    },
    /// Someone but this account joined a server, as GUILD_MEMBER_ADD says:
    /// their name, and when, in Unix milliseconds.
    ServerMemberJoined {
        guild: String,
        user: String,
        name: String,
        joined: u64,
    },
    /// A kick, a ban, a timeout or something AutoMod did, as
    /// GUILD_AUDIT_LOG_ENTRY_CREATE gives its entry, for Moderator Board
    /// while it's open.
    ServerModerated {
        guild: String,
        entry: Box<Value>,
    },
    /// A server's stickers, as GUILD_STICKERS_UPDATE gives them all, for
    /// Stickers while it's open.
    ServerStickers {
        guild: String,
        stickers: Vec<server_settings::GuildSticker>,
    },
    /// A server's soundboard sounds, all of them: Discord's answer to
    /// [`Discord::request_soundboard`], or GUILD_SOUNDBOARD_SOUNDS_UPDATE.
    SoundboardSounds {
        guild: String,
        sounds: Vec<soundboard::Sound>,
    },
    /// A server's sound was added or changed.
    SoundboardSound(soundboard::Sound),
    /// A server's sound was deleted, by id.
    SoundboardSoundDeleted {
        guild: String,
        sound: String,
    },
    /// Someone played a sound in a call this account is in, this account
    /// among them.
    SoundPlayed(soundboard::Played),
    /// The account's favourite sounds, all of them in order, as another
    /// client or this one changed them.
    FavoriteSounds(Vec<String>),
    /// The sounds this account played and how often, as Discord's client
    /// counts them.
    PlayedSounds(Vec<(String, crate::frecency::Uses)>),
    /// Someone sent an emoji in a call this account is in, or their join
    /// sound's animation played.
    VoiceEffect(soundboard::Reacted),
}

/// A list the gateway says changed without saying what it now has:
/// webhooks by WEBHOOKS_UPDATE, invites and AutoMod's rules by the audit
/// log's new entries, as their own events go to bots alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsList {
    Webhooks,
    Invites,
    AutoMod,
}

/// What a call needs to open the voice connection Discord assigned.
#[derive(Clone)]
pub struct VoiceServer {
    pub user_id: String,
    pub session_id: String,
    pub token: String,
    pub endpoint: String,
}

/// Leaves out the token, which no log should show.
impl std::fmt::Debug for VoiceServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VoiceServer")
            .field("user_id", &self.user_id)
            .field("session_id", &self.session_id)
            .field("endpoint", &self.endpoint)
            .finish_non_exhaustive()
    }
}

enum Request {
    /// A server pointed at on the rail, by its id.
    Peek {
        guild: String,
    },
    /// The servers with a chat window open, by their ids.
    Hear {
        guilds: Vec<String>,
    },
    /// DM by User ID: a DM a bot opened, from its channel object, for the
    /// tracker to list as a CHANNEL_CREATE would.
    PutDm {
        channel: Value,
    },
    /// A thread about to open, from its channel object, for the tracker to
    /// know and list: in place of the channel on screen, or beside it.
    OpenThread {
        guild: String,
        id: String,
        /// Its channel object; none for one the server's snapshot has.
        thread: Option<Value>,
        beside: bool,
    },
    /// The thread shown beside the channel on screen, or none.
    Beside {
        guild: String,
        thread: Option<String>,
    },
    /// A server's events as `GET /guilds/{id}/scheduled-events` listed
    /// them, for the tracker to keep in place of those it knew.
    Events {
        guild: String,
        events: Vec<ready::ScheduledEvent>,
    },
    Join {
        guild: String,
        channel: String,
        mute: bool,
        deaf: bool,
        reply: oneshot::Sender<Result<VoiceServer>>,
    },
    Leave {
        guild: String,
    },
    SelfState {
        guild: String,
        channel: String,
        mute: bool,
        deaf: bool,
        video: bool,
    },
    View {
        guild: String,
        channel: Option<String>,
    },
    /// The member list on screen is scrolled to its row `first`.
    ScrollMembers {
        guild: String,
        first: usize,
    },
    /// Asks for these members' server profiles; with `reply`, says when
    /// they arrived.
    Members {
        guild: String,
        users: Vec<String>,
        reply: Option<oneshot::Sender<Vec<String>>>,
    },
    Search {
        guild: String,
        query: String,
        reply: oneshot::Sender<Vec<String>>,
    },
    /// Member Export: a query for every member, and the member list's rows
    /// from a row (none: the usual rows again).
    Harvest {
        guild: String,
        query: String,
        reply: member_search::Harvested,
    },
    ListRows {
        guild: String,
        channel: String,
        from: Option<usize>,
        reply: member_search::Harvested,
    },
    /// Looks for people in every server.
    SearchPeople {
        query: String,
        reply: member_search::PeopleFound,
    },
    MarkRead {
        guild: String,
        channel: String,
        sync: bool,
    },
    MarkUnread {
        channel: String,
        last: u64,
        mentions: u64,
        sync: bool,
    },
    GoLive {
        guild: String,
        channel: String,
        reply: oneshot::Sender<Result<StreamServer>>,
    },
    Watch {
        stream_key: String,
        reply: oneshot::Sender<Result<StreamServer>>,
    },
    EndStream {
        stream_key: String,
    },
    PauseStream {
        stream_key: String,
        paused: bool,
    },
    /// The custom status changed in the settings; this session shows it.
    CustomStatus(Option<CustomStatus>),
    /// The status changed in the settings; this session shows it.
    /// The status, and when it ends by itself.
    Status(String, Option<u64>),
    /// Sharing the game played changed in the settings.
    ShowGame(bool),
    /// A change to the server list's order or folders: shown at once, then
    /// the list it makes goes to `saves`, on its way to the settings.
    ServerList {
        change: settings::ListChange,
        saves: Arc<watch::Sender<Option<Vec<settings::Folder>>>>,
    },
    /// The Favorites, as this session set them.
    Favorites(crate::favorites::Favorites),
    /// Nobody has used BACKCORD since then, in Unix milliseconds, or someone
    /// is using it again; and whether it may show idle.
    Inactive(Option<u64>, bool),
    /// This gateway session's id, from READY.
    Session(oneshot::Sender<Option<String>>),
    /// The channels read that aren't listed; see
    /// [`Discord::unlisted_reads`].
    UnlistedReads(oneshot::Sender<Vec<String>>),
    /// A server's channels with their newest messages; see
    /// [`Discord::newest_messages`].
    NewestMessages {
        guild: String,
        reply: oneshot::Sender<Vec<(String, u64)>>,
    },
    /// Asks for these servers' soundboard sounds.
    Soundboard {
        guilds: Vec<String>,
    },
    /// Channels and categories moved, shown before Discord confirms it;
    /// `reply` gives where they were.
    Place {
        guild: String,
        placements: Vec<ready::Placement>,
        reply: Option<oneshot::Sender<Vec<ready::Placement>>>,
    },
}

#[derive(Clone)]
pub struct Discord {
    requests: mpsc::UnboundedSender<Request>,
    /// The local RPC server's asks and the call it reports.
    rpc: Arc<RpcBridge>,
    /// The server list last moved, on its way to the account's settings.
    server_lists: Arc<watch::Sender<Option<Vec<settings::Folder>>>>,
    /// The Favorites last changed, on their way to the account's settings.
    favorite_lists: Arc<watch::Sender<Option<crate::favorites::Favorites>>>,
    snapshots: watch::Receiver<Arc<Snapshot>>,
    live: broadcast::Sender<Live>,
    api: Arc<Api>,
    names: Arc<RwLock<Names>>,
    /// Profiles fetched lately, oldest first.
    profiles: Arc<Mutex<Vec<Kept>>>,
    /// The version of the names [`Self::changed_profiles`] last looked at.
    profiles_version: Arc<std::sync::atomic::AtomicU64>,
    /// How many of this account's own changes it told of.
    own_changes_told: Arc<std::sync::atomic::AtomicU64>,
    /// Servers' profiles fetched lately for server tags' cards, oldest first.
    tag_servers: Arc<Mutex<Vec<KeptServer>>>,
    /// Where the Activity panel's feed last left off.
    feed_place: Arc<Mutex<FeedPlace>>,
    /// This account's notes it has read, by user: none is an empty text. The
    /// session keeps them current; see [`session::Shared::notes`].
    notes: Notes,
    /// Profile effects fetched lately, oldest first.
    effects: Arc<Mutex<Vec<Arc<profile_effect::Effect>>>>,
    /// The layers of the profile frames asked for, by SKU; none for one the
    /// shop has no frame for. They're a few addresses each.
    frames: Frames,
    /// When the shop's list of frames last came, in Unix milliseconds, 0
    /// for never; `u64::MAX` until the frames kept on disk were read, which
    /// holds back writing them over.
    frames_fetched: Arc<std::sync::atomic::AtomicU64>,
    /// The threads a list of a channel's threads found, by id, while it's
    /// open: one opens from what Discord gave rather than asking again.
    listed_threads: Arc<Mutex<HashMap<String, Value>>>,
    /// New DMs started lately, which Discord limits; see [`Self::dm_with`].
    new_dms: Arc<Mutex<limits::Window>>,
    /// The addresses of the icons of applications activities showed.
    application_icons: Arc<crate::application_icons::ApplicationIcons>,
    /// Requests held back for two-factor authentication, waiting for the
    /// person; see [`Self::stepping_up`].
    mfa: Arc<mfa::Prompts>,
    /// Discord's own soundboard sounds, once a call asked for them: Discord's
    /// client asks once a session too.
    default_sounds: Arc<tokio::sync::Mutex<Option<Arc<[soundboard::Sound]>>>>,
    /// Held while a sound's play is counted in the settings.
    sound_plays: Arc<tokio::sync::Mutex<()>>,
    /// The places and commands used, until they're asked for.
    used: crate::frecency::Kept,
    /// The command indexes fetched, until Discord says they changed; see
    /// [`Self::command_index`].
    commands: commands::Kept,
    /// The servers' settings lately asked for; see
    /// [`Self::guild_settings_lately`].
    kept_settings: kept_settings::KeptSettings,
    /// The newest autocomplete, the only one whose answer is wanted.
    autocompletes: interactions::Autocompletes,
    /// Changes to the status settings on their way; see
    /// [`Self::change_status_settings`].
    status_writes: Arc<StatusWrites>,
    /// Held while another of the account's settings is read and written
    /// back: two at once, and the second undoes the first.
    settings_writes: Arc<tokio::sync::Mutex<()>>,
    /// What's asked of the linked Spotify's player; see [`Self::spotify`].
    spotify_controls: tokio::sync::broadcast::Sender<crate::SpotifyControl>,
    /// Listen Along asks, see [`Self::listen_along`].
    spotify_along: tokio::sync::broadcast::Sender<Arc<crate::spotify::Along>>,
    /// The game detection finds running, while sharing the game is on; see
    /// [`Self::detected_game`].
    detected: watch::Receiver<Option<Arc<Value>>>,
    /// The people mentioned with no name known; see [`Self::ask_unnamed`].
    unnamed: Arc<Mutex<unnamed::Unnamed>>,
    /// How this account's gateway went; see [`Self::gateway_health`].
    gateway: crate::gateway_stats::Own,
}

/// Live events a slow receiver may fall behind by before it misses some and
/// loads its channel again; a busy server's burst stays well inside it.
const LIVE_BACKLOG: usize = 1024;

/// What's told of a download as it comes: its bytes so far, and how many
/// there are in all when the server said.
type Coming<'a> = dyn FnMut(&[u8], Option<u64>) + Send + 'a;

impl Discord {
    /// When this account's own gateway last dropped, resumed and began a
    /// session, whatever Alt Viewer's does; only these of
    /// [`crate::gateway_stats::Health`].
    pub fn gateway_health(&self) -> crate::gateway_stats::Health {
        self.gateway.health()
    }

    /// Connects on the current Tokio runtime and keeps reconnecting until
    /// Discord rejects the token.
    pub fn start(token: String) -> Result<Self> {
        crate::botlogin::started(&token);
        let runtime = tokio::runtime::Handle::current();
        // Small files, before anything asks: the gateway opens and the open
        // channel's messages are asked for while the account is still read,
        // and every request says the client's build.
        if let Some(kept) = cache::build_number() {
            crate::client::recall_build_number(kept);
        }
        if let Some(kept) = cache::desktop_version() {
            crate::client::recall_desktop_version(&kept);
        }
        if let Some(kept) = cache::native_build_number() {
            crate::client::recall_native_build_number(kept);
        }
        // The HTTP client beside reading the saved account, which neither
        // needs of the other: both are most of what a start, or a switch to
        // another account, waits for. As BACKCORD opens, the client also
        // waits for the window to say how it connects.
        let (api, early, loaded) = std::thread::scope(|threads| {
            let api = threads.spawn(|| {
                let _runtime = runtime.enter();
                crate::net::wait_released();
                // Discord's gateway opens beside both: IDENTIFY alone waits
                // for the saved account. Without a build number kept, the
                // web client's page goes before connecting instead.
                let early = (crate::client::has_build_number() || crate::botlogin::is_bot(&token))
                    .then(|| crate::gateway::Early::open(&token));
                (Api::new(token.clone()), early)
            });
            // What this account's last login left here is this one's.
            crate::token::claim(None, &token);
            // The account as last seen shows while BACKCORD connects.
            let key = crate::token::cache_key()
                .inspect_err(|error| tracing::warn!(%error, "Discord's files won't be kept"))
                .ok();
            let loaded = cache::load(&token, key);
            cache::ask_key_again();
            let (api, early) = api
                .join()
                .unwrap_or_else(|panicked| std::panic::resume_unwind(panicked));
            (api, early, loaded)
        });
        let api = Arc::new(api?);
        let (requests, receiver) = mpsc::unbounded_channel();
        let cache::Loaded {
            snapshot: cached,
            names,
            lists,
            state: kept,
        } = loaded;
        let presence = settings::presence(
            if cached.presence.is_empty() {
                "online"
            } else {
                &cached.presence
            },
            cached.custom_status.as_ref(),
            now_ms(),
            settings::Away::default(),
        );
        let names = Arc::new(RwLock::new(names));
        let mut cached = cached;
        cached.names = SharedNames::new(names.clone());
        let (snapshots, watcher) = watch::channel(Arc::new(cached));
        let (live, _) = broadcast::channel(LIVE_BACKLOG);
        let notes = Notes::default();
        // Sharing waits for READY unless an earlier session's settings said.
        let (show_game, shown) = watch::channel(watcher.borrow().show_game);
        let rpc = Arc::new(RpcBridge {
            live: live.clone(),
            requests: requests.downgrade(),
            answers: Mutex::default(),
            next: std::sync::atomic::AtomicU64::new(1),
            voice: watch::Sender::default(),
            joiners: Mutex::default(),
        });
        let (found, detected) = watch::channel(None);
        let (gaming, game_running) = watch::channel(false);
        // RPC Editor's changes and RPC Mirror's sharing go over it.
        let activity = crate::presence_editor::start(crate::own_activity::start(
            api.clone(),
            watcher.clone(),
            shown,
            rpc.clone(),
            found,
            gaming,
        ));
        // Nothing is known of a linked Spotify until READY.
        let (spotify, accounts) = watch::channel(crate::spotify::Accounts::default());
        let player = crate::spotify::Music::default();
        let spotify_controls = player.controls.clone();
        let spotify_along = player.along.clone();
        tokio::spawn(follow_spotify(
            snapshots.clone(),
            player.now.subscribe(),
            spotify.subscribe(),
        ));
        // Spotify's song, or Music Rich Presence's from Last.fm or
        // ListenBrainz, as its settings say.
        // Media Rich Presence's sources go first, and Spotify Activity
        // Toggle may hide Spotify's song.
        let music = crate::media_presence::start(
            api.clone(),
            crate::music_presence::start(
                api.clone(),
                crate::media_presence::gate_spotify(crate::spotify::start(
                    api.clone(),
                    accounts,
                    player,
                )),
            ),
        );
        // The cache asks the session for what it keeps for the next
        // IDENTIFY as it saves.
        let (asks, asked) = mpsc::unbounded_channel();
        let (last, left) = tokio::sync::oneshot::channel();
        tokio::spawn(cache::keep(watcher.clone(), names.clone(), asks, left));
        let gateway = crate::gateway_stats::Own::default();
        tokio::spawn(session::run(
            token,
            receiver,
            Shared {
                snapshots,
                live: live.clone(),
                names: names.clone(),
                notes: notes.clone(),
                api: api.clone(),
                lists: MemberLists::new(
                    lists,
                    live.clone(),
                    names.clone(),
                    Presence::parse(&presence),
                ),
                presence,
                activity,
                game_running,
                show_game,
                music,
                spotify,
                inactive: None,
                viewing: None,
                beside: None,
                kept,
                unsent_reads: read_acks::UnsentReads::default(),
                asked,
                last: Some(last),
            },
            gateway.clone(),
            early,
        ));
        let kept_commands = commands::Kept::watching(live.subscribe());
        let used = crate::frecency::Kept::watching(live.subscribe());
        let kept_settings = kept_settings::KeptSettings::watching(live.subscribe());
        let (server_lists, lists) = watch::channel(None);
        tokio::spawn(write_settings(
            api.clone(),
            lists,
            |list: &Vec<settings::Folder>| settings::write_server_list(list),
            "move a server",
        ));
        let (favorite_lists, lists) = watch::channel(None);
        tokio::spawn(write_settings(
            api.clone(),
            lists,
            crate::favorites::write,
            "change the Favorites",
        ));
        Ok(Self {
            gateway,
            requests,
            rpc,
            server_lists: Arc::new(server_lists),
            favorite_lists: Arc::new(favorite_lists),
            snapshots: watcher,
            live,
            api,
            names,
            profiles: Arc::default(),
            profiles_version: Arc::default(),
            own_changes_told: Arc::default(),
            tag_servers: Arc::default(),
            feed_place: Arc::default(),
            notes,
            effects: Arc::default(),
            frames: Arc::default(),
            frames_fetched: Arc::new(std::sync::atomic::AtomicU64::new(u64::MAX)),
            listed_threads: Arc::default(),
            new_dms: Arc::new(Mutex::new(limits::Window::new(NEW_DMS, NEW_DM_SPAN))),
            application_icons: Arc::default(),
            mfa: Arc::default(),
            default_sounds: Arc::default(),
            sound_plays: Arc::default(),
            used,
            commands: kept_commands,
            kept_settings,
            autocompletes: interactions::Autocompletes::default(),
            status_writes: Arc::default(),
            settings_writes: Arc::default(),
            spotify_controls,
            spotify_along,
            detected,
            unnamed: Arc::default(),
        })
    }

    pub fn snapshots(&self) -> watch::Receiver<Arc<Snapshot>> {
        self.snapshots.clone()
    }

    /// What the account's state takes: servers, conversations, names and
    /// member lists. It goes through all of them, some milliseconds on a
    /// large account: not for the session's thread nor the window's.
    pub fn held(&self) -> Vec<crate::held::Row> {
        use crate::held::{Row, weigh};
        const AREA: &str = "Discord";
        let snapshot = self.snapshots.borrow().clone();
        let (names, people) = self
            .names
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .held();
        let lists = crate::cache::kept_lists();
        let friends = weigh(&snapshot.friend_list) + weigh(&snapshot.blocked_list);
        vec![
            Row::new(
                AREA,
                "Servers and channels",
                weigh(&snapshot.servers),
                snapshot.servers.len(),
            ),
            Row::new(
                AREA,
                "Conversations",
                weigh(&snapshot.conversations),
                snapshot.conversations.len(),
            ),
            Row::new(
                AREA,
                "Friends and blocked",
                friends,
                snapshot.friend_list.len() + snapshot.blocked_list.len(),
            ),
            Row::new(AREA, "People's names", names, people),
            Row::new(
                AREA,
                "Member lists",
                lists.iter().map(|list| weigh(&**list)).sum(),
                lists.len(),
            ),
        ]
    }

    /// Answers what [`RpcAsk::Authorize`] or [`RpcAsk::Invites`] asked with
    /// `id`.
    pub fn rpc_answer(&self, id: u64, answer: Result<String, String>) {
        let waiting = self
            .rpc
            .answers
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&id);
        if let Some(waiting) = waiting {
            let _ = waiting.send(answer);
        }
    }

    /// The call as the window has it now, for RPC programs.
    pub fn rpc_voice(&self, voice: RpcVoice) {
        self.rpc.voice.send_if_modified(|shown| {
            let changed = *shown != voice;
            if changed {
                *shown = voice;
            }
            changed
        });
    }

    /// Message events for every channel, from now on.
    pub fn live(&self) -> broadcast::Receiver<Live> {
        self.live.subscribe()
    }

    /// Tells Discord a server's channel is on screen, so its messages arrive
    /// live. With a text `channel`, its member list arrives as [`Live::Members`].
    /// DMs arrive live anyway; with [`PRIVATE`] as the server, a group DM's
    /// members arrive the same way.
    pub fn view(&self, guild: &str, channel: Option<&str>) {
        let _ = self.requests.send(Request::View {
            guild: guild.into(),
            channel: channel.map(str::to_owned),
        });
    }

    /// The member list of `guild` on screen is scrolled to its row `first`:
    /// Discord is asked for the rows about it.
    pub fn scroll_members(&self, guild: &str, first: usize) {
        let _ = self.requests.send(Request::ScrollMembers {
            guild: guild.into(),
            first,
        });
    }

    /// This gateway session's id, which an interaction names.
    async fn session(&self) -> Result<String> {
        let (reply, answer) = oneshot::channel();
        self.requests
            .send(Request::Session(reply))
            .map_err(|_| anyhow!("Discord isn't connected. Restart BACKCORD and try again."))?;
        answer
            .await
            .ok()
            .flatten()
            .context("Discord isn't connected yet. Try again in a moment.")
    }

    /// Users as a list of people shows them, by their names in `guild`. In
    /// a server, the nicknames and avatars of those not known there are
    /// asked for first, waiting a while for them.
    async fn people(&self, guild: &str, users: &[serde_json::Value]) -> Vec<Reactor> {
        let in_server = server(guild);
        let unknown: Vec<String> = {
            let mut names = self.write_names();
            for user in users {
                names.learn_user(user);
            }
            users
                .iter()
                .filter_map(|user| user["id"].as_str())
                .filter(|user| in_server.is_some_and(|guild| !names.knows_member(guild, user)))
                .map(str::to_owned)
                .collect()
        };
        if !unknown.is_empty() {
            let (reply, arrived) = oneshot::channel();
            let _ = self.requests.send(Request::Members {
                guild: guild.into(),
                users: unknown,
                reply: Some(reply),
            });
            let _ = tokio::time::timeout(SEARCH_TIMEOUT, arrived).await;
        }
        let me = self.snapshots.borrow().user_id.clone();
        let names = self.read_names();
        users
            .iter()
            .filter_map(|user| {
                let id = user["id"].as_str()?;
                let username = names.username(id).unwrap_or_default().to_owned();
                Some(Reactor {
                    id: id.to_owned(),
                    name: in_server
                        .and_then(|guild| names.name(guild, id))
                        .or_else(|| names.user_name(id))
                        .map_or_else(|| username.clone(), str::to_owned),
                    username,
                    avatar: names.avatar(in_server, id),
                    me: me.as_deref() == Some(id),
                })
            })
            .collect()
    }

    /// Revokes an application's authorization.
    pub async fn deauthorize(&self, id: &str) -> Result<()> {
        self.api.delete_oauth_token(id).await
    }

    /// Keeps the login an answer carries, if it carries one, in place of
    /// this one: requests, the next connection, the credential store and
    /// the files kept take it. Whether it carried one.
    async fn take_login(&self, answer: &Value) -> bool {
        let Some(token) = answer["token"].as_str().filter(|token| !token.is_empty()) else {
            return false;
        };
        session::relogin(&self.api, token).await;
        true
    }

    /// The latest messages that mention this account, newest first, with
    /// `@everyone` and role mentions or not, and of one server or all.
    pub async fn recent_mentions(
        &self,
        everyone: bool,
        roles: bool,
        guild: Option<&str>,
    ) -> Result<Vec<Value>> {
        self.api.recent_mentions(everyone, roles, guild).await
    }

    /// Takes a message off the recent mentions.
    pub async fn delete_recent_mention(&self, message: &str) -> Result<()> {
        self.api.delete_recent_mention(message).await
    }

    /// The notification center's newest items, the inbox's For You.
    pub async fn notification_items(&self) -> Result<Vec<Value>> {
        self.api.notification_items().await
    }

    /// Marks an item of the notification center read.
    pub async fn read_notification_item(&self, item: &str) -> Result<()> {
        self.api.read_notification_item(item).await
    }

    /// Takes an item out of the notification center.
    pub async fn delete_notification_item(&self, item: &str) -> Result<()> {
        self.api.delete_notification_item(item).await
    }

    /// A page of a channel's messages after `after`, or its newest
    /// without one, newest first.
    pub async fn messages_after(&self, channel: &str, after: Option<&str>) -> Result<Vec<Value>> {
        self.api
            .messages(channel, after.map_or(Span::Latest, Span::After))
            .await
    }

    /// Mutes a DM or group DM for `seconds`, or for good with none, or
    /// unmutes it; the DM list changes when Discord confirms it.
    pub async fn mute_private(
        &self,
        channel: &str,
        muted: bool,
        seconds: Option<u64>,
    ) -> Result<()> {
        self.change_notifications(PRIVATE, Some(channel), Change::Mute { muted, seconds })
            .await
    }

    /// Changes whenever a name, avatar or role that one server's messages (or,
    /// for none, a DM's) show changes: other servers' member changes leave it.
    pub fn names_version_in(&self, guild: &str) -> u64 {
        self.read_names().version_in(guild)
    }

    /// A user's name in a server: their nickname, display name or username.
    pub fn name(&self, guild: &str, user: &str) -> Option<String> {
        self.read_names().name(guild, user).map(str::to_owned)
    }

    /// A user's username, such as `ann`.
    pub fn username(&self, user: &str) -> Option<String> {
        self.read_names().username(user).map(str::to_owned)
    }

    /// The address of a user's avatar, in a server or in DMs.
    pub fn avatar(&self, guild: Option<&str>, user: &str) -> String {
        self.read_names().avatar(guild.and_then(server), user)
    }

    /// When a user joined a server, in Unix milliseconds, if Discord has said.
    pub fn joined_at(&self, guild: &str, user: &str) -> Option<u64> {
        self.read_names().joined_at(guild, user)
    }

    /// The server tag a user wears beside their name, if they do.
    pub fn server_tag(&self, user: &str) -> Option<crate::message::Tag> {
        self.read_names().server_tag(user).cloned()
    }

    /// The address of the decoration a user wears around their avatar, in a
    /// server or in DMs.
    pub fn decoration(&self, guild: Option<&str>, user: &str) -> Option<Arc<str>> {
        self.read_names().decoration(guild.and_then(server), user)
    }

    /// The nameplate a user equips, in a server or in DMs.
    pub fn nameplate(
        &self,
        guild: Option<&str>,
        user: &str,
    ) -> Option<crate::collectibles::Nameplate> {
        self.read_names().nameplate(guild.and_then(server), user)
    }

    /// The display name style a user draws their name with, in a server or
    /// in DMs.
    pub fn style(&self, guild: Option<&str>, user: &str) -> Option<crate::collectibles::Style> {
        self.read_names().style(guild.and_then(server), user)
    }

    /// A member's roles in a server by id, as far as they're known, shared
    /// with what learned them.
    pub fn roles(&self, guild: &str, user: &str) -> Arc<[String]> {
        self.read_names()
            .shared_roles(guild, user)
            .unwrap_or_default()
    }

    /// The rest of a member's name's gradient in a server, as
    /// [`Server::gradient`] has it.
    pub fn gradient(&self, server: &Server, user: &str) -> Option<(u32, Option<u32>)> {
        server.gradient(self.read_names().roles(&server.id, user))
    }

    /// [`Discord::render`], with the users and roles the message mentions and
    /// where.
    pub fn render_mentions(
        &self,
        server: Option<&Server>,
        content: &str,
    ) -> (String, Vec<message::Mention>) {
        self.read_names().render_mentions(server, content)
    }

    /// [`Discord::render_mentions`] for one of a message's several texts,
    /// as [`Names::render_mentions_among`] says.
    pub fn render_mentions_among(
        &self,
        server: Option<&Server>,
        content: &str,
        known: &[(String, String)],
    ) -> (String, Vec<message::Mention>) {
        let names = self.read_names();
        let shown = names.render_mentions_among(server, content, known);
        // Only someone with no name leaves their tag in the text, or code.
        if let Some(server) = server
            && shown.0.contains("<@")
        {
            let unnamed = names.unnamed(&server.id, content);
            drop(names);
            if !unnamed.is_empty() {
                self.lock_unnamed().note(&server.id, unnamed);
            }
        }
        shown
    }

    /// Asks Discord, together and once each, who those are that the texts of
    /// `guild` rendered so far mention and nobody named. Their names arrive
    /// as [`Live::Names`]; someone who isn't in the server stays an id.
    pub fn ask_unnamed(&self, guild: &str) {
        // Without a session the request is dropped: they wait for one.
        if self.snapshots.borrow().status != Status::Online {
            return;
        }
        let users = self.lock_unnamed().take(guild);
        if !users.is_empty() {
            let _ = self.requests.send(Request::Members {
                guild: guild.into(),
                users,
                reply: None,
            });
        }
    }

    fn lock_unnamed(&self) -> std::sync::MutexGuard<'_, unnamed::Unnamed> {
        self.unnamed
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The members known to hold `role` in a server, by user id.
    pub fn members_with_role(&self, guild: &str, role: &str) -> Vec<String> {
        self.read_names().members_with_role(guild, role)
    }

    /// Discord Markdown for BACKCORD, with mentions, custom emoji and times as text.
    pub fn render(&self, server: Option<&Server>, content: &str) -> String {
        self.read_names().render(server, content)
    }

    fn read_names(&self) -> std::sync::RwLockReadGuard<'_, Names> {
        self.names
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn write_names(&self) -> std::sync::RwLockWriteGuard<'_, Names> {
        self.names
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// The server a channel is in, or none for DMs.
fn server(guild: &str) -> Option<&str> {
    (guild != PRIVATE).then_some(guild)
}

/// Whether a request body has any fields to send.
fn some(body: &Value) -> bool {
    body.as_object().is_some_and(|fields| !fields.is_empty())
}

/// The status that silences notifications, as [`Snapshot::presence`] gives it.
pub const DO_NOT_DISTURB: &str = "dnd";
/// How long a member search waits for Discord.
const SEARCH_TIMEOUT: Duration = Duration::from_secs(5);

/// Unix milliseconds now.
pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// Each server list moved on the rail, or the Favorites changed, put in
/// the account's settings as `encode` writes them: the changes made close
/// together as one, the last, and one Discord asks to wait for sent again
/// after the wait, as whatever was changed last by then. `what` says in
/// the log what didn't go.
async fn write_settings<T: Clone>(
    api: Arc<Api>,
    mut lists: watch::Receiver<Option<T>>,
    encode: fn(&T) -> String,
    what: &'static str,
) {
    while lists.changed().await.is_ok() {
        tokio::time::sleep(std::time::Duration::from_millis(800)).await;
        let mut tries = 0;
        loop {
            let Some(list) = lists.borrow_and_update().clone() else {
                break;
            };
            match api.set_user_settings(&encode(&list)).await {
                Ok(_) => break,
                Err(error) => {
                    tries += 1;
                    tracing::warn!(error = format!("{error:#}"), tries, "could not {what}");
                    if tries >= 4 {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                }
            }
        }
    }
}

/// An id for a folder made here: Discord's client picks one at random.
fn new_folder_id() -> u64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    u64::try_from(nanos % 4_000_000_000).unwrap_or_default() + 1
}

impl Snapshot {
    /// Keeps what the Spotify follower last put in `old`, which the
    /// tracker doesn't know of.
    pub(crate) fn keep_spotify(&mut self, old: &Snapshot) {
        self.now_playing.clone_from(&old.now_playing);
        self.spotify_linked = old.spotify_linked;
    }

    /// Whether `other` shows the same. What snapshots share while it stays
    /// is told by its address, so this looks at a pointer a server and a DM;
    /// two made apart with the same in them may read as different. The names
    /// are one for all snapshots, and are left out: see [`Names::state`].
    pub(crate) fn same(&self, other: &Self) -> bool {
        // Every field is named, so a new one has to be compared too.
        let Self {
            status,
            session,
            user_id,
            account,
            servers,
            folders,
            favorites,
            conversations,
            friends,
            friend_list,
            blocked,
            blocked_list,
            ignored,
            presence,
            custom_status,
            show_game,
            status_settings,
            status_until,
            privacy,
            playing,
            game_running,
            now_playing,
            spotify_linked,
            own_activities,
            soundboard_volume,
            stream_previews_hidden,
            clips_voice_allowed,
            join_sounds,
            friend_requests,
            voice,
            voice_unknown,
            voice_started,
            voice_status,
            voice_activities,
            listed,
            viewing,
            names: _,
        } = self;
        fn shared<T: ?Sized>(one: &Option<Arc<T>>, other: &Option<Arc<T>>) -> bool {
            match (one, other) {
                (Some(one), Some(other)) => Arc::ptr_eq(one, other),
                (None, None) => true,
                _ => false,
            }
        }
        servers.len() == other.servers.len()
            && servers.iter().zip(&other.servers).all(|(one, other)| {
                Arc::ptr_eq(&one.server, &other.server) && Arc::ptr_eq(&one.marks, &other.marks)
            })
            && conversations.len() == other.conversations.len()
            && conversations
                .iter()
                .zip(&other.conversations)
                .all(|(one, other)| Arc::ptr_eq(one, other))
            && voice.same(&other.voice)
            && Arc::ptr_eq(voice_started, &other.voice_started)
            && Arc::ptr_eq(voice_status, &other.voice_status)
            && Arc::ptr_eq(voice_activities, &other.voice_activities)
            && Arc::ptr_eq(folders, &other.folders)
            && Arc::ptr_eq(favorites, &other.favorites)
            && Arc::ptr_eq(friends, &other.friends)
            && Arc::ptr_eq(friend_list, &other.friend_list)
            && Arc::ptr_eq(blocked, &other.blocked)
            && Arc::ptr_eq(blocked_list, &other.blocked_list)
            && Arc::ptr_eq(ignored, &other.ignored)
            && Arc::ptr_eq(friend_requests, &other.friend_requests)
            && Arc::ptr_eq(privacy, &other.privacy)
            && Arc::ptr_eq(own_activities, &other.own_activities)
            && Arc::ptr_eq(join_sounds, &other.join_sounds)
            && shared(playing, &other.playing)
            && shared(now_playing, &other.now_playing)
            && shared(status_settings, &other.status_settings)
            && *status == other.status
            && *session == other.session
            && *user_id == other.user_id
            && *account == other.account
            && *presence == other.presence
            && *custom_status == other.custom_status
            && *show_game == other.show_game
            && *status_until == other.status_until
            && *game_running == other.game_running
            && *spotify_linked == other.spotify_linked
            && *soundboard_volume == other.soundboard_volume
            && *stream_previews_hidden == other.stream_previews_hidden
            && *clips_voice_allowed == other.clips_voice_allowed
            && *voice_unknown == other.voice_unknown
            && *listed == other.listed
            && *viewing == other.viewing
    }
}

/// Keeps the snapshot's Spotify current: what plays, and whether one is
/// linked, until the service goes.
async fn follow_spotify(
    snapshots: watch::Sender<Arc<Snapshot>>,
    mut now: watch::Receiver<Option<Arc<crate::NowPlaying>>>,
    mut accounts: watch::Receiver<crate::spotify::Accounts>,
) {
    loop {
        let playing = now.borrow_and_update().clone();
        let linked = accounts.borrow_and_update().any();
        snapshots.send_if_modified(|snapshot| {
            if snapshot.now_playing == playing && snapshot.spotify_linked == linked {
                return false;
            }
            let snapshot = Arc::make_mut(snapshot);
            snapshot.now_playing = playing;
            snapshot.spotify_linked = linked;
            true
        });
        tokio::select! {
            changed = now.changed() => if changed.is_err() { return },
            changed = accounts.changed() => if changed.is_err() { return },
        }
    }
}

/// How long after a start the shop's catalog, some 3 MB, is asked for its
/// frames and effects, when those kept came at `fetched`: they show
/// meanwhile, and the channel being opened needn't share the connection with
/// it. At once when nothing's kept.
fn frames_wait(fetched: u64, effects_kept: bool) -> Duration {
    if fetched > 0 && effects_kept {
        Duration::from_secs(10)
    } else {
        Duration::ZERO
    }
}

/// A message to `channel` that Discord didn't take, for DevTools.
fn message_failed(channel: &str, error: &anyhow::Error) {
    crate::devtools::event(
        crate::devtools::Kind::Event,
        "message_failed",
        "Composer",
        &[
            ("channel_id", channel.to_owned()),
            ("error", format!("{error:#}")),
        ],
    );
}
