//! The parts of Discord's gateway payloads BACKCORD reads. User accounts get a
//! different shape from bots, and capability bits change it further, so read
//! fields defensively.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use serde_json::Value;

use crate::{
    client,
    forum::{self, Forum, GUILD_FORUM, GUILD_MEDIA},
    notifications::{Level, Mute},
};

/// Discord serves pictures in powers of two; this covers the 80px avatar in a
/// call. Larger ones would cost memory for every person shown.
const PICTURE_SIZE: u32 = 128;
// Avatars, icons and banners come as WebP, as Discord's client asks for
// them: the same picture in a fraction of a PNG's bytes.

const GUILD_TEXT: u64 = 0;
const DM: u64 = 1;
const GUILD_VOICE: u64 = 2;
const GROUP_DM: u64 = 3;
const GUILD_CATEGORY: u64 = 4;
const GUILD_ANNOUNCEMENT: u64 = 5;
/// Thread channel types.
pub const ANNOUNCEMENT_THREAD: u64 = 10;
pub const PUBLIC_THREAD: u64 = 11;
pub const PRIVATE_THREAD: u64 = 12;
const GUILD_STAGE_VOICE: u64 = 13;
/// The last channel type BACKCORD knows of, shown or not: a DM that goes by
/// itself.
const LAST_CHANNEL_TYPE: u64 = 18;

/// Discord's permission bits, as roles and channel overwrites carry them;
/// see <https://docs.discord.food/topics/permissions>.
pub mod permission {
    pub const CREATE_INSTANT_INVITE: u64 = 1 << 0;
    pub const KICK_MEMBERS: u64 = 1 << 1;
    pub const BAN_MEMBERS: u64 = 1 << 2;
    pub const ADMINISTRATOR: u64 = 1 << 3;
    pub const MANAGE_CHANNELS: u64 = 1 << 4;
    pub const MANAGE_GUILD: u64 = 1 << 5;
    /// Adding a reaction nobody has added to a message yet; adding to one
    /// already there needs only reading the channel's history.
    pub const ADD_REACTIONS: u64 = 1 << 6;
    pub const VIEW_AUDIT_LOG: u64 = 1 << 7;
    /// Speaking with priority in voice channels, which turns the others
    /// down while it lasts.
    pub const PRIORITY_SPEAKER: u64 = 1 << 8;
    /// "Video": turn on a camera and share a screen in voice channels.
    pub const STREAM: u64 = 1 << 9;
    /// Deleting others' messages and removing their reactions.
    pub const MANAGE_MESSAGES: u64 = 1 << 13;
    pub const VIEW_CHANNEL: u64 = 1 << 10;
    pub const SEND_MESSAGES: u64 = 1 << 11;
    /// Messages read aloud with `/tts`.
    pub const SEND_TTS_MESSAGES: u64 = 1 << 12;
    /// Links in messages unfurl into embeds.
    pub const EMBED_LINKS: u64 = 1 << 14;
    pub const ATTACH_FILES: u64 = 1 << 15;
    pub const SEND_VOICE_MESSAGES: u64 = 1 << 46;
    pub const READ_MESSAGE_HISTORY: u64 = 1 << 16;
    pub const MENTION_EVERYONE: u64 = 1 << 17;
    pub const VIEW_GUILD_ANALYTICS: u64 = 1 << 19;
    pub const CONNECT: u64 = 1 << 20;
    pub const SPEAK: u64 = 1 << 21;
    /// Muting, deafening and moving members in voice channels; moving
    /// takes them out of voice too.
    pub const MUTE_MEMBERS: u64 = 1 << 22;
    pub const DEAFEN_MEMBERS: u64 = 1 << 23;
    pub const MOVE_MEMBERS: u64 = 1 << 24;
    /// Speaking by voice activation; without it Discord's client requires
    /// push to talk.
    pub const USE_VAD: u64 = 1 << 25;
    pub const CHANGE_NICKNAME: u64 = 1 << 26;
    pub const MANAGE_NICKNAMES: u64 = 1 << 27;
    pub const MANAGE_ROLES: u64 = 1 << 28;
    pub const MANAGE_WEBHOOKS: u64 = 1 << 29;
    /// Changing and deleting any of a server's emoji, stickers and sounds.
    pub const MANAGE_GUILD_EXPRESSIONS: u64 = 1 << 30;
    /// Using another server's emoji, for those with Nitro.
    pub const USE_EXTERNAL_EMOJIS: u64 = 1 << 18;
    /// Asking to speak on a stage.
    pub const REQUEST_TO_SPEAK: u64 = 1 << 32;
    /// Editing and cancelling any of a server's scheduled events.
    pub const MANAGE_EVENTS: u64 = 1 << 33;
    /// Seeing every private thread, and sending in locked ones.
    pub const MANAGE_THREADS: u64 = 1 << 34;
    pub const CREATE_PUBLIC_THREADS: u64 = 1 << 35;
    pub const CREATE_PRIVATE_THREADS: u64 = 1 << 36;
    /// Sending another server's stickers, for those with Nitro.
    pub const USE_EXTERNAL_STICKERS: u64 = 1 << 37;
    pub const SEND_MESSAGES_IN_THREADS: u64 = 1 << 38;
    /// Starting and joining Activities, the apps that run in a channel.
    pub const USE_EMBEDDED_ACTIVITIES: u64 = 1 << 39;
    /// Timing members out.
    pub const MODERATE_MEMBERS: u64 = 1 << 40;
    /// Playing the soundboard's sounds in voice channels, with `SPEAK`.
    pub const USE_SOUNDBOARD: u64 = 1 << 42;
    /// Adding emoji, stickers and sounds, and changing one's own.
    pub const CREATE_GUILD_EXPRESSIONS: u64 = 1 << 43;
    /// Creating scheduled events, and editing and cancelling one's own.
    pub const CREATE_EVENTS: u64 = 1 << 44;
    /// Playing other servers' sounds, for those with Nitro.
    pub const USE_EXTERNAL_SOUNDS: u64 = 1 << 45;
    /// Posting polls, besides sending messages.
    /// Set the status of a voice channel one is connected to.
    pub const SET_VOICE_CHANNEL_STATUS: u64 = 1 << 48;
    pub const SEND_POLLS: u64 = 1 << 49;
    /// Pinning messages and unpinning them, which `MANAGE_MESSAGES` once gave.
    pub const PIN_MESSAGES: u64 = 1 << 51;
    /// Sending without waiting out a channel's slowmode, which
    /// `MANAGE_MESSAGES` and `MANAGE_CHANNELS` give too.
    pub const BYPASS_SLOWMODE: u64 = 1 << 52;
    /// Every permission, as the owner and administrators hold.
    pub const ALL: u64 = u64::MAX;
    /// Any of these opens a server's settings, as Discord's client has it
    /// in `canAccessGuildSettings`.
    pub const SETTINGS: u64 = MANAGE_GUILD
        | MANAGE_ROLES
        | ADMINISTRATOR
        | BAN_MEMBERS
        | MANAGE_NICKNAMES
        | CREATE_GUILD_EXPRESSIONS
        | MANAGE_GUILD_EXPRESSIONS
        | MANAGE_WEBHOOKS
        | VIEW_AUDIT_LOG
        | VIEW_GUILD_ANALYTICS;
}

use permission::{
    ADMINISTRATOR, CONNECT, MANAGE_THREADS, MENTION_EVERYONE, SEND_MESSAGES,
    SEND_MESSAGES_IN_THREADS, VIEW_CHANNEL,
};

/// A member's timeout: until it ends, Discord leaves them only viewing
/// channels and reading their history, unless they own the server or are
/// administrators.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Timeout {
    pub user: String,
    /// When it ends, in Unix milliseconds.
    pub until: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Server {
    pub id: String,
    pub name: String,
    /// The address of the server's icon, if it has one.
    pub icon: Option<String>,
    /// The address of its banner, if it has one.
    pub banner: Option<String>,
    /// The tag its members can wear, if it offers one.
    #[serde(default)]
    pub tag: Option<crate::message::Tag>,
    /// How many members it has, as of READY or GUILD_CREATE.
    pub member_count: Option<u64>,
    /// Text and announcement channels, in Discord's order.
    pub text_channels: Vec<Channel>,
    pub voice_channels: Vec<Channel>,
    /// The threads BACKCORD knows of in its text and announcement channels,
    /// the newest first: those this account joined that are still active,
    /// which Discord sends, and others it opened. Each has
    /// [`Channel::thread`], and its channel for [`Channel::parent`].
    #[serde(default)]
    pub threads: Vec<Channel>,
    // The categories, roles and emoji are shared, as the channels' overwrites
    // are: a change to the server copies it while a snapshot holds it, and
    // they're most of a large server.
    /// Categories by id, which group and order the channels in them.
    pub categories: Arc<HashMap<String, Category>>,
    pub owner_id: Option<String>,
    /// Each role's permission bits, by role id. The @everyone role has the
    /// server's id.
    pub roles: Arc<HashMap<String, u64>>,
    /// Role names by id, for mentions.
    pub role_names: Arc<HashMap<String, String>>,
    /// The position and RGB colour of each coloured role, by id.
    pub role_colors: Arc<HashMap<String, (i64, u32)>>,
    /// The second colour of each role with a gradient, and a holographic
    /// one's third, by id, from its `colors`.
    #[serde(default)]
    pub role_gradients: Arc<HashMap<String, (u32, Option<u32>)>>,
    /// The address of the picture of each role that has one, which a member
    /// list draws by the role's name.
    #[serde(default)]
    pub role_icons: Arc<HashMap<String, Arc<str>>>,
    /// The emoji a role shows in place of a picture, by id.
    #[serde(default)]
    pub role_emoji: Arc<HashMap<String, String>>,
    /// Each role's position, by id: higher roles list first.
    pub role_positions: Arc<HashMap<String, i64>>,
    /// Roles anyone may mention, by id.
    pub mentionable_roles: Arc<HashSet<String>>,
    /// Roles the member list shows apart from the rest, by id.
    #[serde(default)]
    pub hoisted_roles: Arc<HashSet<String>>,
    /// Roles an integration such as a bot or boosting manages, by id: nobody
    /// grants or takes them by hand.
    #[serde(default)]
    pub managed_roles: Arc<HashSet<String>>,
    /// Which messages notify its members unless they choose: Discord's
    /// `default_message_notifications`.
    #[serde(default)]
    pub default_level: Level,
    /// The server turned forwarding its messages off, a feature it lists
    /// as `FORWARDING_DISABLED`.
    #[serde(default)]
    pub forwarding_disabled: bool,
    /// Verified or Partnered, which Discord's client won't give away.
    #[serde(default)]
    pub verified: bool,
    /// A Community server, where the channel list may list only the
    /// channels this account follows; see
    /// [`crate::marked::MarkedServer::follows_only`].
    #[serde(default)]
    pub community: bool,
    /// New members agree to its rules before talking
    /// (`MEMBER_VERIFICATION_GATE_ENABLED`).
    #[serde(default)]
    pub rules_gate: bool,
    /// Discord gave it VIP voice servers (`VIP_REGIONS`), which let its
    /// voice channels take the highest bitrate whatever its boosts.
    #[serde(default)]
    pub vip: bool,
    /// It has a Server Guide on (`GUILD_SERVER_GUIDE`), which tops its
    /// channel list.
    #[serde(default)]
    pub server_guide: bool,
    /// Its onboarding is on (`GUILD_ONBOARDING`): its channel list opens
    /// Channels & Roles rather than Browse Channels.
    #[serde(default)]
    pub onboarding: bool,
    /// Its boosts unlock a Server Tag (`GUILD_TAGS`), which its settings'
    /// Server Tag page makes and changes.
    #[serde(default)]
    pub guild_tags: bool,
    /// The colour its official messages show in (`official_message_color`,
    /// 0xrrggbb), when it has chosen one.
    #[serde(default)]
    pub official_color: Option<u32>,
    /// The channel its rules are in, from `rules_channel_id`.
    #[serde(default)]
    pub rules_channel: Option<String>,
    /// Its Custom Invite Link's code (`vanity_url_code`), when it has one.
    #[serde(default)]
    pub vanity: Option<String>,
    /// Its inactive voice channel, from `afk_channel_id`, which Discord's
    /// server list leaves out of who is in voice.
    #[serde(default)]
    pub afk_channel: Option<String>,
    /// Local Edits: the server as Discord has it, on a copy that shows
    /// names, pictures or colours given here ([`crate::localedit`]). What
    /// is sent to Discord starts from [`Server::real`], never from the copy.
    #[serde(skip)]
    pub real: Option<Arc<Server>>,
    /// This account's timeout here while it lasts, set on a copy of the
    /// server when the service publishes it; see [`crate::marked`] for the
    /// rest of what's this account's.
    #[serde(default)]
    pub my_timeout: Option<Timeout>,
    /// This account is still a pending member here: it hasn't completed
    /// the server's verification steps (its member object's `pending`).
    /// Set on a copy of the server as `my_timeout` is.
    #[serde(default)]
    pub my_pending: bool,
    /// Its boost level, from 0 to 3, which raises everyone's upload limit
    /// in it; see [`crate::api::upload_limit`].
    pub premium_tier: u8,
    /// How many may be on one of its stages while someone there shows a
    /// camera or a stream (`max_stage_video_channel_users`), which its
    /// boosts raise; 0 while unknown.
    #[serde(default)]
    pub stage_video_limit: u32,
    /// Marked explicit or age-restricted as a whole (`nsfw_level` 1 or 3),
    /// which lets age-restricted commands into all its channels.
    #[serde(default)]
    pub age_restricted: bool,
    /// Whether its boosts, or Discord, let its roles have icons: the
    /// `ROLE_ICONS` feature, which boost level 2 gives. Discord keeps a
    /// role's icon after a server loses it, so without this a member list
    /// would go on drawing icons the client doesn't.
    #[serde(default)]
    pub role_icons_allowed: bool,
    /// What its owner chose about the member list's Activity panel; see
    /// [`crate::activity_feed::shown_in`].
    pub activity_feed: Option<bool>,
    /// 1 when its moderators need two-factor authentication, which its
    /// owner then needs to delete it or give it away.
    #[serde(default)]
    pub mfa_level: u8,
    /// Its custom emoji, by name.
    pub emojis: Arc<Vec<Emoji>>,
    /// Its stickers, as READY or GUILD_CREATE gives them, which the sticker
    /// picker offers.
    #[serde(default)]
    pub stickers: Arc<Vec<crate::stickers::Sticker>>,
    /// Its scheduled events that haven't ended, soonest first, which its
    /// header counts; see [`ScheduledEvent`].
    #[serde(default)]
    pub events: Arc<Vec<ScheduledEvent>>,
    /// Its stage channels' live stages, as READY, GUILD_CREATE and
    /// STAGE_INSTANCE_CREATE, _UPDATE and _DELETE give them.
    #[serde(default)]
    pub stages: Vec<StageInstance>,
    /// How many boosts it has, and whether its owner shows the progress bar
    /// toward the next goal at the top of its channel list.
    #[serde(default)]
    pub boosts: u32,
    #[serde(default)]
    pub boost_bar: bool,
    /// When this account joined it, as Discord's ISO 8601 time.
    pub joined_at: Option<String>,
    /// Out of reach in a Discord outage: still listed, with what was last
    /// known of it, until Discord sends it again. Not saved, since the next
    /// start learns afresh.
    #[serde(skip)]
    pub unavailable: bool,
    /// Its `version`, as the READY or GUILD_CREATE this was built from gave
    /// it: what this copy holds at least, which the next IDENTIFY tells
    /// Discord so that READY sends only what changed since. Events applied
    /// since only bring it closer to now, and Discord's changes since this
    /// version apply to it again as they did.
    #[serde(default)]
    pub version: Option<u64>,
}

/// A server's custom emoji.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Emoji {
    pub id: String,
    pub name: String,
    pub animated: bool,
    /// Usable: a server that loses boosts keeps emoji it no longer has room for,
    /// unavailable.
    pub available: bool,
}

/// A stage channel's live stage: a stage is live while it has one, and its
/// topic shows over the stage; see
/// <https://docs.discord.food/resources/stage-instance>.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct StageInstance {
    pub id: String,
    /// Its stage channel.
    pub channel: String,
    pub topic: String,
    /// The scheduled event it's of (`guild_scheduled_event_id`), for one
    /// started as an event.
    pub event: Option<String>,
}

impl StageInstance {
    /// A stage instance object, as Discord sends it.
    pub fn parse(stage: &Value) -> Option<Self> {
        Some(Self {
            id: stage["id"].as_str()?.to_owned(),
            channel: stage["channel_id"].as_str()?.to_owned(),
            topic: stage["topic"].as_str().unwrap_or_default().to_owned(),
            event: stage["guild_scheduled_event_id"]
                .as_str()
                .map(str::to_owned),
        })
    }
}

/// A server's live stages, from a guild object's `stage_instances`.
pub fn stage_instances(list: &Value) -> Vec<StageInstance> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(StageInstance::parse)
        .collect()
}

/// A server's scheduled event, which the header's "N Events" row counts and
/// its Events dialog lists; see
/// <https://docs.discord.food/resources/guild-scheduled-event>.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ScheduledEvent {
    pub id: String,
    pub name: String,
    /// When it starts, as Discord's ISO 8601 time.
    pub start: String,
    /// When it ends, for one with an end.
    pub end: Option<String>,
    /// 1 scheduled, 2 active, 3 completed, 4 canceled.
    pub status: u8,
    /// Where it is, for one outside Discord, or the name of its channel.
    pub location: Option<String>,
    /// The channel of one in a voice or stage channel.
    pub channel: Option<String>,
    /// How many are interested: `user_count` when Discord counted them,
    /// kept by GUILD_SCHEDULED_EVENT_USER_ADD and _REMOVE.
    pub interested: u64,
    /// This account is interested, from `GET /users/@me/scheduled-events`
    /// and the USER_ADD and _REMOVE that name it.
    pub mine: bool,
    /// 1 a stage channel, 2 a voice channel, 3 somewhere else.
    pub kind: u8,
    /// What it says about itself.
    pub description: Option<String>,
    /// Its cover picture's address on the CDN, for one with a cover.
    pub cover: Option<String>,
    /// Who made it: their id, and the name Discord shows for them when the
    /// event carries its `creator`.
    pub creator_id: Option<String>,
    pub creator: Option<String>,
    /// How it repeats, from its `recurrence_rule`.
    #[serde(default)]
    pub repeat: crate::scheduled_event::Repeat,
    /// How many days UTC's calendar is ahead of the one its weekdays or
    /// weekends are of: -1, 0 or 1.
    #[serde(default)]
    pub repeat_shift: i8,
    /// This account's own answer for the occurrence a recurring event
    /// shows (the one at `start`): interested in it alone, or not
    /// interested in it while interested in the series; none while it
    /// follows the series.
    #[serde(default)]
    pub occurrence: Option<bool>,
    /// Its occurrences changed or skipped, for a recurring one.
    #[serde(default)]
    pub exceptions: Vec<crate::scheduled_event::Exception>,
}

