//! Bot Accounts: a bot's token as an account beside the people's, as Switch
//! Accounts keeps them. A bot's login is kept as `Bot <token>`, the very
//! value of its requests' `Authorization`, which tells it from a person's
//! everywhere a login goes: its requests carry none of the web client's
//! description, its gateway session identifies with intents and BACKCORD's
//! own name in place of a client's capabilities and Emulate Platforms, and
//! what only a person's account may ask or send never leaves BACKCORD.

use std::{
    collections::{HashMap, HashSet},
    sync::{
        Mutex, RwLock,
        atomic::{AtomicBool, Ordering},
    },
};

use serde_json::{Value, json};

/// What a bot's login starts with, as its `Authorization` does.
pub const PREFIX: &str = "Bot ";

/// Whether `login` is a bot's.
pub fn is_bot(login: &str) -> bool {
    login.starts_with(PREFIX)
}

/// A bot's token alone, as the gateway takes it; a person's login as it is.
pub fn raw(login: &str) -> &str {
    login.strip_prefix(PREFIX).unwrap_or(login)
}

/// The login kept for a bot's `token`, written with or without `Bot `; none
/// for what can't be a token.
pub fn login(token: &str) -> Option<String> {
    let token = token.trim().trim_matches(['"', '\'']).trim();
    let token = match token.strip_prefix(PREFIX) {
        Some(token) => token.trim(),
        None if token == PREFIX.trim() => "",
        None => token,
    };
    (!token.is_empty() && !token.contains(char::is_whitespace)).then(|| format!("{PREFIX}{token}"))
}

/// The gateway intents, by their bits.
pub mod intent {
    pub const GUILDS: u64 = 1 << 0;
    pub const GUILD_MEMBERS: u64 = 1 << 1;
    pub const GUILD_MODERATION: u64 = 1 << 2;
    pub const GUILD_EXPRESSIONS: u64 = 1 << 3;
    pub const GUILD_INVITES: u64 = 1 << 6;
    pub const GUILD_VOICE_STATES: u64 = 1 << 7;
    pub const GUILD_PRESENCES: u64 = 1 << 8;
    pub const GUILD_MESSAGES: u64 = 1 << 9;
    pub const GUILD_MESSAGE_REACTIONS: u64 = 1 << 10;
    pub const GUILD_MESSAGE_TYPING: u64 = 1 << 11;
    pub const DIRECT_MESSAGES: u64 = 1 << 12;
    pub const DIRECT_MESSAGE_REACTIONS: u64 = 1 << 13;
    pub const DIRECT_MESSAGE_TYPING: u64 = 1 << 14;
    pub const MESSAGE_CONTENT: u64 = 1 << 15;
    pub const GUILD_SCHEDULED_EVENTS: u64 = 1 << 16;
    pub const GUILD_MESSAGE_POLLS: u64 = 1 << 24;
    pub const DIRECT_MESSAGE_POLLS: u64 = 1 << 25;
}

/// The privileged intents, which an application has only once its page in
/// Discord's Developer Portal turns them on, with their names there.
pub const PRIVILEGED: [(u64, &str); 3] = [
    (intent::GUILD_PRESENCES, "Presence"),
    (intent::GUILD_MEMBERS, "Server Members"),
    (intent::MESSAGE_CONTENT, "Message Content"),
];

const ALL_PRIVILEGED: u64 =
    intent::GUILD_PRESENCES | intent::GUILD_MEMBERS | intent::MESSAGE_CONTENT;

/// Every intent a bot's session asks for.
pub const INTENTS: u64 = intent::GUILDS
    | intent::GUILD_MEMBERS
    | intent::GUILD_MODERATION
    | intent::GUILD_EXPRESSIONS
    | intent::GUILD_INVITES
    | intent::GUILD_VOICE_STATES
    | intent::GUILD_PRESENCES
    | intent::GUILD_MESSAGES
    | intent::GUILD_MESSAGE_REACTIONS
    | intent::GUILD_MESSAGE_TYPING
    | intent::DIRECT_MESSAGES
    | intent::DIRECT_MESSAGE_REACTIONS
    | intent::DIRECT_MESSAGE_TYPING
    | intent::MESSAGE_CONTENT
    | intent::GUILD_SCHEDULED_EVENTS
    | intent::GUILD_MESSAGE_POLLS
    | intent::DIRECT_MESSAGE_POLLS;

