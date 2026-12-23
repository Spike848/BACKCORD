//! How a call's connection is doing, as Discord's client shows it in its
//! voice panel: the voice gateway's ping, the share of this account's
//! packets lost on the way to Discord's server, and whether the call is
//! end-to-end encrypted, with its voice privacy code. The call's thread
//! writes it as heartbeats, RTCP and DAVE's messages come; BACKCORD reads it
//! only while it shows it.

use std::{
    collections::{HashMap, VecDeque},
    sync::Mutex,
    time::Duration,
};

use crate::voice_connection::lock;

/// How often the voice gateway is sent a heartbeat, and so pinged: as
/// Discord's web client caps the interval the server asks for.
pub const PING_EVERY: Duration = Duration::from_secs(5);
/// The pings kept: five minutes of them, about what Discord's graph shows.
pub const PINGS: usize = 60;

/// What the call's thread has measured, behind a lock it holds only to
/// write a sample or copy them out.
#[derive(Debug, Default)]
pub struct CallStats(Mutex<Stats>);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    /// The voice connection dropped or is moving, and isn't back yet.
    pub reconnecting: bool,
    /// The voice gateway's heartbeat round trips, in milliseconds, oldest
    /// first, at most [`PINGS`].
    pub pings: VecDeque<u16>,
    /// The percentage of this account's packets lost between the last two
    /// receiver reports Discord sent about them, once one has come.
    pub loss: Option<f32>,
    /// Frames leave end-to-end encrypted with DAVE.
    pub end_to_end: bool,
    /// The DAVE group's voice privacy code, 30 digits, while end-to-end
    /// encrypted.
    pub privacy_code: Option<String>,
    /// Who the voice server says films: its op 12, which can say so before,
    /// or without, the gateway's voice state.
    pub cameras: Vec<u64>,
    /// How this account's camera goes out, while it films.
    pub camera: Option<crate::congestion::Pacing>,
    /// Everyone heard in the call lately, as their audio comes in.
    pub speakers: Vec<SpeakerStats>,
    /// How the connection carries the call, what came back of it and what
    /// failed.
    pub transport: TransportStats,
    /// How the microphone goes out.
    pub microphone: MicrophoneStats,
    /// How this account's camera goes out, while it films.
    pub camera_out: Option<CameraOutStats>,
    /// The end-to-end encryption's group, as this connection knows it.
    pub dave: DaveStats,
    /// Everyone else's cameras as they come in, by Discord user id.
    pub cameras_in: Vec<(u64, crate::inbound::InboundStats)>,
    /// Everyone else in the end-to-end encryption's group, with their key
    /// and verification code.
    pub group: Group,
}

/// The end-to-end encryption's group as its codes go: everyone else in
/// it as of its epoch, and whether a thread makes the codes not made yet.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Group {
    pub peers: Vec<Peer>,
    epoch: Option<u64>,
    making_codes: bool,
}

/// Someone else in the end-to-end encryption's group: their Discord user
/// id, a short name for their key ([`crate::dave::key_id`]), and the code
/// they and this account compare to verify each other, once made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peer {
    pub user: u64,
    pub key: String,
    pub code: Option<String>,
    /// The fingerprints of this account's key and theirs, the code's
    /// makings, shared by the copies `read` gives.
    fingerprints: std::sync::Arc<[Vec<u8>; 2]>,
}

/// How the voice connection carries the call: the socket's own address,
/// the address and port the voice server sees it at, the transport
/// encryption agreed and this account's audio SSRC; the RTCP packets come
/// back and when the last receiver report about this account's packets
/// did; and the packets that wouldn't open with the transport's key, or
/// whose sender's audio DAVE couldn't decrypt.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TransportStats {
    pub local: Option<String>,
    pub external: Option<String>,
    pub mode: String,
    pub ssrc: u32,
    pub rtcp_received: u64,
    pub last_report: Option<std::time::Instant>,
    pub undecryptable: u64,
    pub dave_dropped: u64,
}

/// How the microphone goes out: Opus at `bitrate` kbit/s, in studio mode
/// or not, with forward error correction or not, whether it sends speech
/// now, the packets and bytes of audio sent since joining, and their
/// kbit/s over the last second.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MicrophoneStats {
    pub bitrate: u32,
    pub studio: bool,
    pub fec: bool,
    pub speaking: bool,
    pub packets: u64,
    pub bytes: u64,
    pub kbps: u32,
}

