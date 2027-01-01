//! A call's media connection: this account's microphone out as Opus, and
//! everyone else's in, decoded per speaker for BACKCORD to mix; and cameras
//! both ways (`call_video.rs`). It runs on a thread of its own with a small
//! runtime, as a Go Live stream does, over the same voice connection
//! (`voice_connection.rs`).

use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use anyhow::Result;
use serde_json::{Value, json};
use tokio::{
    sync::{mpsc, oneshot},
    time::{Instant, MissedTickBehavior},
};

use crate::{
    call_stats::{Arrivals, CallStats, PING_EVERY, Reported},
    call_video::{self, Camera, Receiving, VideoOut},
    dave::Dave,
    opus, rtp,
    voice::{FRAME, Listener, Surplus},
    voice_connection::{Closed, Connection, Identity, lock, receive, send_json},
};

/// The microphone's bit rate and mode: stereo at 128 kbit/s in Opus's music
/// mode, as songbird sent it when it ran calls, and as BACKCORD's voice
/// processing was tuned with.
const BITRATE: i32 = 128_000;
/// What a call sends with while its packets get lost; see [`Lossy`].
const LOSSY_BITRATE: i32 = 64_000;
/// After this many frames, a second, with the same sound in both channels,
/// as a microphone alone gives, Opus encodes one channel for both: what's
/// heard is the same, for about two thirds of the work. The first frame
/// that differs (a sound from SoundPad) is stereo again.
const ALIKE: u32 = 50;
/// 20 ms of Opus silence, which Discord's clients send five of when they
/// stop talking.
const SILENCE: [u8; 3] = [0xf8, 0xff, 0xfe];
const SILENT_FRAMES: u8 = 5;
/// Op 5's flag for a microphone.
const MICROPHONE: u8 = 1;
/// Op 5's flag for a microphone sent with Priority Speaker.
const PRIORITY: u8 = crate::priority::FLAG as u8;
/// How often UDP carries a keepalive, so a quiet connection stays open
/// through NAT, as songbird, which ran calls before, sent one.
const KEEPALIVE: Duration = Duration::from_secs(5);
/// A speaker's audio starts playing once this many packets wait: 60 ms.
const START: usize = 3;
/// At most this many packets wait, 400 ms; beyond, the oldest go, so a
/// stall never turns into lasting delay.
const MOST: usize = 20;
/// The most a speaker's cushion grows to as their packets come late:
/// 200 ms, as far as a jittery Wi-Fi or mobile link needs.
const LATEST: usize = 10;
/// A cushion grown for late packets gives back a frame after this long with
/// none late, as WebRTC's NetEq lets its target delay down slowly.
const CALM: Duration = Duration::from_secs(10);
/// A speaker missing this many packets in a row has stopped: 100 ms.
const GONE: u8 = 5;
/// A decoded frame quieter than this, in mean square of full scale, can be
/// skipped unheard: -50 dBFS. The end of a word, such as an "s" or a
/// vowel dying away, is often quieter than -40 dBFS, and skipping it cut
/// the word short.
const QUIET: f32 = 1e-5;
/// A frame skipped fades into the next over this many samples per channel,
/// 5 ms, so the skip doesn't click.
const SPLICE: usize = FRAME / 4;
/// At most this many datagrams waiting in the socket are read before a
/// tick plays: after a stall, several speakers' audio and a camera's video,
/// as they came.
const CATCH_UP: usize = 64;
/// And for at most this long, a tenth of a tick, so however much a packet
/// costs to read, the next tick's microphone isn't held up. What's left is
/// read between ticks.
const CATCH_UP_TIME: Duration = Duration::from_millis(2);
/// A speaker heard from no more in this long gives up their decoder.
const FORGET: Duration = Duration::from_secs(10);
/// A tick this late means the call stalled rather than woke late: its
/// schedule starts again from now instead of rushing out what it missed.
const STALLED: Duration = Duration::from_millis(100);
/// While a speaker's audio is dropped for one reason, it's logged again
/// after this many more packets: 10 s.
const STILL_DROPPING: u32 = 500;
/// The most SSRCs whose audio is dropped that a call keeps count of.
const MAX_DROPPED: usize = 64;
/// Gateway drops in a row that resuming or reconnecting may follow.
const RETRIES: u32 = 3;
/// How long a connection holds before its drop no longer counts with
/// those before.
const STEADY: Duration = Duration::from_secs(60);
/// How much longer each resume after the first waits.
const RESUME_WAIT: Duration = Duration::from_secs(1);
/// How often the call's audio is summed up in the log, at debug level.
const DIAGNOSE_EVERY: Duration = Duration::from_secs(5);
/// Ticks' lateness is counted in steps of this many microseconds, up to
/// 32 ms; the last step counts any later.
const LATE_STEP: u64 = 250;
const LATE_STEPS: usize = 128;
/// Ticks the microphone had no whole frame for are logged once, then every
/// this many, 5 s of them.
const SHORT_LOGGED: u32 = 250;

/// What the microphone sends: written by BACKCORD, read every 20 ms.
pub(crate) struct Sending {
    pub buffer: Arc<Mutex<VecDeque<f32>>>,
    pub playing: Arc<AtomicBool>,
    /// Samples dropped from the buffer as too old, counted by its writer.
    pub dropped: Arc<AtomicU64>,
    /// Samples of those waiting its writer is still to catch up on.
    pub late: Arc<AtomicU64>,
}

/// Lets go of the microphone's next frame if `surplus` finds one to spare, as
/// when its clock runs faster than the call's. The `late` samples that its
/// voice gate is catching up on aren't spare: both cut the same delay, and
/// twice as much of the voice went.
fn cut_surplus(surplus: &mut Surplus, buffer: &mut VecDeque<f32>, late: usize) {
    surplus.note(buffer.len().saturating_sub(late) / FRAME);
    if surplus.skips(|| {
        let next = buffer.iter().take(FRAME);
        next.map(|sample| sample * sample).sum::<f32>() / (FRAME as f32) < QUIET
    }) {
        let gone = FRAME.min(buffer.len());
        buffer.drain(..gone);
    }
}

/// Orders for a running call.
pub(crate) enum Order {
    /// Connect to another voice server, as for another channel.
    Move(Identity, oneshot::Sender<Result<()>>),
    /// Send the camera's frames, or stop.
    Film(Option<Camera>),
    /// Ask for these people's cameras, at a quality from 0 to 100 and the
    /// pixels they show at; no others.
    Want(HashMap<u64, (u8, u32)>),
    Leave,
}

/// Starts a call on a thread of its own. The receiver says whether the
/// first connection succeeded.
pub(crate) fn start(
    identity: Identity,
    listener: Arc<dyn Listener>,
    sending: Arc<Mutex<Option<Sending>>>,
    video: VideoOut,
    stats: Arc<CallStats>,
) -> Result<(mpsc::UnboundedSender<Order>, oneshot::Receiver<Result<()>>)> {
    let (orders, ordered) = mpsc::unbounded_channel();
    let (ready, connected) = oneshot::channel();
    std::thread::Builder::new()
        .name("backcord-discord-call".into())
        .spawn(move || {
            listener.on_call_thread();
            let runtime = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime,
                Err(error) => {
                    let _ = ready.send(Err(error.into()));
                    return;
                }
            };
            runtime.block_on(run(
                identity, listener, sending, video, stats, ordered, ready,
            ));
            // However the call ended, Priority Speaker's state goes with it,
            // so the next call doesn't duck everyone for it.
            crate::priority::clear();
        })?;
    Ok((orders, connected))
}

/// Why the media loop stopped.
#[expect(
    clippy::large_enum_variant,
    reason = "one at a time, matched where it's returned"
)]
enum Ended {
    Left,
    Moved(Identity, oneshot::Sender<Result<()>>),
    Dropped(anyhow::Error),
}

async fn run(
    mut identity: Identity,
    listener: Arc<dyn Listener>,
    sending: Arc<Mutex<Option<Sending>>>,
    video: VideoOut,
    stats: Arc<CallStats>,
    mut orders: mpsc::UnboundedReceiver<Order>,
    ready: oneshot::Sender<Result<()>>,
) {
    // Given up while it connects, as when the account leaves, it ends there.
    // No order but that comes before it has connected.
    let opened = unless_called(
        Connection::open(&identity, codecs(), &[]),
        &mut orders,
        &mut Vec::new(),
    )
    .await;
    let mut connection = match opened {
        Ok(Ok(connection)) => {
            let _ = ready.send(Ok(()));
            connection
        }
        Ok(Err(error)) => {
            let _ = ready.send(Err(error));
            return;
        }
        Err(_) => return,
    };
    let mut media = match Media::new(video, stats.clone()) {
        Ok(media) => media,
        Err(error) => {
            listener.disconnected(&format!("{error:#}"));
            return;
        }
    };
    let mut drops = 0;
    // What came of a drop: an order heard while the call had no connection,
    // or why connecting again failed.
    let mut next = None;
    loop {
        let up = std::time::Instant::now();
        let mut ended = match next.take() {
            Some(ended) => ended,
            None => {
                stats.set_reconnecting(false);
                media
                    .run(&mut connection, &listener, &sending, &mut orders)
                    .await
            }
        };
        // Until the media runs again, the call has no connection, which its
        // window says.
        stats.set_reconnecting(!matches!(ended, Ended::Left));
        // Disconnected from the call (4014), or the call terminated on
        // this server (4022, as when a bot that makes rooms moves the
        // account): kicked from voice, or moved to a channel on another
        // voice server, which Discord names just after. Neither resumes; the
        // call waits a while for the move before it ends.
        if let Ended::Dropped(error) = &ended
            && matches!(closed(error), Some(4014 | 4022))
        {
            listener.disconnected(&format!("{error:#}"));
            ended = media.wait_for_move(&connection, &mut orders).await;
        }
        match ended {
            Ended::Left => {
                let _ = connection.ws.close(None).await;
                return;
            }
            Ended::Moved(mut to, mut reply) => {
                let _ = connection.ws.close(None).await;
                loop {
                    let mut held = Vec::new();
                    let opened =
                        unless_called(Connection::open(&to, codecs(), &[]), &mut orders, &mut held)
                            .await;
                    for order in held {
                        media.keep(order, connection.video);
                    }
                    match opened {
                        Ok(Ok(moved)) => {
                            connection = moved;
                            identity = to;
                            media.reset();
                            drops = 0;
                            let _ = reply.send(Ok(()));
                            break;
                        }
                        // The server named for a move had gone stale by the
                        // time it was reached, as when Discord names it before
                        // a bot's move ends the old call: the call waits for
                        // the one its owner asks Discord for next. It waits
                        // as well when the server can't be reached.
                        Ok(Err(error)) => {
                            let reason = format!("{error:#}");
                            let _ = reply.send(Err(error));
                            match media.wait_for_move(&connection, &mut orders).await {
                                Ended::Moved(next, next_reply) => (to, reply) = (next, next_reply),
                                Ended::Left => return,
                                Ended::Dropped(_) => {
                                    listener.disconnected(&reason);
                                    return;
                                }
                            }
                        }
                        // Moved again meanwhile, it goes straight there.
                        Err(called) => match *called {
                            Ended::Moved(next, next_reply) => (to, reply) = (next, next_reply),
                            Ended::Left | Ended::Dropped(_) => return,
                        },
                    }
                }
            }
            Ended::Dropped(error) => {
                // Drops count in a row: a connection that held a while starts
                // the count again, so a long call survives the odd blip.
                if up.elapsed() >= STEADY {
                    drops = 0;
                }
                drops += 1;
                // The session ended: final, unless Discord moves the call
                // to another voice server meanwhile.
                if closed(&error) == Some(4006) || drops > RETRIES {
                    listener.disconnected(&format!("{error:#}"));
                    // Its owner leaves sooner when nothing is coming; with
                    // Discord's gateway away too, it waits up to a minute and
                    // then asks where the call is.
                    let ended = media
                        .wait(Duration::from_secs(90), &connection, &mut orders)
                        .await;
                    next = Some(ended.unwrap_or(Ended::Left));
                    continue;
                }
                tracing::info!(
                    error = format!("{error:#}"),
                    "the call's voice connection dropped"
                );
                // The first try goes at once, so a blip passes unheard; the
                // rest wait longer each time, rather than hammering a voice
                // server that's struggling. Leaving or moving meanwhile
                // doesn't wait for them.
                if drops > 1 {
                    let wait = RESUME_WAIT * (drops - 1);
                    next = media.wait(wait, &connection, &mut orders).await;
                    if next.is_some() {
                        continue;
                    }
                }
                let mut held = Vec::new();
                let again = unless_called(
                    reconnect(&mut connection, &identity, &error),
                    &mut orders,
                    &mut held,
                )
                .await;
                match again {
                    Ok(Ok(None)) => {}
                    Ok(Ok(Some(again))) => {
                        connection = again;
                        media.reset();
                    }
                    // As in an outage: the next try waits longer.
                    Ok(Err(again)) => next = Some(Ended::Dropped(again)),
                    Err(called) => next = Some(*called),
                }
                for order in held {
                    media.keep(order, connection.video);
                }
            }
        }
    }
}

/// Brings the call back after `error` dropped it: none when `connection`
/// resumed in place, or a new connection when it couldn't.
async fn reconnect(
    connection: &mut Connection,
    identity: &Identity,
    error: &anyhow::Error,
) -> Result<Option<Connection>> {
    // The UDP socket failed, not the gateway: resuming keeps that socket, so
    // the call connects afresh, with a new one, as Go Live does.
    let resumed = if socket_failed(error) {
        Err(anyhow::anyhow!("the call's UDP socket failed"))
    } else {
        connection.resume(identity).await
    };
    let Err(resume) = resumed else {
        return Ok(None);
    };
    tracing::info!(
        error = format!("{resume:#}"),
        "couldn't resume the call; connecting again"
    );
    Connection::open(identity, codecs(), &[]).await.map(Some)
}

