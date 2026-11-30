//! The bytes a process's calls and streams send and receive over UDP, all
//! their media together (audio, video, resends and RTCP), for the call's
//! details to show as kbit/s each way, as Discord's call debug panel does.
//! Every voice and stream connection counts what passes through
//! [`crate::voice_connection::send`] and its receives.

use std::{
    collections::VecDeque,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

static SENT: AtomicU64 = AtomicU64::new(0);
static RECEIVED: AtomicU64 = AtomicU64::new(0);
static SENT_PACKETS: AtomicU64 = AtomicU64::new(0);
static RECEIVED_PACKETS: AtomicU64 = AtomicU64::new(0);
static SEND_ERRORS: AtomicU64 = AtomicU64::new(0);
static SEND_FULL: AtomicU64 = AtomicU64::new(0);
static RECEIVE_ERRORS: AtomicU64 = AtomicU64::new(0);

/// The span a rate is measured over.
pub const SPAN: Duration = Duration::from_secs(1);
/// The shortest span a rate is given over, while the meter has just started.
const SHORTEST: Duration = Duration::from_millis(250);
/// Readings kept: enough to look a second back when read about once a
/// second, or more often.
const KEPT: Duration = Duration::from_secs(4);

pub(crate) fn sent(bytes: usize) {
    SENT.fetch_add(bytes as u64, Ordering::Relaxed);
    SENT_PACKETS.fetch_add(1, Ordering::Relaxed);
}

pub(crate) fn received(bytes: usize) {
    RECEIVED.fetch_add(bytes as u64, Ordering::Relaxed);
    RECEIVED_PACKETS.fetch_add(1, Ordering::Relaxed);
}

/// A datagram the socket wouldn't take, which went unsent; `full` when for
/// its buffers being full (it would block).
pub(crate) fn send_failed(full: bool) {
    SEND_ERRORS.fetch_add(1, Ordering::Relaxed);
    SEND_FULL.fetch_add(u64::from(full), Ordering::Relaxed);
}

/// A receive that failed and was passed over.
pub(crate) fn receive_failed() {
    RECEIVE_ERRORS.fetch_add(1, Ordering::Relaxed);
}

/// What this process sent and received so far: bytes and datagrams each
/// way, the datagrams that failed to go, those of them for full buffers,
/// and the receives that failed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    pub sent: u64,
    pub received: u64,
    pub sent_packets: u64,
    pub received_packets: u64,
    pub send_errors: u64,
    pub send_full: u64,
    pub receive_errors: u64,
}

impl Totals {
    /// What passed since `earlier`.
    pub fn since(&self, earlier: &Self) -> Self {
        Self {
            sent: self.sent.saturating_sub(earlier.sent),
            received: self.received.saturating_sub(earlier.received),
            sent_packets: self.sent_packets.saturating_sub(earlier.sent_packets),
            received_packets: self
                .received_packets
                .saturating_sub(earlier.received_packets),
            send_errors: self.send_errors.saturating_sub(earlier.send_errors),
            send_full: self.send_full.saturating_sub(earlier.send_full),
            receive_errors: self.receive_errors.saturating_sub(earlier.receive_errors),
        }
    }
}

/// The totals so far.
pub fn totals() -> Totals {
    let load = |count: &AtomicU64| count.load(Ordering::Relaxed);
    Totals {
        sent: load(&SENT),
        received: load(&RECEIVED),
        sent_packets: load(&SENT_PACKETS),
        received_packets: load(&RECEIVED_PACKETS),
        send_errors: load(&SEND_ERRORS),
        send_full: load(&SEND_FULL),
        receive_errors: load(&RECEIVE_ERRORS),
    }
}

/// Rates over about the last second: kbit/s and datagrams a second, each way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rates {
    pub sent_kbps: u32,
    pub received_kbps: u32,
    pub sent_packets: u32,
    pub received_packets: u32,
}

/// Turns running [`Totals`] into [`Rates`] over about the last [`SPAN`],
/// from readings taken as it's asked.
#[derive(Debug, Default)]
pub struct Meter {
    readings: VecDeque<(Instant, Totals)>,
}

