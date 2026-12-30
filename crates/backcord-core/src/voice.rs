//! One persistent voice connection, owned by a native thread rather than the UI.
//! Matrix calls live in `matrix_voice` and Discord calls in `discord_voice`;
//! this module runs whichever one is joined, and lists the devices both use.
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    thread,
};

use anyhow::{Context, Result};
#[cfg(feature = "discord")]
use backcord_discord::service::Discord;
use livekit::PlatformAudio;
use tokio::sync::{mpsc, watch};

use crate::emoji::table as emojis;
#[cfg(feature = "matrix")]
use crate::session::SessionLease;

mod light;

pub use light::{Asks, Light, changed, light_of, turn, turns};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Disconnected,
    Joining,
    Connected,
    Reconnecting,
    Leaving,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Participant {
    pub id: String,
    pub user: String,
    /// Who they are across calls, by Discord user id or Matrix user id, as
    /// [`crate::volume`] remembers them.
    pub person: String,
    pub local: bool,
    pub muted: bool,
    /// Not hearing the call. MatrixRTC doesn't share this, so in BACKCORD calls
    /// only this account's own shows.
    pub deafened: bool,
    /// Muted or deafened by a Discord server, which shows in red; `muted`
    /// and `deafened` say so too.
    pub server_muted: bool,
    pub server_deafened: bool,
    /// Whether they speak, which changes with nothing published: a Discord
    /// call's worker turns the light everyone holds.
    pub speaking: Light,
    /// False after this participant's media connection disappeared, for
    /// example when their client crashed. Their membership stays listed until
    /// it expires. A participant who never unmuted shows no media connection.
    pub connected: bool,
    /// Why audio may not flow with this participant, if BACKCORD can tell.
    pub problem: Option<String>,
    /// Sharing their screen.
    pub streaming: bool,
    /// Their camera, while it's on and the call can show it.
    pub video: Option<crate::picture::Feed>,
    /// The address of their avatar; see [`crate::chat::DiscordCommand::Pictures`].
    pub avatar: Option<String>,
    /// The address of the decoration they wear around it, on Discord: the
    /// one they set for the call's server, else their own.
    pub decoration: Option<Arc<str>>,
    /// On a Discord stage, in its audience rather than among its speakers.
    /// The audience comes after the speakers in the call's list.
    pub audience: bool,
    /// On a stage, when they asked to speak, or were invited to, in Unix
    /// milliseconds: an audience's raised hand, or a speaker's invitation
    /// waiting for a yes.
    pub requested_to_speak: Option<u64>,
}

impl Participant {
    /// Invited to speak on a stage, and not yet said yes or no.
    pub fn invited(&self) -> bool {
        !self.audience && self.requested_to_speak.is_some()
    }

    /// On a stage and not speaking there: in its audience, or invited and
    /// not yet said yes, as Discord tells its speakers.
    pub fn listens(&self) -> bool {
        self.audience || self.requested_to_speak.is_some()
    }
}

/// Sharing this account's screen in the call.
#[derive(Clone, Debug)]
pub struct Sharing {
    pub phase: SharePhase,
    /// What's being shared, as the UI previews it.
    pub frames: Arc<crate::frames::Frames>,
    /// Who watches it, by user id, as Discord lists them.
    pub viewers: Vec<String>,
    /// Sent blurred whole, to hide what's on it without stopping the
    /// stream: [`Command::BlurStream`].
    pub blurred: bool,
    /// What goes out in place of the whole of it.
    pub showing: StreamShowing,
}

/// What this account's stream shows in place of the whole of what's shared;
/// as it starts, neither.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StreamShowing {
    /// Paused on a still picture: [`Command::PauseStream`].
    pub paused: bool,
    /// The part viewers see, while it's chosen by hand:
    /// [`Command::StreamView`].
    pub view: Option<crate::on_air::View>,
    /// It's the whiteboard, to draw on: [`Command::Board`].
    pub board: bool,
    /// Nothing of this PC's screens or windows is in it, nor will be as what
    /// was asked for in its place takes over: a whiteboard or a video file.
    pub apart: bool,
    /// How many times something else took the place of what was shared:
    /// what's drawn over one isn't for the next.
    pub changes: u32,
}

/// Watching someone's stream in the call.
#[derive(Clone, Debug)]
pub struct Watching {
    /// Their user id, as in [`Participant::id`].
    pub user: String,
    pub name: String,
    /// Until the first picture shows.
    pub opening: bool,
    /// Their stream's pictures, once the worker has started.
    pub frames: Option<Arc<crate::frames::Frames>>,
    /// Who watches it, this account included, by user id, as Discord lists
    /// them.
    pub viewers: Vec<String>,
    /// The quality its streamer chose: height (0 at the screen's own size)
    /// and frames a second, once it's known.
    pub quality: Option<(u32, u32)>,
    /// Its streamer paused it, as Discord's STREAM_UPDATE says when their
    /// app is minimised.
    pub paused: bool,
    /// Frozen here alone, on the picture it showed: [`Command::Freeze`].
    pub frozen: bool,
}

/// How large a shared screen is sent, as Discord's client offers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Resolution {
    P144,
    P240,
    P360,
    P480,
    P720,
    #[default]
    P1080,
    /// The screen's or camera's own size, up to 4K.
    Source,
}

impl Resolution {
    /// Every one, smallest first, as the quality pickers list them.
    pub const ALL: [Self; 7] = [
        Self::P144,
        Self::P240,
        Self::P360,
        Self::P480,
        Self::P720,
        Self::P1080,
        Self::Source,
    ];

    /// Its lines, as "1080p" counts them; 4K's for the source.
    pub fn lines(self) -> u32 {
        match self {
            Self::P144 => 144,
            Self::P240 => 240,
            Self::P360 => 360,
            Self::P480 => 480,
            Self::P720 => 720,
            Self::P1080 => 1080,
            Self::Source => 2160,
        }
    }

    /// The largest 16:9 picture at its lines, in even pixels.
    pub fn size(self) -> (u32, u32) {
        let lines = self.lines();
        ((lines * 16 / 9 + 1) & !1, lines)
    }
}

/// How a screen is shared: chosen before going live, and remembered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct StreamQuality {
    pub resolution: Resolution,
    /// Frames a second: 15, 30 or 60.
    pub fps: u32,
    /// A sharper picture from more of the encoder's work, at about twice
    /// the CPU.
    #[serde(default)]
    pub high_quality: bool,
    /// The pointer drawn into the shared screen or window, as Discord's
    /// "Show cursor"; on unless turned off.
    #[serde(default = "cursor_shown")]
    pub cursor: bool,
}

/// [`StreamQuality::cursor`] in a choice saved before there was one.
fn cursor_shown() -> bool {
    true
}

impl Default for StreamQuality {
    fn default() -> Self {
        Self {
            resolution: Resolution::P1080,
            fps: 30,
            high_quality: false,
            cursor: true,
        }
    }
}

/// A limit on the video this account receives, the cameras' and the
/// streams' alike, chosen from the dock: lines (0 for none) and frames a
/// second (0 for none). Cameras are asked for at the quality step that
/// fits it, so their senders film smaller; streams, which Discord sends at
/// the streamer's quality, are shown no larger and no oftener.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct ReceiveLimit {
    pub height: u32,
    pub fps: u32,
}

impl ReceiveLimit {
    pub fn is_none(self) -> bool {
        self.height == 0 && self.fps == 0
    }
}

static RECEIVE_HEIGHT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static RECEIVE_FPS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Quality of Service: whether Discord calls connected from now on mark
/// their packets as voice, for routers that send those first.
pub fn set_quality_of_service(on: bool) {
    #[cfg(feature = "discord")]
    backcord_discord::qos::set(on);
    #[cfg(not(feature = "discord"))]
    let _ = on;
}

/// Whether the verification codes of this account's Discord calls stay the
/// same from call to call, from the next on.
pub fn set_persistent_codes(on: bool) {
    #[cfg(feature = "discord")]
    backcord_discord::dave_keys::set_persistent(on);
    #[cfg(not(feature = "discord"))]
    let _ = on;
}

/// Sets the limit every call's cameras and streams follow from now on.
pub fn set_receive_limit(limit: ReceiveLimit) {
    use std::sync::atomic::Ordering::Relaxed;
    RECEIVE_HEIGHT.store(limit.height, Relaxed);
    RECEIVE_FPS.store(limit.fps, Relaxed);
}

