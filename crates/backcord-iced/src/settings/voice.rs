//! Voice & video: the microphone, speakers and camera with their volumes
//! and a camera's preview; under the mic test how the microphone is sent
//! (voice activity with the gate's sensitivity, or push to talk with its
//! key and release delay), the soundboard's volume, studio mode, noise
//! suppression and echo reduction; then how calls start, and entrance
//! sounds. Advanced mode, at the top and off unless turned on, shows
//! BACKCORD's own audio extras too (studio mode, noise suppression's
//! strength, the widener, panning, bit depth, sample rate and pitch, and
//! the limiter, high-pass, gate and compressor on others' voices); off,
//! the page keeps to what Discord's own has, the extras hidden but
//! working as set.
//!
//! While it shows it may run three things, each gone when it's left: the
//! camera being tried, the Discord gate's meter (while the gate's slider
//! shows, or the mic test plays the microphone back through it) and the
//! push-to-talk key's recording.

use std::rc::{Rc, Weak};

use backcord_core::{
    application::{Action, AppState},
    discord_audio::GateMeter,
    noise::{Strength, Suppressor},
    picture::Feed,
    voice::Command,
};
use iced::{
    Alignment, Color, Element, Length,
    advanced::renderer::Quad,
    widget::{column, container, row, text},
};
use iced_wgpu::swap::Shape;

pub(crate) mod comforts;

use super::{Drop, Event as SettingsEvent, Page, Settings};
use crate::{
    app::{App, Message},
    call::device_rows,
    controls::{Kind, action, choices, slider},
    ctx::{Cx, Pref as Shown, Request},
    fonts::SEMIBOLD,
    form::{self, switch},
    layout::{InputMode, InputProfile},
    pictures::Icon,
    video::Video,
    widgets::press::{Role, press},
};

/// The pan slider's middle: each of its steps is 10%.
pub(crate) const PAN_MIDDLE: u32 = 10;

/// Widens the microphone or not, and keeps it: Voice's switch and the
/// microphone's menu in a call both set it.
pub(crate) fn microphone_wide(voice: &mut crate::layout::Voice, root: &std::path::Path, on: bool) {
    voice.stereo_widener = Some(on);
    // Studio sends the microphone as it is: widened, the profile is Custom.
    if on && voice.input_profile() == InputProfile::Studio {
        voice.input_custom = true;
        crate::layout::store(root, "input_custom", true);
    }
    voice.tell_wide();
    crate::layout::store(root, "stereo_widener", on);
    // The old key, off by default then, isn't read any more.
    crate::layout::forget(root, "microphone_wide");
}

/// Pans the microphone to the pan slider's `value`, kept as it's let go
/// of (`done`): Voice's slider and the microphone's menu both set it.
pub(crate) fn microphone_pan(
    voice: &mut crate::layout::Voice,
    root: &std::path::Path,
    value: u32,
    done: bool,
) {
    let percent = pan_percent(value);
    voice.microphone_pan = (percent != 0).then_some(percent);
    backcord_core::volume::set_microphone_pan(f32::from(percent) / 100.0);
    if done {
        crate::layout::store(root, "microphone_pan", voice.microphone_pan);
    }
}

/// The widener's intensity unless set, in percent.
pub(crate) const DEFAULT_WIDTH: u8 = 20;
/// The intensity slider's steps, each 5%.
pub(crate) const WIDTH_STEPS: u32 = 20;

/// Sets how wide the widener makes the microphone from its slider's
/// `value`, kept as it's let go of (`done`).
pub(crate) fn microphone_width(
    voice: &mut crate::layout::Voice,
    root: &std::path::Path,
    value: u32,
    done: bool,
) {
    let percent = (value.min(WIDTH_STEPS) * 5) as u8;
    voice.microphone_width = (percent != DEFAULT_WIDTH).then_some(percent);
    backcord_core::volume::set_microphone_width(f32::from(percent) / 100.0);
    if done {
        crate::layout::store(root, "microphone_width", voice.microphone_width);
    }
}

/// The widener's intensity, in percent, and its slider's value.
pub(crate) fn width_value(voice: &crate::layout::Voice) -> (u8, u32) {
    let percent = voice.microphone_width.unwrap_or(DEFAULT_WIDTH).min(100);
    (percent, u32::from(percent) / 5)
}

/// The bit depth's slider goes from 1 bit to 32 bit float, as it is.
pub(crate) const FLOAT_BITS: u8 = 32;

/// Sets the bit depth from its slider's `value`, 0 for 1 bit, kept as it's
/// let go of (`done`).
pub(crate) fn microphone_bits(
    voice: &mut crate::layout::Voice,
    root: &std::path::Path,
    value: u32,
    done: bool,
) {
    let bits = (value.min(u32::from(FLOAT_BITS) - 1) + 1) as u8;
    voice.microphone_bits = (bits != FLOAT_BITS).then_some(bits);
    backcord_core::volume::set_microphone_bits(u32::from(bits));
    if done {
        crate::layout::store(root, "microphone_bits", voice.microphone_bits);
    }
}

/// The bit depth's slider: its value, its top, and what it says.
pub(crate) fn bits_slider(voice: &crate::layout::Voice) -> (u32, u32, String) {
    let bits = voice
        .microphone_bits
        .unwrap_or(FLOAT_BITS)
        .clamp(1, FLOAT_BITS);
    let shown = if bits == FLOAT_BITS {
        backcord_iced_kit::i18n::tr("32 bit float").to_owned()
    } else {
        format!("{bits} bit")
    };
    (u32::from(bits) - 1, u32::from(FLOAT_BITS) - 1, shown)
}

/// The sample rate slider's stops, lowest first: the last is as it is.
pub(crate) const RATES: [u32; 10] = [
    2_000, 4_000, 6_000, 8_000, 11_025, 16_000, 22_050, 24_000, 32_000, 48_000,
];
pub(crate) const FULL_RATE: u32 = 48_000;

/// Sets the sample rate from its slider's `value`, an index into
/// [`RATES`], kept as it's let go of (`done`).
pub(crate) fn microphone_rate(
    voice: &mut crate::layout::Voice,
    root: &std::path::Path,
    value: u32,
    done: bool,
) {
    let rate = RATES[(value as usize).min(RATES.len() - 1)];
    voice.microphone_rate = (rate != FULL_RATE).then_some(rate);
    backcord_core::volume::set_microphone_sample_rate(rate);
    if done {
        crate::layout::store(root, "microphone_rate", voice.microphone_rate);
    }
}

/// The sample rate's slider: its value, its top, and what it says.
pub(crate) fn rate_slider(voice: &crate::layout::Voice) -> (u32, u32, String) {
    let rate = voice.microphone_rate.unwrap_or(FULL_RATE);
    let index = RATES
        .iter()
        .position(|&stop| stop >= rate)
        .unwrap_or(RATES.len() - 1);
    let shown = RATES[index];
    let shown = if shown.is_multiple_of(1_000) {
        format!("{} kHz", shown / 1_000)
    } else {
        format!("{:.1} kHz", shown as f32 / 1_000.0)
    };
    (index as u32, (RATES.len() - 1) as u32, shown)
}

/// Sets the microphone's pitch from its slider's `value`, a semitone a
/// step from [`PITCH_OFF`](crate::call::popups::person::PITCH_OFF), kept
/// as it's let go of (`done`): as someone's Pitch, for this account.
pub(crate) fn microphone_pitch(
    voice: &mut crate::layout::Voice,
    root: &std::path::Path,
    value: u32,
    done: bool,
) {
    use crate::call::popups::person::PITCH_OFF;
    let semitones = (value.min(2 * PITCH_OFF) as i32 - PITCH_OFF as i32) as i8;
    voice.microphone_pitch = (semitones != 0).then_some(semitones);
    backcord_core::volume::set_microphone_pitch(f32::from(semitones));
    if done {
        crate::layout::store(root, "microphone_pitch", voice.microphone_pitch);
    }
}

/// The microphone's pitch slider: its value, its top, and what it says.
pub(crate) fn pitch_slider(voice: &crate::layout::Voice) -> (u32, u32, String) {
    use crate::call::popups::person::PITCH_OFF;
    let semitones =
        i32::from(voice.microphone_pitch.unwrap_or(0)).clamp(-(PITCH_OFF as i32), PITCH_OFF as i32);
    let shown = if semitones == 0 {
        backcord_iced_kit::i18n::tr("Off").to_owned()
    } else {
        format!("{semitones:+}")
    };
    ((PITCH_OFF as i32 + semitones) as u32, 2 * PITCH_OFF, shown)
}

/// The pan's percent, -100 to 100, for its slider's value.
fn pan_percent(value: u32) -> i8 {
    ((i64::from(value.min(PAN_MIDDLE * 2)) - i64::from(PAN_MIDDLE)) * 10) as i8
}

/// The pan slider's value for its percent.
pub(crate) fn pan_value(percent: i8) -> u32 {
    (i64::from(PAN_MIDDLE) + i64::from(percent.clamp(-100, 100)) / 10) as u32
}

/// What the pan slider says: the middle, or how far to a side.
pub(crate) fn pan_shown(percent: i8) -> String {
    match percent {
        0 => backcord_iced_kit::i18n::tr("Centre").to_owned(),
        p if p < 0 => backcord_iced_kit::i18n::t(format!("Left {}%", -i16::from(p))),
        p => backcord_iced_kit::i18n::t(format!("Right {p}%")),
    }
}

/// The camera's preview: its key among the window's video sources, and the
/// size it's filmed at.
pub const CAMERA_TEST: &str = "camera:settings";
const PREVIEW: (u32, u32) = (400, 225);
/// How often the gate's meter is drawn anew while it shows.
const METER_EVERY: std::time::Duration = std::time::Duration::from_millis(50);

/// What `read` says of the gate's meter: read again as it is while it
/// `runs`, and with none asking for nothing.
fn gate_words<'a>(runs: bool, read: impl Fn() -> String + 'static) -> crate::widgets::LiveText<'a> {
    if runs {
        crate::widgets::part_text(METER_EVERY, read)
    } else {
        crate::widgets::told_text(read)
    }
}
/// How often the mic test's meter is drawn anew: each frame at 60 Hz, as
/// the voice it plays back moves.
const MIC_TEST_EVERY: std::time::Duration = std::time::Duration::from_millis(16);

const SUPPRESSORS: [Suppressor; 3] = [
    Suppressor::DeepFilterNet,
    Suppressor::RNNoise,
    Suppressor::Off,
];
const STRENGTHS: [Strength; 4] = [
    Strength::Max,
    Strength::Full,
    Strength::Medium,
    Strength::Light,
];

/// What Voice runs while it shows.
#[derive(Default)]
pub struct Voice {
    /// The camera being tried, or that couldn't start.
    pub camera: Option<(backcord_core::camera::Preview, Feed)>,
    /// The Discord gate's meter while its slider shows or the mic test
    /// runs, read as it's drawn.
    pub gate: Option<Rc<GateMeter>>,
    /// The mic test: the microphone, as a call's processing leaves it,
    /// played back through the speakers.
    pub testing: bool,
    /// The test deafened the call, to undeafen as the test ends.
    pub test_deafened: bool,
    /// Why the mic test hears nothing, as last looked at, for Visit
    /// Windows settings.
    pub silence: Option<backcord_core::discord_audio::Silence>,
    /// The call as the test last saw it: going on, and deafened.
    pub test_saw: (bool, bool),
    /// How many times the camera being tried started or stopped.
    pub tries: u32,
    /// The soundboard's volume while its slider is dragged.
    pub soundboard: Option<u32>,
    /// What the last mic test said of the voice it heard.
    pub checked: Option<backcord_core::discord_audio::Check>,
    /// The applications playing, while attenuation's list of them is open:
    /// none in it until the system names them.
    pub attenuated: Option<Vec<String>>,
    /// Hear the difference's recording, once asked for.
    pub trial: Option<backcord_core::noise_trial::Trial>,
    /// Reset Voice Settings asks before it does.
    pub resetting: bool,
    /// Entrance sounds: the server chosen ("All servers" first), and the
    /// sounds to choose from while that list is open.
    pub entrance_server: usize,
    /// How far down those sounds are scrolled.
    pub entrance_scroll: f32,
}

impl Voice {
    /// Whether a camera is being tried: opening, or filming.
    pub fn filming(&self) -> bool {
        self.camera
            .as_ref()
            .is_some_and(|(camera, _)| camera.failed().is_none())
    }
}

