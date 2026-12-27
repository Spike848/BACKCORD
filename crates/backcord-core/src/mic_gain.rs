//! The microphone's volume ([`crate::volume::microphone`]) as one gain that
//! never lifts a peak into clipping, ramped across each block so a change
//! doesn't click; in Discord calls and in LiveKit's, which WebRTC captures
//! itself.

/// Samples are in 16-bit range, as WebRTC processes them.
const FULL_SCALE: f32 = 32768.0;
/// Raising never pushes a peak past this.
const CEILING: f32 = 0.9 * FULL_SCALE;

/// The fewest samples the gain comes down over once a voice gets too loud
/// for it: 1 ms at 48 kHz.
const SHORTEST_FALL: usize = 48;

/// Sets LiveKit's calls' microphone to its volume too.
pub fn install() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        webrtc_sys::capture::set_capture_processor(|| Box::new(Capture(MicGain::default())));
    });
}

struct Capture(MicGain);

impl webrtc_sys::capture::CaptureProcessor for Capture {
    fn ramp(&mut self, samples: &[f32], _sample_rate: u32) -> (f32, f32) {
        self.0.ramp(samples, crate::volume::microphone())
    }
}

/// One microphone's gain.
#[derive(Debug)]
pub struct MicGain {
    /// The linear gain the last block ended at.
    applied: f32,
}

impl Default for MicGain {
    fn default() -> Self {
        Self { applied: 1.0 }
    }
}

impl MicGain {
    /// Sets a block of about 10 ms to `volume`, a linear gain, in place.
    pub fn process(&mut self, samples: &mut [f32], volume: f32) {
        let before = self.applied;
        let (from, to) = self.ramp(samples, volume);
        if before > from {
            // The last block's gain would lift a peak of this one too far.
            // Starting at a lower one clicks, so it falls by the time the
            // first such peak comes.
            let peak = samples
                .iter()
                .position(|sample| sample.abs() * before > CEILING)
                .unwrap_or(0);
            let fall = peak.max(SHORTEST_FALL) as f32;
            for (index, sample) in samples.iter_mut().enumerate() {
                let gain = before + (to - before) * ((index + 1) as f32 / fall).min(1.0);
                // A peak right at the start comes before the gain is down.
                let most = CEILING.max(sample.abs());
                *sample = (*sample * gain).clamp(-most, most);
            }
            return;
        }
        let count = samples.len() as f32;
        for (index, sample) in samples.iter_mut().enumerate() {
            *sample *= from + (to - from) * (index + 1) as f32 / count;
        }
    }

    /// The linear gains the block should start and end at, which it ramps
    /// between.
    pub fn ramp(&mut self, samples: &[f32], volume: f32) -> (f32, f32) {
        if samples.is_empty() {
            return (self.applied, self.applied);
        }
        let peak = samples
            .iter()
            .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
        let room = if peak > 0.0 {
            (CEILING / peak).max(1.0)
        } else {
            f32::MAX
        };
        let from = self.applied.min(room);
        let to = volume.min(room);
        self.applied = to;
        (from, to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_volume_applies_without_lifting_a_peak_into_clipping() {
        let mut gain = MicGain::default();
        let mut quiet = vec![1000.0; 480];
        gain.process(&mut quiet, 2.0);
        assert!((quiet[479] - 2000.0).abs() < 1.0, "doubled by its end");
        let mut loud = vec![20000.0; 480];
        gain.process(&mut loud, 2.0);
        assert!(loud.iter().all(|sample| *sample <= CEILING + 1.0));
        let mut halved = vec![1000.0; 480];
        let mut gain = MicGain::default();
        gain.process(&mut halved, 0.5);
        assert!((halved[479] - 500.0).abs() < 1.0);
    }

    /// Someone at 200 % who gets loud: the gain dropped between two samples
    /// as the loud block began, and each word's start clicked.
    #[test]
    fn a_boosted_voice_getting_loud_makes_no_step() {
        let mut gain = MicGain::default();
        let mut quiet = vec![1000.0; 480];
        gain.process(&mut quiet, 2.0);
        let mut rising: Vec<f32> = (0..480).map(|at| 1000.0 + 40.0 * at as f32).collect();
        gain.process(&mut rising, 2.0);
        let sent = [&quiet[479..], &rising[..]].concat();
        for two in sent.windows(2) {
            assert!((two[1] - two[0]).abs() < 100.0, "{two:?}");
        }
        assert!(sent.iter().all(|sample| *sample <= CEILING + 1.0));
        // Loud from its first sample: it's held, and never past the ceiling.
        let mut gain = MicGain { applied: 2.0 };
        let mut loud = vec![20_000.0; 480];
        gain.process(&mut loud, 2.0);
        assert!(loud.iter().all(|sample| (*sample - CEILING).abs() < 1.0));
        // A voice over the ceiling by itself is never turned down.
        let mut gain = MicGain { applied: 2.0 };
        let mut full = vec![32_000.0; 480];
        gain.process(&mut full, 2.0);
        assert!(full.iter().all(|sample| (*sample - 32_000.0).abs() < 1.0));
    }
}
