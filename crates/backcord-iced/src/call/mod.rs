//! The call this account is in, wherever the window shows it:
//!
//! - `stage/`, a call's stage: its tiles, the controls under it, a voice
//!   channel's Join;
//! - `dock.rs`, the dock above the account's card: how the call is, its
//!   channel, sharing, and the soundboard, camera and share buttons;
//! - `popups/`, what opens from the controls: the device menus with the
//!   microphone's level, the share menu, the soundboard, someone's volumes;
//! - `details.rs`, the connection in detail from the signal: the ping, its
//!   graph, the loss, the privacy code and the stream's encoding;
//! - `camera_preview.rs`, "Ready to video chat?" before the camera goes
//!   on, with its preview;
//! - `dm.rs`, a DM's call: its invitation above the messages, a call
//!   ringing elsewhere, and the question before switching calls;
//! - `corner.rs`, the stream or camera kept in a corner while the call is
//!   off screen, and the large tile full screen;
//! - `popout.rs`, a stream or a camera popped out into a window of its own,
//!   which can stay on top of other apps;
//! - `stage_channel.rs`, a Discord stage's topic, its audience and what
//!   its speakers, audience and moderators may do;
//! - `microphone_notice.rs`, the dock's word on a microphone that gives
//!   nothing, or whose noise suppression is too much for the computer;
//! - `new_device.rs`, the account card's suggestion to switch to an audio
//!   device just plugged in;
//! - `headset_notice.rs`, the dock's word on a Bluetooth headset used as the
//!   microphone;
//! - `stream_words.rs`, a title and a note for the stream, and posting them;
//! - `moments.rs`, the moments of this account's stream marked while live;
//! - `pause_all.rs`, the camera, the microphone and the stream off at once,
//!   and back.
//!
//! The tiles are the kit's [`crate::tile`]; a frame is drawn by
//! [`crate::video`].

pub mod activities;
pub mod awake;
pub mod backy;
pub mod board;
pub mod camera_preview;
pub mod corner;
pub mod details;
pub mod dm;
pub mod dock;
pub(crate) mod flight;
pub mod headset_notice;
pub mod lights;
pub mod microphone_notice;
pub mod moments;
pub mod new_device;
pub mod on_air;
pub mod pause_all;
pub mod popout;
pub(crate) mod popups;
pub mod stage;
pub mod stage_channel;
pub mod stream_words;
pub mod viewing;

use std::{cell::Cell, rc::Rc, sync::Arc};

use backcord_core::{
    application::Action,
    chat::VoicePerson,
    meter::InputMeter,
    sounds::Sound,
    voice::{self, Command, Phase},
};
use iced::{Point, Rectangle, Task, Vector};

#[cfg(test)]
pub use details::LinkEvent;
pub use details::{DebugTab, Tab as LinkTab};
pub use popups::Volumes;
pub use popups::device_rows;
#[cfg(test)]
pub use popups::{Listing, ShareEvent};
pub use stage::{Focus, light};

use crate::app::{App, Message};
use crate::widgets::tile_motion::{Leaving, Way};

/// Someone's muted and deafened marks, in a voice channel's list and on
/// their call tile, as Phoenix's: the crossed-out microphone, then the
/// crossed-out headphones, each with whether a server's moderator set it
/// (the voice state's `mute` and `deaf`, drawn red, against their own
/// `self_mute` and `self_deaf`, grey; the server's wins when both are)
/// and Discord's tooltip for it.
pub(crate) fn voice_marks(
    muted: bool,
    server_muted: bool,
    deafened: bool,
    server_deafened: bool,
) -> impl Iterator<Item = (crate::pictures::Icon, bool, &'static str)> {
    use crate::pictures::Icon;
    use backcord_iced_kit::i18n::tr;
    [
        (
            muted || server_muted,
            Icon::MicOff,
            server_muted,
            if server_muted {
                tr("Server Muted")
            } else {
                tr("Muted")
            },
        ),
        (
            deafened || server_deafened,
            Icon::HeadphoneOff,
            server_deafened,
            if server_deafened {
                tr("Server Deafened")
            } else {
                tr("Deafened")
            },
        ),
    ]
    .into_iter()
    .filter(|mark| mark.0)
    .map(|(_, icon, server, label)| (icon, server, label))
}

/// The stage's tiles as last placed: what each showed, in order, which was
/// large, whether over the whole window, and each one's place by what it
/// shows, with the way off it glides home from and since when.
#[derive(Default)]
pub struct Glides {
    pub keys: Vec<String>,
    pub focused: Option<usize>,
    /// The streams side by side, by their places, and how many times their
    /// shares changed by themselves.
    pub side: Option<(u32, Vec<usize>)>,
    pub full: bool,
    pub at: std::collections::HashMap<String, (iced::Rectangle, Way, std::time::Instant)>,
    /// When those who came while it showed did, by the same.
    pub joined: std::collections::HashMap<String, std::time::Instant>,
}

/// The call's own state in the window: what the stage shows large, its
/// scroll, what's open, the corner picture, the ring.
#[derive(Default)]
pub struct Call {
    pub focus: Option<Focus>,
    /// The whiteboard to share, its pages kept while BACKCORD runs.
    pub board: board::Board,
    /// What's drawn over anything else it shares.
    pub drawing: stage::draw::Drawing,
    /// The parts of it nobody watching can read.
    pub areas: stage::areas::Areas,
    /// Since when it's live, and how many of its moments were marked.
    pub live: moments::Live,
    /// The stream paused as the PC was locked, until it goes on.
    pub lock_paused: Option<std::sync::Weak<backcord_core::frames::Frames>>,
    /// The applications listed to share a screen's sound from, while the
    /// list is open in the live menu.
    pub stream_apps: Option<Vec<String>>,
    /// The cameras and streams upscaled from their menus, by their video's
    /// key (a participant's id, or `stream:` and the streamer's), and
    /// which Upscale each has, while that viewing of it lasts
    /// ([`viewing`]).
    pub upscaled: std::collections::HashMap<String, crate::upscale::Kind>,
    /// The cameras and streams AI Smoothness smooths, ticked in their
    /// menus, by their video's key, while that viewing of it lasts.
    pub smoothed: std::collections::HashSet<String>,
    /// The viewing each of those was chosen for, by its video's key.
    pub viewings: std::collections::HashMap<String, viewing::Viewing>,
    /// Where each stage tile was last placed, to slide from when people
    /// come or go.
    pub glides: std::cell::RefCell<Glides>,
    /// The stage's tiles' last drawings, and those gone still drawn on
    /// their way out.
    pub leaving: Leaving,
    /// Whose streams were watched as the window last looked, so the one
    /// Watch Stream asked for starts large.
    pub watched: Vec<String>,
    /// The streamer whose stream Watch Stream asked for, shown large once
    /// it's watched, as Phoenix's.
    pub watch_large: Option<String>,
    /// The stream no longer watched last (`voice::State::unwatched`) as
    /// Watch Stream asked: another since may be the one it asked for.
    pub unwatched_before: Option<(String, u64)>,
    /// When each stream's preview was last asked for, by its streamer.
    pub previews_asked: std::collections::HashMap<String, std::time::Instant>,
    /// The streams watched side by side.
    pub side: stage::side::Side,
    /// The large tile over the whole window.
    pub full: bool,
    /// The voice channel's call over the whole screen: only its tiles,
    /// with its chat beside them when that's open.
    pub theatre: bool,
    /// A DM's chat beside its call over the whole screen; a voice
    /// channel's is the core's `voice_chat`.
    pub theatre_chat: bool,
    /// Since when the chat is beside the call, which it slides in from.
    pub chat_since: std::cell::Cell<Option<std::time::Instant>>,
    /// How far the stage is scrolled, and the tile the pointer is on, by its
    /// place.
    pub scrolled: f32,
    pub pointed: Option<usize>,
    /// The popup open from a control, and where that control is.
    pub popup: Option<Popup>,
    /// The henchmen menu's row right-clicked, whose Edit Profile shows.
    pub hench_menu: Option<String>,
    /// Why the avatar picked in a henchman's Edit Profile was refused, by
    /// the henchman's account it was picked for.
    pub hench_avatar_error: Option<(String, String)>,
    /// The soundboard: what's typed in its search, the group its rail
    /// shows alone (none for all), its volume's slider open, and the
    /// slider while it's dragged.
    pub board_query: crate::field::Draft,
    pub board_group: Option<String>,
    /// The sound the arrows chose: what was typed then, and its place among
    /// those listed.
    pub board_keyed: Option<(String, usize)>,
    /// How far down its sounds are scrolled.
    pub board_scroll: f32,
    pub board_volume_open: bool,
    pub board_volume: Option<u32>,
    /// The volume last moved in someone's menu and not kept yet: whether
    /// it's their stream's, and theirs whose.
    pub unkept_volume: Option<(bool, String)>,
    /// The device's volume moved and not kept yet: whether it's the
    /// microphone's.
    pub unkept_device: Option<bool>,
    /// Whose voice's pitch moved in their menu and isn't kept yet, and where
    /// to, in semitones.
    pub unkept_pitch: Option<(String, f32)>,
    /// Another slider of someone's menu, the input menu or Room mode that
    /// moved and isn't kept yet, as the event that keeps it.
    pub unkept_slider: Option<Event>,
    /// The sound whose menu a right click opened, by id.
    pub board_menu: Option<String>,
    /// What's typed in a stage's audience search, and the call's channel it
    /// was typed in: the next stage starts without it.
    pub audience_search: String,
    /// How far down that audience was scrolled when it last told.
    pub audience_scrolled: f32,
    /// The stage's requests to speak are listed in the audience's place.
    pub stage_requests: bool,
    pub audience_of: Option<String>,
    /// The Activities menu's shelf, and an Activity being started.
    pub activities: activities::Activities,
    pub spot: Cell<Rectangle>,
    /// The device list open in a device menu.
    pub listing: bool,
    /// The share menu's choices, once its sources are listed; while
    /// they're being listed, which listing the menu waits for, by its
    /// count (`listings`), so one answering after a cancel opens nothing.
    pub share: Option<popups::Share>,
    pub share_listing: Option<u64>,
    /// The streams and cameras popped out, each into a window of its own.
    pub popouts: Vec<popout::Popout>,
    /// Something went live from the share window in this run, which
    /// Toggle Screen Share's keybind goes live with again.
    pub shared_before: bool,
    /// Go Live's "Notify my friends in the server", as last ticked in this
    /// run; Toggle Screen Share's keybind goes live with it too.
    pub notify_friends: bool,
    pub listings: u64,
    /// The title and note written for the stream.
    pub stream_words: stream_words::Words,
    /// Where the corner picture was left and how large, once moved or
    /// resized; how far it's dragged, and the edges a resize holds.
    pub pip: Option<Rectangle>,
    pub drag: Option<Vector>,
    pub resize: Option<corner::Edges>,
    /// What it keeps clear of when let go, as last drawn.
    pub keep_clear: Cell<Rectangle>,
    /// The corner picture held and moved by the pointer.
    pub carried: corner::Carried,
    /// One of its edges is held, and where the pointer first moved.
    pub grab: Option<Option<Point>>,
    /// The call was connected as the window last looked: it unmutes or
    /// deafens on joining once.
    pub ready: bool,
    /// How Voice Relay was set as the person was told that calls go around
    /// the proxy (`call_tools.rs`): told again only once it's set otherwise.
    pub direct_said: Option<crate::call_tools::RelaySet>,
    /// Whose call it is ([`crate::account::whose`]), and how they were
    /// muted and deafened as last seen in it.
    pub hushed: Option<(String, crate::layout::Hushed)>,
    /// When the window last looked for a sleep of the computer, and whether a
    /// call went on or was about to come back then ([`mute_after_sleep`]).
    pub looked: Option<(backcord_core::clock::Look, bool)>,
    /// A mic test deafened the call, until it's seen to hear again.
    pub tested: bool,
    /// The microphone's level while the input menu shows it, read as
    /// its meter is drawn.
    pub meter: Option<Rc<InputMeter>>,
    /// The input menu's mic test: the microphone played back as a call
    /// sends it, and whether the test deafened the call, to undeafen.
    pub mic_test: Option<backcord_core::discord_audio::GateMeter>,
    pub mic_test_deafened: bool,
    /// The call as that test last saw it: going on, and deafened.
    pub mic_test_saw: (bool, bool),
    /// A call ringing this account, while it rings.
    pub ringer: Option<backcord_core::ring::Ringer>,
    /// Since when the call has been connected, by its room, and the
    /// dock's channel line under the pointer.
    pub since: Option<(String, std::time::Instant)>,
    pub detail_lit: bool,
    /// Call Timer's: since when each person in voice has been seen there.
    pub seen: dock::Seen,
    /// The switch question's Don't show again is ticked.
    pub switch_ticked: bool,
    /// The noise suppression the dock's toggle turns back on.
    pub noise_last: backcord_core::noise::Suppressor,
    /// The connection's details, while they or the signal's tooltip show.
    pub details: details::Details,
    /// The window the large tile's full screen put full screen, and
    /// whether the desktop had it so already, in which case leaving keeps
    /// it so.
    pub screen: Option<(iced::window::Id, bool)>,
    /// Whether that window was maximized as it went full screen, to be
    /// maximized again on leaving.
    pub screen_maximized: bool,
    /// What goes over the whole screen, or back, and from where.
    pub flights: flight::Flights,
    /// The stage's tile pressed last, for a double click.
    pub clicked: Option<stage::Clicked>,
    /// Whose face is held on room mode's square, by Discord user id.
    pub room_drag: Option<String>,
    /// When the pointer last moved over the call full screen, whose
    /// controls show until it has been still a while, as in Discord's
    /// client; none while they're hidden.
    pub stirred: Option<std::time::Instant>,
    /// Its moves since, which build no view.
    pub moves: awake::Moves,
    /// Those controls folded away by their arrow, which alone shows then.
    pub folded: bool,
    /// The pointer is on them, which keeps them.
    pub on_controls: bool,
    /// The audio devices plugged in since the start, offered to switch to.
    pub new_devices: new_device::NewDevices,
    /// The word on the microphone put away for this call.
    pub microphone_dismissed: Option<microphone_notice::Notice>,
    /// The Bluetooth headset, by its microphone's id, the dock has a word on.
    pub headset: Option<String>,
    /// What Pause Camera, Mic and Stream turned off, until undone.
    pub paused_all: Option<pause_all::Paused>,
    /// Call Summary's call going on, and its card.
    pub summary: crate::call_summary::Summaries,
    /// "Ready to video chat?", its camera filming, while it's open.
    pub camera_preview: Option<camera_preview::CameraPreview>,
    /// The call's channel as last seen, and whether an Activity ran there.
    pub activity_seen: Option<(String, bool)>,
}