impl Meter {
    /// Takes the totals at `now`, and gives the rates since the newest
    /// reading at least a second old, or the oldest kept at least a quarter
    /// of a second old; none before then.
    pub fn rate(&mut self, now: Instant, totals: Totals) -> Option<Rates> {
        while self
            .readings
            .front()
            .is_some_and(|&(at, _)| now.duration_since(at) > KEPT)
        {
            self.readings.pop_front();
        }
        let from = self
            .readings
            .iter()
            .rev()
            .find(|&&(at, _)| now.duration_since(at) >= SPAN)
            .or_else(|| {
                self.readings
                    .front()
                    .filter(|&&(at, _)| now.duration_since(at) >= SHORTEST)
            })
            .copied();
        self.readings.push_back((now, totals));
        let (at, before) = from?;
        let passed = totals.since(&before);
        let milliseconds = now.duration_since(at).as_millis().max(1) as u64;
        let clamp = |value: u64| value.min(u64::from(u32::MAX)) as u32;
        Some(Rates {
            sent_kbps: clamp(passed.sent * 8 / milliseconds),
            received_kbps: clamp(passed.received * 8 / milliseconds),
            sent_packets: clamp(passed.sent_packets * 1000 / milliseconds),
            received_packets: clamp(passed.received_packets * 1000 / milliseconds),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(sent: u64, received: u64) -> Totals {
        Totals {
            sent,
            received,
            sent_packets: sent / 100,
            received_packets: received / 100,
            ..Totals::default()
        }
    }

    fn kbps(rates: Option<Rates>) -> Option<(u32, u32)> {
        rates.map(|rates| (rates.sent_kbps, rates.received_kbps))
    }

    #[test]
    fn a_meter_gives_the_last_seconds_rate() {
        let mut meter = Meter::default();
        let start = Instant::now();
        assert_eq!(
            meter.rate(start, bytes(0, 0)),
            None,
            "nothing to compare yet"
        );
        assert_eq!(
            meter.rate(start + Duration::from_millis(100), bytes(1_000, 1_000)),
            None,
            "too short a span"
        );
        // 50 kB out and 25 kB in over a second: 400 and 200 kbit/s, in 500
        // and 250 datagrams.
        let rates = meter.rate(start + SPAN, bytes(50_000, 25_000));
        assert_eq!(kbps(rates), Some((400, 200)));
        assert_eq!(
            rates.map(|rates| (rates.sent_packets, rates.received_packets)),
            Some((500, 250))
        );
        // Two seconds on, it measures from the reading a second back.
        assert_eq!(
            kbps(meter.rate(start + SPAN * 2, bytes(50_000 + 12_500, 25_000))),
            Some((100, 0))
        );
    }

    #[test]
    fn a_meter_starts_measuring_after_a_quarter_second() {
        let mut meter = Meter::default();
        let start = Instant::now();
        meter.rate(start, bytes(0, 0));
        // 5 kB in half a second: 80 kbit/s.
        assert_eq!(
            kbps(meter.rate(start + Duration::from_millis(500), bytes(5_000, 0))),
            Some((80, 0))
        );
    }

    #[test]
    fn a_meter_forgets_old_readings() {
        let mut meter = Meter::default();
        let start = Instant::now();
        meter.rate(start, bytes(0, 0));
        let later = start + Duration::from_secs(60);
        assert_eq!(
            meter.rate(later, bytes(1_000_000, 0)),
            None,
            "too old to measure from"
        );
        assert_eq!(meter.readings.len(), 1);
    }

    #[test]
    fn totals_count_what_passes() {
        let before = totals();
        sent(100);
        received(40);
        send_failed(true);
        receive_failed();
        let passed = totals().since(&before);
        assert!(passed.sent >= 100 && passed.received >= 40, "{passed:?}");
        assert!(passed.sent_packets >= 1 && passed.received_packets >= 1);
        assert!(passed.send_errors >= 1 && passed.send_full >= 1);
        assert!(passed.receive_errors >= 1);
    }
}
