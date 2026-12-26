//! How loud each person sounds in calls, and their stream's sound, as the
//! gain they play at: 1.0 as they come, 0.0 silent, up to [`MAX`]. People are
//! named as their network does, by Discord user id or Matrix user id. The UI
//! remembers the choices and sets them here; the calls' audio reads them as
//! it plays. Its sliders show them on Discord's scale; see [`from_slider`].
//! The microphone's volume and the speakers' apply to every call on top:
//! everyone plays at their own volume times the speakers'. Muting someone's
//! soundboard here silences the sounds they play, not their voice.

use std::{
    collections::{HashMap, HashSet},
    sync::{
        LazyLock, RwLock,
        atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering},
    },
};

use tokio::sync::watch;

/// Four times as loud: past Discord's 200%, a person's volume and the
/// microphone's go to 400%.
pub const MAX: f32 = 4.0;

/// The most a person's or the microphone's slider goes to.
pub const MOST: u32 = 400;

/// The gain at 200, about twice as loud.
fn at_200() -> f32 {
    10f32.powf(6.0 / 20.0)
}

/// The gain of a slider at `value`, from 0 to [`MOST`], as Discord's volume
/// sliders map it up to 200: below 100 on a power curve, `(value / 100)^2.8`,
/// so 50 is about -17 dB; from 100 to 200, 6 dB more for each 100, so 200 is
/// about twice as loud. A linear slider made everything loud: 40 on
/// Discord's is 0.077, not 0.4. Past 200, as far as Discord's sliders don't
/// go, the gain grows with the value, so 400 is about four times as loud.
pub fn from_slider(value: f32) -> f32 {
    let share = value.max(0.0) / 100.0;
    if share < 1.0 {
        share.powf(2.8)
    } else if share <= 2.0 {
        10f32.powf((share - 1.0) * 6.0 / 20.0)
    } else {
        at_200() * share / 2.0
    }
}

/// The slider value that plays at `gain`; see [`from_slider`].
pub fn to_slider(gain: f32) -> f32 {
    if gain <= 0.0 {
        0.0
    } else if gain < 1.0 {
        gain.powf(1.0 / 2.8) * 100.0
    } else if gain <= at_200() {
        (20.0 * gain.log10() / 6.0 + 1.0) * 100.0
    } else {
        gain / at_200() * 200.0
    }
}

/// A person's voice, or their stream's sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Voice,
    Stream,
}

impl Kind {
    /// The gain unless one is chosen: voices as they come, and a stream's
    /// sound at Discord's default of 0.18, about 54 on the slider, since
    /// it's played as loud as the streamer's computer makes it.
    pub fn default_gain(self) -> f32 {
        match self {
            Kind::Voice => 1.0,
            Kind::Stream => 0.18,
        }
    }
}

/// The volumes chosen, voices' then streams', by person; looked up by
/// borrowed id, as the calls' audio does for every frame.
static VOLUMES: LazyLock<[RwLock<HashMap<String, f32>>; 2]> = LazyLock::new(Default::default);
/// Those muted for this account alone, as Discord's local mute does.
static MUTED: LazyLock<RwLock<HashSet<String>>> = LazyLock::new(RwLock::default);
/// Those whose streams' sound this account doesn't hear.
static STREAM_MUTED: LazyLock<RwLock<HashSet<String>>> = LazyLock::new(RwLock::default);
/// Those whose soundboard sounds this account doesn't hear.
static SOUNDBOARD_MUTED: LazyLock<RwLock<HashSet<String>>> = LazyLock::new(RwLock::default);
/// Each person's voice's pitch, in semitones, where it isn't 0.
static PITCHES: LazyLock<RwLock<HashMap<String, f32>>> = LazyLock::new(RwLock::default);
static CHANGED: LazyLock<watch::Sender<u64>> = LazyLock::new(|| watch::channel(0).0);

/// The voice limiter's ceiling, in dBFS, as f32 bits; 0 dB is off.
static VOICE_LIMIT: AtomicU32 = AtomicU32::new(0f32.to_bits());

/// The lowest ceiling the voice limiter takes, in dBFS.
pub const VOICE_LIMIT_LOWEST: f32 = -40.0;

