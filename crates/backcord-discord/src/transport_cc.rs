//! Transport-wide congestion control: the feedback Discord's voice server
//! sends a sender (RTCP 205/15, draft-holmer-rmcat-transport-wide-cc-
//! extensions-01) about the packets that carry a transport sequence number
//! (extension 5), and the delay-based detector libwebrtc's congestion
//! control (GCC) runs on it, which Discord's clients use: the trendline
//! filter (`trendline_estimator.cc`) over packets grouped by when they were
//! sent (`inter_arrival_delta.cc`), with libwebrtc's constants.
//!
//! The detector says whether a queue is building on the way: packets
//! arriving later and later than they were sent. [`crate::congestion`]
//! backs off when it is, sooner than the round trip of receiver reports
//! shows it, and the acknowledged bitrate says what got through.

use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

/// What the detector makes of the path, as libwebrtc's `BandwidthUsage`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Usage {
    #[default]
    Normal,
    /// Packets arrive later and later: a queue is building.
    Overusing,
    /// A queue is draining.
    Underusing,
}

/// A packet a feedback message reports on: its transport sequence number,
/// and when it arrived in microseconds on the receiver's clock, from the
/// message's reference time; none when it didn't arrive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Arrival {
    pub sequence: u16,
    pub at_us: Option<i64>,
}

/// One transport feedback message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Feedback {
    /// The reference time, 24 bits signed, in 64 ms.
    pub reference: i32,
    /// The feedback packet count, which wraps at 256.
    pub count: u8,
    pub arrivals: Vec<Arrival>,
}

/// The transport feedback messages in a decrypted compound RTCP packet.
pub fn feedback(mut rtcp: &[u8]) -> Vec<Feedback> {
    let mut found = vec![];
    while rtcp.len() >= 4 {
        let length = (usize::from(u16::from_be_bytes([rtcp[2], rtcp[3]])) + 1) * 4;
        let packet = &rtcp[..length.min(rtcp.len())];
        if packet[1] == 205
            && packet[0] & 0x1f == 15
            && let Some(parsed) = parse(packet)
        {
            found.push(parsed);
        }
        rtcp = rtcp.get(length..).unwrap_or_default();
    }
    found
}

/// Reads one transport feedback message: its packet status chunks (runs,
/// and vectors of one- or two-bit symbols), then a receive delta for each
/// packet received, one byte when small, two signed when large, in 250 µs.
fn parse(packet: &[u8]) -> Option<Feedback> {
    let body = packet.get(12..)?;
    let base = u16::from_be_bytes([*body.first()?, *body.get(1)?]);
    let count = usize::from(u16::from_be_bytes([*body.get(2)?, *body.get(3)?]));
    let reference = i32::from_be_bytes([*body.get(4)?, *body.get(5)?, *body.get(6)?, 0]) >> 8;
    let feedback_count = *body.get(7)?;
    let mut at = 8;
    let mut symbols: Vec<u8> = Vec::with_capacity(count);
    while symbols.len() < count {
        let chunk = u16::from_be_bytes([*body.get(at)?, *body.get(at + 1)?]);
        at += 2;
        let room = count - symbols.len();
        if chunk & 0x8000 == 0 {
            let symbol = ((chunk >> 13) & 0x3) as u8;
            let run = usize::from(chunk & 0x1fff).min(room);
            symbols.extend(std::iter::repeat_n(symbol, run));
        } else if chunk & 0x4000 == 0 {
            symbols.extend(
                (0..14)
                    .rev()
                    .take(room)
                    .map(|bit| ((chunk >> bit) & 0x1) as u8),
            );
        } else {
            symbols.extend(
                (0..7)
                    .rev()
                    .take(room)
                    .map(|pair| ((chunk >> (pair * 2)) & 0x3) as u8),
            );
        }
    }
    let mut time = i64::from(reference) * 64_000;
    let mut arrivals = Vec::with_capacity(count);
    for (index, symbol) in symbols.into_iter().enumerate() {
        let sequence = base.wrapping_add(index as u16);
        let delta = match symbol {
            1 => {
                let delta = *body.get(at)?;
                at += 1;
                i64::from(delta)
            }
            2 => {
                let delta = i16::from_be_bytes([*body.get(at)?, *body.get(at + 1)?]);
                at += 2;
                i64::from(delta)
            }
            // Not received, or reserved.
            _ => {
                arrivals.push(Arrival {
                    sequence,
                    at_us: None,
                });
                continue;
            }
        };
        time += delta * 250;
        arrivals.push(Arrival {
            sequence,
            at_us: Some(time),
        });
    }
    Some(Feedback {
        reference,
        count: feedback_count,
        arrivals,
    })
}

