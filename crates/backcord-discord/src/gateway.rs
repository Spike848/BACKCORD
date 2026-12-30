//! Discord's main gateway, as a user client: identify, heartbeats, and
//! dispatched events. Voice media goes through the voice connection
//! (`voice_connection.rs`); this only carries the voice state and voice server
//! details it needs to connect.
//!
//! A lost connection resumes the session where it can, as Discord asks of
//! every client: BACKCORD connects to the session's resume address, sends RESUME
//! with the last sequence number, and Discord replays what was missed. A new
//! IDENTIFY, which Discord limits, follows only when Discord won't resume,
//! and [`Reconnects`] spaces those out and caps them. BACKCORD also keeps under
//! Discord's limit on what a connection sends, in the connection's own task,
//! so commands held back don't hold back the heartbeats.

use std::{
    collections::{HashMap, VecDeque},
    time::Duration,
};

use anyhow::{Context, Result, anyhow, bail};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::{
    sync::{mpsc, watch},
    task::JoinHandle,
    time::{Instant, timeout},
};
use tokio_tungstenite::tungstenite::{
    Message,
    client::IntoClientRequest,
    http::{HeaderValue, header},
    protocol::frame::coding::CloseCode,
};

use crate::{client, event::Event, member_list, websocket};

const URL: &str = "wss://gateway.discord.gg";
/// What Discord's desktop client asks of the gateway: JSON, compressed as
/// one zstd stream for the whole connection ([`Decompressor`]).
const QUERY: &str = "/?encoding=json&v=9&compress=zstd-stream";
/// The capability bits the web client sends, as used by mautrix-discord.
const CAPABILITIES: u64 = 1734653;

const DISPATCH: u64 = 0;
const HEARTBEAT: u64 = 1;
const IDENTIFY: u64 = 2;
const PRESENCE_UPDATE: u64 = 3;
const VOICE_STATE_UPDATE: u64 = 4;
const RESUME: u64 = 6;
const RECONNECT: u64 = 7;
const REQUEST_GUILD_MEMBERS: u64 = 8;
const INVALID_SESSION: u64 = 9;
const HELLO: u64 = 10;
const HEARTBEAT_ACK: u64 = 11;
const STREAM_CREATE: u64 = 18;
const STREAM_DELETE: u64 = 19;
const STREAM_WATCH: u64 = 20;
const STREAM_SET_PAUSED: u64 = 22;
const REQUEST_DELETED_ENTITY_IDS: u64 = 30;
const REQUEST_SOUNDBOARD_SOUNDS: u64 = 31;
const GUILD_SUBSCRIPTIONS_BULK: u64 = 37;
const REQUEST_CHANNEL_INFO: u64 = 43;

/// Discord closed the gateway, with its close code.
#[derive(Debug)]
pub struct Closed {
    pub code: u16,
    pub reason: String,
}

impl Closed {
    /// Close codes after which reconnecting with the same token can't help.
    pub fn is_final(&self) -> bool {
        // Authentication failed, invalid shard, sharding required, invalid
        // API version, invalid intents, disallowed intents.
        matches!(self.code, 4004 | 4010 | 4011 | 4012 | 4013 | 4014)
    }

    /// Discord said the login failed (4004), which the session checks
    /// before believing it. The other final codes are about how BACKCORD
    /// connected (shard, version, intents), never about the login.
    pub fn refuses_login(&self) -> bool {
        self.code == 4004
    }
}

impl std::fmt::Display for Closed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Discord closed the gateway: {} {}",
            self.code, self.reason
        )
    }
}

impl std::error::Error for Closed {}

impl Closed {
    /// Close codes after which the session can't resume: an unknown sequence
    /// number, or a session that timed out.
    fn ends_session(&self) -> bool {
        self.is_final() || matches!(self.code, 4007 | 4009)
    }
}

/// Discord ended the session, so the next connection must identify again.
#[derive(Debug)]
pub struct Invalidated;

impl std::fmt::Display for Invalidated {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Discord ended the gateway session")
    }
}

impl std::error::Error for Invalidated {}

/// Discord allows 120 gateway commands a minute on a connection; BACKCORD keeps
/// a margin for heartbeats.
const SEND_LIMIT: usize = 110;
const SEND_WINDOW: Duration = Duration::from_secs(60);
/// Of those 110, the ones [`Command::Later`]s leave free: a start with a
/// hundred servers may ask what was deleted in each, and a call joined or a
/// server opened then waited up to a minute behind them.
const KEPT_FREE: usize = 30;
/// Discord allows 5 presence updates in 20 seconds, which the web client
/// keeps to.
const PRESENCE_LIMIT: usize = 5;

/// How long [`PRESENCE_LIMIT`] updates take: Discord's 20 seconds, or 300 ms
/// in unit tests and against the test server, which has no such limit, so
/// that tests changing the status don't wait out Discord's.
fn presence_window() -> Duration {
    if cfg!(test) || client::test_server().is_some() {
        Duration::from_millis(300)
    } else {
        Duration::from_secs(20)
    }
}
/// The longest BACKCORD holds back member requests for a server when Discord
/// asks it to wait.
const MEMBERS_HELD: Duration = Duration::from_secs(5 * 60);
/// As many members as one request may name.
const MEMBERS_TOGETHER: usize = 100;
/// The most members kept to ask for once Discord's hold ends, over every
/// server; those past it are asked for when they come up again.
const MOST_LATE: usize = 1000;
/// How long the next [`MEMBERS_TOGETHER`] of a server wait after the ones
/// before, so that what a hold gathered doesn't draw another at once.
const LATE_APART: Duration = Duration::from_secs(1);
/// The most unanswered member requests remembered, in case Discord refuses
/// them.
const MOST_ASKED: usize = 50;
/// How many times a lost connection tries to resume before BACKCORD identifies
/// again.
const RESUME_TRIES: u32 = 6;
/// A resume that didn't hold waits this long, doubled with each try so far,
/// and up to this long more, before the next: about a minute in all.
#[cfg(not(test))]
const RESUME_WAIT: Duration = Duration::from_secs(1);
#[cfg(test)]
const RESUME_WAIT: Duration = Duration::from_millis(10);
/// How long Discord has to acknowledge the heartbeat sent as the network
/// changed or the computer woke, before the connection counts as lost.
#[cfg(not(test))]
const PROBE: Duration = Duration::from_secs(5);
#[cfg(test)]
const PROBE: Duration = Duration::from_millis(300);
/// How long a try to resume may still take once the network changed under
/// it, before the next goes on the new one.
#[cfg(not(test))]
const OLD_NETWORK: Duration = Duration::from_secs(2);
#[cfg(test)]
const OLD_NETWORK: Duration = Duration::from_millis(100);
/// How long a connection opened ahead ([`Early`]) may wait for its IDENTIFY,
/// from Discord's HELLO; an older one isn't used.
const EARLY_KEPT: Duration = Duration::from_secs(10);
/// How long a session whose connection was lost is kept to resume, most of
/// it while there's no network at all. A new one costs an IDENTIFY, of which
/// a train's tunnels would use up the hour's.
const RESUME_LONGEST: Duration = Duration::from_secs(3 * 60);
/// How long opening a connection, Discord's HELLO, or sending may take before
/// BACKCORD gives up on the connection.
#[cfg(not(test))]
const IO_TIMEOUT: Duration = Duration::from_secs(10);
#[cfg(test)]
const IO_TIMEOUT: Duration = Duration::from_millis(1500);

/// The first wait before connecting again, which doubles with each session
/// that fails, up to [`LAST_RETRY`].
const FIRST_RETRY: Duration = Duration::from_secs(2);
const LAST_RETRY: Duration = Duration::from_secs(60);
/// A session up this long counts as working, and the wait starts over.
const STABLE: Duration = Duration::from_secs(60);
/// The most IDENTIFYs BACKCORD sends in [`IDENTIFY_WINDOW`]. Discord flags
/// accounts that keep identifying, so BACKCORD stops rather than go past this.
pub(crate) const IDENTIFY_LIMIT: usize = 10;
pub(crate) const IDENTIFY_WINDOW: Duration = Duration::from_secs(60 * 60);

/// BACKCORD sent [`IDENTIFY_LIMIT`] IDENTIFYs within the hour, and stopped.
#[derive(Debug)]
pub struct TooManyIdentifies;

impl std::fmt::Display for TooManyIdentifies {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("BACKCORD started too many Discord gateway sessions within the hour")
    }
}

impl std::error::Error for TooManyIdentifies {}

/// When to connect again after a session ends, so a session that keeps
/// failing doesn't identify over and over.
pub struct Reconnects {
    /// The wait before the next connection, before its jitter.
    retry: Duration,
    /// When the IDENTIFYs of the last [`IDENTIFY_WINDOW`] went.
    identifies: VecDeque<Instant>,
    /// How this account's gateway went, told by its connections.
    own: crate::gateway_stats::Own,
}

impl Default for Reconnects {
    fn default() -> Self {
        Self {
            retry: FIRST_RETRY,
            identifies: VecDeque::new(),
            own: crate::gateway_stats::Own::default(),
        }
    }
}

impl Reconnects {
    /// For the gateway whose drops and sessions `own` hears of.
    pub(crate) fn telling(own: crate::gateway_stats::Own) -> Self {
        Self {
            own,
            ..Self::default()
        }
    }

    /// Counts an IDENTIFY about to go, or refuses it past [`IDENTIFY_LIMIT`].
    fn identify(&mut self, now: Instant) -> Result<()> {
        while self
            .identifies
            .front()
            .is_some_and(|sent| now.duration_since(*sent) >= IDENTIFY_WINDOW)
        {
            self.identifies.pop_front();
        }
        if self.identifies.len() >= IDENTIFY_LIMIT {
            return Err(TooManyIdentifies.into());
        }
        self.identifies.push_back(now);
        self.own.identified();
        Ok(())
    }

    /// How long until another IDENTIFY may go, past [`IDENTIFY_LIMIT`]
    /// within the hour; none while one may go now.
    pub fn identify_wait(&mut self, now: Instant) -> Option<Duration> {
        while self
            .identifies
            .front()
            .is_some_and(|&first| now.duration_since(first) >= IDENTIFY_WINDOW)
        {
            self.identifies.pop_front();
        }
        (self.identifies.len() >= IDENTIFY_LIMIT).then(|| {
            IDENTIFY_WINDOW.saturating_sub(now.duration_since(self.identifies[0]))
                + Duration::from_secs(1)
        })
    }

    /// The network changed, or someone asked to connect now: the waits start
    /// over.
    pub fn start_over(&mut self) {
        self.retry = FIRST_RETRY;
    }

    /// How long to wait before connecting again, after a session that was up
    /// for `up`, or never connected, ended with `error`. Waits double until a
    /// session stays up for [`STABLE`], spread so clients don't return
    /// together.
    pub fn wait(&mut self, error: &anyhow::Error, up: Option<Duration>) -> Duration {
        if up.is_some_and(|up| up >= STABLE) {
            self.retry = FIRST_RETRY;
        }
        let mut wait = self.retry.mul_f64(rand::random_range(0.5..1.0));
        if error.downcast_ref::<Invalidated>().is_some() {
            // Discord asks for a random wait of one to five seconds after it
            // ends a session; longer when it keeps ending them.
            wait = wait.max(Duration::from_millis(rand::random_range(1_000..5_000)));
        }
        self.retry = (self.retry * 2).min(LAST_RETRY);
        wait
    }
}

/// A dispatched event, its name parsed once as it arrives.
pub struct Dispatch {
    pub event: Event,
    pub data: Value,
}

/// A command for the connection's task.
enum Command {
    Send(u64, Value),
    /// One nobody waits for, which goes once those that someone may wait
    /// for have room left: see [`KEPT_FREE`].
    Later(u64, Value),
    /// Close the connection, which ends the session.
    Close,
}

/// The gateway session. Its connection runs in a task of its own, which
/// keeps up the heartbeats and resumes a lost connection, while commands
/// wait their turn under Discord's send limit.
pub struct Gateway {
    commands: mpsc::UnboundedSender<Command>,
    /// Dispatched events, and last, the error that ended the session.
    events: mpsc::UnboundedReceiver<Result<Dispatch>>,
    task: JoinHandle<()>,
    /// Whether the connection is lost, while the session waits to resume.
    lost: watch::Receiver<bool>,
    /// Servers whose members Discord said BACKCORD asked about too often, with
    /// when it may ask again.
    members_held: HashMap<String, Instant>,
    /// The members nobody waits on whose request Discord refused or holds
    /// back, by server: whoever asked for them doesn't ask twice.
    members_late: HashMap<String, Late>,
    /// The requests for members nobody waits on, oldest first, until Discord
    /// answers.
    members_asked: VecDeque<Asked>,
    /// Counts those requests, for their nonces.
    members_nonce: u64,
    /// Bot Accounts: the session is a bot's.
    bot: bool,
}

