//! Giveaway Joiner, Channel Bridge and Soften Messages' rewriting, in
//! Plugins (`settings/pages/automation_extras_page.rs` sets them): each off unless
//! turned on. Each message the session sees is weighed by [`decide`];
//! what it decides is done at once, in order, as fast as Discord answers.
//!
//! - Giveaway Joiner: a bot's message that says "giveaway" and isn't over
//!   is told to the window ([`take_seen`]) and, when joining is on in its server,
//!   entered: its 🎉, Enter or Join button pressed, or else a 🎉 added.
//! - Channel Bridge: each message of a source channel is posted again to a
//!   Discord webhook, with its author's name and avatar and its files'
//!   links. A webhook needs no account: nothing of it goes with the post.
//!   Its posts go in order beside the rest, waiting as long as Discord asks
//!   when it limits the webhook, so a wait holds up no button or reaction.
//! - Soften Messages: this account's latest messages in a channel, or one
//!   of them, rewritten by the window's rules ([`Rewrite::keywords`]) and,
//!   when one is set, by a language model at an OpenAI-compatible address,
//!   and edited. The model is asked with its own key, never the account's.

use std::collections::{HashSet, VecDeque};
use std::sync::{Arc, Mutex, OnceLock, RwLock};

use serde_json::{Value, json};
use tokio::sync::Notify;

use crate::api::Api;
use crate::event::Event;
use crate::outside_window_rest::{MESSAGE_LIMIT, split};

/// Giveaway Joiner's settings: whether it enters, and the servers it
/// watches. With none it tells of those of every server and enters none:
/// any server's bot could have this account press a button of its choosing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Giveaways {
    pub join: bool,
    pub servers: Vec<String>,
}

/// One of Channel Bridge's bridges: the channels copied, and the webhook
/// they go to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bridge {
    pub sources: Vec<String>,
    pub webhook: String,
}

/// What they're set to; none or empty while off.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Config {
    pub giveaways: Option<Giveaways>,
    pub bridges: Vec<Bridge>,
}

static CONFIG: RwLock<Config> = RwLock::new(Config {
    giveaways: None,
    bridges: Vec::new(),
});

/// Changes what they're set to.
pub fn configure(change: impl FnOnce(&mut Config)) {
    let mut config = CONFIG
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    change(&mut config);
}

/// A giveaway seen, for the window to tell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub guild: Option<String>,
    pub channel: String,
    pub message: String,
    /// What it gives, as its message names it.
    pub prize: String,
    /// Whether it's being entered.
    pub joining: bool,
}

/// How a giveaway is entered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    /// Its button: its `custom_id`.
    Button(String),
    /// A 🎉 under it.
    React,
}

/// Something to do.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Act {
    /// A button pressed: the body of `POST /interactions`.
    Press(Value),
    React {
        channel: String,
        message: String,
    },
    /// A webhook's post.
    Post {
        webhook: String,
        body: Value,
    },
}

impl Act {
    /// Whether it enters the giveaway of the message `id`.
    fn enters(&self, id: &str) -> bool {
        match self {
            Self::Press(body) => body["message_id"] == id,
            Self::React { message, .. } => message == id,
            Self::Post { .. } => false,
        }
    }
}

/// The party emoji giveaways use.
const PARTY: &str = "🎉";
/// The most messages remembered as seen.
const SEEN_KEPT: usize = 2000;

static QUEUE: Mutex<VecDeque<Act>> = Mutex::new(VecDeque::new());
/// The most of them waiting; past it, new ones are dropped. Channel Bridge's
/// posts only pass by, to [`POSTS`], but wait behind a giveaway's answer.
const QUEUE_MOST: usize = 200;
static WAKE: Notify = Notify::const_new();
/// Channel Bridge's posts on their way, oldest first: each webhook's
/// address, and the body.
static POSTS: Mutex<VecDeque<(String, Value)>> = Mutex::new(VecDeque::new());
static WAKE_POSTS: Notify = Notify::const_new();
/// The most posts waiting; past it, new ones are dropped.
const POSTS_MOST: usize = 500;
/// How many tries a post Discord limits gets before it's dropped.
const POST_TRIES: u32 = 5;
static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());
/// Wakes the window when giveaways join [`SEEN`].
static WAKE_SEEN: Notify = Notify::const_new();
static ENTERED: Mutex<Option<HashSet<String>>> = Mutex::new(None);

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The giveaways seen since last asked, oldest first.
pub fn take_seen() -> Vec<Seen> {
    std::mem::take(&mut *lock(&SEEN))
}

/// Returns once giveaways seen may be waiting ([`take_seen`]): the window
/// waits on it rather than looking each second.
pub async fn seen_waiting() {
    WAKE_SEEN.notified().await;
}

/// Keeps giveaways seen for the window, and wakes it.
fn keep_seen(seen: Vec<Seen>) {
    let mut kept = lock(&SEEN);
    kept.extend(seen);
    // One away keeps only the last few.
    let extra = kept.len().saturating_sub(20);
    kept.drain(..extra);
    drop(kept);
    WAKE_SEEN.notify_one();
}

