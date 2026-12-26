//! The account as the gateway session sees it: servers, voice, DMs, friends
//! and settings, kept current from dispatched events.

use std::{
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    sync::{Arc, RwLock},
};

use serde_json::Value;

use super::{
    Account, BlockedUser, ClientState, Conversation, DO_NOT_DISTURB, Friend, FriendRequest, Live,
    Preview, Snapshot, Status, VoiceMap, VoiceMember, VoiceServer, marks::Published, now_ms,
    server,
};
use crate::{
    activity::{self, Activities},
    event::Event,
    marked::{MarkedServer, ServerMarks},
    member_list::{self, ListedMember, Presence},
    message::{Message, Names},
    notify_rules::Verdict,
    ready::{self, PRIVATE, Private, Server},
    settings::{self, CustomStatus},
    stream::{self, StreamServer},
    unread::Unreads,
};

/// Relationship types: a friend, someone blocked, and friend requests to and
/// from this account.
const FRIEND: u64 = 1;
const BLOCKED: u64 = 2;
const INCOMING_REQUEST: u64 = 3;
const OUTGOING_REQUEST: u64 = 4;

/// The activity type of a custom status.
const CUSTOM_ACTIVITY: u64 = 4;

/// The lists of people the last snapshot gave, each kept with a fingerprint
/// of what made it.
#[derive(Default)]
struct Kept {
    /// By DM id.
    conversations: HashMap<String, (u64, Arc<Conversation>)>,
    friends: Option<(u64, Arc<[String]>)>,
    friend_list: Option<(u64, Arc<[Friend]>)>,
    blocked: Option<(u64, Arc<[String]>)>,
    blocked_list: Option<(u64, Arc<[BlockedUser]>)>,
    ignored: Option<(u64, Arc<[String]>)>,
    friend_requests: Option<(u64, Arc<[FriendRequest]>)>,
    /// What the lists of friends, blocked people and requests above were
    /// last made or found the same from, so a snapshot after which none of
    /// it changed shares them all without fingerprinting each person.
    people: Option<PeopleMade>,
}

/// What [`Kept`]'s lists of people were made from: the tracker's
/// [`Tracker::people_generation`], the names' version, and each person's
/// name's fingerprint ([`Tracker::people_names`]).
struct PeopleMade {
    generation: u64,
    names: u64,
    shown: Vec<usize>,
}

/// The last snapshot's people in voice and what they were made from; see
/// [`Tracker::voice_map`].
struct VoiceKept {
    generation: u64,
    names: u64,
    edits: u64,
    /// The servers someone was in voice in, as they were and in the order of
    /// [`Tracker::servers`], compared by address: a role's colour changes a
    /// server. Not the others, which would keep the server as it was before
    /// each change beside the one it is now.
    servers: Vec<Arc<Server>>,
    /// How many servers there were: one may have come since.
    of: usize,
    /// Each person's name's and decoration's fingerprints, in the order of
    /// [`Tracker::voice`].
    shown: Vec<usize>,
    map: VoiceMap,
}

/// Whether each of `kept` is still among `servers`, unchanged and in the
/// same order.
fn still_there(kept: &[Arc<Server>], servers: &[Arc<Server>]) -> bool {
    let mut servers = servers.iter();
    kept.iter().all(|kept| {
        servers
            .find(|server| server.id == kept.id)
            .is_some_and(|server| Arc::ptr_eq(kept, server))
    })
}

/// A looked-up name's fingerprint, its text hashed, or 0 for none: a name
/// learned for the first time, a new username or one given locally (Local
/// Nicknames) changes no [`Names::version`], so the names are compared too.
/// By their text, not where they lie: a name freed and another made in its
/// place could lie at the same address.
fn name_print(name: Option<&str>) -> usize {
    use std::hash::{Hash, Hasher};
    name.map_or(0, |name| {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        name.hash(&mut hasher);
        // Never 0, which is no name.
        (hasher.finish() as usize) | 1
    })
}

/// The lists of people in a snapshot.
struct People {
    conversations: Vec<Arc<Conversation>>,
    friends: Arc<[String]>,
    friend_list: Arc<[Friend]>,
    blocked: Arc<[String]>,
    blocked_list: Arc<[BlockedUser]>,
    ignored: Arc<[String]>,
    friend_requests: Arc<[FriendRequest]>,
}

/// Whether a DM is muted and unread, its mentions and the last message
/// read, as [`Unreads::private_marks`] gives them.
type Marks = (bool, bool, u64, u64);

/// The list `kept` holds when `inputs`, the fingerprint of what makes it,
/// is the same as when it was made; otherwise a new one.
fn shared<T: ?Sized>(
    kept: &mut Option<(u64, Arc<T>)>,
    inputs: u64,
    make: impl FnOnce() -> Arc<T>,
) -> Arc<T> {
    match kept {
        Some((last, list)) if *last == inputs => list.clone(),
        _ => kept.insert((inputs, make())).1.clone(),
    }
}

/// A hash of what makes a list, to tell whether it changed.
fn fingerprint(value: &impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// What Discord says of a friend or a DM's person.
#[derive(Clone, Default, PartialEq, Eq, Hash)]
struct Known {
    presence: Presence,
    /// Where they're online; see [`crate::platforms`].
    clients: crate::platforms::Clients,
    /// Their custom status, else what they're doing, on one line.
    activity: Option<String>,
    activities: Activities,
}

struct VoiceEntry {
    channel: String,
    /// The voice session, which a stream connection reuses.
    session: Option<String>,
    /// Muted and deafened by themselves, and by the server.
    muted: bool,
    deafened: bool,
    server_muted: bool,
    server_deafened: bool,
    streaming: bool,
    video: bool,
    /// On a stage, not allowed to speak: in its audience.
    suppressed: bool,
    /// When they asked to speak on a stage, in Unix milliseconds.
    requested: Option<u64>,
}

/// The account's servers and voice channels, kept current from gateway events.
/// [`Tracker::people_sets`]: who presences matter for.
#[derive(Debug, Default)]
struct PeopleSets {
    in_private: HashSet<String>,
    shown: HashSet<String>,
}

/// How long at most a snapshot reuses the last one's unread marks when
/// nothing said they changed.
const MARKS_HOLD: u64 = 5_000;

pub(super) struct Tracker {
    pub(super) me: String,
    /// This gateway session, from READY; a voice state of this account with
    /// another is on another client.
    pub(super) session: Option<String>,
    /// This account's Nitro, as [`Account::premium_type`], and its place
    /// in a Nitro Squad, as [`Account::premium_group`].
    premium: u8,
    premium_group: u8,
    /// Whether this account has two-factor authentication on.
    mfa: bool,
    /// Whether it has an email address, as [`Account::has_email`], and
    /// whether the address is verified.
    email: bool,
    email_verified: bool,
    /// What Discord asks of the account first, as
    /// [`Account::required_action`].
    required_action: Option<String>,
    /// Its custom typing indicator, as [`Account::typing_style`].
    typing_style: Option<crate::typing_style::TypingStyle>,
    /// This login's session's hash, as [`Account::auth_session`].
    auth_session: Option<String>,
    /// Changed through [`Self::server_mut`], which copies one a snapshot
    /// still shares.
    pub(super) servers: Vec<Arc<Server>>,
    /// Each server as the last snapshot marked it, by id.
    published: HashMap<String, Published>,
    /// The map [`Self::published`] was before the last snapshot, emptied,
    /// for the next to fill.
    emptied: HashMap<String, Published>,
    /// Until when (Unix ms) the unread marks the last snapshot published
    /// still hold: nothing unread changed since, and no thread went quiet
    /// nor mute ended. 0 once something did, so the next one marks again.
    marks_hold_until: u64,
    /// The servers whose unread state changed while the others' marks hold:
    /// a message in one doesn't have the next snapshot go over every channel
    /// of the account.
    marks_stale: HashSet<String>,
    /// The status's custom emoji last looked for in the servers, by id, and
    /// whether it moves; none once their emoji changed.
    status_emoji: std::sync::Mutex<Option<(String, bool)>>,
    /// The lists of people the last snapshot gave.
    kept: Kept,
    names: Arc<RwLock<Names>>,
    /// Where each user is in voice, by server and user id; DM and group DM
    /// calls go under [`PRIVATE`].
    voice: HashMap<(String, String), VoiceEntry>,
    /// Counts the changes to [`Self::voice`]; see [`Self::voice_mut`].
    voice_generation: u64,
    /// READY_SUPPLEMENTAL, which says who is in voice, is still to come.
    voice_unknown: bool,
    /// The people in voice the last snapshot gave, shared with the next
    /// while nothing they were made from changed.
    voice_kept: Option<VoiceKept>,
    /// When each busy server voice channel's session started, in Unix
    /// seconds, by channel id; shared with snapshots while it stays the
    /// same.
    voice_started: Arc<HashMap<String, u64>>,
    /// The status of each server voice channel that has one, by channel id;
    /// shared with snapshots while it stays the same.
    voice_status: Arc<HashMap<String, Arc<str>>>,
    /// The Activities going on in voice channels, by channel id; shared
    /// with snapshots while they stay the same.
    voice_activities: Arc<HashMap<String, Vec<activity::VoiceActivity>>>,
    /// The calls in DMs and group DMs, by channel id, with whom each rings.
    calls: HashMap<String, Vec<String>>,
    /// This account's roles, by server id.
    my_roles: HashMap<String, Vec<String>>,
    /// The servers where this account is a pending member, which hasn't
    /// completed their verification steps.
    my_pending: HashSet<String>,
    pub(super) unreads: Unreads,
    /// The versions READY gave the read states and settings, kept with
    /// [`Self::unreads`] for the next IDENTIFY.
    versions: ClientState,
    /// DMs and group DMs.
    private: Vec<Private>,
    /// What friends and DM people are doing: whether they're around, the
    /// line under their name, and their activities in full.
    presences: HashMap<String, Known>,
    /// The account's friends, by user id.
    friends: Vec<String>,
    /// Counts the changes to the friends, the blocked and ignored, the
    /// requests, the friends' nicknames and since when, and the presences,
    /// which the snapshot's lists of people are made from.
    people_generation: u64,
    /// Who is in a DM or group DM with this account, and the one other
    /// person of each one-to-one DM and each friend, worked out once from
    /// `private` and `friends` and again after they change: every presence
    /// asks.
    people_sets: std::sync::OnceLock<PeopleSets>,
    /// Those this account blocked, by user id.
    blocked: Vec<String>,
    /// Those this account ignores, by user id.
    ignored: Vec<String>,
    /// The nicknames this account gave its friends, by user id.
    nicknames: HashMap<String, String>,
    /// When its friendships began, in Unix milliseconds, by user id.
    friends_since: HashMap<String, u64>,
    /// The server list's order and folders, from the settings.
    order: Vec<String>,
    /// Shared with the snapshots while they stay the same.
    folders: Arc<[settings::Folder]>,
    /// The Favorites, from the settings.
    favorites: Arc<crate::favorites::Favorites>,
    /// This account's status and custom status, from its settings.
    pub(super) status: String,
    pub(super) custom_status: Option<CustomStatus>,
    /// How long nobody uses BACKCORD before it's away, in seconds, from the
    /// settings.
    pub(super) afk_timeout: u64,
    /// Whether the account shares the game it plays, from the settings, and
    /// the game it shows.
    pub(super) show_game: bool,
    /// The settings' `status`, as Discord last sent it: what a change to the
    /// status, custom status or game sharing starts from.
    pub(super) status_settings: Option<Arc<[u8]>>,
    /// When the status ends by itself, in Unix milliseconds, from the
    /// settings.
    pub(super) status_until: Option<u64>,
    /// The privacy and safety settings.
    privacy: Arc<crate::privacy::Privacy>,
    /// Whether Discord lets the account see age-restricted content, and
    /// whether its settings offer age-restricted commands in DMs.
    nsfw_allowed: bool,
    nsfw_commands_in_dms: bool,
    /// Which reactions to this account's messages notify it, as its
    /// settings say (`settings::REACTIONS_ALL` and the others).
    reaction_notifications: u8,
    convert_emoticons: bool,
    pub(super) playing: Option<Arc<crate::own_activity::Playing>>,
    /// Whether a game plays, Custom Activity or not.
    pub(super) game_running: bool,
    /// What this session and another of this account's show it doing, and
    /// the two together as its own profile shows them.
    here: Vec<Value>,
    elsewhere: Vec<Value>,
    own_activities: crate::activity::Activities,
    /// The soundboard's volume and join sounds, from the settings.
    soundboard_volume: Option<f32>,
    join_sounds: Arc<[crate::soundboard::JoinSound]>,
    /// Whether this account's streams send no preview, from the settings.
    stream_previews_hidden: bool,
    /// Whether this account's voice may be in Clips, from the settings.
    clips_voice_allowed: bool,
    /// Friend requests by user id: whether each came to this account, whether
    /// Discord took it for spam, and when it was sent.
    requests: HashMap<String, (bool, bool, String)>,
    /// Each message request's latest message, by channel id, and the
    /// requests whose message was asked of Discord.
    previews: HashMap<String, Preview>,
    previews_asked: HashSet<String>,
    /// The RTC server of each stream this account shares or watches, by key.
    streams: HashMap<String, String>,
    /// The channel or thread on screen, and a thread beside it, each of
    /// which lists while it shows though this account isn't in it.
    viewing: Option<String>,
    beside: Option<String>,
}

/// What READY's partial servers came to, for the startup line and the
/// deletes Discord couldn't say.
#[derive(Default)]
pub(super) struct Merged {
    pub(super) servers: usize,
    pub(super) partial: usize,
    /// Partial servers whose deletes Discord couldn't say: op 30 asks.
    pub(super) unsynced: Vec<String>,
}

/// When a voice channel's session started, in Unix seconds, as Discord
/// writes it: VOICE_CHANNEL_START_TIME_UPDATE gives seconds, and CHANNEL_INFO
/// is documented as an ISO 8601 time, so either is read; `null` is none.
fn start_time(value: &Value) -> Option<u64> {
    match value {
        Value::Number(seconds) => seconds.as_u64(),
        Value::String(text) => text
            .parse()
            .ok()
            .or_else(|| crate::message::iso_ms(text).map(|ms| ms / 1000)),
        _ => None,
    }
    .filter(|seconds| *seconds > 0)
}

/// A user's Nitro from their user object, as [`Account::premium_type`].
/// Discord's premium source for Nitro that comes from a premium
/// subscription group, a Nitro Squad.
const SUBSCRIPTION_GROUP: u64 = 4;

/// The account's place in a Nitro Squad, as READY's `premium_state` gives
/// it: its group role when its Nitro comes from a group, else 0. See
/// https://docs.discord.food/resources/user#premium-state-structure.
fn premium_group(user: &Value) -> u8 {
    let state = &user["premium_state"];
    if state["premium_source"].as_u64() != Some(SUBSCRIPTION_GROUP) {
        return 0;
    }
    state["premium_subscription_group_role"]
        .as_u64()
        .and_then(|role| u8::try_from(role).ok())
        .unwrap_or_default()
}

/// What Discord asks of the account before it may go on, as READY's and
/// USER_REQUIRED_ACTION_UPDATE's `required_action` say: none when empty or
/// null.
fn required_action(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|action| !action.is_empty())
        .map(str::to_owned)
}

fn premium_type(user: &Value) -> u8 {
    user["premium_type"]
        .as_u64()
        .and_then(|premium| u8::try_from(premium).ok())
        .unwrap_or_default()
}

impl Tracker {
    #[cfg(test)]
    pub(super) fn from_ready(me: String, ready: &Value, names: Arc<RwLock<Names>>) -> Self {
        let servers = ready::servers(ready);
        Self::built(me, ready, names, servers, Unreads::from_ready(ready))
    }

    /// The account as READY gives it when BACKCORD identified with what it
    /// had (see [`super::client_state`]): servers READY marks partial are
    /// `earlier`'s, brought up to date with what changed, and the read
    /// states and settings READY marks partial go over `kept`'s. Fails
    /// when READY has a partial server BACKCORD doesn't, which only a cache
    /// that doesn't match its versions would cause; the next IDENTIFY then
    /// asks for everything.
    pub(super) fn from_ready_kept(
        me: String,
        ready: &Value,
        names: Arc<RwLock<Names>>,
        earlier: &[MarkedServer],
        kept: Option<ClientState>,
    ) -> anyhow::Result<(Self, Merged)> {
        let mut merged = Merged::default();
        let mut servers = Vec::new();
        for guild in ready["guilds"].as_array().into_iter().flatten() {
            merged.servers += 1;
            if !ready::is_partial(guild) {
                servers.extend(ready::server(guild));
                continue;
            }
            let id = guild["id"].as_str().unwrap_or_default();
            let Some(known) = earlier.iter().find(|known| known.id == id) else {
                anyhow::bail!("Discord sent server {id} partial, and BACKCORD doesn't have it");
            };
            merged.partial += 1;
            if guild["unable_to_sync_deletes"] == true {
                merged.unsynced.push(id.to_owned());
            }
            // From the server as Discord has it: the snapshot's copy carries
            // Local Edits, which merged in would pass for Discord's names.
            servers.push(known.server.real().merge_partial(guild));
        }
        let unreads = Unreads::from_ready_with(ready, kept.map(|kept| kept.unreads));
        let mut tracker = Self::built(me, ready, names, servers, unreads);
        // This account's roles, and whether it's a pending member, where
        // READY left its member out.
        for known in earlier {
            if tracker.my_roles.contains_key(&known.id)
                || !tracker.servers.iter().any(|server| server.id == known.id)
            {
                continue;
            }
            if known.server.my_pending {
                tracker.my_pending.insert(known.id.clone());
            }
            if !known.marks.roles.is_empty() {
                tracker
                    .my_roles
                    .insert(known.id.clone(), known.marks.roles.clone());
            }
        }
        let channels: HashSet<&str> = tracker
            .servers
            .iter()
            .flat_map(|server| {
                server
                    .text_channels
                    .iter()
                    .chain(&server.voice_channels)
                    .chain(&server.threads)
            })
            .map(|channel| channel.id.as_str())
            .chain(tracker.private.iter().map(|private| private.id.as_str()))
            // A server in an outage has no channels until it's back.
            .chain(
                earlier
                    .iter()
                    .filter(|known| {
                        tracker
                            .servers
                            .iter()
                            .any(|server| server.id == known.id && server.unavailable)
                    })
                    .flat_map(|known| {
                        known
                            .server
                            .text_channels
                            .iter()
                            .chain(&known.server.voice_channels)
                            .chain(&known.server.threads)
                    })
                    .map(|channel| channel.id.as_str()),
            )
            .collect();
        let channels: HashSet<String> = channels.into_iter().map(str::to_owned).collect();
        tracker
            .unreads
            .retain_channels(|channel| channels.contains(channel));
        Ok((tracker, merged))
    }

    /// The channels read that no server or DM listed has; see
    /// [`Unreads::unlisted`].
    pub(super) fn unlisted_reads(&self) -> Vec<String> {
        let known: HashSet<&str> = self
            .servers
            .iter()
            .flat_map(|server| {
                server
                    .text_channels
                    .iter()
                    .chain(&server.voice_channels)
                    .chain(&server.threads)
            })
            .map(|channel| channel.id.as_str())
            .chain(self.private.iter().map(|private| private.id.as_str()))
            .collect();
        self.unreads.unlisted(|channel| known.contains(channel))
    }

    /// What the cache keeps beside the snapshot, for the next IDENTIFY: a
    /// copy of the unread state, made only to be saved.
    pub(super) fn kept_state(&self) -> ClientState {
        ClientState {
            unreads: self.unreads.clone(),
            ..self.versions.clone()
        }
    }

    /// The same, as the session ends, taking the unread state rather than
    /// copying it.
    pub(super) fn take_kept(&mut self) -> ClientState {
        ClientState {
            unreads: std::mem::take(&mut self.unreads),
            ..self.versions.clone()
        }
    }

    fn built(
        me: String,
        ready: &Value,
        names: Arc<RwLock<Names>>,
        servers: Vec<Server>,
        unreads: Unreads,
    ) -> Self {
        crate::local_look::set_me(&me);
        crate::plugin_feed::set_me(&me);
        crate::activity::set_gateway_session(ready["session_id"].as_str());
        let mut tracker = Self {
            me,
            session: ready["session_id"].as_str().map(str::to_owned),
            premium: premium_type(&ready["user"]),
            premium_group: premium_group(&ready["user"]),
            mfa: ready["user"]["mfa_enabled"].as_bool().unwrap_or_default(),
            email: ready["user"]["email"].is_string(),
            email_verified: ready["user"]["verified"].as_bool().unwrap_or_default(),
            required_action: required_action(&ready["required_action"]),
            typing_style: crate::typing_style::TypingStyle::parse(
                &ready["user"]["typing_indicator_style"],
            ),
            auth_session: ready["auth_session_id_hash"].as_str().map(str::to_owned),
            nsfw_allowed: ready["user"]["nsfw_allowed"].as_bool().unwrap_or_default(),
            nsfw_commands_in_dms: false,
            reaction_notifications: settings::REACTIONS_ALL,
            convert_emoticons: true,
            servers: servers.into_iter().map(Arc::new).collect(),
            published: HashMap::new(),
            emptied: HashMap::new(),
            marks_hold_until: 0,
            marks_stale: HashSet::new(),
            status_emoji: std::sync::Mutex::new(None),
            kept: Kept::default(),
            names,
            voice: HashMap::new(),
            voice_generation: 0,
            // A bot gets none: its servers come one by one with theirs.
            voice_unknown: ready["user"]["bot"] != true,
            voice_kept: None,
            voice_started: Arc::default(),
            voice_status: Arc::default(),
            voice_activities: Arc::default(),
            calls: HashMap::new(),
            my_roles: HashMap::new(),
            my_pending: HashSet::new(),
            unreads,
            versions: ClientState::versions_from(ready),
            private: Vec::new(),
            presences: HashMap::new(),
            friends: Vec::new(),
            people_generation: 0,
            people_sets: std::sync::OnceLock::new(),
            blocked: Vec::new(),
            ignored: Vec::new(),
            nicknames: HashMap::new(),
            friends_since: HashMap::new(),
            order: Vec::new(),
            folders: Arc::from([]),
            favorites: Arc::default(),
            status: "online".into(),
            custom_status: None,
            afk_timeout: settings::AFK_TIMEOUT,
            // As in Discord's apps, until the settings say otherwise.
            show_game: true,
            status_settings: None,
            status_until: None,
            privacy: Arc::default(),
            playing: None,
            game_running: false,
            here: Vec::new(),
            elsewhere: Vec::new(),
            own_activities: Default::default(),
            soundboard_volume: None,
            join_sounds: Arc::from([]),
            stream_previews_hidden: false,
            clips_voice_allowed: true,
            requests: HashMap::new(),
            previews: HashMap::new(),
            previews_asked: HashSet::new(),
            streams: HashMap::new(),
            viewing: None,
            beside: None,
        };
        tracker.sessions(&ready["sessions"]);
        tracker.sort_servers();
        // READY's settings are whole: a client theme they don't name is none.
        crate::mq10_client_theme::forget();
        if let Some(encoded) = ready["user_settings_proto"].as_str() {
            tracker.settings(encoded);
        }
        for relationship in ready["relationships"].as_array().into_iter().flatten() {
            tracker.relationship(relationship);
        }
        tracker.learn_user(&ready["user"]);
        for user in ready["users"].as_array().into_iter().flatten() {
            tracker.learn_user(user);
        }
        for channel in ready["private_channels"].as_array().into_iter().flatten() {
            tracker.put_private(channel);
        }
        tracker.learn_members(&ready["guilds"], &ready["merged_members"]);
        tracker
    }

    /// Keeps what `earlier` knew of servers READY gave as unavailable, as it
    /// gives only their ids, and the names of channels Discord obfuscates.
    pub(super) fn keep_unavailable(&mut self, earlier: &[MarkedServer]) {
        for server in self.servers.iter_mut().filter(|server| !server.unavailable) {
            if let Some(known) = earlier.iter().find(|known| known.id == server.id) {
                Arc::make_mut(server).keep_names(known.server.real());
            }
        }
        for server in self.servers.iter_mut().filter(|server| server.unavailable) {
            if let Some(known) = earlier.iter().find(|known| known.id == server.id) {
                // As Discord has it, without Local Edits, and pending as the
                // snapshot's copy says. That copy carries a timeout too, which
                // isn't kept.
                let mut kept = Server::clone(known.server.real());
                kept.unavailable = true;
                kept.my_timeout = None;
                kept.my_pending = known.server.my_pending;
                *server = Arc::new(kept);
            }
        }
        self.sort_servers();
    }

    /// Keeps the thread `channel` of `guild`, on screen, if `earlier` knew
    /// it and READY, which lists only the threads this account is in,
    /// didn't.
    pub(super) fn keep_thread(&mut self, earlier: &[MarkedServer], guild: &str, channel: &str) {
        let Some(thread) = earlier
            .iter()
            .find(|server| server.id == guild)
            .and_then(|server| {
                let threads = &server.real().threads;
                threads.iter().find(|thread| thread.id == channel)
            })
        else {
            return;
        };
        if let Some(server) = self.server_mut(guild)
            && server.channel(channel).is_none()
        {
            let mut thread = thread.clone();
            if let Some(details) = thread.thread.as_deref_mut() {
                details.leave();
            }
            server.threads.push(thread);
            server
                .threads
                .sort_by_key(|thread| std::cmp::Reverse(thread.id.parse::<u64>().unwrap_or(0)));
        }
    }

    /// Takes a server's events as `GET /guilds/{id}/scheduled-events`
    /// listed them; false for a server it doesn't know.
    pub(super) fn put_events(&mut self, guild: &str, events: Vec<ready::ScheduledEvent>) -> bool {
        let Some(server) = self.server_mut(guild) else {
            return false;
        };
        server.put_events(events);
        true
    }

    /// Learns of a thread from its channel object.
    pub(super) fn put_thread(&mut self, guild: &str, thread: &Value) {
        self.unreads.learn_thread(thread);
        self.marks_changed();
        if let Some(server) = self.server_mut(guild) {
            server.put_thread(thread);
        }
    }

    /// Puts a server's channels and categories where `placements` say,
    /// giving where they were.
    pub(super) fn place(
        &mut self,
        guild: &str,
        placements: &[ready::Placement],
    ) -> Vec<ready::Placement> {
        self.server_mut(guild)
            .map(|server| server.place(placements))
            .unwrap_or_default()
    }

    /// Applies one dispatched event; returns whether anything visible changed.
    pub(super) fn apply(&mut self, event: &Event, data: &Value) -> bool {
        if *event == Event::MessageCreate {
            let author = data["author"]["id"].as_str().unwrap_or_default();
            self.unreads.hushed = self
                .blocked
                .iter()
                .chain(&self.ignored)
                .any(|user| user == author);
        }
        let unreads = self.unreads.apply(event, data, &self.me, &self.my_roles);
        if unreads {
            match (event, data["guild_id"].as_str()) {
                // The busiest events, which change one server's marks alone.
                (
                    Event::MessageCreate | Event::PassiveUpdateV1 | Event::PassiveUpdateV2,
                    Some(guild),
                ) => {
                    if !self.marks_stale.contains(guild) {
                        self.marks_stale.insert(guild.to_owned());
                    }
                }
                _ => self.marks_changed(),
            }
        }
        self.apply_servers(event, data) || unreads
    }

    /// Takes in the list of this account's sessions; returns whether what it
    /// shows it doing changed.
    fn sessions(&mut self, sessions: &Value) -> bool {
        self.elsewhere = crate::activity::elsewhere(sessions, self.session.as_deref());
        // Where this account is online, which its own presence never says.
        let clients = crate::platforms::Clients::of_sessions(sessions);
        let moved = crate::platforms::of(&self.me) != clients;
        crate::platforms::set(&self.me, clients);
        self.own_activities_changed() || moved
    }

    /// Takes in what this session sends Discord it's doing; returns whether
    /// what the account shows changed.
    pub(super) fn shows_here(&mut self, activities: &Value) -> bool {
        self.here = activities.as_array().cloned().unwrap_or_default();
        self.own_activities_changed()
    }

    fn own_activities_changed(&mut self) -> bool {
        let shown = crate::activity::own(&self.here, &self.elsewhere);
        let changed = shown != self.own_activities;
        if changed {
            self.own_activities = shown;
        }
        changed
    }

