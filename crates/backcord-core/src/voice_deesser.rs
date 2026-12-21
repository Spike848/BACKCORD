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

    fn process(&mut self, x: f64, channel: usize) -> f64 {
        let y = self.b0 * x + self.z1[channel];
        self.z1[channel] = self.b1 * x - self.a1 * y + self.z2[channel];
        self.z2[channel] = self.b2 * x - self.a2 * y;
        y
    }

    /// Clears a state gone NaN or infinite.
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
        for frame in samples.chunks_exact_mut(CHANNELS) {
            let (mut band, mut rest) = (0.0f64, 0.0f64);
            for (channel, sample) in frame.iter().enumerate() {
                let x = f64::from(*sample) / 32768.0;
                let b = self.band[0].process(x, channel);
                let b = self.band[1].process(b, channel);
                let r = self.rest[0].process(x, channel);
                let r = self.rest[1].process(r, channel);
                band = band.max(b * b);
                rest = rest.max(r * r);
            }
            self.band_energy = band + energy * (self.band_energy - band);
            self.rest_energy = rest + energy * (self.rest_energy - rest);
            let band_db = 10.0 * (self.band_energy + 1.0e-20).log10() + 3.0;
            let relative =
                10.0 * ((self.band_energy + 1.0e-20) / (self.rest_energy + 1.0e-12)).log10();
            let target = if band_db > FLOOR {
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
            let gain = 10f64.powf(self.reduction / 20.0);
            for sample in frame.iter_mut() {
                let late = std::mem::replace(&mut self.delay[self.at], *sample);
                self.at = (self.at + 1) % self.delay.len();
                *sample = (f64::from(late) * gain).round() as i16;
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
