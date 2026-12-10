//! Risky automations (Testcord 452, 461, 463, 464, 469, 473, 474, 476, 478,
//! 487, 494): they act with this account on their own, each off unless
//! turned on, which may get it banned. Each event the session sees is
//! weighed by [`decide`]; what it decides waits in one queue that does at
//! most one thing every [`GAP_MS`], and drops what comes past
//! [`QUEUE_MOST`]. Clan Switcher wears the server tags chosen in turn, no
//! oftener than every [`CLAN_MIN_MINUTES`].

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, LazyLock, Mutex, RwLock};

use serde_json::{Value, json};
use tokio::sync::Notify;

use crate::api::{Api, Sending};
use crate::event::Event;
use crate::ready::permission;

/// The least time between two things done, in ms.
pub const GAP_MS: u64 = 3_000;
/// The most things waiting; more are dropped.
pub const QUEUE_MOST: usize = 20;
/// Auto Reply answers in a channel at most this often.
pub const REPLY_COOLDOWN_MS: u64 = 30_000;
/// DM Away answers a person at most this often.
pub const AWAY_COOLDOWN_MS: u64 = 3_600_000;
/// Rejoin Guard counts joins in this window.
pub const REJOIN_WINDOW_MS: u64 = 60_000;
/// Multi-Server Autoban leaves someone alone this long after banning them.
const BAN_MEMORY_MS: u64 = 600_000;
/// Clan Switcher's shortest turn, in minutes.
pub const CLAN_MIN_MINUTES: u64 = 5;
/// How long a member BACKCORD added to a locked group stays welcome, in ms.
const EXPECTED_MS: u64 = 60_000;
/// Hop On opens a rule's page at most this often, in ms, so a busy channel
/// doesn't fill the browser with tabs.
pub const HOP_COOLDOWN_MS: u64 = 30_000;
/// Rotator Suite's shortest turn, in minutes.
pub const ROTATOR_MIN_MINUTES: u64 = 1;
/// The most messages Purge Messages deletes at once.
pub const PURGE_MOST: usize = 10_000;

/// What reacts or answers to: someone, a channel, or words in a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    User(String),
    Channel(String),
    Word(String),
}

/// Auto React's rule: what, and the emoji (itself, or name:id).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReactRule {
    pub target: Target,
    pub emoji: String,
}

/// Auto Reply's rule: words a message says (lower case; * for any), and the
/// answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplyRule {
    pub trigger: String,
    pub reply: String,
}

/// A writing system Auto Language Block knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Script {
    Cyrillic,
    Arabic,
    Cjk,
    Hangul,
    Devanagari,
    Greek,
    Hebrew,
    Thai,
}

impl Script {
    fn has(self, c: char) -> bool {
        let c = c as u32;
        match self {
            Self::Cyrillic => (0x0400..=0x04FF).contains(&c),
            Self::Arabic => (0x0600..=0x06FF).contains(&c) || (0x0750..=0x077F).contains(&c),
            Self::Cjk => (0x4E00..=0x9FFF).contains(&c) || (0x3040..=0x30FF).contains(&c),
            Self::Hangul => (0xAC00..=0xD7AF).contains(&c) || (0x1100..=0x11FF).contains(&c),
            Self::Devanagari => (0x0900..=0x097F).contains(&c),
            Self::Greek => (0x0370..=0x03FF).contains(&c),
            Self::Hebrew => (0x0590..=0x05FF).contains(&c),
            Self::Thai => (0x0E00..=0x0E7F).contains(&c),
        }
    }

    fn named(name: &str) -> Option<Self> {
        Some(match name {
            "cyrillic" | "russian" | "ukrainian" | "russo" | "cirillico" => Self::Cyrillic,
            "arabic" | "arabo" | "persian" | "urdu" => Self::Arabic,
            "cjk" | "chinese" | "japanese" | "cinese" | "giapponese" => Self::Cjk,
            "hangul" | "korean" | "coreano" => Self::Hangul,
            "devanagari" | "hindi" => Self::Devanagari,
            "greek" | "greco" => Self::Greek,
            "hebrew" | "ebraico" => Self::Hebrew,
            "thai" => Self::Thai,
            _ => return None,
        })
    }
}

/// The writing systems named in `text`, apart by commas.
pub fn parse_scripts(text: &str) -> Vec<Script> {
    let mut scripts = Vec::new();
    for name in text.split([',', ';', '\n']) {
        if let Some(script) = Script::named(name.trim().to_lowercase().as_str())
            && !scripts.contains(&script)
        {
            scripts.push(script);
        }
    }
    scripts
}

/// The script most of `text`'s letters are in, of those chosen.
pub fn written_in(text: &str, scripts: &[Script]) -> Option<Script> {
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    scripts.iter().copied().find(|script| {
        let count = text.chars().filter(|c| script.has(*c)).count();
        count >= 3 && count * 2 >= letters
    })
}

/// Ids written apart by commas, spaces or lines.
pub fn parse_ids(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_ascii_digit())
        .filter(|id| id.len() >= 15)
        .map(str::to_owned)
        .collect()
}

/// Auto React's rules, one a line or apart by ;: `user:ID emoji`,
/// `channel:ID emoji`, or `words emoji`.
pub fn parse_reacts(text: &str) -> Vec<ReactRule> {
    text.split(['\n', ';'])
        .filter_map(|line| {
            let line = line.trim();
            let (target, emoji) = line.rsplit_once(char::is_whitespace)?;
            let (target, emoji) = (target.trim(), emoji.trim());
            if target.is_empty() || emoji.is_empty() {
                return None;
            }
            let target = if let Some(id) = target.strip_prefix("user:") {
                Target::User(id.trim().to_owned())
            } else if let Some(id) = target.strip_prefix("channel:") {
                Target::Channel(id.trim().to_owned())
            } else {
                Target::Word(target.to_lowercase())
            };
            Some(ReactRule {
                target,
                emoji: emoji.to_owned(),
            })
        })
        .collect()
}

/// Auto Reply's rules, one a line or apart by ;: `words => answer`, `*`
/// for any message.
pub fn parse_replies(text: &str) -> Vec<ReplyRule> {
    text.split(['\n', ';'])
        .filter_map(|line| {
            let (trigger, reply) = line.split_once("=>")?;
            let (trigger, reply) = (trigger.trim(), reply.trim());
            (!trigger.is_empty() && !reply.is_empty()).then(|| ReplyRule {
                trigger: trigger.to_lowercase(),
                reply: reply.to_owned(),
            })
        })
        .collect()
}

/// Hop On's rule: a channel, or any, the pattern a message matches (a
/// regular expression, case aside), and the page opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HopRule {
    pub channel: Option<String>,
    pub pattern: String,
    pub url: String,
}

