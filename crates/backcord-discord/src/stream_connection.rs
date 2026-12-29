//! A Go Live stream's media connection, to the server Discord assigned the
//! stream: sending this account's stream, or receiving someone else's. It's
//! a voice connection of its own (`voice_connection.rs`), identifying with
//! the stream's RTC server and video. BACKCORD sends H264 and receives VP8 or
//! H264.

use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
        mpsc as channel,
    },
    time::Duration,
};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use tokio::{
    sync::{mpsc, oneshot},
    time::Instant,
};

use crate::{
    congestion::{self, Controller},
    rtp::{self, Assembler, Codec, Packetizer},
    stream::{self, StreamServer},
    transport_cc,
    voice_connection::{Closed, Connection, Identity, lock, receive, send_json},
};

/// How often a viewer may ask for a keyframe while frames are lost.
const KEYFRAME_REQUESTS: Duration = Duration::from_millis(500);
/// How often a streamer sends an RTCP sender report.
const SENDER_REPORTS: Duration = Duration::from_secs(1);
/// How often a viewer logs what it received while no picture comes through.
const LOG_EVERY: Duration = Duration::from_secs(5);
/// The most packets resent for one NACK, which can name hundreds.
const RESENDS: usize = 128;
/// The most video SSRCs a watched stream puts frames together for.
const MAX_SSRCS: usize = 4;
/// A frame's packets past the first `BURST` go out paced, at
/// [`pacing_rate`]: a 1080p keyframe sent at once can overflow buffers on
/// the way, and fills the uplink's queue.
const BURST: usize = 8;
/// The sender reports the last round trips are measured against, by the
/// time in them a receiver report echoes.
const ECHOED: usize = 4;

/// How long a stream whose connection Discord dropped tries to bring it
/// back, resuming its session and then connecting again, before it ends. A
/// connection that came back and carried the stream for [`CARRIED`] gives
/// its next drop as long again.
const RECOVER_FOR: Duration = Duration::from_secs(30);
/// How long a connection that came back holds before its next drop starts
/// the waits over rather than counting with the one before.
const STEADY: Duration = Duration::from_secs(60);
/// How long a connection that came back holds to count as back at all: a
/// server that takes it and drops it at once still ends the stream.
const CARRIED: Duration = Duration::from_secs(2);
/// The wait before the second try to bring a connection back, doubling
/// for each after, up to [`LONGEST_WAIT`]. The first goes at once.
const FIRST_WAIT: Duration = Duration::from_secs(1);
const LONGEST_WAIT: Duration = Duration::from_secs(8);
/// The tries that resume the voice gateway's session before the rest
/// identify again from scratch.
const RESUMES: u32 = 2;

/// The bit/s to pace a frame of `bytes` at, sending `fps` frames a second
/// at `target` bit/s: 2.5 times the target, as libwebrtc's pacer, but fast
/// enough to send the frame within two frames' time, so a keyframe doesn't
/// hold the frames after it until the queue before the encoder drops them.
pub(crate) fn pacing_rate(target: u64, bytes: usize, fps: u32) -> u64 {
    let within = bytes as u64 * 8 * u64::from(fps.max(1)) / 2;
    (target * 5 / 2).max(within).max(1)
}

/// When each of a frame's packets is due, from `started`: the first
/// [`BURST`] at once, then the rest at `rate` bit/s.
pub(crate) fn schedule(
    started: Instant,
    packets: Vec<Vec<u8>>,
    rate: u64,
) -> impl Iterator<Item = (Instant, Vec<u8>)> {
    let mut paced = 0u64;
    packets.into_iter().enumerate().map(move |(index, packet)| {
        let due = if index < BURST {
            started
        } else {
            started + Duration::from_micros(paced * 8 * 1_000_000 / rate)
        };
        paced += packet.len() as u64;
        (due, packet)
    })
}

/// The most bit/s a stream of `height` lines may take, as Discord's client
/// decides it: 3.5 Mbit/s up to 720p, 9 Mbit/s above. Op 12 announces it.
pub fn max_bitrate(height: u32) -> u32 {
    match STREAM_BITRATE.load(std::sync::atomic::Ordering::Relaxed) {
        0 => {
            if height > 720 {
                9_000_000
            } else {
                3_500_000
            }
        }
        chosen => chosen,
    }
}

/// Stream Bitrate, in Extra Features: the most bit/s a stream takes, none
/// for Discord's client's own.
static STREAM_BITRATE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// The caps Stream Bitrate offers, in Mbit/s.
pub const STREAM_BITRATES: [u32; 5] = [2, 5, 10, 15, 20];

/// Sets the stream's bit rate cap, in Mbit/s, or Discord's own with none.
pub fn set_stream_bitrate(mbps: Option<u32>) {
    let bps = mbps.map_or(0, |mbps| mbps.clamp(1, 50) * 1_000_000);
    STREAM_BITRATE.store(bps, std::sync::atomic::Ordering::Relaxed);
}

/// The cap set last with [`set_stream_bitrate`], in Mbit/s.
pub fn stream_bitrate() -> Option<u32> {
    let bps = STREAM_BITRATE.load(std::sync::atomic::Ordering::Relaxed);
    (bps > 0).then_some(bps / 1_000_000)
}

/// Op 5's speaking flags for a stream's sound: shared sound, not a
/// microphone, as Discord's client marks it.
const SOUNDSHARE: u8 = 2;

/// The codec every BACKCORD sender can stream in, as every other Go Live
/// sender known to work does. A GPU that encodes AV1 or H265 offers those
/// first.
pub const SEND_CODEC: Codec = Codec::H264;

/// One encoded frame to send, in `codec`, with its time in the 90 kHz clock.
pub struct Frame {
    pub data: Vec<u8>,
    pub codec: Codec,
    pub timestamp: u32,
    pub keyframe: bool,
    /// When its picture was taken, as near as BACKCORD knows, for how long
    /// a picture takes to leave.
    pub captured: Option<std::time::Instant>,
}

/// One Opus frame of the stream's sound: 20 ms of stereo at 48 kHz, with
/// `timestamp` in samples.
pub struct Sound {
    pub opus: Vec<u8>,
    pub timestamp: u32,
}

/// Queues the stream's sound, from a thread of the sender's own.
#[derive(Clone)]
pub struct SoundSender(mpsc::Sender<Sound>);

impl SoundSender {
    /// Queues a frame of sound, dropping it if the network can't keep up.
    pub fn send(&self, sound: Sound) {
        let _ = self.0.try_send(sound);
    }
}

/// One whole frame received, decrypted and ready to decode.
pub struct ReceivedFrame {
    pub codec: Codec,
    pub data: Vec<u8>,
    pub keyframe: bool,
    /// When it was filmed, on the stream's 90 kHz RTP clock.
    pub timestamp: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    Connecting,
    Connected,
    Ended(String),
}

struct Shared {
    link: Mutex<Link>,
    /// Sending: the next frame should be a keyframe. Receiving: ask the
    /// streamer for one.
    keyframe: AtomicBool,
    /// Sending: the last frame went to nobody, as it couldn't be encrypted
    /// yet.
    withheld: AtomicBool,
    size: Mutex<(u32, u32)>,
    /// Sending: the frames a second announced.
    fps: AtomicU32,
    /// Sending: the bit/s to encode at, as [`Controller`] decides.
    target: AtomicU64,
    /// Sending: the codecs offered, most wanted first, and whether that
    /// changed since Discord was told. Receiving: the codecs decoded.
    offers: Mutex<Vec<Codec>>,
    offers_changed: AtomicBool,
    /// Sending: the codec Discord chose, in op 4 and then op 14, once it
    /// said.
    chosen: Mutex<Option<Codec>>,
    /// Sending: the video's bytes sent so far, resent ones too, as UDP
    /// payloads; the keyframes viewers asked for; and the packets resent.
    video_bytes: AtomicU64,
    keyframe_requests: AtomicU64,
    resent: AtomicU64,
    /// Receiving: the quality the streamer chose, as its height (0 at
    /// the screen's own size) and frames a second, once it said.
    quality: Mutex<Option<(u32, u32)>>,
    /// Sending: how the uplink is doing, as the controller last said, at
    /// each receiver report.
    pacing: Mutex<Option<congestion::Pacing>>,
    /// Receiving: what came of the streamer's video, each second.
    inbound: Mutex<Option<crate::inbound::InboundStats>>,
    /// Sending: the stream's privacy code, while it's end-to-end encrypted.
    privacy_code: Mutex<Option<String>>,
}

impl Shared {
    fn new(size: (u32, u32)) -> Arc<Self> {
        Arc::new(Self {
            link: Mutex::new(Link::Connecting),
            keyframe: AtomicBool::new(true),
            withheld: AtomicBool::new(false),
            size: Mutex::new(size),
            fps: AtomicU32::new(0),
            target: AtomicU64::new(congestion::start(max_bitrate(size.1).into())),
            offers: Mutex::new(vec![SEND_CODEC]),
            offers_changed: AtomicBool::new(false),
            chosen: Mutex::new(None),
            video_bytes: AtomicU64::new(0),
            keyframe_requests: AtomicU64::new(0),
            resent: AtomicU64::new(0),
            quality: Mutex::new(None),
            pacing: Mutex::new(None),
            inbound: Mutex::new(None),
            privacy_code: Mutex::new(None),
        })
    }
}

/// Runs a connection on a thread of its own until it ends, recording why.
fn spawn(
    name: &str,
    shared: Arc<Shared>,
    run: impl FnOnce(Arc<Shared>) -> std::pin::Pin<Box<dyn Future<Output = Result<()>>>>
    + Send
    + 'static,
) -> Result<()> {
    std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            let result = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(anyhow::Error::from)
                .and_then(|runtime| runtime.block_on(run(shared.clone())));
            let reason = match result {
                Ok(()) => "stopped".to_owned(),
                Err(error) => {
                    tracing::warn!(error = format!("{error:#}"), "the stream connection ended");
                    reason(&error)
                }
            };
            *lock(&shared.link) = Link::Ended(reason);
        })
        .context("could not start the stream connection")?;
    Ok(())
}