/// Every text of a message's components, at any depth: labels, and the
/// text displays of Components V2.
fn component_words(value: &Value, words: &mut String) {
    match value {
        Value::Array(items) => items.iter().for_each(|item| component_words(item, words)),
        Value::Object(keys) => {
            for key in ["label", "content", "placeholder"] {
                if let Some(said) = keys.get(key).and_then(Value::as_str) {
                    words.push(' ');
                    words.push_str(said);
                }
            }
            for key in ["components", "accessory", "items"] {
                if let Some(inner) = keys.get(key) {
                    component_words(inner, words);
                }
            }
        }
        _ => {}
    }
}

/// The buttons a message's components have that can be pressed: their
/// `custom_id`, label and emoji, at any depth.
fn buttons(value: &Value, found: &mut Vec<(String, String, String)>) {
    match value {
        Value::Array(items) => items.iter().for_each(|item| buttons(item, found)),
        Value::Object(keys) => {
            // A link's or a premium button's isn't a press.
            let style = keys.get("style").and_then(Value::as_u64).unwrap_or(1);
            if keys.get("type").and_then(Value::as_u64) == Some(2)
                && !matches!(style, 5 | 6)
                && keys.get("disabled") != Some(&Value::Bool(true))
                && let Some(id) = keys.get("custom_id").and_then(Value::as_str)
            {
                let label = keys
                    .get("label")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                let emoji = keys
                    .get("emoji")
                    .and_then(|emoji| emoji["name"].as_str())
                    .unwrap_or_default();
                found.push((id.to_owned(), label.to_lowercase(), emoji.to_owned()));
            }
            for key in ["components", "accessory"] {
                if let Some(inner) = keys.get(key) {
                    buttons(inner, found);
                }
            }
        }
        _ => {}
    }
}

/// Words on a button that enter a giveaway.
const ENTER_WORDS: [&str; 6] = [
    "enter",
    "join",
    "partecip",
    "entra",
    "participate",
    "giveaway",
];

/// Whether `data`, a message, is a giveaway still open: a bot's, saying
/// "giveaway", not "ended". Its prize and how it's entered.
pub fn giveaway(data: &Value) -> Option<(String, Entry)> {
    if data["author"]["bot"] != true {
        return None;
    }
    let mut words = data["content"].as_str().unwrap_or_default().to_owned();
    let embeds = data["embeds"].as_array().cloned().unwrap_or_default();
    for embed in &embeds {
        for said in [
            &embed["title"],
            &embed["description"],
            &embed["author"]["name"],
            &embed["footer"]["text"],
        ] {
            if let Some(said) = said.as_str() {
                words.push(' ');
                words.push_str(said);
            }
        }
    }
    component_words(&data["components"], &mut words);
    let lower = words.to_lowercase();
    if !lower.contains("giveaway") || lower.contains("ended") || lower.contains("terminat") {
        return None;
    }
    let prize = embeds
        .iter()
        .find_map(|embed| {
            embed["title"]
                .as_str()
                .or_else(|| embed["author"]["name"].as_str())
                .filter(|title| !title.trim().is_empty())
        })
        .map(str::to_owned)
        .unwrap_or_else(|| {
            words
                .lines()
                .map(str::trim)
                .find(|line| !line.is_empty())
                .unwrap_or_default()
                .to_owned()
        });
    let prize: String = prize.trim().chars().take(100).collect();
    let mut found = Vec::new();
    buttons(&data["components"], &mut found);
    let chosen = found
        .iter()
        .find(|(_, label, emoji)| {
            emoji == PARTY || ENTER_WORDS.iter().any(|word| label.contains(word))
        })
        .or_else(|| (found.len() == 1).then(|| &found[0]));
    let entry = match chosen {
        Some((id, ..)) => Entry::Button(id.clone()),
        None => Entry::React,
    };
    Some((prize, entry))
}

/// A user's avatar on Discord's CDN, for the bridge's post.
fn avatar_url(author: &Value) -> Option<String> {
    let id = author["id"].as_str()?;
    let hash = author["avatar"].as_str()?;
    Some(format!(
        "https://cdn.discordapp.com/avatars/{id}/{hash}.png?size=128"
    ))
}

/// The name a webhook posts as: Discord refuses one that says "discord"
/// or is longer than 80.
fn webhook_name(name: &str) -> String {
    const WORD: &[u8] = b"discord";
    let mut name = name.to_owned();
    // Matched on the bytes: an offset in a lowercased copy may not be one in
    // the name, since lowercasing changes the length of some letters ("İ").
    // The word is ASCII, so where it starts is a character's start.
    while let Some(at) = name
        .as_bytes()
        .windows(WORD.len())
        .position(|window| window.eq_ignore_ascii_case(WORD))
    {
        name.replace_range(at..at + WORD.len(), "dscrd");
    }
    let name: String = name.chars().take(80).collect();
    if name.trim().is_empty() {
        "BACKCORD".to_owned()
    } else {
        name
    }
}

