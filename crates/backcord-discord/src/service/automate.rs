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
/// Auto Claim claims the same channel at most this often, in ms.
pub const CLAIM_COOLDOWN_MS: u64 = 30_000;
/// Recent Ban remembers at most this many who joined.
const RECENT_MOST: usize = 200;
/// Share Ban Permission counts a person's asks in this window, in ms, and
/// takes at most this many in it.
pub const SHARE_BAN_WINDOW_MS: u64 = 30_000;
pub const SHARE_BAN_MOST: usize = 3;
/// The longest timeout Discord gives, in ms.
const TIMEOUT_MOST_MS: u64 = 28 * 86_400_000;
/// How many lines of what Share Permissions did are kept.
const SHARE_NOTES_KEPT: usize = 50;
/// The permission overwrite a temporary voice channel's bot gives its
/// owner: View Channel and Connect, nothing else.
const OWNER_ALLOW: u64 = permission::VIEW_CHANNEL | permission::CONNECT;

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
        // Without the webhook's address, which lets anyone post to it.
        let error = error.without_url();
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

/// Auto Claim: the servers it claims in, and the voice bot's command.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Claim {
    pub servers: Vec<String>,
    pub command: String,
}

/// Recent Ban: the voice bot's ban and kick commands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecentBan {
    pub ban: String,
    pub kick: String,
}

/// Share Ban Permission: those who may ask, the prefix they write, and the
/// voice bot's ban command sent for them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShareBan {
    pub people: Vec<String>,
    pub prefix: String,
    pub command: String,
}

/// A Share Permissions grant: whom, in which server (and channel, if one),
/// until when in Unix ms, how many times each command (0 for no limit),
/// and which commands (`all` for every one, and none without any).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Share {
    pub user: String,
    pub guild: String,
    pub channel: Option<String>,
    pub until_ms: Option<u64>,
    pub uses: u32,
    pub perms: Vec<String>,
}

/// What `perms:` may name.
const SHARE_PERMS: [&str; 9] = [
    "all",
    "timeout",
    "kick",
    "ban",
    "rename",
    "addrole",
    "mute",
    "disconnect",
    "move",
];

/// Share Permissions' grants, one a line: `USER SERVER`, then
/// `perms:kick,ban,...` and, if wished, `channel:ID`, `until:YYYY-MM-DD`
/// (through that day, UTC) and `uses:N`. One that doesn't say what it
/// allows, or whose limit can't be read, grants nothing ([`idle_shares`]).
pub fn parse_shares(text: &str) -> Vec<Share> {
    text.lines()
        .filter_map(|line| parse_share(line)?.ok())
        .collect()
}

/// The lines meant as a grant that grant nothing: no command in `perms:`,
/// or a `channel:`, `until:` or `uses:` that can't be read.
pub fn idle_shares(text: &str) -> Vec<&str> {
    text.lines()
        .map(str::trim)
        .filter(|line| matches!(parse_share(line), Some(Err(()))))
        .collect()
}

/// The grant `line` writes; none when it isn't one, an error when it grants
/// nothing: a mistyped limit must not be no limit.
fn parse_share(line: &str) -> Option<Result<Share, ()>> {
    let mut words = line.split_whitespace();
    let user = words.next().and_then(written_id)?;
    let guild = words.next().and_then(written_id)?;
    let mut share = Share {
        user,
        guild,
        channel: None,
        until_ms: None,
        uses: 0,
        perms: Vec::new(),
    };
    let mut read = true;
    for word in words {
        let Some((name, value)) = word.split_once(':') else {
            continue;
        };
        match name.to_lowercase().as_str() {
            "channel" => {
                share.channel = written_id(value);
                read &= share.channel.is_some();
            }
            "until" => {
                share.until_ms = chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d")
                    .ok()
                    .and_then(|day| day.and_hms_opt(23, 59, 59))
                    .map(|end| end.and_utc().timestamp_millis().max(0) as u64);
                read &= share.until_ms.is_some();
            }
            "uses" => match value.parse() {
                Ok(uses) => share.uses = uses,
                Err(_) => read = false,
            },
            "perms" => {
                share.perms = value
                    .split(',')
                    .map(|perm| perm.trim().to_lowercase())
                    .filter(|perm| SHARE_PERMS.contains(&perm.as_str()))
                    .collect();
            }
            _ => {}
        }
    }
    Some(if read && !share.perms.is_empty() {
        Ok(share)
    } else {
        Err(())
    })
}

/// Where the uses of the grants with a limit are kept, so that a restart
/// doesn't give them all back.
static SHARE_FILE: Mutex<Option<std::path::PathBuf>> = Mutex::new(None);

/// Keeps the uses of Share Permissions' grants in `file`, and takes up those
/// it has.
pub fn keep_share_uses(file: std::path::PathBuf) {
    let done = crate::kept_file::read(&file);
    *SHARE_FILE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(file);
    STATE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .share_uses = done;
}

/// Writes the uses done, if they're kept.
fn write_share_uses(done: &HashMap<String, u32>) {
    let file = SHARE_FILE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(file) = &*file else {
        return;
    };
    let written = serde_json::to_vec(done)
        .map_err(std::io::Error::other)
        .and_then(|bytes| crate::kept_file::write(file, bytes));
    if let Err(error) = written {
        tracing::warn!(%error, "Share Permissions: could not keep the uses done");
    }
}

/// What Share Permissions did last, newest last, for its settings to show.
static SHARE_NOTES: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());

fn note_share(line: String) {
    let mut notes = SHARE_NOTES
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if notes.len() >= SHARE_NOTES_KEPT {
        notes.pop_front();
    }
    notes.push_back(line);
}

/// What Share Permissions did, oldest first.
pub fn share_notes() -> Vec<String> {
    SHARE_NOTES
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .iter()
        .cloned()
        .collect()
}

/// Whether Recent Ban is on, for its keys.
pub fn recent_ban_on() -> bool {
    CONFIG
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .recent_ban
        .is_some()
}

