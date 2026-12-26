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

mod auto_delete;
pub mod automate;
pub mod automations;
mod badge_farm;
#[cfg(test)]
mod bench;
mod billing;
mod botlogin_members;
mod client_state;
mod community;
mod keep_nick;
mod live;
mod marks;
mod member_harvest;
mod member_lists;
mod member_search;
mod new_servers;
mod own_in_servers;
pub mod own_people;
mod publisher;
mod quests;
mod read_acks;
mod session;
mod stream_openings;
mod tracker;
mod unnamed;
mod voice_join;

pub(crate) use auto_delete::Waiting as AutoDeleteWaiting;
pub use auto_delete::{
    arm_timed, arm_timed_for, disarm_timed, disarm_timed_for, set_auto_delete,
    set_edit_before_delete,
};
pub use client_state::ClientState;
pub use keep_nick::set_keep_nickname;
pub use new_servers::{NewServerSettings, set_new_server_settings};
pub use own_in_servers::{AnotherAccount, OwnCount, OwnDone, StillIndexing};
pub use publisher::set_window_hidden;

use member_lists::MemberLists;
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

/// Someone a search for people found: a friend, someone known already, or
/// a member of a server in common.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundPerson {
    pub id: String,
    pub name: String,
    pub username: Option<String>,
    pub avatar: String,
    pub friend: bool,
    /// A server they share with this account, by name, where the search
    /// found them.
    pub server: Option<String>,
    /// The server tag they wear beside their name.
    pub tag: Option<crate::message::Tag>,
}

/// A page of a channel's list of threads, in the order Discord gave it:
/// each has [`ready::Channel::thread`], and its access set, and those this
/// account may not see are left out.
#[derive(Debug, Default)]
pub struct ThreadPage {
    pub threads: Vec<ready::Channel>,
    /// Discord has more after these.
    pub more: bool,
    /// In a forum, each post's first message, by post, as its card shows
    /// it; none where it was deleted.
    pub starters: Starters,
}

/// Forum posts' first messages, by post id; none for one deleted.
pub type Starters = Vec<(String, Option<forum::Starter>)>;

/// Someone who reacted to a message, as a list of them shows them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reactor {
    pub id: String,
    /// Their name where the message is: a server nickname, a display name
    /// or a username.
    pub name: String,
    pub username: String,
    pub avatar: String,
    /// It's this account.
    pub me: bool,
}

/// Messages a search found: one page, and how many it found in all.
#[derive(Debug, Default)]
pub struct Found {
    pub total: u32,
    pub messages: Vec<Message>,
    /// Discord is still indexing older messages, so it may find more
    /// later: its `doing_deep_historical_index`.
    pub indexing_older: bool,
    /// The words it was asked to find, its `content`.
    pub words: String,
    /// The threads its messages are in, as Discord sends them with it: each
    /// one's id, name and channel.
    pub threads: Vec<(String, String, Option<String>)>,
}

/// What a search came to: messages, or Discord still indexing what it
/// searches after the client would have stopped asking.
#[derive(Debug)]
pub enum Searched {
    Found(Found),
    Indexing,
}

/// How many times a search asks again while Discord indexes what it
/// searches, as its client does, and how long it waits when Discord
/// doesn't say; and the longest it waits for one try whatever Discord says.
const SEARCH_ATTEMPTS: u32 = 5;
const SEARCH_RETRY: Duration = Duration::from_secs(5);
const SEARCH_RETRY_MOST: Duration = Duration::from_secs(60);

/// What [`Discord::delete_own_messages`] has done so far: the messages it
/// deleted, and those it found but Discord wouldn't delete.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Purged {
    pub deleted: u32,
    pub skipped: u32,
}

/// What one run of [`Discord::purge_kind`] did: what it deleted and
/// skipped, the newest message it read (the next run reads only those
/// after it), and whether it read all it was to read rather than stopping
/// early.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KindPurged {
    pub done: Purged,
    pub newest: Option<String>,
    pub whole: bool,
}

/// The pause [`Discord::delete_own_messages`] takes after each deletion,
/// beyond any wait Discord's limits ask for; the wait after a 429 or a
/// failure of Discord's own; and how many of those, or of Discord's
/// "still indexing", it takes in a row before giving up.
const PURGE_GAP: Duration = Duration::from_millis(250);
const PURGE_BACKOFF: Duration = Duration::from_secs(5);
const PURGE_PATIENCE: u32 = 12;

/// How far apart Delete all DMs' requests go, over all its chats: 40 a
/// second of the 50 Discord allows an account on all routes together, the
/// rest being the window's. Each chat's own limits come on top.
const WIPE_PACE: Duration = Duration::from_millis(25);

/// Waits for the turn of Delete all DMs' next request, and first, until
/// `stop`, while Discord refused many lately: with a few more, BACKCORD
/// would stop every request, the window's too.
async fn wipe_turn(api: &Api, stop: &std::sync::atomic::AtomicBool) {
    while api.often_refused() && !stop.load(std::sync::atomic::Ordering::Relaxed) {
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    static NEXT: Mutex<Option<Instant>> = Mutex::new(None);
    let at = {
        let mut next = NEXT.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let now = Instant::now();
        let at = next.map_or(now, |next| next.max(now));
        *next = Some(at + WIPE_PACE);
        at
    };
    tokio::time::sleep_until(at.into()).await;
}

/// A message a search for this account's own found.
struct OwnHit {
    id: u64,
    channel: String,
    author: String,
    kind: u64,
}

/// The messages of a page of search results: each group's hit, or its
/// only message.
fn own_hits(page: &Value) -> Vec<OwnHit> {
    page["messages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|group| {
            let found = group.as_array()?;
            let message = found
                .iter()
                .find(|message| message["hit"] == true)
                .or_else(|| found.first())?;
            Some(OwnHit {
                id: message["id"].as_str()?.parse().ok()?,
                channel: message["channel_id"].as_str()?.to_owned(),
                author: message["author"]["id"].as_str()?.to_owned(),
                kind: message["type"].as_u64().unwrap_or_default(),
            })
        })
        .collect()
}

/// Whether a request failed for now only: Discord limited it, after
/// [`crate::api`] tried again, or failed on its side.
fn slowed(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<crate::api::Refused>()
        .is_some_and(|refused| refused.rate_limited() || refused.0.is_server_error())
        || error.to_string().contains("slow down")
}

/// How long a purge waits after `error` before it asks again: all Discord
/// asked for, and at least [`PURGE_BACKOFF`].
fn purge_wait(error: &anyhow::Error) -> Duration {
    crate::api::slow_down(error)
        .unwrap_or_default()
        .max(PURGE_BACKOFF)
}

/// How long a purge waits for Discord to index messages: all it asked for,
/// `seconds`, and one more for the fraction cut off them.
fn indexing_wait(seconds: Option<u64>) -> Duration {
    seconds
        .filter(|seconds| *seconds > 0)
        .map_or(SEARCH_RETRY, |seconds| {
            Duration::from_secs(seconds.saturating_add(1))
        })
}

/// Waits `wait`, however long, or until `stop`.
async fn purge_pause(wait: Duration, stop: &std::sync::atomic::AtomicBool) {
    let mut left = wait;
    while !left.is_zero() && !stop.load(std::sync::atomic::Ordering::Relaxed) {
        let step = left.min(PURGE_GAP);
        tokio::time::sleep(step).await;
        left = left.saturating_sub(step);
    }
}

/// What came of asking to delete one message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Purge {
    Deleted,
    /// It was gone already.
    Gone,
    /// Discord won't delete it, nor, with `channel_too`, any other in its
    /// channel: an archived thread, or one no longer open to this account.
    Refused {
        channel_too: bool,
    },
    /// The purge was stopped first.
    Stopped,
}

/// What Discord's no to one deletion means; none when it's not about that
/// message.
fn purge_refusal(error: &anyhow::Error) -> Option<Purge> {
    if !refused_here(error) {
        return None;
    }
    if error
        .downcast_ref::<crate::api::Refused>()
        .is_some_and(crate::api::Refused::gone)
    {
        return Some(Purge::Gone);
    }
    // "Missing Access", "Missing Permissions" and "Thread is archived".
    let channel_too = matches!(crate::api::code(error), Some(50001 | 50013 | 50083));
    Some(Purge::Refused { channel_too })
}

/// Whether Discord refused one deletion for that message alone: a system
/// message, one in an archived thread or a channel no longer open to this
/// account.
fn refused_here(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<crate::api::Refused>()
        .is_some_and(|refused| {
            refused.0.is_client_error() && !refused.rate_limited() && refused.0.as_u16() != 401
        })
}

/// What a failed request means to a job that goes through many chats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setback {
    /// Discord refused this chat: the job goes on to the next.
    Chat,
    /// Discord wants the account verified first: the job ends.
    Account,
    /// Discord failed on its side: the same again, later, and if it goes on,
    /// it may be this chat alone.
    Server,
    /// No connection, Discord's limits, or a login refused, which may be by
    /// mistake (`api::login_refused`): the same again, later.
    Later,
}

pub fn setback(error: &anyhow::Error) -> Setback {
    match error
        .downcast_ref::<crate::api::DiscordError>()
        .map(|error| error.code)
    {
        // "You need to verify your account" and "You are opening direct
        // messages too fast".
        Some(40002) => return Setback::Account,
        Some(40003) => return Setback::Later,
        _ => {}
    }
    match error.downcast_ref::<crate::api::Refused>() {
        Some(refused) if refused.0.is_server_error() => Setback::Server,
        Some(refused) if refused.0.as_u16() == 401 || refused.rate_limited() => Setback::Later,
        Some(_) => Setback::Chat,
        None => Setback::Later,
    }
}

/// What a search's text is checked against: see [`Service::search_query`].
/// Without `people`, it notes who's named and takes them all, to look them
/// up before reading the text again.
struct Lookup {
    server: bool,
    channels: Vec<(String, String)>,
    me: Option<String>,
    people: Option<HashMap<search::Who, Option<String>>>,
    asked: std::cell::RefCell<Vec<search::Who>>,
}

impl search::Context for Lookup {
    fn has_channels(&self) -> bool {
        self.server
    }

    fn channels_named(&self, name: &str) -> Vec<String> {
        self.channels
            .iter()
            .filter(|(known, _)| known == name)
            .map(|(_, id)| id.clone())
            .collect()
    }

    fn person(&self, who: &search::Who) -> Option<String> {
        if *who == search::Who::Me {
            return self.me.clone();
        }
        match &self.people {
            Some(people) => people.get(who).cloned().flatten(),
            None => {
                let mut asked = self.asked.borrow_mut();
                if !asked.contains(who) {
                    asked.push(who.clone());
                }
                Some(String::new())
            }
        }
    }
}

/// The longest a search waits in all while Discord indexes what it
/// searches, asking again as often as Discord says.
const SEARCH_PATIENCE: Duration = Duration::from_secs(30);

/// How long to wait before searching again, as Discord's answer that it's
/// still indexing asks, or `None` once that would wait past
/// [`SEARCH_PATIENCE`] in all.
fn index_wait(answer: &Value, waited: &mut Duration) -> Option<Duration> {
    let wait = answer["retry_after"].as_f64().unwrap_or(1.0);
    let wait = crate::limits::sent_seconds(wait, Duration::from_millis(500), SEARCH_PATIENCE);
    *waited += wait;
    (*waited <= SEARCH_PATIENCE).then_some(wait)
}
/// How many minutes of quiet archive a thread, unless its channel says.
const DEFAULT_ARCHIVE: u16 = 4320;
/// Discord's answer to a search of a DM it hasn't indexed yet.
const INDEX_NOT_READY: u64 = 110000;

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
    /// A server's settings changed, as GUILD_UPDATE gives them, for its
    /// settings' pages while they're open.
    ServerSettings {
        guild: String,
        settings: Box<server_settings::GuildSettings>,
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
    /// The server list's order and folders, as this session set them.
    ServerList(Vec<settings::Folder>),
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

/// A server's webhook, as Discord's Integrations lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Webhook {
    pub id: String,
    pub name: String,
    /// The channel it posts in.
    pub channel: String,
    /// 1 for an incoming webhook, 2 for a followed channel's, 3 for an
    /// app's.
    pub kind: u8,
    /// The link that posts with it, for an incoming one.
    pub url: Option<String>,
    /// Its avatar's address, or the default one Discord gives it.
    pub avatar: String,
    /// Who made it, by the name Discord shows.
    pub creator: Option<String>,
    /// When it was made, in Unix milliseconds, from its id.
    pub created_ms: u64,
    /// A followed channel's: the server and the announcement channel it
    /// brings posts from, by name.
    pub source_guild: Option<String>,
    pub source_channel: Option<String>,
}

impl Webhook {
    fn of(hook: &Value) -> Option<Self> {
        let id = hook["id"].as_str()?.to_owned();
        let url = hook["url"].as_str().map(str::to_owned).or_else(|| {
            hook["token"]
                .as_str()
                .map(|token| format!("https://discord.com/api/webhooks/{id}/{token}"))
        });
        let user = &hook["user"];
        Some(Self {
            created_ms: id
                .parse::<u64>()
                .map(|id| (id >> 22) + 1_420_070_400_000)
                .unwrap_or_default(),
            name: hook["name"].as_str().unwrap_or_default().to_owned(),
            channel: hook["channel_id"].as_str().unwrap_or_default().to_owned(),
            kind: hook["type"]
                .as_u64()
                .and_then(|kind| u8::try_from(kind).ok())
                .unwrap_or(1),
            url,
            avatar: ready::avatar(&id, hook["avatar"].as_str()),
            creator: user["global_name"]
                .as_str()
                .or_else(|| user["username"].as_str())
                .map(str::to_owned),
            source_guild: hook["source_guild"]["name"].as_str().map(str::to_owned),
            source_channel: hook["source_channel"]["name"].as_str().map(str::to_owned),
            id,
        })
    }
}

/// An application to join a server, as Review Applications lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct JoinRequest {
    pub id: String,
    pub user_id: String,
    /// The name Discord shows for them.
    pub user: String,
    pub username: String,
    /// Their avatar's address.
    pub avatar: String,
    /// When they applied, in Unix milliseconds.
    pub created_ms: u64,
    /// Their answers to the server's questions: each question and answer.
    pub answers: Vec<(String, String)>,
    pub rejection_reason: Option<String>,
    /// When it was approved or rejected, in Unix milliseconds, 0 while it
    /// waits, and by whom.
    pub reviewed_ms: u64,
    pub reviewed_by: Option<String>,
}

impl JoinRequest {
    pub(crate) fn of(request: &Value) -> Option<Self> {
        let user = &request["user"];
        let answers = request["form_responses"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|field| {
                let label = field["label"].as_str()?.to_owned();
                let answer = match &field["response"] {
                    Value::String(text) => text.clone(),
                    Value::Number(index) => {
                        let index = usize::try_from(index.as_u64()?).ok()?;
                        field["choices"][index].as_str()?.to_owned()
                    }
                    _ => return None,
                };
                Some((label, answer))
            })
            .collect();
        let user_id = request["user_id"]
            .as_str()
            .or_else(|| user["id"].as_str())?;
        // The review is a snowflake of when it was, or a date.
        let reviewed_ms = request["actioned_at"].as_str().and_then(|at| {
            at.parse::<u64>()
                .ok()
                .map(|id| (id >> 22) + 1_420_070_400_000)
                .or_else(|| crate::message::iso_ms(at))
        });
        let reviewer = &request["actioned_by_user"];
        Some(Self {
            id: request["id"].as_str()?.to_owned(),
            user_id: user_id.to_owned(),
            username: user["username"].as_str().unwrap_or_default().to_owned(),
            avatar: crate::ready::avatar(user_id, user["avatar"].as_str()),
            user: user["global_name"]
                .as_str()
                .or_else(|| user["username"].as_str())
                .unwrap_or_default()
                .to_owned(),
            created_ms: request["created_at"]
                .as_str()
                .and_then(crate::message::iso_ms)
                .unwrap_or_default(),
            answers,
            rejection_reason: request["rejection_reason"].as_str().map(str::to_owned),
            reviewed_ms: reviewed_ms.unwrap_or_default(),
            reviewed_by: reviewer["global_name"]
                .as_str()
                .or_else(|| reviewer["username"].as_str())
                .map(str::to_owned),
        })
    }
}

/// A server's soundboard sound, as its settings' Soundboard lists it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GuildSound {
    pub id: String,
    pub name: String,
    /// How loud it plays, from 0 to 1.
    pub volume: f32,
    /// Its emoji: a custom one's id and name, or a Unicode one's name.
    pub emoji_id: Option<String>,
    pub emoji_name: Option<String>,
    /// Who added it: their id, and as a user when Discord says.
    pub user_id: Option<String>,
    pub user: Option<crate::server_settings::BannedUser>,
}

impl GuildSound {
    fn of(sound: &Value) -> Option<Self> {
        let parsed = crate::soundboard::parse(sound)?;
        let user = &sound["user"];
        Some(Self {
            id: parsed.id,
            name: parsed.name,
            volume: parsed.volume,
            emoji_id: parsed.emoji_id,
            emoji_name: parsed.emoji_name,
            user_id: sound["user_id"]
                .as_str()
                .or_else(|| user["id"].as_str())
                .map(str::to_owned),
            user: crate::server_settings::parse_banned_user(user),
        })
    }
}

/// What a channel's dialog edits; see [`Discord::channel_settings`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChannelSettings {
    pub name: String,
    pub topic: String,
    pub slowmode: u32,
    pub nsfw: bool,
    /// Its `type`: 0 for text, 5 for announcement, 2 for voice and so on.
    pub kind: u8,
    /// A voice channel's: how many people it takes, 0 for no limit; its
    /// bitrate in bits per second; its `rtc_region`, none for Automatic;
    /// and its `video_quality_mode`, 1 for Auto or 2 for 720p.
    pub user_limit: u32,
    pub bitrate: u32,
    pub region: Option<String>,
    pub video_quality: u8,
    /// `default_auto_archive_duration`, in minutes; 0 without one.
    pub archive_after: u32,
    /// Its `flags`, sent whole when one changes.
    pub flags: u64,
    /// What a forum chooses for its posts; none for another channel.
    pub forum: Option<crate::forum::Defaults>,
}

/// A voice region a voice channel's Region Override may name, from
/// `GET /guilds/{id}/regions`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VoiceRegion {
    pub id: String,
    pub name: String,
}

impl ChannelSettings {
    fn of(channel: &Value) -> Self {
        Self {
            name: channel["name"].as_str().unwrap_or_default().to_owned(),
            topic: channel["topic"].as_str().unwrap_or_default().to_owned(),
            slowmode: channel["rate_limit_per_user"]
                .as_u64()
                .and_then(|seconds| u32::try_from(seconds).ok())
                .unwrap_or_default(),
            nsfw: channel["nsfw"].as_bool().unwrap_or(false),
            kind: channel["type"]
                .as_u64()
                .and_then(|kind| u8::try_from(kind).ok())
                .unwrap_or_default(),
            user_limit: channel["user_limit"]
                .as_u64()
                .and_then(|limit| u32::try_from(limit).ok())
                .unwrap_or_default(),
            bitrate: channel["bitrate"]
                .as_u64()
                .and_then(|bitrate| u32::try_from(bitrate).ok())
                .unwrap_or_default(),
            region: channel["rtc_region"].as_str().map(str::to_owned),
            // Discord leaves it out, or null, for Auto.
            video_quality: channel["video_quality_mode"]
                .as_u64()
                .and_then(|mode| u8::try_from(mode).ok())
                .unwrap_or(1),
            archive_after: channel["default_auto_archive_duration"]
                .as_u64()
                .and_then(|minutes| u32::try_from(minutes).ok())
                .unwrap_or_default(),
            flags: channel["flags"].as_u64().unwrap_or_default(),
            forum: crate::forum::Defaults::of(channel),
        }
    }

    /// The body of `PATCH /channels/{id}` that changes `was` into this,
    /// as Discord's client sends it: only the fields that changed.
    fn changes(&self, was: &Self) -> Value {
        let mut body = json!({});
        if self.name != was.name {
            body["name"] = json!(self.name);
        }
        if self.topic != was.topic {
            body["topic"] = json!(self.topic);
        }
        if self.slowmode != was.slowmode {
            body["rate_limit_per_user"] = json!(self.slowmode);
        }
        if self.nsfw != was.nsfw {
            body["nsfw"] = json!(self.nsfw);
        }
        if self.kind != was.kind {
            body["type"] = json!(self.kind);
        }
        if self.user_limit != was.user_limit {
            body["user_limit"] = json!(self.user_limit);
        }
        if self.bitrate != was.bitrate {
            body["bitrate"] = json!(self.bitrate);
        }
        if self.region != was.region {
            body["rtc_region"] = json!(self.region);
        }
        if self.video_quality != was.video_quality {
            body["video_quality_mode"] = json!(self.video_quality);
        }
        // None of its own stays none until one is chosen.
        if self.archive_after != was.archive_after && self.archive_after != 0 {
            body["default_auto_archive_duration"] = json!(self.archive_after);
        }
        if self.flags != was.flags {
            body["flags"] = json!(self.flags);
        }
        if let (Some(forum), Some(was)) = (&self.forum, &was.forum) {
            forum.changes(was, &mut body);
        }
        body
    }
}

/// A handle to the connection. It ends when every handle is dropped.
/// Where the Activity panel's feed last left off.
#[derive(Default)]
struct FeedPlace {
    /// What the next request sends.
    token: Option<String>,
    /// How long after Discord says it's stale to ask again.
    stale_after_ms: Option<u64>,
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
    /// The command indexes fetched, until Discord says they changed; see
    /// [`Self::command_index`].
    commands: commands::Kept,
    /// The newest autocomplete, the only one whose answer is wanted.
    autocompletes: interactions::Autocompletes,
    /// Changes to the status settings on their way; see
    /// [`Self::change_status_settings`].
    status_writes: Arc<StatusWrites>,
    /// What's asked of the linked Spotify's player; see [`Self::spotify`].
    spotify_controls: tokio::sync::broadcast::Sender<crate::SpotifyControl>,
    /// Listen Along asks, see [`Self::listen_along`].
    spotify_along: tokio::sync::broadcast::Sender<Arc<crate::spotify::Along>>,
    /// The game detection finds running, while sharing the game is on; see
    /// [`Self::detected_game`].
    detected: watch::Receiver<Option<Arc<Value>>>,
    /// The people mentioned with no name known; see [`Self::ask_unnamed`].
    unnamed: Arc<Mutex<unnamed::Unnamed>>,
}

/// This account's changes to the settings' `status` on their way.
#[derive(Default)]
struct StatusWrites {
    pending: std::sync::Mutex<PendingStatus>,
    /// Held through each PATCH, so they go one at a time.
    sending: tokio::sync::Mutex<()>,
}

#[derive(Default)]
struct PendingStatus {
    /// `status` with this session's changes, and the snapshot's it started
    /// from: once Discord sends other settings, changes start from those.
    status: Option<Vec<u8>>,
    seen: Option<Arc<[u8]>>,
    /// What the last PATCH that went through carried.
    sent: Option<Vec<u8>>,
    /// Changes made and not yet sent or refused.
    writing: usize,
}

impl StatusWrites {
    fn lock(&self) -> std::sync::MutexGuard<'_, PendingStatus> {
        self.pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Discord allows starting 10 new DMs with people in 10 minutes, and treats
/// many more as spam; BACKCORD keeps a margin.
const NEW_DMS: usize = 8;
const NEW_DM_SPAN: Duration = Duration::from_secs(10 * 60);

/// The most profile effects kept: a few cards' worth.
const EFFECTS: usize = 8;

/// A profile fetched lately, for a user in a server.
struct Kept {
    user: String,
    guild: String,
    at: Instant,
    /// Whether [`Discord::badge_levels`] asked for its badges' levels.
    levels_asked: bool,
    /// How they showed when it was fetched: once USER_UPDATE,
    /// GUILD_MEMBER_UPDATE, a presence or a message changes any of it, it's
    /// fetched again, with the rest of what they changed in their profile.
    member: Face,
    /// Whether [`Discord::changed_profiles`] told of it no longer being so.
    told: bool,
    profile: Profile,
}

/// How a user shows, as the gateway keeps it up to date: their server
/// nickname, avatar, display name, server tag, decoration, nameplate and
/// name style. Their bio, banner and theme come with no event, so only a
/// profile's age tells of those; this account's own do, as `own_changes`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Face {
    nick: Option<String>,
    avatar: String,
    name: Option<String>,
    decoration: Option<u64>,
    plate: Option<crate::collectibles::Plate>,
    style: Option<crate::collectibles::Style>,
    tag: Option<crate::message::Tag>,
    own_changes: u64,
}

impl Face {
    fn of(names: &Names, guild: &str, user: &str, own: bool) -> Self {
        let place = server(guild);
        Self {
            nick: names.nickname(guild, user).map(str::to_owned),
            avatar: names.avatar(place, user),
            name: names.user_name(user).map(str::to_owned),
            decoration: names.decoration_sku(place, user),
            plate: names.plate(place, user),
            style: names.style(place, user),
            tag: names.server_tag(user).cloned(),
            own_changes: if own { names.own_changes() } else { 0 },
        }
    }
}

/// A server's profile fetched lately for a server tag's card, or none for one
/// Discord keeps private.
struct KeptServer {
    guild: String,
    at: Instant,
    profile: Option<guild::Profile>,
}

/// Live events a slow receiver may fall behind by before it misses some and
/// loads its channel again; a busy server's burst stays well inside it.
const LIVE_BACKLOG: usize = 1024;
/// A profile opened again after this long is fetched again, the kept one
/// showing meanwhile; Discord limits how often.
const PROFILE_AGE: Duration = Duration::from_secs(60);
const PROFILES: usize = 32;
/// A server tag's card asks again after this long, as Discord's client does.
const TAG_SERVER_AGE: Duration = Duration::from_secs(60);
/// Discord's code for a server's profile it shows only to its members.
const MISSING_ACCESS: u64 = 50001;

/// How many users' notes are kept before they're read afresh.
const NOTES: usize = 256;

type Notes = Arc<Mutex<HashMap<String, String>>>;

/// Profile frames' layers by SKU, as [`Discord::kept_frame`] gives them.
type Frames = Arc<Mutex<HashMap<String, Option<Arc<[profile::FrameLayer]>>>>>;

/// Keeps a note this account has on `user`.
fn keep_note(notes: &Notes, user: &str, note: &str) {
    let mut notes = notes
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if notes.len() >= NOTES && !notes.contains_key(user) {
        notes.clear();
    }
    notes.insert(user.to_owned(), note.to_owned());
}

/// What's told of a download as it comes: its bytes so far, and how many
/// there are in all when the server said.
type Coming<'a> = dyn FnMut(&[u8], Option<u64>) + Send + 'a;

