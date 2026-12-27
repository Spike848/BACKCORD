//! A connection to a Discord voice server, as calls and Go Live streams both
//! make one: the voice gateway, version 8 as Discord's clients use it; UDP
//! with Discord's transport encryption; and DAVE for what's end-to-end
//! encrypted. `call_connection.rs` and `stream_connection.rs` run the media.

use std::{
    net::IpAddr,
    sync::{Arc, Mutex},
    time::Duration,
};

use anyhow::{Context, Result, anyhow, bail};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{Value, json};
use serenity_voice_model::{Event, serialize_binary_event};
use tokio::{net::UdpSocket, time::timeout};
use tokio_tungstenite::tungstenite::Message;

use crate::{
    dave::{Dave, Out},
    rtp::{Codec, Transport},
    websocket,
};

/// The voice gateway version Discord's clients use, as Discord-video-stream
/// does.
const VERSION: u8 = 8;
pub(crate) const HANDSHAKE: Duration = Duration::from_secs(15);

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The voice gateway's address. A test server on this machine may give a
/// plain WebSocket address.
fn gateway_url(endpoint: &str) -> Result<reqwest::Url> {
    if let Some(local) = endpoint.strip_prefix("ws://") {
        let url = reqwest::Url::parse(&format!("ws://{local}/?v={VERSION}"))?;
        return match url.host() {
            Some(url::Host::Ipv4(ip)) if ip.is_loopback() => Ok(url),
            Some(url::Host::Domain("localhost")) => Ok(url),
            _ => bail!("Discord gave a voice server BACKCORD won't connect to"),
        };
    }
    Ok(reqwest::Url::parse(&format!(
        "wss://{endpoint}/?v={VERSION}"
    ))?)
}

/// The heartbeat interval the voice server asks for, in milliseconds, held
/// to a sane range.
fn heartbeat(milliseconds: f64) -> Duration {
    crate::limits::sent_seconds(
        milliseconds / 1000.0,
        Duration::from_secs(1),
        Duration::from_secs(300),
    )
}

pub(crate) use crate::websocket::Socket;

pub(crate) async fn send_json(ws: &mut Socket, op: u8, data: Value) -> Result<()> {
    let text = json!({"op": op, "d": data}).to_string();
    crate::devtools::message(
        crate::devtools::Source::VoiceOut,
        crate::devtools::voice_op(op.into()),
        None,
        Some(op.into()),
        text.len(),
        Some(&data),
    );
    ws.send(Message::text(text)).await?;
    Ok(())
}

async fn send_out(ws: &mut Socket, out: Vec<Out>) -> Result<()> {
    for out in out {
        let message = match out {
            Out::Json(event) => Message::text(serde_json::to_string(&event)?),
            Out::Binary(event) => {
                let bytes = serialize_binary_event(&event).map_err(|error| anyhow!("{error}"))?;
                // DAVE's MLS messages: their op and size, never their keys.
                if let Some(&op) = bytes.first() {
                    crate::devtools::message(
                        crate::devtools::Source::VoiceOut,
                        crate::devtools::voice_op(op.into()),
                        None,
                        Some(op.into()),
                        bytes.len(),
                        None,
                    );
                }
                Message::binary(bytes)
            }
        };
        ws.send(message).await?;
    }
    Ok(())
}

/// The voice gateway closed, with Discord's close code if it gave one:
/// 4014 means this account was disconnected from the call, 4022 that the
/// call ended on this server (moved, kicked, or its channel deleted), 4006
/// that its session is no longer valid.
#[derive(Debug)]
pub(crate) struct Closed {
    pub code: Option<u16>,
    pub reason: String,
}

impl std::fmt::Display for Closed {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.code {
            Some(code) => write!(
                formatter,
                "Discord closed the voice connection ({code}: {})",
                self.reason
            ),
            None => write!(formatter, "Discord closed the voice connection"),
        }
    }
}

impl std::error::Error for Closed {}

/// A message from the voice gateway: its op and data, or a DAVE event.
pub(crate) enum Incoming {
    Json(u64, Value),
    Dave(Event),
}

/// The next message, noting its sequence number for heartbeats to
/// acknowledge: version 8 numbers JSON messages in `seq`, and binary ones in
/// their first two bytes.
pub(crate) async fn receive(ws: &mut Socket, seq: &mut Option<u64>) -> Result<Incoming> {
    loop {
        let Some(message) = ws.next().await else {
            return Err(Closed {
                code: None,
                reason: String::new(),
            }
            .into());
        };
        match message? {
            Message::Text(text) => {
                let value: Value = serde_json::from_str(&text)?;
                if let Some(number) = value["seq"].as_u64() {
                    *seq = Some(number);
                }
                let op = value["op"].as_u64().unwrap_or(u64::MAX);
                if op > crate::changes::LAST_VOICE_OPCODE && op != u64::MAX {
                    crate::changes::voice_opcode(op);
                }
                crate::devtools::message(
                    crate::devtools::Source::VoiceIn,
                    crate::devtools::voice_op(op),
                    value["seq"].as_u64(),
                    Some(op),
                    text.len(),
                    value.get("d"),
                );
                if let Some(event) = dave_json(op, &value["d"]) {
                    return Ok(Incoming::Dave(event));
                }
                return Ok(Incoming::Json(op, value["d"].clone()));
            }
            Message::Binary(bytes) => match binary(&bytes) {
                Ok((number, event)) => {
                    if let Some(&op) = bytes.get(2) {
                        // DAVE's MLS messages: their op and size, never their keys.
                        crate::devtools::message(
                            crate::devtools::Source::VoiceIn,
                            crate::devtools::voice_op(op.into()),
                            Some(number),
                            Some(op.into()),
                            bytes.len(),
                            None,
                        );
                    }
                    *seq = Some(number);
                    return Ok(Incoming::Dave(event));
                }
                Err(error) => {
                    if let Some(&op) = bytes.get(2) {
                        crate::changes::unreadable_voice(op);
                    }
                    tracing::debug!(%error, "unknown binary voice message");
                }
            },
            Message::Close(frame) => {
                return Err(Closed {
                    code: frame.as_ref().map(|frame| u16::from(frame.code)),
                    reason: frame
                        .map(|frame| frame.reason.to_string())
                        .unwrap_or_default(),
                }
                .into());
            }
            _ => {}
        }
    }
}

/// Sends a datagram, or drops it as if lost on the way when the system
/// can't take it now. Windows refuses a send with WSAENOBUFS (10055) while
/// its buffers are full, as a burst of a stream's frame can fill them, and
/// a connected UDP socket reports an earlier ICMP "port unreachable" as
/// WSAECONNRESET (10054) on the next call. Neither ends the connection:
/// retransmissions, error correction and keyframes repair a lost packet, as
/// they do one lost on the network.
pub(crate) async fn send(udp: &UdpSocket, packet: &[u8]) -> std::io::Result<()> {
    match udp.send(packet).await {
        Ok(_) => {
            crate::traffic::sent(packet.len());
            Ok(())
        }
        Err(error) if passing(&error) => {
            crate::traffic::send_failed(full(&error));
            tracing::debug!(error = %error, size = packet.len(), "a datagram was dropped");
            Ok(())
        }
        Err(error) => Err(error),
    }
}