/// A server's members to ask for later, and when.
struct Late {
    users: Vec<String>,
    at: Instant,
}

/// A request for members nobody waits on.
struct Asked {
    nonce: String,
    guild: String,
    users: Vec<String>,
}

impl Drop for Gateway {
    fn drop(&mut self) {
        self.task.abort();
    }
}

use websocket::Socket;

/// Where the main gateway is, or the test server's.
fn address() -> String {
    match client::test_server() {
        Some(server) => {
            let server = server
                .replacen("https://", "wss://", 1)
                .replacen("http://", "ws://", 1);
            format!("{server}{QUERY}")
        }
        None => format!("{URL}{QUERY}"),
    }
}

/// The `User-Agent` a gateway connection says; a bot's describes no client.
fn agent(bot: bool) -> String {
    if bot {
        crate::botlogin::user_agent()
    } else {
        client::user_agent()
    }
}

/// A connection opened before its IDENTIFY may go, up to Discord's HELLO:
/// while the saved account is still read, or while the wait after a refused
/// resume runs out. It sends nothing. [`Gateway::connect_early`] identifies
/// on it, or opens another when it's no longer good. Dropped, it closes.
pub(crate) struct Early {
    /// The connection, and when Discord's HELLO came.
    task: JoinHandle<Result<(Connection, Instant)>>,
    url: String,
    bot: bool,
    /// The `User-Agent` it was opened with: what IDENTIFY says must match.
    agent: String,
    /// How many times the network had changed; see [`crate::network::count`].
    network: u64,
}

impl Drop for Early {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Early {
    /// Starts opening a connection for `token`'s account, on the current
    /// Tokio runtime. Only once the network settings are in place
    /// ([`crate::net::wait_released`]).
    pub(crate) fn open(token: &str) -> Self {
        Self::open_to(address(), token)
    }

    fn open_to(url: String, token: &str) -> Self {
        let bot = crate::botlogin::is_bot(token);
        let (to, token) = (url.clone(), token.to_owned());
        Self {
            bot,
            agent: agent(bot),
            network: crate::network::count(),
            url,
            task: tokio::spawn(async move {
                let connection = Connection::open(&to, &token).await?;
                Ok((connection, Instant::now()))
            }),
        }
    }

    /// The connection, waited for while it still opens; its failure
    /// meanwhile is this try's. None when it can't be used, so another is
    /// opened as if it had never been: it failed before it was needed, waited
    /// too long, its first heartbeat is due, Discord sent something or closed
    /// it, or the network or what BACKCORD says it is changed since.
    async fn taken(mut self, url: &str, bot: bool) -> Option<Result<Connection>> {
        if self.url != url
            || self.bot != bot
            || self.agent != agent(bot)
            || self.network != crate::network::count()
        {
            tracing::debug!("the gateway connection opened ahead no longer fits");
            return None;
        }
        let failed_before = self.task.is_finished();
        let (mut connection, greeted) = match (&mut self.task).await.ok()? {
            Ok(opened) => opened,
            Err(error) if failed_before => {
                tracing::debug!(%error, "the gateway connection opened ahead had failed");
                return None;
            }
            Err(error) => return Some(Err(error)),
        };
        let now = Instant::now();
        if now.duration_since(greeted) >= EARLY_KEPT
            || now >= connection.next_heartbeat
            || !connection.quiet()
        {
            tracing::debug!("the gateway connection opened ahead waited too long");
            return None;
        }
        Some(Ok(connection))
    }
}

/// Opens a gateway connection to `url`, as the web client does.
async fn open(url: &str, bot: bool) -> Result<Socket> {
    let mut request = url.into_client_request()?;
    let headers = request.headers_mut();
    headers.insert(header::USER_AGENT, HeaderValue::from_str(&agent(bot))?);
    if !bot {
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://discord.com"),
        );
    }
    // The first use reads the system's certificates, which a cold disk can
    // hold up for seconds: that isn't Discord not answering.
    websocket::config().context("could not set up TLS")?;
    let (noted, started) = crate::devtools::websocket(url);
    let opened = timeout(
        IO_TIMEOUT,
        websocket::connect(request, websocket::GATEWAY_MESSAGE),
    )
    .await
    .context("Discord's gateway didn't answer")
    .and_then(|opened| opened.context("could not reach Discord's gateway"));
    crate::devtools::opened(
        noted,
        started,
        opened.as_ref().err().map(|error| format!("{error:#}")),
    );
    let (socket, _) = opened?;
    Ok(socket)
}

/// Whether a session whose connection was `lost` may resume: not one
/// Discord ended, nor one identified as another platform than Emulate
/// Platforms now says, which identifies afresh instead.
fn resumable(lost: &anyhow::Error, emulated: Option<client::Emulated>) -> bool {
    lost.downcast_ref::<Invalidated>().is_none()
        && !lost
            .downcast_ref::<Closed>()
            .is_some_and(Closed::ends_session)
        && emulated == client::emulated()
}

impl Gateway {
    /// Connects and identifies with `presence`, see
    /// [`crate::settings::presence`], and `client_state`, what BACKCORD
    /// already has, see [`crate::service::ClientState`], returning the
    /// gateway and the READY payload. Refuses with [`TooManyIdentifies`]
    /// when `reconnects` has identified too often.
    pub async fn connect(
        token: &str,
        presence: Value,
        client_state: Value,
        reconnects: &mut Reconnects,
    ) -> Result<(Self, Value)> {
        Self::connect_early(token, presence, client_state, reconnects, None).await
    }

    /// [`Self::connect`], on the connection opened ahead when there's one
    /// and it's still good.
    pub(crate) async fn connect_early(
        token: &str,
        presence: Value,
        client_state: Value,
        reconnects: &mut Reconnects,
        early: Option<Early>,
    ) -> Result<(Self, Value)> {
        let limiter = Limiter::new(SEND_LIMIT, SEND_WINDOW);
        Self::connect_on(
            early,
            &address(),
            token,
            presence,
            client_state,
            reconnects,
            limiter,
        )
        .await
    }

    /// Connects as [`Self::connect`] does, to a fake Discord at `url`.
    #[cfg(test)]
    pub(crate) async fn connect_at(url: &str, presence: Value) -> Result<(Self, Value)> {
        let limiter = Limiter::new(SEND_LIMIT, SEND_WINDOW);
        let state = json!({"guild_versions": {}});
        Self::connect_to(
            url,
            "token",
            presence,
            state,
            &mut Reconnects::default(),
            limiter,
        )
        .await
    }

    #[cfg(test)]
    async fn connect_to(
        url: &str,
        token: &str,
        presence: Value,
        client_state: Value,
        reconnects: &mut Reconnects,
        limiter: Limiter,
    ) -> Result<(Self, Value)> {
        Self::connect_on(
            None,
            url,
            token,
            presence,
            client_state,
            reconnects,
            limiter,
        )
        .await
    }

    async fn connect_on(
        early: Option<Early>,
        url: &str,
        token: &str,
        presence: Value,
        client_state: Value,
        reconnects: &mut Reconnects,
        limiter: Limiter,
    ) -> Result<(Self, Value)> {
        let bot = crate::botlogin::is_bot(token);
        let ahead = match early {
            Some(early) => early.taken(url, bot).await,
            None => None,
        };
        let opened_ahead = ahead.is_some();
        let mut connection = match ahead {
            Some(opened) => opened?,
            None => Connection::open(url, token).await?,
        };
        // The login and the platform as they are now: a connection opened
        // ahead may be from before they changed. Bot Accounts: a bot
        // identifies with intents, as itself; Emulate Platforms is for a
        // person's session.
        connection.own = reconnects.own.clone();
        connection.limiter = limiter;
        crate::botlogin::raw(token).clone_into(&mut connection.token);
        connection.emulated = if bot { None } else { client::emulated() };
        crate::gateway_stats::connected();
        reconnects.identify(Instant::now())?;
        tracing::info!(
            login = %crate::token::fingerprint(token),
            "identifying with Discord's gateway"
        );
        let identify = if bot {
            crate::botlogin::identify(token, &presence)
        } else {
            json!({
                "token": token,
                "capabilities": CAPABILITIES,
                "properties": client::identify_properties_as(connection.emulated),
                "presence": presence,
                "compress": false,
                "client_state": client_state,
            })
        };
        if let Err(error) = connection.write(IDENTIFY, &identify).await {
            if !opened_ahead {
                return Err(error);
            }
            // The connection opened ahead was gone, which only sending on it
            // told: IDENTIFY didn't go, and goes on another at once.
            tracing::debug!(%error, "the gateway connection opened ahead was gone");
            let Connection {
                own,
                mut limiter,
                token: login,
                emulated,
                ..
            } = connection;
            limiter.sent.clear();
            connection = Connection {
                own,
                limiter,
                token: login,
                emulated,
                ..Connection::open(url, token).await?
            };
            crate::gateway_stats::connected();
            reconnects.identify(Instant::now())?;
            connection.write(IDENTIFY, &identify).await?;
        }
        let lost = connection.losing.subscribe();

        let (commands, commands_received) = mpsc::unbounded_channel();
        let (events_sent, events) = mpsc::unbounded_channel();
        let task = tokio::spawn(connection.run(commands_received, events_sent));
        let mut gateway = Self {
            commands,
            events,
            task,
            lost,
            members_held: HashMap::new(),
            members_late: HashMap::new(),
            members_asked: VecDeque::new(),
            members_nonce: 0,
            bot,
        };
        loop {
            let event = gateway.next().await?;
            if event.event == Event::Ready {
                return Ok((gateway, event.data));
            }
        }
    }

    /// Whether the connection is lost now, while its session waits to
    /// resume.
    pub fn is_lost(&self) -> bool {
        *self.lost.borrow()
    }

    /// What tells as [`Self::is_lost`] changes.
    pub fn losing(&self) -> watch::Receiver<bool> {
        self.lost.clone()
    }

    /// Queues a command, which goes when Discord's send limit allows,
    /// after resuming the session if the connection was lost.
    async fn send(&mut self, op: u64, data: Value) -> Result<()> {
        self.queue(Command::Send, op, data).await
    }

    /// Queues a command as [`Self::send`] or, with [`Command::Later`],
    /// behind those someone may wait for.
    async fn queue(
        &mut self,
        command: fn(u64, Value) -> Command,
        op: u64,
        data: Value,
    ) -> Result<()> {
        // Bot Accounts: only what a bot may send, as a bot sends it.
        if self.bot {
            for (op, data) in crate::botlogin::commands(op, data) {
                if self.commands.send(command(op, data)).is_err() {
                    return Err(self.ended().await);
                }
            }
            return Ok(());
        }
        if self.commands.send(command(op, data)).is_ok() {
            return Ok(());
        }
        Err(self.ended().await)
    }

    /// The error that ended the session, once its task stopped.
    async fn ended(&mut self) -> anyhow::Error {
        while let Some(event) = self.events.recv().await {
            if let Err(error) = event {
                return error;
            }
        }
        anyhow!("the Discord gateway connection stopped")
    }

    /// Asks which of a server's channels, roles, emoji and stickers exist,
    /// with the hashes of those BACKCORD has (see
    /// [`crate::ready::Server::entity_hashes`]), for a partial server whose
    /// deletes Discord couldn't say. DELETED_ENTITY_IDS answers. One goes
    /// for each such server, so they leave room for other commands.
    pub async fn request_deleted_entities(&mut self, hashes: Value) -> Result<()> {
        self.queue(Command::Later, REQUEST_DELETED_ENTITY_IDS, hashes)
            .await
    }

    /// Tells Discord this session's status and activities.
    pub async fn update_presence(&mut self, presence: Value) -> Result<()> {
        self.send(PRESENCE_UPDATE, presence).await
    }

    /// Join a voice channel, or leave voice with `channel_id` set to `None`.
    /// Sending it again in the same channel only changes the mute and deafen
    /// state others see.
    pub async fn update_voice_state(
        &mut self,
        guild_id: Option<&str>,
        channel_id: Option<&str>,
        self_mute: bool,
        self_deaf: bool,
        self_video: bool,
    ) -> Result<()> {
        let mut state = json!({
            "guild_id": guild_id,
            "channel_id": channel_id,
            "self_mute": self_mute,
            "self_deaf": self_deaf,
            "self_video": self_video,
        });
        // The regions nearest, as Discord's client names them: a call this
        // join starts goes to a server in one of them.
        let nearest = crate::voice_regions::nearest();
        if channel_id.is_some() && !nearest.is_empty() {
            state["preferred_regions"] = json!(nearest);
        }
        self.send(VOICE_STATE_UPDATE, state).await
    }