/// What a stream does after its connection dropped, by what dropped it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Next {
    /// The voice gateway's connection was cut, as by a TLS connection
    /// closed without close_notify, timed out, or closed by Discord with
    /// no code or one that says to resume (4013, 4015): resume with op 7.
    Resume,
    /// The session is gone (4006, 4009), or the UDP socket failed:
    /// identify again, as a new connection.
    Identify,
    /// Discord said not to come back (4014, 4021, 4022), refused the
    /// connection (4004 and the like), or something other than the network
    /// failed: the stream ends.
    End,
}

/// What to do about `error`, which ended a stream's connection.
fn next(error: &anyhow::Error) -> Next {
    for cause in error.chain() {
        if let Some(closed) = cause.downcast_ref::<Closed>() {
            return match closed.code {
                None | Some(1000..=1015 | 4013 | 4015) => Next::Resume,
                Some(4006 | 4009) => Next::Identify,
                Some(_) => Next::End,
            };
        }
        if cause.is::<tokio_tungstenite::tungstenite::Error>()
            || cause.is::<tokio::time::error::Elapsed>()
        {
            return Next::Resume;
        }
        if cause.is::<std::io::Error>() {
            return Next::Identify;
        }
    }
    Next::End
}

/// Brings a stream's connection back after Discord drops it, as its client
/// does: resuming the voice gateway's session, then identifying again, with
/// longer waits between tries, for up to [`RECOVER_FOR`] without it. Sharing and watching go on meanwhile; frames that can't go out are
/// dropped, and the next is a keyframe.
struct Recovery {
    /// When the first drop of those not yet behind a steady connection
    /// came, and the tries since.
    since: Option<Instant>,
    /// Since when no connection carried the stream.
    away: Option<Instant>,
    tries: u32,
    /// When the connection last came back, while it's up.
    back: Option<Instant>,
}

impl Recovery {
    fn new() -> Self {
        Self {
            since: None,
            away: None,
            tries: 0,
            back: None,
        }
    }

    /// Counts a drop, or a try that failed: how to try next and after how
    /// long, or none when the stream should end.
    fn dropped(&mut self, error: &anyhow::Error) -> Option<(Next, Duration)> {
        let next = next(error);
        if next == Next::End {
            return None;
        }
        let now = Instant::now();
        let fresh = match (self.since, self.back) {
            (None, _) => true,
            // Past the first drop's time, one that held a while gets its own.
            (Some(since), Some(back)) => {
                let held = now - back;
                held >= STEADY || (now - since >= RECOVER_FOR && held >= LONGEST_WAIT)
            }
            (Some(_), None) => false,
        };
        if fresh {
            self.since = Some(now);
            self.tries = 0;
        }
        // One that keeps coming back goes on, with its waits growing.
        if fresh || self.back.is_some_and(|back| now - back >= CARRIED) {
            self.away = Some(now);
        }
        self.back = None;
        let left = RECOVER_FOR.checked_sub(now - self.away?)?;
        let wait = match self.tries {
            0 => Duration::ZERO,
            tries => (FIRST_WAIT * 2u32.saturating_pow(tries - 1)).min(LONGEST_WAIT),
        };
        self.tries += 1;
        let next = if next == Next::Resume && self.tries <= RESUMES {
            Next::Resume
        } else {
            Next::Identify
        };
        Some((next, wait.min(left)))
    }

    /// The connection is up again.
    fn back(&mut self) {
        self.back = Some(Instant::now());
    }
}

/// The error a stream ends with after `error`: Discord's refusal as it
/// is, or a drop it couldn't come back from, said shortly.
fn ended(error: anyhow::Error) -> anyhow::Error {
    match next(&error) {
        Next::End => error,
        Next::Resume | Next::Identify => Lost(error).into(),
    }
}

/// A connection that dropped and didn't come back: said in a few words for
/// the voice panel, with what dropped it as its source, for the log.
#[derive(Debug)]
struct Lost(anyhow::Error);

impl std::fmt::Display for Lost {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Discord's server stopped answering")
    }
}

impl std::error::Error for Lost {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(self.0.as_ref())
    }
}

/// A connection that must identify again, after `wait`, as resuming it
/// in place can't bring it back.
#[derive(Debug)]
struct Rejoin {
    wait: Duration,
    error: anyhow::Error,
}

impl std::fmt::Display for Rejoin {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{:#}", self.error)
    }
}

impl std::error::Error for Rejoin {}

/// Why a stream's connection ended, for the voice panel: the short word of
/// a drop it couldn't come back from, or each cause once, as a network
/// error repeats the one it wraps, without the links to manuals in them.
fn reason(error: &anyhow::Error) -> String {
    if let Some(lost) = error.downcast_ref::<Lost>() {
        return lost.to_string();
    }
    let mut said = String::new();
    for cause in error.chain() {
        let text = cause.to_string();
        let text = text.split(": https://").next().unwrap_or_default();
        if text.is_empty() || said.contains(text) {
            continue;
        }
        if !said.is_empty() {
            said.push_str(": ");
        }
        said.push_str(text);
    }
    said
}

/// Resumes `connection` in place after its voice gateway dropped with
/// `error`, as long as resuming may bring it back; a [`Rejoin`] when it
/// must identify again instead, or the error the stream ends with.
async fn resume(
    connection: &mut Connection,
    identity: &Identity,
    shared: &Shared,
    recovery: &mut Recovery,
    mut error: anyhow::Error,
) -> Result<()> {
    *lock(&shared.link) = Link::Connecting;
    loop {
        tracing::info!(
            error = format!("{error:#}"),
            "the stream's voice connection dropped"
        );
        let Some((next, wait)) = recovery.dropped(&error) else {
            return Err(ended(error));
        };
        if next != Next::Resume {
            return Err(Rejoin { wait, error }.into());
        }
        tokio::time::sleep(wait).await;
        match connection.resume(identity).await {
            Ok(()) => {
                recovery.back();
                shared.keyframe.store(true, Ordering::Relaxed);
                *lock(&shared.link) = Link::Connected;
                return Ok(());
            }
            Err(failed) => error = failed,
        }
    }
}

/// After a connection ended with `error`: the wait before identifying
/// again, or the error the stream ends with.
fn rejoin_after(recovery: &mut Recovery, error: anyhow::Error) -> Result<Duration> {
    match error.downcast::<Rejoin>() {
        Ok(Rejoin { wait, .. }) => Ok(wait),
        Err(error) => {
            tracing::info!(
                error = format!("{error:#}"),
                "the stream's connection dropped"
            );
            match recovery.dropped(&error) {
                Some((_, wait)) => Ok(wait),
                None => Err(ended(error)),
            }
        }
    }
}

/// The user and channel ids a stream key names, as numbers.
fn ids(server: &StreamServer) -> Result<(u64, u64, u64)> {
    let (_, channel, streamer) = stream::parse(&server.stream_key).context("not a stream key")?;
    Ok((
        server.user_id.parse().context("not a user id")?,
        channel.parse().context("not a channel id")?,
        streamer.parse().context("not a user id")?,
    ))
}

/// Sends frames on a thread of its own; dropping it ends the connection.
pub struct StreamSender {
    frames: mpsc::Sender<Frame>,
    sounds: mpsc::Sender<Sound>,
    shared: Arc<Shared>,
}

impl StreamSender {
    /// Connects to `server` and announces `width` by `height` video,
    /// offering to send in `offers`, most wanted first. Discord picks the
    /// first every viewer can decode; see [`Self::codec`].
    pub fn start(
        server: StreamServer,
        width: u32,
        height: u32,
        fps: u32,
        offers: Vec<Codec>,
    ) -> Result<Self> {
        let (user, channel, _) = ids(&server)?;
        let shared = Shared::new((width, height));
        shared.fps.store(fps, Ordering::Relaxed);
        *lock(&shared.offers) = offers;
        // A few frames of slack; beyond that the network can't keep up.
        let (frames, receiver) = mpsc::channel(4);
        // 160 ms of sound.
        let (sounds, heard) = mpsc::channel(8);
        spawn("backcord-stream-send", shared.clone(), move |shared| {
            Box::pin(async move { send(&server, user, channel, &shared, receiver, heard).await })
        })?;
        Ok(Self {
            frames,
            sounds,
            shared,
        })
    }

    /// Where the stream's sound goes.
    pub fn sound(&self) -> SoundSender {
        SoundSender(self.sounds.clone())
    }

    /// Queues a frame. A full queue drops it and asks for a keyframe, so
    /// viewers recover once the network catches up. Says whether it was
    /// queued.
    pub fn send(&self, frame: Frame) -> bool {
        let queued = self.frames.try_send(frame).is_ok();
        if !queued {
            self.shared.keyframe.store(true, Ordering::Relaxed);
        }
        queued
    }

    /// Announces a new frame size with the next frame.
    pub fn resize(&self, width: u32, height: u32) {
        *lock(&self.shared.size) = (width, height);
    }

    /// Announces a new frame rate with the next frame, which is paced by it
    /// too.
    pub fn retime(&self, fps: u32) {
        self.shared.fps.store(fps, Ordering::Relaxed);
    }

    /// Makes the next frame a keyframe, as a viewer asking for one does.
    pub fn request_keyframe(&self) {
        self.shared.keyframe.store(true, Ordering::Relaxed);
    }

    /// Whether a keyframe is asked for, left so: where nothing moves no
    /// frame comes by itself to answer it.
    pub fn wants_keyframe(&self) -> bool {
        self.shared.keyframe.load(Ordering::Relaxed)
    }

    /// The last frame reached nobody: another is to be sent in its place.
    pub fn withheld(&self) -> bool {
        self.shared.withheld.load(Ordering::Relaxed)
    }

    /// Whether the next frame should be a keyframe: at the start, after
    /// dropped frames, or when a viewer asked for one.
    pub fn take_keyframe_request(&self) -> bool {
        self.shared.keyframe.swap(false, Ordering::Relaxed)
    }