/// The packets sent remembered for their feedback, about 2 s at 9 Mbit/s
/// in packets of 1.2 kB.
const SENT: usize = 2048;
/// A group of packets sent within this of its first is taken as one, as
/// libwebrtc's `kSendTimeGroupLength`.
const GROUP: i64 = 5_000;
/// A packet arriving within this of the one before, sooner than it was
/// sent after it, belongs to the same burst (`kBurstDeltaThreshold`)...
const BURST_DELTA: i64 = 5_000;
/// ...as long as the burst lasted no longer than this (`kMaxBurstDuration`).
const BURST_LONGEST: i64 = 100_000;
/// Groups arriving this much further apart than they were sent mean the
/// clocks jumped, and the detector starts over (`kArrivalTimeOffsetThreshold`).
const CLOCK_JUMP: i64 = 3_000_000;
/// Groups arriving out of order this many times in a row start it over.
const REORDERED: u32 = 3;
/// The trendline's window, in delay samples (`kDefaultTrendlineWindowSize`).
const WINDOW: usize = 20;
/// Its smoothing (`kDefaultTrendlineSmoothingCoeff`).
const SMOOTHING: f64 = 0.9;
/// The trend's gain against the threshold (`kDefaultTrendlineThresholdGain`).
const GAIN: f64 = 4.0;
/// The samples the trend is scaled by at most (`kMinNumDeltas`).
const MIN_DELTAS: u32 = 60;
/// How long the trend stays over the threshold before it's overuse, ms.
const OVERUSING_FOR: f64 = 10.0;
/// The threshold's start and bounds, ms, and how fast it follows the trend
/// up and down (`k_up_`, `k_down_`), and the largest step in time, ms.
const THRESHOLD: f64 = 12.5;
const THRESHOLD_LOWEST: f64 = 6.0;
const THRESHOLD_HIGHEST: f64 = 600.0;
const K_UP: f64 = 0.0087;
const K_DOWN: f64 = 0.039;
const MAX_ADAPT_OFFSET: f64 = 15.0;
const MAX_TIME_DELTA: f64 = 100.0;
/// The acknowledged bitrate is measured over this much arrival time.
const ACKED_OVER: i64 = 500_000;

/// A packet sent with a transport sequence number.
#[derive(Clone, Copy)]
struct Sent {
    sequence: u16,
    /// Microseconds since the detector started.
    at: i64,
    bytes: u32,
}

/// Packets sent close together, as libwebrtc groups them.
#[derive(Clone, Copy, Default)]
struct Group {
    first_sent: i64,
    sent: i64,
    first_arrival: i64,
    arrival: i64,
    started: bool,
}

/// GCC's delay-based detector on transport feedback, and what it says
/// arrived.
pub struct Detector {
    started: Instant,
    sent: Vec<Option<Sent>>,
    /// The last reference time seen, and where it's unwrapped to, in 64 ms.
    reference: Option<(i32, i64)>,
    current: Group,
    previous: Option<Group>,
    reordered: u32,
    trendline: Trendline,
    /// Packets acknowledged, by arrival time in µs, with their bytes.
    acked: VecDeque<(i64, u32)>,
    /// Packets reported, and those reported lost, since it started.
    pub reported: u64,
    pub lost: u64,
}

impl Default for Detector {
    fn default() -> Self {
        Self::new(Instant::now())
    }
}

impl Detector {
    pub fn new(started: Instant) -> Self {
        Self {
            started,
            sent: vec![None; SENT],
            reference: None,
            current: Group::default(),
            previous: None,
            reordered: 0,
            trendline: Trendline::default(),
            acked: VecDeque::new(),
            reported: 0,
            lost: 0,
        }
    }

    /// Takes a packet of `bytes` sent at `at` with transport sequence number
    /// `sequence`.
    pub fn sent(&mut self, sequence: u16, at: Instant, bytes: usize) {
        self.sent[usize::from(sequence) % SENT] = Some(Sent {
            sequence,
            at: at.saturating_duration_since(self.started).as_micros() as i64,
            bytes: bytes as u32,
        });
    }

    /// The reference time unwrapped from its 24 bits, in 64 ms.
    fn unwrap(&mut self, reference: i32) -> i64 {
        let unwrapped = match self.reference {
            None => i64::from(reference),
            Some((last, at)) => {
                let step = ((reference.wrapping_sub(last)) << 8) >> 8;
                at + i64::from(step)
            }
        };
        self.reference = Some((reference, unwrapped));
        unwrapped
    }