/// Why Recent Ban did nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotPunished {
    Off,
    NotInVoice,
    NotOwner,
    Nobody,
}

/// Recent Ban: whoever joined this account's voice channel last, while it
/// owns the channel, has the voice bot's ban command (or kick) sent in the
/// channel's chat; their id.
pub fn punish_recent(kick: bool) -> Result<String, NotPunished> {
    let recent = config().recent_ban.ok_or(NotPunished::Off)?;
    let (act, user) = punish(
        &mut STATE
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()),
        &recent,
        kick,
    )?;
    enqueue(act);
    Ok(user)
}

fn punish(state: &mut State, recent: &RecentBan, kick: bool) -> Result<(Act, String), NotPunished> {
    let (guild, channel, owned) = state.mine.clone().ok_or(NotPunished::NotInVoice)?;
    if !owned {
        return Err(NotPunished::NotOwner);
    }
    let at = state
        .recent
        .iter()
        .rposition(|(server, room, _)| *server == guild && *room == channel)
        .ok_or(NotPunished::Nobody)?;
    let (.., user) = state.recent.remove(at);
    let command = if kick { &recent.kick } else { &recent.ban };
    let act = Act::Reply {
        guild: Some(guild),
        channel,
        message: None,
        content: format!("{command} {user}"),
    };
    Ok((act, user))
}

/// Puts `act` in the spaced queue, and wakes it.
fn enqueue(act: Act) {
    let mut queue = QUEUE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if queue.len() >= QUEUE_MOST {
        tracing::warn!("risky automations: too much to do; dropping the rest");
        return;
    }
    queue.push_back(act);
    drop(queue);
    WAKE.notify_one();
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
    /// Auto Claim, while on.
    pub claim: Option<Claim>,
    /// Recent Ban, while on.
    pub recent_ban: Option<RecentBan>,
    /// Share Ban Permission, while on.
    pub share_ban: Option<ShareBan>,
    /// Share Permissions' grants; none while off.
    pub shares: Vec<Share>,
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
    claim: None,
    recent_ban: None,
    share_ban: None,
    shares: Vec::new(),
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
/// Which mass action is the current one, counted up by each start and stop;
/// and which one the step being done belongs to. A step a stopped action
/// was already waiting on mustn't add its follow-ups, nor its count, to the
/// next action's.
static MASS_JOB: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static STEP_JOB: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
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
    /// Share Permissions: a member moderated as asked in `message` of
    /// `channel`, which a reaction answers.
    Moderate {
        guild: String,
        user: String,
        what: Moderation,
        channel: String,
        message: String,
    },
}

/// What Share Permissions does to a member.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Moderation {
    /// Timed out until then, in Unix ms, or the timeout ended.
    Timeout(Option<u64>),
    Kick,
    Ban,
    Unban,
    Nick(String),
    AddRole(String),
    Mute(bool),
    Disconnect,
    /// Moved to this voice channel.
    Move(String),
}

impl Act {
    /// What it is, for the log: never what it carries, a webhook's address
    /// or a gift's code among it.
    fn kind(&self) -> &'static str {
        match self {
            Act::React { .. } => "react",
            Act::Reply { .. } => "reply",
            Act::Block { .. } => "block",
            Act::Ban { .. } => "ban",
            Act::Disconnect { .. } => "disconnect",
            Act::ShutOut { .. } => "shut out",
            Act::RemoveMember { .. } => "remove member",
            Act::LeaveGroup { .. } => "leave group",
            Act::Open(_) => "open page",
            Act::Profile(_) => "profile",
            Act::Name(_) => "name",
            Act::Nick { .. } => "nickname",
            Act::Avatar(_) => "avatar",
            Act::Redeem { .. } => "redeem gift",
            Act::Unfriend { .. } => "unfriend",
            Act::LeaveServer { .. } => "leave server",
            Act::KickAll { .. } => "kick all",
            Act::Purge { .. } => "purge",
            Act::Delete { .. } => "delete",
            Act::Moderate { .. } => "moderate",
        }
    }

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
                | Act::Moderate { .. }
        )
    }

    /// Whether what decided it is still on: turned off, what waits in the
    /// queues isn't done. The mass actions' steps have their own Stop.
    fn wanted(&self, config: &Config) -> bool {
        match self {
            Act::React { .. } => !config.react.is_empty(),
            Act::Reply {
                message: Some(_), ..
            } => !config.reply.is_empty(),
            Act::Reply { guild: None, .. } => config.away.is_some(),
            Act::Reply { .. } => {
                config.claim.is_some() || config.recent_ban.is_some() || config.share_ban.is_some()
            }
            Act::Block { .. } => !config.scripts.is_empty(),
            Act::Ban { .. } => config.ban_servers.len() >= 2,
            Act::Disconnect { .. } | Act::ShutOut { .. } => {
                !config.voice_banned.is_empty() || config.rejoins.is_some()
            }
            Act::RemoveMember { .. } => config.locked.is_some(),
            Act::Moderate { .. } => !config.shares.is_empty(),
            Act::LeaveGroup { .. } => config.anti_group.is_some(),
            Act::Profile(_) | Act::Name(_) | Act::Nick { .. } | Act::Avatar(_) => {
                config.rotator.is_on()
            }
            Act::Redeem { .. } => config.gifts.is_some(),
            Act::Open(_)
            | Act::Unfriend { .. }
            | Act::LeaveServer { .. }
            | Act::KickAll { .. }
            | Act::Purge { .. }
            | Act::Delete { .. } => true,
        }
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
    /// When Auto Claim last claimed each channel.
    claimed: HashMap<String, u64>,
    /// Recent Ban: who joined this account's voice channel, oldest first,
    /// by server, channel and person.
    recent: Vec<(String, String, String)>,
    /// This account's voice channel, by server and channel, and whether it
    /// owns it.
    mine: Option<(String, String, bool)>,
    /// Share Ban Permission's asks: who, whom, when.
    share_bans: Vec<(String, String, u64)>,
    /// Share Permissions' commands done, by grant and command.
    share_uses: HashMap<String, u32>,
}

