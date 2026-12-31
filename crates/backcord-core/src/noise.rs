//! Noise suppression for Discord voice's microphone, and the voice gate's
//! sensitivity. DeepFilterNet 3 takes out noise by default, keyboard clicks
//! included; RNNoise stays available to compare. Both work on 10 ms blocks at
//! 48 kHz, as the microphone does, two at a time: a call sends 20 ms.
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use crate::shared::Shared;

/// Which network takes out the microphone's noise.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Suppressor {
    #[default]
    DeepFilterNet,
    RNNoise,
    /// Leaves the noise in; RNNoise still tells the gate which blocks are
    /// speech.
    Off,
}

/// How far the suppressor turns noise down. Less leaves some of the room in,
/// which can sound more natural. Below 20 dB, DeepFilterNet's leftover typing
/// got past the voice gate's level: at 12 dB the gate sent 81-86% of pauses
/// with typing, rather than 6.4% at full strength.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Strength {
    /// Takes out all the noise it can and then some: DeepFilterNet's
    /// post-filter turns down what it's unsure of; RNNoise's leftover is
    /// turned down outside speech. The
    /// cleanest in noisy rooms, at the cost of a slightly thinner voice.
    Max,
    /// Takes out all the noise it can, and with it high-pitched giggles and
    /// breathy laughs, which DeepFilterNet takes for noise.
    Full,
    /// Sends about half of such a laugh, and as little typing in pauses as
    /// Full does.
    #[default]
    Medium,
    Light,
}

impl Strength {
    /// The attenuation limit, in dB.
    const fn limit(self) -> f32 {
        match self {
            Strength::Max | Strength::Full => FULL,
            Strength::Medium => 30.0,
            Strength::Light => 20.0,
        }
    }
}

/// An attenuation limit of this many dB or more takes out all the noise the
/// network can.
const FULL: f32 = 100.0;

/// The quietest speech the voice gate sends unless changed, in RMS dBFS after
/// processing.
pub const DEFAULT_SENSITIVITY: f32 = -60.0;

static SUPPRESSOR: Shared<u8> = Shared::<u8>::new(0);
static LIMIT: Shared<u32> = Shared::<u32>::new(Strength::Medium.limit().to_bits());
static SENSITIVITY: Shared<u32> = Shared::<u32>::new(DEFAULT_SENSITIVITY.to_bits());
/// The voice gate finds its own sensitivity from the room's noise.
static AUTOMATIC: Shared<bool> = Shared::<bool>::new(false);
static DECLICK: AtomicBool = AtomicBool::new(true);
/// Whether the strength is [`Strength::Max`].
static MAXIMUM: Shared<bool> = Shared::<bool>::new(false);
/// DeepFilterNet's post-filter at Max: libDF's own default is 0.02; higher
/// turns down more of what the network is unsure is speech.
#[cfg(feature = "discord")]
const POST_FILTER: f32 = 0.05;
/// How far the microphone's echo is taken out: 0 not at all, 1 WebRTC's
/// echo canceller, 2 that and what it leaves turned down.
static ECHO: Shared<u8> = Shared::<u8>::new(2);

/// Sets how far every call takes the speakers' echo out of the microphone:
/// 0 off, 1 the echo canceller, 2 that and its leftover turned down.
pub fn set_echo(level: u8) {
    ECHO.store(level.min(2));
}

/// How far echo is taken out, as [`set_echo`] set it.
pub fn echo() -> u8 {
    ECHO.load()
}

/// Chooses the suppressor for every call; a call going on switches at its
/// next block.
pub fn set(suppressor: Suppressor) {
    SUPPRESSOR.store(suppressor as u8);
}

pub fn chosen() -> Suppressor {
    match SUPPRESSOR.load() {
        1 => Suppressor::RNNoise,
        2 => Suppressor::Off,
        _ => Suppressor::DeepFilterNet,
    }
}

/// Sets how far every call's suppressor turns noise down; a call going on
/// takes it at its next block.
pub fn set_strength(strength: Strength) {
    set_limit(strength.limit());
    MAXIMUM.store(strength == Strength::Max);
}

#[cfg(feature = "discord")]
pub(crate) fn maximum() -> bool {
    MAXIMUM.load()
}

/// Limits how far the suppressor turns noise down, in dB, by mixing some of
/// the microphone back in.
pub(crate) fn set_limit(decibels: f32) {
    LIMIT.store(decibels.to_bits());
}

#[cfg(feature = "discord")]
pub(crate) fn limit() -> f32 {
    f32::from_bits(LIMIT.load())
}

/// Sets the quietest speech the voice gate sends in every call, in RMS dBFS
/// after processing; a call going on takes it at its next block.
pub fn set_sensitivity(decibels: f32) {
    SENSITIVITY.store(decibels.to_bits());
}

#[cfg(feature = "discord")]
pub(crate) fn sensitivity() -> f32 {
    f32::from_bits(SENSITIVITY.load())
}

/// Lets the voice gate of every call find its sensitivity from the noise in
/// the room, rather than keep to [`set_sensitivity`]'s; a call going on takes
/// it at its next block.
pub fn set_automatic_sensitivity(on: bool) {
    AUTOMATIC.store(on);
}

#[cfg(feature = "discord")]
pub(crate) fn automatic_sensitivity() -> bool {
    AUTOMATIC.load()
}

/// Takes what DeepFilterNet leaves of clicks out of every call's microphone,
/// as [`crate::declick`] does; on unless this says otherwise. A call going on
/// takes it at its next block.
pub fn set_declick(on: bool) {
    DECLICK.store(on, Ordering::Relaxed);
}

#[cfg(feature = "discord")]
pub(crate) fn declick() -> bool {
    DECLICK.load(Ordering::Relaxed)
}

#[cfg(feature = "discord")]
pub(crate) use denoise::{BLOCK, Denoiser, Ears, PAIR, Sent, ears_together};

#[cfg(feature = "discord")]
mod denoise {
    use std::sync::{Arc, Mutex, PoisonError, Weak};

    use df::tract::{DfParams, DfTract, Networks, Pass, RuntimeParams, process_together};
    use ndarray::{ArrayView2, ArrayViewMut2};

    use super::Suppressor;

    /// 10 ms at 48 kHz: both networks' frame.
    pub(crate) const BLOCK: usize = 480;
    const _: () = assert!(BLOCK == nnnoiseless::DenoiseState::FRAME_SIZE);
    /// Blocks the denoiser takes at once: a call's 20 ms frame. DeepFilterNet
    /// runs its networks once for both, which took its time per 10 ms from
    /// 188 us to 143 us when tract ran them. A call sends only whole frames, so the first block
    /// waited for the second anyway.
    pub(crate) const PAIR: usize = 2;

    /// Samples come in 16-bit range, as WebRTC processes them; DeepFilterNet
    /// works in full scale.
    const FULL_SCALE: f32 = 32768.0;