/// What a bridge posts for `data`, a message: its text and its files'
/// links, its rich embeds, with its author's name and avatar; none for a
/// message with nothing of these. More than one post, in order, only when
/// the text and links are longer than a webhook's message may be: cut
/// short, the links at the end were lost.
pub fn bridged(data: &Value) -> Vec<Value> {
    let author = &data["author"];
    let name = author["global_name"]
        .as_str()
        .or_else(|| author["username"].as_str())
        .unwrap_or_default();
    let mut content = data["content"].as_str().unwrap_or_default().to_owned();
    for file in data["attachments"].as_array().into_iter().flatten() {
        if let Some(url) = file["url"].as_str() {
            if !content.is_empty() {
                content.push('\n');
            }
            content.push_str(url);
        }
    }
    let mut parts = split(&content, MESSAGE_LIMIT);
    let embeds: Vec<Value> = data["embeds"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|embed| embed["type"].as_str().is_none_or(|kind| kind == "rich"))
        .take(10)
        .cloned()
        .collect();
    if parts.is_empty() && !embeds.is_empty() {
        parts.push(String::new());
    }
    let avatar = avatar_url(author);
    let mut bodies: Vec<Value> = parts
        .into_iter()
        .map(|part| {
            let mut body = json!({
                "username": webhook_name(name),
                "allowed_mentions": {"parse": []},
            });
            if !part.is_empty() {
                body["content"] = json!(part);
            }
            if let Some(avatar) = &avatar {
                body["avatar_url"] = json!(avatar);
            }
            body
        })
        .collect();
    // Under the whole text, as in the message.
    if !embeds.is_empty()
        && let Some(last) = bodies.last_mut()
    {
        last["embeds"] = json!(embeds);
    }
    bodies
}

/// What to do about a message, as `config` says: `me` is this account,
/// `session` the gateway session a button press names. `entered` keeps
/// the giveaways already seen.
pub(crate) fn decide(
    config: &Config,
    me: &str,
    session: Option<&str>,
    data: &Value,
    entered: &mut HashSet<String>,
    seen: &mut Vec<Seen>,
) -> Vec<Act> {
    let mut acts = Vec::new();
    let (Some(channel), Some(id)) = (data["channel_id"].as_str(), data["id"].as_str()) else {
        return acts;
    };
    let author = data["author"]["id"].as_str().unwrap_or_default();
    let guild = data["guild_id"].as_str();
    // Channel Bridge: every bridge this channel is a source of, but a
    // message any bridge's webhook posted: two bridges feeding each other
    // (A to B, B to A) reposted each other's messages without end.
    let bridged_here = data["webhook_id"].as_str().is_some_and(|webhook| {
        config.bridges.iter().any(|bridge| {
            crate::webhook_send::webhook_id(&bridge.webhook).as_deref() == Some(webhook)
        })
    });
    for bridge in &config.bridges {
        if bridged_here || !bridge.sources.iter().any(|source| source == channel) {
            continue;
        }
        acts.extend(bridged(data).into_iter().map(|body| Act::Post {
            webhook: bridge.webhook.clone(),
            body,
        }));
    }
    // Giveaway Joiner.
    if let Some(giveaways) = &config.giveaways
        && author != me
        && (giveaways.servers.is_empty()
            || guild.is_some_and(|guild| giveaways.servers.iter().any(|known| known == guild)))
        && let Some((prize, entry)) = giveaway(data)
    {
        if entered.len() >= SEEN_KEPT {
            entered.clear();
        }
        if entered.insert(id.to_owned()) {
            let joining = giveaways.join && !giveaways.servers.is_empty() && !me.is_empty();
            if joining {
                match entry {
                    Entry::Button(custom_id) => {
                        let application =
                            data["application_id"].as_str().unwrap_or(author).to_owned();
                        if let Some(session) = session {
                            let nonce = crate::message::snowflake_at(super::now_ms()).to_string();
                            let mut body = json!({
                                "type": 3,
                                "nonce": nonce,
                                "application_id": application,
                                "channel_id": channel,
                                "message_flags": data["flags"].as_u64().unwrap_or(0),
                                "message_id": id,
                                "session_id": session,
                                "data": {"component_type": 2, "custom_id": custom_id},
                            });
                            if let Some(guild) = guild {
                                body["guild_id"] = json!(guild);
                            }
                            acts.push(Act::Press(body));
                        }
                    }
                    Entry::React => acts.push(Act::React {
                        channel: channel.to_owned(),
                        message: id.to_owned(),
                    }),
                }
            }
            seen.push(Seen {
                guild: guild.map(str::to_owned),
                channel: channel.to_owned(),
                message: id.to_owned(),
                prize,
                joining,
            });
        }
    }
    acts
}

/// Takes in an event, as the session sees it.
pub(super) fn note(me: &str, session: Option<&str>, event: &Event, data: &Value) {
    if *event != Event::MessageCreate {
        return;
    }
    let config = CONFIG
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if config.giveaways.is_none() && config.bridges.is_empty() {
        return;
    }
    let mut seen = Vec::new();
    let acts = {
        let mut entered = lock(&ENTERED);
        let entered = entered.get_or_insert_with(HashSet::new);
        decide(&config, me, session, data, entered, &mut seen)
    };
    drop(config);
    let any = !acts.is_empty();
    let left_out = queue(&mut lock(&QUEUE), acts);
    if !left_out.is_empty() {
        let posts = left_out
            .iter()
            .filter(|act| matches!(act, Act::Post { .. }))
            .count();
        tracing::warn!(
            giveaways = left_out.len() - posts,
            posts,
            "mq9 automations: too much waiting; giveaways aren't entered, posts aren't copied"
        );
        // Told as seen, not as being entered.
        for seen in &mut seen {
            seen.joining &= !left_out.iter().any(|act| act.enters(&seen.message));
        }
    }
    if !seen.is_empty() {
        keep_seen(seen);
    }
    if any {
        WAKE.notify_one();
    }
}