/// What a receive gave: the datagram's length, none for a passing failure
/// ([`send`]'s), or the error that ends the connection.
pub(crate) fn received(result: std::io::Result<usize>) -> std::io::Result<Option<usize>> {
    match result {
        Ok(length) => {
            crate::traffic::received(length);
            Ok(Some(length))
        }
        Err(error) if passing(&error) => {
            crate::traffic::receive_failed();
            tracing::debug!(error = %error, "a receive failed and goes on");
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// A socket failure that passes: buffers full or an ICMP error from earlier.
/// Voice Relay's pump (`voice_relay.rs`) passes the same ones.
pub(crate) fn passing(error: &std::io::Error) -> bool {
    use std::io::ErrorKind;
    full(error)
        || matches!(
            error.kind(),
            ErrorKind::Interrupted | ErrorKind::ConnectionReset | ErrorKind::ConnectionRefused
        )
}

/// A send the socket refused for its buffers being full: it would block.
fn full(error: &std::io::Error) -> bool {
    // ENOBUFS: WSAENOBUFS on Windows, 105 on Linux, 55 on macOS.
    const NO_BUFFERS: i32 = if cfg!(windows) {
        10055
    } else if cfg!(target_os = "macos") {
        55
    } else {
        105
    };
    error.kind() == std::io::ErrorKind::WouldBlock || error.raw_os_error() == Some(NO_BUFFERS)
}

/// DAVE's JSON ops, and who's connected, as the voice model knows them.
/// Its parser for a whole message wants `op` first and nothing after `d`,
/// which version 8's `seq` breaks, so only the data goes through it.
fn dave_json(op: u64, data: &Value) -> Option<Event> {
    use serenity_voice_model::payload::{
        ClientDisconnect, ClientsConnect, DaveExecuteTransition, DavePrepareEpoch,
        DavePrepareTransition,
    };
    let event = match op {
        11 => ClientsConnect::deserialize(data).map(Event::from),
        13 => ClientDisconnect::deserialize(data).map(Event::from),
        21 => DavePrepareTransition::deserialize(data).map(Event::from),
        22 => DaveExecuteTransition::deserialize(data).map(Event::from),
        24 => DavePrepareEpoch::deserialize(data).map(Event::from),
        _ => return None,
    };
    event
        .inspect_err(|error| {
            tracing::warn!(op, %error, "an unreadable voice gateway message");
            changed_dave(op, data);
        })
        .ok()
}

/// Notes what a DAVE message that couldn't be read lacks, for Settings' What
/// Discord changed.
fn changed_dave(op: u64, data: &Value) {
    use crate::changes::{Shape, broken};
    match op {
        11 => broken("voice op 11", data, &[("user_ids", Shape::List)]),
        13 => broken("voice op 13", data, &[("user_id", Shape::Text)]),
        21 => broken(
            "voice op 21",
            data,
            &[
                ("transition_id", Shape::Number),
                ("protocol_version", Shape::Number),
            ],
        ),
        22 => broken("voice op 22", data, &[("transition_id", Shape::Number)]),
        24 => broken(
            "voice op 24",
            data,
            &[
                ("epoch", Shape::Number),
                ("protocol_version", Shape::Number),
            ],
        ),
        _ => {}
    }
}

/// A binary DAVE message and its sequence number. Version 8 puts the number
/// before the opcode; the voice model reads from the opcode on.
fn binary(bytes: &[u8]) -> Result<(u64, Event)> {
    let Some((number, message)) = bytes.split_first_chunk::<2>() else {
        bail!("a binary voice message too short for its sequence number");
    };
    let event = serenity_voice_model::deserialize_binary_event(message)
        .map_err(|error| anyhow!("{error}"))?;
    Ok((u64::from(u16::from_be_bytes(*number)), event))
}

/// The receive buffer a connection's socket asks for. Windows gives a UDP
/// socket 64 KB, less than one 720p keyframe: a camera's frame comes as a
/// burst of packets, and the more it moves the bigger the burst, so while
/// the media loop was busy the end of one overflowed the buffer and was
/// dropped before BACKCORD saw it. Those packets looked lost on the
/// network, and the transport feedback telling the server so had it lower
/// the camera's bitrate just when movement needed more.
const RECEIVE_BUFFER: usize = 4 << 20;

/// A datagram, and when the reader took it off the socket.
pub(crate) struct Arrived {
    pub data: Vec<u8>,
    pub at: std::time::Instant,
}

/// A connection's datagrams, read on a thread of their own the moment they
/// come, each with its arrival time. The media loop also encodes, decrypts
/// and plays, and packets waiting for it were noted as arriving when it got
/// to them: in transport feedback a busy moment looked like a queue
/// growing on the network, and the server's delay-based estimate fell.
pub(crate) struct Inbox {
    arrived: tokio::sync::mpsc::UnboundedReceiver<std::io::Result<Arrived>>,
}

impl Inbox {
    /// Hands `udp` to a reader thread, with a larger receive buffer: the
    /// same socket back to send on, and what it reads. The thread stops
    /// when the inbox goes.
    pub(crate) async fn start(udp: UdpSocket) -> Result<(Arc<UdpSocket>, Self)> {
        let udp = udp.into_std()?;
        widen(&udp);
        let (give, given) = tokio::sync::oneshot::channel();
        let (arrive, arrived) = tokio::sync::mpsc::unbounded_channel();
        std::thread::Builder::new()
            .name("backcord-discord-udp".into())
            .spawn(move || {
                let runtime = match tokio::runtime::Builder::new_current_thread()
                    .enable_io()
                    .build()
                {
                    Ok(runtime) => runtime,
                    Err(error) => {
                        let _ = give.send(Err(error));
                        return;
                    }
                };
                runtime.block_on(async move {
                    // Registered here, with this thread's reactor, which
                    // keeps polling it however busy the media loop is;
                    // the loop's sends on it are woken from here too.
                    let udp = match UdpSocket::from_std(udp) {
                        Ok(udp) => Arc::new(udp),
                        Err(error) => {
                            let _ = give.send(Err(error));
                            return;
                        }
                    };
                    if give.send(Ok(udp.clone())).is_ok() {
                        read(&udp, &arrive).await;
                    }
                });
            })?;
        let udp = given.await.context("the voice socket's reader stopped")??;
        Ok((udp, Self { arrived }))
    }

    /// The next datagram; an error ends the connection.
    pub(crate) async fn recv(&mut self) -> std::io::Result<Arrived> {
        match self.arrived.recv().await {
            Some(arrived) => arrived,
            None => Err(reader_gone()),
        }
    }

    /// A datagram already read, if any.
    pub(crate) fn try_recv(&mut self) -> Option<std::io::Result<Arrived>> {
        match self.arrived.try_recv() {
            Ok(arrived) => Some(arrived),
            Err(tokio::sync::mpsc::error::TryRecvError::Empty) => None,
            Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => Some(Err(reader_gone())),
        }
    }

    /// Whether the reader thread has stopped, as after a receive failed for
    /// good: nothing more will come through this inbox.
    pub(crate) fn ended(&self) -> bool {
        self.arrived.is_closed()
    }
}

/// The way to the voice server leaves this computer from another address
/// now, as after a switch of Wi-Fi or a VPN: `udp`, bound to the old one,
/// may reach nobody. Asks the system for its route; nothing is sent.
fn rerouted(udp: &UdpSocket) -> bool {
    let (Ok(server), Ok(bound)) = (udp.peer_addr(), udp.local_addr()) else {
        return false;
    };
    if let Some(now) = crate::network::pretended_address() {
        return now != bound.ip();
    }
    let any: std::net::SocketAddr = if server.is_ipv4() {
        (std::net::Ipv4Addr::UNSPECIFIED, 0).into()
    } else {
        (std::net::Ipv6Addr::UNSPECIFIED, 0).into()
    };
    std::net::UdpSocket::bind(any)
        .and_then(|probe| {
            probe.connect(server)?;
            probe.local_addr()
        })
        // With no network at all there's nowhere better to connect from.
        .is_ok_and(|now| now.ip() != bound.ip())
}

/// An I/O error, so whoever hears it connects afresh, with a new socket.
fn network_changed() -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::NotConnected,
        "the network changed under the voice connection",
    )
}

/// How long the voice server has to answer after the network changed,
/// before the call asks whether its way there did.
#[cfg(not(test))]
const ANSWERS_WITHIN: Duration = Duration::from_secs(2);
#[cfg(test)]
const ANSWERS_WITHIN: Duration = Duration::from_millis(50);

/// What to do about the network having changed under a connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Look {
    /// Ask the server for a sign of life.
    Ask,
    /// It had its time to give one.
    Judge,
}

