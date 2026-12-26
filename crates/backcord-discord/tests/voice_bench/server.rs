//! A Discord voice server on loopback: the voice gateway, version 8, as far
//! as two people need it, and a UDP relay between those in one room. Every
//! connection gets the same transport key, so what one sealed the other
//! opens and packets pass as they came. DAVE is off (version 0). As
//! Discord's, it forwards a camera only to those who asked for it (op 15).

use std::{
    collections::{BTreeMap, HashMap},
    net::SocketAddr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
    },
    time::Duration,
};

use backcord_discord::{
    rtp, service,
    stream::{self, StreamServer},
};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::{
    net::{TcpListener, TcpStream, UdpSocket},
    sync::{mpsc, oneshot},
    task::JoinSet,
    time::timeout,
};
use tokio_tungstenite::tungstenite::{Message, protocol::CloseFrame};

use crate::{CHANNEL, GUILD, line::Line, lock};

/// Each connection's audio SSRC, its video and RTX ones after it, never
/// given twice by any server, as another of Discord's gives others.
static SSRCS: AtomicU32 = AtomicU32::new(1000);
const SSRCS_APART: u32 = 10;

/// What a server did so far.
#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    /// Connections that identified.
    pub joined: u32,
    /// Voice packets relayed, and video ones sent again on RTX.
    pub voice: u64,
    pub resent: u64,
    /// Frames [`VoiceServer::spoil`] damaged.
    pub spoiled: u32,
    /// Connections that carried on with op 7.
    pub resumed: u32,
}

pub struct VoiceServer {
    state: Arc<Mutex<State>>,
    port: u16,
    /// Dropped, it ends the server.
    _stop: oneshot::Sender<()>,
}

impl VoiceServer {
    /// Starts one on a thread and ports of its own.
    pub fn start() -> Self {
        let state = Arc::new(Mutex::new(State {
            key: rand::random(),
            ..State::default()
        }));
        let (stop, stopped) = oneshot::channel();
        let (listening, port) = std::sync::mpsc::channel();
        let serving = state.clone();
        std::thread::Builder::new()
            .name("bench-voice-server".into())
            .spawn(move || {
                tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap()
                    .block_on(async move {
                        let gateway = TcpListener::bind("127.0.0.1:0").await.unwrap();
                        let udp = UdpSocket::bind("127.0.0.1:0").await.unwrap();
                        let relayed_at = udp.local_addr().unwrap();
                        listening
                            .send(gateway.local_addr().unwrap().port())
                            .unwrap();
                        tokio::spawn(relay(serving.clone(), udp));
                        tokio::select! {
                            () = accept(serving, gateway, relayed_at) => {}
                            _ = stopped => {}
                        }
                    });
            })
            .unwrap();
        Self {
            state,
            port: port.recv().unwrap(),
            _stop: stop,
        }
    }

    /// Lets `user` into the call over `line`: what Discord's gateway gives.
    pub fn join(&self, user: u64, line: &Line) -> service::VoiceServer {
        service::VoiceServer {
            user_id: user.to_string(),
            session_id: "bench-session".into(),
            token: self.pass(user, line),
            endpoint: self.endpoint(),
        }
    }

    /// Lets `user` send or watch `streamer`'s stream over `line`.
    pub fn stream(&self, streamer: u64, user: u64, line: &Line) -> StreamServer {
        StreamServer {
            stream_key: stream::key(GUILD, CHANNEL, &streamer.to_string()),
            user_id: user.to_string(),
            session_id: "bench-session".into(),
            rtc_server_id: format!("90{streamer}"),
            token: self.pass(user, line),
            endpoint: self.endpoint(),
            dave_key: None,
        }
    }

    /// Closes `user`'s connections with Discord's close `code`.
    pub fn close(&self, user: u64, code: u16) {
        let state = lock(&self.state);
        for session in state.sessions.values() {
            if session.user == user {
                hang_up(&session.out, code);
            }
        }
    }

    /// Drops `user`'s gateway connections with no word, as a network that
    /// fails does. Their sessions wait to be resumed.
    pub fn cut(&self, user: u64) {
        for session in lock(&self.state).sessions.values_mut() {
            if session.user == user {
                session.cut = true;
                let _ = session.out.send(None);
            }
        }
    }