#[derive(Clone, Debug)]
pub enum Event {
    Device(Drop, usize),
    Refresh,
    TestCamera,
    /// Always preview video: turning the camera on in a call asks first,
    /// with its preview.
    CameraPreview(bool),
    /// Go Live's "Show cursor", on or off.
    StreamCursor(bool),
    /// Show Stream Previews, on or off: whether this account's streams send
    /// Discord a preview.
    StreamPreviews(bool),
    /// Show what limits my stream, on or off.
    StreamLimit(bool),
    /// Advanced mode, showing BACKCORD's own audio extras, on or off.
    Advanced(bool),
    MicTest,
    /// A beat while the mic test runs: why it hears nothing, looked at again.
    Silence,
    /// The mic test's Visit Windows settings.
    SoundSettings,
    /// The order of the microphones, or the speakers, changed.
    Order(Drop, comforts::Order),
    /// Hear the difference: records the microphone, plays it through one of
    /// [`SUPPRESSORS`] or stops it, and lets go of it.
    RecordTrial,
    PlayTrial(usize),
    ForgetTrial,
    /// The dock says when the microphone sent distorts, or not.
    ClipHint(bool),
    Volume(bool, u32, bool),
    /// The echo reduction chosen: off, normal or strong.
    Echo(usize),
    /// The microphone widened, or not.
    MicWide(bool),
    /// The pan's slider: 0 the left ear, [`PAN_MIDDLE`] the middle, twice
    /// that the right; and whether it's let go of.
    MicPan(u32, bool),
    /// The widener's intensity slider, in 5% steps; and whether it's let go of.
    MicWidth(u32, bool),
    /// The bit depth's slider, 0 for 1 bit; and whether it's let go of.
    MicBits(u32, bool),
    /// The sample rate's slider, an index into [`RATES`]; and whether it's
    /// let go of.
    MicRate(u32, bool),
    /// The microphone's pitch slider, a semitone a step; and whether it's
    /// let go of.
    MicPitch(u32, bool),
    Studio(bool),
    /// Studio mode's bit rate slider, in kbit/s (0 read as 1); and whether
    /// it's let go of, or typed.
    StudioBitrate(u32, bool),
    Noise(usize),
    Strength(usize),
    InputMode(usize),
    Sensitivity(u32, bool),
    /// The sensitivity found from the room's noise, or set by hand.
    FindSensitivity(bool),
    /// The input profile, one of [`InputProfile::ALL`].
    Profile(usize),
    /// Each microphone keeps its own noise settings.
    NoisePerMicrophone(bool),
    /// Attenuation's sliders, in percent, and whether they're let go of:
    /// other applications, and the streams watched.
    Attenuation(u32, bool),
    StreamAttenuation(u32, bool),
    /// Attenuation as this account talks, and as the others do.
    AttenuateMine(bool),
    AttenuateOthers(bool),
    /// Attenuation's applications to choose from, open or closed; those
    /// playing, as the system named them; and one that goes down, or not.
    AttenuationApps,
    AttenuationAppsFound(Vec<String>),
    AttenuateApp(String, bool),
    /// People's voices evened out, or not.
    VoiceLevel(bool),
    /// Quality of Service, and the persistent verification codes.
    QualityOfService(bool),
    PersistentCodes(bool),
    /// Reset Voice Settings asked for, or thought better of; and done.
    AskReset(bool),
    Reset,
    /// The voice limiter's slider: 0 for -40 dB up to 40 for off, and
    /// whether it's let go of.
    VoiceLimit(u32, bool),
    VoiceCompressor(bool),
    /// The compressor's choice: 0 off, then Light, Medium and Strong.
    VoiceCompressorPreset(usize),
    VoiceDeEsser(bool),
    /// Noise reduction for others: 0 off, 1 Low latency, 2 High quality.
    VoiceDenoise(usize),
    VoiceHighPass(bool),
    /// The high-pass's choice: 0 off, then each of
    /// [`HIGH_PASS_CUTOFFS`](backcord_core::voice_filters::HIGH_PASS_CUTOFFS).
    VoiceHighPassCut(usize),
    /// The gate's slider: 0 for off, then -70 dB up to -20, and whether
    /// it's let go of.
    VoiceGate(u32, bool),
    /// The expander's slider, as the gate's, and whether it's let go of.
    VoiceExpander(u32, bool),
    TalkDelay(u32, bool),
    SoundboardVolume(u32, bool),
    /// The soundboard's speakers, by their row: the first is the call's.
    SoundboardSpeaker(usize),
    EntranceServer(usize),
    EntranceScrolled(f32),
    Entrance(Option<String>),
}

impl Settings {
    /// Voice shows: the devices are listed again, the entrance sounds
    /// asked for, and the gate's meter starts if its slider shows.
    pub(super) fn enter_voice(&mut self, cx: &mut Cx<'_>) {
        cx.dispatch(Action::Voice(Command::Devices));
        if super::discord_linked(cx.state()) {
            cx.dispatch(Action::LoadSoundCatalog);
        }
        self.meter_gate(cx);
    }

    /// The gate's meter runs while its slider shows (on Voice, with
    /// Discord linked, in voice activity) or the mic test runs, and Hardening
    /// lets the microphone open.
    pub(super) fn meter_gate(&mut self, cx: &Cx<'_>) {
        let slider = super::discord_linked(cx.state())
            && cx.layout.voice.input_mode == InputMode::VoiceActivity;
        let allowed = backcord_core::hardening::mic_refusal(cx.state().voice.active()).is_none();
        let wanted =
            allowed && (slider || self.voice.testing) && self.section() == super::Section::Voice;
        match (wanted, self.voice.gate.is_some()) {
            (true, false) => {
                let voice = &cx.state().voice;
                self.voice.gate = Some(Rc::new(GateMeter::start(
                    voice.microphone.as_deref(),
                    voice.speaker.as_deref(),
                    self.voice.testing,
                )));
            }
            (false, true) => self.voice.gate = None,
            _ => {}
        }
    }

    /// Starts the mic test, as Discord's does: a call going on is
    /// deafened (and so muted) while it runs, unless it already is.
    fn start_mic_test(&mut self, cx: &mut Cx<'_>) {
        // Hardening: a microphone turned off, or outside a call, says why.
        if let Some(why) = backcord_core::hardening::mic_refusal(cx.state().voice.active()) {
            cx.client.app.state.notice = Some(backcord_iced_kit::i18n::tr(why).to_owned());
            return;
        }
        let voice = &cx.state().voice;
        self.voice.test_saw = (voice.active(), voice.deafened);
        if voice.active() && !voice.deafened {
            self.voice.test_deafened = true;
            cx.dispatch(Action::Voice(Command::Deafen(true)));
        }
        self.voice.testing = true;
        // The recording to compare stays, silent; one going on ends.
        match &self.voice.trial {
            Some(trial) if trial.state() == backcord_core::noise_trial::State::Recording => {
                self.voice.trial = None;
            }
            Some(trial) => trial.stop(),
            None => {}
        }
        // Started again, to play back.
        self.voice.gate = None;
        self.meter_gate(cx);
    }

    /// Ends the mic test, if it runs: the call it deafened hears again,
    /// muted as it was, as undeafening leaves it. The meter goes;
    /// [`Self::meter_gate`] starts it again where its slider still shows.
    pub(super) fn end_mic_test(&mut self, cx: &mut Cx<'_>) {
        if !std::mem::take(&mut self.voice.testing) {
            return;
        }
        self.voice.checked = self.voice.gate.take().and_then(|gate| gate.check());
        // Whether or not the backend has said the call is deafened yet.
        if std::mem::take(&mut self.voice.test_deafened) && cx.state().voice.active() {
            cx.dispatch(Action::Voice(Command::Deafen(false)));
        }
    }

    /// The call changed: undeafened, or joined undeafened, while the mic
    /// test runs, it ends, as Discord's does, rather than play the
    /// microphone back into a call that hears. Only a change ends it: the
    /// deafening the test asked for comes back from the backend later.
    pub fn voice_sync(&mut self, cx: &mut Cx<'_>) {
        self.trial_sync(cx);
        self.maker_sync(cx);
        // Hardening may stop allowing the microphone while it's open: allowed
        // for a while, or in a call that ended.
        if backcord_core::hardening::mic_refusal(cx.state().voice.active()).is_some() {
            self.end_mic_test(cx);
        }
        self.meter_gate(cx);
        if !self.voice.testing {
            return;
        }
        let voice = &cx.state().voice;
        let now = (voice.active(), voice.deafened);
        let before = std::mem::replace(&mut self.voice.test_saw, now);
        let hears = now == (true, false);
        if hears && (before == (true, true) || !before.0) {
            // Undeafened by hand: nothing to put back.
            self.voice.test_deafened = false;
            self.end_mic_test(cx);
            self.meter_gate(cx);
            cx.touch();
        }
    }

    /// App Lock shut over Settings: the mic test, the gate's meter and the
    /// camera being tried end. The meter is back once it opens.
    pub fn rest_devices(&mut self, cx: &mut Cx<'_>) {
        self.end_mic_test(cx);
        self.voice.gate = None;
        self.voice.trial = None;
        self.maker_rest();
        if self.voice.camera.take().is_some() {
            self.voice.tries = self.voice.tries.wrapping_add(1);
        }
    }

    /// The camera being tried, for the window's video sources, and how
    /// many times it started or stopped, so the root places the videos
    /// again as it does.
    pub fn camera_test(&self) -> (Option<&Feed>, u32) {
        let feed = self.voice.camera.as_ref().map(|(_, feed)| feed);
        (feed, self.voice.tries)
    }