    fn apply_servers(&mut self, event: &Event, data: &Value) -> bool {
        if matches!(
            event,
            Event::GuildEmojisUpdate | Event::GuildCreate | Event::GuildUpdate | Event::GuildDelete
        ) {
            self.status_emoji = std::sync::Mutex::new(None);
        }
        match event {
            Event::SessionsReplace => self.sessions(data),
            Event::ReadySupplemental => {
                self.voice_unknown = false;
                // The DMs left out of READY to make it smaller.
                for channel in data["lazy_private_channels"]
                    .as_array()
                    .into_iter()
                    .flatten()
                {
                    self.unreads.learn_channel(channel);
                    self.marks_hold_until = 0;
                    self.put_private(channel);
                }
                crate::sightings::forget();
                for presence in data["merged_presences"]["friends"]
                    .as_array()
                    .into_iter()
                    .flatten()
                {
                    crate::sightings::saw(presence["user_id"].as_str(), presence);
                    self.presence(presence["user_id"].as_str(), presence);
                }
                // Servers' presences, for the people of DMs who aren't
                // friends but share a server, as Discord's DM list shows them.
                for presence in data["merged_presences"]["guilds"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_array)
                    .flatten()
                {
                    let user = presence["user_id"].as_str();
                    crate::sightings::saw(user, presence);
                    if user.is_some_and(|user| self.in_private(user)) {
                        self.presence(user, presence);
                    } else if let Some(user) = user {
                        // Platform Indicators show them wherever they're drawn.
                        crate::platforms::learn(user, presence);
                    }
                }
                for guild in data["guilds"].as_array().into_iter().flatten() {
                    let Some(id) = guild["id"].as_str() else {
                        continue;
                    };
                    for state in guild["voice_states"].as_array().into_iter().flatten() {
                        self.voice_state(id, state);
                    }
                    for instance in guild["activity_instances"].as_array().into_iter().flatten() {
                        self.activity_instance(instance);
                    }
                }
                self.learn_members(&data["guilds"], &data["merged_members"]);
                true
            }
            Event::StageInstanceCreate
            | Event::StageInstanceUpdate
            | Event::StageInstanceDelete => {
                let (Some(server), Some(stage)) = (
                    data["guild_id"]
                        .as_str()
                        .and_then(|guild| self.server_mut(guild)),
                    ready::StageInstance::parse(data),
                ) else {
                    return false;
                };
                server.put_stage(stage, *event == Event::StageInstanceDelete)
            }
            Event::VoiceStateUpdate => {
                match data["guild_id"].as_str() {
                    Some(guild) => self.voice_state(guild, data),
                    // In a DM or group DM call.
                    None => self.voice_state(PRIVATE, data),
                }
                true
            }
            // Calls in DMs and group DMs. Discord sends one for each call
            // going on when BACKCORD connects, as its capabilities ask.
            Event::CallCreate | Event::CallUpdate => {
                let Some(channel) = data["channel_id"].as_str() else {
                    return false;
                };
                let ringing = data["ringing"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|user| user.as_str().map(str::to_owned))
                    .collect();
                self.calls.insert(channel.to_owned(), ringing);
                for state in data["voice_states"].as_array().into_iter().flatten() {
                    self.voice_state(PRIVATE, state);
                }
                true
            }
            Event::CallDelete => {
                let Some(channel) = data["channel_id"].as_str() else {
                    return false;
                };
                self.calls.remove(channel);
                self.voice_mut()
                    .retain(|(guild, _), entry| guild != PRIVATE || entry.channel != channel);
                true
            }
            // What a partial READY couldn't say was deleted, as the answer
            // to op 30 lists what's left.
            Event::DeletedEntityIds => data["guild_id"]
                .as_str()
                .and_then(|guild| self.server_mut(guild))
                .is_some_and(|server| server.keep_entities(data)),
            Event::GuildCreate => {
                let known = data["id"]
                    .as_str()
                    .and_then(|id| self.servers.iter().find(|known| known.id == id));
                let server = match known {
                    // Only what changed since the version BACKCORD has.
                    Some(known) if ready::is_partial(data) => Some(known.merge_partial(data)),
                    _ => ready::server(data),
                };
                let Some(server) = server else {
                    return false;
                };
                // Still out: what was known of it stays.
                if server.unavailable
                    && let Some(known) = self.server_mut(&server.id)
                {
                    known.unavailable = true;
                    return true;
                }
                // Its calls as they are now: those it had before it went
                // out may have left meanwhile.
                self.voice_mut().retain(|(guild, _), _| *guild != server.id);
                for state in data["voice_states"].as_array().into_iter().flatten() {
                    self.voice_state(&server.id, state);
                }
                for instance in data["activity_instances"].as_array().into_iter().flatten() {
                    self.activity_instance(instance);
                }
                for member in data["members"].as_array().into_iter().flatten() {
                    self.learn_member(&server.id, member);
                }
                // The presences it comes with, for whoever hears them all.
                for presence in data["presences"].as_array().into_iter().flatten() {
                    crate::sightings::saw(presence["user"]["id"].as_str(), presence);
                }
                let mut server = server;
                if let Some(known) = self.servers.iter().find(|known| known.id == server.id) {
                    server.keep_names(known);
                }
                self.servers.retain(|known| known.id != server.id);
                self.servers.push(Arc::new(server));
                self.sort_servers();
                true
            }
            Event::RelationshipAdd | Event::RelationshipUpdate => {
                self.relationship(data);
                true
            }
            Event::RelationshipRemove => {
                let id = data["id"].as_str().or_else(|| data["user_id"].as_str());
                let known = self.friends.len();
                self.friends.retain(|friend| Some(friend.as_str()) != id);
                let unfriended = self.friends.len() != known;
                self.people_sets = std::sync::OnceLock::new();
                self.people_generation += 1;
                self.blocked.retain(|blocked| Some(blocked.as_str()) != id);
                self.ignored.retain(|ignored| Some(ignored.as_str()) != id);
                if let Some(id) = id {
                    self.requests.remove(id);
                    self.nicknames.remove(id);
                    self.friends_since.remove(id);
                    if unfriended {
                        self.forget_unheard_presence(id);
                    }
                }
                true
            }
            Event::GuildMemberUpdate => {
                let Some(guild) = data["guild_id"].as_str() else {
                    return false;
                };
                self.learn_member(guild, data);
                true
            }
            // Someone joined: known by name at once, and counted, as
            // Discord's client counts the server's members. This account's
            // own joining comes counted with its GUILD_CREATE.
            Event::GuildMemberAdd => {
                let Some(guild) = data["guild_id"].as_str() else {
                    return false;
                };
                self.learn_member(guild, data);
                if data["user"]["id"].as_str() != Some(self.me.as_str()) {
                    self.recount(guild, 1);
                }
                true
            }
            // Someone left, was kicked or was banned: forgotten as a member,
            // out of the server's count and out of its voice channels at
            // once. A server this account left goes with its GUILD_DELETE.
            Event::GuildMemberRemove => {
                let (Some(guild), Some(user)) =
                    (data["guild_id"].as_str(), data["user"]["id"].as_str())
                else {
                    return false;
                };
                self.write_names().forget_member(guild, user);
                crate::chat_marks::saw_leave(guild, user);
                if user == self.me {
                    return false;
                }
                self.voice_mut()
                    .remove(&(guild.to_owned(), user.to_owned()));
                self.recount(guild, -1);
                true
            }
            Event::GuildRoleCreate | Event::GuildRoleUpdate | Event::GuildRoleDelete => {
                let Some(server) = data["guild_id"]
                    .as_str()
                    .and_then(|guild| self.server_mut(guild))
                else {
                    return false;
                };
                if *event == Event::GuildRoleDelete {
                    if let Some(role) = data["role_id"].as_str() {
                        server.remove_role(role);
                    }
                } else {
                    server.put_role(&data["role"]);
                }
                true
            }
            // The settings of type 1 hold the status.
            Event::UserSettingsProtoUpdate if data["settings"]["type"] == 1 => {
                let Some(encoded) = data["settings"]["proto"].as_str() else {
                    return false;
                };
                self.settings(encoded);
                true
            }
            Event::GuildScheduledEventCreate
            | Event::GuildScheduledEventUpdate
            | Event::GuildScheduledEventDelete => {
                let (Some(server), Some(mut scheduled)) = (
                    data["guild_id"]
                        .as_str()
                        .and_then(|guild| self.server_mut(guild)),
                    ready::ScheduledEvent::parse(data),
                ) else {
                    return false;
                };
                // A dispatch without the exceptions keeps those known.
                if data.get("guild_scheduled_event_exceptions").is_none()
                    && let Some(known) = server.events.iter().find(|known| known.id == scheduled.id)
                {
                    scheduled.exceptions.clone_from(&known.exceptions);
                }
                let counted = data.get("user_count").is_some();
                server.put_event(
                    scheduled,
                    *event == Event::GuildScheduledEventDelete,
                    counted,
                );
                true
            }
            Event::GuildScheduledEventExceptionCreate
            | Event::GuildScheduledEventExceptionUpdate
            | Event::GuildScheduledEventExceptionDelete => {
                let (Some(guild), Some((id, exception))) = (
                    data["guild_id"].as_str(),
                    crate::scheduled_event::Exception::parse(data),
                ) else {
                    return false;
                };
                let deleted = *event == Event::GuildScheduledEventExceptionDelete;
                self.server_mut(guild)
                    .is_some_and(|server| server.put_exception(&id, exception, deleted))
            }
            // Interest in a whole event; one occurrence's of a recurring
            // event, with its exception id, isn't counted, but this
            // account's own answer for it is kept.
            Event::GuildScheduledEventUserAdd | Event::GuildScheduledEventUserRemove => {
                let me = data["user_id"].as_str() == Some(self.me.as_str());
                let (Some(guild), Some(id)) = (
                    data["guild_id"].as_str(),
                    data["guild_scheduled_event_id"].as_str(),
                ) else {
                    return false;
                };
                let added = *event == Event::GuildScheduledEventUserAdd;
                if let Some(exception) = data["guild_scheduled_event_exception_id"].as_str() {
                    let answer = added.then(|| {
                        data["response"].as_u64() != Some(crate::scheduled_event::UNINTERESTED)
                    });
                    return me
                        && self
                            .server_mut(guild)
                            .is_some_and(|server| server.event_occurrence(id, exception, answer));
                }
                self.server_mut(guild)
                    .is_some_and(|server| server.event_user(id, added, me))
            }
            Event::GuildEmojisUpdate => {
                let Some(server) = data["guild_id"]
                    .as_str()
                    .and_then(|guild| self.server_mut(guild))
                else {
                    return false;
                };
                server.emojis = std::sync::Arc::new(ready::emojis(&data["emojis"]));
                true
            }
            // The sticker picker lists the server's own stickers from here.
            Event::GuildStickersUpdate => {
                let Some(server) = data["guild_id"]
                    .as_str()
                    .and_then(|guild| self.server_mut(guild))
                else {
                    return false;
                };
                server.stickers =
                    std::sync::Arc::new(crate::stickers::parse_all(&data["stickers"]));
                true
            }
            // Carries the server's own fields, without its channels or members.
            Event::GuildUpdate => {
                let (Some(update), Some(known)) = (
                    ready::server(data),
                    data["id"].as_str().and_then(|id| self.server_mut(id)),
                ) else {
                    return false;
                };
                known.take_properties(update, data);
                self.sort_servers();
                true
            }
            // This account's Nitro, name and avatar can change while
            // connected, the last two from its profile editor.
            Event::UserUpdate if data["id"].as_str() == Some(self.me.as_str()) => {
                let premium = premium_type(data);
                let shown = |tracker: &Self| {
                    let names = tracker.read_names();
                    (
                        names.user_name(&tracker.me).map(str::to_owned),
                        names.avatar(None, &tracker.me),
                        names.decoration(None, &tracker.me),
                        names.nameplate(None, &tracker.me),
                        names.style(None, &tracker.me),
                        names.server_tag(&tracker.me).cloned(),
                    )
                };
                let before = shown(self);
                self.learn_user(data);
                let mfa = data["mfa_enabled"].as_bool().unwrap_or(self.mfa);
                // Only this account's own USER_UPDATE has `email`, null
                // for none.
                let email = data.get("email").map_or(self.email, Value::is_string);
                let verified = data["verified"].as_bool().unwrap_or(self.email_verified);
                let nsfw = data["nsfw_allowed"].as_bool().unwrap_or(self.nsfw_allowed);
                // The custom typing indicator, when the update carries it.
                let typing_style = match data.get("typing_indicator_style") {
                    Some(style) => crate::typing_style::TypingStyle::parse(style),
                    None => self.typing_style.clone(),
                };
                let changed = typing_style != self.typing_style
                    || premium != self.premium
                    || mfa != self.mfa
                    || email != self.email
                    || verified != self.email_verified
                    || nsfw != self.nsfw_allowed
                    || shown(self) != before;
                self.premium = premium;
                self.mfa = mfa;
                self.email = email;
                self.email_verified = verified;
                self.nsfw_allowed = nsfw;
                self.typing_style = typing_style;
                changed
            }
            // What Discord asks of the account before it may go on, or
            // null once done.
            Event::UserRequiredActionUpdate => {
                let action = required_action(&data["required_action"]);
                let changed = action != self.required_action;
                self.required_action = action;
                changed
            }
            // An outage, with `unavailable`, keeps the server as last known
            // until its GUILD_CREATE; without, this account left it.
            Event::GuildDelete => {
                let Some(id) = data["id"].as_str() else {
                    return false;
                };
                // Its calls' start times go with its voice states, whether
                // it left or is out: back, it's asked again.
                if let Some(server) = self.servers.iter().find(|server| server.id == id)
                    && server
                        .voice_channels
                        .iter()
                        .any(|channel| self.voice_started.contains_key(&channel.id))
                {
                    let started = Arc::make_mut(&mut self.voice_started);
                    for channel in &server.voice_channels {
                        started.remove(&channel.id);
                    }
                }
                if let Some(server) = self.servers.iter().find(|server| server.id == id)
                    && server
                        .voice_channels
                        .iter()
                        .any(|channel| self.voice_status.contains_key(&channel.id))
                {
                    let statuses = Arc::make_mut(&mut self.voice_status);
                    for channel in &server.voice_channels {
                        statuses.remove(&channel.id);
                    }
                }
                // Its Activities too: GUILD_CREATE only adds those going on.
                if let Some(server) = self.servers.iter().find(|server| server.id == id)
                    && server
                        .voice_channels
                        .iter()
                        .any(|channel| self.voice_activities.contains_key(&channel.id))
                {
                    let activities = Arc::make_mut(&mut self.voice_activities);
                    for channel in &server.voice_channels {
                        activities.remove(&channel.id);
                    }
                }
                if data["unavailable"].as_bool() == Some(true) {
                    if let Some(server) = self.server_mut(id) {
                        server.unavailable = true;
                    }
                } else {
                    self.servers.retain(|server| server.id != id);
                }
                self.voice_mut().retain(|(guild, _), _| guild != id);
                true
            }
            Event::ChannelCreate | Event::ChannelUpdate | Event::ChannelDelete
                if data["guild_id"].is_null() =>
            {
                let Some(id) = data["id"].as_str() else {
                    return false;
                };
                // An update that doesn't say who's in it leaves them as they
                // were.
                let people = (data["recipients"].is_null() && data["recipient_ids"].is_null())
                    .then(|| self.private.iter().find(|private| private.id == id))
                    .flatten()
                    .map(|private| private.recipients.clone());
                self.private.retain(|private| private.id != id);
                self.people_sets = std::sync::OnceLock::new();
                // A group left during its call hears no more of the call,
                // CALL_DELETE included.
                if *event == Event::ChannelDelete {
                    // A DM closed during this client's call goes on with it:
                    // its voice state is what has leaving tell Discord.
                    let calling = data["type"] != 3
                        && self.in_voice_here(PRIVATE)
                        && self.voice_channel(PRIVATE) == Some(id);
                    if !calling && self.calls.remove(id).is_some() {
                        self.voice_mut()
                            .retain(|(guild, _), entry| guild != PRIVATE || entry.channel != id);
                    }
                    self.previews.remove(id);
                    self.previews_asked.remove(id);
                } else {
                    self.put_private(data);
                    if let Some(people) = people
                        && let Some(private) =
                            self.private.iter_mut().find(|private| private.id == id)
                    {
                        private.recipients = people;
                    }
                }
                true
            }
            Event::ChannelRecipientAdd | Event::ChannelRecipientRemove => {
                let (Some(channel), Some(user)) =
                    (data["channel_id"].as_str(), data["user"]["id"].as_str())
                else {
                    return false;
                };
                self.learn_user(&data["user"]);
                let Some(private) = self
                    .private
                    .iter_mut()
                    .find(|private| private.id == channel)
                else {
                    return false;
                };
                private.recipients.retain(|known| known != user);
                if *event == Event::ChannelRecipientAdd {
                    private.recipients.push(user.to_owned());
                }
                self.people_sets = std::sync::OnceLock::new();
                true
            }
            // A DM moves to the top of the list with each new message.
            Event::MessageCreate if data["guild_id"].is_null() => {
                let channel = data["channel_id"].as_str().unwrap_or_default();
                if self.private.iter().any(|private| private.id == channel) {
                    return true;
                }
                crate::botlogin::lists_dms() && self.list_written_dm(data)
            }
            // Friends' presences, and a server's for the people of DMs; the
            // member list takes servers' presences too.
            Event::PresenceUpdate => {
                let user = data["user"]["id"].as_str();
                crate::sightings::saw(user, data);
                if !data["guild_id"].is_null() && !user.is_some_and(|user| self.in_private(user)) {
                    // Where they're online still shows beside their
                    // messages, profile and voice channel row.
                    if let Some(user) = user {
                        crate::platforms::learn(user, data);
                    }
                    return false;
                }
                self.presence(user, data) && self.shows_presence(user)
            }
            // A member list's rows carry presences, which the DMs of those
            // people show too. The list everyone reads counts every member
            // of the server, as Discord's client takes its count from it.
            Event::GuildMemberListUpdate => {
                let mut changed = false;
                if data["id"] == "everyone"
                    && let (Some(guild), Some(count)) =
                        (data["guild_id"].as_str(), data["member_count"].as_u64())
                    && self
                        .servers
                        .iter()
                        .any(|server| server.id == guild && server.member_count != Some(count))
                    && let Some(server) = self.server_mut(guild)
                {
                    server.member_count = Some(count);
                    changed = true;
                }
                for op in data["ops"].as_array().into_iter().flatten() {
                    let items = op["items"].as_array().map_or(&[][..], Vec::as_slice);
                    for member in items
                        .iter()
                        .chain([&op["item"]])
                        .map(|item| &item["member"])
                    {
                        let user = member["user"]["id"].as_str();
                        if member["presence"].is_object() {
                            crate::sightings::saw(user, &member["presence"]);
                        }
                        if member["presence"].is_object()
                            && user.is_some_and(|user| self.in_private(user))
                        {
                            changed |= self.presence(user, &member["presence"])
                                && self.shows_presence(user);
                        }
                    }
                }
                changed
            }
            Event::ChannelCreate | Event::ChannelUpdate | Event::ChannelDelete => {
                let (Some(guild), Some(id)) = (data["guild_id"].as_str(), data["id"].as_str())
                else {
                    return false;
                };
                let Some(server) = self.server_mut(guild) else {
                    return false;
                };
                if *event == Event::ChannelDelete {
                    server.remove_channel(id);
                    server.stages.retain(|stage| stage.channel != id);
                    self.voice_start(id, None);
                    self.voice_status_set(id, None);
                    // An Activity there gets no last update either.
                    if self.voice_activities.contains_key(id) {
                        Arc::make_mut(&mut self.voice_activities).remove(id);
                    }
                    // Those still in it, whose leaving may come after, go
                    // with it rather than show in voice somewhere unlisted.
                    self.voice_mut().retain(|_, entry| entry.channel != id);
                } else {
                    server.put_channel(data);
                }
                true
            }
            Event::VoiceChannelStartTimeUpdate => {
                let Some(id) = data["id"].as_str() else {
                    return false;
                };
                self.voice_start(id, start_time(&data["voice_start_time"]))
            }
            Event::VoiceChannelStatusUpdate => {
                let Some(id) = data["id"].as_str() else {
                    return false;
                };
                self.voice_status_set(id, data["status"].as_str())
            }
            Event::EmbeddedActivityUpdateV2 => self.activity_instance(data),
            // The answer to op 43, which lists each of the server's voice
            // channels, with a start time only while one is busy.
            // The answer is whole: a voice channel of the server it gives no
            // time has no call going on.
            Event::ChannelInfo => {
                let given: HashMap<&str, u64> = data["channels"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|channel| {
                        Some((
                            channel["id"].as_str()?,
                            start_time(&channel["voice_start_time"])?,
                        ))
                    })
                    .collect();
                let quiet: Vec<String> = data["guild_id"]
                    .as_str()
                    .and_then(|guild| self.servers.iter().find(|server| server.id == guild))
                    .into_iter()
                    .flat_map(|server| &server.voice_channels)
                    .filter(|channel| {
                        !given.contains_key(channel.id.as_str())
                            && self.voice_started.contains_key(&channel.id)
                    })
                    .map(|channel| channel.id.clone())
                    .collect();
                let mut changed = false;
                for channel in quiet {
                    changed |= self.voice_start(&channel, None);
                }
                for (channel, started) in given {
                    changed |= self.voice_start(channel, Some(started));
                }
                // Statuses: the answer is whole, so a voice channel of the
                // server it gives none has none.
                let statuses: HashMap<&str, &str> = data["channels"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|channel| {
                        Some((channel["id"].as_str()?, channel["status"].as_str()?))
                    })
                    .collect();
                let voice_ids: Vec<String> = data["guild_id"]
                    .as_str()
                    .and_then(|guild| self.servers.iter().find(|server| server.id == guild))
                    .into_iter()
                    .flat_map(|server| &server.voice_channels)
                    .map(|channel| channel.id.clone())
                    .collect();
                tracing::info!(
                    guild = data["guild_id"].as_str().unwrap_or_default(),
                    statuses = statuses.len(),
                    "voice channels' statuses came"
                );
                for channel in voice_ids {
                    changed |=
                        self.voice_status_set(&channel, statuses.get(channel.as_str()).copied());
                }
                changed
            }
            Event::ThreadCreate | Event::ThreadUpdate | Event::ThreadDelete => {
                let (Some(guild), Some(id)) = (data["guild_id"].as_str(), data["id"].as_str())
                else {
                    return false;
                };
                let Some(server) = self.server_mut(guild) else {
                    return false;
                };
                if *event == Event::ThreadDelete {
                    server.remove_channel(id);
                } else {
                    server.put_thread(data);
                }
                true
            }
            Event::ThreadListSync => {
                let Some(server) = data["guild_id"]
                    .as_str()
                    .and_then(|guild| self.server_mut(guild))
                else {
                    return false;
                };
                // The active threads of the channels it lists, or of the
                // whole server when it lists none, are all here: another
                // that was active is gone. An archived one, which it never
                // gives, stays.
                let channels = data["channel_ids"].as_array();
                if channels.is_some() || data["threads"].is_array() {
                    let active: HashSet<&str> = data["threads"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|thread| thread["id"].as_str())
                        .collect();
                    server.threads.retain(|known| {
                        active.contains(known.id.as_str())
                            || known.thread.as_ref().is_some_and(|thread| thread.archived)
                            || channels.is_some_and(|channels| {
                                !channels
                                    .iter()
                                    .any(|channel| channel.as_str() == known.parent.as_deref())
                            })
                    });
                }
                for thread in data["threads"].as_array().into_iter().flatten() {
                    server.put_thread(thread);
                }
                for member in data["members"].as_array().into_iter().flatten() {
                    if let Some(thread) = member["id"].as_str().and_then(|id| server.thread_mut(id))
                    {
                        thread.join(member);
                    }
                }
                // Each thread's newest message, which its row in a list of
                // threads shows.
                let recent = data["most_recent_messages"].as_array();
                for message in recent.into_iter().flatten() {
                    if let Some(thread) = message["channel_id"]
                        .as_str()
                        .and_then(|id| server.thread_mut(id))
                    {
                        thread.sent(message);
                    }
                }
                let guild = data["guild_id"].as_str();
                let mut names = self
                    .names
                    .write()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                for message in recent.into_iter().flatten() {
                    names.learn_message(guild, message);
                }
                true
            }
            Event::ThreadMemberUpdate => {
                let (Some(guild), Some(id)) = (data["guild_id"].as_str(), data["id"].as_str())
                else {
                    return false;
                };
                let Some(thread) = self
                    .server_mut(guild)
                    .and_then(|server| server.thread_mut(id))
                else {
                    return false;
                };
                thread.join(data);
                true
            }
            // Whether this account joined or left; others' only change
            // the thread's member count, which BACKCORD doesn't show.
            Event::ThreadMembersUpdate => {
                let (Some(guild), Some(id)) = (data["guild_id"].as_str(), data["id"].as_str())
                else {
                    return false;
                };
                let me = self.me.clone();
                let added = data["added_members"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|member| member["user_id"] == me.as_str());
                let removed = data["removed_member_ids"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|user| *user == me.as_str());
                let count = data["member_count"]
                    .as_u64()
                    .and_then(|count| u32::try_from(count).ok());
                let preview = ready::member_preview(&data["member_ids_preview"]);
                let known = self
                    .servers
                    .iter()
                    .find(|server| server.id == guild)
                    .and_then(|server| server.threads.iter().find(|thread| thread.id == id))
                    .and_then(|thread| thread.thread.as_deref());
                // Someone else coming or going changes only the count a
                // list of threads shows.
                let recounted = known.is_some_and(|known| {
                    count.is_some_and(|count| count != known.members)
                        || preview
                            .as_ref()
                            .is_some_and(|preview| *preview != known.member_preview)
                });
                if added.is_none() && !removed && !recounted {
                    return false;
                }
                if let Some(member) = added {
                    self.unreads.joined_thread(id, member);
                    self.marks_hold_until = 0;
                }
                let Some(thread) = self
                    .server_mut(guild)
                    .and_then(|server| server.thread_mut(id))
                else {
                    return false;
                };
                if let Some(count) = count {
                    thread.members = count;
                }
                if let Some(preview) = preview {
                    thread.member_preview = preview;
                }
                match added {
                    Some(member) => thread.join(member),
                    None if removed => thread.leave(),
                    None => {}
                }
                true
            }
            // Many of a thread's messages deleted at once count down too.
            Event::MessageDeleteBulk => {
                let (Some(guild), Some(channel)) =
                    (data["guild_id"].as_str(), data["channel_id"].as_str())
                else {
                    return false;
                };
                let known = self
                    .servers
                    .iter()
                    .find(|server| server.id == guild)
                    .is_some_and(|server| server.threads.iter().any(|thread| thread.id == channel));
                if !known {
                    return false;
                }
                let gone = data["ids"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|id| id.as_str() != Some(channel))
                    .count() as u64;
                let Some(thread) = self
                    .server_mut(guild)
                    .and_then(|server| server.thread_mut(channel))
                else {
                    return false;
                };
                thread.messages = thread.messages.saturating_sub(gone);
                true
            }
            // A thread counts its messages, which its first message in its
            // channel shows; Discord doesn't send the thread again for it.
            Event::MessageCreate | Event::MessageDelete => {
                let (Some(guild), Some(channel)) =
                    (data["guild_id"].as_str(), data["channel_id"].as_str())
                else {
                    return false;
                };
                let known = self
                    .servers
                    .iter()
                    .find(|server| server.id == guild)
                    .is_some_and(|server| server.threads.iter().any(|thread| thread.id == channel));
                if !known {
                    return false;
                }
                let Some(thread) = self
                    .server_mut(guild)
                    .and_then(|server| server.thread_mut(channel))
                else {
                    return false;
                };
                // Its first message isn't counted: one pointing at the
                // message it was started from, or a forum post's own, which
                // has the post's id.
                let starter = data["type"] == 21;
                let counted = !starter && data["id"].as_str() != Some(channel);
                if *event == Event::MessageCreate {
                    thread.messages += u64::from(counted);
                    if !starter {
                        thread.sent(data);
                    }
                    // A message opens an archived thread again.
                    thread.archived = false;
                } else if counted {
                    thread.messages = thread.messages.saturating_sub(1);
                }
                true
            }
            // Large servers report voice in these until subscribed.
            Event::PassiveUpdateV1 | Event::PassiveUpdateV2 => {
                let Some(guild) = data["guild_id"].as_str() else {
                    return false;
                };
                let members = data["members"]
                    .as_array()
                    .or_else(|| data["updated_members"].as_array());
                for member in members.into_iter().flatten() {
                    self.learn_member(guild, member);
                }
                if *event == Event::PassiveUpdateV1 {
                    self.voice_mut().retain(|(server, _), _| server != guild);
                }
                let states = data["voice_states"]
                    .as_array()
                    .or_else(|| data["updated_voice_states"].as_array());
                for state in states.into_iter().flatten() {
                    self.voice_state(guild, state);
                }
                for user in data["removed_voice_states"]
                    .as_array()
                    .into_iter()
                    .flatten()
                {
                    if let Some(user) = user.as_str() {
                        self.voice_mut()
                            .remove(&(guild.to_owned(), user.to_owned()));
                    }
                }
                true
            }
            Event::GuildMembersChunk => {
                let Some(guild) = data["guild_id"].as_str() else {
                    return false;
                };
                for member in data["members"].as_array().into_iter().flatten() {
                    self.learn_member(guild, member);
                }
                // Dead Members: those asked for who aren't members.
                for user in data["not_found"].as_array().into_iter().flatten() {
                    if let Some(user) = user.as_str() {
                        crate::chat_marks::saw_leave(guild, user);
                    }
                }
                true
            }
            // Discord sends STREAM_CREATE to the streamer and those who
            // watch, naming the stream's server again when it moves.
            Event::StreamCreate | Event::StreamUpdate | Event::StreamDelete => {
                let Some(key) = data["stream_key"].as_str() else {
                    return false;
                };
                let rtc = data["rtc_server_id"].as_str().map(str::to_owned);
                match (event, rtc) {
                    (Event::StreamDelete, _) => {
                        self.streams.remove(key);
                    }
                    (Event::StreamCreate, Some(rtc)) => {
                        self.streams.insert(key.to_owned(), rtc);
                    }
                    (Event::StreamUpdate, Some(rtc)) => {
                        if let Some(known) = self.streams.get_mut(key) {
                            *known = rtc;
                        }
                    }
                    _ => {}
                }
                false
            }
            _ => false,
        }
    }

    /// Where a call or stream this account is in went, from a server update
    /// that no join or stream waited for: Discord moved it to another server.
    pub(super) fn moved(&self, event: &Event, data: &Value) -> Option<Live> {
        // The endpoint is null while Discord is still allocating a server.
        let (token, endpoint) = (data["token"].as_str()?, data["endpoint"].as_str()?);
        match event {
            Event::VoiceServerUpdate => {
                let guild = data["guild_id"].as_str().unwrap_or(PRIVATE);
                let entry = self.voice.get(&(guild.to_owned(), self.me.clone()))?;
                // A DM call's update names its channel instead.
                if (guild == PRIVATE && data["channel_id"] != entry.channel.as_str())
                    || self.elsewhere(entry)
                {
                    return None;
                }
                Some(Live::VoiceMoved {
                    guild: guild.to_owned(),
                    server: VoiceServer {
                        user_id: self.me.clone(),
                        session_id: entry.session.clone()?,
                        token: token.to_owned(),
                        endpoint: endpoint.to_owned(),
                    },
                })
            }
            Event::StreamServerUpdate => {
                let key = data["stream_key"].as_str()?;
                let (guild, _, _) = stream::parse(key)?;
                Some(Live::StreamMoved(StreamServer {
                    stream_key: key.to_owned(),
                    user_id: self.me.clone(),
                    session_id: self.voice_session(guild)?.to_owned(),
                    rtc_server_id: self.streams.get(key)?.clone(),
                    token: token.to_owned(),
                    endpoint: endpoint.to_owned(),
                    dave_key: None,
                }))
            }
            _ => None,
        }
    }

    /// The voice channel this account is in, in `guild`.
    /// The servers that have voice channels.
    /// Whether anyone is in a voice channel of this server.
    pub(super) fn has_voice(&self, guild: &str) -> bool {
        self.voice.keys().any(|(server, _)| server == guild)
    }

    /// The servers with a call going, each once; no DM's.
    pub(super) fn busy_servers(&self) -> Vec<String> {
        let mut busy: Vec<String> = self
            .voice
            .keys()
            .map(|(server, _)| server)
            .filter(|server| *server != crate::ready::PRIVATE)
            .cloned()
            .collect();
        busy.sort();
        busy.dedup();
        busy
    }