/// The limit set last ([`set_receive_limit`]); none at first. Data Saver's
/// own for cameras ([`crate::data_saver`]) isn't in it.
pub fn receive_limit() -> ReceiveLimit {
    use std::sync::atomic::Ordering::Relaxed;
    ReceiveLimit {
        height: RECEIVE_HEIGHT.load(Relaxed),
        fps: RECEIVE_FPS.load(Relaxed),
    }
}

/// How the camera films in a call: chosen from its button, and remembered.
/// 720p at 30 a second unless chosen, as Discord's client films without
/// Nitro.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct CameraQuality {
    pub resolution: Resolution,
    /// Frames a second: 15, 30 or 60.
    pub fps: u32,
}

impl Default for CameraQuality {
    fn default() -> Self {
        Self {
            resolution: Resolution::P720,
            fps: 30,
        }
    }
}

impl CameraQuality {
    /// The largest picture asked of the camera, and how many a second.
    pub fn size(self) -> (u32, u32, u32) {
        let (width, height) = self.resolution.size();
        (width, height, self.fps.clamp(1, 60))
    }

    /// The bitrate a camera's `width` by `height` pictures go at, `fps` a
    /// second, in kbit/s: 2.5 Mbit/s at 720p and 30 a second, the most
    /// Discord's desktop client sends a camera at, growing with the pixels
    /// and, less, with the frames. 1.5 Mbit/s left a webcam's picture
    /// blocky.
    pub fn bitrate(width: u32, height: u32, fps: u32) -> u32 {
        let pixels = f64::from(width * height) / f64::from(1280 * 720);
        let frames = (f64::from(fps) / 30.0).sqrt();
        ((2500.0 * pixels.powf(0.75) * frames) as u32).clamp(150, 8000)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SharePhase {
    /// The system's dialog is asking what to share.
    Choosing,
    /// Captured, while Discord starts the stream and the video connects.
    Starting,
    /// Others in the call can watch.
    Live,
}

/// How the call's connection is doing, as Discord's client shows it: the
/// pings over the last few minutes, oldest first, in milliseconds; the
/// percentage of this account's packets lost on the way; and the voice
/// privacy code, 30 digits, while the call is end-to-end encrypted.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LinkStats {
    pub pings: Vec<u16>,
    pub loss: Option<f32>,
    pub privacy_code: Option<String>,
    /// Everyone else in the end-to-end encryption's group, with their key
    /// and the code to verify them by, once made.
    pub peers: Vec<PeerCode>,
    /// The screen this account shares, while it's live.
    pub stream: Option<StreamStats>,
    /// Each camera and stream coming in, as measured in the last seconds.
    pub incoming: Vec<IncomingVideo>,
    /// The voice server the call is on, as Discord named it.
    pub server: Option<String>,
    /// The kbit/s the whole call sends and receives over UDP, audio, video
    /// and their RTCP together, the streams' workers' too, over the last
    /// second; none until a second has been measured.
    pub sent_kbps: Option<u32>,
    pub received_kbps: Option<u32>,
    /// How this account's camera goes out, while it films.
    pub camera: Option<Pacing>,
    /// Everyone heard lately, as their audio comes in.
    pub speakers: Vec<SpeakerAudio>,
    /// The rest the call measures, in sections as the debug panel shows
    /// them: the transport, the network, failures, the microphone, the
    /// camera and the end-to-end encryption.
    pub sections: Vec<Section>,
    /// How long the call's own work took lately, task by task, and how
    /// late its timers fired.
    pub timings: Vec<Timing>,
}

/// Someone in the end-to-end encryption's group, by Discord user id: a
/// short name for their key, which marking them verified remembers, and
/// the 45 digits they and this account compare, once made.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PeerCode {
    pub user: String,
    pub key: String,
    pub code: Option<String>,
}

/// Which of the debug panel's tabs a [`Section`] shows in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
    #[default]
    Overview,
    AudioOut,
    VideoOut,
    Encryption,
}

/// A part of the debug panel: its title, its tab, and its rows, each a
/// label and its value.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Section {
    pub title: &'static str,
    pub place: Place,
    pub lines: Vec<(&'static str, String)>,
}

/// One task's turns, or one timer's lateness (`timer`), over the last ten
/// seconds or so: how many, their total and longest time, and how many took
/// 10 ms or more.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Timing {
    pub name: String,
    pub timer: bool,
    pub count: u64,
    pub total_us: u64,
    pub max_us: u64,
    pub slow: u64,
    /// The median and 95th percentile turn, where kept.
    pub p50_us: Option<u64>,
    pub p95_us: Option<u64>,
}

#[cfg(feature = "discord")]
impl From<backcord_discord::timing::Task> for Timing {
    fn from(task: backcord_discord::timing::Task) -> Self {
        Self {
            name: task.name,
            timer: task.timer,
            count: task.count,
            total_us: task.total_us,
            max_us: task.max_us,
            slow: task.slow,
            p50_us: task.p50_us,
            p95_us: task.p95_us,
        }
    }
}

/// How a camera's or a stream's uplink is doing, as its congestion
/// controller says: the kbit/s it aims the encoder at and sent lately, what
/// the server says it received and estimates the link carries (REMB), the
/// packets its last receiver report said were lost since the one before,
/// out of 256, and the round trips measured, the last and the lowest lately.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct Pacing {
    pub target_kbps: u32,
    pub sending_kbps: Option<u32>,
    pub received_kbps: Option<u32>,
    pub estimate_kbps: Option<u32>,
    pub lost: Option<u8>,
    pub round_trip_ms: Option<u32>,
    pub lowest_ms: Option<u32>,
    /// It backed off at least once: the uplink's limit was met.
    #[serde(default)]
    pub backed_off: bool,
}

#[cfg(feature = "discord")]
impl From<backcord_discord::congestion::Pacing> for Pacing {
    fn from(pacing: backcord_discord::congestion::Pacing) -> Self {
        Self {
            target_kbps: pacing.target_kbps,
            sending_kbps: pacing.sending_kbps,
            received_kbps: pacing.received_kbps,
            estimate_kbps: pacing.estimate_kbps,
            lost: pacing.lost,
            round_trip_ms: pacing.round_trip_ms,
            lowest_ms: pacing.lowest_ms,
            backed_off: pacing.backed_off,
        }
    }
}

/// One speaker's audio coming in, whose (a Discord user id): the packets
/// received, lost on the way, too late to play and duplicated; the cushion
/// their jitter buffer keeps, in milliseconds; the frames concealed, and
/// those rebuilt from forward error correction; and their audio's kbit/s.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SpeakerAudio {
    pub user: String,
    pub received: u64,
    pub lost: u64,
    pub late: u64,
    pub duplicates: u64,
    pub cushion_ms: u32,
    pub concealed: u64,
    pub recovered: u64,
    pub kbps: u32,
    /// Their audio's bytes received, the audio waiting to play now in
    /// milliseconds (`cushion_ms` is what the buffer aims to keep), and
    /// how often the cushion grew for packets come late.
    pub bytes: u64,
    pub buffered_ms: u32,
    pub rebuffers: u64,
    /// Their audio's level as it plays, in dBFS, while it does.
    pub level: Option<i16>,
}

#[cfg(feature = "discord")]
impl From<&backcord_discord::call_stats::SpeakerStats> for SpeakerAudio {
    fn from(speaker: &backcord_discord::call_stats::SpeakerStats) -> Self {
        Self {
            user: speaker.user.to_string(),
            received: speaker.received,
            lost: speaker.lost,
            late: speaker.late,
            duplicates: speaker.duplicates,
            // Each frame waiting is 20 ms of audio.
            cushion_ms: speaker.cushion * 20,
            concealed: speaker.concealed,
            recovered: speaker.recovered,
            kbps: speaker.kbps,
            bytes: speaker.bytes,
            buffered_ms: speaker.queued * 20,
            rebuffers: speaker.rebuffers,
            level: speaker.level,
        }
    }
}

/// A camera or a stream coming in: whose (a Discord user id), its size as
/// decoded, its frames a second and its kbit/s.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IncomingVideo {
    pub user: String,
    pub stream: bool,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub kbps: u32,
    /// How it's decoded and shown, once measured.
    pub decoded: Option<Decoded>,
    /// What came of it before decoding, once measured.
    pub inbound: Option<backcord_discord::inbound::InboundStats>,
}