/// An event happening in a stage channel, a voice channel, or somewhere
/// else, as `entity_type` says.
pub const EVENT_STAGE: u8 = 1;
pub const EVENT_VOICE: u8 = 2;
pub const EVENT_EXTERNAL: u8 = 3;

impl ScheduledEvent {
    /// A guild scheduled event object, from a guild object, the REST API or
    /// a GUILD_SCHEDULED_EVENT_* dispatch.
    pub fn parse(value: &Value) -> Option<Self> {
        let (repeat, repeat_shift) =
            crate::scheduled_event::Repeat::parse(&value["recurrence_rule"]);
        Some(Self {
            id: value["id"].as_str()?.to_owned(),
            name: value["name"].as_str()?.to_owned(),
            start: value["scheduled_start_time"].as_str()?.to_owned(),
            end: value["scheduled_end_time"].as_str().map(str::to_owned),
            status: value["status"]
                .as_u64()
                .map_or(1, |status| u8::try_from(status).unwrap_or(1)),
            location: value["entity_metadata"]["location"]
                .as_str()
                .map(str::to_owned),
            channel: value["channel_id"].as_str().map(str::to_owned),
            interested: value["user_count"].as_u64().unwrap_or(0),
            mine: false,
            kind: value["entity_type"]
                .as_u64()
                .map_or(EVENT_EXTERNAL, |kind| {
                    u8::try_from(kind).unwrap_or(EVENT_EXTERNAL)
                }),
            description: value["description"]
                .as_str()
                .filter(|text| !text.is_empty())
                .map(str::to_owned),
            cover: value["image"].as_str().map(|hash| {
                let id = value["id"].as_str().unwrap_or_default();
                format!("{}/guild-events/{id}/{hash}.png?size=512", cdn())
            }),
            creator_id: value["creator_id"].as_str().map(str::to_owned),
            creator: value["creator"]["global_name"]
                .as_str()
                .or_else(|| value["creator"]["username"].as_str())
                .map(str::to_owned),
            repeat,
            repeat_shift,
            occurrence: None,
            exceptions: crate::scheduled_event::exceptions(
                &value["guild_scheduled_event_exceptions"],
            ),
        })
    }

    /// Scheduled or under way: the events Discord counts.
    pub fn counts(&self) -> bool {
        matches!(self.status, 1 | 2)
    }
}

/// A server's scheduled events that count, soonest first, from a guild
/// object's `guild_scheduled_events`.
pub fn scheduled_events(list: &Value) -> Vec<ScheduledEvent> {
    let mut events: Vec<ScheduledEvent> = list
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(ScheduledEvent::parse)
        .filter(ScheduledEvent::counts)
        .collect();
    events.sort_by(|a, b| a.start.cmp(&b.start));
    events
}

/// A server's emoji list, from a guild object or GUILD_EMOJIS_UPDATE.
pub fn emojis(list: &Value) -> Vec<Emoji> {
    let mut emojis: Vec<Emoji> = list
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|emoji| {
            Some(Emoji {
                id: emoji["id"].as_str()?.to_owned(),
                name: emoji["name"].as_str()?.to_owned(),
                animated: emoji["animated"].as_bool().unwrap_or(false),
                available: emoji["available"].as_bool().unwrap_or(true),
            })
        })
        .collect();
    emojis.sort_by_key(|emoji| emoji.name.to_lowercase());
    emojis
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Channel {
    /// Discord's channel type, which an app's channel menu filters by.
    #[serde(default)]
    pub channel_type: Option<u8>,
    pub id: String,
    pub name: String,
    pub position: i64,
    /// The category the channel sits in.
    pub parent: Option<String>,
    /// What the channel is for, in Discord's markup, as its header shows
    /// it; shared by the server's copies.
    #[serde(default)]
    pub topic: Option<Arc<str>>,
    pub overwrites: Arc<Vec<Overwrite>>,
    /// What a thread has besides; none for a channel.
    #[serde(default)]
    pub thread: Option<Box<Thread>>,
    /// An announcement channel, whose threads are announcement threads and
    /// never private.
    #[serde(default)]
    pub announcement: bool,
    /// How many minutes of quiet archive a thread started here, as the
    /// channel's `default_auto_archive_duration` says; 0 when it doesn't.
    #[serde(default)]
    pub archive_after: u16,
    /// What a forum has besides, whose messages are its posts' own; none
    /// for another channel.
    #[serde(default)]
    pub forum: Option<Box<Forum>>,
    /// How many seconds each member waits between messages here, as
    /// `rate_limit_per_user` says; 0 without slowmode.
    #[serde(default)]
    pub slowmode: u32,
    /// A stage channel, among the voice channels, where no join sound plays.
    #[serde(default)]
    pub stage: bool,
    /// How many people a voice channel takes at most, as `user_limit`
    /// says; 0 for no limit.
    #[serde(default)]
    pub user_limit: u32,
    /// A media channel: a forum whose posts lead with pictures and videos.
    #[serde(default)]
    pub media: bool,
    /// Age-restricted, as its `nsfw` says.
    #[serde(default)]
    pub nsfw: bool,
    /// Marked as a spoiler, hidden until it's opened.
    #[serde(default)]
    pub spoiler: bool,
    /// Obfuscated: one this account can't see, which Discord sends with
    /// [`OBFUSCATED_NAME`] and little else. Its name, when it isn't that,
    /// is what BACKCORD saw before.
    #[serde(default)]
    pub obfuscated: bool,
}

/// The name Discord gives a channel or category it obfuscates.
pub const OBFUSCATED_NAME: &str = "___hidden___";
/// The channel flag an obfuscated channel carries.
const CHANNEL_OBFUSCATED: u64 = 1 << 17;
/// The channel flag of a spoiler channel.
const CHANNEL_SPOILER: u64 = 1 << 21;

/// A name worth keeping: one Discord gave in the clear.
fn real_name(name: &str) -> bool {
    !name.is_empty() && name != OBFUSCATED_NAME
}

/// What a thread has that a channel doesn't; see
/// <https://docs.discord.food/topics/threads>.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Thread {
    /// Who started it.
    pub owner: Option<String>,
    /// Only those in it, and those who may manage threads, see it.
    pub private: bool,
    /// Closed for inactivity or by hand: Discord stops listing it until a
    /// message opens it again.
    pub archived: bool,
    /// Only those who may manage threads write in it or open it again.
    pub locked: bool,
    /// This account is a member, so it lists under its channel.
    pub joined: bool,
    /// This account's mute in it, from its thread member.
    pub mute: Mute,
    /// Which of its messages notify this account, from its thread member's
    /// flags; none for its channel's.
    pub level: Option<Level>,
    /// Its messages after the first, as Discord counts them.
    pub messages: u64,
    /// The snowflake of its newest message, or 0 before it has one.
    #[serde(default)]
    pub last_message: u64,
    /// How many minutes of quiet archive it, from its `auto_archive_duration`;
    /// 0 when Discord didn't say.
    #[serde(default)]
    pub archive_after: u16,
    /// When it was last archived or opened again, in Unix milliseconds, from
    /// its `archive_timestamp`; 0 when Discord didn't say.
    #[serde(default)]
    pub archive_changed: u64,
    /// How many are in it, as Discord counts them: up to 50.
    #[serde(default)]
    pub members: u32,
    /// A few of those in it, by user id, as Discord picks them: the first
    /// [`MEMBER_PREVIEW`], which a list of threads shows.
    #[serde(default)]
    pub member_preview: Vec<String>,
    /// A forum post's tags, by id, and whether it's pinned to the top.
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub pinned: bool,
    /// Its newest message, as a list of threads shows it, while BACKCORD knows
    /// it: Discord sends it with a server's active threads, and BACKCORD follows
    /// the messages that come after.
    #[serde(skip)]
    pub recent: Option<Arc<Recent>>,
}

/// A thread's newest message, as a list of threads shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Recent {
    /// Its snowflake.
    pub id: u64,
    /// Its author, by user id.
    pub author: String,
    /// Its text in Discord's markup, cut to [`RECENT_TEXT`] bytes.
    pub content: String,
}

/// How much of a thread's newest message BACKCORD keeps: more than a list's
/// row shows on one line.
pub const RECENT_TEXT: usize = 200;

/// How many of a thread's members BACKCORD keeps, as a list of threads shows
/// their avatars.
pub const MEMBER_PREVIEW: usize = 3;

/// The first [`MEMBER_PREVIEW`] ids of a `member_ids_preview`.
pub fn member_preview(ids: &Value) -> Option<Vec<String>> {
    Some(
        ids.as_array()?
            .iter()
            .filter_map(Value::as_str)
            .take(MEMBER_PREVIEW)
            .map(str::to_owned)
            .collect(),
    )
}

impl Recent {
    /// A message object as a thread's newest message; none for one without
    /// an author.
    pub fn of(message: &Value) -> Option<Self> {
        let mut content = message["content"].as_str().unwrap_or_default().to_owned();
        if content.len() > RECENT_TEXT {
            let mut end = RECENT_TEXT;
            while !content.is_char_boundary(end) {
                end -= 1;
            }
            content.truncate(end);
        }
        Some(Self {
            id: snowflake(message["id"].as_str()?),
            author: message["author"]["id"].as_str()?.to_owned(),
            content,
        })
    }
}

/// A snowflake as a number; 0 for none.
fn snowflake(id: &str) -> u64 {
    id.parse().unwrap_or_default()
}

/// Thread member flags that choose its notifications.
const THREAD_ALL_MESSAGES: u64 = 1 << 1;
const THREAD_ONLY_MENTIONS: u64 = 1 << 2;
const THREAD_NO_MESSAGES: u64 = 1 << 3;

/// The thread member flag that chooses `level`, as
/// `PATCH /channels/{thread}/thread-members/@me/settings` takes it.
pub fn thread_level_flags(level: Level) -> u64 {
    match level {
        Level::All => THREAD_ALL_MESSAGES,
        Level::Mentions => THREAD_ONLY_MENTIONS,
        Level::Nothing => THREAD_NO_MESSAGES,
    }
}

impl Thread {
    /// Takes this account's thread member object: it's in the thread, and
    /// these are its settings there.
    pub fn join(&mut self, member: &Value) {
        self.joined = true;
        self.mute = Mute::read(member);
        let flags = member["flags"].as_u64().unwrap_or_default();
        self.level = if flags & THREAD_ALL_MESSAGES != 0 {
            Some(Level::All)
        } else if flags & THREAD_ONLY_MENTIONS != 0 {
            Some(Level::Mentions)
        } else if flags & THREAD_NO_MESSAGES != 0 {
            Some(Level::Nothing)
        } else {
            None
        };
    }

    /// This account left it, or was taken out.
    pub fn leave(&mut self) {
        self.joined = false;
        self.mute = Mute::default();
        self.level = None;
    }

    /// Takes in a message sent in it, which is its newest.
    pub fn sent(&mut self, message: &Value) {
        let Some(recent) = Recent::of(message).filter(|recent| recent.id >= self.last_message)
        else {
            return;
        };
        self.last_message = recent.id;
        self.recent = Some(Arc::new(recent));
    }

    /// When the thread `id` goes quiet, in Unix milliseconds: its
    /// [`Thread::archive_after`] after its newest message, its start or its
    /// last archiving or opening, whichever came last. Discord's client
    /// stops listing a thread under its channel then, unless it's unread,
    /// mentions this account or is on screen, rather than wait for Discord
    /// to archive it. Never for a thread without an archive duration.
    pub fn quiet_at(&self, id: &str) -> u64 {
        if self.archive_after == 0 {
            return u64::MAX;
        }
        let newest = match self.last_message {
            0 => snowflake(id),
            last => last,
        };
        let newest = (newest >> 22) + crate::message::DISCORD_EPOCH_MS;
        newest.max(self.archive_changed) + u64::from(self.archive_after) * 60_000
    }
}

/// Where a channel or category goes in its server's list: its position,
/// and for a channel moving to another category, that category, none for
/// none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placement {
    pub id: String,
    pub position: i64,
    pub parent: Option<Option<String>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Category {
    pub name: String,
    pub position: i64,
    /// Who may see and manage it, as a channel's overwrites say.
    #[serde(default)]
    pub overwrites: Arc<Vec<Overwrite>>,
}

/// What an account may do in a channel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Access {
    /// Connect to a voice channel, or send in a text channel.
    #[default]
    Join,
    /// Visible but closed: a voice channel shows a lock, as in Discord, and a
    /// text channel can only be read.
    Locked,
    /// Hidden from this account by the server's permissions.
    Hidden,
}

/// Whose messages an account may delete in a channel, as Discord's client
/// offers it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Deletes {
    /// Its own, as in a DM.
    #[default]
    Own,
    /// Anyone's, with Manage Messages.
    Any,
    /// None: the channel is an archived thread it may not open again.
    None,
}

impl Deletes {
    /// Whether `me` may delete `message`: it's theirs, or answers their
    /// command, unless they may delete anyone's; and Discord lets it be
    /// deleted at all.
    pub fn allow(self, message: &crate::message::Message, me: &str) -> bool {
        !message.undeletable
            && match self {
                Deletes::Any => true,
                Deletes::Own => message.author_id == me || message.invoker.as_deref() == Some(me),
                Deletes::None => false,
            }
    }
}

/// Where DMs and group DMs sit in place of a server, as in Discord's links.
pub const PRIVATE: &str = "@me";

/// A DM or group DM.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Private {
    pub id: String,
    pub group: bool,
    /// A group DM's own name, if it was given one.
    pub name: Option<String>,
    /// The address of a group DM's icon, if it has one.
    pub icon: Option<String>,
    /// Everyone in it besides this account.
    pub recipients: Vec<String>,
    /// Who made a group DM, whom its member list crowns.
    pub owner: Option<String>,
    /// A message request: someone outside this account's DMs wrote, and it
    /// waits to be accepted or ignored.
    pub request: bool,
    /// A request Discord thinks is spam.
    pub spam: bool,
}

/// A DM or group DM, or a message request, from a channel object.
pub fn private_channel(channel: &Value) -> Option<Private> {
    let group = match channel["type"].as_u64() {
        Some(DM) => false,
        Some(GROUP_DM) => true,
        Some(kind) if kind > LAST_CHANNEL_TYPE => {
            crate::changes::kind("channel type", kind);
            return None;
        }
        _ => return None,
    };
    let spam = channel["is_spam"] == true;
    let id = channel["id"].as_str()?.to_owned();
    // With deduplicated users, READY gives ids and lists the users apart.
    let recipients = match channel["recipient_ids"].as_array() {
        Some(ids) => ids
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        None => channel["recipients"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|user| user["id"].as_str().map(str::to_owned))
            .collect(),
    };
    Some(Private {
        group,
        name: channel["name"]
            .as_str()
            .filter(|name| !name.is_empty())
            .map(str::to_owned),
        icon: channel["icon"].as_str().map(|hash| {
            format!(
                "{}/channel-icons/{id}/{hash}.webp?size={PICTURE_SIZE}",
                cdn()
            )
        }),
        recipients,
        owner: group
            .then(|| channel["owner_id"].as_str().map(str::to_owned))
            .flatten(),
        request: spam || channel["is_message_request"] == true,
        spam,
        id,
    })
}

/// A channel's change to the permissions of one role or member.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Overwrite {
    pub id: String,
    pub member: bool,
    pub allow: u64,
    pub deny: u64,
}

/// What decides whether a member holds a permission, as
/// [`Server::explain`] finds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Grant {
    /// They own the server, which gives every permission.
    Owner,
    /// Administrator, which gives every permission, from the role it names
    /// by id: the server's id for @everyone.
    Administrator(String),
    /// A role that gives it, by id: the server's id for @everyone.
    Role(String),
    /// A channel's or category's overwrite that allows or denies it last:
    /// a role's by its id (the server's id for @everyone), or the member's.
    Overwrite { id: String, member: bool },
    /// Their timeout takes it away.
    Timeout,
    /// Nothing gives it.
    Nothing,
}

/// Whether a member holds one permission, and what decides it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    pub held: bool,
    pub grant: Grant,
}

impl Server {
    /// Keeps `event` as a GUILD_SCHEDULED_EVENT_CREATE or _UPDATE gives it, or
    /// forgets it for a delete or one that no longer counts.
    /// What Discord's dispatch leaves out is kept from the event as it was:
    /// its count when the dispatch has no `user_count` (`counted`), this
    /// account's interest, and who made it.
    pub fn put_event(&mut self, mut event: ScheduledEvent, deleted: bool, counted: bool) {
        let events = Arc::make_mut(&mut self.events);
        if let Some(known) = events.iter().find(|known| known.id == event.id) {
            if !counted {
                event.interested = known.interested;
            }
            event.mine = known.mine;
            // The answer for an occurrence holds while it's the one shown.
            if known.start == event.start {
                event.occurrence = known.occurrence;
            }
            if event.creator.is_none() {
                event.creator.clone_from(&known.creator);
            }
        }
        events.retain(|known| known.id != event.id);
        if !deleted && event.counts() {
            events.push(event);
            events.sort_by(|a, b| a.start.cmp(&b.start));
        }
    }

