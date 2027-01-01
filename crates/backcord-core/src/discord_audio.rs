//! Discord voice's audio on this machine. LiveKit's device module only serves
//! its own calls, so Discord voice opens the chosen microphone and speakers
//! itself, through [`crate::audio_io`]. The microphone goes through
//! DeepFilterNet's noise suppression (or RNNoise's), WebRTC's echo
//! cancellation and the microphone's volume, each as chosen, and a gate
//! that speech opens. Nothing controls its gain on its own.
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TrySendError},
    },
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow};
use backcord_discord::voice::{CHANNELS, FRAME, Listener, Microphone, SAMPLE_RATE, Surplus, Track};
use livekit::webrtc::native::apm::AudioProcessingModule;
use tokio::sync::mpsc::UnboundedSender;

use crate::{
    audio_io::{LastingInput, LastingOutput},
    noise::{Denoiser, Ears, PAIR, Sent},
};

mod sound_output;

/// Whether Discord voice has audio on this platform yet.
pub const AVAILABLE: bool = crate::audio_io::AVAILABLE;

/// Someone counts as speaking for this long after their last loud frame.
const SPEAKING_HOLD: Duration = Duration::from_millis(300);
/// Frames quieter than this, in RMS dBFS, don't count as speech.
const SPEAKING_FLOOR: f32 = -50.0;

/// Hears a Discord call: mixes everyone into the speakers, with the
/// soundboard's sounds, and notes who spoke.
pub struct Hearing {
    output: Mutex<Option<SyncSender<Vec<i16>>>>,
    deafened: AtomicBool,
    heard: Mutex<HashMap<u64, Instant>>,
    /// Who played a soundboard sound, until it ends: they show speaking.
    sounding: Mutex<HashMap<u64, Instant>>,
    sounds: Mutex<Vec<Playing>>,
    /// Their own speakers, when chosen; locked after `sounds`.
    apart: Mutex<sound_output::Apart>,
    /// Each voice's compressor and limiter, while on.
    effects: Mutex<VoiceEffects>,
    /// Each voice's pitch shifter, while their pitch is changed.
    pitched: Mutex<Pitched>,
    /// Room mode's places and reverb, while it's on.
    room: Mutex<crate::room::Room>,
    /// Stereo Guard: those it silenced, with the 20 ms frames left.
    guarded: Mutex<HashMap<u64, u32>>,
    /// Voice Priority Ducking's gains, while it's on.
    priority_ducking: Mutex<crate::priority_ducking::Ducker>,
    /// What each voice in the last 20 ms ended at.
    gains: Mutex<Gains>,
    /// Holds what everyone adds up to at full scale.
    peaks: Mutex<crate::voice_limiter::Peaks>,
    ended: UnboundedSender<String>,
}

/// A soundboard sound playing: 48 kHz interleaved stereo, how far it has
/// played, and its own volume; and when it goes into the call through the
/// microphone too, its turn there, which ends it here as well.
struct Playing {
    samples: Vec<i16>,
    at: usize,
    volume: f32,
    turn: Option<u64>,
    /// The gain its last 20 ms ended at, none before its first.
    gain: Option<f32>,
    /// The 20 ms frames it waited with no speakers open.
    waited: u32,
}

/// Sounds playing at once at most; another stops the oldest.
const SOUNDS_AT_ONCE: usize = 8;
/// A sound waits this many 20 ms frames, 2 s, for speakers that are just
/// opening, as a call's join sound does; then it goes unplayed.
const SOUND_WAITS: u32 = 100;

impl Hearing {
    pub fn new(ended: UnboundedSender<String>) -> Self {
        Self {
            output: Mutex::default(),
            deafened: AtomicBool::new(false),
            heard: Mutex::default(),
            sounding: Mutex::default(),
            sounds: Mutex::default(),
            apart: Mutex::default(),
            effects: Mutex::default(),
            pitched: Mutex::default(),
            room: Mutex::default(),
            guarded: Mutex::default(),
            priority_ducking: Mutex::default(),
            gains: Mutex::default(),
            peaks: Mutex::default(),
            ended,
        }
    }

    pub fn set_output(&self, output: Option<SyncSender<Vec<i16>>>) {
        *self
            .output
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = output;
    }

    /// Plays the soundboard's sounds on `speaker` from now on, or with the
    /// call for none.
    pub fn set_sound_speaker(&self, speaker: Option<&str>) {
        self.apart
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .choose(speaker);
    }

    /// Plays the next 20 ms of `sounds` on their own speakers, if some are
    /// chosen, or has them wait while those open. Whether it did: otherwise
    /// they're for the call's mix.
    fn play_apart(&self, sounds: &mut Vec<Playing>) -> bool {
        let mut apart = self
            .apart
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match apart.turn(!sounds.is_empty()) {
            sound_output::Turn::WithCall => false,
            sound_output::Turn::Wait => {
                for sound in sounds.iter_mut() {
                    sound.waited += 1;
                }
                let late = sounds.iter().any(|sound| sound.waited > SOUND_WAITS);
                if late {
                    apart.give_up();
                }
                !late
            }
            sound_output::Turn::Here => {
                let mut frame = spare_frame();
                mix(
                    &[],
                    |_| Ramp::steady(0.0),
                    None,
                    sounds,
                    crate::volume::speakers(),
                    &mut apart.peaks,
                    &mut frame,
                );
                if crate::volume::force_mono() {
                    crate::volume::fold_mono(&mut frame);
                }
                apart.send(frame);
                true
            }
        }
    }

    /// A 20 ms frame that nobody hears, deafened or with no speakers open:
    /// what each voice's effects hold goes once it's gone unheard for long,
    /// as for those who stopped speaking. A sound no speakers open for in
    /// time goes too: they would all play at once when some do.
    fn unheard(&self) {
        let mut sounds = self
            .sounds
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        sounds.retain_mut(|sound| {
            sound.waited += 1;
            sound.waited <= SOUND_WAITS
        });
        if sounds.is_empty() {
            self.play_apart(&mut sounds);
        }
        drop(sounds);
        self.effects
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .end_frame();
    }

    /// Deafening stops the sounds playing, as in Discord.
    pub fn set_deafened(&self, deafened: bool) {
        self.deafened.store(deafened, Ordering::Relaxed);
        if deafened {
            self.sounds
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clear();
        }
    }

    /// Plays a soundboard sound, 48 kHz interleaved stereo, at its own
    /// `volume` times the speakers'; not while deafened.
    pub fn play(&self, samples: Vec<i16>, volume: f32) {
        self.start(samples, volume, None);
    }

    /// As [`Self::play`], a sound that goes into the call through the
    /// microphone on this `turn` ([`backcord_discord::soundpad`]): it ends
    /// here as it's stopped or replaced there.
    pub fn play_turn(&self, samples: Vec<i16>, volume: f32, turn: u64) {
        self.start(samples, volume, Some(turn));
    }

    fn start(&self, samples: Vec<i16>, volume: f32, turn: Option<u64>) {
        if self.deafened.load(Ordering::Relaxed) {
            return;
        }
        let mut sounds = self
            .sounds
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if sounds.len() == SOUNDS_AT_ONCE {
            sounds.remove(0);
        }
        sounds.push(Playing {
            samples,
            at: 0,
            volume,
            turn,
            gain: None,
            waited: 0,
        });
    }

    /// The Discord users heard speaking just now.
    pub fn speaking(&self) -> Vec<u64> {
        let now = Instant::now();
        let mut speaking: Vec<u64> = {
            let mut heard = self
                .heard
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            heard.retain(|_, at| now.duration_since(*at) < SPEAKING_HOLD);
            heard.keys().copied().collect()
        };
        let mut sounding = self
            .sounding
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        sounding.retain(|_, until| *until > now);
        // Someone talking while their soundboard sound plays counts once.
        speaking.extend(sounding.keys().copied());
        speaking.sort_unstable();
        speaking.dedup();
        speaking
    }

    /// `user`'s soundboard sound plays for `length`: they show speaking
    /// until it ends, as in Discord.
    pub fn sounding(&self, user: u64, length: Duration) {
        let until = Instant::now() + length;
        let mut sounding = self
            .sounding
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let end = sounding.entry(user).or_insert(until);
        if *end < until {
            *end = until;
        }
    }
}

/// Those of `voices` who speak and are heard here: someone muted for this
/// account, silenced by Solo Audio or held by Stereo Guard turns nobody down.
fn audible_speakers(voices: &[(u64, &[i16])], loud: &[bool], guarded: &[u64]) -> Vec<u64> {
    voices
        .iter()
        .zip(loud)
        .filter(|(_, loud)| **loud)
        .map(|((user, _), _)| *user)
        .filter(|user| {
            !guarded.contains(user)
                && crate::volume::heard(
                    crate::volume::Kind::Voice,
                    &crate::volume::IdText::new(*user),
                ) > 0.0
        })
        .collect()
}

/// Whether one of `audible`, those who speak and are heard here, turns the
/// rest down by speaking with priority.
fn priority_ducks(audible: &[u64], is_priority: impl Fn(u64) -> bool) -> bool {
    audible.iter().any(|user| is_priority(*user))
}

impl Listener for Hearing {
    fn listens(&self) -> bool {
        !self.deafened.load(Ordering::Relaxed)
    }

    fn tick(&self, voices: &[(u64, &[i16])]) {
        let now = Instant::now();
        // Each voice's level, measured once for all that ask below.
        let loud: Vec<bool> = voices
            .iter()
            .map(|(_, samples)| decibels(samples) > SPEAKING_FLOOR)
            .collect();
        {
            let mut heard = self
                .heard
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for ((user, _), loud) in voices.iter().zip(&loud) {
                if *loud {
                    heard.insert(*user, now);
                }
            }
        }
        if self.deafened.load(Ordering::Relaxed) {
            self.unheard();
            return;
        }
        let output = self
            .output
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(output) = output.as_ref() else {
            self.unheard();
            return;
        };
        // Stereo Guard: who sent stereo lately stays silent for 3 s.
        let guarded = {
            let mut guarded = self
                .guarded
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if crate::volume::stereo_guard() {
                guarded.retain(|_, left| {
                    *left = left.saturating_sub(1);
                    *left > 0
                });
                for (user, samples) in voices {
                    if crate::volume::stereo_spread(samples) > crate::volume::STEREO_SPREAD {
                        guarded.insert(*user, STEREO_GUARD_FRAMES);
                    }
                }
            } else {
                guarded.clear();
            }
            guarded.keys().copied().collect::<Vec<u64>>()
        };
        let audible = audible_speakers(voices, &loud, &guarded);
        // Attenuation: someone heard talks, music bots aside.
        if crate::attenuation::follows(false)
            && audible
                .iter()
                .any(|user| !backcord_discord::message::known_bot(*user))
        {
            crate::attenuation::spoke(false);
        }
        // Someone speaking with Priority Speaker, this account or another
        // heard here, turns down the rest, as Discord's clients do.
        let ducking = backcord_discord::priority::transmitting()
            || priority_ducks(&audible, backcord_discord::priority::is_priority);
        // Voice Priority Ducking: those under the highest priority
        // speaking play lower.
        let call_extras_ducked = if crate::priority_ducking::on() {
            let heard: Vec<u64> = voices.iter().map(|(user, _)| *user).collect();
            self.priority_ducking
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .frame(&heard, &audible, now)
        } else {
            Vec::new()
        };
        let volume = |user: u64| {
            if guarded.contains(&user) {
                return 0.0;
            }
            crate::volume::heard(
                crate::volume::Kind::Voice,
                &crate::volume::IdText::new(user),
            ) * backcord_discord::priority::duck(user, ducking)
                * crate::priority_ducking::gain(&call_extras_ducked, user)
        };
        // Voices whose pitch is changed, shifted first.
        let mut pitched = self
            .pitched
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let shifted = pitched.shift(voices);
        // Swapped in only when someone's voice was changed, the rare case:
        // the plain frame lends its voices as they came.
        let pitched_voices: Vec<(u64, &[i16])>;
        let voices = if shifted.is_empty() {
            voices
        } else {
            pitched_voices = replaced(voices, &shifted);
            pitched_voices.as_slice()
        };
        // Room mode: each voice from where it was put.
        let mut room = self
            .room
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let room_on = crate::room::on();
        let placed: Vec<(u64, Vec<i16>)> = if room_on {
            let placed = voices
                .iter()
                .filter_map(|(user, samples)| Some((*user, room.place(*user, samples)?)))
                .collect();
            room.end_frame();
            placed
        } else {
            room.clear();
            Vec::new()
        };
        let placed_voices: Vec<(u64, &[i16])>;
        let voices = if placed.is_empty() {
            voices
        } else {
            placed_voices = replaced(voices, &placed);
            placed_voices.as_slice()
        };
        let mut frame = spare_frame();
        let mut gains = self
            .gains
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        gains.follow(voices.iter().map(|(user, _)| (*user, volume(*user))));
        let mut sounds = self
            .sounds
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut effects = self
            .effects
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let chosen = Chosen::now();
        if !chosen.any() {
            effects.clear();
        }
        let mut none = Vec::new();
        let apart = self.play_apart(&mut sounds);
        mix(
            voices,
            |user| gains.ramp(user),
            chosen.any().then_some((chosen, &mut *effects)),
            if apart { &mut none } else { &mut sounds },
            crate::volume::speakers(),
            &mut self
                .peaks
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
            &mut frame,
        );
        if room_on {
            room.reverberate(&mut frame, crate::room::reverb());
        }
        // Force Mono: the same in both ears.
        if crate::volume::force_mono() {
            crate::volume::fold_mono(&mut frame);
        }
        drop(room);
        drop(gains);
        drop(sounds);
        drop(effects);
        drop(pitched);
        // A full queue means the speakers are behind; dropping a frame keeps
        // the delay from growing.
        match output.try_send(frame) {
            Ok(()) => {}
            Err(TrySendError::Full(frame)) => recycle(frame),
            Err(TrySendError::Disconnected(frame)) => {
                tracing::warn!("Discord speakers stopped");
                recycle(frame);
            }
        }
    }

    fn disconnected(&self, reason: &str) {
        let _ = self.ended.send(reason.to_owned());
    }

    /// The call's thread decodes and mixes everyone each 20 ms; held up,
    /// the speakers run dry.
    fn on_call_thread(&self) {
        crate::audio_io::raise_thread_priority("call");
    }
}

impl Drop for Hearing {
    /// The call is over: other applications play as they did.
    fn drop(&mut self) {
        crate::attenuation::end();
    }
}

/// What people's voices go through before the mix, as chosen in Voice &
/// video, in this order: the noise reduction, the high-pass, the gate at its level in dBFS, the
/// compressor, the de-esser and the limiter's ceiling, a gain of full scale. Bots go
/// through none of them, and those whose effects are bypassed only through
/// the limiter.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Chosen {
    high_pass: bool,
    high_pass_cutoff: f32,
    gate: Option<f32>,
    expander: Option<f32>,
    compress: bool,
    compress_preset: crate::voice_compressor::Preset,
    deess: bool,
    denoise: bool,
    /// RNNoise rather than DeepFilterNet: 10 ms behind rather than 30.
    denoise_low_latency: bool,
    /// Everyone about as loud ([`Leveler`]).
    level: bool,
    limit: Option<f32>,
}

impl Chosen {
    fn now() -> Self {
        Self {
            high_pass: crate::volume::voice_high_pass(),
            high_pass_cutoff: crate::volume::voice_high_pass_cutoff(),
            gate: crate::volume::voice_gate(),
            expander: crate::volume::voice_expander(),
            compress: crate::volume::voice_compressor(),
            compress_preset: crate::volume::voice_compressor_preset(),
            deess: crate::volume::voice_deesser(),
            denoise: crate::volume::voice_denoise(),
            denoise_low_latency: crate::volume::voice_denoise_low_latency(),
            level: crate::volume::voice_level(),
            limit: crate::volume::voice_limit(),
        }
    }

    fn any(&self) -> bool {
        self.filters() || self.level || self.limit.is_some()
    }

    /// Any of those a bypass skips.
    fn filters(&self) -> bool {
        self.high_pass
            || self.expander.is_some()
            || self.gate.is_some()
            || self.compress
            || self.deess
            || self.denoise
    }
}

/// How a voice's gain goes over 20 ms: from where the last 20 ms left it to
/// where it's set, so a volume moved, muted or turned down for someone else
/// makes no step to click on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Ramp {
    from: f32,
    to: f32,
}

/// How many of the 960 stereo frames in 20 ms a ramp takes: 15 ms. The rest
/// is at the new gain, longer than the limiter's look-ahead, so a voice
/// turned to 0 leaves nothing in it to cut off.
const RAMP: usize = FRAME - crate::voice_limiter::LOOK_AHEAD;

impl Ramp {
    pub(crate) fn steady(gain: f32) -> Self {
        Self {
            from: gain,
            to: gain,
        }
    }

    fn silent(self) -> bool {
        self.from == 0.0 && self.to == 0.0
    }

    /// The gain at stereo frame `at` of the 20 ms.
    pub(crate) fn at(self, at: usize) -> f32 {
        if at + 1 >= RAMP {
            self.to
        } else {
            self.from + (self.to - self.from) * (at + 1) as f32 / RAMP as f32
        }
    }

    fn times(self, by: f32) -> Self {
        Self {
            from: self.from * by,
            to: self.to * by,
        }
    }
}

/// Adds `samples`, interleaved stereo, into `sum` at `gain`.
fn add(samples: &[i16], gain: Ramp, sum: &mut [f32]) {
    let pairs = sum.chunks_exact_mut(2).zip(samples.chunks(2));
    for (at, (total, pair)) in pairs.enumerate() {
        let gain = gain.at(at);
        for (total, sample) in total.iter_mut().zip(pair) {
            *total += f32::from(*sample) * gain;
        }
    }
}

/// As [`add`], a music bot's sound: over 100 % it goes louder though it's
/// near full scale already ([`crate::voice_limiter::driven`]).
fn add_music(samples: &[i16], gain: Ramp, sum: &mut [f32]) {
    if gain.from <= 1.0 && gain.to <= 1.0 {
        return add(samples, gain, sum);
    }
    let pairs = sum.chunks_exact_mut(2).zip(samples.chunks(2));
    for (at, (total, pair)) in pairs.enumerate() {
        let gain = gain.at(at);
        for (total, sample) in total.iter_mut().zip(pair) {
            *total += crate::voice_limiter::driven(f32::from(*sample), gain);
        }
    }
}

/// The gains of the voices in the last 20 ms, by Discord user. Someone who
/// starts talking starts at their volume: turned to 0 while they were quiet,
/// not a moment of them is heard.
#[derive(Default)]
struct Gains {
    voices: Vec<(u64, Ramp)>,
    /// The last frame's, kept for its room.
    before: Vec<(u64, Ramp)>,
}

impl Gains {
    /// The next 20 ms, with who is in it and the gain each is set to.
    fn follow(&mut self, voices: impl Iterator<Item = (u64, f32)>) {
        std::mem::swap(&mut self.voices, &mut self.before);
        self.voices.clear();
        for (user, to) in voices {
            let from = self
                .before
                .iter()
                .find(|(before, _)| *before == user)
                .map_or(to, |(_, ramp)| ramp.to);
            self.voices.push((user, Ramp { from, to }));
        }
    }

    fn ramp(&self, user: u64) -> Ramp {
        self.voices
            .iter()
            .find(|(voice, _)| *voice == user)
            .map_or(Ramp::steady(0.0), |(_, ramp)| *ramp)
    }
}

/// How long Stereo Guard silences someone after their last stereo frame:
/// 3 s of 20 ms frames.
const STEREO_GUARD_FRAMES: u32 = 150;

/// A voice not heard for this many 20 ms frames, a second, is forgotten.
const FORGET_AFTER: u32 = 50;

/// Each voice's pitch shifter, by Discord user, while their pitch is changed.
#[derive(Default)]
struct Pitched {
    voices: HashMap<u64, (crate::pitch::Shifter, u32)>,
}

impl Pitched {
    /// The voices whose pitch is changed, shifted; nothing while none is.
    fn shift(&mut self, voices: &[(u64, &[i16])]) -> Vec<(u64, Vec<i16>)> {
        if !crate::volume::any_pitch() {
            self.voices.clear();
            return Vec::new();
        }
        let mut shifted = Vec::new();
        for (user, samples) in voices {
            let semitones = crate::volume::pitch(&crate::volume::IdText::new(*user));
            if semitones == 0.0 {
                self.voices.remove(user);
                continue;
            }
            let (shifter, idle) = self.voices.entry(*user).or_default();
            *idle = 0;
            let mut samples = samples.to_vec();
            shifter.process(&mut samples, semitones);
            shifted.push((*user, samples));
        }
        self.voices.retain(|_, (_, idle)| {
            *idle += 1;
            *idle <= FORGET_AFTER
        });
        shifted
    }
}