/// What opens from a control, above it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Popup {
    Input,
    Output,
    Share,
    /// What the share button opens while live: another window, the
    /// stream's quality, stopping.
    Live,
    /// What the camera button opens: the camera, its quality, on or off.
    Camera,
    /// What the dock's limit button opens: the quality and frame rate
    /// received from cameras and streams.
    Limit,
    /// Room mode's square, from its button while it's on.
    Room,
    Soundboard,
    /// The soundboard's button's: the suggested sounds, with See All
    /// opening the soundboard.
    QuickSounds,
    /// The connection's details, from the signal.
    Link,
    /// The dock's Activities button's: Discord's Activities to start.
    Activities,
    /// Summon Henchmen's button's, from a right click: which saved accounts
    /// come, and how each stands.
    Henchmen,
    /// More's, in the call's row of buttons: those a narrow call leaves no
    /// room for.
    More,
}

/// What's done to the call, or in it.
#[derive(Clone, Debug)]
pub enum Event {
    /// Someone something was made from ([`voice::Light::told`]) speaks, or
    /// stopped.
    Speakers,
    /// A voice channel's Join, or a DM's call joined.
    Join(String),
    /// Summon Henchmen's button: the other saved accounts join, or leave.
    Summon,
    /// In its menu: this saved account comes when summoned, or not.
    HenchPick(String, bool),
    /// In its menu: the captcha waiting, opened again.
    HenchCaptcha,
    /// In its menu: Stay in voice when I leave, ticked or not.
    HenchStay(bool),
    /// In its menu: Fake camera, ticked or not.
    HenchCamera(bool),
    /// In its menu: Fake stream, ticked or not.
    HenchLive(bool),
    /// In its menu: those dragged elsewhere come back.
    HenchRecall,
    /// In its menu: Auto Voice Status kept by them, ticked or not.
    HenchVoiceStatus(bool),
    /// In its menu: Colonize, spreading them over the server's channels.
    HenchColonize,
    /// In its menu: a row right-clicked, its Edit Profile shown or hidden.
    HenchRow(String),
    /// In its menu: Edit Profile for this saved account.
    HenchEdit(String),
    /// A button of the call's pressed in More's list, which goes.
    FromMore(Box<Event>),
    /// Something done on the Discord stage the call is on.
    Stage(stage_channel::StageEvent),
    /// Something done in the Activities menu.
    Activities(activities::Event),
    Leave,
    Mute,
    Deafen,
    Camera,
    /// In "Ready to video chat?".
    CameraPreview(camera_preview::Event),
    /// The dock's noise suppression, off or back on.
    Noise,
    StopSharing,
    Watch(String),
    /// Stop watching this person's stream, or every one.
    StopWatching(Option<String>),
    /// The switch question's Don't show again, ticked or not.
    SwitchTick,
    /// Watch this person's stream alone, as Watch Stream does.
    WatchOnly(String),
    /// A watched stream's sound muted or back, by its streamer.
    MuteStream(String),
    /// A watched stream frozen here alone on the picture it shows, its sound
    /// going on, or live again, by its streamer.
    Freeze(String),
    /// The picture a watched stream shows saved as a PNG, by its streamer.
    Still(String),
    /// A watched stream's menu, by its streamer, at the press.
    StreamMenu(String),
    /// A watched stream's menu, from a right click on its tile, there.
    StreamMenuAt(String, iced::Point),
    /// A tile shown large, by its place, or none.
    Focus(Option<usize>),
    /// The tile showing this was pressed: the one at the place goes large,
    /// or none; a second press soon after takes it full screen.
    Tile(String, Option<usize>),
    Full(bool),
    /// The call over the whole screen, or back.
    Theatre(bool),
    /// The pointer moved over the call full screen: its controls show.
    Stir,
    /// A beat while those controls show: they go once the pointer has
    /// been still long enough.
    Rest,
    /// Their arrow folded them away, or brought them back.
    Fold(bool),
    /// The pointer came on them, or left them.
    OnControls(bool),
    /// The suggestion of an audio device plugged in.
    NewDevice(new_device::Event),
    /// The dock's word on the call's microphone.
    Microphone(microphone_notice::Event),
    /// Its word on a Bluetooth headset put away.
    KeepHeadset,
    /// The camera and the microphone off and the stream paused, or back.
    PauseAll,
    /// Fake mute (the microphone's menu) or fake deafen (the speaker's)
    /// on or off: others see this account muted or deafened, and it still
    /// talks or hears.
    Fake(bool, bool),
    /// A DM's chat beside its call over the whole screen, or not.
    TheatreChat(bool),
    Scrolled(f32),
    /// The same, from the grid of tiles alone.
    StageScrolled(iced::widget::scrollable::Viewport),
    Point(usize, bool),
    /// A control's popup, opened above it, or the open one closed.
    Open(Popup),
    /// The emoji picker, for an emoji to send everyone in the call.
    Effects,
    /// The soundboard's Upload a Sound, and a sound's Edit Sound, by id.
    UploadSound,
    EditSound(String),
    Close,
    Share(popups::ShareEvent),
    /// The live stream's quality changed in its menu.
    LiveQuality(backcord_core::voice::StreamQuality),
    /// The camera's resolution and frame rate, from its menu.
    CameraQuality(backcord_core::voice::CameraQuality),
    /// This account's stream sent blurred whole, or sharp again.
    BlurStream(bool),
    /// This account's stream paused, or a part of it shown larger.
    OnAir(on_air::Event),
    /// Something done on the whiteboard this account shares.
    Board(board::Event),
    /// Something drawn over this account's stream, or its pen.
    Draw(stage::draw::Event),
    /// The parts of it nobody watching can read.
    Areas(stage::areas::Event),
    /// This moment of it is marked.
    Mark,
    /// On room mode's square.
    Room(popups::room::RoomEvent),
    /// The limit on the cameras and streams received, from its menu.
    ReceiveLimit(backcord_core::voice::ReceiveLimit),
    /// The camera to film with, by id, from its menu.
    ChooseCamera(String),
    /// The device list in a device menu, opened or closed; a device chosen,
    /// the microphone's or the speakers', by its row.
    List,
    Device(bool, usize),
    /// A device menu's volume, the microphone's or the speakers', and
    /// whether it's the drag's last.
    DeviceVolume(bool, u32, bool),
    /// The input menu's mic test, started or stopped.
    MicTest,
    /// The microphone menu's stereo widener, on or off.
    MicWide(bool),
    /// The microphone menu's panning slider, and whether it's let go of.
    MicPan(u32, bool),
    /// The microphone menu's widener intensity, and whether it's let go of.
    MicWidth(u32, bool),
    /// The microphone menu's bit depth, and whether it's let go of.
    MicBits(u32, bool),
    /// Streams share the computer's sound, or the picture alone.
    StreamSound(bool),
    /// The list of applications to share a screen's sound from, opened or
    /// closed.
    StreamApps,
    /// The applications playing sound, for that list.
    StreamAppsFound(Vec<String>),
    /// The application a shared screen's sound comes from, or every one.
    StreamApp(Option<String>),
    /// The microphone menu's pitch, and whether it's let go of.
    MicPitch(u32, bool),
    /// The microphone menu's sample rate, and whether it's let go of.
    MicRate(u32, bool),
    Suppressor(backcord_core::noise::Suppressor),
    /// A soundboard sound played for everyone, its button only pressed yet;
    /// heard here first, or starred.
    Play(String),
    PlayPressed(String),
    Preview(String),
    Favorite(String, bool),
    /// Someone's voice or stream volume in their menu, and whether it's the
    /// drag's last.
    Volume(bool, u32, bool),
    /// The soundboard's rail: a group alone, or all.
    BoardGroup(Option<String>),
    /// In the soundboard's search, and its Clear.
    BoardField(crate::field::Event),
    BoardClear,
    /// Its sounds were scrolled to there.
    BoardScrolled(f32),
    /// The soundboard's volume slider opened or closed, and dragged (and
    /// whether let go of).
    BoardVolumeOpen(bool),
    BoardVolume(u32, bool),
    /// A sound's menu, from a right click on it, by its id, or closed.
    SoundMenu(Option<String>),
    /// Its Download Sound, by the sound's id and name, and where the
    /// dialog said to save it.
    DownloadSound(String, String),
    SoundSaveTo(String, String, Option<std::path::PathBuf>),
    CopySoundId(String),
    /// Its entrance sound choices: the sound for every server, or for
    /// this server.
    EntranceSound(String, Option<String>),
    /// Someone's voice's pitch in their menu, on its slider, and whether
    /// it's the drag's last.
    Pitch(u32, bool),
    /// Upscale's Sharpness on a menu's slider, and whether it's the drag's
    /// last.
    Sharpness(u32, bool),
    /// AI Upscale's strength on a menu's slider, and whether it's the
    /// drag's last.
    AiStrength(u32, bool),
    /// Someone in a call right clicked, by the call's room and their id,
    /// where in the window.
    Person(String, String, Point),
    /// The "..." on someone's tile pressed: their menu, where it was.
    PersonMore(String, String),
    /// Someone's stream from their LIVE in the sidebar.
    ShowPerson(String, String),
    /// Someone's row in a voice channel clicked: their card, at the
    /// pointer.
    Profile(String),
    /// Someone's row in a voice channel, by its room, clicked: with Ctrl,
    /// picked along with others (`picks.rs`), else their card.
    Click(String, String),
    /// Click to Unmute and Voice Buttons: someone, by their id, muted here
    /// or unmuted.
    LocalMute(String, bool),
    /// Voice Buttons: a DM with someone, by their id.
    MessagePerson(String),
    /// The call's channel or DM shown, from the dock or the corner; the
    /// dock's line to it under the pointer.
    OpenCall,
    DetailLit(bool),
    /// A second of the call's clock.
    Second,
    /// In the connection's details, or on the signal.
    Link(details::LinkEvent),
    DismissError,
    /// A DM's call answered, or declined.
    Answer(String, bool),
    /// A DM's call answered with the camera on.
    AnswerVideo(String),
    /// The open DM's call started, with the camera or without.
    Start(bool),
    /// Switching calls confirmed, or not.
    Switch(bool),
    /// A video popped out into a window of its own, by its key (`stream:`
    /// and the streamer's id, or a participant's id), as Pop Out Stream and
    /// Pop Out User; back in the call; floating above other apps or not.
    PopOut(String),
    /// A bar between two streams side by side.
    Side(stage::side::Drag),
    PopIn(iced::window::Id),
    PopoutOnTop(iced::window::Id, bool),
    /// A popped out window over its whole screen, or back.
    PopoutFull(iced::window::Id, bool),
    /// The part of a flight over the whole screen by this number is over;
    /// it begins to move; where its window is on the screen ([`flight`]).
    Flight(u32),
    FlightThere(u32),
    FlightPlaced(u32, Option<crate::ScreenPlace>),
    /// The corner picture begins to follow the pointer that holds it, and
    /// is let go, dragged or only clicked.
    Carried,
    Dropped,
    /// One of its edges or corners pressed, to resize it, the pointer moved
    /// to here in the window while it's held, and let go.
    Resize(corner::Edges),
    DragTo(Point),
    Drop,
}