/// The microphone's and the speakers' gains in every call, as f32 bits.
static MICROPHONE: AtomicU32 = AtomicU32::new(1f32.to_bits());
static SPEAKERS: AtomicU32 = AtomicU32::new(1f32.to_bits());

/// A Discord user id as the text these tables are keyed by, written on the
/// stack: the call's audio looks people up every 20 ms and allocates
/// nothing for it.
pub struct IdText {
    digits: [u8; 20],
    start: usize,
}

impl IdText {
    pub fn new(mut id: u64) -> Self {
        let mut digits = [b'0'; 20];
        let mut start = digits.len();
        loop {
            start -= 1;
            // A digit, 0 to 9, always fits in a byte.
            digits[start] = b'0' + (id % 10) as u8;
            id /= 10;
            if id == 0 {
                break;
            }
        }
        Self { digits, start }
    }
}

impl std::ops::Deref for IdText {
    type Target = str;

    fn deref(&self) -> &str {
        // Only ASCII digits were written.
        std::str::from_utf8(&self.digits[self.start..]).unwrap_or_default()
    }
}

fn volumes(kind: Kind) -> &'static RwLock<HashMap<String, f32>> {
    &VOLUMES[kind as usize]
}

/// Sets how loud `person` sounds; the default gain forgets the choice.
pub fn set(kind: Kind, person: &str, volume: f32) {
    // A damaged file could hold no number, which would silence the whole mix.
    let volume = if volume.is_nan() {
        kind.default_gain()
    } else {
        volume.clamp(0.0, MAX)
    };
    {
        let mut volumes = volumes(kind).write().unwrap();
        if (volume - kind.default_gain()).abs() < f32::EPSILON {
            volumes.remove(person);
        } else {
            volumes.insert(person.to_owned(), volume);
        }
    }
    CHANGED.send_modify(|changes| *changes += 1);
}

/// Raises or lowers `person`'s voice by `semitones` ([`crate::pitch`]);
/// 0 turns it off.
pub fn set_pitch(person: &str, semitones: f32) {
    let semitones = semitones.clamp(-crate::pitch::MOST, crate::pitch::MOST);
    let mut pitches = PITCHES.write().unwrap();
    if semitones.abs() < 0.01 {
        pitches.remove(person);
    } else {
        pitches.insert(person.to_owned(), semitones);
    }
}

/// `person`'s voice's pitch, in semitones; 0 for as it comes.
pub fn pitch(person: &str) -> f32 {
    PITCHES.read().unwrap().get(person).copied().unwrap_or(0.0)
}

/// Whether anyone's pitch is changed, which the call's audio looks at
/// before it looks anyone up.
pub fn any_pitch() -> bool {
    !PITCHES.read().unwrap().is_empty()
}

/// How loud `person` sounds, as chosen.
pub fn get(kind: Kind, person: &str) -> f32 {
    volumes(kind)
        .read()
        .unwrap()
        .get(person)
        .copied()
        .unwrap_or(kind.default_gain())
}

/// Mutes `person`'s voice for this account alone, keeping their volume
/// for when they're unmuted, or unmutes them.
pub fn mute(person: &str, muted: bool) {
    if put(&MUTED, person, muted) {
        CHANGED.send_modify(|changes| *changes += 1);
    }
}

/// Whether `person` is muted for this account alone.
pub fn muted(person: &str) -> bool {
    MUTED.read().unwrap().contains(person)
}

/// Mutes the soundboard sounds `person` plays, for this account alone, or
/// unmutes them; the sounds they play from then on.
pub fn mute_soundboard(person: &str, muted: bool) {
    put(&SOUNDBOARD_MUTED, person, muted);
}

/// Whether `person`'s soundboard sounds are muted for this account.
pub fn soundboard_muted(person: &str) -> bool {
    SOUNDBOARD_MUTED.read().unwrap().contains(person)
}

/// Mutes `person`'s stream's sound for this account, keeping its volume,
/// or unmutes it.
pub fn mute_stream(person: &str, muted: bool) {
    if put(&STREAM_MUTED, person, muted) {
        CHANGED.send_modify(|changes| *changes += 1);
    }
}

/// Whether `person`'s stream is muted for this account.
pub fn stream_muted(person: &str) -> bool {
    STREAM_MUTED.read().unwrap().contains(person)
}