/// Hop On's rules, one a line or apart by ;;:
/// `[channel:ID] pattern => https://page`.
pub fn parse_hops(text: &str) -> Vec<HopRule> {
    text.lines()
        .flat_map(|line| line.split(";;"))
        .filter_map(|line| {
            let (rule, url) = line.rsplit_once("=>")?;
            let url = url.trim();
            if !(url.starts_with("https://") || url.starts_with("http://")) {
                return None;
            }
            let rule = rule.trim();
            let (channel, pattern) = match rule.strip_prefix("channel:") {
                Some(rest) => {
                    let (id, pattern) = rest.split_once(char::is_whitespace)?;
                    (Some(id.trim().to_owned()), pattern.trim())
                }
                None => (None, rule),
            };
            (!pattern.is_empty()).then(|| HopRule {
                channel,
                pattern: pattern.to_owned(),
                url: url.to_owned(),
            })
        })
        .collect()
}

/// Rotator Suite: what it wears in turn, and minutes between turns; a list
/// left empty stays as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rotator {
    pub bios: Vec<String>,
    pub pronouns: Vec<String>,
    pub names: Vec<String>,
    pub nicks: Vec<String>,
    /// The servers whose nickname turns.
    pub nick_servers: Vec<String>,
    pub minutes: u64,
    /// Avatar pictures, each a file's path.
    pub avatars: Vec<String>,
}

impl Rotator {
    const fn empty() -> Self {
        Self {
            bios: Vec::new(),
            pronouns: Vec::new(),
            names: Vec::new(),
            nicks: Vec::new(),
            nick_servers: Vec::new(),
            minutes: 0,
            avatars: Vec::new(),
        }
    }

    /// Whether it has anything to turn.
    pub fn is_on(&self) -> bool {
        !self.bios.is_empty()
            || !self.pronouns.is_empty()
            || !self.names.is_empty()
            || !self.avatars.is_empty()
            || (!self.nicks.is_empty() && !self.nick_servers.is_empty())
    }

    /// What turn `turn` changes.
    fn acts(&self, turn: usize) -> Vec<Act> {
        let pick = |list: &[String]| (!list.is_empty()).then(|| list[turn % list.len()].clone());
        let mut acts = Vec::new();
        let mut profile = serde_json::Map::new();
        if let Some(bio) = pick(&self.bios) {
            profile.insert("bio".into(), Value::String(bio));
        }
        if let Some(pronouns) = pick(&self.pronouns) {
            profile.insert("pronouns".into(), Value::String(pronouns));
        }
        if !profile.is_empty() {
            acts.push(Act::Profile(Value::Object(profile)));
        }
        if let Some(name) = pick(&self.names) {
            acts.push(Act::Name(name));
        }
        if let Some(avatar) = pick(&self.avatars) {
            acts.push(Act::Avatar(avatar));
        }
        if let Some(nick) = pick(&self.nicks) {
            for guild in &self.nick_servers {
                acts.push(Act::Nick {
                    guild: guild.clone(),
                    nick: nick.clone(),
                });
            }
        }
        acts
    }
}

/// How many gift codes tried are remembered.
const GIFTS_KEPT: usize = 2000;
/// What Gift Auto Redeem did last, newest last, for its settings to show.
static GIFT_NOTES: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());

/// The codes of the gift links in `content`: what follows discord.gift/,
/// discord.com/gifts/ or discordapp.com/gifts/, 16 to 24 letters and
/// digits, each once.
pub fn gift_codes(content: &str) -> Vec<String> {
    let mut codes: Vec<String> = Vec::new();
    for marker in [
        "discord.gift/",
        "discord.com/gifts/",
        "discordapp.com/gifts/",
    ] {
        for (at, _) in content.match_indices(marker) {
            let code: String = content[at + marker.len()..]
                .chars()
                .take_while(char::is_ascii_alphanumeric)
                .collect();
            if (16..=24).contains(&code.len()) && !codes.contains(&code) {
                codes.push(code);
            }
        }
    }
    codes
}

/// A gift code with only its first four characters showing.
fn masked_code(code: &str) -> String {
    let shown: String = code.chars().take(4).collect();
    format!("{shown}…")
}

fn note_gift(line: String) {
    let mut notes = GIFT_NOTES
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if notes.len() >= 5 {
        notes.pop_front();
    }
    notes.push_back(line);
}

/// What Gift Auto Redeem did with the last gifts it saw, oldest first.
pub fn gift_notes() -> Vec<String> {
    GIFT_NOTES
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .iter()
        .cloned()
        .collect()
}

/// Tells a webhook of a gift redeemed: a request of its own, without the
/// account's token or anything else of it.
async fn tell_webhook(webhook: &str, line: &str) {
    if !webhook.starts_with("https://") {
        return;
    }
    let client = crate::net::configure(
        reqwest::Client::builder().timeout(std::time::Duration::from_secs(10)),
    )
    .build();
    let Ok(client) = client else { return };
    let body = json!({"content": format!("BACKCORD: {line}")});
    let sent = client
        .post(webhook)
        .header("content-type", "application/json")
        .body(body.to_string())
        .send()
        .await;
    if let Err(error) = sent {
        tracing::warn!(%error, "Gift Auto Redeem: the webhook didn't answer");
    }
}

/// A picture file as Discord takes an avatar: a data URI of its kind, by
/// the file's extension.
fn avatar_data(path: &str, bytes: &[u8]) -> anyhow::Result<String> {
    use base64::Engine;
    let extension = std::path::Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_lowercase();
    let kind = match extension.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        _ => anyhow::bail!("{path} isn't a PNG, JPEG, GIF or WebP picture"),
    };
    let data = base64::engine::general_purpose::STANDARD.encode(bytes);
    Ok(format!("data:{kind};base64,{data}"))
}

/// Lines, or parts apart by |, each trimmed, empty ones left out.
pub fn parse_list(text: &str) -> Vec<String> {
    text.split(['\n', '|'])
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(str::to_owned)
        .collect()
}

/// What the automations are set to; each empty or none while off.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Config {
    pub react: Vec<ReactRule>,
    pub reply: Vec<ReplyRule>,
    /// DM Away's answer.
    pub away: Option<String>,
    /// Auto Language Block's scripts.
    pub scripts: Vec<Script>,
    /// Multi-Server Autoban's servers.
    pub ban_servers: Vec<String>,
    /// Voice Auto Ban's people.
    pub voice_banned: Vec<String>,
    /// Rejoin Guard: joins a minute that shut someone out.
    pub rejoins: Option<u32>,
    /// Lock Group: the groups, empty for every group this account owns.
    pub locked: Option<Vec<String>>,
    /// Clan Switcher's servers, and minutes between.
    pub clans: Vec<String>,
    pub clan_minutes: u64,
    /// Anti Group: the people whose groups it stays in; none while off.
    pub anti_group: Option<Vec<String>>,
    /// Hop On's rules.
    pub hops: Vec<HopRule>,
    /// Rotator Suite.
    pub rotator: Rotator,
    /// Gift Auto Redeem: none while off, else the webhook told of each
    /// gift redeemed, empty for none.
    pub gifts: Option<String>,
}

