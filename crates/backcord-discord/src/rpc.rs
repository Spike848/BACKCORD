//! Discord RPC over IPC, for games and tools using discord-rpc/arRPC: a
//! Unix socket on Linux, a named pipe (`\\.\pipe\discord-ipc-N`) on Windows.
//! Protocol: https://docs.discord.food/topics/rpc#ipc-transport.
//! Beside it, a WebSocket server on 127.0.0.1, the first free port of 6463
//! to 6472, for discord.com's "Open in app" and the sites an application
//! names. Rich Presence and its invites need nothing more; voice control
//! needs an OAuth2 token the person authorized (`session.rs`).

use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};
#[cfg(unix)]
use std::{
    fs::{File, Metadata},
    io,
    os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, anyhow, bail, ensure};
use serde_json::{Value, json};
#[cfg(unix)]
use tokio::net::{UnixListener, UnixStream};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    sync::{mpsc, watch},
    task::JoinSet,
};

use crate::{
    api::Api,
    service::{RpcBridge, Snapshot, Status},
};

mod session;
mod stream_deck;
mod voice;
mod web;

const MAX_PACKET: usize = 64 * 1024;
/// The most image addresses a client's images are kept for: a music player
/// shows a new cover with each song.
const KEPT_IMAGES: usize = 32;
const MAX_CLIENTS: usize = 16;
/// Of those, the most on the WebSocket: any page can open one, and games on
/// the socket keep the rest.
const MAX_WEB: usize = 8;
const WAIT: Duration = Duration::from_secs(15);

pub(crate) fn start(
    api: Arc<Api>,
    snapshots: watch::Receiver<Arc<Snapshot>>,
    bridge: Arc<RpcBridge>,
) -> watch::Receiver<Option<Arc<Value>>> {
    let (activity, receiver) = watch::channel(None);
    tokio::spawn(async move {
        // Tests must opt in to avoid advertising their fixture account on
        // the desktop. An explicit directory also helps Wine/sandbox bridges.
        let directory = std::env::var_os("BACKCORD_DISCORD_RPC_DIR");
        let disabled = std::env::var_os("BACKCORD_DISCORD_RPC").is_some_and(|v| v == "0")
            || crate::own_activity::local_rpc_off()
            || (crate::client::test_server().is_some() && directory.is_none());
        if !disabled {
            #[cfg(unix)]
            let bound = Socket::bind(&directory.map_or_else(runtime_directory, PathBuf::from))
                .await
                .inspect(|socket| {
                    tracing::info!(path = %socket.path.display(), "Discord RPC listening");
                });
            #[cfg(windows)]
            let bound = {
                let _ = directory;
                Pipe::bind().inspect(|pipe| {
                    tracing::info!(pipe = %pipe.name, "Discord RPC listening");
                })
            };
            let bound = bound
                .inspect_err(|error| tracing::warn!(%error, "Discord IPC RPC unavailable"))
                .ok();
            let web = web::Web::bind().await;
            if bound.is_some() || web.is_some() {
                serve(bound, web, api, snapshots, bridge, &activity).await;
                activity.send_replace(None);
                return;
            }
        }
        // Keep the sender alive without work until the service drops its
        // receiver. No retry timer or extra thread when RPC is disabled.
        activity.closed().await;
    });
    receiver
}

/// Where clients connect from: what takes the next one, which a client
/// of this account's.
trait Listener {
    type Stream: AsyncRead + AsyncWrite + Unpin + Send + 'static;

    fn accept(&mut self) -> impl Future<Output = Self::Stream> + Send;
}

#[cfg(unix)]
impl Listener for Socket {
    type Stream = UnixStream;

    async fn accept(&mut self) -> UnixStream {
        loop {
            let Ok((stream, _)) = self.listener.accept().await else {
                // Out of descriptors, say: wait rather than end RPC for good.
                tokio::time::sleep(Duration::from_millis(500)).await;
                continue;
            };
            if stream
                .peer_cred()
                .is_ok_and(|peer| peer.uid() == self.identity.uid())
            {
                return stream;
            }
        }
    }
}

/// The first free `\\.\pipe\discord-ipc-N`, as Discord's client takes
/// one: a Discord running first keeps slot 0. Only this machine's clients
/// may connect, and Windows lets only this account's write to it.
#[cfg(windows)]
struct Pipe {
    name: String,
    server: tokio::net::windows::named_pipe::NamedPipeServer,
}