    /// Keeps the video on its way to `viewer` from now on, or lets what comes
    /// after pass; what it kept waits for [`Self::release`].
    pub fn hold(&self, viewer: u64, on: bool) {
        lock(&self.state).holding.entry(viewer).or_default().on = on;
    }

    /// The datagrams kept from `viewer`.
    pub fn held(&self, viewer: u64) -> usize {
        lock(&self.state)
            .holding
            .get(&viewer)
            .map_or(0, |holding| holding.kept.len())
    }

    /// Sends `viewer` what was kept, all at once, before the next datagram
    /// anyone sends.
    pub fn release(&self, viewer: u64) {
        let mut state = lock(&self.state);
        if let Some(holding) = state.holding.remove(&viewer) {
            state.late.extend(holding.kept);
        }
    }

    /// Hears nothing more from `user`'s connections, as when the network
    /// under them changed: they stay open, and nothing answers.
    pub fn deafen(&self, user: u64) {
        for session in lock(&self.state).sessions.values_mut() {
            if session.user == user {
                session.deaf = true;
                session.described = false;
                session.udp = None;
            }
        }
    }

    /// Damages the next `frames` H264 frames on their way to `viewer`, past
    /// what asking for the missing packet again repairs.
    pub fn spoil(&self, viewer: u64, frames: u32) {
        lock(&self.state).spoiling.entry(viewer).or_default().left += frames;
    }

    pub fn stats(&self) -> Stats {
        lock(&self.state).stats
    }

    fn endpoint(&self) -> String {
        format!("ws://127.0.0.1:{}", self.port)
    }

    /// A token that lets `user` in, over `line`.
    fn pass(&self, user: u64, line: &Line) -> String {
        let mut state = lock(&self.state);
        let token = format!("bench-token-{}", state.passes.len());
        let pass = Pass {
            user,
            line: line.clone(),
        };
        state.passes.insert(token.clone(), pass);
        token
    }
}

/// What a connection is sent; nothing for dropping it without a word.
type Out = mpsc::UnboundedSender<Option<Message>>;

fn send(out: &Out, op: u8, data: &Value) {
    let text = json!({"op": op, "d": data}).to_string();
    let _ = out.send(Some(Message::text(text)));
}

fn hang_up(out: &Out, code: u16) {
    let _ = out.send(Some(Message::Close(Some(CloseFrame {
        code: code.into(),
        reason: "the bench says so".into(),
    }))));
}

#[derive(Clone)]
struct Pass {
    user: u64,
    line: Line,
}

/// One connection past identify.
struct Session {
    user: u64,
    /// The server id it identified with: a call's, or a stream's.
    room: String,
    /// What it identified with, and resumes with.
    token: String,
    out: Out,
    /// Its gateway connection was cut ([`VoiceServer::cut`]).
    cut: bool,
    /// Its line, which goes with it.
    _line: JoinSet<()>,
    /// Where its datagrams come from, once address discovery said.
    udp: Option<SocketAddr>,
    /// It has its session description, and hears of the others.
    described: bool,
    /// See [`VoiceServer::deafen`].
    deaf: bool,
    /// Its last op 12, as the others are told it.
    video: Value,
    /// Its last op 15.
    wants: Value,
}

impl Session {
    /// Whether it asked for the video on `ssrc`.
    fn wants(&self, ssrc: u32) -> bool {
        let named = &self.wants[ssrc.to_string()];
        let quality = if named.is_null() {
            &self.wants["any"]
        } else {
            named
        };
        quality.as_u64().is_some_and(|quality| quality > 0)
    }
}

/// Frames being damaged: each loses its second packet, and every resend.
#[derive(Default)]
struct Spoil {
    left: u32,
    timestamps: Vec<u32>,
    /// The packets of the last one so far.
    packets: u32,
}