static CONFIG: RwLock<Config> = RwLock::new(Config {
    react: Vec::new(),
    reply: Vec::new(),
    away: None,
    scripts: Vec::new(),
    ban_servers: Vec::new(),
    voice_banned: Vec::new(),
    rejoins: None,
    locked: None,
    clans: Vec::new(),
    clan_minutes: 0,
    anti_group: None,
    hops: Vec::new(),
    rotator: Rotator::empty(),
    gifts: None,
});
static QUEUE: Mutex<VecDeque<Act>> = Mutex::new(VecDeque::new());
static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| Mutex::new(State::new()));
static WAKE: Notify = Notify::const_new();
static WAKE_CLANS: Notify = Notify::const_new();
static WAKE_ROTATOR: Notify = Notify::const_new();
/// What Anti Group, Rotator Suite and the mass actions do: at once, as fast
/// as Discord answers, not spaced as the queue above.
static DIRECT: Mutex<VecDeque<Act>> = Mutex::new(VecDeque::new());
/// The mass action going on: its steps left, and how it goes.
static MASS: Mutex<VecDeque<Act>> = Mutex::new(VecDeque::new());
static PROGRESS: Mutex<Progress> = Mutex::new(Progress {
    running: false,
    done: 0,
    failed: 0,
    total: 0,
});
static WAKE_DIRECT: Notify = Notify::const_new();
/// Hop On's pages, for the window to open.
static HOPS: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// Wakes the window when a page joins [`HOPS`].
static WAKE_HOPS: Notify = Notify::const_new();

/// Changes what the automations are set to.
pub fn configure(change: impl FnOnce(&mut Config)) {
    let mut config = CONFIG
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let before = (config.clans.clone(), config.clan_minutes);
    let rotator = config.rotator.clone();
    change(&mut config);
    if (config.clans.clone(), config.clan_minutes) != before {
        WAKE_CLANS.notify_one();
    }
    if config.rotator != rotator {
        WAKE_ROTATOR.notify_one();
    }
}

fn config() -> Config {
    CONFIG
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

/// BACKCORD is adding `user` to the group `channel`: Lock Group lets them
/// stay.
pub(crate) fn expect_member(channel: &str, user: &str) {
    let mut state = STATE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    state
        .expected
        .push((channel.to_owned(), user.to_owned(), super::now_ms()));
}

/// Something to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    React {
        channel: String,
        message: String,
        emoji: String,
    },
    Reply {
        guild: Option<String>,
        channel: String,
        message: Option<String>,
        content: String,
    },
    Block {
        user: String,
    },
    Ban {
        guild: String,
        user: String,
    },
    Disconnect {
        guild: String,
        user: String,
    },
    /// Denies them Connect in the channel.
    ShutOut {
        channel: String,
        user: String,
    },
    RemoveMember {
        channel: String,
        user: String,
    },
    /// Anti Group: leave a group DM, silently.
    LeaveGroup {
        channel: String,
    },
    /// Hop On: a page for the window to open; nothing goes to Discord.
    Open(String),
    /// Rotator Suite: this account's bio or pronouns, its display name, its
    /// nickname in a server.
    Profile(Value),
    Name(String),
    Nick {
        guild: String,
        nick: String,
    },
    /// Rotator Suite: this account's avatar, from a picture file.
    Avatar(String),
    /// Gift Auto Redeem: redeems a gift link's code, seen in `channel`.
    Redeem {
        code: String,
        channel: String,
        webhook: String,
    },
    /// The mass actions' steps.
    Unfriend {
        user: String,
    },
    LeaveServer {
        guild: String,
    },
    /// Group Kicker: every member of a group DM but this account goes.
    KickAll {
        channel: String,
    },
    /// Purge Messages: the next page of a channel's messages, before the
    /// one given, of the `left` still to delete.
    Purge {
        channel: String,
        before: Option<String>,
        left: usize,
    },
    Delete {
        channel: String,
        message: String,
    },
}

impl Act {
    /// Whether it goes at once rather than through the spaced queue.
    fn direct(&self) -> bool {
        !matches!(
            self,
            Act::React { .. }
                | Act::Reply { .. }
                | Act::Block { .. }
                | Act::Ban { .. }
                | Act::Disconnect { .. }
                | Act::ShutOut { .. }
                | Act::RemoveMember { .. }
        )
    }
}

/// What the automations remember between events.
pub(crate) struct State {
    /// When Auto Reply last answered, by channel.
    replied: HashMap<String, u64>,
    /// When DM Away last answered, by person.
    away: HashMap<String, u64>,
    /// Rejoin Guard's joins, by server and person.
    joins: HashMap<(String, String), Vec<u64>>,
    /// The voice channel each person was last seen in, by server and
    /// person.
    channels: HashMap<(String, String), String>,
    /// When Multi-Server Autoban last banned each person.
    banned: HashMap<String, u64>,
    /// Those Auto Language Block blocked.
    blocked: HashSet<String>,
    /// Members BACKCORD added to groups: (group, user, when).
    expected: Vec<(String, String, u64)>,
    /// When Hop On last opened each rule's page, by its pattern and page.
    hopped: HashMap<(String, String), u64>,
    /// Hop On's patterns, made once each; none for one that isn't valid.
    patterns: HashMap<String, Option<regex::Regex>>,
    /// The gift codes Gift Auto Redeem tried.
    gifts: HashSet<String>,
}

impl State {
    pub(crate) fn new() -> Self {
        Self {
            replied: HashMap::new(),
            away: HashMap::new(),
            joins: HashMap::new(),
            channels: HashMap::new(),
            banned: HashMap::new(),
            blocked: HashSet::new(),
            expected: Vec::new(),
            hopped: HashMap::new(),
            patterns: HashMap::new(),
            gifts: HashSet::new(),
        }
    }
}

/// What the automations ask of the session.
pub(crate) trait World {
    fn me(&self) -> &str;
    fn friend(&self, user: &str) -> bool;
    /// This account's voice channel in `guild`.
    fn my_voice(&self, guild: &str) -> Option<String>;
    fn server_permissions(&self, guild: &str) -> u64;
    fn channel_permissions(&self, guild: &str, channel: &str) -> u64;
    fn group_owner(&self, channel: &str) -> Option<String>;
}

impl World for super::tracker::Tracker {
    fn me(&self) -> &str {
        &self.me
    }

    fn friend(&self, user: &str) -> bool {
        self.is_friend(user)
    }

    fn my_voice(&self, guild: &str) -> Option<String> {
        self.voice_channel(guild).map(str::to_owned)
    }

    fn server_permissions(&self, guild: &str) -> u64 {
        let roles = self.roles_in(guild);
        self.servers
            .iter()
            .find(|server| server.id == guild)
            .map_or(0, |server| server.server_permissions(&self.me, roles))
    }

