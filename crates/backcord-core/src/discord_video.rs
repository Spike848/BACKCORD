//! Camera video in Discord calls, over the call's own voice connection.
//! BACKCORD encodes its camera in H264 on the camera's thread and hands each
//! frame to the call. Everyone else's camera arrives as whole frames, which
//! one thread decodes into a feed made at the size its tile shows. Every
//! camera in sight is asked for at the top quality (see [`wants`]). A camera
//! whose tile is out of sight isn't asked for, and its decoder goes.

use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc, Mutex, MutexGuard,
        mpsc::{Receiver, RecvTimeoutError},
    },
    time::{Duration, Instant},
};

use anyhow::Result;
use backcord_discord::{
    call_video::{CameraSender, KeyframeAsks, VideoFrame, VideoFrames},
    stream_connection::{Frame, SEND_CODEC},
    voice::Call,
};
use tokio::sync::Notify;

use crate::{
    camera::{self, Camera},
    decode::Decoder,
    encode::{CLOCK, Colours, Effort, EncodeLoad, Encoder, camera_on_gpu},
    held::{CAMERA_DECODERS, Held},
    picture::{Feed, I420, Stamp, Turn},
    voice::CameraQuality,
};

/// How often the decoding thread lets go of decoders for tiles gone from
/// sight.
const PRUNE: Duration = Duration::from_secs(1);
/// Discord's ladder of camera qualities, as its clients work it out from a
/// budget of 1280×720 pixels: each value asked for, and the pixels a
/// sender asked for it films at. Its bitrate follows the pixels, 2.5 Mbit/s
/// at 100 down to 264 kbit/s at 50 (416×234).
const LADDER: [(u8, u32); 9] = [
    (20, 256 * 144),
    (30, 320 * 180),
    (40, 384 * 216),
    (50, 416 * 234),
    (60, 512 * 288),
    (70, 640 * 360),
    (80, 672 * 378),
    (90, 896 * 504),
    (100, 1280 * 720),
];
/// The quality every camera in sight is asked for: the ladder's top.
const TOP_QUALITY: u8 = LADDER[LADDER.len() - 1].0;
/// The fewest pixels a camera in sight is asked for: 1920×1080, past the
/// ladder's top, even for a small tile, so a sender that films larger
/// sends what it films, and a tile zoomed or grown up to that asks for
/// nothing new. Asked for the ladder's 1280×720 under 1080p, a camera was
/// asked again each time its tile grew past it and shrank back, and the
/// sender changed its size each time, from 416×234 to 1280×720 within
/// seconds, every picture between frames starting over (the owner's log of
/// 17 December 2026).
const TOP_PIXELS: u32 = 1920 * 1080;

/// This account's camera, filming into the call until dropped or stopped.
pub(crate) struct Filming {
    /// What the self-view shows.
    pub feed: Feed,
    camera: Option<Camera>,
    sender: Arc<CameraSender>,
    /// How it films: its size and frame rate, and the bitrate they take.
    quality: CameraQuality,
    /// The capture clock's start, the same across cameras.
    started: Instant,
    /// Set as filming stops: the camera, closing off the call's loop, may
    /// still give pictures, which go nowhere, so the self-view released
    /// stays empty and the call gets no more frames.
    stopped: Arc<std::sync::atomic::AtomicBool>,
    /// When the last picture came, in milliseconds since `started`.
    pictured: Arc<std::sync::atomic::AtomicU64>,
}

/// How long an open camera gives no picture before it counts as gone: one
/// unplugged says nothing, its pictures just stop. The slowest cameras, and
/// the Virtual Camera, give several a second.
const STALLED: Duration = Duration::from_secs(5);

/// Whether a camera whose last picture came at `pictured` is gone by `now`.
fn stalled(pictured: Duration, now: Duration) -> bool {
    now.saturating_sub(pictured) >= STALLED
}

impl Filming {
    /// Sends a camera to the call, once [`Self::open`] has opened one.
    pub fn start(call: &mut Call, quality: CameraQuality) -> Self {
        Self {
            feed: Feed::new(),
            camera: None,
            sender: Self::sender(call, quality),
            quality,
            started: Instant::now(),
            stopped: Arc::default(),
            pictured: Arc::default(),
        }
    }

    /// Whether the camera, once open, stopped giving pictures, as one
    /// unplugged does. False while another opens.
    pub fn stalled(&self) -> bool {
        let pictured = self.pictured.load(std::sync::atomic::Ordering::Relaxed);
        self.camera.is_some() && stalled(Duration::from_millis(pictured), self.started.elapsed())
    }

    /// Films at `quality` from now on: the call told the new size, and the
    /// camera `id` opened again at it, as [`Self::open`] does. The self-view
    /// stays.
    pub fn requality(
        &mut self,
        call: &mut Call,
        quality: CameraQuality,
        id: Option<&str>,
    ) -> impl Future<Output = Result<Camera>> + use<> {
        self.quality = quality;
        self.sender = Self::sender(call, quality);
        self.open(id)
    }

    /// Tells the call it films at `quality`, for the pictures to go to.
    fn sender(call: &mut Call, quality: CameraQuality) -> Arc<CameraSender> {
        let (width, height, fps) = quality.size();
        Arc::new(call.film(width, height, fps, camera_kbps(quality)))
    }

    /// Opens the camera `id`, or the first, off the call's loop, once the
    /// one filming has closed: one camera at a time. It films into the call
    /// as soon as it opens, and resolves with its first picture, for
    /// [`Self::opened`].
    pub fn open(&mut self, id: Option<&str>) -> impl Future<Output = Result<Camera>> + use<> {
        Camera::start(
            self.camera.take(),
            id.map(str::to_owned),
            self.quality.size(),
            self.sink(),
        )
    }

    /// Keeps the camera [`Self::open`] opened.
    pub fn opened(&mut self, camera: Camera) {
        self.camera = Some(camera);
    }

    /// Closes the camera off the call's loop, and tells the call it stopped.
    pub fn stop(mut self, call: &mut Call) {
        self.stopped
            .store(true, std::sync::atomic::Ordering::Relaxed);
        if let Some(camera) = self.camera.take() {
            camera.close();
        }
        self.feed.release();
        call.stop_filming();
    }

