//! A call's camera video: this account's camera out, announced with op 12,
//! and everyone else's in, as op 15 asks for it. Sending and receiving work
//! as a Go Live stream's do (`stream_connection.rs`): the same packetizing,
//! resending on NACK, reassembly and keyframe requests, and DAVE.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
        mpsc as channel,
    },
    time::Duration,
};

use anyhow::Result;
use serde_json::{Map, Value, json};
use tokio::{sync::mpsc, time::Instant};

use crate::{
    congestion::Controller,
    rtp::{self, Assembler, Codec, Orientation, Packetizer},
    stream_connection::{Frame, SEND_CODEC, pacing_rate, schedule, video_attributes},
    transport_cc::{self, Detector},
    voice_connection::{Connection, send_json},
};

/// How often a receiver may ask a sender for a keyframe.
const KEYFRAME_REQUESTS: Duration = Duration::from_millis(500);
/// How often a sender sends an RTCP sender report.
const SENDER_REPORTS: Duration = Duration::from_secs(1);
/// The most packets resent for one NACK.
const RESENDS: usize = 128;
/// The sender reports remembered, for the receiver reports that echo them.
const ECHOED: usize = 4;

/// The keyframe interval a voice server last gave, in milliseconds (op 4's
/// or op 14's `keyframe_interval`); 0 while none has.
static SERVER_KEYFRAME_MS: AtomicU64 = AtomicU64::new(0);

/// The keyframe interval a voice server gave, in milliseconds, which the
/// camera's and Go Live's encoders keep to (see backcord-core's
/// `encode::keyframe_interval`); None while none has.
pub fn server_keyframe_ms() -> Option<u64> {
    Some(SERVER_KEYFRAME_MS.load(Ordering::Relaxed)).filter(|&ms| ms > 0)
}

/// Keeps the keyframe interval a voice server gave in `data`, op 4's
/// session description or op 14's session update, and logs it.
pub(crate) fn learn_keyframe_interval(data: &Value) {
    if let Some(ms) = data["keyframe_interval"].as_u64() {
        tracing::info!(ms, "the voice server gives a keyframe interval");
        SERVER_KEYFRAME_MS.store(ms, Ordering::Relaxed);
    }
}

/// The camera's frames on their way to the call, and what the call asks of
/// the encoder.
pub struct Camera {
    pub(crate) frames: mpsc::Receiver<Frame>,
    pub(crate) keyframe: Arc<AtomicBool>,
    pub(crate) size: (u32, u32),
    pub(crate) fps: u32,
    /// The most bit/s it goes at, as op 12 announces it.
    pub(crate) max_bitrate: u32,
    /// What the encoder says of itself, and the frames the queue dropped.
    told: Arc<Told>,
    /// The kbit/s the uplink carries, as the call measures it; 0 before.
    network: Arc<AtomicU32>,
}

/// What the encoder tells the call of itself: its name, the frames it
/// gave, and those the full queue dropped.
#[derive(Default)]
struct Told {
    engine: Mutex<String>,
    encoded: AtomicU64,
    dropped: AtomicU64,
}

/// Where the encoder sends the camera's frames.
pub struct CameraSender {
    frames: mpsc::Sender<Frame>,
    keyframe: Arc<AtomicBool>,
    told: Arc<Told>,
    network: Arc<AtomicU32>,
}

impl CameraSender {
    /// Queues a frame. A full queue drops it and asks for a keyframe.
    pub fn send(&self, frame: Frame) {
        self.told.encoded.fetch_add(1, Ordering::Relaxed);
        if self.frames.try_send(frame).is_err() {
            self.told.dropped.fetch_add(1, Ordering::Relaxed);
            self.keyframe.store(true, Ordering::Relaxed);
        }
    }

    /// Names the encoder, as `Encoder::engine` does, for the call's details.
    pub fn set_engine(&self, engine: &str) {
        let mut named = self
            .told
            .engine
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if *named != engine {
            engine.clone_into(&mut named);
        }
    }

    /// Whether the next frame should be a keyframe: at the start, after a
    /// dropped frame, or when someone watching asked.
    pub fn take_keyframe_request(&self) -> bool {
        self.keyframe.swap(false, Ordering::Relaxed)
    }

    /// The kbit/s the call's uplink carries the camera at, as its
    /// receiver reports measure it (see [`congestion`]): lower than the
    /// camera's own bitrate while packets are lost or a queue builds, so
    /// its picture softens rather than smears. None before a report.
    pub fn network_kbps(&self) -> Option<u32> {
        Some(self.network.load(Ordering::Relaxed)).filter(|&kbps| kbps > 0)
    }
}

/// A camera's frames from the encoder to the call: `width` by `height` at
/// `fps`, in [`SEND_CODEC`], at most `kbps` kbit/s.
pub fn camera(width: u32, height: u32, fps: u32, kbps: u32) -> (CameraSender, Camera) {
    // A few frames of slack; beyond that the network can't keep up.
    let (frames, receiver) = mpsc::channel(4);
    let keyframe = Arc::new(AtomicBool::new(true));
    let told = Arc::new(Told::default());
    let network = Arc::new(AtomicU32::new(0));
    (
        CameraSender {
            frames,
            keyframe: keyframe.clone(),
            told: told.clone(),
            network: network.clone(),
        },
        Camera {
            frames: receiver,
            keyframe,
            size: (width, height),
            fps,
            max_bitrate: kbps.saturating_mul(1000),
            told,
            network,
        },
    )
}

/// Someone else's camera, whole frames as they sent them.
pub struct VideoFrame {
    pub user: u64,
    pub codec: Codec,
    pub data: Vec<u8>,
    pub keyframe: bool,
    /// How to turn it upright, as the sender last said.
    pub orientation: Orientation,
    /// Its RTP time (90 kHz), and when its last packet came and it was
    /// whole, which the decoding thread paces the pictures by.
    pub timestamp: u32,
    pub whole: std::time::Instant,
    /// Counts it in the memory table until it's decoded; none in tests.
    pub held: Option<crate::held::Held>,
}

impl VideoFrame {
    /// Counted in the memory table from here on.
    fn counted(mut self) -> Self {
        self.held = Some(crate::held::CAMERA_FRAMES.hold(self.data.capacity()));
        self
    }
}

/// Cameras whose decoder waits for a keyframe, by Discord user id: the
/// decoding side marks them, and the call asks their senders for one,
/// since a sender sends one only when asked.
#[derive(Clone, Default)]
pub struct KeyframeAsks(Arc<Mutex<HashSet<u64>>>);

impl KeyframeAsks {
    /// Asks for a keyframe of `user`'s camera.
    pub fn ask(&self, user: u64) {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(user);
    }

    /// Whether a keyframe of `user`'s camera was asked for since last time.
    fn take(&self, user: u64) -> bool {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&user)
    }
}

/// Everyone else's camera frames, for the decoding side, with where it asks
/// for keyframes.
pub struct VideoFrames {
    pub frames: channel::Receiver<VideoFrame>,
    pub keyframes: KeyframeAsks,
}

/// The call's end of [`VideoFrames`].
pub(crate) struct VideoOut {
    frames: channel::SyncSender<VideoFrame>,
    keyframes: KeyframeAsks,
}