/// How a video coming in is decoded and shown: the decoder
/// (`call_details::decoder` says where it runs), frames shown a second, frames that wouldn't decode, and the
/// times the picture froze and for how long in all.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Decoded {
    pub decoder: String,
    pub shown_fps: u32,
    pub errors: u64,
    pub freezes: u64,
    pub freeze_ms: u64,
}

/// How this account's shared screen goes out, as its stream worker reports
/// it each second: the encoder ("h264_nvenc", "x264"), the codec Discord
/// chose ("H264"), the size and frame rate sent, the kbit/s aimed for and
/// sent in the last second, and the keyframes viewers asked for and the
/// packets resent to them since the stream started.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct StreamStats {
    pub engine: String,
    pub codec: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub target_kbps: u32,
    pub sent_kbps: u32,
    pub keyframe_requests: u64,
    pub resent: u64,
    /// How the stream's uplink is doing, once a receiver report came.
    #[serde(default)]
    pub pacing: Option<Pacing>,
    /// Its privacy code, 30 digits, while it's end-to-end encrypted.
    #[serde(default)]
    pub privacy_code: Option<String>,
    /// The most kbit/s a stream of its height may take.
    #[serde(default)]
    pub cap_kbps: u32,
    /// Discord chose a codec under the best offered, which not everyone
    /// watching decodes.
    #[serde(default)]
    pub better_codec: bool,
}

/// Reads the call's [`LinkStats`], which the call measures all along and
/// the UI copies out only while it shows them.
#[derive(Clone)]
pub struct Link(
    Arc<dyn Fn() -> LinkStats + Send + Sync>,
    Option<Arc<dyn Fn() + Send + Sync>>,
);

impl Link {
    pub fn new(read: impl Fn() -> LinkStats + Send + Sync + 'static) -> Self {
        Self(Arc::new(read), None)
    }

    /// With what makes the end-to-end encryption's verification codes not
    /// made yet ([`PeerCode::code`]), each costly, which the details ask
    /// for only while their Privacy tab shows.
    #[must_use]
    pub fn with_codes(mut self, make: impl Fn() + Send + Sync + 'static) -> Self {
        self.1 = Some(Arc::new(make));
        self
    }

    pub fn read(&self) -> LinkStats {
        (self.0)()
    }

    pub fn make_codes(&self) {
        if let Some(make) = &self.1 {
            make();
        }
    }
}

/// By which call's it is, not by what it reads.
impl std::hash::Hash for Link {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        Arc::as_ptr(&self.0).cast::<()>().hash(state);
    }
}

impl std::fmt::Debug for Link {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Link")
    }
}

/// How good the call's connection is, as Discord's client grades it for its
/// signal icon.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Quality {
    #[default]
    Unknown,
    Fine,
    Average,
    Bad,
}

impl Quality {
    /// Bad past 500 ms or 10% of packets lost, average past 250 ms or 5%.
    pub fn of(ping: Option<u16>, loss: Option<f32>) -> Self {
        let loss = loss.unwrap_or(0.0);
        match ping {
            None => Self::Unknown,
            Some(ping) if ping > 500 || loss > 10.0 => Self::Bad,
            Some(ping) if ping > 250 || loss > 5.0 => Self::Average,
            Some(_) => Self::Fine,
        }
    }
}

/// This account's camera in a call.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CameraPhase {
    #[default]
    Off,
    /// Opening the camera, until its first picture.
    Starting,
    /// Filming into the call.
    On,
}

/// Why a microphone gives nothing, as Discord's notices say it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Silence {
    /// Nothing at all from the device, for no reason BACKCORD can tell.
    NoInput,
    /// Muted in Windows' sound settings.
    SystemMuted,
    /// At zero volume in Windows' sound settings.
    SystemZeroVolume,
    /// It gave sound, then nothing at all, as a headset's mute switch
    /// leaves it, while the system doesn't mute it.
    HardwareMute,
}

#[derive(Clone, Debug)]
pub struct State {
    pub phase: Phase,
    pub room: Option<String>,
    pub name: String,
    /// The microphone is off, by the user's own mute or by deafening.
    pub muted: bool,
    pub deafened: bool,
    /// Deafened with the user's own mute off: undeafening turns the
    /// microphone back on. Discord's client keeps the two apart the same
    /// way, so deafening and undeafening leaves the mute as it was.
    pub unmute_on_undeafen: bool,
    pub participants: Vec<Participant>,
    pub microphones: Vec<Device>,
    pub speakers: Vec<Device>,
    pub cameras: Vec<Device>,
    pub microphone: Option<String>,
    pub speaker: Option<String>,
    /// The speakers the soundboard's sounds play on; none for the call's.
    pub soundboard_speaker: Option<String>,
    /// The chosen camera's id; none for the first one.
    pub camera: Option<String>,
    pub error: Option<String>,
    /// A problem that leaves the call usable, such as a participant who has
    /// not received this device's audio key.
    pub warning: Option<String>,
    pub sharing: Option<Sharing>,
    pub watching: Vec<Watching>,
    /// Whose stream stopped being watched last, by Discord user id, whether
    /// Discord refused it, it ended or it was stopped here, and how many
    /// have in this call: one refused at once may never be seen in
    /// [`Self::watching`].
    pub unwatched: Option<(String, u64)>,
    /// How the next screen share is sent.
    pub quality: StreamQuality,
    /// How the camera films, remembered.
    pub camera_quality: CameraQuality,
    /// This account's camera, turned on or starting.
    pub camera_phase: CameraPhase,
    /// The call carries camera video, so the camera can be turned on.
    pub can_film: bool,
    /// The call's connection, while it measures how it's doing, and how
    /// good it is.
    pub link: Option<Link>,
    pub link_quality: Quality,
    /// Media leaves end-to-end encrypted.
    pub end_to_end: bool,
    /// The soundboard's sounds this account may play in the call, in
    /// groups; none where the call has no soundboard, and empty while they
    /// load.
    pub soundboard: Option<Arc<[SoundGroup]>>,
    /// The sounds this account played most, as Discord counts them, the
    /// most first: the soundboard's suggestions.
    pub played_sounds: Arc<[String]>,
    /// The sounds played in the call lately, the latest last, each until
    /// [`ECHO_LASTS`] after it last played.
    pub echoes: Vec<Echo>,
    /// The emoji sent in the call lately, and join sounds' animations, the
    /// latest last, each for [`REACTION_LASTS`] as it rises over its
    /// sender's tile.
    pub reactions: Vec<Reaction>,
    /// The last clip asked for in the call.
    pub clip: Option<ClipNote>,
    /// Why the call's microphone, on and unmuted, has given nothing for a
    /// while.
    pub silence: Option<Silence>,
    /// DeepFilterNet keeps falling behind the microphone: this computer is
    /// too busy for it.
    pub struggling: bool,
    /// The voice sent keeps reaching full scale, so it distorts: found only
    /// while [`crate::volume::clip_hint`] is on.
    pub clipping: bool,
    /// The microphone, or the speakers, chosen went away during the call:
    /// the default ones stand in until they're back.
    pub microphone_away: bool,
    pub speakers_away: bool,
}

/// How long a sound played in a call shows, for playing again, after it
/// last played: its combo, as Discord's soundboard echo.
pub const ECHO_LASTS: std::time::Duration = std::time::Duration::from_secs(8);
/// The most sounds that show so at once.
pub const MOST_ECHOES: usize = 3;

/// A sound played in the call lately, as Discord's soundboard echo shows
/// it: who played it, each once, the latest last, and how many times.
#[derive(Clone, Debug, PartialEq)]
pub struct Echo {
    pub sound: SoundChoice,
    pub players: Vec<String>,
    pub count: u32,
    pub at: std::time::Instant,
    /// Where the sound is from, as the echo's card says.
    pub origin: Origin,
}

/// Where a sound played in a call is from, as Discord's soundboard echo
/// says: Discord's own, a server this account is in, or another, which
/// Discord previews only when it's discoverable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    Discord,
    /// One of this account's servers, by Discord id.
    Server(String),
    /// Another server, by Discord id, while its preview is asked for.
    Looking(String),
    Discoverable {
        guild: String,
        name: String,
    },
    /// Another server Discord shows nothing of: invite-only.
    Private,
}