/// How the camera goes out: its codec and encoder, the size and frame rate
/// it asks for, the frames the encoder gave and those the queue to the call
/// dropped, the keyframes sent, the keyframes (PLI or FIR) and the packets
/// (NACK) viewers asked for, the packets resent, the frames sent and their
/// kbit/s over the last second.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CameraOutStats {
    pub codec: String,
    pub engine: String,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub encoded: u64,
    pub dropped: u64,
    pub sent: u64,
    pub keyframes: u64,
    pub keyframe_requests: u64,
    pub nacks: u64,
    pub resent: u64,
    pub kbps: u32,
}

/// The DAVE group: its protocol version (0 when off), whether it's ready,
/// its epoch, the people in it, and the frames that failed to encrypt or to
/// decrypt, by audio and video, on this connection.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DaveStats {
    pub version: u16,
    pub ready: bool,
    pub epoch: Option<u64>,
    pub members: usize,
    /// Frames were end-to-end encrypted and are dropped while the group is
    /// made again, rather than sent in the clear.
    pub holding: bool,
    /// Whoever is in the group though the voice server never said they're in
    /// the call, by Discord user id.
    pub strangers: Vec<u64>,
    pub encrypt_failures: u64,
    pub audio_decrypt_failures: u64,
    pub video_decrypt_failures: u64,
}

/// What is wrong with a call's end-to-end encryption ([`CallStats::alarm`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alarm {
    /// Someone the voice server never named is in the group, and hears.
    Stranger,
    /// It was on and is off: Discord's servers can hear.
    Stopped,
    /// It was on and its group is being made again: nothing goes out.
    Holding,
}

/// One speaker's audio as it comes in, since they were first heard on this
/// connection: packets received, lost on the way (the sequence numbers
/// missing), come too late to play, and duplicated; the cushion their
/// jitter buffer keeps, in 20 ms frames; the frames concealed, and of
/// those, rebuilt from the next packet's forward error correction; and the
/// kbit/s of their audio over the last second.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SpeakerStats {
    pub user: u64,
    pub received: u64,
    pub lost: u64,
    pub late: u64,
    pub duplicates: u64,
    pub cushion: u32,
    pub concealed: u64,
    pub recovered: u64,
    pub kbps: u32,
    /// The bytes of their audio received, the frames waiting to play now,
    /// and how often the cushion grew for packets come late.
    pub bytes: u64,
    pub queued: u32,
    pub rebuffers: u64,
    /// The smoothed RMS of their audio as it plays, in dBFS, while it does.
    pub level: Option<i16>,
}

impl CallStats {
    /// A copy of everything measured.
    pub fn read(&self) -> Stats {
        lock(&self.0).clone()
    }

    /// The latest ping and loss, and whether the call is end-to-end
    /// encrypted, without copying the rest.
    pub fn summary(&self) -> (Option<u16>, Option<f32>, bool) {
        let stats = lock(&self.0);
        (stats.pings.back().copied(), stats.loss, stats.end_to_end)
    }

    /// Whether the call has no voice connection now, and is getting one
    /// back.
    pub fn reconnecting(&self) -> bool {
        lock(&self.0).reconnecting
    }

    pub(crate) fn set_reconnecting(&self, reconnecting: bool) {
        lock(&self.0).reconnecting = reconnecting;
    }

    /// What is wrong with the call's end-to-end encryption, for the call to
    /// say; `sealed` once its frames left encrypted.
    pub fn alarm(&self, sealed: bool) -> Option<Alarm> {
        let stats = lock(&self.0);
        if !stats.dave.strangers.is_empty() {
            Some(Alarm::Stranger)
        } else if !sealed || stats.end_to_end {
            None
        } else if stats.dave.version == 0 {
            Some(Alarm::Stopped)
        } else {
            stats.dave.holding.then_some(Alarm::Holding)
        }
    }

    pub(crate) fn ping(&self, round_trip: Duration) {
        let mut stats = lock(&self.0);
        if stats.pings.capacity() < PINGS {
            stats.pings.reserve_exact(PINGS);
        }
        if stats.pings.len() == PINGS {
            stats.pings.pop_front();
        }
        stats
            .pings
            .push_back(round_trip.as_millis().min(u128::from(u16::MAX)) as u16);
    }

