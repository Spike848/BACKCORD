//! What comes in of each camera and stream watched: its size as decoded,
//! its frames a second and its kbit/s, measured each second, for the
//! call's details to show beside Discord's. Cameras are decoded in this
//! process; a stream's worker says its own once a second.

use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

use crate::voice::IncomingVideo;

/// How long a measure is kept once nothing more comes.
const STALE: Duration = Duration::from_secs(3);
/// The span each measure covers.
const SPAN: Duration = Duration::from_secs(1);

#[derive(Default)]
struct Tally {
    since: Option<Instant>,
    bytes: u64,
    frames: u32,
    size: (u32, u32),
    measured: Option<(u32, u32)>,
    touched: Option<Instant>,
    /// A camera's showing, measured here; a stream's, as its worker said.
    viewing: Viewing,
    decoded: Option<crate::voice::Decoded>,
    inbound: Option<backcord_discord::inbound::InboundStats>,
}

/// A gap between pictures shown this long or longer, and three times the
/// usual or more, is a freeze.
const FREEZE: Duration = Duration::from_millis(200);

/// The times a video's picture froze: a picture shown at least [`FREEZE`]
/// after the last, and three times the usual gap. A gap past [`STALE`] is
/// the video stopping, or going out of sight, rather than freezing.
#[derive(Default)]
pub(crate) struct Freezes {
    last: Option<Instant>,
    /// The usual gap, smoothed over the last pictures.
    usual: Option<Duration>,
    pub count: u64,
    pub total: Duration,
}

impl Freezes {
    /// A picture shown at `now`.
    pub fn shown(&mut self, now: Instant) {
        if let Some(last) = self.last {
            let gap = now.saturating_duration_since(last);
            match self.usual {
                _ if gap >= STALE => {}
                Some(usual) => {
                    if gap >= (usual * 3).max(FREEZE) {
                        self.count += 1;
                        self.total += gap;
                    }
                    // A freeze's gap too: a video that slows for good, as a
                    // shared screen that stops moving, froze at each picture
                    // from then on.
                    self.usual = Some((usual * 7 + gap) / 8);
                }
                None => self.usual = Some(gap),
            }
        }
        self.last = Some(now);
    }
}

/// How a video is shown: by which decoder, its pictures shown each second,
/// those that wouldn't decode, and its freezes.
#[derive(Default)]
pub(crate) struct Viewing {
    decoder: &'static str,
    since: Option<Instant>,
    shown: u32,
    shown_fps: u32,
    errors: u64,
    freezes: Freezes,
}

impl Viewing {
    /// Decoded by `decoder`.
    pub fn decoder(&mut self, decoder: &'static str) {
        self.decoder = decoder;
    }

    /// A picture shown at `now`.
    pub fn shown(&mut self, now: Instant) {
        self.freezes.shown(now);
        let since = *self.since.get_or_insert(now);
        self.shown += 1;
        let span = now.duration_since(since);
        if span >= SPAN {
            self.shown_fps = (f64::from(self.shown) / span.as_secs_f64()).round() as u32;
            (self.since, self.shown) = (Some(now), 0);
        }
    }

    /// A frame that wouldn't decode.
    pub fn failed(&mut self) {
        self.errors += 1;
    }

    pub fn decoded(&self) -> crate::voice::Decoded {
        crate::voice::Decoded {
            decoder: self.decoder.to_owned(),
            shown_fps: self.shown_fps,
            errors: self.errors,
            freezes: self.freezes.count,
            freeze_ms: self.freezes.total.as_millis() as u64,
        }
    }
}

static SEEN: LazyLock<Mutex<HashMap<(String, bool), Tally>>> = LazyLock::new(Mutex::default);

fn seen() -> std::sync::MutexGuard<'static, HashMap<(String, bool), Tally>> {
    SEEN.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A camera's picture shown.