    /// Takes a feedback message: each packet it says arrived goes through
    /// the detector in the order they arrived. Says what the detector makes
    /// of the path, when the message covered packets this end sent.
    pub fn feedback(&mut self, feedback: &Feedback) -> Option<Usage> {
        let shift = (self.unwrap(feedback.reference) - i64::from(feedback.reference)) * 64_000;
        let mut arrived = Vec::with_capacity(feedback.arrivals.len());
        for arrival in &feedback.arrivals {
            let slot = usize::from(arrival.sequence) % SENT;
            let Some(sent) = self.sent[slot].filter(|sent| sent.sequence == arrival.sequence)
            else {
                continue;
            };
            self.reported += 1;
            match arrival.at_us {
                Some(at) => {
                    // Reported once; a later message about it is ignored.
                    self.sent[slot] = None;
                    arrived.push((at + shift, sent));
                }
                None => self.lost += 1,
            }
        }
        if arrived.is_empty() {
            return None;
        }
        arrived.sort_by_key(|&(at, _)| at);
        for &(at, sent) in &arrived {
            self.acked.push_back((at, sent.bytes));
            if let Some((send_delta, arrival_delta)) = self.deltas(sent.at, at) {
                self.trendline.update(
                    (arrival_delta - send_delta) as f64 / 1000.0,
                    send_delta as f64 / 1000.0,
                    at as f64 / 1000.0,
                );
            }
        }
        if let Some(&(last, _)) = self.acked.back() {
            while self
                .acked
                .front()
                .is_some_and(|&(at, _)| last - at > 2 * ACKED_OVER)
            {
                self.acked.pop_front();
            }
        }
        Some(self.trendline.usage)
    }

    /// The bit/s that arrived over the last half second of arrivals, once
    /// arrivals span that long.
    pub fn acked(&self) -> Option<u64> {
        let &(last, _) = self.acked.back()?;
        let &(first, _) = self.acked.front()?;
        if last - first < ACKED_OVER {
            return None;
        }
        let bytes: u64 = self
            .acked
            .iter()
            .filter(|&&(at, _)| last - at < ACKED_OVER)
            .map(|&(_, bytes)| u64::from(bytes))
            .sum();
        Some(bytes * 8 * 1_000_000 / ACKED_OVER as u64)
    }

    /// What the detector says now.
    pub fn usage(&self) -> Usage {
        self.trendline.usage
    }

    /// libwebrtc's `InterArrivalDelta::ComputeDeltas`: the send and arrival
    /// deltas between the last two whole groups, once a packet starts a new
    /// group.
    fn deltas(&mut self, sent: i64, arrival: i64) -> Option<(i64, i64)> {
        let mut deltas = None;
        if !self.current.started {
            self.current = Group {
                first_sent: sent,
                sent,
                first_arrival: arrival,
                arrival,
                started: true,
            };
            return None;
        }
        if self.current.first_sent > sent {
            // Sent before the group started: out of order.
            return None;
        }
        if self.new_group(sent, arrival) {
            if let Some(previous) = self.previous {
                let send_delta = self.current.sent - previous.sent;
                let arrival_delta = self.current.arrival - previous.arrival;
                if arrival_delta - send_delta >= CLOCK_JUMP {
                    self.reset();
                    return None;
                }
                if arrival_delta < 0 {
                    self.reordered += 1;
                    if self.reordered >= REORDERED {
                        self.reset();
                    }
                    return None;
                }
                self.reordered = 0;
                deltas = Some((send_delta, arrival_delta));
            }
            self.previous = Some(self.current);
            self.current = Group {
                first_sent: sent,
                sent,
                first_arrival: arrival,
                arrival,
                started: true,
            };
        } else {
            self.current.sent = self.current.sent.max(sent);
        }
        self.current.arrival = arrival;
        deltas
    }

    fn new_group(&self, sent: i64, arrival: i64) -> bool {
        if self.belongs_to_burst(sent, arrival) {
            return false;
        }
        sent - self.current.first_sent > GROUP
    }

    fn belongs_to_burst(&self, sent: i64, arrival: i64) -> bool {
        let arrival_delta = arrival - self.current.arrival;
        let send_delta = sent - self.current.sent;
        if send_delta == 0 {
            return true;
        }
        let propagation_delta = arrival_delta - send_delta;
        propagation_delta < 0
            && arrival_delta <= BURST_DELTA
            && arrival - self.current.first_arrival < BURST_LONGEST
    }

    fn reset(&mut self) {
        self.current = Group::default();
        self.previous = None;
        self.reordered = 0;
    }
}

/// libwebrtc's `TrendlineEstimator`: the slope of the smoothed, accumulated
/// delay over arrival time, against a threshold that adapts to it.
struct Trendline {
    deltas: u32,
    first_arrival: Option<f64>,
    accumulated: f64,
    smoothed: f64,
    history: VecDeque<(f64, f64)>,
    trend: f64,
    previous_trend: f64,
    threshold: f64,
    last_update: Option<f64>,
    overusing_for: Option<f64>,
    overuse_count: u32,
    usage: Usage,
}