/// Puts `acts` in the `queue` as far as [`QUEUE_MOST`] lets it; the rest.
fn queue(queue: &mut VecDeque<Act>, mut acts: Vec<Act>) -> Vec<Act> {
    let room = QUEUE_MOST.saturating_sub(queue.len()).min(acts.len());
    let left_out = acts.split_off(room);
    queue.extend(acts);
    left_out
}

/// Does what waits, and Soften Messages' rewriting, for as long as the
/// service runs.
pub(super) async fn run(api: Arc<Api>) {
    begin(&api.login());
    tokio::join!(acts(api.clone()), posts(), rewrites(api));
}

/// The service starts with `login`. After another one, the giveaways left
/// aren't this account's to enter, and those the other entered are. Channel
/// Bridge's posts still go: they need no account.
fn begin(login: &str) {
    static LAST: Mutex<Option<String>> = Mutex::new(None);
    let login = crate::token::fingerprint(login);
    let last = lock(&LAST).replace(login.clone());
    if last.is_some_and(|last| last != login) {
        lock(&QUEUE).retain(|act| matches!(act, Act::Post { .. }));
        *lock(&ENTERED) = None;
    }
}

async fn acts(api: Arc<Api>) {
    loop {
        let next = lock(&QUEUE).pop_front();
        let Some(act) = next else {
            WAKE.notified().await;
            continue;
        };
        let done = match act {
            Act::Press(body) => api.interact(&body, false).await,
            Act::React { channel, message } => api.react(&channel, &message, PARTY, true).await,
            Act::Post { webhook, body } => {
                keep_post(webhook, body);
                continue;
            }
        };
        if let Err(error) = done {
            tracing::warn!(%error, "mq9 automations: refused");
        }
    }
}

/// Leaves a post for [`posts`] to make.
fn keep_post(webhook: String, body: Value) {
    let mut posts = lock(&POSTS);
    if posts.len() >= POSTS_MOST {
        tracing::warn!("Channel Bridge: too many posts waiting; one is dropped");
        return;
    }
    posts.push_back((webhook, body));
    drop(posts);
    WAKE_POSTS.notify_one();
}

/// Makes Channel Bridge's posts, one at a time and in order. One Discord
/// limits goes again after the wait it asks for, a few times at most.
async fn posts() {
    let mut tries = 0;
    loop {
        let next = lock(&POSTS).pop_front();
        let Some((webhook, body)) = next else {
            WAKE_POSTS.notified().await;
            continue;
        };
        // Its bridge was taken off while it waited.
        if !bridges_to(&webhook) {
            tries = 0;
            continue;
        }
        let posted = post(&webhook, &body).await;
        match posted {
            Ok(None) => tries = 0,
            Ok(Some(wait)) => {
                tries += 1;
                if tries < POST_TRIES {
                    lock(&POSTS).push_front((webhook, body));
                } else {
                    tracing::warn!("Channel Bridge: the webhook stays limited; a post is dropped");
                    tries = 0;
                }
                tokio::time::sleep(wait).await;
            }
            Err(error) => {
                tracing::warn!(%error, "Channel Bridge: refused");
                tries = 0;
            }
        }
    }
}

/// Whether a bridge still goes to `webhook`.
fn bridges_to(webhook: &str) -> bool {
    CONFIG
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .bridges
        .iter()
        .any(|bridge| bridge.webhook == webhook)
}

/// How long a 429 asks to wait: its `Retry-After`, in seconds, or one
/// second without a number that reads.
fn retry_after(headers: &reqwest::header::HeaderMap) -> std::time::Duration {
    headers
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<f64>().ok())
        .and_then(|seconds| std::time::Duration::try_from_secs_f64(seconds).ok())
        .unwrap_or(std::time::Duration::from_secs(1))
        .max(std::time::Duration::from_millis(200))
}

/// A web client of its own, for webhooks and language models: no cookie,
/// no account, through Security's proxy and encrypted DNS.
fn client() -> Option<&'static reqwest::Client> {
    static CLIENT: OnceLock<Option<reqwest::Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
            crate::net::configure(reqwest::Client::builder())
                .user_agent("BACKCORD")
                .timeout(std::time::Duration::from_secs(60))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .ok()
        })
        .as_ref()
}