/// Notices a network that changed under a connection as the system tells of
/// it. The heartbeats alone took up to two of their intervals: the first to
/// go unanswered, the second to ask why, the call silent meanwhile.
pub(crate) struct Route {
    network: tokio::sync::watch::Receiver<u64>,
    /// When the server's answer is due.
    due: Option<tokio::time::Instant>,
    unanswered: bool,
}

impl Route {
    fn new() -> Self {
        Self {
            network: crate::network::changes(),
            due: None,
            unanswered: false,
        }
    }

    /// Waits until there's something to do about the network: a change
    /// that comes while an answer is due is looked into after it. Cancel
    /// safe.
    pub(crate) async fn changed(&mut self) -> Look {
        if let Some(due) = self.due {
            tokio::time::sleep_until(due).await;
            self.due = None;
            return Look::Judge;
        }
        crate::network::changed(&mut self.network).await;
        self.due = Some(tokio::time::Instant::now() + ANSWERS_WITHIN);
        self.unanswered = true;
        Look::Ask
    }
}

fn reader_gone() -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::BrokenPipe,
        "the voice socket's reader stopped",
    )
}

/// Asks for [`RECEIVE_BUFFER`], and logs what the system gave.
fn widen(udp: &std::net::UdpSocket) {
    let socket = socket2::SockRef::from(udp);
    let before = socket.recv_buffer_size().unwrap_or_default();
    if let Err(error) = socket.set_recv_buffer_size(RECEIVE_BUFFER) {
        tracing::warn!(%error, "couldn't enlarge the voice socket's receive buffer");
    }
    tracing::info!(
        before_kb = before / 1024,
        now_kb = socket.recv_buffer_size().unwrap_or_default() / 1024,
        "the voice socket's receive buffer"
    );
}

/// Reads `udp` until the inbox goes, or a receive fails for good.
async fn read(
    udp: &UdpSocket,
    arrive: &tokio::sync::mpsc::UnboundedSender<std::io::Result<Arrived>>,
) {
    // Room for any datagram: Windows fails a receive that doesn't fit.
    let mut buffer = vec![0u8; 2048];
    loop {
        tokio::select! {
            () = arrive.closed() => return,
            result = udp.recv(&mut buffer) => {
                let at = std::time::Instant::now();
                let arrived = match received(result) {
                    Ok(Some(length)) => Ok(Arrived { data: buffer[..length].to_vec(), at }),
                    Ok(None) => continue,
                    Err(error) => Err(error),
                };
                let failed = arrived.is_err();
                if arrive.send(arrived).is_err() || failed {
                    return;
                }
            }
        }
    }
}

/// How long address discovery waits for an answer before it asks again,
/// and how many times it asks. One lost packet, on the way there or back,
/// no longer ends the connection; a voice server that never answers still
/// fails after five seconds, as it did with a single ask.
const DISCOVERY_WAIT: Duration = Duration::from_secs(1);
const DISCOVERY_ASKS: u32 = 5;

/// Discord's address discovery: the server tells the client its public
/// address and port, which it then selects the protocol with.
pub(crate) async fn discover(udp: &UdpSocket, ssrc: u32) -> Result<(IpAddr, u16)> {
    discover_waiting(udp, ssrc, DISCOVERY_WAIT).await
}