    /// Keeps a stage that went live or changed, or forgets one that ended;
    /// whether anything changed.
    pub fn put_stage(&mut self, stage: StageInstance, ended: bool) -> bool {
        let before = self.stages.len();
        let known = self
            .stages
            .iter()
            .position(|known| known.channel == stage.channel);
        match (known, ended) {
            (Some(at), false) if self.stages[at] == stage => false,
            (Some(at), false) => {
                self.stages[at] = stage;
                true
            }
            (None, false) => {
                self.stages.push(stage);
                true
            }
            (_, true) => {
                self.stages.retain(|known| known.channel != stage.channel);
                self.stages.len() != before
            }
        }
    }

    /// The live stage in `channel`, if it's live.
    pub fn stage(&self, channel: &str) -> Option<&StageInstance> {
        self.stages.iter().find(|stage| stage.channel == channel)
    }

    /// Takes the events `GET /guilds/{id}/scheduled-events` listed, with
    /// their counts and this account's interest, in place of those known.
    pub fn put_events(&mut self, mut events: Vec<ScheduledEvent>) {
        events.retain(ScheduledEvent::counts);
        events.sort_by(|a, b| a.start.cmp(&b.start));
        self.events = Arc::new(events);
    }

    /// Someone became interested in an event, or stopped being, as
    /// GUILD_SCHEDULED_EVENT_USER_ADD or _REMOVE says; `me` when it's this
    /// account. False for an event it doesn't keep.
    pub fn event_user(&mut self, event: &str, added: bool, me: bool) -> bool {
        let Some(at) = self.events.iter().position(|known| known.id == event) else {
            return false;
        };
        let event = &mut Arc::make_mut(&mut self.events)[at];
        if me && event.mine == added {
            return false;
        }
        event.interested = if added {
            event.interested.saturating_add(1)
        } else {
            event.interested.saturating_sub(1)
        };
        if me {
            event.mine = added;
        }
        true
    }

    /// This account answered for one occurrence of a recurring event, by
    /// its exception id, as GUILD_SCHEDULED_EVENT_USER_ADD or _REMOVE with
    /// a `guild_scheduled_event_exception_id` says: interested or not in
    /// it, or back to following the series (none). Whether it's the
    /// occurrence the event shows, and changed.
    pub fn event_occurrence(&mut self, event: &str, exception: &str, answer: Option<bool>) -> bool {
        let Some(at) = self.events.iter().position(|known| {
            known.id == event
                && crate::scheduled_event::occurrence_id(&known.start).as_deref() == Some(exception)
                && known.occurrence != answer
        }) else {
            return false;
        };
        Arc::make_mut(&mut self.events)[at].occurrence = answer;
        true
    }

    /// Keeps an occurrence of `event` changed or skipped, as
    /// GUILD_SCHEDULED_EVENT_EXCEPTION_CREATE or _UPDATE gives it, or
    /// forgets it for a _DELETE. False for an event it doesn't keep.
    pub fn put_exception(
        &mut self,
        event: &str,
        exception: crate::scheduled_event::Exception,
        deleted: bool,
    ) -> bool {
        let Some(at) = self.events.iter().position(|known| known.id == event) else {
            return false;
        };
        let exceptions = &mut Arc::make_mut(&mut self.events)[at].exceptions;
        exceptions.retain(|known| known.id != exception.id);
        if !deleted {
            exceptions.push(exception);
        }
        true
    }

    /// Who can read `channel`, as Discord's id for its member list, which
    /// channels with the same readers share: `everyone` when @everyone sees
    /// it and no overwrite hides it, else a hash of the overwrites that allow
    /// or deny seeing it. Discord's client works it out the same way.
    pub fn readers(&self, channel: &str) -> String {
        let Some(mut channel) = self.channel(channel) else {
            return format!("channel:{channel}");
        };
        // A thread lists its channel's readers.
        if let Some(parent) = channel.thread.as_ref().and_then(|_| self.parent(channel)) {
            channel = parent;
        }
        // Without the server's roles, @everyone is taken to see channels,
        // as it does on most servers.
        let everyone_sees = self
            .roles
            .get(&self.id)
            .is_none_or(|permissions| permissions & VIEW_CHANNEL != 0);
        let hidden = channel
            .overwrites
            .iter()
            .any(|overwrite| overwrite.deny & VIEW_CHANNEL != 0);
        if everyone_sees && !hidden {
            return "everyone".into();
        }
        let mut readers: Vec<String> = channel
            .overwrites
            .iter()
            .filter_map(|overwrite| {
                if overwrite.allow & VIEW_CHANNEL != 0 {
                    Some(format!("allow:{}", overwrite.id))
                } else if overwrite.deny & VIEW_CHANNEL != 0 {
                    Some(format!("deny:{}", overwrite.id))
                } else {
                    None
                }
            })
            .collect();
        readers.sort();
        murmur3(readers.join(",").as_bytes()).to_string()
    }

    /// Whether `user`, holding `roles`, can see `channel` and connect to it,
    /// or send in it for a text channel. Computed as Discord does: the roles'
    /// permissions, then the channel's overwrites for @everyone, for the roles,
    /// and for the member.
    pub fn access(&self, channel: &Channel, user: &str, roles: &[String]) -> Access {
        // Without the server's roles there is nothing to decide with.
        if self.roles.is_empty() {
            return Access::Join;
        }
        let permissions = self.channel_permissions(channel, user, roles);
        if let Some(thread) = &channel.thread {
            let manages = permissions & MANAGE_THREADS != 0;
            return if permissions & VIEW_CHANNEL == 0
                || thread.private && !thread.joined && !manages
            {
                Access::Hidden
            } else if permissions & SEND_MESSAGES_IN_THREADS == 0 || thread.locked && !manages {
                Access::Locked
            } else {
                Access::Join
            };
        }
        let act = if self.is_voice(channel) {
            CONNECT
        } else {
            SEND_MESSAGES
        };
        if permissions & VIEW_CHANNEL == 0 {
            Access::Hidden
        } else if permissions & act == 0 {
            Access::Locked
        } else {
            Access::Join
        }
    }

    /// Whether `channel` is a voice or stage channel, by its type: every
    /// channel is asked for its marks, and looking each up in the lists cost
    /// a server of 500 channels a quarter of a million comparisons. One kept
    /// from before types were is looked up.
    fn is_voice(&self, channel: &Channel) -> bool {
        match channel.channel_type.map(u64::from) {
            Some(GUILD_VOICE | GUILD_STAGE_VOICE) => true,
            Some(_) => false,
            None if channel.thread.is_some() => false,
            None => self.text_channels.iter().all(|text| text.id != channel.id),
        }
    }

    /// Whether @everyone is kept out of `channel`, which Discord's client
    /// marks with a lock on its icon: the channel's own overwrite for
    /// @everyone denies viewing it, or for a voice or stage channel,
    /// @everyone may not connect to it. Other roles may still be let in.
    pub fn private(&self, channel: &Channel) -> bool {
        let everyone = channel
            .overwrites
            .iter()
            .find(|overwrite| !overwrite.member && overwrite.id == self.id);
        if everyone.is_some_and(|overwrite| overwrite.deny & VIEW_CHANNEL != 0) {
            return true;
        }
        // Without the server's roles, @everyone is taken to connect.
        self.is_voice(channel)
            && self.roles.get(&self.id).is_some_and(|base| {
                let connects =
                    everyone.map_or(*base, |overwrite| *base & !overwrite.deny | overwrite.allow);
                connects & CONNECT == 0
            })
    }

    /// Whether `user`, holding `roles`, may send in `channel`'s text. A voice
    /// channel's chat asks this apart from [`Self::access`], which is about
    /// connecting to it.
    pub fn may_send(&self, channel: &Channel, user: &str, roles: &[String]) -> bool {
        self.roles.is_empty() || self.channel_permissions(channel, user, roles) & SEND_MESSAGES != 0
    }

    /// Whether `user`, holding `roles`, may send voice messages in
    /// `channel`, which takes Attach Files and Send Voice Messages both, as
    /// Discord asks.
    pub fn may_send_voice_messages(&self, channel: &Channel, user: &str, roles: &[String]) -> bool {
        use permission::{ATTACH_FILES, SEND_VOICE_MESSAGES};
        let needed = ATTACH_FILES | SEND_VOICE_MESSAGES;
        self.roles.is_empty() || self.channel_permissions(channel, user, roles) & needed == needed
    }

    /// Whether `user`, holding `roles`, waits out `channel`'s slowmode
    /// between messages, as those who may bypass it don't.
    pub fn slowed(&self, channel: &Channel, user: &str, roles: &[String]) -> bool {
        use permission::{BYPASS_SLOWMODE, MANAGE_CHANNELS, MANAGE_MESSAGES};
        channel.slowmode > 0
            && self.channel_permissions(channel, user, roles)
                & (BYPASS_SLOWMODE | MANAGE_MESSAGES | MANAGE_CHANNELS)
                == 0
    }

    /// Whether `user`, holding `roles`, may forward `channel`'s messages, as
    /// Discord's client allows: the server lets its messages be forwarded,
    /// and they may read the channel's history. Without the server's roles,
    /// only the first is known.
    pub fn forwards_from(&self, channel: &Channel, user: &str, roles: &[String]) -> bool {
        !self.forwarding_disabled
            && (self.roles.is_empty()
                || self.channel_permissions(channel, user, roles)
                    & permission::READ_MESSAGE_HISTORY
                    != 0)
    }

    /// Whose messages `user`, holding `roles`, may delete in `channel`, as
    /// Discord's client decides: anyone's with Manage Messages, and none in
    /// an archived thread that's locked, or that they couldn't open again
    /// by sending in it. Without the server's roles, their own.
    pub fn deletes(&self, channel: &Channel, user: &str, roles: &[String]) -> Deletes {
        let permissions = self.channel_permissions(channel, user, roles);
        let reopens = SEND_MESSAGES | SEND_MESSAGES_IN_THREADS;
        match &channel.thread {
            Some(thread)
                if thread.archived
                    && (thread.locked
                        || !self.roles.is_empty() && permissions & reopens != reopens) =>
            {
                Deletes::None
            }
            _ if permissions & permission::MANAGE_MESSAGES != 0 => Deletes::Any,
            _ => Deletes::Own,
        }
    }

    /// Adds or replaces a channel or thread from a channel object.
    pub fn put_channel(&mut self, channel: &Value) {
        let Some(id) = channel["id"].as_str() else {
            return;
        };
        if is_thread(channel) {
            self.put_thread(channel);
            return;
        }
        let earlier = self.clone_names(id);
        self.forget(id);
        self.add_channel(channel);
        if let Some(earlier) = earlier {
            self.keep_names(&earlier);
        }
        self.sort_channels();
    }

    /// The channel or category `id` alone, as a server to keep names from.
    fn clone_names(&self, id: &str) -> Option<Server> {
        let mut alone = Server::default();
        if let Some(channel) = self.channel(id) {
            alone.text_channels.push(channel.clone());
        } else {
            let category = self.categories.get(id)?;
            alone.categories = Arc::new(HashMap::from([(id.to_owned(), category.clone())]));
        }
        Some(alone)
    }

    /// Gives the channels and categories Discord now obfuscates the names
    /// and topics `earlier` knew them by, from before this account lost
    /// sight of them or Discord began obfuscating them.
    pub fn keep_names(&mut self, earlier: &Server) {
        // By id, made once a channel needs it: a large server hides hundreds.
        let mut known: Option<HashMap<&str, &Channel>> = None;
        for channel in self
            .text_channels
            .iter_mut()
            .chain(self.voice_channels.iter_mut())
            .filter(|channel| channel.obfuscated && !real_name(&channel.name))
        {
            let known = known.get_or_insert_with(|| {
                earlier
                    .text_channels
                    .iter()
                    .chain(&earlier.voice_channels)
                    .filter(|known| real_name(&known.name))
                    .map(|known| (known.id.as_str(), known))
                    .collect()
            });
            if let Some(known) = known.get(channel.id.as_str()) {
                channel.name.clone_from(&known.name);
                if channel.topic.is_none() {
                    channel.topic.clone_from(&known.topic);
                }
            }
        }
        let hidden: Vec<(String, String)> = self
            .categories
            .iter()
            .filter(|(_, category)| category.name == OBFUSCATED_NAME)
            .filter_map(|(id, _)| {
                let known = earlier.categories.get(id)?;
                real_name(&known.name).then(|| (id.clone(), known.name.clone()))
            })
            .collect();
        if !hidden.is_empty() {
            let categories = Arc::make_mut(&mut self.categories);
            for (id, name) in hidden {
                if let Some(category) = categories.get_mut(&id) {
                    category.name = name;
                }
            }
        }
    }

    /// Adds a channel or category from a channel object, where the lists
    /// end: one not known yet, for [`Self::sort_channels`] to place.
    fn add_channel(&mut self, channel: &Value) {
        let Some(id) = channel["id"].as_str() else {
            crate::changes::fields("channel", channel, &[("id", crate::changes::Shape::Text)]);
            return;
        };
        match channel["type"].as_u64() {
            // A forum or media channel lists among the text channels, as in
            // Discord's client.
            Some(GUILD_TEXT | GUILD_ANNOUNCEMENT | GUILD_FORUM | GUILD_MEDIA) => {
                if let Some(channel) = parse_channel(channel) {
                    self.text_channels.push(channel);
                }
            }
            Some(GUILD_VOICE | GUILD_STAGE_VOICE) => {
                if let Some(channel) = parse_channel(channel) {
                    self.voice_channels.push(channel);
                }
            }
            Some(GUILD_CATEGORY) => {
                Arc::make_mut(&mut self.categories).insert(
                    id.to_owned(),
                    Category {
                        name: channel["name"].as_str().unwrap_or_default().to_owned(),
                        position: channel["position"].as_i64().unwrap_or_default(),
                        overwrites: Arc::new(overwrites(channel)),
                    },
                );
            }
            Some(kind) if kind > LAST_CHANNEL_TYPE => crate::changes::kind("channel type", kind),
            Some(_) => {}
            None => {
                let wanted = [("type", crate::changes::Shape::Number)];
                crate::changes::fields("channel", channel, &wanted);
            }
        }
    }

    /// Puts channels and categories where `placements` say, as the
    /// CHANNEL_UPDATE for each would, and gives where they were.
    pub fn place(&mut self, placements: &[Placement]) -> Vec<Placement> {
        let mut was = Vec::with_capacity(placements.len());
        for placement in placements {
            let id = placement.id.as_str();
            if let Some(channel) = self
                .text_channels
                .iter_mut()
                .chain(&mut self.voice_channels)
                .find(|channel| channel.id == id)
            {
                was.push(Placement {
                    id: id.to_owned(),
                    position: std::mem::replace(&mut channel.position, placement.position),
                    parent: placement
                        .parent
                        .clone()
                        .map(|parent| std::mem::replace(&mut channel.parent, parent)),
                });
            } else if self.categories.contains_key(id)
                && let Some(category) = Arc::make_mut(&mut self.categories).get_mut(id)
            {
                was.push(Placement {
                    id: id.to_owned(),
                    position: std::mem::replace(&mut category.position, placement.position),
                    parent: None,
                });
            }
        }
        self.sort_channels();
        was
    }

    /// Removes a deleted channel, category or thread, and a channel's
    /// threads.
    pub fn remove_channel(&mut self, id: &str) {
        self.forget(id);
        self.threads
            .retain(|thread| thread.id != id && thread.parent.as_deref() != Some(id));
    }

    /// Takes a channel or category out of the lists, leaving its threads.
    fn forget(&mut self, id: &str) {
        self.text_channels.retain(|channel| channel.id != id);
        self.voice_channels.retain(|channel| channel.id != id);
        // Only a category's: a snapshot may share them, and they'd be copied.
        if self.categories.contains_key(id) {
            Arc::make_mut(&mut self.categories).remove(id);
        }
    }

    /// Adds or replaces a thread from a channel object. One without
    /// this account's thread member keeps whether it's in it, as
    /// THREAD_UPDATE leaves the member out.
    pub fn put_thread(&mut self, value: &Value) {
        let Some(mut thread) = parse_thread(value) else {
            return;
        };
        let known = self.threads.iter().position(|known| known.id == thread.id);
        if let Some(known) = known.map(|at| self.threads.remove(at))
            && let Some(was) = known.thread
            && let Some(details) = thread.thread.as_deref_mut()
        {
            if !details.joined {
                details.joined = was.joined;
                details.mute = was.mute;
                details.level = was.level;
            }
            // An update from an older payload doesn't count backwards.
            details.messages = details.messages.max(was.messages);
            if was.last_message >= details.last_message {
                details.last_message = was.last_message;
                details.recent = was.recent;
            }
            if details.member_preview.is_empty() {
                details.member_preview = was.member_preview;
            }
            if details.archive_after == 0 {
                details.archive_after = was.archive_after;
            }
            if details.archive_changed == 0 {
                details.archive_changed = was.archive_changed;
            }
        }
        // The newest first: a later thread has a larger snowflake.
        let order = |channel: &Channel| std::cmp::Reverse(channel.id.parse::<u64>().unwrap_or(0));
        let at = self
            .threads
            .partition_point(|known| order(known) < order(&thread));
        self.threads.insert(at, thread);
    }

    /// A known thread, to change.
    pub fn thread_mut(&mut self, id: &str) -> Option<&mut Thread> {
        self.threads
            .iter_mut()
            .find(|thread| thread.id == id)?
            .thread
            .as_deref_mut()
    }

    /// A text or voice channel, or a thread, by id.
    /// The server as Discord has it: itself, unless Local Edits lie over it.
    pub fn real(&self) -> &Server {
        self.real.as_deref().unwrap_or(self)
    }

    /// A channel's, thread's or category's name as Discord has it.
    pub fn real_name(&self, id: &str) -> Option<&str> {
        let real = self.real();
        real.channel(id)
            .map(|channel| channel.name.as_str())
            .or_else(|| {
                real.categories
                    .get(id)
                    .map(|category| category.name.as_str())
            })
    }