/// The privileged intents an application's `flags` say it has: each has a
/// flag for a verified bot and one, "limited", for a bot in under 100
/// servers. See <https://docs.discord.food/resources/application#application-flags>.
pub fn privileged_of(flags: u64) -> u64 {
    let has = |verified: u32, limited: u32| flags & ((1 << verified) | (1 << limited)) != 0;
    let mut intents = 0;
    if has(12, 13) {
        intents |= intent::GUILD_PRESENCES;
    }
    if has(14, 15) {
        intents |= intent::GUILD_MEMBERS;
    }
    if has(18, 19) {
        intents |= intent::MESSAGE_CONTENT;
    }
    intents
}

/// The intents each bot identifies with, by its login's fingerprint, once
/// Discord refused some: all of [`INTENTS`] until then.
static GRANTED: Mutex<Option<HashMap<String, u64>>> = Mutex::new(None);
/// Whether the account BACKCORD runs as is a bot.
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// The privileged intents the bot BACKCORD runs as goes without.
static MISSING: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
/// What to tell the person once, when the session connects.
static NOTICE: Mutex<Option<String>> = Mutex::new(None);
/// The saved accounts that are bots, by their ids, as last listed.
static BOTS: RwLock<Option<HashSet<String>>> = RwLock::new(None);

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The intents `login`'s session identifies with.
pub fn intents_for(login: &str) -> u64 {
    locked(&GRANTED)
        .as_ref()
        .and_then(|granted| granted.get(&crate::token::fingerprint(raw(login))).copied())
        .unwrap_or(INTENTS)
}

/// The names of the privileged intents `intents` leave out.
fn missing_in(intents: u64) -> Vec<&'static str> {
    PRIVILEGED
        .iter()
        .filter(|(bit, _)| intents & bit == 0)
        .map(|(_, name)| *name)
        .collect()
}

/// A session starts with `login`: whether BACKCORD now runs as a bot, and
/// what that bot goes without.
pub fn started(login: &str) {
    let bot = is_bot(login);
    ACTIVE.store(bot, Ordering::Relaxed);
    *locked(&MISSING) = if bot {
        missing_in(intents_for(login))
    } else {
        Vec::new()
    };
    if !bot {
        *locked(&NOTICE) = None;
    }
}

/// Whether the account BACKCORD runs as is a bot: what only a person's
/// account has hides.
pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

/// DM by User ID (Plugins) is on: a bot's DMs list as they're opened or
/// written in.
static LISTS_DMS: AtomicBool = AtomicBool::new(false);

/// Turns DM by User ID's listing of a bot's DMs on or off.
pub fn list_dms(on: bool) {
    LISTS_DMS.store(on, Ordering::Relaxed);
}

/// Whether a DM a bot opens, or is written to in, is listed: Discord
/// gives a bot no list of its DMs and no CHANNEL_CREATE for one.
pub fn lists_dms() -> bool {
    active() && LISTS_DMS.load(Ordering::Relaxed)
}

/// The privileged intents the bot BACKCORD runs as goes without, by their
/// names in Discord's Developer Portal.
pub fn missing_intents() -> Vec<&'static str> {
    locked(&MISSING).clone()
}

/// What the missing intents cost, said once after Discord refused them.
pub fn take_notice() -> Option<String> {
    locked(&NOTICE).take()
}

/// Discord closed a bot's gateway with 4014, disallowed intents: its
/// application lacks a privileged intent BACKCORD asked for. The next
/// IDENTIFY asks only for those the application's flags say it has, or for
/// none of them when the flags can't be read or say it has them all.
/// Whether the intents changed, so connecting again can work.
pub async fn without_refused_intents(
    api: &crate::api::Api,
    login: &str,
    error: &anyhow::Error,
) -> bool {
    let refused = error
        .downcast_ref::<crate::gateway::Closed>()
        .is_some_and(|closed| closed.code == 4014);
    if !refused || !is_bot(login) {
        return false;
    }
    let asked = intents_for(login);
    if asked & ALL_PRIVILEGED == 0 {
        return false;
    }
    let has = match api.bot_application().await {
        Ok(application) => privileged_of(application["flags"].as_u64().unwrap_or(0)),
        Err(error) => {
            tracing::warn!(%error, "could not read the bot's application");
            0
        }
    };
    let mut next = (asked & !ALL_PRIVILEGED) | (asked & has);
    if next == asked {
        next = asked & !ALL_PRIVILEGED;
    }
    locked(&GRANTED)
        .get_or_insert_with(HashMap::new)
        .insert(crate::token::fingerprint(raw(login)), next);
    let missing = missing_in(next);
    tracing::warn!(
        ?missing,
        "Discord refused the bot's privileged intents; identifying without them"
    );
    *locked(&NOTICE) = Some(format!(
        "This bot lacks privileged intents: {}. Turn them on in Discord's Developer Portal (Bot → Privileged Gateway Intents) to get what they carry.",
        missing.join(", ")
    ));
    *locked(&MISSING) = missing;
    true
}