#[cfg(windows)]
impl Pipe {
    fn bind() -> Result<Self> {
        use tokio::net::windows::named_pipe::ServerOptions;
        for slot in 0..10 {
            let name = format!(r"\\.\pipe\discord-ipc-{slot}");
            if let Ok(server) = ServerOptions::new()
                .first_pipe_instance(true)
                .reject_remote_clients(true)
                .create(&name)
            {
                return Ok(Self { name, server });
            }
        }
        bail!("no free Discord IPC pipe")
    }
}

#[cfg(windows)]
impl Listener for Pipe {
    type Stream = tokio::net::windows::named_pipe::NamedPipeServer;

    async fn accept(&mut self) -> Self::Stream {
        use tokio::net::windows::named_pipe::ServerOptions;
        loop {
            if self.server.connect().await.is_err() {
                tokio::time::sleep(Duration::from_millis(500)).await;
                continue;
            }
            // The next client's instance, before this one's handed over.
            loop {
                match ServerOptions::new()
                    .reject_remote_clients(true)
                    .create(&self.name)
                {
                    Ok(next) => return std::mem::replace(&mut self.server, next),
                    Err(_) => tokio::time::sleep(Duration::from_millis(500)).await,
                }
            }
        }
    }
}

#[cfg(unix)]
fn runtime_directory() -> PathBuf {
    ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"]
        .into_iter()
        .filter_map(std::env::var_os)
        .find(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"))
}

/// The lock coordinates BACKCORD processes; probing the socket also respects
/// Discord and other RPC servers, which do not take our lock.
#[cfg(unix)]
struct Socket {
    listener: UnixListener,
    path: PathBuf,
    identity: Metadata,
    _lock: File,
}

#[cfg(unix)]
impl Socket {
    async fn bind(directory: &Path) -> Result<Self> {
        let uid = std::fs::metadata("/proc/self")?.uid();
        for slot in 0..10 {
            let path = directory.join(format!("discord-ipc-{slot}"));
            let lock_path = directory.join(format!("backcord-discord-ipc-{slot}.lock"));
            use std::os::unix::fs::OpenOptionsExt;
            let lock = match File::options()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&lock_path)
            {
                Ok(lock) => lock,
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    // A replaced lock must neither follow a symlink nor
                    // block opening a FIFO.
                    let Ok(lock) = File::options()
                        .write(true)
                        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                        .open(&lock_path)
                    else {
                        continue;
                    };
                    let metadata = lock.metadata()?;
                    let link = std::fs::symlink_metadata(&lock_path)?;
                    if !link.is_file() || metadata.uid() != uid || !same_file(&metadata, &link) {
                        continue;
                    }
                    lock
                }
                Err(_) => continue,
            };
            if lock.try_lock().is_err() {
                continue;
            }
            if let Ok(metadata) = std::fs::symlink_metadata(&path) {
                if !metadata.file_type().is_socket() || metadata.uid() != uid {
                    continue;
                }
                // A live server with a full backlog must not block a Tokio
                // worker while we look for a free slot.
                match tokio::time::timeout(Duration::from_millis(100), UnixStream::connect(&path))
                    .await
                {
                    Ok(Err(error)) if error.kind() == io::ErrorKind::ConnectionRefused => {
                        if !std::fs::symlink_metadata(&path)
                            .is_ok_and(|now| same_file(&metadata, &now))
                        {
                            continue;
                        }
                        std::fs::remove_file(&path)?;
                    }
                    _ => continue,
                }
            }
            let Ok(listener) = UnixListener::bind(&path) else {
                continue;
            };
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
            let identity = std::fs::symlink_metadata(&path)?;
            return Ok(Self {
                listener,
                path,
                identity,
                _lock: lock,
            });
        }
        bail!("no free Discord IPC socket in {}", directory.display())
    }
}

#[cfg(unix)]
fn same_file(left: &Metadata, right: &Metadata) -> bool {
    left.ino() == right.ino() && left.dev() == right.dev()
}

#[cfg(unix)]
impl Drop for Socket {
    fn drop(&mut self) {
        if std::fs::symlink_metadata(&self.path).is_ok_and(|now| same_file(&self.identity, &now)) {
            let _ = std::fs::remove_file(&self.path);
        }
        // Leave the lock inode in place: unlinking a locked file would let
        // another process create a second independent lock for the same slot.
    }
}