impl Default for Trendline {
    fn default() -> Self {
        Self {
            deltas: 0,
            first_arrival: None,
            accumulated: 0.0,
            smoothed: 0.0,
            history: VecDeque::with_capacity(WINDOW + 1),
            trend: 0.0,
            previous_trend: 0.0,
            threshold: THRESHOLD,
            last_update: None,
            overusing_for: None,
            overuse_count: 0,
            usage: Usage::Normal,
        }
    }
}

impl Trendline {
    /// Takes a group's delay over the one before, its send delta and when
    /// it arrived, all in ms.
    fn update(&mut self, delay: f64, send_delta: f64, arrival: f64) {
        self.deltas = (self.deltas + 1).min(1000);
        let first = *self.first_arrival.get_or_insert(arrival);
        self.accumulated += delay;
        self.smoothed = SMOOTHING * self.smoothed + (1.0 - SMOOTHING) * self.accumulated;
        self.history.push_back((arrival - first, self.smoothed));
        if self.history.len() > WINDOW {
            self.history.pop_front();
        }
        if self.history.len() == WINDOW
            && let Some(slope) = slope(&self.history)
        {
            self.trend = slope;
        }
        self.detect(send_delta, arrival);
    }

    fn detect(&mut self, send_delta: f64, now: f64) {
        if self.deltas < 2 {
            self.usage = Usage::Normal;
            return;
        }
        let modified = f64::from(self.deltas.min(MIN_DELTAS)) * self.trend * GAIN;
        if modified > self.threshold {
            let over = match self.overusing_for {
                None => send_delta / 2.0,
                Some(over) => over + send_delta,
            };
            self.overusing_for = Some(over);
            self.overuse_count += 1;
            if over > OVERUSING_FOR && self.overuse_count > 1 && self.trend >= self.previous_trend {
                self.overusing_for = Some(0.0);
                self.overuse_count = 0;
                self.usage = Usage::Overusing;
            }
        } else if modified < -self.threshold {
            self.overusing_for = None;
            self.overuse_count = 0;
            self.usage = Usage::Underusing;
        } else {
            self.overusing_for = None;
            self.overuse_count = 0;
            self.usage = Usage::Normal;
        }
        self.previous_trend = self.trend;
        self.adapt_threshold(modified, now);
    }

    fn adapt_threshold(&mut self, modified: f64, now: f64) {
        let last = *self.last_update.get_or_insert(now);
        if modified.abs() > self.threshold + MAX_ADAPT_OFFSET {
            // A spike: the threshold doesn't follow it.
            self.last_update = Some(now);
            return;
        }
        let k = if modified.abs() < self.threshold {
            K_DOWN
        } else {
            K_UP
        };
        let elapsed = (now - last).min(MAX_TIME_DELTA);
        self.threshold += k * (modified.abs() - self.threshold) * elapsed;
        self.threshold = self.threshold.clamp(THRESHOLD_LOWEST, THRESHOLD_HIGHEST);
        self.last_update = Some(now);
    }
}

/// The least squares slope of `points`, none when they're all at one x.
fn slope(points: &VecDeque<(f64, f64)>) -> Option<f64> {
    let count = points.len() as f64;
    let (sum_x, sum_y) = points
        .iter()
        .fold((0.0, 0.0), |(x, y), &(px, py)| (x + px, y + py));
    let (mean_x, mean_y) = (sum_x / count, sum_y / count);
    let (numerator, denominator) = points.iter().fold((0.0, 0.0), |(n, d), &(x, y)| {
        (
            n + (x - mean_x) * (y - mean_y),
            d + (x - mean_x) * (x - mean_x),
        )
    });
    (denominator != 0.0).then(|| numerator / denominator)
}

/// The most packets one feedback message tells of.
const FEEDBACK_MOST: usize = 400;
/// Packets older than this, by transport sequence number, behind the
/// newest are no longer told of.
const FEEDBACK_BEHIND: i64 = 1000;
/// How often a receiver sends transport feedback. libwebrtc's
/// `RemoteEstimatorProxy` spends 5% of the bandwidth on it, no more often
/// than every 50 ms: at a camera's bitrate, every 50 ms. Twice as often as
/// before, the server sees a queue build or drain sooner, and raises the
/// bitrate back sooner after a busy moment.
pub const FEEDBACK_EVERY: Duration = Duration::from_millis(50);

/// A receiver's side of transport-wide congestion control: when each
/// packet carrying a transport sequence number arrived, told back to the
/// server in feedback messages, as Discord's clients tell it of what they
/// receive. Without it, Discord's server has nothing to estimate the
/// receiver's downlink from, and forwards cameras in their lowest quality.
pub struct Receipts {
    started: Instant,
    /// Arrival times in µs since `started`, by unwrapped sequence number.
    arrived: std::collections::BTreeMap<i64, i64>,
    /// The last sequence number seen, unwrapped.
    newest: Option<i64>,
    /// The first sequence number the next message tells of.
    next: Option<i64>,
    count: u8,
    /// Packets told of so far, for the log.
    pub told: u64,
}

