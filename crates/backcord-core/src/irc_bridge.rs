//! IRC Bridge (`outside_window`): a small IRC server on this PC that shows
//! Discord to any IRC client. Servers' channels are IRC channels named
//! `#server.channel`, threads `#server.channel.thread` (or `#ID` for any
//! channel or thread by its id), group DMs `#dm.name`, and DMs private
//! messages with the person's username as their nick. `/topic #channel`
//! replays its latest messages; rules drop or rewrite messages on their way.
//! It listens on 127.0.0.1 alone, and only with a password: every program
//! and account of the PC reaches that address. It uses the session's token
//! only with Discord. New messages come from the session
//! already connected (`backcord_discord::message_feed`), so it opens no second
//! gateway.

use std::{
    collections::{BTreeSet, HashMap, HashSet, VecDeque},
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

use backcord_discord::{
    api::Api,
    message_feed,
    outside_window_rest::{self, dm_name, line, oldest_first, person_name},
};
use regex::Regex;
use serde_json::Value;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
};

/// The port it listens on unless set.
pub const DEFAULT_PORT: u16 = 6667;
/// How many messages `/topic` replays unless set.
pub const DEFAULT_HISTORY: usize = 20;
/// The server's name in its replies.
const SERVER: &str = "backcord";
/// How long until Discord is asked again who this account is.
const RETRY: std::time::Duration = std::time::Duration::from_secs(30);
/// The most bytes of text in one IRC line, leaving room for its prefix.
const LINE_TEXT: usize = 400;
/// The most read of a client's line, so one that never ends one can't fill
/// the memory; a line past 4096 bytes closes the connection.
const LINE_READ: u64 = 16 * 1024;

// ---------------------------------------------------------------------------
// Rules

/// One of the rules, as a line of the setting says.
#[derive(Clone, Debug)]
enum Rule {
    /// `drop: REGEX`: a Discord message whose text matches isn't shown.
    Drop(Regex),
    /// `from: REGEX`: nor one whose author's name matches.
    DropFrom(Regex),
    /// `REGEX => TEXT`: in what Discord sends, the matches replaced.
    Replace(Regex, String),
    /// `out: REGEX => TEXT`: in what IRC sends, the matches replaced.
    ReplaceOut(Regex, String),
}

/// The rules, in the order written.
#[derive(Clone, Debug, Default)]
pub struct Rules(Vec<Rule>);

/// Reads the rules, a line each; the lines it couldn't read, with why.
pub fn parse_rules(text: &str) -> (Rules, Vec<String>) {
    let mut rules = Vec::new();
    let mut errors = Vec::new();
    // A line each, or written on one line with ;; between them.
    for (number, line) in text.lines().flat_map(|line| line.split(";;")).enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let compiled = |pattern: &str| {
            Regex::new(pattern.trim()).map_err(|error| format!("rule {}: {error}", number + 1))
        };
        let rule = if let Some(pattern) = line.strip_prefix("drop:") {
            compiled(pattern).map(Rule::Drop)
        } else if let Some(pattern) = line.strip_prefix("from:") {
            compiled(pattern).map(Rule::DropFrom)
        } else if let Some(rest) = line.strip_prefix("out:") {
            match rest.split_once("=>") {
                Some((pattern, with)) => {
                    compiled(pattern).map(|regex| Rule::ReplaceOut(regex, with.trim().to_owned()))
                }
                None => Err(format!("rule {}: out: needs REGEX => TEXT", number + 1)),
            }
        } else {
            match line.split_once("=>") {
                Some((pattern, with)) => {
                    compiled(pattern).map(|regex| Rule::Replace(regex, with.trim().to_owned()))
                }
                None => Err(format!(
                    "rule {}: write drop: REGEX, from: REGEX, REGEX => TEXT or out: REGEX => TEXT",
                    number + 1
                )),
            }
        };
        match rule {
            Ok(rule) => rules.push(rule),
            Err(error) => errors.push(error),
        }
    }
    (Rules(rules), errors)
}

impl Rules {
    /// A Discord message's text as IRC gets it, or none when it's dropped.
    pub fn incoming(&self, author: &str, text: &str) -> Option<String> {
        let mut text = text.to_owned();
        for rule in &self.0 {
            match rule {
                Rule::Drop(regex) if regex.is_match(&text) => return None,
                Rule::DropFrom(regex) if regex.is_match(author) => return None,
                Rule::Replace(regex, with) => {
                    text = regex.replace_all(&text, with.as_str()).into_owned();
                }
                _ => {}
            }
        }
        Some(text)
    }

    /// What IRC sends, as it goes to Discord.
    pub fn outgoing(&self, text: &str) -> String {
        let mut text = text.to_owned();
        for rule in &self.0 {
            if let Rule::ReplaceOut(regex, with) = rule {
                text = regex.replace_all(&text, with.as_str()).into_owned();
            }
        }
        text
    }
}

static RULES: RwLock<Option<Arc<Rules>>> = RwLock::new(None);

/// Sets the rules every connection uses from now on; the lines that
/// aren't rules, with why.
pub fn set_rules(text: &str) -> Vec<String> {
    let (rules, errors) = parse_rules(text);
    *RULES
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(Arc::new(rules));
    errors
}

fn rules() -> Arc<Rules> {
    RULES
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Names

/// A name as part of an IRC channel's: lower case letters, digits, `_` and
/// `-`, at most 30.
pub fn slug(name: &str) -> String {
    let mut slug = String::new();
    for character in name.trim().chars().flat_map(char::to_lowercase) {
        if character.is_alphanumeric() || character == '_' {
            slug.push(character);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug: String = slug.trim_matches('-').chars().take(30).collect();
    let slug = slug.trim_end_matches('-').to_owned();
    if slug.is_empty() {
        "x".to_owned()
    } else {
        slug
    }
}

/// A Discord username as an IRC nick.
pub fn nick(name: &str) -> String {
    let mut nick: String = name
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || "_-[]\\^{}|".contains(character) {
                character
            } else {
                '_'
            }
        })
        .take(30)
        .collect();
    if nick.is_empty() || nick.starts_with(|first: char| first.is_ascii_digit() || first == '-') {
        nick.insert(0, '_');
    }
    nick
}

/// A place IRC can join: a channel, thread or group DM.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub id: String,
    /// Its IRC name, as `#server.channel`.
    pub irc: String,
    pub topic: String,
}