    /// The bit/s to encode at: what keeps the uplink's queue short, within
    /// Discord's cap and its server's estimate. See [`congestion`].
    pub fn target(&self) -> u64 {
        self.shared.target.load(Ordering::Relaxed)
    }

    pub fn link(&self) -> Link {
        lock(&self.shared.link).clone()
    }

    /// The codec Discord wants the frames in, once it said. It changes when
    /// a viewer joins who can't decode it, or leaves; frames in another
    /// codec are dropped.
    pub fn codec(&self) -> Option<Codec> {
        let chosen = (*lock(&self.shared.chosen))?;
        let offers = lock(&self.shared.offers);
        // Withdrawn, while Discord hasn't chosen again yet.
        Some(chosen)
            .filter(|chosen| offers.contains(chosen))
            .or(offers.first().copied())
    }

    /// Whether Discord chose a codec under the most wanted one offered, as
    /// it does while someone watching can't decode that.
    pub fn chose_lesser(&self) -> bool {
        let chosen = *lock(&self.shared.chosen);
        lesser(chosen, &lock(&self.shared.offers))
    }

    /// What the stream sent so far, and what viewers asked of it.
    pub fn sent(&self) -> SentSoFar {
        let load = |count: &AtomicU64| count.load(Ordering::Relaxed);
        SentSoFar {
            video_bytes: load(&self.shared.video_bytes),
            keyframe_requests: load(&self.shared.keyframe_requests),
            resent: load(&self.shared.resent),
        }
    }

    /// How the uplink is doing, as of the last receiver report.
    pub fn pacing(&self) -> Option<congestion::Pacing> {
        *lock(&self.shared.pacing)
    }

    /// The stream's privacy code, 30 digits, which its viewers' clients show
    /// too, while it's end-to-end encrypted.
    pub fn privacy_code(&self) -> Option<String> {
        lock(&self.shared.privacy_code).clone()
    }

    /// Stops offering `codec`, which the encoder can't produce any more:
    /// Discord then picks another, which [`Self::codec`] gives.
    pub fn withdraw(&self, codec: Codec) {
        let mut offers = lock(&self.shared.offers);
        if offers.len() > 1 && offers.contains(&codec) {
            offers.retain(|&offered| offered != codec);
            self.shared.offers_changed.store(true, Ordering::Relaxed);
        }
    }
}

/// Whether `chosen` is one of `offers`, most wanted first, but not the first.
fn lesser(chosen: Option<Codec>, offers: &[Codec]) -> bool {
    chosen.is_some_and(|chosen| offers.iter().skip(1).any(|&offered| offered == chosen))
}

/// A stream's video sent since it started, as [`StreamSender::sent`] says:
/// bytes as UDP payloads, resent ones too; keyframes viewers asked for; and
/// packets resent when a viewer reported them lost.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SentSoFar {
    pub video_bytes: u64,
    pub keyframe_requests: u64,
    pub resent: u64,
}

/// Receives someone's stream on a thread of its own; dropping it ends the
/// connection.
pub struct StreamReceiver {
    frames: channel::Receiver<ReceivedFrame>,
    sounds: Option<channel::Receiver<Vec<u8>>>,
    shared: Arc<Shared>,
    _stop: oneshot::Sender<()>,
}

impl StreamReceiver {
    /// Watches the stream, telling Discord the viewer decodes `decodes`,
    /// most wanted first.
    pub fn start(server: StreamServer, decodes: Vec<Codec>) -> Result<Self> {
        let (user, channel, streamer) = ids(&server)?;
        let shared = Shared::new((0, 0));
        *lock(&shared.offers) = decodes;
        // Frames waiting to be decoded; more means decoding can't keep up.
        let (frames, receiver) = channel::sync_channel(4);
        // Opus frames waiting to be played: 320 ms.
        let (sounds, heard) = channel::sync_channel(16);
        let (stop, stopped) = oneshot::channel();
        spawn("backcord-stream-receive", shared.clone(), move |shared| {
            Box::pin(async move {
                receive_stream(
                    &server,
                    user,
                    channel,
                    streamer,
                    &shared,
                    (frames, sounds),
                    stopped,
                )
                .await
            })
        })?;
        Ok(Self {
            frames: receiver,
            sounds: Some(heard),
            shared,
            _stop: stop,
        })
    }

    /// The next whole frame, waiting at most `wait`.
    pub fn next(&self, wait: Duration) -> Option<ReceivedFrame> {
        self.frames.recv_timeout(wait).ok()
    }

    /// The stream's sound, decrypted Opus frames, for a player of its own.
    /// It ends with the connection.
    pub fn take_sounds(&mut self) -> Option<channel::Receiver<Vec<u8>>> {
        self.sounds.take()
    }

    /// Asks the streamer for a keyframe, as after a frame that wouldn't decode.
    pub fn request_keyframe(&self) {
        self.shared.keyframe.store(true, Ordering::Relaxed);
    }

    pub fn link(&self) -> Link {
        lock(&self.shared.link).clone()
    }

    /// The quality the streamer chose to stream at, as its height (0 at
    /// the screen's own size) and frames a second, once it said.
    pub fn quality(&self) -> Option<(u32, u32)> {
        *lock(&self.shared.quality)
    }

    /// What came of the streamer's video, as last measured, once some has.
    pub fn inbound(&self) -> Option<crate::inbound::InboundStats> {
        lock(&self.shared.inbound).clone()
    }
}

pub(crate) fn video_attributes(
    ssrc: u32,
    video: u32,
    rtx: u32,
    (width, height): (u32, u32),
    fps: u32,
    max_bitrate: u32,
) -> Value {
    json!({
        "audio_ssrc": ssrc,
        "video_ssrc": video,
        "rtx_ssrc": rtx,
        "streams": [{
            "type": "video",
            "rid": rtp::STREAM_RID,
            "ssrc": video,
            "active": true,
            "quality": 100,
            "rtx_ssrc": rtx,
            "max_bitrate": max_bitrate,
            "max_framerate": fps,
            "max_resolution": {"type": "fixed", "width": width, "height": height},
        }],
    })
}

/// Which way the video goes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Send,
    Receive,
}

/// Select protocol's codecs for a sender: Opus, then each of `offers` by
/// priority, and `withdrawn` ones it can't encode any more. A sender
/// decodes nothing of its own stream.
fn send_codecs(offers: &[Codec], withdrawn: &[Codec]) -> Value {
    let video = offers
        .iter()
        .map(|&codec| (codec, true))
        .chain(withdrawn.iter().map(|&codec| (codec, false)));
    codecs(video.map(|(codec, encode)| (codec, encode, matches!(codec, Codec::Vp8 | Codec::H264))))
}

/// Select protocol's codecs for a viewer: Opus, then each of `decodes` by
/// priority, to decode only.
fn receive_codecs(decodes: &[Codec]) -> Value {
    codecs(decodes.iter().map(|&codec| (codec, false, true)))
}

/// Opus, then each video codec with whether it's encoded and decoded, most
/// wanted first.
fn codecs(video: impl Iterator<Item = (Codec, bool, bool)>) -> Value {
    let mut codecs =
        vec![json!({"name": "opus", "type": "audio", "priority": 1000, "payload_type": rtp::OPUS})];
    for (index, (codec, encode, decode)) in video.enumerate() {
        let (payload_type, rtx_payload_type) = codec.payload_types();
        codecs.push(json!({
            "name": codec.name(), "type": "video", "priority": 1000 * (index + 1),
            "payload_type": payload_type, "rtx_payload_type": rtx_payload_type,
            "encode": encode, "decode": decode,
        }));
    }
    Value::Array(codecs)
}

/// Who a stream's connection identifies as, with its RTC server and a
/// screen.
fn identity(server: &StreamServer, user: u64, channel: u64) -> Identity {
    // Discord made a stream's DAVE group id just before its RTC server id,
    // in the one stream seen so far; Dave moves to the id the voice server
    // uses if this guess is wrong.
    let group = server
        .rtc_server_id
        .parse::<u64>()
        .map_or(channel, |id| id.saturating_sub(1));
    Identity {
        endpoint: server.endpoint.clone(),
        server_id: server.rtc_server_id.clone(),
        user_id: server.user_id.clone(),
        session_id: server.session_id.clone(),
        token: server.token.clone(),
        streams: json!([{"type": "screen", "rid": rtp::STREAM_RID, "quality": 100}]),
        user,
        group,
        dave_key: server.dave_key.clone(),
    }
}

/// Connects to a stream's server as `identity`, offering the codecs `role`
/// needs.
async fn open(
    server: &StreamServer,
    identity: &Identity,
    role: Role,
    shared: &Shared,
) -> Result<Connection> {
    // BACKCORD encodes in what it offers, and decodes what it was given.
    let codecs = match role {
        Role::Send => send_codecs(&lock(&shared.offers), &[]),
        Role::Receive => receive_codecs(&lock(&shared.offers)),
    };
    let streamer: Vec<u64> = stream::parse(&server.stream_key)
        .and_then(|(_, _, streamer)| streamer.parse().ok())
        .into_iter()
        .collect();
    let connection = Connection::open(identity, codecs, &streamer).await?;
    tracing::info!(rtc_server = %server.rtc_server_id, "connected to a Discord stream");
    Ok(connection)
}

/// Waits `wait`, passing over what comes in `queue` meanwhile, as what
/// can't be sent; false once its sender is gone.
async fn idle<T>(wait: Duration, queue: &mut mpsc::Receiver<T>) -> bool {
    let until = Instant::now() + wait;
    loop {
        tokio::select! {
            _ = tokio::time::sleep_until(until) => return true,
            item = queue.recv() => if item.is_none() {
                return false;
            },
        }
    }
}