/// Why turning the microphone or the sound back on changes nothing: a
/// moderator of the server muted or deafened this account.
fn kept_by_server(voice: &voice::State) -> Option<&'static str> {
    let own = voice.participants.iter().find(|person| person.local)?;
    if own.server_deafened {
        Some(
            "You're deafened by this server, so you won't hear anyone until someone who can deafen members undoes it.",
        )
    } else if own.server_muted {
        Some(
            "You're muted by this server, so nobody will hear you until someone who can mute members undoes it.",
        )
    } else {
        None
    }
}

/// As this account unmutes or undeafens itself, says that a server keeps it
/// muted or deafened, if one does.
pub(crate) fn explain_server(app: &mut App) {
    if let Some(why) = kept_by_server(&app.client.state().voice) {
        app.client.app.state.notice = Some(backcord_iced_kit::i18n::tr(why).to_owned());
    }
}

/// Whether `event` moves a slider of someone's menu, the input menu or Room
/// mode that is kept only as it's let go of; none for any other event, else how to
/// keep it, or nothing left to once it's let go of.
fn slid(event: &Event) -> Option<Option<Event>> {
    use popups::room::RoomEvent;
    let (keeps, done) = match *event {
        Event::Sharpness(value, done) => (Event::Sharpness(value, true), done),
        Event::AiStrength(value, done) => (Event::AiStrength(value, true), done),
        Event::MicPitch(value, done) => (Event::MicPitch(value, true), done),
        Event::MicRate(value, done) => (Event::MicRate(value, true), done),
        Event::MicBits(value, done) => (Event::MicBits(value, true), done),
        Event::MicWidth(value, done) => (Event::MicWidth(value, true), done),
        Event::MicPan(value, done) => (Event::MicPan(value, true), done),
        Event::Room(RoomEvent::Reverb(value, done)) => {
            (Event::Room(RoomEvent::Reverb(value, true)), done)
        }
        _ => return None,
    };
    Some((!done).then_some(keeps))
}

/// The menu gone while one of its sliders moved, as Escape in a drag leaves
/// it: the last heard or seen is kept, as a volume's is.
pub(crate) fn keep_left_slider(app: &mut App) {
    let shown = match &app.call.unkept_slider {
        None => return,
        Some(Event::Sharpness(..) | Event::AiStrength(..)) => {
            let menu = app.win.menu.as_ref();
            menu.is_some_and(|menu| menu.volumes.is_some())
        }
        Some(Event::Room(_)) => app.call.popup == Some(Popup::Room),
        Some(_) => app.call.popup == Some(Popup::Input),
    };
    if !shown && let Some(event) = app.call.unkept_slider.take() {
        // Only kept: the menu that would have shown it is gone.
        drop(update(app, event));
    }
}