    pub(crate) fn encryption(&self, end_to_end: bool, code: Option<&str>) {
        let mut stats = lock(&self.0);
        stats.end_to_end = end_to_end;
        let code = code.filter(|_| end_to_end);
        if stats.privacy_code.as_deref() != code {
            stats.privacy_code = code.map(str::to_owned);
        }
    }

    /// The group's members as of `epoch`, from `peers` when the epoch
    /// is a new one: a member whose key is the same keeps its code.
    pub(crate) fn group_at(
        &self,
        epoch: Option<u64>,
        peers: impl FnOnce() -> Vec<(u64, [Vec<u8>; 2])>,
    ) {
        let group = &mut lock(&self.0).group;
        if group.epoch == epoch {
            return;
        }
        group.epoch = epoch;
        let before = std::mem::take(&mut group.peers);
        group.peers = peers()
            .into_iter()
            .map(|(user, fingerprints)| {
                let key = crate::dave::key_id(&fingerprints[1]);
                let code = before
                    .iter()
                    .find(|peer| peer.user == user && peer.key == key)
                    .and_then(|peer| peer.code.clone());
                Peer {
                    user,
                    key,
                    code,
                    fingerprints: std::sync::Arc::new(fingerprints),
                }
            })
            .collect();
    }

    /// Makes the verification codes not made yet, one after another on a
    /// thread of their own, while none is making them: each takes scrypt's
    /// time and memory, so only while the call's details ask.
    pub fn make_codes(self: &std::sync::Arc<Self>) {
        {
            let group = &mut lock(&self.0).group;
            if group.making_codes || group.peers.iter().all(|peer| peer.code.is_some()) {
                return;
            }
            group.making_codes = true;
        }
        let this = self.clone();
        let made = std::thread::Builder::new()
            .name("dave-codes".into())
            .spawn(move || {
                loop {
                    let next = lock(&this.0)
                        .group
                        .peers
                        .iter()
                        .find(|peer| peer.code.is_none())
                        .map(|peer| (peer.key.clone(), peer.fingerprints.clone()));
                    let Some((key, fingerprints)) = next else {
                        break;
                    };
                    // Unmade, it reads as unknown rather than asked again.
                    let code = crate::dave::verification_code(&fingerprints)
                        .unwrap_or_else(|| "?".to_owned());
                    let group = &mut lock(&this.0).group;
                    for peer in group.peers.iter_mut().filter(|peer| peer.key == key) {
                        peer.code = Some(code.clone());
                    }
                }
                lock(&this.0).group.making_codes = false;
            });
        if made.is_err() {
            lock(&self.0).group.making_codes = false;
        }
    }

    /// Who the voice server says films, by Discord user id.
    pub fn cameras(&self) -> Vec<u64> {
        lock(&self.0).cameras.clone()
    }

    pub(crate) fn set_cameras(&self, mut cameras: Vec<u64>) {
        cameras.sort_unstable();
        let mut stats = lock(&self.0);
        if stats.cameras != cameras {
            tracing::debug!(?cameras, "the voice server says these film");
            stats.cameras = cameras;
        }
    }

    pub(crate) fn set_speakers(&self, speakers: Vec<SpeakerStats>) {
        lock(&self.0).speakers = speakers;
    }

    /// Everyone else's cameras as they come in, each second.
    pub(crate) fn set_cameras_in(&self, cameras: Vec<(u64, crate::inbound::InboundStats)>) {
        lock(&self.0).cameras_in = cameras;
    }

    /// What the connection, the microphone, the camera and DAVE did, each
    /// second.
    pub(crate) fn set_media(
        &self,
        transport: TransportStats,
        microphone: MicrophoneStats,
        camera_out: Option<CameraOutStats>,
        dave: DaveStats,
    ) {
        let mut stats = lock(&self.0);
        stats.transport = transport;
        stats.microphone = microphone;
        stats.camera_out = camera_out;
        stats.dave = dave;
    }

    fn loss(&self, loss: f32) {
        lock(&self.0).loss = Some(loss);
    }
}

