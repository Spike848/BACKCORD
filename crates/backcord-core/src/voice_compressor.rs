//! The voice compressor: Voice & video's Voice compressor evens out each
//! person's voice in a Discord call, turning its loud parts down by a 4:1
//! ratio above -30 dBFS, so loud and quiet people play closer together.
//! Bots, music bots among them, aren't compressed; nor streams' sound, the
//! soundboard or BACKCORD's own sounds.
//!
//! Like the voice limiter it turns the gain, never each sample on its own:
//! the level is a short running mean of the voice's power, the gain follows
//! it down in [`ATTACK`] and back up in [`RELEASE`], with a soft knee, so
//! the wave keeps its shape. [`MAKEUP`] then brings speech at -20 dBFS back
//! to where it was: quieter voices come up, louder ones go down.

/// The level from which the voice is turned down, in dBFS.
pub const THRESHOLD: f32 = -30.0;
/// Above the threshold, 4 dB in come out as 1.
pub const RATIO: f32 = 4.0;
/// The soft knee's width, in dB, around the threshold.
const KNEE: f32 = 6.0;
/// How quickly the gain goes down and comes back up, in seconds.
pub const ATTACK: f32 = 0.005;
pub const RELEASE: f32 = 0.06;
/// How long the level's running mean of the power takes, in seconds.
const DETECTION: f32 = 0.005;
/// The gain added after compressing, in dB: what speech at -20 dBFS loses.
pub const MAKEUP: f32 = 7.5;
const SAMPLE_RATE: f32 = 48_000.0;

/// How hard the compressor works, as Voice & video's three choices offer:
/// each its threshold, ratio and speed, its makeup bringing speech at
/// -20 dBFS back to where it was.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Preset {
    /// 2:1 above -24 dBFS, slowly: levels a little, unheard.
    Light,
    /// 4:1 above -30 dBFS: as the compressor always was.
    #[default]
    Medium,
    /// 8:1 above -36 dBFS, quickly: loud and quiet voices come out alike.
    Strong,
}

impl Preset {
    pub const ALL: [Preset; 3] = [Preset::Light, Preset::Medium, Preset::Strong];

    /// Threshold (dBFS), ratio, attack and release (s).
    fn shape(self) -> (f32, f32, f32, f32) {
        match self {
            Preset::Light => (-24.0, 2.0, 0.01, 0.15),
            Preset::Medium => (THRESHOLD, RATIO, ATTACK, RELEASE),
            Preset::Strong => (-36.0, 8.0, 0.003, 0.04),
        }
    }

    /// The makeup, in dB: what speech at -20 dBFS loses.
    pub fn makeup(self) -> f32 {
        let (threshold, ratio, _, _) = self.shape();
        -reduction(-20.0, threshold, ratio)
    }
}

/// One voice's compressor.
#[derive(Clone, Debug, Default)]
pub struct Compressor {
    /// The running mean of the power, in full scale.
    power: f32,
    /// The gain change applied now, in dB, 0 or below.
    reduction: f32,
}

/// How far a level is turned down, in dB, before the makeup.
fn reduction(level: f32, threshold: f32, ratio: f32) -> f32 {
    let over = level - threshold;
    let slope = 1.0 / ratio - 1.0;
    if 2.0 * over < -KNEE {
        0.0
    } else if 2.0 * over.abs() <= KNEE {
        slope * (over + KNEE / 2.0).powi(2) / (2.0 * KNEE)
    } else {
        slope * over
    }
}

/// The one-pole smoothing step that covers about 63% of the way in
/// `seconds` at 48 kHz.
pub(crate) fn coefficient(seconds: f32) -> f32 {
    1.0 - (-1.0 / (seconds * SAMPLE_RATE)).exp()
}

/// A level or gain that falls towards nothing, or nothing once it's far
/// under what's heard: in silence it would fall on into numbers so small
/// that a processor takes a hundred times as long over each.
pub(crate) fn rung_out(value: f32) -> f32 {
    if value.abs() < 1e-15 { 0.0 } else { value }
}

/// As [`rung_out`], a filter's state.
pub(crate) fn rung_out_f64(value: f64) -> f64 {
    if value.abs() < 1e-15 { 0.0 } else { value }
}