impl Spoil {
    fn takes(&mut self, payload_type: u8, timestamp: u32) -> bool {
        if payload_type == rtp::H264_RTX {
            return self.timestamps.contains(&timestamp);
        }
        if self.timestamps.last() != Some(&timestamp) {
            if self.left == 0 {
                return false;
            }
            self.left -= 1;
            self.timestamps.push(timestamp);
            self.packets = 0;
        }
        self.packets += 1;
        self.packets == 2
    }
}

/// Video kept from a viewer ([`VoiceServer::hold`]).
#[derive(Default)]
struct Holding {
    on: bool,
    kept: Vec<(SocketAddr, Vec<u8>)>,
}

#[derive(Default)]
struct State {
    key: [u8; 32],
    passes: HashMap<String, Pass>,
    /// By audio SSRC: the latest connection last.
    sessions: BTreeMap<u32, Session>,
    spoiling: HashMap<u64, Spoil>,
    holding: HashMap<u64, Holding>,
    /// Kept before, to go out now.
    late: Vec<(SocketAddr, Vec<u8>)>,
    stats: Stats,
}

impl State {
    /// Tells everyone else in `ssrc`'s room.
    fn tell(&self, ssrc: u32, op: u8, data: &Value) {
        let Some(teller) = self.sessions.get(&ssrc) else {
            return;
        };
        for (other, session) in &self.sessions {
            if *other != ssrc && session.described && session.room == teller.room {
                send(&session.out, op, data);
            }
        }
    }

    /// Takes in what the connection `ssrc` said.
    fn hear(&mut self, ssrc: u32, op: u64, mut data: Value) {
        let Some(session) = self.sessions.get_mut(&ssrc).filter(|session| !session.deaf) else {
            return;
        };
        match op {
            1 => {
                session.described = true;
                let description = json!({
                    "mode": data["data"]["mode"],
                    "secret_key": self.key,
                    "dave_protocol_version": 0,
                    "audio_codec": "opus",
                    "video_codec": "H264",
                });
                send(&session.out, 4, &description);
                self.introduce(ssrc);
            }
            3 => send(&session.out, 6, &json!({"t": data["t"]})),
            5 | 12 => {
                data["user_id"] = json!(session.user.to_string());
                if op == 12 {
                    session.video.clone_from(&data);
                }
                self.tell(ssrc, op as u8, &data);
            }
            15 => session.wants = data,
            _ => {}
        }
    }

    /// Tells the connection `ssrc` of those in its room, and them of it.
    fn introduce(&self, ssrc: u32) {
        let Some(new) = self.sessions.get(&ssrc) else {
            return;
        };
        for (other, session) in &self.sessions {
            if *other == ssrc || !session.described || session.room != new.room {
                continue;
            }
            for (to, about) in [(new, session), (session, new)] {
                send(&to.out, 11, &json!({"user_ids": [about.user.to_string()]}));
                send(&to.out, 12, &about.video);
            }
        }
    }

    /// Gives the session cut before that `token` names back to its owner,
    /// now on `out`, and tells them again of the others.
    fn resume(&mut self, token: &str, out: &Out) -> Option<u32> {
        let (&ssrc, session) = self
            .sessions
            .iter_mut()
            .find(|(_, session)| session.cut && session.token == token)?;
        session.cut = false;
        session.out = out.clone();
        self.stats.resumed += 1;
        send(out, 9, &Value::Null);
        self.introduce(ssrc);
        Some(ssrc)
    }

    /// The connection `ssrc` ended.
    fn leave(&mut self, ssrc: u32) {
        let Some(gone) = self.sessions.get(&ssrc) else {
            return;
        };
        // Back already on another connection, they haven't left.
        let back = self.sessions.iter().any(|(other, session)| {
            *other != ssrc && session.user == gone.user && session.room == gone.room
        });
        if !back {
            self.tell(ssrc, 13, &json!({"user_id": gone.user.to_string()}));
        }
        self.sessions.remove(&ssrc);
    }