/// What one speaker's packets did, as [`SpeakerStats`] tells it: counted
/// as they come and play, and measured each second.
#[derive(Debug, Default)]
pub(crate) struct Arrivals {
    /// The first sequence number heard, and the highest, extended past
    /// wrapping.
    first: Option<u32>,
    highest: u32,
    pub received: u64,
    pub late: u64,
    pub duplicates: u64,
    pub concealed: u64,
    pub recovered: u64,
    /// The times the cushion grew for packets come late.
    pub rebuffers: u64,
    /// Their audio's smoothed RMS as it plays, in dBFS, and when last.
    pub level: Option<(f32, std::time::Instant)>,
    rate: Rate,
}

/// Bytes counted as they pass, and their kbit/s measured each second.
#[derive(Debug, Default)]
pub(crate) struct Rate {
    pub bytes: u64,
    /// The bytes at the last measure, and when.
    measured: Option<(std::time::Instant, u64)>,
    kbps: u32,
}

impl Rate {
    /// The kbit/s since the last measure, measured `now` when a second
    /// has passed since it; the last measure meanwhile.
    pub fn kbps(&mut self, now: std::time::Instant) -> u32 {
        match self.measured {
            Some((at, bytes)) if now.duration_since(at) >= crate::traffic::SPAN => {
                let milliseconds = now.duration_since(at).as_millis().max(1) as u64;
                self.kbps = ((self.bytes - bytes) * 8 / milliseconds) as u32;
                self.measured = Some((now, self.bytes));
            }
            Some(_) => {}
            None => self.measured = Some((now, self.bytes)),
        }
        self.kbps
    }
}

impl Arrivals {
    /// A packet came with `sequence` and `bytes` of audio.
    pub fn arrived(&mut self, sequence: u16, bytes: usize) {
        self.received += 1;
        self.rate.bytes += bytes as u64;
        let Some(_) = self.first else {
            // Extended from the second cycle, so a packet just before the
            // first doesn't wrap below zero.
            let extended = 0x1_0000 + u32::from(sequence);
            (self.first, self.highest) = (Some(extended), extended);
            return;
        };
        let ahead = sequence.wrapping_sub(self.highest as u16) as i16;
        if ahead > 0 {
            self.highest = self.highest.wrapping_add(ahead as u32);
        }
    }

    /// The packets missing: those between the first and the highest that
    /// never came, as RTCP counts them.
    pub fn lost(&self) -> u64 {
        let Some(first) = self.first else {
            return 0;
        };
        let expected = u64::from(self.highest.wrapping_sub(first)) + 1;
        expected.saturating_sub(self.received - self.duplicates)
    }

    /// The kbit/s since the last measure, measured `now` when a second
    /// has passed since it; the last measure meanwhile.
    pub fn kbps(&mut self, now: std::time::Instant) -> u32 {
        self.rate.kbps(now)
    }

    /// What's counted, for `user` whose cushion keeps `cushion` frames,
    /// with `queued` waiting now.
    pub fn stats(
        &mut self,
        user: u64,
        cushion: usize,
        queued: usize,
        now: std::time::Instant,
    ) -> SpeakerStats {
        SpeakerStats {
            user,
            received: self.received,
            lost: self.lost(),
            late: self.late,
            duplicates: self.duplicates,
            cushion: cushion as u32,
            concealed: self.concealed,
            recovered: self.recovered,
            kbps: self.kbps(now),
            bytes: self.rate.bytes,
            queued: queued as u32,
            rebuffers: self.rebuffers,
            level: self
                .level
                .filter(|(_, at)| {
                    now.saturating_duration_since(*at) < std::time::Duration::from_secs(1)
                })
                .map(|(level, _)| level.round() as i16),
        }
    }
}

/// What the last receiver report said about each of this account's SSRCs:
/// packets lost so far, and the highest sequence number received.
#[derive(Default)]
pub(crate) struct Reported {
    last: HashMap<u32, (u32, u32)>,
    /// Of the first of this account's SSRCs, the microphone's: its packets
    /// lost and expected since [`Self::microphone`] last took them.
    microphone: (i64, i64),
}