/// `voices` with the samples `changed` has for some of them in place of
/// theirs.
fn replaced<'a>(
    voices: &[(u64, &'a [i16])],
    changed: &'a [(u64, Vec<i16>)],
) -> Vec<(u64, &'a [i16])> {
    voices
        .iter()
        .map(|(user, samples)| {
            let samples = changed
                .iter()
                .find(|(changed, _)| changed == user)
                .map_or(*samples, |(_, samples)| samples.as_slice());
            (*user, samples)
        })
        .collect()
}

/// Each voice's state for [`Chosen`]'s effects, by Discord user.
#[derive(Default)]
struct VoiceEffects {
    voices: HashMap<u64, Effects>,
    /// A voice's frame as the filters change it.
    frame: Vec<i16>,
    /// Each voice's noise reduction, while on: kept for a minute after the
    /// voice was last heard, as DeepFilterNet takes about 30 ms to load and
    /// Discord sends nothing while someone is quiet.
    denoisers: HashMap<u64, Denoised>,
    /// How loud each voice is, while they're evened out: kept as long.
    levelers: HashMap<u64, Leveler>,
    /// Whether the noise reduction takes too long.
    strain: Strain,
}

/// Follows how much of each 20 ms the noise reduction for others takes, all
/// voices together. A processor that can't keep up falls behind well before
/// eight voices, so once it takes too long new voices get the light network,
/// until it hasn't for a minute.
#[derive(Default)]
struct Strain {
    /// In the frame being mixed.
    spent: Duration,
    /// In ms a frame, over about a second.
    average: f32,
    /// Frames it still counts as strained.
    held: u32,
}

impl Strain {
    /// A quarter of the 20 ms: the rest is for the mix, the decoding of
    /// everyone and a processor with other work to do.
    const MOST: f32 = 5.0;
    const HOLD: u32 = 3000;

    fn end_frame(&mut self) {
        // At most the frame itself, so one long stop of the thread isn't
        // taken for a slow processor.
        let took = (std::mem::take(&mut self.spent).as_secs_f32() * 1000.0).min(20.0);
        self.average += (took - self.average) * 0.02;
        self.held = if self.average > Self::MOST {
            Self::HOLD
        } else {
            self.held.saturating_sub(1)
        };
    }

    fn on(&self) -> bool {
        self.held > 0
    }
}

/// Evens a voice out with the others': follows how loud it is while it
/// talks, over about 10 s, and brings it slowly towards [`Leveler::AIM`],
/// on top of the volume chosen for the person.
#[derive(Default)]
struct Leveler {
    /// In RMS dBFS, over the frames `heard`.
    level: f32,
    heard: u32,
    /// The highest sample lately, of full scale.
    peak: f32,
    /// In dB.
    gain: f32,
    idle: u32,
}

impl Leveler {
    const AIM: f32 = -24.0;
    /// The most it changes a voice, in dB, and in one 20 ms frame.
    const MOST: f32 = 9.0;
    const STEP: f32 = 0.06;
    /// Quieter frames are pauses, not a quiet voice.
    const TALKING: f32 = -50.0;
    /// Frames of talking before it changes anything, and those it follows.
    const SOON: u32 = 25;
    const MEMORY: u32 = 500;

    /// Hears the next 20 ms, and gives the gain to play them at.
    fn next(&mut self, samples: &[i16]) -> f32 {
        let level = decibels(samples);
        if level > Self::TALKING {
            self.heard = (self.heard + 1).min(Self::MEMORY);
            self.level += (level - self.level) / self.heard as f32;
            let highest = samples.iter().map(|sample| sample.unsigned_abs()).max();
            self.peak = (self.peak * 0.9995).max(f32::from(highest.unwrap_or(0)) / 32768.0);
        }
        if self.heard >= Self::SOON {
            // Louder only as far as its peaks stay whole.
            let room = (-1.0 - 20.0 * self.peak.max(1e-4).log10()).max(0.0);
            let wanted = (Self::AIM - self.level)
                .clamp(-Self::MOST, Self::MOST)
                .min(room);
            self.gain += (wanted - self.gain).clamp(-Self::STEP, Self::STEP);
        }
        10f32.powf(self.gain / 20.0)
    }
}

/// 20 ms frames a voice's noise reduction is kept after it was last heard.
const DENOISER_FORGET_AFTER: u32 = 3000;

/// How far the noise reduction turns others' noise down, in dB: as Light
/// does the microphone's, leaving a little of the room in so the voice
/// itself isn't touched.
const DENOISE_LIMIT: f32 = 20.0;

/// A noise reduction's network, loading on a thread of its own:
/// DeepFilterNet takes about 30 ms, which in the mix stalled the speakers
/// and crackled.
enum Network {
    Loading(std::sync::mpsc::Receiver<crate::noise::Denoiser>),
    Ready(Box<crate::noise::Denoiser>),
    /// Its thread didn't start, or ended without one.
    Failed,
}

impl Network {
    fn load(low_latency: bool) -> Self {
        let suppressor = if low_latency {
            crate::noise::Suppressor::RNNoise
        } else {
            crate::noise::Suppressor::DeepFilterNet
        };
        let (send, loading) = std::sync::mpsc::sync_channel(1);
        let _ = std::thread::Builder::new()
            .name("voice-denoise-load".into())
            .spawn(move || {
                let _ = send.send(crate::noise::Denoiser::new(suppressor, DENOISE_LIMIT));
            });
        Self::Loading(loading)
    }

    /// Takes the network if it's loaded by now.
    fn poll(&mut self) {
        if let Self::Loading(loading) = self {
            match loading.try_recv() {
                Ok(denoiser) => *self = Self::Ready(Box::new(denoiser)),
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => *self = Self::Failed,
            }
        }
    }
}

/// One voice's noise reduction: High quality's DeepFilterNet, as the
/// microphone's, 30 ms behind, or Low latency's RNNoise, 10 ms behind and
/// far lighter. Stereo stays stereo: one network hears both channels and
/// takes the same out of each ([`crate::noise::Denoiser::ears`]), so nothing
/// ever moves between the ears. Until it's loaded, or if it can't be, the
/// voice plays as it came, in both. It runs on every frame: sleeping while
/// the voice was quiet jumped its delay each time it woke, and clicked.
struct Denoised {
    network: Network,
    low_latency: bool,
    /// It's the light one as the processor was strained when the voice came:
    /// it stays so, as changing networks is heard.
    spared: bool,
    idle: u32,
    /// The voice's next 20 ms as it goes in and comes out, and whether
    /// they're there for [`VoiceEffects::add`] to take.
    ears: Box<Ears>,
    ready: bool,
}

impl Denoised {
    fn new(low_latency: bool) -> Self {
        Self {
            network: Network::load(low_latency),
            low_latency,
            spared: false,
            idle: 0,
            ears: Box::new([[[0.0; BLOCK]; PAIR]; 2]),
            ready: false,
        }
    }

    /// Takes the noise out of 20 ms of interleaved stereo, in place.
    #[cfg(test)]
    fn process(&mut self, frame: &mut [i16]) {
        self.give(frame);
        Self::together([&mut *self]);
        self.take(frame);
    }

    /// Hands it 20 ms of interleaved stereo, for [`Self::together`].
    fn give(&mut self, frame: &[i16]) {
        self.network.poll();
        self.ready = true;
        for (channel, ear) in self.ears.iter_mut().enumerate() {
            let samples = ear.as_flattened_mut().iter_mut();
            for (value, both) in samples.zip(frame.chunks_exact(2)) {
                *value = f32::from(both[channel]);
            }
        }
    }

    /// Takes the noise out of what each was given, side by side: their
    /// networks' weights are read once for all.
    fn together<'a>(voices: impl IntoIterator<Item = &'a mut Self>) {
        let voices = voices
            .into_iter()
            .filter_map(|voice| match &mut voice.network {
                Network::Ready(denoiser) => Some((&mut **denoiser, &mut *voice.ears)),
                _ => None,
            });
        crate::noise::ears_together(voices, Sent::Gated);
    }

    /// The 20 ms given, without their noise, into `frame`; as they are there
    /// while the network isn't loaded.
    fn take(&mut self, frame: &mut [i16]) {
        self.ready = false;
        if !matches!(self.network, Network::Ready(_)) {
            return;
        }
        for (channel, ear) in self.ears.iter().enumerate() {
            for (value, both) in ear.as_flattened().iter().zip(frame.chunks_exact_mut(2)) {
                both[channel] = crate::voice_compressor::sample(*value);
            }
        }
    }
}

/// One voice's filters, compressor and limiter.
#[derive(Default)]
struct Effects {
    high_pass: crate::voice_filters::HighPass,
    gate: crate::voice_filters::Gate,
    expander: crate::voice_filters::Expander,
    compressor: crate::voice_compressor::Compressor,
    deesser: crate::voice_deesser::DeEsser,
    limiter: crate::voice_limiter::Limiter,
    /// 20 ms frames since the voice was last heard.
    idle: u32,
}

impl VoiceEffects {
    /// Takes the noise out of each of `voices`' 20 ms ahead of [`Self::add`],
    /// all at once, which costs less than one by one. Someone here twice goes
    /// alone the second time.
    fn denoise<'a>(
        &mut self,
        voices: impl Iterator<Item = (u64, &'a [i16])>,
        low_latency_chosen: bool,
    ) {
        let started = Instant::now();
        for (user, samples) in voices {
            let denoised = self.denoised(user, low_latency_chosen);
            if !denoised.ready {
                denoised.give(samples);
            }
        }
        Denoised::together(self.denoisers.values_mut().filter(|one| one.ready));
        self.strain.spent += started.elapsed();
    }

    /// `user`'s noise reduction, of the kind it should be now.
    fn denoised(&mut self, user: u64, low_latency_chosen: bool) -> &mut Denoised {
        // Past eight, a new voice gets the light one: each DeepFilterNet
        // takes over 1% of a core. Sooner where the processor can't keep up;
        // a voice that has one keeps it.
        let heavy = |denoised: &Denoised| !denoised.low_latency;
        let had = self.denoisers.get(&user);
        let had_heavy = had.is_some_and(heavy);
        let spared = !low_latency_chosen
            && !had_heavy
            && (self.strain.on() || had.is_some_and(|denoised| denoised.spared));
        let low_latency = low_latency_chosen
            || spared
            || (!had_heavy && self.denoisers.values().filter(|one| heavy(one)).count() >= 8);
        let denoised = self
            .denoisers
            .entry(user)
            .or_insert_with(|| Denoised::new(low_latency));
        if denoised.low_latency != low_latency {
            *denoised = Denoised::new(low_latency);
        }
        denoised.spared = spared;
        denoised.idle = 0;
        denoised
    }

    /// Adds `user`'s `samples`, 20 ms of interleaved stereo, at `gain` into
    /// `sum`, through the effects chosen.
    fn add(&mut self, user: u64, samples: &[i16], gain: Ramp, chosen: &Chosen, sum: &mut [f32]) {
        let bypassed = crate::volume::effects_bypassed(&crate::volume::IdText::new(user));
        let filtered = chosen.filters() && !bypassed;
        let samples = if filtered {
            self.frame.clear();
            self.frame.extend_from_slice(samples);
            // Noise reduction first, so the filters, the gate, the compressor
            // and the de-esser all work on the voice without its noise.
            if chosen.denoise {
                let started = Instant::now();
                let mut frame = std::mem::take(&mut self.frame);
                let denoised = self.denoised(user, chosen.denoise_low_latency);
                if !denoised.ready {
                    denoised.give(&frame);
                    Denoised::together([&mut *denoised]);
                }
                denoised.take(&mut frame);
                self.frame = frame;
                self.strain.spent += started.elapsed();
            } else {
                self.denoisers.clear();
            }
            let effects = self.voices.entry(user).or_default();
            if chosen.high_pass {
                if effects.high_pass.cutoff() != chosen.high_pass_cutoff {
                    effects.high_pass =
                        crate::voice_filters::HighPass::new(chosen.high_pass_cutoff);
                }
                effects.high_pass.process(&mut self.frame);
            }
            // The expander first, so the gate's cut comes gradually.
            if let Some(start) = chosen.expander {
                effects.expander.process(&mut self.frame, start);
            }
            if let Some(threshold) = chosen.gate {
                effects.gate.process(&mut self.frame, threshold);
            }
            if chosen.compress {
                effects
                    .compressor
                    .process_with(&mut self.frame, chosen.compress_preset);
            }
            if chosen.deess {
                effects.deesser.process(&mut self.frame);
            }
            &self.frame
        } else {
            samples
        };
        let gain = if chosen.level && !bypassed {
            let leveler = self.levelers.entry(user).or_default();
            leveler.idle = 0;
            gain.times(leveler.next(samples))
        } else {
            gain
        };
        let effects = self.voices.entry(user).or_default();
        effects.idle = 0;
        match chosen.limit {
            Some(ceiling) => {
                let ceiling = crate::voice_limiter::ceiling(ceiling);
                effects.limiter.add(samples, |at| gain.at(at), ceiling, sum);
            }
            None => add(samples, gain, sum),
        }
    }

    /// Ends a 20 ms frame: voices not heard for a second are forgotten.
    fn end_frame(&mut self) {
        self.strain.end_frame();
        self.voices.retain(|_, effects| {
            effects.idle += 1;
            effects.idle <= FORGET_AFTER
        });
        self.denoisers.retain(|_, denoised| {
            // Given and never taken, as when their effects were just bypassed:
            // the next frame isn't to play it.
            denoised.ready = false;
            denoised.idle += 1;
            denoised.idle <= DENOISER_FORGET_AFTER
        });
        self.levelers.retain(|_, leveler| {
            leveler.idle += 1;
            leveler.idle <= DENOISER_FORGET_AFTER
        });
    }

    /// Forgets everyone, as the effects are all turned off.
    fn clear(&mut self) {
        self.voices.clear();
        self.denoisers.clear();
        self.levelers.clear();
        self.strain = Strain::default();
    }
}

/// Samples in one 20 ms frame of the call, interleaved stereo.
const FRAME_SAMPLES: usize = FRAME * CHANNELS as usize;

/// Frames the speakers played come back here to be mixed into again, so a
/// call doesn't allocate one every 20 ms. The queues they pass through bound
/// how many there are.
static SPARE: Mutex<Vec<Vec<i16>>> = Mutex::new(Vec::new());
/// More than the queues hold, so none is dropped in a call.
const SPARE_MOST: usize = 16;

fn spare_frame() -> Vec<i16> {
    let spare = SPARE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .pop();
    spare.unwrap_or_else(|| vec![0; FRAME_SAMPLES])
}

/// The bytes of the frames kept, and how many there are.
pub(crate) fn spare_held() -> (u64, usize) {
    let spare = SPARE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let samples: usize = spare.iter().map(Vec::capacity).sum();
    ((samples * size_of::<i16>()) as u64, spare.len())
}

fn recycle(frame: Vec<i16>) {
    let mut spare = SPARE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if spare.len() < SPARE_MOST {
        spare.push(frame);
    }
}

/// Sums everyone's 20 ms of interleaved stereo into `out`, each at the volume
/// chosen for them, reached without a step ([`Ramp`]), each held under the voice limiter's ceiling, a gain of
/// full scale, by their own limiter while it's on, through the compressor
/// while it's on ([`VoiceEffects`]), and the next 20 ms of each sound
/// at its own volume times the `speakers'`, held at full scale by `peaks`.
/// Sounds that ended go.
fn mix(
    voices: &[(u64, &[i16])],
    volume: impl Fn(u64) -> Ramp,
    mut effects: Option<(Chosen, &mut VoiceEffects)>,
    sounds: &mut Vec<Playing>,
    speakers: f32,
    peaks: &mut crate::voice_limiter::Peaks,
    out: &mut [i16],
) {
    let mut sum = [0f32; FRAME_SAMPLES];
    if let Some((chosen, effects)) = &mut effects
        && chosen.denoise
    {
        let filtered = voices.iter().copied().filter(|(user, _)| {
            !volume(*user).silent()
                && !backcord_discord::message::known_bot(*user)
                && !crate::volume::effects_bypassed(&crate::volume::IdText::new(*user))
        });
        effects.denoise(filtered, chosen.denoise_low_latency);
    }
    for (user, samples) in voices {
        let gain = volume(*user);
        if gain.silent() {
            continue;
        }
        if backcord_discord::message::known_bot(*user) {
            crate::music_level::hear_i16(samples);
            add_music(samples, gain, &mut sum);
            continue;
        }
        if let Some((chosen, effects)) = &mut effects {
            effects.add(*user, samples, gain, chosen, &mut sum);
            continue;
        }
        add(samples, gain, &mut sum);
    }
    if let Some((_, effects)) = effects {
        effects.end_frame();
    }
    sounds.retain(|sound| {
        sound
            .turn
            .is_none_or(|turn| !backcord_discord::soundpad::over(turn))
    });
    for sound in sounds.iter_mut() {
        let to = sound.volume * speakers;
        let from = sound.gain.replace(to).unwrap_or(to);
        let next = &sound.samples[sound.at.min(sound.samples.len())..];
        add(next, Ramp { from, to }, &mut sum);
        sound.at += FRAME_SAMPLES;
    }
    sounds.retain(|sound| sound.at < sound.samples.len());
    let peak = sum.iter().fold(0f32, |most, total| most.max(total.abs()));
    if let Some(turn) = peaks.take(peak, FRAME) {
        for (at, frame) in sum.chunks_exact_mut(CHANNELS as usize).enumerate() {
            let gain = turn.at(at);
            for total in frame {
                *total *= gain;
            }
        }
    }
    for (sample, total) in out.iter_mut().zip(sum) {
        *sample = crate::voice_compressor::sample(total);
    }
}

/// RMS level in dBFS.
fn decibels(samples: &[i16]) -> f32 {
    if samples.is_empty() {
        return -100.0;
    }
    let power = samples
        .iter()
        .map(|sample| (f32::from(*sample) / 32768.0).powi(2))
        .sum::<f32>()
        / samples.len() as f32;
    10.0 * power.max(1e-10).log10()
}

/// The gate opens on a block the suppressor takes for speech that's louder
/// than the sensitivity, in RMS dBFS after processing, or on any block this
/// many dB louder still, once [`OPEN_AFTER`] such blocks come in a row.
const NOT_SPEECH: f32 = 18.0;
/// What's left of a click comes out of DeepFilterNet louder than the
/// sensitivity, over two blocks since its frames overlap, and its speech
/// estimate takes it for speech: one such block opened the gate on 7 of 33
/// mouse clicks, two on 4. While open, one block holds it.
const OPEN_AFTER: u32 = 3;
/// It stays open this many 10 ms blocks after the last that would open it.
const GATE_HOLD: u32 = 40;
/// Blocks kept from before the gate opens and sent when it does: a word's
/// quiet start, such as an "h", comes before it's loud or clear enough to open
/// it. Speech goes out this much later while the gate stays open.
const BEFORE_OPENING: usize = 10;
/// The suppressor takes a few blocks to learn the noise, which passes
/// meanwhile, so the gate stays shut for this many after the microphone opens.
/// What was said by then is kept, and sent when it opens right after: a word
/// said as one unmutes keeps its start.
const WARM_UP: u32 = 20;
/// The most blocks the gate keeps while shut: all of the warm-up, until its
/// first chance to open.
const KEPT: usize = (WARM_UP + OPEN_AFTER) as usize;
/// The first opening sends this many blocks from before the first loud one,
/// as a later one does, or [`BEFORE_OPENING`] in all if that's more.
const LEAD: usize = BEFORE_OPENING + 1 - OPEN_AFTER as usize;
/// While the voice goes out later than [`BEFORE_OPENING`], a block is let go
/// of at each quiet moment, and after this many blocks even if none comes.
const CATCH_UP_AFTER: u32 = 25;
/// The suppressor's lag in blocks: as a call's microphone starts, or sends
/// again, its first blocks are silence of its own, not the room's.
const LAG: u32 = 4;

/// The automatic sensitivity stays this far over the room's noise, and
/// between these: at the fixed one's default in a quiet room, and no
/// higher than a quiet voice.
const OVER_NOISE: f32 = 8.0;
const AUTOMATIC_LOWEST: f32 = crate::noise::DEFAULT_SENSITIVITY;
const AUTOMATIC_HIGHEST: f32 = -40.0;
/// How much of the way to a block's level the noise heard moves in one
/// 10 ms block: down in about 0.2 s, up in about 2 s, so a cough or a
/// keystroke hardly raises it.
const NOISE_DOWN: f32 = 0.05;
const NOISE_UP: f32 = 0.005;
/// Blocks after speech before the noise heard goes up: an "s" or a breath
/// between a quiet talker's vowels isn't the room's.
const WORD_GAP: u32 = 30;
/// Quieter than this, a room is as quiet as it gets.
const NOISE_LOWEST: f32 = -80.0;

/// The room's noise, as what's left of it after the suppressor, for the
/// gate's automatic sensitivity.
struct RoomNoise {
    /// In RMS dBFS.
    level: f32,
    /// Blocks since the last one that was speech.
    since_speech: u32,
}

impl Default for RoomNoise {
    fn default() -> Self {
        Self {
            level: NOISE_LOWEST,
            since_speech: 0,
        }
    }
}