/// A way for cameras' frames, `backlog` deep.
pub(crate) fn video(backlog: usize) -> (VideoOut, VideoFrames) {
    let (frames, receiver) = channel::sync_channel(backlog);
    let keyframes = KeyframeAsks::default();
    (
        VideoOut {
            frames,
            keyframes: keyframes.clone(),
        },
        VideoFrames {
            frames: receiver,
            keyframes,
        },
    )
}

/// This account's camera, sending.
pub(crate) struct Sending {
    camera: Camera,
    /// The SSRC `packetizer` numbers packets for.
    ssrc: u32,
    packetizer: Packetizer,
    history: rtp::History,
    packets: u32,
    octets: u32,
    reported: Instant,
    counted: Counted,
    /// How fast the uplink carries the camera, from the receiver reports
    /// about it, as a stream's (see [`congestion`]).
    pacing: Controller,
    /// The last sender reports sent: the middle of each one's NTP time, and
    /// when it went.
    echoed: [(u32, std::time::Instant); ECHOED],
    reports_sent: usize,
    /// The packets of the frame going out, each with when it's due, as a
    /// stream's go out (libwebrtc paces a camera's as a screen's), the RTP
    /// timestamp of its frame, and when its picture was taken.
    pending: VecDeque<(Instant, Vec<u8>)>,
    pending_timestamp: u32,
    pending_captured: Option<std::time::Instant>,
    /// libwebrtc's delay-based detector, on the server's transport feedback.
    delay: Detector,
    withheld: Withheld,
}

/// Where a stopped camera's numbering got to. One turned on again on the
/// same SSRC goes on from it: a new numbering would look like old packets to
/// the server and the other clients, as [`Sending::replace`] says.
pub(crate) struct Numbering {
    ssrc: u32,
    packetizer: Packetizer,
    packets: u32,
    octets: u32,
}

/// Whether frames were dropped because none could be encrypted, as while the
/// call's end-to-end encryption is made again: the first to go out after
/// builds on frames nobody got.
#[derive(Default)]
struct Withheld(bool);

impl Withheld {
    /// Notes a frame that went (`sent`) or was dropped; whether the encoder
    /// must start anew for it to be of use.
    fn starts_anew(&mut self, sent: bool, keyframe: bool) -> bool {
        std::mem::replace(&mut self.0, !sent) && sent && !keyframe
    }
}

/// A camera's uplink control, starting at its own bitrate.
fn camera_pacing(camera: &Camera) -> Controller {
    let cap = u64::from(camera.max_bitrate);
    Controller::starting_at(cap, cap)
}

/// The camera's frames sent and the keyframes among them, the keyframes
/// and packets viewers asked for, the packets resent, and the video's bytes
/// and their rate.
#[derive(Default)]
struct Counted {
    sent: u64,
    keyframes: u64,
    keyframe_requests: u64,
    nacks: u64,
    resent: u64,
    rate: crate::call_stats::Rate,
}

impl Sending {
    /// Sends `camera` on the SSRC `video`, going on from the numbering
    /// `kept` of the one before it there, if any.
    pub fn new(camera: Camera, video: u32, kept: Option<Numbering>) -> Self {
        let numbering = kept
            .filter(|kept| kept.ssrc == video)
            .unwrap_or_else(|| Numbering {
                ssrc: video,
                packetizer: Packetizer::camera(video, SEND_CODEC),
                packets: 0,
                octets: 0,
            });
        Self {
            pacing: camera_pacing(&camera),
            echoed: [(0, std::time::Instant::now()); ECHOED],
            reports_sent: 0,
            camera,
            ssrc: numbering.ssrc,
            packetizer: numbering.packetizer,
            history: rtp::History::default(),
            packets: numbering.packets,
            octets: numbering.octets,
            reported: Instant::now() - SENDER_REPORTS,
            counted: Counted::default(),
            pending: VecDeque::new(),
            pending_timestamp: 0,
            pending_captured: None,
            delay: Detector::default(),
            withheld: Withheld::default(),
        }
    }

    /// The camera stops: its numbering, for the next on the same SSRC.
    pub fn stop(self) -> Numbering {
        Numbering {
            ssrc: self.ssrc,
            packetizer: self.packetizer,
            packets: self.packets,
            octets: self.octets,
        }
    }

    /// Sends `camera` in place of the one sending, at its own size: the same
    /// numbering goes on, so receivers keep decoding from its first
    /// keyframe, and op 12 tells the new size. A new numbering on the same
    /// SSRC looked like old packets to the server and the other clients,
    /// which dropped them, and the picture froze.
    pub async fn replace(&mut self, camera: Camera, connection: &mut Connection) -> Result<()> {
        self.change(camera);
        let (ssrc, video, rtx) = (connection.ssrc, connection.video, connection.rtx);
        send_json(
            &mut connection.ws,
            12,
            video_attributes(
                ssrc,
                video,
                rtx,
                self.camera.size,
                self.camera.fps,
                self.camera.max_bitrate,
            ),
        )
        .await
    }

    /// Films with `camera` from now on, the same numbering going on, for
    /// [`Self::announce`] to tell of once the call is connected again.
    pub fn change(&mut self, camera: Camera) {
        self.camera = camera;
        self.camera.keyframe.store(true, Ordering::Relaxed);
        // At a new size, from its own bitrate again.
        self.pacing = camera_pacing(&self.camera);
    }

    /// Announces the camera with op 12, as on a new connection. A resumed
    /// one keeps its SSRC, and so its numbering, as [`Self::replace`] does;
    /// only a new SSRC starts a new one.
    pub async fn announce(&mut self, connection: &mut Connection) -> Result<()> {
        self.renumber(connection.video);
        self.camera.keyframe.store(true, Ordering::Relaxed);
        let (ssrc, video, rtx) = (connection.ssrc, connection.video, connection.rtx);
        send_json(
            &mut connection.ws,
            12,
            video_attributes(
                ssrc,
                video,
                rtx,
                self.camera.size,
                self.camera.fps,
                self.camera.max_bitrate,
            ),
        )
        .await
    }

    /// Sends on the SSRC `video`. A new one is another connection's: the
    /// packets, reports and arrival times of the one before mean nothing
    /// there, and its server's clock would throw the delay's measure off for
    /// good. Only the bitrate the uplink carried stays.
    fn renumber(&mut self, video: u32) {
        if self.ssrc == video {
            return;
        }
        self.ssrc = video;
        self.packetizer = Packetizer::camera(video, SEND_CODEC);
        self.history = rtp::History::default();
        self.packets = 0;
        self.octets = 0;
        self.pending.clear();
        self.echoed = [(0, std::time::Instant::now()); ECHOED];
        self.delay = Detector::default();
        self.pacing =
            Controller::starting_at(u64::from(self.camera.max_bitrate), self.pacing.target());
    }

    /// How the camera goes out, for the call's details.
    pub fn stats(&mut self) -> crate::call_stats::CameraOutStats {
        let told = &self.camera.told;
        let counted = &mut self.counted;
        crate::call_stats::CameraOutStats {
            codec: SEND_CODEC.name().to_owned(),
            engine: told
                .engine
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone(),
            width: self.camera.size.0,
            height: self.camera.size.1,
            fps: self.camera.fps,
            encoded: told.encoded.load(Ordering::Relaxed),
            dropped: told.dropped.load(Ordering::Relaxed),
            sent: counted.sent,
            keyframes: counted.keyframes,
            keyframe_requests: counted.keyframe_requests,
            nacks: counted.nacks,
            resent: counted.resent,
            kbps: counted.rate.kbps(std::time::Instant::now()),
        }
    }