/// `value` as the nearest sample, halves away from 0, and the loudest one
/// past what a sample holds. `f32::round` would be a call into the C library
/// for each sample on the processors BACKCORD is built for; adding just under
/// a half and cutting the rest off gives the same number.
pub(crate) fn sample(value: f32) -> i16 {
    (value + 0.499_999_97_f32.copysign(value)) as i16
}

/// As [`sample`], from an `f64`.
pub(crate) fn sample_f64(value: f64) -> i16 {
    (value + 0.499_999_999_999_999_94_f64.copysign(value)) as i16
}

/// The full scale gain of `decibels`: 10^(dB/20), by the exponential, which
/// takes less than `powf`.
pub(crate) fn gain(decibels: f32) -> f32 {
    (decibels * (std::f32::consts::LN_10 / 20.0)).exp()
}

impl Compressor {
    /// Compresses `samples`, 48 kHz interleaved stereo, in place, both
    /// channels by the same gain.
    pub fn process(&mut self, samples: &mut [i16]) {
        self.process_with(samples, Preset::Medium);
    }

    /// Compresses `samples` as `preset` says.
    pub fn process_with(&mut self, samples: &mut [i16], preset: Preset) {
        let (threshold, ratio, attack, release) = preset.shape();
        let makeup = preset.makeup();
        let detection = coefficient(DETECTION);
        let attack = coefficient(attack);
        let release = coefficient(release);
        // The power the knee starts at: a voice under it isn't turned down,
        // whatever its level is.
        let quiet = 10f32.powf((threshold - KNEE / 2.0) / 10.0);
        for pair in samples.chunks_exact_mut(2) {
            let peak = f32::from(pair[0].unsigned_abs().max(pair[1].unsigned_abs())) / 32768.0;
            self.power += (peak * peak - self.power) * detection;
            let target = if self.power < quiet {
                0.0
            } else {
                let level = self.power.ln() * (10.0 / std::f32::consts::LN_10);
                reduction(level, threshold, ratio)
            };
            let step = if target < self.reduction {
                attack
            } else {
                release
            };
            self.reduction += (target - self.reduction) * step;
            let gain = gain(self.reduction + makeup);
            for value in pair {
                *value = sample(f32::from(*value) * gain);
            }
        }
        self.power = rung_out(self.power);
        self.reduction = rung_out(self.reduction);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(amplitude: f32, frames: usize) -> Vec<i16> {
        (0..frames)
            .flat_map(|at| {
                let value = (amplitude * (at as f32 * 0.06).sin()) as i16;
                [value, value]
            })
            .collect()
    }

    fn rms(samples: &[i16]) -> f32 {
        let sum: f64 = samples.iter().map(|s| f64::from(*s).powi(2)).sum();
        let rms = (sum / samples.len() as f64).sqrt() as f32 / 32768.0;
        20.0 * rms.log10()
    }

    /// The level a steady tone settles at.
    fn settled(amplitude: f32) -> (f32, f32) {
        let mut compressor = Compressor::default();
        let input = tone(amplitude, 48_000);
        let mut output = input.clone();
        compressor.process(&mut output);
        let tail = output.len() / 2;
        (rms(&input[tail..]), rms(&output[tail..]))
    }

    #[test]
    fn the_presets_go_from_light_to_strong_and_medium_is_as_before() {
        assert!((Preset::Medium.makeup() - MAKEUP).abs() < 0.01);
        let spread = |preset: Preset| {
            let settle = |amplitude: f32| {
                let mut compressor = Compressor::default();
                let mut output = tone(amplitude, 48_000);
                compressor.process_with(&mut output, preset);
                rms(&output[output.len() / 2..])
            };
            settle(20_000.0) - settle(2_000.0)
        };
        let (light, medium, strong) = (
            spread(Preset::Light),
            spread(Preset::Medium),
            spread(Preset::Strong),
        );
        assert!(
            light > medium && medium > strong,
            "{light} {medium} {strong}"
        );
    }

    #[test]
    fn above_the_threshold_four_db_come_out_as_one() {
        let (loud_in, loud_out) = settled(16_000.0);
        let (less_in, less_out) = settled(8_000.0);
        let ratio = (loud_in - less_in) / (loud_out - less_out);
        assert!((ratio - RATIO).abs() < 0.4, "{ratio}");
    }

    #[test]
    fn speech_at_minus_twenty_keeps_its_level_and_shouting_goes_down() {
        // A tone's power level is its RMS: -20 dBFS RMS.
        let amplitude = 32768.0 * 10f32.powf(-20.0 / 20.0) * 2f32.sqrt();
        let (input, output) = settled(amplitude);
        assert!((output - input).abs() < 1.0, "{input} {output}");
        let (input, output) = settled(30_000.0);
        assert!(output < input - 8.0, "{input} {output}");
    }

    #[test]
    fn a_loud_voice_keeps_its_shape() {
        let mut compressor = Compressor::default();
        let input = tone(30_000.0, 48_000);
        let mut output = input.clone();
        compressor.process(&mut output);
        let tail = output.len() / 2;
        let share = rms(&output[tail..]) - rms(&input[tail..]);
        let share = 10f32.powf(share / 20.0);
        for (out, sample) in output[tail..].iter().zip(&input[tail..]) {
            assert!((f32::from(*out) - f32::from(*sample) * share).abs() < 300.0);
        }
    }

    #[test]
    fn a_sample_is_the_nearest_as_round_gives_it() {
        let mut values: Vec<f32> = (-70_000..70_000).map(|half| half as f32 / 2.0).collect();
        let around: Vec<f32> = values
            .iter()
            .flat_map(|value| [value.next_down(), value.next_up()])
            .collect();
        values.extend(around);
        values.extend([-0.0, 1e9, -1e9, f32::NAN, f32::INFINITY]);
        for value in values {
            let rounded = value.round().clamp(-32768.0, 32767.0) as i16;
            assert_eq!(sample(value), rounded, "{value}");
            let value = f64::from(value);
            for value in [value.next_down(), value, value.next_up()] {
                let rounded = value.round().clamp(-32768.0, 32767.0) as i16;
                assert_eq!(sample_f64(value), rounded, "{value}");
            }
        }
    }

    /// The voice comes out as the level in dB, worked out for each sample
    /// whatever it is, makes it.
    #[test]
    fn it_compresses_as_its_levels_in_decibels_say() {
        let mut input = Vec::new();
        for amplitude in [30.0, 600.0, 1_500.0, 30_000.0, 0.0, 9_000.0, 200.0] {
            input.extend(tone(amplitude, 4_800));
        }
        for preset in Preset::ALL {
            let mut output = input.clone();
            Compressor::default().process_with(&mut output, preset);
            let (threshold, ratio, attack, release) = preset.shape();
            let (attack, release) = (coefficient(attack), coefficient(release));
            let (mut power, mut down) = (0f32, 0f32);
            for (pair, out) in input.chunks_exact(2).zip(output.chunks_exact(2)) {
                let peak = f32::from(pair[0].unsigned_abs()) / 32768.0;
                power += (peak * peak - power) * coefficient(DETECTION);
                let target = reduction(10.0 * (power + 1e-12).log10(), threshold, ratio);
                down += (target - down) * if target < down { attack } else { release };
                let gain = 10f32.powf((down + preset.makeup()) / 20.0);
                let expected = (f32::from(pair[0]) * gain).round().clamp(-32768.0, 32767.0);
                assert!((f32::from(out[0]) - expected).abs() <= 1.0, "{preset:?}");
            }
        }
    }

    /// A quiet voice that goes on for long leaves no gain change so small
    /// that the processor slows down on it.
    #[test]
    fn the_gain_change_comes_to_rest() {
        let mut compressor = Compressor::default();
        compressor.process(&mut tone(30_000.0, 9_600));
        for _ in 0..400 {
            compressor.process(&mut tone(100.0, 960));
        }
        assert_eq!(compressor.reduction, 0.0);
    }

    #[test]
    fn it_comes_back_up_quickly_after_a_shout() {
        let mut compressor = Compressor::default();
        let mut shout = tone(30_000.0, 9_600);
        compressor.process(&mut shout);
        assert!(compressor.reduction < -15.0);
        let mut quiet = tone(300.0, 14_400);
        compressor.process(&mut quiet);
        assert!(compressor.reduction > -0.5, "{}", compressor.reduction);
    }
}