    /// Subscribes to a server while one of its channels is on screen, as the
    /// web client does. Large servers send their messages only to subscribers.
    /// `member_updates` has Discord send GUILD_MEMBER_ADD, GUILD_MEMBER_UPDATE
    /// and GUILD_MEMBER_REMOVE for everyone in it rather than only for this
    /// account and the people it shares a DM with, so who joins, changes and
    /// leaves shows as it happens.
    /// With `channel`, Discord also sends that channel's member list, its
    /// first [`member_list::ROWS`] rows, as GUILD_MEMBER_LIST_UPDATE.
    pub async fn subscribe(&mut self, guild_id: &str, channel: Option<&str>) -> Result<()> {
        self.subscribe_window(guild_id, channel, 0).await
    }

    /// [`Self::subscribe`] with the rows of `channel`'s list at a
    /// [`member_list::window`], as Discord's client asks for others while
    /// its list is scrolled.
    pub async fn subscribe_window(
        &mut self,
        guild_id: &str,
        channel: Option<&str>,
        window: usize,
    ) -> Result<()> {
        let mut subscription = json!({
            "typing": true,
            "activities": true,
            "threads": true,
            "member_updates": true,
        });
        if let Some(channel) = channel {
            subscription["channels"] = json!({channel: member_list::ranges(window)});
        }
        self.send(
            GUILD_SUBSCRIPTIONS_BULK,
            json!({"subscriptions": {guild_id: subscription}}),
        )
        .await
    }

    /// Subscribes to several servers in one command, as [`Self::subscribe`]
    /// does to one: each with its channel's member list where it has one.
    pub async fn subscribe_all(&mut self, guilds: &[(String, Option<String>)]) -> Result<()> {
        if guilds.is_empty() {
            return Ok(());
        }
        let mut subscriptions = serde_json::Map::new();
        for (guild, channel) in guilds {
            let mut subscription = json!({
                "typing": true,
                "activities": true,
                "threads": true,
                "member_updates": true,
            });
            if let Some(channel) = channel {
                subscription["channels"] =
                    json!({channel: [[0, 99], [100, 199], [200, member_list::ROWS - 1]]});
            }
            subscriptions.insert(guild.clone(), subscription);
        }
        self.send(
            GUILD_SUBSCRIPTIONS_BULK,
            json!({"subscriptions": subscriptions}),
        )
        .await
    }

    /// Member Export: subscribes to `channel`'s member list from row
    /// `from`, [`crate::member_harvest::ROWS`] of them, as scrolling down
    /// the list does: the first rows stay asked for. Discord answers with a
    /// GUILD_MEMBER_LIST_UPDATE whose SYNC has them; [`Self::subscribe`]
    /// with the channel asks for the usual rows again.
    pub async fn subscribe_rows(
        &mut self,
        guild_id: &str,
        channel: &str,
        from: usize,
    ) -> Result<()> {
        let rows = crate::member_harvest::ROWS;
        let ranges = if from == 0 {
            json!([[0, rows - 1]])
        } else {
            json!([[0, rows - 1], [from, from + rows - 1]])
        };
        self.send(
            GUILD_SUBSCRIPTIONS_BULK,
            json!({"subscriptions": {guild_id: {
                "typing": true,
                "activities": true,
                "threads": true,
                "member_updates": true,
                "channels": {channel: ranges},
            }}}),
        )
        .await
    }

    /// Starts sharing to the voice channel this account is in, or with no
    /// server, the DM call. Discord answers with STREAM_CREATE and then
    /// STREAM_SERVER_UPDATE.
    pub async fn create_stream(&mut self, guild_id: Option<&str>, channel_id: &str) -> Result<()> {
        self.send(
            STREAM_CREATE,
            json!({
                "type": if guild_id.is_some() { "guild" } else { "call" },
                "guild_id": guild_id,
                "channel_id": channel_id,
                "preferred_region": crate::voice_regions::nearest().first(),
            }),
        )
        .await
    }

    /// Starts watching someone's stream, answered like [`Self::create_stream`].
    pub async fn watch_stream(&mut self, stream_key: &str) -> Result<()> {
        self.send(STREAM_WATCH, json!({"stream_key": stream_key}))
            .await
    }

    /// Ends this account's own stream, or stops watching someone else's.
    pub async fn delete_stream(&mut self, stream_key: &str) -> Result<()> {
        self.send(STREAM_DELETE, json!({"stream_key": stream_key}))
            .await
    }

    pub async fn pause_stream(&mut self, stream_key: &str, paused: bool) -> Result<()> {
        self.send(
            STREAM_SET_PAUSED,
            json!({"stream_key": stream_key, "paused": paused}),
        )
        .await
    }

    /// Asks for these servers' soundboard sounds, which Discord sends as one
    /// SOUNDBOARD_SOUNDS for each.
    pub async fn request_soundboard_sounds(&mut self, guild_ids: &[String]) -> Result<()> {
        self.send(REQUEST_SOUNDBOARD_SOUNDS, json!({"guild_ids": guild_ids}))
            .await
    }

    /// Asks when the session of each of a server's busy voice channels
    /// started, as the web client does when the server opens. Discord
    /// answers with CHANNEL_INFO, and says when one starts or ends with
    /// VOICE_CHANNEL_START_TIME_UPDATE. It asks for the channels' statuses
    /// too, unused, as the web client always asks for both.
    pub async fn request_channel_info(&mut self, guild_id: &str) -> Result<()> {
        self.send(
            REQUEST_CHANNEL_INFO,
            json!({"guild_id": guild_id, "fields": ["status", "voice_start_time"]}),
        )
        .await
    }

    /// Bot Accounts: whether the session is a bot's.
    pub fn bot(&self) -> bool {
        self.bot
    }

    /// Bot Accounts: asks for every member of a server, which takes the
    /// Server Members intent, with their presences when `presences`, which
    /// takes the Presence intent; they arrive as GUILD_MEMBERS_CHUNKs
    /// carrying `nonce`. Whether it was asked: not while Discord holds
    /// member requests for the server back.
    pub async fn request_all_members(
        &mut self,
        guild_id: &str,
        presences: bool,
        nonce: &str,
    ) -> Result<bool> {
        if self.members_held(guild_id) {
            return Ok(false);
        }
        self.send(
            REQUEST_GUILD_MEMBERS,
            json!({
                "guild_id": guild_id,
                "query": "",
                "limit": 0,
                "presences": presences,
                "nonce": nonce,
            }),
        )
        .await?;
        Ok(true)
    }

    /// Whether Discord asked BACKCORD to wait before asking about `guild_id`'s
    /// members again; requests until then aren't sent.
    pub fn members_held(&mut self, guild_id: &str) -> bool {
        let now = Instant::now();
        self.members_held.retain(|_, until| *until > now);
        self.members_held.contains_key(guild_id)
    }

    /// Asks for these members' server profiles, which arrive as GUILD_MEMBERS_CHUNK.
    /// Without a `nonce` nobody waits for them: those Discord holds back or
    /// refuses are asked for once it takes requests again.
    pub async fn request_members(
        &mut self,
        guild_id: &str,
        user_ids: &[String],
        nonce: Option<&str>,
    ) -> Result<()> {
        let held = self.members_held(guild_id);
        let Some(nonce) = nonce else {
            if held && let Some(until) = self.members_held.get(guild_id).copied() {
                self.keep_late(guild_id, user_ids, until);
                return Ok(());
            }
            return self.ask_members(guild_id, user_ids).await;
        };
        if held {
            return Ok(());
        }
        let request = json!({
            "guild_id": [guild_id],
            "user_ids": user_ids,
            "presences": false,
            "nonce": nonce,
        });
        self.send(REQUEST_GUILD_MEMBERS, request).await
    }

    /// Sends a request for members nobody waits on, remembered by its nonce,
    /// which tells it apart if Discord refuses it.
    async fn ask_members(&mut self, guild_id: &str, user_ids: &[String]) -> Result<()> {
        self.members_nonce += 1;
        let nonce = format!("backcord-members-{}", self.members_nonce);
        let request = json!({
            "guild_id": [guild_id],
            "user_ids": user_ids,
            "presences": false,
            "nonce": nonce,
        });
        if self.members_asked.len() >= MOST_ASKED {
            self.members_asked.pop_front();
        }
        self.members_asked.push_back(Asked {
            nonce,
            guild: guild_id.to_owned(),
            users: user_ids.to_vec(),
        });
        self.send(REQUEST_GUILD_MEMBERS, request).await
    }

    /// Keeps members of a server to ask for at `at`, up to [`MOST_LATE`].
    fn keep_late(&mut self, guild_id: &str, user_ids: &[String], at: Instant) {
        let kept: usize = self
            .members_late
            .values()
            .map(|late| late.users.len())
            .sum();
        let mut room = MOST_LATE.saturating_sub(kept);
        let late = self
            .members_late
            .entry(guild_id.to_owned())
            .or_insert_with(|| Late {
                users: Vec::new(),
                at,
            });
        late.at = at;
        for user in user_ids {
            if room == 0 {
                break;
            }
            if !late.users.contains(user) {
                late.users.push(user.clone());
                room -= 1;
            }
        }
    }

    /// Asks for the next members of each server whose wait is over.
    async fn ask_late(&mut self) -> Result<()> {
        let now = Instant::now();
        let due: Vec<String> = self
            .members_late
            .iter()
            .filter(|(_, late)| late.at <= now)
            .map(|(guild, _)| guild.clone())
            .collect();
        for guild in due {
            let Some(mut late) = self.members_late.remove(&guild) else {
                continue;
            };
            let rest = late.users.split_off(late.users.len().min(MEMBERS_TOGETHER));
            if !rest.is_empty() {
                let at = now + LATE_APART;
                self.members_late
                    .insert(guild.clone(), Late { users: rest, at });
            }
            if !late.users.is_empty() {
                self.ask_members(&guild, &late.users).await?;
            }
        }
        Ok(())
    }

    /// Asks for up to `limit` members whose names start with `query`; they arrive as a
    /// GUILD_MEMBERS_CHUNK carrying `nonce`.
    pub async fn search_members(
        &mut self,
        guild_id: &str,
        query: &str,
        limit: u64,
        nonce: &str,
    ) -> Result<()> {
        if self.members_held(guild_id) {
            return Ok(());
        }
        self.send(
            REQUEST_GUILD_MEMBERS,
            json!({
                "guild_id": [guild_id],
                "query": query,
                "limit": limit,
                "presences": false,
                "nonce": nonce,
            }),
        )
        .await
    }

    /// Asks for up to `limit` members of each of `guild_ids` whose names
    /// start with `query`, as Discord's quick switcher looks for people in
    /// every server in common; each server's arrive as a GUILD_MEMBERS_CHUNK
    /// carrying `nonce`.
    pub async fn search_members_in(
        &mut self,
        guild_ids: &[String],
        query: &str,
        limit: u64,
        nonce: &str,
    ) -> Result<()> {
        self.send(
            REQUEST_GUILD_MEMBERS,
            json!({
                "guild_id": guild_ids,
                "query": query,
                "limit": limit,
                "presences": false,
                "nonce": nonce,
            }),
        )
        .await
    }

    /// The next dispatched event; an error ends the session.
    pub async fn next(&mut self) -> Result<Dispatch> {
        let dispatch = loop {
            let due = self.members_late.values().map(|late| late.at).min();
            tokio::select! {
                event = self.events.recv() => match event {
                    Some(event) => break event?,
                    None => return Err(anyhow!("the Discord gateway connection stopped")),
                },
                () = tokio::time::sleep_until(due.unwrap_or_else(Instant::now)), if due.is_some() => {
                    self.ask_late().await?;
                }
            }
        };
        if dispatch.event == Event::RateLimited {
            self.rate_limited(&dispatch.data);
        } else if dispatch.event == Event::GuildMembersChunk
            && let Some(nonce) = dispatch.data["nonce"].as_str()
        {
            self.members_asked.retain(|asked| asked.nonce != nonce);
        }
        Ok(dispatch)
    }

