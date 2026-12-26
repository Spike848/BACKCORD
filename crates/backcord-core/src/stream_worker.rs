//! Go Live runs in a worker process, `backcord --stream-worker`, so screen
//! capture, video codecs and stream connections take memory only while
//! sharing or watching: the process exits when that stops and the memory
//! goes with it. Each worker shares this account's screen or shows one
//! other person's stream.
//!
//! BACKCORD starts the worker with one [`Job`] as a JSON line on its standard
//! input, and reads [`Report`]s back from its standard output. Once Discord
//! has started the stream, a [`Control::Send`] line hands the worker the
//! stream's server, and it sends the video there; a [`Control::Switch`] line
//! shares another screen, window or camera on the same stream. A `stop` line, or
//! closing its input, ends the job. Frames go to the UI through [`crate::frames`].

use std::{
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, Command, ExitStatus, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc as channel,
    },
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, bail};
use backcord_discord::{
    congestion,
    rtp::Codec,
    stream::StreamServer,
    stream_connection::{self, Link, StreamReceiver, StreamSender},
};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use livekit::webrtc::{
    native::yuv_helper,
    video_frame::{I420Buffer, VideoBuffer},
};

use crate::{
    decode::Decoder,
    encode::{self, Colours, Effort, Encoder},
    frames::{Frames, Writer},
    stream_audio, stream_media,
    voice::{Resolution, StreamQuality, StreamStats},
};

/// The argument that starts BACKCORD as a stream worker.
pub const ARGUMENT: &str = "--stream-worker";

/// Set for a worker whose UI wants to be woken for each frame: it then says
/// so on its reports' line ([`crate::frames::FRAME_LINE`]).
const FRAME_LINES: &str = "BACKCORD_FRAME_LINES";

/// How often a shared video file's thread hands its sound over while it
/// waits for the next picture: a frame of the stream's sound.
const SOUND_STEP: Duration = Duration::from_millis(20);
/// The most of a shared file's sound read before its time: more than files
/// put it ahead of its pictures by, 12 MB of it.
const SOUND_AHEAD: Duration = Duration::from_secs(30);

/// The largest frame shared at 1080p. Discord's own client trials 1080p at
/// 30 fps for accounts without Nitro, up to 5 Mbit/s (its "frontier tuning"
/// experiment); larger screens are scaled down to it.
pub const SHARE_WIDTH: u32 = 1920;
pub const SHARE_HEIGHT: u32 = 1080;
/// The largest preview of the shared screen the UI shows.
/// BACKCORD's own view of what's shared is drawn this often at most: every
/// frame of a 60 fps stream would take time from encoding it.
const PREVIEW_EVERY: Duration = Duration::from_millis(33);
pub const PREVIEW_WIDTH: u32 = 1280;
pub const PREVIEW_HEIGHT: u32 = 720;
/// The largest picture shown of a video file; larger ones are scaled down
/// to it.
pub const WATCH_WIDTH: u32 = 1920;
pub const WATCH_HEIGHT: u32 = 1080;
/// The largest picture shown of someone else's stream: 4K, so a stream of
/// 1440p, an ultrawide screen or a Nitro stream at the source's size shows
/// at its own size, as in Discord's client, rather than scaled down to
/// 1080p and back up to the window.
pub const STREAM_WIDTH: u32 = 3840;
pub const STREAM_HEIGHT: u32 = 2160;
/// The largest preview Discord shows of a stream, and how often its client
/// sends a new one.
const THUMBNAIL_WIDTH: u32 = 512;
const THUMBNAIL_HEIGHT: u32 = 288;
const THUMBNAIL_EVERY: Duration = Duration::from_secs(5 * 60);
/// How long a shared stream whose connection ended waits for a server
/// Discord moved it to.
const MOVE_GRACE: Duration = Duration::from_secs(5);
/// How often a shared screen reports how it goes out, for the call's details.
const SENDING_EVERY: Duration = Duration::from_secs(1);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Job {
    /// Captures `source`, writing frames that fit `width` by `height` to the
    /// frames file at `frames`.
    Share {
        source: Source,
        frames: PathBuf,
        width: u32,
        height: u32,
        fps: u32,
        /// How hard the encoder works on each frame.
        #[serde(default)]
        effort: Effort,
        /// Encoding on the GPU's encoder, where it has one.
        #[serde(default)]
        hardware: bool,
        /// The pointer drawn into a screen's or window's frames.
        #[serde(default = "cursor_shown")]
        cursor: bool,
        /// Where BACKCORD's players write their sound for the stream; see
        /// [`crate::stream_media`].
        #[serde(default)]
        media: Option<PathBuf>,
        /// The seconds kept for a clip, 0 for none; see [`crate::clips`].
        #[serde(default)]
        clips: u32,
        /// The sound it takes; as this process has it when not said.
        #[serde(default)]
        sound: Option<SharedSound>,
        /// Stream Bitrate's cap, in Mbit/s; none for Discord's client's own.
        #[serde(default)]
        bitrate: Option<u32>,
        /// A video file's pictures decode on the graphics card, where it can.
        #[serde(default)]
        decodes: bool,
    },
    /// Receives and decodes the stream at `server`, writing pictures that
    /// fit `width` by `height` to the frames file at `frames`.
    Watch {
        server: StreamServer,
        frames: PathBuf,
        width: u32,
        height: u32,
        /// Where the stream's sound plays: the call's speakers, or the
        /// default output.
        #[serde(default)]
        speakers: Option<String>,
        /// How loud its sound plays; see [`crate::volume`]. Being muted or
        /// deafened in the call doesn't silence it.
        #[serde(default = "as_it_comes")]
        volume: f32,
        /// The seconds kept for a clip, 0 for none; see [`crate::clips`].
        #[serde(default)]
        clips: u32,
        /// Decoding on the graphics card, where it can.
        #[serde(default)]
        hardware: bool,
    },
    /// Plays the video file at `file`, which may still be downloading,
    /// writing pictures that fit `width` by `height` to the frames file at
    /// `frames`; see [`crate::video_player`].
    Play {
        file: PathBuf,
        /// Its size, when known before it's downloaded.
        size: Option<u64>,
        frames: PathBuf,
        width: u32,
        height: u32,
        speakers: Option<String>,
        volume: f32,
        /// Where its sound goes to a screen BACKCORD shares, while it does.
        #[serde(default)]
        media: Option<PathBuf>,
        /// Its pictures decode on the graphics card, where it can.
        #[serde(default)]
        hardware: bool,
    },
    /// Takes a picture of each screen in `screens`, by the ids [`shareable`]
    /// listed them with, scaled down to fit `width` by `height`, for the
    /// share menu to show. Each comes as a [`Report::Screen`].
    Glance {
        screens: Vec<u64>,
        /// Windows to take a picture of too, after the screens.
        #[serde(default)]
        windows: Vec<u64>,
        width: u32,
        height: u32,
        /// Again and again until it's stopped, those that changed alone.
        #[serde(default)]
        live: bool,
    },
    /// Checks that the graphics card decodes as the processor does, in a
    /// process of its own, as a broken driver takes it down. It ends without
    /// an error when it does.
    Prove,
}

impl Job {
    /// What its reports say when its worker stops before saying why.
    fn unexpected(&self) -> &'static str {
        match self {
            Self::Play { .. } => "The video stopped unexpectedly.",
            _ => "Screen sharing stopped unexpectedly.",
        }
    }

    /// What the job is, for the log.
    fn kind(&self) -> &'static str {
        match self {
            Self::Share { .. } => "share",
            Self::Watch { .. } => "watch",
            Self::Play { .. } => "play",
            Self::Glance { .. } => "glance",
            Self::Prove => "prove",
        }
    }

    /// The size its pictures fit in.
    fn bounds(&self) -> (u32, u32) {
        match *self {
            Self::Share { width, height, .. }
            | Self::Watch { width, height, .. }
            | Self::Play { width, height, .. }
            | Self::Glance { width, height, .. } => (width, height),
            Self::Prove => (0, 0),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// A screen or window the person picks in the system's dialog, or what
    /// they picked from [`shareable`] where there's none.
    Screen,
    /// A screen by the id [`shareable`] listed it with.
    Display(u64),
    /// A window by the id [`shareable`] listed it with.
    Window(u64),
    /// A camera by its id in [`crate::camera::list`], such as OBS's virtual
    /// camera.
    Camera(String),
    /// Moving colour bars, for testing without a screen to capture.
    TestPattern,
    /// A still black picture, the smallest the encoder takes, once a second
    /// and without sound: BadgeFarmer's stream for the Streaming badge,
    /// which costs next to nothing to capture, encode and send.
    Blank,
    /// A video file, played over and over at its own pace, with its sound
    /// alone as the stream's.
    File(PathBuf),
}

/// Whether the system's dialog, the screen sharing portal, picks the screen or
/// window to share, rather than BACKCORD listing them: in a Wayland session.
/// libwebrtc captures through the portal only there, and through X11 in any
/// other Linux session, as it decides by the same variables; its X11
/// capturers list what there is, as Windows' do. XFCE, for one, has no
/// screen sharing portal on X11.
pub fn portal_picks() -> bool {
    cfg!(target_os = "linux")
        && wayland_session(
            std::env::var("XDG_SESSION_TYPE").ok().as_deref(),
            std::env::var_os("WAYLAND_DISPLAY").is_some(),
        )
}

/// Whether a session of this `kind`, in `XDG_SESSION_TYPE`, with a Wayland
/// display named or not, is one libwebrtc captures through the portal in.
fn wayland_session(kind: Option<&str>, wayland_display: bool) -> bool {
    kind.is_some_and(|kind| kind.starts_with("wayland")) && wayland_display
}

/// The sound a shared stream takes, as chosen in the window: the worker,
/// another process, has no settings of its own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedSound {
    /// Whether it carries sound at all.
    pub on: bool,
    /// The one application a screen's sound comes from; every one's if none.
    #[serde(default)]
    pub app: Option<String>,
}

impl SharedSound {
    /// What's chosen in this process now.
    fn chosen() -> Self {
        Self {
            on: crate::volume::share_stream_sound(),
            app: crate::volume::stream_app(),
        }
    }

    /// Makes it this process's choice.
    fn apply(self) {
        crate::volume::set_share_stream_sound(self.on);
        if crate::volume::stream_app() != self.app {
            crate::volume::set_stream_app(self.app);
        }
    }
}

/// A screen, window or camera [`shareable`] lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shareable {
    pub source: Source,
    pub title: String,
}

/// What BACKCORD can share: the screens, then the windows, unless
/// [`portal_picks`], then the cameras. On Windows, BACKCORD's own windows
/// aren't among them, nor its console's.
pub fn shareable() -> Vec<Shareable> {
    let mut listed = screens_and_windows();
    listed.extend(crate::camera::list().into_iter().map(|device| Shareable {
        source: Source::Camera(device.id),
        title: device.name,
    }));
    listed
}

fn screens_and_windows() -> Vec<Shareable> {
    if portal_picks() {
        return Vec::new();
    }
    use livekit::webrtc::desktop_capturer::DesktopCaptureSourceType;
    let screens = sources(DesktopCaptureSourceType::Screen);
    let count = screens.len();
    let screens = screens
        .into_iter()
        .enumerate()
        .map(|(index, screen)| Shareable {
            source: Source::Display(screen.id()),
            title: if count == 1 {
                "Entire screen".to_owned()
            } else {
                format!("Screen {}", index + 1)
            },
        });
    // The console belongs to its host, so libwebrtc lists it as another
    // application's window.
    #[cfg(windows)]
    // SAFETY: no arguments; it only reads this process's console.
    let console = unsafe { windows::Win32::System::Console::GetConsoleWindow() }.0 as u64;
    #[cfg(not(windows))]
    let console = 0;
    let windows = sources(DesktopCaptureSourceType::Window)
        .into_iter()
        .filter_map(|window| {
            let title = window.title();
            (!title.trim().is_empty() && window.id() != console).then(|| Shareable {
                source: Source::Window(window.id()),
                title,
            })
        });
    screens.chain(windows).collect()
}

fn sources(
    kind: livekit::webrtc::desktop_capturer::DesktopCaptureSourceType,
) -> Vec<livekit::webrtc::desktop_capturer::CaptureSource> {
    livekit::webrtc::desktop_capturer::DesktopCapturer::new(
        livekit::webrtc::desktop_capturer::DesktopCapturerOptions::new(kind),
    )
    .map(|capturer| capturer.get_source_list())
    .unwrap_or_default()
}

/// What [`Source::Screen`] shares: the pick from [`shareable`] in the share
/// menu, until another. Where [`portal_picks`], the pick may be
/// [`Source::Screen`] itself, which the system's dialog picks.
static PICKED: Mutex<Source> = Mutex::new(Source::Screen);

/// Shares `source` from now on where [`Source::Screen`] is asked for.
pub fn pick(source: Source) {
    *PICKED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = source;
}

/// `source`, with [`Source::Screen`] as what was picked.
fn picked(source: Source) -> Source {
    match source {
        Source::Screen => PICKED
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone(),
        source => source,
    }
}

/// Whether what [`Source::Screen`] shares now is a camera.
pub fn picked_camera() -> bool {
    matches!(picked(Source::Screen), Source::Camera(_))
}

/// What BACKCORD tells a running job.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Control {
    /// Send the video to the server Discord started the stream on.
    Send(StreamServer),
    /// Share this screen or window in place of the one shared, once it gives
    /// a picture; where [`portal_picks`], what the system's dialog picks. The
    /// stream goes on with the one shared until then, and when the dialog is
    /// cancelled.
    Switch(Source),
    /// Share at another quality, the stream going on: frames fitting
    /// `width` by `height`, `fps` of them a second, encoded with `effort`.
    Quality {
        width: u32,
        height: u32,
        fps: u32,
        effort: Effort,
        /// The pointer drawn into the frames: a change captures what's
        /// shared again with it or without, as [`Control::Switch`] does,
        /// except where [`portal_picks`], whose dialog it would open again.
        #[serde(default = "cursor_shown")]
        cursor: bool,
    },
    /// Send the shared frames blurred whole, or sharp again.
    Blur(bool),
    /// Share this sound with the stream from now on.
    Sound(SharedSound),
    /// Show a watched stream's frames at most `height` lines tall and
    /// `fps` a second, 0 for no limit.
    Limit {
        height: u32,
        fps: u32,
    },
    /// Play a watched stream's or a video's sound this loud.
    Volume(f32),
    /// Play a watched stream's sound on these speakers from now on, or on
    /// the default ones.
    Speakers(Option<String>),
    /// Play a watched stream's sound this many percent quieter, as people
    /// talk in the call, or as loud as before for 0.
    Lower(u8),
    /// Play the video, from the start once it has ended.
    Play,
    Pause,
    /// Move to this many milliseconds into the video.
    Seek(u64),
    /// Play the video this many times as fast, its sound at its pitch.
    Speed(f32),
    /// Play the video's sound into the stream of a screen BACKCORD shares,
    /// through the lanes at this path ([`crate::stream_media`]), or no more.
    Media(Option<PathBuf>),
    /// Draw the video's pictures to fit this.
    Size {
        width: u32,
        height: u32,
    },
    /// These bytes of the video's file arrived, `from` up to `to`; `size`
    /// is the whole file's, once known.
    Arrived {
        from: u64,
        to: u64,
        size: Option<u64>,
    },
    /// The video's file finished downloading, with this size; none when the
    /// download failed.
    Downloaded {
        size: Option<u64>,
    },
    /// Keep this many seconds of a shared or watched stream for a clip
    /// from now on, 0 for none.
    ClipLength(u32),
    /// What the next clip takes from BACKCORD's own process, where the
    /// settings and the microphone are: the quality it's saved at, and the
    /// account's voice ([`crate::clips::recent_voice`]).
    ClipWith {
        quality: crate::clips::Quality,
        voice: Vec<(u64, String)>,
    },
    /// Save the seconds kept as a clip, an MP4 file at this path, or at a
    /// `.png` path the newest picture.
    Clip(PathBuf),
}

fn as_it_comes() -> f32 {
    1.0
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Report {
    /// The worker opened the frames file.
    Ready,
    /// Frames are flowing, at this size after scaling.
    Sharing { width: u32, height: u32 },
    /// Sharing: the video reaches the stream server. Watching: the first
    /// picture is on screen.
    Streaming,
    /// Sharing: how the stream goes out, once a second while it's live.
    Sending(StreamStats),
    /// Watching: the quality the streamer chose, as its height (0 at the
    /// screen's own size) and frames a second.
    Quality { height: u32, fps: u32 },
    /// Watching: what comes in, once a second: the size decoded, frames a
    /// second and kbit/s.
    Receiving {
        width: u32,
        height: u32,
        fps: u32,
        kbps: u32,
        /// How it's decoded and shown, and what came of it before.
        #[serde(default)]
        decoded: Option<crate::voice::Decoded>,
        #[serde(default)]
        inbound: Option<backcord_discord::inbound::InboundStats>,
    },
    /// Sharing: a preview of the stream for Discord to show, a JPEG as a
    /// data URI. The first comes once a picture isn't black, then one every
    /// 5 minutes, as Discord's client sends them.
    Preview { thumbnail: String },
    /// The video file opened: how long it plays, when it says, its
    /// pictures' size, and whether its sound plays.
    Opened {
        duration_ms: Option<u64>,
        width: u32,
        height: u32,
        sound: bool,
    },
    /// The video waits for this byte of its file, which hasn't arrived.
    Needs { at: u64 },
    /// The video played to its end, and waits there.
    Finished,
    /// A picture of the screen [`shareable`] listed by `id`, for
    /// [`Job::Glance`]: RGBA pixels, `width` by `height`.
    Screen {
        id: u64,
        /// A window's picture, where `id` is a window's.
        #[serde(default)]
        window: bool,
        width: u32,
        height: u32,
        #[serde(with = "base64_pixels")]
        rgba: Vec<u8>,
    },
    /// The worker's UDP traffic, all its media each way, in kbit/s over the
    /// last second: once a second while it sends or receives.
    /// With how long its own work took ([`backcord_discord::timing`]).
    Traffic {
        sent_kbps: u32,
        received_kbps: u32,
        #[serde(default)]
        tasks: Vec<backcord_discord::timing::Task>,
        /// Voice Relay failed and the stream goes straight to Discord.
        #[serde(default)]
        straight: bool,
    },
    /// A clip saved at `path`, or why it wasn't.
    Clipped {
        path: Option<PathBuf>,
        error: Option<String>,
    },
    /// The job ended: without an error when it was told to stop.
    Ended { error: Option<String> },
}

impl Report {
    fn clipped(outcome: crate::clips::Outcome) -> Self {
        match outcome {
            Ok(path) => Report::Clipped {
                path: Some(path),
                error: None,
            },
            Err(error) => Report::Clipped {
                path: None,
                error: Some(error),
            },
        }
    }
}

/// This worker's [`Report::Traffic`], once it has measured a second.
fn traffic() -> Option<Report> {
    static METER: std::sync::LazyLock<Mutex<backcord_discord::traffic::Meter>> =
        std::sync::LazyLock::new(Mutex::default);
    let mut meter = METER
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let rates = meter.rate(Instant::now(), backcord_discord::traffic::totals())?;
    Some(Report::Traffic {
        sent_kbps: rates.sent_kbps,
        received_kbps: rates.received_kbps,
        tasks: backcord_discord::timing::read(),
        straight: backcord_discord::voice_relay::went_straight(),
    })
}

/// Whether this process is a worker, rather than BACKCORD itself doing its job
/// ([`Worker::inside`]).
static OWN_PROCESS: AtomicBool = AtomicBool::new(false);

/// What a worker's process is held to while it does its job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Limits {
    /// It decodes what others sent: at most so much memory, and no other
    /// program started.
    Video,
    /// It captures and encodes: more memory, against a leak alone.
    Share,
}

/// The limits for `job`; none in BACKCORD's own process, which they'd hold
/// until it quits.
fn limits(job: &Job, own_process: bool) -> Option<Limits> {
    match job {
        _ if !own_process => None,
        Job::Share { .. } => Some(Limits::Share),
        Job::Watch { .. } | Job::Play { .. } => Some(Limits::Video),
        Job::Glance { .. } | Job::Prove => None,
    }
}

/// Limits this process before it starts `job`, if it's a worker's.
fn confine(job: &Job) {
    match limits(job, OWN_PROCESS.load(Ordering::Relaxed)) {
        Some(Limits::Video) => crate::confine::video(),
        Some(Limits::Share) => crate::confine::share(),
        None => {}
    }
}