    /// The camera's next frame, waiting for it.
    pub async fn next(&mut self) -> Option<Frame> {
        self.camera.frames.recv().await
    }

    /// When the next of a frame's packets is due, while one goes out; the
    /// next frame is taken only after.
    pub fn due(&self) -> Option<Instant> {
        self.pending.front().map(|&(due, _)| due)
    }

    /// Queues a frame's packets, the first few to go at once and the rest
    /// paced as a stream's ([`schedule`]), and sends those due.
    pub async fn send(&mut self, connection: &mut Connection, frame: Frame) -> Result<()> {
        let encrypting = std::time::Instant::now();
        let payload = connection.dave.encrypt(SEND_CODEC, &frame.data);
        if self.withheld.starts_anew(payload.is_some(), frame.keyframe) {
            self.camera.keyframe.store(true, Ordering::Relaxed);
        }
        let Some(payload) = payload else {
            return Ok(());
        };
        let packetizing = std::time::Instant::now();
        crate::timing::record("camera: DAVE encrypt", packetizing - encrypting);
        self.counted.sent += 1;
        self.counted.keyframes += u64::from(frame.keyframe);
        let packets = self
            .packetizer
            .packets(&payload, frame.timestamp, frame.keyframe);
        crate::timing::record("camera: packetize", packetizing.elapsed());
        // A frame still going out goes at once: the next one follows it.
        for (due, _) in &mut self.pending {
            *due = Instant::now();
        }
        self.flush(connection).await?;
        let bytes: usize = packets.iter().map(Vec::len).sum();
        let rate = pacing_rate(self.pacing.target(), bytes, self.camera.fps);
        self.pending.extend(schedule(Instant::now(), packets, rate));
        self.pending_timestamp = frame.timestamp;
        self.pending_captured = frame.captured;
        self.flush(connection).await
    }

    /// Sends the packets due, and once the frame is out, a sender report
    /// when one is due.
    pub async fn flush(&mut self, connection: &mut Connection) -> Result<()> {
        let now = Instant::now();
        let sending = std::time::Instant::now();
        while self.pending.front().is_some_and(|&(due, _)| due <= now)
            && let Some((_, mut packet)) = self.pending.pop_front()
        {
            self.history.remember(&packet);
            let clear = rtp::rtp_clear_len(&packet).unwrap_or(packet.len());
            self.packets = self.packets.wrapping_add(1);
            self.octets = self.octets.wrapping_add((packet.len() - clear) as u32);
            self.counted.rate.bytes += (packet.len() - clear) as u64;
            let sequence = rtp::transport_sequence(&packet);
            connection.transport.seal(&mut packet, clear)?;
            crate::voice_connection::send(&connection.udp, &packet).await?;
            let sent = std::time::Instant::now();
            self.pacing.sent(sent, packet.len());
            if let Some(sequence) = sequence {
                self.delay.sent(sequence, sent, packet.len());
            }
        }
        crate::timing::record("camera: send", sending.elapsed());
        if !self.pending.is_empty() {
            return Ok(());
        }
        if let Some(captured) = self.pending_captured.take() {
            crate::timing::spread("camera: picture to sent", captured.elapsed());
        }
        let timestamp = self.pending_timestamp;
        if self.reported.elapsed() >= SENDER_REPORTS {
            self.reported = Instant::now();
            let mut report = rtp::sender_report(
                connection.video,
                std::time::SystemTime::now(),
                timestamp,
                self.packets,
                self.octets,
            );
            if let Some(&(_, middle)) = rtp::sender_reports(&report).first() {
                self.echoed[self.reports_sent % ECHOED] = (middle, std::time::Instant::now());
                self.reports_sent += 1;
            }
            connection.transport.seal(&mut report, rtp::RTCP_CLEAR)?;
            crate::voice_connection::send(&connection.udp, &report).await?;
        }
        Ok(())
    }

    /// Answers RTCP about the camera: resends what was lost, passes a
    /// keyframe request to the encoder, and from receiver reports and the
    /// server's estimate, the bitrate the uplink carries.
    pub async fn feedback(&mut self, connection: &mut Connection, rtcp: &[u8]) -> Result<()> {
        if rtp::wants_keyframe(rtcp) {
            self.counted.keyframe_requests += 1;
            self.camera.keyframe.store(true, Ordering::Relaxed);
        }
        self.adapt(rtcp, connection.video);
        let nacked = rtp::nacked(rtcp, connection.video);
        self.counted.nacks += nacked.len() as u64;
        for lost in nacked.into_iter().take(RESENDS) {
            let Some(mut again) = self
                .history
                .get(lost)
                .and_then(|original| self.packetizer.retransmit(original, connection.rtx))
            else {
                continue;
            };
            let clear = rtp::rtp_clear_len(&again).unwrap_or(again.len());
            let sequence = rtp::transport_sequence(&again);
            connection.transport.seal(&mut again, clear)?;
            crate::voice_connection::send(&connection.udp, &again).await?;
            let sent = std::time::Instant::now();
            self.pacing.sent(sent, again.len());
            if let Some(sequence) = sequence {
                self.delay.sent(sequence, sent, again.len());
            }
            self.counted.resent += 1;
        }
        Ok(())
    }

    /// Follows what RTCP says of the uplink, and tells the encoder the
    /// bitrate it carries when that changes.
    fn adapt(&mut self, rtcp: &[u8], video: u32) {
        let now = std::time::Instant::now();
        let mut changed = rtp::bandwidth_estimate(rtcp, video)
            .and_then(|estimate| self.pacing.set_estimate(estimate))
            .map(|reason| (reason, None));
        for feedback in transport_cc::feedback(rtcp) {
            if let Some(usage) = self.delay.feedback(&feedback)
                && transport_cc::enabled()
                && let Some(reason) = self.pacing.delay(now, usage, self.delay.acked())
            {
                changed = Some((reason, None));
            }
        }
        if let Some(reception) = rtp::reception(rtcp, video) {
            let trip = self
                .echoed
                .iter()
                .find(|&&(middle, _)| reception.last_report != 0 && middle == reception.last_report)
                .and_then(|&(_, sent)| rtp::round_trip(sent, now, reception.delay));
            if let Some(reason) = self.pacing.report(now, trip, &reception) {
                changed = Some((reason, Some((trip, reception.fraction_lost))));
            }
        }
        let kbps = (self.pacing.target() / 1000).min(u64::from(u32::MAX)) as u32;
        self.camera.network.store(kbps, Ordering::Relaxed);
        if let Some((reason, report)) = changed {
            tracing::debug!(
                kbps,
                %reason,
                round_trip_ms = report.and_then(|(trip, _)| trip).map(|trip| trip.as_millis() as u64),
                lost = report.map(|(_, lost)| lost),
                "changing the camera's bitrate"
            );
        }
    }

    /// Tells the call the camera stopped: no video SSRC, and no streams.
    pub async fn clear(connection: &mut Connection) -> Result<()> {
        send_json(
            &mut connection.ws,
            12,
            json!({"audio_ssrc": connection.ssrc, "video_ssrc": 0, "rtx_ssrc": 0, "streams": []}),
        )
        .await
    }
}