/// Which IRC names stand for which Discord channels.
#[derive(Debug, Default)]
pub struct Directory {
    places: HashMap<String, Place>,
    by_id: HashMap<String, String>,
    /// Servers: id, the slug channel names start with, name.
    guilds: Vec<(String, String, String)>,
    loaded: HashSet<String>,
    /// DMs: nick (lower case) to channel, and channel to nick.
    nicks: HashMap<String, String>,
    dm_nick: HashMap<String, String>,
    /// Channels looked up that aren't any place here.
    unknown: HashSet<String>,
}

impl Directory {
    /// A server, whose channels come later.
    pub fn add_guild(&mut self, id: &str, name: &str) {
        if self.guilds.iter().any(|(known, ..)| known == id) {
            return;
        }
        let mut short = slug(name);
        if self.guilds.iter().any(|(_, taken, _)| *taken == short) {
            short = format!("{short}-{}", tail(id));
        }
        self.guilds.push((id.to_owned(), short, name.to_owned()));
    }

    fn guild_slug(&self, id: &str) -> Option<&str> {
        self.guilds
            .iter()
            .find(|(known, ..)| known == id)
            .map(|(_, short, _)| short.as_str())
    }

    /// The server a channel name starts with, by its id.
    pub fn guild_of_name(&self, irc: &str) -> Option<String> {
        let short = irc.strip_prefix('#')?.split('.').next()?;
        self.guilds
            .iter()
            .find(|(_, known, _)| known == short)
            .map(|(id, ..)| id.clone())
    }

    fn insert(&mut self, id: &str, wanted: String, topic: String) -> String {
        if let Some(irc) = self.by_id.get(id) {
            return irc.clone();
        }
        let mut irc = wanted;
        if self.places.contains_key(&irc.to_lowercase()) {
            irc = format!("{irc}-{}", tail(id));
        }
        self.places.insert(
            irc.to_lowercase(),
            Place {
                id: id.to_owned(),
                irc: irc.clone(),
                topic,
            },
        );
        self.by_id.insert(id.to_owned(), irc.clone());
        self.unknown.remove(id);
        irc
    }

    /// A server's channel, by its channel object; its IRC name, if it's one
    /// messages are written in.
    pub fn add_channel(&mut self, channel: &Value) -> Option<String> {
        let id = channel["id"].as_str()?;
        let guild = channel["guild_id"].as_str()?;
        if !outside_window_rest::has_messages(channel) {
            return None;
        }
        let topic = channel["topic"].as_str().unwrap_or_default().to_owned();
        let name = channel["name"].as_str().unwrap_or("channel");
        // A thread goes under its channel's name.
        let wanted = match channel["parent_id"]
            .as_str()
            .filter(|_| matches!(channel["type"].as_u64(), Some(10..=12)))
            .and_then(|parent| self.by_id.get(parent))
        {
            Some(parent) => format!("{parent}.{}", slug(name)),
            None => format!("#{}.{}", self.guild_slug(guild)?, slug(name)),
        };
        Some(self.insert(id, wanted, topic))
    }

    /// A DM or group DM, by its channel object: a DM's nick, or a group's
    /// IRC name.
    pub fn add_dm(&mut self, channel: &Value) -> Option<String> {
        let id = channel["id"].as_str()?;
        if channel["type"].as_u64() == Some(3) {
            return Some(self.insert(
                id,
                format!("#dm.{}", slug(&dm_name(channel))),
                String::new(),
            ));
        }
        let person = channel["recipients"].get(0)?;
        let username = person["username"].as_str()?;
        Some(self.add_dm_nick(id, username))
    }

    /// A DM's nick: its person's, or with the DM's last digits after it when
    /// another's reads the same in IRC (`ann.b` and `ann_b`), so what's
    /// written to it never goes to the other.
    fn add_dm_nick(&mut self, id: &str, username: &str) -> String {
        if let Some(known) = self.dm_nick.get(id) {
            return known.clone();
        }
        let mut nick = nick(username);
        if self.nicks.contains_key(&nick.to_lowercase()) {
            nick = format!("{nick}_{}", tail(id));
        }
        self.nicks.insert(nick.to_lowercase(), id.to_owned());
        self.dm_nick.insert(id.to_owned(), nick.clone());
        nick
    }

    pub fn find(&self, irc: &str) -> Option<&Place> {
        self.places.get(&irc.to_lowercase())
    }

    pub fn name_of(&self, id: &str) -> Option<&str> {
        self.by_id.get(id).map(String::as_str)
    }

    pub fn dm_of_nick(&self, nick: &str) -> Option<&str> {
        self.nicks.get(&nick.to_lowercase()).map(String::as_str)
    }

    pub fn places(&self) -> impl Iterator<Item = &Place> {
        self.places.values()
    }
}

fn tail(id: &str) -> &str {
    &id[id.len().saturating_sub(4)..]
}

// ---------------------------------------------------------------------------
// The protocol

/// A line from the client, read: its command, upper case, and parameters.
pub fn parse_line(line: &str) -> Option<(String, Vec<String>)> {
    let mut rest = line.trim_end_matches(['\r', '\n']);
    if let Some(after) = rest.strip_prefix(':') {
        rest = after.split_once(' ')?.1;
    }
    let (head, trailing) = match rest.split_once(" :") {
        Some((head, trailing)) => (head, Some(trailing)),
        None => (rest, None),
    };
    let mut words = head.split(' ').filter(|word| !word.is_empty());
    let command = words.next()?.to_ascii_uppercase();
    let mut params: Vec<String> = words.map(str::to_owned).collect();
    if let Some(trailing) = trailing {
        params.push(trailing.to_owned());
    }
    Some((command, params))
}

/// What a client's line asks of the bridge, beyond its replies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// A line to send the client.
    Line(String),
    Join(String),
    Part(String),
    Say {
        target: String,
        text: String,
    },
    /// `/topic`: the channel's topic and latest messages.
    History(String),
    List,
    Quit,
}

/// A client's connection, as far as its lines go.
#[derive(Debug)]
pub struct Session {
    pub nick: String,
    password: String,
    pass_ok: bool,
    user: bool,
    pub registered: bool,
    /// The channels joined, by their IRC names.
    pub joined: BTreeSet<String>,
}