/// Asks up to [`DISCOVERY_ASKS`] times, `wait` apart, and takes the first
/// answer it can read. Anything else that arrives is passed over, so a
/// stray packet can't end the connection either.
pub(crate) async fn discover_waiting(
    udp: &UdpSocket,
    ssrc: u32,
    wait: Duration,
) -> Result<(IpAddr, u16)> {
    let mut request = [0u8; 74];
    request[..2].copy_from_slice(&1u16.to_be_bytes());
    request[2..4].copy_from_slice(&70u16.to_be_bytes());
    request[4..8].copy_from_slice(&ssrc.to_be_bytes());
    // Room for any datagram: Windows fails a receive that doesn't fit.
    let mut answer = [0u8; 1500];
    let mut unreadable = None;
    for ask in 1..=DISCOVERY_ASKS {
        udp.send(&request)
            .await
            .context("couldn't send address discovery to the voice server")?;
        let next = tokio::time::Instant::now() + wait;
        loop {
            let length = match tokio::time::timeout_at(next, udp.recv(&mut answer)).await {
                Err(_) => break,
                Ok(Ok(length)) => length,
                // An ICMP "port unreachable" for an earlier packet, which
                // Windows hands to the next receive on the socket.
                Ok(Err(error))
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionRefused
                    ) =>
                {
                    tracing::debug!(ask, %error, "address discovery: no answer yet");
                    continue;
                }
                Ok(Err(error)) => return Err(error.into()),
            };
            match discovered(&answer[..length]) {
                Ok(found) if ask == 1 => {
                    tracing::debug!("address discovery answered the first ask");
                    return Ok(found);
                }
                Ok(found) => {
                    tracing::info!(
                        "address discovery answered on attempt {ask} of {DISCOVERY_ASKS}"
                    );
                    return Ok(found);
                }
                Err(error) => {
                    tracing::debug!(ask, length, %error, "address discovery passed over a packet");
                    unreadable = Some(error);
                }
            }
        }
    }
    tracing::warn!(
        attempts = DISCOVERY_ASKS,
        "address discovery got no answer after {DISCOVERY_ASKS} attempts"
    );
    let seconds = (wait * DISCOVERY_ASKS).as_secs_f32();
    Err(match unreadable {
        Some(error) => error.context(format!(
            "the voice server's address discovery answer was malformed, after {DISCOVERY_ASKS} tries over {seconds} s"
        )),
        None => anyhow!(
            "the voice server didn't answer address discovery, asked {DISCOVERY_ASKS} times over {seconds} s"
        ),
    })
}

/// The address and port in an address discovery answer.
fn discovered(answer: &[u8]) -> Result<(IpAddr, u16)> {
    let Some(answer) = answer.first_chunk::<74>() else {
        bail!("{} bytes, short of an answer's 74", answer.len());
    };
    if u16::from_be_bytes([answer[0], answer[1]]) != 2 {
        bail!("not an answer");
    }
    let address = &answer[8..72];
    let end = address
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(address.len());
    let ip = std::str::from_utf8(&address[..end])?.parse()?;
    Ok((ip, u16::from_be_bytes([answer[72], answer[73]])))
}

/// Who a connection identifies as, and with which server.
pub(crate) struct Identity {
    pub endpoint: String,
    /// A call's server, or its DM; a stream's RTC server.
    pub server_id: String,
    pub user_id: String,
    pub session_id: String,
    pub token: String,
    /// The video identify announces: a call's camera, or a stream's screen.
    pub streams: Value,
    /// This account, and the DAVE group's id, as far as it's known.
    pub user: u64,
    pub group: u64,
    /// The key this account signs with there, or a new one.
    pub dave_key: Option<crate::dave_keys::Key>,
}

/// A connection after its handshake.
pub(crate) struct Connection {
    pub ws: Socket,
    /// The socket to send on; what arrives comes through [`Self::inbox`].
    pub udp: Arc<UdpSocket>,
    pub inbox: Inbox,
    /// Voice Relay's pump, while the call goes through it.
    pub relay: Option<crate::voice_relay::Relay>,
    /// Quality of Service's mark on what the socket sends.
    _marked: Option<crate::qos::Marked>,
    pub transport: Transport,
    pub dave: Dave,
    pub ssrc: u32,
    pub video: u32,
    pub rtx: u32,
    pub interval: Duration,
    /// The video codec Discord chose, if it said.
    pub codec: Option<Codec>,
    /// Gateway messages that arrived during the handshake.
    pub early: Vec<(u64, Value)>,
    /// The last sequence number the server sent, for heartbeats.
    pub seq: Option<u64>,
    /// The transport encryption agreed, and where the voice server sees
    /// this end, as its IP discovery said.
    pub mode: String,
    pub external: String,
    /// The heartbeats sent since the server last answered one.
    unanswered: u32,
    /// Whether the network changed under it.
    pub route: Route,
}

/// The heartbeats a stream's server may leave unanswered before its
/// connection counts as gone. A call counts its own.
const UNANSWERED: u32 = 3;

impl Connection {
    /// Whether the call's socket is bound to an address the voice server
    /// isn't reached from any more. Voice Relay's is this computer's own.
    fn moved(&self) -> bool {
        self.relay.is_none() && rerouted(&self.udp)
    }

    /// Whether the call went through Voice Relay and its pump has stopped.
    pub fn relay_ended(&self) -> bool {
        self.relay
            .as_ref()
            .is_some_and(crate::voice_relay::Relay::ended)
    }