impl RoomNoise {
    /// Takes the next block's level and whether it's speech, which isn't
    /// noise, and returns the sensitivity for it.
    fn sensitivity(&mut self, level: f32, speech: bool) -> f32 {
        if speech {
            self.since_speech = 0;
        } else {
            self.since_speech = self.since_speech.saturating_add(1);
            let level = level.max(NOISE_LOWEST);
            if level < self.level {
                self.level += (level - self.level) * NOISE_DOWN;
            } else if self.since_speech > WORD_GAP {
                self.level += (level - self.level) * NOISE_UP;
            }
        }
        self.last()
    }

    /// The sensitivity as the blocks so far have it.
    fn last(&self) -> f32 {
        (self.level + OVER_NOISE).clamp(AUTOMATIC_LOWEST, AUTOMATIC_HIGHEST)
    }
}

/// Sends the microphone only while someone talks, starting a little before.
struct Gate {
    /// The quietest speech it opens on, in RMS dBFS.
    sensitivity: f32,
    hold: u32,
    heard: u32,
    /// How many blocks in a row would have opened it.
    opening: u32,
    /// Which block, by `heard`, was the first loud enough to open it.
    loud_at: Option<u32>,
    /// The last blocks while shut, oldest first.
    before: VecDeque<[f32; BLOCK]>,
    /// How many blocks later than [`BEFORE_OPENING`] the voice goes out,
    /// and how many it sent since it last let go of one.
    late: usize,
    since: u32,
    /// The block just let go of, which fades into the next.
    gone: Option<[f32; BLOCK]>,
    /// What the last block sends.
    sent: Vec<[f32; BLOCK]>,
}

impl Default for Gate {
    fn default() -> Self {
        Self {
            sensitivity: crate::noise::DEFAULT_SENSITIVITY,
            hold: 0,
            heard: 0,
            opening: 0,
            loud_at: None,
            before: VecDeque::with_capacity(KEPT),
            late: 0,
            since: 0,
            gone: None,
            sent: Vec::with_capacity(KEPT + 1),
        }
    }
}

impl Gate {
    fn is_open(&self) -> bool {
        self.hold > 0
    }

    /// Takes the next 10 ms block, with its level and whether the suppressor
    /// takes it for speech, and returns the blocks to send: none while closed,
    /// and on opening, those kept from before too.
    fn block(&mut self, samples: &[f32; BLOCK], level: f32, speech: bool) -> &[[f32; BLOCK]] {
        let was_open = self.is_open();
        self.heard = self.heard.saturating_add(1);
        let warm = self.heard > WARM_UP;
        let floor = if speech {
            self.sensitivity
        } else {
            self.sensitivity + NOT_SPEECH
        };
        let loud = level > floor;
        if loud && self.loud_at.is_none() {
            self.loud_at = Some(self.heard);
        }
        self.opening = if warm && loud {
            self.opening.saturating_add(1)
        } else {
            0
        };
        if self.opening >= OPEN_AFTER || (self.opening > 0 && was_open) {
            self.hold = GATE_HOLD;
        } else {
            self.hold = self.hold.saturating_sub(1);
        }
        self.sent.clear();
        if !self.is_open() {
            self.late = 0;
            self.gone = None;
            // Until it had its first chance to open, all of it.
            let most = if self.heard <= WARM_UP + OPEN_AFTER {
                KEPT
            } else {
                BEFORE_OPENING
            };
            while self.before.len() >= most {
                self.before.pop_front();
            }
            self.before.push_back(*samples);
            return &self.sent;
        }
        if !was_open {
            // The quiet before the first word only makes it late.
            let since_loud = self.loud_at.map_or(0, |at| (self.heard - at) as usize);
            let kept = BEFORE_OPENING.max(since_loud + LEAD).min(self.before.len());
            self.before.drain(..self.before.len() - kept);
            self.sent.extend(self.before.drain(..));
            self.late = kept.saturating_sub(BEFORE_OPENING);
            self.since = 0;
        } else if self.late > 0 {
            self.since += 1;
            // Never two in a row, so each pair sends something.
            let quiet = level <= self.sensitivity || self.since >= CATCH_UP_AFTER;
            if quiet && self.gone.is_none() {
                self.gone = Some(*samples);
                self.late -= 1;
                self.since = 0;
                return &self.sent;
            }
        }
        let mut samples = *samples;
        if let Some(gone) = self.gone.take() {
            for (at, (sample, gone)) in samples.iter_mut().zip(gone).enumerate() {
                *sample = gone + (*sample - gone) * ((at + 1) as f32 / BLOCK as f32);
            }
        }
        self.sent.push(samples);
        &self.sent
    }

    /// Takes the next block in push-to-talk, which sends it while `open`
    /// rather than when it hears speech, as Discord's does.
    fn pass(&mut self, samples: &[f32; BLOCK], open: bool) -> &[[f32; BLOCK]] {
        self.heard = self.heard.saturating_add(1);
        self.opening = 0;
        // Back in voice activation, the next block decides.
        self.hold = u32::from(open);
        self.late = 0;
        self.gone = None;
        self.before.clear();
        self.sent.clear();
        if open {
            self.sent.push(*samples);
        }
        &self.sent
    }
}

/// The playback side's copy of what it played, for echo cancellation.
pub type Reverse = Arc<Mutex<Receiver<Vec<i16>>>>;

/// Plays the call through the chosen speakers until dropped.
pub struct Speakers {
    stop: Arc<AtomicBool>,
    away: Arc<AtomicBool>,
}

impl Speakers {
    /// Whether the speakers chosen went away, the default ones standing in.
    pub fn away(&self) -> bool {
        self.away.load(Ordering::Relaxed)
    }
}

impl Drop for Speakers {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// The thread that runs a call's microphone, one [`capture`] after another.
/// Between them, while muted, it waits with the noise suppressor, which
/// isn't Send, so that unmuting or switching microphones doesn't load
/// DeepFilterNet again, about 30 ms. It keeps the suppressor's 8 MiB
/// until the call drops it, which ends the thread.
#[derive(Default)]
pub struct MicrophoneThread(Mutex<Option<mpsc::Sender<CaptureRequest>>>);

/// Calls start unmuted, and deafened, as the window last said.
static JOINS_UNMUTED: AtomicBool = AtomicBool::new(false);
static JOINS_DEAFENED: AtomicBool = AtomicBool::new(false);

/// Says how the next call starts, so it joins as such at once and what its
/// microphone needs loads while it connects.
pub fn set_joins(unmuted: bool, deafened: bool) {
    JOINS_UNMUTED.store(unmuted, Ordering::Relaxed);
    JOINS_DEAFENED.store(deafened, Ordering::Relaxed);
}

/// Whether the next call starts with the microphone on.
pub(crate) fn joins_talking() -> bool {
    joins_silent() == (false, false)
}

/// Whether the next call starts muted, and deafened. Muted where Hardening
/// keeps the microphone shut.
pub(crate) fn joins_silent() -> (bool, bool) {
    let refused = crate::hardening::refusal(crate::hardening::Device::Microphone).is_some();
    (
        refused || !JOINS_UNMUTED.load(Ordering::Relaxed),
        JOINS_DEAFENED.load(Ordering::Relaxed),
    )
}

/// What a capture needs, sent to the microphone thread.
struct CaptureRequest {
    microphone: Option<String>,
    reverse: Reverse,
    out: Microphone,
    track: Track,
    stop: Arc<AtomicBool>,
    talking: Arc<AtomicBool>,
    trouble: Arc<Trouble>,
    opened: mpsc::SyncSender<Result<()>>,
}

impl MicrophoneThread {
    /// Hands `request` to the thread, starting it if it isn't running.
    fn start(&self, request: CaptureRequest) -> Result<()> {
        let mut running = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let request = match &*running {
            Some(requests) => match requests.send(request) {
                Ok(()) => return Ok(()),
                // A capture panicked and ended the thread.
                Err(mpsc::SendError(request)) => request,
            },
            None => request,
        };
        let requests = Self::spawn(false)?;
        let _ = requests.send(request);
        *running = Some(requests);
        Ok(())
    }

    /// Starts the thread and loads the noise suppressor on it, before a
    /// microphone opens. No microphone opens for it.
    pub(crate) fn warm(&self) {
        let mut running = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if running.is_some() {
            return;
        }
        match Self::spawn(true) {
            Ok(requests) => *running = Some(requests),
            Err(error) => tracing::warn!(%error, "could not load the noise suppressor ahead"),
        }
    }

    /// The thread, which ends as its sender goes; `warm` loads the
    /// suppressor at once rather than with the first capture.
    fn spawn(warm: bool) -> Result<mpsc::Sender<CaptureRequest>> {
        let (requests, waiting) = mpsc::channel::<CaptureRequest>();
        thread::Builder::new()
            .name("backcord-discord-in".into())
            .spawn(move || {
                // Held up past the microphone's buffer by a game or a
                // stream's encoder, it loses audio, and the call sends
                // gaps: others hear a robotic voice.
                crate::audio_io::raise_capture_priority();
                let mut carried = warm.then(|| {
                    Carried::new(Denoiser::new(crate::noise::chosen(), crate::noise::limit()))
                });
                loop {
                    // Muted for long, the call keeps what it learned of the
                    // microphone but not the suppressor, which loads again in
                    // about 30 ms.
                    let held = carried.as_ref().is_some_and(|it| it.denoiser.is_some());
                    let request = if held {
                        match waiting.recv_timeout(SUPPRESSOR_KEPT) {
                            Err(RecvTimeoutError::Timeout) => {
                                if let Some(carried) = &mut carried {
                                    carried.denoiser = None;
                                }
                                continue;
                            }
                            Ok(request) => request,
                            Err(RecvTimeoutError::Disconnected) => break,
                        }
                    } else {
                        match waiting.recv() {
                            Ok(request) => request,
                            Err(_) => break,
                        }
                    };
                    carried = request.run(carried);
                }
            })
            .context("could not start the Discord microphone")?;
        Ok(requests)
    }
}

/// How long a muted call keeps the noise suppressor loaded, to unmute at
/// once.
const SUPPRESSOR_KEPT: Duration = Duration::from_secs(600);

/// What one capture leaves the next, as after unmuting: the suppressor, and
/// what it found of the microphone, for the same one.
struct Carried {
    microphone: Option<String>,
    /// None once it was muted for [`SUPPRESSOR_KEPT`].
    denoiser: Option<Denoiser>,
    room_noise: RoomNoise,
    /// [`Quiet::returns`].
    returns: u32,
}

impl Carried {
    fn new(denoiser: Denoiser) -> Self {
        Self {
            microphone: None,
            denoiser: Some(denoiser),
            room_noise: RoomNoise::default(),
            returns: 0,
        }
    }
}

/// Sends the processed microphone to the call until dropped.
pub struct Capture {
    stop: Arc<AtomicBool>,
    talking: Arc<AtomicBool>,
    trouble: Arc<Trouble>,
    track: Track,
}

/// What's wrong with a call's microphone, as its thread finds it.
#[derive(Default)]
struct Trouble {
    /// Why it gives nothing: [`Silence`]'s place in [`SILENCES`] plus one,
    /// 0 while it gives something.
    silence: AtomicU32,
    /// DeepFilterNet keeps falling behind.
    struggling: AtomicBool,
    /// The one chosen went away: this is the default one meanwhile.
    away: AtomicBool,
    /// The voice sent keeps reaching full scale.
    clipping: AtomicBool,
}

const SILENCES: [Silence; 4] = [
    Silence::NoInput,
    Silence::SystemMuted,
    Silence::SystemZeroVolume,
    Silence::HardwareMute,
];

/// 10 ms blocks with nothing at all before a call says so: 5 s where the
/// system mutes the microphone, 15 s where BACKCORD can only guess, as a
/// switch may mute it for a moment on purpose.
const CALL_SYSTEM: u32 = 500;
const CALL_GUESS: u32 = 1500;
/// A microphone whose own noise gate gives nothing between words comes back
/// from as many silences of 0.2 s soon enough, before [`CALL_SYSTEM`]: its
/// silence says nothing. A switch leaves longer ones.
const GATED_BLOCKS: u32 = 20;
const GATED_TIMES: u32 = 1;
/// Blocks between two questions to the system of why it's silent.
const ASK_EVERY: u32 = 300;

/// Follows whether a call's microphone gives anything at all.
#[derive(Default)]
struct Quiet {
    /// Blocks in a row with nothing.
    blocks: u32,
    heard: bool,
    /// How many silences it came back from by itself.
    returns: u32,
    system: Option<crate::audio_io::SystemMute>,
}

impl Quiet {
    /// Takes the next block, `empty` when every sample is zero, and returns
    /// why the microphone gives nothing once it hasn't for a while.
    /// `ask` says whether the system mutes it.
    fn note(
        &mut self,
        empty: bool,
        ask: impl FnOnce() -> Option<crate::audio_io::SystemMute>,
    ) -> Option<Silence> {
        if !empty {
            if self.heard && (GATED_BLOCKS..CALL_SYSTEM).contains(&self.blocks) {
                self.returns = self.returns.saturating_add(1);
            }
            self.heard = true;
            self.blocks = 0;
            self.system = None;
            return None;
        }
        self.blocks = self.blocks.saturating_add(1);
        if self.blocks < CALL_SYSTEM {
            return None;
        }
        if (self.blocks - CALL_SYSTEM).is_multiple_of(ASK_EVERY) {
            self.system = ask();
        }
        let guess = self.blocks >= CALL_GUESS && self.returns < GATED_TIMES;
        silence(self.system.is_some() || guess, self.system, self.heard)
    }
}

/// Follows whether the voice a call sends distorts, while
/// [`crate::volume::clip_hint`] is on: one shout does nothing, and once it
/// says so it does for a while, so the dock's notice doesn't come and go.
#[derive(Default)]
struct Clipping {
    /// The 10 ms blocks at full scale lately, forgotten over about 4 s.
    recent: f32,
    /// Pairs of blocks it still says so for.
    held: u32,
}

impl Clipping {
    /// 0.12 s of distorted voice.
    const MANY: f32 = 12.0;
    /// 20 s.
    const HOLD: u32 = 1000;

    fn full(block: &[i16; BLOCK]) -> bool {
        block
            .iter()
            .any(|sample| sample.unsigned_abs() >= i16::MAX as u16)
    }

    /// Takes the next pair of blocks, of which `full` were sent at full
    /// scale, and returns whether the voice distorts.
    fn note(&mut self, full: u8) -> bool {
        self.recent = self.recent * 0.995 + f32::from(full);
        self.held = if self.recent >= Self::MANY {
            Self::HOLD
        } else {
            self.held.saturating_sub(1)
        };
        self.held > 0
    }
}

impl Capture {
    /// Whether the voice gate is open: the microphone hears speech.
    pub fn talking(&self) -> bool {
        self.talking.load(Ordering::Relaxed)
    }

    /// Why the microphone has given nothing for a while.
    pub fn silence(&self) -> Option<Silence> {
        let at = self.trouble.silence.load(Ordering::Relaxed) as usize;
        SILENCES.get(at.checked_sub(1)?).copied()
    }

    /// Whether the microphone chosen went away, the default one standing in.
    pub fn away(&self) -> bool {
        self.trouble.away.load(Ordering::Relaxed)
    }

    /// Whether the voice sent distorts, while the hint for it is on.
    pub fn clipping(&self) -> bool {
        self.trouble.clipping.load(Ordering::Relaxed)
    }

    /// Whether DeepFilterNet keeps falling behind the microphone.
    pub fn struggling(&self) -> bool {
        self.trouble.struggling.load(Ordering::Relaxed)
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.track.pause();
    }
}

/// The Discord microphone's level as the voice gate hears it, after all the
/// processing, and whether the gate would be open: for setting the
/// sensitivity. It opens the microphone itself and sends nothing, so it works
/// outside calls and beside one. Can also play the processed input locally
/// to test the microphone, before the voice gate. Stops when dropped.
pub struct GateMeter {
    shared: Arc<MeterShared>,
}

struct MeterShared {
    /// RMS dBFS, as f32 bits, held a moment so speech reads steadily.
    level: AtomicU32,
    open: AtomicBool,
    /// The sensitivity the gate is at, in dBFS, as f32 bits.
    sensitivity: AtomicU32,
    stop: AtomicBool,
    failed: AtomicBool,
    playback_failed: AtomicBool,
    /// How many blocks in a row the microphone gave nothing at all.
    silent_blocks: AtomicU32,
    /// The microphone gave some sound since the meter started.
    heard: AtomicBool,
    /// Why the system gives nothing, as it last said while the microphone
    /// was silent: 0 for no reason it knows, 1 muted, 2 at zero volume.
    system_mute: std::sync::atomic::AtomicU8,
    /// What the mic test heard, for [`GateMeter::check`].
    tested: Mutex<Tested>,
}

/// What the mic test found of the voice it heard, and what puts it right:
/// the microphone's volume slider at `slider`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    /// It distorts.
    Loud {
        slider: u32,
    },
    Quiet {
        slider: u32,
    },
    /// The noise behind it is loud, and no suppressor is on.
    Noisy,
    Good,
}

/// The mic test's 10 ms blocks as they'd be sent: how many were speech and
/// how many not, the sum of their levels in dBFS, and the speech that
/// reached full scale.
#[derive(Default)]
struct Tested {
    speech: (u32, f64),
    noise: (u32, f64),
    clipped: u32,
}

impl Tested {
    /// A second of speech, or it says nothing.
    const ENOUGH: u32 = 100;
    /// A voice under this is quiet, and is brought to the second.
    const QUIET: f64 = -36.0;
    const AIM: f64 = -24.0;
    /// Noise is heard over this, and less than this under the voice.
    const NOISE: f64 = -55.0;
    const MARGIN: f64 = 20.0;

    fn note(&mut self, block: &[i16], speech: bool) {
        let level = f64::from(decibels(block));
        let (count, sum) = if speech {
            self.clipped += u32::from(
                block
                    .iter()
                    .any(|sample| sample.unsigned_abs() >= i16::MAX as u16),
            );
            &mut self.speech
        } else {
            &mut self.noise
        };
        *count += 1;
        *sum += level;
    }

    /// With the microphone's `volume`, a gain, and whether noise may be
    /// taken out that isn't yet.
    fn check(&self, volume: f32, noise_left: bool) -> Option<Check> {
        let mean = |(count, sum): (u32, f64)| sum / f64::from(count.max(1));
        if self.speech.0 < Self::ENOUGH {
            return None;
        }
        let slider = |db: f64| {
            let gain = volume * 10f64.powf(db / 20.0) as f32;
            (crate::volume::to_slider(gain).round() as u32).min(crate::volume::MOST)
        };
        let (speech, noise) = (mean(self.speech), mean(self.noise));
        Some(if self.clipped * 50 > self.speech.0 {
            Check::Loud {
                slider: slider(-6.0),
            }
        } else if speech < Self::QUIET {
            Check::Quiet {
                slider: slider(Self::AIM - speech),
            }
        } else if noise_left
            && self.noise.0 >= Self::ENOUGH
            && noise > Self::NOISE
            && noise > speech - Self::MARGIN
        {
            Check::Noisy
        } else {
            Check::Good
        })
    }
}

pub use crate::voice::Silence;

/// Why a microphone gives nothing: none while it gives something
/// (`no_input` false); the system's mute first, then the hardware's
/// when it gave sound before.
fn silence(
    no_input: bool,
    system: Option<crate::audio_io::SystemMute>,
    heard: bool,
) -> Option<Silence> {
    use crate::audio_io::SystemMute;
    no_input.then_some(match system {
        Some(SystemMute::Muted) => Silence::SystemMuted,
        Some(SystemMute::ZeroVolume) => Silence::SystemZeroVolume,
        None if heard => Silence::HardwareMute,
        None => Silence::NoInput,
    })
}

/// The mic test's sound, interleaved stereo, at the speakers' `volume`:
/// past full scale it goes down whole, as a call's does.
fn played_back(
    stereo: &[f32],
    volume: f32,
    peaks: &mut crate::voice_limiter::Peaks,
    out: &mut [i16],
) {
    let gain = volume * 32768.0;
    let peak = stereo.iter().fold(0f32, |most, one| most.max(one.abs())) * gain;
    let turn = peaks.take(peak, stereo.len() / 2);
    for (at, (out, sample)) in out.iter_mut().zip(stereo).enumerate() {
        let turned = turn.map_or(1.0, |turn| turn.at(at / 2));
        *out = (sample * gain * turned).clamp(-32768.0, 32767.0) as i16;
    }
}