    /// Where a camera's pictures go: mirrored into the feed, and encoded
    /// into the call.
    fn sink(&self) -> camera::Sink {
        let mut view = self.feed.mirrored_sink();
        let (sender, started, quality) = (self.sender.clone(), self.started, self.quality);
        let (stopped, pictured) = (self.stopped.clone(), self.pictured.clone());
        let mut encoder: Option<Encoder> = None;
        let mut rate = FrameRate::default();
        // The picture sent smaller while the uplink can't carry its own
        // size well, and the buffer it's scaled into.
        let mut degrade = Degrade::default();
        let mut scaled = Vec::new();
        // The frames a second last measured, once two seconds have passed.
        let mut measured: Option<f64> = None;
        // How hard x264 works, and whether it has been seen to keep the
        // processor busy, which sends a 720p30 camera to the GPU too; and
        // whether the GPU was tried at this size, so a GPU without an
        // encoder isn't asked again each frame.
        let mut load = EncodeLoad::default();
        let mut busy = false;
        let mut gpu_tried = false;
        Box::new(move |picture: &I420<'_>| {
            if stopped.load(std::sync::atomic::Ordering::Relaxed) {
                return;
            }
            let captured = Instant::now();
            pictured.store(
                captured.saturating_duration_since(started).as_millis() as u64,
                std::sync::atomic::Ordering::Relaxed,
            );
            backcord_discord::timing::time("camera: preview", || view(picture));
            crate::stream_camera::film(picture);
            // The encoder takes even sizes, and starts again at a new one.
            let filmed = (picture.width & !1, picture.height & !1);
            let network = sender.network_kbps();
            let size = degrade.size(captured, filmed, network);
            let picture = if size == filmed {
                *picture
            } else {
                backcord_discord::timing::time("camera: scale", || {
                    picture.scaled(&mut scaled, size.0, size.1)
                })
            };
            let resized = encoder
                .as_ref()
                .is_none_or(|encoder| encoder.size() != size);
            let fps = quality.size().2;
            let target = CameraQuality::bitrate(size.0, size.1, fps);
            // Above 720p, or at 720p on a busy processor, the GPU encodes,
            // with x264 taking over wherever it can't.
            let gpu = camera_on_gpu(size.0, size.1, fps, busy);
            if resized {
                gpu_tried = false;
            }
            let to_gpu = gpu
                && !gpu_tried
                && encoder
                    .as_ref()
                    .is_some_and(|encoder| encoder.engine() == "x264");
            let fresh = resized || to_gpu;
            if fresh {
                gpu_tried |= gpu;
                rate = FrameRate::default();
                measured = None;
                // The bitrate the old encoder followed the uplink at, for
                // one swapped at the same size.
                let kbps = encoder
                    .as_ref()
                    .filter(|_| !resized)
                    .map_or(target, Encoder::bitrate);
                encoder = Encoder::new(
                    SEND_CODEC,
                    size.0,
                    size.1,
                    fps,
                    kbps,
                    Effort::Camera,
                    gpu,
                    // camera.cc converts with BT.601's colours.
                    Colours::Bt601,
                )
                .inspect_err(|error| tracing::warn!(%error, "could not encode the camera"))
                .ok();
            }
            let Some(encoder) = encoder.as_mut() else {
                return;
            };
            if fresh {
                sender.set_engine(encoder.engine());
                tracing::info!(
                    engine = encoder.engine(),
                    width = size.0,
                    height = size.1,
                    filmed_width = filmed.0,
                    filmed_height = filmed.1,
                    network_kbps = network,
                    fps,
                    kbps = target,
                    gpu,
                    busy,
                    "encoding the camera: on the GPU above 720p30, or at 720p30 once x264 kept the processor busy; x264 otherwise, and wherever the GPU can't"
                );
            }
            // x264 shares the bitrate among the frames a second it was told
            // of: a camera filming fewer, as a webcam does in the dark or
            // when its mode can't keep the rate asked, would go out with as
            // much less. The bitrate asked follows the frames that come,
            // and what the uplink carries.
            if let Some(now) = rate.tick(captured) {
                measured = Some(now);
            }
            let kbps = camera_bitrate(target, network, fps, measured);
            if kbps.abs_diff(encoder.bitrate()) * 10 > encoder.bitrate() {
                match encoder.set_bitrate(kbps) {
                    Ok(()) => tracing::info!(
                        measured = measured.map(|fps| format!("{fps:.1}")),
                        network_kbps = network,
                        target_kbps = target,
                        kbps,
                        "the camera's bitrate follows its frame rate and the uplink"
                    ),
                    Err(error) => {
                        tracing::warn!(%error, "could not change the camera's bitrate");
                    }
                }
            }
            let keyframe = sender.take_keyframe_request() || fresh;
            let pts = started.elapsed().as_micros() as u64 * CLOCK / 1_000_000;
            let x264 = encoder.engine() == "x264";
            let encoding = Instant::now();
            let encoded = backcord_discord::timing::time("camera: encode", || {
                encoder.encode_picture(&picture, pts, keyframe)
            });
            if x264 && !busy && load.busy(captured, encoding.elapsed(), fps) {
                busy = true;
                tracing::info!(
                    width = size.0,
                    height = size.1,
                    fps,
                    "x264 takes over half the time between the camera's frames"
                );
            }
            match encoded {
                Ok(Some(frame)) => sender.send(Frame {
                    data: frame.data.to_vec(),
                    codec: SEND_CODEC,
                    timestamp: pts as u32,
                    keyframe: frame.keyframe,
                    captured: Some(captured),
                }),
                Ok(None) => {}
                Err(error) => tracing::warn!(%error, "could not encode the camera"),
            }
        })
    }
}

/// The most kbit/s a camera filming at `quality` goes at, as op 12
/// announces it: what its encoder aims for at that size, 2.5 Mbit/s at
/// 720p and 30 a second, as Discord's client announces its camera.
fn camera_kbps(quality: CameraQuality) -> u32 {
    let (width, height, fps) = quality.size();
    CameraQuality::bitrate(width, height, fps)
}

/// The kbit/s to tell the camera's encoder, told of `fps` frames a second:
/// its `target`, or what the uplink carries (`network`) when that's less,
/// paced for the frames `measured` to come.
fn camera_bitrate(target: u32, network: Option<u32>, fps: u32, measured: Option<f64>) -> u32 {
    let aim = network.map_or(target, |network| network.min(target));
    measured.map_or(aim, |measured| paced_bitrate(aim, fps, measured))
}

/// libwebrtc's bitrate limits for one layer of video
/// (`EncoderInfoSettings::GetDefaultSinglecastBitrateLimits`): the pixels
/// of a resolution, and the least kbit/s it starts at, below which libwebrtc
/// sends a camera smaller.
const START_LIMITS: [(u32, u32); 5] = [
    (320 * 180, 0),
    (480 * 270, 300),
    (640 * 360, 500),
    (960 * 540, 800),
    (1280 * 720, 1500),
];
/// The smallest a camera is sent, as libwebrtc's `kDefaultMinPixelsPerFrame`.
const FEWEST_PIXELS: u32 = 320 * 180;
/// The steps a camera is sent smaller by, as libwebrtc's video adapter
/// alternates 3/4 and 2/3 of the side: 720p, 540p, 360p, 270p, 180p.
const STEPS: [(u32, u32); 5] = [(1, 1), (3, 4), (1, 2), (3, 8), (1, 4)];
/// How long the uplink stays under a size's limit before the camera goes a
/// step smaller, and over the next size's limit, by [`UP_MARGIN`], before
/// it goes a step back up, also the least time between two steps.
const DOWN_AFTER: Duration = Duration::from_secs(2);
const UP_AFTER: Duration = Duration::from_secs(5);
/// The share, in hundredths, of the larger size's limit the uplink carries
/// before the camera goes back up to it, so it doesn't go back and forth.
const UP_MARGIN: u32 = 120;