impl Discord {
    /// Connects on the current Tokio runtime and keeps reconnecting until
    /// Discord rejects the token.
    pub fn start(token: String) -> Result<Self> {
        crate::botlogin::started(&token);
        let runtime = tokio::runtime::Handle::current();
        // The HTTP client beside reading the saved account, which neither
        // needs of the other: both are most of what a start, or a switch to
        // another account, waits for. As BACKCORD opens, the client also
        // waits for the window to say how it connects.
        let (api, loaded) = std::thread::scope(|threads| {
            let api = threads.spawn(|| {
                let _runtime = runtime.enter();
                crate::net::wait_released();
                Api::new(token.clone())
            });
            // What this account's last login left here is this one's.
            crate::token::claim(None, &token);
            // The account as last seen shows while BACKCORD connects.
            let key = crate::token::cache_key()
                .inspect_err(|error| tracing::warn!(%error, "Discord's files won't be kept"))
                .ok();
            let loaded = cache::load(&token, key);
            // Small files, before anything asks: the open channel's messages
            // are asked for while the session still connects, and every
            // request says the client's build.
            if let Some(kept) = cache::build_number() {
                crate::client::recall_build_number(kept);
            }
            if let Some(kept) = cache::desktop_version() {
                crate::client::recall_desktop_version(&kept);
            }
            if let Some(kept) = cache::native_build_number() {
                crate::client::recall_native_build_number(kept);
            }
            let api = api
                .join()
                .unwrap_or_else(|panicked| std::panic::resume_unwind(panicked));
            (api, loaded)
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
        ));
        let kept_commands = commands::Kept::watching(live.subscribe());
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
            commands: kept_commands,
            autocompletes: interactions::Autocompletes::default(),
            status_writes: Arc::default(),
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

    /// The apps' commands for a channel: its server's index, or the DM
    /// with a bot's, merged with this account's own. Discord's client asks
    /// for no other DM's or group DM's. Each index is fetched when first
    /// asked for, which the person typing `/` or opening a menu with Apps
    /// does, and kept until Discord's client would count it out of date
    /// ([`commands::Stale`]). A DM's that can't be had leaves the account's
    /// own.
    pub async fn command_index(
        &self,
        guild: Option<&str>,
        channel: &str,
    ) -> Result<Arc<commands::CommandIndex>> {
        let fetch = |resource: String| async move { self.api.command_index(&resource).await };
        let place = match guild {
            Some(guild) => {
                let owner = commands::Owner::Guild(guild.to_owned());
                Some(self.commands.get(owner, None, fetch).await?)
            }
            None => match self.dm_bot(channel) {
                Some(bot) => {
                    let owner = commands::Owner::Channel(channel.to_owned());
                    self.commands
                        .get(owner, Some(&bot), fetch)
                        .await
                        .inspect_err(|error| tracing::debug!(%error, "no command index for a DM"))
                        .ok()
                }
                None => None,
            },
        };
        let own = self
            .commands
            .get(commands::Owner::User, None, fetch)
            .await?;
        Ok(match place {
            // The account's own come first: a command in both is theirs,
            // as Discord's client takes it.
            Some(place) => Arc::new(own.merged(&place)),
            None => own,
        })
    }

    /// The bot a one-to-one DM is with, if it's with one.
    fn dm_bot(&self, channel: &str) -> Option<String> {
        let person = self
            .snapshots
            .borrow()
            .conversations
            .iter()
            .find(|dm| dm.id == channel && !dm.group)?
            .person
            .clone()?;
        self.read_names().is_bot(&person).then_some(person)
    }

    /// A server pointed at, not on screen: Discord is asked to send its
    /// calls' comings and goings live, as for one opened, which a large
    /// server otherwise only sums up now and then.
    pub fn peek(&self, guild: &str) {
        let _ = self.requests.send(Request::Peek {
            guild: guild.into(),
        });
    }

    /// The servers with a chat window open, in place of those given before:
    /// Discord is asked to send their messages for as long as they are, which
    /// a large server otherwise sends only to who has it on screen.
    pub fn hear(&self, guilds: Vec<String>) {
        let _ = self.requests.send(Request::Hear { guilds });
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

    /// Marks a channel read in BACKCORD, and on Discord too with `sync`.
    pub fn mark_read(&self, guild: &str, channel: &str, sync: bool) {
        let _ = self.requests.send(Request::MarkRead {
            guild: guild.into(),
            channel: channel.into(),
            sync,
        });
    }

    /// Marks a channel unread in BACKCORD after the message `last`, with
    /// `mentions` of those after it calling on this account, and on Discord
    /// too with `sync`, as Mark Unread in Discord's client does.
    pub fn mark_unread(&self, channel: &str, last: u64, mentions: u64, sync: bool) {
        let _ = self.requests.send(Request::MarkUnread {
            channel: channel.into(),
            last,
            mentions,
            sync,
        });
    }

    /// A page of a channel's messages.
    pub async fn history(&self, guild: &str, channel: &str, span: Span<'_>) -> Result<Page> {
        let around = match span {
            Span::Around(id) => id.parse::<u64>().ok(),
            _ => None,
        };
        // As many as were asked for, Better Backreading's count or the usual.
        let page = api::page();
        let values = self.api.messages(channel, span).await?;
        // The open channel shows them again once their authors arrive.
        let (mut messages, _) = self.learn(guild, &values, false);
        messages.sort_by_key(Message::order);
        let ids = || {
            values
                .iter()
                .filter_map(|value| value["id"].as_str()?.parse::<u64>().ok())
        };
        // Discord sends up to half a page from before the snowflake and
        // half from it on. Its client takes fewer than that before it, less
        // one, as the channel's start, and fewer from it on as its newest.
        let (full, newest) = match around {
            Some(around) => {
                let before = ids().filter(|&id| id < around).count();
                (
                    before + 1 >= page.div_ceil(2),
                    values.len() - before < page / 2,
                )
            }
            None => (values.len() >= page, false),
        };
        Ok(Page {
            messages,
            oldest: ids().min(),
            full,
            newest,
        })
    }

    /// The quote of the message `id` a reply answers, learning its author,
    /// or none once it's gone.
    pub async fn original(&self, guild: &str, channel: &str, id: &str) -> Result<Option<Reply>> {
        let Some(original) = self.api.message(channel, id).await? else {
            return Ok(None);
        };
        self.learn(guild, std::slice::from_ref(&original), false);
        Ok(Some(Reply::of(&original)))
    }

    /// The message `id` of a server's channel, or with [`PRIVATE`] a DM,
    /// which a message links to, learning its author; none once it's gone.
    /// Discord refuses one in a channel this account can't read.
    pub async fn linked_message(
        &self,
        guild: &str,
        channel: &str,
        id: &str,
    ) -> Result<Option<Message>> {
        let Some(linked) = self.api.message(channel, id).await? else {
            return Ok(None);
        };
        Ok(self
            .learn_authors(guild, std::slice::from_ref(&linked))
            .await
            .pop())
    }

    /// Messages from a server's channel, or with [`PRIVATE`] a DM, learning
    /// their authors. Messages fetched over HTTP carry no server profiles,
    /// so the nicknames, server avatars and roles of authors not known yet
    /// are asked for; they arrive as [`Live::Names`], and with `wait` the
    /// receiver returned, if any, hears when.
    fn learn(
        &self,
        guild: &str,
        values: &[serde_json::Value],
        wait: bool,
    ) -> (Vec<Message>, Option<oneshot::Receiver<Vec<String>>>) {
        let server = server(guild);
        let mut unknown = HashSet::new();
        {
            let mut names = self.write_names();
            for value in values {
                names.learn_message(server, value);
                if let (Some(guild), Some(author)) = (server, value["author"]["id"].as_str())
                    && !names.knows_member(guild, author)
                {
                    unknown.insert(author.to_owned());
                }
            }
        }
        let mut arrived = None;
        if !unknown.is_empty() {
            let reply = wait.then(|| {
                let (reply, receiver) = oneshot::channel();
                arrived = Some(receiver);
                reply
            });
            let _ = self.requests.send(Request::Members {
                guild: guild.into(),
                users: unknown.into_iter().collect(),
                reply,
            });
        }
        (values.iter().filter_map(message::parse).collect(), arrived)
    }

    /// [`Self::learn`], waiting a while for the authors' server profiles,
    /// for messages shown once rather than kept up to date.
    async fn learn_authors(&self, guild: &str, values: &[serde_json::Value]) -> Vec<Message> {
        let (messages, arrived) = self.learn(guild, values, true);
        if let Some(arrived) = arrived {
            let _ = tokio::time::timeout(SEARCH_TIMEOUT, arrived).await;
        }
        messages
    }

    /// Who reacted to the message `id` with `emoji`, in the API's form: up
    /// to `limit`, by user id, after the user `after`, named as
    /// [`Self::people`] names them.
    pub async fn reactors(
        &self,
        guild: &str,
        channel: &str,
        id: &str,
        emoji: &str,
        after: Option<&str>,
        limit: u32,
    ) -> Result<Vec<Reactor>> {
        let users = self
            .api
            .reactors(channel, id, emoji, false, after, limit)
            .await?;
        Ok(self.people(guild, &users).await)
    }

    /// Who gave the message `id` a super reaction with `emoji`, as
    /// [`Self::reactors`] lists who reacted.
    pub async fn super_reactors(
        &self,
        guild: &str,
        channel: &str,
        id: &str,
        emoji: &str,
        after: Option<&str>,
        limit: u32,
    ) -> Result<Vec<Reactor>> {
        let users = self
            .api
            .reactors(channel, id, emoji, true, after, limit)
            .await?;
        Ok(self.people(guild, &users).await)
    }

    /// Who voted for `answer` of the poll of the message `id`, as
    /// [`Self::reactors`] lists who reacted.
    pub async fn voters(
        &self,
        guild: &str,
        channel: &str,
        id: &str,
        answer: u64,
        after: Option<&str>,
        limit: u32,
    ) -> Result<Vec<Reactor>> {
        let users = self.api.voters(channel, id, answer, after, limit).await?;
        Ok(self.people(guild, &users).await)
    }

    /// Votes for `answers` of a message's poll; none takes the vote back.
    pub async fn vote(&self, channel: &str, id: &str, answers: &[u64]) -> Result<()> {
        self.api.vote(channel, id, answers).await
    }

    /// Uses a bot's message component or submits its form in this gateway
    /// session, as the person just did. Discord takes the request at once
    /// and tells the app's answer over the gateway, as
    /// [`Live::InteractionSuccess`], [`Live::InteractionFailure`] or
    /// [`Live::InteractionModal`]; this waits for it, up to
    /// [`interactions::UNANSWERED`], and says whether it came. It is never
    /// sent again.
    pub async fn interact(&self, interaction: &interactions::Interaction) -> Result<bool> {
        self.interact_with_files(interaction, Vec::new()).await
    }

    /// Runs an app's command as the person just sent it, with the contents
    /// of its files, in the order its `files` names them, uploaded first
    /// as Discord's client does. Like [`Self::interact`], this waits for
    /// the app's answer; the answer's message then comes as any other,
    /// naming the [`Live::InteractionCreated`] id in its
    /// `interaction_metadata`.
    pub async fn run_command(
        &self,
        run: interactions::CommandUse,
        files: Vec<Vec<u8>>,
    ) -> Result<bool> {
        if files.len() != run.files.len() {
            bail!("BACKCORD lost a file of this command. Choose it again.");
        }
        let files = run.files.iter().cloned().zip(files).collect();
        self.interact_with_files(&interactions::Interaction::Command(run), files)
            .await
    }

    /// Where Auto-bump's `/bump` goes from `channel`: its server, which
    /// this account must see it in, and DISBOARD's `/bump` there, which it
    /// must be allowed to use; or why it can't go, as [`auto_bump::Outcome`].
    pub async fn bump_target(
        &self,
        channel: &str,
    ) -> std::result::Result<auto_bump::Target, auto_bump::Outcome> {
        use auto_bump::Outcome;
        let snapshot = self.snapshots.borrow().clone();
        if snapshot.status != Status::Online {
            return Err(Outcome::Failed(auto_bump::NOT_CONNECTED.into()));
        }
        let me = snapshot.user_id.as_deref().unwrap_or_default();
        let found = snapshot.servers.iter().find_map(|server| {
            let found = server
                .server
                .channel(channel)
                .filter(|found| found.thread.is_none())?;
            let seen = server.access(found, me, &server.marks.roles) != ready::Access::Hidden;
            seen.then_some((server, found))
        });
        let Some((server, found)) = found else {
            return Err(Outcome::Unusable(auto_bump::NO_CHANNEL));
        };
        let index = self
            .command_index(Some(&server.id), channel)
            .await
            .map_err(|error| Outcome::Failed(error.to_string()))?;
        let Some(command) = index.commands.iter().find(|command| {
            command.application_id == auto_bump::DISBOARD
                && command.name == auto_bump::BUMP
                && command.kind == commands::CHAT_INPUT
        }) else {
            return Err(Outcome::Unusable(auto_bump::NO_DISBOARD));
        };
        let place = commands::Place {
            guild: Some(&server.id),
            channel,
            parent: None,
            recipient: None,
            permissions: server.channel_permissions(found, me, &server.marks.roles),
            roles: &server.marks.roles,
            nsfw: found.nsfw,
        };
        if !index.may_use(command, &place) {
            return Err(Outcome::Unusable(auto_bump::NOT_ALLOWED));
        }
        Ok(auto_bump::Target {
            guild: server.id.clone(),
            command: command.clone(),
        })
    }

    /// Sends DISBOARD's `/bump` in `channel` as this account, as
    /// [`Self::run_command`] runs a command the person sent, and reads
    /// DISBOARD's answer, waiting for it up to [`auto_bump::ANSWER_WAIT`].
    pub async fn bump(&self, channel: &str) -> auto_bump::Outcome {
        use auto_bump::Outcome;
        let target = match self.bump_target(channel).await {
            Ok(target) => target,
            Err(outcome) => return outcome,
        };
        let run = interactions::CommandUse {
            nonce: message::nonce(),
            guild: Some(target.guild),
            channel: channel.to_owned(),
            application: auto_bump::DISBOARD.to_owned(),
            command: Arc::new(target.command.to_json()),
            options: json!([]),
            target: None,
            files: Vec::new(),
        };
        let nonce = run.nonce.clone();
        // Listening before sending, so the answer's message is heard.
        let mut live = self.live.subscribe();
        match self.run_command(run, Vec::new()).await {
            Ok(true) => {}
            Ok(false) => return Outcome::Failed(auto_bump::NO_ANSWER.into()),
            Err(error) => return Outcome::Failed(error.to_string()),
        }
        let answered = async {
            let mut id = None;
            loop {
                match live.recv().await {
                    Ok(Live::InteractionCreated {
                        nonce: created,
                        id: given,
                    }) if created == nonce => id = Some(given),
                    Ok(Live::InteractionFailure {
                        nonce: failed,
                        reason,
                    }) if failed == nonce => {
                        return Outcome::Failed(interactions::failure_reason(reason).into());
                    }
                    Ok(Live::Created(message) | Live::Updated(message))
                        if id.is_some()
                            && message.interaction.as_ref().map(|used| &used.id) == id.as_ref() =>
                    {
                        let text = auto_bump::answer_text(&message);
                        // "Thinking…" first, as a deferred answer: its words
                        // come with an update.
                        if !text.trim().is_empty() {
                            return auto_bump::read(&text);
                        }
                    }
                    Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => {
                        return Outcome::Failed(auto_bump::NOT_CONNECTED.into());
                    }
                }
            }
        };
        tokio::time::timeout(auto_bump::ANSWER_WAIT, answered)
            .await
            .unwrap_or_else(|_| Outcome::Failed(auto_bump::NO_ANSWER.into()))
    }

    /// Submits a bot's form as the person just did, with the contents of
    /// the files its file uploads carry, in the order its `files` names
    /// them, uploaded first. Like [`Self::interact`], this waits for the
    /// app's answer.
    pub async fn submit_form(
        &self,
        form: &interactions::Interaction,
        files: Vec<Vec<u8>>,
    ) -> Result<bool> {
        let interactions::Interaction::Modal { files: names, .. } = form else {
            bail!("Only a form carries files.");
        };
        if files.len() != names.len() {
            bail!("BACKCORD lost a file of this form. Choose it again.");
        }
        let files = names.iter().cloned().zip(files).collect();
        self.interact_with_files(form, files).await
    }

    /// Asks an app for its choices for the option being typed: at once, or
    /// within [`interactions::AUTOCOMPLETE_PAUSE`] of another, once typing
    /// pauses that long, as Discord's client. Only the newest is answered:
    /// this gives `None` for one a newer one replaced, before or after it
    /// was sent, and for one Discord said nothing more of within
    /// [`interactions::UNANSWERED`]. It is never sent again.
    pub async fn autocomplete(&self, run: interactions::CommandUse) -> Result<Option<Value>> {
        let (turn, at_once) = self.autocompletes.start(std::time::Instant::now());
        if !at_once {
            while let Some(due) = self.autocompletes.due()
                && due > std::time::Instant::now()
            {
                tokio::time::sleep_until(due.into()).await;
                if !self.autocompletes.newest(turn) {
                    return Ok(None);
                }
            }
            self.autocompletes.went(turn);
        }
        let session = self.session().await?;
        let mut live = self.live.subscribe();
        let interaction = interactions::Interaction::Autocomplete(run);
        self.api
            .interact(&interaction.body(&session, &[]), false)
            .await?;
        let nonce = interaction.nonce();
        let answered = async {
            loop {
                match live.recv().await {
                    Ok(Live::AutocompleteChoices {
                        nonce: answered,
                        choices,
                    }) if answered == nonce => return Ok(choices),
                    Ok(Live::InteractionFailure {
                        nonce: answered,
                        reason,
                    }) if answered == nonce => {
                        return Err(anyhow!(interactions::failure_reason(reason)));
                    }
                    Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => {
                        std::future::pending::<()>().await;
                    }
                }
            }
        };
        let Ok(choices) = tokio::time::timeout(interactions::UNANSWERED, answered).await else {
            return Ok(None);
        };
        let choices = choices?;
        Ok(self.autocompletes.newest(turn).then_some(choices))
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

    async fn interact_with_files(
        &self,
        interaction: &interactions::Interaction,
        files: Vec<(String, Vec<u8>)>,
    ) -> Result<bool> {
        let session = self.session().await?;
        let uploads = self.upload(interaction.channel(), files, None).await?;
        // Listening before sending, so an answer that comes first is heard.
        let mut live = self.live.subscribe();
        let body = interaction.body(&session, &uploads);
        let sent = self
            .api
            .interact(&body, interaction.again_when_limited())
            .await;
        if sent.is_err() {
            self.discard(&uploads).await;
        }
        sent?;
        let nonce = interaction.nonce();
        let answered = async {
            loop {
                match live.recv().await {
                    Ok(
                        Live::InteractionSuccess { nonce: answered }
                        | Live::InteractionFailure {
                            nonce: answered, ..
                        },
                    ) if answered == nonce => return,
                    Ok(Live::InteractionModal(form) | Live::InteractionPage(form))
                        if form["nonce"] == nonce =>
                    {
                        return;
                    }
                    Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => std::future::pending::<()>().await,
                }
            }
        };
        Ok(tokio::time::timeout(interactions::UNANSWERED, answered)
            .await
            .is_ok())
    }

    /// Closes this account's poll now.
    pub async fn end_poll(&self, channel: &str, id: &str) -> Result<()> {
        self.api.end_poll(channel, id).await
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

    /// A channel's pinned messages, the latest pinned first: a server's
    /// channel, or with [`PRIVATE`] a DM.
    pub async fn pins(&self, guild: &str, channel: &str) -> Result<Vec<Message>> {
        Ok(self.pins_page(guild, channel, None).await?.0)
    }

    /// A page of a channel's pinned messages, as [`Self::pins`] gives the
    /// first: those pinned before `before`, and where the next page starts,
    /// when there is one.
    pub async fn pins_page(
        &self,
        guild: &str,
        channel: &str,
        before: Option<&str>,
    ) -> Result<(Vec<Message>, Option<String>)> {
        let (values, next) = self.api.pins(channel, before).await?;
        Ok((self.learn_authors(guild, &values).await, next))
    }

    /// A page of the messages a search finds, in `sort`'s order, from the
    /// `offset`th: in the DM `channel` with [`PRIVATE`], or across a
    /// server. `text` is what the search box took, filters and all, read as
    /// [`search::Query`] reads it. Discord indexes a DM or a server the
    /// first time it's searched and answers that it is, after which this
    /// calls `indexing` and asks again, as often and as long as Discord's
    /// client does.
    pub async fn search(
        &self,
        guild: &str,
        channel: Option<&str>,
        text: &str,
        sort: search::Sort,
        offset: u32,
        indexing: &(dyn Fn() + Send + Sync),
    ) -> Result<Searched> {
        let in_server = server(guild);
        let channel = match (in_server, channel) {
            (Some(_), _) => "",
            (None, Some(channel)) => channel,
            (None, None) => bail!("BACKCORD can't tell which DM to search."),
        };
        let params = self.search_query(guild, text).await.params();
        if params.is_empty() {
            bail!("Type something to search for.");
        }
        let words = params
            .iter()
            .find(|(name, _)| *name == "content")
            .map(|(_, words)| words.clone())
            .unwrap_or_default();
        let mut attempts = 0;
        loop {
            let answer = self
                .api
                .search(in_server, channel, &params, sort, offset, attempts)
                .await?;
            let mut answer = match answer {
                crate::api::Searched::Page(answer) => answer,
                crate::api::Searched::Indexing(seconds) => {
                    attempts += 1;
                    if attempts > SEARCH_ATTEMPTS {
                        return Ok(Searched::Indexing);
                    }
                    indexing();
                    let wait = seconds
                        .filter(|seconds| *seconds > 0)
                        .map_or(SEARCH_RETRY, Duration::from_secs);
                    tokio::time::sleep(wait.min(SEARCH_RETRY_MOST)).await;
                    continue;
                }
            };
            let threads = answer["threads"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|thread| {
                    Some((
                        thread["id"].as_str()?.to_owned(),
                        thread["name"].as_str()?.to_owned(),
                        thread["parent_id"].as_str().map(str::to_owned),
                    ))
                })
                .collect();
            let serde_json::Value::Array(pages) = answer["messages"].take() else {
                bail!("could not understand Discord's answer");
            };
            // Each result came with the messages around it, which Discord
            // no longer sends; the first is the one found.
            let values: Vec<_> = pages
                .into_iter()
                .filter_map(|mut page| page.get_mut(0).map(serde_json::Value::take))
                .collect();
            return Ok(Searched::Found(Found {
                total: answer["total_results"].as_u64().unwrap_or_default() as u32,
                indexing_older: answer["doing_deep_historical_index"]
                    .as_bool()
                    .unwrap_or_default(),
                words,
                threads,
                messages: self.learn_authors(guild, &values).await,
            }));
        }
    }

    /// Export Chat: a channel's or DM's messages as Discord sends them,
    /// asked for [`crate::api::EXPORT_PAGE`] at a time, each page before the
    /// last one's oldest, within Discord's limits; a 429,
    /// or a failure of Discord's own, waits and goes again, up to
    /// [`PURGE_PATIENCE`] times in a row. It takes the `most` newest, or
    /// all, and none older than the snowflake `since`. Each page goes to
    /// `take` as it comes, newest first, so none stays in memory; a failure
    /// of its ends it. Gives how many came; `stop` ends it after the page
    /// going on, with none.
    pub async fn export_history(
        &self,
        channel: &str,
        most: Option<usize>,
        since: Option<u64>,
        stop: &std::sync::atomic::AtomicBool,
        take: &mut (dyn FnMut(Vec<Value>) -> Result<()> + Send),
    ) -> Result<Option<usize>> {
        use std::sync::atomic::Ordering;
        let mut found = 0;
        let mut before: Option<String> = None;
        let mut waits = 0;
        loop {
            if stop.load(Ordering::Relaxed) {
                return Ok(None);
            }
            let wanted = most.map_or(crate::api::EXPORT_PAGE, |most| {
                most.saturating_sub(found).min(crate::api::EXPORT_PAGE)
            });
            if wanted == 0 {
                break;
            }
            let mut page = match self
                .api
                .messages_before(channel, before.as_deref(), wanted)
                .await
            {
                Ok(page) => {
                    waits = 0;
                    page
                }
                Err(error) if slowed(&error) && waits < PURGE_PATIENCE => {
                    waits += 1;
                    tokio::time::sleep(PURGE_BACKOFF).await;
                    continue;
                }
                Err(error) => return Err(error),
            };
            let whole = page.len() >= wanted;
            let older = page.iter().position(|value| {
                let id = value["id"].as_str().and_then(|id| id.parse::<u64>().ok());
                matches!((id, since), (Some(id), Some(since)) if id < since)
            });
            if let Some(at) = older {
                page.truncate(at);
            }
            // Newest first, so the last is the oldest.
            let oldest = page
                .last()
                .and_then(|value| value["id"].as_str())
                .map(str::to_owned);
            if !page.is_empty() {
                found += page.len();
                take(page)?;
            }
            match oldest {
                Some(oldest) if whole && older.is_none() => before = Some(oldest),
                _ => break,
            }
        }
        if stop.load(Ordering::Relaxed) {
            return Ok(None);
        }
        Ok(Some(found))
    }

    /// Deletes every message this account sent in a server, with `guild`,
    /// or in the DM `channel`, one after another, newest first: Cancella
    /// tutto. Discord's search finds them, a page at a time, each page
    /// older than the last one's oldest, so a message it still lists after
    /// its deletion doesn't come back. Each deletion waits for Discord's
    /// limits and [`PURGE_GAP`] more; a 429, or Discord still indexing,
    /// waits and goes again, up to [`PURGE_PATIENCE`] times in a row. What
    /// Discord refuses to delete (a system message, one in an archived
    /// thread) is skipped. `progress` hears the count after each one, and
    /// `stop` ends it after the deletion going on.
    pub async fn delete_own_messages(
        &self,
        guild: Option<&str>,
        channel: &str,
        stop: &std::sync::atomic::AtomicBool,
        progress: &(dyn Fn(Purged) + Send + Sync),
    ) -> Result<Purged> {
        use std::sync::atomic::Ordering;
        let Some(me) = self.snapshots.borrow().user_id.clone() else {
            bail!("BACKCORD doesn't know this account yet.");
        };
        let mut done = Purged::default();
        let mut older_than: Option<u64> = None;
        let (mut attempts, mut waits) = (0, 0);
        loop {
            if stop.load(Ordering::Relaxed) {
                return Ok(done);
            }
            let mut params = vec![("author_id", me.clone())];
            if guild.is_some() {
                params.push(("include_nsfw", "true".to_owned()));
            }
            if let Some(id) = older_than {
                params.push(("max_id", id.to_string()));
            }
            let page = match self
                .api
                .search(guild, channel, &params, search::Sort::Newest, 0, attempts)
                .await
            {
                Ok(crate::api::Searched::Page(page)) => {
                    attempts = 0;
                    waits = 0;
                    page
                }
                Ok(crate::api::Searched::Indexing(seconds)) => {
                    attempts += 1;
                    if attempts > PURGE_PATIENCE {
                        bail!(
                            "Discord is still indexing these messages. Try again in a few minutes."
                        );
                    }
                    purge_pause(indexing_wait(seconds), stop).await;
                    continue;
                }
                Err(error) if slowed(&error) && waits < PURGE_PATIENCE => {
                    waits += 1;
                    purge_pause(purge_wait(&error), stop).await;
                    continue;
                }
                Err(error) => return Err(error),
            };
            let hits = own_hits(&page);
            let Some(oldest) = hits.iter().map(|hit| hit.id).min() else {
                return Ok(done);
            };
            older_than = Some(oldest);
            for hit in hits {
                if hit.author != me || !matches!(hit.kind, 0 | 19) {
                    done.skipped += 1;
                    continue;
                }
                match self
                    .purge_message(&hit.channel, &hit.id.to_string(), stop)
                    .await?
                {
                    Purge::Stopped => return Ok(done),
                    Purge::Deleted => done.deleted += 1,
                    Purge::Gone => {}
                    Purge::Refused { .. } => done.skipped += 1,
                }
                progress(done);
                tokio::time::sleep(PURGE_GAP).await;
            }
        }
    }

    /// Deletes every message this account sent in the DM `channel`, for
    /// Delete all DMs: it reads the whole history, newest first, where
    /// [`Self::delete_own_messages`] searches, as the search's index misses
    /// some and its limits are tighter. Requests wait for Discord's limits
    /// and [`WIPE_PACE`] alone, so many chats can go at once.
    pub async fn sweep_own_messages(
        &self,
        channel: &str,
        stop: &std::sync::atomic::AtomicBool,
        progress: &(dyn Fn(Purged) + Send + Sync),
    ) -> Result<Purged> {
        use std::sync::atomic::Ordering;
        let Some(me) = self.snapshots.borrow().user_id.clone() else {
            bail!("BACKCORD doesn't know this account yet.");
        };
        let mut done = Purged::default();
        let mut before: Option<String> = None;
        let (mut waits, mut failures) = (0, 0);
        loop {
            wipe_turn(&self.api, stop).await;
            if stop.load(Ordering::Relaxed) {
                return Ok(done);
            }
            let page = match self
                .api
                .messages_before(channel, before.as_deref(), crate::api::EXPORT_PAGE)
                .await
            {
                Ok(page) => {
                    waits = 0;
                    page
                }
                Err(error) if slowed(&error) && waits < PURGE_PATIENCE => {
                    waits += 1;
                    tokio::time::sleep(PURGE_BACKOFF).await;
                    continue;
                }
                Err(error) => return Err(error),
            };
            let Some(oldest) = page
                .iter()
                .filter_map(|message| message["id"].as_str()?.parse::<u64>().ok())
                .min()
            else {
                return Ok(done);
            };
            before = Some(oldest.to_string());
            for message in &page {
                // Of the messages Discord writes in someone's name, it
                // deletes a pin's notice and a poll's result.
                let deletable = matches!(message["type"].as_u64().unwrap_or(0), 0 | 6 | 19 | 46);
                if !deletable || message["author"]["id"].as_str() != Some(me.as_str()) {
                    continue;
                }
                let Some(id) = message["id"].as_str() else {
                    continue;
                };
                wipe_turn(&self.api, stop).await;
                match self.purge_message(channel, id, stop).await {
                    Ok(Purge::Stopped) => return Ok(done),
                    Ok(Purge::Deleted) => {
                        failures = 0;
                        done.deleted += 1;
                    }
                    Ok(Purge::Gone) => {}
                    Ok(Purge::Refused { .. }) => done.skipped += 1,
                    // One message Discord always fails on doesn't keep the
                    // older ones; several in a row are Discord's own trouble.
                    Err(error) if setback(&error) == Setback::Server && failures < 2 => {
                        failures += 1;
                        done.skipped += 1;
                    }
                    Err(error) => return Err(error),
                }
                progress(done);
            }
        }
    }

    /// The channels this account read that aren't in its lists, for Delete
    /// all DMs to find closed DMs among: Discord lists those nowhere, but
    /// READY's read states have them.
    pub async fn unlisted_reads(&self) -> Result<Vec<String>> {
        let (reply, answer) = oneshot::channel();
        self.requests
            .send(Request::UnlistedReads(reply))
            .map_err(|_| anyhow!("Discord isn't connected. Restart BACKCORD and try again."))?;
        answer
            .await
            .context("Discord isn't connected yet. Try again in a moment.")
    }

    /// Whether `channel`, one of [`Self::unlisted_reads`], is a DM or
    /// group this account can still read, and which.
    pub async fn unlisted_dm(
        &self,
        channel: &str,
        stop: &std::sync::atomic::AtomicBool,
    ) -> Result<Option<ready::Private>> {
        wipe_turn(&self.api, stop).await;
        match self.api.channel(channel).await {
            Ok(found) => Ok(ready::private_channel(&found)),
            Err(error) if setback(&error) == Setback::Chat => {
                // Discord blocks an address with too many of these.
                if error
                    .downcast_ref::<crate::api::Refused>()
                    .is_some_and(|refused| refused.0.as_u16() == 403)
                {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    /// The DM with `user` for Delete all DMs, and whether it had to be
    /// opened, to close again after. It waits while this account started as
    /// many DMs as [`Self::dm_with`] allows; none when `stop` came first.
    pub async fn dm_to_wipe(
        &self,
        user: &str,
        stop: &std::sync::atomic::AtomicBool,
    ) -> Result<Option<(String, bool)>> {
        loop {
            if stop.load(std::sync::atomic::Ordering::Relaxed) {
                return Ok(None);
            }
            if let Some(dm) = self.listed_dm(user) {
                return Ok(Some((dm, false)));
            }
            let started = self.lock_new_dms().count(Instant::now());
            if started < NEW_DMS {
                return Ok(Some((self.dm_with(user).await?, true)));
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }

    /// Backy Scanner's selective purge: deletes the messages `listed`, by
    /// channel and id, one at a time as [`Discord::delete_own_messages`]
    /// deletes each, with Discord's limits and `gap` more between them.
    /// What Discord refuses to delete is skipped; what it no longer has
    /// counts as neither. `progress` hears the count after each one, with
    /// its id and whether it's gone, and `stop` ends it after the deletion
    /// going on.
    pub async fn delete_listed_messages(
        &self,
        listed: &[(String, String)],
        gap: Duration,
        stop: &std::sync::atomic::AtomicBool,
        progress: &(dyn Fn(Purged, &str, bool) + Send + Sync),
    ) -> Result<Purged> {
        let mut done = Purged::default();
        for (at, (channel, id)) in listed.iter().enumerate() {
            if at > 0 {
                tokio::time::sleep(gap).await;
            }
            let purge = self.purge_message(channel, id, stop).await?;
            match purge {
                Purge::Stopped => return Ok(done),
                Purge::Deleted => done.deleted += 1,
                Purge::Gone => {}
                Purge::Refused { .. } => done.skipped += 1,
            }
            progress(done, id, matches!(purge, Purge::Deleted | Purge::Gone));
        }
        Ok(done)
    }

    /// Solo media and Solo testo (`crate::purge_kind`): one run over the
    /// chat `channel` that deletes the messages that don't fit what it
    /// keeps, `keep`, as [`crate::purge_kind::due`] picks them, this
    /// account's own and with `others` everyone's. Without `after` it
    /// reads the whole history, newest first, a page of
    /// [`crate::api::EXPORT_PAGE`] at a time, each page before the last
    /// one's oldest; with `after`, the newest message an earlier run read,
    /// only those after it, oldest pages first. Each deletion goes as
    /// [`Discord::delete_listed_messages`]'s do, [`PURGE_GAP`] apart; a
    /// 429 or a failure of Discord's own while reading waits and asks again,
    /// up to [`PURGE_PATIENCE`] times in a row. `progress` hears the
    /// count after each deletion, and `stop` ends it after the deletion
    /// going on. Messages in a thread are the thread's channel's, so a run
    /// over a channel never reaches them. A link sent just now is left to the
    /// next run ([`crate::purge_kind::unsettled`]), which reads from it.
    pub async fn purge_kind(
        &self,
        channel: &str,
        keep: crate::purge_kind::Keep,
        after: Option<&str>,
        others: bool,
        stop: &std::sync::atomic::AtomicBool,
        progress: &(dyn Fn(Purged) + Send + Sync),
    ) -> Result<KindPurged> {
        use std::sync::atomic::Ordering;
        let Some(me) = self.snapshots.borrow().user_id.clone() else {
            bail!("BACKCORD doesn't know this account yet.");
        };
        let forward = after.is_some();
        let mut cursor = after.map(str::to_owned);
        let mut ran = KindPurged {
            newest: after.map(str::to_owned),
            ..KindPurged::default()
        };
        let mut waits = 0;
        // The oldest message left to the next run, which reads from there.
        let mut left: Option<u64> = None;
        loop {
            if stop.load(Ordering::Relaxed) {
                return Ok(ran);
            }
            let page = match &cursor {
                Some(id) if forward => self.api.messages(channel, Span::After(id)).await,
                before => {
                    self.api
                        .messages_before(channel, before.as_deref(), crate::api::EXPORT_PAGE)
                        .await
                }
            };
            let page = match page {
                Ok(page) => {
                    waits = 0;
                    page
                }
                Err(error) if slowed(&error) && waits < PURGE_PATIENCE => {
                    waits += 1;
                    tokio::time::sleep(PURGE_BACKOFF).await;
                    continue;
                }
                Err(error) => return Err(error),
            };
            let ids: Vec<u64> = page
                .iter()
                .filter_map(|message| message["id"].as_str()?.parse().ok())
                .collect();
            let (Some(oldest), Some(newest)) = (ids.iter().min(), ids.iter().max()) else {
                ran.whole = true;
                return Ok(ran);
            };
            let known = ran
                .newest
                .as_deref()
                .and_then(|id| id.parse::<u64>().ok())
                .unwrap_or(0);
            let now = u64::try_from(chrono::Utc::now().timestamp_millis()).unwrap_or_default();
            left = page
                .iter()
                .filter(|message| crate::purge_kind::unsettled(message, now))
                .filter_map(|message| message["id"].as_str()?.parse().ok())
                .chain(left)
                .min();
            let read = known.max(*newest);
            let read = left.map_or(read, |id| read.min(id.saturating_sub(1)));
            if read != known {
                ran.newest = Some(read.to_string());
            }
            cursor = Some(if forward { newest } else { oldest }.to_string());
            for message in &page {
                if crate::purge_kind::unsettled(message, now)
                    || !crate::purge_kind::due(message, keep, &me, others)
                {
                    continue;
                }
                let Some(id) = message["id"].as_str() else {
                    continue;
                };
                match self.purge_message(channel, id, stop).await? {
                    Purge::Stopped => return Ok(ran),
                    Purge::Deleted => ran.done.deleted += 1,
                    Purge::Gone => {}
                    Purge::Refused { .. } => ran.done.skipped += 1,
                }
                progress(ran.done);
                tokio::time::sleep(PURGE_GAP).await;
            }
        }
    }

    /// Deletes one message as a purge does: a 429 or a failure of
    /// Discord's own waits as [`purge_wait`] says and goes again, up to
    /// [`PURGE_PATIENCE`] times.
    async fn purge_message(
        &self,
        channel: &str,
        id: &str,
        stop: &std::sync::atomic::AtomicBool,
    ) -> Result<Purge> {
        use std::sync::atomic::Ordering;
        let mut waits = 0;
        loop {
            if stop.load(Ordering::Relaxed) {
                return Ok(Purge::Stopped);
            }
            match self.api.delete_there(channel, id).await {
                Ok(()) => return Ok(Purge::Deleted),
                Err(error) if slowed(&error) && waits < PURGE_PATIENCE => {
                    waits += 1;
                    purge_pause(purge_wait(&error), stop).await;
                }
                Err(error) => {
                    let Some(refusal) = purge_refusal(&error) else {
                        return Err(error);
                    };
                    tracing::debug!(error = format!("{error:#}"), "skipped a message");
                    return Ok(refusal);
                }
            }
        }
    }

    /// Reads a search's text against what BACKCORD knows here, as Discord's
    /// box checks it: a server's channels and threads by name, and people
    /// by username, those BACKCORD doesn't know looked for among the
    /// server's members.
    async fn search_query(&self, guild: &str, text: &str) -> search::Query {
        let in_server = server(guild);
        let channels = in_server
            .and_then(|guild| {
                let snapshot = self.snapshots.borrow();
                let server = snapshot.servers.iter().find(|server| server.id == guild)?;
                let channels = server
                    .text_channels
                    .iter()
                    .chain(&server.voice_channels)
                    .chain(&server.threads);
                Some(
                    channels
                        .map(|channel| (channel.name.clone(), channel.id.clone()))
                        .collect(),
                )
            })
            .unwrap_or_default();
        let mut lookup = Lookup {
            server: in_server.is_some(),
            channels,
            me: self.snapshots.borrow().user_id.clone(),
            people: None,
            asked: std::cell::RefCell::new(Vec::new()),
        };
        let now = chrono::Local::now();
        search::Query::parse(text, &lookup, &now);
        let mut people = HashMap::new();
        for who in lookup.asked.take() {
            let user = self.person_called(guild, &who).await;
            people.insert(who, user);
        }
        lookup.people = Some(people);
        search::Query::parse(text, &lookup, &now)
    }

    /// The user a search's `from:` or `mentions:` names by username: one
    /// BACKCORD knows, or in a server, a member Discord finds by it.
    async fn person_called(&self, guild: &str, who: &search::Who) -> Option<String> {
        let name = match who {
            search::Who::Username(name) | search::Who::Tag(name, _) => name,
            search::Who::Me => return self.snapshots.borrow().user_id.clone(),
            search::Who::Id(id) => return Some(id.clone()),
        };
        if let Some(user) = self.read_names().user_called(name) {
            return Some(user);
        }
        let found = self.search_members(server(guild)?, name).await.ok()?;
        let names = self.read_names();
        found.into_iter().find(|user| {
            names
                .username(user)
                .is_some_and(|known| known.eq_ignore_ascii_case(name))
        })
    }

    /// Makes a group DM with `users`; returns its channel id. The DM list
    /// has it once Discord's CHANNEL_CREATE arrives.
    pub async fn create_group(&self, users: &[String]) -> Result<String> {
        self.api.create_group(users).await
    }

    /// Adds `users` to a group DM, one at a time, as Discord's client does.
    pub async fn add_to_group(&self, channel: &str, users: &[String]) -> Result<()> {
        for user in users {
            automate::expect_member(channel, user);
            self.api.add_recipient(channel, user).await?;
        }
        Ok(())
    }

    /// Sends a message, or a reply in the same channel as `options` says,
    /// with files given as their names and contents.
    pub async fn send(
        &self,
        guild: &str,
        channel: &str,
        content: &str,
        options: crate::api::Sending<'_>,
        files: Vec<crate::api::NewFile>,
    ) -> Result<Message> {
        let started = std::time::Instant::now();
        let attachments = files.len();
        let (files, descriptions): (Vec<_>, Vec<_>) = files
            .into_iter()
            .map(|file| ((file.name, file.data), file.description))
            .unzip();
        let uploads = self.upload(channel, files, options.progress).await;
        let uploads = match uploads {
            Ok(mut uploads) => {
                for (upload, description) in uploads.iter_mut().zip(descriptions) {
                    upload.description = description.filter(|text| !text.trim().is_empty());
                }
                uploads
            }
            Err(error) => {
                message_failed(channel, &error);
                return Err(crate::api::unposted(error));
            }
        };
        let sent = self
            .api
            .send(server(guild), channel, content, options, &uploads)
            .await;
        match &sent {
            Ok(_) => crate::devtools::event(
                crate::devtools::Kind::Event,
                "message_sent",
                "Composer",
                &[
                    ("channel_id", channel.to_owned()),
                    ("length", content.chars().count().to_string()),
                    ("attachments", attachments.to_string()),
                    ("ms", started.elapsed().as_millis().to_string()),
                ],
            ),
            Err(error) => message_failed(channel, error),
        }
        if sent.is_err() {
            self.discard(&uploads).await;
        }
        let value = sent?;
        self.write_names().learn_message(server(guild), &value);
        message::parse(&value).ok_or_else(|| anyhow!("could not understand Discord's answer"))
    }

    /// Sends a voice message, as Discord's apps do: its Ogg Opus
    /// `recording` uploaded as `voice-message.ogg`, then a message of it
    /// alone, flagged IS_VOICE_MESSAGE, with how long it plays and its
    /// waveform; a reply as `options` says.
    pub async fn send_voice_message(
        &self,
        guild: &str,
        channel: &str,
        options: crate::api::Sending<'_>,
        recording: impl Into<crate::upload_progress::Contents>,
        clip: crate::api::VoiceClip,
    ) -> Result<Message> {
        let mut upload = self
            .api
            .upload(channel, crate::api::VOICE_MESSAGE_FILE, recording, None)
            .await
            .map_err(crate::api::unposted)?;
        upload.voice = Some(clip);
        let uploads = [upload];
        let sent = self
            .api
            .send(server(guild), channel, "", options, &uploads)
            .await;
        if sent.is_err() {
            self.discard(&uploads).await;
        }
        let value = sent?;
        self.write_names().learn_message(server(guild), &value);
        message::parse(&value).ok_or_else(|| anyhow!("could not understand Discord's answer"))
    }

    /// Uploads files for a message in `channel`, given as their names and
    /// contents, all at once as Discord's client does, counted into
    /// `progress`; if one fails, the others are thrown away.
    async fn upload(
        &self,
        channel: &str,
        files: Vec<(String, impl Into<crate::upload_progress::Contents>)>,
        progress: Option<&std::sync::Arc<crate::upload_progress::Progress>>,
    ) -> Result<Vec<crate::api::Upload>> {
        if let Some(progress) = progress {
            progress.restart();
        }
        let results =
            futures_util::future::join_all(files.into_iter().map(|(name, data)| async move {
                self.api.upload(channel, &name, data, progress).await
            }))
            .await;
        let mut uploads = Vec::with_capacity(results.len());
        let mut failed = None;
        for result in results {
            match result {
                Ok(upload) => uploads.push(upload),
                Err(error) => failed = failed.or(Some(error)),
            }
        }
        match failed {
            Some(error) => {
                self.discard(&uploads).await;
                Err(error)
            }
            None => Ok(uploads),
        }
    }

    /// Throws away uploads no message took.
    async fn discard(&self, uploads: &[crate::api::Upload]) {
        futures_util::future::join_all(uploads.iter().map(|upload| self.api.discard(upload))).await;
    }

    /// Posts in a server's forum, as Discord's client does: a post named
    /// `title` with the forum's tags by id, archiving after the forum's
    /// default quiet, or three days, and a first message of `content` and
    /// files, each with its name, contents and description, uploaded to the
    /// forum.
    /// Returns the post's id; it lists once Discord's THREAD_CREATE comes.
    pub async fn post_in_forum(
        &self,
        guild: &str,
        forum: &str,
        title: &str,
        tags: &[String],
        content: &str,
        files: Vec<crate::api::NewFile>,
    ) -> Result<String> {
        let archive_after = {
            let snapshot = self.snapshots.borrow();
            let forum = snapshot
                .servers
                .iter()
                .find(|server| server.id == guild)
                .and_then(|server| server.channel(forum))
                .ok_or_else(|| anyhow!("BACKCORD doesn't know that forum."))?;
            match forum.archive_after {
                0 => DEFAULT_ARCHIVE,
                minutes => minutes,
            }
        };
        let (files, descriptions): (Vec<_>, Vec<_>) = files
            .into_iter()
            .map(|file| ((file.name, file.data), file.description))
            .unzip();
        let mut uploads = self.upload(forum, files, None).await?;
        for (upload, description) in uploads.iter_mut().zip(descriptions) {
            upload.description = description.filter(|text| !text.trim().is_empty());
        }
        let posted = self
            .api
            .create_post(forum, title, archive_after, tags, content, &uploads)
            .await;
        if posted.is_err() {
            self.discard(&uploads).await;
        }
        posted?["id"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| anyhow!("could not understand Discord's answer"))
    }

    /// Posts a poll in `channel`, of `guild`. The gateway shows it.
    pub async fn send_poll(
        &self,
        guild: &str,
        channel: &str,
        poll: &crate::api::NewPoll,
    ) -> Result<()> {
        let nonce = crate::message::nonce();
        let sent = self.api.send_poll(channel, poll, &nonce).await?;
        self.write_names().learn_message(server(guild), &sent);
        Ok(())
    }

    /// Forwards message `id` of `channel`, in `guild`, to `target`, in
    /// `target_guild`, as Discord's client does; `silent` notifies nobody.
    /// The gateway shows it.
    pub async fn forward(
        &self,
        (guild, channel, id): (&str, &str, &str),
        (target_guild, target): (&str, &str),
        silent: bool,
    ) -> Result<()> {
        let nonce = crate::message::nonce();
        self.forward_as((guild, channel, id), (target_guild, target), silent, &nonce)
            .await
    }

    /// [`Self::forward`] with the caller's nonce: the same one when it goes
    /// again, so Discord doesn't post it twice.
    pub async fn forward_as(
        &self,
        (guild, channel, id): (&str, &str, &str),
        (target_guild, target): (&str, &str),
        silent: bool,
        nonce: &str,
    ) -> Result<()> {
        let sent = self
            .api
            .forward(server(guild), channel, id, target, nonce, silent)
            .await?;
        self.write_names()
            .learn_message(server(target_guild), &sent);
        Ok(())
    }

    /// Sends the text added to a forward after it, as a message of its own:
    /// Discord takes no text with a forward.
    pub async fn send_forward_note(
        &self,
        (guild, channel): (&str, &str),
        note: &str,
        silent: bool,
    ) -> Result<()> {
        let nonce = crate::message::nonce();
        let sent = self
            .api
            .send_from("forwarding", channel, note, &nonce, silent)
            .await?;
        self.write_names().learn_message(server(guild), &sent);
        Ok(())
    }

    pub async fn edit(
        &self,
        channel: &str,
        id: &str,
        content: &str,
        keep: Option<&[String]>,
    ) -> Result<Message> {
        let value = self.api.edit(channel, id, content, keep).await?;
        message::parse(&value).ok_or_else(|| anyhow!("could not understand Discord's answer"))
    }

    /// Edits a message's text and adds `files` to it, after those of its
    /// files named in `keep`, by id: each uploaded to Discord's storage as
    /// a new message's are, then named in the edit's `attachments`. Uploads
    /// the edit didn't take are thrown away.
    pub async fn edit_adding(
        &self,
        channel: &str,
        id: &str,
        content: &str,
        keep: &[String],
        files: Vec<crate::api::NewFile>,
    ) -> Result<Message> {
        let (files, descriptions): (Vec<_>, Vec<_>) = files
            .into_iter()
            .map(|file| ((file.name, file.data), file.description))
            .unzip();
        let mut uploads = self.upload(channel, files, None).await?;
        for (upload, description) in uploads.iter_mut().zip(descriptions) {
            upload.description = description.filter(|text| !text.trim().is_empty());
        }
        let edited = self
            .api
            .edit_adding(channel, id, content, keep, &uploads)
            .await;
        if edited.is_err() {
            self.discard(&uploads).await;
        }
        message::parse(&edited?).ok_or_else(|| anyhow!("could not understand Discord's answer"))
    }

    pub async fn delete(&self, channel: &str, id: &str) -> Result<()> {
        self.api.delete(channel, id).await
    }

    /// Deletes 2 to 100 messages of a server channel at once; see
    /// [`crate::api::Api::bulk_delete`].
    pub async fn bulk_delete(&self, channel: &str, ids: &[String]) -> Result<()> {
        self.api.bulk_delete(channel, ids).await
    }

    /// Whether this account signed in as a bot, which alone may delete
    /// messages in bulk.
    pub fn bot_login(&self) -> bool {
        self.api.bot_login()
    }

    /// Pins a message, or unpins it. The gateway's MESSAGE_UPDATE says so too.
    pub async fn pin(&self, channel: &str, id: &str, pinned: bool) -> Result<()> {
        self.api.pin(channel, id, pinned).await
    }

    /// This account's saved messages, bookmarks and reminders, each with
    /// its message, if it's still there, and its `save_data`.
    pub async fn saved_messages(&self) -> Result<Vec<Value>> {
        self.api.saved_messages().await
    }

    /// Bookmarks a message, or takes its bookmark away.
    pub async fn bookmark(&self, channel: &str, id: &str, saved: bool) -> Result<()> {
        self.api.bookmark(channel, id, saved).await
    }

    /// Sets a reminder on a message, due at `due_at` (ISO 8601), or moves
    /// its reminder there.
    pub async fn remind(&self, channel: &str, id: &str, due_at: &str) -> Result<()> {
        self.api.remind(channel, id, due_at).await
    }

    /// Publishes a message of an announcement channel to the servers that
    /// follow it, as its Publish does.
    pub async fn publish(&self, channel: &str, id: &str) -> Result<()> {
        self.api.crosspost(channel, id).await
    }

    /// Follows an announcement channel into a text channel of a server
    /// this account manages webhooks in, as its Follow dialog does.
    pub async fn follow_announcements(&self, channel: &str, into: &str) -> Result<()> {
        self.api.follow_channel(channel, into).await
    }

    /// A user's profile, in a server or with [`PRIVATE`] outside any. One
    /// fetched in the last minute is given again. Otherwise `kept` gets
    /// the one fetched last, if there's one, even before BACKCORD started,
    /// to show while Discord answers.
    pub async fn profile(
        &self,
        guild: &str,
        user: &str,
        kept: impl FnOnce(Profile),
    ) -> Result<Profile> {
        let same = |kept: &&Kept| kept.user == user && kept.guild == guild;
        let member = self.member_face(guild, user);
        let earlier = {
            let profiles = self.lock_profiles();
            let earlier = profiles.iter().find(same);
            if let Some(fresh) =
                earlier.filter(|fresh| fresh.at.elapsed() < PROFILE_AGE && fresh.member == member)
            {
                return Ok(fresh.profile.clone());
            }
            earlier.map(|earlier| earlier.profile.clone())
        };
        let earlier = match earlier {
            Some(earlier) => Some(earlier),
            None => {
                let (guild, user) = (guild.to_owned(), user.to_owned());
                tokio::task::spawn_blocking(move || cache::profile(&guild, &user))
                    .await
                    .ok()
                    .flatten()
            }
        };
        if let Some(earlier) = earlier {
            kept(earlier);
        }
        let value = self.api.profile(user, server(guild)).await?;
        self.keep_profile(guild, user, &value, member.own_changes)
    }

    /// Learns what a profile Discord sent says of names and roles, and keeps
    /// it, in memory and on disk, as [`Self::profile`] gives it again.
    /// `own_changes` is [`Names::own_changes`] as it was asked for: this
    /// account changed since makes the answer out of date already.
    fn keep_profile(
        &self,
        guild: &str,
        user: &str,
        value: &Value,
        own_changes: u64,
    ) -> Result<Profile> {
        let same = |kept: &&Kept| kept.user == user && kept.guild == guild;
        let learned = {
            let mut names = self.write_names();
            let before = names.version();
            names.learn_user(&value["user"]);
            // The profile carries the member's roles, which messages colour
            // names by: messages fetched over HTTP left them unknown.
            if let Some(guild) = server(guild)
                && let Value::Object(member) = &value["guild_member"]
            {
                let mut member = member.clone();
                member.insert("user_id".into(), user.into());
                names.learn_member(guild, &Value::Object(member));
            }
            names.version() != before
        };
        if learned {
            let _ = self.live.send(Live::Names);
        }
        let profile = profile::parse(value, server(guild))
            .ok_or_else(|| anyhow!("could not understand Discord's answer"))?;
        {
            let mut profiles = self.lock_profiles();
            profiles.retain(|old| !same(&old));
            profiles.push(Kept {
                user: user.to_owned(),
                guild: guild.to_owned(),
                at: Instant::now(),
                member: {
                    let mut member = self.member_face(guild, user);
                    // 0 for anyone else, and before any change.
                    member.own_changes = member.own_changes.min(own_changes);
                    member
                },
                told: false,
                levels_asked: false,
                profile: profile.clone(),
            });
            if profiles.len() > PROFILES {
                profiles.remove(0);
            }
        }
        let (guild, user, saving) = (guild.to_owned(), user.to_owned(), profile.clone());
        tokio::task::spawn_blocking(move || cache::save_profile(&guild, &user, &saving));
        Ok(profile)
    }

    /// Adds the levels of a profile's badges, the details its tooltips show,
    /// to `badges` and to the copy kept of the profile. They come from a request
    /// of their own, which Discord answers more slowly than the profile, so the
    /// card doesn't wait for it: this runs once it is on screen. It asks once
    /// for each kept profile, which then has the levels. Whether any badge has
    /// a level now.
    pub async fn badge_levels(&self, guild: &str, user: &str, badges: &mut [Badge]) -> bool {
        if !badges
            .iter()
            .any(|badge| badge.level_icon.is_some() || badge.link.is_some())
        {
            return false;
        }
        let same = |kept: &&mut Kept| kept.user == user && kept.guild == guild;
        if let Some(kept) = self.lock_profiles().iter_mut().find(same) {
            if kept.levels_asked {
                return false;
            }
            kept.levels_asked = true;
        }
        match self.api.badges(user).await {
            Ok(levels) => profile::with_levels(badges, &levels),
            Err(error) => {
                tracing::debug!(%error, user, "could not fetch badge levels");
                return false;
            }
        }
        if !badges.iter().any(|badge| badge.level.is_some()) {
            return false;
        }
        let saving = self.lock_profiles().iter_mut().find(same).map(|kept| {
            kept.profile.badges = badges.to_vec();
            kept.profile.clone()
        });
        if let Some(saving) = saving {
            let (guild, user) = (guild.to_owned(), user.to_owned());
            tokio::task::spawn_blocking(move || cache::save_profile(&guild, &user, &saving));
        }
        true
    }

    /// What Names knows of how a user shows in a server, or outside any:
    /// a kept profile no longer like it is fetched again.
    fn member_face(&self, guild: &str, user: &str) -> Face {
        let own = self.snapshots.borrow().user_id.as_deref() == Some(user);
        Face::of(&self.read_names(), guild, user, own)
    }

    /// Whose kept profiles, of those fetched lately, no longer show them as
    /// Names does now, each told once, and this account whenever it changed:
    /// their open profiles are asked for again. Cheap while Names learned
    /// nothing since it was last asked.
    pub fn changed_profiles(&self) -> Vec<String> {
        use std::sync::atomic::Ordering;
        let version = self.read_names().version();
        if self.profiles_version.swap(version, Ordering::Relaxed) == version {
            return Vec::new();
        }
        let me = self.snapshots.borrow().user_id.clone();
        let mut profiles = self.lock_profiles();
        let names = self.read_names();
        let mut changed = Vec::new();
        let own_changes = names.own_changes();
        if self.own_changes_told.swap(own_changes, Ordering::Relaxed) != own_changes {
            changed.extend(me.clone());
        }
        for kept in profiles.iter_mut().filter(|kept| !kept.told) {
            let own = me.as_deref() == Some(kept.user.as_str());
            if Face::of(&names, &kept.guild, &kept.user, own) != kept.member {
                kept.told = true;
                if !changed.contains(&kept.user) {
                    changed.push(kept.user.clone());
                }
            }
        }
        changed
    }

    /// Does `work`, and when Discord holds it back for two-factor
    /// authentication, asks the person with [`Live::MfaRequired`] and does
    /// it again once they confirm, as Discord's client does. Cancelling
    /// fails it. `work` may send several requests; each carries the token.
    pub async fn stepping_up<T, F, Work>(&self, mut work: Work) -> Result<T>
    where
        Work: FnMut() -> F,
        F: std::future::Future<Output = Result<T>>,
    {
        let mut token = None;
        loop {
            let result = match token.take() {
                Some(token) => mfa::with_token(token, work()).await,
                None => work().await,
            };
            let error = match result {
                Ok(done) => return Ok(done),
                Err(error) => error,
            };
            let Some(required) = error.downcast_ref::<mfa::Required>() else {
                return Err(error);
            };
            let (id, answered) = self
                .mfa
                .ask(required.ticket.clone(), required.webauthn.clone());
            let _ = self.live.send(Live::MfaRequired {
                id,
                methods: required.methods.clone(),
            });
            match answered.await {
                Ok(mfa::Answer::Token(confirmed)) => token = Some(confirmed),
                Ok(mfa::Answer::Cancelled) | Err(_) => return Err(mfa::Cancelled.into()),
            }
        }
    }

    /// Confirms a prompt of [`Live::MfaRequired`] with a code, password or
    /// backup code, or with a passkey, which Windows asks for here (`data`
    /// unused); the request waiting on it goes again. A confirmation
    /// Discord refuses fails here and leaves the prompt open.
    pub async fn finish_mfa(&self, id: u64, method: mfa::Method, data: &str) -> Result<()> {
        let ticket = self
            .mfa
            .ticket(id)
            .context("That confirmation is no longer waiting.")?;
        let signed;
        let data = if method == mfa::Method::Webauthn {
            let options = self
                .mfa
                .webauthn(id)
                .context("Discord didn't offer a passkey for this.")?;
            signed = crate::webauthn::sign(&options).await?;
            signed.as_str()
        } else {
            data
        };
        let token = self.api.finish_mfa(&ticket, method, data).await?;
        self.mfa.answer(id, mfa::Answer::Token(token));
        Ok(())
    }

    /// Has Discord text a code for a prompt; the phone number it went to,
    /// partly hidden, comes back.
    pub async fn send_mfa_sms(&self, id: u64) -> Result<String> {
        let ticket = self
            .mfa
            .ticket(id)
            .context("That confirmation is no longer waiting.")?;
        self.api.send_mfa_sms(&ticket).await
    }

    /// Gives up on a prompt; the request waiting on it fails.
    pub fn cancel_mfa(&self, id: u64) {
        self.mfa.answer(id, mfa::Answer::Cancelled);
    }

    /// This account's own profile, for its editor, fetched afresh: in
    /// `guild`, or its main one.
    pub async fn own_profile(&self, guild: Option<&str>) -> Result<profile::OwnProfile> {
        Ok(self.own_profile_and_card(guild).await?.0)
    }

    /// [`Self::own_profile`], and for the main profile also the profile the
    /// account's card shows, from the same answer, kept as [`Self::profile`]
    /// keeps it: after a save, the card shows what was saved without asking
    /// Discord a second time.
    pub async fn own_profile_and_card(
        &self,
        guild: Option<&str>,
    ) -> Result<(profile::OwnProfile, Option<Profile>)> {
        let me = self.snapshots.borrow().user_id.clone();
        let me = me.ok_or_else(|| anyhow!("Discord hasn't said who this account is yet"))?;
        let own_changes = self.read_names().own_changes();
        let value = self.api.profile(&me, guild).await?;
        let own = match guild {
            Some(guild) => profile::parse_server(&value, guild),
            None => profile::parse_main(&value),
        }
        .ok_or_else(|| anyhow!("could not understand Discord's answer"))?;
        let card = match guild {
            Some(_) => None,
            None => self.keep_profile(PRIVATE, &me, &value, own_changes).ok(),
        };
        Ok((own, card))
    }

    /// Changes this account's profile in a server as Discord's client
    /// does: `member`'s fields, its nickname and avatar, go to its member
    /// object, then `profile`'s, its banner, bio and pronouns, to its
    /// server profile, each only when it has any. GUILD_MEMBER_UPDATE
    /// brings the member's change back; the rest has no gateway event.
    pub async fn save_server_profile(
        &self,
        guild: &str,
        member: &Value,
        profile: &Value,
    ) -> Result<()> {
        // As for the main profile, what went through is kept no longer.
        let saved = async {
            if some(member) {
                if let Some(nick) = member.get("nick") {
                    keep_nick::expect(guild, nick.as_str());
                }
                if let Err(error) = self.api.modify_member_me(guild, member).await {
                    keep_nick::forget(guild);
                    return Err(error);
                }
            }
            if some(profile) {
                self.api.modify_guild_profile(guild, profile).await?;
            }
            Ok(())
        }
        .await;
        self.forget_own_profile(Some(guild));
        saved
    }

    /// A server's profile, for its settings' Server Profile page.
    pub async fn guild_profile(&self, guild: &str) -> Result<server_settings::ServerProfile> {
        let profile = self.api.server_profile(guild).await?;
        Ok(server_settings::parse_profile(guild, &profile))
    }

    /// What a server tag's card shows of the server it's from, from the
    /// server's profile, which Discord shows to its members and to anyone for
    /// a server it lists publicly; none for a server it keeps private. An
    /// answer, or that refusal, from the last minute is given again rather
    /// than asked for, as Discord's client does; a failure is not kept.
    pub async fn tag_server(&self, guild: &str) -> Result<Option<guild::Profile>> {
        let kept = {
            let servers = self.lock_tag_servers();
            servers
                .iter()
                .find(|kept| kept.guild == guild && kept.at.elapsed() < TAG_SERVER_AGE)
                .map(|kept| kept.profile.clone())
        };
        if let Some(kept) = kept {
            return Ok(kept);
        }
        let profile = match self.api.server_profile(guild).await {
            Ok(answer) => Some(
                guild::Profile::of(guild, &answer)
                    .ok_or_else(|| anyhow!("could not understand Discord's answer"))?,
            ),
            // Missing Access: the server shows its profile only to its
            // members, as Discord's client says on the card.
            Err(error) if api::code(&error) == Some(MISSING_ACCESS) => None,
            Err(error) => return Err(error),
        };
        let mut servers = self.lock_tag_servers();
        servers.retain(|kept| kept.guild != guild);
        servers.push(KeptServer {
            guild: guild.to_owned(),
            at: Instant::now(),
            profile: profile.clone(),
        });
        if servers.len() > PROFILES {
            servers.remove(0);
        }
        Ok(profile)
    }

    /// Changes a server's profile with `body`'s fields, as Server Profile's
    /// Save Changes does, giving it as it now stands; GUILD_UPDATE follows.
    pub async fn save_guild_profile(
        &self,
        guild: &str,
        body: &Value,
    ) -> Result<server_settings::ServerProfile> {
        let profile = self.api.modify_server_profile(guild, body).await?;
        Ok(server_settings::parse_profile(guild, &profile))
    }

    /// A server's tag, for its settings' Server Tag page, from its profile.
    pub async fn guild_tag(&self, guild: &str) -> Result<server_settings::ServerTag> {
        let profile = self.api.server_profile(guild).await?;
        Ok(server_settings::parse_tag(guild, &profile))
    }

    /// Changes a server's tag with `body`'s fields, as Server Tag's Save
    /// Changes does, giving it as it now stands.
    pub async fn save_guild_tag(
        &self,
        guild: &str,
        body: &Value,
    ) -> Result<server_settings::ServerTag> {
        let profile = self.api.modify_server_profile(guild, body).await?;
        Ok(server_settings::parse_tag(guild, &profile))
    }

    /// A server's Custom Invite Link's code, if it has one, as any member
    /// reads it from the server.
    pub async fn vanity_code(&self, guild: &str) -> Result<Option<String>> {
        let answer = self.api.guild(guild).await?;
        Ok(answer["vanity_url_code"]
            .as_str()
            .filter(|code| !code.is_empty())
            .map(str::to_owned))
    }

    /// A server's Custom Invite Link's settings, which only those who manage
    /// it may read.
    pub async fn vanity(&self, guild: &str) -> Result<server_settings::Vanity> {
        let answer = self.api.vanity_url(guild).await?;
        Ok(server_settings::parse_vanity(&answer))
    }

    /// Sets a server's Custom Invite Link, or takes it off with `None`;
    /// GUILD_UPDATE follows.
    pub async fn save_vanity(
        &self,
        guild: &str,
        code: Option<&str>,
    ) -> Result<server_settings::Vanity> {
        let answer = self.api.modify_vanity_url(guild, code).await?;
        Ok(server_settings::parse_vanity(&answer))
    }

    /// A server's settings, for its Engagement and Boost Perks pages.
    pub async fn guild_settings(&self, guild: &str) -> Result<server_settings::GuildSettings> {
        let settings = self.api.guild(guild).await?;
        Ok(server_settings::parse_guild(&settings))
    }

    /// Changes a server's settings with `body`'s fields, giving them as
    /// they now stand; GUILD_UPDATE follows.
    pub async fn save_guild_settings(
        &self,
        guild: &str,
        body: &Value,
    ) -> Result<server_settings::GuildSettings> {
        let settings = self.api.modify_guild(guild, body).await?;
        Ok(server_settings::parse_guild(&settings))
    }

    /// Up to [`api::BANS_PAGE`] of a server's bans, after a user's id.
    pub async fn bans(
        &self,
        guild: &str,
        after: Option<&str>,
    ) -> Result<Vec<server_settings::Ban>> {
        let bans = self.api.bans(guild, after).await?;
        Ok(parse_bans(&bans))
    }

    /// Bans' search: the first name in `query` and every user id in it,
    /// split at commas, as Discord's client splits it.
    pub async fn search_bans(&self, guild: &str, query: &str) -> Result<Vec<server_settings::Ban>> {
        let (ids, names): (Vec<&str>, Vec<&str>) = query
            .split(',')
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .partition(|part| {
                (17..=19).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_digit())
            });
        let ids: Vec<String> = ids.into_iter().map(str::to_owned).collect();
        let bans = self
            .api
            .search_bans(guild, names.first().copied(), &ids)
            .await?;
        Ok(parse_bans(&bans))
    }

    /// A page of a server's audit log, as Discord sends it; see
    /// [`Api::audit_log`].
    pub async fn audit_log(
        &self,
        guild: &str,
        before: Option<&str>,
        user: Option<&str>,
        action: Option<u16>,
        target: Option<&str>,
    ) -> Result<Value> {
        self.api
            .audit_log(guild, before, user, action, target)
            .await
    }

    /// A chunk of Members' search; see [`crate::api::Api::search_members`].
    pub async fn members_search(
        &self,
        guild: &str,
        body: &Value,
    ) -> Result<crate::api::MembersSearch> {
        self.api.search_members(guild, body).await
    }

    pub async fn guild_invites(&self, guild: &str) -> Result<Vec<server_settings::Invite>> {
        let invites = self.api.guild_invites(guild).await?;
        Ok(invites
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(server_settings::parse_invite)
            .collect())
    }

    /// A channel's invites, as Invites in its settings lists them.
    pub async fn channel_invites(&self, channel: &str) -> Result<Vec<server_settings::Invite>> {
        let invites = self.api.channel_invites(channel).await?;
        Ok(invites
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(server_settings::parse_invite)
            .collect())
    }

    pub async fn revoke_invite(&self, code: &str) -> Result<()> {
        self.api.revoke_invite(code).await
    }

    pub async fn guild_emojis(&self, guild: &str) -> Result<Vec<server_settings::GuildEmoji>> {
        let emojis = self.api.guild_emojis(guild).await?;
        Ok(emojis
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(server_settings::parse_emoji)
            .collect())
    }

    /// Adds a custom emoji, `image` a data URI; gives back the emoji.
    pub async fn create_emoji(
        &self,
        guild: &str,
        name: &str,
        image: &str,
    ) -> Result<server_settings::GuildEmoji> {
        let emoji = self.api.create_emoji(guild, name, image).await?;
        server_settings::parse_emoji(&emoji).context("could not understand Discord's answer")
    }

    pub async fn rename_emoji(&self, guild: &str, emoji: &str, name: &str) -> Result<()> {
        self.api.rename_emoji(guild, emoji, name).await.map(drop)
    }

    pub async fn delete_emoji(&self, guild: &str, emoji: &str) -> Result<()> {
        self.api.delete_emoji(guild, emoji).await
    }

    pub async fn guild_stickers(&self, guild: &str) -> Result<Vec<server_settings::GuildSticker>> {
        let stickers = self.api.guild_stickers(guild).await?;
        Ok(stickers
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(server_settings::parse_sticker)
            .collect())
    }

    /// Uploads a sticker: its name, related emoji and description, and the
    /// file by its name, type and bytes.
    pub async fn create_sticker(
        &self,
        guild: &str,
        fields: [(&str, &str); 3],
        file: (&str, &str, &[u8]),
    ) -> Result<()> {
        self.api.create_sticker(guild, fields, file).await.map(drop)
    }

    pub async fn edit_sticker(
        &self,
        guild: &str,
        sticker: &str,
        name: &str,
        tags: &str,
        description: &str,
    ) -> Result<()> {
        let body = serde_json::json!({"name": name, "tags": tags, "description": description});
        self.api.edit_sticker(guild, sticker, &body).await.map(drop)
    }

    pub async fn delete_sticker(&self, guild: &str, sticker: &str) -> Result<()> {
        self.api.delete_sticker(guild, sticker).await
    }

    /// Pauses invites and DMs for `hours`, or resumes them; gives back when
    /// each pause ends, in Unix seconds. A pause whose end is in `kept`
    /// (invites', then DMs') keeps it, `u64::MAX` being none.
    pub async fn pause_server(
        &self,
        guild: &str,
        invites: bool,
        dms: bool,
        hours: u8,
        kept: (Option<u64>, Option<u64>),
    ) -> Result<(Option<u64>, Option<u64>)> {
        // Pause Invites Forever: hours 0 turns on the server's old
        // INVITES_DISABLED, which has no end; any other choice takes it
        // off, a timed pause too, else invites stayed off past its end.
        {
            let guild_now = self.api.guild(guild).await?;
            let mut features: Vec<String> = guild_now["features"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect();
            let had = features.iter().any(|known| known == "INVITES_DISABLED");
            let wanted = invites && kept.0.map_or(hours == 0, |end| end == u64::MAX);
            if had != wanted {
                features.retain(|known| known != "INVITES_DISABLED");
                if wanted {
                    features.push("INVITES_DISABLED".to_owned());
                }
                self.api
                    .modify_guild(guild, &serde_json::json!({"features": features}))
                    .await?;
            }
            if wanted {
                // DMs can't pause for ever: a day. Not through pause_server
                // again, which with invites off would take the pause off.
                // DMs unticked still go through: it lifts a DM pause.
                let hours = if hours == 0 { 24 } else { hours };
                let (_, dms_until) = self
                    .pause_incidents(guild, false, dms, hours, (None, kept.1))
                    .await?;
                return Ok((Some(u64::MAX), dms_until));
            }
        }
        // Forever with DMs alone: DMs pause for a day, as above, not for
        // no time at all.
        let hours = if hours == 0 && dms { 24 } else { hours };
        self.pause_incidents(guild, invites, dms, hours, kept).await
    }

    /// Pauses invites and DMs for `hours` with Discord's incident actions,
    /// or resumes them, each until its end in `kept` while that's ahead;
    /// gives back when each pause ends, in Unix seconds.
    async fn pause_incidents(
        &self,
        guild: &str,
        invites: bool,
        dms: bool,
        hours: u8,
        kept: (Option<u64>, Option<u64>),
    ) -> Result<(Option<u64>, Option<u64>)> {
        let now = chrono::Utc::now();
        let until = |on: bool, kept: Option<u64>| {
            on.then(|| {
                kept.and_then(|end| {
                    chrono::DateTime::<chrono::Utc>::from_timestamp(i64::try_from(end).ok()?, 0)
                })
                .filter(|end| *end > now)
                .unwrap_or_else(|| now + chrono::Duration::hours(i64::from(hours)))
                .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
            })
        };
        let body = serde_json::json!({
            "invites_disabled_until": until(invites, kept.0),
            "dms_disabled_until": until(dms, kept.1),
            "lockdown_duration_hours": (invites || dms).then_some(hours),
        });
        let incidents = self.api.incident_actions(guild, &body).await?;
        Ok(server_settings::parse_incidents(&incidents))
    }

    pub async fn unban(&self, guild: &str, user: &str) -> Result<()> {
        self.api.unban(guild, user).await
    }

    /// A server's AutoMod rules, as Discord sends them.
    pub async fn automod_rules(&self, guild: &str) -> Result<Value> {
        self.api.automod_rules(guild).await
    }

    /// Makes an AutoMod rule, giving it as Discord made it.
    pub async fn create_automod_rule(&self, guild: &str, body: &Value) -> Result<Value> {
        self.api.create_automod_rule(guild, body).await
    }

    /// Changes an AutoMod rule with `body`'s fields, giving it as it now
    /// stands.
    pub async fn edit_automod_rule(&self, guild: &str, rule: &str, body: &Value) -> Result<Value> {
        self.api.modify_automod_rule(guild, rule, body).await
    }

    pub async fn delete_automod_rule(&self, guild: &str, rule: &str) -> Result<()> {
        self.api.delete_automod_rule(guild, rule).await
    }

    /// Sets whether a server's moderators need two-factor authentication,
    /// giving the server's settings as they then stand.
    pub async fn set_mfa_level(
        &self,
        guild: &str,
        level: u8,
    ) -> Result<server_settings::GuildSettings> {
        self.api.set_mfa_level(guild, level).await?;
        self.guild_settings(guild).await
    }

    /// Deletes a server, as its owner.
    pub async fn delete_guild(&self, guild: &str) -> Result<()> {
        self.api.delete_guild(guild).await
    }

    /// Gives a server to another member, as its owner: with the code
    /// Discord emailed, or none when two-factor authentication confirms
    /// it.
    pub async fn transfer_guild(&self, guild: &str, owner: &str, code: Option<&str>) -> Result<()> {
        self.api.transfer_guild(guild, owner, code).await
    }

    /// Has Discord email this account the code that gives a server away.
    pub async fn send_guild_pincode(&self, guild: &str) -> Result<()> {
        self.api.send_guild_pincode(guild).await
    }

    /// What Roles shows: the server's roles in full and how many members
    /// hold each.
    pub async fn roles_page(&self, guild: &str) -> Result<server_settings::Roles> {
        let (settings, counts) =
            tokio::join!(self.api.guild(guild), self.api.role_member_counts(guild));
        Ok(server_settings::parse_roles_page(&settings?, &counts?))
    }

    /// How many members hold each role, by role id.
    pub async fn role_member_counts(&self, guild: &str) -> Result<HashMap<String, u64>> {
        let counts = self.api.role_member_counts(guild).await?;
        Ok(server_settings::parse_roles_page(&Value::Null, &counts).counts)
    }

    /// Moves roles to new positions, as `(id, position)`, then changes one
    /// role with `body`'s fields, as Roles' Save Changes does, in that
    /// order. GUILD_ROLE_UPDATE follows each.
    pub async fn save_roles(
        &self,
        guild: &str,
        positions: &[(String, i64)],
        role: Option<(&str, &Value)>,
    ) -> Result<()> {
        if !positions.is_empty() {
            let positions: Vec<Value> = positions
                .iter()
                .map(|(id, position)| serde_json::json!({"id": id, "position": position}))
                .collect();
            self.api.move_roles(guild, &Value::Array(positions)).await?;
        }
        if let Some((role, body)) = role {
            self.api.modify_role(guild, role, body).await?;
        }
        Ok(())
    }

    /// Makes a role with `body`'s fields, giving it as Discord made it;
    /// GUILD_ROLE_CREATE follows.
    pub async fn create_role(&self, guild: &str, body: &Value) -> Result<server_settings::Role> {
        let role = self.api.create_role(guild, body).await?;
        server_settings::parse_role(&role).context("Discord gave no id for the role")
    }

    /// Deletes a role; GUILD_ROLE_DELETE follows.
    pub async fn delete_role(&self, guild: &str, role: &str) -> Result<()> {
        self.api.delete_role(guild, role).await
    }

    /// Up to 100 members holding a role, by id, whose names, avatars and
    /// roles are known once this answers.
    pub async fn role_members(&self, guild: &str, role: &str) -> Result<Vec<String>> {
        let ids = self.api.role_member_ids(guild, role).await?;
        let ids: Vec<String> = ids
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|id| Some(id.as_str()?.to_owned()))
            .collect();
        self.ask_members(guild, ids.iter().map(String::as_str))
            .await;
        Ok(ids)
    }

    /// A role's Linked Roles requirements, in their groups.
    pub async fn role_requirements(
        &self,
        guild: &str,
        role: &str,
    ) -> Result<Vec<Vec<crate::server_settings::RoleRequirement>>> {
        let answer = self.api.role_connections(guild, role).await?;
        Ok(crate::server_settings::role_requirements(&answer))
    }

    /// Clears a role's Linked Roles requirements.
    pub async fn clear_role_requirements(&self, guild: &str, role: &str) -> Result<()> {
        self.api
            .set_role_connections(guild, role, &serde_json::json!([]))
            .await
            .map(drop)
    }

    /// Gives a role to these members at once.
    pub async fn add_role_members(
        &self,
        guild: &str,
        role: &str,
        members: &[String],
    ) -> Result<()> {
        self.api
            .add_role_members(guild, role, members)
            .await
            .map(drop)
    }

    /// Takes a role from a member, that role alone: setting the member's
    /// other roles instead, as known here, also took away any given since.
    pub async fn remove_role_member(&self, guild: &str, role: &str, user: &str) -> Result<()> {
        self.api.member_role(guild, user, role, false).await
    }

    /// Changes this account's main profile as Discord's client does:
    /// `user`'s fields, its display name, avatar and name style, go to the
    /// user, then `profile`'s, its bio, pronouns, banner, colour and theme,
    /// to its profile, each only when it has any, then the server whose tag
    /// it wears, when that changed, to its own endpoint. USER_UPDATE follows.
    /// The kept profiles go even when a request fails, as those before it
    /// changed what Discord has.
    pub async fn save_main_profile(
        &self,
        user: &Value,
        profile: &Value,
        server_tag: Option<Option<&str>>,
    ) -> Result<()> {
        let saved = async {
            if some(user) {
                self.api.modify_me(user).await?;
            }
            if some(profile) {
                self.api.modify_profile_me(profile).await?;
            }
            if let Some(server) = server_tag {
                self.api.set_server_tag(server).await?;
            }
            Ok(())
        }
        .await;
        self.forget_own_profile(None);
        saved
    }

    /// Drops this account's kept profiles, so they're fetched afresh: in
    /// `guild`, or everywhere once the main profile changed.
    fn forget_own_profile(&self, guild: Option<&str>) {
        let me = self.snapshots.borrow().user_id.clone();
        self.lock_profiles().retain(|kept| {
            Some(&kept.user) != me.as_ref() || guild.is_some_and(|guild| kept.guild != guild)
        });
    }

    /// The layers of the profile frame sold as `sku`, if they were asked
    /// for already: `Some(None)` for a SKU that isn't a frame.
    pub fn kept_frame(&self, sku: &str) -> Option<Option<Arc<[profile::FrameLayer]>>> {
        self.frames
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(sku)
            .cloned()
    }

    /// The layers of the profile frame sold as `sku`, from the shop's
    /// `GET /collectibles-products/{sku}`, asked for once and kept. None for
    /// a SKU that isn't one.
    pub async fn profile_frame(&self, sku: &str) -> Result<Option<Arc<[profile::FrameLayer]>>> {
        if let Some(kept) = self.kept_frame(sku) {
            return Ok(kept);
        }
        let product = self.api.collectibles_product(sku).await?;
        let frame = profile::frame(&product).map(Arc::from);
        if frame.is_none() {
            tracing::info!(sku, "the shop has no profile frame with this SKU");
        }
        self.frames
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(sku.to_owned(), frame.clone());
        self.keep_frames().await;
        Ok(frame)
    }

    /// Reads the profile frames kept on disk, so the cards show theirs at
    /// once, and asks the shop's catalog for every frame and profile effect
    /// it sells once what is kept is a day old, keeping what came for the
    /// next start: the effects in a file of their own, read one at a time
    /// by [`Self::profile_effect`].
    pub async fn load_profile_frames(&self) {
        use std::sync::atomic::Ordering;
        let kept = tokio::task::spawn_blocking(cache::profile_frames)
            .await
            .ok()
            .flatten()
            .unwrap_or_default();
        self.frames_fetched.store(kept.fetched, Ordering::Relaxed);
        {
            let mut frames = self
                .frames
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            for (sku, layers) in kept.frames {
                frames.entry(sku).or_insert_with(|| layers.map(Arc::from));
            }
        }
        let effects_kept = tokio::task::spawn_blocking(cache::profile_effects_kept)
            .await
            .unwrap_or(false);
        if cache::profile_frames_are_fresh(kept.fetched) && effects_kept {
            return;
        }
        tokio::time::sleep(frames_wait(kept.fetched, effects_kept)).await;
        let answer = match self.api.collectibles_categories().await {
            Ok(answer) => answer,
            Err(error) => {
                tracing::warn!(%error, "could not fetch the shop's profile frames");
                return;
            }
        };
        let found = match profile::shop_collectibles(&answer) {
            Ok(found) => found,
            Err(error) => {
                tracing::warn!(%error, "could not read the shop's profile frames");
                return;
            }
        };
        drop(answer);
        tracing::info!(
            frames = found.frames.len(),
            effects = found.effects.len(),
            "fetched the shop's profile frames and effects"
        );
        // A catalog without frames was read wrong, or came short: the next
        // start asks again.
        if found.frames.is_empty() {
            return;
        }
        let effects = found.effects;
        if !effects.is_empty() {
            let _ =
                tokio::task::spawn_blocking(move || cache::keep_profile_effects(&effects)).await;
        }
        {
            let mut frames = self
                .frames
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            for (sku, layers) in found.frames {
                frames.insert(sku, Some(Arc::from(layers)));
            }
        }
        self.frames_fetched
            .store(cache::now_millis(), Ordering::Relaxed);
        self.keep_frames().await;
    }

    /// Whether the profile frames were asked for this session, as they are at
    /// the start while Show profile frames is on.
    pub fn frames_loaded(&self) -> bool {
        self.frames_fetched
            .load(std::sync::atomic::Ordering::Relaxed)
            != u64::MAX
    }

    /// Writes the profile frames known to disk, once those kept there were
    /// read.
    async fn keep_frames(&self) {
        let fetched = self
            .frames_fetched
            .load(std::sync::atomic::Ordering::Relaxed);
        if fetched == u64::MAX {
            return;
        }
        let kept = cache::KeptFrames {
            fetched,
            frames: self
                .frames
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .iter()
                .map(|(sku, layers)| (sku.clone(), layers.as_deref().map(<[_]>::to_vec)))
                .collect(),
        };
        let _ = tokio::task::spawn_blocking(move || cache::keep_profile_frames(&kept)).await;
    }

    /// The profile effect sold as `sku`: its layers, from the shop's catalog
    /// kept on disk, else from the shop's product, kept for the next few
    /// cards. None for a SKU that isn't one.
    pub async fn profile_effect(&self, sku: &str) -> Result<Option<Arc<profile_effect::Effect>>> {
        let lock = || {
            self.effects
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
        };
        if let Some(kept) = lock().iter().find(|effect| effect.sku == sku) {
            return Ok(Some(kept.clone()));
        }
        let pick = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.subsec_nanos() as usize);
        let asked = sku.to_owned();
        let kept = tokio::task::spawn_blocking(move || cache::profile_effect(&asked))
            .await
            .ok()
            .flatten();
        let effect = match kept {
            Some(kept) => kept.effect(sku, pick),
            None => {
                let asked = Instant::now();
                let product = self.api.collectibles_product(sku).await?;
                let Some(effect) = profile_effect::parse(sku, &product, pick) else {
                    tracing::info!(sku, "the shop has no profile effect with this SKU");
                    return Ok(None);
                };
                tracing::info!(
                    sku,
                    layers = effect.layers.len(),
                    ms = asked.elapsed().as_millis() as u64,
                    "fetched a profile effect"
                );
                effect
            }
        };
        let effect = Arc::new(effect);
        let mut kept = lock();
        kept.retain(|old| old.sku != sku);
        kept.push(effect.clone());
        if kept.len() > EFFECTS {
            kept.remove(0);
        }
        Ok(Some(effect))
    }

    fn lock_feed_place(&self) -> std::sync::MutexGuard<'_, FeedPlace> {
        self.feed_place
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn lock_profiles(&self) -> std::sync::MutexGuard<'_, Vec<Kept>> {
        self.profiles
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn lock_tag_servers(&self) -> std::sync::MutexGuard<'_, Vec<KeptServer>> {
        self.tag_servers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Accepts a message request, or ignores it. The DM list changes when
    /// Discord confirms it.
    pub async fn answer_request(&self, channel: &str, accept: bool) -> Result<()> {
        if accept {
            self.api.accept_request(channel).await
        } else {
            self.api.ignore_request(channel).await
        }
    }

    /// Removes someone's reaction, as a moderator; `emoji` is in the API's
    /// form.
    pub async fn remove_reaction(
        &self,
        channel: &str,
        id: &str,
        emoji: &str,
        user: &str,
    ) -> Result<()> {
        self.api.remove_reaction(channel, id, emoji, user).await
    }

    /// Removes every reaction to a message, or every one of `emoji`, in
    /// the API's form, as a moderator.
    pub async fn remove_reactions(
        &self,
        channel: &str,
        id: &str,
        emoji: Option<&str>,
    ) -> Result<()> {
        self.api.remove_reactions(channel, id, emoji).await
    }

    /// Removes a message's embeds for everyone, keeping its other flags.
    pub async fn suppress_embeds(&self, channel: &str, id: &str, flags: u64) -> Result<()> {
        self.api
            .set_message_flags(channel, id, flags | crate::message::SUPPRESS_EMBEDS)
            .await
    }

    /// Adds or removes this account's reaction; `emoji` is in the API's form.
    pub async fn react(&self, channel: &str, id: &str, emoji: &str, add: bool) -> Result<()> {
        self.api.react(channel, id, emoji, add).await
    }

    /// Adds or removes this account's super reaction, as [`Self::react`] does
    /// a plain one.
    pub async fn super_react(&self, channel: &str, id: &str, emoji: &str, add: bool) -> Result<()> {
        self.api.super_react(channel, id, emoji, add).await
    }

    /// Shows others that this account is typing in `channel`, for about ten seconds.
    pub async fn typing(&self, channel: &str) -> Result<()> {
        self.api.typing(channel).await
    }

    /// Rings the others in a DM or group DM call this account started, as
    /// Discord's client does: in a DM, a friend at once, and anyone else only
    /// if Discord says they may be rung. Returns whether it rang.
    pub async fn ring(&self, channel: &str) -> Result<bool> {
        let stranger = {
            let snapshot = self.snapshots.borrow();
            snapshot
                .conversations
                .iter()
                .find(|conversation| conversation.id == channel)
                .and_then(|conversation| conversation.person.clone())
                .is_some_and(|person| !snapshot.friends.contains(&person))
        };
        if stranger && !self.api.ringable(channel).await? {
            return Ok(false);
        }
        self.api.ring(channel).await?;
        Ok(true)
    }

    /// Rings `users` for the call going on in a group DM they were added to.
    pub async fn ring_people(&self, channel: &str, users: &[String]) -> Result<()> {
        self.api.ring_people(channel, users).await
    }

    /// Ends this login's session on Discord; the token stops working.
    pub async fn logout(&self) -> Result<()> {
        self.api.logout().await
    }

    /// Starts a stage on `channel` of `guild` with `topic`, as its
    /// moderator, and makes this account one of its speakers, as Discord's
    /// client does; `notify` tells @everyone it started.
    pub async fn start_stage(
        &self,
        guild: &str,
        channel: &str,
        topic: &str,
        notify: bool,
    ) -> Result<()> {
        self.api
            .create_stage_instance(channel, topic, notify)
            .await?;
        self.become_speaker(guild, channel).await
    }

    /// Changes a live stage's topic.
    pub async fn edit_stage_topic(&self, channel: &str, topic: &str) -> Result<()> {
        self.api.edit_stage_instance(channel, topic).await.map(drop)
    }

    /// Ends a live stage.
    pub async fn end_stage(&self, channel: &str) -> Result<()> {
        self.api.delete_stage_instance(channel).await
    }

    /// Asks to speak on the stage this account is in the audience of, now,
    /// or lowers the hand.
    pub async fn request_to_speak(&self, guild: &str, channel: &str, raise: bool) -> Result<()> {
        let at =
            raise.then(|| chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true));
        let body = json!({"channel_id": channel, "request_to_speak_timestamp": at});
        self.api.modify_own_voice_state(guild, &body).await
    }

    /// Makes this account a speaker on the stage it's in: accepting an
    /// invitation to speak, or as a moderator.
    pub async fn become_speaker(&self, guild: &str, channel: &str) -> Result<()> {
        let body = json!({
            "channel_id": channel,
            "suppress": false,
            "request_to_speak_timestamp": null,
        });
        self.api.modify_own_voice_state(guild, &body).await
    }

    /// Moves this account to the audience of the stage it's in, or declines
    /// an invitation to speak.
    pub async fn move_to_audience(&self, guild: &str, channel: &str) -> Result<()> {
        let body = json!({"channel_id": channel, "suppress": true});
        self.api.modify_own_voice_state(guild, &body).await
    }

    /// Invites someone in a stage's audience to speak, or moves a speaker
    /// to the audience, as its moderator.
    pub async fn set_speaker(
        &self,
        guild: &str,
        channel: &str,
        user: &str,
        speak: bool,
    ) -> Result<()> {
        let body = json!({"channel_id": channel, "suppress": !speak});
        self.api.modify_voice_state(guild, user, &body).await
    }

    /// The devices signed in to this account, as Discord's Devices settings
    /// list them.
    pub async fn devices(&self) -> Result<Vec<crate::security::Device>> {
        Ok(crate::security::devices(&self.api.auth_sessions().await?))
    }

    /// Signs devices out of this account by their sessions' hashes. Discord
    /// may hold it back for two-factor authentication: see
    /// [`Self::stepping_up`].
    pub async fn log_out_devices(&self, hashes: &[String]) -> Result<()> {
        self.api.logout_sessions(hashes).await
    }

    /// Whether another account has the username `username`.
    pub async fn username_taken(&self, username: &str) -> Result<bool> {
        self.api.username_taken(username).await
    }

    /// Changes this account's username, confirmed by its password.
    pub async fn change_username(&self, username: &str, password: &str) -> Result<()> {
        let body = json!({"username": username, "password": password});
        let answer = self.api.modify_account(&body).await?;
        self.take_login(&answer).await;
        Ok(())
    }

    /// Changes this account's password. Discord ends every login and gives
    /// this one a new one, which BACKCORD keeps in their place.
    pub async fn change_password(&self, current: &str, new: &str) -> Result<()> {
        let body = json!({"password": current, "new_password": new});
        let answer = self.api.modify_account(&body).await?;
        if !self.take_login(&answer).await {
            bail!("Discord changed the password but gave no new login. Link your account again.");
        }
        Ok(())
    }

    /// Changes this account's email address, confirmed by its password and,
    /// when the old address was verified, the token its emailed code gave.
    pub async fn change_email(
        &self,
        email: &str,
        password: &str,
        email_token: Option<&str>,
    ) -> Result<()> {
        let mut body = json!({"email": email, "password": password});
        if let Some(token) = email_token {
            body["email_token"] = json!(token);
        }
        let answer = self.api.modify_account(&body).await?;
        self.take_login(&answer).await;
        Ok(())
    }

    /// Has Discord email a code to this account's verified address, to
    /// change it.
    pub async fn send_email_code(&self) -> Result<()> {
        self.api.email_change_challenge().await
    }

    /// Trades the code Discord emailed for the token that changes the
    /// address.
    pub async fn verify_email_code(&self, code: &str) -> Result<String> {
        self.api.verify_email_code(code).await
    }

    /// Checks the password before two-factor authentication's setup goes
    /// on to the secret, as Discord's client does.
    pub async fn check_totp_password(&self, password: &str) -> Result<()> {
        match self.api.enable_totp(&json!({"password": password})).await {
            Err(error) if api::code(&error) == Some(crate::security::PASSWORD_CHECKED) => Ok(()),
            Err(error) => Err(error),
            // Discord turned it on without a secret, which it doesn't do.
            Ok(_) => bail!("Discord didn't ask for the authenticator app's code."),
        }
    }

    /// Turns two-factor authentication on with the authenticator app given
    /// `secret`, confirmed by a code from it; the backup codes come back,
    /// and the new login Discord gives is kept.
    pub async fn enable_totp(
        &self,
        password: &str,
        secret: &str,
        code: &str,
    ) -> Result<Vec<crate::security::BackupCode>> {
        let body = json!({"password": password, "secret": secret, "code": code});
        let answer = self.api.enable_totp(&body).await?;
        self.take_login(&answer).await;
        Ok(crate::security::backup_codes(&answer))
    }

    /// Turns two-factor authentication off; Discord asks to confirm it with
    /// two-factor authentication first ([`Self::stepping_up`]).
    pub async fn disable_totp(&self) -> Result<()> {
        let answer = self.api.disable_totp().await?;
        self.take_login(&answer).await;
        Ok(())
    }

    /// Has Discord email the key that shows the backup codes, once the
    /// password is right; the nonce that shows them comes back.
    pub async fn backup_codes_challenge(&self, password: &str) -> Result<String> {
        self.api.backup_codes_challenge(password).await
    }

    /// The backup codes, with the emailed key and the nonce.
    pub async fn backup_codes(
        &self,
        key: &str,
        nonce: &str,
    ) -> Result<Vec<crate::security::BackupCode>> {
        let answer = self.api.backup_codes(key, nonce).await?;
        Ok(crate::security::backup_codes(&answer))
    }

    /// What Discord's account settings read of the account, with its
    /// security keys; keys Discord won't list are none.
    pub async fn account_info(
        &self,
    ) -> Result<(
        crate::security::AccountInfo,
        Vec<crate::security::SecurityKey>,
    )> {
        let (user, keys) = tokio::join!(self.api.current_user(), self.api.webauthn_credentials());
        let keys = keys.map_or_else(
            |error| {
                tracing::debug!(%error, "Discord didn't list the security keys");
                vec![]
            },
            |keys| crate::security::security_keys(&keys),
        );
        Ok((crate::security::account_info(&user?), keys))
    }

    /// Renames a security key, 1 to 32 characters. Discord may hold it
    /// back for two-factor authentication: see [`Self::stepping_up`].
    pub async fn rename_security_key(&self, id: &str, name: &str) -> Result<()> {
        self.api.rename_webauthn_credential(id, name).await
    }

    /// Finds the login another device's QR code started, by the
    /// fingerprint in its link; the handshake token that answers it.
    pub async fn remote_login(&self, fingerprint: &str) -> Result<String> {
        self.api.remote_auth_session(fingerprint).await
    }

    /// Approves the login a handshake token stands for, signing the other
    /// device in, or turns it down.
    pub async fn answer_remote_login(&self, handshake: &str, approve: bool) -> Result<()> {
        self.api.remote_auth_answer(handshake, approve).await
    }

    /// Starts adding a passkey or security key: Discord's ticket and the
    /// options [`crate::webauthn::register`] makes it for. Discord may hold
    /// it back for two-factor authentication: see [`Self::stepping_up`].
    pub async fn start_security_key(&self) -> Result<(String, String)> {
        self.api.start_webauthn_credential().await
    }

    /// Adds the passkey made for `ticket`, named `name`. A first one turns
    /// two-factor authentication on: its backup codes come back, and the
    /// new login Discord gives is kept.
    pub async fn finish_security_key(
        &self,
        name: &str,
        ticket: &str,
        credential: &str,
    ) -> Result<Vec<crate::security::BackupCode>> {
        let answer = self
            .api
            .finish_webauthn_credential(name, ticket, credential)
            .await?;
        self.take_login(&answer).await;
        Ok(crate::security::backup_codes(&answer))
    }

    /// The App Directory's categories.
    pub async fn directory_categories(&self) -> Result<Vec<crate::app_directory::Category>> {
        let answer = self.api.directory_categories().await?;
        Ok(crate::app_directory::categories(&answer))
    }

    /// A SKU of an app's store a premium button offers, and the payment
    /// methods it could be bought through.
    pub async fn app_sku(
        &self,
        sku: &str,
    ) -> Result<(crate::app_store::AppSku, Vec<crate::shop::PaymentSource>)> {
        let (listing, sources) =
            tokio::join!(self.api.published_listing(sku), self.api.payment_sources());
        let found =
            crate::app_store::listing(&listing?).context("Discord's store has no such item.")?;
        Ok((found, crate::shop::payment_sources(&sources?)))
    }

    /// A tab of Server Insights over the last four weeks: each of its lists
    /// asked at once. A list that fails leaves its charts empty; if they
    /// all do, the first one's error is the tab's (no View Server
    /// Insights, or a server too small for them).
    pub async fn insights(
        &self,
        guild: &str,
        tab: crate::insights::Tab,
    ) -> Result<crate::insights::Insights> {
        let query = crate::insights::query(chrono::Utc::now());
        let sources = crate::insights::sources(tab);
        let answers = futures_util::future::join_all(
            sources
                .iter()
                .map(|source| self.api.guild_analytics(guild, source.path, &query)),
        )
        .await;
        if let Some(Err(_)) = answers.first()
            && answers.iter().all(Result::is_err)
        {
            return Err(answers.into_iter().find_map(Result::err).expect("an error"));
        }
        let answers: Vec<Value> = answers
            .into_iter()
            .map(|answer| answer.unwrap_or(Value::Null))
            .collect();
        Ok(crate::insights::read(tab, &answers))
    }

    /// A page of the App Directory's search: by words (at most 100
    /// characters), in a category or all.
    pub async fn directory_search(
        &self,
        query: &str,
        category: Option<u64>,
        page: u32,
    ) -> Result<crate::app_directory::Page> {
        let query: String = query
            .trim()
            .chars()
            .take(crate::app_directory::QUERY_LENGTH)
            .collect();
        let answer = self.api.directory_search(&query, category, page).await?;
        Ok(crate::app_directory::page(&answer))
    }

    /// An app's page in the App Directory.
    pub async fn directory_application(
        &self,
        application: &str,
    ) -> Result<crate::app_directory::Details> {
        let answer = self.api.directory_application(application).await?;
        crate::app_directory::details(&answer)
            .ok_or_else(|| anyhow::anyhow!("Discord's App Directory has no such app."))
    }

    /// Removes a security key. Discord may hold it back for two-factor
    /// authentication: see [`Self::stepping_up`].
    pub async fn remove_security_key(&self, id: &str) -> Result<()> {
        self.api.delete_webauthn_credential(id).await
    }

    /// Has Discord text a code to `phone`, the first step of adding it.
    pub async fn send_phone_code(&self, phone: &str) -> Result<()> {
        let body = json!({"phone": phone, "change_phone_reason": "user_settings_update"});
        self.api.add_phone(&body).await
    }

    /// Trades the code texted to `phone` for the token that adds it.
    pub async fn verify_phone(&self, phone: &str, code: &str) -> Result<String> {
        self.api.verify_phone(phone, code).await
    }

    /// Adds the phone number the token stands for, confirmed by the
    /// password.
    pub async fn add_phone(&self, token: &str, password: &str) -> Result<()> {
        let body = json!({
            "phone_token": token,
            "password": password,
            "change_phone_reason": "user_settings_update",
        });
        self.api.add_phone(&body).await
    }

    /// Removes the account's phone number. Discord may hold it back for
    /// two-factor authentication.
    pub async fn remove_phone(&self, password: &str) -> Result<()> {
        self.api.remove_phone(password).await
    }

    /// Turns codes texted to the phone on or off for two-factor
    /// authentication. Discord may hold it back for it.
    pub async fn set_sms_mfa(&self, on: bool, password: &str) -> Result<()> {
        self.api.sms_mfa(on, password).await
    }

    /// Disables the account, or with `delete` deletes it; Discord ends
    /// every login. It may hold it back for two-factor authentication.
    pub async fn remove_account(&self, delete: bool, password: &str) -> Result<()> {
        self.api.remove_account(delete, password).await
    }

    /// Has Discord send the link that verifies the email again.
    pub async fn resend_verification(&self) -> Result<()> {
        self.api.resend_verification().await
    }

    /// Agrees again to Discord's Terms of Service and Privacy Policy, as
    /// the `AGREEMENTS` required action asks.
    pub async fn accept_agreements(&self) -> Result<()> {
        self.api.accept_agreements().await
    }

    /// The account's connections to other services.
    pub async fn connections(&self) -> Result<Vec<crate::connections::Connection>> {
        Ok(crate::connections::connections(
            &self.api.connections().await?,
        ))
    }

    /// Turns one of a connection's choices on or off; the connection as
    /// Discord changed it comes back.
    pub async fn change_connection(
        &self,
        kind: &str,
        id: &str,
        setting: crate::connections::Setting,
        on: bool,
    ) -> Result<crate::connections::Connection> {
        let answer = self
            .api
            .change_connection(kind, id, &setting.body(on))
            .await?;
        crate::connections::connection(&answer).context("Discord's answer had no connection")
    }

    /// Unlinks a connection.
    pub async fn disconnect(&self, kind: &str, id: &str) -> Result<()> {
        self.api.delete_connection(kind, id).await
    }

    /// The page on a service that links an account of it to this one.
    pub async fn connect_page(&self, kind: &str) -> Result<String> {
        self.api.authorize_connection(kind).await
    }

    /// The applications this account authorized.
    pub async fn authorized_apps(&self) -> Result<Vec<crate::connections::Authorization>> {
        Ok(crate::connections::authorizations(
            &self.api.oauth_tokens().await?,
        ))
    }

    /// Revokes an application's authorization.
    pub async fn deauthorize(&self, id: &str) -> Result<()> {
        self.api.delete_oauth_token(id).await
    }

    /// This account's Server Boosts, used or not.
    pub async fn boost_slots(&self) -> Result<Vec<crate::inventory::BoostSlot>> {
        Ok(crate::inventory::boost_slots(
            &self.api.boost_slots().await?,
        ))
    }

    /// A server's boosts: who gave them, and how many are spent. Without
    /// the perks' prices, those Discord's page gives count.
    pub async fn guild_boosts(&self, guild: &str) -> Result<crate::boosts::GuildBoosts> {
        let (given, perks, settings) = tokio::join!(
            self.api.guild_boosts(guild),
            self.api.guild_powerups(guild),
            self.guild_settings(guild)
        );
        let settings = settings?;
        let spent = perks
            .ok()
            .and_then(|perks| crate::boosts::spent(&perks))
            .filter(|spent| *spent > 0)
            .or_else(|| crate::boosts::spent_on(settings.premium_tier, &settings.features));
        let (given, refused) = match given {
            Ok(given) => (crate::boosts::boosts(&given), None),
            Err(error) => (Vec::new(), Some(error.to_string())),
        };
        Ok(crate::boosts::GuildBoosts {
            given,
            refused,
            features: settings.features,
            spent,
        })
    }

    /// Puts the boost `slot` on the server `guild`, moving it from the
    /// one it boosted.
    pub async fn apply_boost(&self, guild: &str, slot: &str) -> Result<()> {
        self.api.apply_boosts(guild, &[slot]).await.map(drop)
    }

    /// Cancels a boost at the end of the billing period, or with `cancel`
    /// false keeps it again; the boost as changed comes back.
    pub async fn cancel_boost(
        &self,
        slot: &str,
        cancel: bool,
    ) -> Result<crate::inventory::BoostSlot> {
        let answer = self.api.cancel_boost_slot(slot, cancel).await?;
        crate::inventory::boost_slot(&answer).context("Discord's answer had no boost")
    }

    /// The gifts this account may give, by kind, each with the links made
    /// for it that still work.
    pub async fn gifts(&self) -> Result<Vec<crate::inventory::Gifts>> {
        let (giftable, codes) =
            tokio::try_join!(self.api.giftable_entitlements(), self.api.gift_codes())?;
        Ok(crate::inventory::gifts(
            crate::inventory::giftables(&giftable),
            crate::inventory::gift_codes(&codes),
            now_ms(),
        ))
    }

    /// Makes a link for one of the gifts of `sku` and `plan`.
    pub async fn make_gift_code(
        &self,
        sku: &str,
        plan: Option<&str>,
    ) -> Result<crate::inventory::GiftCode> {
        let answer = self.api.create_gift_code(sku, plan).await?;
        crate::inventory::gift_code(&answer).context("Discord's answer had no gift link")
    }

    /// Revokes a gift link this account made.
    pub async fn revoke_gift_code(&self, code: &str) -> Result<()> {
        self.api.revoke_gift_code(code).await
    }

    /// The account's latest data request, if it made one.
    pub async fn harvest(&self) -> Result<Option<crate::data_privacy::Harvest>> {
        Ok(crate::data_privacy::harvest(&self.api.harvest().await?))
    }

    /// Asks for a copy of the account's data: the kinds chosen from
    /// [`crate::data_privacy::BACKENDS`], all of them when every one is.
    pub async fn request_harvest(&self, backends: &[&str]) -> Result<crate::data_privacy::Harvest> {
        let body = crate::data_privacy::harvest_body(backends);
        let answer = self.api.request_harvest(&body).await?;
        crate::data_privacy::harvest(&answer).context("Discord's answer had no data request")
    }

    /// The consents to use the account's data.
    pub async fn consents(&self) -> Result<crate::data_privacy::Consents> {
        Ok(crate::data_privacy::consents(&self.api.consents().await?))
    }

    /// Grants or revokes the consent to personalize Discord
    /// (`personalization`) or to improve it (`usage_statistics`).
    pub async fn set_consent(
        &self,
        consent: &str,
        on: bool,
    ) -> Result<crate::data_privacy::Consents> {
        let answer = self.api.set_consent(consent, on).await?;
        Ok(crate::data_privacy::consents(&answer))
    }

    /// The kinds of email the account takes.
    pub async fn email_settings(&self) -> Result<crate::data_privacy::EmailSettings> {
        Ok(crate::data_privacy::email_settings(
            &self.api.email_settings().await?,
        ))
    }

    /// Turns a kind of email on or off.
    pub async fn set_email_category(
        &self,
        category: &str,
        on: bool,
    ) -> Result<crate::data_privacy::EmailSettings> {
        let answer = self.api.set_email_category(category, on).await?;
        Ok(crate::data_privacy::email_settings(&answer))
    }

    /// The report menu of a kind (see [`crate::reporting::KINDS`]), as Discord
    /// sent it.
    pub async fn report_menu(&self, kind: &str) -> Result<Value> {
        anyhow::ensure!(
            crate::reporting::KINDS.contains(&kind),
            "no report menu for {kind}"
        );
        self.api.report_menu(kind).await
    }

    /// Posts a report to the menu's `postback_url`, if it names the report
    /// endpoint of the menu's type; Discord's answer has the report's id.
    pub async fn submit_report(
        &self,
        postback_url: &str,
        kind: &str,
        body: &Value,
    ) -> Result<Value> {
        let path = crate::reporting::postback_path(postback_url, kind)
            .context("the report menu's postback isn't Discord's report endpoint")?;
        self.api.submit_report(&path, body).await
    }

    /// Family Center's links and the week's activity.
    pub async fn family_center(&self) -> Result<crate::family_center::Overview> {
        Ok(crate::family_center::overview(
            &self.api.family_center().await?,
        ))
    }

    /// The code a parent links this teen's account with.
    pub async fn family_link_code(&self) -> Result<crate::family_center::Code> {
        crate::family_center::code(&self.api.family_link_code().await?)
            .context("Discord's answer had no code")
    }

    /// Changes a Family Center link, or asks for one.
    pub async fn change_family_link(&self, change: &crate::family_center::Change) -> Result<()> {
        self.api.change_family_link(change).await
    }

    /// The account's standing and violations.
    pub async fn safety_hub(&self) -> Result<crate::safety_hub::SafetyHub> {
        Ok(crate::safety_hub::safety_hub(&self.api.safety_hub().await?))
    }

    /// Asks Discord to review a violation.
    pub async fn request_review(&self, violation: &str, signal: u8, note: &str) -> Result<()> {
        self.api.request_review(violation, signal, note).await
    }

    /// The page that confirms the account's age with Discord's partner.
    pub async fn verify_age(&self) -> Result<String> {
        self.api.verify_age().await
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

    /// Sends a friend request to whoever has this username.
    pub async fn add_friend_by_username(&self, username: &str) -> Result<()> {
        self.api.add_friend_by_username(username).await
    }

    /// Sets or clears the custom status, everywhere this account is signed
    /// in, and shows it from this session. The change is made as this is
    /// called, so changes go in the order they were asked for.
    pub fn set_custom_status(
        &self,
        custom: Option<CustomStatus>,
    ) -> impl Future<Output = Result<()>> + Send + 'static {
        self.change_status_settings(
            move |current| settings::write_custom(current, custom.as_ref(), now_ms()),
            |now| Request::CustomStatus(now.custom.flatten()),
        )
    }

    /// Sets the status, `online`, `idle`, `dnd` or `invisible`, everywhere
    /// this account is signed in, and shows it from this session.
    pub fn set_status(&self, status: &str) -> impl Future<Output = Result<()>> + Send + 'static {
        self.set_status_until(status, None)
    }

    /// Sets the status until `until`, in Unix milliseconds, as Discord's
    /// "For 1 Hour" and the like do, after which it goes back to online;
    /// with none, until it's changed.
    pub fn set_status_until(
        &self,
        status: &str,
        until: Option<u64>,
    ) -> impl Future<Output = Result<()>> + Send + 'static {
        let status = status.to_owned();
        self.change_status_settings(
            move |current| settings::write_status_until(current, &status, until, now_ms()),
            move |now| Request::Status(now.status.unwrap_or_else(|| "online".into()), until),
        )
    }

    /// Makes a change to the privacy and safety settings, everywhere this
    /// account is signed in; Discord's settings update brings it back.
    pub async fn set_privacy(&self, change: crate::privacy::Change) -> Result<()> {
        let current = self.api.user_settings().await?;
        self.api
            .set_user_settings(&crate::privacy::write(&current, &change))
            .await
    }

    /// Asks the linked Spotify's player to play, pause, skip or like, for
    /// BACKCORD's own player.
    pub fn spotify(&self, control: crate::SpotifyControl) {
        let _ = self.spotify_controls.send(control);
    }

    /// Shares the game this account plays, everywhere it's signed in, or
    /// stops sharing it. Stopping ends game detection and Rich Presence.
    pub fn set_show_game(&self, shown: bool) -> impl Future<Output = Result<()>> + Send + 'static {
        self.change_status_settings(
            move |current| settings::write_show_game(current, shown),
            move |now| Request::ShowGame(now.show_game.unwrap_or(shown)),
        )
    }

    /// Moves a server or a folder, by its id, before another (or last), as
    /// dragging it on Discord's server list does: shown at once, then kept
    /// in the account's settings, everywhere it's signed in.
    pub fn move_server(
        &self,
        moved: &str,
        before: Option<&str>,
        into: Option<&str>,
    ) -> impl Future<Output = Result<()>> + Send + 'static {
        let moved_list = {
            let snapshot = self.snapshots.borrow();
            let entries = settings::server_entries(
                snapshot
                    .servers
                    .iter()
                    .map(|server| server.server.id.as_str()),
                &snapshot.folders,
            );
            match into {
                // Dropped onto a server or folder: into a folder.
                Some(target) => settings::join_in_list(&entries, moved, target, new_folder_id()),
                None => settings::move_in_list(&entries, moved, before),
            }
        };
        if let Some(list) = moved_list {
            let _ = self.requests.send(Request::ServerList(list.clone()));
            // Moves close together go to Discord as one, the last.
            self.server_lists.send_replace(Some(list));
        }
        std::future::ready(Ok(()))
    }

    /// Names and colours a folder of the server list, by its id, as
    /// Discord's Folder Settings does: no name, or no colour for Discord's
    /// default. Shown at once, then kept in the account's settings,
    /// everywhere it's signed in, with the moves.
    pub fn set_folder(
        &self,
        folder: &str,
        name: Option<&str>,
        color: Option<u32>,
    ) -> impl Future<Output = Result<()>> + Send + 'static {
        let changed = {
            let snapshot = self.snapshots.borrow();
            let entries = settings::server_entries(
                snapshot
                    .servers
                    .iter()
                    .map(|server| server.server.id.as_str()),
                &snapshot.folders,
            );
            settings::set_folder_in_list(&entries, folder, name, color)
        };
        if let Some(list) = changed {
            let _ = self.requests.send(Request::ServerList(list.clone()));
            self.server_lists.send_replace(Some(list));
        }
        std::future::ready(Ok(()))
    }

    /// Sets the Favorites, in order, as Discord's Favorites server arranges
    /// them: shown at once, then kept in the account's settings, everywhere
    /// it's signed in, the rest of the Favorites' settings as they came.
    /// Changes close together go to Discord as one, the last.
    pub fn set_favorites(&self, items: Vec<crate::favorites::Favorite>) {
        let favorites = crate::favorites::Favorites {
            items,
            rest: self.snapshots.borrow().favorites.rest.clone(),
        };
        if *self.snapshots.borrow().favorites == favorites {
            return;
        }
        let _ = self.requests.send(Request::Favorites(favorites.clone()));
        self.favorite_lists.send_replace(Some(favorites));
    }

    /// Changes the settings' `status` with `change`, then has the session
    /// show `then` of them. As Discord's client does, the change starts from
    /// the settings Discord last sent, not from a request for them, and
    /// joins those still on their way: each PATCH carries the whole `status`
    /// as it now stands, since Discord resets what a write of it leaves out,
    /// so however the writes are ordered the last carries every change.
    fn change_status_settings(
        &self,
        change: impl FnOnce(&[u8]) -> Vec<u8>,
        then: impl FnOnce(settings::StatusSettings) -> Request + Send + 'static,
    ) -> impl Future<Output = Result<()>> + Send + 'static {
        let changed = {
            let sent = self.snapshots.borrow().status_settings.clone();
            let mut pending = self.status_writes.lock();
            // Discord's settings start it, unless this session's changes
            // are still on their way or newer than what Discord last sent:
            // told by whether it sent them anew, since another device may
            // have put them back just as they were.
            let same = match (&pending.seen, &sent) {
                (Some(seen), Some(sent)) => Arc::ptr_eq(seen, sent),
                (None, None) => true,
                _ => false,
            };
            if pending.writing == 0 && (pending.status.is_none() || !same) {
                pending.status = sent.as_deref().map(<[u8]>::to_vec);
                pending.seen = sent;
                // Another device changed them since the last PATCH: the same
                // change again is to go, not be taken for one already there.
                if pending.sent != pending.status {
                    pending.sent = None;
                }
            }
            match pending.status.as_deref().map(change) {
                Some(status) => {
                    pending.status = Some(status);
                    pending.writing += 1;
                    Ok(())
                }
                None => Err(anyhow!("Discord hasn't sent this account's settings yet")),
            }
        };
        let (api, writes, requests) = (
            self.api.clone(),
            self.status_writes.clone(),
            self.requests.clone(),
        );
        async move {
            changed?;
            let _turn = writes.sending.lock().await;
            let (status, unsent) = {
                let pending = writes.lock();
                let status = pending.status.clone().unwrap_or_default();
                let unsent = pending.sent.as_ref() != Some(&status);
                (status, unsent)
            };
            // One before it sent this change with its own.
            let result = if unsent {
                api.set_user_settings(&settings::encode_status(&status))
                    .await
            } else {
                Ok(())
            };
            {
                let mut pending = writes.lock();
                pending.writing -= 1;
                match &result {
                    Ok(()) => pending.sent = Some(status.clone()),
                    // What didn't go through starts from Discord's again.
                    Err(_) if pending.writing == 0 => {
                        pending.status = None;
                        pending.sent = None;
                    }
                    Err(_) => {}
                }
            }
            result?;
            let _ = requests.send(then(settings::read(&settings::encode_status(&status))));
            Ok(())
        }
    }

    /// Tells the session nobody has used BACKCORD since `since`, in Unix
    /// milliseconds, or `None` once someone does. As in the web client, the
    /// session then goes AFK after the account's AFK timeout, so Discord
    /// sends notifications to the phone, and shows idle after 10 minutes
    /// if `show_idle`. Only this session's presence changes, not the status
    /// setting.
    pub fn set_inactive(&self, since: Option<u64>, show_idle: bool) {
        let _ = self.requests.send(Request::Inactive(since, show_idle));
    }

    /// The GIF picker's home: trending terms with a GIF each.
    pub async fn gifs_trending(&self) -> Result<crate::gifs::Trending> {
        Ok(crate::gifs::Trending::parse(
            &self.api.gifs_trending().await?,
        ))
    }

    /// The GIFs trending now.
    pub async fn gifs_trending_gifs(&self) -> Result<Vec<crate::gifs::Gif>> {
        Ok(crate::gifs::parse_list(
            &self.api.gifs_trending_gifs().await?,
        ))
    }

    /// GIFs for `query`.
    pub async fn gifs_search(&self, query: &str) -> Result<Vec<crate::gifs::Gif>> {
        Ok(crate::gifs::parse_list(&self.api.gifs_search(query).await?))
    }

    /// Up to `limit` terms to try instead of `query`.
    pub async fn gifs_suggest(&self, query: &str, limit: u32) -> Result<Vec<String>> {
        let terms = self.api.gifs_suggest(query, limit).await?;
        Ok(terms
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|term| term.as_str().map(str::to_owned))
            .collect())
    }