    /// This account's roles in `guild`.
    pub(super) fn roles_in(&self, guild: &str) -> &[String] {
        self.my_roles.get(guild).map_or(&[][..], Vec::as_slice)
    }

    /// Whether `user` is this account's friend.
    pub(super) fn is_friend(&self, user: &str) -> bool {
        self.friends.iter().any(|friend| friend == user)
    }

    /// Who owns the group DM `channel`.
    pub(super) fn owner_of_group(&self, channel: &str) -> Option<&str> {
        self.private
            .iter()
            .find(|private| private.id == channel)
            .and_then(|private| private.owner.as_deref())
    }

    /// Whether `user` is one of the others in the group DM `channel`.
    pub(super) fn in_group(&self, channel: &str, user: &str) -> bool {
        self.private.iter().any(|private| {
            private.id == channel && private.recipients.iter().any(|known| known == user)
        })
    }

    /// The voice channel `user` is in, in `guild`.
    pub(super) fn voice_channel_of(&self, guild: &str, user: &str) -> Option<&str> {
        self.voice
            .get(&(guild.to_owned(), user.to_owned()))
            .map(|entry| entry.channel.as_str())
    }

    pub(super) fn voice_channel(&self, guild: &str) -> Option<&str> {
        self.voice
            .get(&(guild.to_owned(), self.me.clone()))
            .map(|entry| entry.channel.as_str())
    }

    pub(super) fn voice_session(&self, guild: &str) -> Option<&str> {
        self.voice
            .get(&(guild.to_owned(), self.me.clone()))
            .and_then(|entry| entry.session.as_deref())
    }

    /// Whether this account's voice state in `guild` belongs to this
    /// session, so that leaving there ends this session's call rather than
    /// another client's.
    pub(super) fn in_voice_here(&self, guild: &str) -> bool {
        self.voice
            .get(&(guild.to_owned(), self.me.clone()))
            .is_some_and(|entry| !self.elsewhere(entry))
    }

    /// Where this session's call in `guild` is, and whether Discord shows
    /// this account muted, deafened and filming there, by itself.
    pub(super) fn own_voice(&self, guild: &str) -> Option<(&str, (bool, bool, bool))> {
        self.voice
            .get(&(guild.to_owned(), self.me.clone()))
            .filter(|entry| !self.elsewhere(entry))
            .map(|entry| {
                let shown = (entry.muted, entry.deafened, entry.video);
                (entry.channel.as_str(), shown)
            })
    }

    /// Whether Discord shows this session's stream of `key` live.
    pub(super) fn shares(&self, key: &str) -> bool {
        let Some((guild, channel, _)) = stream::parse(key).filter(|(.., user)| *user == self.me)
        else {
            return false;
        };
        self.voice
            .get(&(guild.to_owned(), self.me.clone()))
            .is_some_and(|entry| {
                entry.streaming && entry.channel == channel && !self.elsewhere(entry)
            })
    }

    /// Notes when a voice channel's session started, or with none that it
    /// ended; returns whether that changed.
    fn voice_start(&mut self, channel: &str, started: Option<u64>) -> bool {
        if self.voice_started.get(channel).copied() == started {
            return false;
        }
        let map = Arc::make_mut(&mut self.voice_started);
        match started {
            Some(started) => map.insert(channel.to_owned(), started),
            None => map.remove(channel),
        };
        true
    }

    /// Notes a voice channel's status, or with none or a blank one that it
    /// has none; returns whether that changed.
    /// An Activity started, changed who is in it, or ended, as an embedded
    /// activity instance says; one with nobody in it has ended.
    fn activity_instance(&mut self, data: &Value) -> bool {
        activity::note_instance(data);
        let Some((channel, found)) = activity::voice_activity(data) else {
            return false;
        };
        let known = self
            .voice_activities
            .get(&channel)
            .and_then(|list| list.iter().find(|known| known.instance == found.instance));
        if known == Some(&found) || (known.is_none() && found.users.is_empty()) {
            return false;
        }
        let map = Arc::make_mut(&mut self.voice_activities);
        for list in map.values_mut() {
            list.retain(|known| known.instance != found.instance);
        }
        if !found.users.is_empty() {
            map.entry(channel).or_default().push(found);
        }
        map.retain(|_, list| !list.is_empty());
        true
    }

    fn voice_status_set(&mut self, channel: &str, status: Option<&str>) -> bool {
        let status = status.map(str::trim).filter(|status| !status.is_empty());
        if self.voice_status.get(channel).map(|known| &**known) == status {
            return false;
        }
        let map = Arc::make_mut(&mut self.voice_status);
        match status {
            Some(status) => map.insert(channel.to_owned(), Arc::from(status)),
            None => map.remove(channel),
        };
        true
    }

    /// Whether a voice state of this account is another client's.
    fn elsewhere(&self, entry: &VoiceEntry) -> bool {
        self.session.is_some() && entry.session.is_some() && entry.session != self.session
    }

    /// The server of this account's call, on this client, and those in its
    /// channel whose member BACKCORD doesn't know there, which would tell
    /// whether they're bots ([`crate::message::known_bot`]).
    pub(super) fn unknown_in_call(&self) -> Option<(String, Vec<String>)> {
        let (guild, channel) = self.voice.iter().find_map(|((guild, user), entry)| {
            (*user == self.me && guild != PRIVATE && !self.elsewhere(entry))
                .then(|| (guild.clone(), entry.channel.clone()))
        })?;
        let names = self.read_names();
        let unknown: Vec<String> = self
            .voice
            .iter()
            .filter(|((server, user), entry)| {
                *server == guild
                    && entry.channel == channel
                    && *user != self.me
                    && !names.knows_member(server, user)
            })
            .map(|((_, user), _)| user.clone())
            .collect();
        (!unknown.is_empty()).then_some((guild, unknown))
    }

    /// [`Self::voice`] to change, counted so the next snapshot makes its
    /// people in voice again.
    fn voice_mut(&mut self) -> &mut HashMap<(String, String), VoiceEntry> {
        self.voice_generation += 1;
        &mut self.voice
    }

    /// Who is in each voice channel, as [`Snapshot::voice`]: the last
    /// snapshot's map while nothing it was made from changed, which is what
    /// most snapshots find. Each person's name is looked up again either
    /// way, which keeps them remembered (see [`Names`]) and tells a name
    /// learned or given locally since, which changes no counter.
    fn voice_map(&self, names: &Names) -> Option<VoiceKept> {
        let edits = crate::localedit::version();
        // Only the servers someone is in voice in: a nickname changed in
        // another rebuilds nothing.
        let version = names.version_over(self.voice.keys().map(|(guild, _)| guild.as_str()));
        if let Some(kept) = &self.voice_kept
            && kept.generation == self.voice_generation
            && kept.names == version
            && kept.edits == edits
            && kept.of == self.servers.len()
            && still_there(&kept.servers, &self.servers)
            && self.voice_names(names).eq(kept.shown.iter().copied())
        {
            return None;
        }
        let mut voice: HashMap<String, Vec<VoiceMember>> = HashMap::new();
        let busy: HashSet<&str> = self.voice.keys().map(|(guild, _)| guild.as_str()).collect();
        let servers: Vec<Arc<Server>> = self
            .servers
            .iter()
            .filter(|server| busy.contains(server.id.as_str()))
            .cloned()
            .collect();
        // Each server found once, not searched for each member in voice.
        let by_id: HashMap<&str, &Arc<Server>> = servers
            .iter()
            .map(|server| (server.id.as_str(), server))
            .collect();
        let mut usernames = Vec::new();
        for ((guild, user), entry) in &self.voice {
            voice
                .entry(entry.channel.clone())
                .or_default()
                .push(VoiceMember {
                    user_id: user.clone(),
                    name: {
                        if let Some(username) = names.username(user) {
                            usernames.push((user.as_str(), username));
                        }
                        names.name(guild, user).unwrap_or("Discord user").to_owned()
                    },
                    avatar: names.avatar(server(guild), user),
                    decoration: names.decoration(server(guild), user),
                    muted: entry.muted || entry.server_muted,
                    deafened: entry.deafened || entry.server_deafened,
                    server_muted: entry.server_muted,
                    server_deafened: entry.server_deafened,
                    streaming: entry.streaming,
                    video: entry.video,
                    suppressed: entry.suppressed,
                    requested_to_speak: entry.requested,
                    elsewhere: *user == self.me && self.elsewhere(entry),
                    session: entry.session.clone().filter(|_| *user == self.me),
                    tag: names.server_tag(user).cloned(),
                    style: names.style(server(guild), user),
                    color: by_id
                        .get(guild.as_str())
                        .and_then(|server| server.color(names.roles(guild, user))),
                });
        }
        crate::voice_names::remember_all(usernames);
        // Each name lowercased once, not at each comparison.
        for members in voice.values_mut() {
            members
                .sort_by_cached_key(|member| (member.name.to_lowercase(), member.user_id.clone()));
        }
        // Made again the same, as for a voice state sent twice, it stays the
        // last one, which every snapshot after tells by its address.
        let map = match &self.voice_kept {
            Some(kept) if *kept.map == voice => kept.map.clone(),
            _ => voice.into(),
        };
        Some(VoiceKept {
            generation: self.voice_generation,
            names: version,
            edits,
            servers,
            of: self.servers.len(),
            shown: self.voice_names(names).collect(),
            map,
        })
    }

    /// The fingerprints of the name and username of each person in voice, and
    /// the decoration they wear, in the order of [`Self::voice`]; see
    /// [`name_print`]. A new username changes no version, and Voice Narrator
    /// reads it; nor does a decoration learned with someone new, or one worn
    /// only here (Local Decoration).
    fn voice_names<'a>(&'a self, names: &'a Names) -> impl Iterator<Item = usize> + 'a {
        self.voice.keys().flat_map(|(guild, user)| {
            [
                name_print(names.name(guild, user)),
                name_print(names.username(user)),
                names
                    .decoration_sku(server(guild), user)
                    .map_or(0, |sku| sku as usize),
            ]
        })
    }

    fn voice_state(&mut self, guild: &str, state: &Value) {
        let Some(user) = state["user_id"].as_str() else {
            return;
        };
        // Guilds' voice states carry the member, which tells a bot.
        if guild != PRIVATE && state["member"].is_object() {
            self.learn_member(guild, &state["member"]);
        }
        let key = (guild.to_owned(), user.to_owned());
        match state["channel_id"].as_str() {
            Some(channel) => {
                // Someone is in one server's voice at a time: one seen
                // joining here has left wherever else they were, which a
                // server not subscribed to may never have said.
                // A bot, though, is in a call in each server it's asked to.
                let bot = state["member"]["user"]["bot"].as_bool() == Some(true)
                    || user.parse().is_ok_and(crate::message::known_bot);
                if guild != PRIVATE && !bot {
                    self.voice_mut().retain(|(server, who), _| {
                        who != user || server == guild || server == PRIVATE
                    });
                }
                let flag = |name: &str| state[name].as_bool().unwrap_or(false);
                self.voice_mut().insert(
                    key,
                    VoiceEntry {
                        channel: channel.to_owned(),
                        session: state["session_id"].as_str().map(str::to_owned),
                        muted: flag("self_mute"),
                        deafened: flag("self_deaf"),
                        server_muted: flag("mute"),
                        server_deafened: flag("deaf"),
                        streaming: flag("self_stream"),
                        video: flag("self_video"),
                        suppressed: flag("suppress"),
                        requested: state["request_to_speak_timestamp"]
                            .as_str()
                            .and_then(crate::message::iso_ms),
                    },
                );
            }
            None => {
                self.voice_mut().remove(&key);
            }
        }
    }

    fn learn_user(&self, user: &Value) {
        self.write_names().learn_user(user);
    }

    /// Learns the user of a presence, which Discord sends whole when a
    /// friend changed their name, avatar, tag or looks, and else as an id
    /// alone; whether anything shown changed. A username with no display name
    /// beside it doesn't say whether they have one.
    pub(super) fn learn_presence_user(&self, user: &Value) -> bool {
        if user.as_object().is_none_or(|user| user.len() < 2)
            || (user.get("username").is_some() && user.get("global_name").is_none())
        {
            return false;
        }
        let mut names = self.write_names();
        let before = names.version();
        names.learn_user(user);
        names.version() != before
    }

    /// Notes a change of this account's own user or member, whatever of its
    /// profile it was: its kept profiles are out of date.
    pub(super) fn note_own_change(&self, event: &Event, data: &Value) {
        let user = match event {
            Event::UserUpdate => &data["id"],
            Event::GuildMemberUpdate => &data["user"]["id"],
            _ => return,
        };
        if user.as_str() == Some(self.me.as_str()) {
            self.write_names().own_changed();
        }
    }

    /// Adds a DM or group DM from a channel object, learning the users it
    /// carries.
    /// DM by User ID: a bot learns of a DM only as someone writes to it
    /// there, so the DM of `message` lists then, with who wrote it.
    fn list_written_dm(&mut self, message: &Value) -> bool {
        let author = &message["author"];
        let Some(channel) = message["channel_id"].as_str() else {
            return false;
        };
        if author["id"].as_str().is_none_or(|id| id == self.me) {
            return false;
        }
        self.put_private(&serde_json::json!({
            "id": channel, "type": 1, "recipients": [author],
            "last_message_id": message["id"],
        }));
        true
    }

    fn put_private(&mut self, channel: &Value) {
        let Some(private) = ready::private_channel(channel) else {
            return;
        };
        for user in channel["recipients"].as_array().into_iter().flatten() {
            self.learn_user(user);
        }
        self.private.retain(|known| known.id != private.id);
        self.private.push(private);
        self.people_sets = std::sync::OnceLock::new();
    }

    /// Whether the snapshot shows `user`'s presence: the DM list shows the
    /// person of each one-to-one DM, and the friends list each friend.
    fn shows_presence(&self, user: Option<&str>) -> bool {
        user.is_some_and(|user| self.people_sets().shown.contains(user))
    }

    /// Whether `user` is in a DM or group DM with this account.
    fn in_private(&self, user: &str) -> bool {
        self.people_sets().in_private.contains(user)
    }

    fn people_sets(&self) -> &PeopleSets {
        self.people_sets.get_or_init(|| PeopleSets {
            in_private: self
                .private
                .iter()
                .flat_map(|private| private.recipients.iter().cloned())
                .collect(),
            shown: self
                .friends
                .iter()
                .cloned()
                .chain(
                    self.private
                        .iter()
                        .filter(|private| !private.group)
                        .filter_map(|private| private.recipients.first().cloned()),
                )
                .collect(),
        })
    }

    /// Message requests whose latest message is neither known nor asked
    /// for, which count as asked for now. Previews of what's no longer a
    /// request go.
    pub(super) fn previews_wanted(&mut self) -> Vec<String> {
        let requests: HashSet<&str> = self
            .private
            .iter()
            .filter(|private| private.request)
            .map(|private| private.id.as_str())
            .collect();
        // With Message Peek off, a DM's goes, and that it was asked for with
        // it: turned on again, its message is asked for again.
        if !crate::peek::on() {
            self.previews.retain(|id, _| requests.contains(id.as_str()));
            self.previews_asked
                .retain(|id| requests.contains(id.as_str()));
        }
        let wanted: Vec<String> = requests
            .into_iter()
            .filter(|id| !self.previews.contains_key(*id) && !self.previews_asked.contains(*id))
            .map(str::to_owned)
            .collect();
        self.previews_asked.extend(wanted.iter().cloned());
        wanted
    }

    /// With Message Peek on, the latest DMs, of the first
    /// [`crate::peek::ASKED`] the list shows, whose latest message is
    /// neither known nor asked for: they count as asked for now.
    pub(super) fn peeks_wanted(&mut self) -> Vec<String> {
        if !crate::peek::on() {
            return Vec::new();
        }
        let mut latest: Vec<(u64, &str)> = self
            .private
            .iter()
            .filter(|private| !private.request)
            .map(|private| (self.unreads.last_message(&private.id), private.id.as_str()))
            .filter(|(last, _)| *last > 0)
            .collect();
        latest.sort_unstable_by_key(|(last, _)| std::cmp::Reverse(*last));
        let wanted: Vec<String> = latest
            .into_iter()
            .take(crate::peek::ASKED)
            .filter(|(_, id)| {
                !self.previews.contains_key(*id) && !self.previews_asked.contains(*id)
            })
            .map(|(_, id)| id.to_owned())
            .collect();
        self.previews_asked.extend(wanted.iter().cloned());
        wanted
    }

    /// Takes in Discord's supplemental data for message requests,
    /// `[{channel_id, message_preview}]`; returns whether a preview changed.
    pub(super) fn put_previews(&mut self, found: &Value) -> bool {
        let mut changed = false;
        for entry in found.as_array().into_iter().flatten() {
            if let Some(message) = crate::message::parse(&entry["message_preview"]) {
                changed |= self.preview(&message);
            }
        }
        changed
    }

    /// Keeps a message in a message request as its preview, or with
    /// Message Peek on in any DM, unless a newer one is; returns whether
    /// the preview changed.
    pub(super) fn preview(&mut self, message: &Message) -> bool {
        self.keep_preview(message, false)
    }

    /// [`Self::preview`] of a message edited: where none is known, only the
    /// channel's latest is kept, as an older one says nothing of the latest.
    pub(super) fn preview_edited(&mut self, message: &Message) -> bool {
        self.keep_preview(message, true)
    }

    fn keep_preview(&mut self, message: &Message, edited: bool) -> bool {
        let channel = &message.channel_id;
        let peeking = crate::peek::on();
        let Some(private) = self.private.iter().find(|private| private.id == *channel) else {
            return false;
        };
        let request = private.request;
        // Streaks: a day this account or the other person wrote here.
        if !private.group
            && !request
            && let [person] = private.recipients.as_slice()
        {
            crate::people_plus::saw_dm(
                person,
                crate::message::snowflake_ms(&message.id),
                message.author_id == self.me,
            );
        }
        if !request && !peeking {
            return false;
        }
        let id = message.id.parse::<u64>().ok();
        let older = match self.previews.get(channel) {
            Some(known) => known.id.parse::<u64>().ok() > id,
            None => edited && Some(self.unreads.last_message(channel)) > id,
        };
        if older {
            return false;
        }
        let text = self
            .names
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .render(None, &message.content);
        let preview = Preview {
            id: message.id.clone(),
            // A peek shows one line: the rest isn't kept.
            text: if request {
                text
            } else {
                crate::peek::kept(text)
            },
            emoji: crate::message::custom_emoji(&message.content)
                .into_iter()
                .map(|emoji| (emoji.name, emoji.id, emoji.animated))
                .collect(),
            files: message.attachments.len(),
            own: message.author_id == self.me,
        };
        self.previews.insert(channel.clone(), preview.clone()) != Some(preview)
    }

    /// A message request's preview was deleted: it's asked for again.
    pub(super) fn unpreview(&mut self, channel: &str, id: &str) -> bool {
        if !self
            .previews
            .get(channel)
            .is_some_and(|known| known.id == id)
        {
            return false;
        }
        self.previews.remove(channel);
        self.previews_asked.remove(channel);
        true
    }

    /// Someone no longer a friend, in no server this account shares with
    /// them as far as it knows: Discord says nothing more of whether
    /// they're around, and their DM would show them online for good.
    fn forget_unheard_presence(&mut self, user: &str) {
        let heard = {
            let names = self.read_names();
            self.servers
                .iter()
                .any(|server| names.knows_member(&server.id, user))
        };
        if !heard && self.presences.remove(user).is_some() {
            crate::platforms::set(user, crate::platforms::Clients::default());
        }
    }

    /// Learns someone's presence; returns whether it changed.
    fn presence(&mut self, user: Option<&str>, data: &Value) -> bool {
        let Some(user) = user else {
            return false;
        };
        // The activities parsed once: the line under the name is the custom
        // status, else the first of them that has one, which
        // `member_list::activity` would parse them again for.
        let activities = activity::activities(&data["activities"]);
        let custom = data["activities"].as_array().is_some_and(|all| {
            all.iter()
                .any(|activity| activity["type"] == CUSTOM_ACTIVITY)
        });
        let line = if custom {
            member_list::activity(&data["activities"])
        } else {
            activities.iter().find_map(activity::Activity::line)
        };
        let presence = Known {
            presence: Presence::parse(data),
            clients: crate::platforms::learn(user, data),
            activity: line,
            activities,
        };
        // Compared where it's kept, and copied in only when it changed.
        if self.presences.get(user) == Some(&presence) {
            return false;
        }
        self.presences.insert(user.to_owned(), presence);
        self.people_generation += 1;
        true
    }

    /// A group DM's members by name, as Discord lists them.
    pub(super) fn group_members(&self, channel: &str) -> Option<Vec<ListedMember>> {
        let group = self
            .private
            .iter()
            .find(|private| private.id == channel && private.group)?;
        let names = self
            .names
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let people = std::iter::once(&self.me).chain(&group.recipients);
        let heading = format!("Members — {}", group.recipients.len() + 1);
        let mut members: Vec<_> = people
            .map(|user| {
                // MemberLists gives this account its own presence.
                let known = self.presences.get(user).cloned().unwrap_or_default();
                ListedMember {
                    user_id: user.clone(),
                    bot: names.is_bot(user),
                    name: names.user_name(user).unwrap_or("Discord user").to_owned(),
                    username: names.username(user).map(str::to_owned),
                    avatar: names.avatar(None, user),
                    decoration: names.decoration(None, user),
                    nameplate: names.nameplate(None, user),
                    style: names.style(None, user),
                    group: heading.clone(),
                    tag: names.server_tag(user).cloned(),
                    presence: known.presence,
                    color: None,
                    activity: known.activity,
                    activities: known.activities,
                    roles: Arc::default(),
                    timed_out_until: None,
                    group_icon: None,
                    role_icon: None,
                    boosting_since: None,
                }
            })
            .collect();
        // Each name lowercased once, not at each comparison.
        members.sort_by_cached_key(|member| (member.name.to_lowercase(), member.user_id.clone()));
        Some(members)
    }

    /// Whether a new message should notify this account; see [`Self::verdict`].
    #[cfg(test)]
    pub(super) fn notifies(&self, message: &Value) -> bool {
        self.verdict(message).notify
    }

    /// What a new message does: whether it notifies this account, and why.
    /// Message requests, spam, people blocked and people silenced
    /// ([`crate::notify_rules`]) never notify, and while the status is Do
    /// Not Disturb only what Bypass Do Not Disturb lets through does.
    /// Someone watched always notifies; else the account's settings decide,
    /// without the mentions Anti Ping takes away, and One Ping per DM holds
    /// back a DM's messages while it's unread. A keyword of Keyword Notify
    /// notifies as a mention, and is told even when nothing notifies, for
    /// its list. One sent with `@silent` notifies nobody, but still counts
    /// as unread.
    pub(super) fn verdict(&self, message: &Value) -> Verdict {
        let rules = crate::notify_rules::current();
        let channel = message["channel_id"].as_str().unwrap_or_default();
        let guild = message["guild_id"].as_str();
        let author = message["author"]["id"].as_str().unwrap_or_default();
        let unwanted = self
            .blocked
            .iter()
            .chain(&self.ignored)
            .any(|hushed| hushed == author)
            || self
                .private
                .iter()
                .any(|private| private.id == channel && (private.request || private.spam));
        if unwanted
            || rules.silenced(author)
            || !crate::message::written(message["type"].as_u64().unwrap_or_default())
        {
            return Verdict::default();
        }
        let keyword = rules.keyword(message, &self.me);
        let told = Verdict {
            keyword,
            ..Verdict::default()
        };
        if author == self.me {
            return told;
        }
        let flags = message["flags"].as_u64().unwrap_or_default();
        if flags & crate::api::SUPPRESS_NOTIFICATIONS != 0 {
            return told;
        }
        let server = guild.and_then(|guild| self.servers.iter().find(|server| server.id == guild));
        let known = server.and_then(|server| server.channel(channel));
        let thread = known.and_then(|known| known.thread.as_deref());
        // A thread notifies as its channel does, unless it says otherwise.
        let place = match (thread, known) {
            (Some(_), Some(known)) => known.parent.as_deref().unwrap_or(channel),
            _ => channel,
        };
        let bypass = self.status == DO_NOT_DISTURB;
        if bypass && !rules.bypasses(author, channel, Some(place), guild) {
            return told;
        }
        let category = server
            .and_then(|server| server.channel(place))
            .filter(|known| known.thread.is_none())
            .and_then(|known| known.parent.as_deref());
        let ping_quieted = rules.quiets_ping(guild, author);
        let notify = rules.watched(author)
            || keyword
            || self.unreads.notifies(
                message,
                &self.me,
                &self.my_roles,
                (place, category, thread),
                !ping_quieted,
            ) && !self
                .private
                .iter()
                .find(|private| private.id == channel)
                .is_some_and(|private| {
                    let mentioned = message["mentions"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .any(|user| user["id"] == self.me.as_str());
                    let unread = self.unreads.private_marks(channel).1;
                    rules.holds_back(author, private.group, unread, mentioned)
                });
        Verdict {
            notify,
            keyword,
            bypass: bypass && notify,
            ping_quieted,
        }
    }

    /// Whether a MESSAGE_REACTION_ADD notifies this account: someone else's
    /// reaction to its message, in a DM unless its settings let all
    /// reactions notify, from nobody it blocked, outside message requests,
    /// and not in Do Not Disturb.
    pub(super) fn notifies_reaction(&self, reaction: &Value) -> bool {
        let user = reaction["user_id"].as_str().unwrap_or_default();
        let channel = reaction["channel_id"].as_str().unwrap_or_default();
        let in_dm = reaction["guild_id"].as_str().is_none();
        let wanted = match self.reaction_notifications {
            settings::REACTIONS_ALL => true,
            settings::REACTIONS_ONLY_DMS => in_dm,
            _ => false,
        };
        wanted
            && self.status != DO_NOT_DISTURB
            && reaction["message_author_id"].as_str() == Some(self.me.as_str())
            && user != self.me
            && !crate::notify_rules::silenced(user)
            && !self
                .blocked
                .iter()
                .chain(&self.ignored)
                .any(|hushed| hushed == user)
            && !self
                .private
                .iter()
                .any(|private| private.id == channel && (private.request || private.spam))
    }

    /// Learns the status from settings, all or some of them, in base64.
    fn settings(&mut self, encoded: &str) {
        // Each change to the status settings starts from these, whole.
        if let Some(status) = settings::status_field(encoded) {
            self.status_settings = Some(status.into());
        }
        if let Some(until) = settings::status_until(encoded) {
            self.status_until = until;
        }
        if crate::privacy::Privacy::in_settings(encoded) {
            let mut privacy = (*self.privacy).clone();
            privacy.update(encoded);
            self.privacy = Arc::new(privacy);
        }
        let read = settings::read(encoded);
        if let Some(status) = read.status.filter(|status| !status.is_empty()) {
            self.status = status;
        }
        if let Some(custom) = read.custom {
            self.custom_status = custom;
        }
        if let Some(timeout) = read.afk_timeout {
            self.afk_timeout = timeout;
        }
        if let Some(shown) = read.show_game {
            self.show_game = shown;
        }
        if let Some(offered) = read.nsfw_commands_in_dms {
            self.nsfw_commands_in_dms = offered;
        }
        if let Some(kind) = read.reaction_notifications {
            self.reaction_notifications = kind;
        }
        if let Some(converts) = read.convert_emoticons {
            self.convert_emoticons = converts;
        }
        let soundboard = crate::soundboard::read_settings(encoded);
        if let Some(volume) = soundboard.volume {
            self.soundboard_volume = Some(volume);
        }
        if let Some(join_sounds) = soundboard.join_sounds {
            self.join_sounds = join_sounds.into();
        }
        if let Some(allowed) = settings::clips_voice_allowed(encoded) {
            self.clips_voice_allowed = allowed;
        }
        if let Some(hidden) = settings::stream_previews_hidden(encoded) {
            self.stream_previews_hidden = hidden;
        }
        if let Some(list) = settings::server_list(encoded) {
            self.order = list.order;
            if *self.folders != *list.folders {
                self.folders = list.folders.into();
            }
            self.sort_servers();
        }
        if let Some(favorites) = crate::favorites::read(encoded) {
            self.set_favorites(favorites);
        }
        crate::mq10_client_theme::learn(encoded);
    }

    /// The Favorites as the settings hold them, or as this session just
    /// set them, before Discord's settings update says the same; shared
    /// with the snapshots while they stay the same.
    pub(super) fn set_favorites(&mut self, favorites: crate::favorites::Favorites) {
        if *self.favorites != favorites {
            self.favorites = Arc::new(favorites);
        }
    }

    /// The server list as this session just set it, before Discord's
    /// settings update says the same.
    pub(super) fn set_server_list(&mut self, entries: &[settings::Folder]) {
        self.order = entries
            .iter()
            .flat_map(|entry| entry.servers.iter().cloned())
            .collect();
        let folders: Vec<settings::Folder> = entries
            .iter()
            .filter(|entry| !entry.id.is_empty())
            .cloned()
            .collect();
        if *self.folders != *folders {
            self.folders = folders.into();
        }
        self.sort_servers();
    }

    /// A server to change, copied first if a snapshot shares it.
    fn server_mut(&mut self, id: &str) -> Option<&mut Server> {
        self.servers
            .iter_mut()
            .find(|server| server.id == id)
            .map(Arc::make_mut)
    }

    /// Counts someone into a server's members, or out of them, while its
    /// count is known.
    fn recount(&mut self, guild: &str, by: i64) {
        if let Some(count) = self
            .server_mut(guild)
            .and_then(|server| server.member_count.as_mut())
        {
            *count = count.saturating_add_signed(by);
        }
    }

    /// Orders the servers as the account's server list does. Those its
    /// settings don't list yet go first, the latest joined first, as Discord
    /// shows a server just joined.
    fn sort_servers(&mut self) {
        let place: HashMap<&str, usize> = self
            .order
            .iter()
            .enumerate()
            .map(|(index, id)| (id.as_str(), index))
            .collect();
        self.servers.sort_by(|a, b| {
            match (place.get(a.id.as_str()), place.get(b.id.as_str())) {
                (Some(a), Some(b)) => a.cmp(b),
                (Some(_), None) => std::cmp::Ordering::Greater,
                (None, Some(_)) => std::cmp::Ordering::Less,
                (None, None) => b.joined_at.cmp(&a.joined_at),
            }
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.id.cmp(&b.id))
        });
    }