    /// Discord refused a command for being sent too often. Only member
    /// requests are limited this way, per server; BACKCORD holds them back for
    /// as long as Discord asks.
    fn rate_limited(&mut self, data: &Value) {
        let opcode = data["opcode"].as_u64();
        let wait = data["retry_after"].as_f64().unwrap_or(0.0);
        tracing::warn!(
            ?opcode,
            wait,
            "Discord's gateway asked BACKCORD to slow down"
        );
        if opcode != Some(REQUEST_GUILD_MEMBERS) {
            return;
        }
        let Some(guild) = data["meta"]["guild_id"].as_str() else {
            return;
        };
        let wait = crate::limits::sent_seconds(wait, Duration::from_secs(1), MEMBERS_HELD);
        let until = Instant::now() + wait;
        self.members_held.insert(guild.to_owned(), until);
        if let Some(late) = self.members_late.get_mut(guild) {
            late.at = until;
        }
        // The request refused goes again then, if nobody waits on it.
        let refused = data["meta"]["nonce"].as_str().and_then(|nonce| {
            self.members_asked
                .iter()
                .position(|asked| asked.nonce == nonce)
        });
        if let Some(asked) = refused.and_then(|at| self.members_asked.remove(at)) {
            self.keep_late(&asked.guild, &asked.users, until);
        }
    }

    /// Closes the connection, which ends the session.
    pub async fn close(mut self) {
        if self.commands.send(Command::Close).is_ok() {
            let _ = timeout(IO_TIMEOUT, &mut self.task).await;
        }
    }
}

/// Keeps commands under Discord's limit on what a connection sends.
struct Limiter {
    limit: usize,
    window: Duration,
    /// When the commands of the last window went.
    sent: VecDeque<Instant>,
}

impl Limiter {
    fn new(limit: usize, window: Duration) -> Self {
        Self {
            limit,
            window,
            sent: VecDeque::new(),
        }
    }

    /// When the next command may go.
    fn free_at(&mut self, now: Instant) -> Instant {
        self.free_under(self.limit, now)
    }

    /// When fewer than `limit` commands have gone in the last window.
    fn free_under(&mut self, limit: usize, now: Instant) -> Instant {
        while self
            .sent
            .front()
            .is_some_and(|sent| now.duration_since(*sent) >= self.window)
        {
            self.sent.pop_front();
        }
        match self.sent.len().checked_sub(limit) {
            Some(over) => self.sent.get(over).map_or(now, |sent| *sent + self.window),
            None => now,
        }
    }
}

/// One connection to the gateway, and the session it carries on.
struct Connection {
    /// Says whether the connection is lost and its session waits to resume.
    losing: watch::Sender<bool>,
    /// Hears as it drops and resumes.
    own: crate::gateway_stats::Own,
    socket: Socket,
    inflater: Decompressor,
    sequence: Option<u64>,
    interval: Duration,
    next_heartbeat: Instant,
    /// Discord acknowledged the last heartbeat; a connection that stops
    /// answering is dead, and resumes.
    acked: bool,
    token: String,
    /// Bot Accounts: the session is a bot's.
    bot: bool,
    /// The session, and where it resumes, from READY.
    session_id: Option<String>,
    resume_url: Option<String>,
    limiter: Limiter,
    /// The [`Command::Later`]s waiting, oldest first, for the connection
    /// after this one too.
    later: VecDeque<(u64, Value)>,
    /// Presence updates, which Discord allows 5 of in 20 seconds; the
    /// latest waits, replacing any before it, while that's used up.
    presences: Limiter,
    presence: Option<Value>,
    /// Resumes tried since Discord last confirmed one.
    resumes: u32,
    /// The platform Emulate Platforms had the identify say: Discord ties
    /// the session to it, so once another is chosen the session doesn't
    /// resume, and the next connection identifies afresh.
    emulated: Option<client::Emulated>,
    /// What this connection received, in bytes as sent, and how long its
    /// last payload was as JSON: what the startup line says of READY.
    wire: u64,
    json: u64,
}

impl Connection {
    /// Opens a connection to `url` for `token`'s account and waits for
    /// Discord's HELLO. It has no session yet, and sent nothing.
    async fn open(url: &str, token: &str) -> Result<Self> {
        crate::startup::connecting();
        let bot = crate::botlogin::is_bot(token);
        let socket = open(url, bot).await?;
        crate::startup::opened();
        let mut connection = Self {
            losing: watch::Sender::new(false),
            own: crate::gateway_stats::Own::default(),
            socket,
            inflater: Decompressor::default(),
            sequence: None,
            interval: Duration::from_secs(40),
            next_heartbeat: Instant::now(),
            acked: true,
            token: crate::botlogin::raw(token).to_owned(),
            bot,
            session_id: None,
            resume_url: None,
            limiter: Limiter::new(SEND_LIMIT, SEND_WINDOW),
            later: VecDeque::new(),
            presences: Limiter::new(PRESENCE_LIMIT, presence_window()),
            presence: None,
            resumes: 0,
            emulated: None,
            wire: 0,
            json: 0,
        };
        connection.greeted().await?;
        crate::startup::hello();
        Ok(connection)
    }

    /// Whether Discord said nothing since HELLO and didn't close the
    /// connection, as far as this computer has heard; before IDENTIFY it has
    /// nothing else to say.
    fn quiet(&mut self) -> bool {
        use futures_util::FutureExt;
        self.socket.next().now_or_never().is_none()
    }

    /// Carries the session until the gateway closes it or it ends; then
    /// passes on why.
    async fn run(
        mut self,
        mut commands: mpsc::UnboundedReceiver<Command>,
        events: mpsc::UnboundedSender<Result<Dispatch>>,
    ) {
        // A command waiting for the send limit, or for the connection to
        // resume.
        let mut held = None;
        loop {
            let lost = match self.serve(&mut commands, &events, &mut held).await {
                Ok(()) => return,
                Err(error) => error,
            };
            if let Err(error) = self.resume(lost).await {
                let _ = events.send(Err(error));
                return;
            }
        }
    }

    /// Sends commands and heartbeats and passes on events until the gateway
    /// closes the connection, or it's lost.
    async fn serve(
        &mut self,
        commands: &mut mpsc::UnboundedReceiver<Command>,
        events: &mpsc::UnboundedSender<Result<Dispatch>>,
        held: &mut Option<(u64, Value)>,
    ) -> Result<()> {
        let mut network = crate::network::changes();
        // When the heartbeat sent as the network changed must be answered.
        let mut probe: Option<Instant> = None;
        loop {
            let now = Instant::now();
            let free_at = self.limiter.free_at(now);
            let presence_at = self.presences.free_at(now).max(free_at);
            let most_later = self.limiter.limit.saturating_sub(KEPT_FREE).max(1);
            let later_at = self.limiter.free_under(most_later, now);
            tokio::select! {
                () = tokio::time::sleep_until(self.next_heartbeat) => {
                    if !self.acked {
                        bail!("Discord's gateway stopped answering heartbeats");
                    }
                    self.write(HEARTBEAT, &json!(self.sequence)).await?;
                    crate::gateway_stats::beat();
                    self.acked = false;
                    self.next_heartbeat += self.interval;
                }
                // The connection may be gone with the network it was made on,
                // or while the computer slept, without a word: a heartbeat
                // now tells in seconds, rather than the next in due course.
                // Not before READY: it takes a while on a slow network, and
                // the answer waits behind it.
                () = crate::network::changed(&mut network),
                    if probe.is_none() && self.session_id.is_some() =>
                {
                    if self.acked {
                        self.write(HEARTBEAT, &json!(self.sequence)).await?;
                        crate::gateway_stats::beat();
                        self.acked = false;
                        self.next_heartbeat = Instant::now() + self.interval;
                    }
                    probe = Some(Instant::now() + PROBE);
                }
                () = tokio::time::sleep_until(probe.unwrap_or(now)), if probe.is_some() => {
                    if !self.acked {
                        bail!("the network changed, and Discord's gateway didn't answer on it");
                    }
                    probe = None;
                }
                () = tokio::time::sleep_until(free_at), if held.is_some() => {
                    if let Some((op, data)) = held.as_ref() {
                        self.write(*op, data).await?;
                    }
                    *held = None;
                }
                () = tokio::time::sleep_until(later_at),
                    if held.is_none() && !self.later.is_empty() =>
                {
                    if let Some((op, data)) = self.later.pop_front()
                        && let Err(error) = self.write(op, &data).await
                    {
                        // It didn't go: the next connection sends it.
                        self.later.push_front((op, data));
                        return Err(error);
                    }
                }
                () = tokio::time::sleep_until(presence_at), if self.presence.is_some() => {
                    if let Some(presence) = self.presence.take() {
                        self.presences.sent.push_back(Instant::now());
                        if let Err(error) = self.write(PRESENCE_UPDATE, &presence).await {
                            // It didn't go: the next connection sends it.
                            self.presence = Some(presence);
                            return Err(error);
                        }
                    }
                }
                command = commands.recv(), if held.is_none() => match command {
                    Some(Command::Send(PRESENCE_UPDATE, data)) => self.presence = Some(data),
                    Some(Command::Send(op, data)) => {
                        if free_at > Instant::now() {
                            tracing::warn!("holding back a gateway command to stay under Discord's limit");
                        }
                        *held = Some((op, data));
                    }
                    Some(Command::Later(op, data)) => self.later.push_back((op, data)),
                    Some(Command::Close) | None => {
                        let _ = timeout(IO_TIMEOUT, self.socket.close(None)).await;
                        return Ok(());
                    }
                },
                message = self.receive() => {
                    let message = message?;
                    let dispatch = self.handle(message).await?;
                    // Answered, the connection works. Anything else may have
                    // waited here since before the computer slept: it only
                    // gives the answer a while longer.
                    probe = probe
                        .filter(|_| !self.acked)
                        .map(|_| Instant::now() + PROBE);
                    if let Some(dispatch) = dispatch {
                        let _ = events.send(Ok(dispatch));
                    }
                }
            }
        }
    }

    /// Acts on a message from the gateway, returning it if it's an event.
    async fn handle(&mut self, mut message: Value) -> Result<Option<Dispatch>> {
        if let Some(sequence) = message["s"].as_u64() {
            self.sequence = Some(sequence);
        }
        if let Some(op) = message["op"].as_u64() {
            let name = match message["t"].as_str() {
                Some(name) if op == DISPATCH => name.to_owned(),
                _ => crate::devtools::gateway_op(op),
            };
            crate::devtools::message(
                crate::devtools::Source::Gateway,
                name,
                message["s"].as_u64(),
                Some(op),
                self.json as usize,
                message.get("d"),
            );
        }
        match message["op"].as_u64() {
            Some(DISPATCH) => {
                let event = Event::parse(message["t"].as_str().unwrap_or_default());
                let data = message.get_mut("d").map(Value::take).unwrap_or(Value::Null);
                match event {
                    Event::Ready => {
                        crate::startup::ready(self.wire, self.json);
                        crate::devtools::ready(&data);
                        if let Some(token) = crate::ready::auth_token(&data) {
                            token.clone_into(&mut self.token);
                        }
                        self.session_id = data["session_id"].as_str().map(str::to_owned);
                        crate::devtools::event(
                            crate::devtools::Kind::Network,
                            "gateway_ready",
                            "Gateway",
                            &[
                                ("session_id", self.session_id.clone().unwrap_or_default()),
                                (
                                    "guilds",
                                    data["guilds"].as_array().map_or(0, Vec::len).to_string(),
                                ),
                                ("bytes", self.json.to_string()),
                            ],
                        );
                        self.resume_url = data["resume_gateway_url"]
                            .as_str()
                            .filter(|url| secure(url))
                            .map(str::to_owned);
                    }
                    Event::Resumed => {
                        tracing::info!("resumed the Discord gateway session");
                        crate::devtools::event(
                            crate::devtools::Kind::Network,
                            "gateway_resumed",
                            "Gateway",
                            &[("tries", (self.resumes + 1).to_string())],
                        );
                        self.resumes = 0;
                        self.losing.send_replace(false);
                        self.own.resumed();
                    }
                    Event::Other(ref name) => crate::changes::event_with(name, &data),
                    _ => {}
                }
                return Ok(Some(Dispatch { event, data }));
            }
            Some(HEARTBEAT) => self.write(HEARTBEAT, &json!(self.sequence)).await?,
            Some(HEARTBEAT_ACK) => {
                self.acked = true;
                crate::gateway_stats::acked();
            }
            Some(RECONNECT) => bail!("Discord asked the gateway to reconnect"),
            // `d` says whether the session may resume.
            Some(INVALID_SESSION) if message["d"] == true => {
                bail!("Discord asked the gateway to resume")
            }
            Some(INVALID_SESSION) => {
                self.session_id = None;
                return Err(Invalidated.into());
            }
            Some(HELLO) | None => {}
            Some(op) => crate::changes::opcode(op),
        }
        Ok(None)
    }