    pub fn channel(&self, id: &str) -> Option<&Channel> {
        self.text_channels
            .iter()
            .chain(&self.voice_channels)
            .chain(&self.threads)
            .find(|channel| channel.id == id)
    }

    /// The channel a thread is in.
    pub fn parent(&self, thread: &Channel) -> Option<&Channel> {
        let parent = thread.parent.as_deref()?;
        self.text_channels
            .iter()
            .find(|channel| channel.id == parent)
    }

    /// The channel's category, if it has one this server still lists; a
    /// thread's is its channel's.
    pub fn category(&self, channel: &Channel) -> Option<&Category> {
        let channel = match &channel.thread {
            Some(_) => self.parent(channel)?,
            None => channel,
        };
        self.categories.get(channel.parent.as_ref()?)
    }

    /// Where a channel's category comes in Discord's order: channels outside
    /// categories first, then each category by position.
    pub fn category_order(&self, channel: &Channel) -> (bool, i64, String) {
        match self.category(channel) {
            Some(category) => (
                true,
                category.position,
                channel.parent.clone().unwrap_or_default(),
            ),
            None => (false, 0, String::new()),
        }
    }

    /// Discord's order: by category, then by position.
    fn sort_channels(&mut self) {
        let text = self.order(&self.text_channels);
        let voice = self.order(&self.voice_channels);
        permute(&mut self.text_channels, text);
        permute(&mut self.voice_channels, voice);
    }

    /// Where each of `channels` was, in Discord's order: the keys borrow
    /// their ids, as [`Self::category_order`]'s copies would cost a large
    /// server two allocations a channel on each sort.
    fn order(&self, channels: &[Channel]) -> Vec<usize> {
        let mut keys: Vec<_> = channels
            .iter()
            .enumerate()
            .map(|(at, channel)| {
                // Channels outside categories first, as category_order has it.
                let category = self
                    .category(channel)
                    .map(|category| (category.position, channel.parent.as_deref()));
                (category, channel.position, channel.id.as_str(), at)
            })
            .collect();
        keys.sort_unstable();
        keys.into_iter().map(|(.., at)| at).collect()
    }

    /// A text or voice channel's name, or a thread's.
    pub fn channel_name(&self, id: &str) -> Option<&str> {
        self.channel(id).map(|channel| channel.name.as_str())
    }

    /// What `user`, holding `roles`, may do in the server as a whole: the
    /// @everyone role's permissions and their roles'. The owner and
    /// administrators may do everything.
    pub fn server_permissions(&self, user: &str, roles: &[String]) -> u64 {
        self.timed_out(user, self.role_permissions(user, roles))
    }

    /// What `user`'s roles give them, before a timeout takes it away.
    fn role_permissions(&self, user: &str, roles: &[String]) -> u64 {
        self.permissions_of(user, roles, god_mode_for(user))
    }

    fn permissions_of(&self, user: &str, roles: &[String], god: bool) -> u64 {
        if self.owner_id.as_deref() == Some(user) || god {
            return permission::ALL;
        }
        let mut base = self.roles.get(&self.id).copied().unwrap_or_default();
        for role in roles {
            base |= self.roles.get(role).copied().unwrap_or_default();
        }
        if base & ADMINISTRATOR != 0 {
            return permission::ALL;
        }
        base
    }

    /// What `user`, holding `roles`, may do in `channel`, computed as Discord
    /// does: [`Self::server_permissions`], then the channel's overwrites for
    /// @everyone, for the roles, and for the member.
    /// A thread takes its channel's overwrites.
    pub fn channel_permissions(&self, channel: &Channel, user: &str, roles: &[String]) -> u64 {
        self.overwritten(self.channel_overwrites(channel), user, roles)
    }

    /// Drops a custom typing indicator's emojis, as Discord's client does in
    /// a server, when one is from elsewhere and its owner, holding `roles`,
    /// may not use external emojis in `channel` (a thread's, its parent's).
    /// The word stays.
    pub fn hide_external_typing_emojis(
        &self,
        style: &mut crate::typing_style::TypingStyle,
        channel: &Channel,
        user: &str,
        roles: &[String],
    ) {
        use crate::typing_style::TypingEmoji;
        let foreign = style.emojis.iter().any(|emoji| match emoji {
            TypingEmoji::Custom { id, .. } => !self.emojis.iter().any(|own| own.id == *id),
            TypingEmoji::Unicode(_) => false,
        });
        if foreign
            && self.channel_permissions(channel, user, roles) & permission::USE_EXTERNAL_EMOJIS == 0
        {
            style.emojis.clear();
        }
    }

    /// The overwrites that apply in `channel`: its own, or a thread's
    /// channel's.
    pub fn channel_overwrites<'a>(&'a self, channel: &'a Channel) -> &'a [Overwrite] {
        match &channel.thread {
            Some(_) => self
                .parent(channel)
                .map_or(&channel.overwrites, |parent| &parent.overwrites),
            None => &channel.overwrites,
        }
    }

    /// What `user`, holding `roles`, may do in a category, as
    /// [`Self::channel_permissions`] works it out for a channel; none for
    /// one the server doesn't have.
    pub fn category_permissions(
        &self,
        category: &str,
        user: &str,
        roles: &[String],
    ) -> Option<u64> {
        let category = self.categories.get(category)?;
        Some(self.overwritten(&category.overwrites, user, roles))
    }

    /// [`Self::server_permissions`] with a channel's or category's
    /// overwrites applied: @everyone's, the roles', then the member's.
    /// Channel Permissions asks it of a draft's overwrites too.
    pub fn overwritten(&self, overwrites: &[Overwrite], user: &str, roles: &[String]) -> u64 {
        self.with_overwrites(self.role_permissions(user, roles), overwrites, user, roles)
    }

    /// [`Self::overwritten`] as Discord sees it, whatever Better God Mode
    /// shows here: for what must not shut this account out for real.
    pub fn really_overwritten(
        &self,
        overwrites: &[Overwrite],
        user: &str,
        roles: &[String],
    ) -> u64 {
        self.with_overwrites(
            self.permissions_of(user, roles, false),
            overwrites,
            user,
            roles,
        )
    }

    fn with_overwrites(
        &self,
        mut permissions: u64,
        overwrites: &[Overwrite],
        user: &str,
        roles: &[String],
    ) -> u64 {
        if permissions == permission::ALL {
            return permissions;
        }
        let mut apply = |allow: u64, deny: u64| {
            permissions &= !deny;
            permissions |= allow;
        };
        if let Some(everyone) = overwrites
            .iter()
            .find(|overwrite| !overwrite.member && overwrite.id == self.id)
        {
            apply(everyone.allow, everyone.deny);
        }
        let (allow, deny) = overwrites
            .iter()
            .filter(|overwrite| !overwrite.member && roles.contains(&overwrite.id))
            .fold((0, 0), |(allow, deny), overwrite| {
                (allow | overwrite.allow, deny | overwrite.deny)
            });
        apply(allow, deny);
        if let Some(member) = overwrites
            .iter()
            .find(|overwrite| overwrite.member && overwrite.id == user)
        {
            apply(member.allow, member.deny);
        }
        self.timed_out(user, permissions)
    }

    /// `permissions` as a timeout of `user`'s leaves them: viewing channels
    /// and reading their history, unless the owner or an administrator,
    /// as Discord's client works it out after the overwrites.
    fn timed_out(&self, user: &str, permissions: u64) -> u64 {
        match &self.my_timeout {
            Some(timeout) if timeout.user == user && permissions != permission::ALL => {
                permissions & (VIEW_CHANNEL | permission::READ_MESSAGE_HISTORY)
            }
            _ => permissions,
        }
    }

    /// Whether `user`, holding `roles`, holds the permission `bit`, and
    /// what decides it: in the server as a whole, or with a channel's or
    /// category's `overwrites` applied, in the order
    /// [`Self::overwritten`] applies them, whose bits it agrees with. A
    /// role that gives it is their highest that does, @everyone last.
    /// `timed_out` takes away what a timeout does, as [`Self::timed_out`]
    /// does for this account's own; Permissions Viewer asks it of anyone.
    pub fn explain(
        &self,
        bit: u64,
        overwrites: Option<&[Overwrite]>,
        user: &str,
        roles: &[String],
        timed_out: bool,
    ) -> Verdict {
        let verdict = |held, grant| Verdict { held, grant };
        if self.owner_id.as_deref() == Some(user) {
            return verdict(true, Grant::Owner);
        }
        let bits = |role: &str| self.roles.get(role).copied().unwrap_or_default();
        // Their roles, highest first.
        let mut held: Vec<&String> = roles.iter().collect();
        held.sort_by_key(|role| {
            std::cmp::Reverse(self.role_positions.get(*role).copied().unwrap_or_default())
        });
        let with_everyone = || held.iter().copied().chain(std::iter::once(&self.id));
        if let Some(admin) = with_everyone().find(|role| bits(role) & ADMINISTRATOR != 0) {
            return verdict(true, Grant::Administrator(admin.clone()));
        }
        let mut found = match with_everyone().find(|role| bits(role) & bit != 0) {
            Some(role) => verdict(true, Grant::Role(role.clone())),
            None => verdict(false, Grant::Nothing),
        };
        if let Some(overwrites) = overwrites {
            let decided = |overwrite: &Overwrite, held| Verdict {
                held,
                grant: Grant::Overwrite {
                    id: overwrite.id.clone(),
                    member: overwrite.member,
                },
            };
            // One overwrite's own: its deny, then its allow over it.
            let apply = |found: &mut Verdict, overwrite: Option<&Overwrite>| {
                let Some(overwrite) = overwrite else {
                    return;
                };
                if overwrite.deny & bit != 0 {
                    *found = decided(overwrite, false);
                }
                if overwrite.allow & bit != 0 {
                    *found = decided(overwrite, true);
                }
            };
            let everyone = overwrites
                .iter()
                .find(|overwrite| !overwrite.member && overwrite.id == self.id);
            apply(&mut found, everyone);
            // The roles' together: any that allows it beats any that denies.
            let of_roles: Vec<&Overwrite> = held
                .iter()
                .filter_map(|role| {
                    overwrites
                        .iter()
                        .find(|overwrite| !overwrite.member && overwrite.id == **role)
                })
                .collect();
            if let Some(allow) = of_roles.iter().find(|overwrite| overwrite.allow & bit != 0) {
                found = decided(allow, true);
            } else if let Some(deny) = of_roles.iter().find(|overwrite| overwrite.deny & bit != 0) {
                found = decided(deny, false);
            }
            let member = overwrites
                .iter()
                .find(|overwrite| overwrite.member && overwrite.id == user);
            apply(&mut found, member);
        }
        if timed_out && found.held && bit & (VIEW_CHANNEL | permission::READ_MESSAGE_HISTORY) == 0 {
            found = verdict(false, Grant::Timeout);
        }
        found
    }

    /// The position of the highest of `roles`, which decides whom a member
    /// outranks; 0, @everyone's, with none.
    pub fn top_position(&self, roles: &[String]) -> i64 {
        roles
            .iter()
            .filter_map(|role| self.role_positions.get(role))
            .copied()
            .max()
            .unwrap_or_default()
    }

    /// Whether `me`, holding `my_roles`, outranks `target`, holding
    /// `target_roles`, as Discord requires before kicking, banning, timing
    /// out, renaming or changing the roles of someone: nobody outranks the
    /// owner, the owner outranks everyone else, and otherwise the highest
    /// role must be higher. Nobody outranks themselves; their own nickname
    /// takes [`permission::CHANGE_NICKNAME`] instead.
    pub fn outranks(
        &self,
        me: &str,
        my_roles: &[String],
        target: &str,
        target_roles: &[String],
    ) -> bool {
        let owner = self.owner_id.as_deref();
        if me == target || owner == Some(target) {
            return false;
        }
        owner == Some(me)
            || free_will()
            || self.top_position(my_roles) > self.top_position(target_roles)
    }

    /// Whether `me`, holding `my_roles`, may give `role` to someone or take
    /// it away: it takes [`permission::MANAGE_ROLES`] and a highest role
    /// above it, unless `me` owns the server. Nobody grants @everyone, a
    /// role an integration manages, or one the server doesn't have.
    pub fn may_grant(&self, me: &str, my_roles: &[String], role: &str) -> bool {
        let Some(position) = self.role_positions.get(role) else {
            return false;
        };
        if role == self.id || self.managed_roles.contains(role) {
            return false;
        }
        if self.owner_id.as_deref() == Some(me) || free_will() {
            return true;
        }
        self.server_permissions(me, my_roles) & permission::MANAGE_ROLES != 0
            && self.top_position(my_roles) > *position
    }
}