fn reply(code: &str, nick: &str, text: &str) -> Act {
    Act::Line(format!(":{SERVER} {code} {nick} {text}"))
}

impl Session {
    pub fn new(password: &str) -> Self {
        Self {
            nick: "*".into(),
            password: password.to_owned(),
            pass_ok: false,
            user: false,
            registered: false,
            joined: BTreeSet::new(),
        }
    }

    /// Who the client is, as lines from the server name them.
    pub fn mask(&self) -> String {
        format!("{0}!{0}@{SERVER}", self.nick)
    }

    /// What `line` asks.
    pub fn handle(&mut self, line: &str) -> Vec<Act> {
        let Some((command, params)) = parse_line(line) else {
            return Vec::new();
        };
        let first = params.first().cloned().unwrap_or_default();
        match command.as_str() {
            "CAP" if first.eq_ignore_ascii_case("LS") => {
                vec![Act::Line(format!(":{SERVER} CAP * LS :"))]
            }
            "CAP" => Vec::new(),
            "PASS" => {
                self.pass_ok = !self.password.is_empty() && first == self.password;
                Vec::new()
            }
            "NICK" if !first.is_empty() => {
                let old = self.mask();
                self.nick = nick(&first);
                if self.registered {
                    vec![Act::Line(format!(":{old} NICK :{}", self.nick))]
                } else {
                    self.welcome()
                }
            }
            "USER" => {
                self.user = true;
                self.welcome()
            }
            "PING" => vec![Act::Line(format!(":{SERVER} PONG {SERVER} :{first}"))],
            "QUIT" => vec![Act::Quit],
            // A web page's request, whose body could hold commands.
            "GET" | "POST" | "PUT" | "HEAD" | "OPTIONS" if !self.registered => vec![Act::Quit],
            _ if !self.registered => vec![reply("451", &self.nick, ":Register first")],
            "JOIN" => first
                .split(',')
                .filter(|name| name.starts_with('#'))
                .map(|name| Act::Join(name.to_owned()))
                .collect(),
            "PART" => first
                .split(',')
                .map(|name| Act::Part(name.to_owned()))
                .collect(),
            "PRIVMSG" | "NOTICE" if params.len() >= 2 => vec![Act::Say {
                target: first,
                text: params[1].clone(),
            }],
            "TOPIC" if first.starts_with('#') => vec![Act::History(first)],
            "LIST" => vec![Act::List],
            "MODE" if first.starts_with('#') => {
                vec![reply("324", &self.nick, &format!("{first} +nt"))]
            }
            "MODE" => vec![reply("221", &self.nick, "+i")],
            "WHO" => vec![reply(
                "315",
                &self.nick,
                &format!("{first} :End of WHO list"),
            )],
            "NAMES" => vec![reply(
                "366",
                &self.nick,
                &format!("{first} :End of NAMES list"),
            )],
            "PONG" | "USERHOST" | "ISON" | "AWAY" | "WHOIS" => Vec::new(),
            _ => vec![reply(
                "421",
                &self.nick,
                &format!("{command} :Unknown command"),
            )],
        }
    }

    fn welcome(&mut self) -> Vec<Act> {
        if self.registered || !self.user || self.nick == "*" {
            return Vec::new();
        }
        if !self.pass_ok {
            return vec![reply("464", &self.nick, ":Password incorrect"), Act::Quit];
        }
        self.registered = true;
        let nick = self.nick.clone();
        let mut lines = vec![
            reply("001", &nick, ":Welcome to BACKCORD's IRC bridge"),
            reply("002", &nick, &format!(":Your host is {SERVER}")),
            reply("003", &nick, ":This server shows your Discord account"),
            reply("004", &nick, &format!("{SERVER} backcord i nt")),
            reply(
                "005",
                &nick,
                "CHANTYPES=# NICKLEN=30 CHANNELLEN=64 :are supported",
            ),
            reply("375", &nick, &format!(":- {SERVER} -")),
        ];
        for tip in [
            "/list shows every channel; /join #server.channel or /join #ID opens one.",
            "/topic #channel replays its latest messages.",
            "/msg username writes to a DM.",
        ] {
            lines.push(reply("372", &nick, &format!(":- {tip}")));
        }
        lines.push(reply("376", &nick, ":End of MOTD"));
        lines
    }
}

/// A Discord message's text, its mentions written as names.
pub fn readable(message: &Value) -> String {
    let mut text = message["content"].as_str().unwrap_or_default().to_owned();
    for person in message["mentions"].as_array().into_iter().flatten() {
        let (Some(id), Some(name)) = (person["id"].as_str(), person["username"].as_str()) else {
            continue;
        };
        text = text
            .replace(&format!("<@{id}>"), &format!("@{name}"))
            .replace(&format!("<@!{id}>"), &format!("@{name}"));
    }
    text
}

/// `text` as IRC lines: a line each of its lines, each cut to fit. A lone
/// carriage return ends one too, as IRC clients read it: what followed it
/// would pass for the server's own words. Nor do CTCP's marks go through,
/// which clients answer by themselves.
pub fn irc_lines(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    for line in text.split(['\r', '\n']) {
        let line = line.replace(['\0', '\u{1}'], "");
        let mut rest = line.trim_end();
        while !rest.is_empty() {
            let mut end = rest.len().min(LINE_TEXT);
            while !rest.is_char_boundary(end) {
                end -= 1;
            }
            lines.push(rest[..end].to_owned());
            rest = &rest[end..];
        }
    }
    lines
}

/// What IRC sends, as Discord gets it: a `/me` in italics.
pub fn from_irc(text: &str) -> String {
    match text
        .strip_prefix("\u{1}ACTION ")
        .map(|action| action.trim_end_matches('\u{1}'))
    {
        Some(action) => format!("*{action}*"),
        None => text.replace('\u{1}', ""),
    }
}

// ---------------------------------------------------------------------------
// The server

static STATUS: Mutex<String> = Mutex::new(String::new());
static CLIENTS: AtomicUsize = AtomicUsize::new(0);

