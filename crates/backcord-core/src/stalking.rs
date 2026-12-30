//! Stalking, off unless turned on: a port of a client mod's Stalker
//! plug-in (credits in THIRD_PARTY.md), whose name it wears ironically. It tells of what the
//! people chosen (its targets, by user id) do, and can log it, from what
//! the gateway already sends this client: their status, the devices they
//! are on (desktop, mobile, web), their custom status and activities from
//! each presence ([`backcord_discord::sightings`], those a session starts
//! with as well as each PRESENCE_UPDATE); where they are in voice and how
//! (muted, deafened, camera, stream), from the voice states each snapshot
//! holds; and the messages they send, from Surveillance's gateway feed
//! ([`backcord_discord::live_watch`]). Nothing is asked of Discord for it.
//!
//! What it tells of goes to BACKCORD's notifications through
//! [`take_notices`], which the window drains. What it logs, while
//! "enableLogging" is on, are Stalker's entries, one file a day for each
//! target, `stalker-log-YYYY-MM-DD.sealed` in `@username_userid/`, under
//! the data folder's `Stalking/`, apart for each account ([`folder`]). Each
//! entry is sealed with the key the cache's files are
//! ([`backcord_discord::cache::entry_log`]); without the key none is
//! written. [`export`] writes them as Stalker's `native.ts` does, a JSON
//! array in the clear, where the person asks. Plain logs, that array in
//! `stalker-log-YYYY-MM-DD.json`, are read too, and sealed once the account
//! is known. Nothing leaves this computer.
//!
//! [`Engine`] decides, from what came and what it knew, what to tell and
//! log, as Stalker's `status.ts`, `activity.ts` and `voice.ts` do; the
//! rest of the module feeds it and keeps what it says.

use std::{
    collections::HashMap,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, Once, PoisonError, RwLock, Weak,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
};

use backcord_discord::{
    cache::entry_log::{self, LogKey},
    service::Snapshot,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::runtime::{Busy, Working};

/// How long after Discord connects a presence heard of someone with none
/// known only notes it: those a session starts with tell nothing.
pub const SETTLE_MS: u64 = 15_000;
/// The characters of a message a log's preview keeps, as Stalker's.
pub const PREVIEW: usize = 100;
/// The most log entries the page reads back.
pub const MOST_READ: usize = 2_000;
/// How a log's name starts, before its day, and how it ends: sealed, or
/// plain as Stalker's.
const LOG: &str = "stalker-log-";
const SEALED: &str = ".sealed";
const PLAIN: &str = ".json";
/// The most notices waiting for the window.
const MOST_WAITING: usize = 200;
/// The platforms a client status names, in Stalker's order.
const PLATFORMS: [&str; 5] = ["desktop", "mobile", "web", "embedded", "vr"];

/// Stalker's settings that switch, by its own names, in its order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Switch {
    StalkContext,
    NotifyCallJoin,
    NotifyCallLeave,
    NotifyOffline,
    NotifyOnline,
    NotifyDnd,
    NotifyIdle,
    NotifyGoOnline,
    EnableLogging,
    LogMessages,
    LogMessagePreview,
    LogActivities,
    NotifyActivities,
    LogCustomStatus,
    LogClientStatus,
    LogVoiceStateChanges,
}

impl Switch {
    pub const ALL: [Switch; 16] = [
        Switch::StalkContext,
        Switch::NotifyCallJoin,
        Switch::NotifyCallLeave,
        Switch::NotifyOffline,
        Switch::NotifyOnline,
        Switch::NotifyDnd,
        Switch::NotifyIdle,
        Switch::NotifyGoOnline,
        Switch::EnableLogging,
        Switch::LogMessages,
        Switch::LogMessagePreview,
        Switch::LogActivities,
        Switch::NotifyActivities,
        Switch::LogCustomStatus,
        Switch::LogClientStatus,
        Switch::LogVoiceStateChanges,
    ];

    /// Its name in Stalker's settings, which `layout.json` keeps it by.
    pub fn key(self) -> &'static str {
        match self {
            Switch::StalkContext => "stalkContext",
            Switch::NotifyCallJoin => "notifyCallJoin",
            Switch::NotifyCallLeave => "notifyCallLeave",
            Switch::NotifyOffline => "notifyOffline",
            Switch::NotifyOnline => "notifyOnline",
            Switch::NotifyDnd => "notifyDnd",
            Switch::NotifyIdle => "notifyIdle",
            Switch::NotifyGoOnline => "notifyGoOnline",
            Switch::EnableLogging => "enableLogging",
            Switch::LogMessages => "logMessages",
            Switch::LogMessagePreview => "logMessagePreview",
            Switch::LogActivities => "logActivities",
            Switch::NotifyActivities => "notifyActivities",
            Switch::LogCustomStatus => "logCustomStatus",
            Switch::LogClientStatus => "logClientStatus",
            Switch::LogVoiceStateChanges => "logVoiceStateChanges",
        }
    }

    /// Stalker's default.
    pub fn default_on(self) -> bool {
        !matches!(
            self,
            Switch::NotifyIdle
                | Switch::EnableLogging
                | Switch::LogMessages
                | Switch::NotifyActivities
        )
    }

    /// What it does, in Stalker's English words; the window translates.
    pub fn about(self) -> &'static str {
        match self {
            Switch::StalkContext => {
                "Adds an option on the user context menu that enables stalking for users."
            }
            Switch::NotifyCallJoin => "Send a notification when a user joins a voice channel.",
            Switch::NotifyCallLeave => "Send a notification when a user leaves a voice channel.",
            Switch::NotifyOffline => "Send a notification when a user goes offline.",
            Switch::NotifyOnline => "Send a notification when a user goes online.",
            Switch::NotifyDnd => "Send a notification when a user goes on Do Not Disturb.",
            Switch::NotifyIdle => "Send a notification when a user goes idle.",
            Switch::NotifyGoOnline => {
                "Send a notification when a user logs onto Discord or leaves invisible, regardless of the 4 above options."
            }
            Switch::EnableLogging => "Enable logging of stalker events to a local file.",
            Switch::LogMessages => "Log when a user sends a message in any channel.",
            Switch::LogMessagePreview => "Include message previews in local message logs.",
            Switch::LogActivities => "Log when a user starts, stops, or changes an activity.",
            Switch::NotifyActivities => "Send a notification when a user starts an activity.",
            Switch::LogCustomStatus => "Log custom status changes.",
            Switch::LogClientStatus => "Log whether a user is online from desktop, mobile, or web.",
            Switch::LogVoiceStateChanges => {
                "Log voice state changes like mute, deaf, video, and streaming."
            }
        }
    }
}