/// What each client's connection shares.
#[derive(Clone)]
struct Shared {
    api: Arc<Api>,
    snapshots: watch::Receiver<Arc<Snapshot>>,
    bridge: Arc<RpcBridge>,
    /// Each client's activity, as it sets it: none clears it.
    updates: mpsc::Sender<(u64, Option<Arc<Value>>)>,
    lookups: Arc<Mutex<Lookups>>,
}

/// The applications looked up, so pages connecting again and again don't
/// make this account ask Discord each time.
#[derive(Default)]
struct Lookups {
    /// Each application by its id, none for one Discord gave no answer for,
    /// and when; the oldest first.
    kept: VecDeque<(String, Option<Arc<Value>>, Instant)>,
    /// When pages made BACKCORD ask Discord lately.
    pages: VecDeque<Instant>,
}

impl Lookups {
    /// How long an application found is kept, and one that wasn't.
    const FOUND: Duration = Duration::from_secs(10 * 60);
    const MISSED: Duration = Duration::from_secs(60);
    const KEPT: usize = 64;
    /// The most lookups pages make a minute.
    const PAGES: usize = 10;

    /// What's known of `id`: the application, none that it wasn't found, or
    /// nothing.
    fn known(&self, id: &str, now: Instant) -> Option<Option<Arc<Value>>> {
        let (_, found, at) = self.kept.iter().find(|(kept, ..)| kept == id)?;
        let lasts = if found.is_some() {
            Self::FOUND
        } else {
            Self::MISSED
        };
        (now.saturating_duration_since(*at) < lasts).then(|| found.clone())
    }

    fn keep(&mut self, id: &str, found: Option<Arc<Value>>, now: Instant) {
        self.kept.retain(|(kept, ..)| kept != id);
        if self.kept.len() >= Self::KEPT {
            self.kept.pop_front();
        }
        self.kept.push_back((id.to_owned(), found, now));
    }

    /// Counts a page's lookup; false when pages made too many.
    fn page_may_ask(&mut self, now: Instant) -> bool {
        self.pages
            .retain(|at| now.saturating_duration_since(*at) < Duration::from_secs(60));
        let may = self.pages.len() < Self::PAGES;
        if may {
            self.pages.push_back(now);
        }
        may
    }
}

/// Takes the next client of a listener, waiting forever without one.
async fn accept<L: Listener>(listener: &mut Option<L>) -> L::Stream {
    match listener {
        Some(listener) => listener.accept().await,
        None => std::future::pending().await,
    }
}

async fn serve<L: Listener>(
    mut listener: Option<L>,
    mut web: Option<web::Web>,
    api: Arc<Api>,
    snapshots: watch::Receiver<Arc<Snapshot>>,
    bridge: Arc<RpcBridge>,
    activity: &watch::Sender<Option<Arc<Value>>>,
) {
    let (updates, mut incoming) = mpsc::channel(MAX_CLIENTS);
    let context = Shared {
        api,
        snapshots,
        bridge,
        updates,
        lookups: Arc::default(),
    };
    let mut clients = JoinSet::new();
    let mut connected = HashSet::new();
    let mut pages = HashSet::new();
    let mut next = 0_u64;
    let mut active = Vec::<(u64, Arc<Value>)>::new();
    loop {
        let removed = tokio::select! {
            biased;
            () = activity.closed() => break,
            stream = accept(&mut listener), if clients.len() < MAX_CLIENTS => {
                next += 1;
                let id = next;
                connected.insert(id);
                let context = context.clone();
                clients.spawn(async move {
                    if let Err(error) = connection(stream, context, id).await {
                        tracing::debug!(%error, "Discord RPC client ended");
                    }
                    id
                });
                continue;
            }
            (stream, port) = web::accept(&mut web),
                if clients.len() < MAX_CLIENTS && pages.len() < MAX_WEB =>
            {
                next += 1;
                let id = next;
                connected.insert(id);
                pages.insert(id);
                let context = context.clone();
                clients.spawn(async move {
                    if let Err(error) = web::connection(stream, port, context, id).await {
                        tracing::debug!(%error, "Discord RPC WebSocket client ended");
                    }
                    id
                });
                continue;
            }
            Some((id, value)) = incoming.recv() => {
                // A client may finish between polling this queue and polling
                // JoinSet. Its queued final update must not resurrect a game.
                if !connected.contains(&id) {
                    continue;
                }
                active.retain(|(other, _)| *other != id);
                if let Some(value) = value {
                    active.push((id, value));
                }
                None
            }
            Some(done) = clients.join_next(), if !clients.is_empty() => done.ok(),
        };
        if let Some(id) = removed {
            connected.remove(&id);
            pages.remove(&id);
            active.retain(|(other, _)| *other != id);
        }
        activity.send_if_modified(|shown| {
            let next = active.last().map(|(_, value)| value);
            if shown.as_ref() == next {
                false
            } else {
                *shown = next.cloned();
                true
            }
        });
    }
    // Dropping JoinSet aborts clients, and a Socket removes only our own inode.
}