    fn channel_permissions(&self, guild: &str, channel: &str) -> u64 {
        let roles = self.roles_in(guild);
        self.servers
            .iter()
            .find(|server| server.id == guild)
            .and_then(|server| {
                let channel = server.channel(channel)?;
                Some(server.channel_permissions(channel, &self.me, roles))
            })
            .unwrap_or(0)
    }

    fn group_owner(&self, channel: &str) -> Option<String> {
        self.owner_of_group(channel).map(str::to_owned)
    }
}

/// What to do about an event, as `config` says; `now` in ms.
pub(crate) fn decide(
    world: &impl World,
    state: &mut State,
    config: &Config,
    event: &Event,
    data: &Value,
    now: u64,
) -> Vec<Act> {
    let me = world.me();
    if me.is_empty() {
        return Vec::new();
    }
    match event {
        Event::MessageCreate => on_message(world, state, config, data, now),
        Event::GuildBanAdd => {
            let (Some(guild), Some(user)) =
                (data["guild_id"].as_str(), data["user"]["id"].as_str())
            else {
                return Vec::new();
            };
            if user == me
                || config.ban_servers.len() < 2
                || !config.ban_servers.iter().any(|known| known == guild)
            {
                return Vec::new();
            }
            state
                .banned
                .retain(|_, at| now.saturating_sub(*at) < BAN_MEMORY_MS);
            if state.banned.contains_key(user) {
                return Vec::new();
            }
            state.banned.insert(user.to_owned(), now);
            config
                .ban_servers
                .iter()
                .filter(|other| *other != guild)
                .filter(|other| world.server_permissions(other) & permission::BAN_MEMBERS != 0)
                .map(|other| Act::Ban {
                    guild: other.clone(),
                    user: user.to_owned(),
                })
                .collect()
        }
        Event::VoiceStateUpdate => on_voice(world, state, config, data, now),
        // Anti Group: a group DM someone else made, this account added.
        Event::ChannelCreate => {
            let (Some(spared), Some(channel)) = (&config.anti_group, data["id"].as_str()) else {
                return Vec::new();
            };
            let owner = data["owner_id"].as_str().unwrap_or_default();
            if data["type"].as_u64() != Some(3)
                || owner == me
                || spared.iter().any(|id| id == owner)
            {
                return Vec::new();
            }
            vec![Act::LeaveGroup {
                channel: channel.to_owned(),
            }]
        }
        Event::ChannelRecipientAdd => {
            let (Some(channel), Some(user)) =
                (data["channel_id"].as_str(), data["user"]["id"].as_str())
            else {
                return Vec::new();
            };
            let Some(locked) = &config.locked else {
                return Vec::new();
            };
            if user == me
                || !(locked.is_empty() || locked.iter().any(|id| id == channel))
                || world.group_owner(channel).as_deref() != Some(me)
            {
                return Vec::new();
            }
            state
                .expected
                .retain(|(.., at)| now.saturating_sub(*at) < EXPECTED_MS);
            if let Some(at) = state
                .expected
                .iter()
                .position(|(group, added, _)| group == channel && added == user)
            {
                state.expected.remove(at);
                return Vec::new();
            }
            vec![Act::RemoveMember {
                channel: channel.to_owned(),
                user: user.to_owned(),
            }]
        }
        _ => Vec::new(),
    }
}

fn on_message(
    world: &impl World,
    state: &mut State,
    config: &Config,
    data: &Value,
    now: u64,
) -> Vec<Act> {
    let me = world.me();
    let author = data["author"]["id"].as_str().unwrap_or_default();
    let (Some(channel), Some(id)) = (data["channel_id"].as_str(), data["id"].as_str()) else {
        return Vec::new();
    };
    if author.is_empty() || author == me || !matches!(data["type"].as_u64(), Some(0 | 19)) {
        return Vec::new();
    }
    let bot = data["author"]["bot"] == true;
    let content = data["content"].as_str().unwrap_or_default();
    let lower = content.to_lowercase();
    let guild = data["guild_id"].as_str();
    let mut acts = Vec::new();
    // Gift Auto Redeem: each gift link's code, tried once.
    if let Some(webhook) = &config.gifts {
        for code in gift_codes(content) {
            if state.gifts.len() >= GIFTS_KEPT {
                state.gifts.clear();
            }
            if state.gifts.insert(code.clone()) {
                acts.push(Act::Redeem {
                    code,
                    channel: channel.to_owned(),
                    webhook: webhook.clone(),
                });
            }
        }
    }
    // Hop On: each rule whose pattern the message matches opens its page.
    for rule in &config.hops {
        if rule
            .channel
            .as_deref()
            .is_some_and(|known| known != channel)
        {
            continue;
        }
        let pattern = state
            .patterns
            .entry(rule.pattern.clone())
            .or_insert_with(|| {
                regex::RegexBuilder::new(&rule.pattern)
                    .case_insensitive(true)
                    .size_limit(1 << 20)
                    .build()
                    .ok()
            });
        if !pattern
            .as_ref()
            .is_some_and(|pattern| pattern.is_match(content))
        {
            continue;
        }
        let key = (rule.pattern.clone(), rule.url.clone());
        if state
            .hopped
            .get(&key)
            .is_some_and(|at| now.saturating_sub(*at) < HOP_COOLDOWN_MS)
        {
            continue;
        }
        state.hopped.insert(key, now);
        acts.push(Act::Open(rule.url.clone()));
    }
    // Auto React and Auto Channel React: the first rule that matches.
    if let Some(rule) = config.react.iter().find(|rule| match &rule.target {
        Target::User(user) => user == author,
        Target::Channel(known) => known == channel,
        Target::Word(word) => lower.contains(word.as_str()),
    }) {
        acts.push(Act::React {
            channel: channel.to_owned(),
            message: id.to_owned(),
            emoji: rule.emoji.clone(),
        });
    }
    if bot {
        return acts;
    }
    // Auto Language Block: someone outside this account's friends writing
    // in a DM in a script chosen.
    if guild.is_none()
        && !config.scripts.is_empty()
        && !world.friend(author)
        && !state.blocked.contains(author)
        && written_in(content, &config.scripts).is_some()
    {
        state.blocked.insert(author.to_owned());
        acts.push(Act::Block {
            user: author.to_owned(),
        });
        return acts;
    }
    let mentioned = data["mentions"]
        .as_array()
        .is_some_and(|mentions| mentions.iter().any(|user| user["id"].as_str() == Some(me)));
    let mut answered = false;
    // Auto Reply: in DMs, or where this account is mentioned.
    if (guild.is_none() || mentioned)
        && let Some(rule) = config
            .reply
            .iter()
            .find(|rule| rule.trigger == "*" || lower.contains(rule.trigger.as_str()))
    {
        let last = state.replied.get(channel).copied();
        if last.is_none_or(|at| now.saturating_sub(at) >= REPLY_COOLDOWN_MS) {
            state.replied.insert(channel.to_owned(), now);
            acts.push(Act::Reply {
                guild: guild.map(str::to_owned),
                channel: channel.to_owned(),
                message: Some(id.to_owned()),
                content: rule.reply.clone(),
            });
            answered = true;
        }
    }
    // DM Away: once an hour a person, in DMs.
    if !answered
        && guild.is_none()
        && let Some(away) = &config.away
    {
        let last = state.away.get(author).copied();
        if last.is_none_or(|at| now.saturating_sub(at) >= AWAY_COOLDOWN_MS) {
            state.away.insert(author.to_owned(), now);
            acts.push(Act::Reply {
                guild: None,
                channel: channel.to_owned(),
                message: None,
                content: away.clone(),
            });
        }
    }
    acts
}