/// The least kbit/s a camera of `pixels` starts at, as libwebrtc's limits
/// say; above 720p, which they leave out, growing with the pixels as the
/// camera's bitrate does ([`CameraQuality::bitrate`]).
fn start_limit(pixels: u32) -> u32 {
    START_LIMITS
        .iter()
        .find(|&&(most, _)| pixels <= most)
        .map_or_else(
            || (1500.0 * (f64::from(pixels) / f64::from(1280 * 720)).powf(0.75)) as u32,
            |&(_, kbps)| kbps,
        )
}

/// libwebrtc's camera degradation, "maintain framerate": while the uplink
/// carries less than the camera's size starts at, it's sent a step smaller
/// at the same frame rate, which looks sharper than as many pixels starved
/// of bits; back up once the uplink carries the larger size again.
#[derive(Default)]
struct Degrade {
    step: usize,
    /// The step it's heading to, and since when.
    heading: Option<(usize, Instant)>,
    changed: Option<Instant>,
}

impl Degrade {
    /// The size to send a picture filmed at `filmed` at, `now`, while the
    /// uplink carries `network` kbit/s; as filmed while unknown.
    fn size(&mut self, now: Instant, filmed: (u32, u32), network: Option<u32>) -> (u32, u32) {
        let at = |step: usize| {
            let (times, over) = STEPS[step];
            let side = |length: u32| (length * times / over).max(2) & !1;
            (side(filmed.0), side(filmed.1))
        };
        let pixels = |(width, height): (u32, u32)| width * height;
        let Some(network) = network else {
            self.heading = None;
            return at(self.step);
        };
        self.step = self.step.min(STEPS.len() - 1);
        let smaller = self.step + 1 < STEPS.len() && pixels(at(self.step + 1)) >= FEWEST_PIXELS;
        let next = if smaller && network < start_limit(pixels(at(self.step))) {
            Some(self.step + 1)
        } else if self.step > 0
            && u64::from(network) * 100
                >= u64::from(start_limit(pixels(at(self.step - 1)))) * u64::from(UP_MARGIN)
        {
            Some(self.step - 1)
        } else {
            None
        };
        let Some(next) = next else {
            self.heading = None;
            return at(self.step);
        };
        let since = match self.heading {
            Some((heading, since)) if heading == next => since,
            _ => {
                self.heading = Some((next, now));
                now
            }
        };
        let wait = if next > self.step {
            DOWN_AFTER
        } else {
            UP_AFTER
        };
        let settled = self
            .changed
            .is_none_or(|changed| now.duration_since(changed) >= wait);
        if now.duration_since(since) >= wait && settled {
            self.step = next;
            self.heading = None;
            self.changed = Some(now);
        }
        at(self.step)
    }
}

/// How often a camera's pictures really come, measured over two seconds
/// at a time.
#[derive(Default)]
struct FrameRate {
    since: Option<Instant>,
    frames: u32,
}

impl FrameRate {
    const SPAN: Duration = Duration::from_secs(2);

    /// Counts a picture at `now`: the frames a second once a span is over.
    fn tick(&mut self, now: Instant) -> Option<f64> {
        let Some(since) = self.since else {
            self.since = Some(now);
            return None;
        };
        self.frames += 1;
        let span = now.duration_since(since);
        if span < Self::SPAN {
            return None;
        }
        let measured = f64::from(self.frames) / span.as_secs_f64();
        (self.since, self.frames) = (Some(now), 0);
        Some(measured)
    }
}

/// The kbit/s to tell an encoder told of `fps` frames a second, for
/// `target` kbit/s to go out at `measured` frames a second: no less than
/// the target, and no more than four times it.
fn paced_bitrate(target: u32, fps: u32, measured: f64) -> u32 {
    let scale = f64::from(fps) / measured.max(1.0);
    (f64::from(target) * scale.clamp(1.0, 4.0)) as u32
}

/// Everyone else's cameras, by Discord user id: a feed for each who films,
/// and what's been asked of the call for them.
pub(crate) struct Watching {
    feeds: Arc<Mutex<HashMap<u64, Feed>>>,
    /// Told when any of their tiles comes into sight, goes, or changes size.
    pub shown: Arc<Notify>,
    asked: HashMap<u64, (u8, u32)>,
}

impl Watching {
    /// Decodes the call's camera frames on a thread of their own, until the
    /// call ends.
    pub fn start(video: Option<VideoFrames>) -> Self {
        let feeds = Arc::new(Mutex::new(HashMap::new()));
        if let Some(VideoFrames { frames, keyframes }) = video {
            let decoding = feeds.clone();
            if let Err(error) = std::thread::Builder::new()
                .name("backcord-discord-video".into())
                .spawn(move || decode(&frames, &keyframes, &decoding))
            {
                tracing::warn!(%error, "could not start decoding cameras");
            }
        }
        Self {
            feeds,
            shown: Arc::new(Notify::new()),
            asked: HashMap::new(),
        }
    }

    /// Keeps a feed for each of `filming`, and lets go of the others'.
    pub fn film(&self, filming: &[u64]) {
        let mut feeds = lock(&self.feeds);
        feeds.retain(|user, feed| {
            let kept = filming.contains(user);
            if !kept {
                feed.release();
            }
            kept
        });
        for &user in filming {
            feeds
                .entry(user)
                .or_insert_with(|| Feed::watched(self.shown.clone()));
        }
    }

    /// The feed of `user`'s camera, while they film.
    pub fn feed(&self, user: u64) -> Option<Feed> {
        lock(&self.feeds).get(&user).cloned()
    }

    /// Asks the call for each camera in sight at the top quality, and for
    /// none out of sight, when that changed.
    pub fn ask(&mut self, call: &mut Call) {
        let wants = steady(wants(&lock(&self.feeds)), &self.asked, camera_height());
        if wants != self.asked {
            for (user, (quality, pixels)) in &wants {
                if self.asked.get(user) != Some(&(*quality, *pixels)) {
                    tracing::info!(user, quality, pixels, "asking for a camera");
                }
            }
            self.asked.clone_from(&wants);
            call.want_video(wants);
        }
    }
}

/// The quality and pixels asked for each camera in sight: always the top
/// of the ladder, 100 and at least 1920×1080, so the sender films and the
/// server forwards at its best whatever the tile's size, and the picture
/// is never softer than Discord's own client shows it in focus. A larger
/// tile (in physical pixels, at the window's scale, a turned phone's
/// picture counted by its whole tile) asks for its own pixels. Only the
/// receive limit, when set, and Data Saver ask for less.
fn wants(feeds: &HashMap<u64, Feed>) -> HashMap<u64, (u8, u32)> {
    feeds
        .iter()
        .filter_map(|(&user, feed)| {
            let (width, height) = feed.shown_at()?;
            let pixels = (width * height).max(TOP_PIXELS);
            Some((user, limited(TOP_QUALITY, pixels, camera_height())))
        })
        .collect()
}