/// How long an emoji sent in a call rises over its sender's tile.
pub const REACTION_LASTS: std::time::Duration = std::time::Duration::from_secs(3);
/// The most emoji rising at once in a call.
pub const MOST_REACTIONS: usize = 24;

/// An emoji sent in the call, by Discord's voice channel effects, or a
/// join sound's emoji as its animation plays.
#[derive(Clone, Debug, PartialEq)]
pub struct Reaction {
    /// Who sent it, by Discord id.
    pub user: String,
    /// Its Unicode emoji, or empty for a custom one's `picture`.
    pub emoji: String,
    pub picture: Option<String>,
    pub at: std::time::Instant,
}

impl State {
    /// `user` played `sound` just now: its echo counts it, or a new one
    /// starts, the oldest going past [`MOST_ECHOES`].
    pub fn echo(
        &mut self,
        sound: SoundChoice,
        origin: Origin,
        user: &str,
        now: std::time::Instant,
    ) {
        self.forget_echoes(now);
        let mut echo = match self
            .echoes
            .iter()
            .position(|echo| echo.sound.id == sound.id)
        {
            Some(at) => {
                let mut echo = self.echoes.remove(at);
                echo.count += 1;
                echo.players.retain(|player| player != user);
                echo
            }
            None => Echo {
                sound,
                players: Vec::new(),
                count: 1,
                at: now,
                origin,
            },
        };
        echo.players.push(user.to_owned());
        echo.at = now;
        self.echoes.push(echo);
        if self.echoes.len() > MOST_ECHOES {
            self.echoes.remove(0);
        }
    }

    /// `reaction` rises over its sender's tile from now, the oldest going
    /// past [`MOST_REACTIONS`].
    pub fn react(&mut self, reaction: Reaction) {
        self.forget_reactions(reaction.at);
        self.reactions.push(reaction);
        if self.reactions.len() > MOST_REACTIONS {
            self.reactions.remove(0);
        }
    }

    /// Takes away the emoji that rose for [`REACTION_LASTS`]; whether any
    /// went.
    pub fn forget_reactions(&mut self, now: std::time::Instant) -> bool {
        let before = self.reactions.len();
        self.reactions
            .retain(|reaction| now.saturating_duration_since(reaction.at) < REACTION_LASTS);
        self.reactions.len() != before
    }

    /// Where the sound of an echo comes from was found out.
    pub fn found_origin(&mut self, guild: &str, origin: &Origin) -> bool {
        let mut changed = false;
        for echo in &mut self.echoes {
            if echo.origin == Origin::Looking(guild.to_owned()) {
                echo.origin = origin.clone();
                changed = true;
            }
        }
        changed
    }

    /// Takes away the echoes played last over [`ECHO_LASTS`] ago; whether
    /// any went.
    pub fn forget_echoes(&mut self, now: std::time::Instant) -> bool {
        let before = self.echoes.len();
        self.echoes
            .retain(|echo| now.saturating_duration_since(echo.at) < ECHO_LASTS);
        self.echoes.len() != before
    }
}

/// A join sound the Discord account's settings give.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JoinSound {
    /// The server it plays in; none for every server without its own.
    pub server: Option<String>,
    pub sound: String,
    /// The sound's own server; none for Discord's own.
    pub guild: Option<String>,
}

/// The name of the group of the call's server's most played sounds, which
/// the soundboard shows as "Top Sounds in {guildName}".
pub const TOP_SOUNDS: &str = "Top Sounds";

/// A group of soundboard sounds: the account's favourites, the call's
/// server's top sounds, a server's, or Discord's own.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SoundGroup {
    pub name: String,
    pub sounds: Vec<SoundChoice>,
    /// The server the sounds are from, by Discord id; none for the
    /// favourites and Discord's own.
    pub server: Option<String>,
    /// Those of its sounds, by id, that Soundboard Everywhere plays through
    /// the microphone, so not while muted ([`State::muted_sounds`]).
    pub through_mic: Vec<String>,
}

/// A soundboard sound, as the soundboard offers it.
#[derive(Clone, Debug, PartialEq)]
pub struct SoundChoice {
    pub id: String,
    pub name: String,
    /// Its Unicode emoji, or empty.
    pub emoji: String,
    /// Its custom emoji's picture.
    pub picture: Option<String>,
    /// Among the account's favourites.
    pub favorite: bool,
    /// The server it's from; none for Discord's own.
    pub guild: Option<String>,
    /// How loud it plays, from 0 to 100, as whoever added it chose.
    pub volume: u8,
    /// Who added it, by Discord id; none for Discord's own.
    pub added_by: Option<String>,
}

/// `text` as the soundboard's search compares it: in lower case, its
/// accents dropped and its fancy letters plain, so "Café" matches "cafe".
pub fn search_fold(text: &str) -> String {
    use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};
    text.nfkd()
        .filter(|letter| !is_combining_mark(*letter))
        .flat_map(char::to_lowercase)
        .collect()
}

impl SoundChoice {
    /// What the search looks for its words in, each folded by
    /// [`search_fold`]: its name, then its emoji's name and short codes.
    pub fn words(&self) -> Vec<String> {
        let mut words = vec![search_fold(&self.name)];
        if let Some(emoji) = emojis::get(&self.emoji) {
            words.push(search_fold(emoji.name()));
            let codes = emoji.shortcodes();
            words.extend(codes.map(|code| search_fold(&code.replace('_', " "))));
        }
        words
    }

    /// Whether its name, or its emoji's name or short code, holds `query`,
    /// already folded by [`search_fold`]; anything does an empty one.
    pub fn matches(&self, query: &str) -> bool {
        query.is_empty() || self.words().iter().any(|word| word.contains(query))
    }
}

impl State {
    /// The soundboard's speakers, when they aren't the call's own.
    pub fn soundboard_apart(&self) -> Option<&str> {
        self.soundboard_speaker
            .as_deref()
            .filter(|id| self.speaker.as_deref() != Some(*id))
    }

    /// The speakers for a sound of the soundboard's played outside the
    /// call's mix: its own while they're connected, else the call's.
    pub fn soundboard_plays_on(&self) -> Option<&str> {
        self.soundboard_speaker
            .as_deref()
            .filter(|id| {
                self.speakers.is_empty()
                    || id.starts_with(NAMED)
                    || self.speakers.iter().any(|device| device.id == *id)
            })
            .or(self.speaker.as_deref())
    }
}

impl Default for State {
    fn default() -> Self {
        Self {
            phase: Phase::Disconnected,
            room: None,
            name: String::new(),
            muted: true,
            deafened: false,
            unmute_on_undeafen: false,
            participants: vec![],
            microphones: vec![],
            speakers: vec![],
            cameras: vec![],
            microphone: None,
            speaker: None,
            soundboard_speaker: None,
            camera: None,
            error: None,
            warning: None,
            sharing: None,
            watching: Vec::new(),
            unwatched: None,
            quality: StreamQuality::default(),
            camera_quality: CameraQuality::default(),
            camera_phase: CameraPhase::Off,
            can_film: false,
            link: None,
            link_quality: Quality::Unknown,
            end_to_end: false,
            soundboard: None,
            played_sounds: Arc::from([]),
            echoes: Vec::new(),
            reactions: Vec::new(),
            clip: None,
            silence: None,
            struggling: false,
            clipping: false,
            microphone_away: false,
            speakers_away: false,
        }
    }
}

impl State {
    pub fn active(&self) -> bool {
        self.phase != Phase::Disconnected
    }
    /// The soundboard's sounds, by id, that being muted keeps from playing,
    /// as they go through the microphone; none while it's on.
    pub fn muted_sounds(&self) -> std::collections::HashSet<&str> {
        let groups = self.soundboard.as_deref().filter(|_| self.muted);
        let groups = groups.unwrap_or_default().iter();
        groups
            .flat_map(|group| group.through_mic.iter().map(String::as_str))
            .collect()
    }
    /// `user`'s stream isn't watched any more.
    pub(crate) fn stop_watching(&mut self, user: &str) {
        self.watching.retain(|shown| shown.user != user);
        let before = self.unwatched.as_ref().map_or(0, |(_, count)| *count);
        self.unwatched = Some((user.to_owned(), before + 1));
    }
    fn disconnected(&mut self) {
        self.phase = Phase::Disconnected;
        self.room = None;
        self.participants.clear();
        self.muted = true;
        self.deafened = false;
        self.unmute_on_undeafen = false;
        self.warning = None;
        self.sharing = None;
        self.watching.clear();
        self.unwatched = None;
        self.camera_phase = CameraPhase::Off;
        self.can_film = false;
        self.link = None;
        self.link_quality = Quality::Unknown;
        self.end_to_end = false;
        self.soundboard = None;
        self.echoes.clear();
        self.reactions.clear();
        self.silence = None;
        self.struggling = false;
        self.clipping = false;
        self.microphone_away = false;
        self.speakers_away = false;
    }
}