    /// DeepFilterNet's estimate of a block's speech-to-noise ratio, in dB,
    /// from which the block counts as speech. It runs from -15 for silence to
    /// 35. Lower, keyboards opened the gate in pauses; higher, quiet speech
    /// sometimes didn't.
    const SPEECH_SNR: f32 = 5.0;
    /// DeepFilterNet's speech-to-noise estimate below which a block is only
    /// noise, in dB, and how many such blocks in a row make a pause. In a
    /// pause, while the voice gate decides what's sent, its two decoders, two
    /// thirds of its work, don't run and the block's gains are zero, until a
    /// block isn't noise. 500 ms is past the
    /// voice gate's hold, so what the gate sends after speech is processed in
    /// full. Skipping them from the first such block took the wideband PESQ
    /// of what the gate sent over hiss from 3.00 to 2.62.
    const NOISE_ONLY: f32 = -10.0;
    const PAUSE: u32 = 50;
    /// The highest speech-to-noise estimate, in dB, at which DeepFilterNet
    /// still runs both its stages, the top of its range.
    const GAINS_UP_TO: f32 = 35.0;
    /// RNNoise's probability from which a block counts as speech.
    const SPEECH_PROBABILITY: f32 = 0.6;
    /// At Extreme: RNNoise's probability below which its output is down the
    /// whole way, how far that is (30 dB), and how fast it moves, a sample
    /// at a time (5 ms up, 150 ms down).
    const DUCK_FROM: f32 = 0.2;
    const DUCK_FLOOR: f32 = 0.031_6;
    const DUCK_UP: f32 = 1.0 / (0.005 * 48_000.0);
    const DUCK_DOWN: f32 = 1.0 / (0.15 * 48_000.0);

    /// Takes out a microphone's noise, a pair of blocks at a time, and tells
    /// which blocks are speech.
    pub(crate) struct Denoiser {
        suppressor: Suppressor,
        network: Network,
        /// The attenuation limit in dB, and the share of the microphone it
        /// mixes back in.
        limit: f32,
        mix: f32,
        /// A pair's samples, in full scale, before and after DeepFilterNet;
        /// RNNoise uses a block of `noisy`.
        /// The right ear's come after the left's, here and below.
        noisy: Vec<f32>,
        clean: Vec<f32>,
        /// RNNoise's output is a block behind: the input it lines up with.
        previous: Vec<f32>,
        /// Whether the last pair was a stereo sound's two ears, and the pairs
        /// in a row whose ears were the same ([`Denoiser::ears`]).
        two: bool,
        pub(super) alike: u32,
        /// Takes clicks out of DeepFilterNet's output while asked to.
        declicker: Option<crate::declick::Declicker>,
        /// How many blocks in a row DeepFilterNet took for noise alone.
        noise: u32,
        /// At Max: whether DeepFilterNet's post-filter is on, and RNNoise's
        /// second pass.
        post_filter: bool,
        /// At Extreme, RNNoise's leftover turned down outside speech: the
        /// gain it's at.
        duck: f32,
        /// Whether to run at [`Strength::Max`](super::Strength::Max), as
        /// the strength chosen says.
        pub(crate) maximum: bool,
        /// Counts DeepFilterNet's network while it's loaded.
        _held: Option<crate::held::Held>,
    }