    /// Identifies, offers `codecs`, and agrees encryption. DAVE starts
    /// knowing `known` are in the call.
    pub async fn open(identity: &Identity, codecs: Value, known: &[u64]) -> Result<Self> {
        let url = gateway_url(&identity.endpoint)?;
        // A stream's worker has no Discord session to have asked for it.
        crate::network::watch();
        let route = Route::new();
        let (noted, started) = crate::devtools::websocket(url.as_str());
        let connecting = websocket::connect(url.as_str(), websocket::VOICE_MESSAGE);
        let connected = timeout(HANDSHAKE, connecting)
            .await
            .context("the voice server didn't answer")
            .and_then(|connected| connected.context("couldn't reach the voice server"));
        crate::devtools::opened(
            noted,
            started,
            connected.as_ref().err().map(|error| format!("{error:#}")),
        );
        let (mut ws, _) = connected?;
        send_json(
            &mut ws,
            0,
            json!({
                "server_id": identity.server_id,
                "user_id": identity.user_id,
                "session_id": identity.session_id,
                "token": identity.token,
                "video": true,
                "streams": identity.streams,
                "max_dave_protocol_version": davey::DAVE_PROTOCOL_VERSION,
            }),
        )
        .await?;

        let mut dave_early = vec![];
        let mut early = vec![];
        let mut seq = None;
        let handshake = async {
            let (mut interval, mut ready) = (None, None);
            while interval.is_none() || ready.is_none() {
                match receive(&mut ws, &mut seq).await? {
                    Incoming::Json(8, hello) => interval = hello["heartbeat_interval"].as_f64(),
                    Incoming::Json(2, data) => ready = Some(data),
                    Incoming::Json(op, data) => early.push((op, data)),
                    Incoming::Dave(event) => {
                        early.extend(departed(&event));
                        dave_early.push(event);
                    }
                }
            }
            let (interval, ready) = (interval.unwrap_or(41_250.0), ready.unwrap_or_default());
            tracing::debug!(%ready, "the voice server is ready");
            let ssrc = ready["ssrc"]
                .as_u64()
                .context("the voice server sent no SSRC")? as u32;
            crate::devtools::event(
                crate::devtools::Kind::Network,
                "media_session_joined",
                "Voice gateway",
                &[
                    ("ssrc", ssrc.to_string()),
                    ("server", url.host_str().unwrap_or_default().to_owned()),
                    ("heartbeat_ms", format!("{interval:.0}")),
                ],
            );
            let ip: IpAddr = ready["ip"]
                .as_str()
                .context("the voice server sent no address")?
                .parse()?;
            let port = ready["port"]
                .as_u64()
                .context("the voice server sent no port")? as u16;
            let modes: Vec<&str> = ready["modes"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            let mode = Transport::MODES
                .into_iter()
                .find(|mode| modes.contains(mode))
                .context("the voice server offers no encryption BACKCORD knows")?;
            // Discord numbers the video SSRCs after the audio one.
            let stream = &ready["streams"][0];
            let video = stream["ssrc"]
                .as_u64()
                .map_or(ssrc.wrapping_add(1), |ssrc| ssrc as u32);
            let rtx = stream["rtx_ssrc"]
                .as_u64()
                .map_or(ssrc.wrapping_add(2), |ssrc| ssrc as u32);

            // Straight, or through Voice Relay's SOCKS5 relay (`voice_relay.rs`).
            let (udp, relay, (address, port)) = crate::voice_relay::connect(ip, port, ssrc).await?;
            send_json(
                &mut ws,
                1,
                json!({
                    "protocol": "udp",
                    "codecs": codecs,
                    "data": {"address": address.to_string(), "port": port, "mode": mode},
                }),
            )
            .await?;
            let session = loop {
                match receive(&mut ws, &mut seq).await? {
                    Incoming::Json(4, session) => break session,
                    Incoming::Json(op, data) => early.push((op, data)),
                    Incoming::Dave(event) => {
                        early.extend(departed(&event));
                        dave_early.push(event);
                    }
                }
            };
            let mut described = session.clone();
            if let Some(fields) = described.as_object_mut() {
                fields.remove("secret_key");
            }
            tracing::debug!(session = %described, "the voice server described the session");
            let key: Vec<u8> = session["secret_key"]
                .as_array()
                .context("the voice server sent no key")?
                .iter()
                .filter_map(|byte| byte.as_u64().map(|byte| byte as u8))
                .collect();
            let mode = session["mode"].as_str().unwrap_or(mode).to_owned();
            let transport = Transport::new(&mode, &key)?;
            let external = std::net::SocketAddr::new(address, port).to_string();
            let version = session["dave_protocol_version"].as_u64().unwrap_or(0) as u16;
            let codec = session["video_codec"].as_str().and_then(Codec::from_name);
            // Discord's clients send a keyframe this often when the server
            // says (docs.discord.food); kept for the encoders, and logged.
            crate::call_video::learn_keyframe_interval(&session);
            anyhow::Ok((
                interval, ssrc, video, rtx, udp, relay, transport, version, codec, mode, external,
            ))
        };
        let (interval, ssrc, video, rtx, udp, relay, transport, version, codec, mode, external) =
            timeout(HANDSHAKE, handshake)
                .await
                .context("the voice server took too long to connect")??;

        let mut dave = Dave::new(identity.user, identity.group);
        dave.sign_with(identity.dave_key.as_ref());
        for &user in known {
            dave.recognise(user);
        }
        for (op, data) in &early {
            let mut text = data.to_string();
            text.truncate(text.floor_char_boundary(400));
            tracing::debug!(op, data = %text, "the voice server said while connecting");
            if let Some(user) = announced(*op, data) {
                dave.recognise(user);
            }
        }
        let (udp, inbox) = Inbox::start(udp).await?;
        // Through Voice Relay the packets go to the relay's pump, on this
        // computer.
        let marked = relay.is_none().then(|| crate::qos::mark(&udp)).flatten();
        send_out(&mut ws, dave.start(version)).await?;
        for event in dave_early {
            send_out(&mut ws, dave.handle(event)).await?;
        }
        tracing::info!(
            dave = version,
            ?codec,
            server = %identity.server_id,
            group = identity.group,
            "connected to a Discord voice server"
        );
        Ok(Self {
            ws,
            udp,
            inbox,
            relay,
            _marked: marked,
            transport,
            dave,
            ssrc,
            video,
            rtx,
            interval: heartbeat(interval),
            codec,
            early,
            seq,
            mode,
            external,
            unanswered: 0,
            route,
        })
    }

    /// Opens the voice gateway again after it dropped, carrying on the same
    /// session: the UDP socket, its keys and DAVE's group stay as they were.
    pub async fn resume(&mut self, identity: &Identity) -> Result<()> {
        // A resumed connection keeps its UDP socket, which reaches nobody
        // once Voice Relay's pump has stopped: the caller connects again.
        if self.relay_ended() {
            // An I/O error, so a stream identifies again rather than ends.
            return Err(reader_gone().into());
        }
        // Nor once its reader has stopped, as when a receive failed with
        // "host unreachable" after a Wi-Fi switch: resumed, the call kept
        // the dead inbox, heard nothing and dropped again until it ended.
        if self.inbox.ended() {
            return Err(reader_gone().into());
        }
        // Nor on another network: the socket stays bound to the old one's
        // address, and the resumed call sent and heard nothing.
        if self.moved() {
            return Err(network_changed().into());
        }
        let url = gateway_url(&identity.endpoint)?;
        let resumed = async {
            let (mut ws, _) = websocket::connect(url.as_str(), websocket::VOICE_MESSAGE).await?;
            send_json(
                &mut ws,
                7,
                json!({
                    "server_id": identity.server_id,
                    "session_id": identity.session_id,
                    "token": identity.token,
                    "seq_ack": self.seq.map_or(-1, |seq| seq as i64),
                }),
            )
            .await?;
            let mut seq = self.seq;
            loop {
                match receive(&mut ws, &mut seq).await? {
                    Incoming::Json(9, _) => break,
                    Incoming::Json(8, hello) => {
                        if let Some(interval) = hello["heartbeat_interval"].as_f64() {
                            self.interval = heartbeat(interval);
                        }
                    }
                    Incoming::Json(op, data) => {
                        // Someone who came meanwhile: unknown to DAVE, the
                        // group left them out, unheard and hearing nothing.
                        if let Some(user) = announced(op, &data) {
                            self.dave.recognise(user);
                        }
                        self.early.push((op, data));
                    }
                    Incoming::Dave(event) => {
                        self.early.extend(departed(&event));
                        let out = self.dave.handle(event);
                        send_out(&mut ws, out).await?;
                    }
                }
            }
            anyhow::Ok((ws, seq))
        };
        let (ws, seq) = timeout(HANDSHAKE, resumed)
            .await
            .context("the voice server took too long to resume")??;
        self.ws = ws;
        self.seq = seq;
        self.unanswered = 0;
        tracing::info!(server = %identity.server_id, "resumed the Discord voice connection");
        Ok(())
    }

    pub async fn heartbeat(&mut self) -> Result<()> {
        // Voice Relay's pump stopped: the socket reaches nobody.
        if self.relay_ended() {
            return Err(reader_gone().into());
        }
        // An answer missing is the first sign of another network, long
        // before the old connection times out.
        if self.unanswered > 0 && self.moved() {
            return Err(network_changed().into());
        }
        if self.unanswered >= UNANSWERED {
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "the voice server stopped answering",
            )
            .into());
        }
        self.unanswered += 1;
        self.beat().await
    }

    /// The network changed: a heartbeat asks whether the server still
    /// answers, and when none came in time and the way there leaves from
    /// another address now, the connection is over. One that still answers
    /// goes on, as with a VPN that only takes the new connections.
    pub async fn look(&mut self, look: Look) -> Result<()> {
        match look {
            Look::Ask if self.relay_ended() => Err(reader_gone().into()),
            Look::Ask => self.beat().await,
            Look::Judge if self.route.unanswered && self.moved() => Err(network_changed().into()),
            Look::Judge => Ok(()),
        }
    }

    async fn beat(&mut self) -> Result<()> {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_millis() as u64);
        send_json(
            &mut self.ws,
            3,
            json!({"t": nonce, "seq_ack": self.seq.map_or(-1, |seq| seq as i64)}),
        )
        .await
    }

    /// The round trip a heartbeat ACK (op 6) measures: from the
    /// heartbeat's nonce, the time it left, until now.
    pub fn acked(data: &Value) -> Option<std::time::Duration> {
        let sent = data["t"].as_u64()?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_millis() as u64;
        Some(std::time::Duration::from_millis(now.checked_sub(sent)?))
    }

    /// Answers DAVE; other messages go back to the caller, and so does
    /// someone leaving, which both need.
    pub async fn handle(&mut self, message: Incoming) -> Result<Option<(u64, Value)>> {
        match message {
            Incoming::Dave(event) => {
                let left = departed(&event);
                let out = self.dave.handle(event);
                send_out(&mut self.ws, out).await?;
                Ok(left)
            }
            Incoming::Json(op, data) => {
                if op == 6 {
                    self.unanswered = 0;
                    self.route.unanswered = false;
                }
                if let Some(user) = announced(op, &data) {
                    self.dave.recognise(user);
                }
                Ok(Some((op, data)))
            }
        }
    }
}