    /// Tells the provider a search for `query` led to the GIF `id`.
    pub async fn gif_select(&self, id: &str, query: &str) -> Result<()> {
        self.api.gif_select(id, query).await
    }

    /// Discord's default sticker packs as BACKCORD last saw them, to show
    /// until [`Self::sticker_packs`] answers.
    pub async fn kept_sticker_packs(&self) -> Option<cache::KeptStickerPacks> {
        tokio::task::spawn_blocking(cache::sticker_packs)
            .await
            .ok()
            .flatten()
    }

    /// Discord's default sticker packs, kept on disk too, for the picker's
    /// pictures to be fetched ahead of it opening.
    pub async fn sticker_packs(&self) -> Result<Vec<crate::stickers::Collection>> {
        let answer = self.api.sticker_packs().await?;
        let packs = crate::stickers::packs(&answer);
        let kept = packs.clone();
        let _ = tokio::task::spawn_blocking(move || cache::keep_sticker_packs(kept)).await;
        Ok(packs)
    }

    /// Posts sticker `id` in `channel`, as Discord's client does when one is
    /// clicked in the picker. The gateway shows the message.
    pub async fn send_sticker(&self, guild: &str, channel: &str, id: &str) -> Result<()> {
        let nonce = crate::message::nonce();
        let sent = self.api.send_sticker(channel, id, &nonce).await?;
        self.write_names().learn_message(server(guild), &sent);
        Ok(())
    }