    pub(super) fn voice_event(&mut self, event: Event, cx: &mut Cx<'_>) {
        let root = cx.client.root().to_owned();
        // What the test advised is done, or no longer holds.
        if matches!(
            event,
            Event::Volume(true, ..) | Event::Noise(_) | Event::MicTest
        ) {
            self.voice.checked = None;
        }
        let voice = &mut cx.layout.voice;
        match event {
            Event::Device(drop, index) => {
                self.open = None;
                let state = &cx.state().voice;
                let devices = match drop {
                    Drop::Microphone => &state.microphones,
                    Drop::Speaker => &state.speakers,
                    _ => &state.cameras,
                };
                let Some(id) = devices.get(index).map(|device| device.id.clone()) else {
                    return;
                };
                // The voice thread says it back later; what restarts below
                // opens the one chosen now.
                let state = &mut cx.client.app.state.voice;
                let (chosen, command) = match drop {
                    Drop::Microphone => (&mut state.microphone, Command::Microphone(id.clone())),
                    Drop::Speaker => (&mut state.speaker, Command::Speaker(id.clone())),
                    _ => (&mut state.camera, Command::Camera(id.clone())),
                };
                *chosen = Some(id);
                cx.dispatch(Action::Voice(command));
                // The meter follows the microphone chosen, and the mic
                // test the speakers too; the camera being tried the
                // camera.
                let restart = match drop {
                    Drop::Microphone => self.voice.gate.is_some(),
                    Drop::Speaker => self.voice.testing,
                    _ => false,
                };
                if restart {
                    self.voice.gate = None;
                    self.meter_gate(cx);
                }
                if drop == Drop::Camera && self.voice.camera.is_some() {
                    self.voice.camera = None;
                    self.test_camera(cx);
                }
            }
            Event::Refresh => cx.dispatch(Action::Voice(Command::Devices)),
            Event::Silence => {
                self.voice.silence = self
                    .voice
                    .gate
                    .as_deref()
                    .filter(|_| self.voice.testing)
                    .and_then(GateMeter::silence);
            }
            Event::SoundSettings => crate::browser::open_sound_settings(),
            Event::Order(drop, change) => Self::order_devices(drop, change, cx),
            Event::RecordTrial => self.record_trial(cx),
            Event::PlayTrial(index) => self.play_trial(index, cx),
            Event::ForgetTrial => self.voice.trial = None,
            Event::ClipHint(on) => {
                voice.clip_hint = on;
                backcord_core::volume::set_clip_hint(on);
                crate::layout::store(&root, "clip_hint", on);
            }
            Event::Advanced(on) => {
                // Only what shows changes: the extras keep working as set.
                cx.layout.prefs.voice_advanced = Some(on);
                cx.keep("voice_advanced", on);
            }
            Event::MicTest => {
                if self.voice.testing {
                    self.end_mic_test(cx);
                    self.meter_gate(cx);
                } else {
                    self.start_mic_test(cx);
                }
            }
            Event::StreamCursor(on) => {
                let quality = backcord_core::voice::StreamQuality {
                    cursor: on,
                    ..cx.state().voice.quality
                };
                cx.dispatch(Action::Voice(Command::StreamQuality(quality)));
                return;
            }
            Event::StreamPreviews(shown) => {
                cx.dispatch(Action::HideStreamPreviews(!shown));
                return;
            }
            Event::StreamLimit(on) => {
                voice.stream_limit_line = on;
                crate::layout::store(&root, "stream_limit_line", on);
            }
            Event::CameraPreview(on) => {
                voice.camera_preview = Some(on);
                crate::layout::store(&root, "camera_preview", on);
            }
            Event::TestCamera => {
                let testing = self.voice.filming();
                self.voice.camera = None;
                self.voice.tries += 1;
                if !testing {
                    self.test_camera(cx);
                }
                return;
            }
            Event::Volume(input, value, done) => {
                // Both go to 400%, the speakers' as the microphone's.
                let value = value.min(backcord_core::volume::MOST) as u16;
                let (kept, key) = if input {
                    (&mut voice.microphone_volume, "microphone_volume")
                } else {
                    (&mut voice.speaker_volume, "speaker_volume")
                };
                *kept = Some(value);
                // Only the volume moved: the rest of the audio settings
                // stay as they are.
                let gain = backcord_core::volume::from_slider(f32::from(value));
                if input {
                    backcord_core::volume::set_microphone(gain);
                } else {
                    backcord_core::volume::set_speakers(gain);
                }
                if done {
                    crate::layout::store(&root, key, value);
                }
                return;
            }
            Event::VoiceLimit(value, done) => {
                let db = limit_db(value);
                voice.voice_limit = (db < 0).then_some(db);
                backcord_core::volume::set_voice_limit(f32::from(db));
                if done {
                    crate::layout::store(&root, "voice_limit", voice.voice_limit);
                }
                return;
            }
            Event::VoiceHighPassCut(index) => {
                use backcord_core::voice_filters::HIGH_PASS_CUTOFFS;
                let on = index > 0;
                voice.voice_high_pass = on;
                backcord_core::volume::set_voice_high_pass(on);
                crate::layout::store(&root, "voice_high_pass", on);
                if on {
                    let hz = HIGH_PASS_CUTOFFS[(index - 1).min(HIGH_PASS_CUTOFFS.len() - 1)];
                    voice.voice_high_pass_cutoff = (hz != 100).then_some(hz);
                    backcord_core::volume::set_voice_high_pass_cutoff(f32::from(hz));
                    crate::layout::store(
                        &root,
                        "voice_high_pass_cutoff",
                        voice.voice_high_pass_cutoff,
                    );
                }
            }
            Event::VoiceHighPass(on) => {
                voice.voice_high_pass = on;
                backcord_core::volume::set_voice_high_pass(on);
                crate::layout::store(&root, "voice_high_pass", on);
            }
            Event::VoiceExpander(value, done) => {
                voice.voice_expander = gate_db(value);
                backcord_core::volume::set_voice_expander(f32::from(
                    voice.voice_expander.unwrap_or(0),
                ));
                if done {
                    crate::layout::store(&root, "voice_expander", voice.voice_expander);
                }
                return;
            }
            Event::VoiceGate(value, done) => {
                voice.voice_gate = gate_db(value);
                backcord_core::volume::set_voice_gate(f32::from(voice.voice_gate.unwrap_or(0)));
                if done {
                    crate::layout::store(&root, "voice_gate", voice.voice_gate);
                }
                return;
            }
            Event::VoiceCompressorPreset(index) => {
                let on = index > 0;
                voice.voice_compressor = on;
                backcord_core::volume::set_voice_compressor(on);
                crate::layout::store(&root, "voice_compressor", on);
                if on {
                    let preset = (index - 1).min(2);
                    voice.voice_compressor_preset = (preset != 1).then_some(preset as u8);
                    backcord_core::volume::set_voice_compressor_preset(
                        backcord_core::voice_compressor::Preset::ALL[preset],
                    );
                    crate::layout::store(
                        &root,
                        "voice_compressor_preset",
                        voice.voice_compressor_preset,
                    );
                }
            }
            Event::VoiceCompressor(on) => {
                voice.voice_compressor = on;
                backcord_core::volume::set_voice_compressor(on);
                crate::layout::store(&root, "voice_compressor", on);
            }
            Event::VoiceDeEsser(on) => {
                voice.voice_deesser = on;
                backcord_core::volume::set_voice_deesser(on);
                crate::layout::store(&root, "voice_deesser", on);
            }
            Event::VoiceDenoise(index) => {
                let on = index > 0;
                voice.voice_denoise = on;
                backcord_core::volume::set_voice_denoise(on);
                crate::layout::store(&root, "voice_denoise", on);
                if on {
                    let low = index == 1;
                    voice.voice_denoise_low_latency = low;
                    backcord_core::volume::set_voice_denoise_low_latency(low);
                    crate::layout::store(&root, "voice_denoise_low_latency", low);
                }
            }
            Event::MicWide(on) => microphone_wide(voice, &root, on),
            Event::MicPan(value, done) => {
                microphone_pan(voice, &root, value, done);
                return;
            }
            Event::MicWidth(value, done) => {
                microphone_width(voice, &root, value, done);
                return;
            }
            Event::MicBits(value, done) => {
                microphone_bits(voice, &root, value, done);
                return;
            }
            Event::MicRate(value, done) => {
                microphone_rate(voice, &root, value, done);
                return;
            }
            Event::MicPitch(value, done) => {
                microphone_pitch(voice, &root, value, done);
                return;
            }
            Event::Echo(level) => {
                let level = level.min(2) as u8;
                voice.echo_reduction = Some(level);
                backcord_core::noise::set_echo(level);
                crate::layout::store(&root, "echo_reduction", level);
                voice.tell_wide();
            }
            Event::Studio(on) => {
                voice.studio_voice = on;
                backcord_core::studio::set(on);
                crate::layout::store(&root, "studio_voice", on);
                voice.tell_wide();
            }
            Event::StudioBitrate(value, done) => {
                use backcord_core::studio::MOST_KBPS;
                // As typed, so a field emptied to type anew shows 0 and not
                // 1; the call and `layout.json` take it from 1.
                let kbps = value.min(u32::from(MOST_KBPS)) as u16;
                voice.studio_bitrate = Some(kbps);
                backcord_core::studio::set_bitrate(kbps);
                if done {
                    crate::layout::store(&root, "studio_bitrate", kbps.max(1));
                }
            }
            Event::Noise(index) => {
                let suppressor = SUPPRESSORS[index.min(2)];
                voice.noise_suppression = suppressor;
                backcord_core::noise::set(suppressor);
                crate::layout::store(&root, "noise_suppression", suppressor);
                voice.tell_wide();
                cx.request(Request::Changed(Shown::Noise));
            }
            Event::Strength(index) => {
                voice.noise_strength = STRENGTHS[index.min(STRENGTHS.len() - 1)];
                backcord_core::noise::set_strength(voice.noise_strength);
                crate::layout::store(&root, "noise_strength", voice.noise_strength);
                voice.tell_wide();
            }
            Event::InputMode(index) => {
                voice.input_mode = if index == 1 {
                    InputMode::PushToTalk
                } else {
                    InputMode::VoiceActivity
                };
                // Chosen by hand, it's let out of what a game left.
                crate::game_rules::release();
                backcord_core::push_to_talk::set_on(crate::call_rules::push_to_talk(
                    voice.input_mode == InputMode::PushToTalk,
                ));
                crate::layout::store(&root, "input_mode", voice.input_mode);
                cx.request(Request::Changed(Shown::Keybinds));
            }
            Event::Sensitivity(value, done) => {
                let decibels = value as i32 - 80;
                voice.input_sensitivity = Some(decibels);
                backcord_core::noise::set_sensitivity(decibels as f32);
                if done {
                    crate::layout::store(&root, "input_sensitivity", decibels);
                }
                return;
            }
            Event::FindSensitivity(on) => {
                voice.automatic_sensitivity = Some(on);
                backcord_core::noise::set_automatic_sensitivity(on);
                crate::layout::store(&root, "automatic_sensitivity", on);
            }
            Event::Profile(index) => {
                let profile = InputProfile::ALL[index.min(InputProfile::ALL.len() - 1)];
                voice.choose_profile(profile);
                backcord_core::noise::set(voice.noise_suppression);
                backcord_core::noise::set_strength(voice.noise_strength);
                backcord_core::noise::set_echo(voice.echo_reduction.unwrap_or(2));
                backcord_core::studio::set(voice.studio_voice);
                voice.tell_wide();
                crate::layout::store(&root, "noise_suppression", voice.noise_suppression);
                crate::layout::store(&root, "noise_strength", voice.noise_strength);
                crate::layout::store(&root, "echo_reduction", voice.echo_reduction);
                crate::layout::store(&root, "studio_voice", voice.studio_voice);
                crate::layout::store(&root, "input_custom", voice.input_custom);
                crate::layout::store(&root, "custom_input", voice.custom_input);
                cx.request(Request::Changed(Shown::Noise));
            }
            Event::NoisePerMicrophone(on) => {
                voice.noise_per_microphone = on;
                crate::layout::store(&root, "noise_per_microphone", on);
                // Off, what was kept of the others waits for the next time.
                if on {
                    voice.own_noise(&cx.client.app.state.voice);
                    crate::layout::store(&root, "microphone_noise", &voice.microphone_noise);
                }
            }
            Event::Attenuation(value, done) => {
                let percent = value.min(100) as u8;
                voice.attenuation = (percent > 0).then_some(percent);
                voice.attenuate();
                if done {
                    crate::layout::store(&root, "attenuation", voice.attenuation);
                }
                return;
            }
            Event::StreamAttenuation(value, done) => {
                let percent = value.min(100) as u8;
                voice.stream_attenuation = (percent > 0).then_some(percent);
                voice.attenuate();
                if done {
                    crate::layout::store(&root, "stream_attenuation", voice.stream_attenuation);
                }
                return;
            }
            Event::AttenuateMine(on) => {
                voice.attenuate_speaking = on;
                voice.attenuate();
                crate::layout::store(&root, "attenuate_speaking", on);
            }
            Event::AttenuateOthers(on) => {
                voice.attenuate_others = Some(on);
                voice.attenuate();
                crate::layout::store(&root, "attenuate_others", on);
            }
            Event::AttenuationApps => {
                self.voice.attenuated = match self.voice.attenuated {
                    Some(_) => None,
                    None => Some(Vec::new()),
                };
            }
            Event::AttenuationAppsFound(apps) => {
                // The list closed meanwhile stays closed.
                if let Some(playing) = &mut self.voice.attenuated {
                    *playing = apps;
                }
            }
            Event::AttenuateApp(app, on) => {
                voice
                    .attenuation_spares
                    .retain(|spared| !spared.eq_ignore_ascii_case(&app));
                if !on {
                    voice.attenuation_spares.push(app);
                }
                voice.attenuate();
                crate::layout::store(&root, "attenuation_spares", &voice.attenuation_spares);
            }
            Event::VoiceLevel(on) => {
                voice.voice_level = on;
                backcord_core::volume::set_voice_level(on);
                crate::layout::store(&root, "voice_level", on);
            }
            Event::QualityOfService(on) => {
                voice.quality_of_service = on;
                backcord_core::voice::set_quality_of_service(on);
                crate::layout::store(&root, "quality_of_service", on);
            }
            Event::PersistentCodes(on) => {
                voice.persistent_codes = on;
                backcord_core::voice::set_persistent_codes(on);
                crate::layout::store(&root, "persistent_codes", on);
            }
            Event::AskReset(ask) => self.voice.resetting = ask,
            Event::Reset => {
                self.voice.resetting = false;
                super::backup::copies::before_reset(&root);
                voice.reset();
                voice.apply();
                for key in crate::layout::Voice::RESET {
                    crate::layout::forget(&root, key);
                }
                cx.request(Request::Changed(Shown::Noise));
                cx.request(Request::Changed(Shown::Keybinds));
                self.meter_gate(cx);
            }
            Event::TalkDelay(value, done) => {
                let delay = value.min(backcord_core::push_to_talk::MOST_RELEASE_DELAY);
                voice.push_to_talk_release_delay = Some(delay);
                backcord_core::push_to_talk::set_release_delay(delay);
                if done {
                    crate::layout::store(&root, "push_to_talk_release_delay", delay);
                }
                return;
            }
            Event::SoundboardVolume(value, done) => {
                if !done {
                    self.voice.soundboard = Some(value.min(100));
                    return;
                }
                // Where the drag or the keys left it; the core puts it on
                // the slider's curve.
                let value = self.voice.soundboard.take().unwrap_or(value).min(100);
                cx.dispatch(Action::SoundboardVolume(value as f32));
            }
            Event::SoundboardSpeaker(index) => {
                self.open = None;
                let state = &mut cx.client.app.state.voice;
                // The first row is the call's speakers.
                let chosen = match index.checked_sub(1) {
                    None => None,
                    Some(at) => match state.speakers.get(at) {
                        Some(device) => Some(device.id.clone()),
                        // The one chosen that isn't connected stays.
                        None => return,
                    },
                };
                state.soundboard_speaker.clone_from(&chosen);
                cx.dispatch(Action::Voice(Command::SoundboardSpeaker(chosen)));
            }
            Event::EntranceServer(index) => {
                self.voice.entrance_server = index;
                self.open = None;
                return;
            }
            Event::EntranceScrolled(top) => {
                self.voice.entrance_scroll = top;
                return;
            }
            Event::Entrance(sound) => {
                // The server shown: clamped as the view clamps it, after a
                // server left shortened the list.
                let servers = entrance_servers(cx.state());
                let chosen = self
                    .voice
                    .entrance_server
                    .min(servers.len().saturating_sub(1));
                let server = servers.get(chosen).cloned().flatten();
                self.open = None;
                cx.dispatch(Action::SetJoinSound { server, sound });
            }
        }
        cx.touch();
    }

    /// Starts trying the camera chosen; its preview says if it can't.
    fn test_camera(&mut self, cx: &Cx<'_>) {
        let camera = cx.state().voice.camera.clone();
        // In the window's pixels.
        let scale = cx.scale;
        let feed = Feed::new();
        feed.show_at(Some((
            (PREVIEW.0 as f32 * scale).round() as u32,
            (PREVIEW.1 as f32 * scale).round() as u32,
        )));
        self.voice.tries += 1;
        let camera = backcord_core::camera::Preview::open(camera, Box::new(feed.sink()));
        self.voice.camera = Some((camera, feed));
    }
}