/// What `work` gives, unless the call is left or moves to another voice
/// server first, which is given instead. Bringing back a connection to a
/// server that went down can take three quarters of a minute, and the server
/// Discord moved the call to meanwhile would wait for it in silence. Other
/// orders go to `held`.
async fn unless_called<T>(
    work: impl Future<Output = T>,
    orders: &mut mpsc::UnboundedReceiver<Order>,
    held: &mut Vec<Order>,
) -> std::result::Result<T, Box<Ended>> {
    tokio::pin!(work);
    loop {
        tokio::select! {
            order = orders.recv() => match order {
                None | Some(Order::Leave) => return Err(Box::new(Ended::Left)),
                Some(Order::Move(to, reply)) => return Err(Box::new(Ended::Moved(to, reply))),
                Some(order) => held.push(order),
            },
            done = &mut work => return Ok(done),
        }
    }
}

/// Whether a tick reads another datagram waiting in the socket, having read
/// `read` in `taken`.
fn catches_up(read: usize, taken: Duration) -> bool {
    read < CATCH_UP && taken < CATCH_UP_TIME
}

/// Fills `pcm` with the frame to send: the microphone's frame while its
/// voice gate is open (`microphone`), SoundPad's sound with it or alone,
/// with the gate closed too (Soundboard Everywhere plays through it while
/// one keeps quiet), silence with neither; and `speech` with Parla con Loquendo's, which
/// goes with the gate closed too and is added once the microphone's own
/// effects are done (`soundpad::add_spoken`). Says whether there was
/// anything to send.
fn fill_frame(pcm: &mut [f32], speech: &mut [f32], microphone: Option<&mut VecDeque<f32>>) -> bool {
    let spoke = crate::soundpad::take_spoken(speech);
    let sent = match microphone {
        Some(buffer) => {
            let heard = take_frame(buffer, pcm);
            crate::soundpad::mix(pcm, heard) || heard
        }
        None => crate::soundpad::mix(pcm, false),
    };
    if !sent {
        pcm.fill(0.0);
    }
    sent || spoke
}

/// Whether each pair of `pcm`'s interleaved samples is one sound.
fn both_alike(pcm: &[f32]) -> bool {
    pcm.chunks_exact(2)
        .all(|pair| pair[0].to_bits() == pair[1].to_bits())
}

/// Takes the next 20 ms of the microphone into `pcm`, in both channels,
/// and says whether a whole frame waited; if not, it takes nothing.
fn take_frame(buffer: &mut VecDeque<f32>, pcm: &mut [f32]) -> bool {
    if buffer.len() < FRAME {
        return false;
    }
    for (out, sample) in pcm.chunks_exact_mut(2).zip(buffer.drain(..FRAME)) {
        out.fill(sample);
    }
    true
}

/// Whether the call dropped for its UDP socket: a send or a receive on it
/// failed (as with "host unreachable" after a Wi-Fi switch), or its reader
/// stopped. The gateway's own failures come as its errors or a [`Closed`].
fn socket_failed(error: &anyhow::Error) -> bool {
    error.downcast_ref::<std::io::Error>().is_some()
}

/// The voice gateway's close code, when it closed with one.
fn closed(error: &anyhow::Error) -> Option<u16> {
    error
        .downcast_ref::<Closed>()
        .and_then(|closed| closed.code)
}

/// What a call offers: Opus, H264 for the camera both ways, and VP8 to
/// receive.
fn codecs() -> Value {
    json!([
        {"name": "opus", "type": "audio", "priority": 1000, "payload_type": rtp::OPUS},
        {"name": "H264", "type": "video", "priority": 1000, "payload_type": rtp::H264,
         "rtx_payload_type": rtp::H264_RTX, "encode": true, "decode": true},
        {"name": "VP8", "type": "video", "priority": 2000, "payload_type": rtp::VP8,
         "rtx_payload_type": rtp::VP8_RTX, "encode": false, "decode": true},
    ])
}

/// Whether the microphone's packets get lost on their way, by what Discord's
/// receiver reports say: the voice then goes out at [`LOSSY_BITRATE`] with
/// forward error correction, and as before once they arrive again. Judged
/// by [`Lossy::PACKETS`] at a time, 2 s of talking, so a few lost by chance
/// change nothing, and a pause says nothing.
#[derive(Default)]
struct Lossy {
    /// The percent lost, for the encoder; 0 while all is well.
    loss: u8,
    /// Judgments in a row that say to change.
    row: u32,
    /// How often it went back to lossy: each doubles the clean time before
    /// the next try, up to four times, so a connection that can't carry the
    /// full rate isn't made to try every few seconds.
    relapses: u32,
}

impl Lossy {
    const PACKETS: i64 = 100;
    /// Over this percent is lossy, and up to that is clean.
    const BAD: f32 = 5.0;
    const CLEAN: f32 = 2.0;
    /// 4 s, and 16 s.
    const DOWN: u32 = 2;
    const UP: u32 = 8;

    /// Takes how many packets were lost of those expected.
    fn note(&mut self, (lost, expected): (i64, i64)) {
        let share = (lost.max(0) as f32 / expected.max(1) as f32).min(1.0) * 100.0;
        // What the encoder plans for: more would leave the voice too little.
        let planned = share.round().clamp(5.0, 30.0) as u8;
        if self.loss == 0 {
            self.row = if share > Self::BAD { self.row + 1 } else { 0 };
            if self.row >= Self::DOWN {
                self.row = 0;
                self.loss = planned;
            }
        } else if share <= Self::CLEAN {
            self.row += 1;
            if self.row >= Self::UP << self.relapses.min(2) {
                self.row = 0;
                self.loss = 0;
                self.relapses += 1;
            }
        } else {
            self.row = 0;
            self.loss = planned;
        }
    }
}

/// The call's audio and video, kept across moves and reconnections.
struct Media {
    encoder: opus::Encoder,
    /// The microphone widened and panned, as Voice's settings set it.
    spatial: crate::spatial::Spatial,
    /// Whether the last packet sent was stereo, to say when it changes.
    sent_stereo: Option<bool>,
    /// The frames sent in a row with the same sound in both channels, and
    /// whether the encoder sends one for both since; see [`ALIKE`].
    alike: u32,
    folded: bool,
    /// Whether the encoder is tuned for studio mode, its bit rate, and the
    /// packet loss it plans for.
    studio: bool,
    bitrate: i32,
    loss: u8,
    lossy: Lossy,
    /// One frame of the microphone, in both channels, and its Opus packet.
    pcm: Vec<f32>,
    /// One frame of Parla con Loquendo's speech, added after the widener.
    speech: Vec<f32>,
    packet: Vec<u8>,
    sequence: u16,
    /// Goes on 20 ms every tick, sending or not, as a microphone's clock
    /// does. WebRTC's jitter buffer, which plays this account in Discord's
    /// clients, takes a pause the timestamps don't show for packets arriving
    /// that much late, raises its delay to match, and holds back the start of
    /// what comes after the pause.
    timestamp: u32,
    /// Whether op 5 says this account is speaking, and the silent frames
    /// still to send since it stopped.
    speaking: bool,
    silent: u8,
    /// The flags op 5 last said, while speaking.
    flags: u8,
    /// Ticks that sent nothing for lack of a whole frame of the microphone.
    short: u32,
    /// Everyone else, by their audio SSRC, and whose each SSRC is.
    speakers: HashMap<u32, Speaker>,
    users: HashMap<u32, u64>,
    /// Why each SSRC's audio is being dropped and how many packets have
    /// gone, and whether the microphone was last sent end-to-end encrypted,
    /// as logged.
    dropped: HashMap<u32, (String, u32)>,
    encrypting: Option<bool>,
    /// This account's camera, while it films, and everyone else's.
    filming: Option<call_video::Sending>,
    /// Where the numbering of the camera that stopped got to, for the next
    /// on this connection; and whether the voice server hasn't been told it
    /// stopped, as when that was with no connection.
    numbering: Option<call_video::Numbering>,
    untold: bool,
    watching: Receiving,
    /// How the connection is doing, for BACKCORD to show, and what Discord's
    /// last receiver reports said about this account's packets.
    stats: Arc<CallStats>,
    reported: Reported,
    diagnostics: Diagnostics,
    /// When the speakers' and the camera's stats were last handed to
    /// [`CallStats`].
    published: std::time::Instant,
    /// What the connection and the microphone did since joining, for the
    /// call's details.
    tally: Tally,
    /// When the packets received arrived, told back to the server in
    /// transport feedback as Discord's clients tell it, the SSRC the last
    /// of them came on.
    receipts: crate::transport_cc::Receipts,
    receipts_media: u32,
    /// Whether the microphone waits longer than the 100 ms from before the
    /// voice gate opened needs.
    mic_surplus: Surplus,
    /// When the last tick ran, for the time a reconnection takes.
    ticked: Option<std::time::Instant>,
}

/// What the connection and the microphone did since joining: RTCP packets
/// come back and when the last receiver report about this account's did,
/// packets that wouldn't open with the transport's key and audio DAVE
/// dropped, and the microphone's packets and bytes sent.
#[derive(Default)]
struct Tally {
    rtcp: u64,
    last_report: Option<std::time::Instant>,
    undecryptable: u64,
    dave_dropped: u64,
    mic_packets: u64,
    mic: crate::call_stats::Rate,
}

/// What a call's audio did over [`DIAGNOSE_EVERY`], for one line in the
/// log at debug level: counts the ticks add to, with no logging of their
/// own.
struct Diagnostics {
    since: std::time::Instant,
    /// Ticks that played the microphone, and of those, the ones with less
    /// than a frame of it waiting and with none, which send nothing.
    mic_frames: u32,
    mic_underfilled: u32,
    mic_empty: u32,
    /// The fewest samples of the microphone that waited as a tick took a
    /// frame, and those its buffer dropped as too old.
    mic_fewest: Option<usize>,
    mic_dropped: u64,
    /// Ticks by how late they came, in [`LATE_STEP`]s, and the latest.
    late: [u32; LATE_STEPS],
    latest: Duration,
    /// The most datagrams a tick read before playing, and the longest that
    /// reading took.
    batch_most: usize,
    batch_longest: Duration,
    /// Audio packets DAVE dropped.
    dave_dropped: u32,
}

impl Diagnostics {
    fn new() -> Self {
        Self {
            since: std::time::Instant::now(),
            mic_frames: 0,
            mic_underfilled: 0,
            mic_empty: 0,
            mic_fewest: None,
            mic_dropped: 0,
            late: [0; LATE_STEPS],
            latest: Duration::ZERO,
            batch_most: 0,
            batch_longest: Duration::ZERO,
            dave_dropped: 0,
        }
    }

    /// A tick that played the microphone, with `waiting` samples of it.
    fn microphone(&mut self, waiting: usize, dropped: u64) {
        self.mic_frames += 1;
        self.mic_underfilled += u32::from(waiting > 0 && waiting < FRAME);
        self.mic_empty += u32::from(waiting == 0);
        self.mic_fewest = Some(
            self.mic_fewest
                .map_or(waiting, |fewest| fewest.min(waiting)),
        );
        self.mic_dropped += dropped;
    }

    fn tick(&mut self, late: Duration) {
        let step = (late.as_micros() as u64 / LATE_STEP).min(LATE_STEPS as u64 - 1);
        self.late[step as usize] += 1;
        self.latest = self.latest.max(late);
    }

    fn read(&mut self, datagrams: usize, took: Duration) {
        self.batch_most = self.batch_most.max(datagrams);
        self.batch_longest = self.batch_longest.max(took);
    }

    /// How late 99 ticks in 100 came at most, to a step.
    fn late_p99(&self) -> Duration {
        let ticks: u32 = self.late.iter().sum();
        let mut counted = 0;
        for (step, count) in self.late.iter().enumerate() {
            counted += count;
            if counted * 100 >= ticks * 99 {
                return Duration::from_micros((step as u64 + 1) * LATE_STEP);
            }
        }
        Duration::ZERO
    }

    /// Logs what was counted since the last time, with what the speakers
    /// counted, and starts again.
    fn log(&mut self, speakers: &mut HashMap<u32, Speaker>) {
        let (mut skipped, mut concealed) = (0, 0);
        for speaker in speakers.values_mut() {
            skipped += std::mem::take(&mut speaker.skipped);
            concealed += std::mem::take(&mut speaker.concealed);
        }
        tracing::debug!(
            ticks = self.late.iter().sum::<u32>(),
            mic_frames = self.mic_frames,
            mic_underfilled = self.mic_underfilled,
            mic_empty = self.mic_empty,
            mic_fewest = self.mic_fewest,
            mic_dropped = self.mic_dropped,
            late_p99_us = self.late_p99().as_micros() as u64,
            late_most_us = self.latest.as_micros() as u64,
            batch_most = self.batch_most,
            batch_longest_us = self.batch_longest.as_micros() as u64,
            speakers = speakers.len(),
            skipped,
            concealed,
            dave_dropped = self.dave_dropped,
            "the call's audio over the last 5 s"
        );
        *self = Self::new();
    }
}

impl Media {
    fn new(video: VideoOut, stats: Arc<CallStats>) -> Result<Self> {
        let mut encoder = opus::Encoder::new(2, opus::Application::Audio, BITRATE)?;
        encoder.force_stereo();
        Ok(Self {
            encoder,
            spatial: crate::spatial::Spatial::new(),
            sent_stereo: None,
            alike: 0,
            folded: false,
            studio: false,
            bitrate: BITRATE,
            loss: 0,
            lossy: Lossy::default(),
            pcm: vec![0.0; FRAME * 2],
            speech: vec![0.0; FRAME * 2],
            packet: vec![0; 1500],
            sequence: rand::random(),
            timestamp: rand::random(),
            speaking: false,
            silent: 0,
            flags: 0,
            short: 0,
            speakers: HashMap::new(),
            users: HashMap::new(),
            dropped: HashMap::new(),
            encrypting: None,
            filming: None,
            numbering: None,
            untold: false,
            watching: Receiving::new(video),
            stats,
            reported: Reported::default(),
            diagnostics: Diagnostics::new(),
            published: std::time::Instant::now(),
            tally: Tally::default(),
            receipts: crate::transport_cc::Receipts::default(),
            receipts_media: 0,
            mic_surplus: Surplus::with_cushion(7),
            ticked: None,
        })
    }