    /// The account's favourite GIFs as BACKCORD last saw them, to show until
    /// [`Self::favorite_gifs`] answers.
    pub async fn kept_favorite_gifs(&self) -> Option<Vec<crate::gifs::Favorite>> {
        tokio::task::spawn_blocking(cache::favorite_gifs)
            .await
            .ok()
            .flatten()
    }

    /// The account's favourite GIFs, kept on disk too.
    pub async fn favorite_gifs(&self) -> Result<Vec<crate::gifs::Favorite>> {
        Ok(self.favorite_gifs_and_emojis().await?.0)
    }

    /// The account's favourite GIFs and its favourite and used emoji, which
    /// the same settings hold: one request for both, at a start.
    pub async fn favorite_gifs_and_emojis(
        &self,
    ) -> Result<(Vec<crate::gifs::Favorite>, crate::frecency::Emojis)> {
        let settings = self.api.frecency_settings().await?;
        let favorites = crate::gifs::read_favorites(&settings).unwrap_or_default();
        keep_favorite_gifs(favorites.clone()).await;
        Ok((
            favorites,
            crate::frecency::read_emojis(&settings).unwrap_or_default(),
        ))
    }

    /// The servers and channels this account used, by id, as Discord's
    /// clients counted them; see [`crate::frecency`].
    pub async fn places_used(&self) -> Result<Vec<(String, crate::frecency::Uses)>> {
        let settings = self.api.frecency_settings().await?;
        Ok(crate::frecency::read_places(&settings).unwrap_or_default())
    }