impl<'a> Page<'a> {
    pub(super) fn voice_page(self) -> Element<'a, Message> {
        let settings = self.s;
        let theme = self.cx.look.theme;
        let state = &self.cx.state.voice;
        let voice = &self.cx.layout.voice;
        let open = settings.open;
        let linked = self.linked();
        // Laid out for the search, only as it's asked: with the mode on, what
        // it alone shows would pass for what the page always has.
        let advanced = if form::is_listing() {
            form::listing_all()
        } else {
            self.cx.layout.prefs.voice_advanced()
        };
        let (microphones, microphone) =
            device_rows(&state.microphones, state.microphone.as_deref());
        let (speakers, speaker) = device_rows(&state.speakers, state.speaker.as_deref());
        let (cameras, camera) = device_rows(&state.cameras, state.camera.as_deref());
        let device = |drop: Drop, options: Vec<String>, current: Option<usize>| {
            form::dropdown(
                options,
                current,
                open == Some(drop),
                Message::Settings(SettingsEvent::Drop(drop)),
                move |index| voice_message(Event::Device(drop, index)),
            )
            .view(self.cx.look)
        };
        let mic_volume = u32::from(voice.microphone_volume.unwrap_or(100));
        let speaker_volume = u32::from(voice.speaker_volume.unwrap_or(100));
        let limit = voice
            .voice_limit
            .unwrap_or(0)
            .clamp(-(LIMIT_STEPS as i8), 0);
        let limit_value = (i32::from(limit) + LIMIT_STEPS as i32) as u32;
        let limit_shown = if limit < 0 {
            format!("{limit} dB")
        } else {
            backcord_iced_kit::i18n::tr("Off").to_owned()
        };
        let compressor = if voice.voice_compressor {
            1 + usize::from(voice.voice_compressor_preset.unwrap_or(1)).min(2)
        } else {
            0
        };
        let high_pass = if voice.voice_high_pass {
            let hz = voice.voice_high_pass_cutoff.unwrap_or(100);
            1 + backcord_core::voice_filters::HIGH_PASS_CUTOFFS
                .iter()
                .position(|&cut| cut == hz)
                .unwrap_or(0)
        } else {
            0
        };
        let expander_value = gate_value(voice.voice_expander);
        let expander_shown = match voice.voice_expander {
            Some(db) => format!("{db} dB"),
            None => backcord_iced_kit::i18n::tr("Off").to_owned(),
        };
        let gate_value = gate_value(voice.voice_gate);
        let gate_shown = match voice.voice_gate {
            Some(db) => format!("{db} dB"),
            None => backcord_iced_kit::i18n::tr("Off").to_owned(),
        };
        // Beside the speakers, the microphone: its device and volume, how
        // it sends, and how Discord calls process it.
        let push = voice.input_mode == InputMode::PushToTalk;
        let microphone_group = form::group([
            form::heading(theme, backcord_iced_kit::i18n::tr("MICROPHONE")),
            device(Drop::Microphone, microphones, microphone),
            slider(
                backcord_iced_kit::i18n::tr("Microphone volume"),
                mic_volume,
                backcord_core::volume::MOST,
                |value| voice_message(Event::Volume(true, value, false)),
            )
            .on_release(voice_message(Event::Volume(true, mic_volume, true)))
            .typed(|value| voice_message(Event::Volume(true, value, true)))
            .resets(100)
            .view(theme),
        ]);
        let input_mode = form::group([
            form::heading(theme, backcord_iced_kit::i18n::tr("INPUT MODE")),
            choices(
                theme,
                &[
                    backcord_iced_kit::i18n::tr("Voice activity"),
                    backcord_iced_kit::i18n::tr("Push to talk"),
                ],
                usize::from(push),
                |index| voice_message(Event::InputMode(index)),
            ),
            form::note(
                theme,
                if push {
                    backcord_iced_kit::i18n::tr(
                        "BACKCORD sends your microphone only while you hold a key.",
                    )
                } else {
                    backcord_iced_kit::i18n::tr(
                        "BACKCORD sends your voice when it hears you speak.",
                    )
                },
            ),
        ]);
        let mut processing = if linked {
            self.discord_processing(advanced)
        } else {
            Vec::new()
        };
        // The speakers: their device and volume, then, in advanced mode,
        // what BACKCORD does to the others' voices.
        let mut speaker_side = vec![
            form::heading(theme, backcord_iced_kit::i18n::tr("SPEAKERS")),
            device(Drop::Speaker, speakers, speaker),
            slider(
                backcord_iced_kit::i18n::tr("Speaker volume"),
                speaker_volume,
                backcord_core::volume::MOST,
                |value| voice_message(Event::Volume(false, value, false)),
            )
            .on_release(voice_message(Event::Volume(false, speaker_volume, true)))
            .typed(|value| voice_message(Event::Volume(false, value, true)))
            .resets(100)
            .view(theme),
        ];
        if linked {
            speaker_side.push(
                switch(
                    backcord_iced_kit::i18n::tr("Even out people's volumes"),
                    voice.voice_level,
                    Some(voice_message(Event::VoiceLevel(!voice.voice_level))),
                )
                .description(backcord_iced_kit::i18n::tr(
                    "In Discord calls, quiet people slowly get louder and loud ones quieter, by up to 9 dB, on top of the volume you gave each.",
                ))
                .view(self.cx.look),
            );
        }
        if advanced {
            speaker_side.extend([
                slider(
                    backcord_iced_kit::i18n::tr("Voice limiter"),
                    limit_value,
                    LIMIT_STEPS,
                    |value| voice_message(Event::VoiceLimit(value, false)),
                )
                .step(1)
                .mark(false)
                .shown(limit_shown)
                .on_release(voice_message(Event::VoiceLimit(limit_value, true)))
                .view(theme),
                form::note(
                    theme,
                    backcord_iced_kit::i18n::tr(
                        "Holds each person's voice under this level, so nobody plays louder however loud they send. Streams, the soundboard and other sounds aren't limited.",
                    ),
                ),
                column![
                    form::heading(theme, backcord_iced_kit::i18n::tr("HIGH-PASS FILTER")),
                    choices(
                        theme,
                        &[
                            backcord_iced_kit::i18n::tr("Off"),
                            "100 Hz",
                            "150 Hz",
                            "200 Hz",
                            "300 Hz",
                        ],
                        high_pass,
                        |index| voice_message(Event::VoiceHighPassCut(index)),
                    ),
                    form::note(
                        theme,
                        backcord_iced_kit::i18n::tr(
                            "Takes what's under the frequency out of the others' voices: 100 Hz rumble and hum, 150 Hz also the pops and boom of a close microphone, 200 Hz a thinner voice, like a radio, 300 Hz the most, twice as steep.",
                        ),
                    ),
                ]
                .spacing(8)
                .into(),
                slider(
                    backcord_iced_kit::i18n::tr("Voice expander"),
                    expander_value,
                    GATE_STEPS,
                    |value| voice_message(Event::VoiceExpander(value, false)),
                )
                .step(1)
                .mark(false)
                .shown(expander_shown)
                .on_release(voice_message(Event::VoiceExpander(expander_value, true)))
                .view(theme),
                form::note(
                    theme,
                    backcord_iced_kit::i18n::tr(
                        "Before the gate, turns each person's voice down gradually under this level, 1:3 and at most 20 dB, so the gate's cut isn't heard. No latency.",
                    ),
                ),
                slider(
                    backcord_iced_kit::i18n::tr("Voice gate"),
                    gate_value,
                    GATE_STEPS,
                    |value| voice_message(Event::VoiceGate(value, false)),
                )
                .step(1)
                .mark(false)
                .shown(gate_shown)
                .on_release(voice_message(Event::VoiceGate(gate_value, true)))
                .view(theme),
                form::note(
                    theme,
                    backcord_iced_kit::i18n::tr(
                        "Silences each person's voice while it stays under this level, so the noise in their pauses doesn't play.",
                    ),
                ),
                column![
                    form::heading(theme, backcord_iced_kit::i18n::tr("VOICE COMPRESSOR")),
                    choices(
                        theme,
                        &[
                            backcord_iced_kit::i18n::tr("Off"),
                            backcord_iced_kit::i18n::tr("Light"),
                            backcord_iced_kit::i18n::tr("Medium"),
                            backcord_iced_kit::i18n::tr("Strong"),
                        ],
                        compressor,
                        |index| voice_message(Event::VoiceCompressorPreset(index)),
                    ),
                    form::note(
                        theme,
                        backcord_iced_kit::i18n::tr(
                            "Evens out each person's voice, so loud and quiet people sound closer. Light (2:1) only smooths the peaks; Medium (4:1) brings voices close; Strong (8:1) makes everyone sound about as loud.",
                        ),
                    ),
                ]
                .spacing(8)
                .into(),
                switch(
                    backcord_iced_kit::i18n::tr("De-esser"),
                    voice.voice_deesser,
                    Some(voice_message(Event::VoiceDeEsser(!voice.voice_deesser))),
                )
                .description(backcord_iced_kit::i18n::tr(
                    "After the compressor, softens the harsh \"s\" and \"sh\" in each person's voice: BACKQUALIZER's de-esser, 5 to 20 kHz, at most 7 dB, whatever their volume.",
                ))
                .view(self.cx.look),
                column![
                    form::heading(
                        theme,
                        backcord_iced_kit::i18n::tr("NOISE REDUCTION FOR OTHERS"),
                    ),
                    choices(
                        theme,
                        &[
                            backcord_iced_kit::i18n::tr("Off"),
                            backcord_iced_kit::i18n::tr("Low latency"),
                            backcord_iced_kit::i18n::tr("High quality"),
                        ],
                        match (voice.voice_denoise, voice.voice_denoise_low_latency) {
                            (false, _) => 0,
                            (true, true) => 1,
                            (true, false) => 2,
                        },
                        |index| voice_message(Event::VoiceDenoise(index)),
                    ),
                    form::note(
                        theme,
                        backcord_iced_kit::i18n::tr(
                            "First of all, takes the noise out of each person's voice, gently, so their words stay clear; who sends stereo stays in stereo. Low latency (RNNoise) adds 10 ms and uses little; High quality (DeepFilterNet) adds 30 ms and takes out more. It rests while someone isn't speaking.",
                        ),
                    ),
                ]
                .spacing(8)
                .into(),
                form::note(
                    theme,
                    backcord_iced_kit::i18n::tr(
                        "Bots aren't touched by any of these. Right-click someone in a call to bypass all but the limiter for them.",
                    ),
                ),
            ]);
        }
        let mut parts = vec![
            form::title(theme, backcord_iced_kit::i18n::tr("Voice & Video")),
            switch(
                backcord_iced_kit::i18n::tr("Advanced mode"),
                advanced,
                Some(voice_message(Event::Advanced(!advanced))),
            )
            .description(backcord_iced_kit::i18n::tr(
                "Off, the page is simplified: it shows only the voice settings Discord has. On, it also shows BACKCORD's own audio extras. Hiding them doesn't turn them off: they keep working as set.",
            ))
            .view(self.cx.look),
        ];
        // Advanced, the microphone's column holds how it sends and how it's
        // processed. Simplified, as in Discord, the test comes right under
        // the two volumes, and the rest follows it.
        let mut after_test = Vec::new();
        if advanced {
            let mut microphone_side = vec![microphone_group, input_mode];
            microphone_side.append(&mut processing);
            let (left, right) = (form::page(microphone_side), form::group(speaker_side));
            // The two columns' rows of choices need the page's whole width:
            // in a smaller window, or a zoomed one, one goes under the other.
            parts.push(if super::narrow(self.cx.look.window) {
                form::page([left, right])
            } else {
                form::halves(left, right)
            });
        } else {
            parts.push(form::halves(microphone_group, form::group(speaker_side)));
            after_test.push(input_mode);
        }
        if state.microphones.is_empty() && state.speakers.is_empty() {
            parts.push(form::note(
                theme,
                backcord_iced_kit::i18n::tr("No audio devices found. Connect one, then refresh."),
            ));
        }
        // Beside the devices it lists again, rather than at the page's end.
        parts.push(form::buttons([action(
            theme,
            backcord_iced_kit::i18n::tr("Refresh devices"),
            Kind::Ghost,
            Some(voice_message(Event::Refresh)),
        )
        .small()
        .icon(
            self.cx
                .look
                .icon(Icon::Refresh, 16, crate::theme::rgb(theme.secondary)),
        )
        .into()]));
        if advanced {
            parts.push(self.device_order());
        }
        if backcord_core::discord_audio::AVAILABLE {
            parts.push(self.mic_test());
            if advanced {
                parts.push(self.hear_difference());
                if linked {
                    parts.push(
                        switch(
                            backcord_iced_kit::i18n::tr("Tell me when my voice distorts"),
                            voice.clip_hint,
                            Some(voice_message(Event::ClipHint(!voice.clip_hint))),
                        )
                        .description(backcord_iced_kit::i18n::tr(
                            "In a Discord call, a note by the call's controls says when your microphone keeps coming through too loud. Never a sound, and you can put it away.",
                        ))
                        .view(self.cx.look),
                    );
                }
            }
        }
        // Under the test: push to talk's keys or the sensitivity, then the
        // soundboard.
        parts.append(&mut after_test);
        if push {
            parts.extend(self.push_to_talk());
        } else if linked {
            parts.push(self.sensitivity());
        }
        // Simplified, what processes the microphone comes after its test.
        parts.append(&mut processing);
        if linked {
            parts.push(self.attenuation());
            parts.push(self.soundboard());
        }
        let mut camera_group = vec![
            form::heading(theme, backcord_iced_kit::i18n::tr("CAMERA")),
            device(Drop::Camera, cameras, camera),
        ];
        if state.cameras.is_empty() {
            camera_group.push(form::note(
                theme,
                backcord_iced_kit::i18n::tr("No camera found. Connect one, then refresh."),
            ));
        }
        let always = voice.camera_preview.unwrap_or(true);
        camera_group.push(
            switch(
                backcord_iced_kit::i18n::tr("Always preview video"),
                always,
                Some(voice_message(Event::CameraPreview(!always))),
            )
            .description(backcord_iced_kit::i18n::tr(
                "Pops up preview modal every time you turn on video",
            ))
            .view(self.cx.look),
        );
        parts.push(form::halves(
            form::group(camera_group),
            form::group([
                form::heading(theme, backcord_iced_kit::i18n::tr("PREVIEW")),
                self.camera_preview(),
                form::buttons([action(
                    theme,
                    if settings.voice.filming() {
                        backcord_iced_kit::i18n::tr("Stop video")
                    } else {
                        backcord_iced_kit::i18n::tr("Test video")
                    },
                    Kind::Plain,
                    // One unplugged while it films can still be stopped.
                    (settings.voice.filming() || !state.cameras.is_empty())
                        .then(|| voice_message(Event::TestCamera)),
                )
                .small()
                .into()]),
            ]),
        ));
        // What Go Live shares with: the same choice as its gear's.
        let cursor = state.quality.cursor;
        parts.push(form::group([
            form::heading(theme, backcord_iced_kit::i18n::tr("SCREEN SHARE")),
            form::switch(
                backcord_iced_kit::i18n::tr("Show cursor"),
                cursor,
                Some(voice_message(Event::StreamCursor(!cursor))),
            )
            .description(if backcord_core::stream_worker::portal_picks() {
                backcord_iced_kit::i18n::tr(
                    "Your pointer shows in the screen or window you stream. A change while streaming applies the next time you go live.",
                )
            } else {
                backcord_iced_kit::i18n::tr(
                    "Your pointer shows in the screen or window you stream. A change while streaming applies at once.",
                )
            })
            .view(self.cx.look),
            // Discord's own, kept in the account's settings; Go Live's
            // "Hide stream preview" is the same choice.
            {
                let previews = !self.cx.state.stream_previews_hidden;
                form::switch(
                    backcord_iced_kit::i18n::tr("Show Stream Previews"),
                    previews,
                    Some(voice_message(Event::StreamPreviews(!previews))),
                )
                .description(backcord_iced_kit::i18n::tr(
                    "Allows others to see a preview of your stream before they join.",
                ))
                .view(self.cx.look)
            },
            {
                let on = self.cx.layout.voice.stream_limit_line;
                form::switch(
                    backcord_iced_kit::i18n::tr("Show what limits my stream"),
                    on,
                    Some(voice_message(Event::StreamLimit(!on))),
                )
                .description(backcord_iced_kit::i18n::tr(
                    "While you stream, your screen's tile says what holds its quality back: the processor, the graphics card, your connection or a viewer's device. Nothing shows while nothing does.",
                ))
                .view(self.cx.look)
            },
        ]));
        parts.push(self.call_connection());
        // Leaving a call nobody else is in, as Discord does with its
        // "by yourself in this call" message.
        let after = self.cx.layout.prefs.leave_alone_after;
        parts.push(form::group([
            form::heading(theme, backcord_iced_kit::i18n::tr("LEAVE WHEN ALONE")),
            crate::controls::choices_within(
                theme,
                &[
                    backcord_iced_kit::i18n::tr("Never"),
                    backcord_iced_kit::i18n::tr("After 1 minute"),
                    backcord_iced_kit::i18n::tr("After 5 minutes"),
                    backcord_iced_kit::i18n::tr("After 10 minutes"),
                    backcord_iced_kit::i18n::tr("After 30 minutes"),
                ],
                super::pages::LEAVE_ALONE
                    .iter()
                    .position(|&minutes| minutes == after)
                    .unwrap_or(0),
                520.0,
                |index| Message::Settings(SettingsEvent::Pref(super::pages::Pref::LeaveAlone(index))),
            ),
            form::note(
                theme,
                backcord_iced_kit::i18n::tr(
                    "After this long alone in a call, BACKCORD leaves it, saying so a minute before.",
                ),
            ),
        ]));
        parts.push(self.reset());
        // The microphone turns on as a call is joined, unless it was muted
        // beforehand, and Windows' own microphone effects run: neither is
        // a setting.
        if linked {
            parts.push(form::rule(theme));
            parts.push(self.entrance_sounds());
        }
        parts.extend(self.homed_plugins(crate::settings::Section::Voice));
        form::page(parts)
    }

    /// The camera's preview, 16:9 at the column's width: black in every
    /// theme, as a camera's picture.
    fn camera_preview(self) -> Element<'a, Message> {
        let settings = self.s;
        iced::widget::responsive(move |size| {
            let testing = settings.voice.filming();
            let frame = (testing && self.cx.video.has(CAMERA_TEST)).then(|| {
                Element::from(
                    Video::new(self.cx.video, CAMERA_TEST, Color::BLACK).scale(self.cx.scale),
                )
            });
            let grey = crate::tile::NOTE;
            let body = frame.unwrap_or_else(|| {
                let failed = settings
                    .voice
                    .camera
                    .as_ref()
                    .and_then(|(camera, _)| camera.failed());
                let note = if let Some(why) = failed {
                    why
                } else if testing {
                    backcord_iced_kit::i18n::tr("Starting your camera...")
                } else {
                    backcord_iced_kit::i18n::tr("Your camera is off.")
                };
                column![
                    self.cx.look.glyph(Icon::Video, 30, grey),
                    text(backcord_iced_kit::i18n::t(note))
                        .size(14)
                        .color(grey)
                        .center()
                ]
                .spacing(10)
                .padding(12)
                .align_x(Alignment::Center)
                .into()
            });
            container(body)
                .center_x(size.width)
                .height(size.width * 9.0 / 16.0)
                .align_y(Alignment::Center)
                .clip(true)
                .style(|_| crate::style::rounded(Color::BLACK, 8))
                .into()
        })
        .height(Length::Shrink)
        .into()
    }

    /// Attenuation, as Discord's: how far other applications, where the
    /// system lets them be turned down, and the streams watched go down
    /// while people talk, and whose talking does it.
    fn attenuation(self) -> Element<'a, Message> {
        let look = self.cx.look;
        let theme = look.theme;
        let voice = &self.cx.layout.voice;
        let apps = u32::from(voice.attenuation.unwrap_or(0));
        let streams = u32::from(voice.stream_attenuation.unwrap_or(0));
        let (mine, others) = (
            voice.attenuate_speaking,
            voice.attenuate_others.unwrap_or(true),
        );
        let mut parts = vec![form::heading(
            theme,
            backcord_iced_kit::i18n::tr("ATTENUATION"),
        )];
        if backcord_core::attenuation::APPS {
            parts.push(
                slider(
                    backcord_iced_kit::i18n::tr("Other applications"),
                    apps,
                    100,
                    |value| voice_message(Event::Attenuation(value, false)),
                )
                .on_release(voice_message(Event::Attenuation(apps, true)))
                .typed(|value| voice_message(Event::Attenuation(value, true)))
                .view(theme),
            );
        }
        parts.push(
            slider(
                backcord_iced_kit::i18n::tr("Streams you watch"),
                streams,
                100,
                |value| voice_message(Event::StreamAttenuation(value, false)),
            )
            .on_release(voice_message(Event::StreamAttenuation(streams, true)))
            .typed(|value| voice_message(Event::StreamAttenuation(value, true)))
            .view(theme),
        );
        parts.push(form::note(
            theme,
            backcord_iced_kit::i18n::tr(
                "How much quieter they get while people talk in a Discord call: 0% leaves them as they are, 100% silences them. They come back when the talking stops.",
            ),
        ));
        if backcord_core::attenuation::APPS && apps > 0 {
            parts.extend(self.attenuated_apps());
        }
        // Nothing goes down: whose talking does it is moot.
        if apps > 0 || streams > 0 {
            parts.push(
                switch(
                    backcord_iced_kit::i18n::tr("When others speak"),
                    others,
                    Some(voice_message(Event::AttenuateOthers(!others))),
                )
                .view(look),
            );
            parts.push(
                switch(
                    backcord_iced_kit::i18n::tr("When I speak"),
                    mine,
                    Some(voice_message(Event::AttenuateMine(!mine))),
                )
                .view(look),
            );
        }
        form::group(parts)
    }

    /// Which applications go down: a button, then a switch for each one
    /// playing or left alone before.
    fn attenuated_apps(self) -> Vec<Element<'a, Message>> {
        use backcord_iced_kit::i18n::tr;
        let look = self.cx.look;
        let spares = &self.cx.layout.voice.attenuation_spares;
        let playing = self.s.voice.attenuated.as_ref();
        let choose = action(
            look.theme,
            if playing.is_some() {
                tr("Hide applications")
            } else {
                tr("Choose applications")
            },
            Kind::Plain,
            Some(voice_message(Event::AttenuationApps)),
        )
        .small();
        let mut parts = vec![row![choose].into()];
        let Some(playing) = playing else {
            return parts;
        };
        let spared = |app: &str| spares.iter().any(|one| one.eq_ignore_ascii_case(app));
        let quiet = spares
            .iter()
            .filter(|app| !playing.iter().any(|one| one.eq_ignore_ascii_case(app)));
        for app in playing.iter().chain(quiet) {
            let down = !spared(app);
            parts.push(
                switch(
                    app.clone(),
                    down,
                    Some(voice_message(Event::AttenuateApp(app.clone(), !down))),
                )
                .view(look),
            );
        }
        parts.push(form::note(
            look.theme,
            tr("The applications playing now. Those turned off keep their volume while people talk."),
        ));
        parts
    }

    /// How calls connect: Discord's "Quality of Service", and end-to-end
    /// encryption's persistent verification codes.
    fn call_connection(self) -> Element<'a, Message> {
        use backcord_iced_kit::i18n::tr;
        let look = self.cx.look;
        let voice = &self.cx.layout.voice;
        let (marked, lasting) = (voice.quality_of_service, voice.persistent_codes);
        form::group([
            form::heading(look.theme, tr("CONNECTION")),
            switch(
                tr("Quality of Service"),
                marked,
                Some(voice_message(Event::QualityOfService(!marked))),
            )
            .description(tr(
                "Asks your router to send your voice ahead of other traffic, from your next call on. Some routers and providers handle this badly: turn it off if calls get worse.",
            ))
            .view(look),
            switch(
                tr("Persistent verification codes"),
                lasting,
                Some(voice_message(Event::PersistentCodes(!lasting))),
            )
            .description(tr(
                "Your end-to-end encryption codes stay the same from call to call, so people verify you once. They can also tell it's this device each time. Its key stays in your system's credential store.",
            ))
            .view(look),
        ])
    }

    /// Reset Voice Settings, which asks before it does.
    fn reset(self) -> Element<'a, Message> {
        let theme = self.cx.look.theme;
        if !self.s.voice.resetting {
            return form::buttons([action(
                theme,
                backcord_iced_kit::i18n::tr("Reset Voice Settings"),
                Kind::Ghost,
                Some(voice_message(Event::AskReset(true))),
            )
            .small()
            .into()]);
        }
        form::group([
            form::note(
                theme,
                backcord_iced_kit::i18n::tr(
                    "Put every voice setting on this page back as it was at first? Your devices, your keybinds and the volumes you chose for people stay.",
                ),
            ),
            form::buttons([
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Reset"),
                    Kind::Danger,
                    Some(voice_message(Event::Reset)),
                )
                .small()
                .into(),
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Cancel"),
                    Kind::Ghost,
                    Some(voice_message(Event::AskReset(false))),
                )
                .small()
                .into(),
            ]),
        ])
    }

    /// The soundboard's volume, for Discord calls.
    fn soundboard(self) -> Element<'a, Message> {
        let settings = self.s;
        let theme = self.cx.look.theme;
        let state = self.cx.state;
        let board = settings.voice.soundboard.unwrap_or_else(|| {
            backcord_core::volume::to_slider(state.soundboard_volume / 100.0)
                .round()
                .clamp(0.0, 100.0) as u32
        });
        let own = state.voice.soundboard_speaker.as_deref();
        let (mut rows, at) = device_rows(&state.voice.speakers, own);
        rows.insert(0, backcord_iced_kit::i18n::tr("Same as calls").to_owned());
        let chosen = Some(own.and(at).map_or(0, |at| at + 1));
        form::group([
            form::heading(theme, backcord_iced_kit::i18n::tr("SOUNDBOARD VOLUME")),
            slider(
                backcord_iced_kit::i18n::tr("Soundboard volume"),
                board,
                100,
                |value| voice_message(Event::SoundboardVolume(value, false)),
            )
            .mark(false)
            .on_release(voice_message(Event::SoundboardVolume(board, true)))
            .resets(100)
            .view(theme),
            form::note(
                theme,
                backcord_iced_kit::i18n::tr(
                    "How loud soundboard sounds play in Discord calls, yours and everyone else's. Discord keeps it for all your devices.",
                ),
            ),
            form::heading(theme, backcord_iced_kit::i18n::tr("SOUNDBOARD PLAYS ON")),
            form::dropdown(
                rows,
                chosen,
                settings.open == Some(Drop::SoundboardSpeaker),
                Message::Settings(SettingsEvent::Drop(Drop::SoundboardSpeaker)),
                |index| voice_message(Event::SoundboardSpeaker(index)),
            )
            .view(self.cx.look),
            form::note(
                theme,
                backcord_iced_kit::i18n::tr(
                    "Other speakers for soundboard sounds alone, such as your desk's while the call is in your headphones. If your microphone is near them, the others may hear the sounds again: echo reduction follows only the call's speakers. Speakers that aren't connected leave the sounds to the call's.",
                ),
            ),
        ])
    }

    /// How Discord calls process the microphone: studio mode, noise
    /// suppression and its strength, echo reduction, then where and how the
    /// others hear it. Out of `advanced` mode only what stands in for
    /// Discord's own shows, noise suppression (Krisp's) and echo reduction
    /// (echo cancellation); the rest is BACKCORD's own, hidden but working
    /// as set.
    fn discord_processing(self, advanced: bool) -> Vec<Element<'a, Message>> {
        let theme = self.cx.look.theme;
        let voice = &self.cx.layout.voice;
        let studio = voice.studio_voice;
        let profile = voice.input_profile();
        let mut parts = vec![form::group([
            form::heading(theme, backcord_iced_kit::i18n::tr("INPUT PROFILE")),
            choices(
                theme,
                &[
                    backcord_iced_kit::i18n::tr("Voice Isolation"),
                    backcord_iced_kit::i18n::tr("Studio"),
                    backcord_iced_kit::i18n::tr("Custom"),
                ],
                InputProfile::ALL
                    .iter()
                    .position(|one| *one == profile)
                    .unwrap_or(0),
                |index| voice_message(Event::Profile(index)),
            ),
            form::note(
                theme,
                match profile {
                    InputProfile::VoiceIsolation => backcord_iced_kit::i18n::tr(
                        "Just your beautiful voice: noise suppression and echo reduction take out the rest.",
                    ),
                    InputProfile::Studio => backcord_iced_kit::i18n::tr(
                        "Pure audio: your microphone goes out as it is, at the best quality, with no processing. For a good microphone in a quiet room, with headphones.",
                    ),
                    InputProfile::Custom => backcord_iced_kit::i18n::tr(
                        "Your own choice of noise suppression and echo reduction, kept for when you come back to it.",
                    ),
                },
            ),
        ])];
        let apart = voice.noise_per_microphone;
        if advanced {
            parts.push(
                switch(
                    backcord_iced_kit::i18n::tr("Each microphone keeps its own noise settings"),
                    apart,
                    Some(voice_message(Event::NoisePerMicrophone(!apart))),
                )
                .description(backcord_iced_kit::i18n::tr("Input profile, noise suppression, echo reduction and sensitivity come back as you last left them for the microphone in use, chosen by you or taken as it's plugged in."))
                .view(self.cx.look),
            );
        }
        let microphone = microphone_name(&self.cx.state.voice);
        if apart && !microphone.is_empty() {
            parts.push(form::note(
                theme,
                backcord_iced_kit::i18n::t(format!(
                    "The noise settings here are those of {microphone}."
                )),
            ));
        }
        if advanced {
            parts.push(
            switch(
                backcord_iced_kit::i18n::tr("Studio mode"),
                studio,
                Some(voice_message(Event::Studio(!studio))),
            )
            .description(backcord_iced_kit::i18n::tr("Sends your microphone in Discord calls at the best the codec offers: Opus at the bit rate below, fullband, tuned for music. Noise suppression and echo reduction below still apply as you choose them; with both off, your microphone goes out as it is."))
            .view(self.cx.look),
        );
            if studio {
                use backcord_core::studio::{DEFAULT_KBPS, MOST_KBPS};
                let kbps = u32::from(voice.studio_bitrate.unwrap_or(DEFAULT_KBPS));
                parts.push(form::group([
                    slider(
                        backcord_iced_kit::i18n::tr("Studio mode bit rate"),
                        kbps,
                        u32::from(MOST_KBPS),
                        |value| voice_message(Event::StudioBitrate(value, false)),
                    )
                    .step(1)
                    .mark(false)
                    .unit(" kbit/s")
                    .on_release(voice_message(Event::StudioBitrate(kbps, true)))
                    .typed(|value| voice_message(Event::StudioBitrate(value, true)))
                    .view(theme),
                    form::note(
                        theme,
                        backcord_iced_kit::i18n::tr(
                            "320 kbit/s unless you choose another, from 1 to 510, the most Discord takes. Lower uses less of your connection, higher sounds better. A call going on switches straight away.",
                        ),
                    ),
                ]));
            }
        }
        let noise = SUPPRESSORS
            .iter()
            .position(|kind| *kind == voice.noise_suppression)
            .unwrap_or(0);
        parts.push(form::group([
            form::heading(
                theme,
                backcord_iced_kit::i18n::tr("NOISE SUPPRESSION IN DISCORD CALLS"),
            ),
            choices(
                theme,
                &[
                    backcord_iced_kit::i18n::tr("DeepFilterNet"),
                    backcord_iced_kit::i18n::tr("RNNoise"),
                    backcord_iced_kit::i18n::tr("Off"),
                ],
                noise,
                |index| voice_message(Event::Noise(index)),
            ),
            form::note(
                theme,
                backcord_iced_kit::i18n::tr(
                    "DeepFilterNet also takes out typing and other sudden noise. RNNoise uses less processing. Off sends your microphone as it is, for a quiet room. A call going on switches straight away.",
                ),
            ),
        ]));
        if advanced && voice.noise_suppression != Suppressor::Off {
            let strength = STRENGTHS
                .iter()
                .position(|kind| *kind == voice.noise_strength)
                .unwrap_or(2);
            parts.push(form::group([
                form::heading(theme, backcord_iced_kit::i18n::tr("NOISE SUPPRESSION STRENGTH")),
                choices(theme, &[backcord_iced_kit::i18n::tr("Extreme"), backcord_iced_kit::i18n::tr("Full"), backcord_iced_kit::i18n::tr("Medium"), backcord_iced_kit::i18n::tr("Light")], strength, |index| {
                    voice_message(Event::Strength(index))
                }),
                form::note(
                    theme,
                    backcord_iced_kit::i18n::tr("Extreme goes further than Full for loud rooms: DeepFilterNet also turns down what it isn't sure is your voice, RNNoise turns down all it hears between your words. Your voice can sound a little thinner. Full takes out the most noise the network alone can, but can cut off giggles and breathy laughs. Medium and Light leave a little of the room's sound in, which can sound more natural, and let a little more noise through."),
                ),
            ]));
        }
        let echo = usize::from(voice.echo_reduction.unwrap_or(2).min(2));
        parts.push(form::group([
            form::heading(theme, backcord_iced_kit::i18n::tr("ECHO REDUCTION")),
            choices(
                theme,
                &[
                    backcord_iced_kit::i18n::tr("Off"),
                    backcord_iced_kit::i18n::tr("Normal"),
                    backcord_iced_kit::i18n::tr("Strong"),
                ],
                echo,
                |index| voice_message(Event::Echo(index)),
            ),
            form::note(
                theme,
                backcord_iced_kit::i18n::tr("Keeps what your speakers play from going back out through your microphone, so others don't hear themselves. Strong also turns your microphone down while only that echo reaches it; your own voice still goes through. With headphones you can turn it off. A call going on switches straight away."),
            ),
        ]));
        if !advanced {
            return parts;
        }
        // Under echo reduction: where the others hear you.
        let wide = voice.microphone_wide();
        parts.push(
            switch(
                backcord_iced_kit::i18n::tr("Stereo widener"),
                wide,
                Some(voice_message(Event::MicWide(!wide))),
            )
            .description(backcord_iced_kit::i18n::tr("Makes your microphone sound wide in the others' headphones, filling the space between their ears, whatever your microphone is. A call going on switches straight away."))
            .view(self.cx.look),
        );
        if wide {
            let (percent, value) = width_value(voice);
            parts.push(
                slider(
                    backcord_iced_kit::i18n::tr("Intensity"),
                    value,
                    WIDTH_STEPS,
                    |value| voice_message(Event::MicWidth(value, false)),
                )
                .step(1)
                .mark(false)
                .shown(format!("{percent}%"))
                .on_release(voice_message(Event::MicWidth(value, true)))
                .view(theme),
            );
        }
        let pan = voice.microphone_pan.unwrap_or(0);
        let pan_value = pan_value(pan);
        parts.push(form::group([
            slider(
                backcord_iced_kit::i18n::tr("Panning"),
                pan_value,
                PAN_MIDDLE * 2,
                |value| voice_message(Event::MicPan(value, false)),
            )
            .step(1)
            .mark(false)
            .shown(pan_shown(pan))
            .on_release(voice_message(Event::MicPan(pan_value, true)))
            .view(theme),
            form::note(
                theme,
                backcord_iced_kit::i18n::tr("Moves your voice between the others' ears: all the way left, they hear you in the left ear alone; in the middle, in both, as usual."),
            ),
        ]));
        let (bits, top, shown) = bits_slider(voice);
        parts.push(form::group([
            slider(
                backcord_iced_kit::i18n::tr("Bit depth"),
                bits,
                top,
                |value| voice_message(Event::MicBits(value, false)),
            )
            .step(1)
            .mark(false)
            .shown(shown)
            .on_release(voice_message(Event::MicBits(bits, true)))
            .view(theme),
            {
                let (rate, top, shown) = rate_slider(voice);
                slider(
                    backcord_iced_kit::i18n::tr("Sample rate"),
                    rate,
                    top,
                    |value| voice_message(Event::MicRate(value, false)),
                )
                .step(1)
                .mark(false)
                .shown(shown)
                .on_release(voice_message(Event::MicRate(rate, true)))
                .view(theme)
            },
            {
                let (pitch, top, shown) = pitch_slider(voice);
                slider(
                    backcord_iced_kit::i18n::tr("Voice pitch (semitones)"),
                    pitch,
                    top,
                    |value| voice_message(Event::MicPitch(value, false)),
                )
                .step(1)
                .mark(false)
                .shown(shown)
                .on_release(voice_message(Event::MicPitch(pitch, true)))
                .view(theme)
            },
            form::note(
                theme,
                backcord_iced_kit::i18n::tr("Rounds your voice to fewer bits, and samples it down, before it's sent: together, low, they give old games' voices. At 32 bit float and 48 kHz it goes out as it is."),
            ),
        ]));
        parts
    }

    /// Entrance sounds: the server to choose one for, its sound, Choose
    /// (which needs Nitro) and Remove.
    fn entrance_sounds(self) -> Element<'a, Message> {
        let settings = self.s;
        let theme = self.cx.look.theme;
        let state = self.cx.state;
        let servers = entrance_servers(self.cx.state);
        let chosen = settings.voice.entrance_server.min(servers.len() - 1);
        let server = servers[chosen].clone();
        let names: Vec<String> =
            std::iter::once(backcord_iced_kit::i18n::tr("All servers").to_owned())
                .chain(state.servers.iter().filter_map(|server| {
                    backcord_core::discord::parse_server(&server.id).map(|_| server.name.clone())
                }))
                .collect();
        let catalog = state.sound_catalog.as_ref();
        let sound = state
            .join_sounds
            .iter()
            .find(|join| join.server == server)
            .map(|join| {
                let named = catalog
                    .iter()
                    .flat_map(|groups| groups.iter())
                    .flat_map(|group| &group.sounds)
                    .find(|sound| sound.id == join.sound && sound.guild == join.guild);
                match (named, catalog) {
                    (Some(sound), _) => sound.name.clone(),
                    (None, None) => backcord_iced_kit::i18n::tr("Loading...").to_owned(),
                    (None, Some(_)) => {
                        backcord_iced_kit::i18n::tr("A sound that's gone").to_owned()
                    }
                }
            });
        let nitro = self.cx.app.discord_nitro();
        let open = settings.open;
        let mut line = vec![
            container(
                form::dropdown(
                    names,
                    Some(chosen),
                    open == Some(Drop::Entrance),
                    Message::Settings(SettingsEvent::Drop(Drop::Entrance)),
                    |index| voice_message(Event::EntranceServer(index)),
                )
                .view(self.cx.look),
            )
            .width(200)
            .into(),
            form::readout(
                theme,
                sound.clone().unwrap_or_default(),
                backcord_iced_kit::i18n::tr("None"),
                false,
            )
            .width(Length::Fill)
            .into(),
        ];
        // Choose opens the soundboard under it, a click on a sound
        // choosing it.
        let board = (nitro && open == Some(Drop::Start)).then(|| {
            let groups = catalog.map_or(&[][..], |groups| &groups[..]);
            use crate::call::popups::soundboard::{Board, matching, sound_board};
            let board = sound_board(
                self.cx,
                Board {
                    title: backcord_iced_kit::i18n::tr("Choose an entrance sound"),
                    groups: matching(groups, ""),
                    loading: catalog.is_none(),
                    note: None,
                    extras: false,
                    search: None,
                    corner: None,
                    scroll: settings.voice.entrance_scroll,
                    on_scroll: |top| voice_message(Event::EntranceScrolled(top)),
                },
                |sound| voice_message(Event::Entrance(Some(sound.id.clone()))),
            );
            container(board)
                .style(crate::controls::menu_panel(theme))
                .into()
        });
        let choose: Element<'a, Message> = crate::popover::Popover::new(
            action(
                theme,
                backcord_iced_kit::i18n::tr("Choose"),
                Kind::Plain,
                nitro.then(|| Message::Settings(SettingsEvent::Drop(Drop::Start))),
            ),
            board,
            crate::popover::Side::Below,
        )
        .width(crate::popover::Width::Own(
            crate::call::popups::SOUNDBOARD_WIDTH,
        ))
        .right()
        .gap(6.0)
        .outside(Message::Settings(SettingsEvent::Drop(Drop::Start)))
        .into();
        line.push(choose);
        if sound.is_some() {
            line.push(
                action(
                    theme,
                    backcord_iced_kit::i18n::tr("Remove"),
                    Kind::Ghost,
                    Some(voice_message(Event::Entrance(None))),
                )
                .into(),
            );
        }
        form::group([
            form::heading(theme, backcord_iced_kit::i18n::tr("ENTRANCE SOUNDS")),
            row(line).spacing(8).align_y(Alignment::Center).into(),
            form::note(
                theme,
                if nitro {
                    backcord_iced_kit::i18n::tr(
                        "Plays to everyone in a voice channel or DM call as you join it, outside stage channels. A server's own comes before the one for all servers.",
                    )
                } else {
                    backcord_iced_kit::i18n::tr(
                        "Entrance sounds play to everyone as you join a voice channel. They need Nitro.",
                    )
                },
            ),
        ])
    }

    /// Push to talk's key, with its recording, and its release delay.
    fn push_to_talk(self) -> Vec<Element<'a, Message>> {
        let settings = self.s;
        let theme = self.cx.look.theme;
        let voice = &self.cx.layout.voice;
        let recorded = settings.recorded(super::keybinds::Target::Talk);
        let recording = recorded.is_some();
        let key = voice
            .push_to_talk_key
            .as_ref()
            .map(|keys| super::keybinds::shown_keys(&keys.name()))
            .unwrap_or_default();
        let note = if recording {
            backcord_iced_kit::i18n::tr("Press the keys to hold while you talk, together. Escape stops without changing it.")
                .to_owned()
        } else if key.is_empty() {
            backcord_iced_kit::i18n::tr(
                "Push to talk is on, but no keybind is set, so your microphone sends nothing.",
            )
            .to_owned()
        } else {
            self.cx.keybinds.talk_note()
        };
        let empty = key.is_empty();
        let button =
            super::keybinds::record_button(theme, super::keybinds::Target::Talk, recording, empty);
        let delay = voice
            .push_to_talk_release_delay
            .unwrap_or(backcord_core::push_to_talk::DEFAULT_RELEASE_DELAY)
            .min(backcord_core::push_to_talk::MOST_RELEASE_DELAY);
        let shown = if delay >= 1000 {
            format!("{:.2} s", delay as f32 / 1000.0)
        } else {
            format!("{delay} ms")
        };
        let mut keybind = vec![
            form::heading(theme, backcord_iced_kit::i18n::tr("PUSH TO TALK KEYBIND")),
            form::buttons([form::capture(theme, key, recorded, 200.0), button]),
            form::note(theme, backcord_iced_kit::i18n::t(note)),
        ];
        if !recording
            && let Some(same) =
                super::keybinds::same_keys_note(self.cx.layout, super::keybinds::Target::Talk)
        {
            keybind.push(form::error(theme, same).into());
        }
        vec![
            form::group(keybind),
            form::group([
                form::heading(
                    theme,
                    backcord_iced_kit::i18n::tr("PUSH TO TALK RELEASE DELAY"),
                ),
                slider(
                    backcord_iced_kit::i18n::tr("Push to talk release delay"),
                    delay,
                    backcord_core::push_to_talk::MOST_RELEASE_DELAY,
                    |value| voice_message(Event::TalkDelay(value, false)),
                )
                .step(10)
                .mark(false)
                .shown(shown)
                .on_release(voice_message(Event::TalkDelay(delay, true)))
                .view(theme),
                form::note(
                    theme,
                    backcord_iced_kit::i18n::tr(
                        "How long your microphone keeps sending after you let go of the key, so the end of a word isn't cut off.",
                    ),
                ),
            ]),
        ]
    }

    /// The Discord gate's sensitivity, over the microphone's level as the
    /// gate hears it.
    fn sensitivity(self) -> Element<'a, Message> {
        let settings = self.s;
        let theme = self.cx.look.theme;
        let voice = &self.cx.layout.voice;
        let decibels = voice
            .input_sensitivity
            .unwrap_or(backcord_core::noise::DEFAULT_SENSITIVITY as i32)
            .clamp(-80, 0);
        // Studio mode keeps to the one set: music isn't the room's noise.
        let studio = voice.studio_voice;
        let finds = voice.finds_sensitivity() && !studio;
        // The gate's level and whether it sends, read as they're drawn: no
        // message, no view, and nothing else of the window drawn.
        let gate = heard(settings.voice.gate.as_ref());
        let inks = GateInks {
            live: theme.live,
            loud: theme.loud,
            danger: theme.danger,
            // As the mic test's notches: a field's ground can't be told from
            // the page's in a dark theme.
            field: theme.button_default,
        };
        let mark = theme.text;
        let level = {
            let gate = gate.clone();
            move |bounds: iced::Rectangle| {
                let gate = gate.upgrade();
                let level = gate.as_ref().map_or(-100.0, |gate| gate.level());
                let mut shapes = gate_level(bounds, level.max(-100.0), inks);
                // Where the sensitivity found stands, in the handle's place.
                if finds {
                    let found = gate.map(|gate| gate.sensitivity());
                    shapes.push(gate_mark(bounds, found, mark));
                }
                shapes
            }
        };
        let meter = heard_meter(METER_EVERY, false, level)
            .held(settings.voice.gate.is_none())
            .height(18);
        let sending = {
            let gate = gate.clone();
            move || gate.upgrade().is_some_and(|gate| gate.sending())
        };
        let (live, muted) = (theme.live, theme.muted);
        let sends = sending.clone();
        // Without a meter nothing changes them.
        let runs = settings.voice.gate.is_some();
        let sending_line = gate_words(runs, move || {
            if sends() {
                backcord_iced_kit::i18n::tr("Sending")
            } else {
                backcord_iced_kit::i18n::tr("Not sending")
            }
            .to_owned()
        })
        // The longer of the two, so the other lays nothing out.
        .room_for(backcord_iced_kit::i18n::tr("Not sending"))
        .size(14)
        .font(SEMIBOLD)
        .part_ink(move || if sending() { live } else { muted });
        let knob = theme.text;
        let track = iced::widget::slider(0..=80u32, (decibels + 80) as u32, |value| {
            voice_message(Event::Sensitivity(value, false))
        })
        .on_release(voice_message(Event::Sensitivity(
            (decibels + 80) as u32,
            true,
        )))
        .height(18)
        .style(move |_, _| iced::widget::slider::Style {
            rail: iced::widget::slider::Rail {
                backgrounds: (Color::TRANSPARENT.into(), Color::TRANSPARENT.into()),
                width: 8.0,
                border: iced::Border::default(),
            },
            handle: iced::widget::slider::Handle {
                shape: iced::widget::slider::HandleShape::Circle { radius: 7.0 },
                background: knob.into(),
                border_width: 0.0,
                border_color: Color::TRANSPARENT,
            },
        });
        let at = (decibels + 80).clamp(0, 80) as u32;
        let name = backcord_iced_kit::i18n::tr("Input sensitivity");
        let track = press(
            format!("{name}, {decibels} dB"),
            Role::Slider,
            theme.text,
            None,
        )
        .choices(
            (at > 0).then(|| voice_message(Event::Sensitivity(at - 1, false))),
            (at < 80).then(|| voice_message(Event::Sensitivity(at + 1, false))),
        )
        .releases(Some(voice_message(Event::Sensitivity(at, true))))
        .round(4.0, 2.0)
        .wrap(track);
        let note = if !backcord_core::discord_audio::AVAILABLE {
            backcord_iced_kit::i18n::tr(
                "Discord voice and its level aren't available on this system yet.",
            )
        } else if settings
            .voice
            .gate
            .as_ref()
            .is_some_and(|gate| gate.failed())
        {
            backcord_iced_kit::i18n::tr(
                "BACKCORD can't read this microphone. Check that it's connected, or choose another.",
            )
        } else if finds {
            backcord_iced_kit::i18n::tr(
                "BACKCORD listens to the noise in your room and moves the mark just over it: louder than that, your voice is sent. The bar is your microphone after noise suppression and at its volume, as BACKCORD hears it to decide.",
            )
        } else {
            backcord_iced_kit::i18n::tr(
                "BACKCORD sends your voice when it's louder than the handle, and other sounds when they're 18 dB louder still. The bar is your microphone after noise suppression and at its volume, as BACKCORD hears it to decide.",
            )
        };
        // The level the gate opens at: the one found as it moves, or the
        // one set.
        let shown: Element<'a, Message> = if finds {
            gate_words(runs, move || {
                let found = gate
                    .upgrade()
                    .map_or(backcord_core::noise::DEFAULT_SENSITIVITY, |gate| {
                        gate.sensitivity()
                    });
                format!("{found:.0} dB")
            })
            .figures()
            .size(14)
            .font(SEMIBOLD)
            .color(theme.text)
            .into()
        } else {
            text(format!("{decibels} dB"))
                .size(14)
                .font(SEMIBOLD)
                .color(theme.text)
                .into()
        };
        let bar: Element<'a, Message> = if finds {
            meter.into()
        } else {
            iced::widget::stack![meter, track].into()
        };
        form::group([
            form::heading(
                theme,
                backcord_iced_kit::i18n::tr("INPUT SENSITIVITY IN DISCORD CALLS"),
            ),
            switch(
                backcord_iced_kit::i18n::tr("Automatically determine input sensitivity"),
                finds,
                (!studio).then(|| voice_message(Event::FindSensitivity(!finds))),
            )
            .view(self.cx.look),
            column![
                row![
                    text(backcord_iced_kit::i18n::tr("Input sensitivity"))
                        .size(14)
                        .font(SEMIBOLD)
                        .color(theme.secondary)
                        .width(Length::Fill),
                    sending_line,
                    shown,
                ]
                .spacing(10),
                bar
            ]
            .spacing(6)
            .into(),
            form::note(theme, note),
        ])
    }
}