/// How loud `person` plays: as chosen, times the speakers' volume, or
/// silent while muted here. Solo Audio silences the voices of those it
/// doesn't list, and Universal Volume plays every voice at its own volume
/// in place of each person's. Per-game settings make every voice louder or
/// quieter over that.
pub fn heard(kind: Kind, person: &str) -> f32 {
    if (kind == Kind::Voice && (muted(person) || solo_silences(person)))
        || (kind == Kind::Stream && stream_muted(person))
    {
        0.0
    } else {
        let chosen = match (kind, universal()) {
            (Kind::Voice, Some(universal)) => universal,
            _ => get(kind, person),
        };
        let game = match kind {
            Kind::Voice => game(),
            Kind::Stream => 1.0,
        };
        chosen * game * speakers()
    }
}

/// The gain of every voice while a game with a rule of its own runs, as f32
/// bits; 1 without one.
static GAME: crate::shared::Shared<u32> = crate::shared::Shared::<u32>::new(1f32.to_bits());

/// Per-game settings: every voice `gain` times as loud as chosen while the
/// game runs. No volume chosen changes.
pub fn set_game(gain: f32) {
    let bits = gain.clamp(0.0, MAX).to_bits();
    let changed = GAME.load() != bits;
    // Also as it is: a test's own from here on, whatever runs beside it.
    GAME.store(bits);
    if changed {
        CHANGED.send_modify(|changes| *changes += 1);
    }
}

/// How much louder or quieter the game running makes every voice.
pub fn game() -> f32 {
    f32::from_bits(GAME.load())
}

/// Solo Audio: the only people whose voices play, by id; none while it's off.
static SOLO: LazyLock<RwLock<HashSet<String>>> = LazyLock::new(RwLock::default);

/// Solo Audio: only `people`'s voices play; none plays everyone again.
pub fn set_solo(people: impl IntoIterator<Item = String>) {
    let people: HashSet<String> = people.into_iter().collect();
    let changed = {
        let mut solo = SOLO.write().unwrap();
        let changed = *solo != people;
        *solo = people;
        changed
    };
    if changed {
        CHANGED.send_modify(|changes| *changes += 1);
    }
}

/// Whether Solo Audio silences `person`'s voice: it lists others only.
pub fn solo_silences(person: &str) -> bool {
    let solo = SOLO.read().unwrap();
    !solo.is_empty() && !solo.contains(person)
}

/// Universal Volume's gain as f32 bits; a negative one is off.
static UNIVERSAL: AtomicU32 = AtomicU32::new((-1f32).to_bits());

/// Universal Volume: every voice in calls at `gain` in place of each
/// person's own volume, whoever comes in later too; none turns it off.
pub fn set_universal(gain: Option<f32>) {
    let bits = gain.map_or(-1.0, |gain| gain.clamp(0.0, MAX)).to_bits();
    if UNIVERSAL.swap(bits, Ordering::Relaxed) != bits {
        CHANGED.send_modify(|changes| *changes += 1);
    }
}

/// Universal Volume's gain, while it's on.
pub fn universal() -> Option<f32> {
    let gain = f32::from_bits(UNIVERSAL.load(Ordering::Relaxed));
    (gain >= 0.0).then_some(gain)
}

/// Force Mono: the call's sound plays the same in both ears.
static FORCE_MONO: AtomicBool = AtomicBool::new(false);

pub fn set_force_mono(on: bool) {
    FORCE_MONO.store(on, Ordering::Relaxed);
}

pub fn force_mono() -> bool {
    FORCE_MONO.load(Ordering::Relaxed)
}

/// Folds 20 ms of interleaved stereo to mono, the same in both ears.
pub fn fold_mono(frame: &mut [i16]) {
    for pair in frame.chunks_exact_mut(2) {
        let mono = ((i32::from(pair[0]) + i32::from(pair[1])) / 2) as i16;
        pair[0] = mono;
        pair[1] = mono;
    }
}

/// Stereo Guard: those who send stereo, panned or widened sound are
/// silenced here for a while.
static STEREO_GUARD: AtomicBool = AtomicBool::new(false);

pub fn set_stereo_guard(on: bool) {
    STEREO_GUARD.store(on, Ordering::Relaxed);
}

pub fn stereo_guard() -> bool {
    STEREO_GUARD.load(Ordering::Relaxed)
}