    /// The app commands this account used, and when, as Discord's clients
    /// count them.
    pub async fn commands_used(&self) -> Result<Vec<(String, crate::frecency::Uses)>> {
        let settings = self.api.frecency_settings().await?;
        Ok(crate::frecency::read_commands(&settings).unwrap_or_default())
    }

    /// Keeps `favorites` as the account's favourite GIFs, in place of the old.
    pub async fn set_favorite_gifs(&self, favorites: &[crate::gifs::Favorite]) -> Result<()> {
        self.api
            .set_frecency_settings(&crate::gifs::write_favorites(favorites))
            .await?;
        keep_favorite_gifs(favorites.to_vec()).await;
        Ok(())
    }

    /// Puts the account's favourite emoji in Discord's settings, as its
    /// client's star in the picker does: each a custom emoji's id or a
    /// Unicode emoji's Discord name, in the order they were starred.
    pub async fn set_favorite_emojis(&self, favorites: &[String]) -> Result<()> {
        self.api
            .set_frecency_settings(&crate::frecency::write_favorite_emojis(favorites))
            .await
    }

    /// Sends someone a friend request from their profile, or accepts theirs.
    /// The lists change when Discord confirms it.
    pub async fn befriend(&self, user: &str) -> Result<()> {
        let incoming = self
            .snapshots
            .borrow()
            .friend_requests
            .iter()
            .any(|request| request.user_id == user && request.incoming);
        // Discord's client accepts from its friends list and sends from a profile.
        if incoming {
            self.api.accept_friend(user, "Friends").await
        } else {
            self.api.add_friend(user, "User Profile").await
        }
    }