/// One person's camera on its way to whole frames.
struct Incoming {
    user: u64,
    rtx: Option<u32>,
    reorder: rtp::Reorder,
    assembler: Option<Assembler>,
    asked: Instant,
    /// The orientation the sender last gave, which holds until it gives
    /// another: libwebrtc leaves it out of upright frames' packets.
    orientation: Orientation,
    /// It's asked for, at a quality above none.
    wanted: bool,
    /// No keyframe has come since it was asked for: a sender sends one
    /// only when asked, so it's asked for again until one comes.
    awaiting_key: bool,
    /// When it was last asked for with op 15 while nothing of it came.
    wanted_at: Instant,
    /// What came and what became of it since the last report.
    counts: Counts,
    /// When it was announced, or its last packet came.
    heard: Instant,
    /// What came of it since it was announced, for the call's details.
    inbound: crate::inbound::Inbound,
    /// The highest sequence number and the packets lost the last receiver
    /// report said.
    reported: (u32, u32),
    /// The sender's last sender report, as its NTP time's middle and when
    /// it came, which receiver reports echo so the server can tell the
    /// round trip, as libwebrtc's receivers let it.
    last_report: Option<(u32, std::time::Instant)>,
    /// A frame was lost, and no keyframe has come since: one is asked for
    /// until it does, however soon after the last request it went.
    lost: bool,
    /// What its packets take, in the memory table; see [`Incoming::weigh`].
    memory: crate::held::Held,
}

impl Incoming {
    /// Tells the memory table what its packets waiting, and the frame being
    /// put together, take now.
    fn weigh(&mut self) {
        let frame = self.assembler.as_ref().map_or(0, Assembler::bytes);
        self.memory.set(self.reorder.bytes() + frame);
    }

    /// Asked for after a time it wasn't: it starts from a keyframe, and from
    /// the first packet to come. Those the server held back meanwhile aren't
    /// lost: counted so, they were all asked for again, and the server told
    /// of a downlink losing most of them.
    fn start_over(&mut self, round_trip: Option<Duration>) {
        self.assembler = None;
        self.awaiting_key = true;
        self.lost = false;
        self.reorder = reorder(round_trip);
        self.reported = (0, 0);
    }

    /// Whether to ask its sender for a keyframe now: a frame was lost, or
    /// the decoder asked for one, or the first hasn't come. The decoder says
    /// so once, so what it asks too soon after the last request stays in
    /// `keyframes` until another is due.
    fn keyframe_due(&self, keyframes: &KeyframeAsks) -> bool {
        if !self.wanted {
            keyframes.take(self.user);
            return false;
        }
        let since = self.asked.elapsed();
        if since < KEYFRAME_REQUESTS {
            return false;
        }
        let asked = keyframes.take(self.user);
        self.lost || asked || (self.awaiting_key && since >= FIRST_KEYFRAME_EVERY)
    }
}

/// Puts a camera's packets in order, asking for missing ones again at the
/// pace of `round_trip`, once it's known.
fn reorder(round_trip: Option<Duration>) -> rtp::Reorder {
    let mut reorder = rtp::Reorder::default();
    if let Some(round_trip) = round_trip {
        reorder.set_round_trip(round_trip);
    }
    reorder
}

/// A camera's packets and frames over a report's time, for the log.
#[derive(Default)]
struct Counts {
    packets: u32,
    /// Payload bytes, for the bitrate the sender's encoder gives.
    bytes: u64,
    frames: u32,
    /// The largest frame, in bytes.
    largest: usize,
    keyframes: u32,
    undecryptable: u32,
    behind: u32,
    keyframes_asked: u32,
    /// Missing packets asked for again, those that came, and those given
    /// up on.
    nacked: u32,
    recovered: u32,
    given_up: u64,
}

impl Counts {
    /// Something went missing or was dropped: the report is worth a line in
    /// the log at the info level, as a calm one isn't.
    fn troubled(&self) -> bool {
        self.nacked > 0 || self.given_up > 0 || self.behind > 0 || self.undecryptable > 0
    }
}

/// How often what came of each camera is logged.
const REPORT_EVERY: Duration = Duration::from_secs(5);
/// While the first keyframe hasn't come, how often it's asked for.
const FIRST_KEYFRAME_EVERY: Duration = Duration::from_secs(1);
/// A camera asked for that sends nothing at all for this long is asked for
/// again with op 15, as one asked for the moment it started, or the
/// moment this account came back to the call, can go unheard.
const WANT_AGAIN: Duration = Duration::from_secs(4);
/// A camera announced that sends nothing for this long isn't taken as one
/// on the voice server's word alone.
const QUIET: Duration = Duration::from_secs(8);

/// Everyone else's cameras: who films on which SSRC, what BACKCORD asked for,
/// and the frames on their way.
pub(crate) struct Receiving {
    /// By video SSRC.
    incoming: HashMap<u32, Incoming>,
    /// The quality asked for each person's camera, 0 to 100, and the
    /// pixels it shows at.
    wants: HashMap<u64, (u8, u32)>,
    frames: channel::SyncSender<VideoFrame>,
    keyframes: KeyframeAsks,
    reported: Instant,
    /// When receiver reports about the cameras last went.
    receiver_reports: Instant,
    /// The voice connection's round trip, as its heartbeats measure it.
    round_trip: Option<std::time::Duration>,
}

/// How often a receiver report about each camera received goes, as
/// Discord's clients send them, so the server knows what reaches this end.
const RECEIVER_REPORTS: Duration = Duration::from_secs(1);

impl Receiving {
    pub fn new(video: VideoOut) -> Self {
        Self {
            incoming: HashMap::new(),
            wants: HashMap::new(),
            frames: video.frames,
            keyframes: video.keyframes,
            reported: Instant::now(),
            receiver_reports: Instant::now(),
            round_trip: None,
        }
    }

    /// A new connection: SSRCs start over, and are announced again.
    pub fn reset(&mut self) {
        self.incoming.clear();
    }

    /// Learns who films on which SSRC from op 12; a zero video SSRC means
    /// their camera stopped, and op 13 that they left the call, which says
    /// nothing of the camera they had. A camera already known on that SSRC carries on
    /// as it was. Says whether op 15 should be sent again.
    pub fn learn(&mut self, op: u64, data: &Value) -> bool {
        if !matches!(op, 12 | 13) {
            return false;
        }
        let Some(user) = data["user_id"]
            .as_str()
            .and_then(|id| id.parse::<u64>().ok())
        else {
            return false;
        };
        if op == 13 {
            self.incoming.retain(|_, incoming| incoming.user != user);
            return false;
        }
        let video = data["video_ssrc"]
            .as_u64()
            .filter(|&ssrc| ssrc != 0)
            .map(|ssrc| ssrc as u32);
        let stream = data["streams"].as_array().and_then(|streams| {
            streams
                .iter()
                .find(|stream| stream["ssrc"].as_u64().map(|ssrc| ssrc as u32) == video)
        });
        // RTX follows the video SSRC when the stream doesn't say.
        let rtx = video.map(|video| {
            stream
                .and_then(|stream| stream["rtx_ssrc"].as_u64())
                .map_or(video.wrapping_add(1), |ssrc| ssrc as u32)
        });
        // The same camera told of again, as its video state changes: it
        // goes on as it was, its frames, decoder and what was asked of it
        // kept, rather than waiting for a keyframe.
        if let Some(video) = video
            && let Some(known) = self.incoming.get_mut(&video)
            && known.user == user
        {
            known.rtx = rtx;
            known.heard = Instant::now();
            self.incoming
                .retain(|&ssrc, incoming| incoming.user != user || ssrc == video);
            return false;
        }
        self.incoming.retain(|_, incoming| incoming.user != user);
        let (Some(video), Some(rtx)) = (video, rtx) else {
            return false;
        };
        self.incoming.insert(
            video,
            Incoming {
                user,
                rtx: Some(rtx),
                reorder: reorder(self.round_trip),
                assembler: None,
                asked: Instant::now() - KEYFRAME_REQUESTS,
                orientation: Orientation::default(),
                wanted: false,
                awaiting_key: false,
                wanted_at: Instant::now(),
                counts: Counts::default(),
                heard: Instant::now(),
                inbound: crate::inbound::Inbound::default(),
                reported: (0, 0),
                last_report: None,
                lost: false,
                memory: crate::held::CAMERA_PACKETS.hold(0),
            },
        );
        true
    }