    /// A new connection: speakers, cameras and their SSRCs start over.
    fn reset(&mut self) {
        self.speakers.clear();
        self.users.clear();
        self.dropped.clear();
        self.encrypting = None;
        self.speaking = false;
        self.silent = 0;
        self.flags = 0;
        crate::priority::clear();
        self.watching.reset();
        self.numbering = None;
        self.untold = false;
        self.reported.reset();
        self.lossy = Lossy::default();
        self.receipts = crate::transport_cc::Receipts::default();
    }

    async fn run(
        &mut self,
        connection: &mut Connection,
        listener: &Arc<dyn Listener>,
        sending: &Mutex<Option<Sending>>,
        orders: &mut mpsc::UnboundedReceiver<Order>,
    ) -> Ended {
        // The time without a connection passes in the timestamp too.
        if let Some(at) = self.ticked {
            let missed = (at.elapsed().as_millis() / 20) as u32;
            self.timestamp = self
                .timestamp
                .wrapping_add(missed.wrapping_mul(FRAME as u32));
        }
        for (op, data) in std::mem::take(&mut connection.early) {
            self.learn(op, &data);
            self.watching.learn(op, &data);
        }
        self.stats.set_cameras(self.watching.filming());
        // Each heartbeat measures the ping, which Discord's web client
        // measures this often.
        let interval = connection.interval.min(PING_EVERY);
        let mut heartbeat = tokio::time::interval_at(Instant::now() + interval, interval);
        // Those missed asleep don't all come at once.
        heartbeat.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut unanswered = 0;
        let mut ticks = tokio::time::interval(Duration::from_millis(20));
        // Windows wakes timers on its 15.6 ms clock unless the process asks
        // for a finer one, as BACKCORD does during calls, so a 20 ms tick
        // can come at 31 ms. Catching up on the ticks missed keeps 50 frames a
        // second each way; delaying them sent and played two thirds of that.
        ticks.set_missed_tick_behavior(MissedTickBehavior::Burst);
        let mut keepalive = tokio::time::interval(KEEPALIVE);
        keepalive.set_missed_tick_behavior(MissedTickBehavior::Delay);
        // Transport feedback on its own clock rather than the audio tick's,
        // whose 20 ms steps would stretch 50 ms to 60.
        let mut feedbacks = tokio::time::interval(crate::transport_cc::FEEDBACK_EVERY);
        feedbacks.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let result: Result<Ended> = async {
            // A new connection hears about the camera again, and what's
            // wanted of others'.
            if let Some(filming) = self.filming.as_mut() {
                filming.announce(connection).await?;
            } else if self.untold {
                call_video::Sending::clear(connection).await?;
            }
            self.untold = false;
            self.watching.ask(connection).await?;
            loop {
                // While a camera frame goes out paced, when its next packet
                // is due; the next frame waits for it, as a stream's does.
                let due = self.filming.as_ref().and_then(call_video::Sending::due);
                tokio::select! {
                    order = orders.recv() => match order {
                        None | Some(Order::Leave) => return Ok(Ended::Left),
                        Some(Order::Move(to, reply)) => return Ok(Ended::Moved(to, reply)),
                        // Filming already, at another quality: the same
                        // numbering goes on.
                        Some(Order::Film(Some(camera))) => match self.filming.as_mut() {
                            Some(filming) => filming.replace(camera, connection).await?,
                            None => {
                                // Kept before it's told of: were the
                                // connection to drop here, it's announced on
                                // the next.
                                let filming = self.filming.insert(call_video::Sending::new(
                                    camera,
                                    connection.video,
                                    self.numbering.take(),
                                ));
                                filming.announce(connection).await?;
                            }
                        },
                        Some(Order::Film(None)) => {
                            if self.stop_filming() {
                                call_video::Sending::clear(connection).await?;
                                self.untold = false;
                            }
                        }
                        Some(Order::Want(wants)) => {
                            self.watching.want(wants);
                            self.watching.ask(connection).await?;
                        }
                    },
                    frame = async {
                        match self.filming.as_mut() {
                            Some(filming) => filming.next().await,
                            None => std::future::pending().await,
                        }
                    }, if due.is_none() => match (frame, self.filming.as_mut()) {
                        (Some(frame), Some(filming)) => filming.send(connection, frame).await?,
                        // The camera closed.
                        _ => {
                            self.stop_filming();
                            call_video::Sending::clear(connection).await?;
                            self.untold = false;
                        }
                    },
                    () = tokio::time::sleep_until(due.unwrap_or_else(Instant::now)), if due.is_some() => {
                        if let Some(filming) = self.filming.as_mut() {
                            filming.flush(connection).await?;
                        }
                    }
                    due = ticks.tick() => {
                        let turn = std::time::Instant::now();
                        crate::timing::late("20 ms audio tick", due.elapsed());
                        self.diagnostics.tick(due.elapsed());
                        self.ticked = Some(turn);
                        if due.elapsed() > STALLED {
                            // The ticks a stall skips pass in the timestamp
                            // all the same.
                            let skipped = due.elapsed().as_millis() / 20;
                            self.timestamp = self
                                .timestamp
                                .wrapping_add(skipped as u32 * FRAME as u32);
                            ticks.reset();
                        }
                        self.send(connection, sending).await?;
                        // After a stall the ticks missed come at once, and
                        // the select may run them before the packets that
                        // came meanwhile are read: the speakers would then
                        // conceal audio that's sitting in the socket, and
                        // play it late afterwards.
                        let started = std::time::Instant::now();
                        let mut read = 0;
                        while catches_up(read, started.elapsed()) {
                            let Some(arrived) = connection.inbox.try_recv() else {
                                break;
                            };
                            let arrived = arrived?;
                            self.receive(connection, &arrived.data, arrived.at).await?;
                            read += 1;
                        }
                        self.diagnostics.read(read, started.elapsed());
                        self.hear(listener);
                        self.watching.repair(connection).await?;
                        if self.diagnostics.since.elapsed() >= DIAGNOSE_EVERY {
                            self.diagnostics.log(&mut self.speakers);
                        }
                        if self.published.elapsed() >= crate::traffic::SPAN {
                            self.publish(connection);
                        }
                        crate::timing::record("audio tick", turn.elapsed());
                    }
                    _ = feedbacks.tick() => {
                        let first = self.receipts.told == 0;
                        if let Some(mut feedback) = self.receipts.feedback(connection.ssrc, self.receipts_media) {
                            if first {
                                tracing::info!(media = self.receipts_media, "telling the voice server what arrives (transport feedback)");
                            }
                            connection.transport.seal(&mut feedback, rtp::RTCP_CLEAR)?;
                            crate::voice_connection::send(&connection.udp, &feedback).await?;
                        }
                    }
                    due = heartbeat.tick() => {
                        crate::timing::late("heartbeat", due.elapsed());
                        if unanswered >= 3 {
                            anyhow::bail!("the voice server stopped answering");
                        }
                        unanswered += 1;
                        connection.heartbeat().await?;
                        self.secure(connection);
                    }
                    look = connection.route.changed() => connection.look(look).await?,
                    _ = keepalive.tick() => {
                        // Voice Relay's pump stopped: the call's socket
                        // reaches nobody, and the call connects again.
                        if connection.relay_ended() {
                            anyhow::bail!("Voice Relay's relay ended during the call");
                        }
                        let mut packet = [0u8; 8];
                        packet[..4].copy_from_slice(&connection.ssrc.to_be_bytes());
                        crate::voice_connection::send(&connection.udp, &packet).await?;
                    }
                    message = receive(&mut connection.ws, &mut connection.seq) => {
                        let turn = std::time::Instant::now();
                        let handled = connection.handle(message?).await?;
                        // DAVE's messages change the group, and its code.
                        self.secure(connection);
                        if let Some((op, data)) = handled {
                            if op == 6 {
                                unanswered = 0;
                            }
                            if op == 6 && let Some(round_trip) = Connection::acked(&data) {
                                self.stats.ping(round_trip);
                                self.watching.round_trip(round_trip);
                            }
                            self.learn(op, &data);
                            if self.watching.learn(op, &data) {
                                self.watching.ask(connection).await?;
                            }
                            // Told as they leave too: whoever comes back
                            // without their camera had a tile loading for
                            // ever, until someone else's camera changed.
                            if matches!(op, 12 | 13) {
                                self.stats.set_cameras(self.watching.filming());
                            }
                        }
                        crate::timing::record("voice gateway message", turn.elapsed());
                    }
                    arrived = connection.inbox.recv() => {
                        let turn = std::time::Instant::now();
                        let arrived = arrived?;
                        self.receive(connection, &arrived.data, arrived.at).await?;
                        crate::timing::record("receive packet", turn.elapsed());
                    }
                }
            }
        }
        .await;
        result.unwrap_or_else(Ended::Dropped)
    }

    /// Waits, with no connection, for the call to move to another voice
    /// server. Its owner leaves sooner when none is coming; with Discord's
    /// gateway away it asks where the call is only once that's back.
    async fn wait_for_move(
        &mut self,
        connection: &Connection,
        orders: &mut mpsc::UnboundedReceiver<Order>,
    ) -> Ended {
        self.wait(Duration::from_secs(90), connection, orders)
            .await
            .unwrap_or(Ended::Left)
    }

    /// Waits for `time` with no connection, or until the call is left or
    /// moves to another voice server, which it gives; other orders
    /// meanwhile apply once it's connected again.
    async fn wait(
        &mut self,
        time: Duration,
        connection: &Connection,
        orders: &mut mpsc::UnboundedReceiver<Order>,
    ) -> Option<Ended> {
        let given_up = tokio::time::sleep(time);
        tokio::pin!(given_up);
        loop {
            tokio::select! {
                order = orders.recv() => match order {
                    None | Some(Order::Leave) => return Some(Ended::Left),
                    Some(Order::Move(to, reply)) => return Some(Ended::Moved(to, reply)),
                    Some(order) => self.keep(order, connection.video),
                },
                () = &mut given_up => return None,
            }
        }
    }

    /// Takes an order about cameras heard with no connection, announced
    /// once there is one. A camera filming already goes on with its
    /// numbering: the call may resume on the same SSRC, where a new
    /// numbering would look like old packets and freeze the picture. `video`
    /// is the last connection's SSRC for the camera.
    fn keep(&mut self, order: Order, video: u32) {
        match order {
            Order::Film(Some(camera)) => match self.filming.as_mut() {
                Some(filming) => filming.change(camera),
                None => {
                    let numbering = self.numbering.take();
                    self.filming = Some(call_video::Sending::new(camera, video, numbering));
                }
            },
            Order::Film(None) => {
                self.stop_filming();
            }
            Order::Want(wants) => self.watching.want(wants),
            // Heard where the waiting is.
            Order::Move(..) | Order::Leave => {}
        }
    }

    /// Stops filming, keeping where the numbering got to; the voice server
    /// is still to be told. Says whether a camera filmed.
    fn stop_filming(&mut self) -> bool {
        let Some(filming) = self.filming.take() else {
            return false;
        };
        self.numbering = Some(filming.stop());
        self.untold = true;
        true
    }

    /// Notes whether frames leave end-to-end encrypted, its members' keys
    /// as its epoch changes, and the group's
    /// privacy code.
    fn secure(&self, connection: &Connection) {
        self.stats
            .encryption(connection.dave.encrypting(), connection.dave.privacy_code());
        self.stats
            .group_at(connection.dave.epoch(), || connection.dave.peers());
    }

    /// Learns whose audio each SSRC carries from their speaking messages
    /// and their video ones. Someone already talking when BACKCORD joins may
    /// send no speaking message again; their video message, sent for
    /// everyone in the call, names their audio too.
    fn learn(&mut self, op: u64, data: &Value) {
        if op == 14 {
            crate::call_video::learn_keyframe_interval(data);
        }
        // They left: their sound ends, and so does speaking with priority,
        // which would keep everyone else turned down were it never let go.
        if op == 13 {
            if let Some(user) = data["user_id"].as_str().and_then(|id| id.parse().ok()) {
                crate::priority::heard(user, 0);
                self.speakers.retain(|_, speaker| speaker.user != user);
                let dropped = &mut self.dropped;
                self.users.retain(|ssrc, known| {
                    let stays = *known != user;
                    if !stays {
                        dropped.remove(ssrc);
                    }
                    stays
                });
            }
            return;
        }
        let ssrc = match op {
            5 => &data["ssrc"],
            12 => &data["audio_ssrc"],
            _ => return,
        };
        if let (Some(user), Some(ssrc)) = (
            data["user_id"].as_str().and_then(|id| id.parse().ok()),
            ssrc.as_u64().filter(|&ssrc| ssrc != 0),
        ) {
            self.users.insert(ssrc as u32, user);
            if op == 5 {
                crate::priority::heard(user, data["speaking"].as_u64().unwrap_or(0));
            }
        }
    }

    /// Logs why a speaker's audio is dropped when the reason changes, and
    /// every 10 s while it lasts, since it otherwise vanishes unheard. The
    /// first dropped frame's size and Opus TOC byte tell silence from speech.
    fn report_drop(&mut self, ssrc: u32, reason: &str, dave: &Dave, frame: &[u8]) {
        let full = self.dropped.len() >= MAX_DROPPED;
        match self.dropped.get_mut(&ssrc) {
            Some((last, count)) if last == reason => {
                *count += 1;
                if *count % STILL_DROPPING == 0 {
                    tracing::info!(
                        ssrc,
                        reason,
                        dropped = *count,
                        dave = dave.status(),
                        "still dropping a speaker's audio in a call"
                    );
                }
            }
            // Packets can name any SSRC: past this many, a new one isn't
            // kept or logged.
            None if full => {}
            _ => {
                tracing::info!(
                    ssrc,
                    reason,
                    size = frame.len(),
                    toc = frame.first().copied(),
                    dave = dave.status(),
                    "dropping a speaker's audio in a call"
                );
                self.dropped.insert(ssrc, (reason.to_owned(), 1));
            }
        }
    }

