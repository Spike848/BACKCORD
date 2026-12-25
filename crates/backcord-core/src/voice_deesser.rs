//! The de-esser: Voice & video's De-esser, off unless turned on, takes the
//! harsh "s" and "sh" out of each person's voice in a Discord call, after
//! the compressor. It is BACKQUALIZER's De-esser, set as its
//! "Intelligente" detection on "Tutto il segnale": the band of the "s",
//! 5 to 20 kHz, is weighed against the rest of the voice under 3.5 kHz, so
//! it doesn't depend on how loud someone speaks; when the band is more than
//! [`RELATIVE_THRESHOLD`] over the rest (40% sensitivity), the whole voice
//! is turned down by how much, with a 4 dB soft knee, at most
//! [`MOST_REDUCTION`]. The gain goes down in 0.5 ms and back up in 50 ms,
//! and the voice is delayed by [`LOOK_AHEAD`] samples, about 2 ms, so the
//! gain is down before the "s" plays, as BACKQUALIZER's linear-phase filter
//! delays it.

use crate::voice_compressor::{rung_out_f64, sample_f64};

/// Where the band of the "s" starts and ends, in Hz.
pub const BAND_START: f64 = 5000.0;
pub const BAND_END: f64 = 20000.0;
/// BACKQUALIZER's sensitivity, in percent.
pub const SENSITIVITY: f64 = 40.0;
/// How many dB the band must be over the rest of the voice: 6 dB at 0%
/// sensitivity, down 0.24 dB per percent.
pub const RELATIVE_THRESHOLD: f64 = 6.0 - 0.24 * SENSITIVITY;
/// The most the voice is turned down, in dB.
pub const MOST_REDUCTION: f64 = 7.0;
/// The soft knee's width, in dB.
const KNEE: f64 = 4.0;
/// Under this the band is silence, and nothing is turned down, in dB.
const FLOOR: f64 = -60.0;
/// The running mean of each band's power, the gain's attack and release,
/// in ms.
const ENERGY_MS: f64 = 1.5;
const ATTACK_MS: f64 = 0.5;
const RELEASE_MS: f64 = 50.0;
/// Turned down by less than this, in dB, even the loudest sample rounds back
/// to itself: the voice plays as it came.
const NOTHING: f64 = 1.0e-4;
/// The delay, in samples a channel: half BACKQUALIZER's 191-tap filter at
/// 48 kHz.
pub const LOOK_AHEAD: usize = 95;
const SAMPLE_RATE: f64 = 48_000.0;
const CHANNELS: usize = 2;

/// A second-order filter, transposed direct form II.
#[derive(Clone, Copy, Debug, Default)]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    z1: [f64; CHANNELS],
    z2: [f64; CHANNELS],
}

impl Biquad {
    /// A 12 dB per octave high- or low-pass at `frequency`, of quality `q`.
    fn pass(frequency: f64, q: f64, high: bool) -> Self {
        let w = std::f64::consts::TAU * frequency / SAMPLE_RATE;
        let (cos, alpha) = (w.cos(), w.sin() / (2.0 * q));
        let a0 = 1.0 + alpha;
        let (b0, b1) = if high {
            ((1.0 + cos) / 2.0, -(1.0 + cos))
        } else {
            ((1.0 - cos) / 2.0, 1.0 - cos)
        };
        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b0 / a0,
            a1: -2.0 * cos / a0,
            a2: (1.0 - alpha) / a0,
            ..Self::default()
        }
    }

    /// Filters the next sample of each channel, side by side, so the
    /// processor can take both at once.
    fn process(&mut self, x: [f64; CHANNELS]) -> [f64; CHANNELS] {
        std::array::from_fn(|channel| {
            let x = x[channel];
            let y = self.b0 * x + self.z1[channel];
            self.z1[channel] = self.b1 * x - self.a1 * y + self.z2[channel];
            self.z2[channel] = self.b2 * x - self.a2 * y;
            y
        })
    }

    /// Clears a state gone NaN or infinite, or rung out in silence.
    fn sanitize(&mut self) {
        if !self
            .z1
            .iter()
            .chain(&self.z2)
            .all(|value| value.is_finite())
        {
            self.z1 = [0.0; CHANNELS];
            self.z2 = [0.0; CHANNELS];
        }
        self.z1 = self.z1.map(rung_out_f64);
        self.z2 = self.z2.map(rung_out_f64);
    }
}

fn coefficient(ms: f64) -> f64 {
    (-1.0 / (ms * 0.001 * SAMPLE_RATE)).exp()
}

/// How far over the threshold, through the soft knee.
fn soft_over(over: f64) -> f64 {
    if over <= -KNEE * 0.5 {
        0.0
    } else if over >= KNEE * 0.5 {
        over
    } else {
        let x = over + KNEE * 0.5;
        x * x / (2.0 * KNEE)
    }
}