/// What the bridge is doing, for its settings to show.
pub fn status() -> String {
    let said = STATUS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    match CLIENTS.load(Ordering::Relaxed) {
        0 => said,
        clients => format!("{said} ({clients} connected)"),
    }
}

fn set_status(words: String) {
    *STATUS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = words;
}

/// The fewest characters of a password it listens with.
pub const PASSWORD_LEAST: usize = 8;
/// Why it doesn't listen without one.
pub const NEEDS_PASSWORD: &str = "Not started: it needs a password of 8 characters at least.";

/// What the bridge listens with.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Config {
    pub port: u16,
    pub password: String,
    pub history: usize,
}

impl Config {
    /// From the settings as written: the port, password and history.
    pub fn of(port: &str, password: &str, history: &str) -> Self {
        Self {
            port: port
                .trim()
                .parse()
                .ok()
                .filter(|port| *port > 0)
                .unwrap_or(DEFAULT_PORT),
            password: password.trim().to_owned(),
            history: history
                .trim()
                .parse()
                .ok()
                .unwrap_or(DEFAULT_HISTORY)
                .clamp(1, 100),
        }
    }

    /// Whether its password is long enough to listen with, and not one that
    /// didn't open, which a copy of the settings' file says.
    pub fn has_password(&self) -> bool {
        self.password.chars().count() >= PASSWORD_LEAST
            && !backcord_discord::kept_secrets::is_sealed(&self.password)
    }
}

struct Shared {
    api: Api,
    config: Config,
    directory: tokio::sync::Mutex<Directory>,
    /// The servers and DMs were listed.
    listed: AtomicBool,
    /// This account's id.
    me: String,
}

/// Runs the bridge until dropped: listens, and serves each client.
pub async fn serve(config: Config) {
    if !config.has_password() {
        set_status(NEEDS_PASSWORD.to_owned());
        return;
    }
    let api = match backcord_discord::token::load().and_then(Api::new) {
        Ok(api) => api,
        Err(error) => {
            set_status(format!("Not started: {error}"));
            return;
        }
    };
    // Before it listens: a client let in now would wait for nobody.
    let Some(me) = outside_window_rest::until_answered(
        RETRY,
        |error| set_status(format!("Discord didn't answer: {error}")),
        || api.current_user(),
    )
    .await
    else {
        return;
    };
    let me = me["id"].as_str().unwrap_or_default().to_owned();
    let listener = match TcpListener::bind(("127.0.0.1", config.port)).await {
        Ok(listener) => listener,
        Err(error) => {
            set_status(format!("Port {} isn't free: {error}", config.port));
            return;
        }
    };
    let shared = Arc::new(Shared {
        api,
        config: config.clone(),
        directory: tokio::sync::Mutex::new(Directory::default()),
        listed: AtomicBool::new(false),
        me,
    });
    if let Err(error) = shared.load_lists().await {
        tracing::warn!(error = %format!("{error:#}"), "IRC Bridge: could not list servers and DMs");
    }
    set_status(format!("Listening on 127.0.0.1:{}", config.port));
    tracing::info!(port = config.port, "IRC Bridge listening");
    let mut tasks = tokio::task::JoinSet::new();
    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                tasks.spawn(client(stream, shared.clone()));
            }
            // A connection reset before it was taken, or no descriptor
            // left: the bridge goes on.
            Err(error) => {
                tracing::debug!(%error, "IRC Bridge couldn't take a connection");
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            }
        }
        // Finished ones let go.
        while tasks.try_join_next().is_some() {}
    }
}

impl Shared {
    async fn load_lists(&self) -> anyhow::Result<()> {
        let guilds = self.api.outside_window_guilds().await?;
        let dms = self.api.outside_window_dms().await?;
        let mut directory = self.directory.lock().await;
        for guild in &guilds {
            if let (Some(id), Some(name)) = (guild["id"].as_str(), guild["name"].as_str()) {
                directory.add_guild(id, name);
            }
        }
        for dm in &dms {
            directory.add_dm(dm);
        }
        self.listed.store(true, Ordering::Relaxed);
        Ok(())
    }

    /// Lists the servers and DMs again when that failed as the bridge
    /// started: no channel has a name without its server's.
    async fn lists(&self) {
        if !self.listed.load(Ordering::Relaxed)
            && let Err(error) = self.load_lists().await
        {
            tracing::info!(error = %format!("{error:#}"), "IRC Bridge: servers and DMs");
        }
    }

    /// Loads a server's channels, once.
    async fn load_guild(&self, guild: &str) {
        if self.directory.lock().await.loaded.contains(guild) {
            return;
        }
        match self.api.guild_channels(guild).await {
            Ok(Value::Array(channels)) => {
                let mut directory = self.directory.lock().await;
                directory.loaded.insert(guild.to_owned());
                // Channels first, so threads find their parents.
                for channel in &channels {
                    let mut channel = channel.clone();
                    channel["guild_id"] = guild.into();
                    directory.add_channel(&channel);
                }
            }
            Ok(_) => {}
            Err(error) => {
                tracing::info!(error = %format!("{error:#}"), "IRC Bridge: a server's channels");
            }
        }
    }

    /// The place an IRC name stands for, loading what it needs.
    async fn resolve(&self, irc: &str) -> Option<Place> {
        if let Some(place) = self.directory.lock().await.find(irc) {
            return Some(place.clone());
        }
        if let Some(id) = irc
            .strip_prefix('#')
            .filter(|id| outside_window_rest::is_snowflake(id))
        {
            return self.learn(id).await;
        }
        self.lists().await;
        let guild = self.directory.lock().await.guild_of_name(irc)?;
        self.load_guild(&guild).await;
        self.directory.lock().await.find(irc).cloned()
    }