impl<'a> Page<'a> {
    /// What the mic test said of the voice it heard, with the button that
    /// puts it right.
    fn checked(self, check: backcord_core::discord_audio::Check) -> Vec<Element<'a, Message>> {
        use backcord_core::discord_audio::Check;
        use backcord_iced_kit::i18n::{t, tr};
        let now = u32::from(self.cx.layout.voice.microphone_volume.unwrap_or(100));
        let volume = |slider: u32| {
            (slider != now).then(|| {
                (
                    t(format!("Set the microphone's volume to {slider}%")),
                    Event::Volume(true, slider, true),
                )
            })
        };
        let (said, fix) = match check {
            Check::Good => (tr("Your voice comes through clearly."), None),
            Check::Loud { slider } => (tr("Your voice is too loud, and distorts."), volume(slider)),
            Check::Quiet { slider } => (
                tr("Your voice is quiet: others may struggle to hear you."),
                volume(slider),
            ),
            Check::Noisy => (
                tr("There's a lot of noise behind your voice."),
                Some((tr("Turn on noise suppression").to_owned(), Event::Noise(0))),
            ),
        };
        let mut parts = vec![form::note_in(said, self.cx.look.theme.text)];
        if let Some((label, event)) = fix {
            let button = action(
                self.cx.look.theme,
                label,
                Kind::Plain,
                Some(voice_message(event)),
            )
            .small();
            parts.push(row![button].into());
        }
        parts
    }

    /// Discord's mic test: its button, a meter of notches lit to the
    /// microphone's level while it plays back, and what it hears, read as
    /// it's drawn.
    fn mic_test(self) -> Element<'a, Message> {
        let settings = self.s;
        let theme = self.cx.look.theme;
        let testing = settings.voice.testing;
        let running = settings.voice.gate.as_ref().filter(|_| testing);
        let gate = heard(running);
        let (lit, unlit) = (theme.live, theme.button_default);
        let level = {
            let gate = gate.clone();
            move |bounds: iced::Rectangle| {
                let level = gate.upgrade().map_or(-100.0, |gate| gate.level());
                notches(bounds, level.max(-100.0), lit, unlit)
            }
        };
        // It plays back the voice heard now, the window in front or not.
        let meter = heard_meter(MIC_TEST_EVERY, true, level)
            .held(running.is_none())
            .height(24);
        let microphone = microphone_name(&self.cx.state.voice).to_owned();
        // Discord's captions, the failures first.
        let said = move || -> (std::borrow::Cow<'static, str>, &'static str, bool) {
            let tr = |english| backcord_iced_kit::i18n::tr(english).into();
            match gate.upgrade() {
                None => ("".into(), "", false),
                Some(gate) if gate.failed() => (
                    tr("BACKCORD can't read this microphone."),
                    backcord_iced_kit::i18n::tr("Check that it's connected, or choose another."),
                    true,
                ),
                Some(gate) if gate.playback_failed() => (
                    tr("BACKCORD can't play your voice back."),
                    backcord_iced_kit::i18n::tr("Check your speakers, or choose others."),
                    true,
                ),
                // Why, where BACKCORD can tell, as Discord's notices.
                Some(gate) => match gate.silence() {
                    Some(why) => {
                        let (said, advice) =
                            crate::call::microphone_notice::silence_words(why, &microphone);
                        (said, advice, true)
                    }
                    None => (tr("Playing back your beautiful voice"), "", false),
                },
            }
        };
        let said = Rc::new(said);
        let (words, advises) = (Rc::clone(&said), Rc::clone(&said));
        let words = move || words().0.into_owned();
        // With no test on there's nothing to say, nor to wait for.
        let caption = if running.is_some() {
            crate::widgets::part_text(METER_EVERY, words)
        } else {
            crate::widgets::told_text(words)
        };
        // Trouble reads in the text's colour, the playing back quieter.
        let (text_ink, quiet) = (theme.text, theme.muted);
        let caption = caption
            .size(12)
            .font(SEMIBOLD)
            .part_ink(move || if said().2 { text_ink } else { quiet });
        // It changes only with the caption, which has the window laid out.
        let advice = crate::widgets::told_text(move || advises().1.to_owned())
            .size(12)
            .color(quiet);
        // Discord's link under a notice of Windows' own mute.
        let windows_settings = (testing
            && matches!(
                settings.voice.silence,
                Some(
                    backcord_core::discord_audio::Silence::SystemMuted
                        | backcord_core::discord_audio::Silence::SystemZeroVolume
                )
            ))
        .then(|| {
            action(
                theme,
                backcord_iced_kit::i18n::tr("Visit Windows settings"),
                Kind::Ghost,
                Some(voice_message(Event::SoundSettings)),
            )
            .small()
        });
        let mut words = column![meter, caption, advice]
            .spacing(4)
            .width(Length::Fill);
        if let Some(link) = windows_settings {
            words = words.push(link);
        }
        let button = action(
            theme,
            if testing {
                backcord_iced_kit::i18n::tr("Stop testing")
            } else {
                backcord_iced_kit::i18n::tr("Let's check")
            },
            Kind::Primary,
            Some(voice_message(Event::MicTest)),
        )
        .small();
        let mut group = vec![
            form::heading(theme, backcord_iced_kit::i18n::tr("MIC TEST")),
            form::note(
                theme,
                backcord_iced_kit::i18n::tr(
                    "Having mic issues? Start a test and say something fun, and BACKCORD plays your voice back to you, with your noise suppression and volumes. Wear headphones, or it echoes.",
                ),
            ),
            row![button, words]
                .spacing(16)
                .width(Length::Fill)
                .align_y(Alignment::Start)
                .into(),
        ];
        if let Some(check) = settings.voice.checked.filter(|_| !testing) {
            group.extend(self.checked(check));
        }
        if !testing && self.cx.state.voice.active() {
            group.push(form::note(
                theme,
                backcord_iced_kit::i18n::tr(
                    "You'll be muted and deafened in your call while you test.",
                ),
            ));
        }
        form::group(group)
    }
}