/// Runs this process as a stream worker until its job ends.
pub fn run() -> Result<()> {
    OWN_PROCESS.store(true, Ordering::Relaxed);
    // Windows' coordinates in real pixels, as the screen is captured in:
    // a process that doesn't say so gets them scaled with the desktop's
    // scaling, and a window's capture, cropped from the screen by them,
    // lands beside the window, a fullscreen game's above all.
    #[cfg(windows)]
    // SAFETY: no pointers; it sets this process's DPI awareness once, before
    // any window is asked about.
    unsafe {
        use windows::Win32::UI::HiDpi::{
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
        };
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    // The stream connection uses TLS; nothing else here has started it.
    let _ = crate::init_tls();
    backcord_discord::net::worker_from_env();
    if std::env::var_os(FRAME_LINES).is_some() {
        crate::frames::tell_each_frame(|| {
            let mut output = std::io::stdout().lock();
            let _ = writeln!(output, "{}", crate::frames::FRAME_LINE);
            let _ = output.flush();
        });
    }
    let mut output = std::io::stdout();
    serve(Box::new(BufReader::new(std::io::stdin())), &mut |report| {
        // BACKCORD is gone if this fails; the job ends when its input closes.
        let _ = writeln!(
            output,
            "{}",
            serde_json::to_string(&report).unwrap_or_default()
        );
        let _ = output.flush();
    });
    Ok(())
}

fn serve(mut input: Box<dyn BufRead + Send>, report: &mut dyn FnMut(Report)) {
    let mut line = String::new();
    let job = match input.read_line(&mut line) {
        Ok(_) => {
            serde_json::from_str::<Job>(&line).map_err(|error| anyhow!("unknown job: {error}"))
        }
        Err(error) => Err(error.into()),
    };
    let stop = Arc::new(AtomicBool::new(false));
    let stopper = stop.clone();
    let (controls, received) = channel::channel();
    // Reading stdin blocks, so a thread waits for controls, the stop line or the end.
    std::thread::spawn(move || {
        for line in input.lines() {
            let Ok(line) = line else { break };
            if line.trim() == "stop" {
                break;
            }
            match serde_json::from_str::<Control>(&line) {
                Ok(control) => {
                    let _ = controls.send(control);
                }
                Err(error) => tracing::warn!(%error, "unknown stream worker control"),
            }
        }
        stopper.store(true, Ordering::Relaxed);
    });
    // A stream's, whose saves are waited for once it ends.
    let mut recorder = None;
    let result = job.inspect(confine).and_then(|job| match job {
        Job::Share {
            source,
            frames,
            width,
            height,
            fps,
            effort,
            hardware,
            cursor,
            media,
            clips,
            sound,
            bitrate,
            decodes,
        } => {
            let fps = fps.clamp(1, 60);
            // Before anything is captured: sound turned off never is.
            if let Some(sound) = sound {
                sound.apply();
            }
            if bitrate.is_some() {
                stream_connection::set_stream_bitrate(bitrate);
            }
            // The camera's settings, Hide My Eyes and Share to a Browser, as
            // the window has them.
            crate::camera::from_env();
            crate::hide_eyes::from_env();
            let _web = crate::browser_share::serve_for_share();
            let media = media.and_then(|path| {
                stream_media::Mix::open(&path)
                    .inspect_err(|error| {
                        tracing::warn!(
                            error = format!("{error:#}"),
                            "sharing without BACKCORD's own media"
                        );
                    })
                    .ok()
                    .map(Arc::new)
            });
            let clips = crate::clips::Recorder::new(clips);
            recorder = Some(clips.clone());
            let sink = Sink {
                veil: None,
                writer: Writer::open(&frames)?,
                controls: received,
                server: None,
                sound: !matches!(source, Source::TestPattern | Source::Blank),
                video: None,
                fps,
                effort,
                hardware,
                decodes,
                started: Instant::now(),
                streaming: false,
                preview_due: None,
                thumbnail: None,
                lost: None,
                reopen: false,
                requested: None,
                previewed: None,
                window: None,
                media_only: false,
                blur: false,
                cursor,
                recapture: false,
                media,
                prepared: None,
                unsent: 0,
                clips,
            };
            report(Report::Ready);
            match source {
                Source::TestPattern => test_pattern(sink, width, height, &stop, report),
                Source::Blank => blank(sink, &stop, report),
                source => capture_screen(source, sink, width, height, &stop, report),
            }
        }
        Job::Watch {
            server,
            frames,
            width,
            height,
            speakers,
            volume,
            clips,
            hardware,
        } => {
            let writer = Writer::open(&frames)?;
            report(Report::Ready);
            let clips = crate::clips::Recorder::new(clips);
            recorder = Some(clips.clone());
            let sound = Sound {
                speakers,
                volume: Arc::new(stream_audio::Volume::new(volume)),
                controls: received,
                clips,
                hardware,
            };
            let watched = watch(server, writer, (width, height), &sound, &stop, report);
            last_clips(&sound.controls, &sound.clips);
            watched
        }
        Job::Play {
            file,
            size,
            frames,
            width,
            height,
            speakers,
            volume,
            media,
            hardware,
        } => {
            let writer = Writer::open(&frames)?;
            report(Report::Ready);
            let job = crate::video_player::Playing {
                path: file,
                size,
                width,
                height,
                sound: true,
                speakers,
                volume,
                media,
                hardware,
            };
            crate::video_player::play(job, writer, received, &stop, report)
        }
        Job::Glance {
            screens,
            windows,
            width,
            height,
            live,
        } => {
            report(Report::Ready);
            glance(&screens, &windows, width, height, live, &stop, report);
            Ok(())
        }
        Job::Prove => {
            report(Report::Ready);
            crate::decode::proof::prove()
        }
    });
    // A clip still being saved is finished before the process goes.
    for outcome in recorder.iter().flat_map(|recorder| recorder.finish()) {
        report(Report::clipped(outcome));
    }
    report(Report::Ended {
        error: result.err().map(|error| format!("{error:#}")),
    });
}

/// Saves the clips asked for just before a stream was told to stop, whose
/// controls its loop didn't get to.
fn last_clips(controls: &channel::Receiver<Control>, clips: &Arc<crate::clips::Recorder>) {
    while let Ok(control) = controls.try_recv() {
        match control {
            Control::ClipLength(seconds) => clips.set_seconds(seconds),
            Control::ClipWith { quality, voice } => {
                crate::clips::set_quality(quality);
                clips.give_voice(&voice);
            }
            Control::Clip(path) => clips.save(path),
            _ => {}
        }
    }
}

impl Drop for Sink {
    fn drop(&mut self) {
        last_clips(&self.controls, &self.clips);
    }
}

/// Where each frame goes: the UI's preview, then Discord once the stream
/// has a server.
struct Sink {
    writer: Writer,
    controls: channel::Receiver<Control>,
    /// The server to send to from the next frame, which gives the stream its size.
    server: Option<StreamServer>,
    /// Whether to share other applications' sound too: not for the test
    /// pattern.
    sound: bool,
    video: Option<Video>,
    fps: u32,
    effort: Effort,
    hardware: bool,
    /// A video file decodes on the graphics card, where it can.
    decodes: bool,
    started: Instant,
    streaming: bool,
    /// When the stream's next preview is due: from when it starts.
    preview_due: Option<Instant>,
    /// A preview made but not reported yet.
    thumbnail: Option<String>,
    /// When the stream connection ended, while Discord may still name a
    /// server it moved the stream to.
    lost: Option<Instant>,
    /// The encoder opens again with the next frame: the frame rate or the
    /// effort changed.
    reopen: bool,
    /// The size frames now fit, asked for with [`Control::Quality`], for
    /// the capture to take up.
    requested: Option<(u32, u32)>,
    /// When BACKCORD's view of it was last drawn.
    previewed: Option<Instant>,
    /// The window shared, whose application alone the stream's sound is
    /// of; none for a screen.
    window: Option<u64>,
    /// A video file is shared: the stream's sound is BACKCORD's own media
    /// alone, no other application's.
    media_only: bool,
    /// Frames go out blurred whole ([`Control::Blur`]).
    blur: bool,
    /// When the blur was asked for, until a frame goes out so.
    veil: Option<Instant>,
    /// The pointer drawn into the frames captured.
    cursor: bool,
    /// [`Sink::cursor`] changed: what's shared is captured again.
    recapture: bool,
    /// What BACKCORD's own players play, for the stream's sound.
    media: Option<Arc<stream_media::Mix>>,
    /// The codecs to offer and the first's encoder, opened while Discord
    /// names the stream's server, and the frames taken meanwhile.
    prepared: Option<(Vec<Codec>, Encoder)>,
    unsent: u32,
    /// The last seconds sent, kept for a clip.
    clips: Arc<crate::clips::Recorder>,
}

/// `picture` blurred past reading: scaled down to a few dozen pixels
/// across and back up, which smooths it as it grows, in two quick passes
/// of the scaler rather than a blur over every pixel.
fn blurred(picture: &mut I420Buffer) -> I420Buffer {
    let (width, height) = (picture.width() as i32, picture.height() as i32);
    let even = |size: i32| (size.max(2) + 1) & !1;
    let small_width = even(width / 40);
    let small_height = even(height / 40);
    let mut small = picture.scale(small_width, small_height);
    small.scale(width, height)
}

/// How long after the blur is asked for a frame has to come, before a black
/// one goes in its place.
const VEIL_AFTER: Duration = Duration::from_millis(300);

/// How long after a stream's sound couldn't start it's tried again.
const SOUND_RETRY: Duration = Duration::from_secs(10);

struct Video {
    sender: StreamSender,
    encoder: Encoder,
    /// Other applications' sound, while sharing a screen.
    _sound: Option<stream_audio::Capture>,
    /// The choice of application it hears (`volume::stream_app_turn`).
    sound_turn: u32,
    /// When a sound that couldn't start is tried again.
    sound_retry: Option<Instant>,
    /// When the stream last reported how it goes out, and the bytes it had
    /// sent then.
    measured: (Instant, u64),
}

impl Video {
    /// How the stream goes out, with the kbit/s sent since it last said.
    fn sending(&mut self, fps: u32) -> StreamStats {
        let sent = self.sender.sent();
        let (since, before) = self.measured;
        let bits = sent.video_bytes.saturating_sub(before) * 8;
        let milliseconds = since.elapsed().as_millis().max(1) as u64;
        self.measured = (Instant::now(), sent.video_bytes);
        let (width, height) = self.encoder.size();
        StreamStats {
            engine: self.encoder.engine().to_owned(),
            codec: self.encoder.codec().name().to_owned(),
            width,
            height,
            fps,
            target_kbps: self.encoder.bitrate(),
            sent_kbps: (bits / milliseconds) as u32,
            keyframe_requests: sent.keyframe_requests,
            resent: sent.resent,
            pacing: self.sender.pacing().map(Into::into),
            privacy_code: self.sender.privacy_code(),
        }
    }
}

/// The codecs only a GPU encodes, most wanted first, offered before H264
/// where the GPU's encoder for them opens.
const GPU_CODECS: [Codec; 2] = [Codec::Av1, Codec::H265];

fn log_encoder(encoder: &Encoder) {
    let (width, height) = encoder.size();
    tracing::info!(
        engine = encoder.engine(),
        codec = ?encoder.codec(),
        width,
        height,
        "encoding the stream"
    );
}

impl Sink {
    /// Draws `picture` in the preview, scaled down to fit; the copy that took,
    /// if it did.
    fn draw_preview(&mut self, picture: &mut I420Buffer) -> Option<I420Buffer> {
        self.previewed = Some(Instant::now());
        let (width, height) = (picture.width(), picture.height());
        let preview = fit(width, height, PREVIEW_WIDTH, PREVIEW_HEIGHT);
        let smaller =
            (preview != (width, height)).then(|| picture.scale(preview.0 as i32, preview.1 as i32));
        let shown = smaller.as_ref().unwrap_or(picture);
        let colours = Colours::of_stream(height);
        self.writer.write(preview.0, preview.1, |pixels| {
            to_rgba(shown, pixels, colours);
        });
        smaller
    }

    /// Draws the last picture taken while nobody saw the preview (`hidden`),
    /// once somebody does or its second is over: with nothing moving in what's
    /// shared, no other may come. It goes once drawn.
    fn draw_hidden(&mut self, hidden: &mut Option<I420Buffer>) {
        if hidden.is_none() || self.writer.unseen() {
            return;
        }
        if let Some(mut picture) = hidden.take() {
            if self.blur {
                picture = blurred(&mut picture);
            }
            self.draw_preview(&mut picture);
        }
    }

    /// Starts or stops the stream's sound as asked. Looked at with each frame
    /// and each check: a minimized window gives no frame, and its sound went
    /// on to who watched after it was turned off.
    fn follow_sound(&mut self) {
        // The sound shared or not, as asked while the stream goes on. One
        // that couldn't start is tried again a while later, not every frame.
        let restart = self.video.as_mut().and_then(|video| {
            let wanted = self.sound && crate::volume::share_stream_sound();
            let due = video.sound_retry.is_none_or(|at| Instant::now() >= at);
            // Another application chosen: heard anew.
            let turn = crate::volume::stream_app_turn();
            let rechosen = wanted && turn != video.sound_turn;
            video.sound_turn = turn;
            if (wanted != video._sound.is_some() && (due || !wanted)) || rechosen {
                video._sound = None;
                return wanted.then(|| video.sender.sound());
            }
            None
        });
        if let Some(sound) = restart {
            let started = self.start_sound(sound);
            if let Some(video) = self.video.as_mut() {
                video.sound_retry = started.is_none().then(|| Instant::now() + SOUND_RETRY);
                video._sound = started;
            }
        }
    }

    /// A black picture in place of what's shared, once it's time: the blur was
    /// asked for and no frame came to be blurred, so who watches was left with
    /// the last sharp one.
    fn draw_veil(&mut self) -> Result<()> {
        if self.veil.is_none_or(|at| at.elapsed() < VEIL_AFTER) {
            return Ok(());
        }
        self.veil = None;
        let Some((width, height)) = self.video.as_ref().map(|video| video.encoder.size()) else {
            return Ok(());
        };
        let mut black = I420Buffer::new(width, height);
        let (y, u, v) = black.data_mut();
        y.fill(16);
        u.fill(128);
        v.fill(128);
        self.frame(&mut black, Instant::now())
    }

    /// Takes a frame at the size it's sent: the preview shows it, scaled
    /// down to fit, and Discord gets it once the stream has a server.
    fn frame(&mut self, picture: &mut I420Buffer, captured: Instant) -> Result<()> {
        self.veil = None;
        // Blurred before the preview and the encoder alike, so what's
        // hidden never leaves, and the preview shows it hidden.
        let mut hidden;
        let picture = if self.blur {
            hidden = blurred(picture);
            &mut hidden
        } else {
            picture
        };
        let (width, height) = (picture.width(), picture.height());
        // Share to a Browser: a smaller copy for whoever watches its link.
        if let Some((small_width, small_height)) = crate::browser_share::wanted(width, height) {
            let small = picture.scale(small_width as i32, small_height as i32);
            let mut rgba = vec![0; (small_width * small_height * 4) as usize];
            to_rgba(&small, &mut rgba, Colours::of_stream(height));
            crate::browser_share::offer(small_width, small_height, rgba);
        }
        let thumbnail_due = self.preview_due.is_some_and(|due| due <= Instant::now());
        // Nor while nobody sees it, as behind the game being shared.
        let drawn = self
            .previewed
            .is_none_or(|at| at.elapsed() >= PREVIEW_EVERY)
            && !self.writer.unseen();
        if drawn || thumbnail_due {
            let mut smaller = self.draw_preview(picture);
            let shown = match smaller.as_mut() {
                Some(smaller) => smaller,
                None => &mut *picture,
            };
            let colours = Colours::of_stream(height);
            if thumbnail_due && !is_black(shown) {
                match thumbnail(shown, colours) {
                    Ok(thumbnail) => self.thumbnail = Some(thumbnail),
                    Err(error) => {
                        tracing::warn!(error = format!("{error:#}"), "could not make a preview");
                    }
                }
                self.preview_due = Some(Instant::now() + THUMBNAIL_EVERY);
            }
        }
        // Discord takes a moment to name the server: the encoders, which take
        // a while to open on a GPU, open meanwhile. Not with the first frame,
        // which asking Discord waits for. One that won't open now is tried
        // again, and says why, once the server is known.
        if self.server.is_none() && self.video.is_none() {
            if self.unsent == 1 {
                self.prepared = self.offers(width, height).ok();
            }
            self.unsent = self.unsent.saturating_add(1);
        }
        if let Some(server) = self.server.take() {
            // At another size or rate by now, the block below opens it again.
            let (offers, encoder) = match self.prepared.take() {
                Some(prepared) => prepared,
                None => self.offers(width, height)?,
            };
            let sender = StreamSender::start(server, width, height, self.fps, offers)?;
            // A stream moved to another server: the old sound stops before
            // the new one starts, which would otherwise lose BACKCORD's media.
            if let Some(old) = self.video.as_mut() {
                old._sound = None;
            }
            // The block below starts its sound, as for any stream without.
            self.video = Some(Video {
                sender,
                encoder,
                _sound: None,
                sound_turn: crate::volume::stream_app_turn(),
                sound_retry: None,
                measured: (Instant::now(), 0),
            });
        }
        self.follow_sound();
        let Some(video) = self.video.as_ref() else {
            return Ok(());
        };
        // Discord's choice of codec changes as viewers come and go.
        let codec = video.sender.codec().unwrap_or(video.encoder.codec());
        let resized = video.encoder.size() != (width, height);
        if resized || self.reopen || codec != video.encoder.codec() {
            self.reopen = false;
            let opened = self.encoder(codec, width, height);
            let video = self.video.as_mut().expect("checked above");
            match opened {
                Ok(encoder) => {
                    video.encoder = encoder;
                    if resized {
                        video.sender.resize(width, height);
                    }
                    video.sender.retime(self.fps);
                }
                // A GPU codec that opened at the start may not open again,
                // or at another size: Discord then chooses another, which
                // the next frame opens.
                Err(error) if codec != stream_connection::SEND_CODEC => {
                    tracing::warn!(
                        error = format!("{error:#}"),
                        ?codec,
                        "the GPU's encoder didn't open again"
                    );
                    video.sender.withdraw(codec);
                    return Ok(());
                }
                Err(error) => return Err(error),
            }
        }
        let video = self.video.as_mut().expect("checked above");
        let wanted = (video.sender.target() / 1000) as u32;
        let aimed = video.encoder.bitrate();
        // Not on every wobble, which would churn the rate control.
        if wanted.abs_diff(aimed) > aimed / 10 {
            match video.encoder.set_bitrate(wanted) {
                Ok(()) => tracing::debug!(kbps = wanted, "the encoder follows the stream's target"),
                Err(error) => {
                    tracing::warn!(error = format!("{error:#}"), "could not change the bitrate");
                }
            }
        }
        let pts = self.started.elapsed().as_micros() as u64 * encode::CLOCK / 1_000_000;
        let keyframe = video.sender.take_keyframe_request();
        let codec = video.encoder.codec();
        let encoded = backcord_discord::timing::time("encode", || {
            video.encoder.encode_i420(picture, pts, keyframe)
        });
        match encoded {
            Ok(Some(frame)) => {
                if self.clips.frame(
                    codec,
                    (width, height),
                    (pts as u32, frame.keyframe),
                    captured,
                    frame.data,
                ) {
                    video.sender.request_keyframe();
                }
                video.sender.send(stream_connection::Frame {
                    data: frame.data.to_vec(),
                    codec,
                    timestamp: pts as u32,
                    keyframe: frame.keyframe,
                    captured: Some(captured),
                });
            }
            Ok(None) => {}
            // Only the GPU encodes AV1 and H265: Discord chooses another
            // codec instead, which the next frame encodes.
            Err(error) if codec != stream_connection::SEND_CODEC => {
                tracing::warn!(
                    error = format!("{error:#}"),
                    ?codec,
                    "the GPU's encoder failed"
                );
                video.sender.withdraw(codec);
            }
            Err(error) => return Err(error),
        }
        Ok(())
    }

    /// The codecs to offer Discord, most wanted first, and an encoder for
    /// the first: AV1, then H265, where the GPU's encoder for each opens,
    /// then H264. Discord streams the first every viewer decodes. Each is
    /// opened to see that it opens, and only the first kept.
    fn offers(&self, width: u32, height: u32) -> Result<(Vec<Codec>, Encoder)> {
        let mut offers = vec![];
        let mut first = None;
        for codec in GPU_CODECS.iter().copied().filter(|_| self.hardware) {
            if let Ok(encoder) = self.open(codec, width, height) {
                offers.push(codec);
                first.get_or_insert(encoder);
            }
        }
        offers.push(stream_connection::SEND_CODEC);
        let encoder = match first {
            Some(encoder) => encoder,
            None => self.open(stream_connection::SEND_CODEC, width, height)?,
        };
        log_encoder(&encoder);
        Ok((offers, encoder))
    }

    /// An encoder for the stream in `codec`, as [`Self::open`] opens it.
    fn encoder(&self, codec: Codec, width: u32, height: u32) -> Result<Encoder> {
        let encoder = self.open(codec, width, height)?;
        log_encoder(&encoder);
        Ok(encoder)
    }

    /// An encoder in `codec`, at the stream's target, or what a stream of
    /// `height` lines starts at before it has one.
    fn open(&self, codec: Codec, width: u32, height: u32) -> Result<Encoder> {
        let target = self.video.as_ref().map_or_else(
            || congestion::start(stream_connection::max_bitrate(height).into()),
            |video| video.sender.target(),
        );
        Encoder::new(
            codec,
            width,
            height,
            self.fps,
            (target / 1000) as u32,
            self.effort,
            self.hardware,
            Colours::of_stream(height),
        )
    }

    /// What's shared is now `source`: a window's sound is its application's
    /// alone, a video file's BACKCORD's own media alone, a screen's every
    /// application's, heard again when that changes.
    fn sound_of(&mut self, source: &Source) {
        let window = match source {
            Source::Window(id) => Some(*id),
            _ => None,
        };
        let media_only = matches!(source, Source::File(_));
        if (window, media_only) == (self.window, self.media_only) {
            return;
        }
        (self.window, self.media_only) = (window, media_only);
        // The old capture stops before the new one starts.
        let restart = self
            .video
            .as_mut()
            .filter(|video| video._sound.is_some())
            .map(|video| {
                video._sound = None;
                video.sender.sound()
            });
        if let Some(sound) = restart {
            let started = self.start_sound(sound);
            if let Some(video) = self.video.as_mut() {
                video._sound = started;
            }
        }
    }

    /// Starts sharing the sound of what's shared into `sound`; none if it
    /// can't start.
    fn start_sound(&self, sound: stream_connection::SoundSender) -> Option<stream_audio::Capture> {
        stream_audio::Capture::start(
            sound,
            self.window,
            self.media_only,
            self.media.clone(),
            Some(self.clips.clone()),
        )
        .inspect_err(|error| {
            tracing::warn!(error = format!("{error:#}"), "sharing without sound");
        })
        .ok()
    }

    /// [`Sink::check`] for [`Source::Blank`]: its rate (one frame a second),
    /// size and effort stay as they began whatever quality real streams are
    /// given, which would have it send the frames it's behind on to catch up.
    fn check_blank(&mut self, report: &mut dyn FnMut(Report)) -> Result<()> {
        let (fps, effort) = (self.fps, self.effort);
        // Nothing else to share: a switch asked for is let go.
        let _switch = self.check(report)?;
        self.fps = fps;
        self.effort = effort;
        self.requested = None;
        self.reopen = false;
        Ok(())
    }

    /// Takes BACKCORD's controls, reports the stream starting, and fails once
    /// its connection ended. Gives the source a [`Control::Switch`] asked for.
    fn check(&mut self, report: &mut dyn FnMut(Report)) -> Result<Option<Source>> {
        let mut switch = None;
        while let Ok(control) = self.controls.try_recv() {
            match control {
                Control::Send(server) => self.server = Some(server),
                Control::Switch(source) => switch = Some(source),
                Control::Quality {
                    width,
                    height,
                    fps,
                    effort,
                    cursor,
                } => {
                    let fps = fps.clamp(1, 60);
                    self.reopen |= fps != self.fps || effort != self.effort;
                    self.fps = fps;
                    self.effort = effort;
                    self.requested = Some((width, height));
                    self.recapture |= cursor != self.cursor;
                    self.cursor = cursor;
                }
                Control::Blur(on) => {
                    self.veil = (on && !self.blur).then(Instant::now);
                    self.blur = on;
                }
                // Taken up below.
                Control::Sound(sound) => sound.apply(),
                Control::ClipLength(seconds) => self.clips.set_seconds(seconds),
                Control::ClipWith { quality, voice } => {
                    crate::clips::set_quality(quality);
                    self.clips.give_voice(&voice);
                }
                Control::Clip(path) => self.clips.save(path),
                _ => {}
            }
        }
        self.follow_sound();
        self.draw_veil()?;
        for outcome in self.clips.results() {
            report(Report::clipped(outcome));
        }
        match self.video.as_ref().map(|video| video.sender.link()) {
            Some(Link::Connected) if !self.streaming => {
                self.streaming = true;
                self.preview_due = Some(Instant::now());
                report(Report::Streaming);
            }
            // Discord ends the connection when it moves the stream to
            // another server, which then arrives as another Send.
            Some(Link::Ended(reason)) => {
                let lost = *self.lost.get_or_insert_with(Instant::now);
                // Once live, as long as the call waits for Discord's
                // gateway: back in a new session, it asks for the stream
                // again and another Send comes.
                let grace = if self.streaming {
                    Duration::from_secs(75)
                } else {
                    MOVE_GRACE
                };
                if lost.elapsed() >= grace {
                    bail!("Lost the stream connection: {reason}");
                }
            }
            _ => self.lost = None,
        }
        if let Some(thumbnail) = self.thumbnail.take() {
            report(Report::Preview { thumbnail });
        }
        if let Some(video) = self.video.as_mut()
            && self.streaming
            && video.measured.0.elapsed() >= SENDING_EVERY
        {
            report(Report::Sending(video.sending(self.fps)));
            if let Some(traffic) = traffic() {
                report(traffic);
            }
        }
        Ok(switch)
    }
}

/// Whether a picture is black, as a screen is before what's shared draws:
/// Discord's client waits for one that isn't before sending a preview.
fn is_black(picture: &I420Buffer) -> bool {
    let (y, _, _) = picture.data();
    // Black's luma is 16; some of a picture of anything is brighter.
    y.iter().step_by(7).all(|&luma| luma <= 24)
}

/// A preview of a picture as Discord's client makes one: scaled down to fit
/// 512 by 288, a JPEG as a data URI.
fn thumbnail(picture: &mut I420Buffer, colours: Colours) -> Result<String> {
    use base64::Engine;
    use image::{ExtendedColorType, codecs::jpeg::JpegEncoder};
    let (width, height) = fit(
        picture.width(),
        picture.height(),
        THUMBNAIL_WIDTH,
        THUMBNAIL_HEIGHT,
    );
    let small = picture.scale(width as i32, height as i32);
    let mut rgba = vec![0; (width * height * 4) as usize];
    to_rgba(&small, &mut rgba, colours);
    let rgb: Vec<u8> = rgba
        .chunks_exact(4)
        .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
        .collect();
    let mut jpeg = vec![];
    JpegEncoder::new_with_quality(&mut jpeg, 92).encode(
        &rgb,
        width,
        height,
        ExtendedColorType::Rgb8,
    )?;
    Ok(format!(
        "data:image/jpeg;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(jpeg)
    ))
}

/// How a watched stream plays: its sound, and what its pictures decode on.
struct Sound {
    speakers: Option<String>,
    volume: Arc<stream_audio::Volume>,
    controls: channel::Receiver<Control>,
    /// The last seconds watched, kept for a clip.
    clips: Arc<crate::clips::Recorder>,
    /// Its pictures decode on the graphics card, where it can.
    hardware: bool,
}

/// How long a watched stream's frames are held before they show: enough
/// to even out the network's bursts, below the ~100 ms its sound is queued.
const PLAYOUT_DELAY: Duration = Duration::from_millis(80);
/// A frame due this long ago, or this far ahead, means the stream stalled
/// or its clock jumped: the pace starts again from it.
const PLAYOUT_LATE: Duration = Duration::from_millis(250);
const PLAYOUT_AHEAD: Duration = Duration::from_secs(1);
/// Frames held longer than they need to be are told by the least any waited
/// over this long, and at least this many of them. That much is taken off a
/// little a frame, too little to see.
const PLAYOUT_MEASURE: Duration = Duration::from_secs(2);
const PLAYOUT_MEASURED: u32 = 10;
const PLAYOUT_EASE: Duration = Duration::from_millis(2);
/// Frames held at most, should the stream's clock run fast.
const PLAYOUT_HELD: usize = 30;
/// RTP's video clock.
const VIDEO_CLOCK: u64 = 90_000;

/// A watched stream's frames shown at the pace they were filmed, as
/// Discord's jitter buffer shows them, rather than as the network brings
/// them, in bursts.
#[derive(Default)]
struct Playout {
    /// A frame's RTP time and when it shows, which the others follow.
    anchor: Option<(u32, Instant)>,
    /// Since when the waits are measured, the least a frame waited, and how
    /// many frames came.
    waited: Option<(Instant, Duration, u32)>,
    /// How much sooner the frames can show, still to be taken off: the one
    /// the pace started from came late, as after a loss, and those after it
    /// on time.
    surplus: Duration,
}

impl Playout {
    /// When the frame filmed at `timestamp`, arriving `now`, shows.
    fn due(&mut self, timestamp: u32, now: Instant) -> Instant {
        if let Some((anchor, at)) = self.anchor {
            let since = timestamp.wrapping_sub(anchor) as i32;
            if since >= 0 {
                let due = at + Duration::from_micros(since as u64 * 1_000_000 / VIDEO_CLOCK);
                if due + PLAYOUT_LATE >= now && due <= now + PLAYOUT_AHEAD {
                    let sooner = self.sooner(due.saturating_duration_since(now), now);
                    self.anchor = Some((anchor, at.checked_sub(sooner).unwrap_or(at)));
                    return due.checked_sub(sooner).unwrap_or(due);
                }
            }
        }
        // The first frame, or the pace lost: start again from this one.
        let at = now + PLAYOUT_DELAY;
        *self = Self {
            anchor: Some((timestamp, at)),
            ..Self::default()
        };
        at
    }

    /// How much sooner than the pace says to show a frame that would wait
    /// `wait` from `now`, and those after it.
    fn sooner(&mut self, wait: Duration, now: Instant) -> Duration {
        if self.surplus.is_zero() {
            let (since, least, frames) = self.waited.unwrap_or((now, wait, 0));
            let (least, frames) = (least.min(wait), frames + 1);
            self.waited = Some((since, least, frames));
            if frames < PLAYOUT_MEASURED || now.saturating_duration_since(since) < PLAYOUT_MEASURE {
                return Duration::ZERO;
            }
            self.waited = None;
            self.surplus = least.saturating_sub(PLAYOUT_DELAY);
        }
        let sooner = self.surplus.min(PLAYOUT_EASE);
        self.surplus -= sooner;
        sooner
    }
}

/// When a stream's frames were filmed, on its source's clock (their RTP
/// time, past wrapping, in microseconds), for the window to pace AI
/// Smoothness by rather than by when each was decoded. A threaded decoder
/// hands pictures back a few frames late, so each picture takes the oldest
/// time waiting.
#[derive(Default)]
struct Film {
    /// The RTP times of the frames given the decoder whose pictures haven't
    /// come back yet.
    waiting: std::collections::VecDeque<u32>,
    /// The last RTP time shown, and it in ticks past wrapping.
    last: Option<(u32, u64)>,
}

impl Film {
    /// The frame at `timestamp` goes to the decoder.
    fn decoding(&mut self, timestamp: u32) {
        if self.waiting.len() > UNSIZED_MOST {
            self.waiting.pop_front();
        }
        self.waiting.push_back(timestamp);
    }

    /// The decoder starts over: the frames it held won't come back.
    fn start_over(&mut self) {
        self.waiting.clear();
        self.last = None;
    }

    /// The oldest `count` pictures won't be shown: a newer one came with them.
    fn skip(&mut self, count: u32) {
        for _ in 0..count {
            self.shown();
        }
    }

    /// A picture came back: when it was filmed, in microseconds, and
    /// whether the clock started over or jumped (more than a second, or
    /// back) at it.
    fn shown(&mut self) -> Option<(u64, bool)> {
        let timestamp = self.waiting.pop_front()?;
        let (ticks, restart) = match self.last {
            Some((was, ticks)) => {
                let since = timestamp.wrapping_sub(was) as i32;
                match u64::try_from(since) {
                    Ok(since) if since <= VIDEO_CLOCK => (ticks + since, false),
                    _ => (ticks + VIDEO_CLOCK, true),
                }
            }
            None => (0, true),
        };
        self.last = Some((timestamp, ticks));
        Some((ticks * 1_000_000 / VIDEO_CLOCK, restart))
    }
}

/// Frames a clip waits to size before it keeps the oldest at the last size
/// seen: a decoder that never hands a frame's picture back can't hold the
/// clip up for longer.
const UNSIZED_MOST: usize = 16;

/// A received frame a clip keeps once its picture says its size.
struct UnsizedFrame {
    codec: Codec,
    rtp: u32,
    keyframe: bool,
    due: Instant,
    data: Vec<u8>,
}

/// Keeps a decoded frame for a clip at its own picture's size. A threaded
/// decoder hands pictures back a few frames late, so frames wait in
/// `waiting` and `decoded`, a picture that came now, is the oldest's.
/// True when the clip would like a keyframe.
fn clip_frame(
    clips: &crate::clips::Recorder,
    waiting: &mut std::collections::VecDeque<UnsizedFrame>,
    (frame, due): (&stream_connection::ReceivedFrame, Instant),
    decoded: Option<(u32, u32)>,
    last: Option<(u32, u32)>,
) -> bool {
    if clips.seconds() == 0 {
        waiting.clear();
        return false;
    }
    waiting.push_back(UnsizedFrame {
        codec: frame.codec,
        rtp: frame.timestamp,
        keyframe: frame.keyframe,
        due,
        data: frame.data.clone(),
    });
    match decoded {
        Some(size) => clip_oldest(clips, waiting, size),
        None if waiting.len() > UNSIZED_MOST => match last {
            Some(size) => clip_oldest(clips, waiting, size),
            None => {
                waiting.pop_front();
                false
            }
        },
        None => false,
    }
}

/// Keeps the oldest frame in `waiting` for a clip, its picture `size` large.
/// True when the clip would like a keyframe.
fn clip_oldest(
    clips: &crate::clips::Recorder,
    waiting: &mut std::collections::VecDeque<UnsizedFrame>,
    size: (u32, u32),
) -> bool {
    waiting.pop_front().is_some_and(|oldest| {
        clips.frame(
            oldest.codec,
            size,
            (oldest.rtp, oldest.keyframe),
            oldest.due,
            &oldest.data,
        )
    })
}

/// When a picture was filmed, after one that wasn't made: the clock started
/// over at this one if it did at that.
fn filmed_after(
    unmade: Option<Option<(u64, bool)>>,
    filmed: Option<(u64, bool)>,
) -> Option<(u64, bool)> {
    let restarted = matches!(unmade, Some(Some((_, true))));
    filmed.map(|(micros, restart)| (micros, restart || restarted))
}

/// Makes a watched stream's `picture` for the UI, within the largest size
/// and the limit's height, if any, and says at what size.
fn show_picture(
    writer: &mut Writer,
    picture: &crate::decode::Picture<'_>,
    filmed: Option<(u64, bool)>,
    (max_width, max_height): (u32, u32),
    limit_height: u32,
) -> (u32, u32) {
    let (width, height) = (picture.width, picture.height);
    // The colours Discord's client and BACKCORD send a stream of this
    // height in.
    let colours = Colours::of_stream(height);
    let (max_width, max_height) = if limit_height > 0 {
        (
            max_width.min(limit_height * 16 / 9),
            max_height.min(limit_height),
        )
    } else {
        (max_width, max_height)
    };
    // At the size the UI shows it, smaller or larger, as Discord draws
    // a stream; within a limit, or not shown yet, as it comes.
    let made_at = writer
        .shown()
        .filter(|_| limit_height == 0)
        .map(|(bounds, grow)| crate::picture::fit_shown(width, height, bounds, grow))
        .filter(|&(width, height)| writer.fits(width, height));
    let (width, height) = if let Some(made_at) = made_at {
        made_at
    } else if writer.fits(width, height) && width <= max_width && height <= max_height {
        (width, height)
    } else {
        fit(width, height, max_width, max_height)
    };
    let fill = |pixels: &mut [u8]| picture.i420().to_rgba_as(pixels, width, height, colours);
    match filmed {
        Some(filmed) => writer.write_filmed(width, height, filmed, fill),
        None => writer.write(width, height, fill),
    }
    (width, height)
}

/// Shows someone's stream: whole frames from the connection, held until
/// they're due ([`Playout`]), decoded, then scaled down if they don't fit,
/// and plays its sound.
fn watch(
    server: StreamServer,
    mut writer: Writer,
    (max_width, max_height): (u32, u32),
    sound: &Sound,
    stop: &AtomicBool,
    report: &mut dyn FnMut(Report),
) -> Result<()> {
    let mut receiver = StreamReceiver::start(server, crate::decode::DECODES.to_vec())?;
    let player = receiver.take_sounds().and_then(|sounds| {
        stream_audio::Player::start(
            sounds,
            sound.speakers.clone(),
            sound.volume.clone(),
            Some(sound.clips.clone()),
        )
        .inspect_err(|error| tracing::warn!(error = format!("{error:#}"), "watching without sound"))
        .ok()
    });
    let mut decoder: Option<Decoder> = None;
    let mut shown = false;
    let mut failures = 0u64;
    let mut playout = Playout::default();
    let mut film = Film::default();
    let mut held: std::collections::VecDeque<(Instant, stream_connection::ReceivedFrame)> =
        std::collections::VecDeque::new();
    let mut told_quality = None;
    // Since when its connection is gone.
    let mut ended: Option<Instant> = None;
    // The limit shown within (`Control::Limit`), and when a frame was
    // last shown.
    let (mut limit_height, mut limit_fps) = (0u32, 0u32);
    let mut last_shown: Option<Instant> = None;
    let mut second = crate::video_in::Second::default();
    let mut viewing = crate::video_in::Viewing::default();
    // The last picture, decoded but not made for the UI, which saw none:
    // when it was filmed.
    let mut owed: Option<Option<(u64, bool)>> = None;
    // The size the stream last decoded at, and the frames the decoder
    // holds back for their pictures, which a clip keeps at their own size.
    let mut decoded_size = None;
    let mut unsized_frames = std::collections::VecDeque::new();
    while !stop.load(Ordering::Relaxed) {
        let quality = receiver.quality();
        if quality != told_quality {
            told_quality = quality;
            if let Some((height, fps)) = quality {
                report(Report::Quality { height, fps });
            }
        }
        while let Ok(control) = sound.controls.try_recv() {
            match control {
                Control::Volume(volume) => sound.volume.set(volume),
                Control::Lower(by) => sound.volume.lower(by),
                Control::Speakers(speakers) => {
                    if let Some(player) = &player {
                        player.move_to(speakers);
                    }
                }
                Control::Limit { height, fps } => {
                    (limit_height, limit_fps) = (height, fps);
                }
                Control::ClipLength(seconds) => sound.clips.set_seconds(seconds),
                Control::ClipWith { quality, voice } => {
                    crate::clips::set_quality(quality);
                    sound.clips.give_voice(&voice);
                }
                Control::Clip(path) => sound.clips.save(path),
                _ => {}
            }
        }
        for outcome in sound.clips.results() {
            report(Report::clipped(outcome));
        }
        // Discord ends the connection when it moves the stream to another
        // server; a new worker then takes this one's place.
        if let Link::Ended(reason) = receiver.link() {
            if ended.get_or_insert_with(Instant::now).elapsed() >= MOVE_GRACE {
                bail!("Lost the stream: {reason}");
            }
            std::thread::sleep(Duration::from_millis(50));
            continue;
        }
        // Waits for the next frame to come, or the one held to fall due.
        let wait = held.front().map_or(Duration::from_millis(100), |(due, _)| {
            due.saturating_duration_since(Instant::now())
                .min(Duration::from_millis(100))
        });
        if let Some(frame) = receiver.next(wait) {
            let due = playout.due(frame.timestamp, Instant::now());
            held.push_back((due, frame));
        }
        let due = held
            .front()
            .is_some_and(|(due, _)| *due <= Instant::now() || held.len() > PLAYOUT_HELD);
        let Some((due, frame)) = due.then(|| held.pop_front()).flatten() else {
            // Seen again: a stream that stands still sends nothing more, so
            // its last picture is made now.
            if owed.is_some()
                && !writer.unseen()
                && let Some(filmed) = owed.take()
                && let Some(picture) = decoder.as_ref().and_then(Decoder::last)
            {
                show_picture(
                    &mut writer,
                    &picture,
                    filmed,
                    (max_width, max_height),
                    limit_height,
                );
            }
            continue;
        };
        if decoder
            .as_ref()
            .is_none_or(|decoder| decoder.codec() != frame.codec)
        {
            decoder = Some(if sound.hardware {
                Decoder::on_gpu(frame.codec)?
            } else {
                Decoder::new(frame.codec)?
            });
            unsized_frames.clear();
            film.start_over();
        }
        let Some(decoder) = decoder.as_mut() else {
            continue;
        };
        let bytes = frame.data.len();
        viewing.decoder(decoder.engine());
        film.decoding(frame.timestamp);
        let picture = match decoder.decode(&frame.data) {
            Ok(Some(picture)) => {
                if let Some((fps, kbps)) = second.frame(bytes) {
                    report(Report::Receiving {
                        width: picture.width,
                        height: picture.height,
                        fps,
                        kbps,
                        decoded: Some(viewing.decoded()),
                        inbound: receiver.inbound(),
                    });
                    if let Some(traffic) = traffic() {
                        report(traffic);
                    }
                }
                if decoded_size != Some((picture.width, picture.height)) {
                    tracing::info!(
                        width = picture.width,
                        height = picture.height,
                        said = ?picture.said,
                        full_range = picture.full_range,
                        shown_in = ?Colours::of_stream(picture.height),
                        "a watched stream's frames come at a new size"
                    );
                }
                decoded_size = Some((picture.width, picture.height));
                // Pictures let go of for this one: their frames were filmed,
                // and a clip can't do without them.
                film.skip(picture.skipped);
                for _ in 0..picture.skipped {
                    if clip_oldest(
                        &sound.clips,
                        &mut unsized_frames,
                        (picture.width, picture.height),
                    ) {
                        receiver.request_keyframe();
                    }
                }
                if clip_frame(
                    &sound.clips,
                    &mut unsized_frames,
                    (&frame, due),
                    Some((picture.width, picture.height)),
                    decoded_size,
                ) {
                    receiver.request_keyframe();
                }
                picture
            }
            Ok(None) => {
                if clip_frame(
                    &sound.clips,
                    &mut unsized_frames,
                    (&frame, due),
                    None,
                    decoded_size,
                ) {
                    receiver.request_keyframe();
                }
                continue;
            }
            Err(error) => {
                failures += 1;
                viewing.failed();
                film.start_over();
                // The first of a run, and then now and again.
                if failures == 1 || failures.is_multiple_of(100) {
                    tracing::warn!(
                        error = format!("{error:#}"),
                        failures,
                        keyframe = frame.keyframe,
                        size = frame.data.len(),
                        "a stream frame didn't decode"
                    );
                }
                receiver.request_keyframe();
                continue;
            }
        };
        let filmed = film.shown();
        // Every frame is decoded, each building on the last, but one
        // sooner than the limit's rate isn't shown.
        if limit_fps > 0
            && last_shown.is_some_and(|at| {
                at.elapsed() < Duration::from_micros(1_000_000 / u64::from(limit_fps)) * 9 / 10
            })
        {
            continue;
        }
        last_shown = Some(Instant::now());
        viewing.shown(Instant::now());
        let filmed = filmed_after(owed.take(), filmed);
        // Nobody sees it, as with the window minimised: decoded, as the next
        // builds on it, but not scaled and coloured.
        if writer.unseen() {
            owed = Some(filmed);
            continue;
        }
        let (width, height) = show_picture(
            &mut writer,
            &picture,
            filmed,
            (max_width, max_height),
            limit_height,
        );
        if !shown {
            shown = true;
            tracing::info!(width, height, codec = ?frame.codec, "showing the stream");
            report(Report::Streaming);
        }
    }
    Ok(())
}

/// The longest a wait for a frame goes without looking whether to stop: a
/// blank stream's frames are a second apart.
const STOP_CHECK: Duration = Duration::from_millis(50);

/// Sleeps until the next frame is due, or returns false once told to stop.
fn next_frame(started: Instant, frame: u64, fps: u32, stop: &AtomicBool) -> bool {
    let due = started + Duration::from_secs(frame) / fps;
    while !stop.load(Ordering::Relaxed) {
        let wait = due.saturating_duration_since(Instant::now());
        if wait.is_zero() {
            return true;
        }
        std::thread::sleep(wait.min(STOP_CHECK));
    }
    false
}

/// Whether what's shared, `current`, is captured again for a change of
/// quality: its frames fit another size (`resized`), a camera films at
/// another rate (`paced`), or the pointer shows or hides (`cursor`). A
/// camera and a video file have no pointer, and the portal's dialog
/// (`portal`) would ask again what to share, so there it waits for the next
/// stream. A screen and a file take another rate as they are.
fn captured_again(
    current: &Source,
    resized: bool,
    paced: bool,
    cursor: bool,
    portal: bool,
) -> bool {
    let camera = matches!(current, Source::Camera(_));
    resized
        || (paced && camera)
        || (cursor && !portal && !camera && !matches!(current, Source::File(_)))
}

/// Whether a shared file's picture due `at` goes out at `fps` a second at
/// most; `next` is when the next may, moved on when it does. A picture a
/// little early still goes, as files' times are rounded.
fn paced(next: &mut Option<Instant>, at: Instant, fps: u32) -> bool {
    let interval = Duration::from_secs(1) / fps.max(1);
    let due = next.unwrap_or(at);
    if at + interval / 4 < due {
        return false;
    }
    *next = Some((due + interval).max(at));
    true
}

fn test_pattern(
    mut sink: Sink,
    width: u32,
    height: u32,
    stop: &AtomicBool,
    report: &mut dyn FnMut(Report),
) -> Result<()> {
    let (width, height) = (width.min(640), height.min(360));
    report(Report::Sharing { width, height });
    let started = Instant::now();
    let mut frame = 0u64;
    let mut rgba = vec![0; (width * height * 4) as usize];
    let mut picture = I420Buffer::new(width, height);
    while next_frame(started, frame, sink.fps, stop) {
        let shift = (frame * 4) as u32;
        for (index, pixel) in rgba.chunks_exact_mut(4).enumerate() {
            let (x, y) = (index as u32 % width, index as u32 / width);
            let bar = ((x + shift) * 8 / width) % 8;
            let level = 255 - (y * 128 / height) as u8;
            let on = |bit: u32| if bar & bit != 0 { level } else { 32 };
            pixel.copy_from_slice(&[on(4), on(2), on(1), 255]);
        }
        let (y_stride, u_stride, v_stride) = picture.strides();
        let (y, u, v) = picture.data_mut();
        // libyuv names formats by their order in a little-endian word: its
        // ABGR is R, G, B, A in memory.
        yuv_helper::abgr_to_i420(
            &rgba,
            width * 4,
            y,
            y_stride,
            u,
            u_stride,
            v,
            v_stride,
            width as i32,
            height as i32,
        );
        sink.frame(&mut picture, Instant::now())?;
        // Colour bars are all it shares.
        let _switch = sink.check(report)?;
        frame += 1;
    }
    Ok(())
}

/// A blank stream's width and height: 2 by 2, the smallest picture H264
/// takes, as its colour comes in 2 by 2 blocks; one line can't be encoded.
const BLANK_SIZE: u32 = 2;

/// Shares [`Source::Blank`]: the same black picture, at the sink's rate.
fn blank(mut sink: Sink, stop: &AtomicBool, report: &mut dyn FnMut(Report)) -> Result<()> {
    report(Report::Sharing {
        width: BLANK_SIZE,
        height: BLANK_SIZE,
    });
    let started = Instant::now();
    let mut frame = 0u64;
    let mut picture = I420Buffer::new(BLANK_SIZE, BLANK_SIZE);
    let (y, u, v) = picture.data_mut();
    // Black in the limited range video uses.
    y.fill(16);
    u.fill(128);
    v.fill(128);
    while next_frame(started, frame, sink.fps, stop) {
        sink.frame(&mut picture, Instant::now())?;
        sink.check_blank(report)?;
        frame += 1;
    }
    Ok(())
}

/// The largest frame shared at `resolution`: its lines, as "1080p" counts
/// them, as wide as a 32:9 screen at most. A wider screen than 16:9 (an
/// ultrawide, two side by side) keeps its lines rather than shrinking to
/// fit 16:9's width: 3840 by 1080 shared at 1080p stays so, where it went
/// out at 1920 by 540; a taller one fits the lines.
fn bounds(resolution: Resolution) -> (u32, u32) {
    let lines = match resolution {
        Resolution::P1080 => SHARE_HEIGHT,
        other => other.lines(),
    };
    (lines * 32 / 9, lines)
}

/// The size `width` by `height` takes when scaled down to fit `max_width`
/// by `max_height`, keeping its shape. Codecs want even sizes.
pub fn fit(width: u32, height: u32, max_width: u32, max_height: u32) -> (u32, u32) {
    let scale = f64::min(
        1.0,
        f64::min(
            f64::from(max_width) / f64::from(width.max(1)),
            f64::from(max_height) / f64::from(height.max(1)),
        ),
    );
    let even = |value: f64| ((value as u32) & !1).max(2);
    (
        even(f64::from(width) * scale),
        even(f64::from(height) * scale),
    )
}

/// Converts an I420 picture of `colours` into RGBA pixels of its size.
fn to_rgba(picture: &I420Buffer, pixels: &mut [u8], colours: Colours) {
    let (y, u, v) = picture.data();
    let (y_stride, u_stride, v_stride) = picture.strides();
    let (width, height) = (picture.width(), picture.height());
    if colours == Colours::Bt709 {
        let planes = crate::picture::I420 {
            width,
            height,
            y,
            u,
            v,
            strides: [y_stride, u_stride, v_stride],
        };
        planes.to_rgba_as(pixels, width, height, colours);
        return;
    }
    yuv_helper::i420_to_abgr(
        y,
        y_stride,
        u,
        u_stride,
        v,
        v_stride,
        pixels,
        width * 4,
        width as i32,
        height as i32,
    );
}

// libwebrtc asks the screen sharing portal over D-Bus through GIO, but
// webrtc-sys only compiles against its headers.
#[cfg(target_os = "linux")]
#[link(name = "gio-2.0")]
#[link(name = "gobject-2.0")]
#[link(name = "glib-2.0")]
unsafe extern "C" {
    fn g_main_context_iteration(
        context: *mut std::ffi::c_void,
        may_block: std::ffi::c_int,
    ) -> std::ffi::c_int;
}

/// Runs what's due on GLib's main context. The portal's D-Bus replies arrive
/// there, and nothing else runs it in this process: without this the
/// dialog never opens.
fn run_glib() {
    #[cfg(target_os = "linux")]
    // SAFETY: the default context; only the capture thread iterates it.
    while unsafe { g_main_context_iteration(std::ptr::null_mut(), 0) } != 0 {}
}

#[derive(Default)]
struct Captured {
    size: Option<(u32, u32)>,
    /// Capture stopped for good, or a frame couldn't be sent.
    failed: Option<String>,
    /// How far into itself a video file is, in milliseconds.
    place: u64,
    /// The last picture of a screen or window, while nobody sees the preview
    /// ([`Sink::draw_hidden`]).
    hidden: Option<I420Buffer>,
    /// When a camera last gave a picture, or has to by; none for the rest,
    /// which give none while nothing moves.
    pictured: Option<Instant>,
}

/// How long a camera shared may give no picture, once it filmed.
const CAMERA_STALLED: Duration = Duration::from_secs(5);

impl Captured {
    /// A camera unplugged says nothing: its pictures stop, and the stream
    /// stayed live on the last one.
    fn look(&mut self) {
        if self
            .pictured
            .is_some_and(|at| at.elapsed() >= CAMERA_STALLED)
        {
            self.failed
                .get_or_insert_with(|| "Your camera stopped giving pictures.".into());
        }
    }
}

fn capture_screen(
    source: Source,
    sink: Sink,
    mut max_width: u32,
    mut max_height: u32,
    stop: &AtomicBool,
    report: &mut dyn FnMut(Report),
) -> Result<()> {
    let mut fps = sink.fps;
    let mut sink = sink;
    sink.sound_of(&source);
    let sink = Arc::new(Mutex::new(sink));
    // What's shared, to capture again at another quality.
    let mut current = source.clone();
    let mut capture = Capture::start(source, &sink, max_width, max_height, 0)?;
    // A screen, window or camera to share in its place, until it gives a
    // picture, and what it is.
    let mut switching: Option<(Capture, Source)> = None;
    let mut started = Instant::now();
    let mut frame = 0u64;
    let mut reported = None;
    while next_frame(started, frame, fps, stop) {
        run_glib();
        capture.capture_frame();
        if let Some((next, _)) = &mut switching {
            next.capture_frame();
        }
        frame += 1;
        // Late by more than a frame: carry on from now rather than catch
        // up in a burst, which shows as stutter.
        let due_now = (started.elapsed().as_secs_f64() * f64::from(fps)) as u64;
        if due_now > frame + 1 {
            frame = due_now;
        }
        let mut seen = capture.seen();
        seen.look();
        if seen.hidden.is_some() {
            // In this order, as the capturer takes them.
            sink.lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .draw_hidden(&mut seen.hidden);
        }
        if let Some(failure) = &seen.failed {
            bail!(if reported.is_none() && portal_picks() {
                "Screen sharing was cancelled, or this desktop has no screen sharing dialog."
                    .to_owned()
            } else {
                failure.clone()
            });
        }
        if seen.size != reported
            && let Some((width, height)) = seen.size
        {
            reported = seen.size;
            report(Report::Sharing { width, height });
        }
        drop(seen);
        if let Some((next, _)) = &switching {
            let mut seen = next.seen();
            seen.look();
            if let Some(failure) = &seen.failed {
                if matches!(current, Source::Camera(_)) && capture._camera.is_none() {
                    bail!(failure.clone());
                }
                tracing::info!(failure, "sharing the same screen or window");
                drop(seen);
                switching = None;
            } else if seen.size.is_some() {
                drop(seen);
                let (next, source) = switching.take().expect("switching");
                capture = next;
                // Discord shows what's shared now, and hears its sound.
                let mut sink = sink.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                sink.sound_of(&source);
                current = source;
                if sink.streaming {
                    sink.preview_due = Some(Instant::now());
                }
            }
        }
        let (switch, requested, now_fps, recapture) = {
            let mut sink = sink.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            let switch = sink.check(report)?;
            let recapture = std::mem::take(&mut sink.recapture);
            (switch, sink.requested.take(), sink.fps, recapture)
        };
        let repaced = now_fps != fps;
        if repaced {
            // The new rate's frames are counted from now.
            fps = now_fps;
            started = Instant::now();
            frame = 0;
        }
        // Another quality: what's shared, captured again where that takes
        // it, unless something else takes its place anyway.
        let resized = requested.is_some_and(|size| size != (max_width, max_height));
        if let Some(size) = requested {
            (max_width, max_height) = size;
        }
        let asked = switch.is_some();
        let switch = switch.or_else(|| {
            // What takes its place already, if something does.
            captured_again(&current, resized, repaced, recapture, portal_picks()).then(|| {
                switching
                    .as_ref()
                    .map_or_else(|| current.clone(), |(_, next)| next.clone())
            })
        });
        if let Some(source) = switch {
            // A switch asked for while another waits replaces it.
            switching = None;
            // The same camera at another size: many can't be opened twice, so
            // the one filming closes first.
            if matches!(source, Source::Camera(_)) && source == current {
                capture._camera = None;
                capture.seen().pictured = None;
            }
            // A video file only captured at another size goes on from where
            // it is: it used to start over for everyone watching.
            let from = if !asked && source == current {
                capture.seen().place
            } else {
                0
            };
            match Capture::start(source.clone(), &sink, max_width, max_height, from) {
                Ok(next) => switching = Some((next, source)),
                // With the one filming closed there's nothing to go back to.
                Err(error) if matches!(current, Source::Camera(_)) && capture._camera.is_none() => {
                    return Err(error);
                }
                Err(error) => tracing::warn!(
                    error = format!("{error:#}"),
                    "sharing the same screen or window"
                ),
            }
        }
    }
    Ok(())
}

/// A video file streamed from disk, read as FFmpeg asks for it.
struct OnDisk(std::io::BufReader<std::fs::File>);

impl OnDisk {
    fn open(path: &std::path::Path) -> Result<Self> {
        let file = std::fs::File::open(path)
            .with_context(|| format!("could not read {}", path.display()))?;
        Ok(Self(std::io::BufReader::new(file)))
    }
}

impl std::io::Read for OnDisk {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        std::io::Read::read(&mut self.0, buffer)
    }
}

