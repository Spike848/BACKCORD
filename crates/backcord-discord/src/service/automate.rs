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
});
static QUEUE: Mutex<VecDeque<Act>> = Mutex::new(VecDeque::new());
static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| Mutex::new(State::new()));
static WAKE: Notify = Notify::const_new();
static WAKE_CLANS: Notify = Notify::const_new();

/// Changes what the automations are set to.
pub fn configure(change: impl FnOnce(&mut Config)) {
    let mut config = CONFIG
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let before = (config.clans.clone(), config.clan_minutes);
    change(&mut config);
    if (config.clans.clone(), config.clan_minutes) != before {
        WAKE_CLANS.notify_one();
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
    tokio::join!(acts(api.clone()), clans(api));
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