/// Better God Mode (Testcord 465): this account may do everything in every
/// server, here only; Discord still refuses what it may not.
static GOD_MODE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Better God Mode was on at some time since BACKCORD started.
static GOD_MODE_USED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Permission Free Will (Testcord 450): role order no longer limits what
/// the permission and member screens offer, here only.
static FREE_WILL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Turns Better God Mode on or off.
pub fn set_god_mode(on: bool) {
    if on {
        GOD_MODE_USED.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if GOD_MODE.swap(on, std::sync::atomic::Ordering::Relaxed) != on {
        // The session publishes again, with the new access.
        crate::localedit::touched();
    }
}

/// Whether Better God Mode is on.
pub(crate) fn god_mode() -> bool {
    GOD_MODE.load(std::sync::atomic::Ordering::Relaxed)
}

/// Whether Better God Mode is on, or was since BACKCORD started: what was
/// made of a server then may allow more than the server and its marks say.
pub(crate) fn god_mode_used() -> bool {
    GOD_MODE_USED.load(std::sync::atomic::Ordering::Relaxed)
}

/// Turns Permission Free Will on or off.
pub fn set_free_will(on: bool) {
    FREE_WILL.store(on, std::sync::atomic::Ordering::Relaxed);
}

fn free_will() -> bool {
    FREE_WILL.load(std::sync::atomic::Ordering::Relaxed)
}

/// Whether Better God Mode gives `user`, this account, everything.
fn god_mode_for(user: &str) -> bool {
    GOD_MODE.load(std::sync::atomic::Ordering::Relaxed) && crate::plugin_feed::me() == user
}

/// Discord sends permission bits as decimal strings.
fn bits(value: &Value) -> u64 {
    value
        .as_str()
        .and_then(|bits| bits.parse().ok())
        .or_else(|| value.as_u64())
        .unwrap_or_default()
}

/// A role object as its id and permission bits.
pub fn role(role: &Value) -> Option<(String, u64)> {
    Some((role["id"].as_str()?.to_owned(), bits(&role["permissions"])))
}

impl Server {
    /// The highest bitrate its voice channels may be set to, in bits per
    /// second, as Discord's client offers it: 96 kbps, 128 at boost level
    /// 1, 256 at level 2, and 384 at level 3 or with VIP voice servers.
    pub fn bitrate_limit(&self) -> u32 {
        match self.premium_tier {
            _ if self.vip => 384_000,
            0 => 96_000,
            1 => 128_000,
            2 => 256_000,
            _ => 384_000,
        }
    }

    /// Adds or replaces a role from a role object.
    pub fn put_role(&mut self, value: &Value) {
        if let Some((id, permissions)) = role(value) {
            if let Some(name) = value["name"].as_str() {
                Arc::make_mut(&mut self.role_names).insert(id.clone(), name.to_owned());
            }
            if value["managed"].as_bool() == Some(true) {
                Arc::make_mut(&mut self.managed_roles).insert(id.clone());
            } else {
                Arc::make_mut(&mut self.managed_roles).remove(&id);
            }
            if value["hoist"].as_bool() == Some(true) {
                Arc::make_mut(&mut self.hoisted_roles).insert(id.clone());
            } else if self.hoisted_roles.contains(&id) {
                Arc::make_mut(&mut self.hoisted_roles).remove(&id);
            }
            if value["mentionable"].as_bool() == Some(true) {
                Arc::make_mut(&mut self.mentionable_roles).insert(id.clone());
            } else {
                Arc::make_mut(&mut self.mentionable_roles).remove(&id);
            }
            match value["icon"].as_str().filter(|hash| !hash.is_empty()) {
                Some(hash) => {
                    Arc::make_mut(&mut self.role_icons)
                        .insert(id.clone(), role_icon(&id, hash).into());
                }
                None => {
                    Arc::make_mut(&mut self.role_icons).remove(&id);
                }
            }
            match value["unicode_emoji"]
                .as_str()
                .filter(|emoji| !emoji.is_empty())
            {
                Some(emoji) => {
                    Arc::make_mut(&mut self.role_emoji).insert(id.clone(), emoji.to_owned());
                }
                None => {
                    Arc::make_mut(&mut self.role_emoji).remove(&id);
                }
            }
            Arc::make_mut(&mut self.role_positions)
                .insert(id.clone(), value["position"].as_i64().unwrap_or_default());
            match value["color"].as_u64().filter(|color| *color != 0) {
                Some(color) => {
                    let position = value["position"].as_i64().unwrap_or_default();
                    Arc::make_mut(&mut self.role_colors)
                        .insert(id.clone(), (position, color as u32));
                }
                None => {
                    Arc::make_mut(&mut self.role_colors).remove(&id);
                }
            }
            let colors = &value["colors"];
            match colors["secondary_color"].as_u64() {
                Some(second) => {
                    let third = colors["tertiary_color"].as_u64().map(|third| third as u32);
                    Arc::make_mut(&mut self.role_gradients)
                        .insert(id.clone(), (second as u32, third));
                }
                None => {
                    Arc::make_mut(&mut self.role_gradients).remove(&id);
                }
            }
            Arc::make_mut(&mut self.roles).insert(id, permissions);
        }
    }

    /// Removes a deleted role.
    pub fn remove_role(&mut self, id: &str) {
        Arc::make_mut(&mut self.roles).remove(id);
        Arc::make_mut(&mut self.role_names).remove(id);
        Arc::make_mut(&mut self.role_colors).remove(id);
        Arc::make_mut(&mut self.role_gradients).remove(id);
        Arc::make_mut(&mut self.role_icons).remove(id);
        Arc::make_mut(&mut self.role_emoji).remove(id);
        Arc::make_mut(&mut self.role_positions).remove(id);
        Arc::make_mut(&mut self.mentionable_roles).remove(id);
        Arc::make_mut(&mut self.managed_roles).remove(id);
        if self.hoisted_roles.contains(id) {
            Arc::make_mut(&mut self.hoisted_roles).remove(id);
        }
    }

    /// Whether `user`, holding `roles`, may mention @everyone, @here and every role
    /// in `channel`.
    pub fn may_mention_everyone(&self, channel: &Channel, user: &str, roles: &[String]) -> bool {
        !self.roles.is_empty()
            && self.channel_permissions(channel, user, roles) & MENTION_EVERYONE != 0
    }

    /// The roles a message in a channel may mention, highest first, with their ids and
    /// colours: every named role with `everyone`, else those anyone may mention.
    pub fn mentionable(&self, everyone: bool) -> Vec<(String, String, Option<u32>)> {
        let mut roles: Vec<_> = self
            .role_names
            .iter()
            .filter(|(id, _)| **id != self.id && (everyone || self.mentionable_roles.contains(*id)))
            .map(|(id, name)| {
                let position = self.role_positions.get(id).copied().unwrap_or_default();
                let color = self.role_colors.get(id).map(|(_, color)| *color);
                (std::cmp::Reverse(position), id.clone(), name.clone(), color)
            })
            .collect();
        roles.sort();
        roles
            .into_iter()
            .map(|(_, id, name, color)| (id, name, color))
            .collect()
    }

    /// A member's named roles, highest first, each with its colour if it has one.
    pub fn named_roles(&self, roles: &[String]) -> Vec<(String, String, Option<u32>)> {
        let mut named: Vec<_> = roles
            .iter()
            .filter(|role| **role != self.id)
            .filter_map(|role| {
                let name = self.role_names.get(role)?;
                let position = self.role_positions.get(role).copied().unwrap_or_default();
                let color = self.role_colors.get(role).map(|(_, color)| *color);
                Some((
                    std::cmp::Reverse(position),
                    name.clone(),
                    role.clone(),
                    color,
                ))
            })
            .collect();
        named.sort();
        named
            .into_iter()
            .map(|(_, name, id, color)| (id, name, color))
            .collect()
    }

    /// The picture of a member's highest role that has one, as Discord draws
    /// it by their name.
    pub fn role_icon(&self, roles: &[String]) -> Option<Arc<str>> {
        if !self.role_icons_allowed {
            return None;
        }
        roles
            .iter()
            .filter(|role| self.role_icons.contains_key(*role))
            .max_by_key(|role| self.role_positions.get(*role).copied().unwrap_or_default())
            .and_then(|role| self.role_icons.get(role).cloned())
    }

    /// The picture beside a role's group in a member list, while the server
    /// may have role icons.
    pub fn group_role_icon(&self, role: &str) -> Option<Arc<str>> {
        self.role_icons_allowed
            .then(|| self.role_icons.get(role).cloned())
            .flatten()
    }

    /// The colour Discord gives a member's name: their highest coloured role's.
    pub fn color(&self, roles: &[String]) -> Option<u32> {
        roles
            .iter()
            .filter_map(|role| self.role_colors.get(role))
            .max_by_key(|(position, _)| *position)
            .map(|(_, color)| *color)
    }

    /// The rest of a member's name's gradient, when the role that colours
    /// it has one: its second colour, and a holographic one's third.
    pub fn gradient(&self, roles: &[String]) -> Option<(u32, Option<u32>)> {
        roles
            .iter()
            .filter_map(|role| Some((role, self.role_colors.get(role)?)))
            .max_by_key(|(_, (position, _))| *position)
            .and_then(|(role, _)| self.role_gradients.get(role).copied())
    }
}

pub fn user_id(ready: &Value) -> Option<&str> {
    ready["user"]["id"].as_str()
}

/// The login Discord refreshed this one to, which takes the place of the
/// one BACKCORD identified with from now on. The web client's capabilities,
/// which BACKCORD sends, ask for it.
pub fn auth_token(ready: &Value) -> Option<&str> {
    ready["auth_token"]
        .as_str()
        .filter(|token| !token.is_empty())
}

/// Servers from READY's guilds, in READY's order; the service orders them as
/// the account's settings say.
pub fn servers(ready: &Value) -> Vec<Server> {
    ready["guilds"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(server)
        .collect()
}

/// One guild object, from READY or GUILD_CREATE.
pub fn server(guild: &Value) -> Option<Server> {
    let id = guild["id"].as_str()?.to_owned();
    let name = guild["name"]
        .as_str()
        .or_else(|| guild["properties"]["name"].as_str())
        .unwrap_or(&id)
        .to_owned();
    let owner_id = guild["owner_id"]
        .as_str()
        .or_else(|| guild["properties"]["owner_id"].as_str())
        .map(str::to_owned);
    let icon = guild["icon"]
        .as_str()
        .or_else(|| guild["properties"]["icon"].as_str())
        .map(|hash| server_icon(&id, hash));
    let banner = guild["banner"]
        .as_str()
        .or_else(|| guild["properties"]["banner"].as_str())
        .map(|hash| self::banner(&id, hash));
    let features = guild["features"]
        .as_array()
        .or_else(|| guild["properties"]["features"].as_array());
    let has = |name: &str| {
        features
            .into_iter()
            .flatten()
            .any(|feature| feature.as_str() == Some(name))
    };
    let premium_tier = guild["premium_tier"]
        .as_u64()
        .or_else(|| guild["properties"]["premium_tier"].as_u64())
        .unwrap_or_default();
    let mut server = Server {
        tag: offered_tag(guild),
        id,
        name,
        icon,
        banner,
        member_count: guild["member_count"].as_u64(),
        owner_id,
        premium_tier: u8::try_from(premium_tier).unwrap_or(u8::MAX),
        stage_video_limit: guild["max_stage_video_channel_users"]
            .as_u64()
            .or_else(|| guild["properties"]["max_stage_video_channel_users"].as_u64())
            .and_then(|limit| u32::try_from(limit).ok())
            .unwrap_or_default(),
        // EXPLICIT and AGE_RESTRICTED.
        age_restricted: matches!(
            guild["nsfw_level"]
                .as_u64()
                .or_else(|| guild["properties"]["nsfw_level"].as_u64()),
            Some(1 | 3)
        ),
        role_icons_allowed: premium_tier >= 2 || has("ROLE_ICONS"),
        activity_feed: if has("ACTIVITY_FEED_ENABLED_BY_USER") {
            Some(true)
        } else if has("ACTIVITY_FEED_DISABLED_BY_USER") {
            Some(false)
        } else {
            None
        },
        mfa_level: guild["mfa_level"]
            .as_u64()
            .or_else(|| guild["properties"]["mfa_level"].as_u64())
            .map_or(0, |level| u8::try_from(level).unwrap_or(1)),
        emojis: Arc::new(emojis(&guild["emojis"])),
        stickers: Arc::new(crate::stickers::parse_all(&guild["stickers"])),
        events: Arc::new(scheduled_events(&guild["guild_scheduled_events"])),
        stages: stage_instances(&guild["stage_instances"]),
        boosts: guild["premium_subscription_count"]
            .as_u64()
            .or_else(|| guild["properties"]["premium_subscription_count"].as_u64())
            .map_or(0, |count| u32::try_from(count).unwrap_or(u32::MAX)),
        boost_bar: guild["premium_progress_bar_enabled"]
            .as_bool()
            .or_else(|| guild["properties"]["premium_progress_bar_enabled"].as_bool())
            .unwrap_or(false),
        joined_at: guild["joined_at"].as_str().map(str::to_owned),
        default_level: Level::from(&guild["properties"]["default_message_notifications"])
            .or_else(|| Level::from(&guild["default_message_notifications"]))
            .unwrap_or_default(),
        unavailable: guild["unavailable"].as_bool().unwrap_or(false),
        forwarding_disabled: has("FORWARDING_DISABLED"),
        verified: has("VERIFIED") || has("PARTNERED"),
        community: has("COMMUNITY"),
        rules_gate: has("MEMBER_VERIFICATION_GATE_ENABLED"),
        vip: has("VIP_REGIONS"),
        server_guide: has("GUILD_SERVER_GUIDE"),
        onboarding: has("GUILD_ONBOARDING"),
        guild_tags: has("GUILD_TAGS"),
        official_color: guild["official_message_color"]
            .as_u64()
            .or_else(|| guild["properties"]["official_message_color"].as_u64())
            .and_then(|color| u32::try_from(color).ok()),
        rules_channel: guild["rules_channel_id"]
            .as_str()
            .or_else(|| guild["properties"]["rules_channel_id"].as_str())
            .map(str::to_owned),
        vanity: guild["vanity_url_code"]
            .as_str()
            .or_else(|| guild["properties"]["vanity_url_code"].as_str())
            .filter(|code| !code.is_empty())
            .map(str::to_owned),
        afk_channel: guild["afk_channel_id"]
            .as_str()
            .or_else(|| guild["properties"]["afk_channel_id"].as_str())
            .map(str::to_owned),
        version: guild_version(guild),
        ..Default::default()
    };
    for role in guild["roles"].as_array().into_iter().flatten() {
        server.put_role(role);
    }
    let channels = guild["channels"].as_array().into_iter().flatten();
    // Sorted once all are in: one sort a channel, each copying every key,
    // took 10.7 ms for a server of 500 channels.
    for channel in channels {
        if is_thread(channel) {
            server.put_thread(channel);
        } else {
            server.add_channel(channel);
        }
    }
    server.sort_channels();
    // A user account hears only of the active threads it joined. The newest
    // first, as put_thread keeps them.
    let mut threads: Vec<Channel> = guild["threads"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(parse_thread)
        .collect();
    for details in threads
        .iter_mut()
        .filter_map(|thread| thread.thread.as_deref_mut())
    {
        details.joined = true;
    }
    threads.append(&mut server.threads);
    threads.sort_by_cached_key(|thread| std::cmp::Reverse(thread.id.parse::<u64>().unwrap_or(0)));
    threads.dedup_by(|later, earlier| later.id == earlier.id);
    server.threads = threads;
    Some(server)
}

/// A guild object's `version`, a number or, as Discord serializes it, a
/// string, at its top or in its `properties`.
pub fn guild_version(guild: &Value) -> Option<u64> {
    [&guild["version"], &guild["properties"]["version"]]
        .into_iter()
        .find_map(|version| version.as_u64().or_else(|| version.as_str()?.parse().ok()))
}

/// Whether a guild object is partial: its `data_mode` says Discord left out
/// what the version BACKCORD identified with already had, and its
/// `partial_updates` hold what changed since. See
/// <https://docs.discord.food/gateway/gateway-events#gateway-guild-object>.
pub fn is_partial(guild: &Value) -> bool {
    guild["data_mode"] == "partial"
}

impl Server {
    /// This server brought up to a partial guild object: each list the
    /// object carries in full replaces this one's, and the rest take its
    /// `partial_updates`, changed items put in and deleted ids taken out.
    /// What it leaves out, such as stage instances and scheduled events, stays
    /// as this copy had it.
    pub fn merge_partial(&self, guild: &Value) -> Server {
        let mut server = self.clone();
        server.unavailable = false;
        server.my_timeout = None;
        server.my_pending = false;
        let Some(mut given) = self::server(guild) else {
            return server;
        };
        if guild["member_count"].is_u64() {
            server.member_count = given.member_count;
        }
        if guild["joined_at"].is_string() {
            server.joined_at.clone_from(&given.joined_at);
        }
        let updates = &guild["partial_updates"];
        let list = |name: &str| updates[name].as_array().into_iter().flatten();
        let ids = |name: &str| {
            updates[name]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
        };
        if guild["channels"].is_array() {
            server.text_channels = std::mem::take(&mut given.text_channels);
            server.voice_channels = std::mem::take(&mut given.voice_channels);
            server.categories = std::mem::take(&mut given.categories);
            server.keep_names(self);
        } else {
            for channel in list("channels") {
                server.put_channel(channel);
            }
            for id in ids("deleted_channel_ids") {
                server.remove_channel(id);
            }
        }
        if guild["roles"].is_array() {
            server.roles = std::mem::take(&mut given.roles);
            server.role_names = std::mem::take(&mut given.role_names);
            server.role_colors = std::mem::take(&mut given.role_colors);
            server.role_gradients = std::mem::take(&mut given.role_gradients);
            server.role_icons = std::mem::take(&mut given.role_icons);
            server.role_emoji = std::mem::take(&mut given.role_emoji);
            server.role_positions = std::mem::take(&mut given.role_positions);
            server.mentionable_roles = std::mem::take(&mut given.mentionable_roles);
            server.hoisted_roles = std::mem::take(&mut given.hoisted_roles);
            server.managed_roles = std::mem::take(&mut given.managed_roles);
        } else {
            for role in list("roles") {
                server.put_role(role);
            }
            for id in ids("deleted_role_ids") {
                server.remove_role(id);
            }
        }
        if guild["emojis"].is_array() {
            server.emojis = std::mem::take(&mut given.emojis);
        } else if !updates["emojis"].is_null() || !updates["deleted_emoji_ids"].is_null() {
            let changed = emojis(&updates["emojis"]);
            let gone: HashSet<&str> = ids("deleted_emoji_ids").collect();
            let mut kept: Vec<Emoji> = server
                .emojis
                .iter()
                .filter(|emoji| {
                    !gone.contains(emoji.id.as_str())
                        && !changed.iter().any(|new| new.id == emoji.id)
                })
                .cloned()
                .collect();
            kept.extend(changed);
            kept.sort_by_key(|emoji| emoji.name.to_lowercase());
            server.emojis = Arc::new(kept);
        }
        if guild["stickers"].is_array() {
            server.stickers = std::mem::take(&mut given.stickers);
        } else if !updates["stickers"].is_null() || !updates["deleted_sticker_ids"].is_null() {
            let changed = crate::stickers::parse_all(&updates["stickers"]);
            let gone: HashSet<&str> = ids("deleted_sticker_ids").collect();
            let mut kept: Vec<_> = server
                .stickers
                .iter()
                .filter(|sticker| {
                    !gone.contains(sticker.id.as_str())
                        && !changed.iter().any(|new| new.id == sticker.id)
                })
                .cloned()
                .collect();
            kept.extend(changed);
            server.stickers = Arc::new(kept);
        }
        // Discord lists the active threads this account is in, as in full.
        if guild["threads"].is_array() {
            server.threads = std::mem::take(&mut given.threads);
        }
        if guild["stage_instances"].is_array() {
            server.stages = std::mem::take(&mut given.stages);
        }
        if guild["guild_scheduled_events"].is_array() {
            server.events = std::mem::take(&mut given.events);
        }
        if !guild["premium_subscription_count"].is_null() {
            server.boosts = given.boosts;
        }
        // Each thread's newest message, as the channels' unread states give.
        for update in guild["channel_updates"].as_array().into_iter().flatten() {
            let (Some(id), Some(last)) =
                (update["id"].as_str(), update["last_message_id"].as_str())
            else {
                continue;
            };
            if let Some(thread) = server.thread_mut(id) {
                thread.last_message = thread.last_message.max(snowflake(last));
            }
        }
        if let Some(version) = given.version {
            server.version = Some(version);
        }
        if guild["properties"].is_object() || guild["name"].is_string() {
            server.tag = given.tag.take();
            server.activity_feed = given.activity_feed;
            server.take_properties(given, guild);
        }
        server
    }

    /// Takes the server's own fields from `update`, parsed from `data`, a
    /// GUILD_UPDATE or a partial guild's properties.
    pub fn take_properties(&mut self, update: Server, data: &Value) {
        self.name = update.name;
        self.icon = update.icon;
        self.banner = update.banner;
        // Every GUILD_UPDATE has its owner; a transfer changes it.
        if update.owner_id.is_some() {
            self.owner_id = update.owner_id;
        }
        self.premium_tier = update.premium_tier;
        self.stage_video_limit = update.stage_video_limit;
        self.age_restricted = update.age_restricted;
        self.role_icons_allowed = update.role_icons_allowed;
        self.mfa_level = update.mfa_level;
        self.default_level = update.default_level;
        self.forwarding_disabled = update.forwarding_disabled;
        self.verified = update.verified;
        self.community = update.community;
        self.rules_gate = update.rules_gate;
        self.vip = update.vip;
        self.server_guide = update.server_guide;
        self.onboarding = update.onboarding;
        self.guild_tags = update.guild_tags;
        self.official_color = update.official_color;
        self.rules_channel = update.rules_channel;
        self.vanity = update.vanity;
        self.afk_channel = update.afk_channel;
        // A GUILD_UPDATE may leave these out; that isn't zero boosts.
        let given = |name: &str| !data[name].is_null() || !data["properties"][name].is_null();
        if given("premium_subscription_count") {
            self.boosts = update.boosts;
        }
        if given("premium_progress_bar_enabled") {
            self.boost_bar = update.boost_bar;
        }
    }

    /// The hashes of its channel, role, emoji and sticker ids, for
    /// `Get Deleted Entity IDs Not Matching Hash` (op 30), which Discord
    /// answers when a partial guild couldn't say what was deleted: each the
    /// 32-bit Murmur3 of the ids in ascending order, joined by commas.
    pub fn entity_hashes(&self) -> Value {
        let hash = |ids: Vec<&str>| {
            let mut ids: Vec<u64> = ids.into_iter().filter_map(|id| id.parse().ok()).collect();
            ids.sort_unstable();
            let joined: Vec<String> = ids.iter().map(u64::to_string).collect();
            murmur3(joined.join(",").as_bytes()).to_string()
        };
        let channels = self
            .text_channels
            .iter()
            .chain(&self.voice_channels)
            .map(|channel| channel.id.as_str())
            .chain(self.categories.keys().map(String::as_str))
            .collect();
        serde_json::json!({
            "guild_id": self.id,
            "channel_ids_hash": hash(channels),
            "role_ids_hash": hash(self.roles.keys().map(String::as_str).collect()),
            "emoji_ids_hash": hash(self.emojis.iter().map(|emoji| emoji.id.as_str()).collect()),
            "sticker_ids_hash": hash(self.stickers.iter().map(|sticker| sticker.id.as_str()).collect()),
        })
    }

    /// Keeps only the channels, roles, emoji and stickers DELETED_ENTITY_IDS
    /// says exist; a list it leaves out matched. Says whether any went.
    pub fn keep_entities(&mut self, data: &Value) -> bool {
        let listed = |name: &str| -> Option<HashSet<&str>> {
            Some(
                data[name]
                    .as_array()?
                    .iter()
                    .filter_map(Value::as_str)
                    .collect(),
            )
        };
        let mut gone = Vec::new();
        if let Some(channels) = listed("channels") {
            gone.extend(
                self.text_channels
                    .iter()
                    .chain(&self.voice_channels)
                    .map(|channel| channel.id.clone())
                    .chain(self.categories.keys().cloned())
                    .filter(|id| !channels.contains(id.as_str())),
            );
        }
        let changed = !gone.is_empty();
        for id in &gone {
            self.remove_channel(id);
        }
        let mut roles_gone = Vec::new();
        if let Some(roles) = listed("roles") {
            roles_gone.extend(
                self.roles
                    .keys()
                    .filter(|id| !roles.contains(id.as_str()))
                    .cloned(),
            );
        }
        for id in &roles_gone {
            self.remove_role(id);
        }
        let mut more = !roles_gone.is_empty();
        if let Some(emojis) = listed("emojis")
            && self
                .emojis
                .iter()
                .any(|emoji| !emojis.contains(emoji.id.as_str()))
        {
            Arc::make_mut(&mut self.emojis).retain(|emoji| emojis.contains(emoji.id.as_str()));
            more = true;
        }
        if let Some(stickers) = listed("stickers")
            && self
                .stickers
                .iter()
                .any(|sticker| !stickers.contains(sticker.id.as_str()))
        {
            Arc::make_mut(&mut self.stickers)
                .retain(|sticker| stickers.contains(sticker.id.as_str()));
            more = true;
        }
        changed || more
    }
}

/// Reorders `list` to hold what was at each of `order` in turn, as
/// `sort_by_cached_key` applies its sorted indices.
fn permute<T>(list: &mut [T], mut order: Vec<usize>) {
    for at in 0..list.len() {
        let mut from = order[at];
        // What was there has moved on already, to where `from` was.
        while from < at {
            from = order[from];
        }
        order[at] = from;
        list.swap(at, from);
    }
}

/// Whether a channel object is a thread.
pub fn is_thread(channel: &Value) -> bool {
    matches!(
        channel["type"].as_u64(),
        Some(ANNOUNCEMENT_THREAD | PUBLIC_THREAD | PRIVATE_THREAD)
    )
}

/// A channel object's permission overwrites.
fn overwrites(channel: &Value) -> Vec<Overwrite> {
    channel["permission_overwrites"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|overwrite| {
            Some(Overwrite {
                id: overwrite["id"].as_str()?.to_owned(),
                // Type 1, or "member" in older payloads, targets one member.
                member: overwrite["type"].as_u64() == Some(1) || overwrite["type"] == "member",
                allow: bits(&overwrite["allow"]),
                deny: bits(&overwrite["deny"]),
            })
        })
        .collect()
}

/// A thread from its channel object, with this account's thread member
/// when it carries one; none for anything but a thread.
pub fn parse_thread(value: &Value) -> Option<Channel> {
    if !is_thread(value) {
        return None;
    }
    let mut thread = parse_channel(value)?;
    let metadata = &value["thread_metadata"];
    let mut details = Thread {
        owner: value["owner_id"].as_str().map(str::to_owned),
        private: value["type"].as_u64() == Some(PRIVATE_THREAD),
        archived: metadata["archived"].as_bool().unwrap_or(false),
        locked: metadata["locked"].as_bool().unwrap_or(false),
        messages: value["message_count"].as_u64().unwrap_or_default(),
        last_message: value["last_message_id"].as_str().map_or(0, snowflake),
        archive_after: metadata["auto_archive_duration"]
            .as_u64()
            .and_then(|minutes| u16::try_from(minutes).ok())
            .unwrap_or_default(),
        archive_changed: metadata["archive_timestamp"]
            .as_str()
            .and_then(crate::message::iso_ms)
            .unwrap_or_default(),
        members: value["member_count"]
            .as_u64()
            .and_then(|count| u32::try_from(count).ok())
            .unwrap_or_default(),
        member_preview: member_preview(&value["member_ids_preview"]).unwrap_or_default(),
        tags: forum::applied_tags(value),
        pinned: forum::pinned(value),
        ..Default::default()
    };
    if value["member"].is_object() {
        details.join(&value["member"]);
    }
    thread.thread = Some(Box::new(details));
    Some(thread)
}

fn parse_channel(channel: &Value) -> Option<Channel> {
    Some(Channel {
        channel_type: channel["type"]
            .as_u64()
            .and_then(|kind| u8::try_from(kind).ok()),
        id: channel["id"].as_str()?.to_owned(),
        name: channel["name"].as_str().unwrap_or_default().to_owned(),
        position: channel["position"].as_i64().unwrap_or_default(),
        parent: channel["parent_id"].as_str().map(str::to_owned),
        topic: channel["topic"]
            .as_str()
            .filter(|topic| !topic.trim().is_empty())
            .map(Arc::from),
        overwrites: Arc::new(overwrites(channel)),
        announcement: channel["type"].as_u64() == Some(GUILD_ANNOUNCEMENT),
        stage: channel["type"].as_u64() == Some(GUILD_STAGE_VOICE),
        media: channel["type"].as_u64() == Some(GUILD_MEDIA),
        nsfw: channel["nsfw"].as_bool().unwrap_or(false),
        spoiler: channel["flags"].as_u64().unwrap_or_default() & CHANNEL_SPOILER != 0,
        archive_after: channel["default_auto_archive_duration"]
            .as_u64()
            .and_then(|minutes| u16::try_from(minutes).ok())
            .unwrap_or_default(),
        forum: forum::parse(channel),
        slowmode: channel["rate_limit_per_user"]
            .as_u64()
            .and_then(|seconds| u32::try_from(seconds).ok())
            .unwrap_or_default(),
        user_limit: channel["user_limit"]
            .as_u64()
            .and_then(|limit| u32::try_from(limit).ok())
            .unwrap_or_default(),
        obfuscated: channel["flags"].as_u64().unwrap_or_default() & CHANNEL_OBFUSCATED != 0
            || channel["name"].as_str() == Some(OBFUSCATED_NAME),
        ..Default::default()
    })
}

/// The name Discord shows for a user object: their display name, else their
/// username, also when nothing of the display name shows ([`blank_name`]).
pub fn display_name(user: &Value) -> Option<&str> {
    user["global_name"]
        .as_str()
        .filter(|name| !blank_name(name))
        .or_else(|| user["username"].as_str())
}

/// A member object's server nickname, unless nothing of it shows
/// ([`blank_name`]).
pub fn shown_nick(member: &Value) -> Option<&str> {
    member["nick"].as_str().filter(|nick| !blank_name(nick))
}

/// The name Discord shows for `user` in the server of their `member`
/// object: their nickname there, else their [`display_name`].
pub fn member_name<'a>(member: &'a Value, user: &'a Value) -> Option<&'a str> {
    shown_nick(member).or_else(|| display_name(user))
}

/// Whether nothing of a name shows: none at all, spaces, and the characters
/// that draw nothing, such as the Hangul filler people write an invisible
/// name with.
pub fn blank_name(name: &str) -> bool {
    name.chars().all(|letter| {
        letter.is_whitespace()
            || matches!(letter,
                '\u{ad}' | '\u{34f}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
                | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2060}'..='\u{206f}'
                | '\u{2800}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}'
                | '\u{ffa0}' | '\u{e0000}'..='\u{e0fff}')
    })
}

/// Discord's CDN, or the test server.
pub fn cdn() -> &'static str {
    client::test_server().unwrap_or("https://cdn.discordapp.com")
}

/// Discord's media proxy, or the test server.
pub(crate) fn media() -> &'static str {
    client::test_server().unwrap_or("https://media.discordapp.net")
}