impl std::io::Seek for OnDisk {
    fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
        std::io::Seek::seek(&mut self.0, to)
    }
}

impl crate::video::Source for OnDisk {
    fn size(&mut self) -> Option<u64> {
        self.0.get_ref().metadata().ok().map(|file| file.len())
    }
}

/// A capturer sending a screen's, window's or camera's frames to the sink.
struct Capture {
    /// A screen's or window's, which gives a frame when asked.
    capturer: Option<livekit::webrtc::desktop_capturer::DesktopCapturer>,
    /// A camera's, which sends its frames from its own thread.
    _camera: Option<crate::camera::Camera>,
    /// A video file's, which plays on its own thread.
    _file: Option<FilePlayer>,
    captured: Arc<Mutex<Captured>>,
}

/// A video file shared: its thread, stopped and joined when dropped.
struct FilePlayer {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for FilePlayer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Capture {
    /// Starts capturing `source`, fitting its frames in `max_width` by
    /// `max_height`; where [`portal_picks`], a screen or window the system's
    /// dialog picks. A video file plays from `from`, in milliseconds.
    fn start(
        source: Source,
        sink: &Arc<Mutex<Sink>>,
        max_width: u32,
        max_height: u32,
        from: u64,
    ) -> Result<Self> {
        let cursor = sink
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .cursor;
        if let Source::Camera(id) = &source {
            return Self::camera(id, sink, max_width, max_height);
        }
        if let Source::File(path) = &source {
            return Self::file(path, sink, max_width, max_height, from);
        }
        use livekit::webrtc::desktop_capturer::{
            CaptureError, DesktopCaptureSourceType, DesktopCapturer, DesktopCapturerOptions,
        };
        let portal = portal_picks();
        let kind = match source {
            // The system's screen sharing dialog picks a screen or window.
            // libwebrtc has the generic capturer only on Linux and macOS, and
            // `portal_picks` is false elsewhere.
            #[cfg(target_os = "linux")]
            _ if portal => DesktopCaptureSourceType::Generic,
            Source::Window(_) => DesktopCaptureSourceType::Window,
            _ => DesktopCaptureSourceType::Screen,
        };
        let mut options = DesktopCapturerOptions::new(kind);
        // Windows' capturers, and the portal's cursor mode (embedded or
        // left out) on Wayland, all follow it.
        options.set_include_cursor(cursor);
        let mut capturer = DesktopCapturer::new(options)
            .context("Screen sharing isn't available on this system.")?;
        let captured = Arc::new(Mutex::new(Captured::default()));
        let (into, seen) = (sink.clone(), captured.clone());
        let source = if portal {
            None
        } else {
            let mut listed = capturer.get_source_list().into_iter();
            let found = match source {
                Source::Display(id) | Source::Window(id) => listed.find(|listed| listed.id() == id),
                _ => listed.next(),
            };
            Some(found.context("That screen or window is gone.")?)
        };
        // The scaled ARGB a BT.709 frame passes through, kept frame to frame.
        let mut scratch = Vec::new();
        capturer.start_capture(source, move |result| {
            let mut seen = seen.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            match result {
                // A minimized window's frame, a pixel at most a side: no
                // encoder takes one, and what showed before stays.
                Ok(frame) if frame.width() < 2 || frame.height() < 2 => {}
                Ok(frame) => {
                    let captured = Instant::now();
                    let mut picture = backcord_discord::timing::time("convert", || {
                        picture_sent(&frame, max_width, max_height, &mut scratch)
                    });
                    let (taken, unseen) = {
                        let mut sink = into.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                        let taken = sink.frame(&mut picture, captured);
                        (taken, sink.writer.unseen())
                    };
                    match taken {
                        Ok(()) => seen.size = Some((picture.width(), picture.height())),
                        Err(error) => seen.failed = Some(format!("{error:#}")),
                    }
                    seen.hidden = unseen.then_some(picture);
                }
                // While the dialog is open, or between frames.
                Err(CaptureError::Temporary) => {}
                Err(CaptureError::Permanent) => {
                    seen.failed
                        .get_or_insert_with(|| "Screen sharing stopped.".into());
                }
            }
        });
        Ok(Self {
            capturer: Some(capturer),
            _camera: None,
            _file: None,
            captured,
        })
    }