impl State {
    /// Takes in where `data`'s person was in voice before this update,
    /// `before`, as the session knew it: someone already in a channel when
    /// BACKCORD started then isn't taken for one who just joined it.
    fn voice_was(&mut self, data: &Value, before: Option<&str>) {
        let (Some(guild), Some(user)) = (data["guild_id"].as_str(), data["user_id"].as_str())
        else {
            return;
        };
        let key = (guild.to_owned(), user.to_owned());
        match before {
            Some(channel) => self.channels.insert(key, channel.to_owned()),
            None => self.channels.remove(&key),
        };
    }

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
            claimed: HashMap::new(),
            recent: Vec::new(),
            mine: None,
            share_bans: Vec::new(),
            share_uses: HashMap::new(),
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
    /// The voice channel someone is in, in `guild`.
    fn voice_of(&self, guild: &str, user: &str) -> Option<String>;
    fn channel_name(&self, guild: &str, channel: &str) -> Option<String>;
    /// Who owns a temporary voice channel: the member its overwrites give
    /// View Channel and Connect alone.
    fn vc_owner(&self, guild: &str, channel: &str) -> Option<String>;
    /// Whether `channel` is one of `guild`'s voice channels.
    fn is_voice(&self, guild: &str, channel: &str) -> bool;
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

    fn voice_of(&self, guild: &str, user: &str) -> Option<String> {
        self.voice_channel_of(guild, user).map(str::to_owned)
    }

    fn channel_name(&self, guild: &str, channel: &str) -> Option<String> {
        self.servers
            .iter()
            .find(|server| server.id == guild)?
            .channel(channel)
            .map(|channel| channel.name.clone())
    }

    fn vc_owner(&self, guild: &str, channel: &str) -> Option<String> {
        self.servers
            .iter()
            .find(|server| server.id == guild)?
            .channel(channel)?
            .overwrites
            .iter()
            .find(|overwrite| overwrite.member && overwrite.allow == OWNER_ALLOW)
            .map(|overwrite| overwrite.id.clone())
    }