    /// What came of each camera announced, by Discord user id, for the
    /// call's details.
    pub fn stats(&mut self, now: std::time::Instant) -> Vec<(u64, crate::inbound::InboundStats)> {
        let mut cameras: Vec<_> = self
            .incoming
            .values_mut()
            .filter(|incoming| incoming.inbound.packets > 0)
            .map(|incoming| {
                let codec = incoming
                    .assembler
                    .as_ref()
                    .map_or("", |assembler| assembler.codec().name());
                (incoming.user, incoming.inbound.stats(now, codec))
            })
            .collect();
        cameras.sort_by_key(|(user, _)| *user);
        cameras
    }

    /// Who films, as the voice server announced them: not those it left
    /// announced though nothing comes of their camera.
    pub fn filming(&self) -> Vec<u64> {
        self.incoming
            .values()
            .filter(|incoming| incoming.heard.elapsed() < QUIET)
            .map(|incoming| incoming.user)
            .collect()
    }

    /// Sets the quality asked for each person's camera; those left out get
    /// none.
    pub fn want(&mut self, wants: HashMap<u64, (u8, u32)>) {
        self.wants = wants;
    }

    /// Asks the server for the cameras wanted, at their quality, and none
    /// of the others (op 15). Everything else, everyone's sound above all,
    /// is wanted in full: `any` covers every stream left unnamed, and 0
    /// stops one.
    pub async fn ask(&mut self, connection: &mut Connection) -> Result<()> {
        let mut asked = Map::new();
        let mut pixels = Map::new();
        asked.insert("any".into(), json!(100));
        let mut newly = Vec::new();
        for (&ssrc, incoming) in &mut self.incoming {
            let (quality, shown) = self.wants.get(&incoming.user).copied().unwrap_or((0, 0));
            asked.insert(ssrc.to_string(), json!(quality));
            let wanted = quality > 0;
            if wanted {
                pixels.insert(ssrc.to_string(), json!(shown));
            }
            // Newly asked for: the decoder starts from a keyframe, which the
            // sender sends only when asked. A tile changing size asks again
            // for the same camera, which goes on as it was.
            if wanted && !incoming.wanted {
                incoming.start_over(self.round_trip);
                newly.push(ssrc);
            }
            if wanted {
                incoming.wanted_at = Instant::now();
            }
            incoming.wanted = wanted;
        }
        asked.insert("pixelCounts".into(), Value::Object(pixels));
        let said = Value::Object(asked.clone());
        tracing::debug!(%said, "asking for cameras");
        send_json(&mut connection.ws, 15, Value::Object(asked)).await?;
        for ssrc in newly {
            if let Some(incoming) = self.incoming.get_mut(&ssrc) {
                incoming.asked = Instant::now();
                incoming.counts.keyframes_asked += 1;
                incoming.inbound.plis += 1;
            }
            let mut request = rtp::picture_loss(connection.ssrc, ssrc);
            connection.transport.seal(&mut request, rtp::RTCP_CLEAR)?;
            crate::voice_connection::send(&connection.udp, &request).await?;
        }
        Ok(())
    }

    /// Takes a received video packet, if it's a camera's, which came off
    /// the socket `at`. A packet that shows others missing asks for them
    /// at once, as libwebrtc's receiver does, rather than at the next tick:
    /// the frame waiting on them is shown sooner, and a resend that comes
    /// in time keeps the decoder from waiting for a keyframe.
    pub async fn receive(
        &mut self,
        connection: &mut Connection,
        packet: &rtp::Packet<'_>,
        at: std::time::Instant,
    ) -> Result<bool> {
        // The camera whose retransmissions come on this SSRC, if any.
        let resent_of = self
            .incoming
            .iter()
            .find(|(_, incoming)| incoming.rtx == Some(packet.ssrc))
            .map(|(&video, _)| video);
        let resent = resent_of.is_some();
        let held = if let Some(video) = resent_of {
            match rtp::Held::unwrap_rtx(packet, video) {
                Some(held) => held,
                None => return Ok(true),
            }
        } else if self.incoming.contains_key(&packet.ssrc) {
            rtp::Held::new(packet)
        } else {
            return Ok(false);
        };
        let Some(incoming) = self.incoming.get_mut(&held.ssrc) else {
            return Ok(true);
        };
        let Some(codec) = Codec::from_payload_type(held.packet().payload_type)
            .or(connection.codec)
            .or_else(|| incoming.assembler.as_ref().map(Assembler::codec))
        else {
            return Ok(true);
        };
        if incoming
            .assembler
            .as_ref()
            .is_none_or(|assembler| assembler.codec() != codec)
        {
            incoming.assembler = Some(Assembler::new(codec));
        }
        let ssrc = held.ssrc;
        let marker = held.marker;
        incoming.heard = Instant::now();
        incoming.counts.packets += 1;
        incoming.counts.bytes += held.payload.len() as u64;
        incoming
            .inbound
            .packet(at, held.timestamp, held.payload.len(), resent);
        if incoming.reorder.insert(held, at) == rtp::Arrival::Recovered {
            incoming.counts.recovered += 1;
        }
        let now = std::time::Instant::now();
        ask_missing(connection, ssrc, incoming, now).await?;
        // A frame's last packet: it's put together and handed on now,
        // rather than at the next 20 ms tick, so frames reach the decoder
        // as evenly as they came.
        if marker {
            deliver(incoming, connection, &self.frames, &self.keyframes, now);
        }
        Ok(true)
    }

    /// The connection's round trip, which paces asking for missing packets
    /// again.
    pub fn round_trip(&mut self, round_trip: std::time::Duration) {
        self.round_trip = Some(round_trip);
        for incoming in self.incoming.values_mut() {
            incoming.reorder.set_round_trip(round_trip);
        }
    }

    /// Notes the cameras' sender reports in a decrypted compound RTCP
    /// packet that came `at`, for the receiver reports to echo.
    pub fn sender_reports(&mut self, rtcp: &[u8], at: std::time::Instant) {
        for (sender, middle) in rtp::sender_reports(rtcp) {
            if let Some(incoming) = self.incoming.get_mut(&sender) {
                incoming.last_report = Some((middle, at));
            }
        }
    }