    /// What becomes of the blocks the denoiser puts out.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum Sent {
        /// The voice gate decides from their speech estimate, so in a pause
        /// DeepFilterNet runs only its encoder, unless a block of the pair
        /// isn't noise.
        Gated,
        /// They're sent, pauses too, as while push-to-talk's key is down.
        Always,
        /// They aren't, as while the key is up: DeepFilterNet runs only its
        /// encoder, which keeps its state and its speech estimate going, and
        /// puts out the strength's mix of the microphone.
        Never,
    }

    /// How far DeepFilterNet's output is behind its input, in samples.
    const DEEP_FILTER_NET_LAG: usize = 3 * BLOCK;
    /// The pairs in a row, 5 s, whose ears are the same before they're taken
    /// as one: by then both have the same behind them.
    const ALIKE_PAIRS: u32 = 250;
    /// The pairs of silence that push out all a suppressor holds.
    const HELD_PAIRS: usize = 4;

    /// A pair of blocks of a stereo sound's two ears, left and right.
    pub(crate) type Ears = [[[f32; BLOCK]; PAIR]; 2];

    enum Network {
        DeepFilterNet(Box<DfTract>),
        RNNoise(Box<nnnoiseless::DenoiseState<'static>>),
        /// RNNoise only hears speech; the block goes out as it came.
        Off(Box<nnnoiseless::DenoiseState<'static>>),
    }

    impl Denoiser {
        /// DeepFilterNet takes about 30 ms to load, unless another runs
        /// already ([`Loaded`]). If it doesn't, RNNoise stands in.
        pub(crate) fn new(suppressor: Suppressor, limit: f32) -> Self {
            let network = match suppressor {
                Suppressor::DeepFilterNet => match deep_filter_net() {
                    Ok(network) => Network::DeepFilterNet(Box::new(network)),
                    Err(error) => {
                        tracing::warn!(?error, "DeepFilterNet didn't load; RNNoise stands in");
                        Network::RNNoise(nnnoiseless::DenoiseState::new())
                    }
                },
                Suppressor::RNNoise => Network::RNNoise(nnnoiseless::DenoiseState::new()),
                Suppressor::Off => Network::Off(nnnoiseless::DenoiseState::new()),
            };
            let mut denoiser = Self {
                suppressor,
                _held: matches!(network, Network::DeepFilterNet(_))
                    .then(|| crate::held::NETWORKS.hold(0)),
                network,
                limit: f32::NAN,
                mix: 0.0,
                noisy: vec![0.0; 2 * PAIR * BLOCK],
                clean: vec![0.0; 2 * PAIR * BLOCK],
                previous: vec![0.0; 2 * BLOCK],
                two: false,
                alike: u32::MAX,
                declicker: None,
                noise: 0,
                post_filter: false,
                duck: 1.0,
                maximum: false,
            };
            denoiser.limit(limit);
            denoiser
        }

        /// Limits how far noise is turned down, in dB; [`super::FULL`] or
        /// more takes out all it can. libDF mixes the microphone back into
        /// its spectrum; RNNoise's output gets the same mix of the block it
        /// lines up with.
        pub(crate) fn limit(&mut self, decibels: f32) {
            if decibels == self.limit {
                return;
            }
            self.limit = decibels;
            self.mix = if decibels >= super::FULL {
                0.0
            } else {
                10f32.powf(-decibels.max(1.0) / 20.0)
            };
            if let Network::DeepFilterNet(network) = &mut self.network {
                // libDF skips the network below 0.01 dB and calls every
                // block speech.
                network.set_atten_lim(decibels.max(1.0));
            }
        }

        /// The suppressor asked for, whichever stands in.
        pub(crate) fn suppressor(&self) -> Suppressor {
            self.suppressor
        }

        /// Lets go of the sound it still holds, for what comes next to have
        /// none of it: 80 ms of silence, more than DeepFilterNet's 60 ms of
        /// frames, lag and all. What it learnt of the noise stays.
        pub(crate) fn forget(&mut self) {
            for _ in 0..HELD_PAIRS {
                self.pair(&mut [[0.0; BLOCK]; PAIR], Sent::Always, false);
            }
        }

        /// Takes the noise out of two 10 ms blocks of mono, in 16-bit range,
        /// in place, and returns whether each is speech. DeepFilterNet's
        /// output is 30 ms behind its input, 31 with the declicker, RNNoise's
        /// 10 ms. `sent` holds for both blocks.
        ///
        /// `lightly`, DeepFilterNet runs only its encoder, a third of its
        /// work, which keeps its state and its speech estimate going, and
        /// the blocks pass as they came, at the same delay: for catching up
        /// when the microphone falls behind. RNNoise is cheap enough to run
        /// in full.
        pub(crate) fn pair(
            &mut self,
            pair: &mut [[f32; BLOCK]; PAIR],
            sent: Sent,
            lightly: bool,
        ) -> [bool; PAIR] {
            self.run(std::array::from_mut(pair), sent, lightly)
        }

        /// [`ears_together`] of one sound.
        #[cfg(test)]
        pub(crate) fn ears(&mut self, ears: &mut Ears, sent: Sent) {
            ears_together([(self, ears)], sent);
        }

        /// Whether the ears, as they come next, are taken as one.
        fn as_one(&mut self, ears: &Ears) -> bool {
            self.alike = if ears[0] == ears[1] {
                self.alike.saturating_add(1)
            } else {
                0
            };
            self.alike >= ALIKE_PAIRS
        }

        /// What [`Self::pair`] does for one ear and [`ears_together`] for two.
        fn run(
            &mut self,
            ears: &mut [[[f32; BLOCK]; PAIR]],
            sent: Sent,
            lightly: bool,
        ) -> [bool; PAIR] {
            let mut snr = [0.0; PAIR];
            if let Some(mut pass) = self.start(ears, sent, lightly, &mut snr) {
                let ran = process_together(std::slice::from_mut(&mut pass));
                failed(ran.err(), &mut [pass]);
            }
            self.finish(ears, snr)
        }

        /// The first part of [`Self::run`]: what DeepFilterNet is to process,
        /// which [`Self::finish`] follows; `None` with another suppressor.
        fn start<'a>(
            &'a mut self,
            ears: &[[[f32; BLOCK]; PAIR]],
            sent: Sent,
            lightly: bool,
            snr: &'a mut [f32; PAIR],
        ) -> Option<Pass<'a>> {
            let two = ears.len() == 2;
            if two && !self.two {
                self.previous.copy_within(..BLOCK, BLOCK);
            }
            self.two = two;
            let maximum = self.maximum;
            match &mut self.network {
                Network::DeepFilterNet(network) => {
                    if maximum != self.post_filter {
                        self.post_filter = maximum;
                        network.set_pf_beta(if maximum { super::POST_FILTER } else { 0.0 });
                    }
                    if super::declick() {
                        let declicker = self.declicker.get_or_insert_with(|| {
                            crate::declick::Declicker::new(DEEP_FILTER_NET_LAG)
                        });
                        for at in 0..PAIR {
                            match ears {
                                [one] => declicker.input([&one[at][..]]),
                                [left, right] => declicker.input([&left[at][..], &right[at][..]]),
                                _ => {}
                            }
                        }
                    } else {
                        self.declicker = None;
                    }
                    let noisy = &mut self.noisy[..ears.len() * PAIR * BLOCK];
                    let clean = &mut self.clean[..ears.len() * PAIR * BLOCK];
                    let samples = ears.as_flattened().as_flattened();
                    for (value, sample) in noisy.iter_mut().zip(samples) {
                        *value = sample / FULL_SCALE;
                    }
                    let shape = (ears.len(), PAIR * BLOCK);
                    let noisy_ears = ArrayView2::from_shape(shape, &*noisy).unwrap();
                    let clean_ears = ArrayViewMut2::from_shape(shape, &mut *clean).unwrap();
                    // libDF skips its decoders below its lowest threshold,
                    // putting out the limit's mix of the block, and above
                    // its highest, passing the block as it is; they run for
                    // both blocks when either needs them.
                    network.min_db_thresh = match sent {
                        Sent::Never => f32::INFINITY,
                        Sent::Gated if self.noise >= PAUSE => NOISE_ONLY,
                        Sent::Gated | Sent::Always => f32::NEG_INFINITY,
                    };
                    network.max_db_erb_thresh = if lightly {
                        f32::NEG_INFINITY
                    } else {
                        GAINS_UP_TO
                    };
                    Some(Pass {
                        network,
                        noisy: noisy_ears,
                        enh: clean_ears,
                        lsnr: snr,
                    })
                }
                Network::RNNoise(_) | Network::Off(_) => None,
            }
        }

        /// The last part of [`Self::run`]: what's put out, and which blocks are
        /// speech, by the `snr` DeepFilterNet gave where it runs.
        fn finish(&mut self, ears: &mut [[[f32; BLOCK]; PAIR]], snr: [f32; PAIR]) -> [bool; PAIR] {
            let maximum = self.maximum;
            match &mut self.network {
                Network::DeepFilterNet(_) => {
                    let samples = ears.as_flattened_mut().as_flattened_mut();
                    for (sample, value) in samples.iter_mut().zip(&self.clean) {
                        *sample = *value * FULL_SCALE;
                    }
                    if let Some(declicker) = &mut self.declicker {
                        for at in 0..PAIR {
                            match ears {
                                [one] => declicker.output([&mut one[at][..]]),
                                [left, right] => {
                                    declicker.output([&mut left[at][..], &mut right[at][..]]);
                                }
                                _ => {}
                            }
                        }
                    }
                    snr.map(|snr| {
                        self.noise = if snr < NOISE_ONLY {
                            self.noise.saturating_add(1)
                        } else {
                            0
                        };
                        snr >= SPEECH_SNR
                    })
                }
                Network::RNNoise(network) => std::array::from_fn(|at| {
                    let mut noisy = [[0.0; BLOCK]; 2];
                    for (noisy, ear) in noisy.iter_mut().zip(ears.iter()) {
                        *noisy = ear[at];
                    }
                    let probability = match ears {
                        [left, right] => network.process_ears(
                            [&mut left[at][..], &mut right[at][..]],
                            [&noisy[0], &noisy[1]],
                        ),
                        [one] => network.process_frame(&mut one[at], &noisy[0]),
                        _ => 0.0,
                    };
                    // At Max, what RNNoise leaves outside speech, which it
                    // takes little of, comes down by up to DUCK dB as its
                    // speech estimate falls: back up in 5 ms as speech
                    // starts, down over 150 ms after it.
                    if maximum {
                        let target = ((probability - DUCK_FROM) / (SPEECH_PROBABILITY - DUCK_FROM))
                            .clamp(0.0, 1.0);
                        let target = DUCK_FLOOR + (1.0 - DUCK_FLOOR) * target;
                        for index in 0..BLOCK {
                            let rate = if target > self.duck {
                                DUCK_UP
                            } else {
                                DUCK_DOWN
                            };
                            self.duck += (target - self.duck) * rate;
                            for ear in ears.iter_mut() {
                                ear[at][index] *= self.duck;
                            }
                        }
                    } else {
                        self.duck = 1.0;
                    }
                    let previous = self.previous.chunks_exact_mut(BLOCK);
                    for ((ear, noisy), previous) in ears.iter_mut().zip(&noisy).zip(previous) {
                        if self.mix > 0.0 {
                            for (sample, noisy) in ear[at].iter_mut().zip(previous.iter()) {
                                *sample += (noisy - *sample) * self.mix;
                            }
                        }
                        previous.copy_from_slice(noisy);
                    }
                    probability >= SPEECH_PROBABILITY
                }),
                Network::Off(network) => std::array::from_fn(|at| {
                    network.process_frame(&mut self.clean[..BLOCK], &ears[0][at])
                        >= SPEECH_PROBABILITY
                }),
            }
        }
    }

    /// [`Denoiser::pair`] of several stereo sounds' two ears, left and right,
    /// each by its own denoiser and by one decision for both ears: one network
    /// hears both, and what it takes out of each frequency at a moment it takes
    /// out of both alike, so neither ear goes quiet while the other plays and
    /// nothing moves between them. Ears that are the same cost what one does;
    /// when they start to differ both go on from the one there was, so nothing
    /// jumps. Each sound comes out as it would alone; side by side
    /// DeepFilterNet's weights are read once for all of them
    /// ([`process_together`]).
    pub(crate) fn ears_together<'a>(
        sounds: impl IntoIterator<Item = (&'a mut Denoiser, &'a mut Ears)>,
        sent: Sent,
    ) {
        let mut sounds: Vec<_> = sounds
            .into_iter()
            .map(|(denoiser, ears)| {
                let count = if denoiser.as_one(ears) { 1 } else { 2 };
                (denoiser, ears, count, [0.0; PAIR])
            })
            .collect();
        let mut passes: Vec<Pass<'_>> = sounds
            .iter_mut()
            .filter_map(|(denoiser, ears, count, snr)| {
                denoiser.start(&ears[..*count], sent, false, snr)
            })
            .collect();
        if !passes.is_empty() {
            let ran = process_together(&mut passes);
            failed(ran.err(), &mut passes);
        }
        drop(passes);
        for (denoiser, ears, count, snr) in sounds {
            denoiser.finish(&mut ears[..count], snr);
            if count == 1 {
                ears[1] = ears[0];
            }
        }
    }

    /// Where DeepFilterNet failed, the sounds pass as they came.
    fn failed(error: Option<anyhow::Error>, passes: &mut [Pass<'_>]) {
        let Some(error) = error else {
            return;
        };
        tracing::warn!(%error, "DeepFilterNet failed on a pair of blocks");
        for pass in passes {
            pass.enh.assign(&pass.noisy);
            pass.lsnr.fill(f32::MIN);
        }
    }

    /// DeepFilterNet 3 with both its stages on every block outside a pause
    /// ([`PAUSE`]), as libDF's own command line runs them on every block. The
    /// library's defaults skip deep filtering above
    /// 20 dB SNR and gains above 30, which dulled clean speech (PESQ 3.91
    /// rather than 4.53) and took up to 5 dB off speech over a fan.
    fn deep_filter_net() -> anyhow::Result<DfTract> {
        static LOADED: Loaded = Loaded::new();
        LOADED.denoiser()
    }

    /// DeepFilterNet's weights, read once for the microphone and every voice
    /// whose noise is taken out: 8 MiB, and all of its 30 ms to load. They
    /// run as written out for them (`df::dfn3`), which takes half of tract's
    /// time.
    /// Each has a state of its own on them, so what one hears never touches
    /// another. They go with the last one running.
    pub(super) struct Loaded(Mutex<Weak<Networks>>);

    impl Loaded {
        pub(super) const fn new() -> Self {
            Self(Mutex::new(Weak::new()))
        }

        pub(super) fn denoiser(&self) -> anyhow::Result<DfTract> {
            let settings = RuntimeParams::default()
                .with_thresholds(-15.0, GAINS_UP_TO, GAINS_UP_TO)
                .with_frames(PAIR)
                .with_written_out();
            // Held while they're read: a second one asking meanwhile waits
            // for these rather than reading its own.
            let mut loaded = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            let networks = match loaded.upgrade() {
                Some(networks) => networks,
                None => {
                    let networks = Arc::new(Networks::new(DfParams::default(), &settings)?);
                    *loaded = Arc::downgrade(&networks);
                    networks
                }
            };
            drop(loaded);
            DfTract::on(networks, &settings)
        }
    }
}