    /// Sends 20 ms of the microphone while it plays, then five silent
    /// frames when it stops. Each call is a tick. A tick with less than a
    /// whole frame of the microphone waiting, as when its thread is held
    /// up, sends nothing: others' clients conceal the missing packet, which
    /// sounds smoother than a frame cut short with silence, and what waited
    /// goes in the next one.
    async fn send(
        &mut self,
        connection: &mut Connection,
        sending: &Mutex<Option<Sending>>,
    ) -> Result<()> {
        let taken = {
            let sending = lock(sending);
            match sending.as_ref() {
                Some(sending) if sending.playing.load(Ordering::Relaxed) => {
                    let mut buffer = lock(&sending.buffer);
                    let dropped = sending.dropped.swap(0, Ordering::Relaxed);
                    self.diagnostics.microphone(buffer.len(), dropped);
                    let late = sending.late.load(Ordering::Relaxed) as usize;
                    cut_surplus(&mut self.mic_surplus, &mut buffer, late);
                    Some(fill_frame(
                        &mut self.pcm,
                        &mut self.speech,
                        Some(&mut buffer),
                    ))
                }
                // Parla con Loquendo's speech and SoundPad's sounds go out
                // with the voice gate closed too, as if pushing to talk,
                // and light the ring.
                Some(_) => fill_frame(&mut self.pcm, &mut self.speech, None).then_some(true),
                None => None,
            }
        };
        if taken == Some(false) {
            self.short += 1;
            if self.short % SHORT_LOGGED == 1 {
                tracing::debug!(
                    ticks = self.short,
                    "the call's microphone had no whole frame to send"
                );
            }
            self.timestamp = self.timestamp.wrapping_add(FRAME as u32);
            return Ok(());
        }
        let playing = taken == Some(true);
        let marker = playing && !self.speaking;
        // Priority Speaker's flag goes with it while its keybind holds,
        // and op 5 says so again as that changes mid-speech.
        let flags = MICROPHONE
            | if crate::priority::sending() {
                PRIORITY
            } else {
                0
            };
        if playing && (marker || flags != self.flags) {
            send_json(
                &mut connection.ws,
                5,
                json!({"speaking": flags, "delay": 0, "ssrc": connection.ssrc}),
            )
            .await?;
            self.speaking = true;
            self.flags = flags;
            crate::priority::set_transmitting(flags & PRIORITY != 0);
        }
        if playing && self.encrypting != Some(connection.dave.encrypting()) {
            self.encrypting = Some(connection.dave.encrypting());
            tracing::info!(
                encrypting = connection.dave.encrypting(),
                dave = connection.dave.status(),
                "the call's microphone is sending"
            );
        }
        if playing {
            let studio = opus::studio();
            // Studio mode keeps to the rate chosen, whatever the connection.
            let (bitrate, loss) = if studio {
                (opus::studio_bitrate(), 0)
            } else if self.lossy.loss > 0 {
                (LOSSY_BITRATE, self.lossy.loss)
            } else {
                (BITRATE, 0)
            };
            if (studio, bitrate, loss) != (self.studio, self.bitrate, self.loss) {
                if (loss > 0) != (self.loss > 0) {
                    tracing::info!(
                        loss,
                        bitrate,
                        "the microphone's packets get lost, or no longer"
                    );
                }
                self.studio = studio;
                self.bitrate = bitrate;
                self.loss = loss;
                self.encoder.tune(studio, bitrate, loss);
            }
            let started = std::time::Instant::now();
            self.spatial.process(&mut self.pcm);
            // The speech is clean: the widener, the bit crusher and the
            // lower rate are the microphone's, so it goes in after them.
            crate::soundpad::add_spoken(&mut self.pcm, &self.speech);
            // Widened or panned, or with a stereo sound, the ears stay apart
            // all the way to the listeners: left to itself, Opus folds them
            // into one at a low bit rate.
            let parted = crate::spatial::wide() || crate::spatial::pan() != 0.0;
            self.alike = if !parted && both_alike(&self.pcm) {
                self.alike.saturating_add(1)
            } else {
                0
            };
            let folded = self.alike >= ALIKE;
            if folded != self.folded {
                self.folded = folded;
                if folded {
                    self.encoder.fold();
                } else {
                    self.encoder.force_stereo();
                }
            }
            let length = self.encoder.encode_float(&self.pcm, &mut self.packet)?;
            crate::timing::record("encode microphone", started.elapsed());
            let opus = &self.packet[..length];
            // The packet's first byte says whether it's stereo.
            let sent_stereo = opus.first().is_some_and(|toc| toc & 0x04 != 0);
            if self.sent_stereo != Some(sent_stereo) {
                self.sent_stereo = Some(sent_stereo);
                tracing::info!(
                    stereo = sent_stereo,
                    widened = crate::spatial::wide(),
                    pan = crate::spatial::pan(),
                    "the microphone goes out"
                );
            }
            if let Some(payload) = connection.dave.encrypt_opus(opus) {
                self.transmit(connection, &payload, marker).await?;
            }
            self.silent = SILENT_FRAMES;
        } else if self.silent > 0 {
            if let Some(payload) = connection.dave.encrypt_opus(&SILENCE) {
                self.transmit(connection, &payload, false).await?;
            }
            self.silent -= 1;
            if self.silent == 0 {
                self.speaking = false;
                self.flags = 0;
                crate::priority::set_transmitting(false);
                send_json(
                    &mut connection.ws,
                    5,
                    json!({"speaking": 0, "delay": 0, "ssrc": connection.ssrc}),
                )
                .await?;
            }
        }
        self.timestamp = self.timestamp.wrapping_add(FRAME as u32);
        Ok(())
    }

    async fn transmit(
        &mut self,
        connection: &mut Connection,
        payload: &[u8],
        marker: bool,
    ) -> Result<()> {
        let mut packet = rtp::opus_packet(
            connection.ssrc,
            self.sequence,
            self.timestamp,
            marker,
            payload,
        );
        self.sequence = self.sequence.wrapping_add(1);
        self.tally.mic_packets += 1;
        self.tally.mic.bytes += payload.len() as u64;
        let clear = rtp::rtp_clear_len(&packet).unwrap_or(packet.len());
        connection.transport.seal(&mut packet, clear)?;
        crate::voice_connection::send(&connection.udp, &packet).await?;
        Ok(())
    }

    /// Queues a received Opus packet for its speaker, hands a camera's
    /// packet on, and reads RTCP about this account's packets: their loss,
    /// and what the camera's viewers ask of it. `at` is when it came off
    /// the socket.
    async fn receive(
        &mut self,
        connection: &mut Connection,
        datagram: &[u8],
        at: std::time::Instant,
    ) -> Result<()> {
        if rtp::is_rtcp(datagram) {
            let Some(rtcp) = connection.transport.open(datagram, rtp::RTCP_CLEAR) else {
                self.tally.undecryptable += 1;
                return Ok(());
            };
            self.tally.rtcp += 1;
            {
                let ours = [connection.ssrc, connection.video];
                if self.reported.learn(&self.stats, &rtcp, &ours) {
                    self.tally.last_report = Some(std::time::Instant::now());
                }
                if let Some(arrived) = self.reported.microphone(Lossy::PACKETS) {
                    self.lossy.note(arrived);
                }
                self.watching.sender_reports(&rtcp, at);
                if let Some(filming) = self.filming.as_mut() {
                    filming.feedback(connection, &rtcp).await?;
                }
            }
            return Ok(());
        }
        let Some(clear) = rtp::rtp_clear_len(datagram) else {
            return Ok(());
        };
        let Some(plain) = connection.transport.open(datagram, clear) else {
            self.tally.undecryptable += 1;
            return Ok(());
        };
        if let Some(sequence) = rtp::received_transport_sequence(&plain) {
            self.receipts.arrived(sequence, at);
            self.receipts_media = u32::from_be_bytes([plain[8], plain[9], plain[10], plain[11]]);
        }
        let Some(packet) = rtp::parse(&plain) else {
            return Ok(());
        };
        if packet.payload_type != rtp::OPUS {
            self.watching.receive(connection, &packet, at).await?;
            return Ok(());
        }
        // DAVE keys each sender's frames by who they are, which only the
        // voice gateway tells.
        let Some(&user) = self.users.get(&packet.ssrc) else {
            self.report_drop(
                packet.ssrc,
                "whose SSRC it is is unknown",
                &connection.dave,
                packet.payload,
            );
            return Ok(());
        };
        // Silence passes in the clear even while sealed audio fails.
        let sealed = packet.payload.ends_with(&[0xfa, 0xfa]);
        let Some(opus) = connection.dave.decrypt_opus(user, packet.payload) else {
            self.diagnostics.dave_dropped += 1;
            self.tally.dave_dropped += 1;
            let reason = connection.dave.unreadable.take().unwrap_or_default();
            self.report_drop(packet.ssrc, &reason, &connection.dave, packet.payload);
            // Its sequence number carried nothing to play, as Discord's
            // client, which plays by timestamp, takes a frame its decryptor
            // drops, rather than a frame lost to conceal.
            if let Some(speaker) = self.speakers.get_mut(&packet.ssrc) {
                speaker.skip(packet.sequence, packet.timestamp);
            }
            return Ok(());
        };
        if sealed && let Some((reason, dropped)) = self.dropped.remove(&packet.ssrc) {
            tracing::info!(
                ssrc = packet.ssrc,
                user,
                reason,
                dropped,
                "hearing a speaker again in a call"
            );
        }
        let speaker = match self.speakers.entry(packet.ssrc) {
            std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::hash_map::Entry::Vacant(entry) => match Speaker::new(user) {
                Ok(speaker) => entry.insert(speaker),
                Err(error) => {
                    tracing::warn!(%error, "couldn't decode a speaker");
                    return Ok(());
                }
            },
        };
        speaker.user = user;
        speaker.push(packet.sequence, packet.timestamp, opus);
        Ok(())
    }

    /// Hands the call's details what the speakers, the microphone, the
    /// camera, the connection and DAVE did.
    fn publish(&mut self, connection: &Connection) {
        let now = std::time::Instant::now();
        self.published = now;
        let mut speakers: Vec<_> = self
            .speakers
            .values_mut()
            .map(|speaker| {
                speaker.weigh();
                let (cushion, queued) = (speaker.surplus.cushion(), speaker.queued());
                speaker.arrivals.stats(speaker.user, cushion, queued, now)
            })
            .collect();
        speakers.sort_by_key(|speaker| speaker.user);
        self.stats.set_speakers(speakers);
        self.stats.set_cameras_in(self.watching.stats(now));
        // A camera that went quiet ends with no message to say so.
        self.stats.set_cameras(self.watching.filming());
        let tally = &mut self.tally;
        let transport = crate::call_stats::TransportStats {
            local: connection
                .udp
                .local_addr()
                .ok()
                .map(|address| address.to_string()),
            external: Some(connection.external.clone()),
            mode: connection.mode.clone(),
            ssrc: connection.ssrc,
            rtcp_received: tally.rtcp,
            last_report: tally.last_report,
            undecryptable: tally.undecryptable,
            dave_dropped: tally.dave_dropped,
        };
        let microphone = crate::call_stats::MicrophoneStats {
            bitrate: (self.bitrate / 1000) as u32,
            studio: self.studio,
            // Only while packets get lost.
            fec: self.loss > 0,
            speaking: self.speaking,
            packets: tally.mic_packets,
            bytes: tally.mic.bytes,
            kbps: tally.mic.kbps(now),
        };
        let camera = self.filming.as_mut().map(call_video::Sending::stats);
        self.stats
            .set_media(transport, microphone, camera, connection.dave.stats());
    }

    /// Plays everyone's next 20 ms, and forgets those long gone.
    fn hear(&mut self, listener: &Arc<dyn Listener>) {
        let now = std::time::Instant::now();
        self.speakers
            .retain(|_, speaker| now.duration_since(speaker.heard) < FORGET);
        let listens = listener.listens();
        let voices: Vec<(u64, &[i16])> = self
            .speakers
            .values_mut()
            .filter_map(|speaker| {
                speaker.heard_here(listens);
                Some((speaker.user, speaker.next()?))
            })
            .collect();
        let decoded = std::time::Instant::now();
        crate::timing::record("decode voices", decoded - now);
        listener.tick(&voices);
        // Their effects, the noise reduction above all, and the mix.
        crate::timing::record("mix voices", decoded.elapsed());
    }
}

/// One speaker's audio on its way to the mix: packets in order, waiting a
/// little for those that come late, and decoded one 20 ms frame a tick.
struct Speaker {
    user: u64,
    decoder: opus::Decoder,
    /// Packets by sequence number, oldest first, with their RTP timestamps.
    /// An empty one is a packet end-to-end encryption dropped, which plays as
    /// nothing, unless it held 20 ms of its own.
    waiting: VecDeque<(u16, u32, Vec<u8>)>,
    /// The sequence number to play next, while playing.
    next: Option<u16>,
    /// The RTP timestamp that follows what played last: a dropped packet
    /// with it, before a packet to play with a later one, held that much of
    /// the sender's audio.
    follows: Option<u32>,
    /// Packets missing in a row.
    missing: u8,
    /// Frames concealed in a row waiting for a late packet, with nothing
    /// after it come either.
    waited: u8,
    /// When a packet last came late, which grows the cushion.
    late: Option<std::time::Instant>,
    /// Frames skipped for the one after, and concealed, for the log.
    skipped: u32,
    concealed: u32,
    /// What their packets did, for the call's details.
    arrivals: Arrivals,
    /// Whether the packets wait longer than their lateness needs, as a
    /// sender whose clock runs fast makes them.
    surplus: Surplus,
    /// The last packet decoded, interleaved stereo: room for the longest an
    /// Opus packet can be, 120 ms. Voice comes in 20 ms packets, but music
    /// bots that pass a source's Opus through can send 40 or 60 ms ones.
    pcm: Vec<i16>,
    /// What of `pcm` is still to play, 20 ms a tick.
    left: std::ops::Range<usize>,
    /// How many packets came since this account is deafened, of which one in
    /// [`SAMPLED`] is decoded; none while it listens.
    unheard: Option<usize>,
    /// The first byte of the last packet decoded, which says how long its
    /// frames are, and its samples per channel.
    decoded: Option<(u8, usize)>,
    /// The samples per channel of the last packet, 20 ms at most: how much
    /// a missing one is concealed with.
    packet: usize,
    /// What waits for the next packet to fill 20 ms with, of shorter ones.
    short: Vec<i16>,
    heard: std::time::Instant,
    /// What it takes, in the memory table; see [`Speaker::weigh`].
    memory: crate::held::Held,
}