/// Sends the stream until its sender is dropped, connecting again whenever
/// Discord drops the connection, until [`Recovery`] gives up.
async fn send(
    server: &StreamServer,
    user: u64,
    channel: u64,
    shared: &Shared,
    mut frames: mpsc::Receiver<Frame>,
    mut sounds: mpsc::Receiver<Sound>,
) -> Result<()> {
    let identity = identity(server, user, channel);
    let mut recovery = Recovery::new();
    // A first connection that fails ends the stream at once.
    let mut connection = open(server, &identity, Role::Send, shared).await?;
    loop {
        let error = match sending(
            &identity,
            connection,
            shared,
            (&mut frames, &mut sounds),
            &mut recovery,
        )
        .await
        {
            Ok(()) => return Ok(()),
            Err(error) => error,
        };
        *lock(&shared.link) = Link::Connecting;
        let mut wait = rejoin_after(&mut recovery, error)?;
        connection = loop {
            if !idle(wait, &mut frames).await {
                return Ok(());
            }
            match open(server, &identity, Role::Send, shared).await {
                Ok(again) => {
                    recovery.back();
                    break again;
                }
                Err(failed) => {
                    tracing::info!(
                        error = format!("{failed:#}"),
                        "couldn't connect the stream again"
                    );
                    let Some((_, next)) = recovery.dropped(&failed) else {
                        return Err(ended(failed));
                    };
                    wait = next;
                }
            }
        };
    }
}

/// Tells the stream's server about its video, and that its sound is shared
/// sound, as after connecting.
async fn announce(connection: &mut Connection, size: (u32, u32), fps: u32) -> Result<()> {
    let (ssrc, video, rtx) = (connection.ssrc, connection.video, connection.rtx);
    send_json(
        &mut connection.ws,
        12,
        video_attributes(ssrc, video, rtx, size, fps, max_bitrate(size.1)),
    )
    .await?;
    send_json(
        &mut connection.ws,
        5,
        json!({"speaking": SOUNDSHARE, "delay": 0, "ssrc": ssrc}),
    )
    .await
}

/// Sends on `connection`, resuming it in place when its voice gateway
/// drops, until the sender is dropped or it must connect again.
async fn sending(
    identity: &Identity,
    mut connection: Connection,
    shared: &Shared,
    (frames, sounds): (&mut mpsc::Receiver<Frame>, &mut mpsc::Receiver<Sound>),
    recovery: &mut Recovery,
) -> Result<()> {
    let (ssrc, video, rtx) = (connection.ssrc, connection.video, connection.rtx);
    let mut size = *lock(&shared.size);
    let mut fps = shared.fps.load(Ordering::Relaxed);
    let mut pacing = Controller::new(max_bitrate(size.1).into());
    shared.target.store(pacing.target(), Ordering::Relaxed);
    // libwebrtc's delay-based detector, on the server's transport feedback.
    let mut delay = transport_cc::Detector::default();
    // When the last video sender reports went out, by the time in them.
    let mut echoed = [(0u32, std::time::Instant::now()); ECHOED];
    let mut reports_sent = 0usize;
    announce(&mut connection, size, fps).await?;
    // A new connection starts with a keyframe.
    shared.keyframe.store(true, Ordering::Relaxed);
    *lock(&shared.link) = Link::Connected;

    // Discord's choice, or the first offered while it hasn't said.
    let mut offered = lock(&shared.offers).clone();
    let chosen = connection.codec.unwrap_or(offered[0]);
    // Withdrawn while the connection opened: Discord chose from the codecs
    // told before, and is told again with the next frame.
    if !offered.contains(&chosen) && shared.offers_changed.load(Ordering::Relaxed) {
        offered.push(chosen);
    }
    if !offered.contains(&chosen) {
        bail!("Discord asked for {chosen:?} video, and BACKCORD offered {offered:?}");
    }
    *lock(&shared.chosen) = Some(chosen);
    tracing::info!(codec = ?chosen, ?offered, "Discord chose the stream's codec");
    let mut withdrawn: Vec<Codec> = vec![];
    let mut packetizer = Packetizer::new(video, chosen);
    let mut history = rtp::History::default();
    let interval = connection.interval;
    let mut heartbeat = tokio::time::interval_at(Instant::now() + interval, interval);
    // What dropped the voice gateway, which is then resumed.
    let mut dropped: Option<anyhow::Error> = None;
    // For RTCP sender reports: packets and payload bytes sent so far.
    let (mut packets, mut octets) = (0u32, 0u32);
    let mut reported = Instant::now() - SENDER_REPORTS;
    // For the log: whether frames went out encrypted, and what came back.
    let mut encrypted = None;
    // Frames were dropped, as none could be encrypted.
    let mut withheld = false;
    let mut sent = Sent::default();
    let mut log = tokio::time::interval_at(Instant::now() + LOG_EVERY, LOG_EVERY);
    // The sound's RTP numbering and sender report counts, on the audio SSRC.
    let mut sound_sequence: u16 = rand::random();
    let (mut sound_packets, mut sound_octets) = (0u32, 0u32);
    let mut sound_reported = Instant::now() - SENDER_REPORTS;
    // The packets of the frame going out, each with when it's due, and its
    // RTP timestamp. They go out from their own branch, so receiver reports
    // are timed as they come, and the next frame waits until they're out.
    let mut pending: VecDeque<(Instant, Vec<u8>)> = VecDeque::new();
    let mut pending_timestamp = 0u32;
    // When the picture of the frame going out was taken.
    let mut pending_captured: Option<std::time::Instant> = None;
    loop {
        if let Some(error) = dropped.take() {
            resume(&mut connection, identity, shared, recovery, error).await?;
            let interval = connection.interval;
            heartbeat = tokio::time::interval_at(Instant::now() + interval, interval);
            // Said while it was away: a codec a viewer who came meanwhile
            // needs, or their picture stays black.
            for (op, data) in std::mem::take(&mut connection.early) {
                follow_server(shared, op, &data, &offered, &withdrawn);
            }
            // A size change may have been lost with the connection.
            announce(&mut connection, size, fps).await?;
        }
        tokio::select! {
            frame = frames.recv(), if pending.is_empty() => {
                let Some(frame) = frame else {
                    let _ = connection.ws.close(None).await;
                    return Ok(());
                };
                let wanted = (*lock(&shared.size), shared.fps.load(Ordering::Relaxed));
                if wanted != (size, fps) {
                    (size, fps) = wanted;
                    if let Err(error) = send_json(&mut connection.ws, 12, video_attributes(ssrc, video, rtx, size, fps, max_bitrate(size.1))).await {
                        dropped = Some(error);
                    }
                    if let Some(reason) = pacing.set_cap(max_bitrate(size.1).into()) {
                        retarget(shared, &pacing, reason, None);
                    }
                }
                let encrypting = connection.dave.encrypting();
                if encrypted != Some(encrypting) {
                    encrypted = Some(encrypting);
                    tracing::info!(
                        end_to_end = encrypting,
                        dave = connection.dave.status(),
                        "sending stream frames"
                    );
                }
                // Another viewer, another code.
                {
                    let code = connection.dave.privacy_code();
                    let mut shown = lock(&shared.privacy_code);
                    if shown.as_deref() != code {
                        *shown = code.map(str::to_owned);
                    }
                }
                if shared.offers_changed.swap(false, Ordering::Relaxed) {
                    let offers = lock(&shared.offers).clone();
                    withdrawn = offered.iter().copied().filter(|codec| !offers.contains(codec)).collect();
                    tracing::info!(?offers, ?withdrawn, "offering fewer codecs");
                    if let Err(error) = send_json(&mut connection.ws, 14, json!({"codecs": send_codecs(&offers, &withdrawn)})).await {
                        // Told again once the connection is back.
                        shared.offers_changed.store(true, Ordering::Relaxed);
                        dropped = Some(error);
                    }
                }
                // Frames encoded before the encoder followed Discord's choice.
                if Some(frame.codec) != *lock(&shared.chosen) {
                    continue;
                }
                packetizer.set_codec(frame.codec);
                let encrypting = std::time::Instant::now();
                let Some(payload) = connection.dave.encrypt(frame.codec, &frame.data) else {
                    withheld = true;
                    shared.withheld.store(true, Ordering::Relaxed);
                    continue;
                };
                shared.withheld.store(false, Ordering::Relaxed);
                // It builds on frames nobody got: the next starts anew.
                if std::mem::take(&mut withheld) && !frame.keyframe {
                    shared.keyframe.store(true, Ordering::Relaxed);
                }
                let packetizing = std::time::Instant::now();
                crate::timing::record("DAVE encrypt", packetizing - encrypting);
                sent.frames += 1;
                sent.keyframes += u32::from(frame.keyframe);
                let packets_of_frame = packetizer.packets(&payload, frame.timestamp, frame.keyframe);
                crate::timing::record("packetize", packetizing.elapsed());
                pending_captured = frame.captured;
                let bytes: usize = packets_of_frame.iter().map(Vec::len).sum();
                let rate = pacing_rate(pacing.target(), bytes, fps);
                pending.extend(schedule(Instant::now(), packets_of_frame, rate));
                pending_timestamp = frame.timestamp;
            }
            _ = tokio::time::sleep_until(pending.front().map_or_else(Instant::now, |&(due, _)| due)), if !pending.is_empty() => {
                let now = Instant::now();
                let sending = std::time::Instant::now();
                while pending.front().is_some_and(|&(due, _)| due <= now)
                    && let Some((_, mut packet)) = pending.pop_front()
                {
                    history.remember(&packet);
                    let clear = rtp::rtp_clear_len(&packet).unwrap_or(packet.len());
                    packets = packets.wrapping_add(1);
                    octets = octets.wrapping_add((packet.len() - clear) as u32);
                    let sequence = rtp::transport_sequence(&packet);
                    connection.transport.seal(&mut packet, clear)?;
                    crate::voice_connection::send(&connection.udp, &packet).await?;
                    shared.video_bytes.fetch_add(packet.len() as u64, Ordering::Relaxed);
                    let at = std::time::Instant::now();
                    pacing.sent(at, packet.len());
                    if let Some(sequence) = sequence {
                        delay.sent(sequence, at, packet.len());
                    }
                }
                crate::timing::record("send", sending.elapsed());
                if pending.is_empty()
                    && let Some(captured) = pending_captured.take()
                {
                    crate::timing::spread("picture to sent", captured.elapsed());
                }
                if pending.is_empty() && reported.elapsed() >= SENDER_REPORTS {
                    reported = Instant::now();
                    let mut report = rtp::sender_report(
                        video,
                        std::time::SystemTime::now(),
                        pending_timestamp,
                        packets,
                        octets,
                    );
                    if let Some(&(_, middle)) = rtp::sender_reports(&report).first() {
                        echoed[reports_sent % ECHOED] = (middle, std::time::Instant::now());
                        reports_sent += 1;
                    }
                    connection.transport.seal(&mut report, rtp::RTCP_CLEAR)?;
                    crate::voice_connection::send(&connection.udp, &report).await?;
                }
            }
            _ = heartbeat.tick() => if let Err(error) = connection.heartbeat().await {
                dropped = Some(error);
            },
            look = connection.route.changed() => if let Err(error) = connection.look(look).await {
                dropped = Some(error);
            },
            message = receive(&mut connection.ws, &mut connection.seq) => {
                let handled = match message {
                    Ok(message) => connection.handle(message).await,
                    Err(error) => Err(error),
                };
                let handled = match handled {
                    Ok(handled) => handled,
                    Err(error) => {
                        dropped = Some(error);
                        continue;
                    }
                };
                // Not heartbeat acks, nor the keys in the ready message and
                // session description.
                if let Some((op, data)) = handled
                    && !matches!(op, 2 | 4 | 6)
                {
                    let mut text = data.to_string();
                    // At a character's start: within one, truncate panics.
                    text.truncate(text.floor_char_boundary(400));
                    tracing::debug!(op, data = %text, "the stream server said");
                    follow_server(shared, op, &data, &offered, &withdrawn);
                    // Tell whoever connected about the video again, in case
                    // the server doesn't pass it on to late viewers.
                    if op == 11
                        && let Err(error) = announce(&mut connection, size, fps).await
                    {
                        dropped = Some(error);
                    }
                }
            }
            Some(sound) = sounds.recv() => {
                let Some(payload) = connection.dave.encrypt_opus(&sound.opus) else {
                    continue;
                };
                let mut packet =
                    rtp::opus_packet(ssrc, sound_sequence, sound.timestamp, sound_packets == 0, &payload);
                sound_sequence = sound_sequence.wrapping_add(1);
                sound_packets = sound_packets.wrapping_add(1);
                sound_octets = sound_octets.wrapping_add(payload.len() as u32);
                let clear = rtp::rtp_clear_len(&packet).unwrap_or(packet.len());
                connection.transport.seal(&mut packet, clear)?;
                crate::voice_connection::send(&connection.udp, &packet).await?;
                sent.sounds += 1;
                if sound_reported.elapsed() >= SENDER_REPORTS {
                    sound_reported = Instant::now();
                    let mut report = rtp::sender_report(
                        ssrc,
                        std::time::SystemTime::now(),
                        sound.timestamp,
                        sound_packets,
                        sound_octets,
                    );
                    connection.transport.seal(&mut report, rtp::RTCP_CLEAR)?;
                    crate::voice_connection::send(&connection.udp, &report).await?;
                }
            }
            arrived = connection.inbox.recv() => {
                let arrived = arrived?;
                let packet = &arrived.data[..];
                if !rtp::is_rtcp(packet) {
                    sent.rtp_back += 1;
                    continue;
                }
                let Some(rtcp) = connection.transport.open(packet, rtp::RTCP_CLEAR) else {
                    sent.unopened += 1;
                    continue;
                };
                for (kind, said) in rtp::rtcp_kinds(&rtcp) {
                    *sent.rtcp.entry(kind.clone()).or_default() += 1;
                    if !said.is_empty() {
                        sent.said.insert(kind, said);
                    }
                }
                if rtp::wants_keyframe(&rtcp) {
                    sent.requests += 1;
                    shared.keyframe_requests.fetch_add(1, Ordering::Relaxed);
                    shared.keyframe.store(true, Ordering::Relaxed);
                }
                if let Some(estimate) = rtp::bandwidth_estimate(&rtcp, video)
                    && let Some(reason) = pacing.set_estimate(estimate)
                {
                    retarget(shared, &pacing, reason, None);
                }
                for feedback in transport_cc::feedback(&rtcp) {
                    if let Some(usage) = delay.feedback(&feedback)
                        && transport_cc::enabled()
                        && let Some(reason) = pacing.delay(std::time::Instant::now(), usage, delay.acked())
                    {
                        retarget(shared, &pacing, reason, None);
                    }
                }
                if let Some(reception) = rtp::reception(&rtcp, video) {
                    let now = std::time::Instant::now();
                    let trip = echoed
                        .iter()
                        .find(|&&(middle, _)| reception.last_report != 0 && middle == reception.last_report)
                        .and_then(|&(_, sent)| rtp::round_trip(sent, now, reception.delay));
                    if let Some(trip) = trip {
                        sent.round_trip_ms = Some(trip.as_millis() as u32);
                    }
                    if let Some(reason) = pacing.report(now, trip, &reception) {
                        retarget(shared, &pacing, reason, Some((trip, reception.fraction_lost)));
                    }
                    *lock(&shared.pacing) = Some(pacing.pacing(now));
                }
                for lost in rtp::nacked(&rtcp, video).into_iter().take(RESENDS) {
                    let Some(mut again) = history.get(lost).and_then(|original| packetizer.retransmit(original, rtx)) else {
                        sent.too_late += 1;
                        continue;
                    };
                    let clear = rtp::rtp_clear_len(&again).unwrap_or(again.len());
                    let sequence = rtp::transport_sequence(&again);
                    connection.transport.seal(&mut again, clear)?;
                    crate::voice_connection::send(&connection.udp, &again).await?;
                    shared.video_bytes.fetch_add(again.len() as u64, Ordering::Relaxed);
                    let at = std::time::Instant::now();
                    pacing.sent(at, again.len());
                    if let Some(sequence) = sequence {
                        delay.sent(sequence, at, again.len());
                    }
                    shared.resent.fetch_add(1, Ordering::Relaxed);
                    sent.resent += 1;
                }
            }
            _ = log.tick() => {
                let target_kbps = pacing.target() / 1000;
                let sending_kbps = pacing.sending(std::time::Instant::now()).map(|sending| sending / 1000);
                let received_kbps = pacing.received().map(|received| received / 1000);
                let acked_kbps = delay.acked().map(|acked| acked / 1000);
                let (feedback_reported, feedback_lost, usage) = (delay.reported, delay.lost, delay.usage());
                tracing::debug!(?sent, packets, octets, target_kbps, sending_kbps, received_kbps, acked_kbps, feedback_reported, feedback_lost, ?usage, "stream sent");
                sent = Sent::default();
            }
        }
    }
}