    /// Puts frames together from what arrived, hands them on, and asks
    /// again for what's missing.
    pub async fn repair(&mut self, connection: &mut Connection) -> Result<()> {
        let now = std::time::Instant::now();
        if self.reported.elapsed() >= REPORT_EVERY {
            self.reported = Instant::now();
            for (&ssrc, incoming) in &mut self.incoming {
                let counts = std::mem::take(&mut incoming.counts);
                if !incoming.wanted && counts.packets == 0 {
                    continue;
                }
                // The bitrate and the largest frame tell what the sender's
                // encoder gives; the rest, what was lost on the way.
                let kbps = counts.bytes * 8 / REPORT_EVERY.as_millis() as u64;
                macro_rules! report {
                    ($level:expr) => {
                        tracing::event!(
                            $level,
                            user = incoming.user,
                            ssrc,
                            wanted = incoming.wanted,
                            awaiting_key = incoming.awaiting_key,
                            packets = counts.packets,
                            kbps,
                            frames = counts.frames,
                            largest_kb = counts.largest / 1024,
                            keyframes = counts.keyframes,
                            nacked = counts.nacked,
                            recovered = counts.recovered,
                            given_up = counts.given_up,
                            undecryptable = counts.undecryptable,
                            behind = counts.behind,
                            keyframes_asked = counts.keyframes_asked,
                            unreadable = ?connection.dave.unreadable.as_deref(),
                            "a camera over the last 5 s"
                        )
                    };
                }
                if counts.troubled() {
                    report!(tracing::Level::INFO);
                } else {
                    report!(tracing::Level::DEBUG);
                }
            }
        }
        let mut want_again = false;
        for (&ssrc, incoming) in &mut self.incoming {
            if incoming.assembler.is_none() {
                // Asked for, and nothing of it came yet: the keyframe it
                // starts from is asked for again until something comes, as
                // the first request can go unheard, the server learning of
                // what's wanted only after it; and after a while, the
                // camera itself.
                if incoming.wanted && incoming.awaiting_key {
                    if incoming.asked.elapsed() >= FIRST_KEYFRAME_EVERY {
                        incoming.asked = Instant::now();
                        incoming.counts.keyframes_asked += 1;
                        incoming.inbound.plis += 1;
                        let mut request = rtp::picture_loss(connection.ssrc, ssrc);
                        connection.transport.seal(&mut request, rtp::RTCP_CLEAR)?;
                        crate::voice_connection::send(&connection.udp, &request).await?;
                    }
                    want_again |= incoming.wanted_at.elapsed() >= WANT_AGAIN;
                }
                continue;
            };
            deliver(incoming, connection, &self.frames, &self.keyframes, now);
            ask_missing(connection, ssrc, incoming, now).await?;
            if incoming.keyframe_due(&self.keyframes) {
                incoming.asked = Instant::now();
                incoming.counts.keyframes_asked += 1;
                incoming.inbound.plis += 1;
                let mut request = rtp::picture_loss(connection.ssrc, ssrc);
                connection.transport.seal(&mut request, rtp::RTCP_CLEAR)?;
                crate::voice_connection::send(&connection.udp, &request).await?;
            }
        }
        if self.receiver_reports.elapsed() >= RECEIVER_REPORTS {
            self.receiver_reports = Instant::now();
            for (&ssrc, incoming) in &mut self.incoming {
                incoming.weigh();
                if !incoming.wanted {
                    continue;
                }
                let Some((highest, lost)) = incoming.reorder.counts() else {
                    continue;
                };
                let (expected, missed) = (
                    highest.wrapping_sub(incoming.reported.0),
                    lost.saturating_sub(incoming.reported.1),
                );
                let fraction =
                    (u64::from(missed) * 256 / u64::from(expected.max(1))).min(255) as u8;
                incoming.reported = (highest, lost);
                let echoed = incoming.last_report.map_or((0, 0), |(middle, heard)| {
                    (middle, (heard.elapsed().as_secs_f64() * 65536.0) as u32)
                });
                let mut report = rtp::receiver_report_jittered(
                    connection.ssrc,
                    ssrc,
                    (highest, lost, fraction),
                    incoming.inbound.jitter_ticks(),
                    echoed,
                );
                connection.transport.seal(&mut report, rtp::RTCP_CLEAR)?;
                crate::voice_connection::send(&connection.udp, &report).await?;
            }
        }
        if want_again {
            tracing::info!("a camera asked for sent nothing: asking for it again");
            self.ask(connection).await?;
        }
        Ok(())
    }
}

/// Puts `incoming`'s frames together from the packets ready in sequence,
/// decrypts them and hands them to the decoder, each with when it was
/// whole. Notes when one was lost, for a keyframe to be asked for; one
/// handed on answers that, and what the decoder asked in `keyframes`.
fn deliver(
    incoming: &mut Incoming,
    connection: &mut Connection,
    frames: &channel::SyncSender<VideoFrame>,
    keyframes: &KeyframeAsks,
    now: std::time::Instant,
) {
    let Some(assembler) = incoming.assembler.as_mut() else {
        return;
    };
    let codec = assembler.codec();
    let (ready, skipped) = incoming.reorder.ready(now);
    incoming.inbound.lost += skipped;
    incoming.counts.given_up += skipped;
    for held in ready {
        // It rides on a frame's last packet, so it's known by the
        // time the frame is whole.
        if let Some(orientation) = held.orientation {
            incoming.orientation = orientation;
        }
        let pushed = assembler.push(&held.packet());
        incoming.lost |= pushed.lost;
        incoming.inbound.dropped += u64::from(pushed.lost);
        let Some(frame) = pushed.frame else { continue };
        incoming.counts.frames += 1;
        incoming.counts.largest = incoming.counts.largest.max(frame.data.len());
        incoming.inbound.frame(frame.keyframe);
        if frame.keyframe {
            incoming.counts.keyframes += 1;
        }
        let Some(data) = connection.dave.decrypt(incoming.user, frame.data) else {
            // What follows needs this frame: it starts again from
            // a keyframe.
            incoming.counts.undecryptable += 1;
            incoming.inbound.undecryptable += 1;
            assembler.wait_for_keyframe();
            incoming.lost = true;
            continue;
        };
        if frame.keyframe {
            incoming.awaiting_key = false;
        }
        let keyframe = frame.keyframe;
        let frame = VideoFrame {
            user: incoming.user,
            codec,
            data,
            keyframe,
            orientation: incoming.orientation,
            timestamp: frame.timestamp,
            whole: now,
            held: None,
        }
        .counted();
        // Taken before it's handed on: what the decoder asks after is new.
        let asked = keyframe && keyframes.take(incoming.user);
        if let Err(channel::TrySendError::Full(_)) = frames.try_send(frame) {
            // Decoding is behind; what follows needs this frame.
            assembler.wait_for_keyframe();
            incoming.counts.behind += 1;
            incoming.inbound.dropped += 1;
            incoming.lost = true;
            if asked {
                keyframes.ask(incoming.user);
            }
        } else if keyframe {
            incoming.lost = false;
        }
    }
}