/// The microphone chosen's name, as the mic test's notices say it: the
/// default's own; empty if it isn't listed.
pub(crate) fn microphone_name(voice: &backcord_core::voice::State) -> &str {
    let chosen = voice.microphone.as_deref();
    voice
        .microphones
        .iter()
        .find(|device| Some(device.id.as_str()) == chosen)
        .or_else(|| {
            chosen
                .is_none()
                .then(|| voice.microphones.first())
                .flatten()
        })
        .map_or("", |device| {
            device
                .name
                .strip_prefix("default: ")
                .unwrap_or(&device.name)
        })
}

/// The mic test's meter: notches across `bounds`, lit up to the
/// microphone's `level` (dB, -100 to 0), as Discord's.
fn notches(bounds: iced::Rectangle, level: f32, lit: Color, unlit: Color) -> Vec<Shape> {
    const WIDTH: f32 = 4.0;
    const GAP: f32 = 4.0;
    let count = ((bounds.width + GAP) / (WIDTH + GAP)).floor().max(1.0) as usize;
    let shown = ((level + 100.0) / 100.0).clamp(0.0, 1.0);
    let notch = |index: usize| {
        let on = (index as f32 + 0.5) / count as f32 <= shown;
        let quad = Quad {
            bounds: iced::Rectangle {
                x: bounds.x + index as f32 * (WIDTH + GAP),
                width: WIDTH,
                ..bounds
            },
            border: iced::border::rounded(2),
            ..Default::default()
        };
        let ink = if on { lit } else { unlit };
        Shape::Quad(quad, ink.into())
    };
    (0..count).map(notch).collect()
}