/// Follows a session update (op 14) the stream's server sent a streamer: a
/// viewer can't decode the codec, or the one who couldn't left.
fn follow_server(shared: &Shared, op: u64, data: &Value, offered: &[Codec], withdrawn: &[Codec]) {
    if op != 14 {
        return;
    }
    crate::call_video::learn_keyframe_interval(data);
    let Some(codec) = data["video_codec"].as_str().and_then(Codec::from_name) else {
        return;
    };
    if offered.contains(&codec) && !withdrawn.contains(&codec) {
        tracing::info!(?codec, "Discord switched the stream's codec");
        *lock(&shared.chosen) = Some(codec);
        shared.keyframe.store(true, Ordering::Relaxed);
    } else {
        tracing::warn!(?codec, "Discord asked for a codec BACKCORD didn't offer");
    }
}

/// Hands the encoder the controller's new target, and logs why it changed,
/// with what the receiver report that changed it said: the round trip it
/// measured, and the packets lost out of 256.
fn retarget(
    shared: &Shared,
    pacing: &Controller,
    reason: congestion::Reason,
    report: Option<(Option<Duration>, u8)>,
) {
    shared.target.store(pacing.target(), Ordering::Relaxed);
    tracing::debug!(
        kbps = pacing.target() / 1000,
        %reason,
        round_trip_ms = report.and_then(|(trip, _)| trip).map(|trip| trip.as_millis() as u64),
        lowest_ms = pacing.baseline().map(|trip| trip.as_millis() as u64),
        lost = report.map(|(_, lost)| lost),
        "changing the stream's bitrate"
    );
}

/// What a streamer sent and heard back since it last logged.
#[derive(Debug, Default)]
struct Sent {
    frames: u32,
    keyframes: u32,
    /// Opus frames of the stream's sound.
    sounds: u32,
    /// RTCP by packet type and feedback format, as `type/format`.
    rtcp: std::collections::BTreeMap<String, u32>,
    /// What the last of each kind said.
    said: std::collections::BTreeMap<String, String>,
    /// Keyframe requests among them.
    requests: u32,
    /// Packets resent when a viewer reported them lost, and those already
    /// gone from the history.
    resent: u32,
    too_late: u32,
    /// RTCP that wouldn't decrypt.
    unopened: u32,
    /// RTP, which a streamer isn't sent.
    rtp_back: u32,
    /// The last round trip a receiver report measured.
    round_trip_ms: Option<u32>,
}

/// The quality Discord offers that a stream of at most `size` (none at
/// the screen's own size) and `fps` was chosen at: the smallest of 480p,
/// 720p, 1080p, 1440p and 4K whose 16:9 box holds it, and
/// the frames a second among 15, 30 and 60 at or above it. 0 for the
/// height is the screen's own size.
fn preset(size: Option<(u32, u32)>, fps: u32) -> (u32, u32) {
    const HEIGHTS: [u32; 5] = [480, 720, 1080, 1440, 2160];
    const RATES: [u32; 3] = [15, 30, 60];
    let height = size
        .filter(|&(width, height)| width > 0 && height > 0)
        .map_or(0, |(width, height)| {
            HEIGHTS
                .into_iter()
                .find(|&preset| height <= preset && width <= preset * 16 / 9)
                .unwrap_or(0)
        });
    let fps = RATES
        .into_iter()
        .find(|&preset| fps <= preset)
        .unwrap_or(fps);
    (height, fps)
}

/// What the server said about the streamer's video.
#[derive(Default)]
struct Streamer {
    video: Option<u32>,
    rtx: Option<u32>,
    codec: Option<Codec>,
    /// The quality it chose: height (0 at the screen's own size) and frames
    /// a second.
    quality: Option<(u32, u32)>,
}