    /// Takes in the channel on screen; returns whether what lists changed,
    /// which it does when a thread comes or goes.
    pub(super) fn view(&mut self, guild: &str, channel: Option<&str>) -> bool {
        let changed = self.is_thread(self.viewing.as_deref()) || self.is_thread(channel);
        self.viewing = channel.filter(|_| guild != PRIVATE).map(str::to_owned);
        changed
    }

    /// Takes in the thread shown beside the channel on screen, or that
    /// none is; returns whether what lists changed.
    pub(super) fn beside(&mut self, thread: Option<&str>) -> bool {
        let changed = self.beside.as_deref() != thread;
        self.beside = thread.map(str::to_owned);
        changed
    }

    fn is_thread(&self, id: Option<&str>) -> bool {
        id.is_some_and(|id| {
            self.servers
                .iter()
                .any(|server| server.threads.iter().any(|thread| thread.id == id))
        })
    }

    /// The channel whose member list shows for a channel: a thread's
    /// channel, as Discord sends no list for a thread.
    pub(super) fn listed_channel(&self, guild: &str, channel: String) -> String {
        let parent = self
            .servers
            .iter()
            .find(|server| server.id == guild)
            .and_then(|server| {
                let known = server.channel(&channel)?;
                known.thread.as_ref()?;
                known.parent.clone()
            });
        parent.unwrap_or(channel)
    }

    /// Who can read a server's channel; see [`ready::Server::readers`].
    pub(super) fn readers(&self, guild: &str, channel: &str) -> String {
        self.servers
            .iter()
            .find(|server| server.id == guild)
            .map_or_else(
                || format!("channel:{channel}"),
                |server| server.readers(channel),
            )
    }

    /// The presence this session shows, as the settings say, and `away`.
    pub(super) fn own_presence(&self, away: settings::Away) -> Value {
        settings::presence(&self.status, self.own_custom().as_ref(), now_ms(), away)
    }

    /// The custom status, with whether its custom emoji moves, which the
    /// settings leave out: without it everyone sees the emoji still.
    fn own_custom(&self) -> Option<CustomStatus> {
        let mut custom = self.custom_status.clone()?;
        if let Some(id) = custom.emoji_id.as_ref().filter(|_| !custom.emoji_animated) {
            // Each snapshot asks, and the servers have thousands of emoji.
            let mut looked = self
                .status_emoji
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let (_, moves) = match looked.take() {
                Some(known) if known.0 == *id => looked.insert(known),
                _ => looked.insert((
                    id.clone(),
                    self.servers
                        .iter()
                        .flat_map(|server| server.emojis.iter())
                        .any(|emoji| emoji.animated && emoji.id == *id),
                )),
            };
            custom.emoji_animated = *moves;
        }
        Some(custom)
    }