#[cfg(all(test, feature = "discord"))]
mod tests {
    use std::fmt::Write as _;
    use std::time::Instant;

    use super::*;

    /// What's left of 2 s of steady noise after a denoiser, in dB below it.
    fn turned_down(suppressor: Suppressor, strength: Strength) -> f32 {
        let mut denoiser = Denoiser::new(suppressor, strength.limit());
        denoiser.maximum = strength == Strength::Max;
        let (mut seed, mut before, mut after) = (1u32, 0.0, 0.0);
        for index in 0..100 {
            let mut pair = [[0.0; BLOCK]; PAIR];
            for sample in pair.as_flattened_mut() {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                *sample = (seed >> 16) as f32 / 65536.0 * 2000.0 - 1000.0;
            }
            let energy = |pair: &[[f32; BLOCK]; PAIR]| {
                pair.as_flattened()
                    .iter()
                    .map(|sample| sample * sample)
                    .sum::<f32>()
            };
            // The networks take a while to learn the noise.
            if index >= 50 {
                before += energy(&pair);
            }
            denoiser.pair(&mut pair, Sent::Gated, false);
            if index >= 50 {
                after += energy(&pair);
            }
        }
        10.0 * (before / after).log10()
    }

    /// Hiss with a hum in it, a pair of blocks at a time.
    fn hum(seed: &mut u32, index: usize) -> [[f32; BLOCK]; PAIR] {
        let mut pair = [[0.0; BLOCK]; PAIR];
        for (at, sample) in pair.as_flattened_mut().iter_mut().enumerate() {
            *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let time = (index * PAIR * BLOCK + at) as f32 / 48_000.0;
            let hum = (time * 150.0).fract() * std::f32::consts::TAU;
            *sample = (*seed >> 16) as f32 / 65_536.0 * 500.0 - 250.0 + hum.sin() * 3000.0;
        }
        pair
    }

    /// Two ears that are the same come out as one does, whether they're taken
    /// as one or as two, and nothing shows where it goes from one to the
    /// other and back.
    #[test]
    fn two_ears_that_are_the_same_sound_as_one() {
        for suppressor in [Suppressor::DeepFilterNet, Suppressor::RNNoise] {
            let [mut one, mut two] =
                [(); 2].map(|()| Denoiser::new(suppressor, Strength::Light.limit()));
            let mut seed = 7;
            for index in 0..60 {
                let mut mono = hum(&mut seed, index);
                let mut ears = [mono; 2];
                // Taken as two for a while, then as one again.
                two.alike = if (20..40).contains(&index) {
                    0
                } else {
                    u32::MAX
                };
                one.pair(&mut mono, Sent::Gated, false);
                two.ears(&mut ears, Sent::Gated);
                assert!(ears[0] == mono, "{suppressor:?}, the left at {index}");
                assert!(ears[1] == mono, "{suppressor:?}, the right at {index}");
            }
        }
    }