/// While deafened, one packet in how many is decoded, for who speaks: their
/// light stays on for longer than these last.
const SAMPLED: usize = 3;

/// The most samples per channel an Opus packet decodes to: 120 ms.
const LONGEST: usize = FRAME * 6;

/// Interleaved channels of received audio.
const CHANNELS: usize = crate::voice::CHANNELS as usize;

/// Fades the start of a skipped frame, which carries on from what played
/// before it, into the start of the frame that plays instead.
fn splice(skipped: &[i16], into: &mut [i16]) {
    for (at, (sample, old)) in into.iter_mut().zip(skipped).enumerate() {
        let weight = (at / CHANNELS) as f32 / SPLICE as f32;
        *sample = (f32::from(*old) * (1.0 - weight) + f32::from(*sample) * weight).round() as i16;
    }
}

/// Whether sequence number `a` comes before `b`, across wrapping.
fn before(a: u16, b: u16) -> bool {
    a != b && b.wrapping_sub(a) < 0x8000
}

impl Speaker {
    fn new(user: u64) -> Result<Self> {
        let mut speaker = Self {
            user,
            decoder: opus::Decoder::new(crate::voice::CHANNELS)?,
            waiting: VecDeque::with_capacity(MOST + 1),
            next: None,
            follows: None,
            missing: 0,
            waited: 0,
            late: None,
            skipped: 0,
            concealed: 0,
            arrivals: Arrivals::default(),
            surplus: Surplus::with_cushion(START - 1),
            // And under 20 ms before it, from shorter ones.
            pcm: vec![0; (LONGEST + FRAME) * CHANNELS],
            left: 0..0,
            unheard: None,
            decoded: None,
            packet: FRAME,
            short: Vec::new(),
            heard: std::time::Instant::now(),
            memory: crate::held::VOICES.hold(0),
        };
        speaker.weigh();
        Ok(speaker)
    }

    /// The memory it takes: its decoder, its sound and the packets waiting.
    fn bytes(&self) -> usize {
        let packets: usize = self
            .waiting
            .iter()
            .map(|(_, _, opus)| opus.capacity())
            .sum();
        self.decoder.bytes()
            + size_of::<i16>() * (self.pcm.capacity() + self.short.capacity())
            + size_of::<(u16, u32, Vec<u8>)>() * self.waiting.capacity()
            + packets
    }

    /// Tells the memory table what it takes now.
    fn weigh(&mut self) {
        let bytes = self.bytes();
        self.memory.set(bytes);
    }

    fn push(&mut self, sequence: u16, timestamp: u32, opus: Vec<u8>) {
        self.heard = std::time::Instant::now();
        self.insert(sequence, timestamp, opus);
    }

    /// Notes that packet `sequence` came but has nothing to play, so it
    /// isn't concealed as lost: senders' packets that end-to-end encryption
    /// drops, which can come many to a frame.
    fn skip(&mut self, sequence: u16, timestamp: u32) {
        self.insert(sequence, timestamp, Vec::new());
    }

    fn insert(&mut self, sequence: u16, timestamp: u32, opus: Vec<u8>) {
        self.arrivals.arrived(sequence, opus.len());
        if self.next.is_some_and(|next| before(sequence, next)) {
            // Too late to play, or played already.
            self.arrivals.late += 1;
            return;
        }
        let at = self
            .waiting
            .iter()
            .rposition(|(waiting, _, _)| !before(sequence, *waiting))
            .map_or(0, |at| at + 1);
        if at > 0 && self.waiting[at - 1].0 == sequence {
            // A packet with something to play takes a skipped one's place.
            if self.waiting[at - 1].2.is_empty() && !opus.is_empty() {
                self.waiting[at - 1] = (sequence, timestamp, opus);
            } else {
                self.arrivals.duplicates += 1;
            }
            return;
        }
        self.waiting.insert(at, (sequence, timestamp, opus));
        // Skipped packets don't count, as they hold nothing to wait for,
        // but a run of them is bounded too. A stopped speaker stays
        // stopped: dropped packets piling up mustn't start it.
        while self.queued() > MOST || self.waiting.len() > MOST * 4 {
            self.waiting.pop_front();
            if self.next.is_some() {
                self.next = self.waiting.front().map(|(sequence, _, _)| *sequence);
            }
        }
    }

    /// The packets waiting with something to play.
    fn queued(&self) -> usize {
        self.waiting
            .iter()
            .filter(|(_, _, opus)| !opus.is_empty())
            .count()
    }

    /// Whether a dropped packet with `timestamp` held 20 ms of the sender's
    /// audio: it follows what played, and the next packet to play comes
    /// after it. Dropped packets that share a timestamp with a packet to
    /// play, or come in the same 20 ms as many do, held none.
    fn held_time(&self, timestamp: u32) -> bool {
        self.follows == Some(timestamp)
            && self
                .waiting
                .iter()
                .find(|(_, _, opus)| !opus.is_empty())
                .is_some_and(|(_, later, _)| (later.wrapping_sub(timestamp) as i32) > 0)
    }

    /// The next 20 ms, or nothing while waiting to start or once stopped.
    fn next(&mut self) -> Option<&[i16]> {
        if self.left.is_empty() {
            let samples = self.decode_next()?;
            self.left = 0..samples * usize::from(crate::voice::CHANNELS);
        }
        if self.left.len() < FRAME * CHANNELS {
            self.fill();
        }
        let start = self.left.start;
        let end = self
            .left
            .end
            .min(start + FRAME * usize::from(crate::voice::CHANNELS));
        self.left.start = end;
        let (rms, _) = crate::level::dbfs_i16(&self.pcm[start..end]);
        let level = match self.arrivals.level {
            Some((old, _)) => crate::level::smooth(old, rms),
            None => rms,
        };
        self.arrivals.level = Some((level, std::time::Instant::now()));
        Some(&self.pcm[start..end])
    }

    /// Adds the next packets to what's left until it's 20 ms, as those of a
    /// sender with shorter packets need: played one a tick, each would be
    /// followed by silence. With no more, silence fills the rest.
    fn fill(&mut self) {
        let frame = FRAME * CHANNELS;
        while self.left.len() < frame {
            self.short.clear();
            self.short.extend_from_slice(&self.pcm[self.left.clone()]);
            let had = self.short.len();
            // It's decoded to the start of `pcm`, over what's left.
            let more = self.decode_next().unwrap_or(0) * CHANNELS;
            self.pcm.copy_within(..more, had);
            self.pcm[..had].copy_from_slice(&self.short);
            self.left = 0..had + more;
            if more == 0 {
                self.pcm[had..frame].fill(0);
                self.left = 0..frame;
            }
        }
    }

    /// Decodes the next packet into `pcm`, or conceals a missing one, and
    /// says how many samples per channel it made.
    fn decode_next(&mut self) -> Option<usize> {
        let frame = self.packet * CHANNELS;
        let next = match self.next {
            Some(next) => next,
            // As many wait as the cushion keeps, and the one to play.
            // Or nothing more has come for 100 ms: what waits is all there is.
            None if self.queued() > self.surplus.cushion()
                || (self.queued() > 0 && self.heard.elapsed() >= Duration::from_millis(100)) =>
            {
                self.waiting.front()?.0
            }
            None => return None,
        };
        let mut next = next;
        loop {
            match self.waiting.front() {
                Some((sequence, _, _)) if before(*sequence, next) => {}
                // Dropped, but it held 20 ms of the sender's audio: that's
                // concealed in its place, as Discord's clients, which play
                // by timestamp, conceal it, rather than played from the next
                // packet early, which would leave the cushion short.
                Some((sequence, timestamp, opus))
                    if *sequence == next && opus.is_empty() && self.held_time(*timestamp) =>
                {
                    self.waiting.pop_front();
                    break;
                }
                // Skipped: the one after plays in its place.
                Some((sequence, _, opus)) if *sequence == next && opus.is_empty() => {
                    next = next.wrapping_add(1);
                }
                _ => break,
            }
            self.waiting.pop_front();
        }
        self.next = Some(next);
        let decoded = match self.waiting.front() {
            Some((sequence, _, _)) if *sequence == next => {
                self.missing = 0;
                self.learn_lateness();
                let mut decoded = self.decode(next);
                if let Ok(samples) = decoded
                    && self.skips(samples)
                {
                    let mut skipped = [0i16; SPLICE * CHANNELS];
                    skipped.copy_from_slice(&self.pcm[..SPLICE * CHANNELS]);
                    decoded = self.decode(next.wrapping_add(1));
                    if decoded.is_ok() {
                        splice(&skipped, &mut self.pcm);
                        self.skipped += 1;
                    }
                }
                decoded
            }
            waiting => {
                self.missing = self.missing.saturating_add(1);
                // As long whatever the packets' length: 2.5 ms at the least.
                let gone = usize::from(GONE) * FRAME / self.packet.max(1);
                if usize::from(self.missing) >= gone && waiting.is_none() {
                    // Stopped talking: wait for them to start again.
                    self.next = None;
                    self.follows = None;
                    self.missing = 0;
                    self.waited = 0;
                    // The cushion learned stays for when they speak again:
                    // their link stays as jittery.
                    self.surplus = Surplus::with_cushion(self.surplus.cushion());
                    return None;
                }
                let concealed = match waiting {
                    // Nothing after it has come either: it's late rather
                    // than lost, so it plays next. Each frame concealed so
                    // makes the queue a frame longer, as far as the packets'
                    // lateness, or the sender's slow clock, needs.
                    None => {
                        self.waited = self.waited.saturating_add(1);
                        self.decoder.conceal(&mut self.pcm[..frame])
                    }
                    // The next packet carries this one's forward error
                    // correction.
                    Some((sequence, _, opus))
                        if *sequence == next.wrapping_add(1) && !opus.is_empty() =>
                    {
                        self.waited = 0;
                        self.next = Some(next.wrapping_add(1));
                        let recovered = self.decoder.decode(opus, &mut self.pcm[..frame], true);
                        self.arrivals.recovered += u64::from(recovered.is_ok());
                        recovered
                    }
                    Some(_) => {
                        self.waited = 0;
                        self.next = Some(next.wrapping_add(1));
                        self.decoder.conceal(&mut self.pcm[..frame])
                    }
                };
                if let Ok(samples) = concealed {
                    self.concealed += 1;
                    self.arrivals.concealed += 1;
                    self.follows = self
                        .follows
                        .map(|follows| follows.wrapping_add(samples as u32));
                }
                concealed
            }
        };
        match decoded {
            Ok(samples) => Some(samples),
            Err(error) => {
                tracing::debug!(%error, "a call's audio packet didn't decode");
                None
            }
        }
    }

    /// The packet to play came: if frames were concealed waiting for it,
    /// it came that late, and the cushion grows by as much, so the next as
    /// late plays in time rather than concealed, which on a jittery link
    /// made voices sound robotic; after `CALM` with none late, it gives a
    /// frame back.
    fn learn_lateness(&mut self) {
        let now = std::time::Instant::now();
        let cushion = self.surplus.cushion();
        if self.waited > 0 {
            let grown = (cushion + usize::from(self.waited)).min(LATEST);
            if grown != cushion {
                self.arrivals.rebuffers += 1;
                tracing::debug!(
                    user = self.user,
                    cushion = grown,
                    "a speaker's packets come late: waiting longer for them"
                );
            }
            self.surplus.set_cushion(grown);
            self.waited = 0;
            self.late = Some(now);
        } else if cushion > START - 1
            && self
                .late
                .is_none_or(|late| now.duration_since(late) >= CALM)
        {
            self.surplus.set_cushion(cushion - 1);
            self.late = Some(now);
        }
    }

    /// Whether this account `listens` to it. Back from deafened, the decoder
    /// starts afresh: what it held is of packets long gone.
    fn heard_here(&mut self, listens: bool) {
        if !listens {
            self.unheard.get_or_insert(0);
        } else if self.unheard.take().is_some()
            && let Ok(decoder) = opus::Decoder::new(crate::voice::CHANNELS)
        {
            self.decoder = decoder;
        }
    }

    /// Whether the packet `opus` needs no decoding, and how long it is:
    /// nobody hears it, and the last one decoded, of the same kind, tells
    /// who speaks, and how loud, well enough.
    fn passed_over(&mut self, opus: &[u8]) -> Option<usize> {
        let count = self.unheard.as_mut()?;
        let at = *count;
        *count = count.wrapping_add(1);
        let (kind, samples) = self.decoded?;
        // The last two bits of the first byte being set, the packet says
        // elsewhere how many frames it has.
        let alike = opus.first() == Some(&kind) && kind & 3 != 3;
        (alike && !at.is_multiple_of(SAMPLED)).then_some(samples)
    }

    /// Decodes packet `sequence`, the first waiting, into `pcm`.
    fn decode(&mut self, sequence: u16) -> Result<usize> {
        let (_, timestamp, opus) = self.waiting.pop_front().expect("a waiting packet");
        self.next = Some(sequence.wrapping_add(1));
        let decoded = match self.passed_over(&opus) {
            Some(samples) => Ok(samples),
            None => {
                let room = &mut self.pcm[..LONGEST * CHANNELS];
                let decoded = self.decoder.decode(&opus, room, false);
                let samples = decoded.as_ref().ok().copied();
                self.decoded = opus.first().copied().zip(samples);
                decoded
            }
        };
        if let Ok(samples) = decoded {
            self.packet = samples.clamp(1, FRAME);
            self.follows = Some(timestamp.wrapping_add(samples as u32));
        }
        if decoded.is_err() {
            tracing::debug!(
                sequence,
                length = opus.len(),
                head = ?&opus[..opus.len().min(12)],
                tail = ?&opus[opus.len().saturating_sub(4)..],
                "an undecodable call audio packet"
            );
        }
        decoded
    }

    /// Counts what waits after a packet was taken, beyond the 40 ms that
    /// waits once playing starts, and says whether to skip
    /// the frame it decoded to, `samples` long, for the one after.
    fn skips(&mut self, samples: usize) -> bool {
        self.surplus.note(self.queued());
        let following = self.next.is_some_and(|next| {
            self.waiting
                .front()
                .is_some_and(|(sequence, _, opus)| *sequence == next && !opus.is_empty())
        });
        // A long packet, as music bots send, would skip more than a frame.
        if !following || samples != FRAME {
            return false;
        }
        let played = &self.pcm[..samples * usize::from(crate::voice::CHANNELS)];
        self.surplus.skips(|| {
            let power = played
                .iter()
                .map(|sample| (f32::from(*sample) / 32768.0).powi(2))
                .sum::<f32>()
                / played.len() as f32;
            power < QUIET
        })
    }
}