impl Default for Receipts {
    fn default() -> Self {
        Self::new(Instant::now())
    }
}

impl Receipts {
    pub fn new(started: Instant) -> Self {
        Self {
            started,
            arrived: std::collections::BTreeMap::new(),
            newest: None,
            next: None,
            count: 0,
            told: 0,
        }
    }

    /// Takes a packet with transport sequence number `sequence` that
    /// arrived `at`.
    pub fn arrived(&mut self, sequence: u16, at: Instant) {
        let unwrapped = match self.newest {
            None => i64::from(sequence),
            Some(newest) => {
                let step = i64::from(sequence.wrapping_sub(newest as u16) as i16);
                newest + step
            }
        };
        self.newest = Some(
            self.newest
                .map_or(unwrapped, |newest| newest.max(unwrapped)),
        );
        let next = *self.next.get_or_insert(unwrapped);
        // Already told of, or long gone.
        if unwrapped < next {
            return;
        }
        let at = at.saturating_duration_since(self.started).as_micros() as i64;
        self.arrived.entry(unwrapped).or_insert(at);
        let newest = self.newest.unwrap_or(unwrapped);
        while self
            .arrived
            .first_key_value()
            .is_some_and(|(&first, _)| newest - first > FEEDBACK_BEHIND)
        {
            self.arrived.pop_first();
        }
        if newest - next > FEEDBACK_BEHIND {
            self.next = self.arrived.first_key_value().map(|(&first, _)| first);
        }
    }

    /// A feedback message from `sender` about `media`, telling of what
    /// arrived since the last, or none when nothing did.
    pub fn feedback(&mut self, sender: u32, media: u32) -> Option<Vec<u8>> {
        let next = self.next?;
        let (&arrived, &first_at) = self.arrived.range(next..).next()?;
        // From the first not told of yet on, those missing as lost, unless
        // too many are for one message.
        let first = if arrived - next < FEEDBACK_MOST as i64 {
            next
        } else {
            arrived
        };
        let reference = first_at.div_euclid(64_000);
        let mut time = reference * 64_000;
        let mut symbols: Vec<u8> = vec![];
        let mut deltas: Vec<u8> = vec![];
        let mut last = first;
        for (&sequence, &at) in self.arrived.range(first..) {
            if (sequence - first) as usize >= FEEDBACK_MOST {
                break;
            }
            let delta = (at - time).div_euclid(250);
            let Ok(delta) = i16::try_from(delta) else {
                break;
            };
            symbols.resize((sequence - first) as usize, 0);
            if (0..=255).contains(&delta) {
                symbols.push(1);
                deltas.push(delta as u8);
            } else {
                symbols.push(2);
                deltas.extend_from_slice(&delta.to_be_bytes());
            }
            time += i64::from(delta) * 250;
            last = sequence;
        }
        let mut body = vec![];
        body.extend_from_slice(&(first as u16).to_be_bytes());
        body.extend_from_slice(&(symbols.len() as u16).to_be_bytes());
        body.extend_from_slice(&((reference as i32) << 8 | i32::from(self.count)).to_be_bytes());
        for chunk in symbols.chunks(7) {
            let mut word = 0xc000u16;
            for (index, &symbol) in chunk.iter().enumerate() {
                word |= u16::from(symbol) << (12 - index * 2);
            }
            body.extend_from_slice(&word.to_be_bytes());
        }
        body.extend_from_slice(&deltas);
        while body.len() % 4 != 0 {
            body.push(0);
        }
        let mut packet = vec![0x80 | 15, 205];
        packet.extend_from_slice(&(((body.len() + 8) / 4) as u16).to_be_bytes());
        packet.extend_from_slice(&sender.to_be_bytes());
        packet.extend_from_slice(&media.to_be_bytes());
        packet.extend_from_slice(&body);
        self.count = self.count.wrapping_add(1);
        self.told += symbols.len() as u64;
        self.next = Some(last + 1);
        while self
            .arrived
            .first_key_value()
            .is_some_and(|(&sequence, _)| sequence <= last)
        {
            self.arrived.pop_first();
        }
        Some(packet)
    }
}

/// How long after one back-off on transport feedback another may follow,
/// unless what arrived fell to half the target: libwebrtc waits a round trip
/// (`AimdRateControl::TimeToReduceFurther`, up to 200 ms); the acknowledged
/// bitrate here is measured over half a second, so it waits a little
/// longer for it to show the first back-off.
pub const REDUCE_AGAIN: Duration = Duration::from_millis(300);