async fn read(stream: &mut (impl AsyncRead + Unpin)) -> Result<(u32, Vec<u8>)> {
    let opcode = stream.read_u32_le().await?;
    let size = stream.read_u32_le().await? as usize;
    ensure!(size <= MAX_PACKET, "RPC packet too large");
    let mut payload = vec![0; size];
    stream.read_exact(&mut payload).await?;
    Ok((opcode, payload))
}

async fn write(stream: &mut (impl AsyncWrite + Unpin), opcode: u32, payload: &[u8]) -> Result<()> {
    tokio::time::timeout(WAIT, async {
        stream.write_u32_le(opcode).await?;
        stream.write_u32_le(payload.len() as u32).await?;
        stream.write_all(payload).await
    })
    .await??;
    Ok(())
}

/// What a client sent next.
enum Incoming {
    /// A command's JSON.
    Command(Vec<u8>),
    /// IPC's PING, to answer with its payload.
    Ping(Vec<u8>),
    /// IPC's PONG, which needs nothing.
    Nothing,
    Closed,
}

/// How a client's commands come and their answers go: IPC's frames or
/// WebSocket's messages.
trait Transport: Send {
    /// Cancel-safe: the session waits for other things beside it.
    fn next(&mut self) -> impl Future<Output = Result<Incoming>> + Send;
    fn send(&mut self, value: &Value) -> impl Future<Output = Result<()>> + Send;
    fn pong(&mut self, payload: &[u8]) -> impl Future<Output = Result<()>> + Send;
}

/// An IPC client: its frames come through a reader of their own, so
/// waiting for one can stop without losing half of it.
struct Ipc<W> {
    frames: mpsc::Receiver<Result<(u32, Vec<u8>)>>,
    writer: W,
}

impl<W: AsyncWrite + Unpin + Send> Transport for Ipc<W> {
    async fn next(&mut self) -> Result<Incoming> {
        let (opcode, payload) = self.frames.recv().await.context("RPC client ended")??;
        Ok(match opcode {
            1 => Incoming::Command(payload),
            2 => Incoming::Closed,
            3 => Incoming::Ping(payload),
            4 => Incoming::Nothing,
            _ => bail!("invalid RPC opcode"),
        })
    }

    async fn send(&mut self, value: &Value) -> Result<()> {
        write(&mut self.writer, 1, &serde_json::to_vec(value)?).await
    }

    async fn pong(&mut self, payload: &[u8]) -> Result<()> {
        write(&mut self.writer, 4, payload).await
    }
}

/// The application a client names, by its name, once Discord is online: as
/// lately looked up, else asked. A `page` also hears what lately wasn't
/// found, and makes only so many lookups a minute.
async fn application(context: &Shared, client: &str, page: bool) -> Result<Arc<Value>> {
    // A game that retries while Discord is offline must not cost an API call each time.
    ensure!(
        context.snapshots.borrow().status == Status::Online,
        "Discord is not connected"
    );
    {
        let now = Instant::now();
        let mut lookups = context
            .lookups
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        match lookups.known(client, now) {
            Some(Some(found)) => return Ok(found),
            Some(None) if page => bail!("the application wasn't found"),
            _ => {}
        }
        ensure!(
            !page || lookups.page_may_ask(now),
            "pages ask for too many applications"
        );
    }
    let asked = tokio::time::timeout(WAIT, context.api.rpc_application(client)).await;
    let found = match asked {
        Ok(Ok(application)) if application["name"].is_string() => Ok(Arc::new(application)),
        Ok(Ok(_)) => Err(anyhow!("RPC application has no name")),
        Ok(Err(error)) => Err(error),
        Err(late) => Err(late.into()),
    };
    context
        .lookups
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .keep(client, found.as_ref().ok().cloned(), Instant::now());
    found
}