/// The `properties` a bot identifies with: BACKCORD by name, as Discord
/// asks of a library, and nothing of a person's client.
pub fn properties() -> Value {
    json!({"os": "BACKCORD", "browser": "BACKCORD", "device": "BACKCORD"})
}

/// The `User-Agent` of a bot's requests, in the form Discord asks of bots.
pub fn user_agent() -> String {
    format!("DiscordBot (BACKCORD, {})", env!("CARGO_PKG_VERSION"))
}

/// A bot's IDENTIFY: its token, its intents and its presence; none of a
/// person's `capabilities` or `client_state`.
pub fn identify(login: &str, presence: &Value) -> Value {
    json!({
        "token": raw(login),
        "intents": intents_for(login),
        "properties": properties(),
        "presence": presence,
        "compress": false,
        "large_threshold": 250,
    })
}

const PRESENCE_UPDATE: u64 = 3;
const VOICE_STATE_UPDATE: u64 = 4;
const REQUEST_GUILD_MEMBERS: u64 = 8;
const REQUEST_SOUNDBOARD_SOUNDS: u64 = 31;

/// The gateway commands a bot's session sends for the command `op` a
/// person's would: none for one only a person's client may send (Discord
/// closes a bot's gateway for it), and a member request apart for each
/// server, as a bot names one at a time.
pub fn commands(op: u64, mut data: Value) -> Vec<(u64, Value)> {
    match op {
        PRESENCE_UPDATE | REQUEST_SOUNDBOARD_SOUNDS => vec![(op, data)],
        VOICE_STATE_UPDATE => {
            if let Some(state) = data.as_object_mut() {
                state.remove("preferred_regions");
            }
            vec![(op, data)]
        }
        REQUEST_GUILD_MEMBERS => {
            let guilds: Vec<Value> = match data["guild_id"].take() {
                Value::Array(guilds) => guilds,
                guild => vec![guild],
            };
            guilds
                .into_iter()
                .filter(Value::is_string)
                .map(|guild| {
                    let mut request = data.clone();
                    request["guild_id"] = guild;
                    (op, request)
                })
                .collect()
        }
        _ => Vec::new(),
    }
}

/// What becomes of a bot's request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Discord takes it from a bot.
    Send,
    /// Only a person's account may ask it: it fails here, with [`BotOnly`].
    Refuse,
    /// What a person's account keeps on Discord and a bot only here, such
    /// as what it read: answered here as done, with `{}`.
    Done,
}

/// A bot account asked what only a person's may.
#[derive(Debug)]
pub struct BotOnly;

impl std::fmt::Display for BotOnly {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Bot accounts can't do this.")
    }
}

impl std::error::Error for BotOnly {}

/// Whether `error` is [`BotOnly`]: nothing to tell the person.
pub fn is_bot_only(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| cause.is::<BotOnly>())
}