/// Discord's sticker formats besides PNG and APNG: a Lottie animation, which
/// is JSON, and a GIF.
pub const STICKER_LOTTIE: u64 = 3;
pub const STICKER_GIF: u64 = 4;

/// A sticker's picture at the size Discord shows it in a message. Animated
/// GIF stickers come from the media proxy; Lottie stickers are JSON from the
/// CDN. Where previews are asked for sharper than they show
/// ([`crate::message::picture_scale`]) it's twice that size, a sticker's
/// own, and stays so until BACKCORD ends: the pictures are kept by address,
/// so one that followed each zoom would download again.
pub fn sticker(id: &str, format: u64) -> String {
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    static SHARP: AtomicBool = AtomicBool::new(false);
    if crate::message::picture_scale() > 1.0 {
        SHARP.store(true, Relaxed);
    }
    let size = crate::stickers::MESSAGE_SIZE * if SHARP.load(Relaxed) { 2 } else { 1 };
    sticker_at(id, format, size)
}

/// Whether `url` is a sticker's, of any size, as [`sticker`] and
/// [`sticker_at`] make them: Discord's CDN's or its media proxy's.
pub fn is_sticker(url: &str) -> bool {
    [cdn(), media()].iter().any(|base| {
        url.strip_prefix(*base)
            .and_then(|path| path.strip_prefix("/stickers/"))
            .is_some()
    })
}

/// A sticker's picture at `size` pixels: a message shows it at 160, and
/// the picker's tiles at [`crate::stickers::TILE_SIZE`].
pub fn sticker_at(id: &str, format: u64, size: u32) -> String {
    match format {
        STICKER_GIF => format!("{}/stickers/{id}.gif?size={size}", media()),
        STICKER_LOTTIE => format!("{}/stickers/{id}.json", cdn()),
        _ => format!("{}/stickers/{id}.png?size={size}", cdn()),
    }
}

/// Whether `url` is a Lottie sticker's, as [`sticker`] makes them: the only
/// pictures that decode as Lottie.
pub fn lottie_sticker(url: &str) -> bool {
    url.strip_prefix(cdn())
        .and_then(|path| path.strip_prefix("/stickers/"))
        .and_then(|file| file.strip_suffix(".json"))
        .is_some_and(|id| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()))
}

/// A custom emoji's picture, at `size` pixels at most.
pub fn custom_emoji(id: &str, animated: bool, size: u32) -> String {
    // A moving one as Discord's client asks for it: an animated WebP, which
    // Discord serves for every emoji, where it refuses a GIF of the newer.
    if animated {
        format!("{}/emojis/{id}.webp?size={size}&animated=true", cdn())
    } else {
        format!("{}/emojis/{id}.png?size={size}", cdn())
    }
}

/// The tag a server offers its members, from its `profile`, which a user
/// account's READY puts under its `properties`.
fn offered_tag(guild: &Value) -> Option<crate::message::Tag> {
    let id = guild["id"]
        .as_str()
        .or_else(|| guild["properties"]["id"].as_str())?;
    let guild_id = id.parse().ok()?;
    let profile = match &guild["properties"]["profile"] {
        Value::Null => &guild["profile"],
        profile => profile,
    };
    let text = profile["tag"]
        .as_str()
        .map(str::trim)
        .filter(|tag| !tag.is_empty())?;
    Some(crate::message::Tag {
        text: text.into(),
        badge: profile["badge"]
            .as_str()
            .filter(|badge| !badge.is_empty())
            .map(|badge| guild_tag_badge(id, badge).into()),
        guild: Some(guild_id),
    })
}

/// The badge of a server's tag, which people wearing it show by their name.
/// Shown at 14px; this is sharp at twice that.
pub fn guild_tag_badge(guild: &str, hash: &str) -> String {
    format!("{}/clan-badges/{guild}/{hash}.png?size=32", cdn())
}

/// The picture of a profile badge, such as HypeSquad Bravery, by the icon
/// hash its profile gives.
pub fn badge_icon(hash: &str) -> String {
    format!("{}/badge-icons/{hash}.png", cdn())
}

/// Whether an address is one of Discord's own SVG assets, as the large pictures
/// of its badges are. Nothing anyone uploads is served from there.
pub fn is_asset_svg(url: &str) -> bool {
    url.ends_with(".svg")
        && url
            .strip_prefix(cdn())
            .and_then(|path| path.strip_prefix("/assets/content/"))
            // One name in that folder: nothing that leads out of it, as
            // `..` would, written plainly or escaped.
            .is_some_and(|name| {
                name.bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
                    && !name.contains("..")
            })
}

pub fn server_icon(guild: &str, hash: &str) -> String {
    format!("{}/icons/{guild}/{hash}.webp?size={PICTURE_SIZE}", cdn())
}

/// A user's avatar. Without one, Discord shows one of its default avatars,
/// picked from the account's id.
pub fn avatar(user: &str, hash: Option<&str>) -> String {
    match hash {
        Some(hash) => format!("{}/avatars/{user}/{hash}.webp?size={PICTURE_SIZE}", cdn()),
        None => {
            let index = user.parse::<u64>().map_or(0, |id| (id >> 22) % 6);
            format!("{}/embed/avatars/{index}.png", cdn())
        }
    }
}

/// A role's picture, at twice the size a member list draws it.
pub fn role_icon(role: &str, hash: &str) -> String {
    format!("{}/role-icons/{role}/{hash}.webp?size=64", cdn())
}

/// A profile or server banner, at the profile card's widest.
pub fn banner(user: &str, hash: &str) -> String {
    format!("{}/banners/{user}/{hash}.webp?size=600", cdn())
}

/// A server's invite background, at the width its settings show it.
pub fn splash(guild: &str, hash: &str) -> String {
    format!("{}/splashes/{guild}/{hash}.webp?size=600", cdn())
}

/// An application's icon, as authorizing it shows it.
pub fn application_icon(application: &str, hash: &str) -> String {
    format!(
        "{}/app-icons/{application}/{hash}.webp?size={PICTURE_SIZE}",
        cdn()
    )
}

/// The banner a member set for one server.
pub fn member_banner(guild: &str, user: &str, hash: &str) -> String {
    format!(
        "{}/guilds/{guild}/users/{user}/banners/{hash}.webp?size=600",
        cdn()
    )
}

/// The avatar a member set for one server, which Discord shows there instead.
pub fn member_avatar(guild: &str, user: &str, hash: &str) -> String {
    format!(
        "{}/guilds/{guild}/users/{user}/avatars/{hash}.webp?size={PICTURE_SIZE}",
        cdn()
    )
}