/// Posts `body` to the webhook at `webhook`: how long to wait before it goes
/// again when Discord limited it, none once it's posted.
async fn post(webhook: &str, body: &Value) -> Result<Option<std::time::Duration>, String> {
    if !crate::webhook_send::valid_webhook(webhook) {
        return Err("not a Discord webhook's address".into());
    }
    let client = client().ok_or("no web client")?;
    let answer = client
        .post(webhook.trim())
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(body.to_string())
        .send()
        .await
        .map_err(|error| error.without_url().to_string())?;
    if answer.status().is_success() {
        Ok(None)
    } else if answer.status() == reqwest::StatusCode::TOO_MANY_REQUESTS {
        Ok(Some(retry_after(answer.headers())))
    } else {
        Err(format!("the webhook answered {}", answer.status()))
    }
}

// Soften Messages.

/// A language model at an OpenAI-compatible address: its chat completions
/// address, its key (may be empty, as a local one's), its model, and what
/// it's told to do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Llm {
    pub url: String,
    pub key: String,
    pub model: String,
    pub prompt: String,
}

/// The rules' rewrite of a text.
pub type Keywords = Arc<dyn Fn(&str) -> String + Send + Sync>;

/// What Soften Messages rewrites.
#[derive(Clone)]
pub enum Target {
    /// This account's messages among the latest `count` of the channel.
    Latest { me: String, count: usize },
    /// One message, with its text.
    One { message: String, text: String },
}

/// A rewriting job.
#[derive(Clone)]
pub struct Rewrite {
    pub channel: String,
    pub target: Target,
    pub keywords: Keywords,
    pub llm: Option<Llm>,
}

/// How the rewriting goes: messages looked at, edited and refused.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub running: bool,
    pub looked: usize,
    pub changed: usize,
    pub failed: usize,
}

/// The most messages looked at in one job.
pub const REWRITE_MOST: usize = 1000;

static JOBS: Mutex<VecDeque<Rewrite>> = Mutex::new(VecDeque::new());
static WAKE_JOBS: Notify = Notify::const_new();
static PROGRESS: Mutex<Progress> = Mutex::new(Progress {
    running: false,
    looked: 0,
    changed: 0,
    failed: 0,
});
static STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Starts a job; false while one runs.
pub fn start_rewrite(job: Rewrite) -> bool {
    let mut progress = lock(&PROGRESS);
    if progress.running {
        return false;
    }
    *progress = Progress {
        running: true,
        ..Progress::default()
    };
    drop(progress);
    STOP.store(false, std::sync::atomic::Ordering::Relaxed);
    lock(&JOBS).push_back(job);
    WAKE_JOBS.notify_one();
    true
}

/// Stops the job running, after the message it's on; one no session has
/// taken up yet is dropped.
pub fn stop_rewrite() {
    STOP.store(true, std::sync::atomic::Ordering::Relaxed);
    let mut jobs = lock(&JOBS);
    if !jobs.is_empty() {
        jobs.clear();
        lock(&PROGRESS).running = false;
    }
}

/// A job under way: over when dropped, also as the session's end cuts it
/// short, else no other could start.
struct Running;

impl Drop for Running {
    fn drop(&mut self) {
        lock(&PROGRESS).running = false;
    }
}

pub fn rewrite_progress() -> Progress {
    *lock(&PROGRESS)
}

async fn rewrites(api: Arc<Api>) {
    loop {
        let next = lock(&JOBS).pop_front();
        let Some(job) = next else {
            WAKE_JOBS.notified().await;
            continue;
        };
        let _running = Running;
        if let Err(error) = rewrite(&api, &job).await {
            tracing::warn!(%error, "Soften Messages: stopped");
            lock(&PROGRESS).failed += 1;
        }
    }
}

fn stopped() -> bool {
    STOP.load(std::sync::atomic::Ordering::Relaxed)
}

async fn rewrite(api: &Api, job: &Rewrite) -> anyhow::Result<()> {
    match &job.target {
        Target::One { message, text } => {
            soften_one(api, job, message, text).await;
        }
        Target::Latest { me, count } => {
            let mut left = (*count).min(REWRITE_MOST);
            let mut before: Option<String> = None;
            while left > 0 && !stopped() {
                let page = api
                    .messages_before(&job.channel, before.as_deref(), left.min(100))
                    .await?;
                let Some(last) = page.last().and_then(|message| message["id"].as_str()) else {
                    break;
                };
                before = Some(last.to_owned());
                left = left.saturating_sub(page.len());
                let full = page.len() == 100;
                for message in &page {
                    if stopped() {
                        break;
                    }
                    if message["author"]["id"].as_str() != Some(me.as_str())
                        || !matches!(message["type"].as_u64(), Some(0 | 19))
                    {
                        continue;
                    }
                    let (Some(id), Some(text)) =
                        (message["id"].as_str(), message["content"].as_str())
                    else {
                        continue;
                    };
                    soften_one(api, job, id, text).await;
                }
                if !full {
                    break;
                }
            }
        }
    }
    Ok(())
}

/// The most characters a message has without Nitro, and with it.
const SHORT_LIMIT: usize = 2000;
const LONG_LIMIT: usize = 4000;

