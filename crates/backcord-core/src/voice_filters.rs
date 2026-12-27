//! Filters for people's voices in a Discord call, before the compressor and
//! the voice limiter, as Voice & video chooses them: a high-pass at
//! [`HIGH_PASS`] that takes out rumble, hum and breath under the voice, and
//! a gate that silences a voice under a level, so the noise in someone's
//! pauses doesn't play. Bots go through neither. Neither adds latency: the
//! high-pass is a second-order IIR filter, the gate follows the voice as it
//! comes.

use crate::voice_compressor::{coefficient, gain, rung_out, rung_out_f64, sample, sample_f64};

/// The high-pass's cutoff, in Hz.
pub const HIGH_PASS: f32 = 100.0;
const SAMPLE_RATE: f32 = 48_000.0;

/// A 12 dB per octave Butterworth high-pass, one per voice, on both
/// channels; from [`STEEP_FROM`] two in a row, 24 dB per octave.
#[derive(Clone, Debug)]
pub struct HighPass {
    b: [f64; 3],
    a: [f64; 2],
    /// Each stage's last two inputs and outputs, of both channels.
    state: [[[f64; 2]; 4]; 2],
    /// One stage, or two.
    stages: usize,
    cutoff: f32,
}

/// The cutoff from which the high-pass is twice as steep, in Hz.
pub const STEEP_FROM: f32 = 300.0;

/// The cutoffs Voice & video offers, in Hz: rumble and hum; plosives and
/// a close microphone's boom too; and all a voice's body under its words.
/// 300 Hz, twice as steep, the most: a thin radio voice with no body.
pub const HIGH_PASS_CUTOFFS: [u16; 4] = [100, 150, 200, 300];

impl Default for HighPass {
    fn default() -> Self {
        Self::new(HIGH_PASS)
    }
}

impl HighPass {
    /// A high-pass at `cutoff` Hz.
    pub fn new(cutoff: f32) -> Self {
        let w0 = 2.0 * std::f64::consts::PI * f64::from(cutoff) / f64::from(SAMPLE_RATE);
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / (2.0 * std::f64::consts::FRAC_1_SQRT_2);
        let a0 = 1.0 + alpha;
        Self {
            b: [
                (1.0 + cos) / 2.0 / a0,
                -(1.0 + cos) / a0,
                (1.0 + cos) / 2.0 / a0,
            ],
            a: [-2.0 * cos / a0, (1.0 - alpha) / a0],
            state: [[[0.0; 2]; 4]; 2],
            stages: if cutoff >= STEEP_FROM { 2 } else { 1 },
            cutoff,
        }
    }

    pub fn cutoff(&self) -> f32 {
        self.cutoff
    }
    /// Filters `samples`, 48 kHz interleaved stereo, in place.
    pub fn process(&mut self, samples: &mut [i16]) {
        for pair in samples.chunks_exact_mut(2) {
            // Both channels side by side, so the processor can take them
            // at once.
            let mut values = [f64::from(pair[0]), f64::from(pair[1])];
            for state in &mut self.state[..self.stages] {
                let [x1, x2, y1, y2] = *state;
                let x = values;
                values = std::array::from_fn(|channel| {
                    self.b[0] * x[channel] + self.b[1] * x1[channel] + self.b[2] * x2[channel]
                        - self.a[0] * y1[channel]
                        - self.a[1] * y2[channel]
                });
                *state = [x, x1, values, y1];
            }
            pair.copy_from_slice(&values.map(sample_f64));
        }
        for value in self.state.as_flattened_mut().as_flattened_mut() {
            *value = rung_out_f64(*value);
        }
    }
}

/// How quickly the gate opens and closes, in seconds; how long it stays
/// open once the voice is under its level; and how far under, in dB, the
/// voice must go to close it, so a voice at the level doesn't flutter.
const GATE_OPEN: f32 = 0.001;
const GATE_CLOSE: f32 = 0.01;
const GATE_HOLD: f32 = 0.05;
const GATE_HYSTERESIS: f32 = 4.0;
/// How quickly the gate's level falls after a peak, in seconds.
const GATE_LEVEL_FALL: f32 = 0.02;

/// A noise gate, one per voice: it silences the voice while it stays under
/// the level, both channels together, opening in 1 ms and closing quickly:
/// over 10 ms after 50 ms of hold, its level falling in 20 ms. Closing in
/// 3 ms after 15 ms, with a level falling in 5 ms, broke words up.
#[derive(Clone, Debug, Default)]
pub struct Gate {
    /// The voice's level, a peak that falls slowly, in full scale.
    level: f32,
    open: bool,
    /// Samples it stays open for, after the voice went under the level.
    hold: u32,
    /// The gain applied now, 0 shut to 1 open.
    gain: f32,
}