    /// Films with the camera `id` into the sink, at the stream's size and
    /// frame rate at most. Each picture goes into a buffer kept for the next.
    fn camera(id: &str, sink: &Arc<Mutex<Sink>>, max_width: u32, max_height: u32) -> Result<Self> {
        anyhow::ensure!(
            !crate::camera::gone_virtual(id),
            "No camera found. Connect one and try again."
        );
        let fps = sink
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .fps;
        // As long again for the first picture, which a camera takes a while
        // to give.
        let captured = Arc::new(Mutex::new(Captured {
            pictured: Some(Instant::now() + CAMERA_STALLED),
            ..Captured::default()
        }));
        let (into, seen) = (sink.clone(), captured.clone());
        let mut kept: Option<I420Buffer> = None;
        let camera = crate::camera::Camera::open_at(
            Some(id),
            (max_width, max_height, fps),
            Box::new(move |frame| {
                let captured = Instant::now();
                let size = (frame.width, frame.height);
                if kept
                    .as_ref()
                    .is_none_or(|picture| (picture.width(), picture.height()) != size)
                {
                    kept = Some(I420Buffer::new(frame.width, frame.height));
                }
                let picture = kept.as_mut().expect("made above");
                copy_planes(frame, picture);
                // The camera fits the stream already; an odd size, which
                // codecs can't take, loses a row or a column.
                let fitted = fit(size.0, size.1, max_width, max_height);
                let taken = if fitted == size {
                    into.lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .frame(picture, captured)
                } else {
                    let mut scaled = backcord_discord::timing::time("convert", || {
                        picture.scale(fitted.0 as i32, fitted.1 as i32)
                    });
                    into.lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .frame(&mut scaled, captured)
                };
                let mut seen = seen.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                match taken {
                    Ok(()) => {
                        seen.size = Some(fitted);
                        seen.pictured = seen.pictured.max(Some(captured));
                    }
                    Err(error) => seen.failed = Some(format!("{error:#}")),
                }
            }),
        )?;
        Ok(Self {
            capturer: None,
            _camera: Some(camera),
            _file: None,
            captured,
        })
    }