#[derive(Clone)]
pub enum Command {
    Join(String),
    Leave,
    /// Unmuting while deafened undeafens too.
    Mute(bool),
    /// Deafening mutes as well; undeafening unmutes, unless the user had
    /// muted before.
    Deafen(bool),
    /// Deafens with the user's own mute off, as a call joined deafened and
    /// unmuted starts: the microphone stays off until undeafened.
    DeafenUnmuted,
    Devices,
    Microphone(String),
    Speaker(String),
    /// Play the soundboard's sounds on the speakers with this id from now
    /// on, or on the call's for none.
    SoundboardSpeaker(Option<String>),
    /// Film with the camera with this id from now on.
    Camera(String),
    /// Turn this account's camera on or off in the call.
    Video(bool),
    /// Film at this quality from now on, the camera going on if it's on;
    /// remembered for next time.
    CameraQuality(CameraQuality),
    /// Share a screen or window with Discord's Go Live, at this quality,
    /// which is remembered for next time; and whether to tell the account's
    /// friends in the server once it's live ("Notify my friends in the
    /// server", which a DM's call leaves out).
    GoLive(StreamQuality, bool),
    /// BadgeFarmer: go live with a still black picture, the smallest there
    /// is at one frame a second, with no sound and nothing captured, for a
    /// second account to watch (`stream_worker::Source::Blank`).
    GoLiveBlank,
    /// Share the screen or window picked last in place of the one shared,
    /// keeping the stream; in a Wayland session, what the system's dialog picks.
    SwitchLive,
    /// Share at this quality from now on, the stream going on; remembered
    /// for next time.
    StreamQuality(StreamQuality),
    StopLive,
    /// Send this account's stream blurred whole, or sharp again, the
    /// stream going on; off each time it starts.
    BlurStream(bool),
    /// Pause this account's stream on a still picture, no frame of what's
    /// shared leaving meanwhile, or go on; never paused as it starts.
    PauseStream(Option<crate::on_air::Still>),
    /// Have who watches see this part of what's shared, or the whole; the
    /// whole each time the stream starts.
    StreamView(Option<crate::on_air::View>),
    /// Change the whiteboard this account shares; nothing while it shares
    /// something else.
    Board(crate::ink::Edit),
    /// Hide these areas of what's shared from whoever watches, and no other;
    /// none each time the stream starts.
    StreamAreas(Vec<crate::on_air::Area>),
    /// Tell this account's stream what's drawn over what's shared.
    StreamInk(crate::on_air::Ink),
    /// Receive the cameras and streams within this limit from now on
    /// ([`set_receive_limit`]).
    ReceiveLimit(ReceiveLimit),
    /// Play the soundboard sound with this id for everyone in the call.
    Soundboard(String),
    /// The button of the soundboard sound with this id is pressed: its file is
    /// had, if it isn't kept, before the press ends and plays it.
    LoadSound(String),
    /// Play the soundboard sound with this id here only, to hear it first.
    PreviewSound(String),
    /// Add the soundboard sound with this id to the account's favourites,
    /// or take it out.
    FavoriteSound(String, bool),
    /// Send this emoji to everyone in the call, as Discord's voice channel
    /// effects: a Unicode one, or a custom one as `name:id`.
    React(String),
    /// Watch the participant with this id's stream, beside those watched.
    Watch(String),
    /// Stop watching this participant's stream, or every one.
    StopWatching(Option<String>),
    /// Remove memberships this device left in voice channels, for example
    /// after BACKCORD was killed. Ignored during a call.
    LeaveStale,
    /// Tell the network again whether this account is muted and deafened,
    /// as fake mute or fake deafen changed; ignored outside a Discord call.
    Announce,
    /// Save the last seconds of the stream watched last, or else of this
    /// account's own, as a clip, an MP4 file at this path, or at a `.png`
    /// path a screenshot of the stream; see [`crate::clips`].
    Clip(std::path::PathBuf),
    /// The same of this account's own stream, whoever's is watched.
    ClipOwn(std::path::PathBuf),
    /// Save the picture the watched stream of the user with this id shows, as
    /// a PNG at this path: the frozen one while it's frozen. It needs no
    /// clipping.
    Still(String, std::path::PathBuf),
    /// Freeze the watched stream of the user with this id on the picture it
    /// shows, its sound going on, or go back to live. Here alone: neither
    /// Discord nor its streamer is told.
    Freeze(String, bool),
    /// Keep this many seconds of streams for clips from now on, 0 for
    /// none.
    ClipLength(u32),
}

/// What became of the last clip asked for, by its number, which counts
/// the clips asked for in this run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClipNote {
    /// Saving the file at the path.
    Saving(u64, std::path::PathBuf),
    Saved(u64, std::path::PathBuf),
    /// Why the file at the path wasn't saved.
    Failed(u64, String, std::path::PathBuf),
}

impl ClipNote {
    pub fn number(&self) -> u64 {
        match self {
            ClipNote::Saving(number, _)
            | ClipNote::Saved(number, _)
            | ClipNote::Failed(number, ..) => *number,
        }
    }

    /// The file it is about.
    pub fn path(&self) -> &std::path::Path {
        match self {
            ClipNote::Saving(_, path) | ClipNote::Saved(_, path) | ClipNote::Failed(.., path) => {
                path
            }
        }
    }

    /// It is about a screenshot, a PNG, not a clip.
    pub fn is_screenshot(&self) -> bool {
        self.path()
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("png"))
    }
}

/// The networks whose voice channels can be joined, one call at a time.
pub(crate) struct Calls {
    /// The session lease holds the SDK store lock until native departure finishes.
    #[cfg(feature = "matrix")]
    pub session: SessionLease,
    /// The linked Discord account, which linking or unlinking changes while
    /// BACKCORD runs.
    #[cfg(feature = "discord")]
    pub discord: watch::Receiver<Option<Discord>>,
}

pub struct Controller {
    commands: Option<mpsc::UnboundedSender<Command>>,
    pub states: watch::Receiver<State>,
    thread: Option<thread::JoinHandle<()>>,
    // What `restart` starts again with.
    #[cfg(feature = "matrix")]
    devices: Option<PathBuf>,
    #[cfg(all(feature = "matrix", feature = "discord"))]
    discord: watch::Receiver<Option<Discord>>,
}

impl Controller {
    #[cfg(all(test, feature = "matrix"))]
    pub(crate) fn start(session: SessionLease) -> Result<Self> {
        let calls = Calls {
            session,
            #[cfg(feature = "discord")]
            discord: watch::channel(None).1,
        };
        Self::start_remembering(calls, None)
    }

    /// Starts with the devices chosen earlier on this machine, and saves each
    /// new choice to `devices`, a file that never leaves it.
    pub(crate) fn start_remembering(calls: Calls, devices: Option<PathBuf>) -> Result<Self> {
        #[cfg(all(feature = "matrix", feature = "discord"))]
        let discord = calls.discord.clone();
        #[cfg(feature = "matrix")]
        let remembered = devices.clone();
        let (commands, receiver) = mpsc::unbounded_channel();
        let mut initial = State::default();
        if let Some(path) = &devices {
            let chosen = Chosen::read(path);
            initial.microphone = chosen.microphone;
            initial.speaker = chosen.speaker;
            initial.soundboard_speaker = chosen.soundboard_speaker;
            initial.camera = chosen.camera;
            initial.quality = chosen.quality;
            initial.camera_quality = chosen.camera_quality;
        }
        let (states, snapshots) = watch::channel(initial.clone());
        let worker = thread::Builder::new()
            .name("backcord-voice".into())
            .spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build();
                match runtime {
                    Ok(runtime) => runtime.block_on(
                        tokio::task::LocalSet::new()
                            .run_until(worker(calls, receiver, states, initial, devices)),
                    ),
                    Err(_) => {
                        states.send_modify(|state| {
                            state.error = Some(
                                "Could not start voice. Restart BACKCORD and try again.".into(),
                            );
                        });
                    }
                }
            })
            .context("could not start voice worker")?;
        Ok(Self {
            commands: Some(commands),
            states: snapshots,
            thread: Some(worker),
            #[cfg(feature = "matrix")]
            devices: remembered,
            #[cfg(all(feature = "matrix", feature = "discord"))]
            discord,
        })
    }

    /// Starts the worker again after `stop`, as after a failed sign-out.
    #[cfg(feature = "matrix")]
    pub(crate) fn restart(&mut self, session: SessionLease) {
        let calls = Calls {
            session,
            #[cfg(feature = "discord")]
            discord: self.discord.clone(),
        };
        if let Ok(controller) = Self::start_remembering(calls, self.devices.clone()) {
            *self = controller;
        }
    }

    pub fn command(&self, command: Command) -> bool {
        self.commands
            .as_ref()
            .is_some_and(|sender| sender.send(command).is_ok())
    }

    pub async fn stop(&mut self) {
        self.commands.take();
        if let Some(worker) = self.thread.take() {
            let _ = tokio::task::spawn_blocking(move || worker.join()).await;
        }
    }
}