impl Gate {
    /// Gates `samples`, 48 kHz interleaved stereo, in place, at
    /// `threshold` dBFS.
    pub fn process(&mut self, samples: &mut [i16], threshold: f32) {
        let open_at = 10f32.powf(threshold / 20.0);
        let close_at = 10f32.powf((threshold - GATE_HYSTERESIS) / 20.0);
        let fall = coefficient(GATE_LEVEL_FALL);
        let (opening, closing) = (coefficient(GATE_OPEN), coefficient(GATE_CLOSE));
        let hold = (GATE_HOLD * SAMPLE_RATE) as u32;
        for pair in samples.chunks_exact_mut(2) {
            let peak = f32::from(pair[0].unsigned_abs().max(pair[1].unsigned_abs())) / 32768.0;
            if peak > self.level {
                self.level = peak;
            } else {
                self.level -= self.level * fall;
            }
            if self.level >= open_at {
                self.open = true;
                self.hold = hold;
            } else if self.level < close_at {
                if self.hold > 0 {
                    self.hold -= 1;
                } else {
                    self.open = false;
                }
            }
            let (target, step) = if self.open {
                (1.0, opening)
            } else {
                (0.0, closing)
            };
            self.gain += (target - self.gain) * step;
            for value in pair {
                *value = sample(f32::from(*value) * self.gain);
            }
        }
        self.level = rung_out(self.level);
        self.gain = rung_out(self.gain);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(amplitude: f32, hz: f32, frames: usize) -> Vec<i16> {
        (0..frames)
            .flat_map(|at| {
                let phase = 2.0 * std::f32::consts::PI * hz * at as f32 / SAMPLE_RATE;
                let value = (amplitude * phase.sin()) as i16;
                [value, value]
            })
            .collect()
    }

    fn rms(samples: &[i16]) -> f32 {
        let sum: f64 = samples.iter().map(|s| f64::from(*s).powi(2)).sum();
        (sum / samples.len() as f64).sqrt() as f32
    }

    fn high_passed(hz: f32) -> f32 {
        let mut filter = HighPass::default();
        let input = tone(10_000.0, hz, 48_000);
        let mut output = input.clone();
        filter.process(&mut output);
        let tail = output.len() / 2;
        20.0 * (rms(&output[tail..]) / rms(&input[tail..])).log10()
    }

    #[test]
    fn a_higher_cutoff_takes_out_more_of_the_voices_body() {
        let at = |cutoff: f32, hz: f32| {
            let mut filter = HighPass::new(cutoff);
            let mut samples: Vec<i16> = (0..9_600)
                .flat_map(|at| {
                    let sample = ((at as f32 * std::f32::consts::TAU * hz / SAMPLE_RATE).sin()
                        * 10_000.0) as i16;
                    [sample, sample]
                })
                .collect();
            filter.process(&mut samples);
            let rms = |samples: &[i16]| {
                (samples
                    .iter()
                    .skip(4_800)
                    .map(|&s| f64::from(s).powi(2))
                    .sum::<f64>()
                    / (samples.len() - 4_800) as f64)
                    .sqrt()
            };
            20.0 * (rms(&samples) / (10_000.0 / 2f64.sqrt())).log10()
        };
        for cutoff in [100.0, 150.0, 200.0] {
            assert!(
                (at(cutoff, cutoff) + 3.0).abs() < 0.5,
                "{cutoff} Hz: {}",
                at(cutoff, cutoff)
            );
        }
        assert!(at(200.0, 120.0) < at(100.0, 120.0) - 6.0);
    }

    #[test]
    fn the_high_pass_takes_out_rumble_and_leaves_the_voice() {
        assert!(
            (high_passed(HIGH_PASS) + 3.0).abs() < 0.5,
            "-3 dB at the cutoff"
        );
        assert!(high_passed(25.0) < -20.0, "{}", high_passed(25.0));
        assert!(high_passed(1_000.0).abs() < 0.2);
    }

    #[test]
    fn the_gate_silences_what_is_under_its_level_and_lets_speech_through() {
        let mut gate = Gate::default();
        // Hiss at -50 dBFS under a -40 dB gate: shut.
        let mut hiss = tone(32768.0 * 10f32.powf(-50.0 / 20.0), 3_000.0, 9_600);
        gate.process(&mut hiss, -40.0);
        assert!(rms(&hiss[hiss.len() / 2..]) < 1.0);
        // Speech at -20 dBFS: open within a few ms, then as it comes.
        let speech = tone(32768.0 * 0.1, 300.0, 9_600);
        let mut out = speech.clone();
        gate.process(&mut out, -40.0);
        for (out, sample) in out[960..].iter().zip(&speech[960..]) {
            assert!((out - sample).abs() <= 2);
        }
        // Shut on silence, it comes to rest at nothing.
        let mut resting = gate.clone();
        resting.process(&mut vec![0; 48_000 * 4], -40.0);
        resting.process(&mut [0; 1920], -40.0);
        assert_eq!((resting.level, resting.gain), (0.0, 0.0));
        // Back to hiss: it stays open for the hold, then closes smoothly.
        let input = tone(32768.0 * 10f32.powf(-50.0 / 20.0), 3_000.0, 24_000);
        let mut hiss = input.clone();
        gate.process(&mut hiss, -40.0);
        let held = rms(&hiss[..2 * 4_800]);
        assert!(held > 50.0, "{held}");
        // Half a second on, closing smoothly: 25 dB down and falling.
        let left = rms(&hiss[hiss.len() - 4_800..]) / rms(&input);
        assert!(20.0 * left.log10() < -25.0, "{left}");
    }

    /// Each channel is filtered on its own, and after a voice silence leaves
    /// nothing in it so small that the processor slows down on it.
    #[test]
    fn the_high_pass_takes_each_channel_alone_and_comes_to_rest() {
        let (left, right) = (tone(9_000.0, 90.0, 4_800), tone(4_000.0, 700.0, 4_800));
        for cutoff in [100.0, 300.0] {
            let filtered = |samples: &[i16]| {
                let mut samples = samples.to_vec();
                HighPass::new(cutoff).process(&mut samples);
                samples
            };
            let both: Vec<i16> = left
                .chunks_exact(2)
                .zip(right.chunks_exact(2))
                .flat_map(|(left, right)| [left[0], right[0]])
                .collect();
            let (both, left, right) = (filtered(&both), filtered(&left), filtered(&right));
            for (at, pair) in both.chunks_exact(2).enumerate() {
                assert_eq!(pair, [left[at * 2], right[at * 2]]);
            }
        }
        let mut filter = HighPass::new(300.0);
        filter.process(&mut tone(9_000.0, 200.0, 960));
        for _ in 0..100 {
            filter.process(&mut [0; 1920]);
        }
        assert_eq!(filter.state, [[[0.0; 2]; 4]; 2]);
    }

    /// The gain follows the level in dB as worked out for each sample,
    /// whatever it is.
    #[test]
    fn the_expander_follows_its_level_in_decibels() {
        let mut expander = Expander::default();
        let (mut level, mut hold, mut expected) = (0f32, 0u32, 1f32);
        for amplitude in [20_000, 300, 40, 1_100, 0, 700, 20_000] {
            for _ in 0..4_800 {
                expander.process(&mut [amplitude, amplitude], -30.0);
                let peak = f32::from(amplitude) / 32768.0;
                level = if peak > level {
                    peak
                } else {
                    level - coefficient(EXPANDER_LEVEL_FALL) * (level - peak)
                };
                let under = -30.0 - 20.0 * level.max(1.0e-6).log10();
                let under = match under {
                    under if under <= -2.0 => 0.0,
                    under if under >= 2.0 => under,
                    under => (under + 2.0).powi(2) / 8.0,
                };
                let target = 10f32.powf(-(under * EXPANDER_SLOPE).min(EXPANDER_RANGE) / 20.0);
                if target >= expected {
                    hold = (EXPANDER_HOLD * SAMPLE_RATE) as u32;
                    expected += (target - expected) * coefficient(EXPANDER_UP);
                } else if hold > 0 {
                    hold -= 1;
                } else {
                    expected += (target - expected) * coefficient(EXPANDER_DOWN);
                }
                let gain = expander.gain;
                assert!(
                    (gain - expected).abs() < 5e-3,
                    "{amplitude}: {gain} {expected}"
                );
            }
        }
    }

    /// Both ears go down and up by one gain, whichever is louder.
    #[test]
    fn the_expander_keeps_a_voice_where_it_is() {
        let mut expander = Expander::default();
        for at in 0..48_000 {
            // From loud to under the level and back, twice a second.
            let loud = if at / 12_000 % 2 == 0 { 8_000 } else { 400 };
            let mut both = [loud, -loud / 4];
            expander.process(&mut both, -30.0);
            let [left, right] = both.map(i32::from);
            assert!((left + 4 * right).abs() <= 3, "{left} and {right} at {at}");
        }
    }

    #[test]
    fn the_expander_turns_the_voice_down_and_up_gradually() {
        let mut expander = Expander::default();
        // Hiss at -50 dBFS, 20 dB under the expander's level.
        let mut steepest = 0f32;
        for _ in 0..24_000 {
            let before = expander.gain;
            expander.process(&mut [104, 104], -30.0);
            steepest = steepest.max(before - expander.gain);
        }
        assert!(steepest < 0.01, "no step down: {steepest}");
        assert!((expander.gain - 0.1).abs() < 0.01, "{}", expander.gain);
        // Then a voice: up over about 1 ms, not at once.
        expander.process(&mut [3_277; 10], -30.0);
        assert!(expander.gain < 0.5, "{}", expander.gain);
        expander.process(&mut [3_277; 960], -30.0);
        assert!(expander.gain > 0.99, "{}", expander.gain);
    }
}

/// How much more it turns it down per dB under that (1:3); the most
/// it turns it down, in dB; its soft knee's width.
const EXPANDER_SLOPE: f32 = 2.0;
const EXPANDER_RANGE: f32 = 20.0;
const EXPANDER_KNEE: f32 = 4.0;
/// How quickly the expander's gain comes up and goes down, in seconds, and
/// how quickly its level falls after a peak.
const EXPANDER_UP: f32 = 0.001;
const EXPANDER_DOWN: f32 = 0.03;
const EXPANDER_LEVEL_FALL: f32 = 0.02;
/// How long the expander holds its gain once the voice falls, in seconds:
/// without it the gain followed each wave of a low voice, and buzzed.
const EXPANDER_HOLD: f32 = 0.03;

/// A downward expander, one per voice, before the gate: under a level
/// its own level, set apart from the gate's, it turns the voice down gradually, after 30 ms of
/// hold, over 30 ms, 2 dB more for
/// each dB under (1:3), at most 20 dB, so the gate's cut, under it, isn't
/// heard as a step. It follows the voice as it comes, with no look-ahead:
/// no latency.
#[derive(Clone, Debug)]
pub struct Expander {
    /// The voice's level, a peak that falls quickly, in full scale.
    level: f32,
    /// The gain applied now, in full scale.
    gain: f32,
    /// Samples left before the gain may go down.
    hold: u32,
}

impl Default for Expander {
    fn default() -> Self {
        Self {
            level: 0.0,
            gain: 1.0,
            hold: 0,
        }
    }
}

impl Expander {
    /// Expands `samples`, 48 kHz interleaved stereo, in place, under
    /// `start` dBFS.
    pub fn process(&mut self, samples: &mut [i16], start: f32) {
        let fall = coefficient(EXPANDER_LEVEL_FALL);
        let (up, down) = (coefficient(EXPANDER_UP), coefficient(EXPANDER_DOWN));
        // The level the knee ends at: a voice over it plays whole, however
        // loud it is.
        let whole = 10f32.powf((start + EXPANDER_KNEE / 2.0) / 20.0);
        for pair in samples.chunks_exact_mut(2) {
            let peak = pair
                .iter()
                .map(|sample| f32::from(*sample).abs() / 32768.0)
                .fold(0.0, f32::max);
            self.level = if peak > self.level {
                peak
            } else {
                self.level - fall * (self.level - peak)
            };
            let target = if self.level >= whole {
                1.0
            } else {
                let db = self.level.max(1.0e-6).ln() * (20.0 / std::f32::consts::LN_10);
                let under = start - db;
                let under = if under >= EXPANDER_KNEE / 2.0 {
                    under
                } else {
                    let x = (under + EXPANDER_KNEE / 2.0).max(0.0);
                    x * x / (2.0 * EXPANDER_KNEE)
                };
                gain(-(under * EXPANDER_SLOPE).min(EXPANDER_RANGE))
            };
            if target >= self.gain {
                self.hold = (EXPANDER_HOLD * SAMPLE_RATE) as u32;
                self.gain += (target - self.gain) * up;
            } else if self.hold > 0 {
                self.hold -= 1;
            } else {
                self.gain += (target - self.gain) * down;
            }
            for value in pair.iter_mut() {
                *value = sample(f32::from(*value) * self.gain);
            }
        }
        self.level = rung_out(self.level);
        if !self.gain.is_finite() || !self.level.is_finite() {
            *self = Self::default();
        }
    }
}