pub fn update(app: &mut App, event: Event) -> Task<Message> {
    if let Some(unkept) = slid(&event) {
        // Another slider, moved just before by the arrows and never let go
        // of, is kept first: there's room for one.
        if let Some(before) = app.call.unkept_slider.take()
            && std::mem::discriminant(&before) != std::mem::discriminant(&event)
        {
            drop(update(app, before));
        }
        app.call.unkept_slider = unkept;
    }
    let voice = &app.client.state().voice;
    let action = match event {
        Event::Speakers => return app.sync(),
        Event::Stage(event) => return stage_channel::update(app, event),
        Event::Activities(event) => return activities::update(app, event),
        Event::NewDevice(event) => {
            new_device::update(app, event);
            return app.sync();
        }
        Event::Microphone(event) => {
            microphone_notice::update(app, &event);
            return app.sync();
        }
        Event::KeepHeadset => {
            app.call.headset = None;
            return app.sync();
        }
        Event::PauseAll => return pause_all::press(app),
        Event::Join(room) => {
            backcord_core::backcord_discord::devtools::event(
                backcord_core::backcord_discord::devtools::Kind::Event,
                "call_button_clicked",
                "Call",
                &[("channel_id", room.clone())],
            );
            Action::RequestJoinVoice(room)
        }
        Event::Leave => Action::Voice(Command::Leave),
        // While the call connects they say how it starts, as the account
        // card's: a command sent now would be undone as it connects.
        Event::Mute | Event::Deafen if voice.phase == Phase::Joining => {
            toggle_on_join(app, matches!(event, Event::Deafen));
            return Task::none();
        }
        Event::Mute => {
            let muted = !voice.muted;
            if !muted {
                explain_server(app);
            }
            Action::Voice(Command::Mute(muted))
        }
        Event::Deafen => {
            let deafened = !voice.deafened;
            if !deafened {
                explain_server(app);
            }
            Action::Voice(Command::Deafen(deafened))
        }
        // A click while the camera starts cancels it. From its menu, the
        // menu closes. Turning it on asks first, with its preview, while
        // Always preview video is on.
        Event::Camera => {
            let on = voice.camera_phase == voice::CameraPhase::Off;
            if app.call.popup == Some(Popup::Camera) {
                crate::call::popups::close_popup(app);
            }
            if on && camera_preview::asks(app) {
                camera_preview::open(app);
                return Task::none();
            }
            Action::Voice(Command::Video(on))
        }
        Event::CameraPreview(event) => return camera_preview::update(app, event),
        Event::Noise => {
            toggle_noise(app);
            return Task::none();
        }
        Event::StopSharing => {
            crate::call::popups::close_popup(app);
            Action::Voice(Command::StopLive)
        }
        Event::Summon => Action::Henchmen(backcord_core::application::HenchInput::Toggle {
            skip: app.layout.prefs.henchmen_skip.clone(),
            stay: app.layout.prefs.henchmen_stay,
            camera: app.layout.prefs.henchmen_camera,
            live: app.layout.prefs.henchmen_live,
            voice_status: app.layout.prefs.henchmen_voice_status,
        }),
        Event::HenchVoiceStatus(on) => {
            app.layout.prefs.henchmen_voice_status = on;
            crate::layout::store(app.client.root(), "henchmen_voice_status", on);
            Action::Henchmen(backcord_core::application::HenchInput::VoiceStatus(on))
        }
        // Turned on or off at once for those there, and for the next.
        Event::HenchCamera(on) => {
            app.layout.prefs.henchmen_camera = on;
            crate::layout::store(app.client.root(), "henchmen_camera", on);
            Action::Henchmen(backcord_core::application::HenchInput::Media {
                camera: on,
                live: app.layout.prefs.henchmen_live,
            })
        }
        Event::HenchLive(on) => {
            app.layout.prefs.henchmen_live = on;
            crate::layout::store(app.client.root(), "henchmen_live", on);
            Action::Henchmen(backcord_core::application::HenchInput::Media {
                camera: app.layout.prefs.henchmen_camera,
                live: on,
            })
        }
        Event::HenchColonize => Action::Henchmen(backcord_core::application::HenchInput::Colonize),
        Event::HenchRecall => Action::Henchmen(backcord_core::application::HenchInput::Recall),
        Event::HenchStay(stay) => {
            app.layout.prefs.henchmen_stay = stay;
            crate::layout::store(app.client.root(), "henchmen_stay", stay);
            return Task::none();
        }
        Event::HenchPick(account, comes) => {
            let skip = &mut app.layout.prefs.henchmen_skip;
            skip.retain(|skipped| *skipped != account);
            if !comes {
                skip.push(account);
            }
            crate::layout::store(
                app.client.root(),
                "henchmen_skip",
                &app.layout.prefs.henchmen_skip,
            );
            return Task::none();
        }
        Event::HenchCaptcha => {
            Action::Henchmen(backcord_core::application::HenchInput::OpenCaptcha)
        }
        Event::HenchRow(account) => {
            app.call.hench_menu =
                (app.call.hench_menu.as_ref() != Some(&account)).then_some(account);
            return Task::none();
        }
        Event::HenchEdit(account) => {
            // Closing the popup closes the row's menu too.
            crate::call::popups::close_popup(app);
            Action::Henchmen(backcord_core::application::HenchInput::EditProfile(account))
        }
        Event::LiveQuality(quality) => {
            crate::game_rules::quality_chosen(app);
            Action::Voice(Command::StreamQuality(quality))
        }
        Event::CameraQuality(quality) => Action::Voice(Command::CameraQuality(quality)),
        Event::BlurStream(on) => Action::Voice(Command::BlurStream(on)),
        Event::OnAir(event) => return on_air::update(app, event),
        Event::Board(event) => return board::update(app, event),
        Event::Draw(event) => return stage::draw::update(app, event),
        Event::Areas(event) => return stage::areas::update(app, event),
        Event::Mark => return moments::mark(app),
        Event::ReceiveLimit(limit) => {
            app.layout.voice.receive_height = limit.height;
            app.layout.voice.receive_fps = limit.fps;
            // Smaller because it's asked to be isn't held back.
            app.call.details.tallest.clear();
            let root = app.client.root().to_owned();
            crate::layout::store(&root, "receive_height", limit.height);
            crate::layout::store(&root, "receive_fps", limit.fps);
            Action::Voice(Command::ReceiveLimit(limit))
        }
        Event::ChooseCamera(id) => Action::Voice(Command::Camera(id)),
        Event::Watch(user) => {
            // Watch Stream asked for it before and it never came: begun with
            // the eye, it stays in its tile.
            if app.call.watch_large.as_ref() == Some(&user) {
                app.call.watch_large = None;
            }
            Action::Voice(Command::Watch(user))
        }
        Event::StopWatching(user) => Action::Voice(Command::StopWatching(user)),
        Event::Focus(place) => {
            // Beside the tiles, where the first press of a double click had
            // one.
            if place.is_some() || !stage::pressed_twice(app, None) {
                stage::focus_tile(app, place);
            }
            return Task::none();
        }
        Event::Tile(tile, to) => {
            stage::press_tile(app, tile, to);
            return Task::none();
        }
        Event::Full(full) => {
            // The bar's Full screen with no tile large: the stream watched
            // goes large, as the corner shows it.
            if full && app.call.focus.is_none() {
                let watched = crate::call::stage::corner_watched(app)
                    .map(|user| Focus::Stream(user.to_owned()))
                    .filter(|focus| crate::call::stage::staged(app).slot(focus).is_some());
                app.call.focus = watched;
            }
            if app.call.full && !full {
                stage::spend_click(app);
            }
            app.call.full = full && app.call.focus.is_some();
            crate::call::stage::wake_controls(app);
            app.call.pointed = None;
            crate::call::stage::place_videos(app);
            return Task::none();
        }
        Event::Fake(input, on) => {
            let (mut mute, mut deaf) = backcord_core::discord::fake_voice();
            if input {
                mute = on;
            } else {
                deaf = on;
            }
            backcord_core::discord::set_fake_voice(mute, deaf);
            Action::Voice(backcord_core::voice::Command::Announce)
        }
        Event::TheatreChat(on) => {
            app.call.theatre_chat = on;
            crate::call::stage::place_videos(app);
            return Task::none();
        }
        Event::Theatre(on) => {
            app.call.theatre = on;
            // The audience's row isn't there, and comes back at its start.
            app.call.audience_scrolled = 0.0;
            crate::call::stage::wake_controls(app);
            app.call.theatre_chat = false;
            app.call.pointed = None;
            crate::call::stage::place_videos(app);
            return Task::none();
        }
        Event::Stir => {
            crate::call::stage::stir_controls(app);
            return Task::none();
        }
        Event::Rest => {
            crate::call::stage::rest_controls(app);
            return Task::none();
        }
        Event::Fold(folded) => {
            app.call.folded = folded;
            app.call.on_controls = false;
            app.call.stirred = Some(std::time::Instant::now());
            return Task::none();
        }
        Event::OnControls(on) => {
            app.call.on_controls = on;
            return Task::none();
        }
        Event::StageScrolled(viewport) => {
            return update(app, Event::Scrolled(viewport.absolute_offset().y));
        }
        Event::Scrolled(scrolled) => {
            app.call.scrolled = scrolled;
            crate::call::stage::place_videos(app);
            return Task::none();
        }
        Event::Point(place, entered) => {
            if entered {
                app.call.pointed = Some(place);
            } else if app.call.pointed == Some(place) {
                app.call.pointed = None;
            }
            // A camera or stream under the pointer says its size, frame
            // rate and codec at once.
            details::read_link(app);
            return Task::none();
        }
        Event::Open(popup) => return crate::call::popups::open_popup(app, popup),
        Event::FromMore(event) => {
            crate::call::popups::close_popup(app);
            return update(app, *event);
        }
        Event::Effects => {
            let at = app.pressed.get();
            return crate::picker::open_picker(
                app,
                crate::picker::Target::VoiceEffect(at),
                crate::picker::Tab::Emoji,
            );
        }
        Event::UploadSound | Event::EditSound(_) => {
            // Closing the popup closes the sound's menu too.
            crate::call::popups::close_popup(app);
            let input = match event {
                Event::EditSound(id) => backcord_core::application::CallSoundInput::Edit(id),
                _ => backcord_core::application::CallSoundInput::Upload,
            };
            Action::CallSound(input)
        }
        Event::Room(event) => {
            crate::call::popups::room::room_event(app, event);
            return Task::none();
        }
        Event::Close => {
            crate::call::popups::close_popup(app);
            return Task::none();
        }
        Event::Share(event) => return crate::call::popups::share::share_event(app, event),
        Event::List => {
            app.call.listing = !app.call.listing;
            return Task::none();
        }
        Event::Device(input, index) => {
            app.call.listing = false;
            let devices = if input {
                &voice.microphones
            } else {
                &voice.speakers
            };
            let Some(device) = devices.get(index) else {
                return Task::none();
            };
            let id = device.id.clone();
            if input {
                // The level follows the microphone chosen.
                app.call.meter = crate::hardening::mic_refused(app)
                    .is_none()
                    .then(|| Rc::new(InputMeter::start(Some(&id))));
            }
            // So does the mic test, and the speakers.
            if app.call.mic_test.is_some() {
                let (microphone, speaker) = if input {
                    (Some(id.as_str()), voice.speaker.as_deref())
                } else {
                    (voice.microphone.as_deref(), Some(id.as_str()))
                };
                app.call.mic_test = Some(backcord_core::discord_audio::GateMeter::start(
                    microphone, speaker, true,
                ));
            }
            Action::Voice(if input {
                Command::Microphone(id)
            } else {
                Command::Speaker(id)
            })
        }
        Event::DeviceVolume(input, value, done) => {
            crate::call::popups::device::device_volume(app, input, value, done);
            return Task::none();
        }
        Event::MicTest => {
            if app.call.mic_test.is_some() {
                crate::call::popups::stop_mic_test(app);
            } else if let Some(why) = crate::hardening::mic_refused(app) {
                app.client.app.state.notice = Some(why);
            } else {
                // As Voice's test: a call going on is deafened while it
                // plays, so its sound doesn't mix in.
                let voice = &app.client.state().voice;
                let deafen = voice.active() && !voice.deafened;
                let saw = (voice.active(), voice.deafened);
                app.call.mic_test = Some(backcord_core::discord_audio::GateMeter::start(
                    voice.microphone.as_deref(),
                    voice.speaker.as_deref(),
                    true,
                ));
                app.call.mic_test_deafened = deafen;
                app.call.mic_test_saw = saw;
                if deafen {
                    app.client.dispatch(Action::Voice(Command::Deafen(true)));
                }
            }
            return Task::none();
        }
        Event::MicWide(on) => {
            let root = app.client.root().to_owned();
            crate::settings::voice::microphone_wide(&mut app.layout.voice, &root, on);
            return Task::none();
        }
        Event::MicPitch(value, done) => {
            let root = app.client.root().to_owned();
            crate::settings::voice::microphone_pitch(&mut app.layout.voice, &root, value, done);
            return Task::none();
        }
        Event::StreamSound(on) => {
            app.layout.voice.stream_without_sound = !on;
            backcord_core::volume::set_share_stream_sound(on);
            crate::layout::store(app.client.root(), "stream_without_sound", !on);
            return Task::none();
        }
        Event::StreamApps => {
            if app.call.stream_apps.take().is_some() {
                return Task::none();
            }
            // The app chosen at once; the others once the system names them,
            // off the window's thread.
            app.call.stream_apps = Some(app.layout.voice.stream_app.iter().cloned().collect());
            return Task::perform(
                async {
                    tokio::task::spawn_blocking(backcord_core::stream_audio::playing_apps)
                        .await
                        .unwrap_or_default()
                },
                |apps| Message::Call(Event::StreamAppsFound(apps)),
            );
        }
        Event::StreamAppsFound(mut apps) => {
            // The list closed meanwhile stays closed.
            if app.call.stream_apps.is_some() {
                if let Some(chosen) = &app.layout.voice.stream_app
                    && !apps.iter().any(|name| name.eq_ignore_ascii_case(chosen))
                {
                    apps.insert(0, chosen.clone());
                }
                app.call.stream_apps = Some(apps);
            }
            return Task::none();
        }
        Event::StreamApp(choice) => {
            backcord_core::volume::set_stream_app(choice.clone());
            crate::layout::store(app.client.root(), "stream_app", &choice);
            app.layout.voice.stream_app = choice;
            app.call.stream_apps = None;
            return Task::none();
        }
        Event::MicRate(value, done) => {
            let root = app.client.root().to_owned();
            crate::settings::voice::microphone_rate(&mut app.layout.voice, &root, value, done);
            return Task::none();
        }
        Event::MicBits(value, done) => {
            let root = app.client.root().to_owned();
            crate::settings::voice::microphone_bits(&mut app.layout.voice, &root, value, done);
            return Task::none();
        }
        Event::MicWidth(value, done) => {
            let root = app.client.root().to_owned();
            crate::settings::voice::microphone_width(&mut app.layout.voice, &root, value, done);
            return Task::none();
        }
        Event::MicPan(value, done) => {
            let root = app.client.root().to_owned();
            crate::settings::voice::microphone_pan(&mut app.layout.voice, &root, value, done);
            return Task::none();
        }
        Event::Suppressor(suppressor) => {
            choose_suppressor(app, suppressor);
            return Task::none();
        }
        Event::Play(sound) => Action::Voice(Command::Soundboard(sound)),
        Event::PlayPressed(sound) => {
            // Nothing here changes for it.
            app.client
                .dispatch(Action::Voice(Command::LoadSound(sound)));
            return Task::none();
        }
        Event::Preview(sound) => Action::Voice(Command::PreviewSound(sound)),
        Event::Favorite(sound, on) => Action::Voice(Command::FavoriteSound(sound, on)),
        Event::Volume(stream, value, done) => {
            crate::call::popups::person::person_volume(app, stream, value, done);
            return Task::none();
        }
        Event::BoardGroup(group) => {
            app.call.board_group = group;
            app.call.board_keyed = None;
            return Task::none();
        }
        Event::BoardField(event) => {
            return crate::call::popups::soundboard::field_event(app, event);
        }
        Event::BoardClear => {
            app.call.board_query.reset("");
            app.call.board_keyed = None;
            return iced::widget::operation::focus(crate::call::popups::soundboard::BOARD_FIELD);
        }
        Event::BoardScrolled(top) => {
            app.call.board_scroll = top;
            return Task::none();
        }
        Event::BoardVolumeOpen(open) => {
            app.call.board_volume_open = open;
            return Task::none();
        }
        Event::SoundMenu(sound) => {
            app.call.board_menu = sound;
            return Task::none();
        }
        Event::DownloadSound(id, name) => {
            app.call.board_menu = None;
            return crate::call::popups::soundboard::download(app, id, name);
        }
        Event::SoundSaveTo(id, name, path) => {
            let Some(path) = path else {
                return Task::none();
            };
            backcord_core::application::Action::SaveSound { id, name, path }
        }
        Event::CopySoundId(id) => {
            app.call.board_menu = None;
            return iced::clipboard::write(id);
        }
        Event::EntranceSound(id, server) => {
            app.call.board_menu = None;
            backcord_core::application::Action::SetJoinSound {
                server,
                sound: Some(id),
            }
        }
        Event::BoardVolume(value, done) => {
            let value = value.min(100);
            if done {
                app.call.board_volume = None;
                app.client
                    .dispatch(backcord_core::application::Action::SoundboardVolume(
                        value as f32,
                    ));
                return app.sync();
            }
            app.call.board_volume = Some(value);
            return Task::none();
        }
        Event::Pitch(value, done) => {
            crate::call::popups::person::person_pitch(app, value, done);
            return Task::none();
        }
        Event::Sharpness(value, done) => {
            crate::call::popups::person::sharpness(app, value, done);
            return Task::none();
        }
        Event::AiStrength(value, done) => {
            crate::call::popups::person::ai_strength(app, value, done);
            return Task::none();
        }
        Event::LocalMute(user, muted) => {
            crate::call::popups::person::local_mute(app, &user, muted);
            return Task::none();
        }
        Event::MessagePerson(user) => {
            app.client
                .dispatch(backcord_core::application::Action::MessagePerson(user));
            return app.sync();
        }
        Event::Click(room, user) => {
            if let Some(task) = crate::picks::click(app, Some(room), &user) {
                return task;
            }
            let at = app.pressed.get();
            return app.open_card(user, at);
        }
        Event::Person(room, user, at) => {
            if let Some(task) = crate::picks::open_if_picked(app, &user, at) {
                return task;
            }
            return crate::call::popups::person::open_voice_menu(app, room, user, at);
        }
        Event::PersonMore(room, user) => {
            let at = app.pressed.get();
            return crate::call::popups::person::open_voice_menu(app, room, user, at);
        }
        Event::ShowPerson(room, user) => Action::ShowVoicePerson { room, user },
        Event::Profile(user) => {
            let at = app.pressed.get();
            return app.open_card(user, at);
        }
        Event::OpenCall => {
            // The corner's tile shows large in the call it returns to.
            if let Some(place) = crate::call::stage::corner_place(app) {
                crate::call::stage::focus_tile(app, Some(place));
            }
            Action::GoToCall
        }
        Event::DetailLit(lit) => {
            app.call.detail_lit = lit;
            return Task::none();
        }
        Event::Second => {
            crate::call::details::read_link(app);
            return Task::none();
        }
        Event::Link(event) => return crate::call::details::link_event(app, event),
        Event::DismissError => Action::DismissVoiceError,
        Event::Answer(room, true) => Action::AcceptCall(room),
        Event::Answer(room, false) => Action::DeclineCall(room),
        Event::AnswerVideo(room) => Action::AcceptVideoCall(room),
        Event::Start(video) => {
            let Some(room) = app.client.state().selected.clone() else {
                return Task::none();
            };
            if video {
                Action::StartVideoCall(room)
            } else {
                Action::RequestJoinVoice(room)
            }
        }
        Event::SwitchTick => {
            app.call.switch_ticked = !app.call.switch_ticked;
            return Task::none();
        }
        Event::Switch(true) => {
            if std::mem::take(&mut app.call.switch_ticked) {
                app.client.dispatch(Action::SkipSwitchPrompt(true));
                crate::ctx::cx!(app).keep("skip_switch_prompt", true);
            }
            Action::ConfirmVoiceSwitch
        }
        Event::Switch(false) => {
            app.call.switch_ticked = false;
            Action::CancelVoiceSwitch
        }
        Event::WatchOnly(user) => {
            if app
                .client
                .state()
                .voice
                .watching
                .iter()
                .any(|watching| watching.user == user)
            {
                // It plays on, and only the others stop.
                let others: Vec<String> = app
                    .client
                    .state()
                    .voice
                    .watching
                    .iter()
                    .filter(|watching| watching.user != user)
                    .map(|watching| watching.user.clone())
                    .collect();
                app.call.focus = Some(Focus::Stream(user));
                for other in others {
                    app.client
                        .dispatch(Action::Voice(Command::StopWatching(Some(other))));
                }
                return app.sync();
            }
            app.call.watch_large = Some(user.clone());
            app.call.unwatched_before = app.client.state().voice.unwatched.clone();
            app.client
                .dispatch(Action::Voice(Command::StopWatching(None)));
            Action::Voice(Command::Watch(user))
        }
        Event::MuteStream(user) => {
            let key = stream_key(app, &user);
            let muted = !backcord_core::volume::stream_muted(&key);
            mute_stream(app, &key, muted);
            return Task::none();
        }
        Event::Freeze(user) => {
            let on = !frozen(app, &user);
            Action::Voice(Command::Freeze(user, on))
        }
        Event::Still(user) => return crate::clips::still(app, user),
        Event::StreamMenu(user) => return open_stream_menu(app, user),
        Event::StreamMenuAt(user, at) => {
            app.pressed.set(at);
            return open_stream_menu(app, user);
        }
        Event::PopOut(key) => return popout::pop_out(app, key),
        Event::Side(drag) => {
            stage::side::drag(app, drag);
            return Task::none();
        }
        Event::PopIn(id) => {
            // Return to BACKCORD: its window comes back too.
            let back = app.open_window();
            app.shell.minimized = false;
            return Task::batch([back, popout::pop_in(app, id)]);
        }
        Event::PopoutOnTop(id, on) => return popout::stay_on_top(app, id, on),
        Event::PopoutFull(id, on) => {
            popout::fill(app, id, on);
            return Task::none();
        }
        Event::Flight(step) => return flight::done(app, step),
        Event::FlightThere(step) => return flight::there(app, step),
        Event::FlightPlaced(step, place) => return flight::placed(app, step, place),
        // Only the view it asks for: its title goes while it's dragged.
        Event::Carried => return Task::none(),
        Event::Dropped => {
            if !crate::call::corner::drop_carried(app) {
                return update(app, Event::OpenCall);
            }
            return Task::none();
        }
        Event::Resize(edges) => {
            app.call.grab = Some(None);
            app.call.resize = Some(edges);
            return Task::none();
        }
        Event::DragTo(at) => {
            match app.call.grab {
                Some(None) => app.call.grab = Some(Some(at)),
                Some(Some(from)) => {
                    let by = at - from;
                    // It starts past 4 px: a press alone resizes nothing.
                    if app.call.drag.is_some() || by.x.abs() > 4.0 || by.y.abs() > 4.0 {
                        app.call.drag = Some(by);
                    }
                }
                None => {}
            }
            return Task::none();
        }
        Event::Drop => {
            app.call.grab = None;
            crate::call::corner::drop_corner(app);
            return Task::none();
        }
    };
    app.client.dispatch(action);
    app.sync()
}