#[cfg(test)]
mod tests {
    /// The RTP timestamp of a sender's packet `sequence`, one 20 ms frame a
    /// packet.
    fn at(sequence: u16) -> u32 {
        u32::from(sequence) * FRAME as u32
    }

    use super::*;

    /// The voice changes only for a loss that lasts, comes back once the
    /// packets arrive again, and later each time it didn't hold.
    #[test]
    fn a_lossy_connection_changes_the_voice_and_a_clean_one_brings_it_back() {
        let mut lossy = Lossy::default();
        for _ in 0..100 {
            lossy.note((0, 100));
            lossy.note((5, 100));
            // One bad moment.
            lossy.note((40, 100));
        }
        assert_eq!(lossy.loss, 0, "a good connection keeps its quality");
        lossy.note((8, 100));
        lossy.note((12, 100));
        assert_eq!(lossy.loss, 12);
        lossy.note((90, 100));
        assert_eq!(lossy.loss, 30, "no more than Opus can use");
        let clean = |lossy: &mut Lossy| {
            let mut judged = 0;
            while lossy.loss > 0 {
                lossy.note((1, 100));
                judged += 1;
                assert!(judged < 1000, "it never came back");
            }
            judged
        };
        assert_eq!(clean(&mut lossy), Lossy::UP);
        for times in [2, 4, 4] {
            lossy.note((20, 100));
            lossy.note((20, 100));
            assert!(lossy.loss > 0);
            assert_eq!(clean(&mut lossy), Lossy::UP * times);
        }
    }

    #[test]
    fn one_sound_in_both_channels_is_told_from_two() {
        assert!(both_alike(&[0.25, 0.25, -0.5, -0.5]));
        assert!(!both_alike(&[0.25, 0.25, -0.5, -0.4]));
    }

    #[test]
    fn a_failed_socket_connects_afresh_rather_than_resuming() {
        let unreachable = std::io::Error::new(std::io::ErrorKind::HostUnreachable, "no route");
        assert!(socket_failed(&anyhow::Error::from(unreachable)));
        let gone = std::io::Error::new(std::io::ErrorKind::BrokenPipe, "the reader stopped");
        assert!(socket_failed(&anyhow::Error::from(gone)));
        let closed = Closed {
            code: Some(4015),
            reason: String::new(),
        };
        assert!(!socket_failed(&anyhow::Error::from(closed)));
    }

    #[test]
    fn a_tick_takes_only_a_whole_frame_of_the_microphone() {
        let mut pcm = vec![1.0; FRAME * 2];
        let mut buffer: VecDeque<f32> = (0..FRAME / 2).map(|at| at as f32).collect();
        assert!(!take_frame(&mut buffer, &mut pcm));
        assert_eq!(
            buffer.len(),
            FRAME / 2,
            "what waited stays for the next tick"
        );
        buffer.extend((FRAME / 2..FRAME * 3 / 2).map(|at| at as f32));
        assert!(take_frame(&mut buffer, &mut pcm));
        assert_eq!(&pcm[..4], &[0.0, 0.0, 1.0, 1.0]);
        assert_eq!(pcm[FRAME * 2 - 1], (FRAME - 1) as f32);
        assert_eq!(buffer.front(), Some(&(FRAME as f32)));
    }