    /// Plays a video file into the stream: each picture when its time
    /// comes, fitted, and its sound into the stream's own media, which is
    /// all the stream hears; from `from` milliseconds in, then from the
    /// start again at its end.
    fn file(
        path: &std::path::Path,
        sink: &Arc<Mutex<Sink>>,
        max_width: u32,
        max_height: u32,
        mut from: u64,
    ) -> Result<Self> {
        // Read from disk as FFmpeg asks, not whole into memory: a film of
        // several gigabytes used to be read in full before it streamed.
        let data = OnDisk::open(path)?;
        let (width, height) = {
            let probe = crate::video::Video::try_open(data, false)
                .map_err(|why| anyhow::anyhow!("not a video BACKCORD can play ({why:?})"))?;
            let (width, height) = fit(probe.width, probe.height, max_width, max_height);
            (width & !1, height & !1)
        };
        anyhow::ensure!(width > 0 && height > 0, "the video has no picture");
        let (media, decodes) = {
            let sink = sink.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            (sink.media.clone(), sink.decodes)
        };
        let captured = Arc::new(Mutex::new(Captured::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let (into, seen, stopping) = (sink.clone(), captured.clone(), stop.clone());
        let path = path.to_owned();
        let thread = std::thread::Builder::new()
            .name("backcord-stream-file".into())
            .spawn(move || {
                let mut rgba = vec![0u8; width as usize * height as usize * 4];
                let mut picture = I420Buffer::new(width, height);
                // When the next picture may go, at the stream's frame rate.
                let mut next = None;
                while !stopping.load(Ordering::Relaxed) {
                    let Ok(mut video) = OnDisk::open(&path).and_then(|data| {
                        let cards = crate::decode::cards_for_files(decodes);
                        crate::video::Video::open_on(data, true, cards)
                            .map_err(|why| anyhow::anyhow!("{why:?}"))
                    }) else {
                        seen.lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner())
                            .failed = Some("the video stopped playing".into());
                        return;
                    };
                    let mut resampler = video.sound.map(|(rate, channels)| {
                        crate::video_player::Resampler::new(rate, channels)
                    });
                    video.shown_at(width, height);
                    // Only the first time through: it then starts over. A
                    // file that can't move there plays from its start.
                    let skipped = std::mem::take(&mut from);
                    let skipped = if skipped > 0 && video.seek(skipped).is_ok() {
                        skipped
                    } else {
                        0
                    };
                    let now = Instant::now();
                    let started = now
                        .checked_sub(Duration::from_millis(skipped))
                        .unwrap_or(now);
                    let mut played_any = false;
                    // The last picture's and sound's time, and the times
                    // before which they were sent already: it moved to a
                    // keyframe before where it goes on, or the graphics card
                    // failed, and the processor went back to one.
                    let (mut last_picture, mut last_sound) = (None, None);
                    let (mut pictures_from, mut sound_from) = (skipped, skipped);
                    // The file's sound, resampled, until its time comes: it
                    // can lead or trail its pictures in the file by more than
                    // the 250 ms the mix holds, so it's handed over as it
                    // plays rather than as it's read.
                    let mut sound: std::collections::VecDeque<(Option<u64>, Vec<f32>)> =
                        std::collections::VecDeque::new();
                    let pour = |sound: &mut std::collections::VecDeque<(Option<u64>, Vec<f32>)>| {
                        let Some(media) = &media else {
                            sound.clear();
                            return;
                        };
                        while sound.front().is_some_and(|(time, _)| {
                            time.is_none_or(|ms| {
                                started + Duration::from_millis(ms) <= Instant::now()
                            })
                        }) {
                            if let Some((_, samples)) = sound.pop_front() {
                                media.push(stream_media::Lane::SharedFile, samples.into_iter());
                            }
                        }
                    };
                    while !stopping.load(Ordering::Relaxed) {
                        match video.decode() {
                            Ok(crate::video::Next::Picture(time)) => {
                                if time.is_some_and(|ms| ms < pictures_from) {
                                    continue;
                                }
                                last_picture = time.or(last_picture);
                                // Waits for the picture's time, handing the
                                // sound over as it falls due meanwhile.
                                if let Some(due) =
                                    time.map(|ms| started + Duration::from_millis(ms))
                                {
                                    while let Some(wait) =
                                        due.checked_duration_since(Instant::now())
                                        && !wait.is_zero()
                                        && !stopping.load(Ordering::Relaxed)
                                    {
                                        pour(&mut sound);
                                        std::thread::sleep(wait.min(SOUND_STEP));
                                    }
                                }
                                pour(&mut sound);
                                if let Some(ms) = time {
                                    seen.lock()
                                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                                        .place = ms;
                                }
                                let fps = into
                                    .lock()
                                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                                    .fps;
                                let at = time.map_or_else(Instant::now, |ms| {
                                    started + Duration::from_millis(ms)
                                });
                                if !paced(&mut next, at, fps) {
                                    continue;
                                }
                                if video.picture(&mut rgba, width, height).is_err() {
                                    continue;
                                }
                                rgba_sent(&mut rgba, &mut picture);
                                let taken = into
                                    .lock()
                                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                                    .frame(&mut picture, Instant::now());
                                let mut seen =
                                    seen.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                                match taken {
                                    Ok(()) => seen.size = Some((width, height)),
                                    Err(error) => seen.failed = Some(format!("{error:#}")),
                                }
                                played_any = true;
                            }
                            Ok(crate::video::Next::Sound(time)) => {
                                if time.is_some_and(|ms| ms < sound_from) {
                                    continue;
                                }
                                last_sound = time.or(last_sound);
                                if let (Some(resampler), Some(_)) = (resampler.as_mut(), &media) {
                                    let heard = video.sound();
                                    resampler.follow(heard.rate, heard.channels);
                                    sound.push_back((time, resampler.run(heard.samples)));
                                    pour(&mut sound);
                                    // Sound going on long after the last
                                    // picture isn't all read at once.
                                    while time.is_some_and(|ms| {
                                        started + Duration::from_millis(ms)
                                            > Instant::now() + SOUND_AHEAD
                                    }) && !stopping.load(Ordering::Relaxed)
                                    {
                                        std::thread::sleep(SOUND_STEP);
                                        pour(&mut sound);
                                    }
                                }
                            }
                            Err(_) if video.fall_back() => {
                                let after = |last: Option<u64>| last.map_or(0, |ms| ms + 1);
                                // None came yet: still from where it goes on.
                                pictures_from = after(last_picture).max(pictures_from);
                                sound_from = after(last_sound).max(sound_from);
                                let from = if resampler.is_some() {
                                    pictures_from.min(sound_from)
                                } else {
                                    pictures_from
                                };
                                if video.seek(from).is_err() {
                                    break;
                                }
                            }
                            Ok(crate::video::Next::End) | Err(_) => break,
                        }
                    }
                    // The sound still to come plays out before the file
                    // starts again.
                    while !sound.is_empty() && !stopping.load(Ordering::Relaxed) {
                        pour(&mut sound);
                        std::thread::sleep(SOUND_STEP);
                    }
                    // Its last picture shows for its time too. A file of one
                    // picture, started over at once, had none due the next
                    // time through, and the stream ended as if it couldn't
                    // play.
                    while let Some(wait) =
                        next.and_then(|next: Instant| next.checked_duration_since(Instant::now()))
                        && !wait.is_zero()
                        && !stopping.load(Ordering::Relaxed)
                    {
                        std::thread::sleep(wait.min(SOUND_STEP));
                    }
                    if !played_any {
                        // It opened, but no picture came: it can't play.
                        if !stopping.load(Ordering::Relaxed) {
                            seen.lock()
                                .unwrap_or_else(|poisoned| poisoned.into_inner())
                                .failed = Some("the video stopped playing".into());
                        }
                        return;
                    }
                }
            })
            .context("could not start playing the video")?;
        Ok(Self {
            capturer: None,
            _camera: None,
            _file: Some(FilePlayer {
                stop,
                thread: Some(thread),
            }),
            captured,
        })
    }

    /// Asks a screen's or window's capturer for a frame; a camera sends its
    /// own.
    fn capture_frame(&mut self) {
        if let Some(capturer) = &mut self.capturer {
            capturer.capture_frame();
        }
    }

    fn seen(&self) -> std::sync::MutexGuard<'_, Captured> {
        self.captured
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Copies a camera's picture into `picture`, of the same size.
fn copy_planes(frame: &crate::picture::I420<'_>, picture: &mut I420Buffer) {
    let (width, height) = (frame.width as usize, frame.height as usize);
    let (chroma_width, chroma_height) = (width.div_ceil(2), height.div_ceil(2));
    let (y_stride, u_stride, v_stride) = picture.strides();
    let into_strides = [y_stride, u_stride, v_stride];
    let (y, u, v) = picture.data_mut();
    for (plane, (from, into)) in [(frame.y, y), (frame.u, u), (frame.v, v)]
        .into_iter()
        .enumerate()
    {
        let (width, height) = if plane == 0 {
            (width, height)
        } else {
            (chroma_width, chroma_height)
        };
        let rows = from
            .chunks(frame.strides[plane] as usize)
            .zip(into.chunks_mut(into_strides[plane] as usize));
        for (from, into) in rows.take(height) {
            into[..width].copy_from_slice(&from[..width]);
        }
    }
}

/// Puts `rgba`, a picture of `picture`'s size, into it in the colours of a
/// stream of its height. `rgba` is spent: BT.709's has its red and blue
/// swapped on the way.
fn rgba_sent(rgba: &mut [u8], picture: &mut I420Buffer) {
    let (width, height) = (picture.width(), picture.height());
    let strides = picture.strides();
    let (y, u, v) = picture.data_mut();
    if Colours::of_stream(height) == Colours::Bt709 {
        for pixel in rgba.chunks_exact_mut(4) {
            pixel.swap(0, 2);
        }
        crate::picture::argb_to_h420(
            rgba,
            width * 4,
            (width, height),
            &mut Vec::new(),
            (y, u, v),
            strides,
            width,
            height,
        );
        return;
    }
    // libyuv's ABGR is R, G, B, A in memory.
    yuv_helper::abgr_to_i420(
        rgba,
        width * 4,
        y,
        strides.0,
        u,
        strides.1,
        v,
        strides.2,
        width as i32,
        height as i32,
    );
}

/// A captured frame as it's sent: scaled down to fit `max_width` by
/// `max_height`, in the colours of a stream of its height. BT.709 is scaled
/// in ARGB, through `scratch`, and converted at the size sent.
fn picture_sent(
    frame: &livekit::webrtc::desktop_capturer::DesktopFrame,
    max_width: u32,
    max_height: u32,
    scratch: &mut Vec<u8>,
) -> I420Buffer {
    let source = (frame.width().max(1) as u32, frame.height().max(1) as u32);
    let (width, height) = fit(source.0, source.1, max_width, max_height);
    if Colours::of_stream(height) == Colours::Bt601 {
        let mut picture = picture_of(frame);
        return if (width, height) == source {
            picture
        } else {
            picture.scale(width as i32, height as i32)
        };
    }
    let mut picture = I420Buffer::new(width, height);
    let strides = picture.strides();
    crate::picture::argb_to_h420(
        frame.data(),
        frame.stride(),
        source,
        scratch,
        picture.data_mut(),
        strides,
        width,
        height,
    );
    picture
}

/// A captured frame as an I420 picture of its size, in BT.601's colours.
fn picture_of(frame: &livekit::webrtc::desktop_capturer::DesktopFrame) -> I420Buffer {
    let (width, height) = (frame.width().max(1) as u32, frame.height().max(1) as u32);
    let mut picture = I420Buffer::new(width, height);
    let (y_stride, u_stride, v_stride) = picture.strides();
    let (y, u, v) = picture.data_mut();
    // libyuv's ARGB is B, G, R, A in memory, as the capturer's frames are.
    yuv_helper::argb_to_i420(
        frame.data(),
        frame.stride(),
        y,
        y_stride,
        u,
        u_stride,
        v,
        v_stride,
        width as i32,
        height as i32,
    );
    picture
}

/// How long [`glance`] waits for a picture of a screen that isn't black,
/// before showing the last it took, or none.
const GLANCE_WAIT: Duration = Duration::from_millis(1500);

/// The least a live [`glance`] rests between its rounds, and how many times
/// what a round took: many windows, or a slow capture, come less often.
const GLANCE_REST: Duration = Duration::from_millis(1500);
const GLANCE_SHARE: u32 = 2;

/// The first build of Windows whose capture goes without the yellow frame.
const UNFRAMED_BUILD: u32 = 20348;

/// Whether the system draws a frame round a window as it's captured, as
/// Windows 10 does: pictures taken again and again would make it blink.
fn capture_is_framed() -> bool {
    let build = backcord_discord::game_detection::system_build;
    cfg!(windows) && build().is_none_or(|build| build < UNFRAMED_BUILD)
}

/// A picture for the share menu: its size and pixels.
type Glanced = (u32, u32, Vec<u8>);

/// Takes a picture of each of `screens`, as [`Job::Glance`] asks. A screen
/// that gives none goes without, and the rest still come.
fn glance(
    screens: &[u64],
    windows: &[u64],
    max_width: u32,
    max_height: u32,
    live: bool,
    stop: &AtomicBool,
    report: &mut dyn FnMut(Report),
) {
    let all = screens
        .iter()
        .map(|&id| (id, false))
        .chain(windows.iter().map(|&id| (id, true)))
        .collect();
    let mut take = |id: u64, window: bool, first: bool| -> Result<Option<Glanced>> {
        let picture = glance_at(id, window, stop)?;
        // A window minimized since comes black: what it showed stays.
        let Some(mut picture) = picture.filter(|picture| first || !is_black(picture)) else {
            return Ok(None);
        };
        let (width, height) = fit(picture.width(), picture.height(), max_width, max_height);
        if (width, height) != (picture.width(), picture.height()) {
            picture = picture.scale(width as i32, height as i32);
        }
        let mut rgba = vec![0; (width * height * 4) as usize];
        to_rgba(&picture, &mut rgba, Colours::Bt601);
        Ok(Some((width, height, rgba)))
    };
    glance_rounds(all, live.then_some(GLANCE_REST), stop, &mut take, report);
}

/// Reports a picture of each of `all`, a screen or a window by its id, as
/// `take` takes it, told whether it's its first; then again after a `rest`,
/// if any, until `stop`, only those that look different from their last. One
/// that can't be taken is let go.
fn glance_rounds(
    mut all: Vec<(u64, bool)>,
    rest: Option<Duration>,
    stop: &AtomicBool,
    take: &mut dyn FnMut(u64, bool, bool) -> Result<Option<Glanced>>,
    report: &mut dyn FnMut(Report),
) {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut last = std::collections::HashMap::new();
    let mut first = true;
    loop {
        let began = Instant::now();
        all.retain(|&(id, window)| {
            if stop.load(Ordering::Relaxed) {
                return true;
            }
            match take(id, window, first) {
                Ok(Some((width, height, rgba))) => {
                    let mut hasher = DefaultHasher::new();
                    rgba.hash(&mut hasher);
                    let look = hasher.finish();
                    if last.insert((id, window), look) != Some(look) {
                        report(Report::Screen {
                            id,
                            window,
                            width,
                            height,
                            rgba,
                        });
                    }
                    true
                }
                Ok(None) => {
                    if first {
                        tracing::info!(id, "no picture of the screen came");
                    }
                    true
                }
                Err(error) => {
                    tracing::warn!(id, "no picture of the screen: {error:#}");
                    false
                }
            }
        });
        let Some(rest) = rest.filter(|_| !all.is_empty()) else {
            return;
        };
        first = false;
        let until = Instant::now() + rest.max(began.elapsed() * GLANCE_SHARE);
        while Instant::now() < until {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        if stop.load(Ordering::Relaxed) {
            return;
        }
    }
}

/// A picture of the screen, or the `window`, listed by `id`, at its own
/// size.
fn glance_at(id: u64, window: bool, stop: &AtomicBool) -> Result<Option<I420Buffer>> {
    use livekit::webrtc::desktop_capturer::{
        CaptureError, DesktopCaptureSourceType, DesktopCapturer, DesktopCapturerOptions,
    };
    let kind = if window {
        DesktopCaptureSourceType::Window
    } else {
        DesktopCaptureSourceType::Screen
    };
    let mut capturer = DesktopCapturer::new(DesktopCapturerOptions::new(kind))
        .context("Screen sharing isn't available on this system.")?;
    let source = capturer
        .get_source_list()
        .into_iter()
        .find(|listed| listed.id() == id)
        .context("That screen is gone.")?;
    // The last picture taken, and whether capture stopped for good.
    let taken = Arc::new(Mutex::new((None::<I420Buffer>, false)));
    let into = taken.clone();
    capturer.start_capture(Some(source), move |result| {
        let mut taken = into.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        match result {
            Ok(frame) => taken.0 = Some(picture_of(&frame)),
            Err(CaptureError::Temporary) => {}
            Err(CaptureError::Permanent) => taken.1 = true,
        }
    });
    // A screen's first picture can come black, before the system has
    // drawn it for the capturer; a window minimized stays black, and isn't
    // waited for as long.
    let deadline = Instant::now() + if window { GLANCE_WAIT / 3 } else { GLANCE_WAIT };
    loop {
        capturer.capture_frame();
        let mut taken = taken
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let lit = taken.0.as_ref().is_some_and(|picture| !is_black(picture));
        if lit || taken.1 || Instant::now() >= deadline || stop.load(Ordering::Relaxed) {
            return Ok(taken.0.take());
        }
        drop(taken);
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Pixels in a report as base64: a third bigger than they are, where JSON's
/// array of numbers would be up to four times.
mod base64_pixels {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(pixels: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&STANDARD.encode(pixels))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
        // base64 has nothing JSON escapes, so the line lends it as it is.
        let text = <&str>::deserialize(deserializer)?;
        STANDARD.decode(text).map_err(serde::de::Error::custom)
    }
}

/// Whether streams encode on the GPU where it has an encoder: Settings'
/// choice, on until the UI says.
static HARDWARE: AtomicBool = AtomicBool::new(true);

/// Encodes streams started from now on with the GPU's encoder, or not.
pub fn set_hardware_encoding(on: bool) {
    HARDWARE.store(on, Ordering::Relaxed);
}

/// Whether videos decode on the graphics card: not until the window says.
static HARDWARE_DECODING: Mutex<Option<bool>> = Mutex::new(Some(false));

/// Decodes streams watched, cameras and messages' videos opened from now on
/// on the graphics card, or not; with no choice, once the card has shown that
/// it decodes as the processor does ([`card_proved`]).
pub fn set_hardware_decoding(choice: Option<bool>) {
    *HARDWARE_DECODING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = choice;
    if choice.is_none() {
        crate::decode::proof::look();
    }
}

/// What [`set_hardware_decoding`] chose last, in this process.
fn decoding_choice() -> Option<bool> {
    *HARDWARE_DECODING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Whether what's about to play may decode on the graphics card. Left to
/// BACKCORD, the first time asked has the card checked a little later.
pub(crate) fn hardware_decoding() -> bool {
    decoding_choice().unwrap_or_else(|| {
        crate::decode::proof::ask();
        card_proved()
    })
}

/// Whether nobody chose, so the graphics card's check decides.
#[cfg(windows)]
pub(crate) fn decoding_unchosen() -> bool {
    decoding_choice().is_none()
}

/// Whether this computer's graphics card, with its driver, passed BACKCORD's
/// check of its decoding; only Windows' cards are checked.
pub fn card_proved() -> bool {
    crate::decode::proof::proved()
}

/// The longest the graphics card's check takes before it counts as failed.
#[cfg(windows)]
const PROOF_WAIT: Duration = Duration::from_secs(30);

/// [`Control::Quality`] and [`Job::Share::cursor`] in a choice saved before
/// the cursor could be hidden.
fn cursor_shown() -> bool {
    true
}

/// How hard the encoder works at `quality`.
fn effort(quality: StreamQuality) -> Effort {
    if quality.high_quality {
        Effort::High
    } else {
        Effort::Light
    }
}

/// The job sharing `source` at `quality`, its frames for the UI at `frames`.
fn share_job(
    source: Source,
    frames: PathBuf,
    quality: StreamQuality,
    hardware: bool,
    media: Option<PathBuf>,
) -> Job {
    let ((width, height), fps) = if source == Source::Blank {
        ((BLANK_SIZE, BLANK_SIZE), 1)
    } else {
        (bounds(quality.resolution), quality.fps)
    };
    Job::Share {
        source,
        frames,
        width,
        height,
        fps,
        effort: effort(quality),
        hardware,
        cursor: quality.cursor,
        media,
        clips: crate::clips::length(),
        sound: Some(SharedSound::chosen()),
        bitrate: stream_connection::stream_bitrate(),
        decodes: hardware_decoding(),
    }
}

/// What tells a sharing worker to go on at `quality`.
fn quality_control(quality: StreamQuality) -> Control {
    let (width, height) = bounds(quality.resolution);
    Control::Quality {
        width,
        height,
        fps: quality.fps.clamp(1, 60),
        effort: effort(quality),
        cursor: quality.cursor,
    }
}

/// BACKCORD's handle on a running worker. Dropping it stops the worker.
pub struct Worker {
    /// Shared with the thread reading its reports, which waits on it when
    /// it ends without saying so; none when the job runs in this process.
    child: Option<Arc<Mutex<Child>>>,
    /// Where its controls go: the worker's input, or the pipe the job in
    /// this process reads.
    stdin: Option<Box<dyn Write + Send>>,
    /// A share's lanes for BACKCORD's own media, kept while it shares.
    _media: Option<stream_media::Published>,
    /// A shared or watched stream's, so this process keeps the account's
    /// voice for its clips.
    _recorded: Option<crate::clips::Recorded>,
    /// The clips asked for that it hasn't yet said were saved, or weren't.
    saving: Arc<AtomicUsize>,
}

impl Worker {
    /// Starts sharing `source`, with frames for the UI in a new [`Frames`].
    pub fn share(
        source: Source,
        quality: StreamQuality,
    ) -> Result<(Self, Frames, mpsc::UnboundedReceiver<Report>)> {
        let source = picked(source);
        let blank = source == Source::Blank;
        let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT)?;
        // Without them the stream shares other applications' sound alone.
        // A blank stream shares no sound, and its few pixels need no GPU.
        let media = (!blank)
            .then(|| {
                stream_media::Published::create()
                    .inspect_err(|error| {
                        tracing::warn!(
                            error = format!("{error:#}"),
                            "sharing without BACKCORD's own media"
                        );
                    })
                    .ok()
            })
            .flatten();
        let job = share_job(
            source,
            frames.path().context("the video frames file has no name")?,
            quality,
            HARDWARE.load(Ordering::Relaxed) && !blank,
            media.as_ref().map(stream_media::Published::path),
        );
        let (mut worker, reports) = Self::start(&job)?;
        worker._media = media;
        worker._recorded = Some(crate::clips::Recorded::new());
        Ok((worker, frames, reports))
    }

    /// Starts taking pictures of `screens` for the share menu, each fitting
    /// `width` by `height`. They come as [`Report::Screen`]s, new ones as
    /// they change until it's dropped; where the system frames what's
    /// captured, once each, then [`Report::Ended`].
    pub fn glance(
        screens: Vec<u64>,
        windows: Vec<u64>,
        width: u32,
        height: u32,
    ) -> Result<(Self, mpsc::UnboundedReceiver<Report>)> {
        Self::start(&Job::Glance {
            screens,
            windows,
            width,
            height,
            live: !capture_is_framed(),
        })
    }

    /// Shares at `quality` from now on, the stream going on: frames fit
    /// its resolution, come at its rate, and the encoder works as hard.
    pub fn quality(&mut self, quality: StreamQuality) -> Result<()> {
        self.control(&quality_control(quality))
    }

    /// Starts watching the stream at `server`, with pictures for the UI in a
    /// new [`Frames`].
    pub fn watch(
        server: &StreamServer,
        speakers: Option<String>,
        volume: f32,
    ) -> Result<(Self, Frames, mpsc::UnboundedReceiver<Report>)> {
        let frames = Frames::create(STREAM_WIDTH, STREAM_HEIGHT)?;
        let job = Job::Watch {
            server: server.with_key(),
            frames: frames.path().context("the video frames file has no name")?,
            width: STREAM_WIDTH,
            height: STREAM_HEIGHT,
            speakers,
            volume,
            clips: crate::clips::length(),
            hardware: hardware_decoding(),
        };
        let (mut worker, reports) = Self::start(&job)?;
        worker._recorded = Some(crate::clips::Recorded::new());
        Ok((worker, frames, reports))
    }

    /// Starts playing the video file at `file`, which may still be
    /// downloading, with pictures that fit `width` by `height` for the UI in
    /// a new [`Frames`].
    pub fn play(
        file: PathBuf,
        size: Option<u64>,
        (width, height): (u32, u32),
        speakers: Option<String>,
        volume: f32,
    ) -> Result<(Self, Frames, mpsc::UnboundedReceiver<Report>)> {
        let frames = Frames::create(WATCH_WIDTH, WATCH_HEIGHT)?;
        let job = Job::Play {
            file,
            size,
            frames: frames.path().context("the video frames file has no name")?,
            width: width.min(WATCH_WIDTH),
            height: height.min(WATCH_HEIGHT),
            speakers,
            volume,
            media: stream_media::place(),
            hardware: hardware_decoding(),
        };
        let (worker, reports) = Self::start(&job)?;
        Ok((worker, frames, reports))
    }

    /// Checks the graphics card's decoding in a worker, waiting for its word:
    /// whether it passed. Never in this process, which a driver could take
    /// down.
    #[cfg(windows)]
    pub(crate) fn prove() -> Result<bool> {
        let (worker, mut reports) = Self::spawn(&Job::Prove)?;
        let until = Instant::now() + PROOF_WAIT;
        let failed = loop {
            match reports.try_recv() {
                Ok(Report::Ended { error }) => break error,
                Ok(_) => {}
                Err(mpsc::error::TryRecvError::Empty) if Instant::now() < until => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(_) => break Some("it took too long".into()),
            }
        };
        drop(worker);
        if let Some(error) = &failed {
            tracing::info!(error, "videos decode on the processor");
        }
        Ok(failed.is_none())
    }

    /// Starts a worker for a video about to play, so it starts at once.
    /// It blocks while the process starts: call it off the UI's thread.
    pub fn warm() {
        let Some(since) = SPARE.warm(|| {
            worker_command()?
                .spawn()
                .context("could not start the stream worker")
        }) else {
            return;
        };
        let _ = std::thread::Builder::new()
            .name("backcord-stream-spare".into())
            .spawn(move || {
                std::thread::sleep(SPARE_LIFE);
                SPARE.expire(since);
            });
    }

    /// Tells a playing video worker what to do.
    pub fn tell(&mut self, control: &Control) -> Result<()> {
        self.control(control)
    }

    /// Tells a watching worker whether to play the stream's sound.
    /// Sends the shared frames blurred whole, or sharp again.
    pub fn blur(&mut self, on: bool) -> Result<()> {
        self.control(&Control::Blur(on))
    }

    /// Tells a sharing worker the sound chosen now. One in this process
    /// reads the choice itself.
    pub fn sound(&mut self) -> Result<()> {
        if self.child.is_none() {
            return Ok(());
        }
        self.control(&Control::Sound(SharedSound::chosen()))
    }

    /// Whether a clip asked for is still being saved.
    pub fn saving(&self) -> bool {
        self.saving.load(Ordering::Relaxed) > 0
    }

    /// Shows the watched stream within `limit` from now on.
    pub fn limit(&mut self, limit: crate::voice::ReceiveLimit) -> Result<()> {
        self.control(&Control::Limit {
            height: limit.height,
            fps: limit.fps,
        })
    }

    /// Tells a watching worker how loud to play the stream's sound.
    pub fn volume(&mut self, volume: f32) -> Result<()> {
        self.control(&Control::Volume(volume))
    }

    /// Tells a watching worker which speakers to play the stream's sound on.
    pub fn speakers(&mut self, speakers: Option<String>) -> Result<()> {
        self.control(&Control::Speakers(speakers))
    }

    /// Tells a watching worker how many percent quieter the stream plays
    /// while people talk, 0 once they don't.
    pub fn lower(&mut self, by: u8) -> Result<()> {
        self.control(&Control::Lower(by))
    }

    /// Hands the worker the server Discord started the stream on.
    pub fn send(&mut self, server: &StreamServer) -> Result<()> {
        self.control(&Control::Send(server.with_key()))
    }

    /// Keeps `seconds` of the stream for a clip from now on, 0 for none.
    pub fn clip_length(&mut self, seconds: u32) -> Result<()> {
        self.control(&Control::ClipLength(seconds))
    }

    /// Saves the seconds kept as a clip at `path`; a
    /// [`Report::Clipped`] says how it went.
    pub fn clip(&mut self, path: PathBuf) -> Result<()> {
        // A screenshot has neither.
        if path.extension().is_none_or(|extension| extension != "png") {
            self.control(&Control::ClipWith {
                quality: crate::clips::quality(),
                voice: crate::clips::recent_voice(),
            })?;
        }
        self.saving.fetch_add(1, Ordering::Relaxed);
        self.control(&Control::Clip(path)).inspect_err(|_| {
            self.saving.fetch_sub(1, Ordering::Relaxed);
        })
    }

    /// Tells a sharing worker to share `source` in place of what it shares.
    pub fn switch(&mut self, source: Source) -> Result<()> {
        self.control(&Control::Switch(picked(source)))
    }

    fn control(&mut self, control: &Control) -> Result<()> {
        let line = serde_json::to_string(control)?;
        let stdin = self
            .stdin
            .as_mut()
            .context("the stream worker has stopped")?;
        writeln!(stdin, "{line}").context("could not reach the stream worker")?;
        Ok(())
    }

    fn start(job: &Job) -> Result<(Self, mpsc::UnboundedReceiver<Report>)> {
        match Self::spawn(job) {
            Ok(started) => Ok(started),
            // BACKCORD's file can't be started again (moved, renamed, taken
            // by an antivirus, run from where Windows can't start it):
            // the job runs in this process instead of failing.
            Err(error) => {
                tracing::warn!(
                    error = format!("{error:#}"),
                    "the stream worker didn't start; streaming in BACKCORD itself"
                );
                Self::inside(job)
            }
        }
    }

    /// Runs `job` on a thread of this process, its controls through a
    /// pipe, as the worker process would.
    fn inside(job: &Job) -> Result<(Self, mpsc::UnboundedReceiver<Report>)> {
        let (reader, mut writer) = std::io::pipe().context("could not start streaming")?;
        let line = serde_json::to_string(job)?;
        writeln!(writer, "{line}").context("could not start streaming")?;
        if crate::picture::wakes_for_frames() {
            crate::frames::tell_each_frame(crate::picture::frame_made);
        }
        let (reports, receiver) = mpsc::unbounded_channel();
        let unexpected = job.unexpected();
        let dispatch = tracing::dispatcher::get_default(Clone::clone);
        let saving = Arc::new(AtomicUsize::new(0));
        let saved = saving.clone();
        std::thread::Builder::new()
            .name("backcord-stream-inside".into())
            .spawn(move || {
                let _logging = tracing::dispatcher::set_default(&dispatch);
                let mut ended = false;
                serve(Box::new(BufReader::new(reader)), &mut |report| {
                    ended |= matches!(report, Report::Ended { .. });
                    let clipped = matches!(report, Report::Clipped { .. });
                    let _ = reports.send(report);
                    if clipped {
                        saved.fetch_sub(1, Ordering::Relaxed);
                    }
                });
                if !ended {
                    let _ = reports.send(Report::Ended {
                        error: Some(unexpected.into()),
                    });
                }
            })
            .context("could not start streaming")?;
        Ok((
            Self {
                child: None,
                stdin: Some(Box::new(writer)),
                _media: None,
                _recorded: None,
                saving,
            },
            receiver,
        ))
    }

    fn spawn(job: &Job) -> Result<(Self, mpsc::UnboundedReceiver<Report>)> {
        // A video takes the worker started for it while the pointer was on
        // it; a share starts its own, with the window's settings.
        let spare = matches!(job, Job::Play { .. })
            .then(|| SPARE.take())
            .flatten();
        let mut child = match spare {
            Some(child) => child,
            None => {
                let mut command = worker_command()?;
                // The camera's settings, Share to a Browser and Hide My Eyes,
                // as the window has them.
                if matches!(job, Job::Share { .. }) {
                    command.envs(crate::camera::for_worker());
                    if let Some(config) = crate::browser_share::for_worker() {
                        command.env(crate::browser_share::ENV, config);
                    }
                    if crate::hide_eyes::on() {
                        command.env(crate::hide_eyes::ENV, "1");
                        if let Some(path) = crate::hide_eyes::picture_path() {
                            command.env(crate::hide_eyes::PICTURE_ENV, path);
                        }
                    }
                }
                command
                    .spawn()
                    .context("could not start the stream worker")?
            }
        };
        let mut stdin: Option<Box<dyn Write + Send>> = child
            .stdin
            .take()
            .map(|stdin| Box::new(stdin) as Box<dyn Write + Send>);
        let stdout = child.stdout.take();
        let line = serde_json::to_string(job)?;
        if let Some(stdin) = stdin.as_mut() {
            writeln!(stdin, "{line}").context("could not reach the stream worker")?;
        }
        let (reports, receiver) = mpsc::unbounded_channel();
        let unexpected = job.unexpected();
        let child = Arc::new(Mutex::new(child));
        let mut last = Last::new(job);
        let waited = child.clone();
        let saving = Arc::new(AtomicUsize::new(0));
        let saved = saving.clone();
        // The caller's, so a test's logger hears this thread too.
        let dispatch = tracing::dispatcher::get_default(Clone::clone);
        std::thread::Builder::new()
            .name("backcord-stream-reports".into())
            .spawn(move || {
                let _logging = tracing::dispatcher::set_default(&dispatch);
                let mut ended = false;
                let mut stdout = stdout.map(BufReader::new);
                let mut line = String::new();
                while stdout
                    .as_mut()
                    .is_some_and(|stdout| next_report(stdout, &mut line, LONGEST_REPORT))
                {
                    if line == crate::frames::FRAME_LINE {
                        crate::picture::frame_made();
                        continue;
                    }
                    match serde_json::from_str::<Report>(&line) {
                        Ok(report) => {
                            ended |= matches!(report, Report::Ended { .. });
                            last.saw(&report);
                            let clipped = matches!(report, Report::Clipped { .. });
                            // It says so of a clip asked for, or not at all.
                            if clipped && saved.load(Ordering::Relaxed) == 0 {
                                tracing::warn!("the stream worker saved a clip nobody asked for");
                                continue;
                            }
                            if reports.send(report).is_err() {
                                return;
                            }
                            if clipped {
                                saved.fetch_sub(1, Ordering::Relaxed);
                            }
                        }
                        Err(error) => tracing::warn!(%error, "unknown stream worker report"),
                    }
                }
                if !ended {
                    last.log(exited(&waited));
                    let _ = reports.send(Report::Ended {
                        error: Some(unexpected.into()),
                    });
                }
            })
            .context("could not start the stream worker")?;
        Ok((
            Self {
                child: Some(child),
                stdin,
                _media: None,
                _recorded: None,
                saving,
            },
            receiver,
        ))
    }
}

/// The longest line a worker reports: a screen's picture, as text, fits.
const LONGEST_REPORT: u64 = 64 << 20;

/// Reads a worker's next report into `line`, without its line's end; false
/// once there are no more. The worker decodes what others send: a line that
/// goes on past `most` bytes is where its reports end, rather than kept.
fn next_report(reports: &mut impl BufRead, line: &mut String, most: u64) -> bool {
    line.clear();
    let read = std::io::Read::take(&mut *reports, most).read_line(line);
    let whole = line.ends_with('\n') || (line.len() as u64) < most;
    line.truncate(line.trim_end_matches(['\r', '\n']).len());
    whole && read.is_ok_and(|read| read > 0)
}

/// A worker with no job yet: BACKCORD's file starting again took about
/// 80 ms on Windows, a wait a video needn't have. It's started while the
/// pointer is on a video's poster ([`Worker::warm`]), waits for its job
/// line as any worker does, and goes after [`SPARE_LIFE`] unused.
struct Spare {
    worker: Mutex<Option<(Child, Instant)>>,
}

/// How long a spare worker waits for a video before it goes.
const SPARE_LIFE: Duration = Duration::from_secs(60);

static SPARE: Spare = Spare::new();

impl Spare {
    const fn new() -> Self {
        Self {
            worker: Mutex::new(None),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<(Child, Instant)>> {
        self.worker
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Starts a worker with `start` unless one waits, fresh enough to
    /// outlast the pointer resting on the poster; says when it started one.
    fn warm(&self, start: impl FnOnce() -> Result<Child>) -> Option<Instant> {
        let mut spare = self.lock();
        if let Some((child, since)) = spare.as_mut()
            && since.elapsed() < SPARE_LIFE / 2
            && matches!(child.try_wait(), Ok(None))
        {
            return None;
        }
        let child = start()
            .inspect_err(|error| {
                tracing::debug!(error = format!("{error:#}"), "no spare stream worker");
            })
            .ok()?;
        let since = Instant::now();
        if let Some((old, _)) = spare.replace((child, since)) {
            retire(old);
        }
        Some(since)
    }

    /// The worker waiting, if it still runs and isn't too old.
    fn take(&self) -> Option<Child> {
        let (mut child, since) = self.lock().take()?;
        if since.elapsed() < SPARE_LIFE && matches!(child.try_wait(), Ok(None)) {
            Some(child)
        } else {
            retire(child);
            None
        }
    }

    /// Lets the worker started at `since` go, if it still waits.
    fn expire(&self, since: Instant) {
        let mut spare = self.lock();
        if spare.as_ref().is_some_and(|(_, started)| *started == since)
            && let Some((child, _)) = spare.take()
        {
            retire(child);
        }
    }
}

/// Ends a worker that never had a job: its input closes, so it reads no
/// job and ends; waiting on it, off the caller's thread, frees it.
fn retire(mut child: Child) {
    drop(child.stdin.take());
    drop(child.stdout.take());
    let _ = std::thread::Builder::new()
        .name("backcord-stream-spare".into())
        .spawn(move || {
            let _ = child.wait();
        });
}

/// A worker process, its input and reports piped, without its job.
fn worker_command() -> Result<Command> {
    // Tests run from their own binary, so they name BACKCORD's.
    let program = match std::env::var_os("BACKCORD_STREAM_WORKER") {
        Some(program) => PathBuf::from(program),
        None => running_backcord()?,
    };
    let mut command = Command::new(program);
    command
        .arg(ARGUMENT)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(crate::logging::for_worker());
    if crate::picture::wakes_for_frames() {
        command.env(FRAME_LINES, "1");
    }
    // A stream goes the way the call does: the proxy, the encrypted DNS and
    // Voice Relay.
    match backcord_discord::net::for_worker() {
        Some(network) => command.env(backcord_discord::net::WORKER_ENV, network),
        None => command.env_remove(backcord_discord::net::WORKER_ENV),
    };
    Ok(command)
}

/// The BACKCORD that's running, to start as the worker. On Linux that's
/// `/proc/self/exe`, which still opens after a rebuild or an update replaced
/// BACKCORD's file, where its path names a deleted file; it also keeps the worker
/// the same version as the window it talks to.
pub fn running_backcord() -> Result<PathBuf> {
    if cfg!(target_os = "linux") {
        return Ok(PathBuf::from("/proc/self/exe"));
    }
    std::env::current_exe().context("could not find BACKCORD to start streaming")
}

/// What a worker's reports last said about its job, to log if it ends
/// without saying why.
struct Last {
    job: &'static str,
    /// The encoder's engine and codec, once a share reports how it goes out.
    encoder: Option<(String, String)>,
    /// The size reported, or the size the job fits in until one is.
    size: (u32, u32),
    reported: bool,
}

impl Last {
    fn new(job: &Job) -> Self {
        Self {
            job: job.kind(),
            encoder: None,
            size: job.bounds(),
            reported: false,
        }
    }

    fn saw(&mut self, report: &Report) {
        match report {
            Report::Sharing { width, height } | Report::Opened { width, height, .. } => {
                (self.size, self.reported) = ((*width, *height), true);
            }
            Report::Sending(stats) => {
                (self.size, self.reported) = ((stats.width, stats.height), true);
                self.encoder = Some((stats.engine.clone(), stats.codec.clone()));
            }
            _ => {}
        }
    }

    /// Warns that the worker ended without a [`Report::Ended`], and how.
    /// What it wrote to standard error before that is already in the log,
    /// through [`crate::logging::for_worker`].
    fn log(&self, exit: String) {
        let (width, height) = self.size;
        let (engine, codec) = self
            .encoder
            .as_ref()
            .map_or(("unknown", "unknown"), |(engine, codec)| {
                (engine.as_str(), codec.as_str())
            });
        let size = if self.reported {
            format!("{width}x{height}")
        } else {
            format!("up to {width}x{height}")
        };
        tracing::warn!(
            job = self.job,
            engine,
            codec,
            size,
            exit,
            "the stream worker ended without saying why"
        );
    }
}

/// How the worker ended, once its output closed: it has exited by then, or
/// is about to.
fn exited(child: &Mutex<Child>) -> String {
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        let waited = child.lock().map(|mut child| child.try_wait());
        match waited {
            Ok(Ok(Some(status))) => return how(status),
            Ok(Ok(None)) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Ok(Ok(None)) => return "still running".into(),
            Ok(Err(error)) => return format!("unknown ({error})"),
            Err(_) => return "unknown".into(),
        }
    }
}

/// An exit status for the log: the signal that killed it on Unix, such as
/// `signal=11 (SIGSEGV)`, or its exit code.
fn how(status: ExitStatus) -> String {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            let core = if status.core_dumped() {
                ", core dumped"
            } else {
                ""
            };
            return match signal_name(signal) {
                Some(name) => format!("signal={signal} ({name}{core})"),
                None => format!("signal={signal}{core}"),
            };
        }
    }
    match status.code() {
        // Windows reports a crash as an NTSTATUS code, such as 0xC0000005
        // for an access violation.
        #[cfg(windows)]
        Some(code) if code < 0 => format!("code={code} ({:#010X})", code as u32),
        Some(code) => format!("code={code}"),
        None => status.to_string(),
    }
}

/// The name of a signal that commonly ends a process.
#[cfg(unix)]
fn signal_name(signal: i32) -> Option<&'static str> {
    Some(match signal {
        1 => "SIGHUP",
        2 => "SIGINT",
        3 => "SIGQUIT",
        4 => "SIGILL",
        5 => "SIGTRAP",
        6 => "SIGABRT",
        #[cfg(target_os = "linux")]
        7 => "SIGBUS",
        #[cfg(not(target_os = "linux"))]
        10 => "SIGBUS",
        8 => "SIGFPE",
        9 => "SIGKILL",
        11 => "SIGSEGV",
        13 => "SIGPIPE",
        15 => "SIGTERM",
        _ => return None,
    })
}

impl Drop for Worker {
    fn drop(&mut self) {
        if let Some(mut stdin) = self.stdin.take() {
            let _ = writeln!(stdin, "stop");
        }
        // In this process, the job stops at the line and its pipe closing.
        let Some(child) = self.child.take() else {
            return;
        };
        // Its lanes go once it's done with them.
        let media = self._media.take();
        let saving = self.saving.clone();
        let _ = std::thread::Builder::new()
            .name("backcord-stream-stop".into())
            .spawn(move || {
                end(&child, &saving);
                drop(media);
            });
    }
}

/// How long a worker told to stop has before it's ended, and one still
/// saving a clip.
const STOP_WAIT: Duration = Duration::from_secs(2);
const SAVE_WAIT: Duration = Duration::from_secs(120);

/// Waits for a worker told to stop, off the call's thread, and ends one
/// that doesn't.
fn end(child: &Mutex<Child>, saving: &AtomicUsize) {
    // The worker checks for the stop between frames.
    let told = Instant::now();
    loop {
        // Locked for a look at a time: its reports' thread asks too.
        let Ok(mut child) = child.lock() else {
            return;
        };
        if !matches!(child.try_wait(), Ok(None)) {
            return;
        }
        let most = if saving.load(Ordering::Relaxed) > 0 {
            SAVE_WAIT
        } else {
            STOP_WAIT
        };
        if told.elapsed() >= most {
            tracing::warn!("the stream worker didn't stop; ending it");
            let _ = child.kill();
            let _ = child.wait();
            return;
        }
        drop(child);
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_report_that_never_ends_isnt_kept() {
        let mut reports: &[u8] = b"one\r\n\ntwo";
        let mut line = String::new();
        for expected in ["one", "", "two"] {
            assert!(next_report(&mut reports, &mut line, 8));
            assert_eq!(line, expected);
        }
        assert!(!next_report(&mut reports, &mut line, 8), "their end");
        let mut reports: &[u8] = b"a line of more\n";
        assert!(!next_report(&mut reports, &mut line, 8));
    }

    /// A threaded decoder hands pictures back frames late: each takes the
    /// oldest frame's time; the RTP clock is followed past wrapping, and a
    /// jump starts it over.
    #[test]
    fn a_streams_pictures_take_their_frames_times() {
        let mut film = Film::default();
        let start = u32::MAX - 3000;
        for n in 0..3 {
            film.decoding(start.wrapping_add(n * 1500));
        }
        assert_eq!(film.shown(), Some((0, true)));
        assert_eq!(film.shown(), Some((16_666, false)));
        film.decoding(start.wrapping_add(4500));
        assert_eq!(film.shown(), Some((33_333, false)), "past wrapping");
        assert_eq!(film.shown(), Some((50_000, false)));
        assert_eq!(film.shown(), None, "no frame waiting");
        film.decoding(start.wrapping_add(4500 + 5 * 90_000));
        assert_eq!(film.shown().map(|(_, restart)| restart), Some(true));
        // Two pictures let go of for a third: it still has its own time.
        let mut film = Film::default();
        for n in 0..4 {
            film.decoding(n * 1500);
        }
        assert_eq!(film.shown(), Some((0, true)));
        film.skip(2);
        assert_eq!(film.shown(), Some((50_000, false)));
    }

    /// A clip asked for in the same breath as the stream's end is still
    /// answered for.
    #[test]
    fn a_clip_asked_for_as_the_stream_ends_is_saved() {
        let folder = tempfile::tempdir().unwrap();
        let clips = crate::clips::Recorder::new(5);
        let (controls, received) = channel::channel();
        controls.send(Control::Volume(1.0)).unwrap();
        controls
            .send(Control::Clip(folder.path().join("last.mp4")))
            .unwrap();
        last_clips(&received, &clips);
        assert_eq!(clips.finish().len(), 1);
    }
    use super::*;

    /// A worker started while the pointer is on a video waits for its job,
    /// is taken once, and one that ended or expired isn't.
    #[cfg(unix)]
    #[test]
    fn a_spare_worker_waits_for_the_next_video() {
        let spare = Spare::new();
        let start = |script: &'static str| {
            move || {
                Command::new("sh")
                    .args(["-c", script])
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .spawn()
                    .context("no shell")
            }
        };
        let echo = start("read job; echo \"$job\"");
        assert!(spare.warm(echo).is_some());
        // A fresh one waiting stays.
        assert!(spare.warm(|| panic!("started another")).is_none());
        let mut child = spare.take().expect("the spare");
        assert!(spare.take().is_none(), "taken once");
        writeln!(child.stdin.as_mut().unwrap(), "play").unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        assert_eq!(line, "play\n");
        child.wait().unwrap();

        let since = spare.warm(echo).unwrap();
        spare.expire(since);
        assert!(spare.take().is_none(), "expired");

        spare.warm(start("exit 0")).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert!(spare.take().is_none(), "it ended");
    }

    /// A share's worker is held to its own limit, one that decodes to the
    /// stricter; BACKCORD doing a job itself ([`Worker::inside`]) to none.
    #[test]
    fn only_a_workers_own_process_is_limited() {
        let share = Job::Share {
            source: Source::Blank,
            frames: PathBuf::new(),
            width: 3840,
            height: 2160,
            fps: 60,
            effort: Effort::Light,
            hardware: true,
            cursor: true,
            media: None,
            clips: 0,
            sound: None,
            bitrate: None,
            decodes: false,
        };
        let play = Job::Play {
            file: PathBuf::new(),
            size: None,
            frames: PathBuf::new(),
            width: 16,
            height: 16,
            speakers: None,
            volume: 1.0,
            media: None,
            hardware: false,
        };
        assert_eq!(limits(&share, true), Some(Limits::Share));
        assert_eq!(limits(&play, true), Some(Limits::Video));
        assert_eq!(limits(&Job::Prove, true), None);
        for job in [share, play, Job::Prove] {
            assert_eq!(limits(&job, false), None, "{}", job.kind());
        }
        assert!(
            !OWN_PROCESS.load(Ordering::Relaxed),
            "only a worker's start says so"
        );
    }

    /// A worker that dies without a [`Report::Ended`] logs a warning with
    /// how it ended and the job it had, and the UI still gets the popup's
    /// error.
    #[cfg(unix)]
    #[test]
    fn a_worker_that_dies_says_how() {
        use std::os::unix::fs::PermissionsExt;
        let directory = tempfile::tempdir().unwrap();
        let died = |script: &str| {
            let worker = directory.path().join("worker");
            std::fs::write(&worker, format!("#!/bin/sh\nread job\n{script}\n")).unwrap();
            std::fs::set_permissions(&worker, std::fs::Permissions::from_mode(0o755)).unwrap();
            let logged = Arc::new(Mutex::new(Vec::new()));
            let writer = logged.clone();
            let logger = tracing_subscriber::fmt()
                .with_ansi(false)
                .with_writer(move || Logged(writer.clone()))
                .finish();
            let _logging = tracing::subscriber::set_default(logger);
            // SAFETY: only this test starts a worker and reads the variable,
            // and no test running beside it changes the environment.
            unsafe { std::env::set_var("BACKCORD_STREAM_WORKER", &worker) };
            let (worker, mut reports) = Worker::start(&Job::Glance {
                screens: vec![],
                windows: vec![],
                width: 320,
                height: 180,
                live: false,
            })
            .unwrap();
            assert_eq!(
                reports.blocking_recv(),
                Some(Report::Ended {
                    error: Some("Screen sharing stopped unexpectedly.".into())
                })
            );
            drop(worker);
            String::from_utf8(logged.lock().unwrap().clone()).unwrap()
        };

        // No core file: the shell's would be in the way.
        let log = died("ulimit -c 0; kill -SEGV $$");
        assert!(log.contains("WARN"), "{log}");
        assert!(
            log.contains("the stream worker ended without saying why"),
            "{log}"
        );
        assert!(log.contains("exit=\"signal=11 (SIGSEGV"), "{log}");
        assert!(log.contains("job=\"glance\""), "{log}");
        assert!(log.contains("size=\"up to 320x180\""), "{log}");
        assert!(log.contains("engine=\"unknown\""), "{log}");

        let log = died("exit 3");
        assert!(log.contains("exit=\"code=3\""), "{log}");
    }

    /// Collects a test's log.
    #[cfg(unix)]
    struct Logged(Arc<Mutex<Vec<u8>>>);

    #[cfg(unix)]
    impl Write for Logged {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[cfg(unix)]
    #[test]
    fn says_which_signal_ended_it() {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(how(ExitStatus::from_raw(11)), "signal=11 (SIGSEGV)");
        assert_eq!(
            how(ExitStatus::from_raw(6 | 0x80)),
            "signal=6 (SIGABRT, core dumped)"
        );
        assert_eq!(how(ExitStatus::from_raw(1 << 8)), "code=1");
    }

    /// The share menu's pictures come again only as they change, and stop
    /// with the menu; one that's gone is let go, the rest go on.
    #[test]
    fn live_glances_report_only_what_changed() {
        let stop = AtomicBool::new(false);
        let (mut taken, mut reported) = (Vec::new(), Vec::new());
        let mut take = |id: u64, window: bool, first: bool| -> Result<Option<Glanced>> {
            taken.push((id, window, first));
            let round = taken.iter().filter(|(taken, ..)| *taken == id).count();
            match id {
                // Still, moving, and gone after its first.
                1 => Ok(Some((1, 1, vec![7; 4]))),
                2 => {
                    if round == 3 {
                        stop.store(true, Ordering::Relaxed);
                    }
                    Ok(Some((1, 1, vec![round as u8; 4])))
                }
                _ if round == 1 => Ok(Some((1, 1, vec![9; 4]))),
                _ => Err(anyhow!("gone")),
            }
        };
        glance_rounds(
            vec![(1, false), (3, true), (2, true)],
            Some(Duration::ZERO),
            &stop,
            &mut take,
            &mut |report| {
                if let Report::Screen { id, .. } = report {
                    reported.push(id);
                }
            },
        );
        assert_eq!(reported, [1, 3, 2, 2, 2]);
        assert_eq!(taken.iter().filter(|(id, ..)| *id == 3).count(), 2);
        assert!(taken.iter().take(3).all(|(.., first)| *first));
        assert!(taken.iter().skip(3).all(|(.., first)| !*first));

        // Once each where they aren't live.
        stop.store(false, Ordering::Relaxed);
        let mut count = 0;
        let mut take = |_: u64, _: bool, _: bool| -> Result<Option<Glanced>> {
            count += 1;
            Ok(None)
        };
        glance_rounds(vec![(1, false)], None, &stop, &mut take, &mut |_| {});
        assert_eq!(count, 1);
    }

    /// Where the worker can't start, the job runs in this process, and
    /// stopping it ends it.
    #[test]
    fn a_job_runs_inside_when_no_worker_starts() {
        let (worker, mut reports) = Worker::inside(&Job::Glance {
            screens: vec![],
            windows: vec![],
            width: 32,
            height: 18,
            live: false,
        })
        .unwrap();
        drop(worker);
        loop {
            match reports.blocking_recv() {
                Some(Report::Ended { .. }) => break,
                Some(_) => {}
                None => panic!("it ended without saying so"),
            }
        }
    }

    #[test]
    fn the_worker_is_the_running_backcord() {
        // Here that's the test binary, which lists its tests and exits.
        let program = running_backcord().unwrap();
        let status = std::process::Command::new(program)
            .args(["--list", "--format", "terse"])
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(status.success());
    }

    #[test]
    fn a_video_file_goes_to_the_worker_by_its_path() {
        let source = Source::File(PathBuf::from("/videos/trailer.mp4"));
        let line = serde_json::to_string(&source).unwrap();
        assert_eq!(serde_json::from_str::<Source>(&line).unwrap(), source);
    }

    #[test]
    fn fits_frames_with_even_sizes() {
        assert_eq!(fit(1920, 1080, 1280, 720), (1280, 720));
        assert_eq!(fit(3440, 1440, 1280, 720), (1280, 534));
        assert_eq!(fit(801, 601, 1280, 720), (800, 600), "never larger");
    }

    #[test]
    fn a_resolution_keeps_its_lines_on_a_wide_screen() {
        let at = |resolution, (width, height)| {
            let (max_width, max_height) = bounds(resolution);
            fit(width, height, max_width, max_height)
        };
        assert_eq!(at(Resolution::P1080, (1920, 1080)), (1920, 1080));
        assert_eq!(at(Resolution::P1080, (2560, 1440)), (1920, 1080));
        // Two 1080p screens side by side, or a 32:9 one: 1080 lines, not 540.
        assert_eq!(at(Resolution::P1080, (3840, 1080)), (3840, 1080));
        assert_eq!(at(Resolution::P1080, (5120, 1440)), (3840, 1080));
        assert_eq!(at(Resolution::P1080, (3440, 1440)), (2580, 1080));
        assert_eq!(at(Resolution::P720, (3840, 1080)), (2560, 720));
        assert_eq!(at(Resolution::Source, (3840, 2160)), (3840, 2160));
        // A tall window fits the lines.
        assert_eq!(at(Resolution::P720, (1080, 1920)), (404, 720));
    }

    /// With the GPU, AV1 and H265 before H264 where they open, and an
    /// encoder for the first; without it, H264 alone, on x264.
    #[test]
    fn the_cursor_choice_reaches_the_worker_and_its_controls() {
        let hidden = StreamQuality {
            cursor: false,
            ..StreamQuality::default()
        };
        let job = share_job(
            Source::TestPattern,
            PathBuf::from("frames"),
            hidden,
            false,
            None,
        );
        assert!(matches!(job, Job::Share { cursor: false, .. }));
        let shown = share_job(
            Source::TestPattern,
            PathBuf::from("frames"),
            StreamQuality::default(),
            false,
            None,
        );
        assert!(matches!(shown, Job::Share { cursor: true, .. }));
        assert!(matches!(
            quality_control(hidden),
            Control::Quality { cursor: false, .. }
        ));
        // A job or control from before there was a choice shows it.
        let line = r#"{"share":{"source":"screen","frames":"f","width":2,"height":2,"fps":30}}"#;
        assert!(matches!(
            serde_json::from_str::<Job>(line).unwrap(),
            Job::Share { cursor: true, .. }
        ));
        let line = r#"{"quality":{"width":2,"height":2,"fps":30,"effort":"light"}}"#;
        assert!(matches!(
            serde_json::from_str::<Control>(line).unwrap(),
            Control::Quality { cursor: true, .. }
        ));
    }

    /// The worker is another process: the sound chosen goes with its job,
    /// and a job from before it did leaves the worker's own.
    #[test]
    fn the_sound_chosen_goes_to_the_worker() {
        let job = share_job(
            Source::TestPattern,
            PathBuf::from("frames"),
            StreamQuality::default(),
            false,
            None,
        );
        assert!(matches!(job, Job::Share { sound: Some(_), .. }));
        let line = r#"{"share":{"source":"screen","frames":"f","width":2,"height":2,"fps":30}}"#;
        assert!(matches!(
            serde_json::from_str::<Job>(line).unwrap(),
            Job::Share {
                sound: None,
                bitrate: None,
                ..
            }
        ));
        let muted = Control::Sound(SharedSound {
            on: false,
            app: Some("Spotify".into()),
        });
        let line = serde_json::to_string(&muted).unwrap();
        assert_eq!(serde_json::from_str::<Control>(&line).unwrap(), muted);
    }

    /// Speakers chosen in the call reach a watching worker, the default
    /// ones as well.
    #[test]
    fn the_speakers_chosen_go_to_the_worker() {
        for speakers in [Some("{0.0.0}.{1}".to_owned()), None] {
            let chosen = Control::Speakers(speakers);
            let line = serde_json::to_string(&chosen).unwrap();
            assert_eq!(serde_json::from_str::<Control>(&line).unwrap(), chosen);
        }
    }

    /// Who talks in the call is heard in BACKCORD's process alone: how far
    /// the stream goes down is said to the worker.
    #[test]
    fn attenuation_goes_to_the_worker() {
        let (mut reader, writer) = std::io::pipe().unwrap();
        let mut worker = Worker {
            child: None,
            stdin: Some(Box::new(writer)),
            _media: None,
            _recorded: None,
            saving: Arc::default(),
        };
        worker.lower(80).unwrap();
        worker.lower(0).unwrap();
        drop(worker);
        let mut said = String::new();
        std::io::Read::read_to_string(&mut reader, &mut said).unwrap();
        let said: Vec<Control> = said
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect();
        assert_eq!(said[..2], [Control::Lower(80), Control::Lower(0)]);
    }

    #[test]
    fn only_a_change_that_needs_it_captures_again() {
        let screen = Source::Screen;
        let camera = Source::Camera("cam".into());
        let film = Source::File(PathBuf::from("film.mp4"));
        for source in [&screen, &camera, &film] {
            assert!(captured_again(source, true, false, false, true), "resized");
            assert!(!captured_again(source, false, false, false, false));
        }
        // Another frame rate: a camera alone films anew.
        assert!(captured_again(&camera, false, true, false, false));
        assert!(!captured_again(&screen, false, true, false, false));
        assert!(!captured_again(&film, false, true, false, false));
        // The pointer: only what has one, and not through the portal.
        assert!(captured_again(&screen, false, false, true, false));
        assert!(!captured_again(&screen, false, false, true, true));
        assert!(!captured_again(&film, false, false, true, false));
        assert!(!captured_again(&camera, false, false, true, false));
    }

    #[test]
    fn a_shared_file_keeps_to_the_streams_frame_rate() {
        let start = Instant::now();
        let sent = |file: u64, fps: u32| {
            let mut next = None;
            (0..file * 2)
                .filter(|frame| {
                    let at = start + Duration::from_millis(frame * 1000 / file);
                    paced(&mut next, at, fps)
                })
                .count()
        };
        assert_eq!(sent(60, 30), 60, "two seconds at 30");
        assert_eq!(sent(60, 60), 120);
        assert_eq!(sent(25, 60), 50, "all of a slower file's");
        assert!((47..=50).contains(&sent(60, 24)));
    }

    #[test]
    fn hiding_the_cursor_captures_what_is_shared_again() {
        let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
        let (controls, received) = channel::channel();
        let mut sink = Sink {
            veil: None,
            clips: crate::clips::Recorder::new(0),
            writer: Writer::open(&frames.path().unwrap()).unwrap(),
            controls: received,
            server: None,
            sound: false,
            video: None,
            fps: 30,
            effort: Effort::Light,
            hardware: false,
            decodes: false,
            started: Instant::now(),
            streaming: false,
            preview_due: None,
            thumbnail: None,
            lost: None,
            reopen: false,
            requested: None,
            previewed: None,
            window: None,
            media_only: false,
            blur: false,
            cursor: true,
            recapture: false,
            media: None,
            prepared: None,
            unsent: 0,
        };
        // The same quality again changes nothing.
        controls
            .send(quality_control(StreamQuality::default()))
            .unwrap();
        sink.check(&mut |_| {}).unwrap();
        assert!(!sink.recapture);
        controls
            .send(quality_control(StreamQuality {
                cursor: false,
                ..StreamQuality::default()
            }))
            .unwrap();
        sink.check(&mut |_| {}).unwrap();
        assert!(sink.recapture);
        assert!(!sink.cursor);
    }

    #[test]
    fn the_blank_stream_keeps_one_frame_a_second() {
        let frames = Frames::create(BLANK_SIZE, BLANK_SIZE).unwrap();
        let (controls, received) = channel::channel();
        let mut sink = Sink {
            veil: None,
            clips: crate::clips::Recorder::new(0),
            writer: Writer::open(&frames.path().unwrap()).unwrap(),
            controls: received,
            server: None,
            sound: false,
            video: None,
            fps: 1,
            effort: Effort::Light,
            hardware: false,
            decodes: false,
            started: Instant::now(),
            streaming: false,
            preview_due: None,
            thumbnail: None,
            lost: None,
            reopen: false,
            requested: None,
            previewed: None,
            window: None,
            media_only: false,
            blur: false,
            cursor: true,
            recapture: false,
            media: None,
            prepared: None,
            unsent: 0,
        };
        controls
            .send(quality_control(StreamQuality {
                fps: 60,
                ..StreamQuality::default()
            }))
            .unwrap();
        sink.check_blank(&mut |_| {}).unwrap();
        assert_eq!(sink.fps, 1);
        assert!(!sink.reopen);
        assert_eq!(sink.requested, None);
    }

    #[test]
    fn offers_the_gpus_codecs_first() {
        let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
        let (_controls, received) = channel::channel();
        let mut sink = Sink {
            veil: None,
            clips: crate::clips::Recorder::new(0),
            writer: Writer::open(&frames.path().unwrap()).unwrap(),
            controls: received,
            server: None,
            sound: false,
            video: None,
            fps: 30,
            effort: Effort::Light,
            decodes: false,
            hardware: true,
            started: Instant::now(),
            streaming: false,
            preview_due: None,
            thumbnail: None,
            lost: None,
            reopen: false,
            requested: None,
            previewed: None,
            window: None,
            media_only: false,
            blur: false,
            cursor: true,
            recapture: false,
            media: None,
            prepared: None,
            unsent: 0,
        };
        let (offers, encoder) = sink.offers(320, 180).unwrap();
        eprintln!("offering {offers:?}, encoding with {}", encoder.engine());
        assert_eq!(offers.last(), Some(&Codec::H264));
        let mut order = [Codec::Av1, Codec::H265, Codec::H264].iter();
        assert!(
            offers.iter().all(|codec| order.any(|next| next == codec)),
            "in order"
        );
        assert_eq!(encoder.codec(), offers[0]);
        sink.hardware = false;
        let (offers, encoder) = sink.offers(320, 180).unwrap();
        assert_eq!((offers, encoder.engine()), (vec![Codec::H264], "x264"));
    }

    #[test]
    fn previews_what_it_sends_at_a_smaller_size() {
        let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
        let (_controls, received) = channel::channel();
        let mut sink = Sink {
            veil: None,
            clips: crate::clips::Recorder::new(0),
            writer: Writer::open(&frames.path().unwrap()).unwrap(),
            controls: received,
            server: None,
            sound: false,
            video: None,
            fps: 30,
            effort: Effort::Light,
            hardware: false,
            decodes: false,
            started: Instant::now(),
            streaming: false,
            preview_due: None,
            thumbnail: None,
            lost: None,
            reopen: false,
            requested: None,
            previewed: None,
            window: None,
            media_only: false,
            blur: false,
            cursor: true,
            recapture: false,
            media: None,
            prepared: None,
            unsent: 0,
        };
        // A 1080p picture, mid-grey: luma and chroma halfway.
        let mut picture = I420Buffer::new(SHARE_WIDTH, SHARE_HEIGHT);
        let (y, u, v) = picture.data_mut();
        y.fill(126);
        u.fill(128);
        v.fill(128);
        sink.frame(&mut picture, Instant::now()).unwrap();
        let (width, height, first) = frames
            .take(|width, height, pixels| (width, height, pixels[..4].to_vec()))
            .unwrap();
        assert_eq!((width, height), (PREVIEW_WIDTH, PREVIEW_HEIGHT));
        assert!(
            first[..3].iter().all(|&level| level.abs_diff(128) < 4),
            "{first:?}"
        );
        assert_eq!(first[3], 255);
        assert!(
            sink.prepared.is_none(),
            "going live waits for the first frame, which opens no encoder"
        );
        sink.frame(&mut picture, Instant::now()).unwrap();
        let (offers, encoder) = sink
            .prepared
            .take()
            .expect("opened while Discord names the server");
        assert_eq!(offers, [Codec::H264]);
        assert_eq!(encoder.size(), (SHARE_WIDTH, SHARE_HEIGHT));
    }

    #[test]
    fn switches_to_the_last_source_asked_for() {
        let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
        let (controls, received) = channel::channel();
        let mut sink = Sink {
            veil: None,
            clips: crate::clips::Recorder::new(0),
            writer: Writer::open(&frames.path().unwrap()).unwrap(),
            controls: received,
            server: None,
            sound: false,
            video: None,
            fps: 30,
            effort: Effort::Light,
            hardware: false,
            decodes: false,
            started: Instant::now(),
            streaming: false,
            preview_due: None,
            thumbnail: None,
            lost: None,
            reopen: false,
            requested: None,
            previewed: None,
            window: None,
            media_only: false,
            blur: false,
            cursor: true,
            recapture: false,
            media: None,
            prepared: None,
            unsent: 0,
        };
        let mut report = |_| {};
        assert_eq!(sink.check(&mut report).unwrap(), None);
        controls.send(Control::Switch(Source::Display(1))).unwrap();
        controls.send(Control::Switch(Source::Window(2))).unwrap();
        assert_eq!(sink.check(&mut report).unwrap(), Some(Source::Window(2)));
        assert_eq!(sink.check(&mut report).unwrap(), None);
    }

    #[test]
    fn a_video_file_shares_only_backcords_media_until_a_screen_follows() {
        let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
        let (_controls, received) = channel::channel();
        let mut sink = Sink {
            veil: None,
            clips: crate::clips::Recorder::new(0),
            writer: Writer::open(&frames.path().unwrap()).unwrap(),
            controls: received,
            server: None,
            sound: true,
            video: None,
            fps: 30,
            effort: Effort::Light,
            hardware: false,
            decodes: false,
            started: Instant::now(),
            streaming: false,
            preview_due: None,
            thumbnail: None,
            lost: None,
            reopen: false,
            requested: None,
            previewed: None,
            window: None,
            media_only: false,
            blur: false,
            cursor: true,
            recapture: false,
            media: None,
            prepared: None,
            unsent: 0,
        };
        sink.sound_of(&Source::File(PathBuf::from("/videos/trailer.mp4")));
        assert!(sink.media_only);
        sink.sound_of(&Source::Display(1));
        assert!(!sink.media_only, "a screen's applications are heard again");
        sink.sound_of(&Source::Window(2));
        assert_eq!((sink.window, sink.media_only), (Some(2), false));
    }

    #[test]
    fn previews_a_stream_once_its_picture_shows() {
        let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
        let (_controls, received) = channel::channel();
        let mut sink = Sink {
            veil: None,
            clips: crate::clips::Recorder::new(0),
            writer: Writer::open(&frames.path().unwrap()).unwrap(),
            controls: received,
            server: None,
            sound: false,
            video: None,
            fps: 30,
            effort: Effort::Light,
            hardware: false,
            decodes: false,
            started: Instant::now(),
            streaming: false,
            preview_due: Some(Instant::now()),
            thumbnail: None,
            lost: None,
            reopen: false,
            requested: None,
            previewed: None,
            window: None,
            media_only: false,
            blur: false,
            cursor: true,
            recapture: false,
            media: None,
            prepared: None,
            unsent: 0,
        };
        let mut picture = I420Buffer::new(SHARE_WIDTH, SHARE_HEIGHT);
        let (y, u, v) = picture.data_mut();
        y.fill(16);
        u.fill(128);
        v.fill(128);
        sink.frame(&mut picture, Instant::now()).unwrap();
        assert_eq!(sink.thumbnail, None, "not while the screen is black");
        picture.data_mut().0.fill(126);
        sink.frame(&mut picture, Instant::now()).unwrap();
        let thumbnail = sink.thumbnail.take().expect("a preview");
        let jpeg = thumbnail
            .strip_prefix("data:image/jpeg;base64,")
            .map(|data| {
                use base64::Engine;
                base64::engine::general_purpose::STANDARD
                    .decode(data)
                    .unwrap()
            })
            .unwrap();
        let shown = image::load_from_memory(&jpeg).unwrap();
        assert_eq!((shown.width(), shown.height()), (512, 288));
        sink.frame(&mut picture, Instant::now()).unwrap();
        assert_eq!(sink.thumbnail, None, "the next one comes minutes later");
    }

    /// Behind the game it shares, BACKCORD's own view of the stream isn't
    /// drawn, but for Discord's preview of it, until the window takes one.
    #[test]
    fn a_shared_screens_view_rests_while_nobody_sees_it() {
        let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
        let (_controls, received) = channel::channel();
        let mut sink = Sink {
            veil: None,
            clips: crate::clips::Recorder::new(0),
            writer: Writer::open(&frames.path().unwrap()).unwrap(),
            controls: received,
            server: None,
            sound: false,
            video: None,
            fps: 60,
            effort: Effort::Light,
            hardware: false,
            decodes: false,
            started: Instant::now(),
            streaming: false,
            preview_due: None,
            thumbnail: None,
            lost: None,
            reopen: false,
            requested: None,
            previewed: None,
            window: None,
            media_only: false,
            blur: false,
            cursor: true,
            recapture: false,
            media: None,
            prepared: None,
            unsent: 0,
        };
        let mut picture = I420Buffer::new(PREVIEW_WIDTH, PREVIEW_HEIGHT);
        let (y, u, v) = picture.data_mut();
        y.fill(126);
        u.fill(128);
        v.fill(128);
        sink.frame(&mut picture, Instant::now()).unwrap();
        assert!(sink.previewed.take().is_some());
        sink.writer.unread_for(Duration::from_secs(5));
        sink.frame(&mut picture, Instant::now()).unwrap();
        assert!(sink.previewed.is_none(), "not drawn");
        sink.preview_due = Some(Instant::now());
        sink.frame(&mut picture, Instant::now()).unwrap();
        assert!(sink.thumbnail.is_some(), "Discord's preview still goes out");
        sink.previewed = None;
        sink.writer.unread_for(Duration::from_secs(5));
        assert!(frames.take(|_, _, _| ()).is_some());
        sink.frame(&mut picture, Instant::now()).unwrap();
        assert!(sink.previewed.is_some(), "drawn once it's seen again");
        // With nothing new to take, the last one taken meanwhile is.
        let mut hidden = Some(picture);
        sink.previewed = None;
        sink.writer.unread_for(Duration::from_secs(5));
        sink.draw_hidden(&mut hidden);
        assert!(hidden.is_some() && sink.previewed.is_none(), "not yet");
        assert!(frames.take(|_, _, _| ()).is_some());
        sink.draw_hidden(&mut hidden);
        assert!(hidden.is_none() && sink.previewed.is_some());
    }

    #[test]
    fn a_clock_started_over_at_a_picture_not_made_is_the_nexts() {
        assert_eq!(filmed_after(None, Some((9, false))), Some((9, false)));
        let started_over = Some(Some((3, true)));
        assert_eq!(
            filmed_after(started_over, Some((9, false))),
            Some((9, true))
        );
        assert_eq!(filmed_after(started_over, None), None);
        assert_eq!(
            filmed_after(Some(Some((3, false))), Some((9, false))),
            Some((9, false))
        );
    }

    #[test]
    fn serves_a_test_pattern_until_stopped() {
        let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
        let job = Job::Share {
            source: Source::TestPattern,
            frames: frames.path().unwrap(),
            width: PREVIEW_WIDTH,
            height: PREVIEW_HEIGHT,
            fps: 60,
            effort: Effort::Light,
            hardware: false,
            cursor: true,
            media: None,
            clips: 0,
            sound: None,
            bitrate: None,
            decodes: false,
        };
        let (input, mut feed) = std::io::pipe().unwrap();
        writeln!(feed, "{}", serde_json::to_string(&job).unwrap()).unwrap();
        let (sender, reports) = std::sync::mpsc::channel();
        let serving = std::thread::spawn(move || {
            serve(Box::new(BufReader::new(input)), &mut |report| {
                sender.send(report).unwrap();
            });
        });
        assert_eq!(reports.recv().unwrap(), Report::Ready);
        assert_eq!(
            reports.recv().unwrap(),
            Report::Sharing {
                width: 640,
                height: 360
            }
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        let size = loop {
            if let Some(size) = frames.take(|width, height, pixels| (width, height, pixels.len())) {
                break size;
            }
            assert!(Instant::now() < deadline, "no frame arrived");
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(size, (640, 360, 640 * 360 * 4));
        writeln!(feed, "stop").unwrap();
        serving.join().unwrap();
        assert_eq!(reports.recv().unwrap(), Report::Ended { error: None });
    }

    #[test]
    fn shares_a_camera_until_stopped() {
        // SAFETY: tests that read this variable all set it the same way.
        unsafe { std::env::set_var("BACKCORD_CAMERA_TEST_PATTERN", "1") };
        let listed = shareable();
        let camera = listed
            .iter()
            .find(|listed| listed.title == "Test pattern")
            .expect("the test pattern camera is listed");
        let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
        let job = Job::Share {
            source: camera.source.clone(),
            frames: frames.path().unwrap(),
            width: PREVIEW_WIDTH,
            height: PREVIEW_HEIGHT,
            fps: 30,
            effort: Effort::Light,
            hardware: false,
            cursor: true,
            media: None,
            clips: 0,
            sound: None,
            bitrate: None,
            decodes: false,
        };
        let (input, mut feed) = std::io::pipe().unwrap();
        writeln!(feed, "{}", serde_json::to_string(&job).unwrap()).unwrap();
        let (sender, reports) = std::sync::mpsc::channel();
        let serving = std::thread::spawn(move || {
            serve(Box::new(BufReader::new(input)), &mut |report| {
                sender.send(report).unwrap();
            });
        });
        assert_eq!(reports.recv().unwrap(), Report::Ready);
        assert_eq!(
            reports.recv_timeout(Duration::from_secs(5)).unwrap(),
            Report::Sharing {
                width: 640,
                height: 360
            }
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        let size = loop {
            if let Some(size) = frames.take(|width, height, pixels| (width, height, pixels.len())) {
                break size;
            }
            assert!(Instant::now() < deadline, "no frame arrived");
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(size, (640, 360, 640 * 360 * 4));
        writeln!(feed, "stop").unwrap();
        serving.join().unwrap();
        assert_eq!(reports.recv().unwrap(), Report::Ended { error: None });
    }

    /// A video file of a picture for each of `colours`, 64 by 36, each
    /// shown for as many milliseconds as given with it.
    fn film(folder: &std::path::Path, colours: &[([u8; 3], u32)]) -> PathBuf {
        let mut gif = Vec::new();
        {
            let mut encoder = image::codecs::gif::GifEncoder::new(&mut gif);
            for &([red, green, blue], shows) in colours {
                encoder
                    .encode_frame(image::Frame::from_parts(
                        image::RgbaImage::from_pixel(64, 36, image::Rgba([red, green, blue, 255])),
                        0,
                        0,
                        image::Delay::from_numer_denom_ms(shows, 1),
                    ))
                    .unwrap();
            }
        }
        let picture = crate::chat::decode_picture(&gif, 64, 36).unwrap();
        let path = folder.join("film.webm");
        std::fs::write(&path, crate::clip::thumbnail(&picture).unwrap()).unwrap();
        path
    }

    /// The job sharing the video file at `path`, shown at `frames`.
    fn film_job(path: PathBuf, frames: &Frames, fps: u32) -> Job {
        Job::Share {
            source: Source::File(path),
            frames: frames.path().unwrap(),
            width: PREVIEW_WIDTH,
            height: PREVIEW_HEIGHT,
            fps,
            effort: Effort::Light,
            hardware: false,
            cursor: true,
            media: None,
            clips: 0,
            sound: None,
            bitrate: None,
            decodes: false,
        }
    }

    #[test]
    fn a_shared_file_goes_on_where_it_was_at_another_size() {
        let folder = tempfile::tempdir().unwrap();
        // Red for half a second, then blue for three.
        let mut colours = vec![([200, 20, 20], 500)];
        colours.extend((0..15).map(|step| ([20, 20, 150 + step * 5], 200)));
        let path = film(folder.path(), &colours);
        let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
        let job = film_job(path, &frames, 30);
        let (input, mut feed) = std::io::pipe().unwrap();
        writeln!(feed, "{}", serde_json::to_string(&job).unwrap()).unwrap();
        let serving = std::thread::spawn(move || {
            serve(Box::new(BufReader::new(input)), &mut |_| {});
        });
        // The next picture this wide: whether it's blue.
        let blue = |wide: u32| {
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                let seen = frames.take(|width, height, pixels| {
                    let middle = ((height / 2 * width + width / 2) * 4) as usize;
                    (width, pixels[middle + 2] > pixels[middle])
                });
                if let Some((width, blue)) = seen
                    && width == wide
                {
                    break blue;
                }
                assert!(Instant::now() < deadline, "no picture {wide} wide");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        assert!(!blue(64), "red at its start");
        while !blue(64) {}
        let smaller = Control::Quality {
            width: 32,
            height: 18,
            fps: 30,
            effort: Effort::Light,
            cursor: true,
        };
        writeln!(feed, "{}", serde_json::to_string(&smaller).unwrap()).unwrap();
        let went_on = blue(32);
        writeln!(feed, "stop").unwrap();
        serving.join().unwrap();
        assert!(went_on, "it started over");
    }

    #[test]
    fn a_shared_file_shorter_than_a_frame_plays_on() {
        let folder = tempfile::tempdir().unwrap();
        // Over long before the next picture may go, at two a second.
        let path = film(folder.path(), &[([200, 20, 20], 50), ([20, 20, 200], 50)]);
        let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
        let job = film_job(path, &frames, 2);
        let (input, mut feed) = std::io::pipe().unwrap();
        writeln!(feed, "{}", serde_json::to_string(&job).unwrap()).unwrap();
        let (sender, reports) = std::sync::mpsc::channel();
        let serving = std::thread::spawn(move || {
            serve(Box::new(BufReader::new(input)), &mut |report| {
                let _ = sender.send(report);
            });
        });
        let wait = Duration::from_secs(10);
        assert_eq!(reports.recv_timeout(wait).unwrap(), Report::Ready);
        assert_eq!(
            reports.recv_timeout(wait).unwrap(),
            Report::Sharing {
                width: 64,
                height: 36
            }
        );
        // Several times through, and the stream still goes on.
        let ended = reports.recv_timeout(Duration::from_secs(3));
        assert!(ended.is_err(), "{ended:?}");
        writeln!(feed, "stop").unwrap();
        serving.join().unwrap();
        assert_eq!(reports.recv().unwrap(), Report::Ended { error: None });
    }

    /// The portal picks where libwebrtc captures through it: in a Wayland
    /// session, and not on X11, as on XFCE, nor where no Wayland display is
    /// named, where libwebrtc captures through X11.
    #[test]
    fn the_portal_picks_only_in_a_wayland_session() {
        assert!(wayland_session(Some("wayland"), true));
        assert!(!wayland_session(Some("x11"), false));
        assert!(!wayland_session(Some("x11"), true));
        assert!(!wayland_session(Some("tty"), false));
        assert!(!wayland_session(None, true));
        assert!(!wayland_session(Some("wayland"), false));
    }

    #[test]
    fn a_screen_picture_survives_its_report_line() {
        let report = Report::Screen {
            id: 7,
            window: false,
            width: 2,
            height: 1,
            rgba: vec![255, 0, 0, 255, 0, 0, 255, 255],
        };
        let line = serde_json::to_string(&report).unwrap();
        assert!(line.contains(r#""rgba":"/wAA/wAA//8=""#), "{line}");
        assert_eq!(serde_json::from_str::<Report>(&line).unwrap(), report);
    }

    /// Takes a picture of each listed screen, as the share menu shows them.
    /// On Linux, X11 lists them: a private X server, as from `env -u
    /// WAYLAND_DISPLAY XDG_SESSION_TYPE=x11 xvfb-run`, with a window as the
    /// next test says.
    #[test]
    #[ignore = "needs a desktop where BACKCORD lists what to share"]
    fn glances_at_the_listed_screens() {
        let screens: Vec<u64> = shareable()
            .into_iter()
            .filter_map(|listed| match listed.source {
                Source::Display(id) => Some(id),
                _ => None,
            })
            .collect();
        assert!(!screens.is_empty(), "no screen");
        let job = Job::Glance {
            screens: screens.clone(),
            windows: vec![],
            width: 320,
            height: 180,
            live: false,
        };
        let (input, mut feed) = std::io::pipe().unwrap();
        writeln!(feed, "{}", serde_json::to_string(&job).unwrap()).unwrap();
        let mut reports = vec![];
        serve(Box::new(BufReader::new(input)), &mut |report| {
            reports.push(report);
        });
        let pictured: Vec<u64> = reports
            .iter()
            .filter_map(|report| match report {
                Report::Screen {
                    id,
                    width,
                    height,
                    rgba,
                    ..
                } => {
                    eprintln!("screen {id}: {width}x{height}");
                    assert!(*width <= 320 && *height <= 180);
                    assert_eq!(rgba.len(), (width * height * 4) as usize);
                    Some(*id)
                }
                _ => None,
            })
            .collect();
        assert_eq!(pictured, screens);
        assert_eq!(reports.last(), Some(&Report::Ended { error: None }));
    }

    /// Lists what there is to share, shares the first screen and the first
    /// window for a moment each, then switches from the screen to the window.
    /// Under Xvfb, as above, it needs a window with a title, and the
    /// `WM_STATE` and `_NET_WM_WINDOW_TYPE` a window manager would give it:
    /// without them libwebrtc's X11 capturer lists no window, or asks for a
    /// property X doesn't know and Xlib ends the process.
    #[test]
    #[ignore = "needs a desktop where BACKCORD lists what to share"]
    fn shares_a_listed_screen_and_window() {
        let listed = shareable();
        eprintln!("{listed:#?}");
        let first = |window: bool| {
            listed
                .iter()
                .find(|listed| matches!(listed.source, Source::Window(_)) == window)
                .map(|listed| listed.source.clone())
        };
        let sources = [
            first(false).expect("no screen"),
            first(true).expect("no window"),
        ];
        for source in sources.clone() {
            let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
            let job = Job::Share {
                source: source.clone(),
                frames: frames.path().unwrap(),
                width: PREVIEW_WIDTH,
                height: PREVIEW_HEIGHT,
                fps: 30,
                effort: Effort::Light,
                hardware: false,
                cursor: true,
                media: None,
                clips: 0,
                sound: None,
                bitrate: None,
                decodes: false,
            };
            let (input, mut feed) = std::io::pipe().unwrap();
            writeln!(feed, "{}", serde_json::to_string(&job).unwrap()).unwrap();
            let (sender, reports) = std::sync::mpsc::channel();
            let serving = std::thread::spawn(move || {
                serve(Box::new(BufReader::new(input)), &mut |report| {
                    sender.send(report).unwrap();
                });
            });
            assert_eq!(reports.recv().unwrap(), Report::Ready);
            let sharing = reports.recv_timeout(Duration::from_secs(10)).unwrap();
            eprintln!("{source:?}: {sharing:?}");
            assert!(matches!(sharing, Report::Sharing { .. }), "{sharing:?}");
            // How much of the last picture isn't black, a second and a half
            // in: what's shared may still be drawing at first.
            let deadline = Instant::now() + Duration::from_millis(1500);
            let mut last = None;
            while Instant::now() < deadline {
                let taken = frames.take(|width, height, pixels| {
                    let lit = pixels.chunks_exact(4).filter(|pixel| pixel[..3] != [0; 3]);
                    (
                        width,
                        height,
                        lit.count() as f32 / (pixels.len() / 4).max(1) as f32,
                    )
                });
                last = taken.or(last);
                std::thread::sleep(Duration::from_millis(5));
            }
            let (width, height, lit) = last.expect("no frame arrived");
            eprintln!(
                "{source:?}: {width}x{height}, {:.0}% of it isn't black",
                lit * 100.0
            );
            writeln!(feed, "stop").unwrap();
            serving.join().unwrap();
            // The size may change as capture settles.
            let ended = reports
                .iter()
                .find(|report| !matches!(report, Report::Sharing { .. }));
            assert_eq!(ended, Some(Report::Ended { error: None }));
        }
        // Switching to the window while the screen is shared.
        let [screen, window] = sources;
        let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
        let job = Job::Share {
            source: screen,
            frames: frames.path().unwrap(),
            width: PREVIEW_WIDTH,
            height: PREVIEW_HEIGHT,
            fps: 30,
            effort: Effort::Light,
            hardware: false,
            cursor: true,
            media: None,
            clips: 0,
            sound: None,
            bitrate: None,
            decodes: false,
        };
        let (input, mut feed) = std::io::pipe().unwrap();
        writeln!(feed, "{}", serde_json::to_string(&job).unwrap()).unwrap();
        let (sender, reports) = std::sync::mpsc::channel();
        let serving = std::thread::spawn(move || {
            serve(Box::new(BufReader::new(input)), &mut |report| {
                sender.send(report).unwrap();
            });
        });
        assert_eq!(reports.recv().unwrap(), Report::Ready);
        let shared = reports.recv_timeout(Duration::from_secs(10)).unwrap();
        let switch = Control::Switch(window.clone());
        writeln!(feed, "{}", serde_json::to_string(&switch).unwrap()).unwrap();
        // The screen's size may still settle first.
        let switched = loop {
            let report = reports.recv_timeout(Duration::from_secs(10)).unwrap();
            if report != shared {
                break report;
            }
        };
        eprintln!("{shared:?}, then {window:?}: {switched:?}");
        assert!(matches!(switched, Report::Sharing { .. }), "{switched:?}");
        assert_ne!(switched, shared);
        writeln!(feed, "stop").unwrap();
        serving.join().unwrap();
        // A window closed since it was listed.
        let frames = Frames::create(16, 16).unwrap();
        let gone = Job::Share {
            source: Source::Window(u64::MAX),
            frames: frames.path().unwrap(),
            width: 16,
            height: 16,
            fps: 1,
            effort: Effort::Light,
            hardware: false,
            cursor: true,
            media: None,
            clips: 0,
            sound: None,
            bitrate: None,
            decodes: false,
        };
        let mut reports = Vec::new();
        let input = format!("{}\n", serde_json::to_string(&gone).unwrap());
        serve(Box::new(std::io::Cursor::new(input)), &mut |report| {
            reports.push(report);
        });
        assert_eq!(
            reports,
            [
                Report::Ready,
                Report::Ended {
                    error: Some("That screen or window is gone.".into())
                }
            ]
        );
    }
}

#[cfg(test)]
mod playout_tests {
    use super::*;

    #[test]
    fn frames_show_at_the_pace_they_were_filmed() {
        let mut playout = Playout::default();
        let start = Instant::now();
        let first = playout.due(1000, start);
        assert_eq!(first, start + PLAYOUT_DELAY);
        // 30 fps is 3000 ticks a frame: two that arrive together still show
        // 33 ms apart.
        let burst = start + Duration::from_millis(40);
        assert_eq!(
            playout.due(4000, burst),
            first + Duration::from_micros(33_333)
        );
        assert_eq!(
            playout.due(7000, burst),
            first + Duration::from_micros(66_666)
        );
        // The clock wraps without a jump.
        let mut wrapping = Playout::default();
        let at = wrapping.due(u32::MAX - 1499, start);
        assert_eq!(
            wrapping.due(1500, start),
            at + Duration::from_micros(33_333)
        );
        // A stall starts the pace again from the frame after it.
        let later = start + Duration::from_secs(5);
        assert_eq!(playout.due(10_000, later), later + PLAYOUT_DELAY);
    }

    /// A frame held up 300 ms, as by a loss, set the pace for those after
    /// it, which came on time: the picture stayed that far behind its sound
    /// for as long as the stream went on.
    #[test]
    fn a_late_frame_doesnt_hold_the_others_back_for_good() {
        let mut playout = Playout::default();
        let start = Instant::now();
        let (mut last, mut waited) = (None::<Instant>, Duration::ZERO);
        for frame in 0..600u32 {
            let filmed = start + Duration::from_micros(u64::from(frame) * 33_333);
            let came = filmed.max(start + Duration::from_millis(300));
            let due = playout.due(frame * 3000, came);
            if let Some(last) = last {
                let apart = (due - last).abs_diff(Duration::from_micros(33_333));
                assert!(
                    apart <= Duration::from_millis(3),
                    "frame {frame}: {apart:?}"
                );
            }
            if frame == 30 {
                assert!(due - came > Duration::from_millis(350), "behind at first");
            }
            (last, waited) = (Some(due), due - came);
        }
        assert!(
            waited.abs_diff(PLAYOUT_DELAY) <= Duration::from_millis(2),
            "{waited:?}"
        );
    }
}