    /// Where `datagram`, come from `from`, goes.
    fn route(
        &mut self,
        transport: &rtp::Transport,
        from: SocketAddr,
        datagram: &[u8],
    ) -> Vec<SocketAddr> {
        let State {
            sessions,
            spoiling,
            holding,
            stats,
            ..
        } = self;
        let Some((&sender, room)) = sessions
            .iter()
            .find(|(_, session)| session.udp == Some(from))
            .map(|(ssrc, session)| (ssrc, session.room.as_str()))
        else {
            return vec![];
        };
        let word = |bytes: &[u8], at: usize| {
            bytes
                .get(at..at + 4)
                .and_then(|word| word.try_into().ok())
                .map(u32::from_be_bytes)
        };
        let others = sessions
            .iter()
            .filter(|&(&ssrc, session)| ssrc != sender && session.room == room);
        if rtp::is_rtcp(datagram) {
            let Some(plain) = transport.open(datagram, rtp::RTCP_CLEAR) else {
                return vec![];
            };
            // A sender report goes to everyone; any other is about someone's
            // media, and goes to them.
            let about = (plain[1] != 200).then(|| word(&plain, 8)).flatten();
            return others
                .filter(|&(&ssrc, _)| {
                    plain[1] == 200
                        || about.is_some_and(|about| (ssrc..ssrc + SSRCS_APART).contains(&about))
                })
                .filter_map(|(_, session)| session.udp)
                .collect();
        }
        // A keepalive goes nowhere.
        let (Some(_), Some(timestamp)) = (rtp::rtp_clear_len(datagram), word(datagram, 4)) else {
            return vec![];
        };
        let payload_type = datagram[1] & 0x7f;
        let voice = payload_type == rtp::OPUS;
        if voice {
            stats.voice += 1;
        } else if payload_type == rtp::H264_RTX {
            stats.resent += 1;
        }
        let mut to = vec![];
        for (_, session) in others {
            // The video's SSRC, for its resends too.
            if !voice && !session.wants(sender + 1) {
                continue;
            }
            if !voice
                && let Some(spoil) = spoiling.get_mut(&session.user)
                && spoil.takes(payload_type, timestamp)
            {
                stats.spoiled += u32::from(payload_type == rtp::H264);
                continue;
            }
            if !voice
                && let Some(holding) = holding.get_mut(&session.user)
                && holding.on
            {
                let udp = session.udp.into_iter();
                holding.kept.extend(udp.map(|to| (to, datagram.to_vec())));
                continue;
            }
            to.extend(session.udp);
        }
        to
    }
}

async fn accept(state: Arc<Mutex<State>>, gateway: TcpListener, relayed_at: SocketAddr) {
    loop {
        if let Ok((stream, _)) = gateway.accept().await {
            let _ = stream.set_nodelay(true);
            tokio::spawn(serve(state.clone(), stream, relayed_at));
        }
    }
}

/// One voice gateway connection, until either side closes it.
async fn serve(state: Arc<Mutex<State>>, stream: TcpStream, relayed_at: SocketAddr) {
    let Ok(mut socket) = tokio_tungstenite::accept_async(stream).await else {
        return;
    };
    let (out, mut outgoing) = mpsc::unbounded_channel();
    send(&out, 8, &json!({"heartbeat_interval": 5000}));
    let mut session = None;
    loop {
        tokio::select! {
            Some(message) = outgoing.recv() => {
                // Cut: gone without a close frame, its session kept.
                let Some(message) = message else { return };
                let last = matches!(message, Message::Close(_));
                if socket.send(message).await.is_err() || last {
                    break;
                }
            }
            message = socket.next() => {
                let text = match message {
                    Some(Ok(Message::Text(text))) => text,
                    Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                    Some(Ok(_)) => continue,
                };
                let Ok(said) = serde_json::from_str::<Value>(&text) else {
                    continue;
                };
                let op = said["op"].as_u64().unwrap_or(u64::MAX);
                match (op, session) {
                    (0, None) => {
                        session = identify(&state, &said["d"], &out, relayed_at).await;
                    }
                    // Only one that was cut is kept to resume.
                    (7, None) => {
                        let token = said["d"]["token"].as_str().unwrap_or_default();
                        session = lock(&state).resume(token, &out);
                        if session.is_none() {
                            hang_up(&out, 4006);
                        }
                    }
                    (_, Some(ssrc)) => lock(&state).hear(ssrc, op, said["d"].clone()),
                    _ => {}
                }
            }
        }
    }
    if let Some(ssrc) = session {
        lock(&state).leave(ssrc);
    }
    // Reads on until the client is gone too: closed with something unread,
    // the socket would be reset and the close code lost.
    let _ = timeout(Duration::from_secs(1), async {
        while let Some(Ok(_)) = socket.next().await {}
    })
    .await;
}