/// How far apart a voice's two channels are, in 20 ms of interleaved
/// stereo: the side's energy over the middle's, 0 for the mono a Discord
/// microphone sends, and growing as it's panned, widened or reverberated
/// apart. Quiet frames say 0.
pub fn stereo_spread(samples: &[i16]) -> f32 {
    let (mut mid, mut side) = (0f64, 0f64);
    for pair in samples.chunks_exact(2) {
        let (left, right) = (f64::from(pair[0]), f64::from(pair[1]));
        mid += ((left + right) / 2.0).powi(2);
        side += ((left - right) / 2.0).powi(2);
    }
    let frames = (samples.len() / 2).max(1) as f64;
    // Under about -50 dBFS it's silence, whatever its channels.
    if (mid + side) / frames < 100.0 * 100.0 {
        return 0.0;
    }
    (side / mid.max(1.0)) as f32
}

/// Over this, [`stereo_spread`] says the sound is stereo on purpose.
pub const STEREO_SPREAD: f32 = 0.1;

/// Sets how loud the microphone sends in every call, from 0.0 to [`MAX`].
pub fn set_microphone(gain: f32) {
    MICROPHONE.store(gain.clamp(0.0, MAX).to_bits(), Ordering::Relaxed);
}

/// How loud the microphone sends; 1.0, as it comes, unless set.
pub fn microphone() -> f32 {
    f32::from_bits(MICROPHONE.load(Ordering::Relaxed))
}

/// Sets how loud every call plays, from 0.0 to [`MAX`].
pub fn set_speakers(gain: f32) {
    let gain = gain.clamp(0.0, MAX).to_bits();
    if SPEAKERS.swap(gain, Ordering::Relaxed) != gain {
        CHANGED.send_modify(|changes| *changes += 1);
    }
}

/// How loud every call plays; 1.0 unless set.
pub fn speakers() -> f32 {
    f32::from_bits(SPEAKERS.load(Ordering::Relaxed))
}

/// Holds people's voices in calls under `db` dBFS, from
/// [`VOICE_LIMIT_LOWEST`] up; 0 or above turns the limiter off. See
/// [`crate::voice_limiter`].
pub fn set_voice_limit(db: f32) {
    let db = if db >= 0.0 {
        0.0
    } else {
        db.max(VOICE_LIMIT_LOWEST)
    };
    VOICE_LIMIT.store(db.to_bits(), Ordering::Relaxed);
}

/// The ceiling people's voices are held under, as a gain of full scale, or
/// none while the limiter is off.
pub fn voice_limit() -> Option<f32> {
    let db = f32::from_bits(VOICE_LIMIT.load(Ordering::Relaxed));
    (db < 0.0).then(|| 10f32.powf(db / 20.0))
}

/// Whether people's voices in calls go through the voice compressor; off
/// unless turned on. See [`crate::voice_compressor`].
static VOICE_COMPRESSOR: AtomicBool = AtomicBool::new(false);
/// Whether people's voices go through the de-esser, after the compressor;
/// off unless turned on. See [`crate::voice_deesser`].
static VOICE_DEESSER: AtomicBool = AtomicBool::new(false);
/// Whether people's voices go through noise reduction, before the limiter;
/// off unless turned on.
static VOICE_DENOISE: AtomicBool = AtomicBool::new(false);
/// Whether a call says when the microphone sent distorts; off unless turned
/// on.
static CLIP_HINT: AtomicBool = AtomicBool::new(false);
/// Whether that noise reduction is Low latency's RNNoise rather than High
/// quality's DeepFilterNet; High quality unless set.
static VOICE_DENOISE_LOW_LATENCY: AtomicBool = AtomicBool::new(false);
/// Whether people's voices go through the high-pass; off unless turned on.
/// See [`crate::voice_filters`].
static VOICE_HIGH_PASS: AtomicBool = AtomicBool::new(false);
/// The level under which the gate silences people's voices, in dBFS, as
/// f32 bits; 0 is off.
static VOICE_GATE: AtomicU32 = AtomicU32::new(0f32.to_bits());
/// The gate's lowest and highest levels, in dBFS.
pub const VOICE_GATE_LOWEST: f32 = -70.0;
pub const VOICE_GATE_HIGHEST: f32 = -20.0;
/// Those whose voices skip the high-pass, the gate and the compressor,
/// not the limiter.
static EFFECTS_BYPASSED: LazyLock<RwLock<HashSet<String>>> = LazyLock::new(RwLock::default);