/// Stalking's settings while it's on: each switch, and the targets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    switches: [bool; Switch::ALL.len()],
    /// The people stalked, by user id, each once, in the order chosen.
    pub targets: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            switches: Switch::ALL.map(Switch::default_on),
            targets: Vec::new(),
        }
    }
}

impl Settings {
    pub fn get(&self, switch: Switch) -> bool {
        self.switches[switch as usize]
    }

    pub fn set(&mut self, switch: Switch, on: bool) {
        self.switches[switch as usize] = on;
    }

    /// Whether `user` is stalked.
    pub fn stalks(&self, user: &str) -> bool {
        self.targets.iter().any(|target| target == user)
    }

    fn logging(&self) -> bool {
        self.get(Switch::EnableLogging)
    }

    /// Whether a status change from `last` to `new` notifies, as
    /// Stalker's `shouldNotifyForTransition`.
    fn notifies(&self, last: &str, new: &str) -> bool {
        (last == "offline" && self.get(Switch::NotifyGoOnline))
            || (new == "dnd" && self.get(Switch::NotifyDnd))
            || (new == "idle" && self.get(Switch::NotifyIdle))
            || (new == "online" && self.get(Switch::NotifyOnline))
            || (new == "offline" && self.get(Switch::NotifyOffline))
    }
}

/// The user ids written in `written`, each run of digits one, each once,
/// in order: Stalker's `parseTargets`.
pub fn parse_targets(written: &str) -> Vec<String> {
    let mut targets: Vec<String> = Vec::new();
    for id in written
        .split(|c: char| !c.is_ascii_digit())
        .filter(|id| !id.is_empty())
    {
        if !targets.iter().any(|target| target == id) {
            targets.push(id.to_owned());
        }
    }
    targets
}

/// Something to tell of, as a notification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    /// Whom of, by user id, and their name.
    pub user: String,
    pub name: String,
    /// What it says, in English for the window to translate.
    pub words: String,
    /// The voice channel joined, as BACKCORD's room id, which a click
    /// opens; none opens a DM with them.
    pub room: Option<String>,
}

/// One line of a target's log, in the shape of Stalker's
/// `StalkerLogEntry`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    /// When, as JavaScript's `toISOString` writes it, in UTC.
    pub timestamp: String,
    pub user_id: String,
    pub username: String,
    /// `status_change`, `voice_join`, `message_send` and the rest.
    pub action: String,
    pub details: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guild_name: Option<String>,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub metadata: Map<String, Value>,
}

impl Entry {
    fn new(at: u64, user: &str, username: &str, action: &str, details: String) -> Self {
        Entry {
            timestamp: timestamp(at),
            user_id: user.to_owned(),
            username: username.to_owned(),
            action: action.to_owned(),
            details,
            channel_name: None,
            guild_name: None,
            metadata: Map::new(),
        }
    }

    /// Whether `words`, in lower case, are in it.
    pub fn matches(&self, words: &str) -> bool {
        let has = |text: &str| text.to_lowercase().contains(words);
        words.is_empty()
            || has(&self.username)
            || has(&self.details)
            || has(&self.action)
            || self.channel_name.as_deref().is_some_and(has)
            || self.guild_name.as_deref().is_some_and(has)
            || self.user_id == words
    }
}

/// `at`, in Unix milliseconds, as JavaScript's `toISOString` writes it.
pub fn timestamp(at: u64) -> String {
    chrono::DateTime::from_timestamp_millis(i64::try_from(at).unwrap_or(i64::MAX))
        .unwrap_or_default()
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// What the engine says: what to tell of and what to log.
#[derive(Debug, Default, PartialEq)]
pub struct Out {
    pub notices: Vec<Notice>,
    pub logs: Vec<Entry>,
}

/// An activity as Stalker's `ActivitySnapshot`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Activity {
    key: String,
    kind: u64,
    name: String,
    details: Option<String>,
    state: Option<String>,
    application: Option<String>,
    platform: Option<String>,
}

impl Activity {
    fn of(data: &Value) -> Self {
        let text = |key: &str| {
            data[key]
                .as_str()
                .filter(|text| !text.is_empty())
                .map(str::to_owned)
        };
        let kind = data["type"].as_u64().unwrap_or(0);
        let name = text("name").unwrap_or_default();
        let application = text("application_id");
        let platform = text("platform");
        Activity {
            key: format!(
                "{kind}:{}:{name}:{}",
                application.as_deref().unwrap_or_default(),
                platform.as_deref().unwrap_or_default()
            ),
            kind,
            details: text("details"),
            state: text("state"),
            name,
            application,
            platform,
        }
    }

    /// As Stalker's `formatActivity`: "playing Chess: Ranked (Turn 3)".
    fn words(&self) -> String {
        let verb = match self.kind {
            1 => "streaming",
            2 => "listening to",
            3 => "watching",
            5 => "competing in",
            6 => "hanging out in",
            _ => "playing",
        };
        let details = self
            .details
            .as_ref()
            .map(|details| format!(": {details}"))
            .unwrap_or_default();
        let state = self
            .state
            .as_ref()
            .map(|state| format!(" ({state})"))
            .unwrap_or_default();
        format!("{verb} {}{details}{state}", self.name)
    }