impl Reported {
    /// Takes the report blocks about `ours` from a decrypted compound RTCP
    /// packet, and records the share of packets lost since the last report
    /// on each, together, as Discord's client sums its outbound streams.
    /// Says whether any block was about `ours`.
    pub fn learn(&mut self, stats: &CallStats, rtcp: &[u8], ours: &[u32]) -> bool {
        let (mut lost, mut expected) = (0i64, 0i64);
        let (mut compared, mut about) = (false, false);
        for (ssrc, lost_now, highest) in crate::rtp::report_blocks(rtcp) {
            if !ours.contains(&ssrc) {
                continue;
            }
            about = true;
            if let Some((lost_before, highest_before)) = self.last.insert(ssrc, (lost_now, highest))
            {
                compared = true;
                let lost_since = i64::from(lost_now) - i64::from(lost_before);
                let expected_since = i64::from(highest.wrapping_sub(highest_before));
                lost += lost_since;
                expected += expected_since;
                if ours.first() == Some(&ssrc) {
                    self.microphone.0 += lost_since;
                    self.microphone.1 += expected_since;
                }
            }
        }
        if compared {
            // Nothing sent since: nothing lost, as Discord's client says.
            let share = if expected == 0 {
                0.0
            } else {
                (lost as f32 / expected as f32).clamp(0.0, 1.0) * 100.0
            };
            stats.loss(share);
        }
        about
    }

    /// The microphone's packets lost and expected since this last gave
    /// them, once at least `fewest` were expected.
    pub fn microphone(&mut self, fewest: i64) -> Option<(i64, i64)> {
        (self.microphone.1 >= fewest).then(|| std::mem::take(&mut self.microphone))
    }