/// The high-pass's cutoff, in Hz, as f32 bits.
static VOICE_HIGH_PASS_CUTOFF: AtomicU32 =
    AtomicU32::new(crate::voice_filters::HIGH_PASS.to_bits());

/// Where the high-pass on people's voices cuts, in Hz; 100 unless set.
pub fn set_voice_high_pass_cutoff(hz: f32) {
    let hz = if hz.is_finite() {
        hz.clamp(20.0, 400.0)
    } else {
        crate::voice_filters::HIGH_PASS
    };
    VOICE_HIGH_PASS_CUTOFF.store(hz.to_bits(), Ordering::Relaxed);
}

pub fn voice_high_pass_cutoff() -> f32 {
    f32::from_bits(VOICE_HIGH_PASS_CUTOFF.load(Ordering::Relaxed))
}

pub fn set_voice_high_pass(on: bool) {
    VOICE_HIGH_PASS.store(on, Ordering::Relaxed);
}

pub fn voice_high_pass() -> bool {
    VOICE_HIGH_PASS.load(Ordering::Relaxed)
}

/// Gates people's voices under `db` dBFS, from [`VOICE_GATE_LOWEST`] to
/// [`VOICE_GATE_HIGHEST`]; 0 or above turns the gate off.
pub fn set_voice_gate(db: f32) {
    let db = if db >= 0.0 {
        0.0
    } else {
        db.clamp(VOICE_GATE_LOWEST, VOICE_GATE_HIGHEST)
    };
    VOICE_GATE.store(db.to_bits(), Ordering::Relaxed);
}

/// The gate's level in dBFS, or none while it's off.
pub fn voice_gate() -> Option<f32> {
    let db = f32::from_bits(VOICE_GATE.load(Ordering::Relaxed));
    (db < 0.0).then_some(db)
}

/// The level under which the expander, before the gate, turns people's
/// voices down, in dBFS as f32 bits; 0 is off.
static VOICE_EXPANDER: AtomicU32 = AtomicU32::new(0f32.to_bits());

/// Expands people's voices under `db` dBFS, in the gate's range; 0 or
/// above turns the expander off.
pub fn set_voice_expander(db: f32) {
    let db = if db >= 0.0 {
        0.0
    } else {
        db.clamp(VOICE_GATE_LOWEST, VOICE_GATE_HIGHEST)
    };
    VOICE_EXPANDER.store(db.to_bits(), Ordering::Relaxed);
}

/// The expander's level in dBFS, or none while it's off.
pub fn voice_expander() -> Option<f32> {
    let db = f32::from_bits(VOICE_EXPANDER.load(Ordering::Relaxed));
    (db < 0.0).then_some(db)
}

/// Lets `person`'s voice skip the high-pass, the gate and the compressor,
/// or go through them again; the limiter holds it either way.
pub fn bypass_effects(person: &str, bypassed: bool) {
    put(&EFFECTS_BYPASSED, person, bypassed);
}

/// Puts `person` in `set`, or takes them out; whether that changed it.
fn put(set: &RwLock<HashSet<String>>, person: &str, inside: bool) -> bool {
    let mut set = set.write().unwrap();
    if inside {
        set.insert(person.to_owned())
    } else {
        set.remove(person)
    }
}

pub fn effects_bypassed(person: &str) -> bool {
    EFFECTS_BYPASSED.read().unwrap().contains(person)
}

/// Widens the microphone in Discord calls, so it fills the listeners'
/// ears; on unless turned off.
pub fn set_microphone_wide(on: bool) {
    #[cfg(feature = "discord")]
    backcord_discord::spatial::set_wide(on);
    let _ = on;
}

/// How wide the widener makes the microphone, 0 to 1.
pub fn set_microphone_width(width: f32) {
    #[cfg(feature = "discord")]
    backcord_discord::spatial::set_width(width);
    let _ = width;
}

/// The bit depth the microphone goes out at in Discord calls, 1 to 31, or
/// 32 for floats, as it is.
pub fn set_microphone_bits(bits: u32) {
    #[cfg(feature = "discord")]
    backcord_discord::spatial::set_bits(bits);
    let _ = bits;
}