/// Rewrites one message, and edits it if that changed it.
async fn soften_one(api: &Api, job: &Rewrite, message: &str, text: &str) {
    lock(&PROGRESS).looked += 1;
    if text.trim().is_empty() {
        return;
    }
    let mut new = (job.keywords)(text);
    if let Some(llm) = &job.llm {
        match ask_llm(llm, &new).await {
            Ok(answer) if !answer.trim().is_empty() => new = answer,
            Ok(_) => {}
            Err(error) => {
                tracing::warn!(%error, "Soften Messages: the model didn't answer");
                lock(&PROGRESS).failed += 1;
                return;
            }
        }
    }
    // Compared whole: cut first, a Nitro message past 2000 characters
    // always differed from its cut copy and was edited down to it.
    let new = new.trim();
    if new.is_empty() || new == text.trim() {
        return;
    }
    // Discord's own limit for this account: a message already past 2000
    // characters says it has Nitro's. A rewrite past it isn't cut, which
    // would lose its end, but left undone.
    let limit = if text.trim().chars().count() > SHORT_LIMIT {
        LONG_LIMIT
    } else {
        SHORT_LIMIT
    };
    if new.chars().count() > limit {
        tracing::warn!("Soften Messages: the rewrite is longer than Discord takes");
        lock(&PROGRESS).failed += 1;
        return;
    }
    match api.edit(&job.channel, message, new, None).await {
        Ok(_) => lock(&PROGRESS).changed += 1,
        Err(error) => {
            tracing::warn!(%error, "Soften Messages: Discord refused the edit");
            lock(&PROGRESS).failed += 1;
        }
    }
}

/// The body asked of the model for `text`.
pub fn llm_body(llm: &Llm, text: &str) -> Value {
    let prompt = if llm.prompt.trim().is_empty() {
        DEFAULT_PROMPT
    } else {
        llm.prompt.trim()
    };
    json!({
        "model": llm.model.trim(),
        "temperature": 0.3,
        "messages": [
            {"role": "system", "content": prompt},
            {"role": "user", "content": text},
        ],
    })
}

/// What the model's answer says, as OpenAI-compatible ones give it.
pub fn llm_answer(answer: &Value) -> Option<String> {
    answer["choices"][0]["message"]["content"]
        .as_str()
        .map(|said| said.trim().trim_matches('"').trim().to_owned())
}

/// What the model is told unless the person says otherwise.
pub const DEFAULT_PROMPT: &str = "Rewrite the user's chat message to be kinder and softer, without insults or swearing, keeping its meaning, language, length and any links, mentions and emoji. Answer with the rewritten message only.";