fn on_voice(
    world: &impl World,
    state: &mut State,
    config: &Config,
    data: &Value,
    now: u64,
) -> Vec<Act> {
    let (Some(guild), Some(user)) = (data["guild_id"].as_str(), data["user_id"].as_str()) else {
        return Vec::new();
    };
    if user == world.me() {
        return Vec::new();
    }
    let key = (guild.to_owned(), user.to_owned());
    let channel = data["channel_id"].as_str();
    let before = match channel {
        Some(channel) => state.channels.insert(key.clone(), channel.to_owned()),
        None => state.channels.remove(&key),
    };
    let Some(channel) = channel else {
        return Vec::new();
    };
    if before.as_deref() == Some(channel) || world.my_voice(guild).as_deref() != Some(channel) {
        return Vec::new();
    }
    let banned = config.voice_banned.iter().any(|known| known == user);
    let rejoined = config.rejoins.is_some_and(|most| {
        let joins = state.joins.entry(key.clone()).or_default();
        joins.retain(|at| now.saturating_sub(*at) < REJOIN_WINDOW_MS);
        joins.push(now);
        let over = joins.len() as u32 >= most.max(2);
        if over {
            joins.clear();
        }
        over
    });
    if !banned && !rejoined {
        return Vec::new();
    }
    let permissions = world.channel_permissions(guild, channel);
    let mut acts = Vec::new();
    if permissions & permission::MANAGE_ROLES != 0 {
        acts.push(Act::ShutOut {
            channel: channel.to_owned(),
            user: user.to_owned(),
        });
    }
    if permissions & permission::MOVE_MEMBERS != 0 {
        acts.push(Act::Disconnect {
            guild: guild.to_owned(),
            user: user.to_owned(),
        });
    }
    acts
}

/// Takes in an event, as the session sees it.
pub(super) fn note(world: &impl World, event: &Event, data: &Value) {
    if !matches!(
        event,
        Event::MessageCreate
            | Event::GuildBanAdd
            | Event::VoiceStateUpdate
            | Event::ChannelRecipientAdd
            | Event::ChannelCreate
    ) {
        return;
    }
    let config = CONFIG
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if config.react.is_empty()
        && config.reply.is_empty()
        && config.away.is_none()
        && config.scripts.is_empty()
        && config.ban_servers.len() < 2
        && config.voice_banned.is_empty()
        && config.rejoins.is_none()
        && config.locked.is_none()
        && config.anti_group.is_none()
        && config.hops.is_empty()
        && config.gifts.is_none()
    {
        return;
    }
    let acts = {
        let mut state = STATE
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        decide(world, &mut state, &config, event, data, super::now_ms())
    };
    drop(config);
    if acts.is_empty() {
        return;
    }
    let (now, acts): (Vec<Act>, Vec<Act>) = acts.into_iter().partition(Act::direct);
    for act in now {
        match act {
            Act::Open(url) => keep_hop(url),
            act => {
                DIRECT
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .push_back(act);
                WAKE_DIRECT.notify_one();
            }
        }
    }
    if acts.is_empty() {
        return;
    }
    let mut queue = QUEUE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    for act in acts {
        if queue.len() >= QUEUE_MOST {
            tracing::warn!("risky automations: too much to do; dropping the rest");
            break;
        }
        queue.push_back(act);
    }
    drop(queue);
    WAKE.notify_one();
}

/// Does what waits, one thing every [`GAP_MS`], and Clan Switcher's turns,
/// for as long as the service runs.
pub(super) async fn run(api: Arc<Api>) {
    tokio::join!(acts(api.clone()), clans(api.clone()), direct(api), rotate());
}

async fn acts(api: Arc<Api>) {
    loop {
        let next = QUEUE
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .pop_front();
        let Some(act) = next else {
            WAKE.notified().await;
            continue;
        };
        if let Err(error) = perform(&api, &act).await {
            tracing::warn!(%error, ?act, "risky automations: Discord refused");
        }
        tokio::time::sleep(std::time::Duration::from_millis(GAP_MS)).await;
    }
}

async fn perform(api: &Api, act: &Act) -> anyhow::Result<()> {
    match act {
        Act::React {
            channel,
            message,
            emoji,
        } => api.react(channel, message, emoji, true).await,
        Act::Reply {
            guild,
            channel,
            message,
            content,
        } => {
            let nonce = crate::message::snowflake_at(super::now_ms()).to_string();
            let options = Sending {
                nonce: &nonce,
                reply: message.as_deref(),
                ping_reply: false,
                silent: false,
                tts: false,
                progress: None,
            };
            api.send(guild.as_deref(), channel, content, options, &[])
                .await
                .map(drop)
        }
        Act::Block { user } => api.block(user, "ContextMenu").await,
        Act::Ban { guild, user } => api.ban(guild, user, 0, "Multi-Server Autoban").await,
        Act::Disconnect { guild, user } => {
            api.modify_member_voice(guild, user, &json!({"channel_id": null}))
                .await
        }
        Act::ShutOut { channel, user } => {
            let body = json!({"type": 1, "allow": "0", "deny": permission::CONNECT.to_string()});
            api.put_overwrite(channel, user, &body).await
        }
        Act::RemoveMember { channel, user } => api.remove_recipient(channel, user).await,
        Act::LeaveGroup { channel } => api.leave_group(channel, true).await,
        Act::Open(_) => Ok(()),
        Act::Profile(body) => api.modify_profile_me(body).await.map(drop),
        Act::Name(name) => api.modify_me(&json!({"global_name": name})).await.map(drop),
        Act::Avatar(path) => {
            let picture = avatar_data(path, &tokio::fs::read(path).await?)?;
            api.modify_me(&json!({"avatar": picture})).await.map(drop)
        }
        Act::Redeem {
            code,
            channel,
            webhook,
        } => {
            let result = api.redeem_gift_code(code, Some(channel)).await;
            let line = match &result {
                Ok(_) => format!("Redeemed {}", masked_code(code)),
                Err(error) => format!("{}: {error}", masked_code(code)),
            };
            note_gift(line.clone());
            if result.is_ok() && !webhook.is_empty() {
                tell_webhook(webhook, &line).await;
            }
            result.map(drop)
        }
        Act::Nick { guild, nick } => api.set_member_nick(guild, None, nick).await,
        Act::Unfriend { user } => api.remove_relationship(user, "Friends").await,
        Act::LeaveServer { guild } => api.leave_guild(guild).await,
        Act::Delete { channel, message } => api.delete(channel, message).await,
        Act::KickAll { channel } => {
            let found = api.channel(channel).await?;
            let owner = found["owner_id"].as_str().unwrap_or_default().to_owned();
            let steps: Vec<Act> = found["recipients"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|user| user["id"].as_str())
                .filter(|user| *user != owner)
                .map(|user| Act::RemoveMember {
                    channel: channel.clone(),
                    user: user.to_owned(),
                })
                .collect();
            more_steps(steps, None);
            Ok(())
        }
        Act::Purge {
            channel,
            before,
            left,
        } => {
            let page = api
                .messages_before(channel, before.as_deref(), (*left).min(100))
                .await?;
            let last = page
                .last()
                .and_then(|message| message["id"].as_str())
                .map(str::to_owned);
            let steps: Vec<Act> = page
                .iter()
                .filter_map(|message| message["id"].as_str())
                .map(|message| Act::Delete {
                    channel: channel.clone(),
                    message: message.to_owned(),
                })
                .collect();
            let next = (steps.len() < *left && steps.len() == (*left).min(100) && last.is_some())
                .then(|| Act::Purge {
                    channel: channel.clone(),
                    before: last,
                    left: left - steps.len(),
                });
            more_steps(steps, next);
            Ok(())
        }
    }
}