/// Asks again for the packets of `incoming`, on `ssrc`, that are missing
/// now (NACK).
async fn ask_missing(
    connection: &mut Connection,
    ssrc: u32,
    incoming: &mut Incoming,
    now: std::time::Instant,
) -> Result<()> {
    let missing = incoming.reorder.to_ask(now);
    if missing.is_empty() {
        return Ok(());
    }
    incoming.counts.nacked += missing.len() as u32;
    incoming.inbound.nacks += 1;
    incoming.inbound.nacked += missing.len() as u64;
    let mut request = rtp::nack(connection.ssrc, ssrc, &missing);
    connection.transport.seal(&mut request, rtp::RTCP_CLEAR)?;
    crate::voice_connection::send(&connection.udp, &request).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The interval a voice server gives is kept for the encoders; a
    /// message without one leaves it.
    #[test]
    fn keeps_the_voice_servers_keyframe_interval() {
        assert_eq!(server_keyframe_ms(), None);
        learn_keyframe_interval(&json!({"video_codec": "H264"}));
        assert_eq!(server_keyframe_ms(), None);
        learn_keyframe_interval(&json!({"keyframe_interval": 5000}));
        assert_eq!(server_keyframe_ms(), Some(5000));
        learn_keyframe_interval(&json!({"media_session_id": "x"}));
        assert_eq!(server_keyframe_ms(), Some(5000));
        learn_keyframe_interval(&json!({"keyframe_interval": 0}));
        assert_eq!(server_keyframe_ms(), None, "none again");
    }

    /// A call's encryption made again drops frames of the camera: the first
    /// to go out after asks for a keyframe, and no other does.
    #[test]
    fn a_camera_starts_anew_once_its_frames_go_out_again() {
        let mut withheld = Withheld::default();
        assert!(!withheld.starts_anew(true, true));
        assert!(!withheld.starts_anew(true, false));
        assert!(!withheld.starts_anew(false, false));
        assert!(!withheld.starts_anew(false, false), "none goes out yet");
        assert!(withheld.starts_anew(true, false));
        assert!(!withheld.starts_anew(true, false), "asked once");
        withheld.starts_anew(false, false);
        assert!(!withheld.starts_anew(true, true), "a keyframe already");
    }

    /// This account's camera is announced as Discord's desktop client
    /// announces its own: one video stream at the size, rate and bitrate
    /// it films at, 2.5 Mbit/s at 720p and 30 a second.
    #[test]
    fn a_camera_is_announced_at_its_own_size_and_bitrate() {
        let (_, camera) = camera(1280, 720, 30, 2500);
        let said = video_attributes(1, 2, 3, camera.size, camera.fps, camera.max_bitrate);
        assert_eq!(
            said["streams"],
            json!([{"type": "video", "rid": rtp::STREAM_RID, "ssrc": 2, "active": true,
                    "quality": 100, "rtx_ssrc": 3, "max_bitrate": 2_500_000,
                    "max_framerate": 30,
                    "max_resolution": {"type": "fixed", "width": 1280, "height": 720}}])
        );
    }

    /// The first packet's sequence number and transport sequence number of
    /// a frame `sending` packetizes.
    fn numbers(sending: &mut Sending) -> (u16, u16) {
        let packets = sending.packetizer.packets(&[0, 0, 0, 1, 0x65, 1], 0, true);
        (
            rtp::parse(&packets[0]).unwrap().sequence,
            rtp::transport_sequence(&packets[0]).unwrap(),
        )
    }

    /// Turned off and on in a call, the camera took a new numbering on the
    /// same SSRC, and the picture froze for the others.
    #[test]
    fn a_camera_turned_on_again_goes_on_with_its_numbering() {
        let filmed = || camera(1280, 720, 30, 2500).1;
        let mut sending = Sending::new(filmed(), 7, None);
        let (sequence, transport) = numbers(&mut sending);
        let mut again = Sending::new(filmed(), 7, Some(sending.stop()));
        assert_eq!(
            numbers(&mut again),
            (sequence.wrapping_add(1), transport + 1)
        );
        let mut elsewhere = Sending::new(filmed(), 8, Some(again.stop()));
        assert_eq!(elsewhere.ssrc, 8);
        assert_eq!(numbers(&mut elsewhere).1, 1, "a new SSRC starts anew");
    }

    /// On another voice server, the times packets reached the last one threw
    /// off the measure of the delay for the rest of the call.
    #[test]
    fn a_camera_on_a_new_connection_measures_it_afresh() {
        let mut sending = Sending::new(camera(1280, 720, 30, 2500).1, 7, None);
        sending.pacing.set_estimate(900_000);
        sending.delay.reported = 9;
        sending.packets = 5;
        sending.renumber(7);
        assert_eq!((sending.delay.reported, sending.packets), (9, 5), "resumed");
        sending.renumber(8);
        assert_eq!((sending.delay.reported, sending.packets), (0, 0));
        assert_eq!(sending.pacing.target(), 900_000, "the uplink is the same");
    }

    /// A camera's tile that comes back into sight took every packet the
    /// server held back meanwhile as lost.
    #[test]
    fn a_camera_back_in_sight_has_lost_nothing() {
        let (video, _) = video(1);
        let mut receiving = Receiving::new(video);
        receiving.learn(
            12,
            &json!({"user_id": "7", "audio_ssrc": 100, "video_ssrc": 101, "streams": []}),
        );
        let incoming = receiving.incoming.get_mut(&101).unwrap();
        let now = std::time::Instant::now();
        let packet = |sequence| rtp::Held {
            payload_type: SEND_CODEC.payload_types().0,
            marker: true,
            sequence,
            timestamp: 0,
            ssrc: 101,
            payload: vec![1],
            orientation: None,
        };
        incoming.reorder.insert(packet(10), now);
        incoming.start_over(None);
        incoming.reorder.insert(packet(500), now);
        assert!(incoming.reorder.to_ask(now).is_empty());
        assert_eq!(incoming.reorder.counts().map(|(_, lost)| lost), Some(0));
        assert!(incoming.awaiting_key);
    }

    /// The memory table says what a camera's packets take while one before
    /// them is missing, and no more once they're handed on or it's off.
    #[test]
    fn a_cameras_packets_weigh_while_they_wait() {
        // More than the cameras of the tests beside this one.
        const LARGE: usize = 16 << 20;
        let packets = || crate::held::CAMERA_PACKETS.row("Call", "Packets").bytes;
        let (video, _) = video(1);
        let mut receiving = Receiving::new(video);
        receiving.learn(
            12,
            &json!({"user_id": "7", "audio_ssrc": 100, "video_ssrc": 101, "streams": []}),
        );
        let incoming = receiving.incoming.get_mut(&101).unwrap();
        let now = std::time::Instant::now();
        let insert = |incoming: &mut Incoming, sequence, room| {
            let packet = rtp::Held {
                payload_type: SEND_CODEC.payload_types().0,
                marker: true,
                sequence,
                timestamp: 0,
                ssrc: 101,
                payload: Vec::with_capacity(room),
                orientation: None,
            };
            incoming.reorder.insert(packet, now);
        };
        insert(incoming, 1, 10);
        incoming.reorder.ready(now);
        assert_eq!(incoming.reorder.bytes(), 0);
        insert(incoming, 3, LARGE);
        assert!(incoming.reorder.ready(now).0.is_empty(), "2 is missing");
        incoming.weigh();
        assert!(packets() >= Some(LARGE as u64));
        insert(incoming, 2, 10);
        assert_eq!(incoming.reorder.ready(now).0.len(), 2);
        incoming.weigh();
        assert!(packets() < Some(LARGE as u64));
        insert(incoming, 5, LARGE);
        incoming.weigh();
        assert!(packets() >= Some(LARGE as u64));
        receiving.learn(13, &json!({"user_id": "7"}));
        assert!(packets() < Some(LARGE as u64), "they left");
    }

    /// A camera's frame counts in the memory table from when it's whole
    /// until it's decoded or dropped, the queue to the decoder full.
    #[test]
    fn a_cameras_frame_counts_until_its_gone() {
        const LARGE: usize = 16 << 20;
        let waiting = || crate::held::CAMERA_FRAMES.row("Call", "Frames").bytes;
        let frame = |room| {
            VideoFrame {
                user: 7,
                codec: Codec::H264,
                data: Vec::with_capacity(room),
                keyframe: false,
                orientation: Orientation::default(),
                timestamp: 0,
                whole: std::time::Instant::now(),
                held: None,
            }
            .counted()
        };
        let (video, frames) = video(1);
        assert!(video.frames.try_send(frame(LARGE)).is_ok());
        assert!(waiting() >= Some(LARGE as u64));
        assert!(video.frames.try_send(frame(LARGE)).is_err(), "full");
        assert!(waiting() < Some(2 * LARGE as u64), "that one's gone");
        drop(frames.frames.recv());
        assert!(waiting() < Some(LARGE as u64));
    }

    /// The decoder says once that it waits for a keyframe: said just after
    /// one was asked for, it was forgotten, and a camera the graphics card
    /// was ready to decode stayed on the processor.
    #[test]
    fn a_keyframe_asked_for_too_soon_is_asked_for_later() {
        let (video, frames) = video(1);
        let mut receiving = Receiving::new(video);
        receiving.learn(
            12,
            &json!({"user_id": "7", "audio_ssrc": 100, "video_ssrc": 101, "streams": []}),
        );
        let incoming = receiving.incoming.get_mut(&101).unwrap();
        incoming.wanted = true;
        incoming.asked = Instant::now();
        frames.keyframes.ask(7);
        assert!(!incoming.keyframe_due(&receiving.keyframes));
        incoming.asked = Instant::now() - KEYFRAME_REQUESTS;
        assert!(incoming.keyframe_due(&receiving.keyframes));
        assert!(!incoming.keyframe_due(&receiving.keyframes), "once");
        // A frame lost too soon after the last request is asked for later,
        // and again until a keyframe comes: forgotten, the old picture
        // stayed until the sender's next frame said so again.
        incoming.lost = true;
        incoming.asked = Instant::now();
        assert!(!incoming.keyframe_due(&receiving.keyframes));
        incoming.asked = Instant::now() - KEYFRAME_REQUESTS;
        assert!(incoming.keyframe_due(&receiving.keyframes));
        assert!(incoming.keyframe_due(&receiving.keyframes), "none came");
        // Out of sight, it's asked for nothing, then or later.
        incoming.wanted = false;
        frames.keyframes.ask(7);
        assert!(!incoming.keyframe_due(&receiving.keyframes));
        incoming.wanted = true;
        incoming.lost = false;
        assert!(!incoming.keyframe_due(&receiving.keyframes));
    }

    #[test]
    fn learns_cameras_from_op_12_and_forgets_stopped_ones() {
        let (video, _) = video(1);
        let mut receiving = Receiving::new(video);
        assert!(receiving.learn(
            12,
            &json!({"user_id": "7", "audio_ssrc": 100, "video_ssrc": 101,
                    "streams": [{"type": "video", "rid": "100", "ssrc": 101, "rtx_ssrc": 102, "active": true}]})
        ));
        assert_eq!(receiving.incoming[&101].rtx, Some(102));
        assert!(receiving.learn(
            12,
            &json!({"user_id": "8", "audio_ssrc": 200, "video_ssrc": 201, "streams": []})
        ));
        assert_eq!(
            receiving.incoming[&201].rtx,
            Some(202),
            "RTX follows when unsaid"
        );
        assert!(!receiving.learn(
            12,
            &json!({"user_id": "7", "audio_ssrc": 100, "video_ssrc": 0, "streams": []})
        ));
        assert!(!receiving.incoming.contains_key(&101), "camera off");
        assert!(!receiving.learn(5, &json!({"user_id": "9", "ssrc": 300})));
    }

    /// A camera's sender report is kept, with when it came, for its
    /// receiver reports to echo; another SSRC's is passed over.
    #[test]
    fn a_cameras_sender_report_is_kept_for_the_receiver_reports() {
        let (video, _) = video(1);
        let mut receiving = Receiving::new(video);
        assert!(receiving.learn(
            12,
            &json!({"user_id": "7", "audio_ssrc": 100, "video_ssrc": 101, "streams": []})
        ));
        let report = rtp::sender_report(101, std::time::SystemTime::now(), 9000, 10, 5000);
        let (_, middle) = rtp::sender_reports(&report)[0];
        let at = std::time::Instant::now();
        receiving.sender_reports(
            &[
                rtp::sender_report(555, std::time::SystemTime::now(), 0, 0, 0),
                report,
            ]
            .concat(),
            at,
        );
        assert_eq!(receiving.incoming[&101].last_report, Some((middle, at)));
    }

    #[test]
    fn a_camera_goes_with_who_leaves_and_once_nothing_comes_of_it() {
        let (video, _) = video(1);
        let mut receiving = Receiving::new(video);
        let said = json!({"user_id": "7", "audio_ssrc": 100, "video_ssrc": 101, "streams": []});
        assert!(receiving.learn(12, &said));
        assert_eq!(receiving.filming(), [7]);
        // They went to another channel with it on, and came back without.
        receiving.learn(13, &json!({"user_id": "7"}));
        assert!(receiving.filming().is_empty());
        assert!(receiving.learn(12, &said));
        let camera = receiving.incoming.get_mut(&101).expect("the camera");
        camera.heard = Instant::now() - QUIET;
        assert!(receiving.filming().is_empty(), "nothing came of it");
    }

    /// Discord tells the call of a camera again as its video state changes,
    /// as when someone joins: the camera already showing goes on, nothing
    /// asked again, no keyframe waited for.
    #[test]
    fn a_camera_told_of_again_goes_on_as_it_was() {
        let (video, _) = video(1);
        let mut receiving = Receiving::new(video);
        let said = json!({"user_id": "7", "audio_ssrc": 100, "video_ssrc": 101,
                "streams": [{"type": "video", "rid": "100", "ssrc": 101, "rtx_ssrc": 102,
                             "active": true, "quality": 100}]});
        assert!(receiving.learn(12, &said));
        // Asked for and showing.
        let camera = receiving.incoming.get_mut(&101).expect("the camera");
        camera.wanted = true;
        camera.awaiting_key = false;
        camera.assembler = Some(Assembler::new(Codec::H264));
        let mut again = said.clone();
        again["streams"][0]["quality"] = json!(50);
        assert!(!receiving.learn(12, &again), "nothing to ask again");
        let camera = &receiving.incoming[&101];
        assert!(camera.wanted && !camera.awaiting_key);
        assert!(camera.assembler.is_some(), "its frames go on");
        assert_eq!(camera.rtx, Some(102));
        // On another SSRC it's a new camera, asked for from a keyframe.
        assert!(receiving.learn(
            12,
            &json!({"user_id": "7", "audio_ssrc": 100, "video_ssrc": 201, "streams": []})
        ));
        assert!(!receiving.incoming.contains_key(&101));
        assert!(!receiving.incoming[&201].wanted);
    }
}