    fn is_voice(&self, guild: &str, channel: &str) -> bool {
        self.servers
            .iter()
            .find(|server| server.id == guild)
            .is_some_and(|server| {
                server
                    .voice_channels
                    .iter()
                    .any(|known| known.id == channel)
            })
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
        // Recent Ban: whether this account owns its voice channel changes
        // with the channel's overwrites, not only as people come and go.
        Event::ChannelUpdate => {
            if let Some(guild) = data["guild_id"].as_str() {
                note_mine(world, state, guild);
            }
            Vec::new()
        }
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
    // Share Ban Permission and Share Permissions: commands of those chosen.
    if let (Some(share), Some(guild)) = (&config.share_ban, guild)
        && let Some(act) = share_ban(world, state, share, author, guild, channel, content, now)
    {
        acts.push(act);
        return acts;
    }
    if !config.shares.is_empty()
        && let Some(act) = share_command(
            world,
            state,
            &config.shares,
            author,
            guild,
            channel,
            id,
            content,
            now,
        )
    {
        acts.push(act);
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
            // Past its wait an answer says nothing more: it goes, as those of
            // channels and people never heard again would stay for good.
            state
                .replied
                .retain(|_, at| now.saturating_sub(*at) < REPLY_COOLDOWN_MS);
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
            state
                .away
                .retain(|_, at| now.saturating_sub(*at) < AWAY_COOLDOWN_MS);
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
    let channel = data["channel_id"].as_str();
    let mut acts = Vec::new();
    if user == world.me() {
        // Recent Ban forgets who joined a channel this account left.
        state
            .recent
            .retain(|(server, room, _)| server != guild || Some(room.as_str()) == channel);
        note_mine(world, state, guild);
        // Auto Claim, as this account joins a channel.
        if let Some(channel) = channel {
            acts.extend(claim(world, state, config, guild, channel, now));
        }
        return acts;
    }
    let key = (guild.to_owned(), user.to_owned());
    let before = match channel {
        Some(channel) => state.channels.insert(key.clone(), channel.to_owned()),
        None => state.channels.remove(&key),
    };
    note_mine(world, state, guild);
    if let Some(mine) = world.my_voice(guild)
        && channel != Some(mine.as_str())
    {
        // Auto Claim, as the owner, or anyone, leaves this account's channel.
        let left = before.as_deref() == Some(mine.as_str());
        if left || world.vc_owner(guild, &mine).as_deref() == Some(user) {
            acts.extend(claim(world, state, config, guild, &mine, now));
        }
    }
    let Some(channel) = channel else {
        return acts;
    };
    if before.as_deref() == Some(channel) || world.my_voice(guild).as_deref() != Some(channel) {
        return acts;
    }
    // Recent Ban: who joined this account's channel, friends aside.
    if config.recent_ban.is_some() && !world.friend(user) {
        state
            .recent
            .push((guild.to_owned(), channel.to_owned(), user.to_owned()));
        if state.recent.len() > RECENT_MOST {
            state.recent.remove(0);
        }
    }
    let banned = config.voice_banned.iter().any(|known| known == user);
    let rejoined = config.rejoins.is_some_and(|most| {
        // Everyone's: someone who never comes back would stay for good.
        state.joins.retain(|_, joins| {
            joins.retain(|at| now.saturating_sub(*at) < REJOIN_WINDOW_MS);
            !joins.is_empty()
        });
        let joins = state.joins.entry(key.clone()).or_default();
        joins.push(now);
        let over = joins.len() as u32 >= most.max(2);
        if over {
            joins.clear();
        }
        over
    });
    if !banned && !rejoined {
        return acts;
    }
    let permissions = world.channel_permissions(guild, channel);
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

/// Keeps where this account is in voice in `guild`, and whether it owns
/// the channel, for Recent Ban.
fn note_mine(world: &impl World, state: &mut State, guild: &str) {
    match world.my_voice(guild) {
        Some(channel) => {
            let owned = world.vc_owner(guild, &channel).as_deref() == Some(world.me());
            state.mine = Some((guild.to_owned(), channel, owned));
        }
        None => {
            if state
                .mine
                .as_ref()
                .is_some_and(|(server, ..)| server == guild)
            {
                state.mine = None;
            }
        }
    }
}

/// Auto Claim: the voice bot's claim command, sent in `channel`'s chat, for
/// a temporary voice channel of a server chosen whose owner isn't in it,
/// unless this account owns it or claimed it in the last
/// [`CLAIM_COOLDOWN_MS`].
fn claim(
    world: &impl World,
    state: &mut State,
    config: &Config,
    guild: &str,
    channel: &str,
    now: u64,
) -> Option<Act> {
    let claim = config.claim.as_ref()?;
    if !claim.servers.iter().any(|server| server == guild)
        || !world
            .channel_name(guild, channel)
            .is_some_and(|name| is_custom_vc(&name))
    {
        return None;
    }
    let owner = world.vc_owner(guild, channel);
    if owner.as_deref() == Some(world.me())
        || owner
            .as_deref()
            .is_some_and(|owner| world.voice_of(guild, owner).as_deref() == Some(channel))
    {
        return None;
    }
    if state
        .claimed
        .get(channel)
        .is_some_and(|at| now.saturating_sub(*at) < CLAIM_COOLDOWN_MS)
    {
        return None;
    }
    // A temporary channel goes, and its claim with it.
    state
        .claimed
        .retain(|_, at| now.saturating_sub(*at) < CLAIM_COOLDOWN_MS);
    state.claimed.insert(channel.to_owned(), now);
    Some(Act::Reply {
        guild: Some(guild.to_owned()),
        channel: channel.to_owned(),
        message: None,
        content: claim.command.clone(),
    })
}

/// Whether a voice channel's name is a temporary one's: not as a server's
/// own are named, `VC 1` and the like, after any ∞, | and spaces.
pub fn is_custom_vc(name: &str) -> bool {
    let name = name
        .trim()
        .trim_start_matches(|c: char| c == '∞' || c == '|' || c.is_whitespace());
    let numbered = name.strip_prefix("VC").is_some_and(|rest| {
        rest.starts_with(char::is_whitespace) && {
            let number = rest.trim_start();
            !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())
        }
    });
    !name.is_empty() && !numbered
}

/// A user id as written in a command: bare, or as a mention.
fn written_id(word: &str) -> Option<String> {
    let id = word.trim_matches(|c: char| matches!(c, '<' | '@' | '!' | '&' | '>'));
    ((15..=21).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit())).then(|| id.to_owned())
}

/// A length as Share Permissions' commands write it: a number, and s, m,
/// h, d or w (seconds without), in ms.
fn length_ms(word: &str) -> Option<u64> {
    let digits = word.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let number: u64 = digits.parse().ok()?;
    let unit = match &word[digits.len()..] {
        "" | "s" => 1_000,
        "m" => 60_000,
        "h" => 3_600_000,
        "d" => 86_400_000,
        "w" => 604_800_000,
        _ => return None,
    };
    Some(number.saturating_mul(unit))
}

/// Share Ban Permission: someone chosen writing the prefix and a user id in
/// a voice channel's chat has its voice ban command sent there, at most
/// [`SHARE_BAN_MOST`] a person every [`SHARE_BAN_WINDOW_MS`], never the
/// same one twice in it.
#[allow(clippy::too_many_arguments, reason = "the message's parts, read once")]
fn share_ban(
    world: &impl World,
    state: &mut State,
    share: &ShareBan,
    author: &str,
    guild: &str,
    channel: &str,
    content: &str,
    now: u64,
) -> Option<Act> {
    if !share.people.iter().any(|id| id == author) || share.prefix.is_empty() {
        return None;
    }
    let rest = content.trim().strip_prefix(share.prefix.as_str())?;
    if !rest.starts_with(char::is_whitespace) || !world.is_voice(guild, channel) {
        return None;
    }
    let target = written_id(rest.split_whitespace().next()?)?;
    if target == world.me() {
        return None;
    }
    state
        .share_bans
        .retain(|(.., at)| now.saturating_sub(*at) < SHARE_BAN_WINDOW_MS);
    let theirs = || state.share_bans.iter().filter(|(who, ..)| who == author);
    if theirs().count() >= SHARE_BAN_MOST || theirs().any(|(_, whom, _)| *whom == target) {
        return None;
    }
    state
        .share_bans
        .push((author.to_owned(), target.clone(), now));
    Some(Act::Reply {
        guild: Some(guild.to_owned()),
        channel: channel.to_owned(),
        message: None,
        content: format!("{} {target}", share.command),
    })
}

/// Share Permissions: a command of someone granted, in a DM or in the
/// server granted, done as this account; at most `uses` times each.
#[allow(clippy::too_many_arguments, reason = "the message's parts, read once")]
fn share_command(
    world: &impl World,
    state: &mut State,
    shares: &[Share],
    author: &str,
    guild: Option<&str>,
    channel: &str,
    message: &str,
    content: &str,
    now: u64,
) -> Option<Act> {
    let mut words = content.trim().strip_prefix('+')?.split_whitespace();
    let command = words.next()?.to_lowercase();
    let perm = match command.as_str() {
        "timeout" | "tempmute" | "untimeout" => "timeout",
        "kick" => "kick",
        "ban" | "unban" => "ban",
        "rename" => "rename",
        "addrole" => "addrole",
        "mute" | "unmute" => "mute",
        "disconnect" => "disconnect",
        "move" => "move",
        _ => return None,
    };
    let share = shares.iter().find(|share| {
        share.user == author
            && share.until_ms.is_none_or(|until| now <= until)
            && guild.is_none_or(|guild| guild == share.guild)
            && share.channel.as_deref().is_none_or(|only| only == channel)
            && share.perms.iter().any(|held| held == "all" || held == perm)
    })?;
    let target = written_id(words.next()?)?;
    if target == world.me() {
        return None;
    }
    let what = match command.as_str() {
        "timeout" | "tempmute" => {
            let length = words.next().map_or(Some(600_000), length_ms)?;
            Moderation::Timeout(Some(now + length.min(TIMEOUT_MOST_MS)))
        }
        "untimeout" => Moderation::Timeout(None),
        "kick" => Moderation::Kick,
        "ban" => Moderation::Ban,
        "unban" => Moderation::Unban,
        "rename" => Moderation::Nick(words.collect::<Vec<_>>().join(" ")),
        // Never to oneself: a role with more permissions would be more than
        // was granted.
        "addrole" if target == author => return None,
        "addrole" => Moderation::AddRole(written_id(words.next()?)?),
        "mute" => Moderation::Mute(true),
        "unmute" => Moderation::Mute(false),
        "disconnect" => Moderation::Disconnect,
        _ => Moderation::Move(world.voice_of(&share.guild, author)?),
    };
    if share.uses > 0 {
        // Counted by what it does, not as written: `tempmute` is `timeout`,
        // else each alias had its own uses.
        let counted = if command == "tempmute" {
            "timeout".to_owned()
        } else {
            command
        };
        // By the grant whole: one written anew, with another day or limit,
        // counts from none.
        let grant = format!(
            "{author} {} {} {} {} {} {counted}",
            share.guild,
            share.channel.as_deref().unwrap_or("-"),
            share.until_ms.unwrap_or(0),
            share.uses,
            share.perms.join(","),
        );
        let used = state.share_uses.entry(grant).or_default();
        if *used >= share.uses {
            return None;
        }
        *used += 1;
        write_share_uses(&state.share_uses);
    }
    Some(Act::Moderate {
        guild: share.guild.clone(),
        user: target,
        what,
        channel: channel.to_owned(),
        message: message.to_owned(),
    })
}

/// Takes in an event, as the session sees it; for a voice state's,
/// `voice_before` is the channel its person was in before it.
pub(super) fn note(world: &impl World, event: &Event, data: &Value, voice_before: Option<&str>) {
    if !matches!(
        event,
        Event::MessageCreate
            | Event::GuildBanAdd
            | Event::VoiceStateUpdate
            | Event::ChannelRecipientAdd
            | Event::ChannelCreate
            | Event::ChannelUpdate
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
        && config.claim.is_none()
        && config.recent_ban.is_none()
        && config.share_ban.is_none()
        && config.shares.is_empty()
    {
        return;
    }
    let acts = {
        let mut state = STATE
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if *event == Event::VoiceStateUpdate {
            state.voice_was(data, voice_before);
        }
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
    if another_login(&api.login()) {
        forget_waiting();
    }
    tokio::join!(acts(api.clone()), clans(api.clone()), direct(api), rotate());
}

/// Whether `login` isn't the one the automations last ran for.
fn another_login(login: &str) -> bool {
    static LAST: Mutex<Option<String>> = Mutex::new(None);
    let login = crate::token::fingerprint(login);
    let mut last = LAST.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    last.replace(login.clone())
        .is_some_and(|last| last != login)
}

/// Drops what waits and what was remembered for the account before: its
/// steps left (friends to remove, servers to leave) aren't the next one's.
fn forget_waiting() {
    stop_mass();
    for queue in [&QUEUE, &DIRECT] {
        queue
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear();
    }
    let mut state = STATE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    // The grants stay in the settings, so what was used of them does too.
    let share_uses = std::mem::take(&mut state.share_uses);
    *state = State::new();
    state.share_uses = share_uses;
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
        if !act.wanted(&config()) {
            continue;
        }
        if let Err(error) = perform(&api, &act).await {
            tracing::warn!(%error, act = act.kind(), "risky automations: Discord refused");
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
            let nonce = crate::message::nonce();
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
        Act::Nick { guild, nick } => {
            // BACKCORD's own change: Anti Nickname Change leaves it.
            super::keep_nick::expect(guild, Some(nick));
            let set = api.set_member_nick(guild, None, nick).await;
            if set.is_err() {
                super::keep_nick::forget(guild);
            }
            set
        }
        Act::Unfriend { user } => api.remove_relationship(user, "Friends").await,
        Act::LeaveServer { guild } => api.leave_guild(guild).await,
        Act::Delete { channel, message } => api.delete(channel, message).await,
        Act::Moderate {
            guild,
            user,
            what,
            channel,
            message,
        } => {
            const REASON: &str = "Shared permission";
            let done = match what {
                Moderation::Timeout(until) => {
                    let until = until
                        .and_then(|ms| chrono::DateTime::from_timestamp_millis(ms as i64))
                        .map(|at| at.to_rfc3339());
                    api.time_out(guild, user, until.as_deref(), REASON).await
                }
                Moderation::Kick => api.kick(guild, user, REASON).await,
                Moderation::Ban => api.ban(guild, user, 0, REASON).await,
                Moderation::Unban => api.unban(guild, user).await,
                Moderation::Nick(nick) => api.set_member_nick(guild, Some(user), nick).await,
                Moderation::AddRole(role) => api.member_role(guild, user, role, true).await,
                Moderation::Mute(on) => {
                    api.modify_member_voice(guild, user, &json!({"mute": on}))
                        .await
                }
                Moderation::Disconnect => {
                    api.modify_member_voice(guild, user, &json!({"channel_id": null}))
                        .await
                }
                Moderation::Move(to) => {
                    api.modify_member_voice(guild, user, &json!({"channel_id": to}))
                        .await
                }
            };
            let outcome = match &done {
                Ok(()) => "done".to_owned(),
                Err(error) => format!("refused: {error}"),
            };
            note_share(format!("{what:?} on {user} in {guild}: {outcome}"));
            let answer = if done.is_ok() { "✅" } else { "❌" };
            if let Err(error) = api.react(channel, message, answer, true).await {
                tracing::warn!(%error, "Share Permissions: could not answer with a reaction");
            }
            done
        }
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
            let next = (steps.len() == 100 && *left > 100 && last.is_some()).then(|| Act::Purge {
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
    MASS_JOB.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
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
    let mut progress = progress();
    MASS_JOB.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    mass().clear();
    progress.running = false;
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
    let mut progress = progress();
    if !progress.running
        || STEP_JOB.load(std::sync::atomic::Ordering::Relaxed)
            != MASS_JOB.load(std::sync::atomic::Ordering::Relaxed)
    {
        return;
    }
    progress.total += steps.len();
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
            if !act.wanted(&config()) {
                continue;
            }
            if let Err(error) = perform(&api, &act).await {
                tracing::warn!(%error, act = act.kind(), "automations: Discord refused");
            }
            continue;
        }
        let (step, job) = {
            let _progress = progress();
            (
                mass().pop_front(),
                MASS_JOB.load(std::sync::atomic::Ordering::Relaxed),
            )
        };
        STEP_JOB.store(job, std::sync::atomic::Ordering::Relaxed);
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
        if !progress.running || job != MASS_JOB.load(std::sync::atomic::Ordering::Relaxed) {
            continue;
        }
        match (fetches(&step), result.is_ok()) {
            (false, true) => progress.done += 1,
            (false, false) => progress.failed += 1,
            (true, true) => {}
            // The rest was never found: told as a step refused.
            (true, false) => {
                progress.total += 1;
                progress.failed += 1;
            }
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

    #[test]
    fn what_waits_goes_once_its_automation_is_off() {
        let answer = Act::Reply {
            guild: None,
            channel: "c".into(),
            message: Some("m".into()),
            content: "hi".into(),
        };
        let mut config = Config {
            reply: parse_replies("* => hi"),
            ..Config::default()
        };
        assert!(answer.wanted(&config));
        config.reply.clear();
        assert!(!answer.wanted(&config));
        let user = "u".to_owned();
        assert!(!Act::Block { user: user.clone() }.wanted(&config));
        assert!(Act::Unfriend { user }.wanted(&config));
    }

    struct Fake {
        voice: Option<String>,
        permissions: u64,
        owner: Option<String>,
        /// Others in voice, and their channel.
        others: Vec<(&'static str, &'static str)>,
        /// The temporary voice channel's owner, and every channel's name.
        vc_owner: Option<String>,
        name: &'static str,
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
        fn voice_of(&self, _: &str, user: &str) -> Option<String> {
            if user == ME {
                return self.voice.clone();
            }
            self.others
                .iter()
                .find(|(who, _)| *who == user)
                .map(|(_, channel)| (*channel).to_owned())
        }
        fn channel_name(&self, _: &str, _: &str) -> Option<String> {
            Some(self.name.to_owned())
        }
        fn vc_owner(&self, _: &str, _: &str) -> Option<String> {
            self.vc_owner.clone()
        }
        fn is_voice(&self, _: &str, channel: &str) -> bool {
            channel.starts_with('v')
        }
    }

    fn fake() -> Fake {
        Fake {
            voice: Some("v1".into()),
            permissions: permission::ALL,
            owner: Some(ME.into()),
            others: Vec::new(),
            vc_owner: None,
            name: "Chill room",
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

    /// One is kept for each channel and person answered, which days of
    /// answering added up.
    #[test]
    fn answers_past_their_wait_are_forgotten() {
        let config = Config {
            reply: parse_replies("hello => hi there"),
            away: Some("away".into()),
            ..Config::default()
        };
        let mut state = State::new();
        for turn in 0..50u64 {
            for (text, wait) in [("hello", REPLY_COOLDOWN_MS), ("hm", AWAY_COOLDOWN_MS)] {
                let mut data = message(&format!("u{turn}"), None, text);
                data["channel_id"] = json!(format!("c{turn}"));
                let acts = on(
                    &config,
                    &mut state,
                    &Event::MessageCreate,
                    &data,
                    turn * wait,
                );
                assert_eq!(acts.len(), 1, "{text} {turn}");
            }
        }
        assert_eq!((state.replied.len(), state.away.len()), (1, 1));

        let mut state = State::new();
        for turn in 0..50u64 {
            let channel = format!("v{turn}");
            let world = Fake {
                voice: Some(channel.clone()),
                ..fake()
            };
            let joined = json!({"guild_id": "g", "user_id": ME, "channel_id": channel});
            let now = turn * CLAIM_COOLDOWN_MS;
            let event = &Event::VoiceStateUpdate;
            let acts = decide(&world, &mut state, &claiming(), event, &joined, now);
            assert_eq!(acts.len(), 1, "{channel}");
        }
        assert_eq!(state.claimed.len(), 1);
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

    /// Everyone who ever joined this account's channel used to stay in
    /// Rejoin Guard's joins until BACKCORD closed.
    #[test]
    fn rejoin_guard_forgets_joins_past_its_window() {
        let config = Config {
            rejoins: Some(3),
            ..Config::default()
        };
        let mut state = State::new();
        let event = &Event::VoiceStateUpdate;
        for person in 0..50u64 {
            let join =
                json!({"guild_id": "g", "user_id": format!("p{person}"), "channel_id": "v1"});
            on(&config, &mut state, event, &join, person * REJOIN_WINDOW_MS);
        }
        assert_eq!(state.joins.len(), 1, "the last one's");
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
            ..fake()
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

    const OWNER: &str = "100000000000000002";
    const PAL: &str = "100000000000000003";
    const BAD: &str = "100000000000000004";
    const GUILD: &str = "200000000000000009";

    fn claiming() -> Config {
        Config {
            claim: Some(Claim {
                servers: vec!["g".into()],
                command: "!voice-claim".into(),
            }),
            ..Config::default()
        }
    }

    #[test]
    fn auto_claim_claims_a_temporary_channel_its_owner_isnt_in() {
        let config = claiming();
        let event = &Event::VoiceStateUpdate;
        let joined = |guild: &str| json!({"guild_id": guild, "user_id": ME, "channel_id": "v1"});
        let claimed = [Act::Reply {
            guild: Some("g".into()),
            channel: "v1".into(),
            message: None,
            content: "!voice-claim".into(),
        }];
        // Its owner is there: nothing.
        let mut state = State::new();
        let world = Fake {
            vc_owner: Some(OWNER.into()),
            others: vec![(OWNER, "v1")],
            ..fake()
        };
        assert!(decide(&world, &mut state, &config, event, &joined("g"), 0).is_empty());
        // The owner leaves: it's claimed, once a while.
        let world = Fake {
            vc_owner: Some(OWNER.into()),
            ..fake()
        };
        let gone = json!({"guild_id": "g", "user_id": OWNER, "channel_id": null});
        assert_eq!(
            decide(&world, &mut state, &config, event, &gone, 1),
            claimed
        );
        assert!(decide(&world, &mut state, &config, event, &gone, 2).is_empty());
        assert_eq!(
            decide(
                &world,
                &mut state,
                &config,
                event,
                &gone,
                CLAIM_COOLDOWN_MS + 1
            ),
            claimed
        );
        // Joining one with no owner claims it.
        let mut state = State::new();
        assert_eq!(
            decide(&fake(), &mut state, &config, event, &joined("g"), 0),
            claimed
        );
        // Not a server's own channel, one this account owns, another
        // server, or while off.
        for (world, guild, config) in [
            (
                Fake {
                    name: "∞ | VC 2",
                    ..fake()
                },
                "g",
                claiming(),
            ),
            (
                Fake {
                    vc_owner: Some(ME.into()),
                    ..fake()
                },
                "g",
                claiming(),
            ),
            (fake(), "h", claiming()),
            (fake(), "g", Config::default()),
        ] {
            let mut state = State::new();
            assert!(decide(&world, &mut state, &config, event, &joined(guild), 0).is_empty());
        }
        assert!(is_custom_vc("Spike's lair") && is_custom_vc("VC party"));
        assert!(!is_custom_vc("VC 12") && !is_custom_vc("∞|VC 3") && !is_custom_vc(" "));
    }

    #[test]
    fn recent_ban_takes_the_last_who_joined_an_owned_channel_friends_aside() {
        let recent = RecentBan {
            ban: "!voice-ban".into(),
            kick: "!voice-kick".into(),
        };
        let config = Config {
            recent_ban: Some(recent.clone()),
            ..Config::default()
        };
        let event = &Event::VoiceStateUpdate;
        let joined = |user: &str| json!({"guild_id": "g", "user_id": user, "channel_id": "v1"});
        let world = Fake {
            vc_owner: Some(ME.into()),
            ..fake()
        };
        let mut state = State::new();
        for (at, user) in [BAD, "friend", PAL].into_iter().enumerate() {
            decide(&world, &mut state, &config, event, &joined(user), at as u64);
        }
        let (act, user) = punish(&mut state, &recent, false).expect("banned");
        assert_eq!(user, PAL);
        assert!(matches!(act, Act::Reply { channel, content, .. }
            if channel == "v1" && content == format!("!voice-ban {PAL}")));
        let (act, user) = punish(&mut state, &recent, true).expect("kicked");
        assert_eq!(user, BAD);
        assert!(
            matches!(act, Act::Reply { content, .. } if content == format!("!voice-kick {BAD}"))
        );
        assert_eq!(
            punish(&mut state, &recent, false).map(|(_, user)| user),
            Err(NotPunished::Nobody),
            "the friend is spared"
        );
        // A channel someone else owns: nothing.
        let mut state = State::new();
        decide(&fake(), &mut state, &config, event, &joined(BAD), 0);
        assert_eq!(
            punish(&mut state, &recent, false).map(|(_, user)| user),
            Err(NotPunished::NotOwner)
        );
    }

    #[test]
    fn recent_ban_skips_who_was_in_the_channel_already_and_sees_it_owned_once_updated() {
        let recent = RecentBan {
            ban: "!voice-ban".into(),
            kick: "!voice-kick".into(),
        };
        let config = Config {
            recent_ban: Some(recent.clone()),
            rejoins: Some(1),
            ..Config::default()
        };
        let event = &Event::VoiceStateUpdate;
        let muted = json!({"guild_id": "g", "user_id": BAD, "channel_id": "v1", "self_mute": true});
        let owned = Fake {
            vc_owner: Some(ME.into()),
            ..fake()
        };
        // In the channel before BACKCORD started: a mute isn't a join.
        let mut state = State::new();
        state.voice_was(&muted, Some("v1"));
        assert!(decide(&owned, &mut state, &config, event, &muted, 0).is_empty());
        assert_eq!(
            punish(&mut state, &recent, false).map(|(_, user)| user),
            Err(NotPunished::Nobody)
        );
        // Joining from nowhere is one.
        state.voice_was(&muted, None);
        decide(&owned, &mut state, &config, event, &muted, 1);
        assert_eq!(
            punish(&mut state, &recent, false).map(|(_, user)| user),
            Ok(BAD.to_owned())
        );
        // The channel became this account's after it joined it.
        let mut state = State::new();
        decide(&fake(), &mut state, &config, event, &muted, 0);
        assert_eq!(
            punish(&mut state, &recent, false).map(|(_, user)| user),
            Err(NotPunished::NotOwner)
        );
        let updated = json!({"id": "v1", "guild_id": "g", "type": 2});
        decide(
            &owned,
            &mut state,
            &config,
            &Event::ChannelUpdate,
            &updated,
            1,
        );
        assert_eq!(
            punish(&mut state, &recent, false).map(|(_, user)| user),
            Ok(BAD.to_owned())
        );
    }

    #[test]
    fn share_ban_sends_the_ban_for_those_chosen_in_voice_chats_with_a_limit() {
        let config = Config {
            share_ban: Some(ShareBan {
                people: vec![PAL.into()],
                prefix: "!vb".into(),
                command: "!voice-ban".into(),
            }),
            ..Config::default()
        };
        let mut state = State::new();
        let event = &Event::MessageCreate;
        let said = |author: &str, channel: &str, content: &str| {
            json!({"id": "m1", "channel_id": channel, "guild_id": "g", "type": 0,
                   "author": {"id": author}, "content": content, "mentions": []})
        };
        let target = |n: u8| format!("10000000000000010{n}");
        let acts = on(
            &config,
            &mut state,
            event,
            &said(PAL, "v1", &format!("!vb <@{BAD}>")),
            0,
        );
        assert_eq!(
            acts,
            [Act::Reply {
                guild: Some("g".into()),
                channel: "v1".into(),
                message: None,
                content: format!("!voice-ban {BAD}"),
            }]
        );
        assert!(
            on(
                &config,
                &mut state,
                event,
                &said(PAL, "v1", &format!("!vb {BAD}")),
                1
            )
            .is_empty(),
            "never the same twice"
        );
        for n in 1..=2 {
            let asked = said(PAL, "v1", &format!("!vb {}", target(n)));
            assert_eq!(on(&config, &mut state, event, &asked, 2).len(), 1);
        }
        let asked = said(PAL, "v1", &format!("!vb {}", target(3)));
        assert!(
            on(&config, &mut state, event, &asked, 3).is_empty(),
            "3 at most"
        );
        assert_eq!(
            on(&config, &mut state, event, &asked, SHARE_BAN_WINDOW_MS + 3).len(),
            1,
            "after the window"
        );
        let mut state = State::new();
        for (author, channel, content) in [
            (BAD, "v1", format!("!vb {PAL}")),
            (PAL, "c1", format!("!vb {BAD}")),
            (PAL, "v1", format!("!vbx {BAD}")),
            (PAL, "v1", format!("!vb {ME}")),
        ] {
            assert!(
                on(
                    &config,
                    &mut state,
                    event,
                    &said(author, channel, &content),
                    0
                )
                .is_empty()
            );
        }
    }

    #[test]
    fn share_permissions_do_what_was_granted_where_and_as_often() {
        let shares = parse_shares(&format!(
            "{PAL} {GUILD} uses:1 perms:kick,timeout\nnot a grant\n{BAD} {GUILD} until:2026-12-31 channel:{OWNER} perms:kick"
        ));
        assert_eq!(shares.len(), 2);
        assert_eq!(shares[0].perms, ["kick", "timeout"]);
        assert_eq!(shares[1].until_ms, Some(1798761599000));
        assert_eq!(shares[1].channel.as_deref(), Some(OWNER));
        let config = Config {
            shares,
            ..Config::default()
        };
        let mut state = State::new();
        let event = &Event::MessageCreate;
        let kick = message(PAL, None, &format!("+kick <@{BAD}>"));
        assert_eq!(
            on(&config, &mut state, event, &kick, 0),
            [Act::Moderate {
                guild: GUILD.into(),
                user: BAD.into(),
                what: Moderation::Kick,
                channel: "c1".into(),
                message: "m1".into(),
            }]
        );
        assert!(on(&config, &mut state, event, &kick, 1).is_empty(), "once");
        let timeout = message(PAL, Some(GUILD), &format!("+timeout {BAD} 1h"));
        assert!(matches!(
            &on(&config, &mut state, event, &timeout, 10)[..],
            [Act::Moderate {
                what: Moderation::Timeout(Some(3_600_010)),
                ..
            }]
        ));
        // The same action by its other name shares the one use.
        let tempmute = message(PAL, Some(GUILD), &format!("+tempmute {BAD} 1h"));
        assert!(
            on(&config, &mut state, event, &tempmute, 11).is_empty(),
            "tempmute counts as timeout"
        );
        for refused in [
            message(PAL, Some(GUILD), &format!("+ban {BAD}")),
            message(PAL, Some("300000000000000009"), &format!("+timeout {BAD}")),
            message(BAD, None, &format!("+kick {PAL}")),
        ] {
            assert!(on(&config, &mut state, event, &refused, 20).is_empty());
        }
        assert!(
            on(&Config::default(), &mut state, event, &timeout, 30).is_empty(),
            "off"
        );
        let ban = Act::Moderate {
            guild: GUILD.into(),
            user: BAD.into(),
            what: Moderation::Ban,
            channel: "c1".into(),
            message: "m1".into(),
        };
        assert!(!ban.direct(), "spaced as the other automations");
    }

    /// A grant that doesn't say what it allows, or with a limit that can't
    /// be read, grants nothing and is told of.
    #[test]
    fn a_share_grants_only_what_it_says() {
        let idle = [
            format!("{PAL} {GUILD}"),
            format!("{PAL} {GUILD} uses:2 perms:"),
            format!("{PAL} {GUILD} perms:everything"),
            format!("{PAL} {GUILD} perms:kick until:31-12-2026"),
            format!("{PAL} {GUILD} perms:kick uses:two"),
            format!("{PAL} {GUILD} perms:kick channel:here"),
        ];
        let text = format!("{}\nnot a grant\n{PAL} {GUILD} perms:ALL", idle.join("\n"));
        assert_eq!(idle_shares(&text), idle);
        let config = Config {
            shares: parse_shares(&text),
            ..Config::default()
        };
        assert_eq!(config.shares.len(), 1);
        let mut state = State::new();
        let event = &Event::MessageCreate;
        let own = message(PAL, Some(GUILD), &format!("+addrole {PAL} {OWNER}"));
        assert!(
            on(&config, &mut state, event, &own, 0).is_empty(),
            "oneself"
        );
        let other = message(PAL, Some(GUILD), &format!("+addrole {BAD} {OWNER}"));
        assert_eq!(on(&config, &mut state, event, &other, 0).len(), 1);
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