impl Drop for Controller {
    fn drop(&mut self) {
        self.commands.take();
        // Shutdown is bounded by the join and departure deadlines. Keep the
        // process alive long enough to leave Matrix and release audio devices.
        if let Some(worker) = self.thread.take() {
            let _ = worker.join();
        }
    }
}

/// The calls going on, for [`finish_calls`].
static CALLS: crate::runtime::Busy = crate::runtime::Busy::new();

/// Waits as BACKCORD ends, its window gone, for the call it was in to be
/// left, `within` at most. The voice worker leaves it on a thread of its
/// own: ended before that, BACKCORD left the applications it had turned down
/// for the call as low as they were, and a Matrix call's others saw this
/// account stay in it for minutes.
pub fn finish_calls(within: std::time::Duration) {
    if !CALLS.wait(within) {
        tracing::warn!("the call took too long to leave as BACKCORD closed");
    }
}

async fn worker(
    calls: Calls,
    mut commands: mpsc::UnboundedReceiver<Command>,
    snapshots: watch::Sender<State>,
    mut state: State,
    remembered: Option<PathBuf>,
) {
    while let Some(command) = commands.recv().await {
        match command {
            Command::Join(id) => {
                let _calling = CALLS.begin();
                // Chosen in another window since, the call uses them here too.
                Chosen::refresh(remembered.as_deref(), &mut state);
                state.error = None;
                state.room = Some(id.clone());
                state.name.clear();
                state.phase = Phase::Joining;
                state.muted = true;
                state.deafened = false;
                state.unmute_on_undeafen = false;
                snapshots.send_replace(state.clone());
                let result = join(
                    &calls,
                    id,
                    &mut state,
                    &mut commands,
                    &snapshots,
                    remembered.as_deref(),
                )
                .await;
                if let Err(error) = result {
                    state.error = Some(error.to_string());
                }
                state.disconnected();
                trim_after_call();
            }
            Command::Devices => match devices(&mut state) {
                Ok(()) => state.error = None,
                Err(error) => state.error = Some(error.to_string()),
            },
            Command::Microphone(id) => {
                state.microphone = Some(id.clone());
                Chosen::change(remembered.as_deref(), |kept| kept.microphone = Some(id));
            }
            Command::Speaker(id) => {
                state.speaker = Some(id.clone());
                Chosen::change(remembered.as_deref(), |kept| kept.speaker = Some(id));
            }
            Command::SoundboardSpeaker(id) => {
                state.soundboard_speaker.clone_from(&id);
                Chosen::change(remembered.as_deref(), |kept| kept.soundboard_speaker = id);
            }
            Command::Camera(id) => {
                state.camera = Some(id.clone());
                Chosen::change(remembered.as_deref(), |kept| kept.camera = Some(id));
            }
            Command::CameraQuality(quality) => {
                state.camera_quality = quality;
                Chosen::change(remembered.as_deref(), |kept| kept.camera_quality = quality);
            }
            // Kept for the next stream, out of a call too.
            Command::StreamQuality(quality) => {
                state.quality = quality;
                Chosen::keep_quality(remembered.as_deref(), quality);
            }
            // Nothing to leave: what ended the last call is dismissed.
            Command::Leave => state.error = None,
            #[cfg(feature = "matrix")]
            Command::LeaveStale => crate::matrix_voice::leave_stale(&calls.session).await,
            _ => {}
        }
        snapshots.send_replace(state.clone());
    }
}

/// glibc keeps the heap a call freed for reuse, 17-20 MiB in a fake Discord
/// call with the microphone on, so BACKCORD would stay at its size in the call.
/// Return it once the call has finished freeing it: its audio threads and
/// connections close on their own after it ends, and a Discord call had freed
/// everything 2 s after leaving. Turning a camera off frees its picture
/// buffers the same way.
pub(crate) fn trim_after_call() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    tokio::task::spawn_local(async {
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
        unsafe extern "C" {
            fn malloc_trim(pad: usize) -> std::ffi::c_int;
        }
        // SAFETY: malloc_trim only returns unused allocator pages to the OS.
        unsafe { malloc_trim(0) };
    });
}

/// One call, from joining until leaving, on the network the channel is from.
#[allow(
    unused_variables,
    reason = "a build without one of the networks leaves some unused"
)]
async fn join(
    calls: &Calls,
    id: String,
    state: &mut State,
    commands: &mut mpsc::UnboundedReceiver<Command>,
    snapshots: &watch::Sender<State>,
    remembered: Option<&Path>,
) -> Result<()> {
    #[cfg(feature = "discord")]
    if crate::network::Network::of(&id) == crate::network::Network::Discord {
        let discord = calls.discord.borrow().clone();
        return match (discord, crate::discord::parse_room(&id)) {
            (Some(discord), Some((guild, channel))) => {
                crate::discord_voice::call(
                    &discord, guild, channel, state, commands, snapshots, remembered,
                )
                .await
            }
            _ => Err(anyhow::anyhow!("Discord isn't linked on this device.")),
        };
    }
    #[cfg(feature = "matrix")]
    return crate::matrix_voice::call(&calls.session, id, state, commands, snapshots, remembered)
        .await;
    #[cfg(not(feature = "matrix"))]
    Err(anyhow::anyhow!(
        "This build of BACKCORD has no Matrix voice."
    ))
}

/// The file in BACKCORD's data folder that remembers the chosen devices.
pub const DEVICES: &str = "devices.json";

/// The devices and stream quality chosen on this machine, kept beside its
/// other local files.
#[derive(Default, serde::Deserialize, serde::Serialize)]
pub(crate) struct Chosen {
    pub(crate) microphone: Option<String>,
    pub(crate) speaker: Option<String>,
    #[serde(default)]
    pub(crate) soundboard_speaker: Option<String>,
    #[serde(default)]
    pub(crate) camera: Option<String>,
    #[serde(default)]
    pub(crate) quality: StreamQuality,
    #[serde(default)]
    pub(crate) camera_quality: CameraQuality,
}

/// A game's preset stands in for the stream quality the person chose
/// (per-game settings), so none is kept over theirs.
static QUALITY_LENT: crate::shared::Shared<bool> = crate::shared::Shared::<bool>::new(false);

/// Per-game settings: from now on the stream's quality is a game's, kept in
/// no file, or the person's own again. Said before the stream goes live, and
/// after it's over.
pub fn lend_quality(lent: bool) {
    QUALITY_LENT.store(lent);
}

impl Chosen {
    /// Keeps the stream quality chosen; of one a game's preset lent, only
    /// whether the pointer shows, which no preset chooses.
    pub(crate) fn keep_quality(path: Option<&Path>, quality: StreamQuality) {
        Self::keep_quality_as(path, quality, QUALITY_LENT.load());
    }

    fn keep_quality_as(path: Option<&Path>, quality: StreamQuality, lent: bool) {
        Self::change(path, |kept| {
            kept.quality = if lent {
                StreamQuality {
                    cursor: quality.cursor,
                    ..kept.quality
                }
            } else {
                quality
            };
        });
    }

    pub(crate) fn read(path: &Path) -> Self {
        backcord_discord::kept_file::read(path)
    }

