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

mod conversations;
mod notifying;
mod own_settings;
mod people;
mod server_events;
mod voice;

use own_settings::{premium_group, premium_type, required_action};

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
    /// The servers as the session before this one published them, for the
    /// first snapshot to share those that came out equal; empty after it.
    earlier: HashMap<String, MarkedServer>,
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
    /// The server lists this session made that Discord hasn't told of yet,
    /// oldest first: its word of one before the last doesn't undo the last.
    moved_lists: Vec<settings::ServerList>,
    /// Until when they wait for it, and the list Discord last told of.
    moves_until: Option<std::time::Instant>,
    told_list: Option<settings::ServerList>,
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

    /// The channels of server `guild` whose newest message is known, by id,
    /// each with that message's snowflake.
    pub(super) fn newest_messages(&self, guild: &str) -> Vec<(String, u64)> {
        self.servers
            .iter()
            .filter(|server| server.id == guild)
            .flat_map(|server| server.text_channels.iter().chain(&server.voice_channels))
            .map(|channel| (channel.id.clone(), self.unreads.last_message(&channel.id)))
            .filter(|(_, last)| *last > 0)
            .collect()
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
            earlier: HashMap::new(),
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
            moved_lists: Vec::new(),
            moves_until: None,
            told_list: None,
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
        crate::client_theme::forget();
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

    /// Goes on with `earlier`'s own copy of each server that READY left equal
    /// in every field, and has the first snapshot share its marks where
    /// they're equal too, so the window doesn't make its rooms again.
    /// Returns how many servers were equal. After [`Self::keep_unavailable`]
    /// and [`Self::keep_thread`], which change the servers.
    pub(super) fn keep_same(&mut self, earlier: &[MarkedServer]) -> usize {
        // The rooms made under Better God Mode follow it, not the marks alone.
        if ready::god_mode_used() {
            return 0;
        }
        let known: HashMap<&str, &MarkedServer> = earlier
            .iter()
            .map(|known| (known.id.as_str(), known))
            .collect();
        let mut same = 0;
        for server in &mut self.servers {
            let Some(known) = known.get(server.id.as_str()) else {
                continue;
            };
            // Beneath Local Edits, as Discord has it.
            let before = known.server.real.as_ref().unwrap_or(&known.server);
            if before == server {
                *server = before.clone();
                same += 1;
            }
        }
        self.earlier = known
            .into_iter()
            .map(|(id, known)| (id.to_owned(), known.clone()))
            .collect();
        same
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
        // What the session before published, for the first snapshot alone.
        let mut earlier = std::mem::take(&mut self.earlier);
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
                    let listed = MarkedServer {
                        server,
                        marks: Arc::new(marks),
                    };
                    match earlier.remove(&id) {
                        // Local Edits may have changed without the server.
                        Some(known) if !edited => super::marks::as_before(listed, known),
                        _ => listed,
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

    /// Each session's snapshots name it, which tells a new one, after which
    /// what READY leaves out is asked for again, from one resumed.
    #[test]
    fn a_snapshot_names_its_session() {
        let ready = json!({"user": {"id": "1", "username": "me"}, "session_id": "one"});
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        assert_eq!(tracker.snapshot().session.as_deref(), Some("one"));
    }

    /// Channel Health reads each channel's newest message from what READY
    /// and the gateway said, one server's alone.
    #[test]
    fn a_servers_newest_messages_are_known_without_asking() {
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [
                {"id": "10", "properties": {"name": "One"}, "channels": [
                    {"id": "11", "name": "general", "type": 0, "position": 0,
                     "last_message_id": "800"},
                    {"id": "12", "name": "empty", "type": 0, "position": 1,
                     "last_message_id": null},
                    {"id": "13", "name": "Lounge", "type": 2, "position": 2,
                     "last_message_id": "700"},
                ]},
                {"id": "20", "properties": {"name": "Two"}, "channels": [
                    {"id": "21", "name": "general", "type": 0, "position": 0,
                     "last_message_id": "600"},
                ]},
            ],
        });
        let mut tracker = Tracker::from_ready("1".into(), &ready, Default::default());
        let known = |tracker: &Tracker, guild: &str| {
            let mut known = tracker.newest_messages(guild);
            known.sort();
            known
        };
        let one = |channel: &str, last: u64| (channel.to_owned(), last);
        assert_eq!(known(&tracker, "10"), [one("11", 800), one("13", 700)]);
        tracker.apply(
            &Event::MessageCreate,
            &json!({"id": "900", "channel_id": "12", "guild_id": "10", "author": {"id": "2"}}),
        );
        assert_eq!(
            known(&tracker, "10"),
            [one("11", 800), one("12", 900), one("13", 700)]
        );
        assert!(known(&tracker, "30").is_empty());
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

    /// READY made every server anew, and the window every one's rooms with
    /// them, though most were as before.
    #[test]
    fn a_ready_keeps_the_servers_it_left_as_they_were() {
        let guild = |id: &str, channel: &str| {
            json!({"id": id, "version": "1", "data_mode": "full", "member_count": 5,
                "joined_at": "2026-01-01T00:00:00+00:00",
                "properties": {"name": id, "owner_id": "2"},
                "channels": [{"id": channel, "name": "general", "type": 0, "position": 0,
                    "last_message_id": "500"}],
                "roles": [{"id": id, "name": "@everyone", "permissions": "1024", "position": 0}]})
        };
        let first = json!({
            "user": {"id": "1"},
            "guilds": [guild("10", "11"), guild("20", "21")],
            // Pending in the second: its snapshot is a copy that says so.
            "merged_members": [[{"user_id": "1", "roles": []}],
                               [{"user_id": "1", "roles": [], "pending": true}]],
            "read_state": {"entries": [{"id": "11", "last_message_id": "500"},
                                       {"id": "21", "last_message_id": "500"}],
                           "partial": false, "version": 7},
        });
        let (mut tracker, _) =
            Tracker::from_ready_kept("1".into(), &first, Default::default(), &[], None).unwrap();
        let earlier = tracker.snapshot().servers;
        let kept = tracker.kept_state();
        let pending = |servers: &[MarkedServer]| {
            let server = servers.iter().find(|server| server.id == "20");
            server.unwrap().my_pending
        };
        assert!(pending(&earlier));

        // A READY of `one` for the first server and `other` for the second,
        // each beside what a partial server always says, with `members` and
        // `reads`: the first snapshot, and how many servers were equal.
        let again = |one: Value, other: Value, members: Value, reads: Value, keep: bool| {
            let partial = |id: &str, more: Value| {
                let mut guild = json!({"id": id, "version": "1", "data_mode": "partial"});
                for (name, value) in more.as_object().unwrap() {
                    guild[name] = value.clone();
                }
                guild
            };
            let ready = json!({
                "user": {"id": "1"},
                "guilds": [partial("10", one), partial("20", other)],
                "merged_members": members,
                "read_state": {"entries": reads, "partial": true, "version": 8},
            });
            let (mut tracker, _) = Tracker::from_ready_kept(
                "1".into(),
                &ready,
                Default::default(),
                &earlier,
                Some(kept.clone()),
            )
            .unwrap();
            tracker.keep_unavailable(&earlier);
            let same = if keep { tracker.keep_same(&earlier) } else { 0 };
            let snapshot = tracker.snapshot();
            assert!(tracker.earlier.is_empty(), "held for one snapshot");
            (snapshot.servers, same)
        };
        // Whether server `id` and its marks are the ones of before.
        let shared = |servers: &[MarkedServer], id: &str| {
            let find = |servers: &[MarkedServer]| {
                let found = servers.iter().find(|server| server.id == id);
                found.unwrap().clone()
            };
            let (now, before) = (find(servers), find(&earlier));
            (
                Arc::ptr_eq(&now.server, &before.server),
                Arc::ptr_eq(&now.marks, &before.marks),
            )
        };
        let nothing = || json!({});
        let none = || json!([[], []]);

        let (servers, same) = again(nothing(), nothing(), none(), json!([]), true);
        assert_eq!(shared(&servers, "10"), (true, true));
        // Its published copy is shared, though what it's made from is new.
        assert_eq!(shared(&servers, "20"), (true, true));
        assert_eq!(same, 1);

        // Whatever READY changes shows, as without sharing.
        let role = json!({"partial_updates": {"roles": [
            {"id": "10", "name": "@everyone", "permissions": "3072", "position": 0}]}});
        for (one, both) in [
            (json!({"member_count": 6}), (false, true)),
            (json!({"version": "2"}), (false, true)),
            (json!({"premium_subscription_count": 3}), (false, true)),
            (json!({"properties": {"name": "Renamed"}}), (false, true)),
            // What the account may do there changes too.
            (role, (false, false)),
        ] {
            let (servers, same) = again(one.clone(), nothing(), none(), json!([]), true);
            assert_eq!(shared(&servers, "10"), both, "{one}");
            assert_eq!(shared(&servers, "20"), (true, true), "{one}");
            assert_eq!(same, 0, "{one}");
            let (plain, _) = again(one.clone(), nothing(), none(), json!([]), false);
            assert_eq!(servers, plain, "{one}");
        }

        // Read further elsewhere: the server is the same, its marks aren't.
        let reads = json!([{"id": "11", "last_message_id": "600"}]);
        let (servers, _) = again(nothing(), nothing(), none(), reads.clone(), true);
        assert_eq!(shared(&servers, "10"), (true, false));
        let (plain, _) = again(nothing(), nothing(), none(), reads, false);
        assert_eq!(servers, plain);

        // No longer pending: the copy that said so isn't kept.
        let members = json!([[], [{"user_id": "1", "roles": [], "pending": false}]]);
        let (servers, _) = again(nothing(), nothing(), members, json!([]), true);
        assert!(!pending(&servers));
        assert!(!shared(&servers, "20").0);
    }

    /// A server in an outage at READY shows as it was, out of reach; back at
    /// the next, it doesn't stay so.
    #[test]
    fn a_server_out_of_reach_isnt_taken_for_the_same() {
        let first = json!({
            "user": {"id": "1"},
            "guilds": [{"id": "10", "properties": {"name": "One"},
                "channels": [{"id": "11", "name": "general", "type": 0, "position": 0}]}],
        });
        let mut tracker = Tracker::from_ready("1".into(), &first, Default::default());
        let earlier = tracker.snapshot().servers;
        let outage = json!({"user": {"id": "1"}, "guilds": [{"id": "10", "unavailable": true}]});
        let mut tracker = Tracker::from_ready("1".into(), &outage, Default::default());
        tracker.keep_unavailable(&earlier);
        assert_eq!(tracker.keep_same(&earlier), 0);
        let out = tracker.snapshot().servers;
        assert!(out[0].unavailable && !earlier[0].unavailable);
        assert_eq!(out[0].text_channels.len(), 1);
        let mut tracker = Tracker::from_ready("1".into(), &first, Default::default());
        tracker.keep_unavailable(&out);
        assert_eq!(tracker.keep_same(&out), 0);
        assert!(!tracker.snapshot().servers[0].unavailable);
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