    /// Learns a relationship object: a friend, or someone who no longer is one.
    fn relationship(&mut self, relationship: &Value) {
        // Whatever it changes is in the lists of people, and the person it
        // carries may be learned for the first time.
        self.people_generation += 1;
        if relationship["user"].is_object() {
            self.learn_user(&relationship["user"]);
        }
        let Some(id) = relationship["id"]
            .as_str()
            .or_else(|| relationship["user_id"].as_str())
        else {
            return;
        };
        // An update may leave out what hasn't changed.
        if let Some(ignored) = relationship["user_ignored"].as_bool() {
            self.ignored.retain(|user| user != id);
            if ignored {
                self.ignored.push(id.to_owned());
            }
        }
        if relationship.get("nickname").is_some() {
            match relationship["nickname"]
                .as_str()
                .filter(|nickname| !nickname.is_empty())
            {
                Some(nickname) => self.nicknames.insert(id.to_owned(), nickname.to_owned()),
                None => self.nicknames.remove(id),
            };
        }
        // When a friendship began, kept for friends alone: a request keeps
        // its own `since`, and a block needs none.
        let since = relationship["since"]
            .as_str()
            .and_then(crate::message::iso_ms);
        let Some(kind) = relationship["type"].as_u64() else {
            if let Some(since) = since
                && self.friends.iter().any(|friend| friend == id)
            {
                self.friends_since.insert(id.to_owned(), since);
            }
            return;
        };
        self.friends.retain(|friend| friend != id);
        self.people_sets = std::sync::OnceLock::new();
        self.blocked.retain(|blocked| blocked != id);
        self.requests.remove(id);
        if kind != FRIEND {
            self.friends_since.remove(id);
        }
        match kind {
            FRIEND => {
                self.friends.push(id.to_owned());
                self.people_sets = std::sync::OnceLock::new();
                if let Some(since) = since {
                    self.friends_since.insert(id.to_owned(), since);
                }
            }
            BLOCKED => {
                self.blocked.push(id.to_owned());
                self.forget_unheard_presence(id);
            }
            INCOMING_REQUEST | OUTGOING_REQUEST => {
                let spam = relationship["is_spam_request"].as_bool().unwrap_or(false);
                let since = relationship["since"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned();
                self.requests
                    .insert(id.to_owned(), (kind == INCOMING_REQUEST, spam, since));
            }
            _ => {}
        }
    }

    /// The lists of people a snapshot gives: those that stayed the same
    /// since the last are shared with it.
    fn people(&self, names: &Names, kept: &mut Kept) -> People {
        // Nothing they're made from changed: all shared as they were. Each
        // person's name is looked up all the same, as building would, so
        // the names stay remembered and one learned since shows.
        // Users' own names alone: no server's member changes show in them.
        let version = names.version_in("");
        if let Some(made) = &kept.people
            && made.generation == self.people_generation
            && made.names == version
            && self.people_names(names).eq(made.shown.iter().copied())
            && let (
                Some((_, friends)),
                Some((_, friend_list)),
                Some((_, blocked)),
                Some((_, blocked_list)),
                Some((_, ignored)),
                Some((_, friend_requests)),
            ) = (
                &kept.friends,
                &kept.friend_list,
                &kept.blocked,
                &kept.blocked_list,
                &kept.ignored,
                &kept.friend_requests,
            )
        {
            return People {
                friends: friends.clone(),
                friend_list: friend_list.clone(),
                blocked: blocked.clone(),
                blocked_list: blocked_list.clone(),
                ignored: ignored.clone(),
                friend_requests: friend_requests.clone(),
                conversations: self.conversations(names, &mut kept.conversations),
            };
        }
        kept.people = Some(PeopleMade {
            generation: self.people_generation,
            names: version,
            shown: self.people_names(names).collect(),
        });
        let friends = shared(&mut kept.friends, fingerprint(&self.friends), || {
            self.friends.as_slice().into()
        });
        let blocked = shared(&mut kept.blocked, fingerprint(&self.blocked), || {
            self.blocked.as_slice().into()
        });
        let ignored = shared(&mut kept.ignored, fingerprint(&self.ignored), || {
            self.ignored.as_slice().into()
        });
        // What each list shows of a person, found as building it would, so
        // the names it uses stay remembered.
        // The avatar shown may be a local one (User PFP, Edit Users), which
        // changes only these counters.
        let overrides = (crate::people_plus::generation(), crate::larp::generation());
        let shown = |hasher: &mut DefaultHasher, user: &String| {
            (
                user,
                names.user_name(user),
                names.avatar_hash(user),
                overrides,
            )
                .hash(hasher);
        };
        let mut hasher = DefaultHasher::new();
        for user in &self.friends {
            shown(&mut hasher, user);
            (
                self.nicknames.get(user),
                self.friends_since.get(user),
                self.presences.get(user),
                names.decoration_sku(None, user),
            )
                .hash(&mut hasher);
        }
        let friend_list = shared(&mut kept.friend_list, hasher.finish(), || {
            self.friend_list(names).into()
        });
        let mut hasher = DefaultHasher::new();
        for user in &self.blocked {
            shown(&mut hasher, user);
            names.username(user).hash(&mut hasher);
        }
        let blocked_list = shared(&mut kept.blocked_list, hasher.finish(), || {
            self.blocked_list(names).into()
        });
        let mut hasher = DefaultHasher::new();
        for (user, request) in &self.requests {
            shown(&mut hasher, user);
            request.hash(&mut hasher);
        }
        let friend_requests = shared(&mut kept.friend_requests, hasher.finish(), || {
            self.friend_requests(names).into()
        });
        People {
            conversations: self.conversations(names, &mut kept.conversations),
            friends,
            friend_list,
            blocked,
            blocked_list,
            ignored,
            friend_requests,
        }
    }

    /// The fingerprints of the names of the friends, the blocked and those
    /// with requests, in that order; see [`name_print`]. A friend's Local Nickname comes
    /// before their name, as the friends list shows it, and the others'
    /// usernames after theirs, as their lists show them.
    fn people_names<'a>(&'a self, names: &'a Names) -> impl Iterator<Item = usize> + 'a {
        let friends = self.friends.iter().flat_map(|user| {
            [
                name_print(crate::local_names::of(user)),
                name_print(names.user_name(user)),
            ]
        });
        // A new username changes no version either.
        let others = self
            .blocked
            .iter()
            .chain(self.requests.keys())
            .flat_map(|user| {
                [
                    name_print(names.user_name(user)),
                    name_print(names.username(user)),
                ]
            });
        friends.chain(others)
    }

    /// Friend requests waiting for an answer, incoming then outgoing, the
    /// newest first.
    fn friend_requests(&self, names: &Names) -> Vec<FriendRequest> {
        let mut requests: Vec<_> = self.requests.iter().collect();
        requests.sort_by(|(_, a), (_, b)| b.0.cmp(&a.0).then_with(|| b.2.cmp(&a.2)));
        requests
            .into_iter()
            .map(|(user, (incoming, spam, since))| FriendRequest {
                user_id: user.clone(),
                name: names.user_name(user).unwrap_or("Discord user").to_owned(),
                username: names.username(user).map(str::to_owned),
                avatar: names.avatar(None, user),
                incoming: *incoming,
                spam: *spam,
                since: crate::message::iso_ms(since),
            })
            .collect()
    }

    /// The friends by name, with what Discord says of each.
    fn friend_list(&self, names: &Names) -> Vec<Friend> {
        let mut friends: Vec<Friend> = self
            .friends
            .iter()
            .map(|user| {
                let known = self.presences.get(user);
                let nickname = crate::local_names::of(user)
                    .map(str::to_owned)
                    .or_else(|| self.nicknames.get(user).cloned());
                Friend {
                    user_id: user.clone(),
                    name: nickname.clone().unwrap_or_else(|| {
                        names.user_name(user).unwrap_or("Discord user").to_owned()
                    }),
                    nickname,
                    since: self.friends_since.get(user).copied(),
                    avatar: names.avatar(None, user),
                    decoration: names.decoration(None, user),
                    presence: known.map(|known| known.presence),
                    activity: known.and_then(|known| known.activity.clone()),
                    activities: known
                        .map(|known| known.activities.clone())
                        .unwrap_or_default(),
                }
            })
            .collect();
        friends.sort_by_cached_key(|friend| (friend.name.to_lowercase(), friend.user_id.clone()));
        friends
    }

    /// Those this account blocked, by name.
    fn blocked_list(&self, names: &Names) -> Vec<BlockedUser> {
        let mut blocked: Vec<BlockedUser> = self
            .blocked
            .iter()
            .map(|user| {
                let name = names.user_name(user).unwrap_or("Discord user");
                BlockedUser {
                    user_id: user.clone(),
                    name: name.to_owned(),
                    // Under their name only when it's a display name.
                    username: names
                        .username(user)
                        .filter(|username| *username != name)
                        .map(str::to_owned),
                    avatar: names.avatar(None, user),
                }
            })
            .collect();
        blocked.sort_by_cached_key(|user| (user.name.to_lowercase(), user.user_id.clone()));
        blocked
    }

    /// DMs and group DMs, the latest conversation first. Each one the
    /// last snapshot gave the same is shared with it.
    fn conversations(
        &self,
        names: &Names,
        kept: &mut HashMap<String, (u64, Arc<Conversation>)>,
    ) -> Vec<Arc<Conversation>> {
        let mut private: Vec<&Private> = self.private.iter().collect();
        // Discord orders by the newest message, or when the DM opened.
        private.sort_by_cached_key(|private| {
            let opened = private.id.parse().unwrap_or_default();
            std::cmp::Reverse(self.unreads.last_message(&private.id).max(opened))
        });
        let now = now_ms();
        let conversations: Vec<_> = private
            .into_iter()
            .map(|private| {
                let marks = self.unreads.private_marks_at(&private.id, now);
                let inputs = self.conversation_inputs(private, marks, names);
                let made = || Arc::new(self.conversation(private, marks, names));
                match kept.get_mut(private.id.as_str()) {
                    Some((last, conversation)) if *last == inputs => conversation.clone(),
                    Some(slot) => {
                        *slot = (inputs, made());
                        slot.1.clone()
                    }
                    None => {
                        let conversation = made();
                        kept.insert(private.id.clone(), (inputs, conversation.clone()));
                        conversation
                    }
                }
            })
            .collect();
        // Each DM closed leaves one more kept than listed.
        if kept.len() > conversations.len() {
            let open: HashSet<&str> = self.private.iter().map(|private| &*private.id).collect();
            kept.retain(|id, _| open.contains(id.as_str()));
        }
        conversations
    }

    /// A fingerprint of all [`Self::conversation`] reads, found as it
    /// finds them, so the names it uses stay remembered.
    fn conversation_inputs(&self, private: &Private, marks: Marks, names: &Names) -> u64 {
        let mut hasher = DefaultHasher::new();
        (private, marks).hash(&mut hasher);
        // Local avatars (User PFP, Edit Users) change only these counters.
        (crate::people_plus::generation(), crate::larp::generation()).hash(&mut hasher);
        for user in &private.recipients {
            names.user_name(user).hash(&mut hasher);
        }
        if let Some(user) = private.recipients.first() {
            (
                names.avatar_hash(user),
                self.nicknames.get(user),
                self.presences.get(user),
            )
                .hash(&mut hasher);
            (
                names.server_tag(user),
                names.decoration_sku(None, user),
                names.plate(None, user),
                names.style(None, user),
                names.is_official(user),
            )
                .hash(&mut hasher);
        }
        let ringing = self.calls.get(&private.id);
        ringing.is_some().hash(&mut hasher);
        self.unreads.last_message(&private.id).hash(&mut hasher);
        for user in ringing.into_iter().flatten() {
            (
                user,
                names.user_name(user),
                names.avatar_hash(user),
                names.decoration_sku(None, user),
            )
                .hash(&mut hasher);
        }
        if private.request || crate::peek::on() {
            self.previews.get(&private.id).hash(&mut hasher);
        }
        hasher.finish()
    }

    /// A DM or group DM as the DM list shows it.
    fn conversation(&self, private: &Private, marks: Marks, names: &Names) -> Conversation {
        let (muted, unread, mentions, last_read) = marks;
        let name = |user: &String| names.user_name(user).unwrap_or("Discord user");
        // A friend's DM goes by the nickname this account gave them.
        let nickname = |user: &String| {
            crate::local_names::of(user).or_else(|| self.nicknames.get(user).map(String::as_str))
        };
        let title = match (&private.name, private.recipients.as_slice()) {
            (Some(name), _) => name.clone(),
            (None, []) if private.group => "Unnamed group".into(),
            (None, recipients) if private.group => {
                recipients.iter().map(name).collect::<Vec<_>>().join(", ")
            }
            (None, [user, ..]) => nickname(user).unwrap_or_else(|| name(user)).to_owned(),
            (None, []) => "Discord user".into(),
        };
        let avatar = if private.group {
            private.icon.clone()
        } else {
            private
                .recipients
                .first()
                .map(|user| names.avatar(None, user))
        };
        let call = self.calls.contains_key(&private.id);
        let known = (!private.group)
            .then(|| private.recipients.first())
            .flatten()
            .and_then(|user| self.presences.get(user));
        let ringing = self
            .calls
            .get(&private.id)
            .into_iter()
            .flatten()
            .map(|user| VoiceMember {
                user_id: user.clone(),
                name: {
                    if let Some(username) = names.username(user) {
                        crate::voice_names::remember(user, username);
                    }
                    name(user).to_owned()
                },
                avatar: names.avatar(None, user),
                decoration: names.decoration(None, user),
                muted: false,
                deafened: false,
                server_muted: false,
                server_deafened: false,
                streaming: false,
                video: false,
                suppressed: false,
                requested_to_speak: None,
                elsewhere: false,
                session: None,
                tag: names.server_tag(user).cloned(),
                style: names.style(None, user),
                color: None,
            })
            .collect();
        let preview = (private.request || crate::peek::on())
            .then(|| self.previews.get(&private.id).cloned())
            .flatten();
        Conversation {
            id: private.id.clone(),
            name: title,
            avatar,
            decoration: (!private.group)
                .then(|| private.recipients.first())
                .flatten()
                .and_then(|user| names.decoration(None, user)),
            nameplate: (!private.group)
                .then(|| private.recipients.first())
                .flatten()
                .and_then(|user| names.nameplate(None, user)),
            style: (!private.group)
                .then(|| private.recipients.first())
                .flatten()
                .and_then(|user| names.style(None, user)),
            tag: (!private.group)
                .then(|| private.recipients.first())
                .flatten()
                .and_then(|user| names.server_tag(user).cloned()),
            official: !private.group
                && private
                    .recipients
                    .first()
                    .is_some_and(|user| names.is_official(user)),
            empty: !private.group
                && !private.request
                && self.unreads.last_message(&private.id) == 0,
            group: private.group,
            people: private.recipients.len() + 1,
            recipients: if private.group {
                private.recipients.clone()
            } else {
                Vec::new()
            },
            owner: private.owner.clone(),
            request: private.request,
            spam: private.spam,
            person: (!private.group)
                .then(|| private.recipients.first().cloned())
                .flatten(),
            unread: unread && !private.spam,
            mentions: if private.request { 0 } else { mentions },
            last_read,
            last_message: self.unreads.last_message(&private.id),
            muted,
            call,
            ringing,
            presence: known.map(|known| known.presence),
            activity: known.and_then(|known| known.activity.clone()),
            activities: known
                .map(|known| known.activities.clone())
                .unwrap_or_default(),
            preview,
        }
    }

    fn learn_member(&mut self, guild: &str, member: &Value) {
        self.write_names().learn_member(guild, member);
        let user = member["user_id"]
            .as_str()
            .or_else(|| member["user"]["id"].as_str());
        if user == Some(self.me.as_str()) {
            self.unreads.learn_own_member(guild, member);
            self.marks_hold_until = 0;
            match member["pending"].as_bool() {
                Some(true) => {
                    self.my_pending.insert(guild.to_owned());
                }
                Some(false) => {
                    self.my_pending.remove(guild);
                }
                None => {}
            }
            if let Some(roles) = member["roles"].as_array() {
                let roles = roles
                    .iter()
                    .filter_map(|role| role.as_str().map(str::to_owned))
                    .collect();
                self.my_roles.insert(guild.to_owned(), roles);
            }
        }
    }

    /// `merged_members` lists members per guild, in the same order as `guilds`.
    fn learn_members(&mut self, guilds: &Value, merged: &Value) {
        let guilds = guilds.as_array().into_iter().flatten();
        let merged = merged.as_array().into_iter().flatten();
        for (guild, members) in guilds.zip(merged) {
            let Some(guild) = guild["id"].as_str() else {
                continue;
            };
            for member in members.as_array().into_iter().flatten() {
                self.learn_member(guild, member);
            }
        }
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

    /// Something unread changed outside an event (a read here, marking
    /// unread): the next snapshot marks every server again.
    pub(super) fn marks_changed(&mut self) {
        self.marks_hold_until = 0;
    }

    /// When the next thread this account is in goes quiet after `now`, or
    /// its next timeout ends, in Unix milliseconds: a snapshot then stops
    /// listing the thread under its channel, or gives back what the
    /// timeout took.
    pub(super) fn next_quiet(&self, now: u64) -> Option<u64> {
        self.next_quiet_with(&self.read_names(), now)
    }

    /// [`Self::next_quiet`] with the names already read.
    fn next_quiet_with(&self, names: &Names, now: u64) -> Option<u64> {
        let timeouts = self
            .servers
            .iter()
            .filter_map(|server| names.timed_out_until(&server.id, &self.me));
        self.servers
            .iter()
            .flat_map(|server| &server.threads)
            .filter_map(|thread| {
                let details = thread.thread.as_deref()?;
                let at = details.quiet_at(&thread.id);
                (details.joined && !details.archived && at != u64::MAX).then_some(at)
            })
            .chain(timeouts)
            .filter(|at| *at > now)
            .min()
    }

    /// The account as it is now, but for [`Snapshot::listed`], which the
    /// member lists know.
    pub(super) fn snapshot(&mut self) -> Snapshot {
        // Read through a handle of its own, so the tracker can keep what
        // it makes meanwhile.
        let shared = self.names.clone();
        let names = shared
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(made) = self.voice_map(&names) {
            self.voice_kept = Some(made);
        }
        let voice = self
            .voice_kept
            .as_ref()
            .map(|kept| kept.map.clone())
            .unwrap_or_default();
        // Mark what this account may do in each channel, reusing the servers
        // and marks the last snapshot published the same. Each moves from
        // the last snapshot's map to this one's with its id.
        let mut published = std::mem::take(&mut self.emptied);
        published.reserve(self.servers.len());
        let mut servers = Vec::with_capacity(self.servers.len());
        let now = now_ms();
        let edits = crate::localedit::version() * 2 + u64::from(ready::god_mode());
        for server in &self.servers {
            let roles = self.my_roles.get(&server.id).map_or(&[][..], Vec::as_slice);
            let timeout = names
                .timed_out_until(&server.id, &self.me)
                .filter(|until| *until > now);
            let pending = self.my_pending.contains(&server.id);
            let (id, last) = match self.published.remove_entry(&server.id) {
                Some((id, last)) => (id, Some(last)),
                None => (server.id.clone(), None),
            };
            let last = last.filter(|last| {
                Arc::ptr_eq(&last.source, server)
                    && last.listed.marks.roles == roles
                    && last.timeout == timeout
                    && last.pending == pending
                    && last.edits == edits
            });
            // What the account may do stays while the server, its roles
            // and its timeout do.
            let listed = match last {
                // Nothing unread changed, nor went quiet: its marks hold.
                Some(last)
                    if now < self.marks_hold_until && !self.marks_stale.contains(&server.id) =>
                {
                    last.listed
                }
                Some(last) => {
                    let MarkedServer { server, marks } = last.listed;
                    match marks.unread(&server, &self.unreads, now) {
                        Some(marks) => MarkedServer {
                            server,
                            marks: Arc::new(marks),
                        },
                        None => MarkedServer { server, marks },
                    }
                }
                None => {
                    // A timeout in force takes what the account may do
                    // away; a copy of the server carries it while it lasts,
                    // and that the account is pending there.
                    // Local Edits lie over a copy too.
                    let edited = crate::localedit::touches(&server.id);
                    let server = if timeout.is_some() || pending || edited {
                        let mut copy = Server {
                            my_timeout: timeout.map(|until| ready::Timeout {
                                user: self.me.clone(),
                                until,
                            }),
                            my_pending: pending,
                            ..(**server).clone()
                        };
                        if edited {
                            crate::localedit::apply(&mut copy);
                            copy.real = Some(server.clone());
                        }
                        Arc::new(copy)
                    } else {
                        server.clone()
                    };
                    let marks = ServerMarks::new(&server, &self.me, roles, &self.unreads, now);
                    MarkedServer {
                        server,
                        marks: Arc::new(marks),
                    }
                }
            };
            servers.push(listed.clone());
            published.insert(
                id,
                Published {
                    source: server.clone(),
                    timeout,
                    pending,
                    edits,
                    listed,
                },
            );
        }
        // The marks hold until something unread changes, or the next thread
        // goes quiet or mute ends, and a few seconds at most besides.
        // Those that held weren't looked at again, so they hold no longer
        // than before.
        let held = (now < self.marks_hold_until).then_some(self.marks_hold_until);
        self.marks_stale.clear();
        self.marks_hold_until = [
            held,
            Some(now + MARKS_HOLD),
            self.next_quiet_with(&names, now),
            self.unreads.next_mute_end(),
        ]
        .into_iter()
        .flatten()
        .min()
        .unwrap_or(0);
        // What's left is of servers this account left.
        self.published.clear();
        self.emptied = std::mem::replace(&mut self.published, published);
        let mut kept = std::mem::take(&mut self.kept);
        let people = self.people(&names, &mut kept);
        self.kept = kept;
        Snapshot {
            status: Status::Online,
            session: self.session.clone(),
            user_id: Some(self.me.clone()),
            account: names.user_name(&self.me).map(|name| Account {
                name: name.to_owned(),
                username: names.username(&self.me).unwrap_or_default().to_owned(),
                avatar: names.avatar(None, &self.me),
                decoration: names.decoration(None, &self.me),
                nameplate: names.nameplate(None, &self.me),
                premium_type: self.premium,
                premium_group: self.premium_group,
                mfa_enabled: self.mfa,
                has_email: self.email,
                email_verified: self.email_verified,
                required_action: self.required_action.clone(),
                typing_style: self.typing_style.clone(),
                auth_session: self.auth_session.clone(),
                nsfw_allowed: self.nsfw_allowed,
                nsfw_commands_in_dms: self.nsfw_commands_in_dms,
                reaction_notifications: self.reaction_notifications,
                convert_emoticons: self.convert_emoticons,
            }),
            servers,
            folders: self.folders.clone(),
            favorites: self.favorites.clone(),
            conversations: people.conversations,
            friends: people.friends,
            friend_list: people.friend_list,
            blocked: people.blocked,
            blocked_list: people.blocked_list,
            ignored: people.ignored,
            presence: self.status.clone(),
            custom_status: self.own_custom().filter(|custom| !custom.expired(now_ms())),
            show_game: self.show_game,
            status_settings: self.status_settings.clone(),
            status_until: self.status_until,
            privacy: self.privacy.clone(),
            soundboard_volume: self.soundboard_volume,
            join_sounds: self.join_sounds.clone(),
            stream_previews_hidden: self.stream_previews_hidden,
            clips_voice_allowed: self.clips_voice_allowed,
            playing: self.playing.clone(),
            game_running: self.game_running,
            // The service's Spotify follower keeps these; see
            // `Snapshot::keep_spotify`.
            now_playing: None,
            spotify_linked: false,
            own_activities: self.own_activities.clone(),
            friend_requests: people.friend_requests,
            voice,
            voice_unknown: self.voice_unknown,
            voice_started: self.voice_started.clone(),
            voice_status: self.voice_status.clone(),
            voice_activities: self.voice_activities.clone(),
            listed: None,
            viewing: self.viewing.iter().chain(&self.beside).cloned().collect(),
            names: super::SharedNames::new(self.names.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// READY's `premium_state` says the account's place in a Nitro Squad
    /// only when its Nitro comes from one.
    #[test]
    fn a_nitro_squad_is_read_from_the_premium_state() {
        let user = |state| json!({"id": "1", "premium_type": 2, "premium_state": state});
        let owner = user(json!({"premium_source": 4, "premium_subscription_type": 4,
                                "premium_subscription_group_role": 1}));
        assert_eq!(premium_group(&owner), crate::service::SQUAD_OWNER);
        let member = user(json!({"premium_source": 4, "premium_subscription_group_role": 2}));
        assert_eq!(premium_group(&member), crate::service::SQUAD_MEMBER);
        let own = user(json!({"premium_source": 1, "premium_subscription_group_role": 1}));
        assert_eq!(premium_group(&own), 0, "its own subscription");
        assert_eq!(premium_group(&json!({"id": "1"})), 0);
    }

    /// What Discord asks of the account comes in READY's `required_action`
    /// and goes with USER_REQUIRED_ACTION_UPDATE's null, as the snapshot's
    /// account says.
    #[test]
    fn tracks_what_discord_requires_of_the_account() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "required_action": "REQUIRE_VERIFIED_PHONE",
            "guilds": [],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let required = |tracker: &mut Tracker| {
            tracker
                .snapshot()
                .account
                .and_then(|account| account.required_action)
        };
        assert_eq!(
            required(&mut tracker).as_deref(),
            Some("REQUIRE_VERIFIED_PHONE")
        );
        let update = |action| json!({ "required_action": action });
        assert!(tracker.apply(
            &Event::UserRequiredActionUpdate,
            &update(json!("AGREEMENTS"))
        ));
        assert_eq!(required(&mut tracker).as_deref(), Some("AGREEMENTS"));
        assert!(!tracker.apply(
            &Event::UserRequiredActionUpdate,
            &update(json!("AGREEMENTS"))
        ));
        assert!(tracker.apply(&Event::UserRequiredActionUpdate, &update(json!(null))));
        assert_eq!(required(&mut tracker), None);
        let none =
            json!({"user": {"id": "1", "username": "me"}, "required_action": "", "guilds": []});
        let mut tracker = Tracker::from_ready("1".into(), &none, Default::default());
        assert_eq!(required(&mut tracker), None, "empty is none");
    }

    /// A stage's live stage comes and goes with STAGE_INSTANCE_CREATE,
    /// _UPDATE and _DELETE, READY's `stage_instances` first; its voice
    /// states say who is in the audience and who asked to speak.
    #[test]
    fn tracks_stages_and_who_may_speak_on_them() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "guilds": [{"id": "10", "properties": {"name": "Test"}, "channels": [
                {"id": "13", "name": "Town Hall", "type": 13, "position": 0},
            ], "stage_instances": [
                {"id": "90", "guild_id": "10", "channel_id": "13", "topic": "Hello", "privacy_level": 2},
            ]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        assert_eq!(
            tracker.servers[0]
                .stage("13")
                .map(|stage| stage.topic.as_str()),
            Some("Hello")
        );
        let stage = json!({"id": "90", "guild_id": "10", "channel_id": "13", "topic": "Q&A"});
        assert!(tracker.apply(&Event::StageInstanceUpdate, &stage));
        assert!(
            !tracker.apply(&Event::StageInstanceUpdate, &stage),
            "the same"
        );
        assert_eq!(tracker.servers[0].stage("13").unwrap().topic, "Q&A");
        assert!(tracker.apply(&Event::StageInstanceDelete, &stage));
        assert!(tracker.servers[0].stage("13").is_none());
        assert!(tracker.apply(&Event::StageInstanceCreate, &stage));
        assert!(tracker.servers[0].stage("13").is_some());

        tracker.apply(
            &Event::VoiceStateUpdate,
            &json!({"guild_id": "10", "user_id": "2", "channel_id": "13", "suppress": true,
                "request_to_speak_timestamp": "2026-11-20T08:30:00.000000+00:00"}),
        );
        tracker.apply(
            &Event::VoiceStateUpdate,
            &json!({"guild_id": "10", "user_id": "1", "channel_id": "13", "suppress": false,
                "request_to_speak_timestamp": null}),
        );
        let snapshot = tracker.snapshot();
        let hall = &snapshot.voice["13"];
        let two = hall.iter().find(|member| member.user_id == "2").unwrap();
        assert!(two.suppressed);
        assert_eq!(two.requested_to_speak, Some(1_795_163_400_000));
        let me = hall.iter().find(|member| member.user_id == "1").unwrap();
        assert!(!me.suppressed && me.requested_to_speak.is_none());
    }

    #[test]
    fn tracks_voice_channels_and_names() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "users": [{"id": "2", "username": "ann", "global_name": "Ann", "avatar": "abc"}],
            "guilds": [{"id": "10", "properties": {"name": "Test"}, "channels": [
                {"id": "11", "name": "Lounge", "type": 2, "position": 0},
            ]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        tracker.apply(
            &Event::ReadySupplemental,
            &json!({
                "guilds": [{"id": "10", "voice_states": [
                    {"user_id": "2", "channel_id": "11", "self_mute": true},
                ]}],
                "merged_members": [[{"user_id": "2", "nick": "Annie"}]],
            }),
        );
        let snapshot = tracker.snapshot();
        let lounge = &snapshot.voice["11"];
        assert_eq!(lounge.len(), 1);
        assert_eq!(lounge[0].name, "Annie");
        assert!(lounge[0].avatar.ends_with("/avatars/2/abc.webp?size=128"));
        assert!(lounge[0].muted);

        tracker.apply(
            &Event::VoiceStateUpdate,
            &json!({"guild_id": "10", "user_id": "2", "channel_id": null}),
        );
        assert!(tracker.snapshot().voice.is_empty());

        tracker.apply(
            &Event::ChannelCreate,
            &json!({"guild_id": "10", "id": "12", "name": "Games", "type": 2, "position": 1}),
        );
        let names: Vec<_> = tracker.servers[0]
            .voice_channels
            .iter()
            .map(|channel| channel.name.as_str())
            .collect();
        assert_eq!(names, ["Lounge", "Games"]);

        tracker.apply(
            &Event::GuildUpdate,
            &json!({"id": "10", "name": "Renamed", "icon": "ghi"}),
        );
        let server = &tracker.servers[0];
        assert_eq!(server.name, "Renamed");
        assert!(
            server
                .icon
                .as_ref()
                .is_some_and(|icon| icon.contains("/icons/10/ghi.webp"))
        );
        assert_eq!(server.voice_channels.len(), 2, "the channels stay");
    }

    #[test]
    fn follows_who_is_interested_in_a_servers_events() {
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "Test"}, "channels": [],
                "guild_scheduled_events": [{"id": "50", "guild_id": "10", "name": "Quiz",
                    "scheduled_start_time": "2030-01-01T10:00:00+00:00", "status": 1,
                    "entity_type": 3, "entity_metadata": {"location": "Park"}}]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let user = |user: &str| json!({"guild_id": "10", "guild_scheduled_event_id": "50", "user_id": user});
        assert!(tracker.apply(&Event::GuildScheduledEventUserAdd, &user("2")));
        assert!(tracker.apply(&Event::GuildScheduledEventUserAdd, &user("1")));
        let event = &tracker.servers[0].events[0];
        assert_eq!((event.interested, event.mine), (2, true));
        assert!(tracker.apply(&Event::GuildScheduledEventUserRemove, &user("2")));
        // One occurrence's interest isn't the event's.
        let mut occurrence = user("3");
        occurrence["guild_scheduled_event_exception_id"] = json!("51");
        assert!(!tracker.apply(&Event::GuildScheduledEventUserAdd, &occurrence));
        // This account's answer for the occurrence shown is kept apart.
        let shown = crate::scheduled_event::occurrence_id("2030-01-01T10:00:00+00:00").unwrap();
        let mut own = user("1");
        own["guild_scheduled_event_exception_id"] = json!(shown);
        own["response"] = json!(0);
        assert!(tracker.apply(&Event::GuildScheduledEventUserAdd, &own));
        let event = &tracker.servers[0].events[0];
        assert_eq!(
            (event.interested, event.mine, event.occurrence),
            (1, true, Some(false))
        );
        assert!(tracker.apply(&Event::GuildScheduledEventUserRemove, &own));
        assert_eq!(tracker.servers[0].events[0].occurrence, None);
        // The list Discord answers replaces what was known.
        let listed = ready::ScheduledEvent {
            interested: 9,
            ..tracker.servers[0].events[0].clone()
        };
        assert!(tracker.put_events("10", vec![listed]));
        assert_eq!(tracker.servers[0].events[0].interested, 9);
        assert!(!tracker.put_events("11", vec![]));
    }

    #[test]
    fn keeps_the_activities_going_on_in_voice_channels() {
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "Test"}, "channels": [
                {"id": "11", "name": "Lounge", "type": 2, "position": 0},
            ]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let instance = |users: &[&str]| {
            json!({
                "application_id": "880218394199220334",
                "composite_instance_id": "i-1-gc-11",
                "instance_id": "1",
                "launch_id": "2",
                "location": {"id": "gc-10-11", "kind": "gc", "channel_id": "11", "guild_id": "10"},
                "participants": users.iter().map(|user| json!({"user_id": user, "session_id": "s"})).collect::<Vec<_>>(),
            })
        };
        // READY_SUPPLEMENTAL lists those going on.
        assert!(tracker.apply(
            &Event::ReadySupplemental,
            &json!({"guilds": [{"id": "10", "voice_states": [],
                "activity_instances": [instance(&["2"])]}]}),
        ));
        let activities = |tracker: &mut Tracker| {
            tracker.snapshot().voice_activities.get("11").map(|list| {
                list.iter()
                    .map(|found| found.users.len())
                    .collect::<Vec<_>>()
            })
        };
        assert_eq!(activities(&mut tracker), Some(vec![1]));
        assert_eq!(
            &*tracker.snapshot().voice_activities["11"][0].application,
            "880218394199220334"
        );
        // An update changes who is in it; the same again changes nothing.
        assert!(tracker.apply(&Event::EmbeddedActivityUpdateV2, &instance(&["2", "3"])));
        assert!(!tracker.apply(&Event::EmbeddedActivityUpdateV2, &instance(&["2", "3"])));
        assert_eq!(activities(&mut tracker), Some(vec![2]));
        // Nobody left in it, it has ended.
        assert!(tracker.apply(&Event::EmbeddedActivityUpdateV2, &instance(&[])));
        assert_eq!(activities(&mut tracker), None);
        // Its channel deleted, no last update comes: it goes with it.
        assert!(tracker.apply(&Event::EmbeddedActivityUpdateV2, &instance(&["2"])));
        assert_eq!(activities(&mut tracker), Some(vec![1]));
        tracker.apply(
            &Event::ChannelDelete,
            &json!({"id": "11", "guild_id": "10", "type": 2}),
        );
        assert_eq!(activities(&mut tracker), None);
    }

    /// A stage's channel deleted while it's live takes the stage along.
    #[test]
    fn a_stage_goes_with_its_channel() {
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "Test"}, "channels": [
                {"id": "11", "name": "Hall", "type": 13, "position": 0},
            ]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let stage = json!({"id": "90", "guild_id": "10", "channel_id": "11", "topic": "News"});
        assert!(tracker.apply(&Event::StageInstanceCreate, &stage));
        assert_eq!(tracker.servers[0].stages.len(), 1);
        tracker.apply(
            &Event::ChannelDelete,
            &json!({"id": "11", "guild_id": "10", "type": 13}),
        );
        assert!(tracker.servers[0].stages.is_empty());
    }

    /// Leaving a group while its call goes on: no CALL_DELETE comes, and
    /// its people used to stay in voice for good.
    #[test]
    fn a_group_left_takes_its_call_along() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "users": [{"id": "2", "username": "ann"}],
            "private_channels": [{"id": "20", "type": 3, "recipient_ids": ["2"]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        tracker.apply(
            &Event::CallCreate,
            &json!({"channel_id": "20", "ringing": ["1"], "voice_states": [
                {"user_id": "2", "channel_id": "20", "session_id": "s"},
            ]}),
        );
        assert_eq!(tracker.snapshot().voice["20"].len(), 1);
        tracker.apply(&Event::ChannelDelete, &json!({"id": "20", "type": 3}));
        assert!(tracker.snapshot().voice.is_empty());
        assert!(tracker.calls.is_empty());
    }

    /// Closing a DM during its call doesn't end the call: with this
    /// account's voice state forgotten, leaving told Discord nothing, and it
    /// stayed in the call for the others.
    #[test]
    fn a_dm_closed_during_its_call_can_still_be_left() {
        let ready = json!({
            "session_id": "mine",
            "user": {"id": "1", "username": "me"},
            "users": [{"id": "2", "username": "ann"}],
            "private_channels": [{"id": "20", "type": 1, "recipient_ids": ["2"]}],
        });
        let call = |session: &str| {
            json!({"channel_id": "20", "ringing": [], "voice_states": [
                {"user_id": "1", "channel_id": "20", "session_id": session},
                {"user_id": "2", "channel_id": "20", "session_id": "hers"},
            ]})
        };
        let closed = json!({"id": "20", "type": 1});
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        tracker.apply(&Event::CallCreate, &call("mine"));
        tracker.apply(&Event::ChannelDelete, &closed);
        assert!(tracker.private.is_empty());
        assert!(
            tracker.in_voice_here(PRIVATE),
            "leaving still tells Discord"
        );
        tracker.apply(
            &Event::VoiceStateUpdate,
            &json!({"user_id": "1", "channel_id": null, "session_id": "mine"}),
        );
        assert!(!tracker.in_voice_here(PRIVATE));
        // In the call on another client, nothing here is left to end.
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        tracker.apply(&Event::CallCreate, &call("other"));
        tracker.apply(&Event::ChannelDelete, &closed);
        assert!(tracker.voice.is_empty() && tracker.calls.is_empty());
    }

    /// Someone unfriended is told of no more: their DM showed them as they
    /// were then, for good.
    #[test]
    fn a_friend_removed_shows_no_presence_left_behind() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "users": [{"id": "970003", "username": "ann"}],
            "relationships": [{"id": "970003", "type": 1}],
            "private_channels": [{"id": "20", "type": 1, "recipient_ids": ["970003"]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        tracker.apply(
            &Event::PresenceUpdate,
            &json!({"user": {"id": "970003"}, "status": "online",
                    "client_status": {"web": "online"}}),
        );
        assert!(tracker.snapshot().conversations[0].presence.is_some());
        tracker.apply(
            &Event::RelationshipRemove,
            &json!({"id": "970003", "type": 1}),
        );
        assert_eq!(tracker.snapshot().conversations[0].presence, None);
        assert!(crate::platforms::of("970003").is_empty());
    }

    /// Someone who still shares a server is told of there: unfriending them
    /// leaves their presence. Blocked, with no server shared, it goes.
    #[test]
    fn a_friend_removed_keeps_the_presence_a_shared_server_tells_of() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "guilds": [{"id": "10", "properties": {"name": "Test"}, "channels": []}],
            "relationships": [{"id": "970013", "type": 1}, {"id": "970014", "type": 1}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        tracker.apply(
            &Event::GuildMemberUpdate,
            &json!({"guild_id": "10", "roles": [], "user": {"id": "970013", "username": "ann"}}),
        );
        for user in ["970013", "970014"] {
            tracker.apply(
                &Event::PresenceUpdate,
                &json!({"user": {"id": user}, "status": "online", "activities": []}),
            );
        }
        tracker.apply(
            &Event::RelationshipRemove,
            &json!({"id": "970013", "type": 1}),
        );
        tracker.apply(&Event::RelationshipAdd, &json!({"id": "970014", "type": 2}));
        assert!(tracker.presences.contains_key("970013"));
        assert!(!tracker.presences.contains_key("970014"));
    }

    /// What someone ignored or blocked writes is unread but calls on
    /// nobody, and their reactions notify of nothing; whoever writes next
    /// counts again.
    #[test]
    fn someone_ignored_or_blocked_never_notifies_nor_counts_as_a_mention() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "guilds": [],
            "relationships": [{"id": "970021", "type": 2}],
            "private_channels": [
                {"id": "30", "type": 3, "recipient_ids": ["970020", "970021", "970022"],
                 "last_message_id": "100"},
            ],
            "read_state": {"entries": [{"id": "30", "last_message_id": "100"}]},
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        tracker.apply(
            &Event::RelationshipUpdate,
            &json!({"id": "970020", "type": 0, "user_ignored": true}),
        );
        let said = |id: &str, author: &str| {
            json!({"id": id, "channel_id": "30", "type": 0, "author": {"id": author},
                "content": "hi", "mentions": [{"id": "1"}]})
        };
        let reacted = |user: &str| {
            json!({"user_id": user, "channel_id": "30", "message_id": "9",
                "message_author_id": "1", "emoji": {"name": "👍", "id": null}})
        };
        for (id, author) in [("200", "970020"), ("201", "970021")] {
            assert!(!tracker.notifies(&said(id, author)));
            assert!(!tracker.notifies_reaction(&reacted(author)));
            tracker.apply(&Event::MessageCreate, &said(id, author));
            let (_, unread, mentions, _) = tracker.unreads.private_marks("30");
            assert_eq!((unread, mentions), (true, 0), "{author}");
        }
        assert!(tracker.notifies(&said("202", "970022")));
        assert!(tracker.notifies_reaction(&reacted("970022")));
        tracker.apply(&Event::MessageCreate, &said("202", "970022"));
        assert_eq!(tracker.unreads.private_marks("30").2, 1);
    }

    /// Connecting while a server is in an outage gives none of its
    /// channels: what was unread there read as nothing new once it was back.
    #[test]
    fn a_server_in_an_outage_keeps_what_is_unread_there() {
        // Never opened, so it has no read state.
        let read_state = json!({"entries": [], "partial": false, "version": 1});
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "Test"},
                "channels": [{"id": "11", "name": "general", "type": 0, "position": 0,
                    "last_message_id": "700"}],
                "roles": [{"id": "10", "name": "@everyone", "permissions": "1024",
                    "position": 0}]}],
            "read_state": read_state,
        });
        let (mut tracker, _) =
            Tracker::from_ready_kept("1".into(), &ready, Default::default(), &[], None).unwrap();
        let earlier = tracker.snapshot().servers;
        assert!(earlier[0].channel("11").unwrap().marks.unread);
        let kept = tracker.kept_state();
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "unavailable": true}],
            "read_state": read_state,
        });
        let (mut tracker, _) =
            Tracker::from_ready_kept("1".into(), &ready, Default::default(), &earlier, Some(kept))
                .unwrap();
        tracker.keep_unavailable(&earlier);
        let server = &tracker.snapshot().servers[0];
        assert!(server.unavailable);
        assert!(server.channel("11").unwrap().marks.unread);
    }

    #[test]
    fn keeps_voice_channels_statuses() {
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "Test"}, "channels": [
                {"id": "11", "name": "Lounge", "type": 2, "position": 0},
                {"id": "12", "name": "Games", "type": 2, "position": 1},
            ]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        // CHANNEL_INFO gives a status to a busy voice channel, emoji included.
        assert!(tracker.apply(
            &Event::ChannelInfo,
            &json!({"guild_id": "10", "channels": [
                {"id": "11", "status": "Spike84 il 👑 DI DISCORD 🔫"},
                {"id": "12"},
            ]}),
        ));
        let snapshot = tracker.snapshot();
        assert_eq!(
            snapshot.voice_status.get("11").map(|status| &**status),
            Some("Spike84 il 👑 DI DISCORD 🔫")
        );
        assert_eq!(snapshot.voice_status.get("12"), None);
        // An update changes it, and a null or blank one clears it.
        assert!(tracker.apply(
            &Event::VoiceChannelStatusUpdate,
            &json!({"id": "12", "guild_id": "10", "status": " Purple Rain 💜 "}),
        ));
        assert_eq!(
            tracker
                .snapshot()
                .voice_status
                .get("12")
                .map(|status| &**status),
            Some("Purple Rain 💜")
        );
        assert!(tracker.apply(
            &Event::VoiceChannelStatusUpdate,
            &json!({"id": "12", "guild_id": "10", "status": null}),
        ));
        assert_eq!(tracker.snapshot().voice_status.get("12"), None);
        // Nothing changed, nothing to redraw.
        assert!(!tracker.apply(
            &Event::VoiceChannelStatusUpdate,
            &json!({"id": "11", "guild_id": "10", "status": "Spike84 il 👑 DI DISCORD 🔫"}),
        ));
    }

    #[test]
    fn keeps_when_voice_channels_sessions_started() {
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "Test"}, "channels": [
                {"id": "11", "name": "Lounge", "type": 2, "position": 0},
                {"id": "12", "name": "Games", "type": 2, "position": 1},
                {"id": "13", "name": "general", "type": 0, "position": 2},
            ]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        // CHANNEL_INFO lists every channel, with a start time on busy voice
        // channels, written as seconds or as an ISO 8601 time.
        assert!(tracker.apply(
            &Event::ChannelInfo,
            &json!({"guild_id": "10", "channels": [
                {"id": "11", "voice_start_time": 1_767_225_600},
                {"id": "12", "voice_start_time": "2026-01-01T00:10:00+00:00"},
                {"id": "13"},
            ]}),
        ));
        let snapshot = tracker.snapshot();
        assert_eq!(snapshot.voice_started.get("11"), Some(&1_767_225_600));
        assert_eq!(snapshot.voice_started.get("12"), Some(&1_767_226_200));
        assert_eq!(snapshot.voice_started.get("13"), None);

        let shared = tracker.snapshot().voice_started;
        assert!(
            Arc::ptr_eq(&shared, &snapshot.voice_started),
            "unchanged, snapshots share the times"
        );
        assert!(
            !tracker.apply(
                &Event::VoiceChannelStartTimeUpdate,
                &json!({"id": "11", "guild_id": "10", "voice_start_time": 1_767_225_600}),
            ),
            "the same time again changes nothing"
        );

        // The last person leaving ends the session; the first joining
        // starts another.
        assert!(tracker.apply(
            &Event::VoiceChannelStartTimeUpdate,
            &json!({"id": "11", "guild_id": "10", "voice_start_time": null}),
        ));
        assert_eq!(tracker.snapshot().voice_started.get("11"), None);
        tracker.apply(
            &Event::VoiceChannelStartTimeUpdate,
            &json!({"id": "11", "guild_id": "10", "voice_start_time": 1_767_230_000}),
        );
        assert_eq!(
            tracker.snapshot().voice_started.get("11"),
            Some(&1_767_230_000)
        );

        // CHANNEL_INFO is whole: a voice channel it gives no time is quiet.
        assert!(tracker.apply(
            &Event::ChannelInfo,
            &json!({"guild_id": "10", "channels": [
                {"id": "12", "voice_start_time": 1_767_226_200},
            ]}),
        ));
        let started = tracker.snapshot().voice_started;
        assert_eq!(started.get("11"), None);
        assert_eq!(started.get("12"), Some(&1_767_226_200));

        // An outage takes the times along with the voice states; the
        // server is asked again once it's back.
        tracker.apply(
            &Event::GuildDelete,
            &json!({"id": "10", "unavailable": true}),
        );
        assert!(tracker.snapshot().voice_started.is_empty());
        tracker.apply(
            &Event::ChannelInfo,
            &json!({"guild_id": "10", "channels": [
                {"id": "12", "voice_start_time": 1_767_226_200},
            ]}),
        );

        // A deleted channel, or a server left, takes its times along.
        tracker.apply(
            &Event::ChannelDelete,
            &json!({"guild_id": "10", "id": "12", "type": 2}),
        );
        assert_eq!(tracker.snapshot().voice_started.get("12"), None);
        tracker.apply(
            &Event::VoiceChannelStartTimeUpdate,
            &json!({"id": "11", "guild_id": "10", "voice_start_time": 1_767_230_000}),
        );
        tracker.apply(&Event::GuildDelete, &json!({"id": "10"}));
        assert!(tracker.snapshot().voice_started.is_empty());
    }

    #[test]
    fn a_server_that_loses_its_boosts_loses_its_role_icons() {
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "Test", "premium_tier": 2}, "roles": [
                {"id": "20", "name": "Mods", "permissions": "0", "position": 2, "icon": "abc"},
            ]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let mine = ["20".to_owned()];
        assert!(tracker.servers[0].role_icon(&mine).is_some());
        tracker.apply(
            &Event::GuildUpdate,
            &json!({"id": "10", "name": "Test", "premium_tier": 1, "features": []}),
        );
        assert!(tracker.servers[0].role_icon(&mine).is_none());
        assert!(tracker.servers[0].group_role_icon("20").is_none());
        tracker.apply(
            &Event::GuildUpdate,
            &json!({"id": "10", "name": "Test", "premium_tier": 2, "features": ["ROLE_ICONS"]}),
        );
        assert!(tracker.servers[0].role_icon(&mine).is_some());
    }

    #[test]
    fn keeps_the_names_of_channels_discord_obfuscates() {
        let guild = |name: &str, flags: u64| {
            json!({"id": "10", "properties": {"name": "Test"}, "channels": [
                {"id": "100", "name": "staff", "type": 4, "position": 0},
                {"id": "101", "name": name, "type": 2, "position": 0, "parent_id": "100",
                 "flags": flags},
                {"id": "102", "name": "___hidden___", "type": 0, "position": 1, "flags": 131072},
            ]})
        };
        let ready =
            |guild: Value| json!({"user": {"id": "1", "username": "me"}, "guilds": [guild]});
        let names = |tracker: &mut Tracker| {
            let server = &tracker.snapshot().servers[0];
            (
                server.channel_name("101").map(str::to_owned),
                server.channel_name("102").map(str::to_owned),
                server.categories["100"].name.clone(),
            )
        };
        let mut tracker = Tracker::from_ready(
            "1".into(),
            &ready(guild("Staff room", 0)),
            Default::default(),
        );
        let earlier = tracker.snapshot().servers;

        // Now hidden: Discord sends it with its placeholder and flag.
        let mut hidden = guild("___hidden___", 131_072);
        hidden["channels"][0]["name"] = json!("___hidden___");
        let mut tracker =
            Tracker::from_ready("1".into(), &ready(hidden.clone()), Default::default());
        tracker.keep_unavailable(&earlier);
        assert_eq!(
            names(&mut tracker),
            (
                Some("Staff room".into()),
                Some("___hidden___".into()),
                "staff".into()
            ),
            "names seen before stay; one never seen keeps the placeholder"
        );
        assert!(tracker.servers[0].channel("101").unwrap().obfuscated);

        // A GUILD_CREATE and a CHANNEL_UPDATE keep them too.
        tracker.apply(&Event::GuildCreate, &hidden);
        let mut update = hidden["channels"][1].clone();
        update["guild_id"] = json!("10");
        tracker.apply(&Event::ChannelUpdate, &update);
        assert_eq!(names(&mut tracker).0, Some("Staff room".into()));
    }

    #[test]
    fn keeps_servers_through_an_outage() {
        let guild = |id: &str, name: &str| {
            json!({"id": id, "properties": {"name": name}, "channels": [
                {"id": format!("{id}1"), "name": "general", "type": 0, "position": 0},
            ]})
        };
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "guilds": [guild("10", "Test"), guild("20", "Other")],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let listed = |tracker: &mut Tracker| -> Vec<(String, bool, usize)> {
            let mut servers: Vec<_> = tracker
                .snapshot()
                .servers
                .iter()
                .map(|server| {
                    let channels = server.text_channels.len();
                    (server.name.clone(), server.unavailable, channels)
                })
                .collect();
            servers.sort();
            servers
        };

        tracker.apply(
            &Event::GuildDelete,
            &json!({"id": "10", "unavailable": true}),
        );
        assert_eq!(
            listed(&mut tracker),
            [("Other".into(), false, 1), ("Test".into(), true, 1)],
            "an outage keeps the server as last known"
        );
        // READY in the outage gives only its id; what was shown stays.
        let earlier = tracker.snapshot().servers;
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "guilds": [{"id": "10", "unavailable": true}, guild("20", "Other")],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        tracker.keep_unavailable(&earlier);
        assert_eq!(
            listed(&mut tracker),
            [("Other".into(), false, 1), ("Test".into(), true, 1)]
        );

        tracker.apply(&Event::GuildCreate, &guild("10", "Test"));
        assert_eq!(
            listed(&mut tracker),
            [("Other".into(), false, 1), ("Test".into(), false, 1)],
            "it's back with its GUILD_CREATE"
        );

        // Without `unavailable`, this account left the server.
        tracker.apply(&Event::GuildDelete, &json!({"id": "10"}));
        assert_eq!(listed(&mut tracker), [("Other".into(), false, 1)]);
    }

    #[test]
    fn tells_a_server_mute_from_ones_own() {
        let ready = json!({"user": {"id": "1", "username": "me"}});
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let flags = |tracker: &mut Tracker| {
            let member = tracker.snapshot().voice["11"][0].clone();
            (
                member.muted,
                member.server_muted,
                member.deafened,
                member.server_deafened,
            )
        };
        let state = |extra: Value| {
            let mut state = json!({"guild_id": "10", "user_id": "2", "channel_id": "11"});
            state
                .as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            state
        };
        tracker.apply(&Event::VoiceStateUpdate, &state(json!({"self_mute": true})));
        assert_eq!(flags(&mut tracker), (true, false, false, false));
        tracker.apply(
            &Event::VoiceStateUpdate,
            &state(json!({"mute": true, "deaf": true})),
        );
        assert_eq!(
            flags(&mut tracker),
            (true, true, true, true),
            "the server's"
        );
    }

    #[test]
    fn someone_joining_voice_in_one_server_leaves_the_last() {
        let ready = json!({"session_id": "here", "user": {"id": "1", "username": "me"}});
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        tracker.apply(
            &Event::ReadySupplemental,
            &json!({"guilds": [{"id": "10", "voice_states": [
                {"user_id": "2", "channel_id": "11", "session_id": "theirs"},
            ]}]}),
        );
        // Server 20 says they joined; server 10 never said they left.
        tracker.apply(
            &Event::VoiceStateUpdate,
            &json!({"guild_id": "20", "user_id": "2", "channel_id": "21", "session_id": "theirs"}),
        );
        let snapshot = tracker.snapshot();
        assert!(
            !snapshot.voice.contains_key("11"),
            "gone from the last server"
        );
        assert_eq!(snapshot.voice["21"].len(), 1);
    }

    /// DM by User ID: a bot's DM lists once someone writes in it, not for
    /// what the bot itself wrote.
    #[test]
    fn a_dm_written_to_a_bot_lists_with_who_wrote() {
        let ready = json!({"session_id": "here", "user": {"id": "1", "username": "bot"}});
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let said = |author: &str| {
            json!({"id": "900", "channel_id": "50", "content": "hi",
                   "author": {"id": author, "username": "ann", "global_name": "Ann"}})
        };
        assert!(!tracker.list_written_dm(&said("1")), "its own message");
        assert!(tracker.snapshot().conversations.is_empty());
        assert!(tracker.list_written_dm(&said("2")));
        let snapshot = tracker.snapshot();
        let dm = &snapshot.conversations[0];
        assert_eq!((dm.id.as_str(), dm.group), ("50", false));
        assert_eq!(dm.person.as_deref(), Some("2"));
        assert_eq!(dm.name, "Ann");
        // Listed, the next message there only moves it up.
        assert!(tracker.apply(&Event::MessageCreate, &said("2")));
        assert_eq!(tracker.snapshot().conversations.len(), 1);
    }

    #[test]
    fn a_bot_stays_in_voice_in_every_server() {
        let ready = json!({"session_id": "here", "user": {"id": "1", "username": "me"}});
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let bot = |guild: &str, channel: &str| {
            json!({"guild_id": guild, "user_id": "7", "channel_id": channel,
                   "session_id": "bot", "member": {"user": {"id": "7", "username": "dj", "bot": true}}})
        };
        tracker.apply(&Event::VoiceStateUpdate, &bot("10", "11"));
        tracker.apply(&Event::VoiceStateUpdate, &bot("20", "21"));
        let snapshot = tracker.snapshot();
        assert_eq!(snapshot.voice["11"].len(), 1, "still in the first server");
        assert_eq!(snapshot.voice["21"].len(), 1);
    }

    #[test]
    fn a_server_back_shows_its_calls_as_they_are_now() {
        let ready = json!({"session_id": "here", "user": {"id": "1", "username": "me"}});
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        tracker.apply(
            &Event::ReadySupplemental,
            &json!({"guilds": [{"id": "10", "voice_states": [
                {"user_id": "2", "channel_id": "11", "session_id": "theirs"},
            ]}]}),
        );
        // Back from an outage, with someone else in the call now.
        tracker.apply(
            &Event::GuildCreate,
            &json!({"id": "10", "name": "Friends", "properties": {"name": "Friends"},
                    "channels": [], "roles": [], "voice_states": [
                {"user_id": "3", "channel_id": "11", "session_id": "new"},
            ]}),
        );
        let snapshot = tracker.snapshot();
        let ids: Vec<&str> = snapshot.voice["11"]
            .iter()
            .map(|member| member.user_id.as_str())
            .collect();
        assert_eq!(ids, ["3"]);
    }

    /// Each session's snapshots name it, which tells a new one, after which
    /// what READY leaves out is asked for again, from one resumed.
    #[test]
    fn a_snapshot_names_its_session() {
        let ready = json!({"user": {"id": "1", "username": "me"}, "session_id": "one"});
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        assert_eq!(tracker.snapshot().session.as_deref(), Some("one"));
    }

    /// READY has no voice states: until READY_SUPPLEMENTAL brings them, an
    /// empty list doesn't say everyone left.
    #[test]
    fn who_is_in_voice_is_unknown_until_ready_supplemental() {
        let ready = |bot: bool| json!({"user": {"id": "1", "username": "me", "bot": bot}});
        let mut tracker = Tracker::from_ready("1".into(), &ready(false), Default::default());
        assert!(tracker.snapshot().voice_unknown);
        tracker.apply(&Event::ReadySupplemental, &json!({"guilds": []}));
        assert!(!tracker.snapshot().voice_unknown);
        // A bot gets none to wait for.
        let mut tracker = Tracker::from_ready("1".into(), &ready(true), Default::default());
        assert!(!tracker.snapshot().voice_unknown);
    }

    #[test]
    fn marks_this_account_in_voice_on_another_client() {
        let ready = json!({"session_id": "here", "user": {"id": "1", "username": "me"}});
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        tracker.apply(
            &Event::ReadySupplemental,
            &json!({"guilds": [{"id": "10", "voice_states": [
                {"user_id": "1", "channel_id": "11", "session_id": "phone"},
                {"user_id": "2", "channel_id": "11", "session_id": "theirs"},
            ]}]}),
        );
        let elsewhere = |tracker: &mut Tracker| {
            let snapshot = tracker.snapshot();
            let mut members: Vec<_> = snapshot.voice["11"]
                .iter()
                .map(|member| (member.user_id.clone(), member.elsewhere))
                .collect();
            members.sort();
            members
        };
        assert_eq!(
            elsewhere(&mut tracker),
            [("1".into(), true), ("2".into(), false)],
            "only this account's state is another client's"
        );
        assert!(
            !tracker.in_voice_here("10"),
            "leaving would end the phone's call"
        );
        let update = json!({"guild_id": "10", "token": "t", "endpoint": "e"});
        assert!(tracker.moved(&Event::VoiceServerUpdate, &update).is_none());

        tracker.apply(
            &Event::VoiceStateUpdate,
            &json!({"guild_id": "10", "user_id": "1", "channel_id": "11", "session_id": "here"}),
        );
        assert_eq!(elsewhere(&mut tracker)[0], ("1".into(), false));
        assert!(tracker.in_voice_here("10"));
    }

    #[test]
    fn names_those_in_this_accounts_call_not_known_and_learns_bots_from_voice_states() {
        let ready = json!({"user": {"id": "1", "username": "me"}});
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        for (user, channel) in [("2", "11"), ("3", "12")] {
            tracker.apply(
                &Event::VoiceStateUpdate,
                &json!({"guild_id": "10", "user_id": user, "channel_id": channel}),
            );
        }
        assert_eq!(tracker.unknown_in_call(), None, "not in a call");
        tracker.apply(
            &Event::VoiceStateUpdate,
            &json!({"guild_id": "10", "user_id": "1", "channel_id": "11"}),
        );
        assert_eq!(
            tracker.unknown_in_call(),
            Some(("10".into(), vec!["2".into()])),
            "only those in its channel"
        );
        // A bot's voice state carries its member, which says so.
        tracker.apply(
            &Event::VoiceStateUpdate,
            &json!({"guild_id": "10", "user_id": "4040404040", "channel_id": "11",
                "member": {"user": {"id": "4040404040", "username": "radio", "bot": true},
                    "roles": []}}),
        );
        assert!(crate::message::known_bot(4_040_404_040));
        assert!(!crate::message::known_bot(2));
        assert_eq!(
            tracker.unknown_in_call(),
            Some(("10".into(), vec!["2".into()]))
        );
    }

    #[test]
    fn tracks_dm_calls_and_whom_they_ring() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "users": [{"id": "2", "username": "ann", "global_name": "Ann", "avatar": "abc"}],
            "private_channels": [{"id": "20", "type": 1, "recipient_ids": ["2"]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        tracker.apply(
            &Event::CallCreate,
            &json!({"channel_id": "20", "message_id": "30", "region": "rotterdam",
            "ringing": ["1"], "voice_states": [
                {"user_id": "2", "channel_id": "20", "session_id": "s", "self_mute": true},
            ]}),
        );
        let snapshot = tracker.snapshot();
        let call = &snapshot.voice["20"];
        assert_eq!((call[0].name.as_str(), call[0].muted), ("Ann", true));
        assert!(call[0].avatar.ends_with("/avatars/2/abc.webp?size=128"));
        let ringing: Vec<_> = snapshot.conversations[0]
            .ringing
            .iter()
            .map(|person| (person.user_id.as_str(), person.name.as_str()))
            .collect();
        assert_eq!(ringing, [("1", "me")]);

        // Answering: this account joins, without a server, and stops ringing.
        tracker.apply(
            &Event::VoiceStateUpdate,
            &json!({"user_id": "1", "channel_id": "20", "session_id": "mine"}),
        );
        tracker.apply(
            &Event::CallUpdate,
            &json!({"channel_id": "20", "message_id": "30", "ringing": []}),
        );
        assert_eq!(tracker.voice_channel(PRIVATE), Some("20"));
        assert_eq!(tracker.voice_session(PRIVATE), Some("mine"));
        let snapshot = tracker.snapshot();
        assert_eq!(snapshot.voice["20"].len(), 2);
        assert!(snapshot.conversations[0].ringing.is_empty());

        tracker.apply(&Event::CallDelete, &json!({"channel_id": "20"}));
        assert!(tracker.snapshot().voice.is_empty());
    }

    /// A friend's presence brings their new name, avatar and tag; an id
    /// alone, or a username with no display name beside it, changes nothing.
    #[test]
    fn a_presence_teaches_who_changed() {
        let ready = json!({"user": {"id": "1", "username": "me"}, "guilds": []});
        let tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let ann = json!({"id": "2", "username": "ann", "global_name": "Ann", "avatar": "a"});
        tracker.learn_user(&ann);
        assert!(!tracker.learn_presence_user(&json!({"id": "2"})));
        assert!(!tracker.learn_presence_user(&json!({"id": "2", "username": "ann"})));
        assert!(!tracker.learn_presence_user(&ann), "nothing new");
        let tagged = json!({
            "id": "2", "username": "ann", "global_name": "Anna", "avatar": "b",
            "primary_guild": {
                "identity_guild_id": "9", "identity_enabled": true, "tag": "CREW", "badge": "c",
            },
        });
        assert!(tracker.learn_presence_user(&tagged));
        let names = tracker.read_names();
        assert_eq!(names.user_name("2"), Some("Anna"));
        assert!(names.avatar(None, "2").contains("/avatars/2/b"));
        assert_eq!(names.server_tag("2").map(|tag| &*tag.text), Some("CREW"));
    }

    #[test]
    fn dms_show_their_persons_presence() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "users": [
                {"id": "2", "username": "ann", "global_name": "Ann"},
                {"id": "3", "username": "cy"},
            ],
            "private_channels": [
                {"id": "20", "type": 1, "recipient_ids": ["2"]},
                {"id": "30", "type": 3, "recipient_ids": ["2", "3"], "name": "Group"},
            ],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        assert_eq!(
            tracker.snapshot().conversations[0].presence,
            None,
            "unknown until Discord says"
        );
        let away = json!({"user": {"id": "2"}, "status": "idle",
            "activities": [{"type": 4, "name": "Custom Status", "state": "making tea"}]});
        assert!(
            tracker.apply(&Event::PresenceUpdate, &away),
            "Ann's DM shows it"
        );
        assert!(
            !tracker.apply(&Event::PresenceUpdate, &away),
            "the same again changes nothing"
        );
        let snapshot = tracker.snapshot();
        let dm = snapshot
            .conversations
            .iter()
            .find(|dm| dm.id == "20")
            .unwrap();
        assert_eq!(dm.presence, Some(Presence::Idle));
        assert_eq!(dm.activity.as_deref(), Some("making tea"));
        let group = snapshot
            .conversations
            .iter()
            .find(|dm| dm.id == "30")
            .unwrap();
        assert_eq!(group.presence, None, "a group has no one person");
        // Someone with no one-to-one DM doesn't change the list.
        assert!(!tracker.apply(
            &Event::PresenceUpdate,
            &json!({"user": {"id": "3"}, "status": "online"})
        ));
    }

    #[test]
    fn every_presence_says_where_its_person_is_online() {
        let ready =
            json!({"user": {"id": "1", "username": "me"}, "users": [], "private_channels": []});
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        tracker.apply(
            &Event::ReadySupplemental,
            &json!({"merged_presences": {"friends": [], "guilds": [[
                {"user_id": "platforms-guild-a", "status": "online",
                 "client_status": {"desktop": "online", "mobile": "online"}},
            ]]}}),
        );
        let a = crate::platforms::of("platforms-guild-a");
        assert!(a.status(crate::platforms::Platform::Desktop).is_some());
        assert!(a.status(crate::platforms::Platform::Mobile).is_some());
        // A server's presence for someone with no DM nor list on screen.
        tracker.apply(
            &Event::PresenceUpdate,
            &json!({"guild_id": "10", "user": {"id": "platforms-guild-b"}, "status": "idle",
                    "client_status": {"web": "idle"}}),
        );
        assert_eq!(
            crate::platforms::of("platforms-guild-b").status(crate::platforms::Platform::Web),
            Some(crate::platforms::Status::Idle)
        );
    }

    #[test]
    fn a_dm_shows_the_presence_of_a_shared_server() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "users": [{"id": "2", "username": "ann"}, {"id": "3", "username": "cy"}],
            "private_channels": [{"id": "20", "type": 1, "recipient_ids": ["2"]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let presence = |tracker: &mut Tracker| tracker.snapshot().conversations[0].presence;
        tracker.apply(
            &Event::ReadySupplemental,
            &json!({"merged_presences": {"friends": [], "guilds": [[
                {"user_id": "2", "status": "idle"},
                {"user_id": "3", "status": "online"},
            ]]}}),
        );
        assert_eq!(presence(&mut tracker), Some(Presence::Idle));
        assert!(
            !tracker.presences.contains_key("3"),
            "nobody keeps the presence of a member with no DM"
        );
        assert!(tracker.apply(
            &Event::PresenceUpdate,
            &json!({"guild_id": "10", "user": {"id": "2"}, "status": "dnd"})
        ));
        assert_eq!(presence(&mut tracker), Some(Presence::DoNotDisturb));
        assert!(
            !tracker.apply(
                &Event::PresenceUpdate,
                &json!({"guild_id": "11", "user": {"id": "2"}, "status": "dnd"})
            ),
            "another server's copy changes nothing"
        );
        assert!(!tracker.apply(
            &Event::PresenceUpdate,
            &json!({"guild_id": "10", "user": {"id": "3"}, "status": "idle"})
        ));
        assert!(!tracker.presences.contains_key("3"));
        let row = |user: &str, status: &str| json!({"member": {"user": {"id": user}, "presence": {"status": status}}});
        assert!(
            tracker.apply(
                &Event::GuildMemberListUpdate,
                &json!({"guild_id": "10", "id": "everyone", "ops": [
                    {"op": "SYNC", "range": [0, 99], "items": [{"group": {"id": "online"}}, row("3", "online")]},
                    {"op": "UPDATE", "index": 4, "item": row("2", "online")},
                ]}),
            ),
            "a member list's row shows in the DM"
        );
        assert_eq!(presence(&mut tracker), Some(Presence::Online));
        assert!(!tracker.presences.contains_key("3"));
    }

    /// `@silent` keeps a message from notifying, a mention too, while its
    /// conversation still turns unread.
    #[test]
    fn a_silent_message_is_unread_but_does_not_notify() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "guilds": [],
            "private_channels": [
                {"id": "20", "type": 1, "recipient_ids": ["5"], "last_message_id": "100"},
            ],
            "read_state": {"entries": [
                {"id": "20", "last_message_id": "100", "mention_count": 0},
            ], "partial": false},
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let said = |flags: u64| {
            json!({"id": "200", "channel_id": "20", "type": 0, "flags": flags,
                "author": {"id": "5"}, "content": "hi", "mentions": [{"id": "1"}]})
        };
        assert!(tracker.notifies(&said(0)));
        // Another flag, a link's previews hidden, changes nothing.
        assert!(tracker.notifies(&said(1 << 2)));
        let silent = said(1 << 12);
        assert!(!tracker.notifies(&silent));
        tracker.apply(&Event::MessageCreate, &silent);
        assert!(tracker.unreads.private_marks("20").1, "still unread");
    }

    #[test]
    fn people_chosen_notify_always_never_or_once_per_dm() {
        use crate::notify_rules::{NotifyRules, OnePing, set};
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "guilds": [{"id": "10", "properties": {"name": "Test"}, "channels": [
                {"id": "11", "name": "general", "type": 0, "position": 0},
            ]}],
            "private_channels": [
                {"id": "20", "type": 1, "recipient_ids": ["2"], "last_message_id": "100"},
                {"id": "30", "type": 3, "recipient_ids": ["2", "3"], "last_message_id": "100"},
            ],
            "read_state": {"entries": [
                {"id": "20", "last_message_id": "100", "mention_count": 0},
                {"id": "30", "last_message_id": "100", "mention_count": 0},
            ], "partial": false},
            "user_guild_settings": {"entries": [
                {"guild_id": "10", "muted": true, "message_notifications": 2, "channel_overrides": []},
            ]},
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let said = |id: u64, channel: &str, author: &str, mention: bool| {
            let mut message = json!({"id": id.to_string(), "channel_id": channel, "type": 0,
                "author": {"id": author}, "content": "hi", "mentions": []});
            if channel == "11" {
                message["guild_id"] = json!("10");
            }
            if mention {
                message["mentions"] = json!([{"id": "1"}]);
            }
            message
        };
        // The server is muted and set to nothing, but someone watched notifies.
        assert!(!tracker.notifies(&said(200, "11", "2", true)));
        set(NotifyRules {
            watched: vec!["2".into()],
            silenced: vec!["3".into()],
            ..NotifyRules::default()
        });
        assert!(tracker.notifies(&said(200, "11", "2", false)));
        // Someone silenced doesn't, even mentioning this account, nor makes
        // the group unread or counts as a mention there.
        assert!(!tracker.notifies(&said(201, "30", "3", true)));
        tracker.apply(&Event::MessageCreate, &said(201, "30", "3", true));
        let (_, unread, mentions, _) = tracker.unreads.private_marks("30");
        assert!(!unread && mentions == 0);
        tracker.apply(&Event::MessageCreate, &said(202, "30", "2", false));
        assert!(tracker.unreads.private_marks("30").1, "others' do");

        // One Ping per DM: the first message after reading notifies, the
        // next waits for the DM to be read, but for a mention.
        set(NotifyRules {
            one_ping: Some(OnePing {
                dms: true,
                groups: true,
                mentions: true,
                excluded: vec![],
            }),
            ..NotifyRules::default()
        });
        assert!(tracker.notifies(&said(300, "20", "2", false)));
        tracker.apply(&Event::MessageCreate, &said(300, "20", "2", false));
        assert!(!tracker.notifies(&said(301, "20", "2", false)));
        assert!(tracker.notifies(&said(301, "20", "2", true)));
        tracker.apply(
            &Event::MessageAck,
            &json!({"channel_id": "20", "message_id": "300", "mention_count": 0}),
        );
        assert!(tracker.notifies(&said(302, "20", "2", false)));
        // Someone excluded always notifies.
        assert!(!tracker.notifies(&said(303, "30", "2", false)));
        set(NotifyRules {
            one_ping: Some(OnePing {
                dms: true,
                groups: true,
                mentions: false,
                excluded: vec!["2".into()],
            }),
            ..NotifyRules::default()
        });
        assert!(tracker.notifies(&said(303, "30", "2", false)));
        set(NotifyRules::default());
    }

    #[test]
    fn bypass_anti_ping_and_keywords_decide_as_chosen() {
        use crate::notify_rules::{AntiPing, Bypass, Keywords, NotifyRules, set};
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "guilds": [
                {"id": "10", "properties": {"name": "Test"}, "channels": [
                    {"id": "11", "name": "general", "type": 0, "position": 0},
                ]},
                {"id": "40", "properties": {"name": "Friends"}, "channels": [
                    {"id": "41", "name": "chat", "type": 0, "position": 0},
                ]},
            ],
            "private_channels": [
                {"id": "20", "type": 1, "recipient_ids": ["2"], "last_message_id": "100"},
            ],
            "read_state": {"entries": [
                {"id": "11", "last_message_id": "100", "mention_count": 0},
                {"id": "20", "last_message_id": "100", "mention_count": 0},
            ], "partial": false},
            "user_guild_settings": {"entries": [
                {"guild_id": "10", "muted": false, "message_notifications": 1, "channel_overrides": []},
                {"guild_id": "40", "muted": false, "message_notifications": 1, "channel_overrides": []},
            ]},
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let said = |id: u64, channel: &str, author: &str, mention: bool, content: &str| {
            let mut message = json!({"id": id.to_string(), "channel_id": channel, "type": 0,
                "author": {"id": author}, "content": content, "mentions": []});
            match channel {
                "11" => message["guild_id"] = json!("10"),
                "41" => message["guild_id"] = json!("40"),
                _ => {}
            }
            if mention {
                message["mentions"] = json!([{"id": "1"}]);
            }
            message
        };
        // Anti Ping: a server's mentions are quiet, but in a server or from
        // someone let through, and in DMs.
        set(NotifyRules {
            anti_ping: Some(AntiPing {
                servers: vec!["40".into()],
                users: vec!["7".into()],
            }),
            ..NotifyRules::default()
        });
        let pinged = tracker.verdict(&said(200, "11", "2", true, "hi"));
        assert!(!pinged.notify && pinged.ping_quieted);
        assert!(tracker.notifies(&said(201, "11", "7", true, "hi")));
        assert!(tracker.notifies(&said(202, "41", "2", true, "hi")));
        assert!(tracker.notifies(&said(203, "20", "2", false, "hi")));
        // Its badge counts only those let through.
        let mentions = |tracker: &Tracker| {
            let server = tracker
                .servers
                .iter()
                .find(|server| server.id == "10")
                .unwrap();
            let channel = server.channel("11").unwrap();
            tracker
                .unreads
                .channel("10", channel, ready::Access::Join)
                .2
        };
        tracker.apply(&Event::MessageCreate, &said(200, "11", "2", true, "hi"));
        assert_eq!(mentions(&tracker), 0);
        tracker.apply(&Event::MessageCreate, &said(201, "11", "7", true, "hi"));
        assert_eq!(mentions(&tracker), 1);
        set(NotifyRules::default());
        assert_eq!(mentions(&tracker), 2, "off, Discord's count shows");

        // Do Not Disturb: nothing notifies but what Bypass lets through, as
        // the settings say.
        tracker.status = DO_NOT_DISTURB.into();
        assert!(!tracker.notifies(&said(300, "20", "2", false, "hi")));
        set(NotifyRules {
            bypass: Some(Bypass {
                users: vec!["2".into()],
                channels: vec!["11".into()],
                servers: vec![],
            }),
            ..NotifyRules::default()
        });
        let through = tracker.verdict(&said(300, "20", "2", false, "hi"));
        assert!(through.notify && through.bypass);
        assert!(tracker.notifies(&said(301, "11", "3", true, "hi")));
        assert!(
            !tracker.notifies(&said(302, "11", "3", false, "hi")),
            "no mention"
        );
        assert!(!tracker.notifies(&said(303, "41", "3", true, "hi")));

        // Keyword Notify: a keyword notifies as a mention would, and in Do
        // Not Disturb, or one's own, goes only to the list.
        let (keywords, _) = Keywords::new("deploy", "", false);
        set(NotifyRules {
            keywords: Some(keywords),
            ..NotifyRules::default()
        });
        let busy = tracker.verdict(&said(400, "11", "3", false, "Deploy now"));
        assert!(busy.keyword && !busy.notify);
        tracker.status = "online".into();
        let free = tracker.verdict(&said(400, "11", "3", false, "Deploy now"));
        assert!(free.keyword && free.notify && !free.bypass);
        assert!(!tracker.notifies(&said(401, "11", "3", false, "Deployed")));
        let own = tracker.verdict(&said(402, "11", "1", false, "deploy"));
        assert!(own.keyword && !own.notify);
        set(NotifyRules::default());
    }

    #[test]
    fn reactions_to_its_messages_notify_as_its_settings_say() {
        let ready = json!({"user": {"id": "1", "username": "me"}, "guilds": []});
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let reaction = |user: &str, author: &str, guild: Option<&str>| {
            let mut data = json!({"user_id": user, "channel_id": "5", "message_id": "9",
                "message_author_id": author, "emoji": {"name": "👍", "id": null}});
            if let Some(guild) = guild {
                data["guild_id"] = json!(guild);
            }
            data
        };
        assert!(tracker.notifies_reaction(&reaction("2", "1", Some("10"))));
        assert!(tracker.notifies_reaction(&reaction("2", "1", None)));
        assert!(
            !tracker.notifies_reaction(&reaction("2", "3", None)),
            "not its message"
        );
        assert!(
            !tracker.notifies_reaction(&reaction("1", "1", None)),
            "its own"
        );
        let set = |tracker: &mut Tracker, kind| {
            tracker.apply(
                &Event::UserSettingsProtoUpdate,
                &json!({"settings": {"type": 1, "proto":
                    settings::write_reaction_notifications("", kind)}, "partial": true}),
            );
        };
        set(&mut tracker, settings::REACTIONS_ONLY_DMS);
        assert!(!tracker.notifies_reaction(&reaction("2", "1", Some("10"))));
        assert!(tracker.notifies_reaction(&reaction("2", "1", None)));
        set(&mut tracker, settings::REACTIONS_NEVER);
        assert!(!tracker.notifies_reaction(&reaction("2", "1", None)));
        // Another top-level field changing leaves it as it was.
        tracker.apply(
            &Event::UserSettingsProtoUpdate,
            &json!({"settings": {"type": 1, "proto":
                settings::write_server_order(&[&[30]])}, "partial": true}),
        );
        assert!(!tracker.notifies_reaction(&reaction("2", "1", None)));
    }

    #[test]
    fn orders_servers_as_the_settings_do() {
        let guild = |id: &str, name: &str, joined: &str| json!({"id": id, "name": name, "joined_at": joined, "channels": [], "roles": []});
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "guilds": [
                guild("10", "Alpha", "2026-01-01T00:00:00+00:00"),
                guild("20", "Bravo", "2026-02-01T00:00:00+00:00"),
                guild("30", "Charlie", "2026-03-01T00:00:00+00:00"),
                guild("40", "Delta", "2026-04-01T00:00:00+00:00"),
            ],
            // Charlie on its own, then a folder of Alpha and Delta; Bravo is
            // missing, as a server joined from another client may be.
            "user_settings_proto": settings::write_server_order(&[&[30], &[10, 40]]),
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let order = |tracker: &Tracker| -> Vec<String> {
            tracker
                .servers
                .iter()
                .map(|server| server.name.clone())
                .collect()
        };
        assert_eq!(order(&tracker), ["Bravo", "Charlie", "Alpha", "Delta"]);

        // A server just joined goes first, until the settings place it.
        tracker.apply(
            &Event::GuildCreate,
            &guild("50", "Echo", "2026-05-01T00:00:00+00:00"),
        );
        assert_eq!(
            order(&tracker),
            ["Echo", "Bravo", "Charlie", "Alpha", "Delta"]
        );
        tracker.apply(
            &Event::UserSettingsProtoUpdate,
            &json!({"settings": {"type": 1, "proto":
                settings::write_server_order(&[&[40], &[50], &[30], &[20], &[10]])}}),
        );
        assert_eq!(
            order(&tracker),
            ["Delta", "Echo", "Charlie", "Bravo", "Alpha"]
        );

        // Changing only the status leaves the order alone.
        tracker.apply(
            &Event::UserSettingsProtoUpdate,
            &json!({"settings": {"type": 1, "proto": settings::encode_status(&settings::write_custom(&[], None, 1))}, "partial": true}),
        );
        assert_eq!(
            order(&tracker),
            ["Delta", "Echo", "Charlie", "Bravo", "Alpha"]
        );
        assert!(tracker.snapshot().folders.is_empty());

        // A folder keeps its servers together, in its order.
        let games = settings::Folder {
            id: "7".into(),
            name: Some("Games".into()),
            color: None,
            servers: vec!["40".into(), "10".into()],
        };
        tracker.apply(
            &Event::UserSettingsProtoUpdate,
            &json!({"settings": {"type": 1, "proto": settings::write_server_list(&[
                settings::Folder { servers: vec!["20".into()], ..Default::default() },
                games.clone(),
                settings::Folder { servers: vec!["30".into()], ..Default::default() },
            ])}}),
        );
        assert_eq!(
            order(&tracker),
            ["Echo", "Bravo", "Delta", "Alpha", "Charlie"]
        );
        assert_eq!(*tracker.snapshot().folders, [games]);
    }

    #[test]
    fn keeps_the_favorites_the_settings_hold() {
        use crate::favorites::{Favorite, Favorites};
        let favorites = |ids: &[&str]| Favorites {
            items: ids
                .iter()
                .map(|id| Favorite {
                    id: (*id).into(),
                    ..Favorite::default()
                })
                .collect(),
            rest: Vec::new(),
        };
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "guilds": [],
            "user_settings_proto": crate::favorites::write(&favorites(&["30", "10"])),
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        assert_eq!(*tracker.snapshot().favorites, favorites(&["30", "10"]));
        let shared = tracker.snapshot().favorites;
        // Another field changing leaves them as they were, shared.
        tracker.apply(
            &Event::UserSettingsProtoUpdate,
            &json!({"settings": {"type": 1, "proto": settings::write_server_order(&[&[30]])}, "partial": true}),
        );
        assert!(Arc::ptr_eq(&shared, &tracker.snapshot().favorites));
        tracker.apply(
            &Event::UserSettingsProtoUpdate,
            &json!({"settings": {"type": 1, "proto": crate::favorites::write(&favorites(&["10"]))}, "partial": true}),
        );
        assert_eq!(*tracker.snapshot().favorites, favorites(&["10"]));
    }

    #[test]
    fn shows_the_status_the_settings_hold() {
        let away = CustomStatus {
            text: "Fixing the bridge".into(),
            emoji_name: Some("🔧".into()),
            ..Default::default()
        };
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "user_settings_proto": settings::encode_status(&settings::write_custom(&[], Some(&away), 1)),
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        assert_eq!(tracker.snapshot().custom_status, Some(away));
        // Kept whole, for the next change to start from.
        assert!(tracker.snapshot().status_settings.is_some());
        assert_eq!(tracker.snapshot().presence, "online");
        assert_eq!(
            tracker.own_presence(settings::Away::default())["activities"][0]["state"],
            "Fixing the bridge"
        );

        // Settings of another type say nothing of it; clearing it does.
        let cleared = settings::encode_status(&settings::write_custom(&[], None, 1));
        assert!(!tracker.apply(
            &Event::UserSettingsProtoUpdate,
            &json!({"settings": {"type": 2, "proto": cleared}, "partial": true}),
        ));
        assert!(tracker.snapshot().custom_status.is_some());
        assert!(tracker.apply(
            &Event::UserSettingsProtoUpdate,
            &json!({"settings": {"type": 1, "proto": cleared}, "partial": true}),
        ));
        assert_eq!(tracker.snapshot().custom_status, None);
        assert_eq!(
            tracker.own_presence(settings::Away::default())["activities"],
            json!([])
        );
    }

    /// The settings don't say a status's custom emoji moves; the server it's
    /// from does, and others see it move only when the presence says so.
    #[test]
    fn a_moving_status_emoji_is_sent_as_moving() {
        let shown = |id: &str| {
            let custom = CustomStatus {
                emoji_name: Some("blob".into()),
                emoji_id: Some(id.into()),
                ..Default::default()
            };
            let ready = json!({
                "user": {"id": "1", "username": "me"},
                "guilds": [{"id": "10", "properties": {"name": "Server", "owner_id": "2"},
                    "emojis": [{"id": "61", "name": "blob", "animated": true},
                               {"id": "62", "name": "calm"}]}],
                "user_settings_proto":
                    settings::encode_status(&settings::write_custom(&[], Some(&custom), 1)),
            });
            let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
            let presence = tracker.own_presence(settings::Away::default());
            (
                presence["activities"][0]["emoji"]["animated"] == true,
                tracker.snapshot().custom_status.unwrap().emoji_animated,
                tracker,
            )
        };
        let (sent, here, _) = shown("61");
        assert!(sent && here);
        let (sent, here, mut tracker) = shown("62");
        assert!(!sent && !here);
        // The servers' emoji changed: it's looked for again.
        tracker.apply(
            &Event::GuildEmojisUpdate,
            &json!({"guild_id": "10", "emojis": [{"id": "62", "name": "calm", "animated": true}]}),
        );
        assert!(tracker.snapshot().custom_status.unwrap().emoji_animated);
    }

    #[test]
    fn tracks_friend_requests_both_ways() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "relationships": [
                {"id": "2", "type": 1, "user": {"id": "2", "username": "ann"}},
                {"id": "3", "type": 3, "since": "2026-10-01T10:00:00+00:00",
                    "user": {"id": "3", "username": "bob"}},
                {"id": "4", "type": 4, "since": "2026-10-02T10:00:00+00:00",
                    "user": {"id": "4", "username": "cat"}},
                {"id": "5", "type": 3, "since": "2026-10-03T10:00:00+00:00",
                    "is_spam_request": true, "user": {"id": "5", "username": "spam"}},
            ],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let listed = |tracker: &mut Tracker| -> Vec<(String, bool, bool)> {
            tracker
                .snapshot()
                .friend_requests
                .iter()
                .map(|request| (request.name.clone(), request.incoming, request.spam))
                .collect()
        };
        assert_eq!(
            listed(&mut tracker),
            [
                ("spam".to_owned(), true, true),
                ("bob".to_owned(), true, false),
                ("cat".to_owned(), false, false),
            ],
            "those sent to this account first, the newest first"
        );

        // Accepting Bob's makes him a friend; Cat's is cancelled.
        tracker.apply(
            &Event::RelationshipAdd,
            &json!({"id": "3", "type": 1, "user": {"id": "3", "username": "bob"}}),
        );
        tracker.apply(&Event::RelationshipRemove, &json!({"id": "4", "type": 4}));
        tracker.apply(
            &Event::RelationshipUpdate,
            &json!({"id": "5", "nickname": "x"}),
        );
        assert_eq!(listed(&mut tracker), [("spam".to_owned(), true, true)]);
        assert_eq!(*tracker.snapshot().friends, ["2", "3"]);
        let friends: Vec<_> = tracker
            .snapshot()
            .friend_list
            .iter()
            .map(|friend| (friend.name.clone(), friend.presence))
            .collect();
        assert_eq!(
            friends,
            [("ann".to_owned(), None), ("bob".to_owned(), None)],
            "by name"
        );
        // A friend's presence changes the friends list, though there's no DM with them.
        assert!(tracker.apply(
            &Event::PresenceUpdate,
            &json!({"user": {"id": "3"}, "status": "idle", "activities": []}),
        ));
        assert_eq!(
            tracker.snapshot().friend_list[1].presence,
            Some(Presence::Idle)
        );

        // Blocking Ann ends the friendship, and her messages stop notifying.
        tracker.apply(&Event::RelationshipAdd, &json!({"id": "2", "type": 2}));
        assert_eq!(*tracker.snapshot().friends, ["3"]);
        assert_eq!(*tracker.snapshot().blocked, ["2"]);
        let blocked = &tracker.snapshot().blocked_list[0];
        assert_eq!(
            (blocked.name.as_str(), blocked.username.as_deref()),
            ("ann", None),
            "the blocked list names her, her username once"
        );
        let from =
            |author: &str| json!({"channel_id": "9", "author": {"id": author}, "content": "hi"});
        assert!(!tracker.notifies(&from("2")));
        tracker.apply(&Event::RelationshipRemove, &json!({"id": "2", "type": 2}));
        assert!(tracker.snapshot().blocked.is_empty());
        assert!(tracker.notifies(&from("2")));

        // Do Not Disturb silences everyone, until the status changes.
        tracker.status = DO_NOT_DISTURB.into();
        assert!(!tracker.notifies(&from("3")));
        tracker.status = "idle".into();
        assert!(tracker.notifies(&from("3")));
    }

    #[test]
    fn follows_calls_and_streams_to_new_servers() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "guilds": [{"id": "10", "properties": {"name": "Test"}, "channels": [
                {"id": "11", "name": "Lounge", "type": 2, "position": 0},
            ]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let update =
            json!({"guild_id": "10", "token": "new", "endpoint": "moved.discord.media:443"});
        assert!(
            tracker.moved(&Event::VoiceServerUpdate, &update).is_none(),
            "not in a call there"
        );
        tracker.apply(
            &Event::VoiceStateUpdate,
            &json!({"guild_id": "10", "user_id": "1", "channel_id": "11", "session_id": "s"}),
        );
        let Some(Live::VoiceMoved { guild, server }) =
            tracker.moved(&Event::VoiceServerUpdate, &update)
        else {
            panic!("the call moved");
        };
        assert_eq!(guild, "10");
        assert_eq!(
            (
                server.session_id.as_str(),
                server.token.as_str(),
                server.endpoint.as_str()
            ),
            ("s", "new", "moved.discord.media:443")
        );
        let allocating = json!({"guild_id": "10", "token": "new", "endpoint": null});
        assert!(
            tracker
                .moved(&Event::VoiceServerUpdate, &allocating)
                .is_none()
        );

        // A stream moves where its last STREAM_CREATE said.
        let key = stream::key("10", "11", "1");
        let server_update =
            json!({"stream_key": key, "token": "t2", "endpoint": "moved.discord.media:443"});
        assert!(
            tracker
                .moved(&Event::StreamServerUpdate, &server_update)
                .is_none(),
            "a stream it isn't in"
        );
        tracker.apply(
            &Event::StreamCreate,
            &json!({"stream_key": key, "rtc_server_id": "rtc"}),
        );
        tracker.apply(
            &Event::StreamCreate,
            &json!({"stream_key": key, "rtc_server_id": "rtc2"}),
        );
        let Some(Live::StreamMoved(server)) =
            tracker.moved(&Event::StreamServerUpdate, &server_update)
        else {
            panic!("the stream moved");
        };
        assert_eq!(
            (
                server.rtc_server_id.as_str(),
                server.session_id.as_str(),
                server.token.as_str()
            ),
            ("rtc2", "s", "t2")
        );
        tracker.apply(
            &Event::StreamDelete,
            &json!({"stream_key": key, "reason": "user_requested"}),
        );
        assert!(
            tracker
                .moved(&Event::StreamServerUpdate, &server_update)
                .is_none()
        );
    }

    #[test]
    fn a_dm_nobody_wrote_in_offers_a_wave_and_marks_discords_own_account() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "users": [
                {"id": "2", "username": "ann"},
                {"id": "3", "username": "discord", "system": true},
            ],
            "private_channels": [
                {"id": "20", "type": 1, "recipient_ids": ["2"]},
                {"id": "21", "type": 1, "recipient_ids": ["3"], "last_message_id": "500"},
                {"id": "22", "type": 3, "recipient_ids": ["2", "3"]},
            ],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let snapshot = tracker.snapshot();
        let dm = |id: &str| {
            snapshot
                .conversations
                .iter()
                .find(|dm| dm.id == id)
                .unwrap()
        };
        assert!(dm("20").empty && !dm("20").official);
        assert!(!dm("21").empty && dm("21").official);
        assert!(!dm("22").empty, "a group DM is never offered a wave");
    }

    #[test]
    fn a_group_update_without_its_people_keeps_them() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "users": [{"id": "2", "username": "ann"}, {"id": "3", "username": "bob"}],
            "private_channels": [{"id": "22", "type": 3, "recipient_ids": ["2", "3"]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let update = json!({"id": "22", "type": 3, "name": "Plans"});
        assert!(tracker.apply(&Event::ChannelUpdate, &update));
        assert_eq!(tracker.private[0].name.as_deref(), Some("Plans"));
        assert_eq!(tracker.private[0].recipients, ["2", "3"]);
        // One that says who's in it is taken at its word.
        let update = json!({"id": "22", "type": 3, "recipients": [{"id": "2", "username": "ann"}]});
        assert!(tracker.apply(&Event::ChannelUpdate, &update));
        assert_eq!(tracker.private[0].recipients, ["2"]);
    }

    #[test]
    fn lists_dms_newest_first_with_unreads() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "users": [
                {"id": "2", "username": "ann", "global_name": "Ann", "avatar": "abc"},
                {"id": "3", "username": "bob"},
            ],
            "private_channels": [
                {"id": "20", "type": 1, "recipient_ids": ["2"], "last_message_id": "500"},
                {"id": "21", "type": 3, "recipient_ids": ["2", "3"], "last_message_id": "600"},
                {"id": "22", "type": 3, "name": "Plans", "icon": "def", "recipient_ids": ["3"]},
                {"id": "23", "type": 1, "recipient_ids": ["3"], "is_message_request": true},
            ],
            "read_state": {"entries": [{"id": "21", "last_message_id": "550", "mention_count": 1}]},
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let listed = |tracker: &mut Tracker| -> Vec<(String, bool, u64)> {
            tracker
                .snapshot()
                .conversations
                .into_iter()
                .filter(|dm| !dm.request)
                .map(|dm| (dm.name.clone(), dm.unread, dm.mentions))
                .collect()
        };
        assert_eq!(
            listed(&mut tracker),
            [
                ("Ann, bob".into(), true, 1),
                ("Ann".into(), false, 0),
                ("Plans".into(), false, 0),
            ],
            "a DM without a read state is read"
        );
        let snapshot = tracker.snapshot();
        let dm = |id: &str| {
            snapshot
                .conversations
                .iter()
                .find(|dm| dm.id == id)
                .unwrap()
        };
        let ann = dm("20");
        assert!(!ann.group && ann.people == 2);
        assert!(
            ann.avatar
                .as_deref()
                .unwrap()
                .ends_with("/avatars/2/abc.webp?size=128")
        );
        assert!(
            dm("22")
                .avatar
                .as_deref()
                .unwrap()
                .contains("/channel-icons/22/def.webp")
        );
        assert_eq!(dm("21").avatar, None);

        // Ann writes: her DM comes first, and each message counts.
        let message = |id: &str| json!({"id": id, "channel_id": "20", "author": {"id": "2"}});
        assert!(tracker.apply(&Event::MessageCreate, &message("700")));
        tracker.apply(&Event::MessageCreate, &message("701"));
        assert_eq!(listed(&mut tracker)[0], ("Ann".into(), true, 2));
        assert_eq!(
            tracker.unreads.mark_read(PRIVATE, "20").as_deref(),
            Some("701")
        );
        assert_eq!(listed(&mut tracker)[0], ("Ann".into(), false, 0));

        // A muted DM shows nothing.
        tracker.apply(
            &Event::UserGuildSettingsUpdate,
            &json!({"guild_id": null, "channel_overrides": [{"channel_id": "20", "muted": true}]}),
        );
        tracker.apply(&Event::MessageCreate, &message("702"));
        assert_eq!(listed(&mut tracker)[0], ("Ann".into(), false, 0));

        // DMs open, close and change their people.
        tracker.apply(
            &Event::ChannelCreate,
            &json!({"id": "800", "type": 1, "recipients": [{"id": "4", "username": "cat"}]}),
        );
        assert_eq!(listed(&mut tracker)[0].0, "cat");
        tracker.apply(&Event::ChannelDelete, &json!({"id": "800", "type": 1}));
        tracker.apply(
            &Event::ChannelRecipientAdd,
            &json!({"channel_id": "22", "user": {"id": "4", "username": "cat"}}),
        );
        tracker.apply(
            &Event::ChannelRecipientRemove,
            &json!({"channel_id": "22", "user": {"id": "3"}}),
        );
        tracker.apply(
            &Event::PresenceUpdate,
            &json!({"user": {"id": "4"}, "status": "idle", "activities": []}),
        );
        let members: Vec<_> = tracker
            .group_members("22")
            .unwrap()
            .into_iter()
            .map(|member| (member.name, member.group, member.presence))
            .collect();
        assert_eq!(
            members,
            [
                ("cat".into(), "Members — 2".into(), Presence::Idle),
                // MemberLists gives this account its own presence.
                ("me".into(), "Members — 2".into(), Presence::Offline),
            ]
        );
        assert!(
            tracker.group_members("20").is_none(),
            "a DM lists no members"
        );
        assert_eq!(
            tracker.snapshot().conversations.len(),
            4,
            "with the request"
        );
    }

    #[test]
    fn message_requests_wait_to_be_answered() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "users": [{"id": "2", "username": "ann"}, {"id": "3", "username": "spam"}],
            "private_channels": [
                {"id": "20", "type": 1, "recipient_ids": ["2"], "is_message_request": true},
                {"id": "21", "type": 1, "recipient_ids": ["3"], "is_message_request": true, "is_spam": true},
            ],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        for (id, channel, author) in [("500", "20", "2"), ("501", "21", "3")] {
            tracker.apply(
                &Event::MessageCreate,
                &json!({"id": id, "channel_id": channel, "author": {"id": author}}),
            );
        }
        let listed: Vec<_> = tracker
            .snapshot()
            .conversations
            .into_iter()
            .map(|dm| (dm.name.clone(), dm.request, dm.spam, dm.unread, dm.mentions))
            .collect();
        assert_eq!(
            listed,
            [
                ("spam".into(), true, true, false, 0),
                ("ann".into(), true, false, true, 0)
            ],
            "requests count no mentions, and spam isn't unread"
        );

        // Each request is asked for its message once, and shows the newest
        // it knows; a deleted one is asked for again.
        let mut wanted = tracker.previews_wanted();
        wanted.sort();
        assert_eq!(wanted, ["20", "21"]);
        assert!(tracker.previews_wanted().is_empty());
        let message = |id: &str, content: &str| {
            crate::message::parse(&json!({
                "id": id, "channel_id": "20", "content": content,
                "author": {"id": "2", "username": "ann"},
            }))
            .unwrap()
        };
        assert!(tracker.preview(&message("502", "Later")));
        assert!(
            tracker.put_previews(&json!([{"channel_id": "20", "message_preview": {
                "id": "503", "channel_id": "20", "content": "Latest", "author": {"id": "2"},
            }}]))
        );
        assert!(
            !tracker.preview(&message("500", "Hello")),
            "an older message stays out"
        );
        let previewed = |tracker: &mut Tracker| {
            let snapshot = tracker.snapshot();
            let dm = snapshot
                .conversations
                .iter()
                .find(|dm| dm.id == "20")
                .unwrap();
            dm.preview.as_ref().map(|preview| preview.text.clone())
        };
        assert_eq!(previewed(&mut tracker).as_deref(), Some("Latest"));
        assert!(tracker.unpreview("20", "503"));
        assert_eq!(previewed(&mut tracker), None);
        assert_eq!(tracker.previews_wanted(), ["20"]);
        assert!(tracker.preview(&message("504", "Again")));

        // Accepting makes it a DM; ignoring removes it.
        tracker.apply(
            &Event::ChannelUpdate,
            &json!({"id": "20", "type": 1, "recipient_ids": ["2"], "is_message_request": false}),
        );
        tracker.apply(&Event::ChannelDelete, &json!({"id": "21", "type": 1}));
        let snapshot = tracker.snapshot();
        assert_eq!(snapshot.conversations.len(), 1);
        assert!(!snapshot.conversations[0].request);
        assert_eq!(snapshot.conversations[0].mentions, 1);
        assert_eq!(
            snapshot.conversations[0].preview, None,
            "a DM shows no request's message"
        );
        assert!(tracker.previews_wanted().is_empty());
        assert!(!tracker.preview(&message("505", "Hi")));

        // Message Peek keeps any DM's latest message, short, saying whose
        // it is, and asks for the latest DMs' with none known, once.
        crate::peek::set_on(true);
        tracker.apply(
            &Event::ChannelCreate,
            &json!({"id": "30", "type": 1, "last_message_id": "600",
                    "recipients": [{"id": "5", "username": "bo"}]}),
        );
        assert_eq!(
            tracker.peeks_wanted(),
            ["30", "20"],
            "what 20 showed as a request went as it was accepted"
        );
        assert!(tracker.peeks_wanted().is_empty());
        let peek = |tracker: &mut Tracker| {
            let snapshot = tracker.snapshot();
            let dm = snapshot.conversations.iter().find(|dm| dm.id == "20");
            dm.and_then(|dm| dm.preview.clone())
        };
        assert!(tracker.preview(&message("506", &"long ".repeat(60))));
        let own = crate::message::parse(&json!({
            "id": "507", "channel_id": "20", "content": "Mine",
            "author": {"id": tracker.me.clone(), "username": "me"},
        }))
        .unwrap();
        assert!(tracker.preview(&own));
        let preview = peek(&mut tracker).unwrap();
        assert_eq!((preview.text.as_str(), preview.own), ("Mine", true));
        assert!(tracker.preview(&message("508", &"long ".repeat(60))));
        let preview = peek(&mut tracker).unwrap();
        assert!(!preview.own);
        assert_eq!(preview.text.chars().count(), crate::peek::KEPT + 1);
        crate::peek::set_on(false);
        assert_eq!(peek(&mut tracker), None);

        // Off, what was kept goes; on again, it's asked for again.
        assert!(tracker.previews_wanted().is_empty());
        crate::peek::set_on(true);
        assert_eq!(tracker.peeks_wanted(), ["30", "20"]);
        crate::peek::set_on(false);
    }

    #[test]
    fn an_older_message_edited_is_no_dms_latest() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "users": [{"id": "2", "username": "ann"}],
            "private_channels": [
                {"id": "20", "type": 1, "recipient_ids": ["2"], "last_message_id": "600"},
            ],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let message = |id: &str, content: &str| {
            crate::message::parse(&json!({
                "id": id, "channel_id": "20", "content": content,
                "author": {"id": "2", "username": "ann"},
            }))
            .unwrap()
        };
        crate::peek::set_on(true);
        assert!(!tracker.preview_edited(&message("500", "An old one, edited")));
        assert!(tracker.preview_edited(&message("600", "The latest, edited")));
        assert!(!tracker.preview_edited(&message("500", "Edited again")));
        // The latest deleted: the one before it, asked of Discord, is kept
        // though the channel's last id is newer.
        assert!(tracker.unpreview("20", "600"));
        assert!(tracker.put_previews(&json!([{"message_preview": {
            "id": "500", "channel_id": "20", "content": "Hello", "author": {"id": "2"},
        }}])));
        crate::peek::set_on(false);
    }

    #[test]
    fn marks_voice_channels_this_account_can_join() {
        let hidden = r#"[{"id": "10", "type": 0, "allow": "0", "deny": "1024"},
                         {"id": "20", "type": 0, "allow": "1024", "deny": "0"}]"#;
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "Test", "owner_id": "9"},
                "roles": [{"id": "10", "permissions": "1049600"}, {"id": "20", "permissions": "0"}],
                "channels": [
                    {"id": "11", "name": "Lounge", "type": 2, "position": 0},
                    {"id": "12", "name": "Staff", "type": 2, "position": 1,
                     "permission_overwrites": serde_json::from_str::<Value>(hidden).unwrap()},
                ]}],
            "merged_members": [[{"user_id": "1", "roles": []}]],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let channels = |tracker: &mut Tracker| -> Vec<String> {
            tracker.snapshot().servers[0]
                .voice_channels()
                .filter(|channel| channel.marks.access == ready::Access::Join)
                .map(|channel| channel.name.clone())
                .collect()
        };
        assert_eq!(channels(&mut tracker), ["Lounge"]);
        tracker.apply(
            &Event::GuildMemberUpdate,
            &json!({"guild_id": "10", "user": {"id": "1"}, "roles": ["20"]}),
        );
        assert_eq!(channels(&mut tracker), ["Lounge", "Staff"]);
    }

    #[test]
    fn members_coming_and_going_are_counted_and_leave_voice_at_once() {
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "member_count": 5,
                "properties": {"name": "Test", "owner_id": "9"},
                "roles": [{"id": "10", "permissions": "1049600"}],
                "channels": [{"id": "12", "name": "Lounge", "type": 2, "position": 0}]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let count = |tracker: &mut Tracker| tracker.snapshot().servers[0].server.member_count;
        assert_eq!(count(&mut tracker), Some(5));
        tracker.apply(
            &Event::VoiceStateUpdate,
            &json!({"guild_id": "10", "channel_id": "12", "user_id": "2", "session_id": "a"}),
        );
        assert_eq!(tracker.voice_channel_of("10", "2"), Some("12"));
        // Carol joins.
        let carol =
            json!({"guild_id": "10", "user": {"id": "3", "username": "carol"}, "roles": []});
        assert!(tracker.apply(&Event::GuildMemberAdd, &carol));
        assert_eq!(count(&mut tracker), Some(6));
        assert!(tracker.read_names().knows_member("10", "3"));
        // Bob, in voice, leaves the server: gone from its call and its count,
        // and the snapshot goes out with it.
        assert!(tracker.apply(
            &Event::GuildMemberRemove,
            &json!({"guild_id": "10", "user": {"id": "2", "username": "bob"}}),
        ));
        assert_eq!(count(&mut tracker), Some(5));
        assert_eq!(tracker.voice_channel_of("10", "2"), None);
        // This account's own joining comes counted with its GUILD_CREATE.
        tracker.apply(
            &Event::GuildMemberAdd,
            &json!({"guild_id": "10", "user": {"id": "1"}, "roles": []}),
        );
        assert_eq!(count(&mut tracker), Some(5));
        // The list everyone reads gives Discord's own count, which stands.
        assert!(tracker.apply(
            &Event::GuildMemberListUpdate,
            &json!({"guild_id": "10", "id": "everyone", "member_count": 40, "ops": []}),
        ));
        assert_eq!(count(&mut tracker), Some(40));
        // A channel's list with fewer readers doesn't count the server.
        tracker.apply(
            &Event::GuildMemberListUpdate,
            &json!({"guild_id": "10", "id": "3007946959", "member_count": 3, "ops": []}),
        );
        assert_eq!(count(&mut tracker), Some(40));
    }

    #[test]
    fn a_pending_member_is_marked_until_it_completes_the_servers_steps() {
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "Test", "owner_id": "9"},
                "roles": [{"id": "10", "permissions": "1024"}],
                "channels": [{"id": "11", "name": "general", "type": 0, "position": 0}]}],
            "merged_members": [[{"user_id": "1", "roles": [], "pending": true}]],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let server = tracker.snapshot().servers[0].clone();
        assert!(server.my_pending);
        // The copy that carries it is kept while it lasts.
        assert!(Arc::ptr_eq(
            &server.server,
            &tracker.snapshot().servers[0].server
        ));
        // Someone else's member says nothing of this account's.
        tracker.apply(
            &Event::GuildMemberUpdate,
            &json!({"guild_id": "10", "user": {"id": "2"}, "roles": [], "pending": false}),
        );
        assert!(tracker.snapshot().servers[0].my_pending);
        tracker.apply(
            &Event::GuildMemberUpdate,
            &json!({"guild_id": "10", "user": {"id": "1"}, "roles": [], "pending": false}),
        );
        assert!(!tracker.snapshot().servers[0].my_pending);
    }

    #[test]
    fn a_timeout_leaves_this_account_reading_until_it_ends() {
        let now = now_ms() / 1000 * 1000;
        let iso = |ms: u64| {
            chrono::DateTime::from_timestamp_millis(ms as i64)
                .unwrap()
                .to_rfc3339()
        };
        let until = now + 3_600_000;
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "Test", "owner_id": "9"},
                // Viewing, sending and connecting.
                "roles": [{"id": "10", "permissions": "1051648"}],
                "channels": [
                    {"id": "11", "name": "general", "type": 0, "position": 0},
                    {"id": "12", "name": "Lounge", "type": 2, "position": 1},
                ]}],
            "merged_members": [[{"user_id": "1", "roles": [],
                "communication_disabled_until": iso(until)}]],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let snapshot = tracker.snapshot();
        let server = &snapshot.servers[0];
        assert_eq!(
            server.my_timeout,
            Some(ready::Timeout {
                user: "1".into(),
                until
            })
        );
        let access = |server: &MarkedServer| {
            server
                .text_channels()
                .chain(server.voice_channels())
                .map(|channel| channel.marks.access)
                .collect::<Vec<_>>()
        };
        assert_eq!(access(server), [ready::Access::Locked; 2]);
        // The copy that carries the timeout is kept while it lasts.
        assert_eq!(&tracker.snapshot().servers[0], server);
        assert!(Arc::ptr_eq(
            &server.server,
            &tracker.snapshot().servers[0].server
        ));
        assert_eq!(tracker.next_quiet(now), Some(until), "published again then");

        // Once it ends, what it took comes back.
        tracker.apply(
            &Event::GuildMemberUpdate,
            &json!({"guild_id": "10", "user": {"id": "1"}, "roles": [],
                "communication_disabled_until": iso(now - 1000)}),
        );
        let snapshot = tracker.snapshot();
        let server = &snapshot.servers[0];
        assert_eq!(server.my_timeout, None);
        assert_eq!(access(server), [ready::Access::Join; 2]);
        assert_eq!(tracker.next_quiet(now), None);
    }

    #[test]
    fn a_sync_of_threads_takes_away_those_gone_from_its_channels() {
        let thread = |id: &str, parent: &str, archived: bool| {
            json!({"id": id, "type": 11, "name": id, "parent_id": parent, "guild_id": "10",
                "thread_metadata": {"archived": archived, "locked": false}})
        };
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "Test", "owner_id": "9"},
                "roles": [{"id": "10", "permissions": "0"}],
                "channels": [{"id": "11", "name": "general", "type": 0, "position": 0},
                    {"id": "12", "name": "other", "type": 0, "position": 1}],
                "threads": []}],
            "merged_members": [[{"user_id": "1", "roles": []}]],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        for known in [
            thread("300", "11", false),
            thread("301", "11", false),
            thread("302", "11", true),
            thread("303", "12", false),
        ] {
            tracker.apply(&Event::ThreadCreate, &known);
        }
        let left = |tracker: &mut Tracker| {
            let mut ids: Vec<String> = tracker.snapshot().servers[0]
                .threads
                .iter()
                .map(|thread| thread.id.clone())
                .collect();
            ids.sort();
            ids
        };
        assert_eq!(left(&mut tracker), ["300", "301", "302", "303"]);
        let mut sync = json!({"guild_id": "10", "members": [], "channel_ids": ["11"],
            "threads": [thread("301", "11", false)]});
        tracker.apply(&Event::ThreadListSync, &sync);
        assert_eq!(left(&mut tracker), ["301", "302", "303"]);
        // A channel with no active thread left.
        tracker.apply(
            &Event::ThreadListSync,
            &json!({"guild_id": "10", "channel_ids": ["12"], "threads": [], "members": []}),
        );
        assert_eq!(left(&mut tracker), ["301", "302"]);
        // Without the channels, it's the whole server's.
        tracker.apply(&Event::ThreadCreate, &thread("304", "12", false));
        sync["channel_ids"] = json!(null);
        tracker.apply(&Event::ThreadListSync, &sync);
        assert_eq!(left(&mut tracker), ["301", "302"]);
    }

    #[test]
    fn keeps_what_a_list_of_threads_shows_of_each() {
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "Test", "owner_id": "9"},
                "roles": [{"id": "10", "permissions": "0"}],
                "channels": [{"id": "11", "name": "general", "type": 0, "position": 0}],
                "threads": []}],
            "merged_members": [[{"user_id": "1", "roles": []}]],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        // Subscribing syncs the server's active threads with their newest
        // messages, whose authors' names are learnt.
        let sync = json!({"guild_id": "10",
            "threads": [{"id": "300", "type": 11, "name": "Book club", "parent_id": "11",
                "guild_id": "10", "last_message_id": "350", "member_count": 2,
                "member_ids_preview": ["2", "3"],
                "thread_metadata": {"archived": false, "locked": false}}],
            "members": [],
            "most_recent_messages": [{"id": "350", "channel_id": "300", "type": 0,
                "content": "Chapter 3 by Friday?",
                "author": {"id": "2", "username": "bob", "global_name": "Bob"}}]});
        assert!(tracker.apply(&Event::ThreadListSync, &sync));
        let details = |tracker: &mut Tracker| {
            tracker.snapshot().servers[0].threads[0]
                .thread
                .as_deref()
                .unwrap()
                .clone()
        };
        let known = details(&mut tracker);
        assert_eq!((known.last_message, known.members), (350, 2));
        assert_eq!(known.member_preview, ["2", "3"]);
        let recent = known.recent.unwrap();
        assert_eq!(
            (recent.author.as_str(), recent.content.as_str()),
            ("2", "Chapter 3 by Friday?")
        );
        assert_eq!(tracker.names.read().unwrap().user_name("2"), Some("Bob"));

        // A later message is its newest; someone else joining changes its count.
        let message = json!({"id": "360", "channel_id": "300", "guild_id": "10", "type": 0,
            "content": "Yes", "author": {"id": "3", "username": "carol"}});
        assert!(tracker.apply(&Event::MessageCreate, &message));
        let joined = json!({"id": "300", "guild_id": "10", "member_count": 3,
            "added_members": [{"user_id": "4"}], "removed_member_ids": []});
        assert!(tracker.apply(&Event::ThreadMembersUpdate, &joined));
        assert!(
            !tracker.apply(&Event::ThreadMembersUpdate, &joined),
            "nothing changed"
        );
        let known = details(&mut tracker);
        assert_eq!((known.last_message, known.members), (360, 3));
        assert!(!known.joined);
        assert_eq!(known.recent.unwrap().content, "Yes");
        // An update without its newest message keeps it.
        let update = json!({"id": "300", "type": 11, "name": "Book club!", "parent_id": "11",
            "guild_id": "10", "last_message_id": "350",
            "thread_metadata": {"archived": false, "locked": false}});
        assert!(tracker.apply(&Event::ThreadUpdate, &update));
        let known = details(&mut tracker);
        assert_eq!(known.last_message, 360);
        assert_eq!(known.member_preview, ["2", "3"]);
    }

    #[test]
    fn a_thread_goes_quiet_after_its_archive_duration_without_activity() {
        use crate::message::snowflake_at;
        let now = now_ms() / 1000 * 1000;
        let hour = 3_600_000;
        let iso = |ms: u64| {
            chrono::DateTime::from_timestamp_millis(ms as i64)
                .unwrap()
                .to_rfc3339()
        };
        let thread = |id: u64, last: u64, opened: u64| {
            json!({"id": id.to_string(), "type": 11, "name": "Plans", "parent_id": "11",
                "guild_id": "10", "last_message_id": last.to_string(),
                "thread_metadata": {"archived": false, "locked": false,
                    "auto_archive_duration": 1440, "archive_timestamp": iso(opened)},
                "member": {"join_timestamp": iso(opened), "flags": 0}})
        };
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "Test", "owner_id": "1"},
                "channels": [{"id": "11", "name": "general", "type": 0, "position": 0}],
                "threads": [
                    // Its last message was two days ago.
                    thread(snowflake_at(now - 72 * hour), snowflake_at(now - 48 * hour), now - 72 * hour),
                    // Opened again an hour ago, a day after its last message.
                    thread(snowflake_at(now - 96 * hour), snowflake_at(now - 25 * hour), now - hour),
                ]}],
            "merged_members": [[{"user_id": "1", "roles": []}]],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let quiet = |tracker: &mut Tracker| -> Vec<bool> {
            tracker.snapshot().servers[0]
                .threads()
                .map(|thread| thread.marks.quiet)
                .collect()
        };
        assert_eq!(quiet(&mut tracker), [true, false]);
        // The one opened again goes quiet a day after.
        assert_eq!(tracker.next_quiet(now), Some(now + 23 * hour));

        // A message wakes the quiet one for another day.
        let id = snowflake_at(now - 72 * hour).to_string();
        let message = snowflake_at(now).to_string();
        tracker.apply(
            &Event::MessageCreate,
            &json!({"id": message, "channel_id": id, "guild_id": "10", "author": {"id": "2"}}),
        );
        assert_eq!(quiet(&mut tracker), [false, false]);
        assert_eq!(tracker.next_quiet(now), Some(now + 23 * hour));
    }

    #[test]
    fn a_media_channel_lists_as_a_forum() {
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "Test", "owner_id": "1"},
                "channels": [{"id": "16", "name": "mods", "type": 16, "position": 0}]}],
            "merged_members": [[{"user_id": "1", "roles": []}]],
        });
        let tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let channels = &tracker.servers[0].text_channels;
        assert_eq!(channels.len(), 1);
        assert!(channels[0].forum.is_some());
    }

    #[test]
    fn a_forum_posts_first_message_isnt_a_reply() {
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "Test", "owner_id": "1"},
                "channels": [{"id": "15", "name": "ideas", "type": 15, "position": 0}]}],
            "merged_members": [[{"user_id": "1", "roles": []}]],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let post = json!({"id": "600", "type": 11, "name": "Idea", "parent_id": "15",
            "guild_id": "10", "owner_id": "2", "message_count": 0,
            "thread_metadata": {"archived": false, "locked": false}});
        assert!(tracker.apply(&Event::ThreadCreate, &post));
        let message = |id: &str| {
            json!({"id": id, "type": 0, "channel_id": "600", "guild_id": "10",
                   "author": {"id": "2"}, "content": "An idea"})
        };
        let counted = |tracker: &Tracker| {
            let details = tracker.servers[0].threads[0].thread.as_deref().unwrap();
            (details.messages, details.last_message)
        };
        // Its first message has its id: the newest, but not a reply.
        tracker.apply(&Event::MessageCreate, &message("600"));
        assert_eq!(counted(&tracker), (0, 600));
        tracker.apply(&Event::MessageCreate, &message("601"));
        assert_eq!(counted(&tracker), (1, 601));
        tracker.apply(&Event::MessageDelete, &message("600"));
        assert_eq!(counted(&tracker).0, 1);
    }

    #[test]
    fn follows_threads_this_account_is_in_and_views() {
        let may = (ready::permission::VIEW_CHANNEL
            | ready::permission::SEND_MESSAGES
            | ready::permission::SEND_MESSAGES_IN_THREADS)
            .to_string();
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "Test", "owner_id": "9"},
                "roles": [{"id": "10", "permissions": may}],
                "channels": [{"id": "11", "name": "general", "type": 0, "position": 0}],
                "threads": [{"id": "300", "type": 11, "name": "Plans", "parent_id": "11",
                    "guild_id": "10", "last_message_id": "350", "message_count": 2,
                    "thread_metadata": {"archived": false, "locked": false},
                    "member": {"join_timestamp": "2026-01-01T00:00:00+00:00", "flags": 0}}]}],
            "merged_members": [[{"user_id": "1", "roles": []}]],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let threads = |tracker: &mut Tracker| -> Vec<(String, bool, ready::Access, bool, u64)> {
            tracker.snapshot().servers[0]
                .threads()
                .map(|thread| {
                    let details = thread.thread.as_deref().unwrap();
                    (
                        thread.id.clone(),
                        details.joined,
                        thread.marks.access,
                        thread.marks.unread,
                        details.messages,
                    )
                })
                .collect()
        };
        use ready::Access::{Hidden, Join, Locked};
        // Read up to when it joined.
        assert_eq!(
            threads(&mut tracker),
            [("300".into(), true, Join, false, 2)]
        );

        // Someone else's thread is known, the newest first, without this
        // account in it; its messages count, but not its first.
        let made = json!({"id": "400", "type": 11, "name": "Later", "parent_id": "11",
            "guild_id": "10", "owner_id": "2", "thread_metadata": {"archived": false, "locked": false}});
        assert!(tracker.apply(&Event::ThreadCreate, &made));
        let message = |channel: &str, id: &str, kind: u64| {
            json!({"id": id, "type": kind, "channel_id": channel, "guild_id": "10",
                   "author": {"id": "2"}, "content": "hi"})
        };
        tracker.apply(
            &Event::MessageCreate,
            &message("400", "1500000000000000000", 21),
        );
        tracker.apply(
            &Event::MessageCreate,
            &message("400", "1500000000000000001", 0),
        );
        tracker.apply(
            &Event::MessageCreate,
            &message("300", "1500000000000000002", 0),
        );
        assert_eq!(
            threads(&mut tracker),
            [
                ("400".into(), false, Join, true, 1),
                ("300".into(), true, Join, true, 3),
            ]
        );

        // Joining and leaving it, as Discord tells this account.
        let members = |added: Value, removed: Value| {
            json!({"id": "400", "guild_id": "10", "member_count": 2,
                   "added_members": added, "removed_member_ids": removed})
        };
        tracker.apply(
            &Event::ThreadMembersUpdate,
            &members(
                json!([{"user_id": "1", "flags": 0, "muted": true}]),
                json!([]),
            ),
        );
        let joined = tracker.servers[0].threads[0].thread.clone().unwrap();
        assert!(joined.joined && joined.mute.muted);
        // An update without the member keeps it.
        let locked = json!({"id": "400", "type": 11, "name": "Later", "parent_id": "11",
            "guild_id": "10", "thread_metadata": {"archived": false, "locked": true}});
        tracker.apply(&Event::ThreadUpdate, &locked);
        assert_eq!(
            threads(&mut tracker)[0],
            ("400".into(), true, Locked, false, 1)
        );
        tracker.apply(
            &Event::ThreadMembersUpdate,
            &members(json!([]), json!(["1"])),
        );
        assert!(
            !tracker.servers[0].threads[0]
                .thread
                .as_ref()
                .unwrap()
                .joined
        );

        // A private thread it isn't in stays hidden.
        let private = json!({"id": "500", "type": 12, "name": "Secret", "parent_id": "11",
            "guild_id": "10", "thread_metadata": {"archived": false, "locked": false}});
        tracker.put_thread("10", &private);
        assert_eq!(threads(&mut tracker)[0].2, Hidden);

        // Viewing a thread lists it, so what lists changes.
        assert!(tracker.view("10", Some("400")));
        assert_eq!(tracker.snapshot().viewing, ["400"]);
        assert_eq!(tracker.listed_channel("10", "400".into()), "11");
        assert!(tracker.view("10", Some("11")));
        assert!(!tracker.view("10", Some("11")));
        // Or beside it.
        assert!(tracker.beside(Some("400")));
        assert_eq!(tracker.snapshot().viewing, ["11", "400"]);
        assert!(tracker.beside(None));

        // Its channel takes its threads along when deleted.
        tracker.apply(
            &Event::ChannelDelete,
            &json!({"id": "11", "guild_id": "10", "type": 0}),
        );
        assert!(threads(&mut tracker).is_empty());
    }

    #[test]
    fn a_voice_channel_a_bot_makes_and_deletes_shows_and_goes_at_once() {
        // A join to create bot: Dave joins Create, the bot makes his room,
        // moves him there and gives it a status; once he leaves, it goes.
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "Test"},
                "roles": [{"id": "10", "name": "@everyone", "position": 0,
                           "permissions": (ready::permission::VIEW_CHANNEL
                                           | ready::permission::CONNECT).to_string()}],
                "channels": [
                    {"id": "100", "name": "Voice", "type": 4, "position": 0},
                    {"id": "101", "name": "Create", "type": 2, "position": 0, "parent_id": "100"},
                ]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let dave = |channel: Value| {
            json!({"guild_id": "10", "user_id": "4", "channel_id": channel, "session_id": "s",
                   "member": {"user": {"id": "4", "username": "dave"}, "roles": []}})
        };
        let shown = |tracker: &mut Tracker| {
            let snapshot = tracker.snapshot();
            let rooms: Vec<(String, ready::Access, Vec<String>, Option<String>)> = snapshot.servers
                [0]
            .voice_channels()
            .map(|channel| {
                (
                    channel.name.clone(),
                    channel.marks.access,
                    snapshot
                        .voice
                        .get(&channel.id)
                        .into_iter()
                        .flatten()
                        .map(|member| member.user_id.clone())
                        .collect(),
                    snapshot
                        .voice_status
                        .get(&channel.id)
                        .map(|status| status.to_string()),
                )
            })
            .collect();
            rooms
        };
        assert!(tracker.apply(&Event::VoiceStateUpdate, &dave(json!("101"))));
        let made = json!({"id": "102", "guild_id": "10", "name": "Dave's Channel", "type": 2,
            "position": 1, "parent_id": "100", "user_limit": 0, "permission_overwrites": [
                {"id": "4", "type": 1, "allow": ready::permission::MANAGE_CHANNELS.to_string(),
                 "deny": "0"}]});
        assert!(tracker.apply(&Event::ChannelCreate, &made));
        assert!(tracker.apply(&Event::VoiceStateUpdate, &dave(json!("102"))));
        assert!(tracker.apply(
            &Event::VoiceChannelStatusUpdate,
            &json!({"id": "102", "guild_id": "10", "status": "Chilling"}),
        ));
        use ready::Access::Join;
        assert_eq!(
            shown(&mut tracker),
            [
                ("Create".into(), Join, vec![], None),
                (
                    "Dave's Channel".into(),
                    Join,
                    vec!["4".into()],
                    Some("Chilling".into())
                ),
            ]
        );
        // Deleted with Dave still in it, it takes him and its status along,
        // before his voice state says he left.
        assert!(tracker.apply(&Event::ChannelDelete, &made));
        assert_eq!(shown(&mut tracker), [("Create".into(), Join, vec![], None)]);
        let snapshot = tracker.snapshot();
        assert!(snapshot.voice_status.is_empty());
        assert!(snapshot.voice.is_empty());
    }

    #[test]
    fn snapshots_share_the_servers_that_stay_the_same() {
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [
                {"id": "10", "properties": {"name": "One"}, "joined_at": "2026-01-02T00:00:00+00:00",
                 "channels": [{"id": "11", "name": "general", "type": 0, "position": 0}]},
                {"id": "20", "properties": {"name": "Two"}, "joined_at": "2026-01-01T00:00:00+00:00",
                 "channels": [{"id": "21", "name": "general", "type": 0, "position": 0}]},
            ],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let shared = |one: &MarkedServer, other: &MarkedServer| {
            (
                Arc::ptr_eq(&one.server, &other.server),
                Arc::ptr_eq(&one.marks, &other.marks),
            )
        };
        let first = tracker.snapshot();
        let same = tracker.snapshot();
        assert_eq!(shared(&first.servers[0], &same.servers[0]), (true, true));
        assert_eq!(shared(&first.servers[1], &same.servers[1]), (true, true));

        // A message marks one server's channel unread: only its marks are
        // new, and the other server's stay shared.
        tracker.apply(
            &Event::MessageCreate,
            &json!({"id": "900", "channel_id": "21", "guild_id": "20", "author": {"id": "2"}}),
        );
        let unread = tracker.snapshot();
        assert_eq!(shared(&first.servers[0], &unread.servers[0]), (true, true));
        assert_eq!(shared(&first.servers[1], &unread.servers[1]), (true, false));
        let general = |server: &MarkedServer| server.text_channels().next().unwrap().marks.unread;
        assert!(general(&unread.servers[1]));
        assert!(!general(&first.servers[1]), "published ones don't change");

        // A message has only its own server marked again: the others' marks
        // hold as long as before.
        assert!(tracker.marks_stale.is_empty());
        let held = tracker.marks_hold_until;
        assert!(held > 0);
        tracker.apply(
            &Event::MessageCreate,
            &json!({"id": "901", "channel_id": "11", "guild_id": "10", "author": {"id": "2"}}),
        );
        assert_eq!(tracker.marks_hold_until, held);
        assert!(tracker.marks_stale.contains("10") && !tracker.marks_stale.contains("20"));
        let both = tracker.snapshot();
        assert!(general(&both.servers[0]) && general(&both.servers[1]));
        assert!(tracker.marks_hold_until <= held);

        // Changing a server copies it rather than the one a snapshot holds.
        tracker.apply(&Event::GuildUpdate, &json!({"id": "10", "name": "Renamed"}));
        let renamed = tracker.snapshot();
        assert_eq!(renamed.servers[0].name, "Renamed");
        assert_eq!(unread.servers[0].name, "One");
        assert_eq!(
            shared(&unread.servers[1], &renamed.servers[1]),
            (true, true)
        );
    }

    #[test]
    fn a_dm_follows_what_its_person_equips() {
        let ready = json!({
            "user": {"id": "1"},
            "users": [{"id": "2", "username": "ann"}],
            "private_channels": [{"id": "20", "type": 1, "recipient_ids": ["2"]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let dm = |tracker: &mut Tracker| tracker.snapshot().conversations[0].clone();
        assert_eq!(dm(&mut tracker).decoration, None);
        tracker.names.write().unwrap().learn_user(&json!({
            "id": "2", "username": "ann",
            "avatar_decoration_data": {"asset": "a", "sku_id": "77"},
            "collectibles": {"nameplate": {"sku_id": "88", "palette": "sky"}},
            "display_name_styles": {"font_id": 3, "effect_id": 1, "colors": [1]},
        }));
        let equipped = dm(&mut tracker);
        assert!(
            equipped
                .decoration
                .as_deref()
                .is_some_and(|url| url.contains("/collectibles-shop/77/"))
        );
        let plate = equipped.nameplate.as_ref().unwrap();
        assert!(plate.picture.contains("/collectibles-shop/88/"));
        assert_eq!(equipped.style.map(|style| style.font), Some(3));
    }

    #[test]
    fn snapshots_share_the_dms_and_lists_that_stay_the_same() {
        let ready = json!({
            "user": {"id": "1"},
            "users": [{"id": "2", "username": "ann"}, {"id": "3", "username": "bob"}],
            "relationships": [{"id": "2", "type": 1}, {"id": "3", "type": 1}],
            "private_channels": [
                {"id": "20", "type": 1, "recipient_ids": ["2"]},
                {"id": "30", "type": 1, "recipient_ids": ["3"]},
            ],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let dm = |snapshot: &Snapshot, id: &str| {
            let found = snapshot.conversations.iter().find(|dm| dm.id == id);
            found.unwrap().clone()
        };
        let first = tracker.snapshot();
        let same = tracker.snapshot();
        assert!(Arc::ptr_eq(&dm(&first, "20"), &dm(&same, "20")));
        assert!(Arc::ptr_eq(&dm(&first, "30"), &dm(&same, "30")));
        assert!(Arc::ptr_eq(&first.friends, &same.friends));
        assert!(Arc::ptr_eq(&first.friend_list, &same.friend_list));
        assert!(Arc::ptr_eq(&first.friend_requests, &same.friend_requests));

        // Bob going idle changes his DM and the friends list, nothing else.
        tracker.apply(
            &Event::PresenceUpdate,
            &json!({"user": {"id": "3"}, "status": "idle", "activities": []}),
        );
        let idle = tracker.snapshot();
        assert_eq!(dm(&idle, "30").presence, Some(Presence::Idle));
        assert!(!Arc::ptr_eq(&dm(&first, "30"), &dm(&idle, "30")));
        assert!(!Arc::ptr_eq(&first.friend_list, &idle.friend_list));
        assert!(Arc::ptr_eq(&dm(&first, "20"), &dm(&idle, "20")));
        assert!(Arc::ptr_eq(&first.friends, &idle.friends));

        // A message from Ann marks her DM unread, and only hers.
        tracker.apply(
            &Event::MessageCreate,
            &json!({"id": "900", "channel_id": "20", "author": {"id": "2"}}),
        );
        let unread = tracker.snapshot();
        assert!(dm(&unread, "20").unread);
        assert!(!dm(&idle, "20").unread, "published ones don't change");
        assert!(Arc::ptr_eq(&dm(&idle, "30"), &dm(&unread, "30")));
        assert!(Arc::ptr_eq(&idle.friend_list, &unread.friend_list));

        // A DM closed is forgotten.
        tracker.apply(
            &Event::ChannelDelete,
            &json!({"id": "30", "type": 1, "recipient_ids": ["3"]}),
        );
        assert_eq!(tracker.snapshot().conversations.len(), 1);
        assert_eq!(tracker.kept.conversations.len(), 1);
    }

    #[test]
    fn snapshots_share_who_is_in_voice_until_it_or_a_name_changes() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "users": [{"id": "2", "username": "ann", "global_name": "Ann"}],
            "guilds": [{"id": "10", "properties": {"name": "Test"}, "channels": [
                {"id": "11", "name": "Lounge", "type": 2, "position": 0},
            ]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let join = |tracker: &mut Tracker, user: &str, muted: bool| {
            tracker.apply(
                &Event::VoiceStateUpdate,
                &json!({"guild_id": "10", "user_id": user, "channel_id": "11",
                        "self_mute": muted}),
            );
        };
        join(&mut tracker, "2", false);
        let first = tracker.snapshot();
        let same = tracker.snapshot();
        assert!(first.voice.same(&same.voice), "nothing changed");

        // A change to someone's voice state shows in the next snapshot.
        join(&mut tracker, "2", true);
        let muted = tracker.snapshot();
        assert!(!first.voice.same(&muted.voice));
        assert!(muted.voice["11"][0].muted);
        assert!(!first.voice["11"][0].muted, "published ones don't change");

        // So does a new server nickname.
        tracker.apply(
            &Event::GuildMemberUpdate,
            &json!({"guild_id": "10", "user": {"id": "2", "username": "ann",
                    "global_name": "Ann"}, "nick": "Annie", "roles": []}),
        );
        let renamed = tracker.snapshot();
        assert_eq!(renamed.voice["11"][0].name, "Annie");
        assert!(tracker.snapshot().voice.same(&renamed.voice));

        // Someone unknown is learned elsewhere, which changes no version:
        // their name shows all the same.
        join(&mut tracker, "3", false);
        let unknown = tracker.snapshot();
        let name = |snapshot: &Snapshot, user: &str| {
            let members = &snapshot.voice["11"];
            let member = members.iter().find(|member| member.user_id == user);
            member.unwrap().name.clone()
        };
        assert_eq!(name(&unknown, "3"), "Discord user");
        tracker
            .write_names()
            .learn_user(&json!({"id": "3", "username": "cid", "global_name": "Cid"}));
        let learned = tracker.snapshot();
        assert_eq!(name(&learned, "3"), "Cid");
        assert!(!unknown.voice.same(&learned.voice));
        assert!(tracker.snapshot().voice.same(&learned.voice));

        // Leaving empties the channel.
        for user in ["2", "3"] {
            tracker.apply(
                &Event::VoiceStateUpdate,
                &json!({"guild_id": "10", "user_id": user, "channel_id": null}),
            );
        }
        assert!(tracker.snapshot().voice.is_empty());
    }

    /// A change to a server nobody is in voice in made everyone in voice
    /// again, in a new map the core then looked through every server for.
    #[test]
    fn who_is_in_voice_stays_shared_while_other_servers_change() {
        let lounge = |id: &str, channel: &str| {
            json!({"id": id, "properties": {"name": id}, "channels": [
                {"id": channel, "name": "Lounge", "type": 2, "position": 0},
            ]})
        };
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "users": [{"id": "2", "username": "ann", "global_name": "Ann"}],
            "guilds": [lounge("10", "11"), lounge("20", "21")],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let state = json!({"guild_id": "10", "user_id": "2", "channel_id": "11"});
        tracker.apply(&Event::VoiceStateUpdate, &state);
        let first = tracker.snapshot();
        let rename = |tracker: &mut Tracker, id: &str| {
            tracker.apply(&Event::GuildUpdate, &json!({"id": id, "name": "Renamed"}));
        };
        rename(&mut tracker, "20");
        let kept = tracker.voice_kept.as_ref().unwrap();
        assert_eq!(kept.servers.len(), 1, "the other isn't held as it was");
        assert!(still_there(&kept.servers, &tracker.servers));
        assert!(tracker.snapshot().voice.same(&first.voice));
        // The same voice state again changes nothing either.
        tracker.apply(&Event::VoiceStateUpdate, &state);
        assert!(tracker.snapshot().voice.same(&first.voice));
        // A role's colour there would show: that server is looked at again.
        rename(&mut tracker, "10");
        let kept = tracker.voice_kept.as_ref().unwrap();
        assert!(!still_there(&kept.servers, &tracker.servers));
        tracker.snapshot();
        let kept = tracker.voice_kept.as_ref().unwrap();
        assert!(still_there(&kept.servers, &tracker.servers));
    }

    #[test]
    fn people_in_voice_wear_their_decorations() {
        let ready = json!({
            "user": {"id": "1", "username": "me"},
            "guilds": [{"id": "10", "properties": {"name": "Test"}, "channels": [
                {"id": "11", "name": "Lounge", "type": 2, "position": 0},
            ]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let worn = |tracker: &mut Tracker, user: &str| {
            let snapshot = tracker.snapshot();
            let member = snapshot.voice["11"]
                .iter()
                .find(|member| member.user_id == user)
                .expect("in voice");
            member.decoration.clone()
        };
        let is = |worn: Option<Arc<str>>, sku: &str| {
            worn.is_some_and(|url| url.ends_with(&format!("/{sku}/static")))
        };
        // Someone joining with their member object.
        tracker.apply(
            &Event::VoiceStateUpdate,
            &json!({"guild_id": "10", "user_id": "2", "channel_id": "11",
                    "member": {"roles": [], "user": {"id": "2", "username": "ann",
                        "avatar_decoration_data": {"asset": "a", "sku_id": "77"}}}}),
        );
        assert!(is(worn(&mut tracker, "2"), "77"), "their own");
        // The server's own goes first, put on during the call, and off.
        let update = |tracker: &mut Tracker, data: Value| {
            tracker.apply(
                &Event::GuildMemberUpdate,
                &json!({"guild_id": "10", "user": {"id": "2", "username": "ann"},
                        "roles": [], "avatar_decoration_data": data}),
            );
        };
        update(&mut tracker, json!({"asset": "b", "sku_id": "78"}));
        assert!(is(worn(&mut tracker, "2"), "78"), "the server's own first");
        update(&mut tracker, Value::Null);
        assert!(is(worn(&mut tracker, "2"), "77"));
        // One who joined unknown, learned later: no version changes then.
        tracker.apply(
            &Event::VoiceStateUpdate,
            &json!({"guild_id": "10", "user_id": "3", "channel_id": "11"}),
        );
        assert_eq!(worn(&mut tracker, "3"), None);
        tracker.write_names().learn_user(&json!({"id": "3",
            "avatar_decoration_data": {"asset": "c", "sku_id": "79"}}));
        assert!(is(worn(&mut tracker, "3"), "79"));
        // A bot wears none.
        tracker.apply(
            &Event::VoiceStateUpdate,
            &json!({"guild_id": "10", "user_id": "4", "channel_id": "11",
                    "member": {"roles": [], "user": {"id": "4", "username": "dj",
                        "bot": true, "avatar_decoration_data": null}}}),
        );
        assert_eq!(worn(&mut tracker, "4"), None);
    }

    #[test]
    fn snapshots_share_the_people_until_a_presence_or_a_name_changes() {
        let ready = json!({
            "user": {"id": "1"},
            "users": [{"id": "2", "username": "ann"}, {"id": "3", "username": "bob"}],
            "relationships": [
                {"id": "2", "type": 1},
                {"id": "3", "type": 2},
                {"id": "5", "type": 3, "since": "2026-01-01T00:00:00+00:00",
                 "user": {"id": "5", "username": "eve"}},
            ],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let first = tracker.snapshot();
        let same = tracker.snapshot();
        assert!(Arc::ptr_eq(&first.friends, &same.friends));
        assert!(Arc::ptr_eq(&first.friend_list, &same.friend_list));
        assert!(Arc::ptr_eq(&first.blocked, &same.blocked));
        assert!(Arc::ptr_eq(&first.blocked_list, &same.blocked_list));
        assert!(Arc::ptr_eq(&first.ignored, &same.ignored));
        assert!(Arc::ptr_eq(&first.friend_requests, &same.friend_requests));

        // A friend's presence shows in the next snapshot.
        tracker.apply(
            &Event::PresenceUpdate,
            &json!({"user": {"id": "2"}, "status": "dnd",
                    "activities": [{"type": 0, "name": "Chess"}]}),
        );
        let busy = tracker.snapshot();
        assert_eq!(busy.friend_list[0].presence, Some(Presence::DoNotDisturb));
        assert!(!Arc::ptr_eq(&first.friend_list, &busy.friend_list));
        assert!(Arc::ptr_eq(
            &busy.friend_list,
            &tracker.snapshot().friend_list
        ));

        // A friend added unknown, then learned elsewhere, which changes no
        // version: their name shows all the same.
        tracker.apply(&Event::RelationshipAdd, &json!({"id": "4", "type": 1}));
        let added = tracker.snapshot();
        let name = |snapshot: &Snapshot, user: &str| {
            let friend = snapshot
                .friend_list
                .iter()
                .find(|friend| friend.user_id == user);
            friend.unwrap().name.clone()
        };
        assert_eq!(name(&added, "4"), "Discord user");
        tracker
            .write_names()
            .learn_user(&json!({"id": "4", "username": "dee", "global_name": "Dee"}));
        let learned = tracker.snapshot();
        assert_eq!(name(&learned, "4"), "Dee");
        assert!(Arc::ptr_eq(
            &learned.friend_list,
            &tracker.snapshot().friend_list
        ));

        // A known person's new name shows in each list they're in.
        for (user, name) in [("3", "Bobby"), ("5", "Evie")] {
            tracker
                .write_names()
                .learn_user(&json!({"id": user, "username": "x", "global_name": name}));
        }
        let renamed = tracker.snapshot();
        assert_eq!(renamed.blocked_list[0].name, "Bobby");
        assert_eq!(renamed.friend_requests[0].name, "Evie");

        // A new username alone changes no version, and shows all the same.
        tracker
            .write_names()
            .learn_user(&json!({"id": "3", "username": "robert", "global_name": "Bobby"}));
        let blocked = tracker.snapshot().blocked_list;
        assert_eq!(blocked[0].username.as_deref(), Some("robert"));
    }

    #[test]
    fn a_voice_channels_chat_is_unread_as_a_text_channel_is() {
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "One"},
                "channels": [{"id": "11", "name": "Lounge", "type": 2, "position": 0,
                              "last_message_id": "800"}]}],
            "read_state": {"entries": [{"id": "11", "last_message_id": "700", "mention_count": 1}]},
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let marks = |tracker: &mut Tracker| {
            let snapshot = tracker.snapshot();
            let voice = snapshot.servers[0].voice_channels().next().unwrap().marks;
            (voice.unread, voice.mentions, voice.last_read)
        };
        assert_eq!(marks(&mut tracker), (true, 1, 700));
        tracker.apply(
            &Event::MessageCreate,
            &json!({"id": "900", "channel_id": "11", "guild_id": "10",
                    "author": {"id": "2"}, "mentions": [{"id": "1"}]}),
        );
        assert_eq!(marks(&mut tracker), (true, 2, 700));
        tracker.apply(
            &Event::MessageAck,
            &json!({"channel_id": "11", "message_id": "900", "mention_count": 0}),
        );
        assert_eq!(marks(&mut tracker), (false, 0, 900));
    }

    #[test]
    fn a_partial_ready_brings_the_cached_servers_up_to_date() {
        let first = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "version": "1", "data_mode": "full",
                "properties": {"name": "Server", "owner_id": "2"},
                "channels": [
                    {"id": "11", "name": "general", "type": 0, "position": 0, "last_message_id": "500"},
                    {"id": "12", "name": "news", "type": 0, "position": 1, "last_message_id": "400"},
                    {"id": "13", "name": "old", "type": 0, "position": 2},
                ],
                "roles": [{"id": "10", "name": "@everyone", "permissions": "1024", "position": 0},
                          {"id": "20", "name": "Mods", "permissions": "0", "position": 1}],
                "emojis": [{"id": "61", "name": "one"}, {"id": "62", "name": "two"}]}],
            "merged_members": [[{"user_id": "1", "roles": ["20"]}]],
            "read_state": {"entries": [{"id": "11", "last_message_id": "500"},
                                       {"id": "12", "last_message_id": "400"}],
                           "partial": false, "version": 7},
            "user_guild_settings": {"entries": [{"guild_id": "10", "muted": true}],
                                    "partial": false, "version": 3},
        });
        let (mut tracker, merged) =
            Tracker::from_ready_kept("1".into(), &first, Default::default(), &[], None).unwrap();
        assert_eq!((merged.servers, merged.partial), (1, 0));
        let earlier = tracker.snapshot().servers;
        let kept = tracker.kept_state();
        assert_eq!(kept.read_state_version, Some(7));

        // Meanwhile #news was renamed, #old deleted, #fresh made, a role and
        // an emoji added, an emoji deleted, and #general has a new message.
        let second = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "version": "2", "data_mode": "partial",
                "properties": {"name": "Renamed", "owner_id": "2"},
                "partial_updates": {
                    "channels": [
                        {"id": "12", "name": "announcements", "type": 0, "position": 1, "last_message_id": "400"},
                        {"id": "14", "name": "fresh", "type": 0, "position": 3, "last_message_id": "900"},
                    ],
                    "deleted_channel_ids": ["13"],
                    "roles": [{"id": "30", "name": "Helpers", "permissions": "0", "position": 2}],
                    "emojis": [{"id": "63", "name": "three"}],
                    "deleted_emoji_ids": ["61"],
                },
                "channel_updates": [{"id": "11", "last_message_id": "700"}]}],
            // Its member left out: the roles stay as they were.
            "merged_members": [[]],
            "read_state": {"entries": [], "partial": true, "version": 8},
            "user_guild_settings": {"entries": [], "partial": true, "version": 3},
        });
        let (mut tracker, merged) = Tracker::from_ready_kept(
            "1".into(),
            &second,
            Default::default(),
            &earlier,
            Some(kept),
        )
        .unwrap();
        assert_eq!((merged.servers, merged.partial), (1, 1));
        let snapshot = tracker.snapshot();
        let server = &snapshot.servers[0];
        assert_eq!((server.name.as_str(), server.version), ("Renamed", Some(2)));
        let names: Vec<&str> = server
            .text_channels
            .iter()
            .map(|channel| channel.name.as_str())
            .collect();
        assert_eq!(names, ["general", "announcements", "fresh"]);
        assert!(server.role_names.contains_key("30") && server.role_names.contains_key("20"));
        let emoji: Vec<&str> = server
            .emojis
            .iter()
            .map(|emoji| emoji.id.as_str())
            .collect();
        assert_eq!(emoji, ["63", "62"], "three, two");
        assert_eq!(server.marks.roles, ["20"]);
        assert!(server.marks.muted, "the settings kept");
        let marks = |id: &str| server.channel(id).unwrap().marks;
        assert!(marks("11").unread, "a newer message than the one read");
        assert_eq!(marks("11").last_read, 500, "the read state kept");
        assert!(!marks("12").unread);
        assert_eq!(tracker.kept_state().read_state_version, Some(8));

        // A partial server BACKCORD doesn't have can't be merged.
        let missing = Tracker::from_ready_kept("1".into(), &second, Default::default(), &[], None);
        assert!(missing.is_err());
    }

    #[test]
    fn deletes_discord_couldnt_say_go_once_it_lists_what_exists() {
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "Server"},
                "channels": [{"id": "11", "name": "general", "type": 0, "position": 0},
                             {"id": "12", "name": "gone", "type": 0, "position": 1}],
                "roles": [{"id": "10", "name": "@everyone", "permissions": "1024"},
                          {"id": "20", "name": "Gone", "permissions": "0"}]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let hashes = tracker.servers[0].entity_hashes();
        assert_eq!(hashes["guild_id"], "10");
        assert!(hashes["channel_ids_hash"].is_string());
        assert!(tracker.apply(
            &Event::DeletedEntityIds,
            &json!({"guild_id": "10", "channels": ["11"], "roles": ["10"]}),
        ));
        let server = &tracker.servers[0];
        assert!(server.channel("12").is_none() && server.channel("11").is_some());
        assert!(!server.roles.contains_key("20"));
    }
}