async fn connection(
    stream: impl AsyncRead + AsyncWrite + Unpin + Send + 'static,
    context: Shared,
    id: u64,
) -> Result<()> {
    let (mut reader, mut writer) = tokio::io::split(stream);
    let (opcode, payload) = tokio::time::timeout(WAIT, read(&mut reader)).await??;
    let handshake: Value = serde_json::from_slice(&payload)?;
    let client = handshake["client_id"].as_str().unwrap_or_default();
    if opcode != 0 || handshake["v"] != 1 || !snowflake(client) {
        write(
            &mut writer,
            2,
            br#"{"code":4000,"message":"Invalid RPC handshake"}"#,
        )
        .await?;
        return Ok(());
    }
    let client = client.to_owned();
    // A connected, idle game must not retain its handshake JSON/packet buffer.
    drop(handshake);
    drop(payload);
    let name = application(&context, &client, false).await?["name"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    // The reader ends with the connection, which owns it.
    let mut reading = JoinSet::new();
    let (frames, received) = mpsc::channel(4);
    reading.spawn(async move {
        loop {
            let frame = read(&mut reader).await;
            let ended = frame.is_err();
            if frames.send(frame).await.is_err() || ended {
                return;
            }
        }
    });
    let transport = Ipc {
        frames: received,
        writer,
    };
    session::Session::new(context, id, session::Access::App, Some(client), name, None)
        .run(transport)
        .await
}

fn snowflake(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 20
        && value.bytes().all(|b| b.is_ascii_digit())
        && value.parse::<u64>().is_ok_and(|id| id > 0)
}

type Assets = HashMap<String, String>;

fn web_address(text: &str, longest: usize) -> bool {
    text.len() <= longest && (text.starts_with("https://") || text.starts_with("http://"))
}

/// The media proxy's names for image addresses, as `mp:` asset keys.
fn external_lookup(response: &Value) -> Result<Assets> {
    Ok(response
        .as_array()
        .context("invalid external assets")?
        .iter()
        .filter_map(|asset| {
            Some((
                asset["url"].as_str()?.to_owned(),
                format!("mp:{}", asset["external_asset_path"].as_str()?),
            ))
        })
        .collect())
}

fn asset_lookup(response: &Value) -> Result<Assets> {
    Ok(response
        .as_array()
        .context("invalid application assets")?
        .iter()
        .filter_map(|asset| {
            Some((
                asset["name"].as_str()?.to_owned(),
                asset["id"].as_str()?.to_owned(),
            ))
        })
        .collect())
}

/// RPC uses seconds for timestamps and asset names; the Gateway needs
/// milliseconds and asset ids. Select fields so callers cannot inject a
/// custom status, another application id, or internal gateway metadata.
fn normalize(
    input: &Value,
    client: &str,
    name: &str,
    assets: Option<&Assets>,
    addresses: &Assets,
) -> Result<Value> {
    ensure!(input.is_object(), "activity must be an object");
    let kind = match input.get("type") {
        None => 0,
        Some(value) => value.as_u64().context("invalid activity type")?,
    };
    ensure!(matches!(kind, 0 | 2 | 3 | 5), "unsupported activity type");
    let mut output = json!({"name":name,"type":kind,"application_id":client});
    for key in [
        "state",
        "details",
        "state_url",
        "details_url",
        "party",
        "secrets",
        "instance",
        "status_display_type",
    ] {
        if let Some(value) = input.get(key).filter(|v| !v.is_null()) {
            output[key] = value.clone();
        }
    }
    for key in ["state", "details"] {
        if let Some(value) = output.get(key) {
            ensure!(
                value.as_str().is_some_and(|s| s.chars().count() <= 128),
                "invalid {key}"
            );
        }
    }
    for key in ["state_url", "details_url"] {
        if let Some(value) = output.get(key) {
            ensure!(
                value
                    .as_str()
                    .is_some_and(|s| s.len() <= 256
                        && (s.starts_with("https://") || s.starts_with("http://"))),
                "invalid {key}"
            );
        }
    }
    if let Some(value) = output.get("instance") {
        ensure!(value.is_boolean(), "instance must be a boolean");
    }
    if let Some(value) = output.get("status_display_type") {
        ensure!(
            value.as_u64().is_some_and(|n| n <= 2),
            "invalid status_display_type"
        );
    }
    if let Some(party) = output.get("party") {
        ensure!(party.is_object(), "party must be an object");
        if let Some(id) = party.get("id") {
            ensure!(
                id.as_str().is_some_and(|s| s.chars().count() <= 128),
                "invalid party id"
            );
        }
        if let Some(size) = party.get("size") {
            ensure!(
                size.as_array().is_some_and(|s| s.len() == 2
                    && s[0]
                        .as_u64()
                        .zip(s[1].as_u64())
                        .is_some_and(|(current, max)| max > 0 && current <= max)),
                "invalid party size"
            );
        }
    }
    if let Some(secrets) = output.get("secrets") {
        ensure!(secrets.is_object(), "secrets must be an object");
        for key in ["join", "spectate", "match"] {
            if let Some(value) = secrets.get(key) {
                ensure!(
                    value.as_str().is_some_and(|s| s.chars().count() <= 128),
                    "invalid {key} secret"
                );
            }
        }
    }
    if let Some(timestamps) = input.get("timestamps").filter(|v| !v.is_null()) {
        ensure!(timestamps.is_object(), "invalid timestamps");
        let mut converted = json!({});
        for key in ["start", "end"] {
            if let Some(value) = timestamps.get(key) {
                let seconds = value
                    .as_u64()
                    .context("timestamp must be a positive integer")?;
                // Some modern SDKs already send milliseconds.
                converted[key] = json!(if seconds < 1_000_000_000_000 {
                    seconds.checked_mul(1000).context("timestamp overflow")?
                } else {
                    seconds
                });
            }
        }
        output["timestamps"] = converted;
    }
    if let Some(images) = input.get("assets").filter(|v| !v.is_null()) {
        ensure!(images.is_object(), "invalid assets");
        let mut converted = json!({});
        for key in ["large_image", "small_image", "large_text", "small_text"] {
            if let Some(value) = images.get(key).filter(|v| !v.is_null()) {
                let text = value.as_str().context("asset must be text")?;
                let text = if key.ends_with("_image") && web_address(text, usize::MAX) {
                    addresses
                        .get(text)
                        .map(String::as_str)
                        .context("Discord didn't take the image's address")?
                } else if key.ends_with("_image") {
                    assets
                        .and_then(|lookup| lookup.get(text))
                        .map(String::as_str)
                        .or_else(|| snowflake(text).then_some(text))
                        .context("unknown application asset")?
                } else {
                    text
                };
                converted[key] = json!(text);
            }
        }
        output["assets"] = converted;
    }
    if let Some(buttons) = input.get("buttons").filter(|v| !v.is_null()) {
        let buttons = buttons.as_array().context("buttons must be an array")?;
        ensure!(buttons.len() <= 2, "at most two buttons");
        let mut labels = Vec::new();
        let mut urls = Vec::new();
        for button in buttons {
            let label = button["label"].as_str().context("button needs a label")?;
            let url = button["url"].as_str().context("button needs a URL")?;
            ensure!(
                !label.is_empty() && label.chars().count() <= 32,
                "invalid button label"
            );
            ensure!(
                url.len() <= 512 && (url.starts_with("https://") || url.starts_with("http://")),
                "invalid button URL"
            );
            labels.push(label);
            urls.push(url);
        }
        output["buttons"] = json!(labels);
        output["metadata"] = json!({"button_urls":urls});
    }
    // As Discord's client marks them: a match, and a game others may join
    // or watch.
    let flags = u64::from(output["instance"] == true)
        | (u64::from(output["secrets"]["join"].is_string()) << 1)
        | (u64::from(output["secrets"]["spectate"].is_string()) << 2);
    if flags != 0 {
        output["flags"] = json!(flags);
    }
    // Leave room for a custom status and the rest of the Gateway envelope.
    ensure!(
        serde_json::to_vec(&output)?.len() <= 3072,
        "activity is too large"
    );
    Ok(output)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::own_activity::merge;

    struct Directory(PathBuf);
    impl Directory {
        fn new() -> Self {
            static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "backcord-rpc-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            ));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn an_application_is_asked_about_once_and_pages_ask_little() {
        let (mut lookups, now) = (Lookups::default(), Instant::now());
        assert!(lookups.known("1", now).is_none());
        lookups.keep("1", Some(Arc::new(json!({"name": "Game"}))), now);
        lookups.keep("2", None, now);
        assert!(lookups.known("1", now).is_some_and(|found| found.is_some()));
        assert!(lookups.known("2", now).is_some_and(|found| found.is_none()));
        assert!(lookups.known("2", now + Lookups::MISSED).is_none());
        assert!(lookups.known("1", now + Lookups::MISSED).is_some());
        assert!(lookups.known("1", now + Lookups::FOUND).is_none());
        for id in 0..Lookups::KEPT {
            lookups.keep(&format!("other-{id}"), None, now);
        }
        assert_eq!(lookups.kept.len(), Lookups::KEPT);
        for _ in 0..Lookups::PAGES {
            assert!(lookups.page_may_ask(now));
        }
        assert!(!lookups.page_may_ask(now));
        assert!(lookups.page_may_ask(now + Duration::from_secs(60)));
    }

    #[test]
    fn converts_sdk_fields_and_uses_the_handshakes_application() {
        let assets = asset_lookup(&json!([{"name":"cover","id":"1234"}])).unwrap();
        let shown = normalize(
            &json!({"name":"Spoof","application_id":"999","state":"In game",
            "timestamps":{"start":1700000000_u64,"end":1700000123000_u64},
            "assets":{"large_image":"cover","small_image":"5678","large_text":"Hover"},
            "buttons":[{"label":"Website","url":"https://example.com"}],
            "metadata":{"injected":true},"id":"spoof"}),
            "42",
            "Game",
            Some(&assets),
            &Assets::new(),
        )
        .unwrap();
        assert_eq!(shown["type"], 0);
        assert_eq!(shown["name"], "Game");
        assert_eq!(shown["application_id"], "42");
        assert_eq!(
            shown["timestamps"],
            json!({"start":1700000000000_u64,"end":1700000123000_u64})
        );
        assert_eq!(shown["assets"]["large_image"], "1234");
        assert_eq!(shown["assets"]["small_image"], "5678");
        assert_eq!(shown["buttons"], json!(["Website"]));
        assert_eq!(
            shown["metadata"],
            json!({"button_urls":["https://example.com"]})
        );
        assert!(shown.get("id").is_none());
    }

    #[test]
    fn shows_images_given_by_address_through_the_media_proxy() {
        let images = external_lookup(&json!([{"url":"https://example.com/cover.png",
            "external_asset_path":"external/abc/https/example.com/cover.png"}]))
        .unwrap();
        let activity = json!({"assets":{"large_image":"https://example.com/cover.png"}});
        let shown = normalize(&activity, "42", "Game", None, &images).unwrap();
        assert_eq!(
            shown["assets"]["large_image"],
            "mp:external/abc/https/example.com/cover.png"
        );
        let other = json!({"assets":{"large_image":"https://example.com/other.png"}});
        assert!(normalize(&other, "42", "Game", None, &images).is_err());
    }

    #[test]
    fn rejects_invalid_activity_without_losing_the_previous_one() {
        for value in [
            json!([]),
            json!({"type":4}),
            json!({"type":"0"}),
            json!({"state":42}),
            json!({"details":"a".repeat(129)}),
            json!({"timestamps":{"start":-1}}),
            json!({"assets":{"large_image":"unknown"}}),
            json!({"buttons":[{"label":"Click","url":"javascript:alert(1)"}]}),
        ] {
            assert!(
                normalize(&value, "42", "Game", None, &Assets::new()).is_err(),
                "{value}"
            );
        }
        for kind in [0, 2, 3, 5] {
            assert!(normalize(&json!({"type":kind}), "42", "Game", None, &Assets::new()).is_ok());
        }
    }

    #[test]
    fn merging_keeps_custom_status_and_availability_and_replaces_stale_games() {
        let custom = json!({"type":4,"name":"Custom Status","state":"Tea"});
        let mut presence = json!({"status":"dnd","since":123,"afk":true,
            "activities":[custom,{"type":0,"name":"Old game"}]});
        let song = json!({"type":2,"name":"Spotify"});
        merge(
            &mut presence,
            Some(&json!({"type":0,"name":"Game"})),
            Some(&song),
        );
        assert_eq!(presence["activities"].as_array().unwrap().len(), 3);
        assert_eq!(presence["activities"][1]["name"], "Game");
        assert_eq!(presence["activities"][2], song, "the music goes last");
        merge(&mut presence, None, None);
        assert_eq!(
            presence,
            json!({"status":"dnd","since":123,"afk":true,"activities":[custom]})
        );
    }

    #[tokio::test]
    async fn leaves_live_sockets_alone_and_reclaims_stale_ones() {
        let directory = Directory::new();
        let existing = UnixListener::bind(directory.0.join("discord-ipc-0")).unwrap();
        let first = Socket::bind(&directory.0).await.unwrap();
        assert!(first.path.ends_with("discord-ipc-1"));
        let second = Socket::bind(&directory.0).await.unwrap();
        assert!(second.path.ends_with("discord-ipc-2"));
        assert_eq!(
            std::fs::metadata(&first.path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        drop(first);
        assert!(!directory.0.join("discord-ipc-1").exists());
        drop(existing);
        let reclaimed = Socket::bind(&directory.0).await.unwrap();
        assert!(reclaimed.path.ends_with("discord-ipc-0"));
    }

    #[tokio::test]
    async fn does_not_remove_a_replacement_or_follow_a_lock_symlink() {
        let directory = Directory::new();
        let target = directory.0.join("keep");
        std::fs::write(&target, b"keep me").unwrap();
        std::os::unix::fs::symlink(&target, directory.0.join("backcord-discord-ipc-0.lock"))
            .unwrap();
        let socket = Socket::bind(&directory.0).await.unwrap();
        assert!(socket.path.ends_with("discord-ipc-1"));
        std::fs::remove_file(&socket.path).unwrap();
        std::fs::write(&socket.path, b"replacement").unwrap();
        let path = socket.path.clone();
        drop(socket);
        assert_eq!(std::fs::read(path).unwrap(), b"replacement");
        assert_eq!(std::fs::read(target).unwrap(), b"keep me");
    }

    #[tokio::test]
    async fn framing_handles_partial_reads_and_rejects_oversize_before_allocating() {
        let (mut client, mut server) = UnixStream::pair().unwrap();
        let writer = tokio::spawn(async move {
            for byte in [1, 0, 0, 0, 2, 0, 0, 0, b'{', b'}'] {
                client.write_all(&[byte]).await.unwrap();
                tokio::task::yield_now().await;
            }
            client.write_u32_le(1).await.unwrap();
            client.write_u32_le(MAX_PACKET as u32 + 1).await.unwrap();
        });
        assert_eq!(read(&mut server).await.unwrap(), (1, b"{}".to_vec()));
        assert!(
            read(&mut server)
                .await
                .unwrap_err()
                .to_string()
                .contains("too large")
        );
        writer.await.unwrap();
    }
}

/// Broken data for what games send. See broken.rs.
#[cfg(test)]
mod broken_data {
    use super::*;
    use crate::broken::{MIB, throw, throw_json};

    #[test]
    fn broken_data_rpc_frames_end_the_connection_or_are_read() {
        let command = br#"{"cmd":"SET_ACTIVITY","args":{"pid":1},"nonce":"1"}"#;
        let framed = |opcode: u32, payload: &[u8]| {
            let size = payload.len() as u32;
            [&opcode.to_le_bytes()[..], &size.to_le_bytes(), payload].concat()
        };
        let samples = vec![
            framed(0, br#"{"v":1,"client_id":"42"}"#),
            framed(1, command),
            framed(3, b"ping"),
        ];
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        throw("rpc frames", samples, MAX_PACKET + MIB, move |mut data| {
            while let Ok((_, payload)) = runtime.block_on(read(&mut data)) {
                let _ = serde_json::from_slice::<Value>(&payload);
            }
        });
    }

    #[test]
    fn broken_data_activities_are_refused_or_cleaned() {
        let samples = vec![
            json!({"type": 0, "state": "In game", "details": "d", "instance": true,
                "party": {"id": "p", "size": [1, 4], "privacy": 0},
                "secrets": {"join": "j", "match": "m"},
                "timestamps": {"start": 1_700_000_000_u64, "end": 1_700_000_123_000_u64},
                "assets": {"large_image": "cover", "small_image": "5678", "large_text": "Hover"},
                "buttons": [{"label": "Website", "url": "https://example.com"}]}),
            json!([{"name": "cover", "id": "1", "url": "https://a.b", "external_asset_path": "c"}]),
        ];
        throw_json("rpc activities", samples, 4 * MIB, |value| {
            let _ = asset_lookup(value);
            let _ = external_lookup(value);
            let none = Assets::new();
            let _ = normalize(value, "42", "Game", Some(&none), &none);
        });
    }
}