/// The rate the microphone's sampled down to in Discord calls, in Hz;
/// 48 000 leaves it as it is.
pub fn set_microphone_sample_rate(rate: u32) {
    #[cfg(feature = "discord")]
    backcord_discord::spatial::set_sample_rate(rate);
    let _ = rate;
}

static MICROPHONE_PITCH: AtomicU32 = AtomicU32::new(0);

/// Raises or lowers the microphone in Discord calls, in semitones, as
/// someone's Pitch does to their voice; 0 leaves it as it is.
pub fn set_microphone_pitch(semitones: f32) {
    let semitones = if semitones.is_finite() {
        semitones.clamp(-crate::pitch::MOST, crate::pitch::MOST)
    } else {
        0.0
    };
    MICROPHONE_PITCH.store(semitones.to_bits(), Ordering::Relaxed);
}

pub fn microphone_pitch() -> f32 {
    f32::from_bits(MICROPHONE_PITCH.load(Ordering::Relaxed))
}

static STREAM_SOUND: AtomicBool = AtomicBool::new(true);

/// Shares the computer's sound with this account's stream, or the picture
/// alone; a stream going on starts or stops its sound at its next frame.
pub fn set_share_stream_sound(on: bool) {
    STREAM_SOUND.store(on, Ordering::Relaxed);
}

pub fn share_stream_sound() -> bool {
    STREAM_SOUND.load(Ordering::Relaxed)
}

/// The one application a shared screen's sound comes from, by program name;
/// every application's when `None`. A shared window's is its own all the same.
static STREAM_APP: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
/// Counts the choices of [`STREAM_APP`], so a stream going on hears anew.
static STREAM_APP_TURN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Shares only `app`'s sound with a shared screen, or every application's;
/// a stream going on changes at its next frame.
pub fn set_stream_app(app: Option<String>) {
    #[cfg(feature = "test-fixtures")]
    let _ = OWN_STREAM_APP.try_with(|own| *own.borrow_mut() = Some(app.clone()));
    *STREAM_APP
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = app;
    STREAM_APP_TURN.fetch_add(1, Ordering::Relaxed);
}