    /// A channel or thread by its id, asked of Discord when it's new.
    async fn learn(&self, id: &str) -> Option<Place> {
        {
            let directory = self.directory.lock().await;
            if let Some(irc) = directory.name_of(id) {
                return directory.find(irc).cloned();
            }
            if directory.unknown.contains(id) {
                return None;
            }
        }
        self.lists().await;
        let channel = match self.api.outside_window_channel(id).await {
            Ok(channel) => Some(channel),
            // Only what Discord refuses is no place here: after a network
            // failure, or one of Discord's own, it's asked for again.
            Err(error) if backcord_discord::api::code(&error).is_none_or(|code| code == 0) => {
                tracing::info!(error = %format!("{error:#}"), "IRC Bridge: a channel");
                return None;
            }
            Err(_) => None,
        };
        // Its server's channels first, so a thread finds its parent.
        if let Some(guild) = channel
            .as_ref()
            .and_then(|channel| channel["guild_id"].as_str())
        {
            self.load_guild(guild).await;
        }
        let mut directory = self.directory.lock().await;
        let irc = match &channel {
            Some(channel) if channel["guild_id"].is_string() => directory.add_channel(channel),
            Some(channel) => directory
                .add_dm(channel)
                .filter(|name| name.starts_with('#')),
            None => None,
        };
        match irc {
            Some(irc) => directory.find(&irc).cloned(),
            None => {
                directory.unknown.insert(id.to_owned());
                None
            }
        }
    }
}

/// An author's nick.
fn author_nick(message: &Value) -> String {
    nick(message["author"]["username"].as_str().unwrap_or("unknown"))
}

/// Lines of one Discord message for IRC, from its author to `target`;
/// none when the rules drop it.
fn message_lines(message: &Value, target: &str, prefix: &str) -> Vec<String> {
    lines_from(&author_nick(message), message, target, prefix)
}

fn lines_from(from: &str, message: &Value, target: &str, prefix: &str) -> Vec<String> {
    let author = &message["author"];
    let mut shown = line(message);
    shown["content"] = readable(message).into();
    let text = outside_window_rest::plain_text(&shown);
    let Some(text) = rules().incoming(&person_name(author), &text) else {
        return Vec::new();
    };
    irc_lines(&format!("{prefix}{text}"))
        .into_iter()
        .map(|text| format!(":{from}!{from}@discord PRIVMSG {target} :{text}"))
        .collect()
}

struct Client {
    session: Session,
    writer: tokio::net::tcp::OwnedWriteHalf,
    shared: Arc<Shared>,
    /// Messages this client sent, so their echo isn't shown to it again;
    /// the other clients see them.
    sent: VecDeque<String>,
}

/// A client counted while it's served, also when the bridge stops first.
struct Counted;

impl Counted {
    fn new() -> Self {
        CLIENTS.fetch_add(1, Ordering::Relaxed);
        Self
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        CLIENTS.fetch_sub(1, Ordering::Relaxed);
    }
}