/// Whether the delay-based control on transport feedback acts:
/// `BACKCORD_DELAY_BWE=0` turns it off, leaving the control on receiver
/// reports alone, as before it.
pub fn enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("BACKCORD_DELAY_BWE").map_or(true, |value| value != "0"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A feedback message about `arrivals` from `base`: each arrival time,
    /// none for lost, in 250 µs from the reference time, written with
    /// two-bit status vector chunks so small and large deltas mix.
    fn message(base: u16, reference: i32, arrivals: &[Option<i64>]) -> Vec<u8> {
        let mut body = vec![];
        body.extend_from_slice(&base.to_be_bytes());
        body.extend_from_slice(&(arrivals.len() as u16).to_be_bytes());
        body.extend_from_slice(&reference.to_be_bytes()[1..]);
        body.push(7);
        let mut deltas = vec![];
        let mut symbols = vec![];
        let mut last = 0i64;
        for arrival in arrivals {
            match arrival {
                None => symbols.push(0u16),
                Some(at) => {
                    let delta = at - last;
                    last = *at;
                    if (0..=255).contains(&delta) {
                        symbols.push(1);
                        deltas.push(delta as u8);
                    } else {
                        symbols.push(2);
                        deltas.extend_from_slice(&(delta as i16).to_be_bytes());
                    }
                }
            }
        }
        for chunk in symbols.chunks(7) {
            let mut word = 0xc000u16;
            for (index, symbol) in chunk.iter().enumerate() {
                word |= symbol << (12 - index * 2);
            }
            body.extend_from_slice(&word.to_be_bytes());
        }
        body.extend_from_slice(&deltas);
        while body.len() % 4 != 0 {
            body.push(0);
        }
        let mut packet = vec![0x8f, 205];
        packet.extend_from_slice(&(((body.len() + 8) / 4) as u16).to_be_bytes());
        packet.extend_from_slice(&1u32.to_be_bytes());
        packet.extend_from_slice(&2u32.to_be_bytes());
        packet.extend_from_slice(&body);
        packet
    }

    #[test]
    fn reads_run_length_and_one_bit_chunks() {
        // Base 65534, 20 packets: a run of 3 received with small deltas,
        // then a one-bit vector of 14 (received, lost alternating), then a
        // run of 3 lost.
        let mut body = vec![0xff, 0xfe, 0, 20, 0xff, 0xff, 0xff, 3];
        body.extend_from_slice(&(0x2000u16 | 3).to_be_bytes());
        body.extend_from_slice(&0b10_1010_1010_1010_u16.wrapping_add(0x8000).to_be_bytes());
        body.extend_from_slice(&3u16.to_be_bytes());
        // Three deltas for the run, seven for the vector.
        body.extend_from_slice(&[4, 4, 4, 1, 1, 1, 1, 1, 1, 1]);
        while body.len() % 4 != 0 {
            body.push(0);
        }
        let mut packet = vec![0x8f, 205];
        packet.extend_from_slice(&(((body.len() + 8) / 4) as u16).to_be_bytes());
        packet.extend_from_slice(&[0; 8]);
        packet.extend_from_slice(&body);
        let parsed = feedback(&packet);
        assert_eq!(parsed.len(), 1);
        let feedback = &parsed[0];
        assert_eq!(feedback.reference, -1, "24 bits, signed");
        assert_eq!(feedback.count, 3);
        assert_eq!(feedback.arrivals.len(), 20);
        assert_eq!(feedback.arrivals[0].sequence, 65534);
        assert_eq!(feedback.arrivals[2].sequence, 0, "the numbering wraps");
        let start = -64_000;
        assert_eq!(feedback.arrivals[0].at_us, Some(start + 1000));
        assert_eq!(feedback.arrivals[2].at_us, Some(start + 3000));
        assert_eq!(feedback.arrivals[3].at_us, Some(start + 3250));
        assert_eq!(feedback.arrivals[4].at_us, None);
        let received = feedback
            .arrivals
            .iter()
            .filter(|arrival| arrival.at_us.is_some())
            .count();
        assert_eq!(received, 10);
        assert!(
            feedback.arrivals[17..]
                .iter()
                .all(|arrival| arrival.at_us.is_none())
        );
    }

    #[test]
    fn reads_large_and_negative_deltas_and_skips_other_rtcp() {
        let arrivals = [Some(10), None, Some(2000), Some(1990), Some(1995)];
        let mut rtcp = vec![0x81, 201, 0, 1, 0, 0, 0, 9];
        rtcp.extend(message(100, 5, &arrivals));
        let parsed = feedback(&rtcp);
        assert_eq!(parsed.len(), 1);
        let at: Vec<_> = parsed[0]
            .arrivals
            .iter()
            .map(|arrival| arrival.at_us)
            .collect();
        let base = 5 * 64_000;
        assert_eq!(
            at,
            vec![
                Some(base + 2500),
                None,
                Some(base + 500_000),
                Some(base + 497_500),
                Some(base + 498_750)
            ]
        );
        assert_eq!(parsed[0].arrivals[4].sequence, 104);
    }

    #[test]
    fn a_truncated_message_is_ignored() {
        let mut packet = message(1, 0, &[Some(1); 10]);
        packet.truncate(22);
        packet[3] = 4;
        assert!(feedback(&packet).is_empty());
    }

    /// Video at `kbps` in packets of 1200 bytes, 30 frames a second, sent
    /// from `start`, for `seconds`; each packet's queueing delay at the
    /// receiver from `delay`, given ms since the start; feedback every
    /// 100 ms. What the detector said after each.
    fn run(kbps: u64, seconds: u64, delay: impl Fn(f64) -> f64) -> (Vec<Usage>, Detector) {
        let start = Instant::now();
        let mut detector = Detector::new(start);
        let packets_a_frame = (kbps * 1000 / 8 / 1200 / 30).max(1);
        let mut sequence = 0u16;
        let mut pending: Vec<(u16, i64)> = vec![];
        let mut said = vec![];
        let mut first = sequence;
        for frame in 0..seconds * 30 {
            let frame_at = frame as f64 * 1000.0 / 30.0;
            for index in 0..packets_a_frame {
                // Paced over a third of the frame's time.
                let sent_ms = frame_at + index as f64 * 11.0 / packets_a_frame as f64;
                let at = start + Duration::from_micros((sent_ms * 1000.0) as u64);
                detector.sent(sequence, at, 1200);
                let arrival_ms = sent_ms + 20.0 + delay(sent_ms);
                pending.push((sequence, (arrival_ms * 1000.0) as i64));
                sequence = sequence.wrapping_add(1);
            }
            if frame % 3 == 2 {
                let reference = (pending[0].1 / 64_000) as i32;
                let arrivals: Vec<Option<i64>> = pending
                    .iter()
                    .map(|&(_, at)| Some((at - i64::from(reference) * 64_000) / 250))
                    .collect();
                let parsed = feedback(&message(first, reference, &arrivals));
                if let Some(usage) = detector.feedback(&parsed[0]) {
                    said.push(usage);
                }
                pending.clear();
                first = sequence;
            }
        }
        (said, detector)
    }

    #[test]
    fn a_steady_path_is_normal_and_says_what_arrived() {
        let (said, detector) = run(2000, 5, |_| 0.0);
        assert!(said.iter().all(|&usage| usage == Usage::Normal), "{said:?}");
        let acked = detector.acked().unwrap();
        // Six packets of 1200 bytes a frame, 30 frames a second.
        assert!(acked.abs_diff(1_728_000) < 1_728_000 / 20, "{acked}");
        assert_eq!(detector.lost, 0);
    }

    #[test]
    fn a_queue_building_is_overuse_and_draining_is_underuse() {
        // From the second second, each packet waits 100 ms more a second,
        // as when the uplink carries a tenth less than is sent.
        let (said, _) = run(2000, 4, |ms| {
            if ms < 1000.0 {
                0.0
            } else {
                (ms - 1000.0) * 0.1
            }
        });
        let first = said.iter().position(|&usage| usage == Usage::Overusing);
        let first = first.expect("overuse found");
        // Feedback comes every 100 ms: overuse within half a second.
        assert!((10..=15).contains(&first), "{first} {said:?}");
        assert!(!said[..10].contains(&Usage::Overusing), "{said:?}");
        // A queue draining as fast as it built.
        let (said, _) = run(2000, 4, |ms| {
            if ms < 1000.0 {
                0.0
            } else if ms < 2000.0 {
                (ms - 1000.0) * 0.1
            } else {
                (100.0 - (ms - 2000.0) * 0.1).max(0.0)
            }
        });
        assert!(said.contains(&Usage::Underusing), "{said:?}");
    }

    #[test]
    fn jitter_alone_is_no_overuse() {
        // Each packet up to 8 ms late, at random, but no queue building.
        let mut state = 7u64;
        let jitter = std::cell::RefCell::new(move || {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            (state >> 33) as f64 / f64::from(1u32 << 31) * 8.0
        });
        let (said, _) = run(2000, 6, |_| (jitter.borrow_mut())());
        assert!(!said.contains(&Usage::Overusing), "{said:?}");
    }

    #[test]
    fn lost_packets_are_counted_and_unknown_ones_ignored() {
        let start = Instant::now();
        let mut detector = Detector::new(start);
        for sequence in 0..4u16 {
            detector.sent(
                sequence,
                start + Duration::from_millis(u64::from(sequence)),
                1000,
            );
        }
        let parsed = feedback(&message(
            0,
            0,
            &[Some(4), None, Some(12), Some(16), Some(20), None],
        ));
        assert_eq!(detector.feedback(&parsed[0]), Some(Usage::Normal));
        assert_eq!((detector.reported, detector.lost), (4, 1));
        // Reported again: already taken.
        assert_eq!(detector.feedback(&parsed[0]), None);
    }

    #[test]
    fn the_reference_time_unwraps() {
        let mut detector = Detector::default();
        assert_eq!(detector.unwrap(0x7f_fffe), 0x7f_fffe);
        // 24 bits wrap from 0x7fffff to -0x800000.
        assert_eq!(detector.unwrap(-0x80_0000), 0x80_0000);
        assert_eq!(detector.unwrap(-0x7f_fff0), 0x80_0010);
    }

    #[test]
    fn a_receiver_tells_what_arrived_in_feedback_that_reads_back() {
        let start = Instant::now();
        let mut receipts = Receipts::new(start);
        assert_eq!(receipts.feedback(1, 2), None, "nothing arrived");
        // 65534 to 4, 1 lost, 2 arriving late and out of order.
        let at = |ms: u64| start + Duration::from_millis(ms);
        for (sequence, ms) in [
            (65534u16, 100),
            (65535, 101),
            (0, 105),
            (3, 110),
            (4, 400),
            (2, 90),
        ] {
            receipts.arrived(sequence, at(ms));
        }
        let packet = receipts.feedback(7, 9).unwrap();
        assert_eq!(&packet[4..12], &[0, 0, 0, 7, 0, 0, 0, 9]);
        let read = feedback(&packet);
        assert_eq!(read.len(), 1);
        let arrivals: Vec<_> = read[0]
            .arrivals
            .iter()
            .map(|arrival| (arrival.sequence, arrival.at_us))
            .collect();
        assert_eq!(
            arrivals,
            vec![
                (65534, Some(100_000)),
                (65535, Some(101_000)),
                (0, Some(105_000)),
                (1, None),
                (2, Some(90_000)),
                (3, Some(110_000)),
                (4, Some(400_000)),
            ]
        );
        assert_eq!(read[0].count, 0);
        // Told once; the next tells only what came since.
        assert_eq!(receipts.feedback(7, 9), None);
        receipts.arrived(5, at(420));
        receipts.arrived(4, at(500));
        let read = feedback(&receipts.feedback(7, 9).unwrap());
        assert_eq!(read[0].count, 1);
        assert_eq!(
            read[0].arrivals,
            vec![Arrival {
                sequence: 5,
                at_us: Some(420_000)
            }]
        );
        assert_eq!(receipts.told, 8);
    }

    /// Packets lost between two messages were in neither: the sender never
    /// learned of them, and kept sending as fast.
    #[test]
    fn what_was_lost_between_two_messages_is_told_as_lost() {
        let start = Instant::now();
        let mut receipts = Receipts::new(start);
        let at = |ms: u64| start + Duration::from_millis(ms);
        receipts.arrived(10, at(0));
        assert!(receipts.feedback(1, 2).is_some());
        // 11 and 12 never come.
        receipts.arrived(13, at(20));
        let read = feedback(&receipts.feedback(1, 2).unwrap());
        let arrivals: Vec<_> = read[0]
            .arrivals
            .iter()
            .map(|arrival| (arrival.sequence, arrival.at_us))
            .collect();
        assert_eq!(arrivals, [(11, None), (12, None), (13, Some(20_000))]);
        // More than one message holds: it starts with what came.
        let far = 14 + FEEDBACK_MOST as u16;
        receipts.arrived(far, at(40));
        let read = feedback(&receipts.feedback(1, 2).unwrap());
        assert_eq!(read[0].arrivals.len(), 1);
        assert_eq!(read[0].arrivals[0].sequence, far);
    }

    #[test]
    fn a_sender_reads_a_receivers_feedback_as_its_own() {
        // What one end tells, the other's detector takes.
        let start = Instant::now();
        let mut receipts = Receipts::new(start);
        let mut detector = Detector::new(start);
        for sequence in 0..30u16 {
            let sent = start + Duration::from_millis(u64::from(sequence) * 3);
            detector.sent(sequence, sent, 1200);
            receipts.arrived(sequence, sent + Duration::from_millis(20));
        }
        let read = feedback(&receipts.feedback(1, 2).unwrap());
        assert_eq!(detector.feedback(&read[0]), Some(Usage::Normal));
        assert_eq!((detector.reported, detector.lost), (30, 0));
    }

    #[test]
    fn a_receiver_forgets_what_fell_far_behind() {
        let start = Instant::now();
        let mut receipts = Receipts::new(start);
        receipts.arrived(0, start);
        for sequence in 2000..2010u16 {
            receipts.arrived(sequence, start + Duration::from_millis(10));
        }
        let read = feedback(&receipts.feedback(1, 2).unwrap());
        assert_eq!(
            read[0].arrivals.first().map(|arrival| arrival.sequence),
            Some(2000)
        );
        assert_eq!(read[0].arrivals.len(), 10);
    }
}