    /// Sounds that go together come out as each does alone, to the bit: up to
    /// six, more than a matrix is read once for, mono and stereo, in pauses
    /// and not, by either network.
    #[test]
    fn sounds_together_come_out_as_alone() {
        let kinds = [
            Suppressor::DeepFilterNet,
            Suppressor::DeepFilterNet,
            Suppressor::RNNoise,
            Suppressor::DeepFilterNet,
            Suppressor::DeepFilterNet,
            Suppressor::DeepFilterNet,
        ];
        for count in 1..=kinds.len() {
            let [mut alone, mut together] = [(); 2].map(|()| {
                kinds[..count]
                    .iter()
                    .map(|kind| Denoiser::new(*kind, Strength::Light.limit()))
                    .collect::<Vec<_>>()
            });
            let mut seeds: Vec<u32> = (1..=count as u32).collect();
            for index in 0..90 {
                let mut heard: Vec<Ears> = seeds
                    .iter_mut()
                    .enumerate()
                    .map(|(at, seed)| {
                        let left = hum(seed, index + at * 7);
                        let mut ears = [left, if at % 2 == 0 { left } else { hum(seed, index) }];
                        // Each goes nearly quiet for a while of its own.
                        if (20 + at * 5..70).contains(&index) {
                            for sample in ears.as_flattened_mut().as_flattened_mut() {
                                *sample *= 0.01;
                            }
                        }
                        ears
                    })
                    .collect();
                let mut expected = heard.clone();
                for (denoiser, ears) in alone.iter_mut().zip(&mut expected) {
                    denoiser.ears(ears, Sent::Gated);
                }
                ears_together(together.iter_mut().zip(&mut heard), Sent::Gated);
                assert!(heard == expected, "{count} sounds, at {index}");
            }
        }
    }

    /// What voices cost side by side, at a call's pace: other work between
    /// two frames takes the weights out of the processor's caches.
    #[test]
    #[ignore = "measures time, for a quiet machine"]
    fn voices_together_cost() {
        let mut other = vec![0u8; 24 << 20];
        for count in 1..=4 {
            let mut voices: Vec<_> = (0..count)
                .map(|_| Denoiser::new(Suppressor::DeepFilterNet, Strength::Light.limit()))
                .collect();
            let mut seed = 3;
            let mut times = [Vec::new(), Vec::new()];
            for index in 0..200 {
                let mut heard: Vec<Ears> = (0..count).map(|_| [hum(&mut seed, index); 2]).collect();
                for byte in other.iter_mut().step_by(64) {
                    *byte = byte.wrapping_add(1);
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
                let started = Instant::now();
                if index % 2 == 0 {
                    for (voice, ears) in voices.iter_mut().zip(&mut heard) {
                        voice.ears(ears, Sent::Always);
                    }
                } else {
                    ears_together(voices.iter_mut().zip(&mut heard), Sent::Always);
                }
                times[index % 2].push(started.elapsed());
            }
            let [alone, together] = times.map(|mut times| {
                times.sort();
                times[times.len() / 2]
            });
            eprintln!("{count} voices: {alone:?} one by one, {together:?} together");
        }
    }

    /// What two ears that differ cost by one network, against one each as
    /// before. Run it optimized, alone:
    /// `cargo test --release two_ears_cost -- --ignored --nocapture`.
    #[test]
    #[ignore = "measures time, for a quiet machine"]
    fn two_ears_cost_less_than_two_networks() {
        for suppressor in [Suppressor::DeepFilterNet, Suppressor::RNNoise] {
            let mut seed = 11;
            let frames: Vec<_> = (0..1000)
                .map(|index| [hum(&mut seed, index), hum(&mut seed, index)])
                .collect();
            let [mut left, mut right, mut both] =
                [(); 3].map(|()| Denoiser::new(suppressor, Strength::Light.limit()));
            let started = Instant::now();
            for mut ears in frames.clone() {
                left.pair(&mut ears[0], Sent::Gated, false);
                right.pair(&mut ears[1], Sent::Gated, false);
            }
            let before = started.elapsed();
            let started = Instant::now();
            for mut ears in frames {
                both.ears(&mut ears, Sent::Gated);
            }
            let after = started.elapsed();
            eprintln!("{suppressor:?}: 20 s of stereo took {before:?} by two, {after:?} by one");
            assert!(after < before);
        }
    }

    #[test]
    fn a_lighter_strength_leaves_more_noise_and_off_leaves_it_all() {
        for suppressor in [Suppressor::DeepFilterNet, Suppressor::RNNoise] {
            let [full, medium, light] =
                [Strength::Full, Strength::Medium, Strength::Light].map(|strength| {
                    let down = turned_down(suppressor, strength);
                    // DeepFilterNet takes white noise down to its limit;
                    // RNNoise hardly hears it as noise.
                    if suppressor == Suppressor::DeepFilterNet && strength != Strength::Full {
                        assert!(
                            (down - strength.limit()).abs() < 1.0,
                            "{strength:?}: {down} dB"
                        );
                    }
                    down
                });
            assert!(
                full > medium && medium > light && light > 0.0,
                "{suppressor:?}"
            );
        }
        assert_eq!(turned_down(Suppressor::Off, Strength::Full), 0.0);
    }

    /// Max takes out at least as much as Full, RNNoise clearly more.
    #[test]
    fn max_takes_out_more_than_full() {
        for suppressor in [Suppressor::DeepFilterNet, Suppressor::RNNoise] {
            let full = turned_down(suppressor, Strength::Full);
            let max = turned_down(suppressor, Strength::Max);
            eprintln!("{suppressor:?}: full {full} dB, max {max} dB");
            // DeepFilterNet already silences steady noise at Full; its
            // post-filter acts on what's left under speech.
            if suppressor == Suppressor::DeepFilterNet {
                assert!(max >= full, "full {full} dB, max {max} dB");
            } else {
                assert!(max > full + 1.0, "full {full} dB, max {max} dB");
            }
        }
    }

    /// What was said while muted never comes out after: at a strength that
    /// lets some of the microphone through, 31 ms of it did.
    #[test]
    fn a_suppressor_that_forgets_puts_out_nothing_from_before() {
        for suppressor in [
            Suppressor::DeepFilterNet,
            Suppressor::RNNoise,
            Suppressor::Off,
        ] {
            let after = |forgets: bool| {
                let mut denoiser = Denoiser::new(suppressor, Strength::Light.limit());
                let mut seed = 3u32;
                for _ in 0..20 {
                    let mut pair = [[0.0; BLOCK]; PAIR];
                    for sample in pair.as_flattened_mut() {
                        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        *sample = (seed >> 16) as f32 / 65536.0 * 10_000.0 - 5_000.0;
                    }
                    denoiser.pair(&mut pair, Sent::Never, false);
                }
                if forgets {
                    denoiser.forget();
                }
                let mut loudest = 0f32;
                for _ in 0..5 {
                    let mut pair = [[0.0; BLOCK]; PAIR];
                    denoiser.pair(&mut pair, Sent::Always, false);
                    for sample in pair.as_flattened() {
                        loudest = loudest.max(sample.abs());
                    }
                }
                loudest
            };
            assert_eq!(after(false) > 100.0, suppressor != Suppressor::Off);
            assert!(after(true) < 5.0, "{suppressor:?}: {}", after(true));
        }
    }

    /// Run lightly, as when the microphone falls behind, DeepFilterNet
    /// passes the microphone through as it came, as late as its own output,
    /// so switching between the two doesn't jump.
    #[test]
    fn deep_filter_net_run_lightly_passes_the_block_at_its_delay() {
        let mut denoiser = Denoiser::new(Suppressor::DeepFilterNet, Strength::Medium.limit());
        let mut seed = 7u32;
        let input: Vec<f32> = (0..160 * BLOCK)
            .map(|index| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let noise = (seed >> 16) as f32 / 65536.0 * 600.0 - 300.0;
                noise + 3000.0 * (index as f32 * 0.037).sin()
            })
            .collect();
        let mut output = Vec::with_capacity(input.len());
        for (index, noisy) in input.chunks_exact(PAIR * BLOCK).enumerate() {
            let mut pair = [[0.0; BLOCK]; PAIR];
            pair.as_flattened_mut().copy_from_slice(noisy);
            // Sent whatever it is, as push-to-talk's held key sends it: a
            // steady tone would otherwise make a pause.
            denoiser.pair(&mut pair, Sent::Always, index >= 50);
            output.extend_from_slice(pair.as_flattened());
        }
        let lag = 3 * BLOCK + if declick() { crate::declick::DELAY } else { 0 };
        // A block for the frames that overlap the switch.
        let (mut signal, mut error) = (0.0, 0.0);
        for at in 102 * BLOCK..output.len() {
            let came = input[at - lag];
            signal += came * came;
            error += (output[at] - came).powi(2);
        }
        let below = 10.0 * (signal / error).log10();
        assert!(below > 40.0, "passed {below} dB above the error");
    }