    /// Puts in `state` what `path` keeps now, which a chat window or the
    /// main one may have changed since this one read it. Without a file that
    /// reads, what `state` has stays.
    pub(crate) fn refresh(path: Option<&Path>, state: &mut State) {
        let Some(path) = path else { return };
        if let Ok(Some(bytes)) = backcord_discord::kept_file::bytes(path)
            && let Ok(kept) = serde_json::from_slice::<Self>(&bytes)
        {
            state.microphone = kept.microphone;
            state.speaker = kept.speaker;
            state.soundboard_speaker = kept.soundboard_speaker;
            state.camera = kept.camera;
            state.quality = kept.quality;
            state.camera_quality = kept.camera_quality;
        }
    }

    /// Takes a choice of device or quality made while a call connects, and
    /// keeps it at once, as the next call reads the file again; any other
    /// command does nothing.
    #[cfg(any(feature = "discord", feature = "matrix", test))]
    pub(crate) fn choose(path: Option<&Path>, state: &mut State, command: Command) {
        match command {
            Command::Microphone(id) => {
                state.microphone = Some(id.clone());
                Self::change(path, |kept| kept.microphone = Some(id));
            }
            Command::Speaker(id) => {
                state.speaker = Some(id.clone());
                Self::change(path, |kept| kept.speaker = Some(id));
            }
            Command::SoundboardSpeaker(id) => {
                state.soundboard_speaker.clone_from(&id);
                Self::change(path, |kept| kept.soundboard_speaker = id);
            }
            Command::Camera(id) => {
                state.camera = Some(id.clone());
                Self::change(path, |kept| kept.camera = Some(id));
            }
            Command::CameraQuality(quality) => {
                state.camera_quality = quality;
                Self::change(path, |kept| kept.camera_quality = quality);
            }
            Command::StreamQuality(quality) => {
                state.quality = quality;
                Self::keep_quality(path, quality);
            }
            _ => {}
        }
    }

    /// Changes in the file at `path` only what `set` does: the rest stays as
    /// it's there, which another window may have changed. Written whole from
    /// one window's state, a call in a chat window put the old microphone
    /// back.
    pub(crate) fn change(path: Option<&Path>, set: impl FnOnce(&mut Self)) {
        let Some(path) = path else { return };
        let mut chosen = Self::read(path);
        set(&mut chosen);
        // Written beside it, then over it, so a crash or a power cut
        // mid-write leaves the old choices whole: written in place, a short
        // file read as none, and every device went back to the default.
        let result = serde_json::to_vec_pretty(&chosen)
            .map_err(std::io::Error::other)
            .and_then(|bytes| backcord_discord::kept_file::write(path, bytes));
        if let Err(error) = result {
            tracing::warn!(%error, "could not remember the chosen devices and stream quality");
        }
    }
}

/// The system's microphones, speakers and cameras.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Devices {
    pub microphones: Vec<Device>,
    pub speakers: Vec<Device>,
    pub cameras: Vec<Device>,
}

/// The system's devices, listed without opening any of them.
pub fn list_devices() -> Result<Devices> {
    let mut state = State::default();
    devices(&mut state)?;
    Ok(Devices {
        microphones: state.microphones,
        speakers: state.speakers,
        cameras: state.cameras,
    })
}

pub(crate) fn devices(state: &mut State) -> Result<()> {
    state.cameras = crate::camera::list();
    let audio = audio()?;
    collect_devices(&audio, state);
    Ok(())
}

pub(crate) fn audio() -> Result<PlatformAudio> {
    crate::mic_gain::install();
    PlatformAudio::new().map_err(|_| {
        anyhow::anyhow!(
            "Audio devices are unavailable. Check your system's audio service and permissions."
        )
    })
}

pub(crate) fn collect_devices(audio: &PlatformAudio, state: &mut State) {
    state.microphones = audio
        .recording_devices()
        .map(|device| Device {
            id: device_id(device.id.as_str(), &device.name),
            name: device.name,
        })
        .collect();
    state.speakers = audio
        .playout_devices()
        .map(|device| Device {
            id: device_id(device.id.as_str(), &device.name),
            name: device.name,
        })
        .collect();
    let (microphone, speakers) = crate::audio_io::default_names();
    default_first(&mut state.microphones, microphone);
    default_first(&mut state.speakers, speakers);
}

/// Lists the system's default, now the device `name`, first, as PulseAudio
/// lists it itself: choosing it follows the default as it changes.
fn default_first(devices: &mut Vec<Device>, name: Option<String>) {
    if let Some(name) = name
        && !devices.is_empty()
    {
        let name = format!("{DEFAULT}{name}");
        devices.insert(
            0,
            Device {
                id: device_id("", &name),
                name,
            },
        );
    }
}

/// What the system's default is listed with before its name.
pub(crate) const DEFAULT: &str = "default: ";

/// WebRTC's PulseAudio devices have no GUID, and LiveKit selects only by GUID,
/// which would always pick the first device. Those devices go by name instead,
/// as `name:` and the name WebRTC reports.
pub(crate) fn device_id(guid: &str, name: &str) -> String {
    if guid.is_empty() {
        format!("{NAMED}{name}")
    } else {
        guid.into()
    }
}

/// Marks a device id made from the device's name.
pub const NAMED: &str = "name:";

#[cfg(test)]
mod tests {
    use super::*;

    /// The soundboard's search, as Discord's: by the sound's name or its
    /// emoji's, whatever the case or accents.
    #[test]
    fn a_sound_played_again_counts_on_its_echo_until_it_lasted() {
        let sound = |id: &str| SoundChoice {
            id: id.into(),
            name: id.into(),
            emoji: String::new(),
            picture: None,
            favorite: false,
            guild: None,
            volume: 100,
            added_by: None,
        };
        let mut state = State::default();
        let now = std::time::Instant::now();
        state.echo(sound("1"), Origin::Discord, "ann", now);
        state.echo(sound("1"), Origin::Discord, "bob", now);
        state.echo(sound("1"), Origin::Discord, "ann", now);
        assert_eq!(state.echoes.len(), 1);
        assert_eq!(state.echoes[0].count, 3);
        assert_eq!(state.echoes[0].players, ["bob", "ann"]);
        for id in ["2", "3", "4"] {
            state.echo(sound(id), Origin::Discord, "ann", now);
        }
        let ids: Vec<_> = state
            .echoes
            .iter()
            .map(|echo| echo.sound.id.as_str())
            .collect();
        assert_eq!(ids, ["2", "3", "4"], "the oldest goes past the most");
        assert!(!state.forget_echoes(now + ECHO_LASTS / 2));
        assert!(state.forget_echoes(now + ECHO_LASTS));
        assert!(state.echoes.is_empty());
    }

    #[test]
    fn a_sound_matches_by_its_name_or_emoji_whatever_the_case_or_accents() {
        let sound = SoundChoice {
            id: "1".into(),
            name: "Crème Brûlée".into(),
            emoji: "🎺".into(),
            picture: None,
            favorite: false,
            guild: None,
            volume: 100,
            added_by: None,
        };
        let matches = |query: &str| sound.matches(&search_fold(query));
        assert!(matches(""));
        assert!(matches("creme"));
        assert!(matches("BRÛL"));
        assert!(matches("trumpet"), "the emoji's name");
        assert!(!matches("airhorn"));
    }

    #[test]
    fn a_cameras_quality_asks_its_size_and_a_bitrate_to_match() {
        let quality = |resolution, fps| CameraQuality { resolution, fps };
        assert_eq!(quality(Resolution::P720, 30).size(), (1280, 720, 30));
        assert_eq!(quality(Resolution::P144, 15).size(), (256, 144, 15));
        assert_eq!(quality(Resolution::P480, 30).size(), (854, 480, 30));
        assert_eq!(quality(Resolution::Source, 60).size(), (3840, 2160, 60));
        assert_eq!(CameraQuality::bitrate(1280, 720, 30), 2500);
        assert!(CameraQuality::bitrate(1920, 1080, 30) > 4000);
        assert!(CameraQuality::bitrate(1920, 1080, 60) > CameraQuality::bitrate(1920, 1080, 30));
        assert_eq!(CameraQuality::bitrate(256, 144, 15), 158);
        assert_eq!(CameraQuality::bitrate(16, 16, 15), 150);
    }