/// What becomes of a bot's request for `path` (as `/api/v9/…` or without
/// that start). Discord answers a bot 401 or 403 for what only a person's
/// account may ask, and stops answering an address that collects many of
/// them, so those never leave: only what Discord documents for bots goes.
pub fn verdict(method: &str, path: &str) -> Verdict {
    let path = path
        .strip_prefix("/api/")
        .and_then(|rest| rest.split_once('/'))
        .filter(|(version, _)| version.starts_with('v'))
        .map_or(path, |(_, rest)| rest)
        .trim_matches('/');
    let parts: Vec<&str> = path.split('/').collect();
    let id = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    let get = method.eq_ignore_ascii_case("GET");
    // Read states, the account's settings and telemetry: a bot has none on
    // Discord, and what BACKCORD shows read stays read here.
    let last = parts.last().copied().unwrap_or_default();
    if matches!(last, "ack" | "ack-bulk" | "science" | "metrics")
        || path == "auth/logout"
        || (!get
            && (path.starts_with("users/@me/settings")
                || (parts.len() == 5
                    && path.starts_with("users/@me/guilds/")
                    && last == "settings")))
    {
        return Verdict::Done;
    }
    // Search, calls and group DMs are a person's.
    if parts
        .iter()
        .any(|part| matches!(*part, "search" | "call" | "recipients" | "greet"))
    {
        return Verdict::Refuse;
    }
    let allowed = match parts.as_slice() {
        ["channels", ..]
        | ["guilds", ..]
        | ["applications", ..]
        | ["webhooks", ..]
        | ["interactions", ..]
        | ["stage-instances", ..]
        | ["stickers", _]
        | ["sticker-packs", ..]
        | ["soundboard-default-sounds"]
        | ["voice", "regions"]
        | ["gateway", ..]
        | ["oauth2", "applications", "@me"]
        | ["users", "@me"]
        | ["users", "@me", "channels"]
        | ["users", "@me", "guilds"]
        | ["users", "@me", "guilds", _]
        | ["users", "@me", "guilds", _, "member"] => true,
        ["users", user] => get && id(user),
        // Looking one up or revoking it; joining by one is a person's.
        ["invites", _] => get || method.eq_ignore_ascii_case("DELETE"),
        _ => false,
    };
    if allowed {
        Verdict::Send
    } else {
        Verdict::Refuse
    }
}

/// Takes in the saved accounts as listed: which are bots.
pub fn listed(bots: HashSet<String>) {
    *BOTS
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(bots);
}

/// Whether the saved account `id` is a bot, as Switch Accounts last listed
/// them: its row wears the BOT badge.
pub fn is_bot_account(id: &str) -> bool {
    BOTS.read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .as_ref()
        .is_some_and(|bots| bots.contains(id))
}