    fn tone(encoder: &mut opus::Encoder, frame: usize) -> Vec<u8> {
        let pcm: Vec<f32> = (0..FRAME)
            .map(|at| {
                ((frame * FRAME + at) as f32 * 330.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.5
            })
            .collect();
        let mut packet = vec![0; 1500];
        let length = encoder.encode_float(&pcm, &mut packet).unwrap();
        packet.truncate(length);
        packet
    }

    #[test]
    fn a_speaker_waits_reorders_conceals_and_stops() {
        let mut encoder = opus::Encoder::new(1, opus::Application::Voice, BITRATE).unwrap();
        let mut speaker = Speaker::new(7).unwrap();
        let packets: Vec<Vec<u8>> = (0..8).map(|frame| tone(&mut encoder, frame)).collect();
        // Two packets aren't enough to start.
        speaker.push(65_534, at(65_534), packets[0].clone());
        speaker.push(65_535, at(65_535), packets[1].clone());
        assert!(speaker.next().is_none(), "waits for 60 ms");
        // The fourth arrives before the third, across the wrap.
        speaker.push(1, at(1), packets[3].clone());
        speaker.push(0, at(0), packets[2].clone());
        for _ in 0..4 {
            assert_eq!(speaker.next().map(<[i16]>::len), Some(FRAME * 2));
        }
        assert!(speaker.waiting.is_empty());
        // A packet that comes too late is dropped, not played.
        speaker.push(65_535, at(65_535), packets[1].clone());
        assert!(speaker.waiting.is_empty());
        // Packet 2 is lost: it's concealed from packet 3's error correction.
        speaker.push(3, at(3), packets[5].clone());
        assert!(speaker.next().is_some(), "packet 2, rebuilt");
        assert!(speaker.next().is_some(), "packet 3");
        // Then silence: concealed briefly, then the speaker stops.
        let played = std::iter::from_fn(|| speaker.next().map(|_| ())).count();
        assert_eq!(played, usize::from(GONE) - 1);
        assert!(speaker.next.is_none());
    }

    /// A word shorter than the cushion waited for packets that never came,
    /// and played stuck to the next thing said, or never.
    /// Deafened, a voice's packets go by as fast and say it speaks, one in
    /// three decoded; listening again, it plays whole.
    #[test]
    fn a_voice_nobody_hears_is_decoded_now_and_then() {
        let mut encoder = opus::Encoder::new(1, opus::Application::Voice, 64_000).unwrap();
        let mut speaker = Speaker::new(7).unwrap();
        let loud = |samples: &[i16]| samples.iter().any(|sample| sample.abs() > 3000);
        let (mut played, mut spoke) = (0, 0);
        for frame in 0..60u16 {
            speaker.heard_here(!(20..40).contains(&frame));
            speaker.push(frame, at(frame), tone(&mut encoder, usize::from(frame)));
            if let Some(samples) = speaker.next() {
                assert_eq!(samples.len(), FRAME * CHANNELS);
                played += 1;
                spoke += usize::from(loud(samples));
            }
        }
        assert!(played >= 57 && spoke >= 55, "{played} played, {spoke} loud");
        speaker.heard_here(false);
        let kind = speaker.decoded.expect("decoded").0;
        let decoded = (0..30)
            .filter(|_| speaker.passed_over(&[kind]).is_none())
            .count();
        assert_eq!(decoded, 10);
        assert_eq!(speaker.passed_over(&[kind ^ 0x80]), None, "another kind");
        speaker.heard_here(true);
        assert_eq!(speaker.passed_over(&[kind]), None, "heard, each is");
    }

    #[test]
    fn a_word_too_short_to_fill_the_cushion_still_plays() {
        let mut encoder = opus::Encoder::new(1, opus::Application::Voice, BITRATE).unwrap();
        let mut speaker = Speaker::new(7).unwrap();
        speaker.push(1, at(1), tone(&mut encoder, 0));
        speaker.heard = std::time::Instant::now()
            .checked_sub(Duration::from_millis(100))
            .expect("an instant a moment ago");
        assert_eq!(speaker.next().map(<[i16]>::len), Some(FRAME * 2));
        assert_eq!(speaker.queued(), 0);
    }

    #[test]
    fn the_end_of_speech_plays_to_the_last_frame() {
        // 1.5 s of speech, a word dying away at -45 dBFS, then the five
        // silent frames Discord's clients send as they stop, one packet a
        // tick. None is skipped: the 40 ms waiting is the cushion, not a
        // surplus, and the dying word isn't quiet enough to go unheard.
        let mut encoder = opus::Encoder::new(1, opus::Application::Voice, BITRATE).unwrap();
        let mut speaker = Speaker::new(7).unwrap();
        let mut packets: Vec<Vec<u8>> = (0..75).map(|frame| tone(&mut encoder, frame)).collect();
        for frame in 75..78 {
            let pcm: Vec<f32> = (0..FRAME)
                .map(|at| ((frame * FRAME + at) as f32 * 0.04).sin() * 0.008)
                .collect();
            let mut packet = vec![0; 1500];
            let length = encoder.encode_float(&pcm, &mut packet).unwrap();
            packet.truncate(length);
            packets.push(packet);
        }
        packets.extend(std::iter::repeat_n(
            SILENCE.to_vec(),
            usize::from(SILENT_FRAMES),
        ));
        let mut played = 0;
        for tick in 0..packets.len() + 20 {
            if let Some(packet) = packets.get(tick) {
                speaker.push(tick as u16, at(tick as u16), packet.clone());
            }
            played += usize::from(speaker.next().is_some());
        }
        // Then concealed briefly before the speaker stops.
        assert_eq!(played, packets.len() + usize::from(GONE) - 1);
    }

    #[test]
    fn a_late_packet_is_concealed_then_played() {
        let mut encoder = opus::Encoder::new(1, opus::Application::Voice, BITRATE).unwrap();
        let mut speaker = Speaker::new(7).unwrap();
        let packets: Vec<Vec<u8>> = (0..5).map(|frame| tone(&mut encoder, frame)).collect();
        for sequence in 0..3 {
            speaker.push(
                sequence,
                at(sequence),
                packets[usize::from(sequence)].clone(),
            );
        }
        for _ in 0..3 {
            assert!(speaker.next().is_some());
        }
        // Packet 3 is late: its 20 ms is concealed rather than silent.
        let concealed = speaker.next().expect("a concealed frame");
        assert!(concealed.iter().any(|sample| *sample != 0));
        // It comes, and plays next, with packet 4 waiting behind it.
        speaker.push(3, at(3), packets[3].clone());
        speaker.push(4, at(4), packets[4].clone());
        assert!(speaker.next().is_some());
        assert_eq!(speaker.next, Some(4));
        assert_eq!(speaker.waiting.len(), 1);
    }

    /// A speaker whose packets come late gets a longer cushion, kept while
    /// they pause, so the next as late plays in time; it shrinks again after
    /// a calm stretch.
    #[test]
    fn late_packets_grow_the_cushion_until_a_calm_stretch() {
        let mut encoder = opus::Encoder::new(1, opus::Application::Voice, BITRATE).unwrap();
        let mut speaker = Speaker::new(7).unwrap();
        let packets: Vec<Vec<u8>> = (0..20).map(|frame| tone(&mut encoder, frame)).collect();
        for sequence in 0..3 {
            speaker.push(
                sequence,
                at(sequence),
                packets[usize::from(sequence)].clone(),
            );
        }
        for _ in 0..3 {
            assert!(speaker.next().is_some());
        }
        // Packet 3 comes 40 ms late: two frames concealed waiting for it.
        assert!(speaker.next().is_some());
        assert!(speaker.next().is_some());
        for sequence in 3..6 {
            speaker.push(
                sequence,
                at(sequence),
                packets[usize::from(sequence)].clone(),
            );
        }
        assert!(speaker.next().is_some(), "packet 3 plays");
        assert_eq!(speaker.surplus.cushion(), START - 1 + 2);
        // They pause, and speak again: it starts once the cushion is full.
        while speaker.next().is_some() {}
        for sequence in 10..14 {
            speaker.push(
                sequence,
                at(sequence),
                packets[usize::from(sequence)].clone(),
            );
        }
        assert!(speaker.next().is_none(), "four wait; five are needed");
        speaker.push(14, at(14), packets[14].clone());
        assert!(speaker.next().is_some());
        assert_eq!(speaker.surplus.cushion(), START - 1 + 2, "kept");
        // Ten seconds with none late gives a frame back.
        speaker.late = Some(std::time::Instant::now() - CALM);
        assert!(speaker.next().is_some());
        assert_eq!(speaker.surplus.cushion(), START - 1 + 1);
    }

    #[test]
    fn a_skipped_frame_fades_into_the_next() {
        let skipped = [1000i16; SPLICE * CHANNELS];
        let mut next = vec![-1000i16; FRAME * CHANNELS];
        splice(&skipped, &mut next);
        assert_eq!(&next[..2], &[1000, 1000]);
        assert!(next.windows(2).all(|pair| pair[1] <= pair[0]), "no jump");
        assert!(
            next[SPLICE * CHANNELS..]
                .iter()
                .all(|sample| *sample == -1000)
        );
    }

    /// A skipped frame's start carries on from the frame that played before
    /// it, as the decoder made it right after, so the splice starts where
    /// playing left off: even into a frame of the opposite phase, it moves
    /// no faster than the tone itself.
    #[test]
    fn a_splice_carries_on_from_what_played() {
        let mut encoder = opus::Encoder::new(1, opus::Application::Voice, BITRATE).unwrap();
        let mut speaker = Speaker::new(7).unwrap();
        // A tone, inverted from frame 4, which plays in frame 3's place.
        for sequence in 0..6u16 {
            let sign = if sequence >= 4 { -1.0 } else { 1.0 };
            let pcm: Vec<f32> = (0..FRAME)
                .map(|at| {
                    let at = usize::from(sequence) * FRAME + at;
                    sign * (at as f32 * 330.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.5
                })
                .collect();
            let mut packet = vec![0; 1500];
            let length = encoder.encode_float(&pcm, &mut packet).unwrap();
            packet.truncate(length);
            speaker.push(sequence, at(sequence), packet);
        }
        let mut played: Vec<i16> = Vec::new();
        for _ in 0..3 {
            played.extend_from_slice(speaker.next().unwrap());
        }
        // Frames to spare for a whole second: the next one goes.
        speaker.surplus = Surplus::with_cushion(START - 1);
        for _ in 0..50 {
            speaker.surplus.note(10);
        }
        played.extend_from_slice(speaker.next().unwrap());
        assert_eq!(speaker.next, Some(5), "frame 3 was skipped");
        let steps = |samples: &[i16]| {
            samples
                .iter()
                .zip(&samples[CHANNELS..])
                .map(|(a, b)| (i32::from(*b) - i32::from(*a)).abs())
                .max()
                .unwrap()
        };
        let joined = 3 * FRAME * CHANNELS;
        // The tone's own steps, after the decoder settles.
        let tone = steps(&played[FRAME * CHANNELS..joined]);
        let splice = steps(&played[joined - CHANNELS..joined + SPLICE * CHANNELS + CHANNELS]);
        assert!(
            splice <= tone * 5 / 4,
            "the splice steps {splice}, the tone {tone}"
        );
    }

    #[test]
    fn a_long_packet_plays_over_as_many_ticks() {
        // A music bot passing a source's Opus through can send 60 ms
        // packets: each plays as three 20 ms frames, then the next.
        let mut encoder = opus::Encoder::new(2, opus::Application::Audio, BITRATE).unwrap();
        let mut speaker = Speaker::new(7).unwrap();
        let music: Vec<f32> = (0..FRAME * 3 * 2)
            .map(|at| (at as f32 * 0.01).sin() * 0.25)
            .collect();
        for sequence in 0..START as u16 {
            let mut packet = vec![0; 4000];
            let length = encoder.encode_float(&music, &mut packet).unwrap();
            packet.truncate(length);
            speaker.push(sequence, at(sequence), packet);
        }
        for tick in 0..START * 3 {
            assert_eq!(
                speaker.next().map(<[i16]>::len),
                Some(FRAME * 2),
                "tick {tick}"
            );
            assert_eq!(speaker.waiting.len(), START - 1 - tick / 3);
        }
    }

    /// A sender with 10 ms packets had one played each 20 ms, with 10 ms of
    /// silence after it.
    #[test]
    fn short_packets_play_without_gaps() {
        let mut encoder = opus::Encoder::new(2, opus::Application::Audio, BITRATE).unwrap();
        let mut speaker = Speaker::new(7).unwrap();
        for sequence in 0..8u16 {
            let music: Vec<f32> = (0..FRAME / 2)
                .flat_map(|at| {
                    let at = usize::from(sequence) * FRAME / 2 + at;
                    [(at as f32 * 0.06).sin() * 0.5; 2]
                })
                .collect();
            let mut packet = vec![0; 4000];
            let length = encoder.encode_float(&music, &mut packet).unwrap();
            packet.truncate(length);
            speaker.push(sequence, at(sequence) / 2, packet);
        }
        for tick in 0..4 {
            let played = speaker.next().expect("20 ms").to_vec();
            assert_eq!(played.len(), FRAME * CHANNELS, "tick {tick}");
            assert_eq!(speaker.waiting.len(), 6 - tick * 2);
            if tick > 0 {
                for half in played.chunks_exact(FRAME * CHANNELS / 2) {
                    assert!(crate::level::dbfs_i16(half).0 > -20.0, "tick {tick}");
                }
            }
        }
        // They stopped: concealed as long as others are, then nothing.
        let concealed = (0..20).take_while(|_| speaker.next().is_some()).count();
        assert!((3..=6).contains(&concealed), "{concealed} ticks");
    }

    #[test]
    fn learns_whose_audio_from_speaking_and_video_messages() {
        let (video, _) = call_video::video(1);
        let mut media = Media::new(video, Arc::default()).unwrap();
        media.learn(5, &json!({"user_id": "7", "ssrc": 100, "speaking": 1}));
        // Already talking when BACKCORD joined: only op 12 names their audio.
        media.learn(
            12,
            &json!({"user_id": "8", "audio_ssrc": 200, "video_ssrc": 0, "streams": []}),
        );
        media.learn(
            12,
            &json!({"user_id": "9", "audio_ssrc": 0, "video_ssrc": 0}),
        );
        assert_eq!(media.users, HashMap::from([(100, 7), (200, 8)]));
    }

    /// A camera turned off while the call reconnected was still announced
    /// once it resumed, and the others kept a tile of it that never moved.
    #[test]
    fn a_camera_turned_off_with_no_connection_is_told_of_on_the_next() {
        let (video, _) = call_video::video(1);
        let mut media = Media::new(video, Arc::default()).unwrap();
        media.keep(Order::Film(None), 7);
        assert!(!media.untold, "none filmed");
        let (_sender, camera) = call_video::camera(1280, 720, 30, 2500);
        media.keep(Order::Film(Some(camera)), 7);
        assert!(media.filming.is_some());
        media.keep(Order::Film(None), 7);
        assert!(media.filming.is_none() && media.untold);
        assert!(media.numbering.is_some(), "for one turned on again");
    }

    /// The memory table says what a voice takes, its packets waiting too.
    #[test]
    fn a_voice_weighs_its_decoder_its_sound_and_its_packets() {
        let voices = || crate::held::VOICES.row("Call", "Voices").bytes;
        let mut speaker = Speaker::new(7).unwrap();
        let alone = speaker.bytes();
        assert!(speaker.decoder.bytes() > 1000, "libopus says its size");
        assert!(alone > speaker.decoder.bytes() + (LONGEST + FRAME) * CHANNELS * 2);
        assert!(alone < 1_000_000, "{alone}");
        // More than all the voices of the tests beside this one.
        const LARGE: usize = 16 << 20;
        speaker.push(1, 0, Vec::with_capacity(LARGE));
        assert_eq!(speaker.bytes(), alone + LARGE);
        assert!(voices() < Some(LARGE as u64), "not weighed yet");
        speaker.weigh();
        assert!(voices() >= Some(LARGE as u64));
        drop(speaker);
        assert!(voices() < Some(LARGE as u64));
    }

    /// Someone who leaves while they speak with priority kept the others
    /// turned down, and their sound's place, for the rest of the call.
    #[test]
    fn who_leaves_takes_their_sound_and_priority_along() {
        let (video, _) = call_video::video(1);
        let mut media = Media::new(video, Arc::default()).unwrap();
        // Ids no other test gives priority, which is process-wide.
        media.learn(5, &json!({"user_id": "970001", "ssrc": 100, "speaking": 5}));
        media.learn(5, &json!({"user_id": "970002", "ssrc": 200, "speaking": 1}));
        media.speakers.insert(100, Speaker::new(970_001).unwrap());
        media.speakers.insert(200, Speaker::new(970_002).unwrap());
        media.dropped.insert(100, ("sealed".into(), 1));
        assert!(crate::priority::is_priority(970_001));
        media.learn(13, &json!({"user_id": "970001"}));
        assert!(!crate::priority::is_priority(970_001));
        assert_eq!(media.users, HashMap::from([(200, 970_002)]));
        assert_eq!(media.speakers.keys().collect::<Vec<_>>(), [&200]);
        assert!(media.dropped.is_empty());
    }

    /// Plays `seconds` of someone talking without a pause, their packets
    /// sent `ppm` slower than the ticks (faster if negative) and each
    /// arriving up to `jitter` ms late, and returns how many came too late
    /// to play and the most that waited.
    fn talk_without_a_pause(ppm: f64, jitter: u64, seconds: u64) -> (usize, usize) {
        let mut encoder = opus::Encoder::new(1, opus::Application::Voice, BITRATE).unwrap();
        let mut speaker = Speaker::new(7).unwrap();
        // Speech has quiet moments: 60 ms in every 200 here.
        let packets: Vec<Vec<u8>> = (0..50)
            .map(|frame| {
                if frame % 10 >= 7 {
                    let mut packet = vec![0; 1500];
                    let length = encoder.encode_float(&[0.0; FRAME], &mut packet).unwrap();
                    packet.truncate(length);
                    packet
                } else {
                    tone(&mut encoder, frame)
                }
            })
            .collect();
        let mut random = 12_345u64;
        let mut arrivals: Vec<(u64, u16)> = (0..seconds * 50)
            .map(|index| {
                random = random
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1);
                let late = (random >> 33) % (jitter * 1000 + 1);
                let sent = (index as f64 * 20_000.0 * (1.0 + ppm * 1e-6)) as u64;
                (sent + late, index as u16)
            })
            .collect();
        arrivals.sort();
        let (mut late, mut most) = (0, 0);
        let mut arrivals = arrivals.into_iter().peekable();
        for tick in 0..seconds * 50 {
            while let Some((_, sequence)) = arrivals.next_if(|(at, _)| *at <= tick * 20_000) {
                if speaker.next.is_some_and(|next| before(sequence, next)) {
                    late += 1;
                }
                speaker.push(
                    sequence,
                    at(sequence),
                    packets[usize::from(sequence) % 50].clone(),
                );
            }
            most = most.max(speaker.waiting.len());
            speaker.next();
        }
        (late, most)
    }

    #[test]
    fn a_slow_senders_clock_doesnt_make_them_choppy() {
        // A sound card 50 ppm slow takes 90 ms in 30 minutes; 2000 ppm
        // takes as much in 45 s.
        let (late, _) = talk_without_a_pause(2000.0, 15, 120);
        assert!(late < 10, "{late} packets came too late to play");
    }

    #[test]
    fn a_fast_senders_clock_doesnt_build_up_delay() {
        let (_, most) = talk_without_a_pause(-2000.0, 15, 120);
        assert!(most <= START + 2, "{most} packets waited");
    }

    /// A sender whose every other packet end-to-end encryption drops, as a
    /// user's log showed for hours, plays a frame a tick, not half speed.
    #[test]
    fn dropped_packets_play_as_nothing_rather_than_lost() {
        let mut encoder = opus::Encoder::new(1, opus::Application::Voice, BITRATE).unwrap();
        let mut speaker = Speaker::new(7).unwrap();
        for frame in 0..10u16 {
            // Each dropped packet shares the next frame's timestamp.
            speaker.push(frame * 2, at(frame), tone(&mut encoder, usize::from(frame)));
            speaker.skip(frame * 2 + 1, at(frame + 1));
        }
        for tick in 0..10 {
            assert!(speaker.next().is_some(), "tick {tick}");
        }
        // All ten played; only the last skipped packet is left, which the
        // next tick passes over.
        assert_eq!(speaker.queued(), 0, "{:?}", speaker.waiting);
        assert_eq!(speaker.next, Some(19));
    }

    /// A burst of dropped packets between two frames, as at the start of
    /// people's speech in that log, neither pushes frames out of the queue
    /// nor plays as half a second concealed.
    #[test]
    fn a_burst_of_dropped_packets_keeps_the_frames_around_it() {
        let mut encoder = opus::Encoder::new(1, opus::Application::Voice, BITRATE).unwrap();
        let mut speaker = Speaker::new(7).unwrap();
        // The burst comes within a frame, sharing a timestamp.
        speaker.push(0, at(0), tone(&mut encoder, 0));
        for sequence in 1..=30 {
            speaker.skip(sequence, at(1));
        }
        for (frame, sequence) in (31..34).enumerate() {
            speaker.push(
                sequence,
                at(frame as u16 + 1),
                tone(&mut encoder, frame + 1),
            );
        }
        assert_eq!(speaker.queued(), 4);
        for _ in 0..4 {
            assert!(speaker.next().is_some());
        }
        assert!(speaker.waiting.is_empty(), "{:?}", speaker.waiting);
        // A packet that comes after its sequence number was skipped plays.
        speaker.skip(34, at(4));
        speaker.push(34, at(4), tone(&mut encoder, 5));
        assert_eq!(speaker.queued(), 1);
        // Skipped ones alone don't start a speaker.
        let mut quiet = Speaker::new(8).unwrap();
        for sequence in 0..10 {
            quiet.skip(sequence, at(sequence));
        }
        assert!(quiet.next().is_none());
    }

    /// A sender whose frames all stop decrypting, as when their key for a
    /// new epoch hasn't come, stops after 100 ms and stays silent: the
    /// dropped packets that pile up while it's stopped don't start it again
    /// to conceal frames that never were.
    #[test]
    fn dropped_packets_alone_dont_start_a_stopped_speaker() {
        let mut encoder = opus::Encoder::new(1, opus::Application::Voice, BITRATE).unwrap();
        let mut speaker = Speaker::new(7).unwrap();
        for sequence in 0..10u16 {
            speaker.push(
                sequence,
                at(sequence),
                tone(&mut encoder, usize::from(sequence)),
            );
        }
        let mut sounding = 0;
        for tick in 0..400u16 {
            if tick >= 10 {
                speaker.skip(tick, at(tick));
            }
            sounding += usize::from(speaker.next().is_some());
        }
        // Ten frames, then concealed until it's gone.
        assert_eq!(sounding, 10 + usize::from(GONE) - 1);
        assert!(speaker.next.is_none());
        // Speech that decrypts again plays at once.
        for sequence in 400..403u16 {
            speaker.push(
                sequence,
                at(sequence),
                tone(&mut encoder, usize::from(sequence)),
            );
        }
        assert!(speaker.next().is_some());
        assert_eq!(speaker.next, Some(401));
    }

    /// What a call's thread does through a 300 ms stall on a machine where
    /// reading a packet is slow, `catch_up` deciding how many a tick reads
    /// before it plays: someone talking, a camera's video at 300 packets a
    /// second, and RTCP. Time is counted, not measured: a datagram of
    /// audio takes 100 µs, RTCP 150 and video 300, about fifty times what
    /// opening and parsing one takes here (0.6 to 3 µs, and DAVE about as
    /// much again for audio), as on a slow processor that a game keeps busy. Between ticks it reads a packet at a time, and a due
    /// tick waits for the packet being read, as `select!` does. Returns the
    /// longest a tick's microphone waited, once due, for the tick before to
    /// finish reading (the stall's missed ticks come at once, so each waits
    /// for the last), the audio packets that came too late to play, and the
    /// ticks from the stall on that played nothing for the speaker.
    fn through_a_stall(catch_up: impl Fn(usize, Duration) -> bool) -> (Duration, usize, usize) {
        #[derive(Clone, Copy)]
        enum Kind {
            Audio(u16),
            Video,
            Rtcp,
        }
        let mut encoder = opus::Encoder::new(1, opus::Application::Voice, BITRATE).unwrap();
        let packet = tone(&mut encoder, 0);
        let mut speaker = Speaker::new(7).unwrap();
        let micros = |micros: u64| Duration::from_micros(micros);
        let (stall, stalled_for, end) = (micros(1_000_000), micros(300_000), micros(3_000_000));
        let mut arrivals: Vec<(Duration, Kind)> = Vec::new();
        for frame in 0..(end.as_micros() / 20_000) as u16 {
            arrivals.push((
                micros(3_000 + u64::from(frame) * 20_000),
                Kind::Audio(frame),
            ));
        }
        for at in (0..end.as_micros() as u64).step_by(3_333) {
            arrivals.push((micros(at + 500), Kind::Video));
        }
        for at in (0..end.as_micros() as u64).step_by(100_000) {
            arrivals.push((micros(at + 7_000), Kind::Rtcp));
        }
        arrivals.sort_by_key(|(at, _)| *at);
        let cost = |kind: Kind| match kind {
            Kind::Audio(_) => micros(100),
            Kind::Video => micros(300),
            Kind::Rtcp => micros(150),
        };
        let mut socket = arrivals.into_iter().peekable();
        let mut read = |now: &mut Duration, speaker: &mut Speaker, late: &mut usize| {
            let (_, kind) = socket.next_if(|(at, _)| *at <= *now)?;
            if let Kind::Audio(sequence) = kind {
                if speaker.next.is_some_and(|next| before(sequence, next)) {
                    *late += 1;
                }
                speaker.push(sequence, at(sequence), packet.clone());
            }
            *now += cost(kind);
            Some(())
        };
        let (mut now, mut due, mut sent) = (Duration::ZERO, Duration::ZERO, Duration::ZERO);
        let (mut held, mut late, mut silent) = (Duration::ZERO, 0, 0);
        while due < end {
            if now >= stall && now < stall + stalled_for {
                // Held up by something else, not by reading.
                now = stall + stalled_for;
                sent = now;
            }
            if now < due {
                // Between ticks: one packet, or wait for the next to come.
                if read(&mut now, &mut speaker, &mut late).is_none() {
                    now = due.min(now + micros(100));
                }
                continue;
            }
            // A tick: the microphone goes out, the socket is read, and
            // everyone plays.
            held = held.max(now - due.max(sent));
            sent = now;
            let started = now;
            let mut count = 0;
            while catch_up(count, now - started)
                && read(&mut now, &mut speaker, &mut late).is_some()
            {
                count += 1;
            }
            let played = speaker.next().is_some();
            if due >= stall && !played {
                silent += 1;
            }
            due += micros(20_000);
        }
        (held, late, silent)
    }

    #[test]
    fn reading_after_a_stall_doesnt_hold_up_the_microphone() {
        let (held, late, silent) = through_a_stall(catches_up);
        // Never longer than the budget and a packet.
        assert!(
            held <= CATCH_UP_TIME + Duration::from_micros(300),
            "{held:?}"
        );
        // The speaker's audio was all read in time to play, and played on
        // every tick from the stall on, concealed while it waited.
        assert_eq!((late, silent), (0, 0));
        // Reading up to 64 packets whatever they cost held the ticks up.
        let (held, _, _) = through_a_stall(|read, _| read < CATCH_UP);
        assert!(held > Duration::from_millis(10), "{held:?}");
    }

    /// A sender's 48 frames, one packet a tick, with two more packets that
    /// DAVE drops after the 20th: each holding a frame's time of its own if
    /// `own_time`, coming on their own ticks, or else sharing the 20th's
    /// timestamp and coming with it. Returns the ticks that sounded and the
    /// fewest packets that waited to play after a tick once the dropped
    /// ones were passed, two ticks after the second came.
    fn two_dropped(own_time: bool) -> (usize, usize) {
        let mut encoder = opus::Encoder::new(1, opus::Application::Voice, BITRATE).unwrap();
        let mut speaker = Speaker::new(7).unwrap();
        // By tick, what comes: (sequence, timestamp, dropped).
        let mut ticks: Vec<Vec<(u16, u32, bool)>> = Vec::new();
        for frame in 0..48u16 {
            let sequence = if frame < 20 { frame } else { frame + 2 };
            let timestamp = if own_time { at(sequence) } else { at(frame) };
            ticks.push(vec![(sequence, timestamp, false)]);
            if frame == 19 {
                let dropped = [(20, at(20), true), (21, at(21), true)];
                if own_time {
                    ticks.extend(dropped.map(|packet| vec![packet]));
                } else {
                    ticks
                        .last_mut()
                        .unwrap()
                        .extend(dropped.map(|(sequence, _, _)| (sequence, at(19), true)));
                }
            }
        }
        let (mut sounded, mut fewest) = (0, usize::MAX);
        for tick in 0..ticks.len() + 20 {
            for &(sequence, timestamp, dropped) in ticks.get(tick).into_iter().flatten() {
                if dropped {
                    speaker.skip(sequence, timestamp);
                } else {
                    speaker.push(sequence, timestamp, tone(&mut encoder, tick));
                }
            }
            sounded += usize::from(speaker.next().is_some());
            if (24..ticks.len()).contains(&tick) {
                fewest = fewest.min(speaker.queued());
            }
        }
        (sounded, fewest)
    }

    /// Dropped packets each a frame later than the last, as from a sender
    /// some of whose frames don't decrypt, held 20 ms of their audio:
    /// concealed in their place, they keep the sender's timing, and the
    /// 40 ms cushion that waits for late packets. Played from the next
    /// packet instead, the frames after came 40 ms early, and nothing was
    /// left waiting for a late one.
    #[test]
    fn dropped_packets_that_held_time_are_concealed_in_place() {
        let (sounded, fewest) = two_dropped(true);
        assert_eq!(sounded, 50 + usize::from(GONE) - 1);
        assert_eq!(fewest, START - 1);
    }

    /// Dropped packets that share a timestamp held no time of their own,
    /// as in the log #176 fixed: they play as nothing, and the frames
    /// around them keep the cushion.
    #[test]
    fn dropped_packets_sharing_a_timestamp_play_as_nothing() {
        let (sounded, fewest) = two_dropped(false);
        assert_eq!(sounded, 48 + usize::from(GONE) - 1);
        assert_eq!(fewest, START - 1);
    }

    #[test]
    fn diagnostics_count_the_microphone_and_late_ticks() {
        let mut diagnostics = Diagnostics::new();
        for waiting in [FRAME * 2, FRAME / 2, 0, FRAME] {
            diagnostics.microphone(waiting, 10);
        }
        assert_eq!(
            (
                diagnostics.mic_frames,
                diagnostics.mic_underfilled,
                diagnostics.mic_empty
            ),
            (4, 1, 1)
        );
        assert_eq!(
            (diagnostics.mic_fewest, diagnostics.mic_dropped),
            (Some(0), 40)
        );
        // 99 ticks on time and one 40 ms late: 99 in 100 within the first
        // step, and the latest beyond the steps counted.
        for _ in 0..99 {
            diagnostics.tick(Duration::from_micros(100));
        }
        diagnostics.tick(Duration::from_millis(40));
        assert_eq!(diagnostics.late_p99(), Duration::from_micros(LATE_STEP));
        assert_eq!(diagnostics.latest, Duration::from_millis(40));
        diagnostics.tick(Duration::from_millis(40));
        assert_eq!(
            diagnostics.late_p99(),
            Duration::from_micros(LATE_STEP * LATE_STEPS as u64)
        );
        let mut speakers = HashMap::from([(1, Speaker::new(7).unwrap())]);
        speakers.get_mut(&1).unwrap().concealed = 3;
        diagnostics.log(&mut speakers);
        assert_eq!(speakers[&1].concealed, 0);
        assert_eq!(diagnostics.mic_frames, 0);
    }

    /// What waits because the voice gate sent it late is let go of once, by
    /// the gate; more than that, as from a fast clock, goes here.
    #[test]
    fn the_gates_delay_isnt_cut_twice() {
        const HALF: usize = FRAME / 2;
        // How many frames wait after 20 s in which the gate catches up on
        // `late` blocks of 11 frames, one each 13 ticks.
        let waiting = |mut late: usize| {
            let mut surplus = Surplus::with_cushion(7);
            let mut buffer: VecDeque<f32> = std::iter::repeat_n(0.0, FRAME * 11).collect();
            for tick in 1..=1000 {
                cut_surplus(&mut surplus, &mut buffer, late * HALF);
                buffer.drain(..FRAME);
                let mut comes = FRAME;
                if tick % 13 == 0 && late > 0 {
                    late -= 1;
                    comes -= HALF;
                }
                buffer.extend(std::iter::repeat_n(0.0, comes));
            }
            buffer.len() / FRAME
        };
        assert_eq!(waiting(8), 7, "4 frames, by the gate alone");
        assert_eq!(waiting(0), 7, "4 frames, by the call");
        assert_eq!(waiting(12), 5, "6 frames, by the gate alone");
    }

    #[test]
    fn a_long_stall_keeps_only_the_newest() {
        let mut encoder = opus::Encoder::new(1, opus::Application::Voice, BITRATE).unwrap();
        let mut speaker = Speaker::new(7).unwrap();
        let packet = tone(&mut encoder, 0);
        for sequence in 0..(MOST as u16 + 10) {
            speaker.push(sequence, at(sequence), packet.clone());
        }
        assert_eq!(speaker.waiting.len(), MOST);
        assert_eq!(
            speaker.waiting.front().map(|(sequence, _, _)| *sequence),
            Some(10)
        );
    }

    #[test]
    fn speech_goes_out_with_the_voice_gate_closed_and_over_the_microphone() {
        let _testing = crate::soundpad::testing();
        crate::soundpad::stop_speaking();
        crate::soundpad::stop();
        // The gate closed and nothing said: nothing goes.
        let mut pcm = vec![0.0f32; FRAME * 2];
        let mut speech = vec![0.0f32; FRAME * 2];
        assert!(!fill_frame(&mut pcm, &mut speech, None));
        // Said with the gate closed, it goes alone, over silence.
        crate::soundpad::speak(&[16384; 4], 1.0);
        pcm.fill(0.3);
        assert!(fill_frame(&mut pcm, &mut speech, None));
        assert!(pcm.iter().all(|sample| *sample == 0.0));
        assert_eq!(speech[..6], [0.5, 0.5, 0.5, 0.5, 0.0, 0.0]);
        // With the gate open, beside the microphone's frame, and added
        // over it once the widener's done.
        crate::soundpad::speak(&[16384; 2], 1.0);
        let mut microphone: VecDeque<f32> = std::iter::repeat_n(0.25, FRAME).collect();
        assert!(fill_frame(&mut pcm, &mut speech, Some(&mut microphone)));
        assert_eq!(pcm[..4], [0.25; 4]);
        crate::soundpad::add_spoken(&mut pcm, &speech);
        assert_eq!(pcm[..4], [0.75, 0.75, 0.25, 0.25]);
        assert!(microphone.is_empty() && !crate::soundpad::speaking());
        // A microphone short of a frame with nothing said sends nothing.
        let mut short: VecDeque<f32> = std::iter::repeat_n(0.25, FRAME / 2).collect();
        assert!(!fill_frame(&mut pcm, &mut speech, Some(&mut short)));
    }

    #[test]
    fn soundpads_sound_goes_out_with_the_voice_gate_closed() {
        let _testing = crate::soundpad::testing();
        crate::soundpad::stop_speaking();
        crate::soundpad::stop();
        let mut pcm = vec![0.3f32; FRAME * 2];
        let mut speech = vec![0.0f32; FRAME * 2];
        // Soundboard Everywhere's sound, played while keeping quiet.
        assert!(crate::soundpad::play(
            crate::soundpad::begin(),
            &[16384; 4],
            1.0
        ));
        assert!(fill_frame(&mut pcm, &mut speech, None));
        assert!(pcm[..4].iter().all(|sample| *sample != 0.3));
        assert!(pcm[..4].iter().any(|sample| *sample > 0.0));
        crate::soundpad::stop();
        assert!(!fill_frame(&mut pcm, &mut speech, None));
    }

    #[tokio::test]
    async fn leaving_doesnt_wait_for_a_connection_that_wont_come_back() {
        let (give, mut orders) = mpsc::unbounded_channel();
        assert!(give.send(Order::Want(HashMap::new())).is_ok());
        assert!(give.send(Order::Leave).is_ok());
        let mut held = Vec::new();
        let ended = unless_called(std::future::pending::<()>(), &mut orders, &mut held).await;
        assert!(matches!(ended, Err(called) if matches!(*called, Ended::Left)));
        // What it heard of cameras isn't lost.
        assert_eq!(held.len(), 1);
        let done = unless_called(std::future::ready(7), &mut orders, &mut held).await;
        assert!(matches!(done, Ok(7)));
    }
}

/// Broken data for what plays a speaker's packets. See broken.rs.
#[cfg(test)]
mod broken_data {
    use super::*;
    use crate::broken::{MIB, throw};