    #[test]
    fn the_systems_default_is_listed_first_where_the_system_names_it() {
        let headset = Device {
            id: "{0.0.1}".into(),
            name: "Headset".into(),
        };
        let mut devices = vec![headset.clone()];
        default_first(&mut devices, None);
        assert_eq!(devices, std::slice::from_ref(&headset));
        default_first(&mut devices, Some("Speakers".into()));
        assert_eq!(devices[0].id, "name:default: Speakers");
        assert_eq!(devices[0].name, "default: Speakers");
        assert_eq!(devices[1..], [headset]);
        let mut none = vec![];
        default_first(&mut none, Some("Speakers".into()));
        assert!(none.is_empty(), "nothing to choose from");
    }

    /// Each stream no longer watched is told apart from the last, the same
    /// one refused twice too, though neither was seen being watched.
    #[test]
    fn a_stream_no_longer_watched_is_counted() {
        let mut state = State::default();
        for (count, user) in [(1, "2"), (2, "2"), (3, "3")] {
            state.watching.push(Watching {
                user: user.into(),
                name: "Ann".into(),
                opening: true,
                frames: None,
                viewers: vec![],
                quality: None,
                paused: false,
                frozen: false,
            });
            state.stop_watching(user);
            assert!(state.watching.is_empty());
            assert_eq!(state.unwatched, Some((user.to_owned(), count)));
        }
        state.disconnected();
        assert_eq!(state.unwatched, None, "the next call counts anew");
    }

    #[test]
    fn devices_without_a_guid_are_known_by_name_and_choices_stay_on_disk() {
        assert_eq!(device_id("", "Null Output"), "name:Null Output");
        assert_eq!(device_id("{0.0.1}", "Speakers"), "{0.0.1}");
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(DEVICES);
        assert!(Chosen::read(&path).microphone.is_none());
        let state = State {
            microphone: Some("name:USB Microphone".into()),
            speaker: Some("name:Null Output".into()),
            camera: Some("usb-0000:00:14.0-1".into()),
            quality: StreamQuality {
                resolution: Resolution::Source,
                fps: 60,
                high_quality: true,
                cursor: false,
            },
            camera_quality: CameraQuality {
                resolution: Resolution::P1080,
                fps: 60,
            },
            ..Default::default()
        };
        Chosen::change(Some(&path), |kept| {
            kept.microphone.clone_from(&state.microphone);
            kept.speaker.clone_from(&state.speaker);
            kept.camera.clone_from(&state.camera);
            kept.quality = state.quality;
            kept.camera_quality = state.camera_quality;
        });
        assert!(
            !path.with_extension("json.tmp").exists(),
            "written beside, then moved over"
        );
        let chosen = Chosen::read(&path);
        assert_eq!(chosen.microphone.as_deref(), Some("name:USB Microphone"));
        assert_eq!(chosen.speaker.as_deref(), Some("name:Null Output"));
        assert_eq!(chosen.camera.as_deref(), Some("usb-0000:00:14.0-1"));
        assert_eq!(chosen.quality, state.quality);
        assert_eq!(chosen.camera_quality, state.camera_quality);
        // Choices saved before there was a quality to choose still load.
        std::fs::write(
            &path,
            br#"{"microphone": null, "speaker": "name:Null Output"}"#,
        )
        .unwrap();
        assert_eq!(Chosen::read(&path).quality, StreamQuality::default());
        assert!(
            Chosen::read(&path).quality.cursor,
            "the cursor shows unless turned off"
        );
        assert_eq!(Chosen::read(&path).camera_quality, CameraQuality::default());
        // A quality saved before the cursor could be hidden shows it.
        std::fs::write(
            &path,
            br#"{"microphone": null, "speaker": null, "quality": {"resolution": "p720", "fps": 15}}"#,
        )
        .unwrap();
        assert!(Chosen::read(&path).quality.cursor);
        std::fs::write(&path, b"not json").unwrap();
        assert!(Chosen::read(&path).speaker.is_none());
    }

    #[test]
    fn a_quality_lent_to_a_game_isnt_kept_over_the_persons_own() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(DEVICES);
        let own = StreamQuality {
            resolution: Resolution::Source,
            fps: 15,
            high_quality: true,
            cursor: true,
        };
        Chosen::keep_quality_as(Some(&path), own, false);
        assert_eq!(Chosen::read(&path).quality, own);
        let lent = StreamQuality {
            resolution: Resolution::P1080,
            fps: 60,
            high_quality: false,
            cursor: false,
        };
        Chosen::keep_quality_as(Some(&path), lent, true);
        assert_eq!(
            Chosen::read(&path).quality,
            StreamQuality {
                cursor: false,
                ..own
            },
            "only whether the pointer shows"
        );
        Chosen::keep_quality_as(Some(&path), lent, false);
        assert_eq!(Chosen::read(&path).quality, lent);
    }

    /// A device chosen while a Matrix call connected was used in that call
    /// alone: the next one read the old one again.
    #[test]
    fn a_device_chosen_while_a_call_connects_is_kept() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(DEVICES);
        Chosen::change(Some(&path), |kept| {
            kept.microphone = Some("old".into());
            kept.speaker = Some("headset".into());
        });
        let mut state = State::default();
        Chosen::refresh(Some(&path), &mut state);
        Chosen::choose(Some(&path), &mut state, Command::Microphone("new".into()));
        assert_eq!(state.microphone.as_deref(), Some("new"));
        Chosen::refresh(Some(&path), &mut state);
        assert_eq!(state.microphone.as_deref(), Some("new"), "the next call's");
        assert_eq!(state.speaker.as_deref(), Some("headset"));
    }

    /// The soundboard's speakers are kept beside the call's; a file from
    /// before they could be chosen has none, and they play with the call.
    #[test]
    fn the_soundboards_speakers_are_kept_and_stand_aside_only_if_others() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(DEVICES);
        std::fs::write(&path, br#"{"microphone": null, "speaker": "headset"}"#).unwrap();
        let mut state = State::default();
        Chosen::refresh(Some(&path), &mut state);
        assert_eq!(state.soundboard_apart(), None);
        assert_eq!(state.soundboard_plays_on(), Some("headset"));

        let choose = |state: &mut State, id: Option<&str>| {
            let command = Command::SoundboardSpeaker(id.map(str::to_owned));
            Chosen::choose(Some(&path), state, command);
        };
        choose(&mut state, Some("desk"));
        let mut again = State::default();
        Chosen::refresh(Some(&path), &mut again);
        assert_eq!(again.soundboard_apart(), Some("desk"));
        assert_eq!(again.soundboard_plays_on(), Some("desk"));
        // Not connected, a sound played outside the call's mix goes where
        // the call does.
        again.speakers = vec![Device {
            id: "headset".into(),
            name: "Headset".into(),
        }];
        assert_eq!(again.soundboard_plays_on(), Some("headset"));

        choose(&mut state, Some("headset"));
        assert_eq!(state.soundboard_apart(), None, "the call's own");
        choose(&mut state, None);
        assert!(Chosen::read(&path).soundboard_speaker.is_none());
    }

    /// A chat window that opened before the microphone was changed called
    /// with the old one, and wrote it back for the next start.
    #[test]
    fn a_device_chosen_in_another_window_is_used_and_stays() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(DEVICES);
        let mut chat = State {
            microphone: Some("old".into()),
            speaker: Some("headset".into()),
            ..Default::default()
        };
        Chosen::refresh(Some(&path), &mut chat);
        assert_eq!(chat.microphone.as_deref(), Some("old"), "nothing kept yet");
        // The main window's choices, then the chat window's camera.
        Chosen::change(Some(&path), |kept| {
            kept.microphone = Some("new".into());
            kept.speaker = Some("headset".into());
        });
        Chosen::change(Some(&path), |kept| kept.camera = Some("webcam".into()));
        let kept = Chosen::read(&path);
        assert_eq!(kept.microphone.as_deref(), Some("new"));
        assert_eq!(kept.camera.as_deref(), Some("webcam"));
        Chosen::refresh(Some(&path), &mut chat);
        assert_eq!(chat.microphone.as_deref(), Some("new"), "the call's");
        assert_eq!(chat.speaker.as_deref(), Some("headset"));
        // One that doesn't read leaves the call's devices as they are.
        std::fs::write(&path, b"not json").unwrap();
        Chosen::refresh(Some(&path), &mut chat);
        assert_eq!(chat.microphone.as_deref(), Some("new"));
    }
}