pub(crate) fn camera_shown(user: &str) {
    if let Some(tally) = seen().get_mut(&(user.to_owned(), false)) {
        tally.viewing.shown(Instant::now());
    }
}

/// A camera's frame that wouldn't decode.
pub(crate) fn camera_failed(user: &str) {
    seen()
        .entry((user.to_owned(), false))
        .or_default()
        .viewing
        .failed();
}

/// A camera's frame decoded by `decoder`: its bytes as they came, and its
/// size.
pub(crate) fn camera_frame(
    user: &str,
    decoder: &'static str,
    bytes: usize,
    width: u32,
    height: u32,
) {
    let now = Instant::now();
    let mut seen = seen();
    let tally = seen.entry((user.to_owned(), false)).or_default();
    tally.viewing.decoder(decoder);
    let since = *tally.since.get_or_insert(now);
    tally.bytes += bytes as u64;
    tally.frames += 1;
    tally.size = (width, height);
    tally.touched = Some(now);
    let span = now.duration_since(since);
    if span >= SPAN {
        let seconds = span.as_secs_f64();
        tally.measured = Some((
            (f64::from(tally.frames) / seconds).round() as u32,
            (tally.bytes as f64 * 8.0 / 1000.0 / seconds).round() as u32,
        ));
        (tally.since, tally.bytes, tally.frames) = (Some(now), 0, 0);
    }
}

/// A stream's second, as its worker measured it: the size decoded, frames
/// a second and kbit/s, how it's shown, and what came of it.
pub(crate) fn stream_second(
    user: &str,
    (width, height, fps, kbps): (u32, u32, u32, u32),
    decoded: Option<crate::voice::Decoded>,
    inbound: Option<backcord_discord::inbound::InboundStats>,
) {
    let mut seen = seen();
    let tally = seen.entry((user.to_owned(), true)).or_default();
    tally.size = (width, height);
    tally.measured = Some((fps, kbps));
    tally.touched = Some(Instant::now());
    tally.decoded = decoded;
    tally.inbound = inbound;
}

/// Each stream worker's UDP traffic, by whose stream it watches (empty for
/// this account's own), as kbit/s sent and received, and when it said.
static WORKERS: LazyLock<Mutex<HashMap<String, Said>>> = LazyLock::new(Mutex::default);

/// When a worker said, its kbit/s sent and received, and how long its own
/// work took.
type Said = (Instant, u32, u32, Vec<crate::voice::Timing>);

/// A stream worker's second of traffic, and its timings.
pub(crate) fn worker_traffic(
    worker: &str,
    sent_kbps: u32,
    received_kbps: u32,
    tasks: Vec<impl Into<crate::voice::Timing>>,
) {
    // A second at that rate; the worker's own count is in its process.
    backcord_discord::data_use::came(u64::from(received_kbps) * 1000 / 8);
    let tasks = tasks.into_iter().map(Into::into).collect();
    // Those gone quiet go here too: nothing may read them for a whole call.
    workers().insert(
        worker.to_owned(),
        (Instant::now(), sent_kbps, received_kbps, tasks),
    );
}

/// The stream workers' reports, of those that said lately: the others go.
fn workers() -> std::sync::MutexGuard<'static, HashMap<String, Said>> {
    let mut workers = WORKERS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    workers.retain(|_, (at, ..)| at.elapsed() < STALE);
    workers
}

/// The stream workers' timings, of those that said lately, each named for
/// its worker: this account's stream's, or the stream watched's.
pub(crate) fn workers_timings() -> Vec<crate::voice::Timing> {
    let workers = workers();
    let mut timings = Vec::new();
    for (worker, (_, _, _, tasks)) in workers.iter() {
        let whose = if worker.is_empty() {
            "stream out"
        } else {
            "stream in"
        };
        timings.extend(tasks.iter().map(|task| crate::voice::Timing {
            name: format!("{whose}: {}", task.name),
            ..task.clone()
        }));
    }
    timings
}