    /// libDF's networks run once for a pair of blocks, and each block comes
    /// out as it does from networks run once for each, by tract and written
    /// out.
    #[test]
    fn deep_filter_net_takes_a_pair_as_it_takes_one_block_at_a_time() {
        let mut seed = 3u32;
        let input: Vec<f32> = (0..200 * BLOCK)
            .map(|index| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let noise = (seed >> 16) as f32 / 65536.0 * 0.02 - 0.01;
                // A voice-like tone, on for half a second at a time.
                let on = (index / 24_000) % 2 == 0;
                noise
                    + if on {
                        0.2 * (index as f32 * 0.021).sin()
                    } else {
                        0.0
                    }
            })
            .collect();
        let run = |written_out: bool, frames: usize| {
            let mut settings = df::tract::RuntimeParams::default()
                .with_thresholds(-15.0, 35.0, 35.0)
                .with_atten_lim(30.0)
                .with_frames(frames);
            settings.written_out = written_out;
            let mut network =
                df::tract::DfTract::new(df::tract::DfParams::default(), &settings).unwrap();
            network.min_db_thresh = f32::NEG_INFINITY;
            let (mut output, mut clean) = (Vec::new(), vec![0.0; frames * BLOCK]);
            let mut snr = vec![0.0; frames];
            for noisy in input.chunks_exact(frames * BLOCK) {
                network
                    .process_frames(
                        ndarray::ArrayView2::from_shape((1, frames * BLOCK), noisy).unwrap(),
                        ndarray::ArrayViewMut2::from_shape((1, frames * BLOCK), &mut clean)
                            .unwrap(),
                        &mut snr,
                    )
                    .unwrap();
                output.extend_from_slice(&clean);
            }
            output
        };
        for written_out in [false, true] {
            let (one, pairs) = (run(written_out, 1), run(written_out, PAIR));
            let signal: f32 = one.iter().map(|sample| sample * sample).sum();
            let error: f32 = one.iter().zip(&pairs).map(|(a, b)| (a - b).powi(2)).sum();
            let below = 10.0 * (signal / error).log10();
            assert!(below > 100.0, "pairs differ {below} dB below the signal");
        }
    }

    /// What the comparisons with tract hear, a pair of blocks at a time: a
    /// voice, noise alone, a voice clipped at its loudest, silence, and a
    /// quiet voice in noise, a second of each in turn.
    #[cfg(target_arch = "x86_64")]
    fn voices_and_noise(pairs: usize) -> Vec<Vec<f32>> {
        let (mut seed, mut phase) = (5u32, 0.0f32);
        (0..pairs)
            .map(|pair| {
                (0..PAIR * BLOCK)
                    .map(|index| {
                        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        let noise = (seed >> 16) as f32 / 32768.0 - 1.0;
                        let at = (pair * PAIR * BLOCK + index) as f32 / 48_000.0;
                        phase += (130.0 + 40.0 * (at * 2.1).sin()) / 48_000.0;
                        let voice: f32 = (1..20u8)
                            .map(|harmonic| {
                                let harmonic = f32::from(harmonic);
                                (std::f32::consts::TAU * phase * harmonic).sin() / harmonic
                            })
                            .sum();
                        let syllable = (at * 25.0).sin().max(0.0);
                        match pair / 50 % 5 {
                            0 => 0.2 * voice * syllable + 0.004 * noise,
                            1 => 0.01 * noise,
                            2 => (2.0 * voice * syllable + 0.05 * noise).clamp(-1.0, 1.0),
                            3 => 0.0,
                            _ => 0.03 * voice * syllable + 0.02 * noise,
                        }
                    })
                    .collect()
            })
            .collect()
    }

    /// A pair of blocks through `network`, and its speech-to-noise estimates.
    #[cfg(target_arch = "x86_64")]
    fn through(network: &mut df::tract::DfTract, noisy: &[f32]) -> (Vec<f32>, [f32; PAIR]) {
        let (mut clean, mut snr) = (vec![0.0; PAIR * BLOCK], [0.0; PAIR]);
        network
            .process_frames(
                ndarray::ArrayView2::from_shape((1, PAIR * BLOCK), noisy).unwrap(),
                ndarray::ArrayViewMut2::from_shape((1, PAIR * BLOCK), &mut clean).unwrap(),
                &mut snr,
            )
            .unwrap();
        (clean, snr)
    }

    /// The settings the comparisons with tract run at.
    #[cfg(target_arch = "x86_64")]
    fn compared() -> df::tract::RuntimeParams {
        df::tract::RuntimeParams::default()
            .with_thresholds(-15.0, 35.0, 35.0)
            .with_atten_lim(30.0)
            .with_frames(PAIR)
    }

    #[cfg(target_arch = "x86_64")]
    fn furthest(ours: &[f32], theirs: &[f32]) -> f32 {
        ours.iter()
            .zip(theirs)
            .map(|(ours, theirs)| (ours - theirs).abs())
            .fold(0.0, f32::max)
    }

    /// The networks written out put out what tract's do, far within one
    /// 16-bit step, and hear as much speech in it, for each kind of processor
    /// this one can stand in for: over a voice, clipped at its loudest, over
    /// noise and over silence, and with the decoders left out for a while, as
    /// in a pause.
    #[cfg(target_arch = "x86_64")]
    #[test]
    fn deep_filter_net_written_out_sounds_as_tract_runs_it() {
        use df::{
            dfn3::Kind,
            tract::{DfParams, DfTract},
        };
        let loaded = denoise::Loaded::new().denoiser().unwrap();
        assert_eq!(loaded.networks().kind(), Some(Kind::best()));
        let mut by_tract = DfTract::new(DfParams::default(), &compared()).unwrap();
        assert!(!by_tract.networks().written_out());
        let mut written_out: Vec<(Kind, DfTract, f32, f32)> = Kind::ALL
            .into_iter()
            .filter(|kind| kind.supported())
            .map(|kind| {
                let network = DfTract::new(DfParams::default(), &compared().with_kind(kind));
                (kind, network.unwrap(), 0.0, 0.0)
            })
            .collect();
        for (pair, noisy) in voices_and_noise(500).iter().enumerate() {
            let threshold = if (300..320).contains(&pair) {
                f32::INFINITY
            } else {
                f32::NEG_INFINITY
            };
            by_tract.min_db_thresh = threshold;
            let (expected, expected_snr) = through(&mut by_tract, noisy);
            for (_, network, worst, worst_snr) in &mut written_out {
                network.min_db_thresh = threshold;
                let (clean, snr) = through(network, noisy);
                *worst = worst.max(furthest(&clean, &expected) * 32768.0);
                *worst_snr = worst_snr.max(furthest(&snr, &expected_snr));
            }
        }
        for (kind, _, worst, worst_snr) in written_out {
            eprintln!("{kind:?}: {worst} of a 16-bit step apart, {worst_snr} dB");
            assert!(worst < 0.5, "{kind:?}: {worst} of a 16-bit step apart");
            assert!(worst_snr < 0.01, "{kind:?}: {worst_snr} dB apart");
        }
    }

    /// The weights are read as tract reads them, every one of the three
    /// networks', to the byte.
    #[cfg(target_arch = "x86_64")]
    #[test]
    fn deep_filter_nets_weights_are_read_as_tract_reads_them() {
        let read = df::tract::DfParams::default().read_as_tract_does().unwrap();
        assert!(read > 300, "only {read} weights and nodes");
    }

    /// Compares the sigmoid and the hyperbolic tangent the networks use with
    /// tract's, to the bit, at every `step`th number there is.
    #[cfg(target_arch = "x86_64")]
    fn compare_curves(step: usize) {
        let kind = df::dfn3::Kind::best();
        if kind != df::dfn3::Kind::Avx2Fma {
            eprintln!("skipped: tract's are others without AVX2 and FMA");
            return;
        }
        // The ends of the numbers too small to be normal, zeros, infinities
        // and what's no number; then the rest, some of each sign and size.
        let edges = [0, 1, 0x007f_ffff, 0x0080_0000, 0x7f80_0000, 0x7fc0_0000];
        let edges = edges.into_iter().flat_map(|bits| [bits, bits | (1 << 31)]);
        let mut numbers = edges.chain((0..=u32::MAX).step_by(step));
        loop {
            // Not a multiple of eight, for the last few to be taken alone.
            let given: Vec<f32> = numbers.by_ref().take(8_003).map(f32::from_bits).collect();
            if given.is_empty() {
                break;
            }
            for tanh in [false, true] {
                let (mut ours, mut theirs) = (given.clone(), given.clone());
                df::dfn3::curve(kind, tanh, &mut ours).unwrap();
                df::dfn3::curve_by_tract(tanh, &mut theirs).unwrap();
                for ((given, ours), theirs) in given.iter().zip(&ours).zip(&theirs) {
                    assert!(
                        ours.to_bits() == theirs.to_bits(),
                        "tanh {tanh} of {given:e}: {ours:e}, by tract {theirs:e}"
                    );
                }
            }
        }
    }

    /// With AVX2 and FMA the sound is to the bit what it was with tract's
    /// curves, all of tract that ran there.
    #[cfg(target_arch = "x86_64")]
    #[test]
    fn deep_filter_nets_curves_are_tracts_to_the_bit() {
        compare_curves(4_099);
    }

    /// As above at each of the 4 billion numbers. Run it optimized:
    /// `cargo test --release every_curve -- --ignored`.
    #[cfg(target_arch = "x86_64")]
    #[test]
    #[ignore = "takes a minute or more"]
    fn deep_filter_nets_every_curve_is_tracts_to_the_bit() {
        compare_curves(1);
    }

    /// What a pair of blocks costs by tract and by the networks written out,
    /// for each kind of processor this one can stand in for: each in a
    /// process of its own, where `TRACT_CPU_ISA` has tract do without what
    /// that kind hasn't. Run it optimized, alone:
    /// `cargo test --release without_tract_cost -- --ignored --nocapture`.
    #[cfg(target_arch = "x86_64")]
    #[test]
    #[ignore = "measures time, for a quiet machine"]
    fn deep_filter_net_without_tract_cost() {
        use df::{
            dfn3::Kind,
            tract::{DfParams, DfTract},
        };
        const NAME: &str = "noise::tests::deep_filter_net_without_tract_cost";
        const CHOSEN: &str = "BACKCORD_NOISE_KIND";
        let kinds = || Kind::ALL.into_iter().filter(|kind| kind.supported());
        let Ok(chosen) = std::env::var(CHOSEN) else {
            for kind in kinds() {
                let without = match kind {
                    Kind::Avx2Fma => "",
                    Kind::AvxFma => ",-avx2",
                    Kind::Avx => ",-avx2,-fma,-f16c",
                    Kind::Sse2 => ",-avx2,-fma,-f16c,-avx",
                };
                let newer = "-avx512f,-avx512vnni,-avx512fp16,-avxvnni,-amx-int8,-amx-bf16";
                let ran = std::process::Command::new(std::env::current_exe().unwrap())
                    .args([NAME, "--exact", "--ignored", "--nocapture"])
                    .env(CHOSEN, format!("{kind:?}"))
                    .env("TRACT_CPU_ISA", format!("{newer}{without}"))
                    .output()
                    .unwrap();
                let said = String::from_utf8_lossy(&ran.stderr);
                eprint!("{said}");
                assert!(ran.status.success(), "{kind:?} failed");
                assert!(said.contains("written out"), "{kind:?} measured nothing");
            }
            return;
        };
        let kind = kinds().find(|kind| format!("{kind:?}") == chosen).unwrap();
        if matches!(kind, Kind::Avx | Kind::Sse2) && Kind::Avx2Fma.supported() {
            // Without FMA some come out otherwise: or tract still has it, and
            // the times below are no old processor's.
            let given: Vec<f32> = (-2_000i16..2_000).map(|at| f32::from(at) / 256.0).collect();
            let (mut fused, mut theirs) = (given.clone(), given);
            df::dfn3::curve(Kind::Avx2Fma, false, &mut fused).unwrap();
            df::dfn3::curve_by_tract(false, &mut theirs).unwrap();
            assert!(fused != theirs, "tract still runs with FMA");
        }
        let mut networks = [compared(), compared().with_kind(kind)].map(|settings| {
            let mut network = DfTract::new(DfParams::default(), &settings).unwrap();
            network.min_db_thresh = f32::NEG_INFINITY;
            network
        });
        let mut times = [Vec::new(), Vec::new()];
        let mut worst = 0f32;
        for (pair, noisy) in voices_and_noise(1_500).iter().enumerate() {
            let mut clean = [Vec::new(), Vec::new()];
            // Each first every other time.
            for turn in 0..2 {
                let which = (pair + turn) % 2;
                let started = Instant::now();
                let (out, _) = through(&mut networks[which], noisy);
                times[which].push(started.elapsed());
                clean[which] = out;
            }
            worst = worst.max(furthest(&clean[1], &clean[0]) * 32768.0);
        }
        let [by_tract, written_out] = times.map(|mut times| {
            times.sort();
            times[times.len() / 2]
        });
        eprintln!(
            "{kind:?}: a pair takes {by_tract:?} by tract, {written_out:?} written out, \
             {worst} of a 16-bit step apart"
        );
        assert!(worst < 0.5, "{kind:?}: {worst} of a 16-bit step apart");
        assert!(written_out <= by_tract, "{kind:?} is slower than tract");
    }

    /// The microphone and the voices run on the same weights, read once,
    /// which go with the last of them; and each comes out to the bit as it
    /// does alone, whatever the other hears between its blocks.
    #[test]
    fn deep_filter_nets_share_their_weights_and_nothing_else() {
        let input = |mut seed: u32, tone: f32| -> Vec<f32> {
            (0..60 * PAIR * BLOCK)
                .map(|index| {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    (seed >> 16) as f32 / 65536.0 * 0.02 - 0.01 + 0.2 * (index as f32 * tone).sin()
                })
                .collect()
        };
        let pair = |network: &mut df::tract::DfTract, noisy: &[f32]| {
            let mut clean = vec![0.0; PAIR * BLOCK];
            network
                .process_frames(
                    ndarray::ArrayView2::from_shape((1, PAIR * BLOCK), noisy).unwrap(),
                    ndarray::ArrayViewMut2::from_shape((1, PAIR * BLOCK), &mut clean).unwrap(),
                    &mut [0.0; PAIR],
                )
                .unwrap();
            clean
        };
        let (voice, other) = (input(3, 0.021), input(11, 0.05));
        let mut alone = denoise::Loaded::new().denoiser().unwrap();
        let expected: Vec<Vec<f32>> = voice
            .chunks_exact(PAIR * BLOCK)
            .map(|noisy| pair(&mut alone, noisy))
            .collect();

        let loaded = denoise::Loaded::new();
        let mut first = loaded.denoiser().unwrap();
        let mut second = loaded.denoiser().unwrap();
        assert!(std::sync::Arc::ptr_eq(first.networks(), second.networks()));
        for ((noisy, noise), expected) in voice
            .chunks_exact(PAIR * BLOCK)
            .zip(other.chunks_exact(PAIR * BLOCK))
            .zip(&expected)
        {
            pair(&mut second, noise);
            assert!(pair(&mut first, noisy) == *expected);
        }

        let weights = std::sync::Arc::downgrade(first.networks());
        drop(first);
        assert!(weights.upgrade().is_some(), "one still runs on them");
        drop(second);
        assert!(weights.upgrade().is_none(), "kept with nobody using them");
    }

    /// Runs a recording through both suppressors alone, without the rest of
    /// the microphone's processing: raw mono f32 48 kHz in full scale from
    /// `BACKCORD_NOISE_IN`, written to `BACKCORD_NOISE_OUT` + `deepfilternet.f32` and
    /// `rnnoise.f32`, with a CSV beside each of every block's microseconds
    /// (half its pair's),
    /// DeepFilterNet's SNR estimate and RNNoise's speech probability. It
    /// prints how long DeepFilterNet took to load and the memory it took.
    /// `BACKCORD_NOISE_LIMIT` limits the attenuation, in dB.
    #[test]
    #[ignore = "needs BACKCORD_NOISE_IN and BACKCORD_NOISE_OUT"]
    fn compares_suppressors() {
        let input: Vec<f32> = std::fs::read(std::env::var("BACKCORD_NOISE_IN").unwrap())
            .unwrap()
            .chunks_exact(4)
            .map(|bytes| f32::from_le_bytes(bytes.try_into().unwrap()) * 32768.0)
            .collect();
        let out = std::env::var("BACKCORD_NOISE_OUT").unwrap();
        let resident = || {
            let status = std::fs::read_to_string("/proc/self/status").unwrap();
            let line = status
                .lines()
                .find(|line| line.starts_with("VmRSS:"))
                .unwrap();
            line.split_whitespace()
                .nth(1)
                .unwrap()
                .parse::<f64>()
                .unwrap()
                / 1024.0
        };
        let (before, started) = (resident(), Instant::now());
        let limit =
            std::env::var("BACKCORD_NOISE_LIMIT").map_or(FULL, |limit| limit.parse().unwrap());
        if std::env::var("BACKCORD_DECLICK").is_ok_and(|value| value == "off") {
            set_declick(false);
        }
        let mut denoisers = vec![Denoiser::new(Suppressor::DeepFilterNet, limit)];
        println!(
            "DeepFilterNet loaded in {:?}, taking {:.1} MiB",
            started.elapsed(),
            resident() - before
        );
        denoisers.push(Denoiser::new(Suppressor::RNNoise, limit));
        let mut snr = df::tract::DfTract::new(
            df::tract::DfParams::default(),
            &df::tract::RuntimeParams::default(),
        )
        .unwrap();
        let mut vad = nnnoiseless::DenoiseState::new();
        let mut scratch = vec![0.0; BLOCK];
        for mut denoiser in denoisers {
            let suppressor = denoiser.suppressor();
            let (mut samples, mut rows) = (Vec::new(), String::from("us,snr,vad\n"));
            let mut times = Vec::new();
            for noisy in input.chunks_exact(PAIR * BLOCK) {
                let mut pair = [[0.0; BLOCK]; PAIR];
                pair.as_flattened_mut().copy_from_slice(noisy);
                let started = Instant::now();
                denoiser.pair(&mut pair, Sent::Gated, false);
                // Each block of the pair takes half its time.
                let took = started.elapsed().as_secs_f64() * 1e6 / PAIR as f64;
                for (noisy, block) in noisy.chunks_exact(BLOCK).zip(&pair) {
                    times.push(took);
                    let scaled: Vec<f32> = noisy.iter().map(|sample| sample / 32768.0).collect();
                    let estimate = snr
                        .process(
                            ndarray::ArrayView2::from_shape((1, BLOCK), &scaled).unwrap(),
                            ndarray::ArrayViewMut2::from_shape((1, BLOCK), &mut scratch).unwrap(),
                        )
                        .unwrap();
                    let probability = vad.process_frame(&mut scratch, noisy);
                    let _ = writeln!(rows, "{took:.1},{estimate:.2},{probability:.3}");
                    samples.extend(
                        block
                            .iter()
                            .flat_map(|sample| (sample / 32768.0).to_le_bytes()),
                    );
                }
            }
            let name = format!("{suppressor:?}").to_lowercase();
            std::fs::write(format!("{out}{name}.f32"), samples).unwrap();
            std::fs::write(format!("{out}{name}.csv"), rows).unwrap();
            times.sort_by(f64::total_cmp);
            let mean = times.iter().sum::<f64>() / times.len() as f64;
            println!(
                "{name}: {} blocks, mean {mean:.0} us, median {:.0} us, p99 {:.0} us, max {:.0} us",
                times.len(),
                times[times.len() / 2],
                times[times.len() * 99 / 100],
                times[times.len() - 1],
            );
        }
    }
}