/// Checks a bot's `token` with Discord and keeps it as a saved account,
/// to switch to from Switch Accounts: the bot's name.
pub async fn add(token: &str) -> anyhow::Result<String> {
    let Some(login) = login(token) else {
        anyhow::bail!("That doesn't look like a bot token.");
    };
    let api = crate::api::Api::new(login.clone())?;
    let me = api.me().await.map_err(|error| {
        tracing::warn!(error = format!("{error:#}"), "a bot token wasn't taken");
        // Refused is a token Discord doesn't know; anything else (the
        // network, Discord down) says so, to try again.
        match error.downcast_ref::<crate::api::Refused>() {
            Some(crate::api::Refused(status)) if matches!(status.as_u16(), 401 | 403) => {
                anyhow::anyhow!("Discord refused this bot token.")
            }
            _ => anyhow::anyhow!("Couldn't reach Discord to check this bot token. Try again."),
        }
    })?;
    let account = crate::token::Saved {
        name: me.global_name.clone().unwrap_or(me.username.clone()),
        avatar: Some(crate::ready::avatar(&me.id, me.avatar.as_deref())),
        id: me.id,
    };
    crate::token::keep_saved(&account, &login)?;
    Ok(account.name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bots_login_is_its_authorization() {
        assert_eq!(login(" abc.def ").as_deref(), Some("Bot abc.def"));
        assert_eq!(login("Bot abc.def").as_deref(), Some("Bot abc.def"));
        assert_eq!(login("\"Bot  abc\"").as_deref(), Some("Bot abc"));
        assert_eq!(login("Bot "), None);
        assert_eq!(login("two words"), None);
        assert!(is_bot("Bot abc"));
        assert!(!is_bot("abc"));
        assert_eq!(raw("Bot abc"), "abc");
        assert_eq!(raw("abc"), "abc");
        // The credential store takes it as it is.
        assert_eq!(crate::token::clean("Bot abc.def").unwrap(), "Bot abc.def");
        assert!(crate::token::clean("Bearer abc").is_err());
    }

    #[test]
    fn identifies_with_intents_and_its_own_name() {
        let presence = json!({"status": "online", "since": 0, "activities": [], "afk": false});
        let sent = identify("Bot identify-test-token", &presence);
        assert_eq!(sent["token"], "identify-test-token");
        assert_eq!(sent["intents"], INTENTS);
        assert_eq!(
            sent["properties"],
            json!({"os": "BACKCORD", "browser": "BACKCORD", "device": "BACKCORD"})
        );
        assert_eq!(sent["presence"], presence);
        // Nothing of a person's client.
        assert!(sent.get("capabilities").is_none());
        assert!(sent.get("client_state").is_none());
        for (bit, _) in PRIVILEGED {
            assert_ne!(INTENTS & bit, 0);
        }
    }

    #[test]
    fn reads_the_privileged_intents_an_application_has() {
        assert_eq!(privileged_of(0), 0);
        assert_eq!(privileged_of(1 << 13), intent::GUILD_PRESENCES);
        assert_eq!(privileged_of(1 << 14), intent::GUILD_MEMBERS);
        assert_eq!(
            privileged_of((1 << 19) | (1 << 15)),
            intent::MESSAGE_CONTENT | intent::GUILD_MEMBERS
        );
        assert_eq!(missing_in(INTENTS), Vec::<&str>::new());
        assert_eq!(
            missing_in(INTENTS & !intent::MESSAGE_CONTENT),
            ["Message Content"]
        );
    }

    #[test]
    fn sends_only_what_a_bot_may() {
        // Subscriptions, streams and the rest of a person's commands stay.
        for op in [13, 14, 18, 19, 20, 22, 30, 36, 37, 43] {
            assert!(commands(op, json!({})).is_empty(), "op {op}");
        }
        assert_eq!(commands(3, json!({"status": "idle"})).len(), 1);
        let joined = commands(
            4,
            json!({"guild_id": "1", "channel_id": "2", "preferred_regions": ["milan"]}),
        );
        assert_eq!(joined, [(4, json!({"guild_id": "1", "channel_id": "2"}))]);
        // A person's client names servers in a list, a bot one at a time.
        let asked = commands(
            8,
            json!({"guild_id": ["1", "2"], "query": "a", "limit": 5, "nonce": "n"}),
        );
        assert_eq!(
            asked,
            [
                (
                    8,
                    json!({"guild_id": "1", "query": "a", "limit": 5, "nonce": "n"})
                ),
                (
                    8,
                    json!({"guild_id": "2", "query": "a", "limit": 5, "nonce": "n"})
                ),
            ]
        );
    }

    #[test]
    fn only_what_discord_takes_from_a_bot_leaves() {
        use Verdict::{Done, Refuse, Send};
        for (method, path, expected) in [
            ("GET", "/api/v9/users/@me", Send),
            ("PATCH", "/api/v9/users/@me", Send),
            ("GET", "/api/v9/users/123", Send),
            ("GET", "/api/v9/users/123/profile", Refuse),
            ("POST", "/api/v9/users/@me/channels", Send),
            ("GET", "/api/v9/channels/1/messages", Send),
            ("POST", "/api/v9/channels/1/messages", Send),
            ("PUT", "/api/v9/channels/1/messages/2/reactions/x/@me", Send),
            ("DELETE", "/api/v9/guilds/1/members/2", Send),
            ("GET", "/api/v9/applications/@me", Send),
            ("GET", "/api/v9/voice/regions", Send),
            ("GET", "/api/v9/guilds/1/messages/search", Refuse),
            ("GET", "/api/v9/channels/1/messages/search", Refuse),
            ("POST", "/api/v9/channels/1/call/ring", Refuse),
            ("GET", "/api/v9/users/@me/relationships", Refuse),
            ("GET", "/api/v9/quests/@me", Refuse),
            ("GET", "/api/v9/users/@me/billing/subscriptions", Refuse),
            ("GET", "/api/v9/users/@me/settings-proto/1", Refuse),
            ("PATCH", "/api/v9/users/@me/settings-proto/1", Done),
            ("PATCH", "/api/v9/users/@me/guilds/1/settings", Done),
            ("POST", "/api/v9/channels/1/messages/2/ack", Done),
            ("POST", "/api/v9/read-states/ack-bulk", Done),
            ("POST", "/api/v9/auth/logout", Done),
            ("POST", "/api/v9/science", Done),
            ("GET", "/users/@me/guilds", Send),
            ("GET", "/api/v9/invites/abc", Send),
            ("POST", "/api/v9/invites/abc", Refuse),
        ] {
            assert_eq!(verdict(method, path), expected, "{method} {path}");
        }
        assert!(is_bot_only(&anyhow::Error::new(BotOnly).context("asking")));
    }
}