/// One voice's de-esser.
#[derive(Clone, Debug)]
pub struct DeEsser {
    band: [Biquad; 2],
    rest: [Biquad; 2],
    band_energy: f64,
    rest_energy: f64,
    /// The gain, in dB: 0 or under.
    reduction: f64,
    /// The last [`LOOK_AHEAD`] frames of samples, interleaved, and where
    /// the next goes.
    delay: Vec<i16>,
    at: usize,
}

impl Default for DeEsser {
    fn default() -> Self {
        let rest = BAND_START * 0.7;
        Self {
            band: [
                Biquad::pass(BAND_START, 0.5412, true),
                Biquad::pass(BAND_END, std::f64::consts::FRAC_1_SQRT_2, false),
            ],
            rest: [
                Biquad::pass(rest.min(4000.0), 0.5412, false),
                Biquad::pass(rest.min(4000.0), 1.3066, false),
            ],
            band_energy: 0.0,
            rest_energy: 0.0,
            reduction: 0.0,
            delay: vec![0; LOOK_AHEAD * CHANNELS],
            at: 0,
        }
    }
}

impl DeEsser {
    /// De-esses `samples`, interleaved stereo at 48 kHz, in place.
    pub fn process(&mut self, samples: &mut [i16]) {
        let energy = coefficient(ENERGY_MS);
        let (attack, release) = (coefficient(ATTACK_MS), coefficient(RELEASE_MS));
        // The band's power at the floor, and how many times the rest's it is
        // where the knee starts: most of a voice is under one or the other,
        // and needs no level in dB.
        let floor = 10f64.powf((FLOOR - 3.0) / 10.0);
        let knee = 10f64.powf((RELATIVE_THRESHOLD - KNEE * 0.5) / 10.0);
        let in_db = 10.0 / std::f64::consts::LN_10;
        let from_db = std::f64::consts::LN_10 / 20.0;
        for frame in samples.chunks_exact_mut(CHANNELS) {
            let x = [frame[0], frame[1]].map(|sample| f64::from(sample) / 32768.0);
            let band = self.band[0].process(x);
            let band = self.band[1].process(band).map(|b| b * b);
            let rest = self.rest[0].process(x);
            let rest = self.rest[1].process(rest).map(|r| r * r);
            let (band, rest) = (band[0].max(band[1]), rest[0].max(rest[1]));
            self.band_energy = band + energy * (self.band_energy - band);
            self.rest_energy = rest + energy * (self.rest_energy - rest);
            let (band, rest) = (self.band_energy, self.rest_energy + 1.0e-12);
            let target = if band > floor && band > rest * knee {
                let relative = in_db * (band / rest).ln();
                -soft_over(relative - RELATIVE_THRESHOLD).min(MOST_REDUCTION)
            } else {
                0.0
            };
            let speed = if target < self.reduction {
                attack
            } else {
                release
            };
            self.reduction = target + speed * (self.reduction - target);
            let gain = if self.reduction > -NOTHING {
                1.0
            } else {
                (self.reduction * from_db).exp()
            };
            for sample in frame.iter_mut() {
                let late = std::mem::replace(&mut self.delay[self.at], *sample);
                self.at = (self.at + 1) % self.delay.len();
                *sample = sample_f64(f64::from(late) * gain);
            }
        }
        for filter in self.band.iter_mut().chain(&mut self.rest) {
            filter.sanitize();
        }
        if !(self.band_energy.is_finite()
            && self.rest_energy.is_finite()
            && self.reduction.is_finite())
        {
            self.band_energy = 0.0;
            self.rest_energy = 0.0;
            self.reduction = 0.0;
        }
        self.band_energy = rung_out_f64(self.band_energy);
        self.rest_energy = rung_out_f64(self.rest_energy);
        self.reduction = rung_out_f64(self.reduction);
    }

