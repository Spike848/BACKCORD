//! What BACKCORD and its stream worker tell each other: the job, the
//! controls and the reports, with what can be shared.

use super::*;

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
    /// Encodes a test picture for a moment at the size `source` would be
    /// shared at within `width` by `height`, sending nothing: a
    /// [`Report::Rehearsed`] says how fast it went.
    Rehearse {
        source: Source,
        width: u32,
        height: u32,
        fps: u32,
        effort: Effort,
        hardware: bool,
        /// Stream Bitrate's cap, as [`Job::Share`]'s.
        #[serde(default)]
        bitrate: Option<u32>,
    },
    /// Checks that the graphics card decodes as the processor does, in a
    /// process of its own, as a broken driver takes it down. It ends without
    /// an error when it does.
    Prove,
}

impl Job {
    /// What its reports say when its worker stops before saying why.
    pub(super) fn unexpected(&self) -> &'static str {
        match self {
            Self::Play { .. } => "The video stopped unexpectedly.",
            Self::Rehearse { .. } => "The encoder stopped unexpectedly.",
            _ => "Screen sharing stopped unexpectedly.",
        }
    }

    /// What the job is, for the log.
    pub(super) fn kind(&self) -> &'static str {
        match self {
            Self::Share { .. } => "share",
            Self::Watch { .. } => "watch",
            Self::Play { .. } => "play",
            Self::Glance { .. } => "glance",
            Self::Rehearse { .. } => "rehearse",
            Self::Prove => "prove",
        }
    }

    /// The size its pictures fit in.
    pub(super) fn bounds(&self) -> (u32, u32) {
        match *self {
            Self::Share { width, height, .. }
            | Self::Watch { width, height, .. }
            | Self::Play { width, height, .. }
            | Self::Glance { width, height, .. }
            | Self::Rehearse { width, height, .. } => (width, height),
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
    /// A whiteboard only this account draws on ([`Control::Board`]), with
    /// the sound a screen would have.
    Board,
}

impl Source {
    /// Nothing of this PC's screens or windows can be seen in it.
    pub fn apart(&self) -> bool {
        matches!(self, Self::Board | Self::File(_))
    }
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
pub(super) fn wayland_session(kind: Option<&str>, wayland_display: bool) -> bool {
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
    pub(super) fn chosen() -> Self {
        Self {
            on: crate::volume::share_stream_sound(),
            app: crate::volume::stream_app(),
        }
    }

    /// Makes it this process's choice.
    pub(super) fn apply(self) {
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
/// [`portal_picks`], then the cameras. BACKCORD's own windows are among them, as
/// Discord's are; on Windows, not its console's.
pub fn shareable() -> Vec<Shareable> {
    let mut listed = screens_and_windows();
    listed.extend(crate::camera::list().into_iter().map(|device| Shareable {
        source: Source::Camera(device.id),
        title: device.name,
    }));
    listed
}

pub(super) fn screens_and_windows() -> Vec<Shareable> {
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
    let listed = screens.chain(windows);
    #[cfg(windows)]
    let listed = listed.chain(own_windows());
    listed.collect()
}

/// BACKCORD's own windows, which libwebrtc leaves out in the process that has
/// them: reading a window's title there can wait on the thread that made
/// it. Windows' own copy of it is read instead, which waits on nobody. The
/// worker that captures them is a process of its own, and finds them.
#[cfg(windows)]
fn own_windows() -> Vec<Shareable> {
    use windows::{
        Win32::{
            Foundation::{HWND, LPARAM},
            UI::WindowsAndMessaging::{
                EnumWindows, GW_OWNER, GWL_EXSTYLE, GetWindow, GetWindowLongW,
                GetWindowThreadProcessId, InternalGetWindowText, IsIconic, IsWindowVisible,
                WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
            },
        },
        core::BOOL,
    };
    unsafe extern "system" fn one(window: HWND, listed: LPARAM) -> BOOL {
        // SAFETY: EnumWindows hands back the list below, while it runs; the
        // calls take any window, one closed since included.
        unsafe {
            let listed = &mut *(listed.0 as *mut Vec<Shareable>);
            let mut process = 0;
            GetWindowThreadProcessId(window, Some(&mut process));
            if process != std::process::id()
                || !IsWindowVisible(window).as_bool()
                || IsIconic(window).as_bool()
            {
                return true.into();
            }
            // As libwebrtc lists others': no tool's window, nor one under
            // another.
            let style = GetWindowLongW(window, GWL_EXSTYLE) as u32;
            let owned = GetWindow(window, GW_OWNER).is_ok_and(|owner| !owner.is_invalid());
            if style & WS_EX_TOOLWINDOW.0 != 0 || (owned && style & WS_EX_APPWINDOW.0 == 0) {
                return true.into();
            }
            let mut title = [0; 512];
            let length = InternalGetWindowText(window, &mut title).max(0) as usize;
            let title = String::from_utf16_lossy(&title[..length]);
            if !title.trim().is_empty() {
                listed.push(Shareable {
                    source: Source::Window(window.0 as u64),
                    title,
                });
            }
        }
        true.into()
    }
    let mut listed = Vec::new();
    // SAFETY: `one` gets the list, which outlives the call.
    let all = unsafe { EnumWindows(Some(one), LPARAM(&raw mut listed as isize)) };
    if let Err(error) = all {
        tracing::warn!(%error, "BACKCORD's own windows aren't listed to share");
    }
    listed
}

pub(super) fn sources(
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
pub(super) fn picked(source: Source) -> Source {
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

/// Whether what [`Source::Screen`] shares now is the whiteboard.
pub fn picked_board() -> bool {
    picked(Source::Screen) == Source::Board
}

/// Whether what [`Source::Screen`] shares now is [`Source::apart`].
pub fn picked_apart() -> bool {
    picked(Source::Screen).apart()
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
    /// Pause the stream on a still picture, no frame of what's shared
    /// leaving from then on, or go on.
    Hold(Option<Still>),
    /// Viewers see this part of what's shared, larger, or the whole.
    View(Option<View>),
    /// The shared whiteboard changes so.
    Board(crate::ink::Edit),
    /// These areas of what's shared go out smeared past reading, and no
    /// other.
    Areas(Vec<Area>),
    /// This account's camera, whose pictures come through the frames at this
    /// path, shows over what's shared, or no more.
    Camera(Option<(PathBuf, Inset)>),
    /// What this account draws over what's shared.
    Ink(Ink),
    /// Share this sound with the stream from now on.
    Sound(SharedSound),
    /// Hide My Eyes turned on or off, or its picture changed: heard as it's
    /// read ([`serve`]), from the camera's next picture on.
    Eyes(crate::hide_eyes::Eyes),
    /// Show a watched stream's frames at most `height` lines tall and
    /// `fps` a second, 0 for no limit.
    Limit {
        height: u32,
        fps: u32,
    },
    /// Play a watched stream's or a video's sound this loud.
    Volume(f32),
    /// Play a watched stream's or a video's sound on these speakers from now
    /// on, or on the default ones.
    Speakers(Option<String>),
    /// Play a watched stream's sound this many percent quieter, as people
    /// talk in the call, or as loud as before for 0.
    Lower(u8),
    /// Keep a watched stream on the picture it shows, its sound going on, or
    /// show it live again.
    Freeze(bool),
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

/// What the encoder did with a test picture: which one it was, as
/// [`StreamStats::engine`] names it, its codec, the frames' size, and how
/// many it made a second.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rehearsal {
    pub engine: String,
    pub codec: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Report {
    /// The worker opened the frames file.
    Ready,
    /// Frames are flowing, at this size after scaling.
    Sharing { width: u32, height: u32 },
    /// Sharing: what's shared once something else was asked for in its
    /// place, or it was captured again.
    Shares {
        /// It's the whiteboard.
        board: bool,
        /// It's [`Source::apart`].
        apart: bool,
        /// It isn't what was shared before; the same where the other
        /// couldn't be.
        another: bool,
        /// How many [`Control::Switch`]es so far are over with.
        done: u32,
    },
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
    Preview {
        thumbnail: String,
        /// Made of a paused stream's still picture.
        #[serde(default)]
        still: bool,
    },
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
    /// How fast the encoder went, for [`Job::Rehearse`].
    Rehearsed(Rehearsal),
    /// A clip saved at `path`, or why it wasn't.
    Clipped {
        path: Option<PathBuf>,
        error: Option<String>,
    },
    /// The job ended: without an error when it was told to stop.
    Ended { error: Option<String> },
}

impl Report {
    pub(super) fn clipped(outcome: crate::clips::Outcome) -> Self {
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
pub(super) fn traffic() -> Option<Report> {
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