    /// Ignores a friend request to this account, or cancels one it sent.
    pub async fn remove_friend_request(&self, user: &str) -> Result<()> {
        self.api.remove_relationship(user, "Friends").await
    }

    /// Ends a friendship. The lists change when Discord confirms it.
    /// `location` is where in Discord's client it happens, such as
    /// "ContextMenu".
    pub async fn unfriend(&self, user: &str, location: &str) -> Result<()> {
        self.api.remove_relationship(user, location).await
    }

    /// Blocks someone, or unblocks them, from `location` in Discord's client.
    pub async fn block(&self, user: &str, block: bool, location: &str) -> Result<()> {
        if block {
            self.api.block(user, location).await
        } else {
            self.api.remove_relationship(user, location).await
        }
    }

    /// Ignores someone, or stops ignoring them.
    pub async fn ignore(&self, user: &str, ignore: bool) -> Result<()> {
        self.api.ignore(user, ignore).await
    }

    /// Sets the nickname this account gives a friend; empty clears it.
    pub async fn set_friend_nickname(&self, user: &str, nickname: &str) -> Result<()> {
        self.api.set_friend_nickname(user, nickname).await
    }

    /// What someone did lately, for their full profile's Activity tab.
    pub async fn recent_activity(&self, user: &str) -> Result<Vec<profile::RecentEntry>> {
        Ok(profile::recent_entries(&self.api.outbox(user).await?))
    }

    /// Names a board's games and applications. What Discord doesn't say
    /// stays as it is, and the board shows without it.
    pub async fn name_widgets(&self, widgets: &mut [crate::widgets::Widget]) {
        let mut games: Vec<&str> = widgets
            .iter()
            .flat_map(|widget| &widget.games)
            .map(|game| game.id.as_str())
            .collect();
        games.sort_unstable();
        games.dedup();
        let mut known = Vec::new();
        for ids in games.chunks(crate::widgets::GAMES_AT_ONCE) {
            match self.api.games(ids).await {
                Ok(answer) => known.extend(crate::widgets::parse_games(&answer)),
                Err(error) => tracing::debug!(%error, "could not get a board's games"),
            }
        }
        crate::widgets::name_games(widgets, &known);
        let applications: Vec<String> = widgets
            .iter()
            .filter_map(|widget| widget.application.clone())
            .collect();
        if applications.is_empty() {
            return;
        }
        let ids: Vec<&str> = applications.iter().map(String::as_str).collect();
        match self.api.public_applications(&ids).await {
            Ok(answer) => crate::widgets::name_applications(widgets, &answer),
            Err(error) => tracing::debug!(%error, "could not get a board's applications"),
        }
    }

    /// The collectibles this account owns, and those the shop sells now,
    /// for the profile editor's choices. A shop that doesn't answer leaves
    /// its list empty.
    pub async fn wardrobe(
        &self,
    ) -> Result<(Vec<crate::wardrobe::Item>, Vec<crate::wardrobe::Item>)> {
        let (owned, shop) = tokio::join!(
            self.api.collectibles_purchases(),
            self.api.collectibles_categories()
        );
        let owned = crate::wardrobe::owned(&owned?);
        let shop = match shop.map(|answer| serde_json::from_slice::<Value>(&answer)) {
            Ok(Ok(answer)) => crate::wardrobe::shop(&answer, now_ms()),
            Ok(Err(error)) => {
                tracing::warn!(%error, "could not read the shop's collectibles");
                Vec::new()
            }
            Err(error) => {
                tracing::warn!(%error, "could not fetch the shop's collectibles");
                Vec::new()
            }
        };
        Ok((owned, shop))
    }

    /// Discord's Shop as its pages open: the categories on sale, the SKUs
    /// this account owns, its Orbs and its saved payment methods. Only the
    /// catalog must come; the rest are empty when Discord doesn't send them.
    pub async fn shop(&self) -> Result<crate::shop::Shop> {
        let (catalog, owned, orbs, sources) = tokio::join!(
            self.api.shop_catalog(),
            self.api.collectibles_purchases(),
            self.api.orbs_balance(),
            self.api.payment_sources(),
        );
        let categories = Self::keep_shop_catalog(&catalog?).await?;
        let warn = |what: &str, error: &anyhow::Error| {
            tracing::warn!(error = format!("{error:#}"), "could not fetch {what}");
        };
        Ok(crate::shop::Shop {
            categories,
            owned: owned
                .inspect_err(|error| warn("the collectibles owned", error))
                .map(|answer| crate::shop::owned(&answer))
                .unwrap_or_default(),
            orbs: orbs
                .inspect_err(|error| warn("the Orbs balance", error))
                .ok()
                .and_then(|answer| crate::shop::balance(&answer)),
            sources: sources
                .inspect_err(|error| warn("the payment methods", error))
                .map(|answer| crate::shop::payment_sources(&answer))
                .unwrap_or_default(),
        })
    }

    /// The categories in the Shop's catalog Discord answered with, kept on
    /// disk for the next start when it sells anything.
    async fn keep_shop_catalog(answer: &[u8]) -> Result<Vec<crate::shop::Category>> {
        let catalog: Value =
            serde_json::from_slice(answer).context("could not understand Discord's answer")?;
        let categories = crate::shop::catalog(&catalog, now_ms());
        drop(catalog);
        if !categories.is_empty() {
            let kept = answer.to_vec();
            let _ = tokio::task::spawn_blocking(move || cache::keep_shop_catalog(&kept)).await;
        }
        Ok(categories)
    }

    /// The Shop's catalog alone, without what this account owns or how it
    /// pays: what's read ahead in the background, so the Shop opens at
    /// once. Kept on disk for the next start.
    pub async fn shop_catalog(&self) -> Result<Vec<crate::shop::Category>> {
        let answer = self.api.shop_catalog().await?;
        Self::keep_shop_catalog(&answer).await
    }

    /// The Shop's catalog as it was kept on disk, unless it has expired,
    /// and whether it's recent enough not to ask Discord again.
    pub async fn kept_shop_catalog(&self) -> Option<(Vec<crate::shop::Category>, bool)> {
        let kept = tokio::task::spawn_blocking(cache::shop_catalog)
            .await
            .ok()
            .flatten()?;
        let answer: Value = serde_json::from_slice(&kept.answer).ok()?;
        let categories = crate::shop::catalog(&answer, now_ms());
        (!categories.is_empty()).then(|| (categories, kept.fresh()))
    }

    /// What buying `sku` through `source` would charge, taxes and all.
    pub async fn purchase_preview(
        &self,
        sku: &str,
        source: &str,
        currency: Option<&str>,
        gift: bool,
        load_id: &str,
    ) -> Result<crate::shop::Invoice> {
        let answer = self
            .api
            .purchase_preview(sku, source, currency, gift, load_id)
            .await?;
        crate::shop::invoice(&answer).context("Discord didn't say what it would charge.")
    }

    /// Whether `recipient` may be given `sku`.
    pub async fn gift_recipient(&self, recipient: &str, sku: &str) -> Result<bool> {
        let answer = self.api.gift_recipient(recipient, sku).await?;
        Ok(answer["valid"].as_bool() == Some(true))
    }

    /// Buys `sku` through the saved method `source` for the `amount` in
    /// `currency` the preview said, as a gift to `gift_to` if any, sent once
    /// as the checkout `load_id`. A captcha Discord asks for first is shown
    /// (`captcha` hears its page) and the purchase sent with its solution:
    /// Discord didn't take the first.
    pub async fn buy(
        &self,
        sku: &str,
        source: &str,
        (amount, currency): (i64, &str),
        gift_to: Option<&str>,
        load_id: &str,
        captcha: impl FnMut(&str),
    ) -> crate::shop::Outcome {
        let token = tokio::task::spawn_blocking(crate::cache::purchase_token)
            .await
            .unwrap_or_else(|_| crate::shop::checkout_id());
        let body = crate::shop::purchase_body(source, amount, currency, gift_to, &token, load_id);
        let (api, body) = (&self.api, &body);
        let answer = crate::captcha::solving_while_open(
            |solved| async move {
                let solved = solved
                    .as_ref()
                    .map(|(captcha, solution)| (captcha, solution.as_str()));
                api.purchase(sku, body, solved).await
            },
            captcha,
        )
        .await;
        purchase_outcome(answer)
    }

    /// Claims `sku` with Orbs, once, as the checkout `checkout_id`, showing
    /// a captcha first as [`Self::buy`] does.
    pub async fn redeem_orbs(
        &self,
        sku: &str,
        checkout_id: &str,
        captcha: impl FnMut(&str),
    ) -> crate::shop::Outcome {
        let api = &self.api;
        let answer = crate::captcha::solving_while_open(
            |solved| async move {
                let solved = solved
                    .as_ref()
                    .map(|(captcha, solution)| (captcha, solution.as_str()));
                api.redeem_orbs(sku, checkout_id, solved).await
            },
            captcha,
        )
        .await;
        purchase_outcome(answer)
    }

    /// A server's gate for this account: its form, when this account still
    /// has to fill it in (or `form` says so, just after joining), and its
    /// onboarding questions, if it asks any.
    pub async fn membership(
        &self,
        guild: &str,
        form: bool,
    ) -> Result<(
        Option<crate::membership::Form>,
        crate::membership::Onboarding,
    )> {
        let (member, onboarding) =
            tokio::join!(self.api.own_member(guild), self.api.onboarding(guild));
        let pending = match member {
            Ok(member) => crate::membership::pending(&member),
            Err(error) => {
                tracing::warn!(error = format!("{error:#}"), "could not fetch own member");
                form
            }
        };
        let form = if pending || form {
            crate::membership::form(&self.api.member_verification(guild).await?)
        } else {
            None
        };
        let onboarding = match onboarding {
            Ok(answer) => crate::membership::onboarding(&answer),
            Err(error) => {
                tracing::info!(error = format!("{error:#}"), "no onboarding");
                crate::membership::Onboarding::default()
            }
        };
        Ok((form, onboarding))
    }

    /// Sends this account's answers to a server's form; whether it lets
    /// the account in now, rather than waiting for the moderators.
    pub async fn send_member_form(
        &self,
        guild: &str,
        answers: &[crate::membership::Answer],
    ) -> Result<bool> {
        let verification = self.api.member_verification(guild).await?;
        let body = crate::membership::filled(&verification, answers);
        let answer = self.api.join_request(guild, &body).await?;
        Ok(crate::membership::approved(&answer))
    }

    /// Sends this account's choices to a server's onboarding questions.
    pub async fn answer_onboarding(&self, guild: &str, chosen: &[String]) -> Result<()> {
        let onboarding = crate::membership::onboarding(&self.api.onboarding(guild).await?);
        let body = crate::membership::responses(&onboarding, chosen, now_ms());
        self.api.onboarding_responses(guild, &body).await
    }

    /// This account's badges, every one Discord has, those owned in the
    /// order the profile shows them.
    pub async fn own_badges(&self) -> Result<Vec<crate::badges::Badge>> {
        crate::badges::parse(&self.api.my_badges().await?)
            .ok_or_else(|| anyhow!("could not understand Discord's answer"))
    }

    /// Someone's badges as Discord's badge directory shows them: those they
    /// own, each with when it was unlocked and its tiers.
    pub async fn badges_of(&self, user: &str) -> Result<Vec<crate::badges::Badge>> {
        let badges = crate::badges::parse(&self.api.badges(user).await?)
            .ok_or_else(|| anyhow!("could not understand Discord's answer"))?;
        Ok(badges.into_iter().filter(|badge| badge.owned).collect())
    }

    /// Shows this account's badges in `order`, with `hidden` hidden.
    pub async fn arrange_badges(&self, order: &[u32], hidden: &[u32]) -> Result<()> {
        self.api
            .badge_settings(&crate::badges::settings(order, hidden))
            .await?;
        // Every card of this account shows the badges afresh.
        self.forget_own_profile(None);
        Ok(())
    }

    /// Wears the collectible `sku` of `kind`, or with none takes that kind
    /// off, as Discord's profile editor saves it: a decoration and a
    /// nameplate on the user, `PATCH /users/@me`, an effect and a frame on
    /// the profile, `PATCH /users/@me/profile`; refused there, the other.
    /// USER_UPDATE brings a decoration and nameplate everywhere; this
    /// account's kept profiles go, so each card shows what it now wears.
    pub async fn wear(&self, kind: crate::wardrobe::Kind, sku: Option<&str>) -> Result<()> {
        let body = kind.wear(sku);
        let worn = if kind.on_user() {
            match self.api.modify_me(&body).await {
                Ok(_) => Ok(()),
                Err(error) => {
                    tracing::info!(%error, ?kind, "the user wouldn't wear it; trying the profile");
                    self.api.modify_profile_me(&body).await.map(drop)
                }
            }
        } else {
            match self.api.modify_profile_me(&body).await {
                Ok(_) => Ok(()),
                Err(error) => {
                    tracing::info!(%error, ?kind, "the profile wouldn't wear it; trying the user");
                    self.api.modify_me(&body).await.map(drop)
                }
            }
        };
        self.forget_own_profile(None);
        worn
    }