/// MurmurHash3's 32-bit hash with seed 0, which Discord's client hashes
/// member list ids with.
fn murmur3(data: &[u8]) -> u32 {
    const C1: u32 = 0xcc9e_2d51;
    const C2: u32 = 0x1b87_3593;
    let scramble = |k: u32| k.wrapping_mul(C1).rotate_left(15).wrapping_mul(C2);
    let mut hash = 0u32;
    let mut blocks = data.chunks_exact(4);
    for block in &mut blocks {
        let k = u32::from_le_bytes([block[0], block[1], block[2], block[3]]);
        hash = (hash ^ scramble(k))
            .rotate_left(13)
            .wrapping_mul(5)
            .wrapping_add(0xe654_6b64);
    }
    let tail = blocks.remainder();
    if !tail.is_empty() {
        let k = tail
            .iter()
            .rev()
            .fold(0, |k, &byte| k << 8 | u32::from(byte));
        hash ^= scramble(k);
    }
    hash ^= data.len() as u32;
    hash ^= hash >> 16;
    hash = hash.wrapping_mul(0x85eb_ca6b);
    hash ^= hash >> 13;
    hash = hash.wrapping_mul(0xc2b2_ae35);
    hash ^ hash >> 16
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn only_a_file_in_discords_assets_is_its_svg() {
        let asset = |path: &str| is_asset_svg(&format!("{}{path}", cdn()));
        assert!(asset("/assets/content/a1b2_c-3.svg"));
        assert!(!asset("/assets/content/a1b2.png"));
        assert!(!asset("/attachments/1/2/a.svg"));
        assert!(!asset("/assets/content/../../attachments/1/2/a.svg"));
        assert!(!asset("/assets/content/%2e%2e/a.svg"));
        assert!(!asset("/assets/content/..\\a.svg"));
        assert!(!is_asset_svg("https://example.com/assets/content/a.svg"));
    }

    #[test]
    fn preserves_exact_channel_types_for_component_filters() {
        for kind in [0, 2, 5, 10, 11, 12, 13, 15, 16] {
            let channel = parse_channel(&serde_json::json!({"id": "1", "type": kind})).unwrap();
            assert_eq!(channel.channel_type, Some(kind as u8));
        }
    }

    #[test]
    fn servers_offer_their_tag_from_their_profile() {
        let guild = json!({"id": "9", "properties": {"profile": {"tag": "GUYS", "badge": "abc"}}});
        let tag = offered_tag(&guild).unwrap();
        assert_eq!(&*tag.text, "GUYS");
        assert!(
            tag.badge
                .unwrap()
                .ends_with("/clan-badges/9/abc.png?size=32")
        );
        assert_eq!(offered_tag(&json!({"id": "9", "profile": null})), None);
    }

    #[test]
    fn only_lottie_sticker_addresses_are_lottie() {
        assert!(lottie_sticker(&sticker("9", STICKER_LOTTIE)));
        for url in [
            sticker("9", 1),
            sticker("9", STICKER_GIF),
            format!("{}/stickers/.json", cdn()),
            format!("{}/stickers/9.json?x=1", cdn()),
            format!("{}/attachments/1/2/9.json", cdn()),
            "https://example.com/stickers/9.json".into(),
        ] {
            assert!(!lottie_sticker(&url), "{url}");
        }
    }

    #[test]
    fn a_partial_guilds_roles_in_full_replace_those_hoisted() {
        let role = |id: &str, hoist: bool| json!({"id": id, "name": id, "permissions": "0", "hoist": hoist});
        let known = server(&json!({"id": "10", "properties": {"name": "Test"},
                                   "roles": [role("20", true)]}))
        .unwrap();
        assert!(known.hoisted_roles.contains("20"));
        let merged = known.merge_partial(&json!({
            "id": "10", "data_mode": "partial", "properties": {"name": "Test"},
            "roles": [role("20", false), role("21", true)],
        }));
        assert!(!merged.hoisted_roles.contains("20"));
        assert!(merged.hoisted_roles.contains("21"));
    }

    #[test]
    fn reads_user_ready_guilds() {
        let ready = json!({
            "user": {"id": "1"},
            "guilds": [{
                "id": "10",
                "properties": {"name": "Test", "icon": "abc"},
                "channels": [
                    {"id": "12", "name": "Second", "type": 2, "position": 2},
                    {"id": "11", "name": "general", "type": 0, "position": 0},
                    {"id": "13", "name": "Lounge", "type": 2, "position": 1},
                ],
            }],
        });
        assert_eq!(user_id(&ready), Some("1"));
        let servers = servers(&ready);
        assert_eq!(servers[0].name, "Test");
        assert_eq!(
            servers[0].icon.as_deref(),
            Some("https://cdn.discordapp.com/icons/10/abc.webp?size=128")
        );
        let names: Vec<_> = servers[0]
            .voice_channels
            .iter()
            .map(|c| c.name.as_str())
            .collect();
        assert_eq!(names, ["Lounge", "Second"]);
    }

    #[test]
    fn onboarding_goes_on_and_off_with_its_feature() {
        let guild = |features: &[&str]| {
            json!({"id": "10", "name": "Test",
                   "properties": {"name": "Test", "features": features}})
        };
        let mut known = server(&guild(&["COMMUNITY", "GUILD_ONBOARDING"])).unwrap();
        assert!(known.onboarding);
        let off = guild(&["COMMUNITY"]);
        known.take_properties(server(&off).unwrap(), &off);
        assert!(known.community && !known.onboarding);
    }

    #[test]
    fn role_icons_show_only_where_the_server_may_have_them() {
        let guild = |tier: u64, features: &[&str]| {
            json!({
                "id": "10",
                "properties": {"name": "Test", "premium_tier": tier, "features": features},
                "roles": [
                    {"id": "10", "name": "@everyone", "permissions": "0", "position": 0},
                    {"id": "20", "name": "Mods", "permissions": "0", "position": 2, "icon": "abc"},
                ],
            })
        };
        let mine = ["20".to_owned()];
        for (tier, features, shown) in [
            (0, &[][..], false),
            (1, &["BANNER"][..], false),
            (2, &[][..], true),
            (3, &[][..], true),
            (0, &["ROLE_ICONS"][..], true),
        ] {
            let server = server(&guild(tier, features)).unwrap();
            assert_eq!(server.role_icon(&mine).is_some(), shown, "tier {tier}");
            assert_eq!(server.group_role_icon("20").is_some(), shown, "tier {tier}");
        }
        let server = server(&guild(2, &[])).unwrap();
        assert!(
            server
                .role_icon(&mine)
                .unwrap()
                .contains("/role-icons/20/abc.webp")
        );
    }

    #[test]
    fn a_names_gradient_is_its_colouring_roles() {
        let mut server = server(&json!({
            "id": "10",
            "properties": {"name": "Test"},
            "roles": [
                {"id": "10", "name": "@everyone", "permissions": "0", "position": 0},
                {"id": "20", "name": "Shiny", "permissions": "0", "position": 2, "color": 11127295,
                 "colors": {"primary_color": 11127295, "secondary_color": 16759788, "tertiary_color": 16761760}},
                {"id": "30", "name": "Plain", "permissions": "0", "position": 1, "color": 255,
                 "colors": {"primary_color": 255, "secondary_color": null, "tertiary_color": null}},
            ],
        }))
        .unwrap();
        let both = ["30".to_owned(), "20".to_owned()];
        assert_eq!(server.gradient(&both), Some((16759788, Some(16761760))));
        assert_eq!(server.gradient(&both[..1]), None);
        // A gradient made solid again goes.
        server.put_role(
            &json!({"id": "20", "name": "Shiny", "permissions": "0", "position": 2,
            "color": 65280, "colors": {"primary_color": 65280}}),
        );
        assert_eq!(server.gradient(&both), None);
        server.put_role(
            &json!({"id": "30", "name": "Plain", "permissions": "0", "position": 3,
            "color": 255, "colors": {"primary_color": 255, "secondary_color": 65280}}),
        );
        assert_eq!(server.gradient(&both), Some((65280, None)));
    }

    #[test]
    fn voice_bitrates_reach_as_high_as_boosts_or_vip_servers_let_them() {
        for (tier, features, limit) in [
            (0, &[][..], 96_000),
            (1, &[][..], 128_000),
            (2, &[][..], 256_000),
            (3, &[][..], 384_000),
            (0, &["VIP_REGIONS"][..], 384_000),
        ] {
            let guild = json!({
                "id": "10",
                "properties": {"name": "Test", "premium_tier": tier, "features": features},
            });
            assert_eq!(
                server(&guild).unwrap().bitrate_limit(),
                limit,
                "tier {tier}"
            );
        }
    }

    #[test]
    fn channels_say_what_their_icons_mark() {
        let guild = json!({
            "id": "10",
            "properties": {"name": "Test", "rules_channel_id": "11", "afk_channel_id": "15",
                           "vanity_url_code": "crew"},
            "roles": [{"id": "10", "name": "@everyone", "permissions": (VIEW_CHANNEL | CONNECT).to_string(), "position": 0}],
            "channels": [
                {"id": "11", "name": "rules", "type": 0, "position": 0},
                {"id": "12", "name": "news", "type": 5, "position": 1, "nsfw": true},
                {"id": "13", "name": "art", "type": 16, "position": 2, "flags": 1 << 21},
                {"id": "14", "name": "staff", "type": 0, "position": 3,
                 "permission_overwrites": [{"id": "10", "type": 0, "allow": "0", "deny": VIEW_CHANNEL.to_string()}]},
                {"id": "15", "name": "Lounge", "type": 2, "position": 0,
                 "permission_overwrites": [{"id": "10", "type": 0, "allow": "0", "deny": CONNECT.to_string()}]},
                {"id": "16", "name": "Talks", "type": 13, "position": 1},
            ],
        });
        let server = server(&guild).unwrap();
        assert_eq!(server.rules_channel.as_deref(), Some("11"));
        assert_eq!(server.vanity.as_deref(), Some("crew"));
        assert_eq!(server.afk_channel.as_deref(), Some("15"));
        let channel = |id: &str| server.channel(id).unwrap();
        assert!(channel("12").announcement && channel("12").nsfw);
        assert!(channel("13").media && !channel("13").nsfw);
        assert!(channel("13").spoiler && !channel("12").spoiler);
        assert!(channel("16").stage);
        let private: Vec<_> = ["11", "12", "13", "14", "15", "16"]
            .into_iter()
            .filter(|id| server.private(channel(id)))
            .collect();
        assert_eq!(
            private,
            ["14", "15"],
            "@everyone may not see staff, nor connect to Lounge"
        );
    }

    #[test]
    fn channels_with_the_same_readers_share_a_list() {
        let overwrite = |id: &str, allow: u64, deny: u64| Overwrite {
            id: id.into(),
            member: false,
            allow,
            deny,
        };
        let channel = |id: &str, overwrites: Vec<Overwrite>| Channel {
            id: id.into(),
            overwrites: overwrites.into(),
            ..Default::default()
        };
        let mut server = Server {
            id: "10".into(),
            roles: HashMap::from([("10".into(), VIEW_CHANNEL)]).into(),
            text_channels: vec![
                channel("1", vec![]),
                // Only sending is changed: the readers stay everyone.
                channel("2", vec![overwrite("10", 0, SEND_MESSAGES)]),
                // Letting a role see what everyone sees changes nothing.
                channel("5", vec![overwrite("30", VIEW_CHANNEL, 0)]),
                // Hiding it from a role does.
                channel("6", vec![overwrite("10", 0, VIEW_CHANNEL)]),
                channel(
                    "3",
                    vec![
                        overwrite("10", 0, VIEW_CHANNEL),
                        overwrite("30", VIEW_CHANNEL, 0),
                    ],
                ),
                channel(
                    "4",
                    vec![
                        overwrite("30", VIEW_CHANNEL, 0),
                        overwrite("10", 0, VIEW_CHANNEL),
                    ],
                ),
            ],
            ..Default::default()
        };
        assert_eq!(server.readers("1"), "everyone");
        assert_eq!(server.readers("2"), "everyone");
        assert_eq!(server.readers("5"), "everyone");
        // Discord's ids: the hashes of "allow:30,deny:10" and "deny:10".
        assert_eq!(server.readers("3"), "3643570923");
        assert_eq!(server.readers("3"), server.readers("4"));
        assert_eq!(server.readers("6"), "3007946959");
        assert_ne!(
            server.readers("9"),
            server.readers("1"),
            "unknown channels share nothing"
        );
        // Where @everyone sees nothing, a role's overwrite is the list.
        server.roles = HashMap::from([("10".into(), 0)]).into();
        assert_eq!(server.readers("5"), murmur3(b"allow:30").to_string());
    }

    #[test]
    fn hashes_as_discords_client_does() {
        for (text, hash) in [
            ("", 0),
            ("a", 1_009_084_850),
            ("ab", 2_613_040_991),
            ("abc", 3_017_643_002),
            ("hello", 613_153_351),
        ] {
            assert_eq!(murmur3(text.as_bytes()), hash, "{text:?}");
        }
    }

    #[test]
    fn a_server_counts_its_events_that_have_not_ended() {
        let event = |id: &str, start: &str, status: u64| {
            json!({"id": id, "name": id, "scheduled_start_time": start, "status": status,
                "entity_metadata": {"location": "Here"}, "user_count": 3})
        };
        let mut server = Server {
            events: Arc::new(scheduled_events(&json!([
                event("b", "2026-11-02T10:00:00+00:00", 1),
                event("a", "2026-11-01T10:00:00+00:00", 2),
                event("done", "2026-10-01T10:00:00+00:00", 3),
                event("off", "2026-10-02T10:00:00+00:00", 4),
            ]))),
            ..Default::default()
        };
        let ids = |server: &Server| {
            server
                .events
                .iter()
                .map(|e| e.id.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&server), ["a", "b"], "soonest first, only live ones");
        assert_eq!(server.events[0].location.as_deref(), Some("Here"));
        assert_eq!(server.events[0].interested, 3);
        let new = ScheduledEvent::parse(&event("c", "2026-11-01T12:00:00+00:00", 1)).unwrap();
        server.put_event(new, false, true);
        assert_eq!(ids(&server), ["a", "c", "b"]);
        let gone = ScheduledEvent::parse(&event("a", "2026-11-01T10:00:00+00:00", 2)).unwrap();
        server.put_event(gone, true, true);
        assert_eq!(ids(&server), ["c", "b"]);
        let ended = ScheduledEvent::parse(&event("c", "2026-11-01T12:00:00+00:00", 3)).unwrap();
        server.put_event(ended, false, true);
        assert_eq!(ids(&server), ["b"], "one that ended no longer counts");
    }

    #[test]
    fn an_events_count_and_interest_follow_its_users() {
        let mut server = Server::default();
        let listed = ScheduledEvent {
            mine: true,
            ..ScheduledEvent::parse(&json!({"id": "e", "name": "Quiz",
                "scheduled_start_time": "2026-11-02T10:00:00+00:00", "status": 1,
                "entity_type": 2, "channel_id": "5", "user_count": 4, "image": "h",
                "description": "Bring snacks", "creator_id": "7",
                "creator": {"username": "ann", "global_name": "Ann"}}))
            .unwrap()
        };
        assert_eq!(listed.kind, EVENT_VOICE);
        assert!(
            listed
                .cover
                .as_deref()
                .unwrap()
                .ends_with("/guild-events/e/h.png?size=512")
        );
        assert_eq!(
            (listed.creator.as_deref(), listed.description.as_deref()),
            (Some("Ann"), Some("Bring snacks"))
        );
        server.put_events(vec![listed]);
        assert!(server.event_user("e", true, false));
        assert_eq!(server.events[0].interested, 5);
        assert!(!server.event_user("e", true, true), "already interested");
        assert!(server.event_user("e", false, true));
        assert_eq!(
            (server.events[0].interested, server.events[0].mine),
            (4, false)
        );
        // An update without a count keeps the count, the interest and the
        // creator's name.
        let renamed = ScheduledEvent::parse(&json!({"id": "e", "name": "Quiz night",
            "scheduled_start_time": "2026-11-02T10:00:00+00:00", "status": 1}))
        .unwrap();
        server.put_event(renamed, false, false);
        let event = &server.events[0];
        assert_eq!(
            (
                event.name.as_str(),
                event.interested,
                event.creator.as_deref()
            ),
            ("Quiz night", 4, Some("Ann"))
        );
        assert!(!server.event_user("unknown", true, false));
    }

    #[test]
    fn channel_permissions_follow_roles_and_overwrites() {
        let everyone = VIEW_CHANNEL | CONNECT;
        let server = Server {
            id: "10".into(),
            owner_id: Some("99".into()),
            roles: HashMap::from([
                ("10".into(), everyone),
                ("20".into(), 0),
                ("30".into(), ADMINISTRATOR),
            ])
            .into(),
            ..Default::default()
        };
        let open = Channel::default();
        // Hidden from @everyone, shown to role 20.
        let staff = Channel {
            overwrites: vec![
                Overwrite {
                    id: "10".into(),
                    member: false,
                    allow: 0,
                    deny: VIEW_CHANNEL,
                },
                Overwrite {
                    id: "20".into(),
                    member: false,
                    allow: VIEW_CHANNEL,
                    deny: 0,
                },
            ]
            .into(),
            ..Default::default()
        };
        // Visible, but one member may not connect.
        let banned = Channel {
            overwrites: vec![Overwrite {
                id: "1".into(),
                member: true,
                allow: 0,
                deny: CONNECT,
            }]
            .into(),
            ..Default::default()
        };
        assert_eq!(server.access(&open, "1", &[]), Access::Join);
        assert_eq!(server.access(&staff, "1", &[]), Access::Hidden);
        assert_eq!(server.access(&staff, "1", &["20".into()]), Access::Join);
        assert_eq!(server.access(&banned, "1", &[]), Access::Locked);
        assert_eq!(server.access(&banned, "2", &[]), Access::Join);
        assert_eq!(
            server.access(&staff, "99", &[]),
            Access::Join,
            "the owner sees everything"
        );
        assert_eq!(
            server.access(&staff, "1", &["30".into()]),
            Access::Join,
            "administrators too"
        );
    }

    #[test]
    fn better_god_mode_doesnt_reach_what_discord_sees() {
        let server = Server {
            id: "10".into(),
            roles: HashMap::from([("10".into(), VIEW_CHANNEL)]).into(),
            ..Default::default()
        };
        assert_eq!(server.permissions_of("1", &[], true), permission::ALL);
        assert_eq!(server.permissions_of("1", &[], false), VIEW_CHANNEL);
        let shut = [Overwrite {
            id: "10".into(),
            member: false,
            allow: 0,
            deny: VIEW_CHANNEL,
        }];
        assert_eq!(server.really_overwritten(&[], "1", &[]), VIEW_CHANNEL);
        assert_eq!(server.really_overwritten(&shut, "1", &[]), 0);
    }

    #[test]
    fn explain_agrees_with_the_permissions_and_says_what_decides_each() {
        use permission::{KICK_MEMBERS, MANAGE_MESSAGES, READ_MESSAGE_HISTORY, SEND_MESSAGES};
        let mut server = Server {
            id: "10".into(),
            owner_id: Some("99".into()),
            roles: HashMap::from([
                (
                    "10".into(),
                    VIEW_CHANNEL | SEND_MESSAGES | READ_MESSAGE_HISTORY,
                ),
                ("20".into(), KICK_MEMBERS | MANAGE_MESSAGES),
                ("30".into(), KICK_MEMBERS),
                ("40".into(), ADMINISTRATOR),
            ])
            .into(),
            role_positions: HashMap::from([("20".into(), 2), ("30".into(), 1), ("40".into(), 3)])
                .into(),
            my_timeout: Some(Timeout {
                user: "3".into(),
                until: u64::MAX,
            }),
            ..Default::default()
        };
        let overwrite = |id: &str, member, allow, deny| Overwrite {
            id: id.into(),
            member,
            allow,
            deny,
        };
        let channels: [Vec<Overwrite>; 3] = [
            vec![],
            // @everyone may not send, role 30 may, and member 2 may not
            // after all; role 20 may not manage messages, role 30 may.
            vec![
                overwrite("10", false, 0, SEND_MESSAGES),
                overwrite("30", false, SEND_MESSAGES | MANAGE_MESSAGES, 0),
                overwrite("20", false, 0, MANAGE_MESSAGES | VIEW_CHANNEL),
                overwrite("2", true, 0, SEND_MESSAGES),
            ],
            vec![overwrite("20", false, 0, VIEW_CHANNEL)],
        ];
        let people: [(&str, Vec<String>); 6] = [
            ("1", vec![]),
            ("2", vec!["20".into(), "30".into()]),
            ("3", vec!["20".into()]),
            ("4", vec!["40".into()]),
            ("5", vec!["20".into()]),
            ("99", vec![]),
        ];
        for (user, roles) in &people {
            let timed_out = *user == "3";
            for bit in (0..u64::BITS).map(|at| 1u64 << at) {
                let held = server.server_permissions(user, roles) & bit != 0;
                let verdict = server.explain(bit, None, user, roles, timed_out);
                assert_eq!(verdict.held, held, "{user} in the server, bit {bit:#x}");
                for overwrites in &channels {
                    let held = server.overwritten(overwrites, user, roles) & bit != 0;
                    let verdict = server.explain(bit, Some(overwrites), user, roles, timed_out);
                    assert_eq!(verdict.held, held, "{user} in a channel, bit {bit:#x}");
                }
            }
        }
        let why = |bit, overwrites: Option<&[Overwrite]>, user: &str, roles: &[String]| {
            server.explain(bit, overwrites, user, roles, false).grant
        };
        let mods = ["20".to_owned(), "30".to_owned()];
        assert_eq!(
            why(KICK_MEMBERS, None, "2", &mods),
            Grant::Role("20".into()),
            "the highest"
        );
        assert_eq!(why(SEND_MESSAGES, None, "1", &[]), Grant::Role("10".into()));
        assert_eq!(why(permission::BAN_MEMBERS, None, "1", &[]), Grant::Nothing);
        assert_eq!(why(KICK_MEMBERS, None, "99", &[]), Grant::Owner);
        assert_eq!(
            why(KICK_MEMBERS, None, "4", &["40".into()]),
            Grant::Administrator("40".into())
        );
        let busy = &channels[1][..];
        let decided = |id: &str, member| Grant::Overwrite {
            id: id.into(),
            member,
        };
        assert_eq!(
            why(SEND_MESSAGES, Some(busy), "1", &[]),
            decided("10", false)
        );
        assert_eq!(
            why(SEND_MESSAGES, Some(busy), "5", &["30".into()]),
            decided("30", false)
        );
        assert_eq!(
            why(SEND_MESSAGES, Some(busy), "2", &mods),
            decided("2", true)
        );
        assert_eq!(
            why(MANAGE_MESSAGES, Some(busy), "2", &mods),
            decided("30", false),
            "allow wins"
        );
        assert_eq!(
            why(MANAGE_MESSAGES, Some(busy), "5", &["20".into()]),
            decided("20", false)
        );
        server.my_timeout = None;
        assert_eq!(
            server
                .explain(KICK_MEMBERS, None, "3", &["20".into()], true)
                .grant,
            Grant::Timeout
        );
    }

    #[test]
    fn slowmode_and_forwarding_follow_permissions_and_features() {
        use permission::{MANAGE_MESSAGES, READ_MESSAGE_HISTORY};
        let mut server = server(&json!({
            "id": "10", "properties": {"name": "Test", "features": ["FORWARDING_DISABLED"]},
        }))
        .unwrap();
        assert!(server.forwarding_disabled);
        server.forwarding_disabled = false;
        server.roles = HashMap::from([
            ("10".into(), VIEW_CHANNEL | READ_MESSAGE_HISTORY),
            ("20".into(), MANAGE_MESSAGES),
        ])
        .into();
        let slow =
            parse_channel(&json!({"id": "11", "type": 0, "rate_limit_per_user": 30})).unwrap();
        assert_eq!(slow.slowmode, 30);
        assert!(server.slowed(&slow, "1", &[]));
        assert!(
            !server.slowed(&slow, "1", &["20".into()]),
            "moderators bypass it"
        );
        assert!(server.forwards_from(&slow, "1", &[]));
        let unread = Channel {
            overwrites: vec![Overwrite {
                id: "10".into(),
                member: false,
                allow: 0,
                deny: READ_MESSAGE_HISTORY,
            }]
            .into(),
            ..Default::default()
        };
        assert!(!server.forwards_from(&unread, "1", &[]));
    }

    #[test]
    fn a_timeout_leaves_its_member_viewing_and_reading() {
        use permission::{MANAGE_MESSAGES, READ_MESSAGE_HISTORY, SEND_MESSAGES};
        let mut server = Server {
            id: "10".into(),
            owner_id: Some("99".into()),
            roles: HashMap::from([
                (
                    "10".into(),
                    VIEW_CHANNEL | READ_MESSAGE_HISTORY | SEND_MESSAGES,
                ),
                ("20".into(), MANAGE_MESSAGES | permission::KICK_MEMBERS),
                ("30".into(), ADMINISTRATOR),
            ])
            .into(),
            my_timeout: Some(Timeout {
                user: "1".into(),
                until: u64::MAX,
            }),
            ..Default::default()
        };
        // Even a member's own overwrite doesn't give back what it takes.
        let general = Channel {
            overwrites: vec![Overwrite {
                id: "1".into(),
                member: true,
                allow: SEND_MESSAGES,
                deny: 0,
            }]
            .into(),
            ..Default::default()
        };
        let mods = ["20".to_owned()];
        assert_eq!(
            server.channel_permissions(&general, "1", &mods),
            VIEW_CHANNEL | READ_MESSAGE_HISTORY
        );
        assert_eq!(
            server.server_permissions("1", &mods),
            VIEW_CHANNEL | READ_MESSAGE_HISTORY
        );
        assert!(!server.may_send(&general, "1", &mods));
        assert_eq!(server.deletes(&general, "1", &mods), Deletes::Own);
        assert!(
            server.may_send(&general, "2", &mods),
            "only the one timed out"
        );
        assert_eq!(
            server.server_permissions("1", &["30".into()]),
            permission::ALL,
            "nor administrators"
        );
        server.my_timeout.as_mut().unwrap().user = "99".into();
        assert!(server.may_send(&general, "99", &[]), "nor the owner");
    }

    #[test]
    fn deletes_follow_manage_messages_and_archived_threads() {
        use permission::{MANAGE_MESSAGES, SEND_MESSAGES};
        let mut server = Server {
            id: "10".into(),
            ..Default::default()
        };
        let general = Channel::default();
        assert_eq!(
            server.deletes(&general, "1", &["20".into()]),
            Deletes::Own,
            "without the roles"
        );
        server.roles = HashMap::from([
            (
                "10".into(),
                VIEW_CHANNEL | SEND_MESSAGES | SEND_MESSAGES_IN_THREADS,
            ),
            ("20".into(), MANAGE_MESSAGES),
        ])
        .into();
        assert_eq!(server.deletes(&general, "1", &[]), Deletes::Own);
        assert_eq!(server.deletes(&general, "1", &["20".into()]), Deletes::Any);
        let thread = |archived, locked| Channel {
            thread: Some(Box::new(Thread {
                archived,
                locked,
                ..Default::default()
            })),
            ..Default::default()
        };
        assert_eq!(
            server.deletes(&thread(false, true), "1", &["20".into()]),
            Deletes::Any,
            "an open thread, even locked"
        );
        assert_eq!(server.deletes(&thread(true, false), "1", &[]), Deletes::Own);
        assert_eq!(
            server.deletes(&thread(true, true), "1", &["20".into()]),
            Deletes::None
        );
        let quiet = Channel {
            overwrites: vec![Overwrite {
                id: "10".into(),
                member: false,
                allow: 0,
                deny: SEND_MESSAGES_IN_THREADS,
            }]
            .into(),
            ..thread(true, false)
        };
        assert_eq!(
            server.deletes(&quiet, "1", &["20".into()]),
            Deletes::None,
            "one it may not open again"
        );
        let message = |author: &str, invoker: Option<&str>| crate::message::Message {
            author_id: author.into(),
            invoker: invoker.map(str::to_owned),
            ..Default::default()
        };
        assert!(Deletes::Own.allow(&message("1", None), "1"));
        assert!(!Deletes::Own.allow(&message("2", None), "1"));
        assert!(
            Deletes::Own.allow(&message("2", Some("1")), "1"),
            "an app's answer to its command"
        );
        assert!(!Deletes::Own.allow(&message("2", Some("3")), "1"));
        assert!(Deletes::Any.allow(&message("2", None), "1"));
        assert!(!Deletes::None.allow(&message("1", None), "1"));
        let call = crate::message::Message {
            undeletable: true,
            ..message("1", None)
        };
        assert!(!Deletes::Any.allow(&call, "1"));
    }

    #[test]
    fn placing_channels_moves_them_and_says_where_they_were() {
        let mut server = server(&json!({
            "id": "10",
            "channels": [
                {"id": "4", "type": 4, "name": "Talk", "position": 0},
                {"id": "5", "type": 4, "name": "Games", "position": 1},
                {"id": "11", "type": 0, "name": "general", "position": 0, "parent_id": "4"},
                {"id": "12", "type": 0, "name": "news", "position": 1, "parent_id": "4"},
            ],
        }))
        .unwrap();
        let placement = |id: &str, position, parent: Option<Option<&str>>| Placement {
            id: id.into(),
            position,
            parent: parent.map(|parent| parent.map(str::to_owned)),
        };
        let was = server.place(&[
            placement("12", 0, Some(Some("5"))),
            placement("11", 1, None),
            placement("5", 0, None),
            placement("4", 1, None),
        ]);
        assert_eq!(
            was,
            [
                placement("12", 1, Some(Some("4"))),
                placement("11", 0, None),
                placement("5", 1, None),
                placement("4", 0, None),
            ]
        );
        let order: Vec<_> = server
            .text_channels
            .iter()
            .map(|channel| (channel.id.as_str(), channel.parent.as_deref()))
            .collect();
        assert_eq!(
            order,
            [("12", Some("5")), ("11", Some("4"))],
            "Games comes first"
        );
        server.place(&was);
        assert_eq!(server.text_channels[0].id, "11");
    }

    #[test]
    fn categories_keep_their_overwrites() {
        let mut server = server(&json!({
            "id": "10",
            "roles": [{"id": "10", "permissions": VIEW_CHANNEL.to_string()},
                      {"id": "20", "permissions": "0"}],
            "channels": [{"id": "4", "type": 4, "name": "Staff", "position": 0,
                          "permission_overwrites": [
                              {"id": "10", "type": 0, "allow": "0", "deny": VIEW_CHANNEL.to_string()},
                              {"id": "20", "type": 0, "allow": VIEW_CHANNEL.to_string(), "deny": "0"},
                          ]}],
        }))
        .unwrap();
        let sees = |server: &Server, roles: &[String]| {
            server
                .category_permissions("4", "1", roles)
                .map(|held| held & VIEW_CHANNEL != 0)
        };
        assert_eq!(sees(&server, &[]), Some(false));
        assert_eq!(sees(&server, &["20".into()]), Some(true));
        assert_eq!(server.category_permissions("5", "1", &[]), None);
        // CHANNEL_UPDATE opens it to everyone.
        server.put_channel(&json!({"id": "4", "type": 4, "name": "Staff", "position": 0}));
        assert_eq!(sees(&server, &[]), Some(true));
    }

    #[test]
    fn server_permissions_and_the_role_hierarchy() {
        use permission::*;
        let mut server = server(&json!({
            "id": "10", "owner_id": "99",
            "properties": {"name": "Test", "default_message_notifications": 0},
            "roles": [
                {"id": "10", "name": "@everyone", "permissions": "1024", "position": 0},
                {"id": "20", "name": "Mods", "permissions": (KICK_MEMBERS | MANAGE_ROLES).to_string(), "position": 3},
                {"id": "30", "name": "Helpers", "permissions": "0", "position": 2},
                {"id": "40", "name": "Admins", "permissions": ADMINISTRATOR.to_string(), "position": 5},
                {"id": "50", "name": "Bot", "permissions": "0", "position": 1, "managed": true},
            ],
        }))
        .unwrap();
        assert_eq!(server.default_level, Level::All);
        let mods = ["20".to_owned()];
        let helpers = ["30".to_owned()];
        let admins = ["40".to_owned()];
        let may = |user: &str, roles: &[String], bit: u64| {
            server.server_permissions(user, roles) & bit != 0
        };
        assert!(may("1", &mods, KICK_MEMBERS));
        assert!(!may("1", &mods, BAN_MEMBERS));
        assert!(!may("1", &[], KICK_MEMBERS));
        assert!(may("1", &[], VIEW_CHANNEL), "from @everyone");
        assert!(
            may("1", &admins, MODERATE_MEMBERS),
            "administrators may all"
        );
        assert!(may("99", &[], MANAGE_GUILD), "so may the owner");

        // A member acts on those below their highest role, never the owner
        // or themselves; the owner acts on everyone else.
        assert!(server.outranks("1", &mods, "2", &helpers));
        assert!(!server.outranks("2", &helpers, "1", &mods));
        assert!(!server.outranks("1", &mods, "3", &mods), "an equal");
        assert!(!server.outranks("1", &admins, "99", &[]));
        assert!(server.outranks("99", &[], "1", &admins));
        assert!(!server.outranks("1", &admins, "1", &admins));

        // Roles below one's highest, with Manage Roles, but not @everyone
        // or a managed one.
        assert!(server.may_grant("1", &mods, "30"));
        assert!(!server.may_grant("1", &mods, "20"), "not their own level");
        assert!(!server.may_grant("1", &mods, "40"));
        assert!(!server.may_grant("1", &mods, "50"), "managed");
        assert!(!server.may_grant("1", &mods, "10"), "@everyone");
        assert!(!server.may_grant("2", &helpers, "50"));
        assert!(!server.may_grant("2", &helpers, "10"));
        assert!(!server.may_grant("2", &["30".to_owned()], "10"));
        assert!(server.may_grant("99", &[], "40"), "the owner grants any");
        assert!(!server.may_grant("99", &[], "77"), "not one it lacks");
        assert!(server.may_grant("1", &admins, "20"));

        server.remove_role("50");
        assert!(server.managed_roles.is_empty());
    }

    #[test]
    fn falls_back_to_default_avatars() {
        assert_eq!(
            avatar("1", Some("abc")),
            "https://cdn.discordapp.com/avatars/1/abc.webp?size=128"
        );
        // (1400000000000000200 >> 22) % 6 == 2
        assert_eq!(
            avatar("1400000000000000200", None),
            "https://cdn.discordapp.com/embed/avatars/2.png"
        );
    }

    #[test]
    fn prefers_display_names() {
        assert_eq!(
            display_name(&json!({"username": "ann", "global_name": "Ann"})),
            Some("Ann")
        );
        assert_eq!(
            display_name(&json!({"username": "ann", "global_name": null})),
            Some("ann")
        );
    }

    #[test]
    fn a_display_name_that_draws_nothing_gives_way_to_the_username() {
        for blank in ["", " ", "\u{3164}", "\u{200b}\u{2800} "] {
            assert!(blank_name(blank), "{blank:?}");
            assert_eq!(
                display_name(&json!({"username": "ann", "global_name": blank})),
                Some("ann"),
                "{blank:?}"
            );
        }
        assert!(!blank_name("\u{3164}Ann"));
        assert!(!blank_name("アン"));
    }

    #[test]
    fn a_nickname_that_draws_nothing_gives_way_to_the_display_name() {
        let user = json!({"username": "ann", "global_name": "Ann"});
        let named = |nick: &str| json!({"nick": nick});
        assert_eq!(member_name(&named("Annie"), &user), Some("Annie"));
        assert_eq!(member_name(&named("\u{3164}"), &user), Some("Ann"));
        assert_eq!(member_name(&Value::Null, &user), Some("Ann"));
    }

    #[test]
    fn a_thread_goes_quiet_its_archive_duration_after_its_last_activity() {
        let at = |ms: u64| crate::message::snowflake_at(ms).to_string();
        let day = 86_400_000;
        let start = 1_760_000_000_000;
        let thread = parse_thread(&json!({
            "id": at(start), "type": 11, "name": "Plans", "parent_id": "11",
            "thread_metadata": {"archived": false, "auto_archive_duration": 1440,
                "archive_timestamp": "2025-10-09T08:53:20+00:00"},
        }))
        .unwrap();
        let details = thread.thread.as_deref().unwrap();
        assert_eq!(
            (details.archive_after, details.archive_changed),
            (1440, start)
        );
        // A day after it started, or after its newest message.
        assert_eq!(details.quiet_at(&thread.id), start + day);
        let mut later = details.clone();
        later.last_message = at(start + 2 * day).parse().unwrap();
        assert_eq!(later.quiet_at(&thread.id), start + 3 * day);
        // Opened again after its newest message, a day after that.
        later.archive_changed = start + 4 * day;
        assert_eq!(later.quiet_at(&thread.id), start + 5 * day);
        // Without a duration, never.
        later.archive_after = 0;
        assert_eq!(later.quiet_at(&thread.id), u64::MAX);
    }

    #[test]
    fn a_group_dm_knows_who_made_it_and_a_dm_has_no_maker() {
        let group = private_channel(&json!({
            "id": "5", "type": 3, "owner_id": "2", "recipient_ids": ["2", "3"],
        }))
        .unwrap();
        assert_eq!(group.owner.as_deref(), Some("2"));
        let dm = private_channel(&json!({
            "id": "6", "type": 1, "owner_id": "2", "recipient_ids": ["2"],
        }))
        .unwrap();
        assert_eq!(dm.owner, None);
    }

    #[test]
    fn emojis_from_elsewhere_take_external_emojis_where_they_show() {
        use crate::typing_style::{TypingAnimation, TypingEmoji, TypingStyle};
        use permission::USE_EXTERNAL_EMOJIS;
        let server = Server {
            id: "10".into(),
            roles: std::collections::HashMap::from([("10".into(), USE_EXTERNAL_EMOJIS)]).into(),
            emojis: std::sync::Arc::new(vec![Emoji {
                id: "7".into(),
                name: "own".into(),
                animated: false,
                available: true,
            }]),
            ..Default::default()
        };
        let closed = Channel {
            overwrites: vec![Overwrite {
                id: "10".into(),
                member: false,
                allow: 0,
                deny: USE_EXTERNAL_EMOJIS,
            }]
            .into(),
            ..Default::default()
        };
        let style = |ids: [&str; 3]| TypingStyle {
            emojis: ids
                .map(|id| TypingEmoji::Custom {
                    id: id.into(),
                    animated: false,
                })
                .to_vec(),
            animation: TypingAnimation::Wave,
            suggestion: 7,
        };
        let shown = |mut style: TypingStyle, channel: &Channel| {
            server.hide_external_typing_emojis(&mut style, channel, "1", &[]);
            (style.emojis.len(), style.word())
        };
        assert_eq!(
            shown(style(["7", "7", "8"]), &Channel::default()),
            (3, "meowing")
        );
        assert_eq!(
            shown(style(["7", "7", "8"]), &closed),
            (0, "meowing"),
            "the word stays"
        );
        assert_eq!(
            shown(style(["7", "7", "7"]), &closed),
            (3, "meowing"),
            "the server's own"
        );
    }
}