/// After the core's state changed: a new stream starts large, the call
/// unmutes or deafens as it connects, as the next one should, a call
/// rings while one does, and the frames follow what shows.
pub fn call_sync(app: &mut App) {
    // Place Sounds: someone's own join sound, in place of the usual one.
    let mut joined = crate::sound_extras::joined(app);
    for sound in app.client.take_sounds() {
        match joined.take_if(|_| sound == Sound::Join) {
            Some(person) => crate::sound_extras::play_join(app, &person),
            None => play(app, sound),
        }
    }
    crate::chatwin::take_hushed(app);
    mute_after_sleep(app);
    crate::layout::microphone_noise_sync(app);
    activity_sounds(app);
    talk_sounds(app);
    ask_previews(app);
    // Upscale, AI Upscale and AI Smoothness end with their video's viewing.
    viewing::follow(app);
    stage::draw::follow(app);
    stage::areas::follow(app);
    moments::follow(app);
    // As Voice's test: joined, or undeafened by hand, the mic test ends
    // rather than play the microphone into a call that hears.
    if app.call.mic_test.is_some() {
        let voice = &app.client.state().voice;
        let now = (voice.active(), voice.deafened);
        let before = std::mem::replace(&mut app.call.mic_test_saw, now);
        if now == (true, false) && (before == (true, true) || !before.0) {
            // Nothing to put back.
            app.call.mic_test_deafened = false;
            popups::stop_mic_test(app);
        }
    }
    let voice = &app.client.state().voice;
    let watching: Vec<String> = voice
        .watching
        .iter()
        .map(|watching| watching.user.clone())
        .collect();
    if watching != app.call.watched {
        // As Phoenix's, Watch Stream's stream starts large; one begun
        // otherwise (the eye) plays in its tile of the grid until a click
        // makes it large; one shown large that ended gives the grid back.
        if let Some(user) = app
            .call
            .watch_large
            .take_if(|user| watching.contains(user) && !app.call.watched.contains(user))
        {
            app.call.focus = Some(Focus::Stream(user));
        } else if matches!(&app.call.focus, Some(Focus::Stream(user)) if !watching.contains(user)) {
            app.call.focus = None;
            // The next tile made large isn't full screen for it, but for
            // the stream Watch Stream put in this one's place.
            app.call.full &= app.call.watch_large.is_some();
        }
        app.call.watched = watching;
        app.call.side.release();
    }
    // Refused before the window ever saw it watched, what Watch Stream asked
    // for is forgotten, and with it the full screen kept for it.
    if let Some(user) = &app.call.watch_large
        && voice.unwatched != app.call.unwatched_before
        && matches!(&voice.unwatched, Some((ended, _)) if ended == user)
        && !voice.watching.iter().any(|watching| &watching.user == user)
    {
        app.call.watch_large = None;
        app.call.full &= app.call.focus.is_some();
    }
    // BACKCORD joins calls muted and hearing; how this account's calls start
    // (`Layout::joins`) deafens, or turns the microphone on, once connected.
    // Deafened, the microphone waits for the undeafening.
    let ready = voice_ready(voice);
    if ready && !app.call.ready {
        let (unmuted, deafened) = crate::account::joins(app);
        // A call back after a restart nobody asked for shares nothing by
        // itself, whatever was shared before.
        let back = app.shell.lost_call_back.take();
        let back = back.is_some() && back == voice.room;
        let not_sharing = voice.sharing.is_none() && !back;
        app.call.hushed = crate::account::whose(app.client.state())
            .map(|user| (user.to_owned(), crate::layout::Hushed::of(voice)));
        if deafened {
            if !voice.deafened {
                app.client.dispatch(Action::DeafenOnJoin { unmuted });
            }
        } else if unmuted && voice.muted {
            app.client.dispatch(Action::UnmuteOnJoin);
        }
        // Instant Screenshare: a voice channel's call goes live at once.
        let in_channel = app.client.state().voice.room.as_ref().is_some_and(|room| {
            app.client
                .state()
                .rooms
                .iter()
                .any(|found| &found.id == room && !found.direct)
        });
        if app.layout.prefs.instant_screenshare.unwrap_or(false) && in_channel && not_sharing {
            if !app.call.shared_before {
                backcord_core::stream_worker::pick(backcord_core::stream_worker::Source::Screen);
            }
            let quality = crate::game_rules::offered(app);
            app.share_soon(backcord_core::voice::Command::GoLive(quality, false));
        }
    }
    app.call.ready = ready;
    keep_hushed(app);
    // An Activity goes with the call it was started in.
    if app.call.activities.open_in.is_some()
        && app.call.activities.open_in != app.client.state().voice.room
    {
        app.call.activities.open_in = None;
        crate::desktop::desktop().close_activity();
    }
    if app.call.audience_of != app.client.state().voice.room {
        app.call.audience_of = app.client.state().voice.room.clone();
        app.call.audience_search.clear();
        app.call.audience_scrolled = 0.0;
        app.call.stage_requests = false;
    }
    // Left and opened again in the same call, the audience starts anew.
    if app.call.audience_scrolled != 0.0 && !stage_channel::row_shown(app) {
        app.call.audience_scrolled = 0.0;
    }
    details::forget_ended(app);
    // The signal goes as the call stops measuring, its touch telling
    // nothing of the pointer leaving it.
    if !crate::call::details::link_measured(app.ctx()) {
        app.call.details.pointed = false;
    }
    let voice = &app.client.state().voice;
    if !voice.active() {
        app.call.full = false;
        app.call.theatre = false;
        app.call.side.over();
        // A stream asked for that never came isn't the next call's.
        app.call.watch_large = None;
        camera_preview::close(app);
        // Only the devices' menus open outside a call too.
        if !matches!(app.call.popup, None | Some(Popup::Input | Popup::Output))
            || app.call.share_listing.is_some()
        {
            crate::call::popups::close_popup(app);
        }
    } else if voice.sharing.is_none() && app.call.popup == Some(Popup::Live) {
        crate::call::popups::close_popup(app);
    }
    board::follow(app);
    if app.call.popup == Some(Popup::Room) {
        crate::call::popups::room::place_newcomers(app);
    }
    crate::call::stage::keep_focus(app);
    crate::call::dock::time_call(app);
    microphone_notice::follow(app);
    headset_notice::follow(app);
    pause_all::follow(app);
    stream_words::follow(app);
    crate::call_summary::follow(app);
    crate::call_tools::say_direct(app);
    crate::call::dock::time_people(app);
    ring(app);
    crate::call::stage::place_videos(app);
    crate::call_rules::synced(app);
}