/// A mass action, started from its plug-in's settings: its steps go one
/// after another, as fast as Discord answers, until done or stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MassJob {
    /// Friends Remover: these friends, by user id.
    RemoveFriends(Vec<String>),
    /// Relationship Pruner: these servers, by id.
    LeaveServers(Vec<String>),
    /// Group Kicker: everyone else in this group DM.
    KickGroup(String),
    /// Purge Messages: the latest messages of this channel, this many.
    Purge { channel: String, count: usize },
}

/// How the mass action goes: its steps done, refused and in all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub running: bool,
    pub done: usize,
    pub failed: usize,
    pub total: usize,
}

fn progress() -> std::sync::MutexGuard<'static, Progress> {
    PROGRESS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn mass() -> std::sync::MutexGuard<'static, VecDeque<Act>> {
    MASS.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Starts a mass action; false while another goes on, or with nothing to
/// do.
pub fn start_mass(job: MassJob) -> bool {
    let steps: Vec<Act> = match job {
        MassJob::RemoveFriends(users) => users
            .into_iter()
            .map(|user| Act::Unfriend { user })
            .collect(),
        MassJob::LeaveServers(guilds) => guilds
            .into_iter()
            .map(|guild| Act::LeaveServer { guild })
            .collect(),
        MassJob::KickGroup(channel) => vec![Act::KickAll { channel }],
        MassJob::Purge { channel, count } => vec![Act::Purge {
            channel,
            before: None,
            left: count.min(PURGE_MOST),
        }],
    };
    let mut progress = progress();
    if progress.running || steps.is_empty() {
        return false;
    }
    let counted = steps.iter().filter(|step| !fetches(step)).count();
    *progress = Progress {
        running: true,
        done: 0,
        failed: 0,
        total: counted,
    };
    mass().extend(steps);
    drop(progress);
    WAKE_DIRECT.notify_one();
    true
}

/// Stops the mass action going on; what it did stays done.
pub fn stop_mass() {
    mass().clear();
    progress().running = false;
}

/// How the mass action goes, or went last.
pub fn mass_progress() -> Progress {
    *progress()
}

/// Hop On's pages matched since last asked, for the window to open.
pub fn take_hops() -> Vec<String> {
    std::mem::take(&mut *HOPS.lock().unwrap_or_else(|poisoned| poisoned.into_inner()))
}

/// Keeps a page Hop On matched for the window, and wakes it.
fn keep_hop(url: String) {
    HOPS.lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .push(url);
    WAKE_HOPS.notify_one();
}

/// Returns once a page for Hop On may be waiting ([`take_hops`]): the
/// window waits on it rather than looking twice a second.
pub async fn hops_waiting() {
    WAKE_HOPS.notified().await;
}

/// A step that only finds the steps to do.
fn fetches(act: &Act) -> bool {
    matches!(act, Act::KickAll { .. } | Act::Purge { .. })
}

/// Steps a fetch found, first, and the next fetch after them.
fn more_steps(steps: Vec<Act>, next: Option<Act>) {
    if !progress().running {
        return;
    }
    progress().total += steps.len();
    let mut queue = mass();
    if let Some(next) = next {
        queue.push_front(next);
    }
    for step in steps.into_iter().rev() {
        queue.push_front(step);
    }
}

/// Does what Anti Group and Rotator Suite ask, and the mass action's
/// steps, each as soon as the one before is answered.
async fn direct(api: Arc<Api>) {
    loop {
        let next = DIRECT
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .pop_front();
        if let Some(act) = next {
            if let Err(error) = perform(&api, &act).await {
                tracing::warn!(%error, ?act, "automations: Discord refused");
            }
            continue;
        }
        let step = mass().pop_front();
        let Some(step) = step else {
            {
                let mut progress = progress();
                if !mass().is_empty() {
                    continue;
                }
                progress.running = false;
            }
            WAKE_DIRECT.notified().await;
            continue;
        };
        let result = perform(&api, &step).await;
        if let Err(error) = &result {
            tracing::warn!(%error, ?step, "mass action: Discord refused");
        }
        let mut progress = progress();
        if !progress.running {
            continue;
        }
        match (fetches(&step), result.is_ok()) {
            (false, true) => progress.done += 1,
            (false, false) => progress.failed += 1,
            (true, _) => {}
        }
    }
}

/// Rotator Suite: the next of each list every turn, while it has any.
async fn rotate() {
    let mut turn = 0usize;
    loop {
        let chosen = config().rotator;
        if !chosen.is_on() {
            WAKE_ROTATOR.notified().await;
            continue;
        }
        let minutes = chosen.minutes.max(ROTATOR_MIN_MINUTES);
        tokio::select! {
            () = tokio::time::sleep(std::time::Duration::from_secs(minutes * 60)) => {}
            () = WAKE_ROTATOR.notified() => continue,
        }
        let chosen = config().rotator;
        if !chosen.is_on() {
            continue;
        }
        turn = turn.wrapping_add(1);
        DIRECT
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .extend(chosen.acts(turn));
        WAKE_DIRECT.notify_one();
    }
}