impl GateMeter {
    /// Starts measuring `microphone`, a device id from
    /// [`crate::voice::State`], or the system default for `None`.
    /// With `listen`, plays it through `speaker` (or the default) as
    /// well, after the processing and before the gate. Tests
    /// (`test-fixtures`) open no device: it reads silence.
    pub fn start(microphone: Option<&str>, speaker: Option<&str>, listen: bool) -> Self {
        let shared = Arc::new(MeterShared {
            level: AtomicU32::new(f32::NEG_INFINITY.to_bits()),
            open: AtomicBool::new(false),
            sensitivity: AtomicU32::new(crate::noise::sensitivity().to_bits()),
            stop: AtomicBool::new(false),
            failed: AtomicBool::new(!AVAILABLE),
            playback_failed: AtomicBool::new(false),
            silent_blocks: AtomicU32::new(0),
            heard: AtomicBool::new(false),
            system_mute: std::sync::atomic::AtomicU8::new(0),
            tested: Mutex::default(),
        });
        if cfg!(feature = "test-fixtures") {
            return Self { shared };
        }
        // Hardening's Allow microphone: refused, no device is opened.
        if crate::hardening::refusal(crate::hardening::Device::Microphone).is_some() {
            shared.failed.store(true, Ordering::Relaxed);
            return Self { shared };
        }
        let microphone = microphone.map(str::to_owned);
        // Keep capture independent of the speakers and bound preview latency.
        let playback = listen.then(|| {
            let (send, receive) = mpsc::sync_channel::<[i16; BLOCK]>(4);
            let speaker = speaker.map(str::to_owned);
            let worker = shared.clone();
            let spawned = thread::Builder::new()
                .name("backcord-mic-test-playback".into())
                .spawn(move || {
                    let result = (|| -> Result<()> {
                        crate::audio_io::raise_thread_priority("mic-test");
                        // In stereo, so the test plays the microphone widened
                        // and panned as a call sends it.
                        // Speakers that are gone, or go, play on the default
                        // ones.
                        let mut output = LastingOutput::<i16>::open(
                            speaker.as_deref(),
                            "BACKCORD microphone test",
                            SAMPLE_RATE,
                            2,
                            Some(Duration::from_millis(30)),
                        )?;
                        let mut spatial = backcord_discord::spatial::Spatial::new();
                        let mut stereo = vec![0f32; BLOCK * 2];
                        let mut out = vec![0i16; BLOCK * 2];
                        let mut peaks = crate::voice_limiter::Peaks::default();
                        while !worker.stop.load(Ordering::Relaxed) {
                            match receive.recv_timeout(Duration::from_millis(50)) {
                                Ok(mut block) => {
                                    if worker.stop.load(Ordering::Relaxed) {
                                        break;
                                    }
                                    let volume = crate::volume::speakers();
                                    for (pair, sample) in stereo.chunks_exact_mut(2).zip(&mut block)
                                    {
                                        let sample = f32::from(*sample) / 32768.0;
                                        pair[0] = sample;
                                        pair[1] = sample;
                                    }
                                    spatial.process(&mut stereo);
                                    played_back(&stereo, volume, &mut peaks, &mut out);
                                    output.write(&out);
                                }
                                Err(RecvTimeoutError::Timeout) => continue,
                                Err(RecvTimeoutError::Disconnected) => break,
                            }
                        }
                        output.flush();
                        Ok(())
                    })();
                    if result.is_err() {
                        worker.playback_failed.store(true, Ordering::Relaxed);
                    }
                });
            if spawned.is_err() {
                shared.playback_failed.store(true, Ordering::Relaxed);
            }
            send
        });
        let worker = shared.clone();
        let spawned = std::thread::Builder::new()
            .name("backcord-gate-meter".into())
            .spawn(move || {
                if let Err(error) = measure(microphone.as_deref(), &worker, playback) {
                    tracing::warn!(%error, "could not measure the Discord microphone");
                    worker.failed.store(true, Ordering::Relaxed);
                }
            });
        if spawned.is_err() {
            shared.failed.store(true, Ordering::Relaxed);
        }
        Self { shared }
    }

    /// In RMS dBFS; minus infinity before the first block.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.shared.level.load(Ordering::Relaxed))
    }

    /// The sensitivity the gate is at, in dBFS: the one set, or the one it
    /// finds from the room's noise.
    pub fn sensitivity(&self) -> f32 {
        f32::from_bits(self.shared.sensitivity.load(Ordering::Relaxed))
    }

    /// What the mic test says of the voice it heard: nothing before a
    /// second of it.
    pub fn check(&self) -> Option<Check> {
        let noise_left =
            crate::noise::chosen() == crate::noise::Suppressor::Off && !crate::studio::on();
        self.shared
            .tested
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .check(crate::volume::microphone(), noise_left)
    }

    /// Whether the gate would be open, sending the microphone.
    pub fn sending(&self) -> bool {
        self.shared.open.load(Ordering::Relaxed)
    }

    /// The microphone could not be opened or stopped delivering sound.
    pub fn failed(&self) -> bool {
        self.shared.failed.load(Ordering::Relaxed)
    }

    /// The speakers playing the microphone back couldn't open, nor the
    /// default ones.
    pub fn playback_failed(&self) -> bool {
        self.shared.playback_failed.load(Ordering::Relaxed)
    }

    /// The microphone has given nothing at all for two seconds (200
    /// blocks of 10 ms), as a muted or wrong device does, which Discord's
    /// mic test says.
    pub fn no_input(&self) -> bool {
        self.shared.silent_blocks.load(Ordering::Relaxed) >= NO_INPUT_BLOCKS
    }

    /// Why the microphone gives nothing, once [`Self::no_input`] says so.
    pub fn silence(&self) -> Option<Silence> {
        let system = match self.shared.system_mute.load(Ordering::Relaxed) {
            1 => Some(crate::audio_io::SystemMute::Muted),
            2 => Some(crate::audio_io::SystemMute::ZeroVolume),
            _ => None,
        };
        silence(
            self.no_input(),
            system,
            self.shared.heard.load(Ordering::Relaxed),
        )
    }
}

impl Drop for GateMeter {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

/// Two seconds of 10 ms blocks with nothing at all: no input.
const NO_INPUT_BLOCKS: u32 = 200;

/// Frames waiting for the speakers; more than this and new ones are dropped.
const QUEUE: usize = 4;
/// What the speakers keep queued: three frames.
const SPEAKER_QUEUE: Duration = Duration::from_millis(60);
/// Roughly how late the microphone hears what the speakers played.
const ECHO_DELAY_MS: i32 = 60;
/// Blocks for which what the canceller heard before may still be heard: its
/// high-pass filter rings on, a quarter lower every 10 ms. A hiss at -11 dBFS
/// peaks at -43 dBFS 20 ms after it ends, and at -59 dBFS after these.
const ECHO_HELD: u8 = 8;
/// The strong echo reduction: for this many 10 ms blocks after the speakers
/// played voice, a microphone this many dB under them is taken for their
/// echo and turned down to this gain.
const ECHO_TAIL_BLOCKS: u32 = 25;
const ECHO_MARGIN_DB: f32 = 18.0;
const ECHO_FLOOR: f32 = 0.06;
/// Capture works in WebRTC's 10 ms blocks, which are the suppressors'
/// frames too.
const BLOCK: usize = SAMPLE_RATE as usize / 100;
const _: () = assert!(BLOCK == crate::noise::BLOCK);
/// How long a block of the microphone lasts.
const BLOCK_TIME: Duration = Duration::from_millis(10);
/// The microphone has fallen behind once this much waits to be processed:
/// past what a device's larger packets or a thread waking late leave.
const BEHIND: Duration = Duration::from_millis(40);

/// Keeps the microphone's processing up with the microphone. Each block
/// should take no longer than the 10 ms it lasts; when a busy machine holds
/// the thread up, audio waits in the microphone's buffer, and once
/// [`BEHIND`] waits, the suppressor runs lightly until it's caught up.
/// Waiting longer, the buffer overflows and the call has nothing to send,
/// which others hear as a robotic voice; a few blocks passed with their
/// noise matter less.
#[derive(Default)]
struct Pace {
    /// About how much waits in the microphone's buffer.
    waiting: Duration,
    behind: bool,
    /// Times it fell behind, blocks run lightly in all, and the most that
    /// waited since it last fell behind, for the log.
    times: u32,
    light: u32,
    most: Duration,
    /// Blocks run lightly lately, halved each minute, and the blocks since
    /// it was.
    lately: u32,
    since: u32,
}

/// Blocks run lightly in about a minute from which the suppressor is too
/// much for this computer: 5 s of them.
const STRUGGLING: u32 = 500;
/// A minute of blocks.
const MINUTE: u32 = 6000;

impl Pace {
    /// Takes how long a block's read waited and how long its processing
    /// took, and says whether the next block runs lightly. A read that waits
    /// found the buffer empty; one that doesn't took what had waited, and
    /// meanwhile the microphone went on.
    fn note(&mut self, read: Duration, took: Duration) -> bool {
        self.since += 1;
        if self.since >= MINUTE {
            self.since = 0;
            self.lately /= 2;
        }
        self.waiting = if read >= Duration::from_millis(1) {
            took
        } else {
            (self.waiting + read + took).saturating_sub(BLOCK_TIME)
        };
        if !self.behind && self.waiting >= BEHIND {
            self.behind = true;
            self.times += 1;
            self.most = self.waiting;
            tracing::debug!(
                times = self.times,
                waiting_ms = self.waiting.as_millis() as u64,
                "the Discord microphone fell behind; suppressing noise lightly until it catches up"
            );
        } else if self.behind && self.waiting < BLOCK_TIME {
            self.behind = false;
            tracing::debug!(
                times = self.times,
                light_blocks = self.light,
                most_ms = self.most.as_millis() as u64,
                "the Discord microphone caught up"
            );
        }
        if self.behind {
            self.most = self.most.max(self.waiting);
            self.light += 1;
            self.lately += 1;
        }
        self.behind
    }

    /// Whether it has fallen behind for long, lately.
    fn struggling(&self) -> bool {
        self.lately >= STRUGGLING
    }
}

/// Opens the speakers and returns them with the queue that feeds them.
/// Every played frame also goes to `reverse` for echo cancellation.
pub fn speakers(
    speaker: Option<&str>,
    reverse: SyncSender<Vec<i16>>,
) -> Result<(Speakers, SyncSender<Vec<i16>>)> {
    crate::attenuation::plays_on(speaker);
    let speaker = speaker.map(str::to_owned);
    let (frames, queue) = mpsc::sync_channel::<Vec<i16>>(QUEUE);
    let (opened, result) = mpsc::sync_channel(1);
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = stop.clone();
    let away = Arc::new(AtomicBool::new(false));
    let gone = away.clone();
    thread::Builder::new()
        .name("backcord-discord-out".into())
        .spawn(move || {
            crate::audio_io::raise_thread_priority("speakers");
            // Speakers that go away, such as Bluetooth headphones, open
            // again when they come back.
            let stream = LastingOutput::<i16>::open(
                speaker.as_deref(),
                "Discord voice",
                SAMPLE_RATE,
                CHANNELS,
                Some(SPEAKER_QUEUE),
            );
            let mut stream = match stream {
                Ok(stream) => {
                    let _ = opened.send(Ok(()));
                    stream
                }
                Err(error) => {
                    let _ = opened.send(Err(error));
                    return;
                }
            };
            // The call's ticks run on the system's clock and the speakers
            // on their own, so frames come a little faster or slower than
            // they play: 50 ppm adds 90 ms in half an hour. What came while
            // the last frame was written waits here, and a quiet frame goes
            // while more wait than the ticks' unevenness needs.
            let mut waiting = VecDeque::with_capacity(QUEUE + 1);
            let mut surplus = Surplus::default();
            while !stopped.load(Ordering::Relaxed) {
                while let Ok(frame) = queue.try_recv() {
                    waiting.push_back(frame);
                    if waiting.len() > QUEUE
                        && let Some(oldest) = waiting.pop_front()
                    {
                        recycle(oldest);
                    }
                }
                let frame = match waiting.pop_front() {
                    Some(frame) => frame,
                    None => match queue.recv_timeout(Duration::from_millis(100)) {
                        Ok(frame) => frame,
                        Err(RecvTimeoutError::Timeout) => continue,
                        Err(RecvTimeoutError::Disconnected) => break,
                    },
                };
                surplus.note(waiting.len());
                if surplus.skips(|| decibels(&frame) < SPEAKING_FLOOR) {
                    recycle(frame);
                    continue;
                }
                stream.write(&frame);
                gone.store(stream.away(), Ordering::Relaxed);
                if let Err(TrySendError::Full(frame) | TrySendError::Disconnected(frame)) =
                    reverse.try_send(frame)
                {
                    recycle(frame);
                }
            }
            stream.drain();
        })
        .context("could not start Discord speakers")?;
    result
        .recv_timeout(Duration::from_secs(5))
        .map_err(|_| anyhow!("The speakers didn't open in time."))?
        .context("Could not open your speakers. Choose another device.")?;
    Ok((Speakers { stop, away }, frames))
}

/// The microphone's processing, block by block: the chosen suppressor
/// takes out noise and hears speech, WebRTC cancels echo and filters out
/// rumble, and its volume is set.
/// The gate decides what's sent.
struct Processing {
    echo: AudioProcessingModule,
    /// What the speakers last played loudly, in RMS dBFS, how many blocks
    /// ago, and the gain the leftover echo is turned down by.
    far_level: f32,
    far_age: u32,
    echo_gain: f32,
    /// Blocks for which what it gives isn't sent, as some would be from while
    /// nothing was: they go out as they came to it.
    echo_held: u8,
    denoiser: Denoiser,
    /// A call's microphone, which nothing said while it doesn't send may
    /// leave later: the input test's sends to nobody.
    in_call: bool,
    /// The suppressor may hold sound from while nothing was sent.
    holds: bool,
    /// Blocks since it was last emptied of it, or a plug-in last came with
    /// silence made here.
    fresh: u32,
    volume: crate::mic_gain::MicGain,
    gate: Gate,
    room_noise: RoomNoise,
    /// Sends instead of the gate in push-to-talk.
    talk: crate::push_to_talk::Talk,
    /// A local microphone test is audible without a transmit key.
    preview: bool,
    /// The last block's level as the gate heard it, in RMS dBFS.
    level: f32,
    /// Which of the last pair's blocks the suppressor took for speech.
    speech: [bool; PAIR],
    samples: [[f32; BLOCK]; PAIR],
    /// The blocks a pair sends, and how many of them each block of the pair
    /// sent.
    sent: Vec<[f32; BLOCK]>,
    sent_by: [usize; PAIR],
    /// The microphone's own pitch, as Voice's Pitch sets it: the shifter
    /// works on stereo, so each block goes through it doubled.
    pitch: crate::pitch::Shifter,
    doubled: Vec<i16>,
    /// Microphone VST Plugins' chain, as this microphone runs it.
    vst: crate::microphone_vst::Chain,
}

impl Processing {
    /// Takes up `denoiser` if it's the suppressor chosen.
    fn new(denoiser: Option<Denoiser>) -> Self {
        let mut echo = AudioProcessingModule::new(true, false, true, false);
        let _ = echo.set_stream_delay_ms(ECHO_DELAY_MS);
        let chosen = crate::noise::chosen();
        Self {
            echo,
            far_level: f32::NEG_INFINITY,
            far_age: u32::MAX,
            echo_gain: 1.0,
            echo_held: 0,
            denoiser: denoiser
                .filter(|denoiser| denoiser.suppressor() == chosen)
                .unwrap_or_else(|| Denoiser::new(chosen, crate::noise::limit())),
            volume: crate::mic_gain::MicGain::default(),
            gate: Gate::default(),
            in_call: false,
            holds: false,
            fresh: u32::MAX,
            room_noise: RoomNoise::default(),
            talk: crate::push_to_talk::Talk::default(),
            preview: false,
            level: f32::NEG_INFINITY,
            speech: [false; PAIR],
            samples: [[0.0; BLOCK]; PAIR],
            sent: Vec::with_capacity(KEPT + PAIR),
            sent_by: [0; PAIR],
            pitch: crate::pitch::Shifter::default(),
            doubled: vec![0; BLOCK * 2],
            vst: crate::microphone_vst::Chain::default(),
        }
    }

    /// As [`Self::new`], for a call's microphone from an unmute to a mute.
    fn for_call(denoiser: Option<Denoiser>) -> Self {
        let mut processing = Self::new(denoiser);
        processing.in_call = true;
        processing.holds = true;
        processing.vst = crate::microphone_vst::Chain::for_call();
        processing
    }

    /// Notes what the speakers played, for echo cancellation.
    fn played(&mut self, frame: &mut [i16]) {
        if crate::noise::echo() == 0 {
            return;
        }
        let level = decibels(frame);
        if level > SPEAKING_FLOOR {
            self.far_level = level;
            self.far_age = 0;
        }
        let _ = self
            .echo
            .process_reverse_stream(frame, SAMPLE_RATE as i32, i32::from(CHANNELS));
    }

    /// Cancels the echo in 10 ms of mono microphone, in place, after the
    /// noise suppressor: noise first, then echo, as Settings' order has
    /// them. AEC3 finds the delay the suppressor adds (DeepFilterNet's
    /// 30 ms) on its own.
    fn cancel_echo(&mut self, block: &mut [i16; BLOCK]) {
        let level = crate::noise::echo();
        if level == 0 {
            return;
        }
        let came = *block;
        let _ = self.echo.process_stream(block, SAMPLE_RATE as i32, 1);
        self.far_age = self.far_age.saturating_add(1);
        if self.echo_held > 0 {
            self.echo_held -= 1;
            // The last one fades into what it gives.
            for (index, (sample, came)) in block.iter_mut().zip(came).enumerate() {
                let along = if self.echo_held == 0 {
                    (index + 1) as f32 / BLOCK as f32
                } else {
                    0.0
                };
                let (given, came) = (f32::from(*sample), f32::from(came));
                *sample = (came + (given - came) * along) as i16;
            }
        }
        if level < 2 {
            self.echo_gain = 1.0;
            return;
        }
        // What the canceller leaves: while the speakers played voice in the
        // last quarter second, a microphone much quieter than them hears
        // only their echo, and goes down; someone speaking over them is
        // louder, and passes. Down quickly, back up a little slower, on a
        // ramp across the block, so nothing clicks.
        let near = decibels(block);
        let echoing = self.far_age < ECHO_TAIL_BLOCKS && near < self.far_level - ECHO_MARGIN_DB;
        let target = if echoing { ECHO_FLOOR } else { 1.0 };
        let from = self.echo_gain;
        let step = if target < from { 0.6 } else { 0.25 };
        self.echo_gain = from + (target - from) * step;
        if from == 1.0 && self.echo_gain == 1.0 {
            return;
        }
        let length = block.len().max(1) as f32;
        let to = self.echo_gain;
        for (index, sample) in block.iter_mut().enumerate() {
            let gain = from + (to - from) * (index as f32 / length);
            *sample = (f32::from(*sample) * gain) as i16;
        }
    }

    /// Processes two blocks of mono microphone, in place: noise, then echo,
    /// then the volume, and returns the blocks to send, as f32 in full
    /// scale: none while the gate is shut, or in push-to-talk while the key is up. Push
    /// to talk and push to mute go by the key as the pair comes, and send
    /// both blocks or neither, so what's sent starts and ends with a whole
    /// pair, as the call's 20 ms frames do. `lightly`, the suppressor does
    /// only what it must, to catch up ([`Pace`]).
    fn pair(&mut self, blocks: &mut [[i16; BLOCK]; PAIR], lightly: bool) -> &[[f32; BLOCK]] {
        let chosen = crate::noise::chosen();
        if self.denoiser.suppressor() != chosen {
            tracing::info!(?chosen, "Discord microphone switches noise suppression");
            self.denoiser = Denoiser::new(chosen, crate::noise::limit());
        }
        self.denoiser.limit(crate::noise::limit());
        self.denoiser.maximum = crate::noise::maximum();
        // A push-to-mute key held sends nothing in either mode.
        let muting = crate::push_to_talk::muting();
        let talking = if crate::push_to_talk::on() {
            let (held, delay) = (
                crate::push_to_talk::held(),
                crate::push_to_talk::release_delay_ms(),
            );
            // Each block counts toward the release delay.
            let talking = [(); PAIR].map(|()| self.talk.block(held, delay));
            Some(talking.contains(&true) && !muting)
        } else {
            muting.then_some(false)
        };
        self.run(blocks, talking, lightly)
    }