/// An Activity starting in the call's channel, or its last one ending,
/// while this account is there.
fn activity_sounds(app: &mut App) {
    let state = app.client.state();
    let now = state
        .voice
        .room
        .as_ref()
        .filter(|_| voice_ready(&state.voice))
        .and_then(|id| state.room(id))
        .map(|room| (room.id.clone(), !room.voice_activities.is_empty()));
    if now == app.call.activity_seen {
        return;
    }
    let before = std::mem::replace(&mut app.call.activity_seen, now.clone());
    if let (Some((before, ran)), Some((room, runs))) = (before, now)
        && before == room
        && ran != runs
    {
        play(
            app,
            if runs {
                Sound::ActivityStart
            } else {
                Sound::ActivityEnd
            },
        );
    }
}

#[cfg(test)]
thread_local! {
    /// How long this test's thread had the computer sleep.
    static SLEPT: Cell<std::time::Duration> = const { Cell::new(std::time::Duration::ZERO) };
}

/// Has the computer sleep five minutes, for this test's thread.
#[cfg(test)]
pub(crate) fn pretend_slept() {
    SLEPT.set(SLEPT.get() + std::time::Duration::from_secs(300));
}

fn look() -> backcord_core::clock::Look {
    let look = backcord_core::clock::look();
    #[cfg(test)]
    let look = (look.0 + SLEPT.get(), look.1);
    look
}