pub fn stream_app() -> Option<String> {
    #[cfg(feature = "test-fixtures")]
    if let Some(own) = OWN_STREAM_APP
        .try_with(|own| own.borrow().clone())
        .ok()
        .flatten()
    {
        return own;
    }
    STREAM_APP
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

#[cfg(feature = "test-fixtures")]
thread_local! {
    /// [`STREAM_APP`] as this thread set it, which it reads from then on,
    /// as a [`crate::shared::Shared`] is: the tests, side by side, don't
    /// choose each other's.
    static OWN_STREAM_APP: std::cell::RefCell<Option<Option<String>>> =
        const { std::cell::RefCell::new(None) };
}

pub fn stream_app_turn() -> u32 {
    STREAM_APP_TURN.load(Ordering::Relaxed)
}

/// Places the microphone in Discord calls between the listeners' ears,
/// from -1 (the left alone) to 1 (the right); 0, the middle, unless set.
pub fn set_microphone_pan(pan: f32) {
    #[cfg(feature = "discord")]
    backcord_discord::spatial::set_pan(pan);
    let _ = pan;
}

/// The compressor's preset, as [`crate::voice_compressor::Preset::ALL`]'s
/// index: Medium unless set.
static VOICE_COMPRESSOR_PRESET: AtomicU8 = AtomicU8::new(1);

pub fn set_voice_compressor_preset(preset: crate::voice_compressor::Preset) {
    let index = crate::voice_compressor::Preset::ALL
        .iter()
        .position(|kind| *kind == preset)
        .unwrap_or(1);
    VOICE_COMPRESSOR_PRESET.store(index as u8, Ordering::Relaxed);
}

pub fn voice_compressor_preset() -> crate::voice_compressor::Preset {
    let index = usize::from(VOICE_COMPRESSOR_PRESET.load(Ordering::Relaxed));
    crate::voice_compressor::Preset::ALL[index.min(2)]
}

/// Whether quiet people play louder in calls and loud ones quieter; off
/// unless turned on.
static VOICE_LEVEL: AtomicBool = AtomicBool::new(false);

pub fn set_voice_level(on: bool) {
    VOICE_LEVEL.store(on, Ordering::Relaxed);
}

pub fn voice_level() -> bool {
    VOICE_LEVEL.load(Ordering::Relaxed)
}

pub fn set_voice_compressor(on: bool) {
    VOICE_COMPRESSOR.store(on, Ordering::Relaxed);
}

pub fn voice_compressor() -> bool {
    VOICE_COMPRESSOR.load(Ordering::Relaxed)
}

pub fn set_voice_deesser(on: bool) {
    VOICE_DEESSER.store(on, Ordering::Relaxed);
}

pub fn voice_deesser() -> bool {
    VOICE_DEESSER.load(Ordering::Relaxed)
}

pub fn set_clip_hint(on: bool) {
    CLIP_HINT.store(on, Ordering::Relaxed);
}

pub fn clip_hint() -> bool {
    CLIP_HINT.load(Ordering::Relaxed)
}

pub fn set_voice_denoise(on: bool) {
    VOICE_DENOISE.store(on, Ordering::Relaxed);
}

pub fn voice_denoise() -> bool {
    VOICE_DENOISE.load(Ordering::Relaxed)
}

pub fn set_voice_denoise_low_latency(on: bool) {
    VOICE_DENOISE_LOW_LATENCY.store(on, Ordering::Relaxed);
}

pub fn voice_denoise_low_latency() -> bool {
    VOICE_DENOISE_LOW_LATENCY.load(Ordering::Relaxed)
}

/// Changes whenever a volume or a mute does.
pub fn changes() -> watch::Receiver<u64> {
    CHANGED.subscribe()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Held by the tests that set the speakers' volume or depend on it.
    static SPEAKERS_SET: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn id_text_writes_the_id_as_to_string_does() {
        for id in [0, 7, 10, 1_234_567_890_123_456_789, u64::MAX] {
            assert_eq!(&*IdText::new(id), id.to_string());
        }
    }

    #[test]
    fn remembers_each_persons_voice_and_stream() {
        let mut changes = changes();
        set(Kind::Voice, "volume-test-1", 0.5);
        set(Kind::Stream, "volume-test-1", 5.0);
        assert!(changes.has_changed().unwrap());
        changes.mark_unchanged();
        assert_eq!(get(Kind::Voice, "volume-test-1"), 0.5);
        assert_eq!(
            get(Kind::Stream, "volume-test-1"),
            MAX,
            "at most four times as loud"
        );
        assert_eq!(
            get(Kind::Voice, "volume-test-2"),
            1.0,
            "unchanged by default"
        );
        set(Kind::Voice, "volume-test-1", 1.0);
        assert_eq!(get(Kind::Voice, "volume-test-1"), 1.0);
        assert!(changes.has_changed().unwrap());
    }

    #[test]
    fn no_number_is_the_default_volume() {
        set(Kind::Voice, "volume-test-7", f32::NAN);
        assert_eq!(get(Kind::Voice, "volume-test-7"), 1.0);
        set(Kind::Voice, "volume-test-7", 0.0);
        assert_eq!(get(Kind::Voice, "volume-test-7"), 0.0);
        set(Kind::Voice, "volume-test-7", 1.0);
    }

    #[test]
    fn mono_folds_and_spread_tells_stereo_apart() {
        let mut frame = vec![1000i16, 3000, -2000, 0];
        fold_mono(&mut frame);
        assert_eq!(frame, vec![2000, 2000, -1000, -1000]);
        let mono: Vec<i16> = (0..1920)
            .map(|at| if at % 4 < 2 { 8000 } else { -8000 })
            .collect();
        assert_eq!(stereo_spread(&mono), 0.0, "the same in both ears");
        let panned: Vec<i16> = (0..1920)
            .map(|at| if at % 2 == 0 { 8000 } else { 0 })
            .collect();
        assert!(stereo_spread(&panned) > STEREO_SPREAD, "all on the left");
        assert_eq!(stereo_spread(&[3, -3, 2, 1]), 0.0, "too quiet to tell");
    }

    #[test]
    fn solo_and_universal_volume_change_who_is_heard() {
        let _speakers = SPEAKERS_SET.lock().unwrap();
        set_solo(["solo-test-1".to_owned()]);
        assert!(!solo_silences("solo-test-1"));
        assert!(solo_silences("solo-test-2"));
        assert_eq!(heard(Kind::Voice, "solo-test-2"), 0.0);
        set_solo([]);
        assert!(!solo_silences("solo-test-2"));
        set(Kind::Voice, "solo-test-3", 0.25);
        set_universal(Some(0.5));
        assert_eq!(heard(Kind::Voice, "solo-test-3"), 0.5 * speakers());
        set_universal(None);
        assert_eq!(heard(Kind::Voice, "solo-test-3"), 0.25 * speakers());
        set(Kind::Voice, "solo-test-3", 1.0);
    }

    #[test]
    fn a_games_loudness_goes_over_every_voice_and_changes_no_volume() {
        let _speakers = SPEAKERS_SET.lock().unwrap();
        set(Kind::Voice, "game-test-1", 0.5);
        set(Kind::Stream, "game-test-1", 0.5);
        set_game(0.5);
        assert_eq!(heard(Kind::Voice, "game-test-1"), 0.25 * speakers());
        assert_eq!(heard(Kind::Stream, "game-test-1"), 0.5 * speakers());
        assert_eq!(get(Kind::Voice, "game-test-1"), 0.5, "as chosen");
        set_game(1.0);
        assert_eq!(heard(Kind::Voice, "game-test-1"), 0.5 * speakers());
        set(Kind::Voice, "game-test-1", 1.0);
    }

    #[test]
    fn a_local_mute_silences_the_voice_and_keeps_its_volume() {
        let _speakers = SPEAKERS_SET.lock().unwrap();
        set(Kind::Voice, "volume-test-3", 0.5);
        let changes = changes();
        mute("volume-test-3", true);
        assert!(changes.has_changed().unwrap());
        assert!(muted("volume-test-3"));
        assert_eq!(heard(Kind::Voice, "volume-test-3"), 0.0);
        assert_eq!(
            heard(Kind::Stream, "volume-test-3"),
            Kind::Stream.default_gain(),
            "their stream plays"
        );
        assert_eq!(
            get(Kind::Voice, "volume-test-3"),
            0.5,
            "the slider keeps it"
        );
        mute("volume-test-3", false);
        assert_eq!(heard(Kind::Voice, "volume-test-3"), 0.5);
    }

    #[test]
    fn muting_the_soundboard_leaves_the_voice() {
        mute_soundboard("volume-test-6", true);
        assert!(soundboard_muted("volume-test-6"));
        assert!(!muted("volume-test-6"), "their voice plays");
        mute_soundboard("volume-test-6", false);
        assert!(!soundboard_muted("volume-test-6"));
    }

    #[test]
    fn the_speakers_volume_scales_everyone() {
        let _speakers = SPEAKERS_SET.lock().unwrap();
        set(Kind::Voice, "volume-test-5", 0.5);
        let changes = changes();
        set_speakers(1.5);
        assert!(changes.has_changed().unwrap(), "calls play it at once");
        assert_eq!(heard(Kind::Voice, "volume-test-5"), 0.75);
        assert_eq!(
            heard(Kind::Stream, "volume-test-5"),
            Kind::Stream.default_gain() * 1.5,
            "streams too"
        );
        assert_eq!(get(Kind::Voice, "volume-test-5"), 0.5, "their own stays");
        set_speakers(1.0);
    }

    #[test]
    fn sliders_follow_discords_curve() {
        let close = |a: f32, b: f32| (a - b).abs() < 1e-3;
        assert_eq!(from_slider(0.0), 0.0, "silent");
        assert!(close(from_slider(100.0), 1.0), "as they come");
        assert!(close(from_slider(50.0), 0.143), "about -17 dB");
        assert!(close(from_slider(40.0), 0.077));
        assert!(close(from_slider(200.0), 1.995), "6 dB louder");
        assert!(close(from_slider(400.0), 3.991), "four times as loud");
        assert!(from_slider(400.0) <= MAX);
        for value in [1.0, 18.0, 40.0, 99.0, 100.0, 150.0, 200.0, 250.0, 400.0] {
            assert!(close(to_slider(from_slider(value)), value), "{value}");
        }
        // A stream's default shows at about 54, as on Discord.
        assert_eq!(to_slider(Kind::Stream.default_gain()).round(), 54.0);
        assert_eq!(get(Kind::Stream, "volume-test-4"), 0.18);
    }
}