/// Op 13 as it came, when `event` is someone leaving: DAVE's parser takes
/// it, and the media keeps their sound and camera until it hears too.
fn departed(event: &Event) -> Option<(u64, Value)> {
    match event {
        Event::ClientDisconnect(left) => Some((13, json!({"user_id": left.user_id.0.to_string()}))),
        _ => None,
    }
}

/// Someone a voice gateway message says is in the call, for DAVE's check of
/// the people proposed into its group: speaking (5) and video attributes
/// (12) carry one; op 11, which lists them, goes to DAVE itself.
fn announced(op: u64, data: &Value) -> Option<u64> {
    match op {
        5 | 12 => data["user_id"].as_str()?.parse().ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_buffers_and_icmp_errors_drop_a_datagram_but_keep_the_call() {
        let no_buffers = if cfg!(windows) {
            10055
        } else if cfg!(target_os = "macos") {
            55
        } else {
            105
        };
        let full = std::io::Error::from_raw_os_error(no_buffers);
        assert_eq!(received(Err(full)).unwrap(), None);
        let reset = std::io::Error::from(std::io::ErrorKind::ConnectionReset);
        assert_eq!(received(Err(reset)).unwrap(), None);
        assert_eq!(received(Ok(12)).unwrap(), Some(12));
        let gone = std::io::Error::from(std::io::ErrorKind::NotConnected);
        assert!(received(Err(gone)).is_err(), "other failures still end it");
    }

    #[test]
    fn plain_websockets_only_on_this_machine() {
        assert_eq!(
            gateway_url("c-ams.discord.media:443").unwrap().as_str(),
            "wss://c-ams.discord.media/?v=8"
        );
        assert_eq!(
            gateway_url("ws://127.0.0.1:9/voice").unwrap().as_str(),
            "ws://127.0.0.1:9/voice/?v=8"
        );
        assert!(gateway_url("ws://example.com/voice").is_err());
    }

    /// A call's gateway is watched like the main one: opcodes past those
    /// known, binary ones too, and fields gone from those read.
    #[tokio::test]
    async fn call_messages_discord_changed_are_noted() {
        crate::changes::on_this_thread_alone();
        assert!(dave_json(22, &json!({"transition": 7})).is_none());
        crate::changes::unreadable_voice(99);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = async {
            let (stream, _) = listener.accept().await.unwrap();
            let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
            for op in [5, 88] {
                let message = json!({"op": op, "d": {"user_id": "ann"}}).to_string();
                socket.send(Message::text(message)).await.unwrap();
            }
            socket
        };
        let url = format!("ws://{address}");
        let connecting = websocket::connect(url.as_str(), 1 << 20);
        let (connected, _server) = tokio::join!(connecting, server);
        let (mut ws, _) = connected.unwrap();
        for _ in 0..2 {
            receive(&mut ws, &mut None).await.unwrap();
        }
        let mut noted: Vec<String> = crate::changes::list()
            .iter()
            .map(|change| change.what.detail())
            .collect();
        noted.sort();
        assert_eq!(
            noted,
            [
                "op 88",
                "op 99",
                "voice op 22: transition_id, number -> missing"
            ]
        );
    }

    /// As version 8 sends them: `seq` after `d`.
    #[test]
    fn reads_daves_json_messages() {
        let read = |text: &str| {
            let value: Value = serde_json::from_str(text).unwrap();
            dave_json(value["op"].as_u64().unwrap(), &value["d"])
        };
        assert!(matches!(
            read(r#"{"op":22,"d":{"transition_id":7},"seq":12}"#),
            Some(Event::DaveExecuteTransition(execute)) if execute.transition_id == 7
        ));
        assert!(matches!(
            read(r#"{"op":21,"d":{"transition_id":7,"protocol_version":1},"seq":12}"#),
            Some(Event::DavePrepareTransition(prepare)) if prepare.transition_id == 7
        ));
        assert!(matches!(
            read(r#"{"op":24,"d":{"epoch":1,"protocol_version":1},"seq":3}"#),
            Some(Event::DavePrepareEpoch(prepare)) if prepare.epoch == 1
        ));
        assert!(matches!(
            read(r#"{"op":11,"d":{"user_ids":["1","2"]},"seq":3}"#),
            Some(Event::ClientsConnect(connect)) if connect.user_ids.len() == 2
        ));
        assert!(matches!(
            read(r#"{"op":13,"d":{"user_id":"1"},"seq":3}"#),
            Some(Event::ClientDisconnect(disconnect)) if disconnect.user_id.0 == 1
        ));
        assert!(read(r#"{"op":5,"d":{"user_id":"1","ssrc":2},"seq":3}"#).is_none());
    }

    #[test]
    fn reads_binary_messages_after_their_sequence_number() {
        // Sequence 5, op 30 (a welcome) for transition 4.
        let (seq, event) = binary(&[0, 5, 30, 0, 4, 1, 2, 3]).unwrap();
        assert_eq!(seq, 5);
        assert!(
            matches!(&event, Event::DaveMlsWelcome(welcome) if welcome.transition_id == 4 && welcome.welcome == [1, 2, 3]),
            "{event:?}"
        );
        assert!(binary(&[0]).is_err());
    }

    /// A voice server on this machine that passes over the first `lost`
    /// asks, then answers each later one after a stray and a short packet.
    /// Returns its socket's address and the asks it got.
    async fn voice_server(lost: usize) -> (std::net::SocketAddr, std::sync::Arc<Mutex<usize>>) {
        let server = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let address = server.local_addr().unwrap();
        let asks = std::sync::Arc::new(Mutex::new(0));
        let counted = asks.clone();
        tokio::spawn(async move {
            let mut packet = [0u8; 74];
            loop {
                let (length, from) = server.recv_from(&mut packet).await.unwrap();
                assert_eq!(length, 74);
                assert_eq!(packet[..8], [0, 1, 0, 70, 0, 0, 0, 7]);
                *lock(&counted) += 1;
                if *lock(&counted) <= lost {
                    continue;
                }
                server.send_to(&[0x80, 0x78, 0, 1], from).await.unwrap();
                let mut stray = packet;
                stray[1] = 9;
                server.send_to(&stray, from).await.unwrap();
                let mut answer = [0u8; 74];
                answer[..8].copy_from_slice(&[0, 2, 0, 70, 0, 0, 0, 7]);
                answer[8..19].copy_from_slice(b"203.0.113.5");
                answer[72..].copy_from_slice(&50_000u16.to_be_bytes());
                server.send_to(&answer, from).await.unwrap();
            }
        });
        (address, asks)
    }

    async fn client(server: std::net::SocketAddr) -> UdpSocket {
        let udp = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        udp.connect(server).await.unwrap();
        udp
    }

    /// A connection to a voice server on this machine that says people leave
    /// as it opens, and again as it resumes, when someone comes too; its identity, and the server's
    /// ends of both WebSockets once it has.
    async fn connected() -> (
        Connection,
        Identity,
        tokio::task::JoinHandle<impl Send + use<>>,
    ) {
        let (udp, _) = voice_server(0).await;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("ws://{}", listener.local_addr().unwrap());
        let served = tokio::spawn(async move {
            let mode = Transport::MODES[0];
            let (stream, _) = listener.accept().await.unwrap();
            let mut first = tokio_tungstenite::accept_async(stream).await.unwrap();
            first.next().await.unwrap().unwrap();
            for message in [
                json!({"op": 8, "d": {"heartbeat_interval": 41250}}),
                json!({"op": 13, "d": {"user_id": "6"}}),
                json!({"op": 2, "d": {
                    "ssrc": 7, "ip": "127.0.0.1", "port": udp.port(), "modes": [mode], "streams": [],
                }}),
            ] {
                first
                    .send(Message::text(message.to_string()))
                    .await
                    .unwrap();
            }
            first.next().await.unwrap().unwrap();
            for message in [
                json!({"op": 13, "d": {"user_id": "7"}}),
                json!({"op": 4, "d": {
                    "mode": mode, "secret_key": vec![1u8; 32], "dave_protocol_version": 0,
                }}),
                json!({"op": 13, "d": {"user_id": "8"}, "seq": 1}),
            ] {
                first
                    .send(Message::text(message.to_string()))
                    .await
                    .unwrap();
            }
            let (stream, _) = listener.accept().await.unwrap();
            let mut second = tokio_tungstenite::accept_async(stream).await.unwrap();
            second.next().await.unwrap().unwrap();
            for message in [
                json!({"op": 13, "d": {"user_id": "9"}, "seq": 2}),
                json!({"op": 5, "d": {"user_id": "10"}, "seq": 3}),
                json!({"op": 9, "d": null}),
            ] {
                second
                    .send(Message::text(message.to_string()))
                    .await
                    .unwrap();
            }
            (first, second)
        });
        let identity = Identity {
            endpoint,
            server_id: "1".into(),
            user_id: "2".into(),
            session_id: "session".into(),
            token: "token".into(),
            streams: json!([]),
            user: 2,
            group: 1,
            dave_key: None,
        };
        let connection = Connection::open(&identity, json!([]), &[]).await.unwrap();
        (connection, identity, served)
    }

    /// A call on another network was silent until two heartbeats had come
    /// due. The change itself has the server asked, and a socket left on the
    /// old network's address ends the connection when no answer comes; one
    /// that answers, or whose way there didn't change, goes on.
    #[tokio::test]
    async fn a_changed_network_is_looked_into_at_once() {
        let (mut connection, _, _served) = connected().await;
        let soon = Duration::from_secs(5);
        assert!(
            timeout(ANSWERS_WITHIN * 3, connection.route.changed())
                .await
                .is_err(),
            "nothing changed"
        );
        // (the socket is on the old address, the server answers, it goes on)
        let mut cases = vec![(false, false, true)];
        // macOS has no second address of this computer's to be left on.
        if !cfg!(target_os = "macos") {
            cases.extend([(true, true, true), (true, false, false)]);
        }
        for (old, answers, goes_on) in cases {
            if old {
                let server = connection.udp.peer_addr().unwrap();
                let left = UdpSocket::bind("127.0.0.2:0").await.unwrap();
                left.connect(server).await.unwrap();
                connection.udp = Arc::new(left);
            }
            crate::network::nudge();
            let look = timeout(soon, connection.route.changed()).await.unwrap();
            assert_eq!(look, Look::Ask);
            connection.look(look).await.unwrap();
            if answers {
                let answer = Incoming::Json(6, json!({"t": 1}));
                connection.handle(answer).await.unwrap();
            }
            let look = timeout(soon, connection.route.changed()).await.unwrap();
            assert_eq!(look, Look::Judge);
            let judged = connection.look(look).await;
            assert_eq!(judged.is_ok(), goes_on, "{old} {answers}");
            if let Err(error) = judged {
                assert!(error.is::<std::io::Error>(), "{error:#}");
            }
        }
    }

    /// Who leaves is told to the call as well as to DAVE, also when it's
    /// said while the connection opens or resumes.
    #[tokio::test]
    async fn who_leaves_is_told_to_the_call() {
        let (mut connection, identity, served) = connected().await;
        assert_eq!(
            std::mem::take(&mut connection.early),
            [(13, json!({"user_id": "6"})), (13, json!({"user_id": "7"})),]
        );
        let message = receive(&mut connection.ws, &mut connection.seq)
            .await
            .unwrap();
        let told = connection.handle(message).await.unwrap();
        assert_eq!(told, Some((13, json!({"user_id": "8"}))));
        connection.resume(&identity).await.unwrap();
        assert_eq!(
            connection.early,
            [(13, json!({"user_id": "9"})), (5, json!({"user_id": "10"})),]
        );
        assert!(connection.dave.knows(10), "who came while it resumed");
        assert!(!connection.dave.knows(9));
        drop(served.await.unwrap());
    }

    /// A socket bound to the address the server is reached from hasn't
    /// moved; one bound to another has, as after a switch of network.
    #[tokio::test]
    async fn a_socket_on_the_old_networks_address_is_told_apart() {
        let server = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let address = server.local_addr().unwrap();
        assert!(!rerouted(&client(address).await));
        // Not connected anywhere: nothing to tell.
        assert!(!rerouted(&server));
        // Every 127.x.x.x is this computer's, except on macOS, which has
        // only the first.
        if !cfg!(target_os = "macos") {
            let old = UdpSocket::bind("127.0.0.2:0").await.unwrap();
            old.connect(address).await.unwrap();
            assert!(rerouted(&old));
        }
    }

    /// What reaches a connection's socket comes through its inbox, timed
    /// when it was read rather than when the media loop got to it; the
    /// socket handed back still sends, with a larger receive buffer; and
    /// the reader lets go of it when the inbox goes.
    #[tokio::test]
    async fn the_inbox_times_datagrams_as_they_come_off_the_socket() {
        let peer = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let udp = client(peer.local_addr().unwrap()).await;
        let address = udp.local_addr().unwrap();
        let before = socket2::SockRef::from(&udp).recv_buffer_size().unwrap();
        let (udp, mut inbox) = Inbox::start(udp).await.unwrap();
        let widened = socket2::SockRef::from(&*udp).recv_buffer_size().unwrap();
        assert!(widened >= before, "{widened} < {before}");

        let sent = std::time::Instant::now();
        for datagram in [&b"one"[..], b"two", b"three"] {
            peer.send_to(datagram, address).await.unwrap();
        }
        // The media loop is busy meanwhile.
        tokio::time::sleep(Duration::from_millis(200)).await;
        let busy = std::time::Instant::now();
        for datagram in [&b"one"[..], b"two", b"three"] {
            let arrived = timeout(Duration::from_secs(5), inbox.recv())
                .await
                .unwrap()
                .unwrap();
            assert_eq!(arrived.data, datagram);
            assert!(arrived.at >= sent);
            assert!(
                busy.duration_since(arrived.at) >= Duration::from_millis(150),
                "timed when read, not when taken"
            );
        }
        assert!(inbox.try_recv().is_none());

        send(&udp, b"back").await.unwrap();
        let mut answer = [0u8; 16];
        let (length, from) = timeout(Duration::from_secs(5), peer.recv_from(&mut answer))
            .await
            .unwrap()
            .unwrap();
        assert_eq!((&answer[..length], from), (&b"back"[..], address));

        drop(inbox);
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while Arc::strong_count(&udp) > 1 {
            assert!(
                std::time::Instant::now() < until,
                "the reader kept the socket"
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    #[tokio::test]
    async fn address_discovery_asks_again_until_answered() {
        let wait = Duration::from_millis(100);
        for lost in [0, 1, DISCOVERY_ASKS as usize - 1] {
            let (server, asks) = voice_server(lost).await;
            let found = discover_waiting(&client(server).await, 7, wait).await;
            assert_eq!(
                found.unwrap(),
                ("203.0.113.5".parse().unwrap(), 50_000),
                "{lost} lost"
            );
            assert_eq!(*lock(&asks), lost + 1);
        }
    }

    #[tokio::test]
    async fn address_discovery_gives_up_on_a_silent_server() {
        let wait = Duration::from_millis(100);
        let (server, asks) = voice_server(usize::MAX).await;
        let started = std::time::Instant::now();
        let error = discover_waiting(&client(server).await, 7, wait)
            .await
            .unwrap_err();
        let took = started.elapsed();
        assert_eq!(
            error.to_string(),
            "the voice server didn't answer address discovery, asked 5 times over 0.5 s"
        );
        assert!(
            took >= wait * DISCOVERY_ASKS && took < wait * (DISCOVERY_ASKS + 3),
            "{took:?}"
        );
        assert_eq!(*lock(&asks), DISCOVERY_ASKS as usize);
    }

    #[test]
    fn reads_an_address_discovery_answer() {
        let mut answer = [0u8; 74];
        answer[..2].copy_from_slice(&[0, 2]);
        answer[8..11].copy_from_slice(b"::1");
        answer[72..].copy_from_slice(&[1, 2]);
        assert_eq!(discovered(&answer).unwrap(), ("::1".parse().unwrap(), 258));
        assert!(discovered(&answer[..73]).is_err());
        answer[8] = b'x';
        assert!(discovered(&answer).is_err());
        answer[8] = b':';
        answer[1] = 1;
        assert!(discovered(&answer).is_err());
    }
}

/// Broken data for the voice gateway's messages. See broken.rs.
#[cfg(test)]
mod broken_data {
    use super::*;
    use crate::broken::{MIB, throw, throw_json};

    #[test]
    fn broken_data_binary_voice_messages_are_refused() {
        let mut found = vec![0, 2, 0, 70, 0, 0, 0, 1];
        found.extend(b"203.0.113.9");
        found.resize(72, 0);
        found.extend([0x1f, 0x90]);
        // After the sequence number: the external sender, proposals, a
        // commit and a welcome.
        let mut samples = vec![found];
        samples.extend([25u8, 27, 29, 30].map(|op| [&[0, 9, op, 0, 4][..], &[7; 60]].concat()));
        // A group that waits for its welcome meets what does read.
        let mut dave = crate::dave::Dave::new(1, 2);
        dave.start(1);
        throw("voice binary", samples, 16 * MIB, move |data| {
            let _ = discovered(data);
            if let Ok((_, event)) = binary(data) {
                dave.handle(event);
            }
        });
    }

    #[test]
    fn broken_data_voice_messages_are_refused() {
        let samples = vec![
            json!({"op": 11, "d": {"user_ids": ["1", "2"]}}),
            json!({"op": 13, "d": {"user_id": "2"}}),
            json!({"op": 21, "d": {"transition_id": 1, "protocol_version": 1}}),
            json!({"op": 22, "d": {"transition_id": 1}}),
            json!({"op": 24, "d": {"epoch": 1, "protocol_version": 1}}),
        ];
        let mut dave = crate::dave::Dave::new(1, 2);
        throw_json("voice json", samples, 16 * MIB, move |value| {
            let op = value["op"].as_u64().unwrap_or(11);
            announced(op, &value["d"]);
            if let Some(event) = dave_json(op, &value["d"]) {
                departed(&event);
                dave.handle(event);
            }
        });
    }
}