/// A call the computer slept through is muted from here on, however it comes
/// back: by itself, joined again by Anti-Disconnect or Rejoin Voice, after a
/// restart, or in a chat window. The call says it's muted too, but may end
/// before the window hears so, and the next would open the microphone.
/// Deafened stays as it was, and unmuting undoes it as ever.
pub(crate) fn mute_after_sleep(app: &mut App) {
    let now = look();
    let state = app.client.state();
    let going = state.voice.active()
        || state.rejoining.is_some()
        || app.shell.lost_call.is_some()
        || app.layout.lost_call.is_some()
        || (!app.shell.voice_rejoined
            && app.layout.prefs.rejoin_voice.unwrap_or(true)
            && app.layout.last_voice.is_some());
    let Some((before, was_going)) = app.call.looked.replace((now, going)) else {
        return;
    };
    if !backcord_core::clock::slept_through(before, now)
        || !(going || was_going || crate::chatwin::calling())
    {
        return;
    }
    let Some(user) = crate::account::whose(state).map(str::to_owned) else {
        // Looked at again once the account is known.
        app.call.looked = Some((before, true));
        return;
    };
    // What the call says from before the sleep is no unmuting since.
    let said = crate::layout::Hushed::of(&state.voice);
    if let Some((_, seen)) = &mut app.call.hushed {
        *seen = said;
    }
    let (_, deafened) = crate::account::joins(app);
    tracing::info!("the computer slept during a call; it goes on muted");
    let muted = crate::layout::Hushed {
        muted: true,
        deafened,
    };
    keep_left(app, user, muted);
}

/// Keeps how the account in the call is muted and deafened as that changes,
/// for its next call and the next start. How it joined, muted until told
/// otherwise, is no change; nor is the call's end, which mutes it, nor a mic
/// test, which deafens the call only while it runs: a call left meanwhile
/// had the next ones start deafened.
fn keep_hushed(app: &mut App) {
    if !app.call.ready {
        app.call.hushed = None;
        app.call.tested = false;
        return;
    }
    let now = crate::layout::Hushed::of(&app.client.state().voice);
    let testing = app.call.mic_test_deafened
        || app
            .win
            .settings
            .get()
            .is_some_and(|settings| settings.voice.test_deafened);
    // The test over, the call says it hears a moment later.
    app.call.tested = testing || (app.call.tested && now.deafened);
    if app.call.tested {
        return;
    }
    let Some((user, seen)) = &mut app.call.hushed else {
        return;
    };
    if *seen == now {
        return;
    }
    *seen = now;
    let user = user.clone();
    keep_left(app, user, now);
}

/// Keeps how `user` was left, for their next call and the next start; a
/// chat window's main window keeps it, and tells the other windows.
pub(crate) fn keep_left(app: &mut App, user: String, left: crate::layout::Hushed) {
    if app.layout.hushed.insert(user.clone(), left) == Some(left) {
        return;
    }
    if crate::chatwin::is_child() {
        crate::chatwin::hand_hushed(user, left);
    } else {
        crate::layout::store_now(app.client.root(), "hushed", &app.layout.hushed);
    }
}

/// Mutes and deafens the call going on here as `user` was just left in a chat
/// window.
pub(crate) fn follow_left(app: &mut App, user: &str, left: crate::layout::Hushed) {
    let state = app.client.state();
    let now = crate::layout::Hushed::of(&state.voice);
    if !voice_ready(&state.voice) || now == left || crate::account::whose(state) != Some(user) {
        return;
    }
    // A mic test's deafening is the test's own to end.
    let tested = app.call.tested && now.deafened;
    let mut commands = Vec::new();
    // First: undeafening gives the microphone back to one who wasn't muted
    // before, as in a mic test, and this one is to stay muted.
    if left.muted && !now.muted {
        commands.push(Command::Mute(true));
    }
    if !tested && left.deafened != now.deafened {
        commands.push(if left.deafened || left.muted {
            Command::Deafen(left.deafened)
        } else {
            // Unmuting undeafens.
            Command::Mute(false)
        });
    } else if !tested && !left.muted && !left.deafened {
        commands.push(Command::Mute(false));
    }
    for command in commands {
        app.client.dispatch(Action::Voice(command));
    }
}

/// Tells the core how the next call starts: it joins as such, and its
/// microphone's processing loads meanwhile only when it starts unmuted.
pub(crate) fn tell_start(app: &App) {
    let (unmuted, deafened) = crate::account::joins(app);
    backcord_core::discord_audio::set_joins(unmuted, deafened);
}

/// Tells the core which sounds push to talk's key makes now, and how the
/// next call starts.
fn talk_sounds(app: &App) {
    use backcord_core::sounds;
    tell_start(app);
    let (voice, chosen) = (&app.client.state().voice, &app.layout.voice);
    let keys = [Sound::TalkStart, Sound::TalkStop];
    let volumes = keys.map(|key| chosen.sound_gain(key));
    let heard = voice_ready(voice)
        && !voice.muted
        && !voice.deafened
        && volumes.iter().any(|&volume| volume > 0.0)
        && audible(app, Sound::TalkStart);
    let root = app.client.root();
    sounds::set_talk(heard.then(|| sounds::Talk {
        root: root.to_owned(),
        files: keys.map(|key| chosen.sound_file(root, key)),
        volumes,
        speaker: voice.speaker.clone(),
    }));
}