    /// A speaker's Opus, damaged, out of order and with gaps: each 20 ms
    /// plays something or nothing.
    #[test]
    fn broken_data_voices_are_concealed() {
        let mut encoder = opus::Encoder::new(1, opus::Application::Voice, 64_000).unwrap();
        let samples = (0..8)
            .map(|frame| {
                let tone: Vec<f32> = (0..FRAME)
                    .map(|at| ((frame * FRAME + at) as f32 * 0.05).sin() * 0.3)
                    .collect();
                let mut packet = vec![0; 1500];
                let length = encoder.encode_float(&tone, &mut packet).unwrap();
                packet.truncate(length);
                // Its sequence number first, for the cases to break too.
                [&(frame as u16).to_be_bytes()[..], &packet].concat()
            })
            .collect();
        let mut speaker = Speaker::new(1).unwrap();
        let mut came = 0u16;
        throw("opus packets", samples, 4 * MIB, move |data| {
            came = came.wrapping_add(1);
            let step = data.first().map_or(0, |step| u16::from(step % 4));
            let sequence = match data.get(..2) {
                // Now and then a number from anywhere.
                Some(&[high, low]) if came.is_multiple_of(16) => u16::from_be_bytes([high, low]),
                _ => came.wrapping_sub(step),
            };
            let timestamp = u32::from(sequence).wrapping_mul(FRAME as u32);
            let opus = data.get(2..).unwrap_or_default();
            speaker.push(sequence, timestamp, opus.to_vec());
            speaker.next();
        });
    }
}