    /// How much the voice is turned down now, in dB: 0 or under.
    pub fn reduction(&self) -> f64 {
        self.reduction
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 20 ms of a stereo sine at `hz` and `level` of full scale.
    fn sine(hz: f64, level: f64, start: usize) -> Vec<i16> {
        (start..start + 960)
            .flat_map(|n| {
                let v =
                    (std::f64::consts::TAU * hz * n as f64 / SAMPLE_RATE).sin() * level * 32767.0;
                [v as i16, v as i16]
            })
            .collect()
    }

    #[test]
    fn a_voice_under_the_band_passes_as_it_is_only_later() {
        let mut deesser = DeEsser::default();
        let mut played = Vec::new();
        for frame in 0..20 {
            let mut samples = sine(300.0, 0.5, frame * 960);
            deesser.process(&mut samples);
            played = samples;
        }
        assert!(deesser.reduction() > -0.1, "{}", deesser.reduction());
        let expected = sine(300.0, 0.5, 19 * 960 - LOOK_AHEAD);
        let most = played
            .iter()
            .zip(&expected)
            .map(|(a, b)| (i32::from(*a) - i32::from(*b)).abs())
            .max()
            .unwrap();
        assert!(most <= 2, "{most}");
    }

    #[test]
    fn a_hiss_alone_is_turned_down_at_most_seven_db() {
        let mut deesser = DeEsser::default();
        for frame in 0..20 {
            let mut samples = sine(7000.0, 0.3, frame * 960);
            deesser.process(&mut samples);
        }
        assert!(
            (deesser.reduction() + MOST_REDUCTION).abs() < 0.2,
            "{}",
            deesser.reduction()
        );
    }

    /// The voice comes out as the levels in dB, worked out for each sample
    /// whatever they are, make it.
    #[test]
    fn it_turns_down_as_its_levels_in_decibels_say() {
        // A voice with an "s" now and then, its channels not alike.
        let input: Vec<i16> = (0..48_000)
            .flat_map(|n| {
                let at = |hz: f64| (std::f64::consts::TAU * hz * n as f64 / SAMPLE_RATE).sin();
                let hiss = if (n / 4_800) % 3 == 1 { 9_000.0 } else { 60.0 };
                let left = 7_000.0 * at(220.0) + hiss * at(7_300.0);
                [left as i16, (left * 0.6 + 500.0 * at(900.0)) as i16]
            })
            .collect();
        let mut output = input.clone();
        let mut deesser = DeEsser::default();
        for frame in output.chunks_mut(1920) {
            deesser.process(frame);
        }

        let filters = DeEsser::default();
        let (mut band, mut rest) = (filters.band, filters.rest);
        let (mut band_energy, mut rest_energy, mut reduction) = (0f64, 0f64, 0f64);
        let mut turned = 0;
        for (n, frame) in input.chunks_exact(2).enumerate() {
            let x = [frame[0], frame[1]].map(|sample| f64::from(sample) / 32768.0);
            let once = band[0].process(x);
            let b = band[1].process(once);
            let once = rest[0].process(x);
            let r = rest[1].process(once);
            let (b, r) = (
                b[0].powi(2).max(b[1].powi(2)),
                r[0].powi(2).max(r[1].powi(2)),
            );
            band_energy = b + coefficient(ENERGY_MS) * (band_energy - b);
            rest_energy = r + coefficient(ENERGY_MS) * (rest_energy - r);
            let band_db = 10.0 * (band_energy + 1.0e-20).log10() + 3.0;
            let relative = 10.0 * ((band_energy + 1.0e-20) / (rest_energy + 1.0e-12)).log10();
            let target = if band_db > FLOOR {
                -soft_over(relative - RELATIVE_THRESHOLD).min(MOST_REDUCTION)
            } else {
                0.0
            };
            let speed = coefficient(if target < reduction {
                ATTACK_MS
            } else {
                RELEASE_MS
            });
            reduction = target + speed * (reduction - target);
            turned += usize::from(reduction < -1.0);
            let Some(late) = n.checked_sub(LOOK_AHEAD) else {
                continue;
            };
            for channel in 0..2 {
                let expected = f64::from(input[late * 2 + channel]) * 10f64.powf(reduction / 20.0);
                let played = f64::from(output[n * 2 + channel]);
                assert!((played - expected.round()).abs() <= 1.0, "{n}");
            }
        }
        assert!(turned > 4_800, "it turned something down: {turned}");
    }

    /// After a voice, silence leaves nothing in it so small that the
    /// processor slows down on it.
    #[test]
    fn it_comes_to_rest_in_silence() {
        let mut deesser = DeEsser::default();
        deesser.process(&mut sine(7000.0, 0.3, 0));
        for _ in 0..200 {
            deesser.process(&mut [0; 1920]);
        }
        for filter in deesser.band.iter().chain(&deesser.rest) {
            assert_eq!((filter.z1, filter.z2), ([0.0; 2], [0.0; 2]));
        }
        assert_eq!((deesser.band_energy, deesser.rest_energy), (0.0, 0.0));
        assert_eq!(deesser.reduction, 0.0);
    }

    #[test]
    fn silence_stays_silence() {
        let mut deesser = DeEsser::default();
        let mut samples = vec![0i16; 1920];
        deesser.process(&mut samples);
        assert!(samples.iter().all(|s| *s == 0));
        assert_eq!(deesser.reduction(), 0.0);
    }

    #[test]
    fn the_threshold_is_backqualizers_at_forty_percent() {
        assert!((RELATIVE_THRESHOLD + 3.6).abs() < 1e-9);
    }
}