/// The most lines cameras are asked for at: the receive limit's, or Data
/// Saver's when that's lower; 0 for none.
fn camera_height() -> u32 {
    crate::data_saver::camera_height(crate::voice::receive_limit().height)
}

/// What's asked for each camera, never fewer pixels than were asked for it
/// before while it stays in sight (within the receive limit of `height`
/// lines): a tile shrunk back after it was zoomed doesn't have the sender
/// film smaller again, and change its size, a moment later.
fn steady(
    mut wants: HashMap<u64, (u8, u32)>,
    asked: &HashMap<u64, (u8, u32)>,
    height: u32,
) -> HashMap<u64, (u8, u32)> {
    for (user, want) in &mut wants {
        if let Some(&(_, before)) = asked.get(user) {
            *want = limited(TOP_QUALITY, want.1.max(before), height);
        }
    }
    wants
}

/// `quality` and `pixels` kept within a limit of `height` lines (0 for
/// none): the ladder's highest step no taller, so the sender films no
/// larger than it. The ladder ends at 720 lines: a limit of as many or more
/// asks for its own 16:9 pixels instead.
fn limited(quality: u8, pixels: u32, height: u32) -> (u8, u32) {
    if height == 0 {
        return (quality, pixels);
    }
    if height >= 720 {
        return (quality, pixels.min(height * height * 16 / 9));
    }
    // Each step's pixels are 16:9: its lines are the root of 9/16 of them.
    let lines = |rung: u32| ((f64::from(rung) * 9.0 / 16.0).sqrt()).round() as u32;
    let (top, rung) = LADDER
        .iter()
        .rev()
        .find(|(_, rung)| lines(*rung) <= height)
        .copied()
        .unwrap_or(LADDER[0]);
    (quality.min(top), pixels.min(rung))
}