    /// Sends a command on this connection, counting it against the send
    /// limit unless it's a heartbeat.
    async fn write(&mut self, op: u64, data: &Value) -> Result<()> {
        if op != HEARTBEAT {
            self.limiter.sent.push_back(Instant::now());
        }
        let payload = json!({"op": op, "d": data}).to_string();
        if op != HEARTBEAT {
            tracing::info!(
                op,
                name = crate::devtools::gateway_op(op),
                bytes = payload.len(),
                "sending to Discord's gateway"
            );
        }
        crate::devtools::message(
            crate::devtools::Source::GatewayOut,
            crate::devtools::gateway_op(op),
            None,
            Some(op),
            payload.len(),
            Some(data),
        );
        timeout(IO_TIMEOUT, self.socket.send(Message::text(payload)))
            .await
            .context("Discord's gateway stopped taking commands")?
            .context("could not send to Discord's gateway")
    }

    /// Reads HELLO and sets the heartbeat from it.
    async fn greeted(&mut self) -> Result<()> {
        let hello = timeout(IO_TIMEOUT, self.receive())
            .await
            .context("Discord's gateway didn't greet")??;
        if hello["op"] != HELLO {
            bail!("Discord's gateway didn't greet as expected");
        }
        let interval = hello["d"]["heartbeat_interval"]
            .as_u64()
            .context("Discord's gateway sent no heartbeat interval")?;
        self.interval = crate::limits::sent_seconds(
            interval as f64 / 1000.0,
            Duration::from_millis(100),
            Duration::from_secs(300),
        );
        // Discord asks for the first heartbeat after a random part of the interval.
        self.next_heartbeat = Instant::now() + self.interval.mul_f64(rand::random::<f64>());
        self.acked = true;
        Ok(())
    }

    /// Connects again and resumes the session after the connection was
    /// `lost`; Discord then replays what was missed, ending with RESUMED.
    /// Passes on `lost` when the session can't resume.
    async fn resume(&mut self, lost: anyhow::Error) -> Result<()> {
        self.own.dropped(&lost);
        // A bot's session never said a platform, so none can have changed.
        let said = if self.bot {
            client::emulated()
        } else {
            self.emulated
        };
        let resumable = resumable(&lost, said);
        let (Some(session_id), Some(resume_url), true) =
            (self.session_id.clone(), self.resume_url.clone(), resumable)
        else {
            return Err(lost);
        };
        tracing::info!(error = %lost, "resuming the Discord gateway session");
        crate::devtools::event(
            crate::devtools::Kind::Network,
            "reconnect_attempt",
            "Gateway",
            &[("reason", format!("{lost:#}"))],
        );
        let url = format!("{}{QUERY}", resume_url.trim_end_matches('/'));
        let mut network = crate::network::changes();
        self.losing.send_replace(true);
        let gives_up = Instant::now() + RESUME_LONGEST;
        loop {
            // Without a network no try can reach Discord: none is spent.
            while crate::network::reach() == crate::network::Reach::None
                && Instant::now() < gives_up
            {
                let look = (Instant::now() + Duration::from_secs(2)).min(gives_up);
                tokio::select! {
                    () = tokio::time::sleep_until(look) => {}
                    () = crate::network::changed(&mut network) => {}
                }
            }
            if self.resumes >= RESUME_TRIES || Instant::now() >= gives_up {
                return Err(lost.context("could not resume the gateway session"));
            }
            // A resume that didn't hold waits longer before the next.
            if self.resumes > 0 {
                let wait = RESUME_WAIT * 2u32.pow(self.resumes)
                    + rand::random_range(Duration::ZERO..RESUME_WAIT);
                tokio::select! {
                    () = tokio::time::sleep(wait) => {}
                    // A network found, or Reconnect: at once, but for a moment
                    // for its names to resolve.
                    () = crate::network::changed(&mut network) => {
                        self.resumes = 1;
                        let soon = Duration::from_millis(rand::random_range(300..1_000));
                        tokio::time::sleep(soon).await;
                    }
                }
            }
            self.resumes += 1;
            network.mark_unchanged();
            tokio::select! {
                resumed = self.reconnect(&url, &session_id) => match resumed {
                    Ok(()) => return Ok(()),
                    Err(error) => tracing::warn!(%error, "could not resume the gateway session"),
                },
                // A try begun on the network of before would wait out its
                // whole time on it, and count: the next goes on the new one.
                () = async {
                    crate::network::changed(&mut network).await;
                    tokio::time::sleep(OLD_NETWORK).await;
                } => {
                    tracing::info!("the network changed, trying again to resume the gateway session");
                    self.resumes = 0;
                }
            }
        }
    }

    async fn reconnect(&mut self, url: &str, session_id: &str) -> Result<()> {
        // Dropping the old connection without a close frame keeps the
        // session; a normal close would end it.
        self.socket = open(url, self.bot).await?;
        self.inflater = Decompressor::default();
        self.limiter.sent.clear();
        self.greeted().await?;
        crate::gateway_stats::connected();
        tracing::info!(
            login = %crate::token::fingerprint(&self.token),
            seq = ?self.sequence,
            "resuming with Discord's gateway"
        );
        let resume = json!({
            "token": self.token,
            "session_id": session_id,
            "seq": self.sequence,
        });
        self.write(RESUME, &resume).await
    }

    async fn receive(&mut self) -> Result<Value> {
        loop {
            let message = self
                .socket
                .next()
                .await
                .ok_or_else(|| anyhow!("Discord closed the gateway"))?
                .context("lost the connection to Discord's gateway")?;
            match message {
                Message::Text(text) => {
                    self.wire += text.len() as u64;
                    self.json = text.len() as u64;
                    return serde_json::from_str(&text)
                        .inspect_err(|error| unreadable(error, text.as_bytes()))
                        .context("could not understand Discord's gateway");
                }
                Message::Binary(data) => {
                    self.wire += data.len() as u64;
                    crate::data_use::came(data.len() as u64);
                    if let Some(payload) = self.inflater.push(&data)? {
                        self.json = self.inflater.last as u64;
                        return Ok(payload);
                    }
                }
                Message::Close(frame) => {
                    let (code, reason) = frame
                        .map(|frame| (frame.code, frame.reason.to_string()))
                        .unwrap_or((CloseCode::Status, String::new()));
                    tracing::warn!(
                        code = u16::from(code),
                        %reason,
                        login = %crate::token::fingerprint(&self.token),
                        "Discord's gateway closed the connection"
                    );
                    return Err(Closed {
                        code: u16::from(code),
                        reason,
                    }
                    .into());
                }
                _ => {}
            }
        }
    }
}

/// Logs a gateway payload BACKCORD couldn't read: how long it was and how
/// it starts and ends, cut before any login it may carry.
fn unreadable(error: &serde_json::Error, payload: &[u8]) {
    crate::changes::unreadable("gateway");
    let text = String::from_utf8_lossy(payload);
    let safe = text.find("token").map_or(&*text, |at| &text[..at]);
    let start: String = safe.chars().take(300).collect();
    let shown = safe.chars().count().saturating_sub(200);
    let end: String = safe.chars().skip(shown).collect();
    tracing::warn!(
        %error,
        bytes = payload.len(),
        cut_at_login = safe.len() < text.len(),
        %start,
        %end,
        "a gateway payload BACKCORD couldn't read"
    );
}

/// The gateway's zstd-stream compression, as Discord's desktop client asks
/// for it: one zstd stream through the whole connection, flushed after each
/// payload, so each message decompresses to the rest of a payload. A
/// payload is whole once it reads as JSON; one that stops short waits for
/// the next message. zstd decompresses faster than zlib and Discord's
/// payloads come smaller.
struct Decompressor {
    zstd: zstd_safe::DCtx<'static>,
    decompressed: Vec<u8>,
    /// How long the last payload was, decompressed.
    last: usize,
}

/// The most one payload may decompress to. READY is the largest, a few MiB
/// on an account in many servers.
const MAX_PAYLOAD: usize = 256 << 20;
/// Buffers larger than this go after the payload that needed them, rather
/// than staying for the connection's life.
const KEPT_BUFFER: usize = 256 << 10;

impl Default for Decompressor {
    fn default() -> Self {
        Self {
            zstd: zstd_safe::DCtx::create(),
            decompressed: Vec::new(),
            last: 0,
        }
    }
}

/// How much more to make room for as a message of `message` bytes decompresses
/// after `held` bytes of its payload, under [`MAX_PAYLOAD`]: never past it.
fn room(message: usize, held: usize) -> usize {
    message
        .saturating_mul(8)
        .max(16 << 10)
        .min(MAX_PAYLOAD - held)
}

impl Decompressor {
    /// Takes the next message, returning the payload it completes.
    fn push(&mut self, data: &[u8]) -> Result<Option<Value>> {
        let mut input = zstd_safe::InBuffer::around(data);
        loop {
            let out = &mut self.decompressed;
            if out.len() == out.capacity() {
                if out.len() >= MAX_PAYLOAD {
                    self.decompressed = Vec::new();
                    bail!("Discord's gateway sent too much at once");
                }
                out.reserve(room(data.len(), out.len()));
            }
            let at = out.len();
            let mut output = zstd_safe::OutBuffer::around_pos(out, at);
            let result = self.zstd.decompress_stream(&mut output, &mut input);
            let full = output.pos() == output.capacity();
            if let Err(code) = result {
                self.decompressed = Vec::new();
                bail!(
                    "could not decompress what Discord's gateway sent: {}",
                    zstd_safe::get_error_name(code)
                );
            }
            // Done once the input is used up and zstd had room to spare,
            // so nothing it holds is still to come out.
            if input.pos() == data.len() && !full {
                break;
            }
        }
        // A payload is an object: one cut short ends elsewhere, and isn't
        // read again and again as each message of a large one comes.
        if self.decompressed.trim_ascii_end().last() != Some(&b'}') {
            return Ok(None);
        }
        let payload = match serde_json::from_slice(&self.decompressed) {
            Ok(payload) => payload,
            // A payload that goes on in the next message.
            Err(error) if error.is_eof() => return Ok(None),
            Err(error) => {
                unreadable(&error, &self.decompressed);
                self.decompressed.clear();
                return Err(error).context("could not understand Discord's gateway");
            }
        };
        self.last = self.decompressed.len();
        self.decompressed.clear();
        if self.decompressed.capacity() > KEPT_BUFFER {
            self.decompressed = Vec::new();
        }
        Ok(Some(payload))
    }
}