impl Streamer {
    fn learn(&mut self, op: u64, data: &Value) {
        match op {
            // Video: the streamer's SSRCs.
            12 => {
                let ssrc = |value: &Value| {
                    value
                        .as_u64()
                        .filter(|&ssrc| ssrc != 0)
                        .map(|ssrc| ssrc as u32)
                };
                self.video = ssrc(&data["video_ssrc"]).or(self.video);
                self.rtx = ssrc(&data["rtx_ssrc"]).or(self.rtx);
                let chosen = data["streams"].as_array().and_then(|streams| {
                    streams.iter().find_map(|stream| {
                        let fps = stream["max_framerate"].as_u64().filter(|&fps| fps != 0)?;
                        let resolution = &stream["max_resolution"];
                        let size = (resolution["type"].as_str() != Some("source")).then(|| {
                            (
                                resolution["width"].as_u64().unwrap_or(0) as u32,
                                resolution["height"].as_u64().unwrap_or(0) as u32,
                            )
                        });
                        Some(preset(size, fps as u32))
                    })
                });
                // The highest said: a streamer's app lowers what it sends
                // as its network or picture asks, not what was chosen.
                self.quality = match (self.quality, chosen) {
                    (Some((height, fps)), Some((new_height, new_fps))) => Some((
                        if height == 0 || new_height == 0 {
                            0
                        } else {
                            height.max(new_height)
                        },
                        fps.max(new_fps),
                    )),
                    (quality, chosen) => chosen.or(quality),
                };
            }
            // Session update: the codec may change.
            14 => {
                if let Some(codec) = data["video_codec"].as_str().and_then(Codec::from_name) {
                    self.codec = Some(codec);
                }
            }
            _ => {}
        }
    }

    /// The codec of a packet, by its payload type or, from the streamer's
    /// video SSRC, by what Discord chose.
    fn codec(&self, packet: &rtp::Packet<'_>) -> Option<Codec> {
        if Some(packet.ssrc) == self.rtx {
            return None;
        }
        Codec::from_payload_type(packet.payload_type).or_else(|| {
            (Some(packet.ssrc) == self.video)
                .then_some(self.codec)
                .flatten()
        })
    }
}

/// What a viewer's connection has received, logged while no picture
/// reaches the decoder so a stuck stream shows where it stops.
#[derive(Debug, Default)]
struct Received {
    packets: u64,
    rtcp: u64,
    unopened: u64,
    unparsed: u64,
    /// Packets of a payload type that isn't the streamer's video.
    other: u64,
    video: u64,
    frames: u64,
    unreadable: u64,
    decoded: u64,
    /// Opus frames of the stream's sound, and those that wouldn't decrypt.
    sounds: u64,
    unheard: u64,
    /// Packets on the RTX SSRC: resent video, and padding.
    resent: u64,
    padding: u64,
    /// Video packets that came out of order, those that came after they
    /// were asked for again, those that came too late or twice, and those
    /// never seen.
    reordered: u64,
    recovered: u64,
    late: u64,
    given_up: u64,
    /// Packets asked for again (NACK), and keyframes asked for (PLI).
    asked: u64,
    keyframe_requests: u64,
    /// Frames dropped because the decoder was behind.
    behind: u64,
    payload_types: std::collections::BTreeSet<u8>,
    ssrcs: std::collections::BTreeSet<u32>,
}

/// One SSRC's video on its way to frames.
struct Video {
    reorder: rtp::Reorder,
    assembler: Assembler,
    /// For receiver reports: the counts at the last one.
    reported: (u32, u32),
}

/// Watches the stream until the viewer is dropped, connecting again
/// whenever Discord drops the connection, until [`Recovery`] gives up.
async fn receive_stream(
    server: &StreamServer,
    user: u64,
    channel: u64,
    streamer_id: u64,
    shared: &Shared,
    // Where whole video frames and the sound's Opus frames go.
    out: (
        channel::SyncSender<ReceivedFrame>,
        channel::SyncSender<Vec<u8>>,
    ),
    mut stopped: oneshot::Receiver<()>,
) -> Result<()> {
    let identity = identity(server, user, channel);
    let mut recovery = Recovery::new();
    // A first connection that fails ends watching at once.
    let mut connection = open(server, &identity, Role::Receive, shared).await?;
    loop {
        let error = match receiving(
            &identity,
            connection,
            streamer_id,
            shared,
            &out,
            &mut stopped,
            &mut recovery,
        )
        .await
        {
            Ok(()) => return Ok(()),
            Err(error) => error,
        };
        *lock(&shared.link) = Link::Connecting;
        let mut wait = rejoin_after(&mut recovery, error)?;
        connection = loop {
            tokio::select! {
                _ = tokio::time::sleep(wait) => {}
                _ = &mut stopped => return Ok(()),
            }
            match open(server, &identity, Role::Receive, shared).await {
                Ok(again) => {
                    recovery.back();
                    break again;
                }
                Err(failed) => {
                    tracing::info!(
                        error = format!("{failed:#}"),
                        "couldn't connect to the stream again"
                    );
                    let Some((_, next)) = recovery.dropped(&failed) else {
                        return Err(ended(failed));
                    };
                    wait = next;
                }
            }
        };
    }
}

/// BadgeFarmer's second account watching a stream (`alt_viewer.rs`), as a
/// viewer that takes nothing: it connects to the stream's server as any
/// viewer does, so Discord counts it, then asks for no video at all (media
/// sink wants of 0) and lets whatever still comes fall unread. Nothing is
/// decoded or shown; only the voice gateway's heartbeats, DAVE's messages
/// and a UDP keepalive go on, until `stopped` fires or the connection drops.
pub(crate) async fn idle_view(
    server: StreamServer,
    mut stopped: oneshot::Receiver<()>,
) -> Result<()> {
    let (user, channel, streamer) = ids(&server)?;
    let identity = identity(&server, user, channel);
    let codecs = receive_codecs(&[Codec::H264, Codec::Vp8]);
    let mut connection = Connection::open(&identity, codecs, &[streamer]).await?;
    tracing::info!(rtc_server = %server.rtc_server_id, "watching a stream without its video");
    send_json(&mut connection.ws, 15, json!({"any": 0})).await?;
    let interval = connection.interval;
    let mut heartbeat = tokio::time::interval_at(Instant::now() + interval, interval);
    let mut keepalive = tokio::time::interval(Duration::from_secs(5));
    loop {
        tokio::select! {
            _ = &mut stopped => {
                let _ = connection.ws.close(None).await;
                return Ok(());
            }
            _ = heartbeat.tick() => connection.heartbeat().await?,
            look = connection.route.changed() => connection.look(look).await?,
            _ = keepalive.tick() => {
                let mut packet = [0u8; 8];
                packet[..4].copy_from_slice(&connection.ssrc.to_be_bytes());
                crate::voice_connection::send(&connection.udp, &packet).await?;
            }
            message = receive(&mut connection.ws, &mut connection.seq) => {
                // Video attributes the streamer announces later are asked
                // for at nothing too.
                if let Some((12, _)) = connection.handle(message?).await? {
                    send_json(&mut connection.ws, 15, json!({"any": 0})).await?;
                }
            }
            arrived = connection.inbox.recv() => {
                arrived?;
            }
        }
    }
}