/// Lets in whoever has a token: their line starts, and op 2 names it as the
/// server's address.
async fn identify(
    state: &Mutex<State>,
    data: &Value,
    out: &Out,
    relayed_at: SocketAddr,
) -> Option<u32> {
    let token = data["token"].as_str().unwrap_or_default();
    let pass = lock(state).passes.get(token).cloned();
    let Some(pass) = pass else {
        hang_up(out, 4004);
        return None;
    };
    let mut line = JoinSet::new();
    let port = pass.line.carry(relayed_at, &mut line).await;
    let ssrc = SSRCS.fetch_add(SSRCS_APART, Ordering::Relaxed);
    let session = Session {
        user: pass.user,
        room: data["server_id"].as_str().unwrap_or_default().to_owned(),
        token: token.to_owned(),
        out: out.clone(),
        cut: false,
        _line: line,
        udp: None,
        described: false,
        deaf: false,
        video: json!({
            "user_id": pass.user.to_string(),
            "audio_ssrc": ssrc, "video_ssrc": 0, "rtx_ssrc": 0, "streams": [],
        }),
        wants: Value::Null,
    };
    {
        let mut state = lock(state);
        state.stats.joined += 1;
        // One cut before and never resumed gives way.
        state
            .sessions
            .retain(|_, old| !(old.cut && old.user == session.user && old.room == session.room));
        state.sessions.insert(ssrc, session);
    }
    let ready = json!({
        "ssrc": ssrc,
        "ip": "127.0.0.1",
        "port": port,
        "modes": [rtp::Transport::MODES[0]],
        "streams": [{
            "type": "video", "rid": rtp::STREAM_RID, "ssrc": ssrc + 1, "rtx_ssrc": ssrc + 2,
            "active": false, "quality": 100,
        }],
    });
    send(out, 2, &ready);
    Some(ssrc)
}

/// Answers address discovery, and relays the rest.
async fn relay(state: Arc<Mutex<State>>, udp: UdpSocket) {
    let key = lock(&state).key;
    let transport = rtp::Transport::new(rtp::Transport::MODES[0], &key).unwrap();
    let mut buffer = vec![0u8; 2048];
    loop {
        let (length, from) = match udp.recv_from(&mut buffer).await {
            Ok(received) => received,
            // Windows' word of an earlier send to a line that has gone.
            Err(_) => {
                tokio::time::sleep(Duration::from_millis(1)).await;
                continue;
            }
        };
        let datagram = &buffer[..length];
        if length == 74 && datagram[..2] == [0, 1] {
            let ssrc = u32::from_be_bytes([datagram[4], datagram[5], datagram[6], datagram[7]]);
            if let Some(session) = lock(&state).sessions.get_mut(&ssrc) {
                session.udp = Some(from);
            }
            let _ = udp.send_to(&discovered(ssrc, from), from).await;
            continue;
        }
        let (to, late) = {
            let mut state = lock(&state);
            let late = std::mem::take(&mut state.late);
            (state.route(&transport, from, datagram), late)
        };
        for (to, late) in late {
            let _ = udp.send_to(&late, to).await;
        }
        for to in to {
            let _ = udp.send_to(datagram, to).await;
        }
    }
}

/// The answer to address discovery: `ssrc` comes from `from`.
fn discovered(ssrc: u32, from: SocketAddr) -> [u8; 74] {
    let mut answer = [0u8; 74];
    answer[..4].copy_from_slice(&[0, 2, 0, 70]);
    answer[4..8].copy_from_slice(&ssrc.to_be_bytes());
    let address = from.ip().to_string();
    answer[8..8 + address.len()].copy_from_slice(address.as_bytes());
    answer[72..].copy_from_slice(&from.port().to_be_bytes());
    answer
}