    fn metadata(&self) -> Map<String, Value> {
        let mut metadata = Map::new();
        metadata.insert("activityType".into(), json!(self.kind));
        metadata.insert("applicationId".into(), json!(self.application));
        metadata.insert("platform".into(), json!(self.platform));
        metadata
    }
}

/// What a presence says of someone, as Stalker reads Discord's stores.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Presence {
    /// `online`, `idle`, `dnd` or `offline`; invisible shows offline.
    pub status: String,
    /// The devices they're on, as `desktop:online, mobile:idle`.
    pub client: String,
    /// Their custom status, its emoji first.
    pub custom: String,
    activities: Vec<Activity>,
}

impl Presence {
    fn offline() -> Self {
        Presence {
            status: "offline".into(),
            ..Presence::default()
        }
    }

    /// What `data`, a presence as the gateway sends it, says.
    pub fn of(data: &Value) -> Self {
        let status = match data["status"].as_str().unwrap_or_default() {
            "invisible" => "offline",
            status => status,
        };
        let client = PLATFORMS
            .iter()
            .filter_map(|platform| {
                data["client_status"][*platform]
                    .as_str()
                    .filter(|status| !status.is_empty())
                    .map(|status| format!("{platform}:{status}"))
            })
            .collect::<Vec<_>>()
            .join(", ");
        let all = data["activities"].as_array().map_or(&[][..], Vec::as_slice);
        let custom = all
            .iter()
            .find(|activity| activity["type"].as_u64() == Some(4))
            .map(|activity| {
                let emoji = activity["emoji"]["name"].as_str();
                let words = activity["state"].as_str().or(activity["name"].as_str());
                [emoji, words]
                    .into_iter()
                    .flatten()
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .unwrap_or_default();
        let mut activities: Vec<Activity> = Vec::new();
        for activity in all
            .iter()
            .filter(|activity| activity["type"].as_u64() != Some(4))
            .map(Activity::of)
        {
            match activities.iter_mut().find(|each| each.key == activity.key) {
                Some(each) => *each = activity,
                None => activities.push(activity),
            }
        }
        Presence {
            status: status.to_owned(),
            client,
            custom,
            activities,
        }
    }
}

/// Where a target is in voice, and how, as Stalker's `VoiceStateData`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Voice {
    pub channel_id: String,
    /// The channel as BACKCORD's room id, which a notice opens.
    pub room: String,
    /// The channel's and its server's names; no server for a DM call.
    pub channel: String,
    pub guild: Option<String>,
    pub guild_id: Option<String>,
    /// The others in the channel: user id and name.
    pub others: Vec<(String, String)>,
    pub mute: bool,
    pub deaf: bool,
    pub self_mute: bool,
    pub self_deaf: bool,
    pub self_video: bool,
    pub self_stream: bool,
    pub suppress: bool,
}

impl Voice {
    /// The channel as Stalker names it: `Lounge from Test` in a server.
    fn place(&self) -> String {
        let channel = if self.channel.is_empty() {
            "Unknown channel"
        } else {
            &self.channel
        };
        match (&self.guild, &self.guild_id) {
            (Some(guild), _) => format!("{channel} from {guild}"),
            (None, Some(_)) => format!("{channel} from Unknown server"),
            (None, None) => channel.to_owned(),
        }
    }

    /// The same state, whoever else is there.
    fn same(&self, other: &Voice) -> bool {
        self.channel_id == other.channel_id && self.flags() == other.flags()
    }

    fn flags(&self) -> [bool; 7] {
        [
            self.mute,
            self.deaf,
            self.self_mute,
            self.self_deaf,
            self.self_video,
            self.self_stream,
            self.suppress,
        ]
    }

    /// What changed from `before`, in Stalker's words.
    fn changes(&self, before: &Voice) -> Vec<&'static str> {
        const LABELS: [(&str, &str); 7] = [
            ("Server muted", "Server unmuted"),
            ("Server deafened", "Server undeafened"),
            ("Muted", "Unmuted"),
            ("Deafened", "Undeafened"),
            ("Enabled video", "Disabled video"),
            ("Started streaming", "Stopped streaming"),
            ("Suppressed by stage", "Unsuppressed by stage"),
        ];
        let (was, now) = (before.flags(), self.flags());
        LABELS
            .iter()
            .enumerate()
            .filter(|(index, _)| was[*index] != now[*index])
            .map(|(index, (on, off))| if now[index] { *on } else { *off })
            .collect()
    }