/// The kbit/s the stream workers send and receive together, of those that
/// said lately.
pub(crate) fn workers_traffic() -> (u32, u32) {
    workers().values().fold(
        (0, 0),
        |(sent, received), &(_, more_sent, more_received, _)| {
            (sent + more_sent, received + more_received)
        },
    )
}

/// What comes in now, each camera and stream measured in the last
/// seconds, with what the call says came of each camera, by user id.
pub(crate) fn read_with(
    cameras: &[(u64, backcord_discord::inbound::InboundStats)],
) -> Vec<IncomingVideo> {
    let mut incoming = read();
    for video in incoming.iter_mut().filter(|video| !video.stream) {
        video.inbound = cameras
            .iter()
            .find(|(user, _)| user.to_string() == video.user)
            .map(|(_, inbound)| inbound.clone());
    }
    incoming
}

/// What comes in now, each camera and stream measured in the last
/// seconds.
pub(crate) fn read() -> Vec<IncomingVideo> {
    let mut seen = seen();
    seen.retain(|_, tally| tally.touched.is_some_and(|at| at.elapsed() < STALE));
    let mut incoming: Vec<IncomingVideo> = seen
        .iter()
        .filter_map(|((user, stream), tally)| {
            let (fps, kbps) = tally.measured?;
            Some(IncomingVideo {
                user: user.clone(),
                stream: *stream,
                width: tally.size.0,
                height: tally.size.1,
                fps,
                kbps,
                decoded: if *stream {
                    tally.decoded.clone()
                } else {
                    Some(tally.viewing.decoded())
                },
                inbound: tally.inbound.clone(),
            })
        })
        .collect();
    incoming.sort_by(|a, b| (a.stream, &a.user).cmp(&(b.stream, &b.user)));
    incoming
}

/// A stream's measure, each second, in its worker: the bytes of its
/// frames as they came and how many were decoded.
#[derive(Default)]
pub(crate) struct Second {
    since: Option<Instant>,
    bytes: u64,
    frames: u32,
}