    /// A new connection numbers its packets afresh.
    pub fn reset(&mut self) {
        self.microphone = (0, 0);
        self.last.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rtp::receiver_report;

    /// A call that never was encrypted says nothing; one that was says when
    /// it stops, or waits; a stranger in the group is always told.
    #[test]
    fn says_what_is_wrong_with_the_encryption() {
        let alarm = |sealed, end_to_end, dave: DaveStats| {
            let stats = CallStats::default();
            stats.encryption(end_to_end, None);
            stats.set_media(
                TransportStats::default(),
                MicrophoneStats::default(),
                None,
                dave,
            );
            stats.alarm(sealed)
        };
        let dave = |version, holding| DaveStats {
            version,
            holding,
            ..DaveStats::default()
        };
        assert_eq!(alarm(false, false, dave(0, false)), None);
        assert_eq!(alarm(false, false, dave(1, false)), None, "not yet");
        assert_eq!(alarm(true, true, dave(1, false)), None);
        assert_eq!(alarm(true, false, dave(0, false)), Some(Alarm::Stopped));
        assert_eq!(alarm(true, false, dave(1, true)), Some(Alarm::Holding));
        let strangers = DaveStats {
            strangers: vec![7],
            ..dave(1, false)
        };
        assert_eq!(alarm(true, true, strangers), Some(Alarm::Stranger));
    }

    /// The group's members are read as its epoch changes; their codes are
    /// made on a thread when asked, and kept by a member whose key stays.
    #[test]
    fn the_peers_codes_are_made_once_per_key() {
        let stats = std::sync::Arc::new(CallStats::default());
        let pair = |theirs: u8| {
            [
                vec![0, 0, 1, 2, 3, 0, 0, 0, 0, 0, 0, 0, 1],
                vec![0, 0, theirs, 0, 0, 0, 0, 0, 0, 0, 0, 2],
            ]
        };
        stats.group_at(Some(1), || vec![(2, pair(9))]);
        let read = stats.read();
        assert_eq!(read.group.peers.len(), 1);
        assert_eq!(read.group.peers[0].user, 2);
        assert_eq!(read.group.peers[0].code, None, "not made until asked");
        stats.make_codes();
        let made = (0..200).find_map(|_| {
            std::thread::sleep(Duration::from_millis(25));
            stats.read().group.peers[0].code.clone()
        });
        let code = made.expect("the code, made");
        assert_eq!(code.len(), 45);
        assert_eq!(Some(code.clone()), crate::dave::verification_code(&pair(9)));
        stats.group_at(Some(1), || unreachable!("the same epoch isn't read again"));
        stats.group_at(Some(2), || vec![(2, pair(9)), (3, pair(7))]);
        let read = stats.read();
        assert_eq!(
            read.group.peers[0].code.as_deref(),
            Some(code.as_str()),
            "the same key"
        );
        assert_eq!(read.group.peers[1].code, None);
        stats.group_at(Some(3), || vec![(2, pair(8))]);
        let read = stats.read();
        assert_eq!(read.group.peers[0].code, None, "a new key, a new code");
        assert_ne!(read.group.peers[0].key, crate::dave::key_id(&pair(9)[1]));
    }

    #[test]
    fn says_while_the_connection_is_coming_back() {
        let stats = CallStats::default();
        assert!(!stats.reconnecting());
        stats.set_reconnecting(true);
        assert!(stats.reconnecting() && stats.read().reconnecting);
        stats.set_reconnecting(false);
        assert!(!stats.reconnecting());
    }

    #[test]
    fn keeps_the_last_pings() {
        let stats = CallStats::default();
        for ping in 0..PINGS as u64 + 5 {
            stats.ping(Duration::from_millis(ping));
        }
        let read = stats.read();
        assert_eq!(read.pings.len(), PINGS);
        assert_eq!(read.pings.front(), Some(&5));
        assert_eq!(stats.summary().0, Some(PINGS as u16 + 4));
    }

    #[test]
    fn loss_is_the_share_lost_between_reports() {
        let (stats, mut reported) = (CallStats::default(), Reported::default());
        let report = |lost, highest| receiver_report(1, 7, (highest, lost, 0), (0, 0));
        reported.learn(&stats, &report(2, 100), &[7]);
        assert_eq!(stats.read().loss, None, "nothing to compare yet");
        reported.learn(&stats, &report(7, 200), &[7]);
        assert_eq!(stats.read().loss, Some(5.0));
        // Another's SSRC is no concern of this account's.
        reported.learn(&stats, &receiver_report(1, 8, (900, 900, 0), (0, 0)), &[7]);
        assert_eq!(stats.read().loss, Some(5.0));
        reported.learn(&stats, &report(7, 200), &[7]);
        assert_eq!(stats.read().loss, Some(0.0), "nothing sent since");
    }

    #[test]
    fn arrivals_count_the_packets_missing_across_wrapping() {
        let mut arrivals = Arrivals::default();
        assert_eq!(arrivals.lost(), 0);
        for sequence in [65_533u16, 65_534, 1, 2, 3] {
            arrivals.arrived(sequence, 60);
        }
        // 65535 and 0 never came.
        assert_eq!(arrivals.lost(), 2);
        // One comes late, out of order: no longer missing.
        arrivals.arrived(65_535, 60);
        assert_eq!(arrivals.lost(), 1);
        // A duplicate is counted, but doesn't make up for a lost one.
        arrivals.arrived(3, 60);
        arrivals.duplicates += 1;
        assert_eq!(arrivals.lost(), 1);
        assert_eq!(arrivals.received, 7);
        // One from before the first counts as come, as RTCP's count does,
        // and wraps no further.
        arrivals.arrived(65_532, 60);
        assert_eq!(arrivals.lost(), 0);
        assert_eq!(arrivals.highest, 0x2_0000 + 3, "3, a cycle on");
    }

    #[test]
    fn arrivals_measure_their_bitrate_each_second() {
        let mut arrivals = Arrivals::default();
        let start = std::time::Instant::now();
        assert_eq!(arrivals.kbps(start), 0);
        for sequence in 0..50 {
            arrivals.arrived(sequence, 100);
        }
        assert_eq!(
            arrivals.kbps(start + Duration::from_millis(500)),
            0,
            "not a second yet"
        );
        // 50 packets of 100 bytes in a second: 40 kbit/s.
        assert_eq!(arrivals.kbps(start + Duration::from_secs(1)), 40);
        let stats = arrivals.stats(7, 3, 2, start + Duration::from_millis(1500));
        assert_eq!(
            (stats.user, stats.cushion, stats.kbps, stats.received),
            (7, 3, 40, 50)
        );
        assert_eq!((stats.bytes, stats.queued), (5_000, 2));
    }

    #[test]
    fn keeps_the_privacy_code_only_while_end_to_end() {
        let stats = CallStats::default();
        stats.encryption(true, Some("123"));
        assert_eq!(stats.read().privacy_code.as_deref(), Some("123"));
        stats.encryption(false, Some("123"));
        assert_eq!(stats.read().privacy_code, None);
    }
}