    /// Who else is in voice there, as Stalker lists them.
    fn people(&self) -> String {
        if self.others.is_empty() {
            return "No one else".to_owned();
        }
        self.others
            .iter()
            .map(|(id, name)| format!("@{name} | {id}"))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// What Stalking knew of its targets, and what it makes of what comes.
#[derive(Debug, Default)]
pub struct Engine {
    /// Each target's presence as last heard; none for one known online
    /// whose next presence only notes it.
    presences: HashMap<String, Option<Presence>>,
    /// Where each target is in voice; none before the first snapshot.
    voice: Option<HashMap<String, Voice>>,
    /// Since when Discord is connected, in Unix milliseconds.
    online_since: Option<u64>,
}

impl Engine {
    /// Discord is connected, or not, at `at`.
    pub fn connected(&mut self, online: bool, at: u64) {
        if !online {
            self.online_since = None;
        } else if self.online_since.is_none() {
            self.online_since = Some(at);
        }
    }

    fn settled(&self, at: u64) -> bool {
        self.online_since
            .is_some_and(|since| at.saturating_sub(since) >= SETTLE_MS)
    }

    /// `user` is known to be online already: their next presence is only
    /// noted, as Stalker's start reads the stores without telling.
    pub fn known_online(&mut self, user: &str) {
        self.presences.entry(user.to_owned()).or_insert(None);
    }

    /// Whether a presence of `user` was heard.
    pub fn knows(&self, user: &str) -> bool {
        self.presences.contains_key(user)
    }

    /// Notes where targets just added already are in voice, so the next
    /// snapshot doesn't tell of them joining.
    pub fn already_in_voice(&mut self, now: HashMap<String, Voice>) {
        if let Some(voice) = &mut self.voice {
            voice.extend(now);
        }
    }

    /// Forgets whoever isn't among `targets`.
    pub fn keep_only(&mut self, targets: &[String]) {
        self.presences.retain(|user, _| targets.contains(user));
        if let Some(voice) = &mut self.voice {
            voice.retain(|user, _| targets.contains(user));
        }
    }

    /// A presence of `user`, named `name`, heard at `at`: status changes
    /// as Stalker's `status.ts`, and activities, custom status and devices
    /// as its `activity.ts`. The first heard of someone only notes it
    /// while Discord settles; after, someone not heard of was offline.
    pub fn presence(
        &mut self,
        settings: &Settings,
        user: &str,
        name: &str,
        data: &Value,
        at: u64,
    ) -> Out {
        let mut out = Out::default();
        if !settings.stalks(user) {
            return out;
        }
        let mut now = Presence::of(data);
        let before = match self.presences.get(user) {
            Some(Some(before)) => before.clone(),
            None if self.settled(at) => Presence::offline(),
            _ => {
                if now.status.is_empty() {
                    now.status = "offline".into();
                }
                self.presences.insert(user.to_owned(), Some(now));
                return out;
            }
        };
        if now.status.is_empty() {
            now.status.clone_from(&before.status);
        }
        let logging = settings.logging();
        if now.status != before.status {
            if settings.notifies(&before.status, &now.status) {
                let status = if now.status == "dnd" {
                    "in dnd"
                } else {
                    now.status.as_str()
                };
                out.notices.push(Notice {
                    user: user.to_owned(),
                    name: name.to_owned(),
                    words: format!("{name} is now {status}"),
                    room: None,
                });
            }
            if logging {
                out.logs.push(Entry::new(
                    at,
                    user,
                    name,
                    "status_change",
                    format!("Status changed from {} to {}.", before.status, now.status),
                ));
            }
        }
        let log_activities = logging && settings.get(Switch::LogActivities);
        if log_activities || settings.get(Switch::NotifyActivities) {
            Self::activities(settings, user, name, &before, &now, at, &mut out);
        }
        if logging && settings.get(Switch::LogCustomStatus) && before.custom != now.custom {
            let details = if now.custom.is_empty() {
                format!("Cleared custom status: {}.", before.custom)
            } else {
                let was = if before.custom.is_empty() {
                    "empty"
                } else {
                    &before.custom
                };
                format!("Custom status changed from {was} to {}.", now.custom)
            };
            let mut entry = Entry::new(at, user, name, "custom_status_change", details);
            entry
                .metadata
                .insert("hadPreviousStatus".into(), json!(!before.custom.is_empty()));
            entry
                .metadata
                .insert("hasCurrentStatus".into(), json!(!now.custom.is_empty()));
            out.logs.push(entry);
        }
        if logging && settings.get(Switch::LogClientStatus) && before.client != now.client {
            let or_offline = |client: &str| {
                if client.is_empty() {
                    "offline".to_owned()
                } else {
                    client.to_owned()
                }
            };
            out.logs.push(Entry::new(
                at,
                user,
                name,
                "client_status_change",
                format!(
                    "Client status changed from {} to {}.",
                    or_offline(&before.client),
                    or_offline(&now.client)
                ),
            ));
        }
        self.presences.insert(user.to_owned(), Some(now));
        out
    }

    /// Activities started, changed and stopped, as `handleActivities`.
    fn activities(
        settings: &Settings,
        user: &str,
        name: &str,
        before: &Presence,
        now: &Presence,
        at: u64,
        out: &mut Out,
    ) {
        let logging = settings.logging() && settings.get(Switch::LogActivities);
        let log = |activity: &Activity, action: &str, details: String| {
            let mut entry = Entry::new(at, user, name, action, details);
            entry.metadata = activity.metadata();
            entry
        };
        for activity in &now.activities {
            let Some(was) = before.activities.iter().find(|was| was.key == activity.key) else {
                if logging {
                    out.logs.push(log(
                        activity,
                        "activity_start",
                        format!("Started {}.", activity.words()),
                    ));
                }
                if settings.get(Switch::NotifyActivities) {
                    out.notices.push(Notice {
                        user: user.to_owned(),
                        name: name.to_owned(),
                        words: format!("{name} started {}", activity.words()),
                        room: None,
                    });
                }
                continue;
            };
            if logging && (was.details != activity.details || was.state != activity.state) {
                out.logs.push(log(
                    activity,
                    "activity_update",
                    format!(
                        "Changed activity from {} to {}.",
                        was.words(),
                        activity.words()
                    ),
                ));
            }
        }
        if !logging {
            return;
        }
        for was in &before.activities {
            if !now
                .activities
                .iter()
                .any(|activity| activity.key == was.key)
            {
                out.logs.push(log(
                    was,
                    "activity_stop",
                    format!("Stopped {}.", was.words()),
                ));
            }
        }
    }

    /// Where the targets are in voice at `at`, `names` naming them, as
    /// Stalker's `voice.ts`: joining, moving and leaving tell and log;
    /// mute, deafen, camera, stream and stage changes log. The first
    /// snapshot only notes where they are.
    pub fn voice(
        &mut self,
        settings: &Settings,
        now: HashMap<String, Voice>,
        names: &dyn Fn(&str) -> String,
        at: u64,
    ) -> Out {
        let mut out = Out::default();
        let Some(before) = self.voice.replace(now.clone()) else {
            return out;
        };
        let logging = settings.logging();
        let log = |user: &str, name: &str, action: &str, details: String, voice: &Voice| {
            let mut entry = Entry::new(
                at,
                user,
                name,
                action,
                format!("{details} People in voice: {}.", voice.people()),
            );
            entry.channel_name = Some(voice.channel.clone()).filter(|name| !name.is_empty());
            entry.guild_name.clone_from(&voice.guild);
            entry
                .metadata
                .insert("channelId".into(), json!(voice.channel_id));
            entry
                .metadata
                .insert("guildId".into(), json!(voice.guild_id));
            entry
        };
        for user in &settings.targets {
            let (now, was) = (now.get(user), before.get(user));
            if let (Some(now), Some(was)) = (now, was)
                && now.same(was)
            {
                continue;
            }
            let name = names(user);
            match (now, was) {
                (Some(now), was) if was.is_none_or(|was| was.channel_id != now.channel_id) => {
                    let place = now.place();
                    if settings.get(Switch::NotifyCallJoin) {
                        out.notices.push(Notice {
                            user: user.clone(),
                            name: name.clone(),
                            words: format!("{name} joined VC: {place}"),
                            room: Some(now.room.clone()).filter(|room| !room.is_empty()),
                        });
                    }
                    if logging {
                        out.logs.push(match was {
                            None => log(
                                user,
                                &name,
                                "voice_join",
                                format!("Joined voice channel: {place}."),
                                now,
                            ),
                            Some(was) => log(
                                user,
                                &name,
                                "voice_update",
                                format!("Moved from {} to {place}.", was.place()),
                                now,
                            ),
                        });
                    }
                }
                (None, Some(was)) => {
                    let place = was.place();
                    if settings.get(Switch::NotifyCallLeave) {
                        out.notices.push(Notice {
                            user: user.clone(),
                            name: name.clone(),
                            words: format!("{name} left VC: {place}"),
                            room: None,
                        });
                    }
                    if logging {
                        out.logs.push(log(
                            user,
                            &name,
                            "voice_leave",
                            format!("Left voice channel: {place}."),
                            was,
                        ));
                    }
                }
                (Some(now), Some(was)) => {
                    let changes = now.changes(was);
                    if logging && settings.get(Switch::LogVoiceStateChanges) && !changes.is_empty()
                    {
                        out.logs.push(log(
                            user,
                            &name,
                            "voice_update",
                            format!(
                                "Voice state changed in {}: {}.",
                                now.place(),
                                changes.join(", ")
                            ),
                            now,
                        ));
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// A MESSAGE_CREATE, at `at`, its channel and server named by
    /// `place`: logged for a target while messages are, as Stalker's
    /// `logMessage`, its first [`PREVIEW`] characters with it while
    /// previews are.
    pub fn message(
        &self,
        settings: &Settings,
        data: &Value,
        place: (Option<String>, Option<String>),
        at: u64,
    ) -> Out {
        let mut out = Out::default();
        let user = data["author"]["id"].as_str().unwrap_or_default();
        if !settings.stalks(user) || !settings.logging() || !settings.get(Switch::LogMessages) {
            return out;
        }
        let content = data["content"].as_str().unwrap_or_default();
        let preview: String = if settings.get(Switch::LogMessagePreview) {
            content.chars().take(PREVIEW).collect()
        } else {
            String::new()
        };
        let details = if preview.is_empty() {
            "Sent a message.".to_owned()
        } else {
            let more = if content.chars().count() > PREVIEW {
                "..."
            } else {
                ""
            };
            format!("Sent message: {preview}{more}")
        };
        let username = data["author"]["username"]
            .as_str()
            .filter(|name| !name.is_empty())
            .unwrap_or(user);
        let mut entry = Entry::new(at, user, username, "message_send", details);
        (entry.channel_name, entry.guild_name) = place;
        let guild = data["guild_id"].as_str();
        entry
            .metadata
            .insert("channelId".into(), json!(data["channel_id"].as_str()));
        entry.metadata.insert("guildId".into(), json!(guild));
        entry
            .metadata
            .insert("messageId".into(), json!(data["id"].as_str()));
        entry
            .metadata
            .insert("hasContent".into(), json!(!content.is_empty()));
        out.logs.push(entry);
        out
    }
}

/// Where each of `users` is in voice, as `snapshot` says.
pub fn voices(snapshot: &Snapshot, users: &[String]) -> HashMap<String, Voice> {
    let mut found = HashMap::new();
    for (channel, members) in &snapshot.voice {
        for member in members
            .iter()
            .filter(|member| users.contains(&member.user_id))
        {
            let server = snapshot.servers.iter().find_map(|marked| {
                let server = &marked.server;
                server
                    .voice_channels
                    .iter()
                    .find(|each| each.id == *channel)
                    .map(|each| (server.id.clone(), server.name.clone(), each.name.clone()))
            });
            let (guild_id, guild, name) = match server {
                Some((id, guild, name)) => (Some(id), Some(guild), name),
                None => {
                    let call = snapshot
                        .conversations
                        .iter()
                        .find(|dm| dm.id == *channel)
                        .map(|dm| dm.name.clone())
                        .unwrap_or_default();
                    (None, None, call)
                }
            };
            let room = crate::discord::room_id(
                guild_id.as_deref().unwrap_or(crate::discord::DM_GUILD),
                channel,
            );
            found.insert(
                member.user_id.clone(),
                Voice {
                    channel_id: channel.clone(),
                    room,
                    channel: name,
                    guild: guild.filter(|guild| !guild.is_empty()),
                    guild_id,
                    others: members
                        .iter()
                        .filter(|other| other.user_id != member.user_id)
                        .map(|other| (other.user_id.clone(), other.name.clone()))
                        .collect(),
                    mute: member.server_muted,
                    deaf: member.server_deafened,
                    self_mute: member.muted && !member.server_muted,
                    self_deaf: member.deafened && !member.server_deafened,
                    self_video: member.video,
                    self_stream: member.streaming,
                    suppress: member.suppressed,
                },
            );
        }
    }
    found
}

/// The names of a message's channel and server, as `snapshot` knows them.
fn place_of(snapshot: Option<&Snapshot>, data: &Value) -> (Option<String>, Option<String>) {
    let Some(snapshot) = snapshot else {
        return (None, None);
    };
    let channel = data["channel_id"].as_str().unwrap_or_default();
    if let Some(guild) = data["guild_id"].as_str()
        && let Some(marked) = snapshot
            .servers
            .iter()
            .find(|marked| marked.server.id == guild)
    {
        let server = &marked.server;
        let name = server
            .text_channels
            .iter()
            .chain(&server.voice_channels)
            .chain(&server.threads)
            .find(|each| each.id == channel)
            .map(|each| each.name.clone());
        return (name, Some(server.name.clone()));
    }
    let name = snapshot
        .conversations
        .iter()
        .find(|dm| dm.id == channel)
        .map(|dm| dm.name.clone());
    (name, None)
}

/// A file or folder name with Stalker's forbidden characters swapped for
/// `_`, as its `sanitizeUsername`.
pub fn sanitize(name: &str) -> String {
    name.chars()
        .map(|c| {
            if matches!(
                c,
                '/' | '\\' | '?' | '*' | '|' | '<' | '>' | ':' | '"' | '\''
            ) || c.is_control()
            {
                '_'
            } else {
                c
            }
        })
        .collect()
}

/// The folder of `entry`'s target under `folder`, and its day's file.
pub fn file_of(folder: &Path, entry: &Entry) -> PathBuf {
    let day = entry.timestamp.get(..10).unwrap_or("unknown");
    folder
        .join(format!(
            "@{}_{}",
            sanitize(&entry.username),
            sanitize(&entry.user_id)
        ))
        .join(format!("{LOG}{day}{SEALED}"))
}

/// Appends `entry`, sealed with `key`, to its target's file of the day under
/// `folder`: after what's there, which isn't written again.
pub fn append(folder: &Path, key: &LogKey, entry: &Entry) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind};
    if entry.user_id.is_empty() || !entry.user_id.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(Error::new(ErrorKind::InvalidInput, "invalid user id"));
    }
    entry_log::append(&file_of(folder, entry), key, &serde_json::to_vec(entry)?)
}

/// One of the files logged under an account's folder.
struct LogFile {
    /// Its day, as its name says.
    day: String,
    path: PathBuf,
    /// Whether its entries are sealed; a JSON array otherwise.
    sealed: bool,
}

/// The logs under `folder`, in no order.
fn log_files(folder: &Path) -> Vec<LogFile> {
    let mut files = Vec::new();
    for target in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        if !target.file_name().to_string_lossy().starts_with('@') {
            continue;
        }
        for file in std::fs::read_dir(target.path())
            .into_iter()
            .flatten()
            .flatten()
        {
            let name = file.file_name().to_string_lossy().into_owned();
            let Some(rest) = name.strip_prefix(LOG) else {
                continue;
            };
            let (day, sealed) = if let Some(day) = rest.strip_suffix(PLAIN) {
                (day, false)
            } else if rest.ends_with(SEALED) {
                // The day alone: a number may follow it.
                (rest.get(..10).unwrap_or(rest), true)
            } else {
                continue;
            };
            files.push(LogFile {
                day: day.to_owned(),
                path: file.path(),
                sealed,
            });
        }
    }
    files
}

/// The entries of `file`, each as JSON, and whether all of it was read: not
/// a sealed one without its key, nor what follows an entry that's damaged. A
/// plain one that's sealed beside already gives none, as they're there.
fn entries_in(file: &LogFile, key: Option<&LogKey>) -> (Vec<Vec<u8>>, bool) {
    if file.sealed {
        let mut entries = Vec::new();
        let whole = key.is_some_and(|key| {
            entry_log::read(&file.path, key, |entry| entries.push(entry.to_vec())).unwrap_or(false)
        });
        return (entries, whole);
    }
    match entry_log::plain(&file.path) {
        Ok(entries)
            if key.is_some_and(|key| entry_log::is_sealed_already(&file.path, key, &entries)) =>
        {
            (Vec::new(), true)
        }
        Ok(entries) => (entries, true),
        // Sealed and gone since it was listed: its sealed one has them.
        Err(error) => (Vec::new(), error.kind() == std::io::ErrorKind::NotFound),
    }
}

/// The entries logged under `folder`, the newest first: the newest days'
/// files read first, until at least `most` are, then the newest `most`.
/// Without the key, only those in the clear.
pub fn read_logs(folder: &Path, key: Option<&LogKey>, most: usize) -> Vec<Entry> {
    let mut files = log_files(folder);
    files.sort_by(|a, b| b.day.cmp(&a.day));
    let mut entries: Vec<Entry> = Vec::new();
    let mut last_day: Option<String> = None;
    for file in files {
        if entries.len() >= most && last_day.as_ref() != Some(&file.day) {
            break;
        }
        entries.extend(
            entries_in(&file, key)
                .0
                .iter()
                .filter_map(|entry| serde_json::from_slice::<Entry>(entry).ok()),
        );
        last_day = Some(file.day);
    }
    entries.sort_by(|a, b| b.timestamp.cmp(&a.timestamp));
    entries.truncate(most);
    entries
}

/// Seals the plain logs under `root`, every account's: those from before
/// BACKCORD sealed them. One that can't be stays as it is, and is read all
/// the same; how many were sealed.
fn seal_plain_logs(root: &Path, key: &LogKey) -> usize {
    let mut sealed = 0;
    for account in std::fs::read_dir(root).into_iter().flatten().flatten() {
        for file in log_files(&account.path()) {
            if file.sealed {
                continue;
            }
            match entry_log::seal_plain(&file.path, key) {
                Ok(()) => sealed += 1,
                Err(error) => {
                    tracing::warn!(%error, "could not seal a Stalking log; it stays as it is");
                }
            }
        }
    }
    sealed
}

/// What [`export`] wrote.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Exported {
    pub entries: usize,
    /// The files that couldn't be read whole: what they lack isn't in it.
    pub missed: usize,
}

/// Writes every entry logged under `folder` to `to` in the clear, as one JSON
/// array in the shape of Stalker's logs, the oldest first. A day is held at a
/// time, and `to` is only replaced once all is written.
///
/// # Errors
///
/// When it can't be written; what was at `to` stays then.
pub fn export(folder: &Path, key: Option<&LogKey>, to: &Path) -> std::io::Result<Exported> {
    #[derive(Deserialize)]
    struct At {
        #[serde(default)]
        timestamp: String,
    }
    let mut files = log_files(folder);
    files.sort_by(|a, b| a.day.cmp(&b.day));
    let parent = to.parent().unwrap_or(Path::new("."));
    let mut out = std::io::BufWriter::new(tempfile::NamedTempFile::new_in(parent)?);
    let mut done = Exported {
        entries: 0,
        missed: 0,
    };
    out.write_all(b"[")?;
    for day in files.chunk_by(|a, b| a.day == b.day) {
        let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
        for file in day {
            let (mut found, mut whole) = entries_in(file, key);
            if !whole && key.is_some() {
                // One was being added, perhaps.
                std::thread::sleep(std::time::Duration::from_millis(50));
                (found, whole) = entries_in(file, key);
            }
            done.missed += usize::from(!whole);
            entries.extend(found.into_iter().map(|entry| {
                let at = serde_json::from_slice::<At>(&entry).map(|at| at.timestamp);
                (at.unwrap_or_default(), entry)
            }));
        }
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        for (_, entry) in entries {
            out.write_all(if done.entries == 0 { b"\n" } else { b",\n" })?;
            out.write_all(&entry)?;
            done.entries += 1;
        }
    }
    out.write_all(b"\n]\n")?;
    let file = out
        .into_inner()
        .map_err(std::io::IntoInnerError::into_error)?;
    file.persist(to).map_err(|error| error.error)?;
    Ok(done)
}

/// Stalking's settings while it's on.
static SETTINGS: RwLock<Option<Arc<Settings>>> = RwLock::new(None);
static ENGINE: Mutex<Option<Engine>> = Mutex::new(None);
/// What waits to be told, oldest first.
static NOTICES: Mutex<Vec<Notice>> = Mutex::new(Vec::new());
/// Wakes the window as some join [`NOTICES`].
static WAKE_NOTICES: tokio::sync::Notify = tokio::sync::Notify::const_new();
/// The last snapshot taken in, while the core holds it: names, places,
/// and where the targets are in voice as they're chosen.
static LAST: Mutex<Option<Weak<Snapshot>>> = Mutex::new(None);
/// The account whose logs are written, by user id.
static ME: Mutex<Option<String>> = Mutex::new(None);
/// Counts the entries written, so the page reads the logs again only then.
static VERSION: AtomicU64 = AtomicU64::new(0);
/// The entries waiting for the writer, for [`flush`].
static ENTRIES: Busy = Busy::new();
/// The writer's line, started with the first entry.
static WRITER: Mutex<Option<mpsc::Sender<(PathBuf, Entry, Working)>>> = Mutex::new(None);

/// Waits as BACKCORD ends for the log entries on their way to the disk, a
/// second at most: the writer's thread would end with it.
pub fn flush() {
    if !ENTRIES.wait(std::time::Duration::from_secs(1)) {
        tracing::warn!("Stalking's last log entries took too long to write");
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Stalking's settings, while it's on.
pub fn settings() -> Option<Arc<Settings>> {
    SETTINGS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// Whether it's on.
pub fn on() -> bool {
    settings().is_some()
}

/// Turns it on with `settings`, or off with none, as the window's
/// switches say. It hears presences and messages only while it stalks
/// someone; off, it forgets what it knew of them.
pub fn set(settings: Option<Settings>) {
    let listens = settings
        .as_ref()
        .is_some_and(|settings| !settings.targets.is_empty());
    let last = lock(&LAST).as_ref().and_then(Weak::upgrade);
    {
        let stalked = self::settings();
        let mut engine = lock(&ENGINE);
        match &settings {
            None => *engine = None,
            Some(settings) => {
                let engine = engine.get_or_insert_with(Engine::default);
                engine.keep_only(&settings.targets);
                // Someone added while already in voice didn't just join.
                let added: Vec<String> = settings
                    .targets
                    .iter()
                    .filter(|target| !stalked.as_ref().is_some_and(|was| was.stalks(target)))
                    .cloned()
                    .collect();
                if let Some(snapshot) = &last
                    && !added.is_empty()
                {
                    engine.already_in_voice(voices(snapshot, &added));
                }
                for target in &settings.targets {
                    if !engine.knows(target)
                        && backcord_discord::sightings::online(target) == Some(true)
                    {
                        engine.known_online(target);
                    }
                }
            }
        }
    }
    *SETTINGS.write().unwrap_or_else(PoisonError::into_inner) = settings.map(Arc::new);
    backcord_discord::sightings::hear("stalking", listens.then_some(saw as fn(&str, &Value)));
    backcord_discord::live_watch::on_event(listens.then_some(heard as fn(&str, &Value)));
    if let Some(snapshot) = last {
        take_in(&snapshot);
    }
}

/// Takes in a Discord snapshot: whether Discord is connected, whose
/// account it is, and where the targets are in voice.
pub fn observe(snapshot: &Arc<Snapshot>) {
    *lock(&LAST) = Some(Arc::downgrade(snapshot));
    if let Some(me) = snapshot.user_id.as_deref() {
        let mut known = lock(&ME);
        if known.as_deref() != Some(me) {
            let before = known.replace(me.to_owned());
            drop(known);
            seal_before();
            // What another account saw isn't compared with this one's.
            if before.is_some()
                && let Some(engine) = lock(&ENGINE).as_mut()
            {
                *engine = Engine::default();
            }
        }
    }
    take_in(snapshot);
}

/// Seals the plain logs kept from before, on a thread of its own; without
/// the key they stay as they are.
fn seal_before() {
    let Some(root) = backcord_discord::cache::stalking_folder().filter(|root| root.is_dir()) else {
        return;
    };
    backcord_discord::threads::on_its_own("backcord-stalk-seal", move || {
        if let Some(key) = LogKey::kept()
            && seal_plain_logs(&root, &key) > 0
        {
            VERSION.fetch_add(1, Ordering::Relaxed);
        }
    });
}

fn take_in(snapshot: &Snapshot) {
    let Some(settings) = settings() else {
        return;
    };
    let now = crate::clock::now_ms();
    let online = snapshot.status == backcord_discord::service::Status::Online;
    let out = {
        let mut engine = lock(&ENGINE);
        let Some(engine) = engine.as_mut() else {
            return;
        };
        engine.connected(online, now);
        if !online {
            return;
        }
        let names = |user: &str| name_in(Some(snapshot), user, None);
        engine.voice(&settings, voices(snapshot, &settings.targets), &names, now)
    };
    keep(out);
}

/// `user`'s username, as `snapshot` or `given` names them, else their id.
fn name_in(snapshot: Option<&Snapshot>, user: &str, given: Option<&str>) -> String {
    if let Some(snapshot) = snapshot {
        let names = snapshot.names.read();
        if let Some(name) = names.username(user).or_else(|| names.user_name(user)) {
            return name.to_owned();
        }
    }
    given
        .filter(|name| !name.is_empty())
        .unwrap_or(user)
        .to_owned()
}

/// A presence the gateway sent, of `user`, while someone is stalked.
pub fn saw(user: &str, data: &Value) {
    let Some(settings) = settings() else {
        return;
    };
    if !settings.stalks(user) {
        return;
    }
    let last = lock(&LAST).as_ref().and_then(Weak::upgrade);
    let name = name_in(last.as_deref(), user, data["user"]["username"].as_str());
    let now = crate::clock::now_ms();
    let out = {
        let mut engine = lock(&ENGINE);
        let Some(engine) = engine.as_mut() else {
            return;
        };
        engine.presence(&settings, user, &name, data, now)
    };
    keep(out);
}

/// A gateway event as it came, while someone is stalked: their messages.
fn heard(name: &str, data: &Value) {
    if name != "MESSAGE_CREATE" {
        return;
    }
    let Some(settings) = settings() else {
        return;
    };
    let last = lock(&LAST).as_ref().and_then(Weak::upgrade);
    let place = if settings.stalks(data["author"]["id"].as_str().unwrap_or_default()) {
        place_of(last.as_deref(), data)
    } else {
        (None, None)
    };
    let out = Engine::default().message(&settings, data, place, crate::clock::now_ms());
    keep(out);
}

/// Keeps what the engine said: its notices for the window, its entries
/// for the writer.
fn keep(out: Out) {
    if !out.notices.is_empty() {
        let mut notices = lock(&NOTICES);
        notices.extend(out.notices);
        let over = notices.len().saturating_sub(MOST_WAITING);
        notices.drain(..over);
        drop(notices);
        WAKE_NOTICES.notify_one();
    }
    if out.logs.is_empty() {
        return;
    }
    let Some(folder) = folder() else {
        return;
    };
    let mut writer = lock(&WRITER);
    let sender = writer.get_or_insert_with(|| {
        let (sender, written) = mpsc::channel::<(PathBuf, Entry, Working)>();
        backcord_discord::threads::on_its_own("backcord-stalk-log", move || {
            static NO_KEY: Once = Once::new();
            // Each counts as written once its turn here ends.
            for (folder, entry, _writing) in written {
                // Never in the clear instead.
                let Some(key) = LogKey::kept() else {
                    NO_KEY.call_once(|| {
                        tracing::warn!("no key to seal Stalking's logs with; none is written");
                    });
                    continue;
                };
                if let Err(error) = append(&folder, &key, &entry) {
                    tracing::warn!(%error, "could not write a Stalking log entry");
                }
                VERSION.fetch_add(1, Ordering::Relaxed);
            }
        });
        sender
    });
    for entry in out.logs {
        let _ = sender.send((folder.clone(), entry, ENTRIES.begin()));
    }
}

/// A notice for the window to tell of, as the engine raises them.
pub fn push_notice(notice: Notice) {
    keep(Out {
        notices: vec![notice],
        logs: Vec::new(),
    });
}

/// The notices waiting, oldest first; they're the window's now.
pub fn take_notices() -> Vec<Notice> {
    std::mem::take(&mut *lock(&NOTICES))
}

/// Whether [`take_notices`] has any to give.
pub fn notices_waiting() -> bool {
    !lock(&NOTICES).is_empty()
}

/// Returns once notices may have come since it was last asked: the window
/// waits on it rather than looking each second.
pub async fn notices_come() {
    WAKE_NOTICES.notified().await;
}

/// Counts the entries written.
pub fn version() -> u64 {
    VERSION.load(Ordering::Relaxed)
}

/// The Stalking folder of the account linked: the data folder's
/// `Stalking/`, then the account's user id; none before both are known.
pub fn folder() -> Option<PathBuf> {
    let me = lock(&ME).clone()?;
    Some(backcord_discord::cache::stalking_folder()?.join(sanitize(&me)))
}

/// The entries logged under `folder`, an account's ([`folder`]), the newest
/// first. It reads the disk, so callers do it off the window's thread.
pub fn logs_in(folder: &Path) -> Vec<Entry> {
    read_logs(folder, LogKey::kept().as_ref(), MOST_READ)
}

/// Whether this account's logs can be neither read nor added to, as the
/// credential store gave no key.
pub fn locked() -> bool {
    folder().is_some() && LogKey::kept().is_none()
}

/// [`export`]s this account's logs to `to`. It reads and writes the disk, so
/// callers do it off the window's thread.
///
/// # Errors
///
/// When no account is known, or it can't be written.
pub fn export_logs(to: &Path) -> std::io::Result<Exported> {
    let folder = folder().ok_or_else(|| std::io::Error::other("no account is linked"))?;
    export(&folder, LogKey::kept().as_ref(), to)
}

#[cfg(test)]
mod tests;
