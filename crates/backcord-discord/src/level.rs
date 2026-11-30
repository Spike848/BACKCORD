//! Audio levels in dBFS, as the call's details show them: the RMS and peak
//! of each 20 ms, from samples at full scale ±1, smoothed so a reading
//! holds still long enough to read.

use std::{
    sync::{
        LazyLock,
        atomic::{AtomicU32, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

/// Silence, or as near as a reading goes.
pub const FLOOR: f32 = -100.0;
/// A reading older than this is of audio no longer measured.
const STALE: Duration = Duration::from_secs(1);

/// The RMS and peak of `samples` at full scale ±1, in dBFS, no lower than
/// [`FLOOR`].
pub fn dbfs(samples: impl IntoIterator<Item = f32>) -> (f32, f32) {
    let (mut sum, mut peak, mut count) = (0.0f64, 0.0f32, 0usize);
    for sample in samples {
        sum += f64::from(sample * sample);
        peak = peak.max(sample.abs());
        count += 1;
    }
    let decibels = |value: f64| {
        if value <= 0.0 {
            FLOOR
        } else {
            ((20.0 * value.log10()) as f32).max(FLOOR)
        }
    };
    let rms = if count == 0 {
        0.0
    } else {
        (sum / count as f64).sqrt()
    };
    (decibels(rms), decibels(f64::from(peak)))
}

/// `dbfs` of 16-bit samples.
pub fn dbfs_i16(samples: &[i16]) -> (f32, f32) {
    dbfs(samples.iter().map(|&sample| f32::from(sample) / 32768.0))
}

/// A level followed over time: up at once halfway, down slowly.
pub fn smooth(old: f32, new: f32) -> f32 {
    if new > old {
        (old + new) / 2.0
    } else {
        old * 0.8 + new * 0.2
    }
}

static STARTED: LazyLock<Instant> = LazyLock::new(Instant::now);

/// The microphone's level in a call as it comes, and as it's sent, after
/// the suppressor, the echo canceller, the gate and the volume: noted only
/// while the gate sends.
pub static MICROPHONE_IN: Meter = Meter::new();
pub static MICROPHONE_OUT: Meter = Meter::new();

/// A level one thread notes and any reads: its smoothed RMS and peak, and
/// when last noted.
pub struct Meter {
    rms: AtomicU32,
    peak: AtomicU32,
    /// Milliseconds since [`STARTED`], plus one; 0 before any.
    at: AtomicU64,
}

impl Meter {
    pub const fn new() -> Self {
        Self {
            rms: AtomicU32::new(0),
            peak: AtomicU32::new(0),
            at: AtomicU64::new(0),
        }
    }

    /// 20 ms more measured as `(rms, peak)` dBFS.
    pub fn note(&self, (rms, peak): (f32, f32)) {
        let now = STARTED.elapsed().as_millis() as u64 + 1;
        let fresh = self.read().is_some();
        let (old_rms, old_peak) = (
            f32::from_bits(self.rms.load(Ordering::Relaxed)),
            f32::from_bits(self.peak.load(Ordering::Relaxed)),
        );
        let (rms, peak) = if fresh {
            // The peak falls back 1 dB a frame, 50 dB a second.
            (smooth(old_rms, rms), peak.max(old_peak - 1.0))
        } else {
            (rms, peak)
        };
        self.rms.store(rms.to_bits(), Ordering::Relaxed);
        self.peak.store(peak.to_bits(), Ordering::Relaxed);
        self.at.store(now, Ordering::Relaxed);
    }

    /// The smoothed RMS and peak, while noted lately.
    pub fn read(&self) -> Option<(f32, f32)> {
        let at = self.at.load(Ordering::Relaxed);
        let now = STARTED.elapsed().as_millis() as u64 + 1;
        (at != 0 && now.saturating_sub(at) < STALE.as_millis() as u64).then(|| {
            (
                f32::from_bits(self.rms.load(Ordering::Relaxed)),
                f32::from_bits(self.peak.load(Ordering::Relaxed)),
            )
        })
    }
}

impl Default for Meter {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_scale_and_half_and_silence() {
        // A square wave at full scale: 0 dBFS both ways.
        let (rms, peak) = dbfs([1.0, -1.0, 1.0, -1.0]);
        assert!(rms.abs() < 0.01 && peak.abs() < 0.01, "{rms} {peak}");
        // Half: -6 dB.
        let (rms, _) = dbfs([0.5, -0.5]);
        assert!((rms + 6.02).abs() < 0.01, "{rms}");
        // A sine's RMS is 3 dB under its peak.
        let sine: Vec<f32> = (0..480)
            .map(|index| (index as f32 * std::f32::consts::TAU / 48.0).sin())
            .collect();
        let (rms, peak) = dbfs(sine);
        assert!(
            (rms + 3.01).abs() < 0.05 && peak.abs() < 0.01,
            "{rms} {peak}"
        );
        assert_eq!(dbfs([0.0; 4]), (FLOOR, FLOOR));
        assert_eq!(dbfs([]), (FLOOR, FLOOR));
        let (rms, _) = dbfs_i16(&[16384, -16384]);
        assert!((rms + 6.02).abs() < 0.01);
    }

    #[test]
    fn a_meter_smooths_and_goes_stale() {
        let meter = Meter::new();
        assert_eq!(meter.read(), None);
        meter.note((-20.0, -10.0));
        assert_eq!(meter.read(), Some((-20.0, -10.0)));
        meter.note((-60.0, -50.0));
        let (rms, peak) = meter.read().expect("fresh");
        assert!((rms + 28.0).abs() < 0.01, "slow down: {rms}");
        assert!((peak + 11.0).abs() < 0.01, "the peak falls back: {peak}");
        meter.note((0.0, 0.0));
        let (rms, _) = meter.read().expect("fresh");
        assert!((rms + 14.0).abs() < 0.01, "fast up: {rms}");
    }
}