/// The gate's meter for what reads it as it's drawn: only while it runs, as
/// nothing drawn keeps the microphone open.
fn heard(gate: Option<&Rc<GateMeter>>) -> Weak<GateMeter> {
    gate.map_or_else(Weak::new, Rc::downgrade)
}

/// A meter of the `shapes` in its bounds, drawn again alone with every frame
/// of the screen, or each `every` with Reduce motion or, unless it's
/// `steady`, less in Game Mode.
fn heard_meter<'a>(
    every: std::time::Duration,
    steady: bool,
    shapes: impl Fn(iced::Rectangle) -> Vec<Shape> + 'static,
) -> crate::widgets::Gauge<'a> {
    use crate::widgets::{game_mode, motion::reduce_motion, paced, parts};
    let shapes = Rc::new(shapes);
    let meter = crate::widgets::part_gauge(every, move |bounds| -> parts::Paint {
        let shapes = Rc::clone(&shapes);
        Rc::new(move |now: std::time::Instant| {
            let wait = if steady { every } else { paced(every) };
            let timed = reduce_motion() || (!steady && game_mode());
            parts::Painted {
                shapes: shapes(bounds),
                due: Some(if timed { now + wait } else { now }),
            }
        })
    });
    if steady { meter.steady() } else { meter }
}