#[cfg(test)]
thread_local! {
    /// The sounds asked of [`play`] on this test's thread.
    pub(crate) static ASKED: std::cell::RefCell<Vec<Sound>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// One of BACKCORD's sounds, as loud as Voice's settings say, unless a
/// call is deafened or every sound is off.
pub(crate) fn play(app: &App, sound: Sound) {
    #[cfg(test)]
    ASKED.with_borrow_mut(|asked| asked.push(sound));
    if !audible(app, sound) {
        return;
    }
    let voice = &app.client.state().voice;
    let root = app.client.root();
    backcord_core::sounds::play(
        root,
        app.layout.voice.sound_file(root, sound),
        sound,
        app.layout.voice.sound_gain(sound),
        voice.speaker.as_deref(),
    );
}

/// Whether `sound` plays now: not while Disable All Notification Sounds is
/// on, nor in a deafened call, but for deafening and undeafening.
pub(crate) fn audible(app: &App, sound: Sound) -> bool {
    let voice = &app.client.state().voice;
    !app.layout.prefs.disable_all_sounds
        && !(voice.active() && voice.deafened && !matches!(sound, Sound::Deafen | Sound::Undeafen))
}

/// Disable All Notification Sounds turned on or off, from Notifications or
/// the tray: kept, and heard by the sounds and the ringing.
pub(crate) fn disable_all_sounds(
    root: &std::path::Path,
    prefs: &mut crate::layout::Prefs,
    on: bool,
) {
    prefs.disable_all_sounds = on;
    backcord_core::sounds::silence(on);
    crate::layout::store(root, "disable_all_sounds", on);
}

/// Out of a call, the account's toggles mute or deafen the next one, or
/// stop doing so, with the sound each makes in a call; while a call
/// connects, that one, which starts so once it has. Unmuting undeafens, as
/// in a call.
pub fn toggle_on_join(app: &mut App, deafen: bool) {
    let sound = toggle_on_join_quietly(app, deafen);
    play(app, sound);
}

/// The same without the sound, which it says.
fn toggle_on_join_quietly(app: &mut App, deafen: bool) -> Sound {
    crate::chatwin::take_hushed(app);
    let (unmuted, deafened) = crate::account::joins(app);
    let user = crate::account::whose(app.client.state()).map(str::to_owned);
    let layout = &mut app.layout;
    let mut left = crate::layout::Hushed {
        muted: !unmuted,
        deafened,
    };
    let sound = if deafen {
        left.deafened = !deafened;
        layout.deafen_on_join = left.deafened;
        if left.deafened {
            Sound::Deafen
        } else {
            Sound::Undeafen
        }
    } else if deafened {
        (layout.deafen_on_join, layout.unmute_on_join) = (false, Some(true));
        (left.muted, left.deafened) = (false, false);
        Sound::Undeafen
    } else {
        left.muted = unmuted;
        layout.unmute_on_join = Some(!unmuted);
        if unmuted { Sound::Mute } else { Sound::Unmute }
    };
    // The account's own too, which another account's choice leaves alone.
    if let Some(user) = user {
        keep_left(app, user, left);
    }
    let root = app.client.root();
    crate::layout::store(root, "deafen_on_join", app.layout.deafen_on_join);
    crate::layout::store(root, "unmute_on_join", app.layout.unmute_on_join);
    sound
}

/// The large tile full screen takes the whole screen: the window goes
/// full screen as it shows and back as it goes, by whichever path (the
/// button, a double click, Escape, the tile or the call gone), in one move
/// from the tile's place and back ([`flight`]). A window the desktop made
/// full screen before stays so. Run after every update; it asks nothing
/// while neither changed.
pub fn fit_screen(app: &mut App) -> Task<Message> {
    // Leaving the channel's call for another view leaves its full screen.
    if app.call.theatre && !stage::theatre_meant(app) {
        app.call.theatre = false;
        app.call.theatre_chat = false;
    }
    flight::follow(app)
}

/// Noise suppression off, or back on to the kind last used before Off
/// (DeepFilterNet unless another was), saved, as the dock's toggle.
fn toggle_noise(app: &mut App) {
    use backcord_core::noise::Suppressor;
    let voice = &app.layout.voice;
    let next = if voice.noise_suppression == Suppressor::Off {
        app.call.noise_last
    } else {
        Suppressor::Off
    };
    choose_suppressor(app, next);
}

pub(crate) fn choose_suppressor(app: &mut App, suppressor: backcord_core::noise::Suppressor) {
    if suppressor != backcord_core::noise::Suppressor::Off {
        app.call.noise_last = suppressor;
    }
    app.layout.voice.noise_suppression = suppressor;
    backcord_core::noise::set(suppressor);
    crate::layout::store(app.client.root(), "noise_suppression", suppressor);
    app.layout.voice.tell_wide();
}

/// A call ringing this account rings until it's answered or stops, in
/// silence while every sound is off, or a game whose own setting is no
/// notifications runs. Other speakers chosen meanwhile ring from then on.
fn ring(app: &mut App) {
    let state = app.client.state();
    if ringing(state).next().is_none()
        || state.do_not_disturb()
        || app.layout.prefs.disable_all_sounds
        || crate::game_rules::holds_calls(app)
    {
        app.call.ringer = None;
    } else if app
        .call
        .ringer
        .as_ref()
        .is_none_or(|ringer| !ringer.rings_on(state.voice.speaker.as_deref()))
    {
        app.call.ringer = backcord_core::ring::Ringer::start(
            backcord_core::ring::Tone::Incoming,
            state.voice.speaker.as_deref(),
        )
        .inspect_err(|error| tracing::warn!(%error, "could not ring"))
        .ok();
    }
}

/// The microphone's level is being read.
#[cfg(test)]
pub fn metering(app: &App) -> bool {
    app.call.meter.is_some()
}

/// The call can be spoken in: connected, or getting back to it.
pub fn voice_ready(voice: &voice::State) -> bool {
    matches!(voice.phase, Phase::Connected | Phase::Reconnecting)
}

/// The DMs whose calls ring this account, outside the call it's in.
pub fn ringing(
    state: &backcord_core::application::AppState,
) -> impl Iterator<Item = &backcord_core::chat::ChatRoom> {
    let voice = &state.voice;
    state
        .incoming_calls()
        .map(Arc::as_ref)
        // Offline, nobody knows whether it still rings, and it can't be
        // answered.
        .filter(|_| state.discord_online || state.preview)
        .filter(|room| !(voice.active() && voice.room.as_ref() == Some(&room.id)))
}

/// Who is in a call, in the place of `one`'s line for one person ("{} is
/// calling") or `many`'s for more, their names as they are; `more` goes in
/// the line's second place, where it has one.
pub fn who_is_here(
    people: &[VoicePerson],
    one: &'static str,
    many: &'static str,
    more: &str,
) -> String {
    use backcord_iced_kit::i18n::tf;
    let names: Vec<String> = people.iter().map(|person| person.name.clone()).collect();
    let (line, who) = match names.as_slice() {
        [] => return String::new(),
        [name] => (one, name.clone()),
        [_, _] => (many, tf("{} and {}", &names)),
        [_, _, _] => (many, tf("{}, {} and {}", &names)),
        [first, second, rest @ ..] => {
            let rest = rest.len().to_string();
            let words = [first.clone(), second.clone(), rest];
            (many, tf("{}, {} and {} others", &words))
        }
    };
    tf(line, &[who, more.to_owned()])
}

/// The signal's bars by how good the connection is, as Discord grades it.
pub fn signal_icon(quality: voice::Quality) -> crate::pictures::Icon {
    use crate::pictures::Icon;
    match quality {
        voice::Quality::Bad => Icon::SignalLow,
        voice::Quality::Average => Icon::SignalMedium,
        voice::Quality::Fine | voice::Quality::Unknown => Icon::SignalHigh,
    }
}

/// The signal's colour: grey while unknown.
pub fn signal_ink(theme: &crate::theme::Theme, quality: voice::Quality) -> iced::Color {
    match quality {
        voice::Quality::Bad => theme.danger,
        voice::Quality::Average => theme.accent,
        voice::Quality::Fine => crate::style::good(theme),
        voice::Quality::Unknown => theme.muted,
    }
}

/// How often a stream's preview is asked for again while it isn't
/// watched, as Discord's client refreshes it.
const PREVIEW_AGAIN: std::time::Duration = std::time::Duration::from_secs(4 * 60);

/// Asks for the previews of the streams in the call not watched, which
/// their tiles show behind Watch Stream.
fn ask_previews(app: &mut App) {
    let voice = &app.client.state().voice;
    let Some(room) = voice.room.clone() else {
        return;
    };
    // A stream that ended: started again, its preview is asked for anew.
    app.call.previews_asked.retain(|user, _| {
        !voice
            .participants
            .iter()
            .any(|person| !person.streaming && person.id == *user)
    });
    let due: Vec<String> = voice
        .participants
        .iter()
        .filter(|person| person.streaming && !person.local)
        .filter(|person| {
            !voice
                .watching
                .iter()
                .any(|watching| watching.user == person.id)
        })
        .filter(|person| {
            app.call
                .previews_asked
                .get(&person.id)
                .is_none_or(|at| at.elapsed() >= PREVIEW_AGAIN)
        })
        .map(|person| person.id.clone())
        .collect();
    for user in due {
        app.call
            .previews_asked
            .insert(user.clone(), std::time::Instant::now());
        app.client.dispatch(Action::StreamPreview {
            room: room.clone(),
            user,
        });
    }
}

/// Whose volume a streamer's stream is kept by.
fn stream_key(app: &App, user: &str) -> String {
    app.client
        .state()
        .voice
        .participants
        .iter()
        .find(|person| person.id == user)
        .map_or_else(|| user.to_owned(), |person| person.person.clone())
}

/// Mutes a stream's sound, by whose volume it is, or unmutes it, and keeps
/// that.
pub(crate) fn mute_stream(app: &mut App, key: &str, muted: bool) {
    backcord_core::volume::mute_stream(key, muted);
    let people = &mut app.layout.voice.stream_muted_people;
    if muted {
        people.insert(key.to_owned());
    } else {
        people.remove(key);
    }
    crate::layout::store(app.client.root(), "stream_muted_people", &*people);
}

/// Whether `user`'s stream, watched, is frozen here.
pub fn frozen(app: &App, user: &str) -> bool {
    let watching = &app.client.state().voice.watching;
    watching
        .iter()
        .any(|shown| shown.user == user && shown.frozen)
}

/// What freezing `user`'s stream, or its button back, is called.
pub fn freeze_label(app: &App, user: &str) -> &'static str {
    use backcord_iced_kit::i18n::tr;
    if frozen(app, user) {
        tr("Back to Live")
    } else {
        tr("Freeze Picture")
    }
}

/// A watched stream's menu, where its "..." was pressed: Stop Watching,
/// Mute, its volume.
fn open_stream_menu(app: &mut App, user: String) -> Task<Message> {
    use crate::controls::Check;
    use crate::menus::{Menu, MenuAct, MenuRow};
    use backcord_iced_kit::i18n::tr;
    let key = stream_key(app, &user);
    let name = app
        .client
        .state()
        .voice
        .participants
        .iter()
        .find(|person| person.id == user)
        .map(|person| person.user.clone())
        .unwrap_or_default();
    let stream = backcord_core::volume::to_slider(backcord_core::volume::get(
        backcord_core::volume::Kind::Stream,
        &key,
    ))
    .round() as u32;
    let user_id = user.clone();
    let freeze = freeze_label(app, &user);
    let video = format!("stream:{user}");
    let [upscale, ai_upscale] =
        crate::call::popups::person::upscale_rows(app, &video, (tr("Upscale"), tr("AI Upscale")));
    let smooth = crate::call::popups::person::smooth_row(app, &video, tr("AI Smoothness"));
    let mut rows = vec![
        MenuRow {
            key: user,
            danger: true,
            ..MenuRow::new(
                MenuAct::StopWatchingStream,
                tr("Stop Watching"),
                crate::pictures::Icon::ScreenShareOff,
            )
        },
        MenuRow {
            key: key.clone(),
            check: Check::Box(backcord_core::volume::stream_muted(&key)),
            separated: true,
            ..MenuRow::plain(MenuAct::MuteStream, tr("Mute"))
        },
        upscale,
        ai_upscale,
        smooth,
        MenuRow {
            key: user_id.clone(),
            separated: true,
            ..MenuRow::plain(MenuAct::FreezeStream, freeze)
        },
        MenuRow {
            key: user_id.clone(),
            ..MenuRow::plain(MenuAct::StillOfStream, tr("Save Screenshot"))
        },
        MenuRow {
            key: format!("stream:{user_id}"),
            ..MenuRow::plain(MenuAct::PopOut, tr("Pop Out Stream"))
        },
    ];
    // Over the whole window a stream shows alone.
    if stage::side::offered(app) && !stage::full_shown(app) {
        rows.push(MenuRow {
            check: Check::Box(stage::side::shown(app)),
            ..MenuRow::plain(MenuAct::SideBySide, tr("Streams Side by Side"))
        });
    }
    app.win.menu = Some(Menu {
        volumes: Some(Volumes {
            person: key,
            name,
            live: true,
            voice: 0,
            stream,
            only_stream: true,
            pitch: crate::call::popups::person::PITCH_OFF,
            sharpness: Some(u32::from(crate::upscale::sharpness())),
            ai_strength: crate::renderer::gpu().then(|| u32::from(crate::upscale::ai::strength())),
        }),
        ..Menu::new(app.pressed.get(), rows).width(crate::menus::FIELD_WIDTH)
    });
    iced::widget::operation::focus(crate::app::NOBODY)
}