    /// The items on a wishlist, by the id a profile gave, as Discord's client
    /// fetches them for either its own account or someone else.
    pub async fn wishlist(&self, id: &str) -> Result<Vec<crate::wishlist::Item>> {
        crate::wishlist::parse(&self.api.wishlist(id).await?)
            .ok_or_else(|| anyhow!("could not understand Discord's answer"))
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

    /// This account's note on someone; empty when it has none. Discord is
    /// asked once for each user, as its client does.
    pub async fn note(&self, user: &str) -> Result<String> {
        let kept = self
            .notes
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(user)
            .cloned();
        if let Some(kept) = kept {
            return Ok(kept);
        }
        let note = self.api.note(user).await?;
        keep_note(&self.notes, user, &note);
        Ok(note)
    }

    /// Sets this account's note on someone; empty removes it.
    pub async fn set_note(&self, user: &str, note: &str) -> Result<()> {
        self.api.set_note(user, note).await?;
        keep_note(&self.notes, user, note);
        Ok(())
    }

    /// Sets the nickname of `user` in a server, this account's own included;
    /// empty resets it. Names change when Discord confirms it.
    pub async fn set_member_nick(&self, guild: &str, user: &str, nick: &str) -> Result<()> {
        let me = self.snapshots.borrow().user_id.as_deref() == Some(user);
        if me {
            keep_nick::expect(guild, Some(nick));
        }
        let set = self
            .api
            .set_member_nick(guild, (!me).then_some(user), nick)
            .await;
        if me && set.is_err() {
            keep_nick::forget(guild);
        }
        set
    }

    /// Gives a member a role, or takes it away.
    pub async fn member_role(&self, guild: &str, user: &str, role: &str, add: bool) -> Result<()> {
        self.api.member_role(guild, user, role, add).await
    }

    /// Times a member out until `until_ms`, in Unix milliseconds, or with
    /// none ends their timeout; `reason` goes to the audit log.
    pub async fn time_out(
        &self,
        guild: &str,
        user: &str,
        until_ms: Option<u64>,
        reason: &str,
    ) -> Result<()> {
        let until = until_ms
            .and_then(|ms| chrono::DateTime::from_timestamp_millis(i64::try_from(ms).ok()?))
            .map(|until| until.to_rfc3339_opts(chrono::SecondsFormat::Millis, true));
        self.api
            .time_out(guild, user, until.as_deref(), reason)
            .await
    }

    /// Mutes a member in the server's voice channels, or unmutes them.
    pub async fn server_mute(&self, guild: &str, user: &str, mute: bool) -> Result<()> {
        let body = serde_json::json!({ "mute": mute });
        self.api.modify_member_voice(guild, user, &body).await
    }

    /// Deafens a member in the server's voice channels, or undeafens them.
    pub async fn server_deafen(&self, guild: &str, user: &str, deaf: bool) -> Result<()> {
        let body = serde_json::json!({ "deaf": deaf });
        self.api.modify_member_voice(guild, user, &body).await
    }

    /// Moves a member to another voice channel of the server, or with none
    /// disconnects them from voice.
    pub async fn move_member(&self, guild: &str, user: &str, channel: Option<&str>) -> Result<()> {
        let body = serde_json::json!({ "channel_id": channel });
        self.api.modify_member_voice(guild, user, &body).await
    }

    /// Removes a member from a server.
    pub async fn kick(&self, guild: &str, user: &str, reason: &str) -> Result<()> {
        self.api.kick(guild, user, reason).await
    }

    /// Bans a member, deleting what they wrote in the last `delete_seconds`.
    pub async fn ban(
        &self,
        guild: &str,
        user: &str,
        delete_seconds: u32,
        reason: &str,
    ) -> Result<()> {
        self.api.ban(guild, user, delete_seconds, reason).await
    }

    /// A server's webhooks, as Integrations lists them, oldest first.
    pub async fn webhooks(&self, guild: &str) -> Result<Vec<Webhook>> {
        let answer = self.api.guild_webhooks(guild).await?;
        let mut hooks: Vec<Webhook> = answer
            .as_array()
            .map(|hooks| hooks.iter().filter_map(Webhook::of).collect())
            .unwrap_or_default();
        hooks.sort_by_key(|hook| hook.id.parse::<u64>().unwrap_or_default());
        Ok(hooks)
    }

    /// A channel's webhooks, oldest first, as Integrations in its settings
    /// lists them.
    pub async fn channel_webhooks(&self, channel: &str) -> Result<Vec<Webhook>> {
        let answer = self.api.channel_webhooks(channel).await?;
        let mut hooks: Vec<Webhook> = answer
            .as_array()
            .map(|hooks| hooks.iter().filter_map(Webhook::of).collect())
            .unwrap_or_default();
        hooks.sort_by_key(|hook| hook.id.parse::<u64>().unwrap_or_default());
        Ok(hooks)
    }

    /// Makes a webhook named `name` posting in `channel`, giving it when
    /// Discord's answer says what it made.
    pub async fn create_webhook(&self, channel: &str, name: &str) -> Result<Option<Webhook>> {
        let made = self.api.create_webhook(channel, name).await?;
        Ok(Webhook::of(&made))
    }

    /// Changes a webhook's name, the channel it posts in and its avatar (a
    /// data URI, or null for the default): those given.
    pub async fn edit_webhook(
        &self,
        webhook: &str,
        name: Option<&str>,
        channel: Option<&str>,
        avatar: Option<&Value>,
    ) -> Result<()> {
        self.api
            .edit_webhook(webhook, name, channel, avatar)
            .await
            .map(drop)
    }

    pub async fn delete_webhook(&self, webhook: &str) -> Result<()> {
        self.api.delete_webhook(webhook).await
    }

    /// The apps added to a server, as Integrations' Bots and Apps lists
    /// them, each with what its bot's role allows; takes Manage Server.
    pub async fn server_apps(&self, guild: &str) -> Result<Vec<server_settings::ServerApp>> {
        let (apps, settings) =
            tokio::join!(self.api.guild_integrations(guild), self.api.guild(guild));
        Ok(server_settings::parse_apps(&apps?, &settings?))
    }

    /// An app's commands in a server with who may use them, as Command
    /// Permissions shows them, and the server's roles to pick from.
    pub async fn app_commands(
        &self,
        guild: &str,
        app: &str,
    ) -> Result<server_settings::AppCommands> {
        let fetch = |resource: String| async move { self.api.command_index(&resource).await };
        let owner = commands::Owner::Guild(guild.to_owned());
        let (index, permissions, settings) = tokio::join!(
            self.commands.get(owner, None, fetch),
            self.api.command_permissions(app, guild),
            self.api.guild(guild),
        );
        Ok(server_settings::AppCommands {
            commands: server_settings::parse_app_commands(&index?.commands, app),
            overwrites: server_settings::parse_command_permissions(&permissions?),
            roles: server_settings::parse_pickable_roles(&settings?),
        })
    }

    /// Replaces who may use an app's command in a server, or all of the
    /// app's (`command` is its id).
    pub async fn set_command_permissions(
        &self,
        guild: &str,
        app: &str,
        command: &str,
        overwrites: &[server_settings::CommandOverwrite],
    ) -> Result<()> {
        let permissions: Vec<(String, u8, bool)> = overwrites
            .iter()
            .map(|overwrite| (overwrite.id.clone(), overwrite.kind, overwrite.allowed))
            .collect();
        self.api
            .edit_command_permissions(app, guild, command, &permissions)
            .await
    }

    /// Removes an app from a server, by its integration's id, as Remove
    /// App does.
    pub async fn remove_integration(&self, guild: &str, integration: &str) -> Result<()> {
        self.api.delete_integration(guild, integration).await
    }

    /// A server's applications to join with a status, newest first, and
    /// how many it has.
    pub async fn join_requests(
        &self,
        guild: &str,
        status: &str,
    ) -> Result<(Vec<JoinRequest>, u64)> {
        let answer = self.api.join_requests(guild, status).await?;
        let requests: Vec<JoinRequest> = answer["guild_join_requests"]
            .as_array()
            .map(|requests| requests.iter().filter_map(JoinRequest::of).collect())
            .unwrap_or_default();
        let total = answer["total"].as_u64().unwrap_or(requests.len() as u64);
        Ok((requests, total))
    }

    /// Approves an application to join, or rejects it.
    pub async fn act_on_join_request(
        &self,
        guild: &str,
        request: &str,
        approve: bool,
    ) -> Result<()> {
        let action = if approve { "APPROVED" } else { "REJECTED" };
        self.api
            .act_on_join_request(guild, request, action)
            .await
            .map(drop)
    }

    /// A server's soundboard sounds, oldest first.
    pub async fn guild_sounds(&self, guild: &str) -> Result<Vec<GuildSound>> {
        let answer = self.api.guild_sounds(guild).await?;
        let mut sounds: Vec<GuildSound> = answer["items"]
            .as_array()
            .map(|sounds| sounds.iter().filter_map(GuildSound::of).collect())
            .unwrap_or_default();
        sounds.sort_by_key(|sound| sound.id.parse::<u64>().unwrap_or_default());
        Ok(sounds)
    }

    /// Adds a sound (`sound` none, `file` its data URI) or changes one:
    /// its name, volume from 0 to 1, and emoji: a custom one's id, else a
    /// Unicode one or none. Gives the sound when Discord's answer has it.
    pub async fn save_guild_sound(
        &self,
        guild: &str,
        sound: Option<&str>,
        name: &str,
        volume: f32,
        (emoji_id, emoji): (Option<&str>, Option<&str>),
        file: Option<&str>,
    ) -> Result<Option<GuildSound>> {
        let mut body = json!({
            "name": name,
            "volume": volume,
            "emoji_id": emoji_id,
            "emoji_name": emoji.filter(|_| emoji_id.is_none()),
        });
        if let Some(file) = file {
            body["sound"] = Value::String(file.to_owned());
        }
        let saved = self.api.save_guild_sound(guild, sound, &body).await?;
        Ok(GuildSound::of(&saved))
    }

    pub async fn delete_guild_sound(&self, guild: &str, sound: &str) -> Result<()> {
        self.api.delete_guild_sound(guild, sound).await
    }

    /// How many members a prune would kick; see
    /// [`crate::api::Api::prune_count`].
    pub async fn prune_count(&self, guild: &str, days: u8, roles: &[String]) -> Result<u64> {
        let answer = self.api.prune_count(guild, days, roles).await?;
        Ok(answer["pruned"].as_u64().unwrap_or_default())
    }

    /// Prunes members, and how many Discord kicked, if it says.
    pub async fn prune(&self, guild: &str, days: u8, roles: &[String]) -> Result<Option<u64>> {
        let answer = self.api.prune(guild, days, roles).await?;
        Ok(answer["pruned"].as_u64())
    }

    /// Bans several members at once; the ids Discord banned.
    pub async fn bulk_ban(
        &self,
        guild: &str,
        users: &[String],
        delete_seconds: u32,
        reason: &str,
    ) -> Result<Vec<String>> {
        let answer = self
            .api
            .bulk_ban(guild, users, delete_seconds, reason)
            .await?;
        Ok(answer["banned_users"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|id| id.as_str().map(str::to_owned))
            .collect())
    }

    /// Closes a DM; the DM list changes when Discord confirms it.
    pub async fn close_dm(&self, channel: &str) -> Result<()> {
        self.api.close_dm(channel).await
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

    /// Changes this account's notification settings for a server, or with
    /// `channel` for a channel or category in it, or with [`PRIVATE`] for a
    /// DM. Snapshots show it when Discord confirms it.
    pub async fn change_notifications(
        &self,
        guild: &str,
        channel: Option<&str>,
        change: Change,
    ) -> Result<()> {
        let body = change
            .body(channel)
            .ok_or_else(|| anyhow!("Only a server has that setting."))?;
        self.api.guild_settings(guild, &body).await
    }

    /// Sets the `flags` of a server's channel's override, which pin it to
    /// the top of the channel list or unpin it, see
    /// [`crate::notifications::Override::pin_flags`], and add it to the
    /// list or remove it, see [`crate::notifications::Override::follow_flags`].
    /// Snapshots show it when Discord confirms it.
    pub async fn channel_flags(&self, guild: &str, channel: &str, flags: u64) -> Result<()> {
        let body = crate::notifications::flags_body(guild, channel, flags);
        self.api.guilds_settings(&body).await
    }

    /// Turns a server's Show All Channels on or off by setting its own
    /// `flags`, following the channels `follow` names with theirs; see
    /// [`crate::notifications::show_all_body`]. Snapshots show it when
    /// Discord confirms it.
    pub async fn show_all_channels(
        &self,
        guild: &str,
        flags: u64,
        follow: &[(String, u64)],
    ) -> Result<()> {
        let body = crate::notifications::show_all_body(flags, follow);
        self.api.guild_settings(guild, &body).await
    }

    /// Makes an invite to a server's channel; its code. See
    /// [`Api::create_invite`].
    pub async fn create_invite(
        &self,
        channel: &str,
        max_age: u32,
        max_uses: u32,
        temporary: bool,
        guest: bool,
    ) -> Result<String> {
        self.api
            .create_invite(channel, max_age, max_uses, temporary, guest)
            .await
    }

    /// Makes an invite to an Activity, by its application, in a server's
    /// voice channel; its code. See [`Api::create_activity_invite`].
    pub async fn create_activity_invite(
        &self,
        channel: &str,
        application: &str,
        max_age: u32,
        max_uses: u32,
    ) -> Result<String> {
        self.api
            .create_activity_invite(channel, application, max_age, max_uses)
            .await
    }

    /// Invites `user` to a server as Discord's Invite to Server does: makes
    /// an invite to its `channel` that works once and sends its link in a
    /// message to their DM, which opening finds or starts. The DM's and the
    /// message's gateway events show both.
    ///
    /// With `event`, the link is to a scheduled event, `?event=` its id, as
    /// Discord's "Invite friends to event" sends it.
    pub async fn send_invite(&self, user: &str, channel: &str, event: Option<&str>) -> Result<()> {
        let code = self.api.create_invite_once(channel).await?;
        let link = match event {
            Some(event) => format!("https://discord.gg/{code}?event={event}"),
            None => format!("https://discord.gg/{code}"),
        };
        self.send_invite_link(user, &link).await
    }

    /// Sends a Discord user an invite link already made, such as an
    /// Activity's, in a message to their DM, opening it if need be.
    pub async fn send_invite_link(&self, user: &str, link: &str) -> Result<()> {
        let dm = self.dm_with(user).await?;
        let nonce = crate::message::nonce();
        let sent = self
            .api
            .send_from("context_menu", &dm, link, &nonce, false)
            .await?;
        self.write_names().learn_message(None, &sent);
        Ok(())
    }

    /// What an invite shows before joining by it, by its code; see
    /// [`Api::resolve_invite`]. An invite that isn't to a server, which
    /// BACKCORD doesn't join, is refused.
    pub async fn invite(&self, code: &str, typed: Option<&str>) -> Result<invite::Preview> {
        let invite = self.api.resolve_invite(code, typed).await?;
        invite::Preview::of(&invite).context("This invite isn't to a server.")
    }

    /// Joins a server by the invite `preview` shows, as Discord's client
    /// does from `from`, showing each captcha Discord asks for first:
    /// `captcha` hears its page's address. The server's GUILD_CREATE
    /// follows, and a snapshot lists it.
    pub async fn join_invite(
        &self,
        preview: &invite::Preview,
        from: invite::JoinFrom,
        captcha: impl FnMut(&str),
    ) -> Result<invite::Joined> {
        let (reply, answer) = oneshot::channel();
        self.requests
            .send(Request::Session(reply))
            .map_err(|_| anyhow!("Discord isn't connected. Restart BACKCORD and try again."))?;
        let session = answer
            .await
            .ok()
            .flatten()
            .context("Discord isn't connected yet. Try again in a moment.")?;
        let (api, session, context) = (&self.api, &session, &preview.context(from));
        let answer = crate::captcha::solving(
            |solved| async move {
                let solved = solved
                    .as_ref()
                    .map(|(captcha, solution)| (captcha, solution.as_str()));
                api.accept_invite(&preview.code, session, context, solved)
                    .await
            },
            captcha,
        )
        .await?;
        Ok(invite::Joined::of(&answer, preview))
    }

    /// A server's preview, by its id; see [`Api::guild_preview`].
    pub async fn guild_preview(&self, guild: &str) -> Result<guild::Preview> {
        let preview = self.api.guild_preview(guild).await?;
        guild::Preview::of(&preview).context("Discord didn't answer with a server.")
    }

    /// What a server's scheduled event shows from its link, and
    /// whether this account is interested in it; see
    /// [`Api::scheduled_event`].
    pub async fn scheduled_event(
        &self,
        guild: &str,
        event: &str,
    ) -> Result<scheduled_event::Preview> {
        let (found, own) = tokio::try_join!(
            self.api.scheduled_event(guild, event),
            self.api.own_scheduled_events(guild)
        )?;
        let interested = scheduled_event::interested_in(&own, event);
        scheduled_event::Preview::of(&found, interested)
            .context("This event is not in that server.")
    }

    /// A server's scheduled and active events, with their counts and this
    /// account's interest, which the snapshot then keeps in place of those
    /// GUILD_CREATE gave; the gateway's events keep them current after.
    pub async fn load_events(&self, guild: &str) -> Result<()> {
        let (list, own) = tokio::try_join!(
            self.api.scheduled_events(guild),
            self.api.own_scheduled_events(guild)
        )?;
        let _ = self.requests.send(Request::Events {
            guild: guild.to_owned(),
            events: scheduled_event::listed(&list, &own),
        });
        Ok(())
    }

    /// Who is interested in a server's event, the first hundred.
    pub async fn event_users(
        &self,
        guild: &str,
        event: &str,
    ) -> Result<Vec<scheduled_event::EventUser>> {
        let answer = self.api.scheduled_event_users(guild, event).await?;
        Ok(scheduled_event::users(&answer))
    }

    /// Makes a scheduled event, or changes the one `event` names; its
    /// GUILD_SCHEDULED_EVENT_CREATE or _UPDATE lists it.
    pub async fn save_event(&self, guild: &str, event: Option<&str>, body: &Value) -> Result<()> {
        self.api.save_scheduled_event(guild, event, body).await?;
        Ok(())
    }

    /// Changes or skips the occurrence of a recurring event that would
    /// start at `original` (ISO 8601): skipped when `canceled`, else at
    /// `start` and `end`; its GUILD_SCHEDULED_EVENT_EXCEPTION_CREATE or
    /// _UPDATE keeps it.
    pub async fn save_event_exception(
        &self,
        guild: &str,
        event: &str,
        original: &str,
        canceled: bool,
        start: Option<&str>,
        end: Option<&str>,
    ) -> Result<()> {
        let body = scheduled_event::exception_body(original, canceled, start, end);
        self.api
            .save_scheduled_event_exception(guild, event, &body)
            .await?;
        Ok(())
    }

    /// Puts an occurrence back as its series has it, by its id; its
    /// GUILD_SCHEDULED_EVENT_EXCEPTION_DELETE forgets the exception.
    pub async fn delete_event_exception(
        &self,
        guild: &str,
        event: &str,
        exception: &str,
    ) -> Result<()> {
        self.api
            .delete_scheduled_event_exception(guild, event, exception)
            .await
    }

    /// Deletes a scheduled event.
    pub async fn delete_event(&self, guild: &str, event: &str) -> Result<()> {
        self.api.delete_scheduled_event(guild, event).await
    }

    /// Makes a server from nothing, or from the template `code` names,
    /// and answers with its id; its GUILD_CREATE lists it.
    pub async fn create_server(
        &self,
        name: &str,
        icon: Option<&str>,
        template: Option<&str>,
    ) -> Result<String> {
        let made = match template {
            Some(code) => {
                self.api
                    .create_guild_from_template(
                        code,
                        &crate::guild_template::template_body(name, icon),
                    )
                    .await?
            }
            None => {
                self.api
                    .create_guild(&crate::guild_template::create_body(name, icon))
                    .await?
            }
        };
        made["id"]
            .as_str()
            .map(str::to_owned)
            .context("Discord made the server but didn't say which.")
    }

    /// A server template's preview, by its code.
    pub async fn guild_template(&self, code: &str) -> Result<crate::guild_template::Template> {
        let found = self.api.guild_template(code).await?;
        crate::guild_template::Template::parse(&found).context("That template couldn't be read.")
    }

    /// Marks this account interested in a server's scheduled event, or
    /// no longer interested in it.
    pub async fn set_event_interest(
        &self,
        guild: &str,
        event: &str,
        interested: bool,
    ) -> Result<()> {
        self.api
            .set_scheduled_event_interest(guild, event, interested)
            .await
    }

    /// Answers for one occurrence of a recurring event; see
    /// [`Api::set_scheduled_event_occurrence`]. Its USER_ADD or _REMOVE
    /// keeps the event's answer.
    pub async fn set_occurrence_interest(
        &self,
        guild: &str,
        event: &str,
        occurrence: &str,
        interested: Option<bool>,
    ) -> Result<()> {
        self.api
            .set_scheduled_event_occurrence(guild, event, occurrence, interested)
            .await
    }

    /// What a gift shows before it is redeemed, by its code; see
    /// [`Api::gift_code`]. An answer without a gift code is refused.
    pub async fn gift(&self, code: &str) -> Result<gift::Preview> {
        let gift = self.api.gift_code(code).await?;
        gift::Preview::of(&gift).context("Discord didn't answer with a gift.")
    }

    /// Redeems the gift with this code for this account; `channel` is
    /// where its link was opened, when it was a channel. Discord sends
    /// the entitlement it grants over the gateway.
    pub async fn redeem_gift(&self, code: &str, channel: Option<&str>) -> Result<()> {
        self.api.redeem_gift_code(code, channel).await.map(drop)
    }

    /// What authorizing the application `request` names would do; see
    /// [`Api::oauth_preview`].
    pub async fn oauth_preview(&self, request: &oauth::Request) -> Result<oauth::Preview> {
        let answer = self.api.oauth_preview(&request.preview_query()).await?;
        oauth::Preview::of(&answer, request).context("Discord doesn't know that application.")
    }

    /// Authorizes the application `request` names, in the server
    /// `guild` when it installs to one; the address Discord sends the
    /// person to next.
    pub async fn authorize_oauth(
        &self,
        request: &oauth::Request,
        guild: Option<&str>,
    ) -> Result<String> {
        let answer = self
            .api
            .authorize_oauth(
                &request.authorize_query(),
                request.user_install,
                guild,
                request.permissions,
            )
            .await?;
        // Discord's client reads `location`; docs.discord.food names it
        // `url`.
        answer["location"]
            .as_str()
            .or_else(|| answer["url"].as_str())
            .map(str::to_owned)
            .context("Discord authorized it without saying where to go next.")
    }

    /// A channel's name, topic, slowmode in seconds and whether it's
    /// age-restricted, as its dialog edits them.
    pub async fn channel_settings(&self, channel: &str) -> Result<ChannelSettings> {
        let channel = self.api.channel(channel).await?;
        Ok(ChannelSettings::of(&channel))
    }

    /// Makes a channel of `kind`, `0` for text, `2` for voice, `4` for a
    /// category, `5` for announcement, `13` for a stage or `15` for a
    /// forum, in a server, in the category `parent` and with
    /// `overwrites`, or copying the permissions, topic, slowmode, age
    /// restriction, voice settings and a forum's tags, default reaction,
    /// sort order and layout of `copy_of`, as Discord's Duplicate Channel
    /// does; its id. Snapshots show it once its CHANNEL_CREATE comes.
    pub async fn create_channel(
        &self,
        guild: &str,
        kind: u8,
        parent: Option<&str>,
        copy_of: Option<&str>,
        settings: &ChannelSettings,
        overwrites: &[ready::Overwrite],
    ) -> Result<String> {
        let overwrites: Vec<Value> = overwrites.iter().map(overwrite_body).collect();
        let mut body =
            json!({"name": settings.name, "type": kind, "permission_overwrites": overwrites});
        if let Some(source) = copy_of {
            let source = self.api.channel(source).await?;
            for key in [
                "type",
                "permission_overwrites",
                "parent_id",
                "topic",
                "nsfw",
                "rate_limit_per_user",
                "default_auto_archive_duration",
                "bitrate",
                "user_limit",
                "rtc_region",
                "available_tags",
                "default_reaction_emoji",
                "default_sort_order",
                "default_forum_layout",
                "default_tag_setting",
                "default_thread_rate_limit_per_user",
            ] {
                if !source[key].is_null() {
                    body[key] = source[key].clone();
                }
            }
            // The tags' ids are the source's: the copy's are new ones.
            let tags = body.get_mut("available_tags").and_then(Value::as_array_mut);
            for tag in tags.into_iter().flatten() {
                if let Some(tag) = tag.as_object_mut() {
                    tag.remove("id");
                }
            }
        } else if kind == 0 {
            body["topic"] = json!(Some(settings.topic.as_str()).filter(|topic| !topic.is_empty()));
            body["rate_limit_per_user"] = json!(settings.slowmode);
            body["nsfw"] = json!(settings.nsfw);
            if settings.archive_after != 0 {
                body["default_auto_archive_duration"] = json!(settings.archive_after);
            }
        }
        if let Some(parent) = parent.filter(|_| copy_of.is_none()) {
            body["parent_id"] = json!(parent);
        }
        let made = self.api.create_channel(guild, &body).await?;
        made["id"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| anyhow!("Discord made no channel."))
    }

    /// Changes a channel's or category's settings from `was` to
    /// `settings`, sending only what changed, as Discord's client does:
    /// its name, a text channel's topic, slowmode, age restriction, Hide
    /// After Inactivity and type (0 text, 5 announcement), a voice
    /// channel's user limit, bitrate, region and video quality.
    pub async fn edit_channel(
        &self,
        channel: &str,
        was: &ChannelSettings,
        settings: &ChannelSettings,
    ) -> Result<()> {
        self.api.edit_channel(channel, &settings.changes(was)).await
    }

    /// The voice regions a server's voice channels may be set to, as
    /// Region Override lists them, leaving out deprecated ones as Discord's
    /// client does.
    pub async fn voice_regions(&self, guild: &str) -> Result<Vec<VoiceRegion>> {
        let regions = self.api.guild_regions(guild).await?;
        Ok(regions
            .as_array()
            .into_iter()
            .flatten()
            .filter(|region| !region["deprecated"].as_bool().unwrap_or(false))
            .filter_map(|region| {
                Some(VoiceRegion {
                    id: region["id"].as_str()?.to_owned(),
                    name: region["name"].as_str()?.to_owned(),
                })
            })
            .collect())
    }

    /// Gives a forum these tags, in this order: those left out are deleted,
    /// and new ones get ids; see [`crate::forum::tags_body`]. Snapshots show
    /// them once Discord's CHANNEL_UPDATE comes.
    pub async fn edit_forum_tags(&self, forum: &str, tags: &[crate::forum::TagEdit]) -> Result<()> {
        self.api
            .edit_channel(forum, &crate::forum::tags_body(tags))
            .await
    }

    /// Moves a server's channels and categories, as dragging them in the
    /// channel list does, locking the permissions of the channel `lock`
    /// names to its new category's. The list shows them moved at once,
    /// and as they were again if Discord refuses.
    pub async fn move_channels(
        &self,
        guild: &str,
        placements: Vec<ready::Placement>,
        lock: Option<&str>,
    ) -> Result<()> {
        let body: Vec<Value> = placements
            .iter()
            .map(|placement| {
                let mut entry = json!({"id": placement.id, "position": placement.position});
                if let Some(parent) = &placement.parent {
                    entry["parent_id"] = json!(parent);
                }
                if lock == Some(placement.id.as_str()) {
                    entry["lock_permissions"] = json!(true);
                }
                entry
            })
            .collect();
        let (reply, was) = oneshot::channel();
        let _ = self.requests.send(Request::Place {
            guild: guild.into(),
            placements,
            reply: Some(reply),
        });
        let result = self.api.move_channels(guild, &Value::Array(body)).await;
        if result.is_err()
            && let Ok(placements) = was.await
        {
            let _ = self.requests.send(Request::Place {
                guild: guild.into(),
                placements,
                reply: None,
            });
        }
        result
    }

    /// Deletes a server's channel or category for good.
    pub async fn delete_channel(&self, channel: &str) -> Result<()> {
        self.api.delete_channel(channel).await
    }

    /// Renames a group DM, an empty name going back to its members',
    /// and gives it `icon`, a picture as a data address, when there is one.
    pub async fn edit_group(
        &self,
        channel: &str,
        name: Option<&str>,
        icon: Option<Value>,
    ) -> Result<()> {
        let mut body = json!({});
        // An empty name takes the group's away; none leaves it.
        if let Some(name) = name {
            body["name"] = json!((!name.is_empty()).then_some(name));
        }
        if let Some(icon) = icon {
            body["icon"] = icon;
        }
        self.api.edit_channel(channel, &body).await
    }

    /// Sets a voice channel's status; none clears it.
    pub async fn set_voice_status(&self, channel: &str, status: Option<&str>) -> Result<()> {
        self.api.set_voice_status(channel, status).await
    }

    /// Sets these overwrites on a channel or category, one request each,
    /// one after another, as Channel Permissions saves them; the first
    /// Discord refuses stops the rest.
    pub async fn put_overwrites(
        &self,
        channel: &str,
        overwrites: &[ready::Overwrite],
    ) -> Result<()> {
        for overwrite in overwrites {
            self.api
                .put_overwrite(channel, &overwrite.id, &overwrite_body(overwrite))
                .await?;
        }
        Ok(())
    }

    /// Takes a role's or member's overwrite off a channel or category.
    pub async fn delete_overwrite(&self, channel: &str, id: &str) -> Result<()> {
        self.api.delete_overwrite(channel, id).await
    }

    /// Gives a channel exactly these overwrites, its category's, as Sync
    /// Now does.
    pub async fn sync_overwrites(
        &self,
        channel: &str,
        overwrites: &[ready::Overwrite],
    ) -> Result<()> {
        let overwrites: Vec<Value> = overwrites.iter().map(overwrite_body).collect();
        self.api
            .edit_channel(channel, &json!({"permission_overwrites": overwrites}))
            .await
    }

    /// Learns of a thread of a server, by id, to open in place of the
    /// channel on screen, or `beside` it: snapshots list it while it's on
    /// screen, as Discord tells a user account only of the threads it
    /// joined. One the server's snapshot or an open list of threads has
    /// opens from that; BACKCORD asks Discord for the rest.
    /// `listed` is what [`Self::listed_thread`] gave for it.
    pub async fn open_thread(
        &self,
        guild: &str,
        thread: &str,
        listed: Option<Value>,
        beside: bool,
    ) -> Result<()> {
        let known = self
            .snapshots
            .borrow()
            .servers
            .iter()
            .find(|server| server.id == guild)
            .is_some_and(|server| server.threads.iter().any(|known| known.id == thread));
        let value = match (known, listed) {
            (true, _) => None,
            (false, Some(value)) => Some(value),
            (false, None) => Some(self.api.channel(thread).await?),
        };
        if let Some(value) = &value
            && (!ready::is_thread(value) || value["guild_id"] != guild)
        {
            bail!("That isn't a thread of this server.");
        }
        let _ = self.requests.send(Request::OpenThread {
            guild: guild.into(),
            id: thread.into(),
            thread: value,
            beside,
        });
        Ok(())
    }

    /// A page of a server channel's threads, as its list of threads shows
    /// them: the archived ones, [`api::THREAD_PAGE`] from the `offset`th,
    /// those with the newest messages first; or with a `name`, the active
    /// and archived ones Discord finds by it. Their owners' names are
    /// learnt, waiting a while for them. Discord indexes a channel the
    /// first time it's searched, and asks to be asked again until it has.
    pub async fn threads(
        &self,
        guild: &str,
        channel: &str,
        name: Option<&str>,
        offset: u32,
    ) -> Result<ThreadPage> {
        let mut waited = Duration::ZERO;
        loop {
            let answer = self.api.search_threads(channel, name, offset).await?;
            if let Some(found) = answer["threads"].as_array() {
                return Ok(self.thread_page(guild, &answer, found).await);
            }
            if answer["code"].as_u64() != Some(INDEX_NOT_READY) {
                bail!("could not understand Discord's answer");
            }
            let Some(wait) = index_wait(&answer, &mut waited) else {
                break;
            };
            tokio::time::sleep(wait).await;
        }
        Err(anyhow!(
            "Discord is still getting these threads ready to search. Try again in a moment."
        ))
    }

    async fn thread_page(&self, guild: &str, answer: &Value, found: &[Value]) -> ThreadPage {
        let threads = self.listed_page(guild, answer, found);
        // A forum's posts come with their first messages.
        let forum = {
            let snapshot = self.snapshots.borrow();
            let parent = threads.first().and_then(|thread| thread.parent.as_deref());
            snapshot
                .servers
                .iter()
                .find(|server| server.id == guild)
                .and_then(|server| server.channel(parent?))
                .is_some_and(|parent| parent.forum.is_some())
        };
        let starters = match forum {
            true => {
                let first = answer["first_messages"].as_array();
                let posts = threads.iter().map(|thread| {
                    let message = first
                        .into_iter()
                        .flatten()
                        .find(|message| message["channel_id"].as_str() == Some(thread.id.as_str()));
                    (thread.id.as_str(), message)
                });
                self.starters(guild, posts)
            }
            false => vec![],
        };
        let people = threads
            .iter()
            .filter_map(|thread| thread.thread.as_ref()?.owner.as_deref())
            .chain(
                starters
                    .iter()
                    .filter_map(|(_, starter)| Some(starter.as_ref()?.author.as_str())),
            );
        self.ask_members(guild, people).await;
        ThreadPage {
            threads,
            more: answer["has_more"].as_bool().unwrap_or(false),
            starters,
        }
    }

    /// The first messages of a forum's posts, by id, at most
    /// [`api::POSTS_PER_ASK`] of them, as their cards show them; the names
    /// of those who wrote them come first, if they come soon.
    pub async fn posts(&self, guild: &str, forum: &str, posts: &[&str]) -> Result<Starters> {
        let posts = &posts[..posts.len().min(api::POSTS_PER_ASK)];
        let answer = self.api.post_data(forum, posts).await?;
        let Some(found) = answer["threads"].as_object() else {
            bail!("could not understand Discord's answer");
        };
        {
            let mut names = self.write_names();
            for data in found.values() {
                if data["owner"].is_object() {
                    names.learn_member(guild, &data["owner"]);
                }
            }
        }
        let starters = self.starters(
            guild,
            posts.iter().map(|post| {
                // One deleted meanwhile isn't in the answer.
                let message = found
                    .get(*post)
                    .map(|data| &data["first_message"])
                    .filter(|first| first.is_object());
                (*post, message)
            }),
        );
        let authors = starters
            .iter()
            .filter_map(|(_, starter)| Some(starter.as_ref()?.author.as_str()));
        self.ask_members(guild, authors).await;
        Ok(starters)
    }

    /// Posts' first messages as their cards show them, learning their
    /// authors' names.
    fn starters<'a>(
        &self,
        guild: &str,
        posts: impl Iterator<Item = (&'a str, Option<&'a Value>)>,
    ) -> Starters {
        let mut names = self.write_names();
        posts
            .map(|(post, message)| {
                let starter = message.and_then(|message| {
                    names.learn_message(Some(guild), message);
                    forum::Starter::of(message)
                });
                (post.to_owned(), starter)
            })
            .collect()
    }

    /// The Activity panel's feed, asked from where the last answer left off.
    pub async fn activity_feed(&self) -> Result<activity_feed::Feed> {
        let token = self.lock_feed_place().token.clone();
        let value = self.api.activity_feed(token.as_deref()).await?;
        let feed = activity_feed::parse(&value);
        *self.lock_feed_place() = FeedPlace {
            token: feed.refresh_token.clone(),
            stale_after_ms: feed.stale_after_ms,
        };
        Ok(feed)
    }

    /// How long to wait before asking again once Discord says the feed went
    /// stale: as it says then, else as the feed said.
    pub fn activity_feed_stale_wait(&self, refresh_after_ms: Option<u64>) -> Duration {
        Duration::from_millis(
            refresh_after_ms
                .or(self.lock_feed_place().stale_after_ms)
                .unwrap_or(0),
        )
    }

    /// Who of `users` a channel's Activity panel may show, with the name and
    /// picture it shows them by: those in its server who can see it, as
    /// Discord's client filters its feed. None for a server that doesn't
    /// show the panel.
    /// Where someone's Rich Presence button `at` leads: a web address only.
    pub async fn activity_button(
        &self,
        user: &str,
        session: &str,
        application: &str,
        at: usize,
    ) -> Result<Option<String>> {
        let url = self
            .api
            .activity_button(user, session, application, at)
            .await?;
        Ok(url.filter(|url| url.starts_with("https://") || url.starts_with("http://")))
    }

    /// Joins the game `user` invited this account to in `channel`'s
    /// `message`, as Discord's client does: the session showing their
    /// game, as their presence says, gives the invite's join secret (Get
    /// Activity Secret), which goes over RPC to this computer's game,
    /// subscribed to ACTIVITY_JOIN.
    pub async fn join_game(
        &self,
        user: &str,
        channel: &str,
        message: &str,
        application: &str,
    ) -> Result<GameJoin> {
        let session = crate::sightings::of(user).and_then(|(_, activities)| {
            activities
                .iter()
                .find(|activity| activity.application_id.as_deref() == Some(application))
                .and_then(|activity| activity.session_id.as_deref().map(str::to_owned))
        });
        let Some(session) = session else {
            return Ok(GameJoin::Ended);
        };
        if !self.rpc.joinable(application) {
            return Ok(GameJoin::NotRunning);
        }
        let secret = self
            .api
            .activity_secret(user, &session, application, channel, message)
            .await?;
        Ok(if self.rpc.join(application, secret) {
            GameJoin::Joined
        } else {
            GameJoin::NotRunning
        })
    }

    /// Asks `user` to be invited to the party `party` of `application`'s
    /// game they play, as Discord's Ask to Join does: a Rich Presence invite
    /// of type 5 (JOIN_REQUEST) in their DM, naming this gateway session.
    pub async fn ask_to_join(
        &self,
        user: &str,
        application: &str,
        party: Option<&str>,
    ) -> Result<()> {
        let session = self.session().await?;
        let channel = self.api.open_dm(user).await?;
        self.api
            .send_activity_invite(&channel, 5, Some(application), &session, party)
            .await
    }

    /// Listens along with `user`, as Discord's client does: the linked
    /// Spotify plays the song their Spotify activity says, from where their
    /// player is. They must be seen listening, and not be this account.
    pub async fn listen_along(&self, user: &str) -> Result<crate::ListenAlong> {
        if self.snapshots.borrow().user_id.as_deref() == Some(user) {
            return Ok(crate::ListenAlong::Yourself);
        }
        let now = now_ms();
        let song = crate::sightings::of(user).and_then(|(_, activities)| {
            activities
                .iter()
                .find(|activity| activity.spotify())
                .and_then(|activity| {
                    let over = activity.end.is_some_and(|end| end < now);
                    (!over).then_some((activity.spotify_uri()?, activity.start?))
                })
        });
        let Some((uri, started)) = song else {
            return Ok(crate::ListenAlong::Ended);
        };
        Ok(crate::spotify::Along::ask(&self.spotify_along, uri, started).await)
    }

    /// Invites the people of `channel` to listen along with this account's
    /// Spotify, as Discord's "Invite to Listen Along" does: a message with an
    /// `activity` of type 3 (LISTEN) naming this gateway session and the
    /// party `spotify:{user id}` its Spotify activity has.
    pub async fn invite_to_listen_along(&self, channel: &str) -> Result<()> {
        let me = self
            .snapshots
            .borrow()
            .user_id
            .clone()
            .context("Discord isn't connected yet. Try again in a moment.")?;
        let session = self.session().await?;
        self.api
            .send_activity_invite(channel, 3, None, &session, Some(&format!("spotify:{me}")))
            .await
    }

    pub async fn activity_people(
        &self,
        guild: &str,
        channel: &str,
        users: &[Arc<str>],
    ) -> Vec<activity_feed::Person> {
        let shown = {
            let snapshot = self.snapshots.borrow();
            snapshot
                .servers
                .iter()
                .find(|server| server.id == guild)
                .is_some_and(|server| {
                    activity_feed::shown_in(server.activity_feed, server.member_count)
                })
        };
        if !shown {
            return Vec::new();
        }
        self.ask_members(guild, users.iter().map(|user| &**user))
            .await;
        let snapshot = self.snapshots.borrow().clone();
        let Some(server) = snapshot.servers.iter().find(|server| server.id == guild) else {
            return Vec::new();
        };
        let Some(open) = server
            .text_channels
            .iter()
            .chain(&server.voice_channels)
            .find(|found| found.id == channel)
        else {
            return Vec::new();
        };
        let names = self.read_names();
        users
            .iter()
            .filter(|user| names.knows_member(guild, user))
            .filter(|user| {
                server.channel_permissions(open, user, names.roles(guild, user))
                    & ready::permission::VIEW_CHANNEL
                    != 0
            })
            .filter_map(|user| {
                Some(activity_feed::Person {
                    id: user.clone(),
                    name: names.name(guild, user)?.into(),
                    avatar: names.avatar(Some(guild), user).into(),
                })
            })
            .collect()
    }

    /// Learns the names of these members of a server, asking the gateway
    /// for those BACKCORD doesn't know yet.
    pub async fn learn_members(&self, guild: &str, users: &[String]) {
        self.ask_members(guild, users.iter().map(String::as_str))
            .await;
    }

    /// Asks Discord for the server profiles of those of `people` BACKCORD
    /// doesn't know there, waiting a while for them.
    async fn ask_members<'a>(&self, guild: &str, people: impl Iterator<Item = &'a str>) {
        let unknown: HashSet<String> = {
            let names = self.read_names();
            people
                .filter(|person| !names.knows_member(guild, person))
                .map(str::to_owned)
                .collect()
        };
        if unknown.is_empty() {
            return;
        }
        let (reply, arrived) = oneshot::channel();
        let _ = self.requests.send(Request::Members {
            guild: guild.into(),
            users: unknown.into_iter().collect(),
            reply: Some(reply),
        });
        let _ = tokio::time::timeout(SEARCH_TIMEOUT, arrived).await;
    }

    /// The threads of a page Discord gave, this account's thread members
    /// in them and its access set, without those it may not see; kept to
    /// open from while the list is open.
    fn listed_page(&self, guild: &str, answer: &Value, found: &[Value]) -> Vec<ready::Channel> {
        let snapshot = self.snapshots.borrow().clone();
        let server = snapshot.servers.iter().find(|server| server.id == guild);
        let me = snapshot.user_id.as_deref().unwrap_or_default();
        let members = answer["members"].as_array();
        let mut threads = Vec::with_capacity(found.len());
        let mut listed = self.lock_listed();
        for value in found {
            let Some(mut thread) = ready::parse_thread(value) else {
                continue;
            };
            if let Some(member) = members
                .into_iter()
                .flatten()
                .find(|member| member["id"].as_str() == Some(thread.id.as_str()))
                && let Some(details) = thread.thread.as_deref_mut()
            {
                details.join(member);
            }
            if let Some(server) = server
                && server.access(&thread, me, &server.marks.roles) == ready::Access::Hidden
            {
                continue;
            }
            listed.insert(thread.id.clone(), value.clone());
            threads.push(thread);
        }
        threads
    }

    /// Starts a thread in a server's text or announcement channel, from
    /// one of its messages or from none, as Discord's client does: a
    /// private one, an announcement thread in an announcement channel, else
    /// a public one, archiving after the channel's default quiet, or three
    /// days. `location` is where in the client it started, such as
    /// "Message". Returns the thread's id; it lists once Discord's
    /// THREAD_CREATE and THREAD_MEMBERS_UPDATE come.
    pub async fn start_thread(
        &self,
        guild: &str,
        channel: &str,
        message: Option<&str>,
        name: &str,
        private: bool,
        location: &str,
    ) -> Result<String> {
        let (announcement, archive_after) = {
            let snapshot = self.snapshots.borrow();
            let parent = snapshot
                .servers
                .iter()
                .find(|server| server.id == guild)
                .and_then(|server| server.channel(channel))
                .ok_or_else(|| anyhow!("BACKCORD doesn't know that channel."))?;
            (parent.announcement, parent.archive_after)
        };
        let kind = match (private, announcement) {
            (true, false) => ready::PRIVATE_THREAD,
            (true, true) => bail!("An announcement channel has no private threads."),
            (false, true) => ready::ANNOUNCEMENT_THREAD,
            (false, false) => ready::PUBLIC_THREAD,
        };
        let body = json!({
            "name": name,
            "type": kind,
            "auto_archive_duration": match archive_after {
                0 => DEFAULT_ARCHIVE,
                minutes => minutes,
            },
            "location": location,
        });
        let thread = self.api.create_thread(channel, message, &body).await?;
        thread["id"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| anyhow!("could not understand Discord's answer"))
    }

    /// A thread an open list of threads found, by id, as Discord gave it,
    /// to open with [`Self::open_thread`]; ask before the list closes.
    pub fn listed_thread(&self, thread: &str) -> Option<Value> {
        self.lock_listed().get(thread).cloned()
    }

    /// Forgets the threads a list of threads found, as it closes.
    pub fn forget_listed_threads(&self) {
        let mut listed = self.lock_listed();
        listed.clear();
        listed.shrink_to_fit();
    }

    fn lock_listed(&self) -> std::sync::MutexGuard<'_, HashMap<String, Value>> {
        self.listed_threads
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Shows a thread of a server beside the channel on screen, or with
    /// none, stops; snapshots list it meanwhile.
    pub fn beside(&self, guild: &str, thread: Option<&str>) {
        let _ = self.requests.send(Request::Beside {
            guild: guild.into(),
            thread: thread.map(str::to_owned),
        });
    }

    /// Joins a thread, or leaves it with `join` false; `location` is the
    /// menu it was chosen from, as Discord's client names it, such as
    /// "Context Menu". Snapshots show it once Discord's
    /// THREAD_MEMBERS_UPDATE comes; one left stays open, as in Discord's
    /// client.
    pub async fn join_thread(&self, thread: &str, join: bool, location: &str) -> Result<()> {
        self.api.thread_member(thread, join, location).await
    }

    /// Closes a thread or forum post, or opens it again, with `archived`;
    /// locks or unlocks it with `locked`; as Discord's client does from its
    /// menu: `PATCH /channels/{id}` with those fields alone. Snapshots show
    /// it once Discord's THREAD_UPDATE comes.
    pub async fn set_thread_state(
        &self,
        thread: &str,
        archived: Option<bool>,
        locked: Option<bool>,
    ) -> Result<()> {
        let mut body = serde_json::Map::new();
        if let Some(archived) = archived {
            body.insert("archived".into(), archived.into());
        }
        if let Some(locked) = locked {
            body.insert("locked".into(), locked.into());
        }
        self.api.edit_channel(thread, &Value::Object(body)).await
    }

    /// Changes this account's notifications in a thread it's in: its mute,
    /// or which of its messages notify. Snapshots show it once Discord's
    /// THREAD_MEMBER_UPDATE comes.
    pub async fn change_thread_notifications(&self, thread: &str, change: Change) -> Result<()> {
        let body = change
            .thread_body()
            .ok_or_else(|| anyhow!("A thread has no such setting."))?;
        self.api.thread_settings(thread, &body).await
    }

    /// Leaves a server this account doesn't own. Snapshots drop it once its
    /// GUILD_DELETE comes.
    pub async fn leave_server(&self, guild: &str) -> Result<()> {
        self.api.leave_guild(guild).await
    }