fn voice_message(event: Event) -> Message {
    Message::Settings(SettingsEvent::Voice(event))
}

/// The gate meter's colours: green up to -18 dB, orange to -6 dB, red
/// above, on the field's ground.
#[derive(Clone, Copy)]
struct GateInks {
    live: Color,
    loud: Color,
    danger: Color,
    field: Color,
}

/// The gate's `level` (dB, -80 to 0): an 8 px bar across the middle of
/// `bounds`, its ground and its three colours, those it doesn't reach clear.
fn gate_level(bounds: iced::Rectangle, level: f32, inks: GateInks) -> Vec<Shape> {
    let at = |decibels: f32| ((decibels + 80.0) / 80.0).clamp(0.0, 1.0);
    let (orange, red, shown) = (at(-18.0), at(-6.0), at(level));
    let bar = iced::Rectangle {
        y: bounds.y + (bounds.height - 8.0) / 2.0,
        height: 8.0,
        ..bounds
    };
    let fill = |from: f32, to: f32, color: Color| {
        let quad = Quad {
            bounds: iced::Rectangle {
                x: bar.x + from * bar.width,
                width: (to - from).max(0.0) * bar.width,
                ..bar
            },
            ..Default::default()
        };
        let ink = if to > from { color } else { Color::TRANSPARENT };
        Shape::Quad(quad, ink.into())
    };
    vec![
        fill(0.0, 1.0, inks.field),
        fill(0.0, shown.min(orange), inks.live),
        fill(orange, shown.min(red), inks.loud),
        fill(red, shown, inks.danger),
    ]
}

/// A line across `bounds` at `level` (dB, -80 to 0), where the gate's
/// slider would have its handle; clear with none.
fn gate_mark(bounds: iced::Rectangle, level: Option<f32>, ink: Color) -> Shape {
    const WIDTH: f32 = 3.0;
    let at = ((level.unwrap_or(-80.0) + 80.0) / 80.0).clamp(0.0, 1.0);
    let quad = Quad {
        bounds: iced::Rectangle {
            x: bounds.x + at * (bounds.width - WIDTH),
            width: WIDTH,
            ..bounds
        },
        border: iced::border::rounded(1.5),
        ..Default::default()
    };
    let ink = if level.is_some() {
        ink
    } else {
        Color::TRANSPARENT
    };
    Shape::Quad(quad, ink.into())
}

/// The servers an entrance sound can be chosen for: every server (none),
/// then each Discord server by its own id.
fn entrance_servers(state: &AppState) -> Vec<Option<String>> {
    std::iter::once(None)
        .chain(state.servers.iter().filter_map(|server| {
            backcord_core::discord::parse_server(&server.id).map(|guild| Some(guild.to_owned()))
        }))
        .collect()
}

/// The entrance sounds' pictures, while Choose's soundboard is open.
pub fn entrance_pictures(app: &App) -> Vec<String> {
    let open = app.win.settings.get().is_some_and(|settings| {
        settings.open == Some(Drop::Start) && settings.section() == crate::settings::Section::Voice
    });
    if !open {
        return Vec::new();
    }
    app.client
        .state()
        .sound_catalog
        .iter()
        .flat_map(|groups| groups.iter())
        .flat_map(|group| &group.sounds)
        .filter_map(|sound| sound.picture.clone())
        .collect()
}

/// The gate's slider's steps: off, then one per dB from -70 dB to -20.
const GATE_STEPS: u32 = 51;

/// The gate's level a slider's value stands for: none for off.
fn gate_db(value: u32) -> Option<i8> {
    let lowest = backcord_core::volume::VOICE_GATE_LOWEST as i32;
    (value > 0).then(|| (lowest + value.min(GATE_STEPS) as i32 - 1) as i8)
}

fn gate_value(db: Option<i8>) -> u32 {
    let lowest = backcord_core::volume::VOICE_GATE_LOWEST as i32;
    db.map_or(0, |db| {
        (i32::from(db) - lowest + 1).clamp(1, GATE_STEPS as i32) as u32
    })
}

/// The voice limiter's slider's steps: one per dB from -40 dB up to off.
const LIMIT_STEPS: u32 = 40;

/// The ceiling the voice limiter's slider stands for, in dBFS: 0 for off.
fn limit_db(value: u32) -> i8 {
    (value.min(LIMIT_STEPS) as i32 - LIMIT_STEPS as i32) as i8
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use iced::{Background, Size, window::RedrawRequest};

    use super::*;
    use crate::widgets::parts::rehearsal::Rehearsal;

    /// The gate's meter and the mic test's go with nothing else of the window
    /// drawn, whichever colours they reach.
    #[test]
    fn the_microphones_meters_draw_only_themselves() {
        crate::tests::install_fonts();
        let inks = GateInks {
            live: Color::WHITE,
            loud: Color::WHITE,
            danger: Color::WHITE,
            field: Color::BLACK,
        };
        let lit = |shapes: &[Shape]| {
            let white = Background::Color(Color::WHITE);
            let on = |shape: &&Shape| matches!(shape, Shape::Quad(_, ink) if *ink == white);
            shapes.iter().filter(on).count()
        };
        for steady in [false, true] {
            let level = Rc::new(Cell::new(-100.0));
            let read = level.clone();
            let shapes = move |bounds: iced::Rectangle| {
                let level = read.get();
                if steady {
                    return notches(bounds, level, Color::WHITE, Color::BLACK);
                }
                let mut shapes = gate_level(bounds, level, inks);
                let found = (level > -50.0).then_some(-40.0);
                shapes.push(gate_mark(bounds, found, Color::WHITE));
                shapes
            };
            let meter: Element<'static, Message> =
                heard_meter(METER_EVERY, steady, shapes).height(18).into();
            let mut window = Rehearsal::default();
            let drawn = window.draws(meter, Size::new(200.0, 18.0), None);
            assert_eq!(drawn.whole, RedrawRequest::Wait, "never the whole window");
            let (new, next) = window.frame(drawn.now).expect("no whole frame");
            assert!(new.is_empty() && next.is_some(), "as it was");
            level.set(-3.0);
            let (new, _) = window.frame(drawn.now).expect("no whole frame");
            assert_eq!(new.len(), 1);
            // The three colours and the mark, or nearly all the notches.
            assert_eq!(lit(&new[0]), if steady { 24 } else { 4 });
            level.set(-32.0);
            let (new, _) = window.frame(drawn.now).expect("no whole frame");
            assert_eq!(lit(&new[0]), if steady { 17 } else { 2 });
        }
    }

    /// A meter reads the microphone, and doesn't keep it open.
    #[test]
    fn what_is_drawn_reads_no_meter_that_is_gone() {
        assert!(heard(None).upgrade().is_none());
    }
}