impl Second {
    /// Counts a frame; once a second has gone, its frames a second and
    /// kbit/s.
    pub fn frame(&mut self, bytes: usize) -> Option<(u32, u32)> {
        let now = Instant::now();
        let since = *self.since.get_or_insert(now);
        self.bytes += bytes as u64;
        self.frames += 1;
        let span = now.duration_since(since);
        if span < SPAN {
            return None;
        }
        let seconds = span.as_secs_f64();
        let measured = (
            (f64::from(self.frames) / seconds).round() as u32,
            (self.bytes as f64 * 8.0 / 1000.0 / seconds).round() as u32,
        );
        *self = Self {
            since: Some(now),
            ..Self::default()
        };
        Some(measured)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_of_frames_gives_their_rate_and_bitrate() {
        let mut second = Second::default();
        assert_eq!(second.frame(10_000), None);
        second.since = Some(Instant::now() - Duration::from_secs(2));
        // 2 frames of 10 kB over 2 s: 1 frame a second, 80 kbit/s.
        assert_eq!(second.frame(10_000), Some((1, 80)));
        camera_frame("video-in-test", "libvpx", 25_000, 1280, 720);
        let mut seen = seen();
        let tally = seen
            .get_mut(&("video-in-test".to_owned(), false))
            .expect("kept");
        tally.since = tally.since.map(|since| since - Duration::from_secs(1));
        drop(seen);
        camera_frame("video-in-test", "libvpx", 25_000, 1280, 720);
        camera_shown("video-in-test");
        camera_failed("video-in-test");
        let video = read()
            .into_iter()
            .find(|video| video.user == "video-in-test")
            .expect("read");
        assert_eq!((video.width, video.height, video.fps), (1280, 720, 2));
        assert_eq!(video.kbps, 400);
        let decoded = video.decoded.expect("measured here");
        assert_eq!((decoded.decoder.as_str(), decoded.errors), ("libvpx", 1));
    }

    #[test]
    fn a_long_gap_between_pictures_is_a_freeze() {
        let mut freezes = Freezes::default();
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        // 30 frames a second.
        for frame in 0..30 {
            freezes.shown(at(frame * 33));
        }
        assert_eq!(freezes.count, 0);
        // 150 ms: over three gaps, but short of a freeze.
        freezes.shown(at(29 * 33 + 150));
        assert_eq!(freezes.count, 0);
        // 400 ms: a freeze.
        freezes.shown(at(29 * 33 + 550));
        assert_eq!(
            (freezes.count, freezes.total),
            (1, Duration::from_millis(400))
        );
        // A stop of 5 s isn't one.
        freezes.shown(at(29 * 33 + 5550));
        assert_eq!(freezes.count, 1);
    }

    #[test]
    fn slow_video_freezes_only_past_three_of_its_gaps() {
        let mut freezes = Freezes::default();
        let start = Instant::now();
        // 5 frames a second: 200 ms apart, so 500 ms is no freeze, 900 is.
        for frame in 0..10 {
            freezes.shown(start + Duration::from_millis(frame * 200));
        }
        freezes.shown(start + Duration::from_millis(1800 + 500));
        assert_eq!(freezes.count, 0);
        freezes.shown(start + Duration::from_millis(2300 + 900));
        assert_eq!(freezes.count, 1);
    }

    #[test]
    fn video_that_slows_for_good_stops_counting_as_frozen() {
        let mut freezes = Freezes::default();
        let start = Instant::now();
        for frame in 0..30 {
            freezes.shown(start + Duration::from_millis(frame * 33));
        }
        // 4 frames a second for 25 s.
        for frame in 1..=100 {
            freezes.shown(start + Duration::from_millis(29 * 33 + frame * 250));
        }
        assert!((1..=5).contains(&freezes.count), "{}", freezes.count);
    }

    #[test]
    fn viewing_counts_pictures_shown_a_second() {
        let mut viewing = Viewing::default();
        let start = Instant::now();
        for frame in 0..=30 {
            viewing.shown(start + Duration::from_millis(frame * 1000 / 30));
        }
        assert_eq!(viewing.decoded().shown_fps, 31);
    }

    /// Nothing read the workers' reports for a whole call, and those of
    /// streams closed stayed.
    #[test]
    fn a_worker_gone_quiet_goes_as_another_says() {
        let Some(long_ago) = Instant::now().checked_sub(STALE * 2) else {
            return;
        };
        let raw = || WORKERS.lock().unwrap_or_else(|p| p.into_inner());
        raw().insert("test:quiet".to_owned(), (long_ago, 0, 0, Vec::new()));
        worker_traffic("test:says", 0, 0, Vec::<crate::voice::Timing>::new());
        assert!(!raw().contains_key("test:quiet"));
        raw().remove("test:says");
    }

    #[test]
    fn the_workers_traffic_adds_up_while_it_comes() {
        let timing = crate::voice::Timing {
            name: "encode".into(),
            count: 3,
            ..Default::default()
        };
        worker_traffic("video-in-traffic-a", 100, 2000, vec![timing]);
        worker_traffic(
            "video-in-traffic-b",
            50,
            1000,
            Vec::<crate::voice::Timing>::new(),
        );
        assert!(
            workers_timings()
                .iter()
                .any(|task| task.name == "stream in: encode" && task.count == 3)
        );
        let (sent, received) = workers_traffic();
        assert!(sent >= 150 && received >= 3000, "{sent} {received}");
        WORKERS
            .lock()
            .unwrap()
            .get_mut("video-in-traffic-a")
            .expect("kept")
            .0 -= STALE;
        workers_traffic();
        assert!(
            !WORKERS.lock().unwrap().contains_key("video-in-traffic-a"),
            "gone quiet"
        );
    }
}