    /// [`Self::pair`], sending as `talking` says: by the gate with none.
    fn run(
        &mut self,
        blocks: &mut [[i16; BLOCK]; PAIR],
        talking: Option<bool>,
        lightly: bool,
    ) -> &[[f32; BLOCK]] {
        // A key keeps the microphone from sending. What it hears then goes
        // no further than the suppressor, which forgets it before the next
        // that's sent: a plug-in that lags would give it back later.
        let kept = self.in_call && talking == Some(false);
        let again = self.holds && !kept;
        if again {
            self.denoiser.forget();
            self.echo_held = ECHO_HELD;
            self.fresh = 0;
        }
        self.holds = kept;
        for (samples, block) in self.samples.iter_mut().zip(blocks.iter()) {
            for (value, sample) in samples.iter_mut().zip(block) {
                *value = f32::from(*sample);
            }
        }
        let sent = match talking {
            None => Sent::Gated,
            Some(true) => Sent::Always,
            // DeepFilterNet silences unsent audio internally. The local
            // preview must remain audible while the transmit key is up.
            Some(false) if self.preview => Sent::Always,
            Some(false) => Sent::Never,
        };
        // The suppressor chosen takes out noise and tells the gate when you
        // speak; Off leaves the microphone as it came.
        let speech = self.denoiser.pair(&mut self.samples, sent, lightly);
        self.speech = speech;
        // Then the echo, on what the suppressor left.
        for (block, samples) in blocks.iter_mut().zip(self.samples) {
            for (sample, value) in block.iter_mut().zip(samples.iter()) {
                *sample = value.clamp(-32768.0, 32767.0) as i16;
            }
        }
        for block in blocks.iter_mut() {
            self.cancel_echo(block);
        }
        if kept {
            blocks.as_flattened_mut().fill(0);
        }
        // Then the pitch, before the gate and the volume hear the voice.
        let semitones = crate::volume::microphone_pitch();
        if semitones != 0.0 {
            for block in blocks.iter_mut() {
                for (pair, sample) in self.doubled.chunks_exact_mut(2).zip(block.iter()) {
                    pair[0] = *sample;
                    pair[1] = *sample;
                }
                self.pitch.process(&mut self.doubled, semitones);
                for (sample, pair) in block.iter_mut().zip(self.doubled.chunks_exact(2)) {
                    *sample = pair[0];
                }
            }
        }
        // Then Microphone VST Plugins' effects (`microphone_vst.rs`), so the gate
        // and the volume hear the voice as they leave it.
        let silenced = blocks.each_mut().map(|block| self.vst.process(block));
        for (samples, block) in self.samples.iter_mut().zip(blocks.iter()) {
            for (value, sample) in samples.iter_mut().zip(block) {
                *value = f32::from(*sample);
            }
        }
        // Studio mode sends the microphone as it is, music too, which the
        // room's noise would be taken from.
        let automatic = crate::noise::automatic_sensitivity() && !crate::studio::on();
        self.gate.sensitivity = crate::noise::sensitivity();
        let lag = LAG + self.vst.lag();
        self.sent.clear();
        for ((((block, samples), speech), sent_by), silenced) in blocks
            .iter_mut()
            .zip(&mut self.samples)
            .zip(speech)
            .zip(&mut self.sent_by)
            .zip(silenced)
        {
            // The gate hears the voice at its volume, as it's sent, but
            // before the volume's ramp. `samples` hold `block` as it is.
            let volume = crate::volume::microphone();
            let level = decibels(block) + 20.0 * volume.log10();
            self.level = level;
            self.volume.process(samples, volume);
            for (sample, value) in block.iter_mut().zip(samples.iter()) {
                *sample = value.clamp(-32768.0, 32767.0) as i16;
            }
            for value in samples.iter_mut() {
                *value /= 32768.0;
            }
            if silenced {
                // The plug-in starts empty: what it's late by follows.
                self.fresh = 0;
            }
            if automatic {
                // Silence made here isn't the room's, unlike what the
                // suppressor leaves of a pause.
                let made = kept || self.fresh < lag;
                self.gate.sensitivity = if made {
                    self.room_noise.last()
                } else {
                    self.room_noise.sensitivity(level, speech)
                };
            }
            self.fresh = self.fresh.saturating_add(1);
            let sent = match talking {
                Some(sending) => self.gate.pass(samples, sending),
                None => self.gate.block(samples, level, speech),
            };
            *sent_by = sent.len();
            self.sent.extend_from_slice(sent);
        }
        &self.sent
    }
}

/// Runs the microphone through a call's processing for [`GateMeter`]
/// until it stops. The level falls 90 dB a second, as the input menu's
/// does, and rises at once.
fn measure(
    microphone: Option<&str>,
    shared: &MeterShared,
    playback: Option<SyncSender<[i16; BLOCK]>>,
) -> Result<()> {
    if playback.is_some() {
        crate::audio_io::raise_capture_priority();
    }
    let mut stream = open_microphone(microphone)?;
    let mut processing = Processing::new(None);
    processing.preview = playback.is_some();
    let mut blocks = [[0i16; BLOCK]; PAIR];
    let mut shown = f32::NEG_INFINITY;
    let mut silent = 0u32;
    // When to ask the system next why it's silent: as it's found so, then
    // each second it stays so.
    let mut ask_at = NO_INPUT_BLOCKS;
    while !shared.stop.load(Ordering::Relaxed) {
        for block in &mut blocks {
            stream.read(block);
            // Nothing at all from the device, as a muted or wrong one
            // gives, before the processing makes its own quiet.
            silent = if block.iter().all(|sample| *sample == 0) {
                silent.saturating_add(1)
            } else {
                0
            };
        }
        processing.pair(&mut blocks, false);
        // Heard even in push to talk, or with the gate shut.
        if let Some(playback) = &playback
            && !shared.stop.load(Ordering::Relaxed)
        {
            for block in &blocks {
                let _ = playback.try_send(*block);
            }
            let mut tested = shared
                .tested
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for (block, speech) in blocks.iter().zip(processing.speech) {
                tested.note(block, speech);
            }
        }
        // Why, asked before the silence shows.
        if silent == 0 {
            shared.heard.store(true, Ordering::Relaxed);
            shared.system_mute.store(0, Ordering::Relaxed);
            ask_at = NO_INPUT_BLOCKS;
        } else if silent >= ask_at {
            let why = match crate::audio_io::system_mute(microphone) {
                Some(crate::audio_io::SystemMute::Muted) => 1,
                Some(crate::audio_io::SystemMute::ZeroVolume) => 2,
                None => 0,
            };
            shared.system_mute.store(why, Ordering::Relaxed);
            ask_at = silent.saturating_add(100);
        }
        shared.silent_blocks.store(silent, Ordering::Relaxed);
        // Two blocks' fall.
        shown = processing.level.max(shown - 1.8);
        shared.level.store(shown.to_bits(), Ordering::Relaxed);
        shared
            .sensitivity
            .store(processing.gate.sensitivity.to_bits(), Ordering::Relaxed);
        shared
            .open
            .store(processing.gate.is_open(), Ordering::Relaxed);
    }
    Ok(())
}

/// Opens the microphone on `thread` and sends its processed audio while
/// someone talks: the track plays while the gate is open and pauses
/// otherwise, so Discord shows speaking only during speech.
pub fn capture(
    thread: &MicrophoneThread,
    microphone: Option<&str>,
    reverse: Reverse,
    out: Microphone,
    track: Track,
) -> Result<Capture> {
    let (opened, result) = mpsc::sync_channel(1);
    let stop = Arc::new(AtomicBool::new(false));
    let talking = Arc::new(AtomicBool::new(false));
    let trouble = Arc::new(Trouble::default());
    thread.start(CaptureRequest {
        microphone: microphone.map(str::to_owned),
        reverse,
        out,
        track: track.clone(),
        stop: stop.clone(),
        talking: talking.clone(),
        trouble: trouble.clone(),
        opened,
    })?;
    result
        .recv_timeout(Duration::from_secs(5))
        .map_err(|_| {
            // It may have opened this very moment, its answer unread:
            // nothing else would ever stop it.
            stop.store(true, Ordering::Relaxed);
            anyhow!("The microphone didn't open in time.")
        })?
        .context("Could not open your microphone. Check permissions or choose another device.")?;
    Ok(Capture {
        stop,
        talking,
        trouble,
        track,
    })
}

impl CaptureRequest {
    /// Captures until stopped, with what the capture before `carried`, its
    /// suppressor if it's still the one chosen, and returns what this one
    /// leaves, or `carried` if the microphone didn't open.
    fn run(self, carried: Option<Carried>) -> Option<Carried> {
        let mut stream = match open_microphone(self.microphone.as_deref()) {
            // The caller gave up waiting: nothing would ever stop this capture.
            Ok(stream) if self.opened.send(Ok(())).is_err() => {
                drop(stream);
                return carried;
            }
            Ok(stream) => stream,
            Err(error) => {
                let _ = self.opened.send(Err(error));
                return carried;
            }
        };
        // The modules aren't Send, so they live on this thread.
        let (denoiser, room_noise, returns) = match carried {
            Some(carried) if carried.microphone == self.microphone => {
                (carried.denoiser, carried.room_noise, carried.returns)
            }
            carried => (
                carried.and_then(|carried| carried.denoiser),
                RoomNoise::default(),
                0,
            ),
        };
        let mut processing = Processing::for_call(denoiser);
        processing.room_noise = room_noise;
        // A capture that panicked holding the receiver leaves it as it was:
        // the next one takes it on rather than panicking too.
        let reverse = self
            .reverse
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // Drop what played before the microphone opened.
        while let Ok(played) = reverse.try_recv() {
            recycle(played);
        }
        let mut blocks = [[0i16; BLOCK]; PAIR];
        let mut pace = Pace::default();
        let mut lightly = false;
        let mut quiet = Quiet {
            returns,
            ..Quiet::default()
        };
        let mut clipping = Clipping::default();
        while !self.stop.load(Ordering::Relaxed) {
            // Each block's read, and the time after it until the next read.
            let mut times = [(Duration::ZERO, Instant::now()); PAIR];
            for (block, time) in blocks.iter_mut().zip(&mut times) {
                let reading = Instant::now();
                stream.read(block);
                let read = Instant::now();
                while let Ok(mut played) = reverse.try_recv() {
                    processing.played(&mut played);
                    recycle(played);
                }
                *time = (read - reading, read);
                // Before the processing makes its own quiet.
                let empty = block.iter().all(|sample| *sample == 0);
                let why = quiet.note(empty, || {
                    crate::audio_io::system_mute(self.microphone.as_deref())
                });
                let at = why.and_then(|why| SILENCES.iter().position(|one| *one == why));
                self.trouble
                    .silence
                    .store(at.map_or(0, |at| at as u32 + 1), Ordering::Relaxed);
            }
            self.trouble.away.store(stream.away(), Ordering::Relaxed);
            // What the track and the ring last showed, not the gate's own
            // state: the gate can close in the pair's second block while
            // that pair still sends the first, and going by it would skip
            // the pause, leaving the ring lit.
            let was_open = self.talking.load(Ordering::Relaxed);
            backcord_discord::level::MICROPHONE_IN
                .note(backcord_discord::level::dbfs_i16(blocks.as_flattened()));
            // At full scale as it comes from the microphone, or once turned
            // up: the processing changes the blocks in place.
            let hint = crate::volume::clip_hint();
            let mut full = [false; PAIR];
            if hint {
                full = std::array::from_fn(|at| Clipping::full(&blocks[at]));
            }
            let sent = backcord_discord::timing::time("microphone processing", || {
                processing.pair(&mut blocks, lightly)
            });
            if !sent.is_empty() {
                backcord_discord::level::MICROPHONE_OUT.note(backcord_discord::level::dbfs(
                    sent.as_flattened().iter().copied(),
                ));
            }
            // The gate sends while it's open.
            let open = !sent.is_empty();
            if open {
                crate::attenuation::spoke(true);
            }
            if open != was_open {
                self.talking.store(open, Ordering::Relaxed);
                let _ = if open {
                    self.out.clear();
                    self.track.play()
                } else {
                    self.track.pause()
                };
            }
            for samples in sent {
                crate::clips::push_voice(samples);
                self.out.push(samples);
            }
            self.out.set_late(processing.gate.late * BLOCK);
            if hint {
                for (full, block) in full.iter_mut().zip(&blocks) {
                    *full |= Clipping::full(block);
                }
                // What the gate keeps isn't heard by anyone.
                let full = full.iter().filter(|full| open && **full).count() as u8;
                self.trouble
                    .clipping
                    .store(clipping.note(full), Ordering::Relaxed);
            } else if self.trouble.clipping.swap(false, Ordering::Relaxed) {
                clipping = Clipping::default();
            }
            let [(first_read, first), (second_read, second)] = times;
            pace.note(first_read, second - first - second_read);
            lightly = pace.note(second_read, second.elapsed());
            self.trouble.struggling.store(
                pace.struggling()
                    && processing.denoiser.suppressor() == crate::noise::Suppressor::DeepFilterNet,
                Ordering::Relaxed,
            );
        }
        self.talking.store(false, Ordering::Relaxed);
        let _ = self.track.pause();
        // Closed before the plug-ins are silenced, which may take a moment.
        drop(stream);
        Some(Carried {
            microphone: self.microphone,
            denoiser: Some(processing.denoiser),
            room_noise: processing.room_noise,
            returns: quiet.returns,
        })
    }
}

/// Runs a recording through the microphone's processing: raw mono 16-bit
/// 48 kHz from `BACKCORD_AUDIO_IN`, written processed to `BACKCORD_AUDIO_OUT`, and
/// what was sent to `BACKCORD_AUDIO_SENT`, with silence where the gate was
/// closed. `BACKCORD_SUPPRESSOR` chooses the suppressor (`rnnoise`, `off`), and
/// `BACKCORD_NOISE_LIMIT` limits its attenuation, in dB. `BACKCORD_AUDIO_FAR`, raw
/// mono 16-bit 48 kHz as long as the input, is what the speakers played,
/// for echo cancellation, given a 20 ms stereo frame at a time as a call
/// gives it; then `BACKCORD_AUDIO_ECHOED` gets the microphone with only echo
/// cancelled.
/// `BACKCORD_PUSH_TO_TALK`, a byte for each block, not 0 while the key is
/// down, puts the microphone in push-to-talk.
#[test]
#[ignore = "needs BACKCORD_AUDIO_IN and BACKCORD_AUDIO_OUT"]
fn processes_a_recording() {
    if let Ok(name) = std::env::var("BACKCORD_SUPPRESSOR") {
        crate::noise::set(serde_json::from_value(name.into()).unwrap());
    }
    if let Ok(limit) = std::env::var("BACKCORD_NOISE_LIMIT") {
        crate::noise::set_limit(limit.parse().unwrap());
    }
    if std::env::var("BACKCORD_DECLICK").is_ok_and(|value| value == "off") {
        crate::noise::set_declick(false);
    }
    let input = std::fs::read(std::env::var("BACKCORD_AUDIO_IN").unwrap()).unwrap();
    let read = |name| -> Vec<i16> {
        std::fs::read(std::env::var(name).unwrap())
            .unwrap()
            .chunks_exact(2)
            .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
            .collect()
    };
    let far = std::env::var("BACKCORD_AUDIO_FAR")
        .is_ok()
        .then(|| read("BACKCORD_AUDIO_FAR"));
    let keys = std::env::var("BACKCORD_PUSH_TO_TALK")
        .ok()
        .map(|path| std::fs::read(path).unwrap());
    crate::push_to_talk::set_on(keys.is_some());
    // The same echo cancellation alone, to hear what it leaves.
    let mut echo = AudioProcessingModule::new(true, false, true, false);
    let mut echoed = Vec::new();
    let mut processing = Processing::new(None);
    let (mut processed, mut sent) = (Vec::new(), Vec::new());
    let (mut opened, mut blocks, mut was_open) = (0, 0, false);
    let mut took = std::time::Duration::ZERO;
    for bytes in input.chunks_exact(PAIR * BLOCK * 2) {
        let mut pair = [[0i16; BLOCK]; PAIR];
        for (sample, bytes) in pair
            .as_flattened_mut()
            .iter_mut()
            .zip(bytes.chunks_exact(2))
        {
            *sample = i16::from_le_bytes([bytes[0], bytes[1]]);
        }
        for (index, block) in pair.iter_mut().enumerate() {
            let at = blocks as usize + index;
            if let Some(far) = &far
                && at.is_multiple_of(2)
            {
                let start = at * BLOCK;
                let mut frame: Vec<i16> = far[start.min(far.len())..(start + FRAME).min(far.len())]
                    .iter()
                    .flat_map(|sample| [*sample, *sample])
                    .collect();
                frame.resize(FRAME * 2, 0);
                processing.played(&mut frame.clone());
                let _ = echo.process_reverse_stream(&mut frame, SAMPLE_RATE as i32, 2);
                let mut alone = *block;
                let _ = echo.process_stream(&mut alone, SAMPLE_RATE as i32, 1);
                echoed.extend(alone);
            } else if far.is_some() {
                let mut alone = *block;
                let _ = echo.process_stream(&mut alone, SAMPLE_RATE as i32, 1);
                echoed.extend(alone);
            }
        }
        // The key as the pair's last block comes, as the microphone's
        // thread reads it.
        if let Some(keys) = &keys {
            let last = blocks as usize + PAIR - 1;
            crate::push_to_talk::hold(keys.get(last).is_some_and(|key| *key != 0));
        }
        let started = std::time::Instant::now();
        let out = processing.pair(&mut pair, false).to_vec();
        took += started.elapsed();
        // A block that sent something found the gate open.
        for (index, &count) in processing.sent_by.iter().enumerate() {
            let at = (blocks as usize + index) as f32 / 100.0;
            if count > 0 && !was_open {
                opened += 1;
                println!("opened at {at:.2} s, sending {count} blocks");
            }
            if count == 0 && was_open {
                println!("closed at {at:.2} s");
            }
            was_open = count > 0;
        }
        blocks += PAIR as u32;
        processed.extend(
            pair.as_flattened()
                .iter()
                .flat_map(|sample| sample.to_le_bytes()),
        );
        // Silence where a block sent nothing, so the file keeps time.
        let mut out = out.iter();
        for &count in &processing.sent_by {
            if count == 0 {
                sent.extend(std::iter::repeat_n(0u8, BLOCK * 2));
            }
            for samples in out.by_ref().take(count) {
                sent.extend(samples.iter().flat_map(|value| {
                    ((value * 32768.0).clamp(-32768.0, 32767.0) as i16).to_le_bytes()
                }));
            }
        }
    }
    println!(
        "{blocks} blocks, the gate opened {opened} times, {:?} a block",
        took / blocks
    );
    std::fs::write(std::env::var("BACKCORD_AUDIO_OUT").unwrap(), processed).unwrap();
    if let Ok(path) = std::env::var("BACKCORD_AUDIO_SENT") {
        std::fs::write(path, sent).unwrap();
    }
    if let Ok(path) = std::env::var("BACKCORD_AUDIO_ECHOED") {
        let bytes: Vec<u8> = echoed
            .iter()
            .flat_map(|sample| sample.to_le_bytes())
            .collect();
        std::fs::write(path, bytes).unwrap();
    }
}

/// Opens the microphone, mono in 10 ms blocks, to open again if it goes
/// away and comes back.
pub(crate) fn open_microphone(microphone: Option<&str>) -> Result<LastingInput<i16>> {
    LastingInput::open(
        microphone,
        "Discord microphone",
        SAMPLE_RATE,
        1,
        Duration::from_millis(10),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The mic test's silence says why, as Discord's notices: the
    /// system's mute, then a hardware switch once it had heard sound.
    #[test]
    fn a_silent_microphone_says_why() {
        use crate::audio_io::SystemMute;
        assert_eq!(silence(false, Some(SystemMute::Muted), true), None);
        assert_eq!(
            silence(true, Some(SystemMute::Muted), true),
            Some(Silence::SystemMuted)
        );
        assert_eq!(
            silence(true, Some(SystemMute::ZeroVolume), false),
            Some(Silence::SystemZeroVolume)
        );
        assert_eq!(silence(true, None, true), Some(Silence::HardwareMute));
        assert_eq!(silence(true, None, false), Some(Silence::NoInput));
    }

    /// In a call it waits 5 s, asking the system why now and then, and 15 s
    /// where the system knows nothing; a microphone with a noise gate of its
    /// own is never taken for a muted one.
    #[test]
    fn a_calls_silent_microphone_says_why_after_a_while() {
        use crate::audio_io::SystemMute;
        let mut quiet = Quiet::default();
        let mut asked = 0;
        for _ in 1..CALL_SYSTEM {
            assert_eq!(quiet.note(true, || None), None);
        }
        for _ in 0..ASK_EVERY {
            let why = quiet.note(true, || {
                asked += 1;
                Some(SystemMute::Muted)
            });
            assert_eq!(why, Some(Silence::SystemMuted));
        }
        assert_eq!(asked, 1, "not on every block");
        // Unmuted in Windows, and still nothing.
        for _ in CALL_SYSTEM + ASK_EVERY..CALL_GUESS {
            assert_eq!(quiet.note(true, || None), None);
        }
        assert_eq!(quiet.note(true, || None), Some(Silence::NoInput));
        // It speaks, then its switch goes on.
        assert_eq!(quiet.note(false, || None), None);
        for _ in 1..CALL_GUESS {
            assert_eq!(quiet.note(true, || None), None);
        }
        assert_eq!(quiet.note(true, || None), Some(Silence::HardwareMute));
        assert_eq!(quiet.note(false, || None), None);
        // One that gives nothing between words.
        for _ in 0..GATED_TIMES {
            for _ in 0..GATED_BLOCKS {
                assert_eq!(quiet.note(true, || None), None);
            }
            assert_eq!(quiet.note(false, || None), None);
        }
        for _ in 0..2 * CALL_GUESS {
            assert_eq!(quiet.note(true, || None), None);
        }
    }

    /// The automatic sensitivity: as low as it goes in a quiet room, over a
    /// fan's hum in a loud one, unmoved by speech, and back down soon after.
    #[test]
    fn the_automatic_sensitivity_follows_the_rooms_noise() {
        let mut room = RoomNoise::default();
        for _ in 0..100 {
            assert_eq!(room.sensitivity(-100.0, false), AUTOMATIC_LOWEST);
        }
        for _ in 0..500 {
            assert_eq!(room.sensitivity(-20.0, true), AUTOMATIC_LOWEST, "speech");
        }
        // A keystroke, 50 ms, hardly moves it.
        for _ in 0..5 {
            assert_eq!(room.sensitivity(-35.0, false), AUTOMATIC_LOWEST);
        }
        let mut found = 0.0;
        for _ in 0..1000 {
            found = room.sensitivity(-55.0, false);
        }
        assert!((found - (-55.0 + OVER_NOISE)).abs() < 1.0, "{found}");
        for _ in 0..2000 {
            found = room.sensitivity(-20.0, false);
        }
        assert_eq!(found, AUTOMATIC_HIGHEST, "never over a quiet voice");
        for _ in 0..100 {
            found = room.sensitivity(-100.0, false);
        }
        assert_eq!(found, AUTOMATIC_LOWEST);
    }

    /// The mic test's words: nothing before enough speech, then what's
    /// wrong and the slider that puts it right.
    #[test]
    fn the_mic_test_says_whats_wrong_with_a_voice() {
        // Square waves: their level is their height.
        let block = |db: f32| [(10f32.powf(db / 20.0) * 32768.0).min(32767.0) as i16; BLOCK];
        let heard = |speech: f32, noise: f32| {
            let mut tested = Tested::default();
            for _ in 0..200 {
                tested.note(&block(speech), true);
                tested.note(&block(noise), false);
            }
            tested
        };
        assert_eq!(Tested::default().check(1.0, true), None);
        assert_eq!(heard(-24.0, -70.0).check(1.0, true), Some(Check::Good));
        assert_eq!(heard(-24.0, -35.0).check(1.0, true), Some(Check::Noisy));
        assert_eq!(heard(-24.0, -35.0).check(1.0, false), Some(Check::Good));
        let Some(Check::Loud { slider }) = heard(0.0, -70.0).check(1.0, true) else {
            panic!("it distorts");
        };
        assert!(slider < 100);
        let Some(Check::Quiet { slider }) = heard(-40.0, -70.0).check(1.0, true) else {
            panic!("it's quiet");
        };
        assert!(slider > 200 && slider <= crate::volume::MOST);
    }

    /// Two people, one quiet and one loud, come closer, slowly and only so
    /// far; a pause changes neither.
    #[test]
    fn voices_are_evened_out_slowly_and_only_so_far() {
        let frame = |db: f32| vec![(10f32.powf(db / 20.0) * 32768.0) as i16; FRAME_SAMPLES];
        let (mut quiet, mut loud) = (Leveler::default(), Leveler::default());
        assert_eq!(quiet.next(&frame(-40.0)), 1.0, "as it comes at first");
        for _ in 0..50 {
            quiet.next(&frame(-40.0));
        }
        assert!(quiet.gain > 0.0 && quiet.gain < 2.0, "slowly");
        for _ in 0..500 {
            quiet.next(&frame(-40.0));
            loud.next(&frame(-10.0));
        }
        assert!((quiet.gain - Leveler::MOST).abs() < 0.1);
        assert!((loud.gain + Leveler::MOST).abs() < 0.1);
        let level = quiet.level;
        for _ in 0..500 {
            quiet.next(&frame(-80.0));
        }
        assert_eq!(quiet.level, level);
    }

    /// Someone quiet: the "s" and the breaths between their vowels aren't
    /// taken for the room's noise, which would then cut the vowels.
    #[test]
    fn the_automatic_sensitivity_never_rises_over_a_quiet_talker() {
        let mut room = RoomNoise::default();
        let mut gate = Gate::default();
        let block = [0.0; BLOCK];
        for word in 0..200 {
            for at in 0..30 {
                let speech = at < 20;
                let level = if speech { -50.0 } else { -42.0 };
                gate.sensitivity = room.sensitivity(level, speech);
                assert_eq!(gate.sensitivity, AUTOMATIC_LOWEST);
                gate.block(&block, level, speech);
            }
            assert!(word == 0 || gate.is_open(), "word {word}");
        }
    }

    /// Music isn't speech: at a sensitivity that stays, as studio mode has
    /// it, it's sent for as long as it plays, where the room's noise, found
    /// from it, would shut the gate.
    #[test]
    fn music_passes_a_sensitivity_that_stays() {
        let block = [0.0; BLOCK];
        let open_after = |automatic: bool| {
            let (mut room, mut gate) = (RoomNoise::default(), Gate::default());
            for _ in 0..1000 {
                if automatic {
                    gate.sensitivity = room.sensitivity(-25.0, false);
                }
                gate.block(&block, -25.0, false);
            }
            gate.is_open()
        };
        assert!(open_after(false));
        assert!(!open_after(true));
    }

    #[test]
    fn a_suppressor_behind_for_seconds_in_a_minute_is_too_much() {
        let mut pace = Pace::default();
        // One hiccup isn't.
        pace.note(5 * MS, 60 * MS);
        while pace.note(Duration::ZERO, MS) {}
        assert!(!pace.struggling());
        for _ in 0..2 * STRUGGLING {
            pace.note(Duration::ZERO, 12 * MS);
        }
        assert!(pace.struggling());
        // Caught up, it's forgotten after a few minutes.
        for _ in 0..3 * MINUTE {
            pace.note(7 * MS, 3 * MS);
        }
        assert!(!pace.struggling());
    }

    /// [`super::mix`] with everyone's volume where it was.
    fn mix(
        voices: &[(u64, &[i16])],
        volume: impl Fn(u64) -> f32,
        effects: Option<(Chosen, &mut VoiceEffects)>,
        sounds: &mut Vec<Playing>,
        speakers: f32,
        out: &mut [i16],
    ) {
        let steady = |user| Ramp::steady(volume(user));
        let mut peaks = crate::voice_limiter::Peaks::default();
        super::mix(voices, steady, effects, sounds, speakers, &mut peaks, out);
    }

    /// Someone at 200 % whose voice goes past full scale keeps their
    /// wave's shape: the top isn't cut flat. Once they're quieter it plays
    /// as loud as before.
    #[test]
    fn a_voice_over_full_scale_turns_down_whole_and_comes_back() {
        // 480 Hz, both ears alike.
        let tone = |peak: f32| {
            (0..FRAME)
                .flat_map(|at| {
                    let turn = at as f32 / 100.0 * std::f32::consts::TAU;
                    [(turn.sin() * peak) as i16; 2]
                })
                .collect::<Vec<i16>>()
        };
        let mut peaks = crate::voice_limiter::Peaks::default();
        let mut play = |voice: &[i16], volume: f32| {
            let mut out = vec![0i16; FRAME_SAMPLES];
            super::mix(
                &[(7, voice)],
                |_| Ramp::steady(volume),
                None,
                &mut Vec::new(),
                1.0,
                &mut peaks,
                &mut out,
            );
            out
        };
        let (loud, quiet) = (tone(30_000.0), tone(5_000.0));
        assert_eq!(play(&loud, 1.0), loud, "at 100 % as it comes");
        play(&loud, 2.0);
        let held = play(&loud, 2.0);
        let flat = held.iter().filter(|sample| **sample == i16::MAX).count();
        // Only each wave's very top, ten waves in both ears.
        assert!(flat <= 40, "{flat} samples cut flat");
        for (sample, whole) in held.iter().zip(&loud) {
            let expected = f32::from(*whole) * 32_767.0 / 30_000.0;
            assert!((f32::from(*sample) - expected).abs() < 40.0);
        }
        for _ in 0..100 {
            play(&quiet, 2.0);
        }
        let doubled: Vec<i16> = quiet.iter().map(|sample| sample * 2).collect();
        assert_eq!(play(&quiet, 2.0), doubled, "back up");
    }

    /// A music bot plays near full scale already: its slider over 100 %
    /// still makes it louder, all the way up, though its peaks have no room.
    #[test]
    fn a_loud_bot_follows_its_volume_all_the_way() {
        let bot = 5_050_505_050;
        backcord_discord::message::Names::default()
            .learn_user(&serde_json::json!({"id": bot.to_string(), "bot": true}));
        // Six notes and a beat every quarter of a second, pressed against
        // full scale as songs are mastered: Peaks alone left every volume
        // over 130 % the same.
        let song: Vec<Vec<i16>> = (0..50)
            .map(|frame| {
                (0..FRAME)
                    .flat_map(|at| {
                        let time = (frame * FRAME + at) as f32 / 48_000.0;
                        let note = |hz: f32| (time * hz * std::f32::consts::TAU).sin();
                        let notes: f32 = [110.0, 220.0, 331.0, 440.0, 523.0, 660.0]
                            .map(note)
                            .iter()
                            .sum();
                        let beat = (-(time % 0.25) * 12.0).exp() * note(60.0);
                        [((notes * 0.37 + beat * 1.3).tanh() * 32_000.0) as i16; 2]
                    })
                    .collect()
            })
            .collect();
        let played = |slider: f32| {
            let mut peaks = crate::voice_limiter::Peaks::default();
            let gain = Ramp::steady(crate::volume::from_slider(slider));
            let heard: Vec<i16> = song
                .iter()
                .flat_map(|voice| {
                    let mut out = vec![0i16; FRAME_SAMPLES];
                    super::mix(
                        &[(bot, voice)],
                        |_| gain,
                        None,
                        &mut Vec::new(),
                        1.0,
                        &mut peaks,
                        &mut out,
                    );
                    out
                })
                .collect();
            decibels(&heard)
        };
        let levels = [25.0, 50.0, 100.0, 150.0, 200.0, 300.0, 400.0].map(played);
        for two in levels.windows(2) {
            assert!(two[1] > two[0] + 0.2, "each step is heard: {levels:?}");
        }
        assert!(levels[6] > levels[2] + 3.0, "400 % is loud: {levels:?}");
    }

    /// The mic test at 200 % cut every loud wave flat, and a good
    /// microphone sounded broken.
    #[test]
    fn the_mic_test_over_full_scale_keeps_its_waves_shape() {
        let voice: Vec<f32> = (0..BLOCK)
            .flat_map(|at| [(at as f32 / 48.0 * std::f32::consts::TAU).sin() * 0.9; 2])
            .collect();
        let mut peaks = crate::voice_limiter::Peaks::default();
        let mut out = vec![0i16; BLOCK * 2];
        played_back(&voice, 1.0, &mut peaks, &mut out);
        assert_eq!(out[24], (voice[24] * 32768.0) as i16, "at 100 % as it is");
        for _ in 0..2 {
            played_back(&voice, 2.0, &mut peaks, &mut out);
        }
        let flat = out
            .iter()
            .filter(|one| one.unsigned_abs() >= 32_766)
            .count();
        // Only each wave's very top, twenty tops in both ears.
        assert!(flat <= 40, "{flat} samples cut flat");
    }

    #[test]
    fn a_volume_moves_without_a_step_and_0_is_silent() {
        let voice = vec![10_000i16; FRAME_SAMPLES];
        let mut gains = Gains::default();
        let mut peaks = crate::voice_limiter::Peaks::default();
        let mut frame = |volume: f32| {
            gains.follow([(7, volume)].into_iter());
            let mut out = vec![1i16; FRAME_SAMPLES];
            super::mix(
                &[(7, &voice)],
                |user| gains.ramp(user),
                None,
                &mut Vec::new(),
                1.0,
                &mut peaks,
                &mut out,
            );
            out
        };
        let step = |out: &[i16]| {
            out.chunks_exact(2)
                .map(|pair| i32::from(pair[0]))
                .collect::<Vec<_>>()
                .windows(2)
                .map(|two| (two[1] - two[0]).abs())
                .max()
                .unwrap_or(0)
        };
        assert!(frame(1.0).iter().all(|sample| *sample == 10_000), "100%");
        let down = frame(0.0);
        assert!(down[0] > 9_900, "from where it was: {}", down[0]);
        assert!(down[RAMP * 2..].iter().all(|sample| *sample == 0));
        assert!(step(&down) < 20, "no click");
        assert!(frame(0.0).iter().all(|sample| *sample == 0), "silent");
        let up = frame(2.0);
        assert!(up[0] < 100 && up[FRAME_SAMPLES - 1] == 20_000, "back");
        assert!(step(&up) < 40);
        let most = frame(crate::volume::from_slider(400.0));
        assert_eq!(most[FRAME_SAMPLES - 1], i16::MAX, "held at full scale");
        assert!(most.iter().all(|sample| *sample > 0), "never wraps round");
    }

    #[test]
    fn someone_turned_to_0_while_quiet_is_silent_from_their_first_word() {
        let mut gains = Gains::default();
        gains.follow([(7, 1.0), (8, 1.0)].into_iter());
        // 7 stops talking, and is turned to 0 meanwhile.
        gains.follow([(8, 1.0)].into_iter());
        gains.follow([(7, 0.0), (8, 0.5)].into_iter());
        assert!(gains.ramp(7).silent());
        assert_eq!(gains.ramp(8), Ramp { from: 1.0, to: 0.5 });
        assert!(gains.ramp(9).silent(), "not in the call");
    }

    #[test]
    fn a_limited_voice_leaves_nothing_behind_at_0() {
        let voice = vec![10_000i16; FRAME_SAMPLES];
        let chosen = Chosen {
            limit: Some(0.5),
            ..Chosen::default()
        };
        let mut effects = VoiceEffects::default();
        let mut out = vec![0i16; FRAME_SAMPLES];
        for ramp in [Ramp::steady(1.0), Ramp { from: 1.0, to: 0.0 }] {
            super::mix(
                &[(7, &voice)],
                |_| ramp,
                Some((chosen, &mut effects)),
                &mut Vec::new(),
                1.0,
                &mut crate::voice_limiter::Peaks::default(),
                &mut out,
            );
        }
        assert_eq!(out[FRAME_SAMPLES - 1], 0, "down before the frame ends");
    }

    #[test]
    fn mixing_adds_voices_and_clips() {
        let loud = vec![30_000i16; FRAME * 2];
        let quiet = vec![100i16; FRAME * 2];
        let as_they_come = |_| 1.0;
        let mixed = |voices: &[(u64, &[i16])], volume: &dyn Fn(u64) -> f32| {
            let mut out = vec![1i16; FRAME * 2];
            mix(voices, volume, None, &mut Vec::new(), 1.0, &mut out);
            out
        };
        assert_eq!(
            mixed(&[(1, &loud), (2, &loud), (3, &quiet)], &as_they_come)[0],
            i16::MAX
        );
        assert_eq!(mixed(&[(3, &quiet)], &as_they_come)[0], 100);
        assert!(mixed(&[], &as_they_come).iter().all(|sample| *sample == 0));
        // Each voice at its own volume.
        let chosen = |user| if user == 3 { 1.5 } else { 0.0 };
        assert_eq!(mixed(&[(1, &loud), (3, &quiet)], &chosen)[0], 150);
    }

    #[test]
    fn the_limiter_holds_voices_down_and_leaves_the_soundboard() {
        let loud = vec![30_000i16; FRAME_SAMPLES];
        let ceiling = 10f32.powf(-12.0 / 20.0);
        let most = crate::voice_limiter::ceiling(ceiling);
        let mut out = vec![0i16; FRAME_SAMPLES];
        let mut effects = VoiceEffects::default();
        let chosen = Chosen {
            limit: Some(ceiling),
            ..Chosen::default()
        };
        for _ in 0..3 {
            mix(
                &[(1, &loud)],
                |_| 1.0,
                Some((chosen, &mut effects)),
                &mut Vec::new(),
                1.0,
                &mut out,
            );
            assert!(
                out.iter()
                    .all(|sample| f32::from(*sample).abs() <= most + 1.0)
            );
        }
        assert!(out.iter().all(|sample| f32::from(*sample) > most - 2.0));
        // A soundboard sound isn't limited.
        let mut sounds = vec![Playing {
            samples: vec![30_000; FRAME_SAMPLES],
            at: 0,
            volume: 1.0,
            turn: None,
            gain: None,
            waited: 0,
        }];
        mix(
            &[],
            |_| 1.0,
            Some((chosen, &mut effects)),
            &mut sounds,
            1.0,
            &mut out,
        );
        assert!(out.iter().all(|sample| *sample == 30_000));
    }

    /// A voice's noise reduction, loaded.
    fn loaded_denoised(low_latency: bool) -> Denoised {
        let mut denoised = Denoised::new(low_latency);
        while matches!(denoised.network, Network::Loading(_)) {
            std::thread::sleep(Duration::from_millis(1));
            denoised.network.poll();
        }
        assert!(matches!(denoised.network, Network::Ready(_)));
        denoised
    }

    /// `frames` of 20 ms through a voice's noise reduction, and the energy
    /// of each channel of the last ten.
    fn denoised_channels(
        denoised: &mut Denoised,
        frames: usize,
        mut next: impl FnMut() -> [i16; 2],
    ) -> [f64; 2] {
        let mut energy = [0f64; 2];
        for at in 0..frames {
            let mut frame: Vec<i16> = (0..FRAME).flat_map(|_| next()).collect();
            denoised.process(&mut frame);
            if at + 10 >= frames {
                for both in frame.chunks_exact(2) {
                    energy[0] += f64::from(both[0]).powi(2);
                    energy[1] += f64::from(both[1]).powi(2);
                }
            }
        }
        energy
    }

    #[test]
    fn noise_reduction_for_others_never_makes_stereo_mono() {
        for low_latency in [true, false] {
            let mut seed = 1u32;
            let mut noise = move || {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                ((seed >> 16) as i32 - 32_768) as i16 / 4
            };
            let mut denoised = loaded_denoised(low_latency);
            // Mono stays the same in both ears.
            let [left, right] = denoised_channels(&mut denoised, 30, || [noise(); 2]);
            assert!(left > 0.0);
            assert_eq!(left.to_bits(), right.to_bits());
            // Then only the left ear, then only the right one.
            let [left, right] = denoised_channels(&mut denoised, 40, || [noise(), 0]);
            assert!(left > right * 1000.0, "{low_latency}: {left} {right}");
            let [left, right] = denoised_channels(&mut denoised, 40, || [0, noise()]);
            assert!(right > left * 1000.0, "{low_latency}: {left} {right}");
        }
    }

    /// Two voices that come in one ear, through all that can be done to
    /// them at once: the pitch, every effect, both noise reductions, side by
    /// side, and the mix. Nothing of them gets to the other ear, in either.
    #[test]
    fn nothing_done_to_a_voice_makes_stereo_mono() {
        for (low_latency, level) in [(true, false), (false, false), (false, true)] {
            let chosen = Chosen {
                high_pass: true,
                high_pass_cutoff: crate::voice_filters::HIGH_PASS,
                gate: Some(-50.0),
                expander: Some(-40.0),
                compress: true,
                compress_preset: crate::voice_compressor::Preset::Medium,
                deess: true,
                denoise: true,
                denoise_low_latency: low_latency,
                level,
                limit: Some(0.5),
            };
            let users = [6_160_616_061u64, 6_160_616_062];
            for ear in 0..2 {
                let mut effects = VoiceEffects::default();
                for user in users {
                    effects.denoisers.insert(user, loaded_denoised(low_latency));
                }
                let mut shifter = crate::pitch::Shifter::default();
                let mut energy = [0f64; 2];
                for turn in 0..50 {
                    let voice = |loud: f32| -> Vec<i16> {
                        (0..FRAME)
                            .flat_map(|at| {
                                let sound = test_voice(turn * FRAME + at) * loud;
                                let mut both = [0i16; 2];
                                both[ear] = crate::voice_compressor::sample(sound);
                                both
                            })
                            .collect()
                    };
                    let (mut one, other) = (voice(9000.0), voice(6000.0));
                    shifter.process(&mut one, 3.0);
                    let mut out = vec![0i16; FRAME_SAMPLES];
                    mix(
                        &[(users[0], &one), (users[1], &other)],
                        |_| 1.0,
                        Some((chosen, &mut effects)),
                        &mut Vec::new(),
                        1.0,
                        &mut out,
                    );
                    for both in out.chunks_exact(2) {
                        for (energy, sample) in energy.iter_mut().zip(both) {
                            *energy += f64::from(*sample).powi(2);
                        }
                    }
                }
                let (here, there) = (energy[ear], energy[1 - ear]);
                assert!(here > 1e9, "{chosen:?}: {here} where they speak");
                assert!(here > there * 1e5, "{chosen:?}: {here}, and {there} across");
            }
        }
    }

    /// Samples in each ear's 10 ms.
    const TEN_MS: usize = FRAME / 2;

    /// Steady hiss, from -1 to 1.
    fn test_hiss(seed: &mut u32) -> f32 {
        *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (*seed >> 16) as f32 / 32_768.0 - 1.0
    }

    /// Sample `at` of a voice, from about -1 to 1: 140 Hz and what's over
    /// it, in syllables, with a pause every other second.
    fn test_voice(at: usize) -> f32 {
        let time = at as f32 / 48_000.0;
        if time as usize % 2 == 1 {
            return 0.0;
        }
        let turn = |hertz: f32| (time * hertz).fract() * std::f32::consts::TAU;
        let syllable = turn(3.0).sin().max(0.0);
        let sound: f32 = (1..=12u8)
            .map(|over| turn(140.0 * f32::from(over)).sin() / f32::from(over))
            .sum();
        sound * syllable * 0.5
    }

    /// Both ears' samples through a voice's noise reduction, `seconds` of
    /// what `next` gives for each: what went in, and what came out.
    fn through(
        low_latency: bool,
        seconds: f32,
        mut next: impl FnMut(usize) -> [f32; 2],
    ) -> [Vec<[i16; 2]>; 2] {
        let mut denoised = loaded_denoised(low_latency);
        let samples = (seconds * 50.0) as usize * FRAME;
        let came: Vec<[i16; 2]> = (0..samples)
            .map(|at| next(at).map(crate::voice_compressor::sample))
            .collect();
        let mut out = Vec::with_capacity(samples);
        for frame in came.chunks_exact(FRAME) {
            let mut frame = frame.as_flattened().to_vec();
            denoised.process(&mut frame);
            out.extend(frame.chunks_exact(2).map(|both| [both[0], both[1]]));
        }
        [came, out]
    }

    /// Each ear's RMS in each 10 ms.
    fn levels(samples: &[[i16; 2]]) -> Vec<[f32; 2]> {
        samples
            .chunks_exact(TEN_MS)
            .map(|block| {
                [0, 1].map(|ear| {
                    let energy: f32 = block.iter().map(|both| f32::from(both[ear]).powi(2)).sum();
                    (energy / TEN_MS as f32).sqrt()
                })
            })
            .collect()
    }

    /// Whoever talks from a side stays there: with a network for each ear,
    /// one let through what the other didn't, and for a moment they were
    /// heard in one ear only.
    #[test]
    fn noise_reduction_for_others_keeps_a_voice_where_it_is() {
        let came_apart = 20.0 * (0.7f32 / 0.3).log10();
        for low_latency in [true, false] {
            let mut seed = 5;
            let [_, out] = through(low_latency, 6.0, |at| {
                // 20 ms of noise ten times louder, about three times a
                // second.
                let burst = if at % 17_760 < 960 { 6000.0 } else { 600.0 };
                let sound = test_voice(at) * 12_000.0 + test_hiss(&mut seed) * burst;
                [sound * 0.7, sound * 0.3]
            });
            let mut heard = 0;
            for (block, [left, right]) in levels(&out).into_iter().enumerate() {
                // Under this the samples' own rounding counts.
                if right < 15.0 {
                    continue;
                }
                heard += 1;
                let apart = 20.0 * (left / right).log10();
                assert!(
                    (apart - came_apart).abs() < 1.0,
                    "{low_latency}, block {block}: {apart} dB apart, not {came_apart}"
                );
            }
            assert!(heard > 50, "{low_latency}: {heard} blocks heard");
        }
    }

    /// Voices mixed in one frame, whose noise goes side by side, sound as each
    /// does by itself; so does one here twice, and one whose frame was given
    /// but never taken plays nothing old after.
    #[test]
    fn noise_reduction_for_others_takes_each_voice_once() {
        let chosen = Chosen {
            denoise: true,
            ..Default::default()
        };
        let ready = |users: &[u64]| {
            let mut effects = VoiceEffects::default();
            for user in users {
                let mut one = Denoised::new(false);
                while matches!(one.network, Network::Loading(_)) {
                    std::thread::sleep(Duration::from_millis(5));
                    one.network.poll();
                }
                effects.denoisers.insert(*user, one);
            }
            effects
        };
        let frame = |index: usize, user: u64| -> Vec<i16> {
            (0..FRAME_SAMPLES)
                .map(|at| {
                    let time = (index * FRAME_SAMPLES + at / 2 * 2) as f32 / 96_000.0;
                    let tone = (time * 90.0 * user as f32).fract() - 0.5;
                    (tone * 8000.0) as i16
                })
                .collect()
        };
        let users = [1, 2, 3];
        let gain = Ramp::steady(1.0);
        let mut together = ready(&users);
        let mut alone = users.map(|user| ready(&[user]));
        for index in 0..40 {
            let frames = users.map(|user| (user, frame(index, user)));
            let mut heard = [[0f32; FRAME_SAMPLES]; 3];
            let mut expected = heard;
            let given = frames.iter().map(|(user, samples)| (*user, &samples[..]));
            together.denoise(given, false);
            for (at, (user, samples)) in frames.iter().enumerate() {
                let alone = &mut alone[at];
                // The second is bypassed once its frame was given.
                if index == 20 && *user == 2 {
                    alone.denoise([(*user, &samples[..])].into_iter(), false);
                } else {
                    // The first is here twice, while the others wait.
                    let times = if index == 30 && *user == 1 { 2 } else { 1 };
                    for _ in 0..times {
                        together.add(*user, samples, gain, &chosen, &mut heard[at]);
                        alone.add(*user, samples, gain, &chosen, &mut expected[at]);
                    }
                }
                alone.end_frame();
            }
            together.end_frame();
            assert!(heard == expected, "at {index}");
        }
        assert!(together.denoisers.values().all(|one| !one.low_latency));
    }

    /// A voice in one ear and hiss in the other: neither takes the other's
    /// sound, or goes further down than the noise reduction's limit.
    #[test]
    fn noise_reduction_for_others_keeps_each_ears_own_sound() {
        for low_latency in [true, false] {
            let mut seed = 9;
            let [came, out] = through(low_latency, 6.0, |at| {
                [test_voice(at) * 12_000.0, test_hiss(&mut seed) * 2000.0]
            });
            let (came, out) = (levels(&came), levels(&out));
            // The blocks it's behind: 31 ms, or 10.
            let behind = if low_latency { 1 } else { 3 };
            // After the first second, which the networks learn over.
            for block in 100..out.len() {
                // Each block takes in a little of those around it.
                let near = &came[block - behind - 4..(block - behind + 5).min(came.len())];
                for (ear, name) in ["voice", "hiss"].into_iter().enumerate() {
                    let most = near.iter().map(|both| both[ear]).fold(0.0, f32::max);
                    let least = near.iter().map(|both| both[ear]).fold(f32::MAX, f32::min);
                    let level = out[block][ear];
                    // 3 dB over what came, and 3 under the 20 dB taken out
                    // at the most.
                    assert!(
                        level <= most * 1.41 + 2.0 && level + 2.0 >= least * 0.07,
                        "{low_latency}, block {block}, the {name}: {level} of {least} to {most}"
                    );
                }
            }
        }
    }

    /// A voice in the right ear with faint hiss in the left is as loud as one
    /// in the left with hiss in the right: what the network heard of it kept
    /// turning round with the hiss, and the voice thinned.
    #[test]
    fn noise_reduction_for_others_hears_either_ear_alike() {
        for low_latency in [true, false] {
            let energy = |ear: usize| {
                let mut seed = 21;
                let [_, out] = through(low_latency, 5.0, |at| {
                    let mut both = [test_hiss(&mut seed) * 100.0; 2];
                    both[ear] = test_voice(at) * 12_000.0;
                    both
                });
                out.iter()
                    .map(|both| f64::from(both[ear]).powi(2))
                    .sum::<f64>()
            };
            let (left, right) = (energy(0), energy(1));
            assert!(left > 0.0);
            assert!(
                (10.0 * (right / left).log10()).abs() < 1.0,
                "{low_latency}: {right} on the right, {left} on the left"
            );
        }
    }

    /// A voice that's the same in both ears, then further from the right one,
    /// then the same again: no ear stops, starts late or steps.
    #[test]
    fn noise_reduction_for_others_goes_between_mono_and_stereo_unheard() {
        for low_latency in [true, false] {
            // Half as loud in the right ear from 2 to 4 s, reached over 20 ms.
            let right = |at: usize| {
                let over =
                    |second: usize| (at.saturating_sub(second * 48_000) as f32 / 960.0).min(1.0);
                1.0 - 0.5 * (over(2) - over(4))
            };
            let [came, out] = through(low_latency, 10.4, |at| {
                let turn = (at as f32 / 48_000.0 * 200.0).fract() * std::f32::consts::TAU;
                let sound: f32 = [1.0f32, 2.0, 3.0, 5.0]
                    .iter()
                    .map(|over| (turn * over).sin() / over)
                    .sum();
                [sound * 6000.0, sound * 6000.0 * right(at)]
            });
            let step = |samples: &[[i16; 2]], ear: usize| {
                samples
                    .windows(2)
                    .map(|two| (i32::from(two[1][ear]) - i32::from(two[0][ear])).abs())
                    .max()
                    .unwrap_or(0)
            };
            // From half a second in, past the networks' own start.
            let started = &out[24_000..];
            for ear in 0..2 {
                assert!(
                    step(started, ear) <= step(&came, ear) * 3 / 2,
                    "{low_latency}, ear {ear}: a step of {}",
                    step(started, ear)
                );
            }
            let before = levels(&came);
            for (block, [left, right]) in levels(&out).into_iter().enumerate().skip(50) {
                assert!(
                    left > before[block][0] * 0.07,
                    "{low_latency}, block {block}: {left} in the left ear"
                );
                // Around the two changes the ears are on their way.
                if !(198..212).contains(&block) && !(398..412).contains(&block) {
                    let share = if (200..400).contains(&block) {
                        0.5
                    } else {
                        1.0
                    };
                    assert!(
                        (right / left / share).log10().abs() * 20.0 < 1.0,
                        "{low_latency}, block {block}: {left} and {right}"
                    );
                }
            }
        }
    }

    /// What's the opposite in each ear, which their sum would cancel, sounds
    /// as loud as the same in both.
    #[test]
    fn noise_reduction_for_others_keeps_opposite_ears() {
        for low_latency in [true, false] {
            let energy = |sign: f32| {
                let mut seed = 13;
                let [_, out] = through(low_latency, 3.0, |at| {
                    let sound = test_voice(at) * 12_000.0 + test_hiss(&mut seed) * 300.0;
                    [sound, sound * sign]
                });
                for [left, right] in &out {
                    let right = f32::from(*right) * sign;
                    assert!((f32::from(*left) - right).abs() <= 1.0, "{left} {right}");
                }
                out.iter()
                    .map(|both| f64::from(both[0]).powi(2))
                    .sum::<f64>()
            };
            let (same, opposite) = (energy(1.0), energy(-1.0));
            assert!(same > 0.0);
            assert!(
                (10.0 * (opposite / same).log10()).abs() < 1.0,
                "{low_latency}: {opposite} for {same}"
            );
        }
    }

    #[test]
    fn a_strained_processor_is_one_that_stays_slow() {
        let mut strain = Strain::default();
        let frames = |strain: &mut Strain, count: usize, took: u64| {
            for _ in 0..count {
                strain.spent = Duration::from_millis(took);
                strain.end_frame();
            }
        };
        // Fast enough, and one long stop.
        frames(&mut strain, 500, 2);
        frames(&mut strain, 1, 400);
        assert!(!strain.on());
        // Too slow for a second.
        frames(&mut strain, 50, 12);
        assert!(strain.on());
        // Until a minute after it's fast again.
        frames(&mut strain, 2500, 1);
        assert!(strain.on());
        frames(&mut strain, 1000, 1);
        assert!(!strain.on());
    }

    #[test]
    fn a_strained_processor_gives_new_voices_the_light_noise_reduction() {
        let chosen = Chosen {
            high_pass: false,
            high_pass_cutoff: 100.0,
            gate: None,
            expander: None,
            compress: false,
            compress_preset: crate::voice_compressor::Preset::Medium,
            deess: false,
            denoise: true,
            denoise_low_latency: false,
            level: false,
            limit: None,
        };
        let mut effects = VoiceEffects::default();
        let hear = |effects: &mut VoiceEffects, user| {
            let mut sum = vec![0f32; FRAME_SAMPLES];
            effects.add(
                user,
                &[500; FRAME_SAMPLES],
                Ramp::steady(1.0),
                &chosen,
                &mut sum,
            );
            effects.denoisers[&user].low_latency
        };
        assert!(!hear(&mut effects, 91), "the one chosen");
        effects.strain.held = 100;
        assert!(!hear(&mut effects, 91), "a voice keeps the one it has");
        assert!(hear(&mut effects, 92), "a new one gets the light one");
        effects.strain.held = 0;
        assert!(hear(&mut effects, 92), "and keeps it");
        assert!(!hear(&mut effects, 93));
    }

    #[test]
    fn a_voice_that_keeps_reaching_full_scale_clips() {
        let mut block = [0i16; BLOCK];
        assert!(!Clipping::full(&block));
        block[7] = i16::MIN;
        assert!(Clipping::full(&block));
        let mut clipping = Clipping::default();
        // A shout, then nothing.
        for _ in 0..4 {
            assert!(!clipping.note(2));
        }
        for _ in 0..2000 {
            assert!(!clipping.note(0));
        }
        // Again and again, and for 20 s after.
        assert!((0..30).any(|_| clipping.note(1)));
        assert!((0..900).all(|_| clipping.note(0)));
        assert!((0..1200).any(|_| !clipping.note(0)));
    }

    #[test]
    fn every_effect_for_others_keeps_the_two_ears_apart() {
        let chosen = Chosen {
            high_pass: true,
            high_pass_cutoff: 200.0,
            gate: Some(-50.0),
            expander: Some(-44.0),
            compress: true,
            compress_preset: crate::voice_compressor::Preset::Strong,
            deess: true,
            denoise: true,
            denoise_low_latency: true,
            level: true,
            limit: Some(10f32.powf(-15.0 / 20.0)),
        };
        let mut effects = VoiceEffects::default();
        let mut energy = [0f64; 2];
        for at in 0..200usize {
            let frame: Vec<i16> = (0..FRAME)
                .flat_map(|sample| {
                    let time = (at * FRAME + sample) as f32 / SAMPLE_RATE as f32;
                    let wave = (time * 440.0 * std::f32::consts::TAU).sin();
                    [(wave * 12_000.0) as i16, 0]
                })
                .collect();
            let mut sum = vec![0f32; FRAME_SAMPLES];
            effects.add(77, &frame, Ramp::steady(1.0), &chosen, &mut sum);
            std::thread::sleep(Duration::from_millis(1));
            for both in sum.chunks_exact(2) {
                energy[0] += f64::from(both[0]).powi(2);
                energy[1] += f64::from(both[1]).powi(2);
            }
        }
        assert!(energy[0] > energy[1] * 1000.0, "{energy:?}");
    }

    #[test]
    fn bots_go_through_none_of_the_effects() {
        let mut names = backcord_discord::message::Names::default();
        names.learn_user(&serde_json::json!({"id": "4242424242", "bot": true}));
        let loud = vec![30_000i16; FRAME_SAMPLES];
        let chosen = Chosen {
            high_pass: true,
            high_pass_cutoff: crate::voice_filters::HIGH_PASS,
            gate: Some(-30.0),
            expander: Some(-20.0),
            compress: true,
            compress_preset: crate::voice_compressor::Preset::Medium,
            deess: true,
            denoise: false,
            denoise_low_latency: false,
            level: false,
            limit: Some(10f32.powf(-20.0 / 20.0)),
        };
        let mut effects = VoiceEffects::default();
        let mut out = vec![0i16; FRAME_SAMPLES];
        mix(
            &[(4_242_424_242, &loud)],
            |_| 1.0,
            Some((chosen, &mut effects)),
            &mut Vec::new(),
            1.0,
            &mut out,
        );
        assert!(out.iter().all(|sample| *sample == 30_000));
        assert!(effects.voices.is_empty());
    }

    #[test]
    fn a_bypass_skips_the_filters_and_the_compressor_but_not_the_limiter() {
        let quiet = vec![300i16; FRAME_SAMPLES];
        let chosen = Chosen {
            gate: Some(-20.0),
            compress: true,
            ..Chosen::default()
        };
        let mut effects = VoiceEffects::default();
        let mut out = vec![0i16; FRAME_SAMPLES];
        let mut run = |out: &mut Vec<i16>, chosen: Chosen| {
            mix(
                &[(5_150_515_051, &quiet)],
                |_| 1.0,
                Some((chosen, &mut effects)),
                &mut Vec::new(),
                1.0,
                out,
            );
        };
        run(&mut out, chosen);
        assert!(
            out[FRAME_SAMPLES / 2..].iter().all(|sample| *sample == 0),
            "gated"
        );
        crate::volume::bypass_effects("5150515051", true);
        run(&mut out, chosen);
        assert!(out.iter().all(|sample| *sample == 300), "as it comes");
        let loud = Chosen {
            limit: Some(10f32.powf(-60.0 / 20.0)),
            ..chosen
        };
        for _ in 0..3 {
            run(&mut out, loud);
        }
        assert!(out.iter().all(|sample| *sample <= 34), "still limited");
        crate::volume::bypass_effects("5150515051", false);
    }

    #[test]
    fn sounds_play_into_the_mix_until_they_end() {
        // A sound a frame and a half long, at half its volume and the
        // speakers' half.
        let mut sounds = vec![Playing {
            samples: vec![4000; FRAME_SAMPLES * 3 / 2],
            at: 0,
            volume: 0.5,
            turn: None,
            gain: None,
            waited: 0,
        }];
        let quiet = vec![100i16; FRAME_SAMPLES];
        let mut out = vec![0i16; FRAME_SAMPLES];
        mix(&[(3, &quiet)], |_| 1.0, None, &mut sounds, 0.5, &mut out);
        assert!(out.iter().all(|sample| *sample == 1100));
        mix(&[], |_| 1.0, None, &mut sounds, 0.5, &mut out);
        assert_eq!(out[FRAME_SAMPLES / 2 - 1], 1000);
        assert_eq!(out[FRAME_SAMPLES / 2], 0);
        assert!(sounds.is_empty(), "the sound ended");
    }

    #[test]
    fn the_gate_opens_on_speech_with_what_came_just_before() {
        let mut gate = Gate::default();
        let block = |value: f32| [value; BLOCK];
        for _ in 0..WARM_UP {
            assert!(
                gate.block(&block(0.0), -20.0, true).is_empty(),
                "warming up"
            );
        }
        for index in 0..15 {
            assert!(
                gate.block(&block(index as f32), -70.0, true).is_empty(),
                "too quiet to be speech"
            );
            assert!(!gate.is_open());
        }
        // A soft start the suppressor hears as speech opens it after a few
        // blocks, with the 100 ms before.
        let opened = 15 + OPEN_AFTER - 1;
        for index in 15..opened {
            assert!(gate.block(&block(index as f32), -50.0, true).is_empty());
        }
        let firsts: Vec<f32> = gate
            .block(&block(opened as f32), -50.0, true)
            .iter()
            .map(|samples| samples[0])
            .collect();
        assert!(gate.is_open());
        assert_eq!(
            firsts,
            (opened - BEFORE_OPENING as u32..=opened)
                .map(|index| index as f32)
                .collect::<Vec<_>>()
        );
        // Then one block at a time, through a pause shorter than the hold.
        for index in 0..GATE_HOLD - 1 {
            assert_eq!(gate.block(&block(0.0), -70.0, false).len(), 1, "{index}");
        }
        assert!(gate.block(&block(0.0), -70.0, false).is_empty());
        assert!(!gate.is_open());
        // Loud noise opens it whatever the suppressor says; quiet noise doesn't.
        assert!(gate.block(&block(0.0), -55.0, false).is_empty());
        for _ in 1..OPEN_AFTER {
            assert!(gate.block(&block(1.0), -30.0, false).is_empty());
        }
        // With the block that shut it and the quiet noise.
        assert_eq!(
            gate.block(&block(1.0), -30.0, false).len(),
            OPEN_AFTER as usize + 2
        );
    }

    /// Someone talking as they unmute: the gate opened 200 ms later with
    /// only the last 100 ms, and the word lost its start.
    #[test]
    fn a_word_said_right_after_unmuting_keeps_its_start() {
        let mut gate = Gate::default();
        let mut sent: Vec<f32> = Vec::new();
        for index in 0..40 {
            let blocks = gate.block(&[index as f32; BLOCK], -40.0, true);
            sent.extend(blocks.iter().map(|samples| samples[0]));
            assert_eq!(sent.is_empty(), index + 1 < WARM_UP + OPEN_AFTER, "{index}");
        }
        let expected: Vec<f32> = (0..KEPT as u32).map(|index| index as f32).collect();
        assert_eq!(sent[..KEPT], expected);
    }

    /// The word kept whole goes out 220 ms late: the voice after it is soon
    /// back to the usual 100 ms, at once where there's a pause.
    #[test]
    fn a_word_kept_whole_doesnt_leave_the_voice_late() {
        // How far behind the voice is after each block, with a pause of
        // `pause` blocks after each word of 30.
        let behind = |pause: u32| -> Vec<usize> {
            let mut gate = Gate::default();
            let mut sent = 0;
            (0..600)
                .map(|index| {
                    let level = if index % (30 + pause) < 30 {
                        -30.0
                    } else {
                        -75.0
                    };
                    let blocks = gate.block(&[0.5; BLOCK], level, true);
                    assert!(blocks.iter().flatten().all(|sample| *sample == 0.5));
                    sent += blocks.len();
                    index as usize + 1 - sent
                })
                .collect()
        };
        // Sent less than came by what was let go of, 12 blocks in all.
        let late = KEPT - 1 - BEFORE_OPENING;
        let steady = behind(0);
        assert_eq!(steady[KEPT - 1], 0, "all of it");
        assert_eq!(steady[KEPT + late * 26], late);
        assert_eq!(steady[599], late, "and no more");
        assert_eq!(behind(30)[60], late, "in the first pause");
    }

    /// Silence before the first word isn't sent only to make it late.
    #[test]
    fn the_quiet_before_the_first_word_stays_out() {
        let mut gate = Gate::default();
        let mut first = Vec::new();
        for index in 0..KEPT {
            let level = if index < 18 { -90.0 } else { -30.0 };
            let blocks = gate.block(&[index as f32; BLOCK], level, true);
            first.extend(blocks.iter().map(|samples| samples[0]));
        }
        let from = 18 - LEAD;
        let expected: Vec<f32> = (from..KEPT).map(|index| index as f32).collect();
        assert_eq!(first, expected);
    }

    /// The capture thread never waits for memory: what the gate keeps and
    /// sends has its room from the start.
    #[test]
    fn the_gate_has_room_for_all_it_keeps() {
        let mut gate = Gate::default();
        let (before, sent) = (gate.before.capacity(), gate.sent.capacity());
        for _ in 0..200 {
            gate.block(&[0.0; BLOCK], -30.0, true);
        }
        assert_eq!(
            (gate.before.capacity(), gate.sent.capacity()),
            (before, sent)
        );
    }

    /// A call's microphone through a plug-in 300 ms late, with no
    /// suppressor.
    fn laggard_call() -> Processing {
        let mut processing = Processing::for_call(None);
        processing.denoiser = Denoiser::new(crate::noise::Suppressor::Off, 100.0);
        let plugin = crate::microphone_vst::tests::laggard();
        processing.vst = crate::microphone_vst::tests::call_through(&plugin);
        processing
    }

    /// What's said with push-to-talk's key up, or push-to-mute's down, went
    /// into a plug-in that lags and out into the call at the next word; and
    /// the echo canceller's filter went on ringing with it into that word.
    #[test]
    fn what_a_key_keeps_back_never_goes_out_later() {
        let mut processing = laggard_call();
        let mut seed = 5u32;
        for _ in 0..40 {
            let mut blocks = [[0i16; BLOCK]; PAIR];
            for sample in blocks.as_flattened_mut() {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                *sample = (seed >> 16) as i16 / 2;
            }
            assert!(processing.run(&mut blocks, Some(false), false).is_empty());
        }
        for pair in 0..40 {
            let mut blocks = [[0i16; BLOCK]; PAIR];
            let sent = processing.run(&mut blocks, Some(true), false);
            assert_eq!(sent.len(), PAIR);
            let loudest = sent
                .as_flattened()
                .iter()
                .fold(0f32, |most, sample| most.max(sample.abs()));
            assert!(loudest < 0.002, "pair {pair}: {loudest}");
        }
    }

    /// Nor does what's said as the key goes down lose its start.
    #[test]
    fn a_word_starts_with_the_key() {
        let mut processing = laggard_call();
        processing.run(&mut [[0; BLOCK]; PAIR], Some(false), false);
        // The plug-in gives the word's first pair 15 pairs later.
        let mut first = 0f32;
        for pair in 0..=15 {
            let mut blocks = [[0i16; BLOCK]; PAIR];
            for (at, sample) in blocks.as_flattened_mut().iter_mut().enumerate() {
                *sample = if at % 48 < 24 { 8000 } else { -8000 };
            }
            let sent = processing.run(&mut blocks, Some(true), false);
            if pair == 15 {
                first = sent[0]
                    .iter()
                    .fold(0f32, |most, sample| most.max(sample.abs()));
            }
        }
        assert!(first > 0.1, "{first}");
    }

    /// The automatic sensitivity, on until dropped, for one test at a time:
    /// the setting is every test's.
    struct Automatic {
        _one: std::sync::MutexGuard<'static, ()>,
    }

    impl Automatic {
        fn on() -> Self {
            static ONE: Mutex<()> = Mutex::new(());
            let _one = ONE
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            crate::noise::set_automatic_sensitivity(true);
            crate::studio::set(false);
            Self { _one }
        }
    }

    impl Drop for Automatic {
        fn drop(&mut self) {
            crate::noise::set_automatic_sensitivity(false);
        }
    }

    /// The suppressor leaves nothing of a pause, and the sensitivity comes
    /// down with it: it stayed where a noise that ended had put it.
    #[test]
    fn a_pause_of_nothing_brings_the_sensitivity_down() {
        let _automatic = Automatic::on();
        let mut processing = laggard_call();
        processing.room_noise.level = AUTOMATIC_HIGHEST;
        let quiet = |processing: &mut Processing, talking| {
            processing.run(&mut [[0; BLOCK]; PAIR], talking, false);
            processing.room_noise.level
        };
        // Silence made here doesn't.
        assert_eq!(quiet(&mut processing, Some(false)), AUTOMATIC_HIGHEST);
        assert_eq!(quiet(&mut processing, None), AUTOMATIC_HIGHEST);
        for _ in 0..50 {
            quiet(&mut processing, None);
        }
        assert!(processing.room_noise.last() == AUTOMATIC_LOWEST);
    }

    /// Nor does the silence a call sends while the call before still has a
    /// plug-in, and the plug-in's own lag after that.
    #[test]
    fn silence_made_for_a_plugin_isnt_the_rooms() {
        let _automatic = Automatic::on();
        let plugin = crate::microphone_vst::tests::laggard();
        let mut before = crate::microphone_vst::tests::call_through(&plugin);
        assert!(!before.process(&mut [0; BLOCK]), "it has it");
        let mut processing = laggard_call();
        processing.vst = crate::microphone_vst::tests::call_through(&plugin);
        processing.room_noise.level = AUTOMATIC_HIGHEST;
        let quiet = |processing: &mut Processing, pairs| {
            for _ in 0..pairs {
                processing.run(&mut [[0; BLOCK]; PAIR], None, false);
            }
            processing.room_noise.level
        };
        // Longer than the lag after an unmute.
        assert_eq!(quiet(&mut processing, 40), AUTOMATIC_HIGHEST);
        drop(before);
        assert_eq!(quiet(&mut processing, 15), AUTOMATIC_HIGHEST);
        quiet(&mut processing, 60);
        assert!(processing.room_noise.last() == AUTOMATIC_LOWEST);
    }

    #[test]
    fn a_click_alone_doesnt_open_the_gate() {
        let mut gate = Gate::default();
        let block = [0.0; BLOCK];
        for _ in 0..WARM_UP {
            gate.block(&block, -100.0, false);
        }
        // Blocks taken for speech, or loud ones, one fewer than open it, then
        // quiet.
        for (level, speech) in [(-40.0, true), (-20.0, false)] {
            for _ in 1..OPEN_AFTER {
                assert!(gate.block(&block, level, speech).is_empty());
            }
            assert!(gate.block(&block, -70.0, false).is_empty());
            assert!(!gate.is_open());
        }
    }

    #[test]
    fn the_sensitivity_sets_how_loud_sound_must_be_to_open_the_gate() {
        let mut gate = Gate {
            sensitivity: -30.0,
            ..Gate::default()
        };
        let block = [0.0; BLOCK];
        for _ in 0..WARM_UP {
            gate.block(&block, -100.0, false);
        }
        // Enough blocks of each to open it. Speech must be louder than the
        // sensitivity, and other sounds 18 dB louder still.
        let opens = |gate: &mut Gate, level, speech| {
            for _ in 1..OPEN_AFTER {
                gate.block(&block, level, speech);
            }
            !gate.block(&block, level, speech).is_empty()
        };
        assert!(!opens(&mut gate, -35.0, true));
        assert!(!opens(&mut gate, -15.0, false));
        assert!(opens(&mut gate, -25.0, true));
        let mut gate = Gate {
            sensitivity: -30.0,
            ..Gate::default()
        };
        for _ in 0..WARM_UP {
            gate.block(&block, -100.0, false);
        }
        assert!(opens(&mut gate, -10.0, false));
    }

    /// Joins the fake Discord's Lounge, unmutes, and beeps where the
    /// microphone hears it: the call sends Opus that isn't silence and says
    /// it's speaking. Needs `bun testing/fake_discord.ts`,
    /// `BACKCORD_DISCORD_TEST_SERVER`, and a sound server whose default input
    /// hears its default output, such as a private PulseAudio of null sinks,
    /// or Wine on one.
    #[test]
    #[ignore = "needs testing/fake_discord.ts, BACKCORD_DISCORD_TEST_SERVER, BACKCORD_TEST_AUDIO and sound devices"]
    fn a_call_sends_what_the_microphone_hears() {
        // A beep isn't speech, but it's loud enough to open the gate anyway
        // with the suppressor off, which would take a steady tone out.
        crate::noise::set(crate::noise::Suppressor::Off);
        let call = in_the_lounge(async |server| {
            tokio::task::spawn_blocking(beep).await.unwrap();
            tokio::time::sleep(Duration::from_millis(500)).await;
            newest(&spoken(server))
        });
        assert_eq!(call["undecryptable"], 0);
        assert!(call["voiced"].as_u64().unwrap() > 50, "too little was sent");
        // Once the beeps stop, it says it stopped, as Discord's clients do.
        assert_eq!(call["spoke"], true, "it should say it's speaking");
    }

    /// As [`a_call_sends_what_the_microphone_hears`], in push-to-talk: beeps
    /// with the key up send nothing, and with it held they're sent, and the
    /// call says it's speaking until the key comes up. Run it alone, with
    /// `--exact`: it turns push-to-talk on for the process.
    #[test]
    #[ignore = "needs testing/fake_discord.ts, BACKCORD_DISCORD_TEST_SERVER, BACKCORD_TEST_AUDIO and sound devices"]
    fn push_to_talk_sends_only_while_the_key_is_held() {
        crate::noise::set(crate::noise::Suppressor::Off);
        crate::push_to_talk::set_on(true);
        crate::push_to_talk::set_release_delay(crate::push_to_talk::DEFAULT_RELEASE_DELAY);
        let (up, held) = in_the_lounge(async |server| {
            tokio::task::spawn_blocking(beep).await.unwrap();
            tokio::time::sleep(Duration::from_millis(500)).await;
            let up = newest(&spoken(server));
            crate::push_to_talk::hold(true);
            tokio::task::spawn_blocking(beep).await.unwrap();
            crate::push_to_talk::hold(false);
            tokio::time::sleep(Duration::from_millis(500)).await;
            (up, newest(&spoken(server)))
        });
        crate::push_to_talk::set_on(false);
        eprintln!("with the key up the fake heard {up}, held {held}");
        assert_eq!(
            up["voiced"].as_u64().unwrap_or(0),
            0,
            "sent with the key up"
        );
        assert_ne!(up["spoke"], true, "said it spoke with the key up");
        assert!(held["voiced"].as_u64().unwrap() > 50, "too little was sent");
        assert_eq!(held["spoke"], true, "it should say it's speaking");
        assert_eq!(held["speaking"], 0, "it should say it stopped with the key");
    }

    /// Joins the fake Discord's Lounge, unmutes, runs `during` with the
    /// fake's address, and leaves.
    fn in_the_lounge<T>(during: impl AsyncFnOnce(&str) -> T) -> T {
        use crate::voice::{Command, Phase, State};
        let server = backcord_discord::client::test_server().expect("BACKCORD_DISCORD_TEST_SERVER");
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(tokio::task::LocalSet::new().run_until(async {
            let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
            let discord =
                backcord_discord::service::Discord::start(backcord_discord::token::load().unwrap())
                    .unwrap();
            let mut online = discord.snapshots();
            tokio::time::timeout(
                Duration::from_secs(10),
                online.wait_for(|snapshot| {
                    snapshot.status == backcord_discord::service::Status::Online
                }),
            )
            .await
            .expect("the fake Discord didn't come online")
            .unwrap();
            let (commands, mut received) = tokio::sync::mpsc::unbounded_channel();
            let (snapshots, mut states) = tokio::sync::watch::channel(State::default());
            let mut state = State::default();
            let call = crate::discord_voice::call(
                &discord,
                "1400000000000000100",
                "1400000000000000103",
                &mut state,
                &mut received,
                &snapshots,
                None,
            );
            let speak = async {
                let connected = tokio::time::timeout(
                    Duration::from_secs(20),
                    states.wait_for(|state| state.phase == Phase::Connected),
                )
                .await
                .is_ok();
                assert!(
                    connected,
                    "the call didn't connect: {:?}",
                    states.borrow().error
                );
                commands.send(Command::Mute(false)).unwrap();
                let result = during(server).await;
                commands.send(Command::Leave).unwrap();
                result
            };
            tokio::pin!(call);
            // The call ending first is a failure to join.
            let result = tokio::select! {
                ended = &mut call => panic!("the call ended: {ended:?}"),
                result = speak => result,
            };
            call.await.unwrap();
            // Long enough for leaving to reach the fake before the process ends.
            tokio::time::sleep(Duration::from_millis(500)).await;
            result
        }))
    }

    /// What the fake heard from the newest call, the one with the highest
    /// SSRC.
    fn newest(sent: &serde_json::Value) -> serde_json::Value {
        eprintln!("the fake heard {sent}");
        sent.as_object()
            .unwrap()
            .iter()
            .max_by_key(|(ssrc, _)| ssrc.parse::<u32>().unwrap())
            .expect("the fake heard no call")
            .1
            .clone()
    }

    /// Two seconds of beeps on the default speakers.
    fn beep() {
        let mut output = crate::audio_io::Output::<i16>::open(
            None,
            "Test beeps",
            SAMPLE_RATE,
            1,
            Some(Duration::from_millis(60)),
        )
        .unwrap();
        let mut block = [0i16; BLOCK];
        for index in 0..200 {
            for (at, sample) in block.iter_mut().enumerate() {
                let time = (index * BLOCK + at) as f32 / SAMPLE_RATE as f32;
                let on = index % 40 < 25;
                *sample = if on {
                    (8000.0 * (time * 440.0 * std::f32::consts::TAU).sin()) as i16
                } else {
                    0
                };
            }
            output.write(&block).unwrap();
        }
        output.drain().unwrap();
    }

    /// What the fake Discord heard from each call.
    fn spoken(server: &str) -> serde_json::Value {
        use std::io::{Read, Write};
        let address = server.trim_start_matches("http://").trim_end_matches('/');
        let mut connection = std::net::TcpStream::connect(address).unwrap();
        write!(
            connection,
            "GET /_control/voice-audio HTTP/1.0\r\nHost: {address}\r\n\r\n"
        )
        .unwrap();
        let mut response = String::new();
        connection.read_to_string(&mut response).unwrap();
        let body = response.split_once("\r\n\r\n").unwrap().1;
        serde_json::from_str(body).unwrap()
    }

    #[test]
    fn hearing_tracks_who_spoke() {
        let (ended, _) = tokio::sync::mpsc::unbounded_channel();
        let hearing = Hearing::new(ended);
        let speech = vec![8_000i16; FRAME * 2];
        let hiss = vec![10i16; FRAME * 2];
        hearing.tick(&[(1, &speech), (2, &hiss)]);
        assert_eq!(hearing.speaking(), vec![1]);
    }

    /// With no speakers open, sounds waited for ever, and all burst out
    /// together once a headset was plugged in.
    #[test]
    fn sounds_wait_for_opening_speakers_but_not_for_ever() {
        let (ended, _) = tokio::sync::mpsc::unbounded_channel();
        let hearing = Hearing::new(ended);
        let waiting = || hearing.sounds.lock().unwrap().len();
        hearing.play(vec![1000; FRAME_SAMPLES], 1.0);
        for _ in 0..SOUND_WAITS {
            hearing.tick(&[]);
        }
        assert_eq!(waiting(), 1, "the speakers are opening");
        hearing.tick(&[]);
        assert_eq!(waiting(), 0);
        // Speakers that open in time play it from its start.
        hearing.play(vec![1000; FRAME_SAMPLES * 2], 1.0);
        hearing.tick(&[]);
        let (send, frames) = mpsc::sync_channel(4);
        hearing.set_output(Some(send));
        hearing.tick(&[]);
        assert!(frames.try_recv().is_ok());
        assert_eq!(hearing.sounds.lock().unwrap()[0].at, FRAME_SAMPLES);
    }

    /// Deafened, nobody's voice goes through its effects, so what they hold,
    /// tens of MiB for each voice's noise reduction, goes in a while too.
    #[test]
    fn deafened_the_voices_effects_are_let_go_of() {
        let (ended, _) = tokio::sync::mpsc::unbounded_channel();
        let hearing = Hearing::new(ended);
        let held = || {
            let effects = hearing.effects.lock().unwrap();
            (effects.voices.len(), effects.levelers.len())
        };
        {
            let mut effects = hearing.effects.lock().unwrap();
            effects.voices.entry(7).or_default();
            effects.levelers.entry(7).or_default();
        }
        hearing.deafened.store(true, Ordering::Relaxed);
        let speech = vec![8_000i16; FRAME * 2];
        hearing.tick(&[(7, &speech)]);
        assert_eq!(held(), (1, 1), "kept for a moment");
        for _ in 0..=DENOISER_FORGET_AFTER {
            hearing.tick(&[(7, &speech)]);
        }
        assert_eq!(held(), (0, 0));
        assert_eq!(hearing.speaking(), vec![7], "their ring still lights");
    }

    #[test]
    fn a_speaker_nobody_hears_here_turns_nobody_down() {
        // Ids no other test uses: who is muted is the whole process's.
        let (muted, guarded, heard, quiet) = (990_071, 990_072, 990_073, 990_074);
        let voice: &[i16] = &[];
        let voices = [
            (muted, voice),
            (guarded, voice),
            (heard, voice),
            (quiet, voice),
        ];
        let loud = [true, true, true, false];
        crate::volume::mute("990071", true);
        let speakers = audible_speakers(&voices, &loud, &[guarded]);
        crate::volume::mute("990071", false);
        assert_eq!(speakers, [heard]);
        // Nor with Priority Speaker.
        let priority = |user: u64| user == muted || user == guarded;
        assert!(!priority_ducks(&speakers, priority));
        assert!(priority_ducks(&[heard, muted], priority));
        assert_eq!(
            audible_speakers(&voices, &loud, &[]),
            [muted, guarded, heard]
        );
    }

    const MS: Duration = Duration::from_millis(1);

    #[test]
    fn a_microphone_that_keeps_up_runs_in_full() {
        let mut pace = Pace::default();
        // Each read waits for the rest of the block; a slow block nearly
        // fills it.
        for took in [3, 4, 9, 3, 9, 9, 2] {
            assert!(!pace.note((10 - took) * MS, took * MS));
        }
        // A device that delivers 30 ms at once: the reads after the first
        // don't wait.
        for _ in 0..20 {
            assert!(!pace.note(27 * MS, 3 * MS));
            assert!(!pace.note(Duration::ZERO, 3 * MS));
            assert!(!pace.note(Duration::ZERO, 3 * MS));
        }
        assert_eq!(pace.times, 0);
    }

    #[test]
    fn a_microphone_held_up_runs_lightly_until_it_catches_up() {
        let mut pace = Pace::default();
        assert!(!pace.note(7 * MS, 3 * MS));
        // A game held the thread up 60 ms: six blocks wait, and are read at
        // once, each in 1 ms lightly.
        assert!(pace.note(5 * MS, 60 * MS));
        let caught_up = (0..10)
            .position(|_| !pace.note(Duration::ZERO, MS))
            .unwrap();
        assert_eq!(caught_up, 5);
        assert!(!pace.note(9 * MS, 3 * MS));
        assert_eq!((pace.times, pace.light), (1, 6));
    }

    #[test]
    fn a_microphone_slower_than_the_audio_runs_lightly_now_and_then() {
        let mut pace = Pace::default();
        // 12 ms of work a block in full, 4 lightly: it falls behind 2 ms a
        // block and catches up 6.
        let mut lightly = false;
        let mut light = 0;
        for _ in 0..1000 {
            lightly = pace.note(Duration::ZERO, if lightly { 4 } else { 12 } * MS);
            light += u32::from(lightly);
        }
        // Behind a few blocks in each 25, never further than BEHIND and a
        // block.
        assert!((100..400).contains(&light), "{light} light blocks");
        assert!(pace.most < BEHIND + BLOCK_TIME);
        assert!(pace.times > 10);
    }
}