    /// Leaves a group DM, `silent`ly or not; see [`Api::leave_group`].
    /// Snapshots drop it once its CHANNEL_DELETE comes.
    pub async fn leave_group(&self, channel: &str, silent: bool) -> Result<()> {
        self.api.leave_group(channel, silent).await
    }

    /// Leaves group DMs silently, as Clean Up Inactive Group DMs does, a
    /// thousand at most at a time; see [`Api::bulk_leave_groups`].
    /// Snapshots drop each once its CHANNEL_DELETE comes.
    pub async fn bulk_leave_groups(&self, channels: &[String]) -> Result<()> {
        for batch in channels.chunks(crate::api::BULK_LEAVE_MOST) {
            self.api.bulk_leave_groups(batch).await?;
        }
        Ok(())
    }

    /// Makes an invite link to a group DM; its code. See
    /// [`Api::create_group_invite`].
    pub async fn create_group_invite(&self, channel: &str) -> Result<String> {
        self.api.create_group_invite(channel).await
    }

    /// Removes someone from a group DM this account owns; see
    /// [`Api::remove_recipient`]. Snapshots drop them once its
    /// CHANNEL_RECIPIENT_REMOVE comes.
    pub async fn remove_from_group(&self, channel: &str, user: &str) -> Result<()> {
        self.api.remove_recipient(channel, user).await
    }

    /// Makes someone else the owner of a group DM this account owns; see
    /// [`Api::set_group_owner`]. Snapshots crown them once its
    /// CHANNEL_UPDATE comes.
    pub async fn make_group_owner(&self, channel: &str, user: &str) -> Result<()> {
        self.api.set_group_owner(channel, user).await
    }

    /// Declines a call ringing this account; the call goes on without it.
    pub async fn decline(&self, channel: &str) -> Result<()> {
        let me = self.snapshots.borrow().user_id.clone().unwrap_or_default();
        self.api.stop_ringing(channel, &me).await
    }

    /// Uploads the preview Discord shows of this account's live stream: a
    /// JPEG as a data URI.
    pub async fn stream_preview(&self, stream_key: &str, thumbnail: &str) -> Result<()> {
        self.api.stream_preview(stream_key, thumbnail).await
    }

    /// Tells this account's friends in the stream's server that it went
    /// live; see [`Api::notify_stream`].
    pub async fn notify_stream(&self, stream_key: &str) -> Result<()> {
        self.api.notify_stream(stream_key).await
    }

    /// The address of someone's live stream's preview; none before the first.
    pub async fn stream_preview_url(&self, stream_key: &str) -> Result<Option<String>> {
        self.api.stream_preview_url(stream_key).await
    }

    /// Downloads a file from Discord's CDN, or a picture kept on disk.
    pub async fn download(&self, url: &str, limit: usize) -> Result<Vec<u8>> {
        self.fetch(url, limit, true, None).await
    }

    /// Downloads a file as [`Self::download`] does, handing `coming` all
    /// that came of it so far as each part arrives, and the length told. One
    /// kept on disk comes whole, and `coming` hears nothing of it.
    pub async fn download_coming(
        &self,
        url: &str,
        limit: usize,
        coming: &mut (dyn FnMut(&[u8], Option<u64>) + Send),
    ) -> Result<Vec<u8>> {
        self.fetch(url, limit, true, Some(coming)).await
    }

    /// Downloads a file as [`Self::download`] does, without waiting behind
    /// the pictures downloading: one someone opened, saved or copied, or
    /// one whose caller keeps turns of its own, as avatars and icons do.
    pub async fn download_now(&self, url: &str, limit: usize) -> Result<Vec<u8>> {
        self.fetch(url, limit, false, None).await
    }

    /// The picture at `url` as it was kept on disk, if it was and it's
    /// within `limit`: what [`Self::download`] finds without downloading.
    pub async fn kept_picture(&self, url: &str, limit: usize) -> Option<Vec<u8>> {
        cache::picture(url).await.filter(|kept| kept.len() <= limit)
    }

    async fn fetch(
        &self,
        url: &str,
        limit: usize,
        queued: bool,
        coming: Option<&mut Coming<'_>>,
    ) -> Result<Vec<u8>> {
        // Local Edits: a server's icon or banner chosen from this PC;
        // LarpCord: a picture chosen from it for one's own profile.
        if url.starts_with(crate::localedit::FILE) {
            let path = crate::localedit::local_file(url)
                .or_else(|| crate::larp::local_file(url))
                .context("not a local picture")?;
            let bytes = tokio::fs::read(path).await?;
            anyhow::ensure!(bytes.len() <= limit, "the picture is too large");
            return Ok(bytes);
        }
        // An activity names a game's icon by the game until Discord says
        // which picture it is.
        let icon;
        let url = match activity::icon_application(url) {
            Some(application) => {
                icon = self
                    .application_icon(application)
                    .await?
                    .context("the application has no icon")?;
                icon.as_str()
            }
            None => url,
        };
        if let Some(kept) = cache::picture(url).await.filter(|kept| kept.len() <= limit) {
            tracing::trace!(%url, bytes = kept.len(), "read a Discord picture from cache");
            return Ok(kept);
        }
        tracing::trace!(%url, queued, "fetching a Discord picture from network");
        let data = match (queued, coming) {
            (true, Some(coming)) => self.api.download_coming(url, limit, coming).await?,
            (true, None) => self.api.download(url, limit).await?,
            (false, _) => self.api.download_now(url, limit).await?,
        };
        cache::keep_picture(url, data)
            .await
            .context("the picture was lost while it was kept")
    }

    /// The address of an application's icon, asked of Discord once.
    async fn application_icon(&self, application: &str) -> Result<Option<String>> {
        self.application_icons
            .find(application, |ids| async move {
                let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
                self.api.public_applications(&ids).await
            })
            .await
    }

    /// Downloads a file from Discord's CDN into `file` as it arrives,
    /// returning its size, as a GIF favourite's is kept.
    pub async fn download_into(
        &self,
        url: &str,
        file: &mut std::fs::File,
        limit: u64,
    ) -> Result<u64> {
        self.api.download_into(url, file, limit).await
    }

    /// An attachment's link signed anew, as [`Api::renew_attachment`] has it.
    pub async fn renew_attachment(&self, url: &str) -> Result<String> {
        self.api.renew_attachment(url).await
    }

    /// Several links signed anew at once, as [`Api::renew_attachments`] has it.
    pub async fn renew_attachments(&self, urls: &[String]) -> Result<Vec<(String, String)>> {
        self.api.renew_attachments(urls).await
    }

    /// Asks Discord's CDN for a file's bytes from `from`, up to `to`, as
    /// [`Api::download_part`] does; a video plays while it downloads.
    pub async fn download_part(
        &self,
        url: &str,
        from: u64,
        to: Option<u64>,
        limit: u64,
    ) -> Result<
        api::FilePart<
            impl futures_util::Stream<Item = Result<impl std::ops::Deref<Target = [u8]> + Send + use<>>>
            + Send
            + Unpin
            + use<>,
        >,
    > {
        self.api.download_part(url, from, to, limit).await
    }

    /// Changes whenever a name, avatar or role that messages show changes.
    pub fn names_version(&self) -> u64 {
        self.read_names().version()
    }

    /// As [`Self::names_version`], for what one server (or, for none, a DM)
    /// shows: other servers' member changes leave it.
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

    /// The ids of up to ten server members whose names start with `query`, whose
    /// names, avatars and roles are known once it answers.
    pub async fn search_members(&self, guild: &str, query: &str) -> Result<Vec<String>> {
        let (reply, found) = oneshot::channel();
        self.requests
            .send(Request::Search {
                guild: guild.into(),
                query: query.into(),
                reply,
            })
            .map_err(|_| anyhow!("Discord is offline."))?;
        tokio::time::timeout(SEARCH_TIMEOUT, found)
            .await
            .map_err(|_| anyhow!("Discord didn't answer the search."))?
            .map_err(|_| anyhow!("Discord disconnected during the search."))
    }

    /// Opens the DM with `user`, or finds the one already open; returns its channel
    /// id. The DM list has it once Discord's CHANNEL_CREATE arrives.
    pub async fn open_dm(&self, user: &str) -> Result<String> {
        self.dm_with(user).await
    }

    /// The DM with `user`: the one already listed, or one Discord opens,
    /// which may be new. Discord limits how many new DMs with people (not
    /// bots) an account starts, and flags one that starts many as a spammer.
    async fn dm_with(&self, user: &str) -> Result<String> {
        if let Some(dm) = self.listed_dm(user) {
            return Ok(dm);
        }
        let person = !self.read_names().is_bot(user);
        if person && let Some(wait) = self.lock_new_dms().full(Instant::now()) {
            bail!(
                "You started {NEW_DMS} new DMs in the last few minutes, and Discord treats more as spam. Try again in {} min.",
                wait.as_secs().div_ceil(60)
            );
        }
        let channel = self.api.open_dm_channel(user).await?;
        let dm = channel["id"].as_str().unwrap_or_default().to_owned();
        if person {
            self.lock_new_dms().push(Instant::now());
        }
        // DM by User ID: a bot gets no CHANNEL_CREATE for the DM it opens.
        if crate::botlogin::lists_dms() {
            let _ = self.requests.send(Request::PutDm { channel });
        }
        Ok(dm)
    }

    /// The DM with `user` the DM list has, if it's open.
    fn listed_dm(&self, user: &str) -> Option<String> {
        self.snapshots
            .borrow()
            .conversations
            .iter()
            .find(|conversation| {
                !conversation.group && conversation.person.as_deref() == Some(user)
            })
            .map(|conversation| conversation.id.clone())
    }

    fn lock_new_dms(&self) -> std::sync::MutexGuard<'_, limits::Window> {
        self.new_dms
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// People whose names start with `query`, as Discord's quick switcher
    /// finds them: friends, those known already, and the members of every
    /// server in common that match, whom Discord is asked for, with a
    /// server each shares with this account.
    pub async fn search_people(&self, query: &str) -> Result<Vec<FoundPerson>> {
        let (reply, mut found) = tokio::sync::mpsc::unbounded_channel();
        self.requests
            .send(Request::SearchPeople {
                query: query.into(),
                reply,
            })
            .map_err(|_| anyhow!("Discord is offline."))?;
        let mut members: Vec<(String, String)> = Vec::new();
        let deadline = tokio::time::Instant::now() + SEARCH_TIMEOUT;
        while let Ok(Some(chunk)) = tokio::time::timeout_at(deadline, found.recv()).await {
            members.extend(chunk);
        }
        let mut people: Vec<FoundPerson> = self
            .find_people(query)
            .into_iter()
            .map(|person| FoundPerson {
                username: self.username(&person.id),
                tag: self.server_tag(&person.id),
                id: person.id,
                name: person.name,
                avatar: person.avatar,
                friend: person.friend,
                server: None,
            })
            .collect();
        let snapshot = self.snapshots.borrow().clone();
        let me = snapshot.user_id.clone().unwrap_or_default();
        let server_name = |guild: &str| {
            snapshot
                .servers
                .iter()
                .find(|marked| marked.server.id == guild)
                .map(|marked| marked.server.name.clone())
        };
        for (guild, user) in members {
            if user == me {
                continue;
            }
            if let Some(person) = people.iter_mut().find(|person| person.id == user) {
                if person.server.is_none() {
                    person.server = server_name(&guild);
                }
                continue;
            }
            let names = self.read_names();
            let name = names
                .user_name(&user)
                .or_else(|| names.name(&guild, &user))
                .unwrap_or("Discord user")
                .to_owned();
            let avatar = names.avatar(None, &user);
            drop(names);
            people.push(FoundPerson {
                username: self.username(&user),
                tag: self.server_tag(&user),
                name,
                avatar,
                friend: false,
                server: server_name(&guild),
                id: user,
            });
        }
        Ok(people)
    }

    /// People to start a DM with whose names start with `query`, friends first; with
    /// an empty query, the friends alone.
    pub fn find_people(&self, query: &str) -> Vec<Person> {
        let snapshot = self.snapshots.borrow().clone();
        let me = snapshot.user_id.clone().unwrap_or_default();
        let names = self.read_names();
        let person = |id: &String, friend: bool| Person {
            id: id.clone(),
            name: names.user_name(id).unwrap_or("Discord user").to_owned(),
            avatar: names.avatar(None, id),
            friend,
        };
        let matches = |name: &str| {
            let (name, query) = (name.to_lowercase(), query.to_lowercase());
            name.starts_with(&query) || name.split_whitespace().any(|word| word.starts_with(&query))
        };
        // By their name or their username, as Discord's searches.
        let mut people: Vec<Person> = snapshot
            .friends
            .iter()
            .map(|id| person(id, true))
            .filter(|person| {
                matches(&person.name) || names.username(&person.id).is_some_and(matches)
            })
            .collect();
        people.sort_by_key(|person| person.name.to_lowercase());
        if !query.is_empty() {
            for id in names
                .find_users(query)
                .into_iter()
                .chain(names.find_usernames(query))
            {
                if id != me
                    && !snapshot.friends.contains(&id)
                    && !people.iter().any(|known| known.id == id)
                {
                    people.push(person(&id, false));
                }
            }
        }
        people
    }

    /// The RGB colour of a member's name in a server: their highest coloured
    /// role's, once their roles are known.
    pub fn color(&self, server: &Server, user: &str) -> Option<u32> {
        server.color(self.read_names().roles(&server.id, user))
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

    /// Chooses the key a call about to connect shows in end-to-end
    /// encryption; see [`crate::dave_keys`].
    pub async fn prepare_dave_key(&self) {
        let user = self.snapshots.borrow().user_id.clone();
        crate::dave_keys::prepare(self.api.clone(), user).await;
    }

    /// Asks Discord to join a voice channel, muted like every BACKCORD call at
    /// first, and waits for the voice server it assigns.
    pub async fn join(&self, guild: &str, channel: &str) -> Result<VoiceServer> {
        let (reply, answer) = oneshot::channel();
        self.requests
            .send(Request::Join {
                guild: guild.into(),
                channel: channel.into(),
                reply,
            })
            .map_err(|_| anyhow!("Discord isn't connected. Restart BACKCORD and try again."))?;
        answer
            .await
            .map_err(|_| anyhow!("Discord disconnected while joining voice."))?
    }

    pub fn leave(&self, guild: &str) {
        let _ = self.requests.send(Request::Leave {
            guild: guild.into(),
        });
    }

    /// Shows others whether this account is muted or deafened, and whether
    /// its camera is on.
    pub fn set_self(&self, guild: &str, channel: &str, mute: bool, deaf: bool, video: bool) {
        let _ = self.requests.send(Request::SelfState {
            guild: guild.into(),
            channel: channel.into(),
            mute,
            deaf,
            video,
        });
    }

    /// Starts sharing to the voice channel this account is in, and waits for
    /// the server Discord assigns the stream.
    pub async fn go_live(&self, guild: &str, channel: &str) -> Result<StreamServer> {
        let (reply, answer) = oneshot::channel();
        self.requests
            .send(Request::GoLive {
                guild: guild.into(),
                channel: channel.into(),
                reply,
            })
            .map_err(|_| anyhow!("Discord isn't connected. Restart BACKCORD and try again."))?;
        answer
            .await
            .map_err(|_| anyhow!("Discord disconnected while starting the stream."))?
    }

    /// Starts watching a stream in the voice channel this account is in.
    pub async fn watch(&self, stream_key: &str) -> Result<StreamServer> {
        let (reply, answer) = oneshot::channel();
        self.requests
            .send(Request::Watch {
                stream_key: stream_key.into(),
                reply,
            })
            .map_err(|_| anyhow!("Discord isn't connected. Restart BACKCORD and try again."))?;
        answer
            .await
            .map_err(|_| anyhow!("Discord disconnected while opening the stream."))?
    }

    /// Ends this account's stream, or stops watching someone else's.
    pub fn end_stream(&self, stream_key: &str) {
        let _ = self.requests.send(Request::EndStream {
            stream_key: stream_key.into(),
        });
    }

    pub fn pause_stream(&self, stream_key: &str, paused: bool) {
        let _ = self.requests.send(Request::PauseStream {
            stream_key: stream_key.into(),
            paused,
        });
    }

    /// Asks for these servers' soundboard sounds, which come as
    /// [`Live::SoundboardSounds`], one for each.
    pub fn request_soundboard(&self, guilds: Vec<String>) {
        if !guilds.is_empty() {
            let _ = self.requests.send(Request::Soundboard { guilds });
        }
    }

    /// Discord's own soundboard sounds, asked for the first time only.
    pub async fn default_sounds(&self) -> Result<Arc<[soundboard::Sound]>> {
        let mut kept = self.default_sounds.lock().await;
        if let Some(sounds) = kept.as_ref() {
            return Ok(sounds.clone());
        }
        let sounds: Arc<[soundboard::Sound]> = self.api.default_soundboard_sounds().await?.into();
        *kept = Some(sounds.clone());
        Ok(sounds)
    }

    /// The server `guild`'s most played sounds, by id, the best ranked
    /// first: its soundboard's "Top Sounds in {guildName}".
    pub async fn top_sounds(&self, guild: &str) -> Result<Vec<String>> {
        self.api.top_soundboard_sounds(guild).await
    }

    /// Plays `sound` for everyone in the call `channel`; see
    /// [`Api::send_soundboard_sound`].
    pub async fn send_sound(&self, channel: &str, sound: &soundboard::Sound) -> Result<()> {
        self.api.send_soundboard_sound(channel, sound).await
    }

    /// The account's favourite sounds, in the order the picker shows them.
    pub async fn favorite_sounds(&self) -> Result<Vec<String>> {
        let settings = self.api.frecency_settings().await?;
        Ok(soundboard::read_favorites(&settings).unwrap_or_default())
    }

    /// The account's favourite sounds, as [`Self::favorite_sounds`], and
    /// those it played and how often, as Discord's client counts them for
    /// its suggestions, from one request.
    pub async fn sound_frecency(
        &self,
    ) -> Result<(Vec<String>, Vec<(String, crate::frecency::Uses)>)> {
        let settings = self.api.frecency_settings().await?;
        Ok((
            soundboard::read_favorites(&settings).unwrap_or_default(),
            soundboard::read_played(&settings).unwrap_or_default(),
        ))
    }

    /// Counts a play of the sound `id` in the account's
    /// `played_sound_frecency`, as Discord's client does, for every client's
    /// suggestions: the settings are read, the play counted and the whole
    /// field written back. One count at a time, so none is lost. The
    /// sounds played, counted, come back in USER_SETTINGS_PROTO_UPDATE.
    pub async fn count_sound_play(&self, id: &str) -> Result<()> {
        let _one = self.sound_plays.lock().await;
        let settings = self.api.frecency_settings().await?;
        let mut played = soundboard::read_played(&settings).unwrap_or_default();
        soundboard::count_play(&mut played, id, now_ms());
        self.api
            .set_frecency_settings(&soundboard::write_played(&played))
            .await
    }

    /// Sends an emoji in the call `channel` for everyone there, a custom
    /// one by its id; see [`Api::voice_channel_effect`]. With Nitro it
    /// takes one of Discord's fun animations at random, as Discord's
    /// client does, else the standard one.
    pub async fn send_voice_effect(
        &self,
        channel: &str,
        emoji_id: Option<&str>,
        emoji_name: &str,
        nitro: bool,
    ) -> Result<()> {
        let (animation_type, animation_id) = if nitro {
            (
                soundboard::ANIMATION_PREMIUM,
                rand::random_range(0..=soundboard::LAST_PREMIUM_ANIMATION),
            )
        } else {
            (soundboard::ANIMATION_BASIC, 0)
        };
        self.api
            .voice_channel_effect(channel, emoji_id, emoji_name, animation_type, animation_id)
            .await
    }

    /// Keeps `favorites` as the account's favourite sounds, in place of
    /// the old.
    pub async fn set_favorite_sounds(&self, favorites: &[String]) -> Result<()> {
        self.api
            .set_frecency_settings(&soundboard::write_favorites(favorites))
            .await
    }

    /// Game Mentions: the games Discord's game search finds for `query`, as
    /// it answers: `[{id, name, icon}]`.
    pub async fn reply_extras_game_search(&self, query: &str) -> Result<Value> {
        self.api.games_autocomplete(query).await
    }

    /// Game Mentions: the games with these ids, at most
    /// [`crate::widgets::GAMES_AT_ONCE`], as Discord answers: each with its
    /// summary, companies and websites; those it doesn't know left out.
    pub async fn game_mentions(&self, ids: &[&str]) -> Result<Value> {
        self.api.games(ids).await
    }

    /// Change HypeSquad: joins the house (1 Bravery, 2 Brilliance, 3
    /// Balance) or leaves HypeSquad for none.
    pub async fn set_hypesquad(&self, house: Option<u8>) -> Result<()> {
        self.api.set_hypesquad(house).await
    }

    /// Developer Portal's requests (`developer_tools`): the account's applications,
    /// their bots and its teams, on the developer portal's own routes
    /// (`developer_portal_paths`); any other is refused. When Discord holds one back for
    /// two-factor authentication, it asks as Discord's client does.
    pub async fn developer_tools_dev(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> Result<Value> {
        anyhow::ensure!(
            crate::developer_portal_paths::allowed(method, path),
            "not a request Developer Portal makes"
        );
        self.stepping_up(|| self.api.developer_tools_dev(method, path, body))
            .await
    }

    /// The "channel_extras" plug-ins' reads: a channel's conversation summaries,
    /// a server's profile, its Server Hub and its widgets' data, and games'
    /// names. Any other path is refused, so the window can't ask Discord
    /// for anything else this way.
    pub async fn channel_extras_read(&self, path: &str) -> Result<Value> {
        anyhow::ensure!(
            crate::channel_extras_paths::allowed(path),
            "not a path these plug-ins read"
        );
        self.api.channel_extras_read(path).await
    }

    /// Sets which reactions to this account's messages notify it, for every
    /// client of the account: `settings::REACTIONS_ALL`, `REACTIONS_ONLY_DMS`
    /// or `REACTIONS_NEVER`. The settings come back in
    /// USER_SETTINGS_PROTO_UPDATE.
    pub async fn set_reaction_notifications(&self, kind: u8) -> Result<()> {
        let current = self.api.user_settings().await?;
        self.api
            .set_user_settings(&settings::write_reaction_notifications(&current, kind))
            .await
    }

    /// Sets how loud the soundboard plays, from 0 to 100, for every client
    /// of the account. The settings come back in USER_SETTINGS_PROTO_UPDATE.
    pub async fn set_soundboard_volume(&self, volume: f32) -> Result<()> {
        let current = self.api.user_settings().await?;
        self.api
            .set_user_settings(&soundboard::write_volume(&current, volume))
            .await
    }

    /// Hides this account's stream previews, or shows them again, for every
    /// client of the account (`disable_stream_previews`). The settings come
    /// back in USER_SETTINGS_PROTO_UPDATE.
    pub async fn set_stream_previews_hidden(&self, hidden: bool) -> Result<()> {
        let current = self.api.user_settings().await?;
        self.api
            .set_user_settings(&settings::write_stream_previews_hidden(&current, hidden))
            .await
    }

    /// Allows this account's voice in Clips, or not, for every client of the
    /// account (`clips.allow_voice_recording`). The settings come back in
    /// USER_SETTINGS_PROTO_UPDATE.
    pub async fn set_clips_voice_allowed(&self, allowed: bool) -> Result<()> {
        let current = self.api.user_settings().await?;
        self.api
            .set_user_settings(&settings::write_clips_voice_allowed(&current, allowed))
            .await
    }

    /// Sets the sound that plays as this account joins a voice channel of
    /// `server`, or of any server without one of its own, or takes it away.
    /// `sound` is its id and its own server's, none for Discord's own.
    pub async fn set_join_sound(
        &self,
        server: Option<&str>,
        sound: Option<(&str, Option<&str>)>,
    ) -> Result<()> {
        let current = self.api.user_settings().await?;
        self.api
            .set_user_settings(&soundboard::write_join_sound(&current, server, sound))
            .await
    }

    /// Has Discord play this account's join sound for the others in the
    /// call `channel`; see [`Api::custom_call_sound`].
    pub async fn play_join_sound(&self, channel: &str) -> Result<()> {
        let animation = rand::random_range(10..=15);
        self.api.custom_call_sound(channel, animation).await
    }

    /// A sound's file, MP3 or Ogg, at once rather than behind the pictures
    /// queued: it plays as soon as it's here.
    pub async fn sound_file(&self, id: &str) -> Result<Vec<u8>> {
        self.api
            .download_now(&soundboard::file(id), SOUND_FILE_LIMIT)
            .await
    }
}

/// Discord takes sounds up to 512 KiB.
const SOUND_FILE_LIMIT: usize = 1 << 20;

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

/// What a purchase's or a claim's answer means; an error that isn't
/// Discord's refusal, such as a lost connection, says so, for the person to
/// check before buying again.
fn purchase_outcome(answer: Result<Value>) -> crate::shop::Outcome {
    match answer {
        Ok(answer) => crate::shop::outcome(Ok(&answer)),
        Err(error) => match error.downcast_ref::<crate::shop::Refusal>() {
            Some(refusal) => crate::shop::outcome(Err(refusal)),
            None if crate::api::slow_down(&error).is_some()
                || error.is::<crate::captcha::Closed>() =>
            {
                crate::shop::Outcome::Unsent(error.to_string())
            }
            None => crate::shop::Outcome::Unsure(format!("{error:#}")),
        },
    }
}

/// Unix milliseconds now.
pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// Keeps the favourite GIFs on disk, off the async threads.
pub async fn keep_favorite_gifs(favorites: Vec<crate::gifs::Favorite>) {
    let _ = tokio::task::spawn_blocking(move || cache::keep_favorite_gifs(&favorites)).await;
}

/// The bans in a list of them, skipping any without a user.
fn parse_bans(bans: &Value) -> Vec<server_settings::Ban> {
    bans.as_array()
        .into_iter()
        .flatten()
        .filter_map(server_settings::parse_ban)
        .collect()
}

/// An overwrite as Discord's client sends it: type 0 for a role and 1 for
/// a member, and the bits as decimal strings.
fn overwrite_body(overwrite: &ready::Overwrite) -> Value {
    json!({
        "id": overwrite.id,
        "type": u8::from(overwrite.member),
        "allow": overwrite.allow.to_string(),
        "deny": overwrite.deny.to_string(),
    })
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The day's catalog came down as the first channel loaded.
    #[test]
    fn kept_frames_let_the_first_channel_load_before_the_catalog() {
        assert!(frames_wait(1, true) >= Duration::from_secs(5));
        assert_eq!(frames_wait(0, true), Duration::ZERO, "none to show");
        assert_eq!(frames_wait(1, false), Duration::ZERO, "no effects kept");
    }

    /// A captcha closed before buying never let the purchase go: it isn't
    /// one to check on before trying again, as a lost answer is.
    #[test]
    fn a_purchase_whose_captcha_was_closed_charged_nothing() {
        use crate::shop::Outcome;
        assert_eq!(
            purchase_outcome(Err(crate::captcha::Closed.into())),
            Outcome::Unsent("The captcha was closed. Try again.".into())
        );
        assert_eq!(
            purchase_outcome(Err(anyhow!("Can't reach Discord."))),
            Outcome::Unsure("Can't reach Discord.".into())
        );
    }

    /// A new server tag makes a kept profile out of date, as a new avatar
    /// does; and so does any change of this account's own, whose banner and
    /// bio Names doesn't hold.
    #[test]
    fn a_new_tag_or_an_own_change_makes_a_kept_profile_old() {
        let user = |tag: Value| serde_json::json!({"id": "7", "username": "ann", "avatar": null, "primary_guild": tag});
        let mut names = Names::default();
        names.learn_user(&user(Value::Null));
        let before = Face::of(&names, PRIVATE, "7", false);
        names.learn_user(&user(serde_json::json!({
            "identity_guild_id": "9", "identity_enabled": true, "tag": "CREW", "badge": "b",
        })));
        let tagged = Face::of(&names, PRIVATE, "7", false);
        assert_ne!(before, tagged);

        let own = Face::of(&names, PRIVATE, "7", true);
        let version = names.version();
        names.own_changed();
        assert_ne!(names.version(), version);
        assert_ne!(Face::of(&names, PRIVATE, "7", true), own);
        assert_eq!(Face::of(&names, PRIVATE, "7", false), tagged, "others stay");
    }

    /// Only Discord's answer about that one message gives a deletion up; a
    /// limit, a login refused or no connection is asked again.
    #[test]
    fn only_a_messages_own_refusal_ends_its_deletion() {
        let refused = |status: u16| {
            let status = reqwest::StatusCode::from_u16(status).unwrap();
            refused_here(
                &anyhow::Error::new(crate::api::Refused(status)).context("Discord refused"),
            )
        };
        assert!(refused(403) && refused(404));
        assert!(!refused(401) && !refused(429) && !refused(500));
        assert!(!refused_here(&anyhow!("Can't reach Discord.")));
    }

    /// One already gone isn't one Discord wouldn't delete, and an archived
    /// thread's refusal stands for the rest of its messages.
    #[test]
    fn a_gone_message_is_not_a_refused_one() {
        let refused = |status: u16, code: u64| {
            let status = reqwest::StatusCode::from_u16(status).unwrap();
            let error = anyhow::Error::new(crate::api::DiscordError {
                code,
                message: String::new(),
            });
            purge_refusal(&error.context(crate::api::Refused(status)))
        };
        assert_eq!(refused(404, 10008), Some(Purge::Gone));
        assert_eq!(
            refused(400, 50083),
            Some(Purge::Refused { channel_too: true })
        );
        assert_eq!(
            refused(403, 50021),
            Some(Purge::Refused { channel_too: false })
        );
        assert_eq!(refused(429, 0), None);
        assert_eq!(refused(500, 0), None);
    }

    /// A purge waits all Discord asks for, however long.
    #[test]
    fn a_purge_waits_all_that_discord_asks() {
        let hour = Duration::from_secs(3600);
        let error = anyhow::Error::new(crate::api::SlowDown(hour)).context("Discord refused");
        assert_eq!(purge_wait(&error), hour);
        assert_eq!(purge_wait(&anyhow!("slow down")), PURGE_BACKOFF);
        assert_eq!(indexing_wait(Some(300)), Duration::from_secs(301));
        assert_eq!(indexing_wait(Some(0)), SEARCH_RETRY);
        assert_eq!(indexing_wait(None), SEARCH_RETRY);
    }
}