/// Whether a gateway address keeps the token it's sent private: TLS, or a
/// test server on this machine.
fn secure(url: &str) -> bool {
    let Ok(url) = url::Url::parse(url) else {
        return false;
    };
    match url.scheme() {
        "wss" => true,
        "ws" => match url.host() {
            Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
            Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
            Some(url::Host::Domain(domain)) => domain == "localhost",
            None => false,
        },
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;
    use tokio::net::TcpStream;
    use tokio_tungstenite::WebSocketStream;
    use tokio_tungstenite::tungstenite::protocol::CloseFrame;

    /// Discord's gateway, played in the test.
    struct Discord {
        listener: TcpListener,
        url: String,
    }

    impl Discord {
        async fn new() -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("ws://{}", listener.local_addr().unwrap());
            Self { listener, url }
        }

        /// Takes the next connection, greeting it with a heartbeat interval.
        async fn accept(&self, interval: Duration) -> Peer {
            let (stream, _) = self.listener.accept().await.unwrap();
            let socket = tokio_tungstenite::accept_async(stream).await.unwrap();
            let mut peer = Peer {
                socket,
                sequence: 0,
                heartbeats: 0,
            };
            let interval = u64::try_from(interval.as_millis()).unwrap();
            peer.send(json!({"op": HELLO, "d": {"heartbeat_interval": interval}}))
                .await;
            peer
        }

        /// A session that's READY, with the connection Discord holds.
        async fn session(&self, interval: Duration, limiter: Limiter) -> (Gateway, Peer) {
            let mut reconnects = Reconnects::default();
            let (connected, peer) = tokio::join!(
                Gateway::connect_to(
                    &self.url,
                    "token",
                    json!({}),
                    json!({}),
                    &mut reconnects,
                    limiter
                ),
                async {
                    let mut peer = self.accept(interval).await;
                    assert_eq!(peer.command().await["op"], IDENTIFY);
                    let ready = json!({"session_id": "session", "resume_gateway_url": self.url});
                    peer.dispatch("READY", ready).await;
                    peer
                },
            );
            let (gateway, ready) = connected.unwrap();
            assert_eq!(ready["session_id"], "session");
            (gateway, peer)
        }
    }

    /// Connects on `early`, and what the connection after it, if one is
    /// opened, or `first` heard: whose IDENTIFY it was.
    async fn identified_on(discord: &Discord, early: Early, first: Option<Peer>) -> (usize, Peer) {
        let mut reconnects = Reconnects::default();
        let (connected, (sockets, peer)) = tokio::join!(
            Gateway::connect_on(
                Some(early),
                &discord.url,
                "token",
                json!({}),
                json!({}),
                &mut reconnects,
                limiter()
            ),
            async {
                let (sockets, mut peer) = match first {
                    Some(peer) => (0, peer),
                    None => (1, discord.accept(SLOW_HEARTBEAT).await),
                };
                assert_eq!(peer.command().await["op"], IDENTIFY);
                let ready = json!({"session_id": "session", "resume_gateway_url": discord.url});
                peer.dispatch("READY", ready).await;
                (sockets, peer)
            },
        );
        let (_gateway, ready) = connected.unwrap();
        assert_eq!(ready["session_id"], "session");
        assert_eq!(reconnects.identifies.len(), 1, "one IDENTIFY counted");
        (sockets, peer)
    }

    /// The longest interval BACKCORD takes: its first heartbeat, a random part
    /// of it, isn't due while a test runs.
    const NO_HEARTBEAT: Duration = Duration::from_secs(300);

    #[tokio::test]
    async fn a_connection_opened_ahead_takes_the_identify() {
        let discord = Discord::new().await;
        let early = Early::open_to(discord.url.clone(), "token");
        let mut peer = discord.accept(NO_HEARTBEAT).await;
        let sent = timeout(Duration::from_millis(30), peer.socket.next()).await;
        assert!(sent.is_err(), "nothing goes before the account is read");
        let (sockets, _peer) = identified_on(&discord, early, Some(peer)).await;
        assert_eq!(sockets, 0);
        let other = timeout(Duration::from_millis(30), discord.listener.accept()).await;
        assert!(other.is_err(), "one connection a try");

        // Still opening when it's needed, it's waited for.
        let early = Early::open_to(discord.url.clone(), "token");
        let (connected, _peer) = tokio::join!(early.taken(&discord.url, false), async {
            tokio::time::sleep(Duration::from_millis(30)).await;
            discord.accept(NO_HEARTBEAT).await
        });
        let connection = connected.expect("it fits").unwrap();
        // Its heartbeats count from HELLO.
        assert_eq!(connection.interval, NO_HEARTBEAT);
        assert!(connection.next_heartbeat <= Instant::now() + NO_HEARTBEAT);
    }

    #[tokio::test]
    async fn a_connection_opened_ahead_no_longer_good_is_opened_again() {
        let discord = Discord::new().await;
        let moment = Duration::from_millis(50);
        // Greeted, then taken only after `moment`.
        let greeted = async |interval| {
            let early = Early::open_to(discord.url.clone(), "token");
            let peer = discord.accept(interval).await;
            tokio::time::sleep(moment).await;
            assert!(early.task.is_finished());
            (early, peer)
        };

        // Discord closed it meanwhile.
        let (early, mut old) = greeted(NO_HEARTBEAT).await;
        old.close(4000).await;
        tokio::time::sleep(moment).await;
        assert_eq!(identified_on(&discord, early, None).await.0, 1);

        // It was reset without a word.
        let (early, old) = greeted(NO_HEARTBEAT).await;
        drop(old);
        tokio::time::sleep(moment).await;
        assert_eq!(identified_on(&discord, early, None).await.0, 1);

        // Its first heartbeat is due: at the latest 100 ms after HELLO.
        let (early, _old) = greeted(Duration::from_millis(100)).await;
        tokio::time::sleep(moment * 2).await;
        assert_eq!(identified_on(&discord, early, None).await.0, 1);

        // BACKCORD says it's another version since.
        let (mut early, _old) = greeted(NO_HEARTBEAT).await;
        early.agent = "an older version".into();
        assert_eq!(identified_on(&discord, early, None).await.0, 1);

        // The network changed under it.
        let (early, _old) = greeted(NO_HEARTBEAT).await;
        crate::network::nudge();
        assert_eq!(identified_on(&discord, early, None).await.0, 1);

        // It failed before it was needed.
        let early = Early::open_to(discord.url.clone(), "token");
        drop(discord.listener.accept().await.unwrap());
        while !early.task.is_finished() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(identified_on(&discord, early, None).await.0, 1);

        // Failing while it's waited for is the try's own failure.
        let early = Early::open_to(discord.url.clone(), "token");
        let (failed, ()) = tokio::join!(early.taken(&discord.url, false), async {
            drop(discord.listener.accept().await.unwrap());
        });
        assert!(failed.expect("the try's own").is_err());

        // Unused, it closes.
        let (early, mut old) = greeted(NO_HEARTBEAT).await;
        drop(early);
        let closed = timeout(Duration::from_secs(5), old.socket.next()).await;
        assert!(!matches!(closed.unwrap(), Some(Ok(_))));
    }

    /// From the start of reading the saved account to IDENTIFY: connecting
    /// after it, as before, and beside it. The account's reading and the way
    /// to Discord are made up, so it shows what overlaps, not real times.
    #[tokio::test]
    #[ignore = "measures connecting beside the saved account; run it by name with --ignored --nocapture"]
    async fn early_connection_cost() {
        const ROUNDS: usize = 9;
        const WAY: Duration = Duration::from_millis(40);
        println!("to IDENTIFY, median of {ROUNDS}, a way of {WAY:?} to the gateway:");
        for read in [20, 60, 200].map(Duration::from_millis) {
            let mut medians = [Duration::ZERO; 2];
            for (ahead, median) in [false, true].into_iter().zip(&mut medians) {
                let mut times = Vec::new();
                for _ in 0..ROUNDS {
                    let discord = Discord::new().await;
                    let started = Instant::now();
                    let client = async {
                        let early = ahead.then(|| Early::open_to(discord.url.clone(), "token"));
                        tokio::time::sleep(read).await;
                        let mut reconnects = Reconnects::default();
                        Gateway::connect_on(
                            early,
                            &discord.url,
                            "token",
                            json!({}),
                            json!({}),
                            &mut reconnects,
                            limiter(),
                        )
                        .await
                        .unwrap()
                    };
                    let server = async {
                        loop {
                            let (stream, _) = discord.listener.accept().await.unwrap();
                            tokio::time::sleep(WAY).await;
                            let Ok(mut socket) = tokio_tungstenite::accept_async(stream).await
                            else {
                                continue;
                            };
                            let hello = json!({"op": HELLO, "d": {"heartbeat_interval": 300_000}});
                            // BACKCORD drops one opened ahead that's no longer
                            // good, such as by its random first heartbeat, and
                            // opens another.
                            if socket.send(Message::text(hello.to_string())).await.is_err() {
                                continue;
                            }
                            let Some(Ok(Message::Text(text))) = socket.next().await else {
                                continue;
                            };
                            let command: Value = serde_json::from_str(&text).unwrap();
                            assert_eq!(command["op"], IDENTIFY);
                            let took = started.elapsed();
                            let mut peer = Peer {
                                socket,
                                sequence: 0,
                                heartbeats: 0,
                            };
                            peer.dispatch("READY", json!({"session_id": "session"}))
                                .await;
                            break (took, peer);
                        }
                    };
                    let (_gateway, (took, _peer)) = tokio::join!(client, server);
                    times.push(took);
                }
                times.sort_unstable();
                *median = times[ROUNDS / 2];
            }
            let [after, beside] = medians;
            println!("  account read in {read:?}: after it {after:?}, beside it {beside:?}");
        }
    }

    #[tokio::test]
    async fn dispatch_moves_the_payload_without_copying_it() {
        let discord = Discord::new().await;
        let (socket, _peer) =
            tokio::join!(open(&discord.url, false), discord.accept(SLOW_HEARTBEAT));
        let mut connection = Connection {
            losing: watch::Sender::new(false),
            socket: socket.unwrap(),
            inflater: Decompressor::default(),
            sequence: None,
            interval: SLOW_HEARTBEAT,
            next_heartbeat: Instant::now(),
            acked: true,
            token: "token".into(),
            session_id: None,
            resume_url: None,
            limiter: limiter(),
            later: VecDeque::new(),
            presences: Limiter::new(PRESENCE_LIMIT, presence_window()),
            presence: None,
            resumes: 0,
            emulated: None,
            bot: false,
            wire: 0,
            json: 0,
            own: crate::gateway_stats::Own::default(),
        };
        let message = json!({
            "op": DISPATCH,
            "s": 2,
            "t": "READY_SUPPLEMENTAL",
            "d": { "large": "x".repeat(1024 * 1024) },
        });
        let address = message["d"]["large"].as_str().unwrap().as_ptr();
        let dispatch = connection.handle(message).await.unwrap().unwrap();
        assert_eq!(dispatch.data["large"].as_str().unwrap().as_ptr(), address);
        assert_eq!(connection.sequence, Some(2));
    }

    /// One connection, from Discord's side.
    struct Peer {
        socket: WebSocketStream<TcpStream>,
        sequence: u64,
        /// Heartbeats received and acknowledged.
        heartbeats: usize,
    }

    impl Peer {
        async fn send(&mut self, message: Value) {
            self.socket
                .send(Message::text(message.to_string()))
                .await
                .unwrap();
        }

        async fn dispatch(&mut self, name: &str, data: Value) {
            self.sequence += 1;
            let message = json!({"op": DISPATCH, "s": self.sequence, "t": name, "d": data});
            self.send(message).await;
        }

        async fn close(&mut self, code: u16) {
            let frame = CloseFrame {
                code: CloseCode::from(code),
                reason: "test".into(),
            };
            self.socket.close(Some(frame)).await.unwrap();
        }

        /// The next command other than a heartbeat; heartbeats are
        /// acknowledged and counted.
        async fn command(&mut self) -> Value {
            loop {
                let message = timeout(Duration::from_secs(5), self.socket.next())
                    .await
                    .expect("BACKCORD sent nothing")
                    .expect("BACKCORD closed the connection")
                    .unwrap();
                let Message::Text(text) = message else {
                    continue;
                };
                let command: Value = serde_json::from_str(&text).unwrap();
                if command["op"] != HEARTBEAT {
                    return command;
                }
                self.heartbeats += 1;
                self.send(json!({"op": HEARTBEAT_ACK})).await;
            }
        }
    }

    const SLOW_HEARTBEAT: Duration = Duration::from_secs(40);

    fn limiter() -> Limiter {
        Limiter::new(SEND_LIMIT, SEND_WINDOW)
    }

    async fn next(gateway: &mut Gateway) -> Result<Dispatch> {
        timeout(Duration::from_secs(5), gateway.next())
            .await
            .expect("no event came")
    }

    #[tokio::test]
    async fn a_network_change_checks_the_connection_at_once() {
        let discord = Discord::new().await;
        let (mut gateway, mut peer) = discord.session(SLOW_HEARTBEAT, limiter()).await;
        // Discord still answers: the session goes on where it is.
        crate::network::nudge();
        let beats = peer.heartbeats;
        gateway.subscribe("guild", None).await.unwrap();
        assert_eq!(peer.command().await["op"], GUILD_SUBSCRIPTIONS_BULK);
        tokio::time::sleep(PROBE / 3).await;
        gateway.subscribe("guild", None).await.unwrap();
        assert_eq!(peer.command().await["op"], GUILD_SUBSCRIPTIONS_BULK);
        assert_eq!(peer.heartbeats, beats + 1, "one heartbeat, at once");
        tokio::time::sleep(PROBE * 2).await;

        // It no longer does, though nothing closed the connection: the
        // session resumes on another.
        crate::network::nudge();
        let mut next = discord.accept(SLOW_HEARTBEAT).await;
        assert_eq!(next.command().await["op"], RESUME);
        drop(peer);
    }

    /// READY comes slowly, as on a poor network, while the network changes:
    /// the connection isn't taken for lost, which would identify again.
    #[tokio::test]
    async fn a_network_change_waits_for_ready() {
        let discord = Discord::new().await;
        let mut reconnects = Reconnects::default();
        let (connected, _peer) = tokio::join!(
            Gateway::connect_to(
                &discord.url,
                "token",
                json!({}),
                json!({}),
                &mut reconnects,
                limiter()
            ),
            async {
                let mut peer = discord.accept(SLOW_HEARTBEAT).await;
                assert_eq!(peer.command().await["op"], IDENTIFY);
                crate::network::nudge();
                tokio::time::sleep(PROBE * 2).await;
                peer.dispatch("READY", json!({"session_id": "session"}))
                    .await;
                peer
            },
        );
        assert_eq!(connected.unwrap().1["session_id"], "session");
        assert_eq!(reconnects.identifies.len(), 1);
    }

    #[tokio::test]
    async fn resumes_a_lost_connection_where_it_left_off() {
        let discord = Discord::new().await;
        let (mut gateway, mut peer) = discord.session(SLOW_HEARTBEAT, limiter()).await;
        peer.dispatch("MESSAGE_CREATE", json!({"id": "1"})).await;
        assert_eq!(
            next(&mut gateway).await.unwrap().event,
            Event::MessageCreate
        );

        // The connection drops without a close frame.
        drop(peer);
        let mut peer = discord.accept(SLOW_HEARTBEAT).await;
        let resume = peer.command().await;
        assert_eq!(resume["op"], RESUME);
        assert_eq!(resume["d"]["session_id"], "session");
        assert_eq!(resume["d"]["seq"], 2, "READY, then the message");
        assert!(gateway.is_lost(), "until Discord says it resumed");
        peer.sequence = 2;
        peer.dispatch("MESSAGE_CREATE", json!({"id": "2"})).await;
        peer.dispatch("RESUMED", json!({})).await;
        let missed = next(&mut gateway).await.unwrap();
        assert_eq!(missed.data["id"], "2");
        assert_eq!(next(&mut gateway).await.unwrap().event, Event::Resumed);
        assert!(!gateway.is_lost());

        // Commands go on the new connection.
        gateway.subscribe("guild", None).await.unwrap();
        assert_eq!(peer.command().await["op"], GUILD_SUBSCRIPTIONS_BULK);

        // Discord's RECONNECT resumes too.
        peer.send(json!({"op": RECONNECT})).await;
        let mut peer = discord.accept(SLOW_HEARTBEAT).await;
        assert_eq!(peer.command().await["op"], RESUME);
    }

    /// Several servers subscribed to again go in one command, each with
    /// its member list where it has one, not one command each.
    #[tokio::test]
    async fn subscribes_to_several_servers_in_one_command() {
        let discord = Discord::new().await;
        let (mut gateway, mut peer) = discord.session(SLOW_HEARTBEAT, limiter()).await;
        let guilds = [
            ("1".to_owned(), None),
            ("2".to_owned(), Some("20".to_owned())),
            ("3".to_owned(), None),
        ];
        gateway.subscribe_all(&guilds).await.unwrap();
        let sent = peer.command().await;
        assert_eq!(sent["op"], GUILD_SUBSCRIPTIONS_BULK);
        let subscriptions = sent["d"]["subscriptions"].as_object().unwrap();
        assert_eq!(subscriptions.len(), 3);
        assert_eq!(subscriptions["1"]["member_updates"], true);
        assert!(subscriptions["1"].get("channels").is_none());
        assert_eq!(subscriptions["2"]["channels"]["20"][0], json!([0, 99]));
    }

    #[tokio::test]
    async fn resumes_or_ends_an_invalid_session_as_discord_says() {
        let discord = Discord::new().await;
        let (mut gateway, mut peer) = discord.session(SLOW_HEARTBEAT, limiter()).await;
        peer.send(json!({"op": INVALID_SESSION, "d": true})).await;
        let mut peer = discord.accept(SLOW_HEARTBEAT).await;
        assert_eq!(peer.command().await["op"], RESUME);

        // Discord won't resume it: the session ends, to identify again.
        peer.send(json!({"op": INVALID_SESSION, "d": false})).await;
        let error = next(&mut gateway).await.err().unwrap();
        assert!(error.downcast_ref::<Invalidated>().is_some(), "{error:#}");
        // Later commands say why.
        let error = gateway.subscribe("guild", None).await.unwrap_err();
        assert!(error.to_string().contains("stopped"), "{error:#}");
    }

    #[test]
    fn another_emulated_platform_identifies_again_instead_of_resuming() {
        let lost = anyhow!("the connection dropped");
        let now = client::emulated();
        assert!(resumable(&lost, now));
        let other = if now == Some(client::Emulated::Android) {
            Some(client::Emulated::Ios)
        } else {
            Some(client::Emulated::Android)
        };
        assert!(
            !resumable(&lost, other),
            "the session said another platform"
        );
        assert!(!resumable(&Invalidated.into(), now));
    }

    #[test]
    fn close_codes_resume_identify_again_or_end() {
        let closed = |code| Closed {
            code,
            reason: String::new(),
        };
        for code in [1000, 1001, 1006, 4000, 4001, 4002, 4003, 4005, 4008] {
            assert!(!closed(code).ends_session(), "{code} resumes");
        }
        for code in [4007, 4009] {
            assert!(closed(code).ends_session(), "{code} identifies again");
            assert!(!closed(code).is_final(), "{code} identifies again");
        }
        for code in [4004, 4010, 4011, 4012, 4013, 4014] {
            assert!(closed(code).is_final(), "{code} stops");
            assert_eq!(
                closed(code).refuses_login(),
                code == 4004,
                "{code} says something of the login"
            );
        }
    }

    #[tokio::test]
    async fn close_codes_reach_the_session_when_it_cant_resume() {
        let discord = Discord::new().await;

        // A close that resumes.
        let (mut gateway, mut peer) = discord.session(SLOW_HEARTBEAT, limiter()).await;
        peer.close(4000).await;
        let mut peer = discord.accept(SLOW_HEARTBEAT).await;
        assert_eq!(peer.command().await["op"], RESUME);

        // A timed out session identifies again.
        peer.close(4009).await;
        let error = next(&mut gateway).await.err().unwrap();
        let closed = error.downcast_ref::<Closed>().expect("closed");
        assert_eq!(closed.code, 4009);
        assert!(!closed.is_final());

        // A refused login stops.
        let (mut gateway, mut peer) = discord.session(SLOW_HEARTBEAT, limiter()).await;
        peer.close(4004).await;
        let error = next(&mut gateway).await.err().unwrap();
        assert!(error.downcast_ref::<Closed>().is_some_and(Closed::is_final));
    }

    /// A resume begun before the network came back waited out its whole time
    /// on the old one before the next try.
    #[tokio::test]
    async fn a_resume_stuck_on_the_old_network_goes_again_on_the_new() {
        let discord = Discord::new().await;
        let (gateway, peer) = discord.session(SLOW_HEARTBEAT, limiter()).await;
        drop(peer);
        // Takes the connection and says nothing, as a dead network does.
        let (_silent, _) = discord.listener.accept().await.unwrap();
        crate::network::nudge();
        let mut peer = timeout(IO_TIMEOUT / 2, discord.accept(SLOW_HEARTBEAT))
            .await
            .expect("it waits on the old network");
        assert_eq!(peer.command().await["op"], RESUME);
        drop(gateway);
    }

    #[tokio::test]
    async fn a_session_that_cant_resume_ends_after_a_few_tries() {
        let discord = Discord::new().await;
        let (mut gateway, peer) = discord.session(SLOW_HEARTBEAT, limiter()).await;
        drop(peer);
        // The first try goes at once and is refused; the rest find no answer.
        let mut peer = discord.accept(SLOW_HEARTBEAT).await;
        assert_eq!(peer.command().await["op"], RESUME);
        drop(peer);
        drop(discord);
        let error = timeout(Duration::from_secs(20), gateway.next())
            .await
            .expect("the session still waits")
            .err()
            .unwrap();
        assert!(
            format!("{error:#}").contains("could not resume"),
            "{error:#}"
        );
    }

    #[tokio::test]
    async fn opening_and_hello_time_out() {
        // A server that takes the connection and says nothing.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        let silent = tokio::spawn(async move {
            let (_stream, _) = listener.accept().await.unwrap();
            std::future::pending::<()>().await;
        });
        // The system's certificates, read once, aren't timed.
        websocket::config().unwrap();
        let started = Instant::now();
        let error = Gateway::connect_to(
            &url,
            "",
            json!({}),
            json!({}),
            &mut Reconnects::default(),
            limiter(),
        )
        .await
        .err()
        .unwrap();
        assert!(error.to_string().contains("didn't answer"), "{error:#}");
        assert!(started.elapsed() < IO_TIMEOUT * 2);
        silent.abort();

        // One that opens it and never greets.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        let silent = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let _socket = tokio_tungstenite::accept_async(stream).await.unwrap();
            std::future::pending::<()>().await;
        });
        let error = Gateway::connect_to(
            &url,
            "",
            json!({}),
            json!({}),
            &mut Reconnects::default(),
            limiter(),
        )
        .await
        .err()
        .unwrap();
        assert!(error.to_string().contains("didn't greet"), "{error:#}");
        silent.abort();
    }

    #[test]
    fn the_limiter_holds_commands_past_the_limit() {
        let mut limiter = Limiter::new(2, Duration::from_secs(1));
        let now = Instant::now();
        assert_eq!(limiter.free_at(now), now);
        limiter.sent.push_back(now);
        assert_eq!(limiter.free_at(now), now);
        limiter.sent.push_back(now + Duration::from_millis(100));
        assert_eq!(limiter.free_at(now), now + Duration::from_secs(1));
        let later = now + Duration::from_secs(1);
        assert_eq!(limiter.free_at(later), later, "the oldest one aged out");
        assert_eq!(limiter.sent.len(), 1);
    }

    /// Asking what was deleted in each of a hundred servers used the whole
    /// minute's commands, and a call joined then waited behind them.
    #[tokio::test]
    async fn what_nobody_waits_for_leaves_room_for_the_rest() {
        let discord = Discord::new().await;
        let window = Duration::from_secs(3);
        // Room for three of them, one of which IDENTIFY took.
        let limiter = Limiter::new(KEPT_FREE + 3, window);
        let (mut gateway, mut peer) = discord.session(SLOW_HEARTBEAT, limiter).await;
        let started = Instant::now();
        for _ in 0..KEPT_FREE + 10 {
            gateway.request_deleted_entities(json!({})).await.unwrap();
        }
        gateway
            .update_voice_state(Some("a"), Some("b"), false, false, false)
            .await
            .unwrap();
        let mut before = 0;
        while peer.command().await["op"] == REQUEST_DELETED_ENTITY_IDS {
            before += 1;
        }
        assert!(before <= 2, "{before} went first");
        assert!(started.elapsed() < window / 2, "the call waited");
        // They go too, as the window passes.
        for _ in before..3 {
            assert_eq!(peer.command().await["op"], REQUEST_DELETED_ENTITY_IDS);
        }
        assert!(started.elapsed() >= window / 2, "past their share");
    }

    #[tokio::test]
    async fn heartbeats_go_while_commands_wait_for_the_limit() {
        let discord = Discord::new().await;
        let window = Duration::from_millis(800);
        let interval = Duration::from_millis(100);
        // IDENTIFY took one of the two.
        let (mut gateway, mut peer) = discord.session(interval, Limiter::new(2, window)).await;
        let started = Instant::now();
        for guild in ["a", "b", "c"] {
            gateway.subscribe(guild, None).await.unwrap();
        }
        assert!(
            started.elapsed() < Duration::from_millis(50),
            "sending waits"
        );

        let first = peer.command().await;
        assert_eq!(first["d"]["subscriptions"]["a"]["typing"], true);
        assert_eq!(first["d"]["subscriptions"]["a"]["member_updates"], true);
        let heartbeats = peer.heartbeats;
        let second = peer.command().await;
        assert!(second["d"]["subscriptions"]["b"].is_object());
        assert!(
            started.elapsed() >= window / 2,
            "the second waited for IDENTIFY's to age out"
        );
        assert!(
            peer.heartbeats >= heartbeats + 2,
            "{} heartbeats went meanwhile",
            peer.heartbeats - heartbeats
        );
        let third = peer.command().await;
        assert!(third["d"]["subscriptions"]["c"].is_object());

        // The connection stayed up through it all.
        peer.dispatch("TYPING_START", json!({})).await;
        assert_eq!(next(&mut gateway).await.unwrap().event, Event::TypingStart);

        // An event BACKCORD doesn't know passes through by name, with its data.
        peer.dispatch("GUILD_INTEGRATIONS_UPDATE", json!({"id": "7"}))
            .await;
        let other = next(&mut gateway).await.unwrap();
        assert_eq!(
            other.event,
            Event::Other("GUILD_INTEGRATIONS_UPDATE".into())
        );
        assert_eq!(other.data["id"], "7");
    }

    /// An event and an opcode Discord added are noted by name and number
    /// alone, and the events after them still come.
    #[tokio::test]
    async fn what_discord_added_is_noted_without_what_it_holds() {
        crate::changes::on_this_thread_alone();
        let discord = Discord::new().await;
        let (mut gateway, mut peer) = discord.session(SLOW_HEARTBEAT, limiter()).await;
        peer.dispatch("GUILD_INTEGRATIONS_UPDATE", json!({"id": "7"}))
            .await;
        peer.dispatch("GUILD_TELEPORT_START", json!({"content": "hello there"}))
            .await;
        peer.send(json!({"op": 77, "d": {"content": "hello there"}}))
            .await;
        peer.dispatch("TYPING_START", json!({})).await;
        for _ in 0..2 {
            let other = next(&mut gateway).await.unwrap().event;
            assert!(matches!(other, Event::Other(_)), "{other:?}");
        }
        assert_eq!(next(&mut gateway).await.unwrap().event, Event::TypingStart);
        let changes = crate::changes::list();
        let mut noted: Vec<String> = changes.iter().map(|change| change.what.detail()).collect();
        noted.sort();
        assert_eq!(noted, ["GUILD_TELEPORT_START", "op 77"]);
        assert!(!crate::changes::report("1", &changes).contains("hello"));
    }

    #[tokio::test]
    async fn unanswered_heartbeats_resume_the_session() {
        let discord = Discord::new().await;
        let interval = Duration::from_millis(100);
        let (_gateway, mut peer) = discord.session(interval, limiter()).await;
        let heartbeat = timeout(Duration::from_secs(5), peer.socket.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert!(heartbeat.to_text().unwrap().contains(r#""op":1"#));
        // No acknowledgement: by the next one, BACKCORD connects again.
        let mut peer = discord.accept(SLOW_HEARTBEAT).await;
        assert_eq!(peer.command().await["op"], RESUME);
    }

    #[test]
    fn reconnects_wait_longer_until_a_session_holds() {
        let mut reconnects = Reconnects::default();
        let lost = anyhow!("lost");
        let between = |wait: Duration, low: u64, high: u64| {
            assert!(
                wait >= Duration::from_millis(low) && wait <= Duration::from_millis(high),
                "{wait:?} not in {low}..={high} ms"
            );
        };
        between(reconnects.wait(&lost, None), 1_000, 2_000);
        between(reconnects.wait(&lost, None), 2_000, 4_000);
        // A session that ended within the minute doesn't start over.
        between(
            reconnects.wait(&lost, Some(Duration::from_secs(5))),
            4_000,
            8_000,
        );
        for _ in 0..10 {
            reconnects.wait(&lost, Some(Duration::from_secs(5)));
        }
        between(reconnects.wait(&lost, None), 30_000, 60_000);
        // One that held for a minute does.
        between(reconnects.wait(&lost, Some(STABLE)), 1_000, 2_000);

        // Ended sessions wait Discord's one to five seconds at first, then
        // longer.
        let mut reconnects = Reconnects::default();
        let invalidated = anyhow::Error::new(Invalidated);
        between(
            reconnects.wait(&invalidated, Some(Duration::ZERO)),
            1_000,
            5_000,
        );
        // 4, 8 and 16 s.
        for _ in 0..3 {
            reconnects.wait(&invalidated, Some(Duration::ZERO));
        }
        between(
            reconnects.wait(&invalidated, Some(Duration::ZERO)),
            16_000,
            32_000,
        );
    }

    #[test]
    fn identifies_stop_at_the_hourly_limit() {
        let mut reconnects = Reconnects::default();
        let now = Instant::now();
        for minute in 0..IDENTIFY_LIMIT as u64 {
            reconnects
                .identify(now + Duration::from_secs(minute * 60))
                .unwrap();
        }
        let refused = reconnects
            .identify(now + Duration::from_secs(30 * 60))
            .unwrap_err();
        assert!(refused.downcast_ref::<TooManyIdentifies>().is_some());
        // Until then BACKCORD knows how long to wait, rather than stopping.
        let wait = reconnects
            .identify_wait(now + Duration::from_secs(30 * 60))
            .expect("a wait while the hour's identifies are spent");
        assert!(wait > Duration::from_secs(29 * 60) && wait <= Duration::from_secs(31 * 60));
        assert_eq!(reconnects.identify_wait(now + IDENTIFY_WINDOW), None);
        // An hour after the first, one more may go.
        reconnects.identify(now + IDENTIFY_WINDOW).unwrap();
        assert!(reconnects.identify(now + IDENTIFY_WINDOW).is_err());
    }

    #[tokio::test]
    async fn connecting_counts_its_identify() {
        let discord = Discord::new().await;
        let mut reconnects = Reconnects::default();
        let now = Instant::now();
        for _ in 0..IDENTIFY_LIMIT {
            reconnects.identify(now).unwrap();
        }
        let accept = async {
            // BACKCORD opens the connection, then sends nothing.
            let mut peer = discord.accept(SLOW_HEARTBEAT).await;
            timeout(Duration::from_millis(200), peer.socket.next()).await
        };
        let (connected, sent) = tokio::join!(
            Gateway::connect_to(
                &discord.url,
                "",
                json!({}),
                json!({}),
                &mut reconnects,
                limiter()
            ),
            accept,
        );
        let error = connected.err().unwrap();
        assert!(
            error.downcast_ref::<TooManyIdentifies>().is_some(),
            "{error:#}"
        );
        assert!(
            !matches!(sent, Ok(Some(Ok(Message::Text(_))))),
            "no IDENTIFY went"
        );
    }

    #[tokio::test]
    async fn member_requests_wait_as_long_as_discord_asks() {
        let discord = Discord::new().await;
        let (mut gateway, mut peer) = discord.session(SLOW_HEARTBEAT, limiter()).await;
        let users = ["1".to_owned()];
        gateway.request_members("a", &users, None).await.unwrap();
        assert_eq!(peer.command().await["op"], REQUEST_GUILD_MEMBERS);

        peer.dispatch(
            "RATE_LIMITED",
            json!({"opcode": REQUEST_GUILD_MEMBERS, "retry_after": 30.5, "meta": {"guild_id": "a"}}),
        )
        .await;
        assert_eq!(next(&mut gateway).await.unwrap().event, Event::RateLimited);
        assert!(gateway.members_held("a"));
        assert!(!gateway.members_held("b"));

        // Server a's request is held back; b's goes.
        gateway.request_members("a", &users, None).await.unwrap();
        gateway.search_members("a", "bo", 10, "n").await.unwrap();
        gateway.request_members("b", &users, None).await.unwrap();
        assert_eq!(peer.command().await["d"]["guild_id"], json!(["b"]));
    }

    #[tokio::test]
    async fn members_refused_or_held_back_are_asked_for_once_the_hold_ends() {
        let discord = Discord::new().await;
        let (mut gateway, mut peer) = discord.session(SLOW_HEARTBEAT, limiter()).await;
        let users = |ids: std::ops::Range<usize>| ids.map(|id| id.to_string()).collect::<Vec<_>>();
        gateway
            .request_members("a", &users(1..2), None)
            .await
            .unwrap();
        let refused = peer.command().await;
        peer.dispatch(
            "RATE_LIMITED",
            json!({
                "opcode": REQUEST_GUILD_MEMBERS,
                "retry_after": 1.0,
                "meta": {"guild_id": "a", "nonce": refused["d"]["nonce"]},
            }),
        )
        .await;
        assert_eq!(next(&mut gateway).await.unwrap().event, Event::RateLimited);
        let held = Instant::now();
        gateway
            .request_members("a", &users(1..3), None)
            .await
            .unwrap();

        let asked = tokio::select! {
            asked = peer.command() => asked,
            _ = gateway.next() => panic!("Discord sent no event"),
        };
        assert!(held.elapsed() >= Duration::from_millis(900), "not before");
        assert_eq!(asked["d"]["guild_id"], json!(["a"]));
        assert_eq!(asked["d"]["user_ids"], json!(["1", "2"]), "each once");
        assert!(gateway.members_late.is_empty());

        // Its answer means it's never asked again.
        peer.dispatch(
            "GUILD_MEMBERS_CHUNK",
            json!({"guild_id": "a", "members": [], "nonce": asked["d"]["nonce"]}),
        )
        .await;
        next(&mut gateway).await.unwrap();
        assert!(gateway.members_asked.is_empty());
    }

    #[tokio::test]
    async fn members_held_back_dont_pile_up_and_go_a_request_at_a_time() {
        let discord = Discord::new().await;
        let (mut gateway, mut peer) = discord.session(SLOW_HEARTBEAT, limiter()).await;
        let users: Vec<String> = (0..MOST_LATE + 500).map(|id| id.to_string()).collect();
        gateway.keep_late("a", &users, Instant::now());
        gateway.keep_late("b", &users, Instant::now() + MEMBERS_HELD);
        let kept: usize = gateway
            .members_late
            .values()
            .map(|late| late.users.len())
            .sum();
        assert_eq!(kept, MOST_LATE);

        gateway.ask_late().await.unwrap();
        let asked = peer.command().await;
        assert_eq!(
            asked["d"]["user_ids"].as_array().map(Vec::len),
            Some(MEMBERS_TOGETHER)
        );
        let left = &gateway.members_late["a"];
        assert_eq!(left.users.len(), MOST_LATE - MEMBERS_TOGETHER);
        assert!(left.at > Instant::now(), "the rest wait their turn");
    }

    #[tokio::test]
    async fn presence_updates_keep_to_discords_limit_and_the_latest_goes() {
        let discord = Discord::new().await;
        let (mut gateway, mut peer) = discord.session(SLOW_HEARTBEAT, limiter()).await;
        for n in 0..PRESENCE_LIMIT {
            gateway.update_presence(json!({"n": n})).await.unwrap();
            assert_eq!(peer.command().await["d"]["n"], n);
        }
        // Past the limit, the later replaces the earlier while both wait.
        let held = Instant::now();
        gateway.update_presence(json!({"n": "held"})).await.unwrap();
        gateway
            .update_presence(json!({"n": "latest"}))
            .await
            .unwrap();
        assert_eq!(peer.command().await["d"]["n"], "latest");
        assert!(held.elapsed() >= presence_window() / 2);
    }

    /// Compresses payloads as Discord's gateway does: one zstd stream,
    /// flushed after each.
    fn compressed(zstd: &mut zstd_safe::CCtx<'_>, payload: &Value) -> Vec<u8> {
        let input = payload.to_string();
        let mut out = Vec::with_capacity(input.len() + 64);
        let mut source = zstd_safe::InBuffer::around(input.as_bytes());
        loop {
            out.reserve(16 << 10);
            let at = out.len();
            let mut output = zstd_safe::OutBuffer::around_pos(&mut out, at);
            let left = zstd
                .compress_stream2(
                    &mut output,
                    &mut source,
                    zstd_safe::zstd_sys::ZSTD_EndDirective::ZSTD_e_flush,
                )
                .unwrap();
            if left == 0 {
                return out;
            }
        }
    }

    #[test]
    fn decompresses_payloads_sharing_one_stream() {
        let mut zstd = zstd_safe::CCtx::create();
        let mut decompressor = Decompressor::default();
        let hello = json!({"op": HELLO, "d": {"heartbeat_interval": 41250}});
        let first = compressed(&mut zstd, &hello);
        assert_eq!(decompressor.push(&first).unwrap(), Some(hello));

        // A large payload, split across messages, refers back to the first.
        let ready = json!({"op": DISPATCH, "t": "READY", "d": {"guilds": vec!["heartbeat_interval"; 200_000]}});
        let second = compressed(&mut zstd, &ready);
        let (start, end) = second.split_at(second.len() / 2);
        assert_eq!(decompressor.push(start).unwrap(), None);
        assert_eq!(decompressor.push(end).unwrap(), Some(ready));
        assert_eq!(
            decompressor.decompressed.capacity(),
            0,
            "a large buffer goes"
        );

        // The stream goes on after it.
        let ack = json!({"op": 11, "d": null});
        assert_eq!(
            decompressor.push(&compressed(&mut zstd, &ack)).unwrap(),
            Some(ack)
        );

        assert!(decompressor.push(b"not zstd at all").is_err());

        // Near the most a payload may take, only what's left.
        assert_eq!(room(10, 0), 16 << 10);
        assert_eq!(room(1 << 20, 0), 8 << 20);
        assert_eq!(room(10, MAX_PAYLOAD - 100), 100);
    }
}

/// Broken data for the gateway's compressed stream. See broken.rs.
#[cfg(test)]
mod broken_data {
    use super::*;
    use crate::broken::{MIB, throw};

    #[test]
    fn broken_data_compressed_payloads_are_refused_or_waited_for() {
        let hello = json!({"op": HELLO, "d": {"heartbeat_interval": 41250}}).to_string();
        let large = json!({"op": DISPATCH, "d": vec!["heartbeat_interval"; 5000]}).to_string();
        let samples = [hello, large]
            .map(|payload| {
                let mut out = Vec::with_capacity(zstd_safe::compress_bound(payload.len()));
                zstd_safe::compress(&mut out, payload.as_bytes(), 3).unwrap();
                out
            })
            .to_vec();
        // What a small message comes to is bounded by the most a payload
        // may take, however little was sent for it.
        throw("gateway zstd", samples, 2 * MAX_PAYLOAD + MIB, |data| {
            let mut decompressor = Decompressor::default();
            // In two messages, as a large payload comes.
            let (start, end) = data.split_at(data.len() / 2);
            if decompressor.push(start).is_ok() {
                let _ = decompressor.push(end);
            }
        });
    }
}