/// Decodes each camera's frames into its feed, at the size it shows. A
/// camera gets a decoder when its tile is in sight, from a keyframe, which
/// is asked for while it waits, and loses it when the tile goes.
fn decode(
    frames: &Receiver<VideoFrame>,
    keyframes: &KeyframeAsks,
    feeds: &Mutex<HashMap<u64, Feed>>,
) {
    // Each camera's decoder, the feed it writes, the sink writing it, and
    // its place in the memory table.
    type Sink = Box<dyn FnMut(&I420<'_>, Turn, Colours) + Send>;
    let mut decoders: HashMap<u64, (Decoder, Feed, Sink, Held)> = HashMap::new();
    // When each camera's last frame was shown, for the receive limit's
    // rate.
    let mut last_shown: HashMap<u64, Instant> = HashMap::new();
    // The size each camera's frames last came at, logged when it changes.
    let mut sizes: HashMap<u64, (u32, u32)> = HashMap::new();
    let mut pruned = Instant::now();
    // What became of each camera's frames, logged every few seconds:
    // (came, out of sight, waiting for a keyframe, shown, failed).
    let mut counts: HashMap<u64, [u32; 5]> = HashMap::new();
    // The longest one frame took to decode and show, by camera: past a
    // frame's time at 30 a second the queue to this thread fills, and the
    // frames that don't fit are dropped until a keyframe.
    let mut slowest: HashMap<u64, Duration> = HashMap::new();
    let mut reported = Instant::now();
    // Each camera's pacing, and the frames waiting for their time.
    let mut pacing: HashMap<u64, Playout> = HashMap::new();
    let mut waiting: Vec<(Instant, VideoFrame)> = Vec::new();
    // Each camera's last frame shown: its RTP time, and when it was
    // filmed, which its next is stamped from.
    let mut filmed: HashMap<u64, (u32, Instant)> = HashMap::new();
    loop {
        if reported.elapsed() >= REPORT_EVERY {
            reported = Instant::now();
            for (user, [came, hidden, waiting, shown, failed]) in counts.drain() {
                let slowest_ms = slowest.remove(&user).unwrap_or_default().as_millis() as u64;
                if slowest_ms >= SLOW_FRAME_MS {
                    tracing::info!(
                        user,
                        came,
                        shown,
                        slowest_ms,
                        "a camera's frames decode slowly"
                    );
                }
                tracing::debug!(
                    user,
                    came,
                    hidden,
                    waiting,
                    shown,
                    failed,
                    slowest_ms,
                    "a camera's frames over the last 5 s"
                );
            }
        }
        if pruned.elapsed() >= PRUNE {
            pruned = Instant::now();
            let feeds = lock(feeds);
            decoders.retain(|user, (_, shown, _, _)| {
                feeds
                    .get(user)
                    .is_some_and(|feed| feed == shown && feed.shown_at().is_some())
            });
            last_shown.retain(|user, _| decoders.contains_key(user));
            sizes.retain(|user, _| decoders.contains_key(user));
            pacing.retain(|user, _| decoders.contains_key(user));
            filmed.retain(|user, _| decoders.contains_key(user));
        }
        // The next frame whose time has come; until then, more arrive.
        let Some(frame) = take_due(&mut waiting, Instant::now()) else {
            let now = Instant::now();
            let wait = waiting
                .iter()
                .map(|(due, _)| due.saturating_duration_since(now))
                .min()
                .unwrap_or(PRUNE)
                .min(PRUNE);
            match frames.recv_timeout(wait) {
                Ok(frame) => {
                    let due = pacing
                        .entry(frame.user)
                        .or_default()
                        .due(frame.timestamp, frame.whole);
                    waiting.push((due, frame));
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            continue;
        };
        {
            let count = counts.entry(frame.user).or_default();
            count[0] += 1;
            let feed = lock(feeds)
                .get(&frame.user)
                .filter(|feed| feed.shown_at().is_some())
                .cloned();
            let Some(feed) = feed else {
                count[1] += 1;
                decoders.remove(&frame.user);
                continue;
            };
            let current = decoders
                .get(&frame.user)
                .is_some_and(|(decoder, shown, _, _)| {
                    decoder.codec() == frame.codec && *shown == feed
                });
            if !current {
                decoders.remove(&frame.user);
                // A decoder starts from a keyframe.
                if !frame.keyframe {
                    count[2] += 1;
                    keyframes.ask(frame.user);
                    continue;
                }
                let shown = feed.shown_at().unwrap_or_default();
                match Decoder::for_camera(frame.codec, decoders.len(), shown) {
                    Ok(decoder) => {
                        let sink = Box::new(feed.coloured_sink());
                        let held = CAMERA_DECODERS.hold(0);
                        decoders.insert(frame.user, (decoder, feed, sink, held));
                        // Its pictures start over from this keyframe.
                        filmed.remove(&frame.user);
                    }
                    Err(error) => {
                        tracing::warn!(%error, "could not decode a camera");
                        continue;
                    }
                }
            }
            let Some((decoder, stamped, sink, _)) = decoders.get_mut(&frame.user) else {
                continue;
            };
            // A phone films on its side, and says how to turn it.
            let turn = Turn {
                turns: frame.orientation.turns,
                flip: frame.orientation.flip,
            };
            // The graphics card's decoder is open, and starts from one.
            if decoder.wants_keyframe() {
                keyframes.ask(frame.user);
            }
            let bytes = frame.data.len();
            let engine = decoder.engine();
            let started = Instant::now();
            match decoder.decode(&frame.data) {
                Ok(Some(picture)) => {
                    let size = (picture.width, picture.height);
                    let colours = Colours::of_camera(picture.said);
                    if sizes.insert(frame.user, size) != Some(size) {
                        tracing::info!(
                            user = frame.user,
                            width = size.0,
                            height = size.1,
                            shown_at = ?feed_size(feeds, frame.user),
                            decoder = engine,
                            said = ?picture.said,
                            full_range = picture.full_range,
                            shown_in = ?colours,
                            "a camera's frames come at a new size"
                        );
                    }
                    crate::video_in::camera_frame(
                        &frame.user.to_string(),
                        engine,
                        bytes,
                        picture.width,
                        picture.height,
                    );
                    // Each frame is decoded, building on the last, but
                    // one sooner than the limit's rate isn't shown.
                    let fps = crate::voice::receive_limit().fps;
                    let early = fps > 0
                        && last_shown.get(&frame.user).is_some_and(|at| {
                            at.elapsed()
                                < Duration::from_micros(1_000_000 / u64::from(fps)) * 9 / 10
                        });
                    if !early {
                        last_shown.insert(frame.user, Instant::now());
                        count[3] += 1;
                        let stamp = stamp_of(
                            filmed.get(&frame.user).copied(),
                            frame.timestamp,
                            frame.whole,
                        );
                        filmed.insert(frame.user, (frame.timestamp, stamp.filmed));
                        stamped.stamp_next(stamp);
                        sink(&picture.i420(), turn, colours);
                        crate::video_in::camera_shown(&frame.user.to_string());
                    }
                    let took = started.elapsed();
                    let most = slowest.entry(frame.user).or_default();
                    *most = (*most).max(took);
                }
                Ok(None) => {}
                Err(error) => {
                    count[4] += 1;
                    crate::video_in::camera_failed(&frame.user.to_string());
                    keyframes.ask(frame.user);
                    // One that took over from the graphics card goes on
                    // from that keyframe.
                    if !decoder.waits_for_keyframe() {
                        tracing::debug!(%error, "dropped a camera's decoder");
                        decoders.remove(&frame.user);
                    }
                }
            }
        }
    }
}

/// The longest a camera's picture waits to be shown evenly.
const MOST_PACING: Duration = Duration::from_millis(80);
/// How far back pacing looks at how unevenly a camera's frames came.
const PACING_WINDOW: Duration = Duration::from_secs(2);
/// A camera's frames waiting past this many are decoded at once: decoding
/// fell behind their pace.
const MOST_WAITING: usize = 16;

/// Shows a camera's pictures at the pace they were filmed, as libwebrtc's
/// timed rendering does, rather than the moment each is whole: the network
/// bunches packets, so frames came 10 ms apart, then 60, and movement
/// looked jerky. Each is shown its RTP time after the earliest any came
/// lately, plus the delay that covered 95 in 100 of them over the last two
/// seconds, at most [`MOST_PACING`]. A steady connection waits for nothing.
#[derive(Default)]
struct Playout {
    /// When the first frame since starting over was whole.
    origin: Option<Instant>,
    /// The last RTP time, and it in ticks since the first, past wrapping.
    last: Option<(u32, i64)>,
    /// Lately: when each frame was whole, and how much later than its RTP
    /// time says, in ms from the first.
    lateness: VecDeque<(Instant, f64)>,
    /// The delay now, in ms: it rises at once and falls a ms a frame.
    delay: f64,
    last_due: Option<Instant>,
    /// The lateness above the earliest, worked out for each frame in this
    /// one list rather than a new one.
    spread: Vec<f64>,
}

impl Playout {
    /// When a frame of RTP time `timestamp`, whole `whole`, is shown: never
    /// before an earlier one, nor more than [`MOST_PACING`] after it came.
    fn due(&mut self, timestamp: u32, whole: Instant) -> Instant {
        let extended = self.last.map_or(0, |(was, at)| {
            at + i64::from(timestamp.wrapping_sub(was) as i32)
        });
        // A jump in RTP time, or a pause: start over from this frame.
        let restart = self.origin.is_none()
            || self
                .last
                .is_some_and(|(_, at)| (extended - at).abs() > 3 * CLOCK as i64)
            || self.lateness.back().is_some_and(|&(at, _)| {
                whole.saturating_duration_since(at) > Duration::from_secs(1)
            });
        if restart {
            // Those before it may still wait: decoded after it, they would
            // spoil the pictures that follow.
            let due = self.last_due.map_or(whole, |last| last.max(whole));
            *self = Self {
                origin: Some(whole),
                last: Some((timestamp, 0)),
                last_due: Some(due),
                ..Self::default()
            };
            self.lateness.push_back((whole, 0.0));
            return due;
        }
        self.last = Some((timestamp, extended));
        let origin = self.origin.unwrap_or(whole);
        let filmed = extended as f64 * 1000.0 / CLOCK as f64;
        let came = whole.saturating_duration_since(origin).as_secs_f64() * 1000.0;
        self.lateness.push_back((whole, came - filmed));
        while self
            .lateness
            .front()
            .is_some_and(|&(at, _)| whole.saturating_duration_since(at) > PACING_WINDOW)
        {
            self.lateness.pop_front();
        }
        let earliest = self
            .lateness
            .iter()
            .map(|&(_, late)| late)
            .fold(f64::INFINITY, f64::min);
        // The 95th percentile, picked rather than sorted for, in a list
        // kept between frames.
        let spread = &mut self.spread;
        spread.clear();
        spread.extend(self.lateness.iter().map(|&(_, late)| late - earliest));
        let at = (spread.len() - 1) * 95 / 100;
        let (_, late, _) = spread.select_nth_unstable_by(at, f64::total_cmp);
        let target = (*late).min(MOST_PACING.as_secs_f64() * 1000.0);
        self.delay = if target > self.delay {
            target
        } else {
            (self.delay - 1.0).max(target)
        };
        let at = (filmed + earliest + self.delay).max(0.0);
        let mut due = (origin + Duration::from_secs_f64(at / 1000.0)).min(whole + MOST_PACING);
        if let Some(last) = self.last_due {
            due = due.max(last);
        }
        self.last_due = Some(due);
        due
    }
}

/// The frame to decode now: the earliest due once its time has come, or
/// at once while too many of its camera's wait. Frames due together go in the order they
/// came.
fn take_due(waiting: &mut Vec<(Instant, VideoFrame)>, now: Instant) -> Option<VideoFrame> {
    let (at, (due, next)) = waiting
        .iter()
        .enumerate()
        .min_by_key(|(_, (due, _))| *due)?;
    let behind = || {
        let own = waiting.iter().filter(|(_, frame)| frame.user == next.user);
        own.count() > MOST_WAITING
    };
    (*due <= now || behind()).then(|| waiting.remove(at).1)
}

/// When a camera's frame of RTP time `timestamp`, whole at `whole`, was
/// filmed, from the frame shown before it (its RTP time, and when it was
/// filmed): that much later by RTP time. The first after a new decoder, or
/// past a jump of more than a second, starts over from when it was whole.
fn stamp_of(last: Option<(u32, Instant)>, timestamp: u32, whole: Instant) -> Stamp {
    let restart = Stamp {
        filmed: whole,
        restart: true,
    };
    let Some((was, at)) = last else {
        return restart;
    };
    let ticks = i64::from(timestamp.wrapping_sub(was) as i32);
    if ticks.unsigned_abs() > CLOCK {
        return restart;
    }
    let apart = Duration::from_micros(ticks.unsigned_abs() * 1_000_000 / CLOCK);
    let filmed = if ticks >= 0 {
        at + apart
    } else {
        at.checked_sub(apart).unwrap_or(at)
    };
    Stamp {
        filmed,
        restart: false,
    }
}

/// The size `user`'s tile shows at, for the log.
fn feed_size(feeds: &Mutex<HashMap<u64, Feed>>, user: u64) -> Option<(u32, u32)> {
    lock(feeds).get(&user).and_then(Feed::shown_at)
}

/// How often what became of the cameras' frames is logged.
const REPORT_EVERY: Duration = Duration::from_secs(5);
/// A frame that took this long to decode and show, a frame's time at 30 a
/// second, is logged.
const SLOW_FRAME_MS: u64 = 33;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A camera unplugged says nothing: its pictures stop. A slow one's
    /// come late, and count.
    #[test]
    fn a_camera_giving_no_pictures_is_gone() {
        let at = Duration::from_millis;
        assert!(!stalled(at(1000), at(1000)));
        assert!(!stalled(at(1000), at(3000)), "a slow one");
        assert!(stalled(at(1000), at(6000)));
        assert!(!stalled(at(2000), at(1000)), "one just come");
    }

    /// A camera's film, `width` by `height`: a keyframe and the picture
    /// after it.
    fn film(width: u32, height: u32) -> [Vec<u8>; 2] {
        let luma = vec![120u8; (width * height) as usize];
        let chroma = vec![128u8; (width * height / 4) as usize];
        let picture = I420 {
            width,
            height,
            y: &luma,
            u: &chroma,
            v: &chroma,
            strides: [width, width / 2, width / 2],
        };
        let mut encoder = Encoder::new(
            SEND_CODEC,
            width,
            height,
            30,
            500,
            Effort::Camera,
            false,
            Colours::Bt601,
        )
        .unwrap();
        [0, 1].map(|number| {
            let encoded = encoder.encode_picture(&picture, number * CLOCK / 30, number == 0);
            let frame = encoded.unwrap().expect("each picture comes out at once");
            assert_eq!(frame.keyframe, number == 0);
            frame.data.to_vec()
        })
    }

    /// Someone's camera off and on again, a hundred times, each at another
    /// size than the last and with a late frame of the last still coming:
    /// every tile gets its own camera's picture, and never the one before's.
    /// The memory table counts the decoder while there's one, and none once
    /// the call is over.
    #[test]
    fn a_camera_off_and_on_a_hundred_times_leaves_no_old_picture() {
        const USER: u64 = 990_017;
        let (frames, received) = std::sync::mpsc::sync_channel(8);
        let watching = Watching::start(Some(VideoFrames {
            frames: received,
            keyframes: KeyframeAsks::default(),
        }));
        let decoders = || CAMERA_DECODERS.row("Call", "Decoders").count;
        let started = Instant::now();
        let send = |data: &[u8], keyframe: bool| {
            let whole = Instant::now();
            let frame = VideoFrame {
                user: USER,
                codec: SEND_CODEC,
                data: data.to_vec(),
                keyframe,
                orientation: Default::default(),
                timestamp: ((whole - started).as_micros() as u64 * CLOCK / 1_000_000) as u32,
                whole,
                held: None,
            };
            frames.send(frame).expect("the decoding thread");
        };
        let sizes = [(128, 128), (128, 64)];
        let films = sizes.map(|(width, height)| film(width, height));
        for round in 0..100 {
            let (new, old) = (round % 2, (round + 1) % 2);
            watching.film(&[USER]);
            let feed = watching.feed(USER).expect("a feed while they film");
            feed.show_at(Some((128, 128)));
            // The last camera's, late.
            send(&films[old][1], false);
            send(&films[new][0], true);
            send(&films[new][1], false);
            let (width, height) = sizes[new];
            let its_own = feed.size_for(width, height);
            let asked = Instant::now();
            loop {
                if let Some(shown) = feed.take(|buffer| buffer.size()) {
                    assert_eq!(Some(shown), its_own, "round {round}");
                    assert!(decoders() >= Some(1), "round {round}");
                    break;
                }
                assert!(
                    asked.elapsed() < Duration::from_secs(20),
                    "no picture in round {round}"
                );
                std::thread::sleep(Duration::from_millis(1));
            }
            watching.film(&[]);
            assert!(watching.feed(USER).is_none());
        }
        drop(frames);
        let over = Instant::now();
        while decoders() != Some(0) {
            assert!(over.elapsed() < Duration::from_secs(20), "a decoder left");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// A sender whose clock starts over while a late frame of its old one
    /// still waits: the new one's first is decoded after it.
    #[test]
    fn a_clock_started_over_keeps_the_frames_in_order() {
        let start = Instant::now();
        let mut playout = Playout::default();
        let (mut whole, mut last) = (start, start);
        // The network bunches them, so the last, on time, waits for its turn.
        for frame in 0..30u32 {
            let late = Duration::from_millis([30, 15, 0][frame as usize % 3]);
            whole = start + Duration::from_micros(u64::from(frame) * 33_333) + late;
            last = playout.due(frame * 3000, whole);
        }
        let now = whole + Duration::from_millis(5);
        assert!(last > now, "it still waits");
        assert_eq!(playout.due(900_000_000, now), last);
        // Nothing waits after a pause.
        let later = now + Duration::from_secs(5);
        assert_eq!(playout.due(900_450_000, later), later);
    }

    /// Frames filmed 33 ms apart that the network bunched, coming up to
    /// 30 ms late, are shown evenly again after the first second, and
    /// never before they came.
    #[test]
    fn a_cameras_bunched_frames_are_shown_evenly() {
        let start = Instant::now();
        let mut playout = Playout::default();
        let mut dues = vec![];
        for frame in 0..90u32 {
            let filmed = Duration::from_micros(u64::from(frame) * 33_333);
            // Every third frame waited for the two after it.
            let late = Duration::from_millis([30, 15, 0][frame as usize % 3]);
            let whole = start + filmed + late;
            let due = playout.due(frame * 3000, whole);
            assert!(due >= whole, "frame {frame} shown before it came");
            assert!(due <= whole + MOST_PACING);
            dues.push(due);
        }
        for pair in dues[30..].windows(2) {
            let apart = pair[1] - pair[0];
            assert!(
                apart.abs_diff(Duration::from_micros(33_333)) <= Duration::from_millis(2),
                "{apart:?} apart"
            );
        }
    }

    /// On a steady connection nothing waits, and after a pause the pace
    /// starts over from the frame that came.
    #[test]
    fn a_cameras_frames_are_stamped_by_their_rtp_time() {
        let whole = Instant::now();
        let first = stamp_of(None, 1000, whole);
        assert!(first.restart, "a decoder's first frame starts over");
        // 50 ms later by RTP time (90 kHz), whenever it came.
        let next = stamp_of(
            Some((1000, whole)),
            1000 + 4500,
            whole + Duration::from_millis(5),
        );
        assert!(!next.restart);
        assert_eq!(next.filmed, whole + Duration::from_millis(50));
        // Across the RTP time's wrap.
        let wrapped = stamp_of(Some((u32::MAX - 899, whole)), 2700, whole);
        assert_eq!(wrapped.filmed, whole + Duration::from_millis(40));
        // A jump of more than a second starts over.
        let jumped = stamp_of(Some((0, whole)), 2 * CLOCK as u32, whole);
        assert!(jumped.restart);
    }

    #[test]
    fn a_steady_camera_waits_for_nothing_and_a_pause_starts_over() {
        let start = Instant::now();
        let mut playout = Playout::default();
        for frame in 0..30u32 {
            let whole = start + Duration::from_micros(u64::from(frame) * 33_333);
            let due = playout.due(frame * 3000, whole);
            assert!(due - whole < Duration::from_millis(1), "{:?}", due - whole);
        }
        let back = start + Duration::from_secs(5);
        assert_eq!(playout.due(30 * 3000 + 20 * 90_000, back), back);
    }

    /// However late frames come, none waits past the most, and frames due
    /// at once go in the order they came.
    #[test]
    fn pacing_waits_no_longer_than_the_most() {
        let start = Instant::now();
        let mut playout = Playout::default();
        let mut whole = start;
        for frame in 0..60u32 {
            let filmed = Duration::from_micros(u64::from(frame) * 33_333);
            // Every tenth stalls, and those behind it come with it.
            let late = Duration::from_millis(if frame % 10 == 9 { 400 } else { 0 });
            whole = whole.max(start + filmed + late);
            let due = playout.due(frame * 3000, whole);
            assert!(due <= whole + MOST_PACING, "frame {frame}");
        }
        let frame = |user| VideoFrame {
            user,
            codec: backcord_discord::rtp::Codec::H264,
            data: vec![],
            keyframe: false,
            orientation: Default::default(),
            timestamp: 0,
            whole: start,
            held: None,
        };
        let mut waiting = vec![
            (start, frame(1)),
            (start, frame(2)),
            (start + MOST_PACING, frame(3)),
        ];
        assert_eq!(
            take_due(&mut waiting, start).map(|frame| frame.user),
            Some(1)
        );
        assert_eq!(
            take_due(&mut waiting, start).map(|frame| frame.user),
            Some(2)
        );
        assert!(take_due(&mut waiting, start).is_none(), "not yet");
    }
    use crate::voice::Resolution;

    /// Seconds of an uplink carrying `kbps`, a picture a tenth of a second,
    /// from `at`: the size sent at the end.
    fn carry(
        degrade: &mut Degrade,
        at: &mut Instant,
        seconds: u64,
        kbps: Option<u32>,
    ) -> (u32, u32) {
        let mut size = (0, 0);
        for _ in 0..seconds * 10 {
            *at += Duration::from_millis(100);
            size = degrade.size(*at, (1280, 720), kbps);
        }
        size
    }

    #[test]
    fn the_camera_goes_smaller_while_the_uplink_cant_carry_it_as_libwebrtc_does() {
        let mut degrade = Degrade::default();
        let mut at = Instant::now();
        assert_eq!(
            carry(&mut degrade, &mut at, 10, None),
            (1280, 720),
            "unknown"
        );
        assert_eq!(carry(&mut degrade, &mut at, 10, Some(2500)), (1280, 720));
        // Under 720p's 1.5 Mbit/s: a moment of it changes nothing...
        assert_eq!(carry(&mut degrade, &mut at, 1, Some(1200)), (1280, 720));
        assert_eq!(carry(&mut degrade, &mut at, 1, Some(2000)), (1280, 720));
        // ...two seconds of it, 540p, whose 800 kbit/s it carries.
        assert_eq!(carry(&mut degrade, &mut at, 3, Some(1200)), (960, 540));
        assert_eq!(carry(&mut degrade, &mut at, 10, Some(1200)), (960, 540));
        // A collapse: a step each two seconds, down to 180p and no lower.
        assert_eq!(carry(&mut degrade, &mut at, 3, Some(200)), (640, 360));
        assert_eq!(carry(&mut degrade, &mut at, 2, Some(200)), (480, 270));
        assert_eq!(carry(&mut degrade, &mut at, 2, Some(200)), (320, 180));
        assert_eq!(carry(&mut degrade, &mut at, 10, Some(100)), (320, 180));
        // Back up only past a fifth over the larger size's limit, a step
        // each five seconds.
        assert_eq!(carry(&mut degrade, &mut at, 10, Some(320)), (320, 180));
        assert_eq!(carry(&mut degrade, &mut at, 4, Some(1000)), (320, 180));
        assert_eq!(carry(&mut degrade, &mut at, 2, Some(1000)), (480, 270));
        assert_eq!(carry(&mut degrade, &mut at, 5, Some(1000)), (640, 360));
        assert_eq!(
            carry(&mut degrade, &mut at, 10, Some(1000)),
            (960, 540),
            "1.8 Mbit/s not carried"
        );
        assert_eq!(carry(&mut degrade, &mut at, 6, Some(1800)), (1280, 720));
        assert_eq!(carry(&mut degrade, &mut at, 10, Some(1800)), (1280, 720));
    }

    #[test]
    fn libwebrtcs_limits_and_beyond() {
        assert_eq!(start_limit(1280 * 720), 1500);
        assert_eq!(start_limit(640 * 360), 500);
        assert_eq!(start_limit(320 * 180), 0);
        assert!(
            (2700..2800).contains(&start_limit(1920 * 1080)),
            "{}",
            start_limit(1920 * 1080)
        );
    }

    #[test]
    fn the_camera_goes_at_discords_bitrate_and_follows_its_frames() {
        let quality = CameraQuality::default();
        assert_eq!(quality.size(), (1280, 720, 30));
        assert_eq!(camera_kbps(quality), 2500);
        let hd = CameraQuality {
            resolution: Resolution::P1080,
            fps: 30,
        };
        assert!(camera_kbps(hd) > camera_kbps(quality));
        // Filming as fast as told: the bitrate as it is.
        assert_eq!(paced_bitrate(2500, 30, 30.0), 2500);
        assert_eq!(paced_bitrate(2500, 30, 31.0), 2500);
        // Half the frames: twice the bits each, for the same 2.5 Mbit/s.
        assert_eq!(paced_bitrate(2500, 30, 15.0), 5000);
        // A camera told 60 filming 30.
        assert_eq!(paced_bitrate(2500, 60, 30.0), 5000);
        assert_eq!(paced_bitrate(2500, 30, 0.0), 10_000, "at most four times");
    }

    #[test]
    fn the_camera_goes_no_faster_than_the_uplink_carries() {
        // Before a report or a measure: its own bitrate.
        assert_eq!(camera_bitrate(2500, None, 30, None), 2500);
        // The uplink carries less: that, paced for the frames that come.
        assert_eq!(camera_bitrate(2500, Some(1800), 30, None), 1800);
        assert_eq!(camera_bitrate(2500, Some(1800), 30, Some(15.0)), 3600);
        // It carries more: no more than the camera's own.
        assert_eq!(camera_bitrate(2500, Some(9000), 30, Some(30.0)), 2500);
        assert_eq!(camera_bitrate(2500, Some(9000), 30, Some(15.0)), 5000);
    }

    #[test]
    fn a_cameras_frame_rate_is_measured_over_two_seconds() {
        let mut rate = FrameRate::default();
        let start = Instant::now();
        assert_eq!(rate.tick(start), None);
        let mut measured = None;
        for frame in 1..=30 {
            // 15 a second.
            measured = measured.or(rate.tick(start + Duration::from_millis(frame * 1000 / 15)));
        }
        let measured = measured.expect("measured after two seconds");
        assert!((measured - 15.0).abs() < 0.5, "{measured}");
    }

    #[test]
    fn a_receive_limit_asks_for_no_taller_a_step() {
        // No limit leaves it as it was.
        assert_eq!(limited(100, 1280 * 720, 0), (100, 1280 * 720));
        // 720p and over keep the top step.
        assert_eq!(limited(100, 1280 * 720, 1080), (100, 1280 * 720));
        assert_eq!(limited(100, 1280 * 720, 720), (100, 1280 * 720));
        // Past the ladder's top, the limit's own size.
        assert_eq!(limited(100, 1920 * 1080, 1080), (100, 1920 * 1080));
        assert_eq!(limited(100, 3840 * 2160, 1440), (100, 2560 * 1440));
        assert_eq!(limited(100, 1920 * 1080, 720), (100, 1280 * 720));
        // 480p: 896x504 is taller, so 672x378.
        assert_eq!(limited(100, 1280 * 720, 480), (80, 672 * 378));
        assert_eq!(limited(100, 1280 * 720, 360), (70, 640 * 360));
        // A lower step asked for already stays.
        assert_eq!(limited(50, 416 * 234, 360), (50, 416 * 234));
    }

    /// Every camera in sight is asked for at the top, 100 and at least
    /// 1920×1080, however small its tile and however many film; one out of
    /// sight not at all.
    #[test]
    fn every_camera_in_sight_is_asked_for_at_the_top() {
        let small = Feed::new();
        small.show_at(Some((240, 135)));
        let large = Feed::new();
        large.show_at(Some((2560, 1440)));
        large.show_large(true);
        let hidden = Feed::new();
        let mut feeds = HashMap::from([(1, small), (2, large), (3, hidden)]);
        for user in 4..10 {
            let feed = Feed::new();
            feed.show_at(Some((420, 236)));
            feeds.insert(user, feed);
        }
        let wants = wants(&feeds);
        assert_eq!(wants[&1], (100, 1920 * 1080), "a small tile");
        assert_eq!(wants[&2], (100, 2560 * 1440), "a tile larger than 1080p");
        assert!(!wants.contains_key(&3), "out of sight");
        for user in 4..10 {
            assert_eq!(wants[&user], (100, 1920 * 1080), "nine cameras");
        }
    }

    /// A camera's tile zoomed past 1080p and back is still asked for at
    /// the larger size while in sight, so the sender doesn't change its
    /// size again; out of sight and back, from the floor; within a receive
    /// limit, no more than it.
    #[test]
    fn a_camera_asked_for_more_isnt_asked_for_less_while_in_sight() {
        let zoomed = HashMap::from([(1, (100, 3440 * 1440))]);
        let small = HashMap::from([(1, (100, 1920 * 1080))]);
        let asked = steady(zoomed.clone(), &HashMap::new(), 0);
        assert_eq!(asked, zoomed);
        assert_eq!(steady(small.clone(), &asked, 0), zoomed, "shrunk back");
        assert_eq!(
            steady(small.clone(), &HashMap::new(), 0),
            small,
            "out of sight and back"
        );
        let limit = steady(small, &asked, 720);
        assert_eq!(
            limit,
            HashMap::from([(1, (100, 1280 * 720))]),
            "within a limit"
        );
    }

    /// A phone's camera, turned upright in its tile, is asked for by the
    /// whole tile in physical pixels, as a camera filming the right way up.
    #[test]
    fn a_turned_camera_is_asked_for_by_its_tile() {
        let feed = Feed::new();
        // A 400 by 225 point tile at a scale of 1.5.
        feed.show_at(Some((600, 338)));
        let mut sink = feed.turning_sink();
        // 8 by 4, sent on its side: upright it's 4 by 8.
        let (y, u, v) = ([128u8; 32], [128u8; 8], [128u8; 8]);
        let picture = I420 {
            width: 8,
            height: 4,
            y: &y,
            u: &u,
            v: &v,
            strides: [8, 4, 4],
        };
        sink(
            &picture,
            Turn {
                turns: 1,
                flip: false,
            },
        );
        // Grown to the tile, as Discord draws it.
        assert_eq!(
            feed.take(|buffer| buffer.size()),
            Some((169, 338)),
            "upright"
        );
        assert_eq!(
            feed.size_for(720, 1280),
            Some((190, 338)),
            "fits the tile's height"
        );
        let feeds = HashMap::from([(7, feed)]);
        assert_eq!(
            wants(&feeds)[&7],
            (100, 1920 * 1080),
            "at the top, the tile being smaller"
        );
    }
}