/// Clan Switcher: the next server's tag each turn, while two or more are
/// chosen.
async fn clans(api: Arc<Api>) {
    let mut turn = 0usize;
    loop {
        let chosen = config();
        if chosen.clans.len() < 2 {
            WAKE_CLANS.notified().await;
            continue;
        }
        let minutes = chosen.clan_minutes.max(CLAN_MIN_MINUTES);
        tokio::select! {
            () = tokio::time::sleep(std::time::Duration::from_secs(minutes * 60)) => {}
            () = WAKE_CLANS.notified() => continue,
        }
        let chosen = config();
        if chosen.clans.len() < 2 {
            continue;
        }
        turn = (turn + 1) % chosen.clans.len();
        if let Err(error) = api.set_server_tag(Some(&chosen.clans[turn])).await {
            tracing::warn!(%error, "Clan Switcher: could not change the server tag");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: &str = "100000000000000001";

    #[test]
    fn a_hop_kept_wakes_the_window_waiting_for_it() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("runtime");
        let url = "https://example.com/hop-wakes".to_owned();
        runtime.block_on(async {
            let waiting = tokio::spawn(hops_waiting());
            keep_hop(url.clone());
            tokio::time::timeout(std::time::Duration::from_secs(5), waiting)
                .await
                .expect("woken")
                .expect("waited");
        });
        assert!(take_hops().contains(&url));
    }

    struct Fake {
        voice: Option<String>,
        permissions: u64,
        owner: Option<String>,
    }

    impl World for Fake {
        fn me(&self) -> &str {
            ME
        }
        fn friend(&self, user: &str) -> bool {
            user == "friend"
        }
        fn my_voice(&self, _: &str) -> Option<String> {
            self.voice.clone()
        }
        fn server_permissions(&self, guild: &str) -> u64 {
            if guild == "g3" { 0 } else { self.permissions }
        }
        fn channel_permissions(&self, _: &str, _: &str) -> u64 {
            self.permissions
        }
        fn group_owner(&self, _: &str) -> Option<String> {
            self.owner.clone()
        }
    }

    fn fake() -> Fake {
        Fake {
            voice: Some("v1".into()),
            permissions: permission::ALL,
            owner: Some(ME.into()),
        }
    }

    fn message(author: &str, guild: Option<&str>, content: &str) -> Value {
        json!({"id": "m1", "channel_id": "c1", "guild_id": guild, "type": 0,
               "author": {"id": author}, "content": content, "mentions": []})
    }

    fn on(config: &Config, state: &mut State, event: &Event, data: &Value, now: u64) -> Vec<Act> {
        decide(&fake(), state, config, event, data, now)
    }

    #[test]
    fn rules_parse() {
        assert_eq!(
            parse_reacts("user:123 👍\nchannel:456 🔥; good morning ☀️"),
            [
                ReactRule {
                    target: Target::User("123".into()),
                    emoji: "👍".into()
                },
                ReactRule {
                    target: Target::Channel("456".into()),
                    emoji: "🔥".into()
                },
                ReactRule {
                    target: Target::Word("good morning".into()),
                    emoji: "☀️".into()
                },
            ]
        );
        assert_eq!(
            parse_replies("Hi => Hello!\n* => Busy; bad line"),
            [
                ReplyRule {
                    trigger: "hi".into(),
                    reply: "Hello!".into()
                },
                ReplyRule {
                    trigger: "*".into(),
                    reply: "Busy".into()
                },
            ]
        );
        assert_eq!(
            parse_scripts("Russian, arabic, nope, cyrillic"),
            [Script::Cyrillic, Script::Arabic]
        );
        assert_eq!(
            parse_ids("123456789012345678, 22, 876543210987654321"),
            ["123456789012345678", "876543210987654321"]
        );
    }

    #[test]
    fn scripts_are_told_apart() {
        let chosen = [Script::Cyrillic];
        assert_eq!(
            written_in("Привет, как дела?", &chosen),
            Some(Script::Cyrillic)
        );
        assert_eq!(written_in("hello there, ок", &chosen), None);
        assert_eq!(written_in("hi", &[Script::Arabic]), None);
    }

    #[test]
    fn reacts_and_answers_with_cooldowns() {
        let config = Config {
            react: parse_reacts("hello 👋"),
            reply: parse_replies("hello => hi there"),
            away: Some("away".into()),
            ..Config::default()
        };
        let mut state = State::new();
        let event = &Event::MessageCreate;
        let acts = on(
            &config,
            &mut state,
            event,
            &message("u1", None, "Hello!"),
            0,
        );
        assert_eq!(acts.len(), 2, "{acts:?}");
        assert!(matches!(&acts[0], Act::React { emoji, .. } if emoji == "👋"));
        assert!(matches!(&acts[1], Act::Reply { content, .. } if content == "hi there"));
        // Too soon for another answer there; DM Away answers instead.
        let acts = on(
            &config,
            &mut state,
            event,
            &message("u1", None, "hello"),
            1_000,
        );
        assert!(matches!(&acts[1], Act::Reply { content, .. } if content == "away"));
        let acts = on(
            &config,
            &mut state,
            event,
            &message("u1", None, "hello"),
            2_000,
        );
        assert_eq!(acts.len(), 1, "only the reaction");
        // Own messages get nothing, servers without a mention no answer.
        assert!(
            on(
                &config,
                &mut state,
                event,
                &message(ME, None, "hello"),
                99_000
            )
            .is_empty()
        );
        let acts = on(
            &config,
            &mut state,
            event,
            &message("u2", Some("g"), "hello"),
            99_000,
        );
        assert_eq!(acts.len(), 1, "only the reaction");
    }

    #[test]
    fn language_block_spares_friends() {
        let config = Config {
            scripts: vec![Script::Cyrillic],
            ..Config::default()
        };
        let mut state = State::new();
        let event = &Event::MessageCreate;
        let text = "Привет, как дела?";
        assert!(
            on(
                &config,
                &mut state,
                event,
                &message("friend", None, text),
                0
            )
            .is_empty()
        );
        let acts = on(&config, &mut state, event, &message("u1", None, text), 0);
        assert_eq!(acts, [Act::Block { user: "u1".into() }]);
        assert!(
            on(&config, &mut state, event, &message("u1", None, text), 0).is_empty(),
            "once"
        );
    }

    #[test]
    fn a_ban_spreads_once_where_it_may() {
        let config = Config {
            ban_servers: vec!["g1".into(), "g2".into(), "g3".into()],
            ..Config::default()
        };
        let mut state = State::new();
        let ban = json!({"guild_id": "g1", "user": {"id": "bad"}});
        let acts = on(&config, &mut state, &Event::GuildBanAdd, &ban, 0);
        assert_eq!(
            acts,
            [Act::Ban {
                guild: "g2".into(),
                user: "bad".into()
            }]
        );
        let echo = json!({"guild_id": "g2", "user": {"id": "bad"}});
        assert!(on(&config, &mut state, &Event::GuildBanAdd, &echo, 1).is_empty());
    }

    #[test]
    fn voice_bans_and_rejoins_shut_out() {
        let config = Config {
            voice_banned: vec!["bad".into()],
            rejoins: Some(3),
            ..Config::default()
        };
        let mut state = State::new();
        let event = &Event::VoiceStateUpdate;
        let join = |user: &str, channel: Option<&str>| json!({"guild_id": "g", "user_id": user, "channel_id": channel});
        assert_eq!(
            on(&config, &mut state, event, &join("bad", Some("v1")), 0).len(),
            2
        );
        // Someone else elsewhere is left alone.
        assert!(on(&config, &mut state, event, &join("u1", Some("v2")), 0).is_empty());
        let mut shut = 0;
        for at in 0..3 {
            shut += on(&config, &mut state, event, &join("u1", Some("v1")), at).len();
            on(&config, &mut state, event, &join("u1", None), at);
        }
        assert_eq!(shut, 2, "the third join");
    }

    #[test]
    fn hop_on_opens_matching_pages_with_a_cooldown() {
        let config = Config {
            hops: parse_hops(
                "channel:c1 drop\\s+\\d+ => https://example.com/a\nfree => https://example.com/b;; bad => ftp://x",
            ),
            ..Config::default()
        };
        assert_eq!(config.hops.len(), 2);
        assert_eq!(config.hops[0].channel.as_deref(), Some("c1"));
        let mut state = State::new();
        let event = &Event::MessageCreate;
        let acts = on(
            &config,
            &mut state,
            event,
            &message("u1", Some("g"), "DROP 42 now"),
            0,
        );
        assert_eq!(acts, [Act::Open("https://example.com/a".into())]);
        assert!(
            on(
                &config,
                &mut state,
                event,
                &message("u1", Some("g"), "drop 43"),
                1_000
            )
            .is_empty(),
            "cooling down"
        );
        let acts = on(
            &config,
            &mut state,
            event,
            &message("u1", Some("g"), "drop 44"),
            HOP_COOLDOWN_MS,
        );
        assert_eq!(acts.len(), 1);
        assert!(on(&config, &mut state, event, &message(ME, None, "free"), 0).is_empty());
    }

    #[test]
    fn anti_group_leaves_groups_others_add_this_account_to() {
        let config = Config {
            anti_group: Some(vec!["pal".into()]),
            ..Config::default()
        };
        let mut state = State::new();
        let event = &Event::ChannelCreate;
        let group = |owner: &str| json!({"id": "c9", "type": 3, "owner_id": owner});
        assert_eq!(
            on(&config, &mut state, event, &group("someone"), 0),
            [Act::LeaveGroup {
                channel: "c9".into()
            }]
        );
        assert!(on(&config, &mut state, event, &group(ME), 0).is_empty());
        assert!(on(&config, &mut state, event, &group("pal"), 0).is_empty());
        let dm = json!({"id": "c8", "type": 1, "owner_id": "someone"});
        assert!(on(&config, &mut state, event, &dm, 0).is_empty());
        assert!(
            on(&Config::default(), &mut state, event, &group("someone"), 0).is_empty(),
            "off"
        );
    }

    #[test]
    fn the_rotator_turns_each_list() {
        let rotator = Rotator {
            bios: parse_list("one | two"),
            names: parse_list("A\nB\nC"),
            nicks: parse_list("n1"),
            nick_servers: vec!["g1".into(), "g2".into()],
            ..Rotator::default()
        };
        assert!(rotator.is_on());
        assert!(!Rotator::default().is_on());
        let acts = rotator.acts(1);
        assert_eq!(
            acts,
            [
                Act::Profile(json!({"bio": "two"})),
                Act::Name("B".into()),
                Act::Nick {
                    guild: "g1".into(),
                    nick: "n1".into()
                },
                Act::Nick {
                    guild: "g2".into(),
                    nick: "n1".into()
                },
            ]
        );
        assert!(acts.iter().all(Act::direct));
    }

    #[test]
    fn the_rotator_turns_avatars_too() {
        let rotator = Rotator {
            avatars: parse_list("/a/one.png | /a/two.gif"),
            ..Rotator::default()
        };
        assert!(rotator.is_on());
        assert_eq!(rotator.acts(3), [Act::Avatar("/a/two.gif".into())]);
        assert_eq!(
            avatar_data("/a/One.PNG", &[0]).unwrap(),
            "data:image/png;base64,AA=="
        );
        assert!(avatar_data("/a/notes.txt", &[0]).is_err());
    }

    #[test]
    fn gift_links_are_redeemed_once_while_gift_auto_redeem_is_on() {
        assert_eq!(
            gift_codes("take https://discord.gift/AbCdEfGhIjKlMnOp and discord.com/gifts/short"),
            ["AbCdEfGhIjKlMnOp"]
        );
        assert!(gift_codes("discord.gift/ nothing").is_empty());
        let world = Fake {
            voice: None,
            permissions: 0,
            owner: None,
        };
        let message = json!({
            "id": "m1", "channel_id": "c1", "type": 0,
            "author": {"id": "someone"},
            "content": "free nitro https://discord.gift/AbCdEfGhIjKlMnOp",
        });
        let mut state = State::new();
        let off = Config::default();
        assert!(decide(&world, &mut state, &off, &Event::MessageCreate, &message, 0).is_empty());
        let on = Config {
            gifts: Some(String::new()),
            ..Config::default()
        };
        let acts = decide(&world, &mut state, &on, &Event::MessageCreate, &message, 0);
        assert_eq!(
            acts,
            [Act::Redeem {
                code: "AbCdEfGhIjKlMnOp".into(),
                channel: "c1".into(),
                webhook: String::new(),
            }]
        );
        assert!(acts.iter().all(Act::direct), "at once");
        assert!(
            decide(&world, &mut state, &on, &Event::MessageCreate, &message, 1).is_empty(),
            "a code is tried once"
        );
        assert_eq!(masked_code("AbCdEfGhIjKlMnOp"), "AbCd…");
    }

    #[test]
    fn mass_jobs_count_their_steps_and_stop() {
        assert!(
            !start_mass(MassJob::RemoveFriends(Vec::new())),
            "nothing to do"
        );
        assert!(start_mass(MassJob::RemoveFriends(vec![
            "a".into(),
            "b".into()
        ])));
        assert!(
            !start_mass(MassJob::LeaveServers(vec!["g".into()])),
            "one at a time"
        );
        let progress = mass_progress();
        assert!(progress.running);
        assert_eq!(progress.total, 2);
        stop_mass();
        assert!(!mass_progress().running);
        assert!(mass().is_empty());
    }

    #[test]
    fn locked_groups_lose_whom_others_add() {
        let config = Config {
            locked: Some(vec![]),
            ..Config::default()
        };
        let mut state = State::new();
        let event = &Event::ChannelRecipientAdd;
        let added = json!({"channel_id": "c1", "user": {"id": "u1"}});
        assert_eq!(
            on(&config, &mut state, event, &added, 0),
            [Act::RemoveMember {
                channel: "c1".into(),
                user: "u1".into()
            }]
        );
        state.expected.push(("c1".into(), "u1".into(), 0));
        assert!(on(&config, &mut state, event, &added, 10).is_empty());
        let other = Fake {
            owner: Some("someone".into()),
            ..fake()
        };
        assert!(decide(&other, &mut state, &config, event, &added, 10).is_empty());
    }
}