async fn client(stream: TcpStream, shared: Arc<Shared>) {
    let _counted = Counted::new();
    let (reader, writer) = stream.into_split();
    let mut lines = BufReader::new(reader.take(LINE_READ)).lines();
    let mut feed = message_feed::subscribe();
    let mut client = Client {
        session: Session::new(&shared.config.password),
        writer,
        shared,
        sent: VecDeque::new(),
    };
    loop {
        tokio::select! {
            line = lines.next_line() => {
                let Ok(Some(line)) = line else { break };
                if line.len() > 4096 {
                    break;
                }
                lines.get_mut().get_mut().set_limit(LINE_READ);
                let acts = client.session.handle(&line);
                if !client.act(acts).await {
                    break;
                }
            }
            event = feed.recv() => match event {
                Ok(event) => {
                    if client.session.registered && !client.heard(&event).await {
                        break;
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                Err(_) => break,
            },
        }
    }
}

impl Client {
    fn note_sent(&mut self, id: &str) {
        self.sent.push_back(id.to_owned());
        while self.sent.len() > 200 {
            self.sent.pop_front();
        }
    }

    async fn send(&mut self, lines: &[String]) -> bool {
        for line in lines {
            if self.writer.write_all(line.as_bytes()).await.is_err()
                || self.writer.write_all(b"\r\n").await.is_err()
            {
                return false;
            }
        }
        true
    }

    fn server_line(&self, code: &str, text: &str) -> String {
        format!(":{SERVER} {code} {} {text}", self.session.nick)
    }

    /// Does what the client's line asked; false once it's gone.
    async fn act(&mut self, acts: Vec<Act>) -> bool {
        for act in acts {
            let lines = match act {
                Act::Line(line) => vec![line],
                Act::Quit => {
                    let _ = self.send(&["ERROR :Closing link".to_owned()]).await;
                    return false;
                }
                Act::Join(name) => self.join(&name).await,
                Act::Part(name) => {
                    let place = self.shared.directory.lock().await.find(&name).cloned();
                    match place {
                        Some(place) if self.session.joined.remove(&place.irc) => {
                            vec![format!(":{} PART {}", self.session.mask(), place.irc)]
                        }
                        _ => vec![
                            self.server_line("442", &format!("{name} :You're not on that channel")),
                        ],
                    }
                }
                Act::Say { target, text } => self.say(&target, &text).await,
                Act::History(name) => self.history(&name).await,
                Act::List => self.list().await,
            };
            if !self.send(&lines).await {
                return false;
            }
        }
        true
    }

    async fn join(&mut self, name: &str) -> Vec<String> {
        let Some(place) = self.shared.resolve(name).await else {
            return vec![self.server_line("403", &format!("{name} :No such channel"))];
        };
        self.joined_lines(&place)
    }

    fn joined_lines(&mut self, place: &Place) -> Vec<String> {
        self.session.joined.insert(place.irc.clone());
        let mut lines = vec![format!(":{} JOIN {}", self.session.mask(), place.irc)];
        if place.topic.is_empty() {
            lines.push(self.server_line("331", &format!("{} :No topic is set", place.irc)));
        } else {
            let topic: String = place.topic.replace(['\r', '\n'], " ");
            lines.push(self.server_line("332", &format!("{} :{topic}", place.irc)));
        }
        lines.push(self.server_line("353", &format!("= {} :{}", place.irc, self.session.nick)));
        lines.push(self.server_line("366", &format!("{} :End of NAMES list", place.irc)));
        lines
    }

    async fn say(&mut self, target: &str, text: &str) -> Vec<String> {
        let channel = if target.starts_with('#') {
            self.shared.resolve(target).await.map(|place| place.id)
        } else {
            self.shared
                .directory
                .lock()
                .await
                .dm_of_nick(target)
                .map(str::to_owned)
        };
        let Some(channel) = channel else {
            return vec![self.server_line("401", &format!("{target} :No such nick/channel"))];
        };
        let text = rules().outgoing(&from_irc(text));
        if text.trim().is_empty() {
            return Vec::new();
        }
        if let Some(why) = crate::security::clear_refusal(&channel) {
            return vec![format!(":{SERVER} NOTICE {} :{why}", self.session.nick)];
        }
        match self
            .shared
            .api
            .outside_window_send(&channel, &text, Vec::new(), None, false)
            .await
        {
            Ok(sent) => {
                for message in &sent {
                    if let Some(id) = message["id"].as_str() {
                        self.note_sent(id);
                    }
                }
                Vec::new()
            }
            Err(error) => vec![format!(
                ":{SERVER} NOTICE {} :Discord didn't take it: {}",
                self.session.nick,
                format!("{error:#}").replace(['\r', '\n'], " ")
            )],
        }
    }

    async fn history(&mut self, name: &str) -> Vec<String> {
        let Some(place) = self.shared.resolve(name).await else {
            return vec![self.server_line("403", &format!("{name} :No such channel"))];
        };
        let mut lines = Vec::new();
        if !self.session.joined.contains(&place.irc) {
            lines.extend(self.joined_lines(&place));
        } else if !place.topic.is_empty() {
            let topic: String = place.topic.replace(['\r', '\n'], " ");
            lines.push(self.server_line("332", &format!("{} :{topic}", place.irc)));
        }
        match self
            .shared
            .api
            .messages_before(&place.id, None, self.shared.config.history)
            .await
        {
            Ok(messages) => {
                lines.push(format!(
                    ":{SERVER} NOTICE {} :--- the latest {} messages ---",
                    place.irc,
                    messages.len()
                ));
                for message in oldest_first(messages) {
                    let when = message["timestamp"]
                        .as_str()
                        .and_then(|stamp| chrono::DateTime::parse_from_rfc3339(stamp).ok())
                        .map(|stamp| {
                            stamp
                                .with_timezone(&chrono::Local)
                                .format("[%d/%m %H:%M] ")
                                .to_string()
                        })
                        .unwrap_or_default();
                    lines.extend(message_lines(&message, &place.irc, &when));
                }
                lines.push(format!(":{SERVER} NOTICE {} :--- now ---", place.irc));
            }
            Err(error) => lines.push(format!(
                ":{SERVER} NOTICE {} :No history: {}",
                place.irc,
                format!("{error:#}").replace(['\r', '\n'], " ")
            )),
        }
        lines
    }

    async fn list(&self) -> Vec<String> {
        self.shared.lists().await;
        let guilds: Vec<String> = self
            .shared
            .directory
            .lock()
            .await
            .guilds
            .iter()
            .map(|(id, ..)| id.clone())
            .collect();
        for guild in &guilds {
            self.shared.load_guild(guild).await;
        }
        let directory = self.shared.directory.lock().await;
        let mut places: Vec<&Place> = directory.places().collect();
        places.sort_by(|a, b| a.irc.cmp(&b.irc));
        let mut lines = vec![self.server_line("321", "Channel :Users Name")];
        for place in places {
            let topic: String = place
                .topic
                .replace(['\r', '\n'], " ")
                .chars()
                .take(200)
                .collect();
            lines.push(self.server_line("322", &format!("{} 1 :{topic}", place.irc)));
        }
        lines.push(self.server_line("323", ":End of LIST"));
        lines
    }

    /// A gateway event, shown if it's for this client; false once it's gone.
    async fn heard(&mut self, event: &message_feed::FeedEvent) -> bool {
        let data = &event.data;
        let Some(channel) = data["channel_id"].as_str().or_else(|| data["id"].as_str()) else {
            return true;
        };
        let lines = match event.name {
            // Discord also sends a whole MESSAGE_UPDATE for a link's embed
            // or a pin, which aren't edits: an edit has its time.
            "MESSAGE_UPDATE" if !data["edited_timestamp"].is_string() => Vec::new(),
            "MESSAGE_CREATE" | "MESSAGE_UPDATE" => {
                if data["author"].is_null() || data["content"].is_null() {
                    return true;
                }
                let id = data["id"].as_str().unwrap_or_default();
                if self.sent.iter().any(|sent| sent == id) {
                    return true;
                }
                let mine = data["author"]["id"].as_str() == Some(self.shared.me.as_str());
                let edited = if event.name == "MESSAGE_UPDATE" {
                    "(edited) "
                } else {
                    ""
                };
                self.message(channel, data, mine, edited).await
            }
            "THREAD_CREATE" | "CHANNEL_CREATE" | "CHANNEL_UPDATE" => {
                let mut directory = self.shared.directory.lock().await;
                if data["guild_id"].is_string() {
                    directory.add_channel(data);
                }
                Vec::new()
            }
            _ => Vec::new(),
        };
        self.send(&lines).await
    }

    async fn message(
        &mut self,
        channel: &str,
        data: &Value,
        mine: bool,
        edited: &str,
    ) -> Vec<String> {
        let (mut place, is_dm, guild_joined) = {
            let directory = self.shared.directory.lock().await;
            let guild_joined = data["guild_id"]
                .as_str()
                .and_then(|guild| directory.guild_slug(guild))
                .is_some_and(|short| {
                    let start = format!("#{short}.");
                    self.session
                        .joined
                        .iter()
                        .any(|joined| joined.starts_with(&start))
                });
            (
                directory.name_of(channel).map(str::to_owned),
                directory.dm_nick.contains_key(channel),
                guild_joined,
            )
        };
        let guild = !data["guild_id"].is_null();
        // A new thread of a server with a channel joined, or a new group
        // DM, learnt when it speaks.
        if place.is_none() && !is_dm && (!guild || guild_joined) {
            place = self.shared.learn(channel).await.map(|place| place.irc);
        }
        let Some(place) = place else {
            // A DM: to this client's nick, from the person.
            if mine || guild {
                return Vec::new();
            }
            let mut directory = self.shared.directory.lock().await;
            if !directory.dm_nick.contains_key(channel)
                && let Some(username) = data["author"]["username"].as_str()
            {
                directory.add_dm_nick(channel, username);
            }
            // From the DM's own nick, which an answer is written to.
            let author = author_nick(data);
            let from = directory
                .dm_nick
                .get(channel)
                .filter(|known| known.starts_with(&author))
                .cloned()
                .unwrap_or(author);
            drop(directory);
            let nick = self.session.nick.clone();
            return lines_from(&from, data, &nick, edited);
        };
        let mut lines = Vec::new();
        if !self.session.joined.contains(&place) {
            // Threads of joined channels and group DMs join by themselves.
            let parent_joined = self
                .session
                .joined
                .iter()
                .any(|joined| place.starts_with(&format!("{joined}.")));
            if !(parent_joined || place.starts_with("#dm.")) {
                return Vec::new();
            }
            let found = self.shared.directory.lock().await.find(&place).cloned();
            if let Some(found) = found {
                lines.extend(self.joined_lines(&found));
            }
        }
        lines.extend(message_lines(data, &place, edited));
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn names_fit_irc() {
        assert_eq!(slug("General Chat!"), "general-chat");
        assert_eq!(slug("  ✨ "), "x");
        assert_eq!(slug("Città & Mare"), "città-mare");
        assert_eq!(nick("ann.b"), "ann_b");
        assert_eq!(nick("1st"), "_1st");
        assert_eq!(nick(""), "_");
    }

    #[test]
    fn lines_are_read_as_irc_writes_them() {
        assert_eq!(
            parse_line("PRIVMSG #a.b :hello there"),
            Some(("PRIVMSG".into(), vec!["#a.b".into(), "hello there".into()]))
        );
        assert_eq!(
            parse_line(":me!u@h join #x\r\n"),
            Some(("JOIN".into(), vec!["#x".into()]))
        );
        assert_eq!(parse_line(""), None);
    }

    fn registered(password: &str) -> (Session, Vec<Act>) {
        let mut session = Session::new(password);
        let mut acts = session.handle(&format!("PASS {password}"));
        acts.extend(session.handle("NICK ann"));
        acts.extend(session.handle("USER ann 0 * :Ann"));
        (session, acts)
    }

    #[test]
    fn a_client_registers_then_joins_talks_and_asks_for_history() {
        let mut session = Session::new("secret");
        assert_eq!(
            session.handle("JOIN #a"),
            vec![Act::Line(":backcord 451 * :Register first".into())]
        );
        let (mut session, acts) = registered("secret");
        assert!(session.registered);
        assert!(matches!(&acts[0], Act::Line(line) if line.contains(" 001 ann ")));
        assert_eq!(
            session.handle("JOIN #a.b,#c.d"),
            vec![Act::Join("#a.b".into()), Act::Join("#c.d".into())]
        );
        assert_eq!(
            session.handle("PRIVMSG #a.b :hi"),
            vec![Act::Say {
                target: "#a.b".into(),
                text: "hi".into()
            }]
        );
        assert_eq!(
            session.handle("TOPIC #a.b"),
            vec![Act::History("#a.b".into())]
        );
        assert_eq!(
            session.handle("PING :x"),
            vec![Act::Line(":backcord PONG backcord :x".into())]
        );
        assert_eq!(session.handle("QUIT :bye"), vec![Act::Quit]);
    }

    #[test]
    fn a_wrong_password_is_refused() {
        let mut session = Session::new("secret");
        session.handle("PASS nope");
        session.handle("NICK ann");
        let acts = session.handle("USER ann 0 * :Ann");
        assert!(!session.registered);
        assert_eq!(acts.last(), Some(&Act::Quit));
        let (session, _) = registered("secret");
        assert!(session.registered);
        // With none set, nobody comes in, whatever they send.
        let (session, _) = registered("");
        assert!(!session.registered);
        let mut session = Session::new("");
        session.handle("NICK ann");
        session.handle("USER ann 0 * :Ann");
        assert!(!session.registered);
    }

    #[test]
    fn it_listens_only_with_a_password() {
        assert!(!Config::of("", "", "").has_password());
        assert!(!Config::of("", "  short  ", "").has_password());
        assert!(Config::of("", "longenough", "").has_password());
        // One from another computer, which didn't open.
        assert!(!Config::of("", "bck-sealed-1:AAAAAAAA", "").has_password());
        assert!(NEEDS_PASSWORD.contains(&PASSWORD_LEAST.to_string()));
    }

    #[test]
    fn rules_drop_and_rewrite() {
        let (rules, errors) = parse_rules(
            "# comment\ndrop: ^!\nfrom: (?i)spambot\n(?i)discord => Discord\nout: :\\) => 🙂\nnot a rule\ndrop: (",
        );
        assert_eq!(errors.len(), 2, "{errors:?}");
        assert_eq!(rules.incoming("ann", "!roll"), None);
        assert_eq!(rules.incoming("SpamBot", "buy"), None);
        assert_eq!(
            rules.incoming("ann", "i like discord").as_deref(),
            Some("i like Discord")
        );
        assert_eq!(rules.outgoing("hi :)"), "hi 🙂");
        let (rules, errors) = parse_rules("drop: ^! ;; a => b");
        assert!(errors.is_empty());
        assert_eq!(rules.incoming("ann", "!x"), None);
        assert_eq!(rules.incoming("ann", "a").as_deref(), Some("b"));
    }

    #[test]
    fn the_directory_names_servers_channels_threads_and_dms() {
        let mut directory = Directory::default();
        directory.add_guild("1", "My Server");
        directory.add_guild("2", "My Server");
        let general =
            json!({"id": "10", "guild_id": "1", "type": 0, "name": "general", "topic": "Hi"});
        assert_eq!(
            directory.add_channel(&general).as_deref(),
            Some("#my-server.general")
        );
        let voice_only = json!({"id": "11", "guild_id": "1", "type": 4, "name": "cat"});
        assert_eq!(directory.add_channel(&voice_only), None);
        let other = json!({"id": "20", "guild_id": "2", "type": 0, "name": "general"});
        assert_eq!(
            directory.add_channel(&other).as_deref(),
            Some("#my-server-2.general")
        );
        let thread =
            json!({"id": "30", "guild_id": "1", "type": 11, "name": "Bug 4", "parent_id": "10"});
        assert_eq!(
            directory.add_channel(&thread).as_deref(),
            Some("#my-server.general.bug-4")
        );
        assert_eq!(
            directory
                .find("#MY-SERVER.General")
                .map(|place| place.id.as_str()),
            Some("10")
        );
        assert_eq!(
            directory.guild_of_name("#my-server-2.x").as_deref(),
            Some("2")
        );
        let dm = json!({"id": "40", "type": 1, "recipients": [{"id": "9", "username": "bob.x"}]});
        assert_eq!(directory.add_dm(&dm).as_deref(), Some("bob_x"));
        assert_eq!(directory.dm_of_nick("BOB_X"), Some("40"));
        // Another person whose name reads the same in IRC.
        let other =
            json!({"id": "56789", "type": 1, "recipients": [{"id": "7", "username": "bob_x"}]});
        assert_eq!(directory.add_dm(&other).as_deref(), Some("bob_x_6789"));
        assert_eq!(directory.add_dm(&other).as_deref(), Some("bob_x_6789"));
        assert_eq!(directory.dm_of_nick("bob_x"), Some("40"));
        assert_eq!(directory.dm_of_nick("bob_x_6789"), Some("56789"));
        let group = json!({"id": "50", "type": 3, "name": "Friends"});
        assert_eq!(directory.add_dm(&group).as_deref(), Some("#dm.friends"));
    }

    /// A client in #home.general, and its program's end of the connection.
    async fn joined_client(shared: &Arc<Shared>) -> (Client, TcpStream) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("bound");
        let address = listener.local_addr().expect("an address");
        let program = TcpStream::connect(address).await.expect("connected");
        let (stream, _) = listener.accept().await.expect("accepted");
        let (mut session, _) = registered("secret");
        session.joined.insert("#home.general".to_owned());
        let client = Client {
            session,
            writer: stream.into_split().1,
            shared: shared.clone(),
            sent: VecDeque::new(),
        };
        (client, program)
    }

    /// What a client's program was sent, once the client is gone.
    async fn shown(client: Client, mut program: TcpStream) -> String {
        drop(client);
        let mut text = String::new();
        program.read_to_string(&mut text).await.expect("read");
        text
    }

    #[tokio::test]
    async fn clients_see_each_others_messages_and_only_real_edits() {
        let mut directory = Directory::default();
        directory.add_guild("10", "Home");
        let channel = json!({"id": "20", "guild_id": "10", "type": 0, "name": "general"});
        assert_eq!(
            directory.add_channel(&channel).as_deref(),
            Some("#home.general")
        );
        let shared = Arc::new(Shared {
            api: Api::new("a-token".to_owned()).expect("an API"),
            config: Config::of("", "", ""),
            directory: tokio::sync::Mutex::new(directory),
            listed: AtomicBool::new(true),
            me: "8".to_owned(),
        });
        let (mut sender, sender_program) = joined_client(&shared).await;
        let (mut other, other_program) = joined_client(&shared).await;
        sender.note_sent("1");
        let event = |name, id: &str, content: &str, edited: Value| message_feed::FeedEvent {
            name,
            data: Arc::new(json!({
                "id": id, "channel_id": "20", "guild_id": "10", "content": content,
                "author": {"id": "8", "username": "ann"}, "attachments": [],
                "edited_timestamp": edited,
            })),
        };
        for event in [
            event("MESSAGE_CREATE", "1", "from irc", Value::Null),
            event("MESSAGE_CREATE", "2", "a link", Value::Null),
            // Its embed, then a real edit.
            event("MESSAGE_UPDATE", "2", "a link", Value::Null),
            event(
                "MESSAGE_UPDATE",
                "2",
                "a better link",
                json!("2026-12-10T10:00:00+00:00"),
            ),
        ] {
            assert!(sender.heard(&event).await);
            assert!(other.heard(&event).await);
        }
        let start = ":ann!ann@discord PRIVMSG #home.general :";
        let both = format!("{start}a link\r\n{start}(edited) a better link\r\n");
        assert_eq!(shown(sender, sender_program).await, both);
        assert_eq!(
            shown(other, other_program).await,
            format!("{start}from irc\r\n{both}")
        );
    }

    /// It went in the clear, where the window sends encrypted.
    #[tokio::test]
    async fn a_message_to_an_encrypted_chat_is_refused_and_says_so() {
        let mut directory = Directory::default();
        directory.add_guild("10", "Home");
        // Not a number, so nothing would go to Discord whatever happens.
        let channel = json!({"id": "irc-secret", "guild_id": "10", "type": 0, "name": "general"});
        directory.add_channel(&channel).expect("a channel");
        let shared = Arc::new(Shared {
            api: Api::new("a-token".to_owned()).expect("an API"),
            config: Config::of("", "", ""),
            directory: tokio::sync::Mutex::new(directory),
            listed: AtomicBool::new(true),
            me: "8".to_owned(),
        });
        let (mut client, _program) = joined_client(&shared).await;
        let room = "discord:10:irc-secret";
        crate::security::test_encrypted_messages(true);
        crate::security::told_secret_chat(room, Some("a shared secret".into()), true);
        let said = client.say("#home.general", "hi").await;
        crate::security::told_secret_chat(room, None, false);
        crate::security::test_encrypted_messages(false);
        assert_eq!(said.len(), 1);
        assert!(said[0].contains(" NOTICE ") && said[0].contains("go encrypted"));
    }

    #[test]
    fn messages_become_irc_lines() {
        let message = json!({
            "id": "1", "content": "hi <@9>\nsecond line",
            "author": {"id": "8", "username": "ann"},
            "mentions": [{"id": "9", "username": "bob"}],
            "attachments": [],
        });
        assert_eq!(
            message_lines(&message, "#a.b", ""),
            [
                ":ann!ann@discord PRIVMSG #a.b :hi @bob",
                ":ann!ann@discord PRIVMSG #a.b :second line"
            ]
        );
        assert_eq!(irc_lines(&"é".repeat(300)).len(), 2);
        // Nobody on Discord writes the server's lines or a CTCP request.
        assert_eq!(
            irc_lines("hi\r:backcord NOTICE ann :x\r\n\u{1}VERSION\u{1}"),
            ["hi", ":backcord NOTICE ann :x", "VERSION"]
        );
        assert_eq!(from_irc("\u{1}ACTION waves\u{1}"), "*waves*");
        assert_eq!(Config::of("", "", "500").history, 100);
        assert_eq!(Config::of("7000", "", "").port, 7000);
    }
}