/// Receives on `connection`, resuming it in place when its voice gateway
/// drops, until the viewer is dropped or it must connect again.
async fn receiving(
    identity: &Identity,
    mut connection: Connection,
    streamer_id: u64,
    shared: &Shared,
    (frames, sounds): &(
        channel::SyncSender<ReceivedFrame>,
        channel::SyncSender<Vec<u8>>,
    ),
    stopped: &mut oneshot::Receiver<()>,
    recovery: &mut Recovery,
) -> Result<()> {
    let mut streamer = Streamer {
        codec: connection.codec,
        ..Streamer::default()
    };
    for (op, data) in std::mem::take(&mut connection.early) {
        streamer.learn(op, &data);
    }
    *lock(&shared.quality) = streamer.quality;
    // Media sink wants: the server forwards video at the quality a client
    // asks for, here everything at full quality.
    send_json(&mut connection.ws, 15, json!({"any": 100})).await?;
    *lock(&shared.link) = Link::Connected;

    let mut incoming: HashMap<u32, Video> = HashMap::new();
    // The voice connection's round trip, once a heartbeat measured it.
    let mut round_trip: Option<std::time::Duration> = None;
    let mut asked = Instant::now() - KEYFRAME_REQUESTS;
    // A frame was lost, and no keyframe went to the decoder since: one is
    // asked for until it does. Forgotten after each look, a loss too soon
    // after the last request was asked about by nobody, and a screen that
    // changed no more kept its old picture.
    let mut lost = false;
    let interval = connection.interval;
    let mut heartbeat = tokio::time::interval_at(Instant::now() + interval, interval);
    let mut keyframes = tokio::time::interval(KEYFRAME_REQUESTS);
    // Gives up on missing packets and asks for them again even while
    // nothing arrives.
    let mut repairs = tokio::time::interval(Duration::from_millis(20));
    let mut reports = tokio::time::interval(Duration::from_secs(1));
    // When the packets received arrived, told back to the server in
    // transport feedback, as Discord's clients tell it what they receive.
    let mut receipts = transport_cc::Receipts::default();
    let mut receipts_media = 0u32;
    let mut feedbacks = tokio::time::interval(transport_cc::FEEDBACK_EVERY);
    // The streamer's last sender report, as its NTP time's middle and when
    // it came, which receiver reports echo for the round trip.
    let mut last_report: Option<(u32, std::time::Instant)> = None;
    let mut received = Received::default();
    let mut inbound = crate::inbound::Inbound::default();
    let mut log = tokio::time::interval_at(Instant::now() + LOG_EVERY, LOG_EVERY);
    // Frames handed to the decoder when the log last looked.
    let mut flowing = 0;
    // What dropped the voice gateway, which is then resumed.
    let mut dropped: Option<anyhow::Error> = None;
    loop {
        if let Some(error) = dropped.take() {
            resume(&mut connection, identity, shared, recovery, error).await?;
            let interval = connection.interval;
            heartbeat = tokio::time::interval_at(Instant::now() + interval, interval);
            for (op, data) in std::mem::take(&mut connection.early) {
                streamer.learn(op, &data);
            }
            send_json(&mut connection.ws, 15, json!({"any": 100})).await?;
        }
        tokio::select! {
            _ = &mut *stopped => {
                let _ = connection.ws.close(None).await;
                return Ok(());
            }
            _ = heartbeat.tick() => if let Err(error) = connection.heartbeat().await {
                dropped = Some(error);
            },
            look = connection.route.changed() => if let Err(error) = connection.look(look).await {
                dropped = Some(error);
            },
            message = receive(&mut connection.ws, &mut connection.seq) => {
                let handled = match message {
                    Ok(message) => connection.handle(message).await,
                    Err(error) => Err(error),
                };
                let handled = match handled {
                    Ok(handled) => handled,
                    Err(error) => {
                        dropped = Some(error);
                        continue;
                    }
                };
                if let Some((op, data)) = handled {
                    if !matches!(op, 2 | 4 | 6) {
                        let mut text = data.to_string();
                        text.truncate(text.floor_char_boundary(400));
                        tracing::debug!(op, data = %text, "the stream server said");
                    }
                    // The heartbeat's round trip paces asking for missing
                    // packets again, as in a call.
                    if op == 6 && let Some(measured) = Connection::acked(&data) {
                        round_trip = Some(measured);
                        for video in incoming.values_mut() {
                            video.reorder.set_round_trip(measured);
                        }
                    }
                    let before = streamer.video;
                    streamer.learn(op, &data);
                    *lock(&shared.quality) = streamer.quality;
                    // The streamer came back on another SSRC, as after its
                    // own connection dropped: the old one's buffers go, or
                    // after a few times there'd be no room for the new one's
                    // and the picture would stay frozen.
                    if streamer.video != before {
                        incoming.retain(|&ssrc, _| Some(ssrc) == streamer.video);
                        last_report = None;
                        // Its first keyframe is on its way; lost whole,
                        // nothing would say so, and it's asked for then.
                        if incoming.is_empty() {
                            lost = true;
                            asked = Instant::now();
                        }
                    }
                }
            }
            _ = keyframes.tick() => {}
            _ = repairs.tick() => {}
            _ = feedbacks.tick() => {
                if let Some(mut feedback) = receipts.feedback(connection.ssrc, receipts_media) {
                    connection.transport.seal(&mut feedback, rtp::RTCP_CLEAR)?;
                    crate::voice_connection::send(&connection.udp, &feedback).await?;
                }
            }
            _ = reports.tick() => {
                if inbound.packets > 0 {
                    let codec = streamer.codec.map_or("", Codec::name);
                    let mut stats = inbound.stats(std::time::Instant::now(), codec);
                    stats.privacy_code = connection.dave.privacy_code().map(str::to_owned);
                    *lock(&shared.inbound) = Some(stats);
                }
                let Some(media) = streamer.video else { continue };
                let Some(video) = incoming.get_mut(&media) else { continue };
                let Some((highest, lost)) = video.reorder.counts() else { continue };
                let (expected, missed) = (
                    highest.wrapping_sub(video.reported.0),
                    lost.saturating_sub(video.reported.1),
                );
                let fraction = (u64::from(missed) * 256 / u64::from(expected.max(1))).min(255) as u8;
                video.reported = (highest, lost);
                let (middle, delay) = last_report.map_or((0, 0), |(middle, heard)| {
                    (middle, (heard.elapsed().as_secs_f64() * 65536.0) as u32)
                });
                let mut report = rtp::receiver_report_jittered(connection.ssrc, media, (highest, lost, fraction), inbound.jitter_ticks(), (middle, delay));
                connection.transport.seal(&mut report, rtp::RTCP_CLEAR)?;
                crate::voice_connection::send(&connection.udp, &report).await?;
            }
            _ = log.tick() => {
                tracing::debug!(?received, "stream received");
                if received.decoded == flowing {
                    tracing::info!(
                        ?received,
                        dave = connection.dave.status(),
                        unreadable = connection.dave.unreadable.as_deref(),
                        streamer_video = ?streamer.video,
                        streamer_codec = ?streamer.codec,
                        "no stream frames reached the decoder lately"
                    );
                } else if flowing == 0 {
                    tracing::info!(frames = received.decoded, "stream frames are reaching the decoder");
                }
                flowing = received.decoded;
                // No video at all yet: the streamer may be waiting to be
                // asked for a picture, so ask again, each time the log looks.
                if received.video == 0
                    && let Some(media) = streamer.video
                {
                    asked = Instant::now();
                    received.keyframe_requests += 1;
                    inbound.plis += 1;
                    let mut request = rtp::picture_loss(connection.ssrc, media);
                    connection.transport.seal(&mut request, rtp::RTCP_CLEAR)?;
                    crate::voice_connection::send(&connection.udp, &request).await?;
                }
            }
            arrived = connection.inbox.recv() => {
                let arrived = arrived?;
                let packet = &arrived.data[..];
                received.packets += 1;
                if rtp::is_rtcp(packet) {
                    received.rtcp += 1;
                    let rtcp = connection.transport.open(packet, rtp::RTCP_CLEAR).unwrap_or_default();
                    for (sender, middle) in rtp::sender_reports(&rtcp) {
                        if Some(sender) == streamer.video {
                            last_report = Some((middle, arrived.at));
                        }
                    }
                    continue;
                }
                let Some(clear) = rtp::rtp_clear_len(packet) else {
                    received.unparsed += 1;
                    continue;
                };
                let Some(plain) = connection.transport.open(packet, clear) else {
                    received.unopened += 1;
                    continue;
                };
                if let Some(sequence) = rtp::received_transport_sequence(&plain) {
                    receipts.arrived(sequence, arrived.at);
                    receipts_media = u32::from_be_bytes([plain[8], plain[9], plain[10], plain[11]]);
                }
                let Some(packet) = rtp::parse(&plain) else {
                    received.unparsed += 1;
                    continue;
                };
                received.payload_types.insert(packet.payload_type);
                if received.ssrcs.len() < 64 {
                    received.ssrcs.insert(packet.ssrc);
                }
                if packet.payload_type == rtp::OPUS {
                    received.sounds += 1;
                    match connection.dave.decrypt_opus(streamer_id, packet.payload) {
                        // A full queue drops sound the player can't keep up with.
                        Some(sound) => drop(sounds.try_send(sound)),
                        None => received.unheard += 1,
                    }
                    continue;
                }
                let resent = Some(packet.ssrc) == streamer.rtx;
                let held = if resent {
                    received.resent += 1;
                    match streamer.video.and_then(|video| rtp::Held::unwrap_rtx(&packet, video)) {
                        Some(held) => held,
                        None => {
                            received.padding += 1;
                            continue;
                        }
                    }
                } else {
                    rtp::Held::new(&packet)
                };
                let Some(codec) = streamer.codec(&held.packet()) else {
                    received.other += 1;
                    continue;
                };
                received.video += 1;
                streamer.video.get_or_insert(held.ssrc);
                // Packets can name any SSRC: past a few, a new one isn't
                // given buffers of its own.
                if incoming.len() >= MAX_SSRCS && !incoming.contains_key(&held.ssrc) {
                    received.other += 1;
                    continue;
                }
                let video = incoming.entry(held.ssrc).or_insert_with(|| Video {
                    reorder: {
                        let mut reorder = rtp::Reorder::default();
                        if let Some(round_trip) = round_trip {
                            reorder.set_round_trip(round_trip);
                        }
                        reorder
                    },
                    assembler: Assembler::new(codec),
                    reported: (0, 0),
                });
                if video.assembler.codec() != codec {
                    video.assembler = Assembler::new(codec);
                }
                inbound.packet(arrived.at, held.timestamp, held.payload.len(), resent);
                match video.reorder.insert(held, arrived.at) {
                    rtp::Arrival::New if !resent => {}
                    rtp::Arrival::New | rtp::Arrival::Recovered if resent => received.recovered += 1,
                    rtp::Arrival::New | rtp::Arrival::Recovered => received.reordered += 1,
                    rtp::Arrival::Late => received.late += 1,
                }
            }
        }
        let now = std::time::Instant::now();
        for (&ssrc, video) in &mut incoming {
            let codec = video.assembler.codec();
            let (ready, skipped) = video.reorder.ready(now);
            received.given_up += skipped;
            inbound.lost += skipped;
            for held in ready {
                let pushed = video.assembler.push(&held.packet());
                lost |= pushed.lost;
                inbound.dropped += u64::from(pushed.lost);
                let Some(frame) = pushed.frame else { continue };
                received.frames += 1;
                inbound.frame(frame.keyframe);
                let Some(data) = connection.dave.decrypt(streamer_id, frame.data) else {
                    // What follows needs this frame: it starts again from
                    // a keyframe, asked for. It used to go on, the frames
                    // after decoded against one missing, and the picture
                    // smeared until the streamer's next keyframe.
                    received.unreadable += 1;
                    inbound.undecryptable += 1;
                    video.assembler.wait_for_keyframe();
                    lost = true;
                    continue;
                };
                received.decoded += 1;
                let keyframe = frame.keyframe;
                let frame = ReceivedFrame {
                    codec,
                    data,
                    keyframe,
                    timestamp: frame.timestamp,
                };
                if let Err(channel::TrySendError::Full(_)) = frames.try_send(frame) {
                    // The decoder is behind; the frames after this one
                    // need it, so wait for a keyframe.
                    received.behind += 1;
                    inbound.dropped += 1;
                    video.assembler.wait_for_keyframe();
                    lost = true;
                } else if keyframe {
                    lost = false;
                }
            }
            let missing = video.reorder.to_ask(now);
            if !missing.is_empty() {
                received.asked += missing.len() as u64;
                inbound.nacks += 1;
                inbound.nacked += missing.len() as u64;
                let mut request = rtp::nack(connection.ssrc, ssrc, &missing);
                connection.transport.seal(&mut request, rtp::RTCP_CLEAR)?;
                crate::voice_connection::send(&connection.udp, &request).await?;
            }
        }
        // Ask for a keyframe after a loss, or when the decoder asked.
        if (lost || shared.keyframe.load(Ordering::Relaxed))
            && asked.elapsed() >= KEYFRAME_REQUESTS
            && let Some(media) = streamer.video
        {
            shared.keyframe.store(false, Ordering::Relaxed);
            asked = Instant::now();
            received.keyframe_requests += 1;
            inbound.plis += 1;
            let mut request = rtp::picture_loss(connection.ssrc, media);
            connection.transport.seal(&mut request, rtp::RTCP_CLEAR)?;
            crate::voice_connection::send(&connection.udp, &request).await?;
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_codec_under_the_best_offered_is_a_lesser_one() {
        let offers = [Codec::Av1, Codec::H265, Codec::H264];
        assert!(!lesser(None, &offers), "Discord hasn't said");
        assert!(!lesser(Some(Codec::Av1), &offers));
        assert!(lesser(Some(Codec::H264), &offers));
        assert!(!lesser(Some(Codec::H264), &[Codec::H264]), "all it offered");
        assert!(!lesser(Some(Codec::Av1), &[Codec::H264]), "withdrawn");
    }

    #[test]
    fn a_stream_shows_the_quality_chosen_not_what_it_sends() {
        let mut streamer = Streamer::default();
        let said = |width: u32, height: u32, fps: u32| {
            json!({"video_ssrc": 5, "streams": [{"type": "screen", "ssrc": 5,
                "max_resolution": {"type": "fixed", "width": width, "height": height},
                "max_framerate": fps}]})
        };
        // A phone's screen, upright, at what it manages.
        streamer.learn(12, &said(442, 958, 4));
        assert_eq!(streamer.quality, Some((1080, 15)));
        streamer.learn(12, &said(1280, 720, 30));
        assert_eq!(streamer.quality, Some((1080, 30)), "never lower");
        let mut desktop = Streamer::default();
        desktop.learn(12, &said(1280, 720, 30));
        assert_eq!(desktop.quality, Some((720, 30)));
        desktop.learn(
            12,
            &json!({"streams": [{"max_resolution": {"type": "source"}, "max_framerate": 60}]}),
        );
        assert_eq!(desktop.quality, Some((0, 60)), "at the screen's own size");
    }

    use super::*;

    /// What Discord says of the codec is followed whether it comes live or
    /// was kept while the connection resumed, only within what's offered.
    #[test]
    fn a_streamer_follows_the_codec_discord_switches_to() {
        let shared = Shared::new((320, 180));
        let offered = [Codec::Av1, Codec::H265, Codec::H264];
        let withdrawn = [Codec::H265];
        *lock(&shared.chosen) = Some(Codec::Av1);
        shared.keyframe.store(false, Ordering::Relaxed);
        for (op, data) in [
            (13, json!({"user_id": "9"})),
            (14, json!({"video_codec": "H265"})),
            (14, json!({"video_codec": "VP8"})),
            (14, json!({})),
        ] {
            follow_server(&shared, op, &data, &offered, &withdrawn);
        }
        assert_eq!(*lock(&shared.chosen), Some(Codec::Av1));
        assert!(!shared.keyframe.load(Ordering::Relaxed));
        let h264 = json!({"video_codec": "H264"});
        follow_server(&shared, 14, &h264, &offered, &withdrawn);
        assert_eq!(*lock(&shared.chosen), Some(Codec::H264));
        assert!(shared.keyframe.load(Ordering::Relaxed), "a keyframe first");
    }

    /// A TLS connection Discord cut without close_notify, as rustls and
    /// tungstenite report it.
    fn cut() -> anyhow::Error {
        tokio_tungstenite::tungstenite::Error::Io(std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            "peer closed connection without sending TLS close_notify: \
             https://docs.rs/rustls/latest/rustls/manual/_03_howto/index.html#unexpected-eof",
        ))
        .into()
    }

    fn closed(code: Option<u16>) -> anyhow::Error {
        Closed {
            code,
            reason: "Disconnected.".into(),
        }
        .into()
    }

    #[test]
    fn a_cut_connection_resumes_and_discords_refusals_end_the_stream() {
        assert_eq!(next(&cut()), Next::Resume);
        assert_eq!(
            next(&cut().context("couldn't reach the voice server")),
            Next::Resume
        );
        for code in [None, Some(1006), Some(4013), Some(4015)] {
            assert_eq!(next(&closed(code)), Next::Resume, "{code:?}");
        }
        for code in [4006, 4009] {
            assert_eq!(next(&closed(Some(code))), Next::Identify, "{code}");
        }
        let udp = std::io::Error::from(std::io::ErrorKind::NotConnected);
        assert_eq!(next(&udp.into()), Next::Identify);
        for code in [4004, 4011, 4014, 4016, 4021, 4022] {
            assert_eq!(next(&closed(Some(code))), Next::End, "{code}");
        }
        assert_eq!(
            next(&anyhow::anyhow!("Discord asked for VP8 video")),
            Next::End
        );
    }

    #[test]
    fn recovery_resumes_then_identifies_with_longer_waits_and_gives_up() {
        let mut recovery = Recovery::new();
        let tries: Vec<_> = (0..6).map(|_| recovery.dropped(&cut()).unwrap()).collect();
        let seconds = Duration::from_secs;
        assert_eq!(
            tries,
            [
                (Next::Resume, Duration::ZERO),
                (Next::Resume, seconds(1)),
                (Next::Identify, seconds(2)),
                (Next::Identify, seconds(4)),
                (Next::Identify, seconds(8)),
                (Next::Identify, seconds(8)),
            ]
        );
        assert_eq!(recovery.dropped(&closed(Some(4014))), None);
        // Out of time.
        recovery.since = Instant::now().checked_sub(RECOVER_FOR);
        recovery.away = recovery.since;
        assert_eq!(recovery.dropped(&cut()), None);
        // A connection that came back and held starts again.
        recovery.back = Instant::now().checked_sub(STEADY);
        assert_eq!(
            recovery.dropped(&cut()),
            Some((Next::Resume, Duration::ZERO))
        );
        // One that came back and dropped soon after keeps counting.
        recovery.back();
        assert_eq!(recovery.dropped(&cut()), Some((Next::Resume, seconds(1))));
    }

    /// Dropped again after half a minute, a stream that had come back
    /// ended for good instead of coming back once more.
    #[test]
    fn a_stream_that_held_after_its_first_drop_is_brought_back_again() {
        let drop_after = |held| {
            let mut recovery = Recovery::new();
            recovery.dropped(&cut());
            recovery.since = Instant::now().checked_sub(RECOVER_FOR + STEADY / 2);
            recovery.away = recovery.since;
            recovery.back = Instant::now().checked_sub(held);
            recovery.dropped(&cut())
        };
        assert_eq!(
            drop_after(LONGEST_WAIT),
            Some((Next::Resume, Duration::ZERO))
        );
        assert_eq!(
            drop_after(CARRIED),
            Some((Next::Resume, Duration::from_secs(1))),
            "it carried the stream: the waits go on"
        );
        assert_eq!(drop_after(CARRIED / 2), None, "it never held");
    }

    #[test]
    fn a_lost_connection_says_so_shortly() {
        assert_eq!(reason(&ended(cut())), "Discord's server stopped answering");
        // A refusal says what Discord said.
        assert_eq!(
            reason(&ended(closed(Some(4014)))),
            "Discord closed the voice connection (4014: Disconnected.)"
        );
        // Each cause once, without the manual's link.
        assert_eq!(
            reason(&cut().context("couldn't reach the voice server")),
            "couldn't reach the voice server: IO error: peer closed connection without sending TLS close_notify"
        );
    }

    #[test]
    fn paces_frames_by_the_target() {
        // A 40 kB frame at 4 Mbit/s goes out at 10 Mbit/s, in 32 ms.
        assert_eq!(pacing_rate(4_000_000, 40_000, 30), 10_000_000);
        // A 200 kB keyframe goes out within two frames, 67 ms at 30 fps,
        // not 160 ms at 2.5 times the target.
        assert_eq!(pacing_rate(4_000_000, 200_000, 30), 24_000_000);
        assert_eq!(pacing_rate(4_000_000, 200_000, 60), 48_000_000);
    }

    #[test]
    fn schedules_a_frame_past_its_burst() {
        let started = Instant::now();
        // Ten packets of 1000 bytes at 8 Mbit/s: a millisecond each past
        // the first eight, which go at once.
        let due: Vec<_> = schedule(started, vec![vec![0; 1000]; 10], 8_000_000)
            .map(|(due, _)| due - started)
            .collect();
        assert_eq!(due[..BURST], [Duration::ZERO; BURST]);
        assert_eq!(
            due[BURST..],
            [Duration::from_millis(8), Duration::from_millis(9)]
        );
    }

    #[test]
    fn learns_the_streamers_video() {
        let mut streamer = Streamer::default();
        streamer.learn(
            12,
            &json!({"user_id": "2", "audio_ssrc": 10, "video_ssrc": 11, "rtx_ssrc": 12}),
        );
        streamer.learn(14, &json!({"video_codec": "H264"}));
        let packet = |ssrc: u32, payload_type: u8| rtp::Packet {
            payload_type,
            marker: false,
            sequence: 0,
            timestamp: 0,
            ssrc,
            payload: &[],
            orientation: None,
        };
        assert_eq!(
            streamer.codec(&packet(11, rtp::VP8)),
            Some(Codec::Vp8),
            "by payload type"
        );
        assert_eq!(
            streamer.codec(&packet(11, 96)),
            Some(Codec::H264),
            "by Discord's choice"
        );
        assert_eq!(
            streamer.codec(&packet(12, rtp::VP8)),
            None,
            "retransmissions aren't frames"
        );
        assert_eq!(streamer.codec(&packet(30, 96)), None);
    }
}
