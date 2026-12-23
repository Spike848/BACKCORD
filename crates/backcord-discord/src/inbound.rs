//! What comes in of one video, a camera or a stream watched, before it's
//! decoded, for the call's details: its packets and bytes, those given up
//! as lost and those recovered by resending, its frames and keyframes,
//! what BACKCORD asked of the sender (NACK, PLI), the frames it dropped and
//! couldn't decrypt, its jitter, and the longest wait between packets.

use std::time::{Duration, Instant};

/// The RTP clock of video: 90 kHz.
const CLOCK: f64 = 90_000.0;
/// The span the longest gap between packets covers, at least.
const GAP_WINDOW: Duration = Duration::from_secs(10);

/// One video's counts since it was first seen.
#[derive(Default)]
pub(crate) struct Inbound {
    pub packets: u64,
    pub bytes: u64,
    pub lost: u64,
    pub recovered: u64,
    pub frames: u64,
    pub keyframes: u64,
    pub dropped: u64,
    pub undecryptable: u64,
    pub plis: u64,
    pub nacks: u64,
    pub nacked: u64,
    /// RFC 3550's interarrival jitter, in RTP clock ticks.
    jitter: f64,
    /// The last packet sent first time: when it came and its RTP time.
    last: Option<(Instant, u32)>,
    /// When any packet last came, and the longest wait between two in the
    /// current window and the last.
    arrived: Option<Instant>,
    gap_since: Option<Instant>,
    gap: Duration,
    last_gap: Duration,
    rate: crate::call_stats::Rate,
}

impl Inbound {
    /// RFC 3550's interarrival jitter, in RTP clock ticks, for a receiver
    /// report.
    pub fn jitter_ticks(&self) -> u32 {
        self.jitter.round() as u32
    }

    /// A packet of `bytes` of payload come at `now`, with its RTP
    /// `timestamp`; `resent` when it came again on the RTX SSRC.
    pub fn packet(&mut self, now: Instant, timestamp: u32, bytes: usize, resent: bool) {
        self.packets += 1;
        self.bytes += bytes as u64;
        self.rate.bytes += bytes as u64;
        let since = *self.gap_since.get_or_insert(now);
        if now.duration_since(since) >= GAP_WINDOW {
            self.last_gap = std::mem::take(&mut self.gap);
            self.gap_since = Some(now);
        }
        if let Some(arrived) = self.arrived {
            self.gap = self.gap.max(now.saturating_duration_since(arrived));
        }
        self.arrived = Some(now);
        if resent {
            self.recovered += 1;
            return;
        }
        if let Some((then, was)) = self.last {
            // How much later it came than its RTP time says, in ticks.
            let came = now.saturating_duration_since(then).as_secs_f64() * CLOCK;
            let filmed = f64::from(timestamp.wrapping_sub(was) as i32);
            let difference = (came - filmed).abs();
            self.jitter += (difference - self.jitter) / 16.0;
        }
        self.last = Some((now, timestamp));
    }

    /// A whole frame put together.
    pub fn frame(&mut self, keyframe: bool) {
        self.frames += 1;
        self.keyframes += u64::from(keyframe);
    }

    /// What came, in `codec`, for the call's details.
    pub fn stats(&mut self, now: Instant, codec: &str) -> InboundStats {
        InboundStats {
            codec: codec.to_owned(),
            packets: self.packets,
            bytes: self.bytes,
            lost: self.lost,
            recovered: self.recovered,
            frames: self.frames,
            keyframes: self.keyframes,
            dropped: self.dropped,
            undecryptable: self.undecryptable,
            plis: self.plis,
            nacks: self.nacks,
            nacked: self.nacked,
            jitter_ms: (self.jitter / CLOCK * 1000.0).round() as u32,
            gap_ms: self.gap.max(self.last_gap).as_millis() as u32,
            kbps: self.rate.kbps(now),
            privacy_code: None,
        }
    }
}

/// What came of one video since it was first seen, as [`Inbound`] counts
/// it: its codec, packets and payload bytes, packets given up as lost and
/// recovered by resending, frames and keyframes put together, frames
/// dropped for a decoder behind and those that wouldn't decrypt, the
/// keyframe requests (PLI) and NACKs sent and the packets they asked for,
/// the jitter, the longest wait between packets of the last ten seconds or
/// so, and kbit/s over the last second.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct InboundStats {
    pub codec: String,
    pub packets: u64,
    pub bytes: u64,
    pub lost: u64,
    pub recovered: u64,
    pub frames: u64,
    pub keyframes: u64,
    pub dropped: u64,
    pub undecryptable: u64,
    pub plis: u64,
    pub nacks: u64,
    pub nacked: u64,
    pub jitter_ms: u32,
    pub gap_ms: u32,
    pub kbps: u32,
    /// A stream's privacy code, 30 digits, while it's end-to-end encrypted:
    /// a stream has a DAVE group of its own. A camera's is its call's.
    #[serde(default)]
    pub privacy_code: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steady_packets_have_no_jitter_and_late_ones_some() {
        let mut inbound = Inbound::default();
        let start = Instant::now();
        // 30 frames a second, each right on time: 3000 ticks apart.
        for frame in 0..30u32 {
            let at = start + Duration::from_micros(u64::from(frame) * 33_333);
            inbound.packet(at, frame * 3000, 1000, false);
        }
        let stats = inbound.stats(start + Duration::from_secs(1), "H264");
        assert_eq!(stats.jitter_ms, 0);
        assert_eq!((stats.packets, stats.bytes), (30, 30_000));
        assert_eq!(stats.gap_ms, 33);
        // One frame 100 ms late.
        let late = start + Duration::from_millis(1100);
        inbound.packet(late, 30 * 3000, 1000, false);
        let stats = inbound.stats(late, "H264");
        assert!(stats.jitter_ms >= 5, "{}", stats.jitter_ms);
        assert_eq!(stats.gap_ms, 133);
    }

    #[test]
    fn resent_packets_count_as_recovered_without_jitter() {
        let mut inbound = Inbound::default();
        let start = Instant::now();
        inbound.packet(start, 0, 500, false);
        inbound.packet(start + Duration::from_millis(500), 0, 500, true);
        inbound.frame(true);
        inbound.frame(false);
        let stats = inbound.stats(start, "VP8");
        assert_eq!((stats.recovered, stats.jitter_ms), (1, 0));
        assert_eq!((stats.frames, stats.keyframes), (2, 1));
        assert_eq!(stats.codec, "VP8");
    }
}