async fn ask_llm(llm: &Llm, text: &str) -> Result<String, String> {
    let url = url::Url::parse(llm.url.trim()).map_err(|_| "not a web address".to_owned())?;
    // A key goes only over HTTPS, or to this computer.
    let local = matches!(
        url.host_str(),
        Some("localhost" | "127.0.0.1" | "::1" | "[::1]")
    );
    if url.scheme() != "https" && !local {
        return Err("only https:// addresses, or this computer's".into());
    }
    let client = client().ok_or("no web client")?;
    let mut request = client
        .post(url)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body(llm_body(llm, text).to_string());
    if !llm.key.trim().is_empty() {
        request = request.bearer_auth(llm.key.trim());
    }
    let answer = request
        .send()
        .await
        .map_err(|error| error.without_url().to_string())?;
    let status = answer.status();
    let bytes = crate::file_fetch::read(answer, crate::file_fetch::ANSWER)
        .await
        .map_err(|error| error.to_string())?;
    let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    if !status.is_success() {
        return Err(format!("the model answered {status}"));
    }
    llm_answer(&body).ok_or_else(|| "the model's answer couldn't be read".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_giveaway_seen_wakes_the_window_waiting_for_it() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .expect("runtime");
        let seen = Seen {
            guild: None,
            channel: "20".into(),
            message: "wakes".into(),
            prize: "Nitro".into(),
            joining: false,
        };
        runtime.block_on(async {
            let waiting = tokio::spawn(seen_waiting());
            keep_seen(vec![seen.clone()]);
            tokio::time::timeout(std::time::Duration::from_secs(5), waiting)
                .await
                .expect("woken")
                .expect("waited");
        });
        assert!(take_seen().iter().any(|kept| kept.message == "wakes"));
    }

    #[test]
    fn the_giveaways_left_arent_entered_as_the_next_account() {
        begin("one");
        lock(&QUEUE).extend([
            Act::React {
                channel: "20".into(),
                message: "500".into(),
            },
            Act::Post {
                webhook: "hook".into(),
                body: json!({}),
            },
        ]);
        *lock(&ENTERED) = Some(HashSet::from(["500".to_owned()]));
        // Connected again, the same account goes on.
        begin("one");
        assert_eq!(lock(&QUEUE).len(), 2);
        assert!(lock(&ENTERED).is_some());
        begin("two");
        let left = std::mem::take(&mut *lock(&QUEUE));
        assert_eq!(left.len(), 1, "the bridge's post still goes");
        assert!(matches!(left.front(), Some(Act::Post { .. })));
        assert!(lock(&ENTERED).is_none());
    }

    /// While Discord didn't answer, they gathered without an end.
    #[test]
    fn only_so_many_wait_and_the_rest_are_known() {
        let react = |message: usize| Act::React {
            channel: "20".into(),
            message: message.to_string(),
        };
        let mut waiting = VecDeque::new();
        for message in 0..QUEUE_MOST - 1 {
            assert!(queue(&mut waiting, vec![react(message)]).is_empty());
        }
        let left_out = queue(&mut waiting, vec![react(1000), react(1001)]);
        assert_eq!(waiting.len(), QUEUE_MOST);
        assert!(waiting.back().unwrap().enters("1000"), "the oldest stay");
        assert_eq!(left_out, [react(1001)]);
        assert!(left_out[0].enters("1001") && !left_out[0].enters("1000"));
        let press = Act::Press(json!({"message_id": "7"}));
        assert!(press.enters("7") && !press.enters("8"));
    }

    #[test]
    fn a_rewrite_cut_short_or_never_taken_up_lets_another_start() {
        let job = || Rewrite {
            channel: "20".into(),
            target: Target::Latest {
                me: "1".into(),
                count: 1,
            },
            keywords: Arc::new(str::to_owned),
            llm: None,
        };
        assert!(start_rewrite(job()));
        assert!(!start_rewrite(job()), "one at a time");
        stop_rewrite();
        assert!(!rewrite_progress().running, "no session took it up");
        assert!(start_rewrite(job()));
        lock(&JOBS).clear();
        drop(Running);
        assert!(!rewrite_progress().running, "the session ended under it");
    }

    #[test]
    fn webhook_names_lose_discord_whatever_letters_come_before() {
        assert_eq!(webhook_name("İ love Discord"), "İ love dscrd");
        assert_eq!(webhook_name("İİ DISCORD discord"), "İİ dscrd dscrd");
        // A match the replacement makes is replaced too.
        assert_eq!(webhook_name("discordiscord"), "dscrdscrd");
        assert_eq!(webhook_name("  "), "BACKCORD");
    }

    fn bot_message(content: &str, components: Value) -> Value {
        json!({
            "id": "500", "channel_id": "20", "guild_id": "10", "type": 0,
            "author": {"id": "77", "bot": true, "username": "GiveawayBot"},
            "application_id": "77", "content": content, "flags": 0,
            "embeds": [{"type": "rich", "title": "Nitro Classic", "description": "Ends: in 1 day"}],
            "components": components,
        })
    }

    #[test]
    fn giveaways_are_told_apart_and_entered_by_their_button() {
        let message = bot_message(
            "🎉 **GIVEAWAY** 🎉",
            json!([{"type": 1, "components": [
                {"type": 2, "style": 5, "label": "Link", "url": "https://x.y"},
                {"type": 2, "style": 1, "custom_id": "enter-giveaway", "emoji": {"name": "🎉"}},
            ]}]),
        );
        let (prize, entry) = giveaway(&message).expect("a giveaway");
        assert_eq!(prize, "Nitro Classic");
        assert_eq!(entry, Entry::Button("enter-giveaway".into()));
        // A person's message, or one that's over, isn't one.
        let mut person = message;
        person["author"]["bot"] = json!(false);
        assert!(giveaway(&person).is_none());
        let ended = bot_message("GIVEAWAY ENDED", json!([]));
        assert!(giveaway(&ended).is_none());
        // With no button, a 🎉 enters it.
        let reaction = bot_message("React with 🎉 to enter the giveaway!", json!([]));
        assert_eq!(giveaway(&reaction).map(|found| found.1), Some(Entry::React));
    }

    #[test]
    fn a_giveaway_is_entered_once_and_told() {
        let config = Config {
            giveaways: Some(Giveaways {
                join: true,
                servers: vec!["10".into()],
            }),
            bridges: Vec::new(),
        };
        let message = bot_message(
            "giveaway",
            json!([{"type": 1, "components": [{"type": 2, "style": 1, "custom_id": "join", "label": "Join"}]}]),
        );
        let (mut entered, mut seen) = (HashSet::new(), Vec::new());
        let acts = decide(&config, "1", Some("s"), &message, &mut entered, &mut seen);
        let [Act::Press(body)] = acts.as_slice() else {
            panic!("one press: {acts:?}");
        };
        assert_eq!(body["data"]["custom_id"], "join");
        assert_eq!(body["session_id"], "s");
        assert_eq!(body["guild_id"], "10");
        assert_eq!(seen.len(), 1);
        assert!(seen[0].joining);
        assert!(decide(&config, "1", Some("s"), &message, &mut entered, &mut seen).is_empty());
        assert_eq!(seen.len(), 1, "told once");
        // Only told, with joining off; and only in the servers chosen.
        let told = Config {
            giveaways: Some(Giveaways {
                join: false,
                servers: vec!["99".into()],
            }),
            bridges: Vec::new(),
        };
        let (mut entered, mut seen) = (HashSet::new(), Vec::new());
        assert!(decide(&told, "1", Some("s"), &message, &mut entered, &mut seen).is_empty());
        assert!(seen.is_empty(), "another server");
        // With no server chosen, told of and never entered.
        let anywhere = Config {
            giveaways: Some(Giveaways {
                join: true,
                servers: Vec::new(),
            }),
            bridges: Vec::new(),
        };
        let (mut entered, mut seen) = (HashSet::new(), Vec::new());
        assert!(decide(&anywhere, "1", Some("s"), &message, &mut entered, &mut seen).is_empty());
        assert!(seen.len() == 1 && !seen[0].joining);
    }

    #[test]
    fn a_limited_webhook_is_waited_for_as_long_as_it_asks() {
        let asked = |value: &'static str| {
            let mut headers = reqwest::header::HeaderMap::new();
            headers.insert(
                reqwest::header::RETRY_AFTER,
                reqwest::header::HeaderValue::from_static(value),
            );
            retry_after(&headers).as_millis()
        };
        assert_eq!(asked("2"), 2000);
        assert_eq!(asked("0.65"), 650);
        assert_eq!(asked("120"), 120_000, "however long");
        assert_eq!(asked("0"), 200);
        for unread in ["soon", "-1", "NaN", "inf"] {
            assert_eq!(asked(unread), 1000, "{unread}");
        }
        assert_eq!(retry_after(&reqwest::header::HeaderMap::new()).as_secs(), 1);
    }

    #[test]
    fn a_long_bridged_message_keeps_its_links() {
        let text = "a".repeat(1990);
        let url = "https://cdn.discordapp.com/attachments/1/2/a.png";
        let mut message = json!({
            "content": text,
            "author": {"id": "5", "username": "ann"},
            "attachments": [{"url": url}],
            "embeds": [{"type": "rich", "title": "News"}],
        });
        let bodies = bridged(&message);
        assert_eq!(bodies.len(), 2, "{bodies:?}");
        assert_eq!(bodies[0]["content"], json!(text));
        assert!(bodies[0].get("embeds").is_none());
        assert_eq!(bodies[1]["content"], url);
        assert_eq!(bodies[1]["embeds"][0]["title"], "News");
        for body in &bodies {
            assert_eq!(body["username"], "ann");
            assert_eq!(body["allowed_mentions"]["parse"], json!([]));
        }
        // Embeds alone are one post; nothing at all is none.
        message["content"] = json!("");
        message["attachments"] = json!([]);
        let bodies = bridged(&message);
        assert_eq!(bodies.len(), 1);
        assert!(bodies[0].get("content").is_none());
        message["embeds"] = json!([]);
        assert!(bridged(&message).is_empty());
    }

    #[test]
    fn a_bridge_posts_what_its_sources_say_but_not_its_own_posts() {
        let webhook = "https://discord.com/api/webhooks/123/abc".to_owned();
        let config = Config {
            giveaways: None,
            bridges: vec![Bridge {
                sources: vec!["20".into()],
                webhook: webhook.clone(),
            }],
        };
        let message = json!({
            "id": "1", "channel_id": "20", "content": "hello @everyone",
            "author": {"id": "5", "username": "ann", "global_name": "Ann Discord", "avatar": "abc"},
            "attachments": [{"url": "https://cdn.discordapp.com/attachments/1/2/a.png"}],
            "embeds": [{"type": "image"}],
        });
        let (mut entered, mut seen) = (HashSet::new(), Vec::new());
        let acts = decide(&config, "1", None, &message, &mut entered, &mut seen);
        let [Act::Post { webhook: to, body }] = acts.as_slice() else {
            panic!("one post: {acts:?}");
        };
        assert_eq!(*to, webhook);
        assert_eq!(
            body["content"],
            "hello @everyone\nhttps://cdn.discordapp.com/attachments/1/2/a.png"
        );
        assert_eq!(body["username"], "Ann dscrd");
        assert_eq!(body["allowed_mentions"]["parse"], json!([]));
        assert!(body.get("embeds").is_none(), "only rich embeds");
        let mut own = message.clone();
        own["webhook_id"] = json!("123");
        assert!(decide(&config, "1", None, &own, &mut entered, &mut seen).is_empty());
        let mut elsewhere = message.clone();
        elsewhere["channel_id"] = json!("21");
        assert!(decide(&config, "1", None, &elsewhere, &mut entered, &mut seen).is_empty());
        // Two bridges feeding each other: what the other's webhook posted
        // isn't posted back.
        let both = Config {
            giveaways: None,
            bridges: vec![
                Bridge {
                    sources: vec!["20".into()],
                    webhook,
                },
                Bridge {
                    sources: vec!["30".into()],
                    webhook: "https://discord.com/api/webhooks/456/def".to_owned(),
                },
            ],
        };
        let mut echoed = message;
        echoed["channel_id"] = json!("20");
        echoed["webhook_id"] = json!("456");
        assert!(decide(&both, "1", None, &echoed, &mut entered, &mut seen).is_empty());
    }

    #[test]
    fn the_model_is_asked_and_answers_as_openai_compatible_ones() {
        let llm = Llm {
            model: "m".into(),
            ..Llm::default()
        };
        let body = llm_body(&llm, "you idiot");
        assert_eq!(body["model"], "m");
        assert_eq!(body["messages"][0]["content"], DEFAULT_PROMPT);
        assert_eq!(body["messages"][1]["content"], "you idiot");
        let answer = json!({"choices": [{"message": {"content": " \"you silly\" "}}]});
        assert_eq!(llm_answer(&answer).as_deref(), Some("you silly"));
        assert!(llm_answer(&json!({})).is_none());
    }
}
