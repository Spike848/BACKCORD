//! Watching a stream: its pictures held to their time, decoded and shown.

use super::*;

/// How long a watched stream's frames are held before they show: enough
/// to even out the network's bursts, below the ~100 ms its sound is queued.
const PLAYOUT_DELAY: Duration = Duration::from_millis(80);
/// A frame due this long ago, or this far ahead, means the stream stalled
/// or its clock jumped: the pace starts again from it.
const PLAYOUT_LATE: Duration = Duration::from_millis(250);
const PLAYOUT_AHEAD: Duration = Duration::from_secs(1);
/// Frames held longer than they need to be are told by the least any waited
/// over this long, and at least this many of them. That much is taken off a
/// little a frame, too little to see.
const PLAYOUT_MEASURE: Duration = Duration::from_secs(2);
const PLAYOUT_MEASURED: u32 = 10;
const PLAYOUT_EASE: Duration = Duration::from_millis(2);
/// Frames held at most, should the stream's clock run fast.
const PLAYOUT_HELD: usize = 30;
/// RTP's video clock.
const VIDEO_CLOCK: u64 = 90_000;

/// A watched stream's frames shown at the pace they were filmed, as
/// Discord's jitter buffer shows them, rather than as the network brings
/// them, in bursts.
#[derive(Default)]
struct Playout {
    /// A frame's RTP time and when it shows, which the others follow.
    anchor: Option<(u32, Instant)>,
    /// Since when the waits are measured, the least a frame waited, and how
    /// many frames came.
    waited: Option<(Instant, Duration, u32)>,
    /// How much sooner the frames can show, still to be taken off: the one
    /// the pace started from came late, as after a loss, and those after it
    /// on time.
    surplus: Duration,
}

impl Playout {
    /// When the frame filmed at `timestamp`, arriving `now`, shows.
    fn due(&mut self, timestamp: u32, now: Instant) -> Instant {
        if let Some((anchor, at)) = self.anchor {
            let since = timestamp.wrapping_sub(anchor) as i32;
            if since >= 0 {
                let due = at + Duration::from_micros(since as u64 * 1_000_000 / VIDEO_CLOCK);
                if due + PLAYOUT_LATE >= now && due <= now + PLAYOUT_AHEAD {
                    let sooner = self.sooner(due.saturating_duration_since(now), now);
                    self.anchor = Some((anchor, at.checked_sub(sooner).unwrap_or(at)));
                    return due.checked_sub(sooner).unwrap_or(due);
                }
            }
        }
        // The first frame, or the pace lost: start again from this one.
        let at = now + PLAYOUT_DELAY;
        *self = Self {
            anchor: Some((timestamp, at)),
            ..Self::default()
        };
        at
    }

    /// How much sooner than the pace says to show a frame that would wait
    /// `wait` from `now`, and those after it.
    fn sooner(&mut self, wait: Duration, now: Instant) -> Duration {
        if self.surplus.is_zero() {
            let (since, least, frames) = self.waited.unwrap_or((now, wait, 0));
            let (least, frames) = (least.min(wait), frames + 1);
            self.waited = Some((since, least, frames));
            if frames < PLAYOUT_MEASURED || now.saturating_duration_since(since) < PLAYOUT_MEASURE {
                return Duration::ZERO;
            }
            self.waited = None;
            self.surplus = least.saturating_sub(PLAYOUT_DELAY);
        }
        let sooner = self.surplus.min(PLAYOUT_EASE);
        self.surplus -= sooner;
        sooner
    }
}

/// When a stream's frames were filmed, on its source's clock (their RTP
/// time, past wrapping, in microseconds), for the window to pace AI
/// Smoothness by rather than by when each was decoded. A threaded decoder
/// hands pictures back a few frames late, so each picture takes the oldest
/// time waiting.
#[derive(Default)]
pub(super) struct Film {
    /// The RTP times of the frames given the decoder whose pictures haven't
    /// come back yet.
    waiting: std::collections::VecDeque<u32>,
    /// The last RTP time shown, and it in ticks past wrapping.
    last: Option<(u32, u64)>,
}

impl Film {
    /// The frame at `timestamp` goes to the decoder.
    pub(super) fn decoding(&mut self, timestamp: u32) {
        if self.waiting.len() > UNSIZED_MOST {
            self.waiting.pop_front();
        }
        self.waiting.push_back(timestamp);
    }

    /// The decoder starts over: the frames it held won't come back.
    fn start_over(&mut self) {
        self.waiting.clear();
        self.last = None;
    }

    /// The oldest `count` pictures won't be shown: a newer one came with them.
    pub(super) fn skip(&mut self, count: u32) {
        for _ in 0..count {
            self.shown();
        }
    }

    /// A picture came back: when it was filmed, in microseconds, and
    /// whether the clock started over or jumped (more than a second, or
    /// back) at it.
    pub(super) fn shown(&mut self) -> Option<(u64, bool)> {
        let timestamp = self.waiting.pop_front()?;
        let (ticks, restart) = match self.last {
            Some((was, ticks)) => {
                let since = timestamp.wrapping_sub(was) as i32;
                match u64::try_from(since) {
                    Ok(since) if since <= VIDEO_CLOCK => (ticks + since, false),
                    _ => (ticks + VIDEO_CLOCK, true),
                }
            }
            None => (0, true),
        };
        self.last = Some((timestamp, ticks));
        Some((ticks * 1_000_000 / VIDEO_CLOCK, restart))
    }
}

/// Frames a clip waits to size before it keeps the oldest at the last size
/// seen: a decoder that never hands a frame's picture back can't hold the
/// clip up for longer.
const UNSIZED_MOST: usize = 16;

/// A received frame a clip keeps once its picture says its size.
struct UnsizedFrame {
    codec: Codec,
    rtp: u32,
    keyframe: bool,
    due: Instant,
    data: Vec<u8>,
}

/// Keeps a decoded frame for a clip at its own picture's size. A threaded
/// decoder hands pictures back a few frames late, so frames wait in
/// `waiting` and `decoded`, a picture that came now, is the oldest's.
/// True when the clip would like a keyframe.
fn clip_frame(
    clips: &crate::clips::Recorder,
    waiting: &mut std::collections::VecDeque<UnsizedFrame>,
    (frame, due): (&stream_connection::ReceivedFrame, Instant),
    decoded: Option<(u32, u32)>,
    last: Option<(u32, u32)>,
) -> bool {
    if clips.seconds() == 0 {
        waiting.clear();
        return false;
    }
    waiting.push_back(UnsizedFrame {
        codec: frame.codec,
        rtp: frame.timestamp,
        keyframe: frame.keyframe,
        due,
        data: frame.data.clone(),
    });
    match decoded {
        Some(size) => clip_oldest(clips, waiting, size),
        None if waiting.len() > UNSIZED_MOST => match last {
            Some(size) => clip_oldest(clips, waiting, size),
            None => {
                waiting.pop_front();
                false
            }
        },
        None => false,
    }
}

/// Keeps the oldest frame in `waiting` for a clip, its picture `size` large.
/// True when the clip would like a keyframe.
fn clip_oldest(
    clips: &crate::clips::Recorder,
    waiting: &mut std::collections::VecDeque<UnsizedFrame>,
    size: (u32, u32),
) -> bool {
    waiting.pop_front().is_some_and(|oldest| {
        clips.frame(
            oldest.codec,
            size,
            (oldest.rtp, oldest.keyframe),
            oldest.due,
            &oldest.data,
        )
    })
}

/// When a picture was filmed, after one that wasn't made: the clock started
/// over at this one if it did at that.
pub(super) fn filmed_after(
    unmade: Option<Option<(u64, bool)>>,
    filmed: Option<(u64, bool)>,
) -> Option<(u64, bool)> {
    let restarted = matches!(unmade, Some(Some((_, true))));
    filmed.map(|(micros, restart)| (micros, restart || restarted))
}

/// A stream frozen on one picture, kept whole: made again as large as the
/// window shows it, so it stays sharp when its tile grows or is zoomed.
struct Frozen {
    size: (u32, u32),
    planes: [Vec<u8>; 3],
    strides: [u32; 3],
    /// How large the window showed it as it was last made ([`Writer::shown`]);
    /// none until it's made.
    made: Option<Option<((u32, u32), bool)>>,
}

impl Frozen {
    fn of(picture: &crate::picture::I420<'_>) -> Self {
        Self {
            size: (picture.width, picture.height),
            planes: [picture.y, picture.u, picture.v].map(<[u8]>::to_vec),
            strides: picture.strides,
            made: None,
        }
    }

    fn picture(&self) -> crate::picture::I420<'_> {
        let [y, u, v] = &self.planes;
        crate::picture::I420 {
            width: self.size.0,
            height: self.size.1,
            y,
            u,
            v,
            strides: self.strides,
        }
    }

    /// Makes it for the UI when that shows it at another size than it was
    /// last made for; whether it was made.
    fn make(&mut self, writer: &mut Writer, most: (u32, u32), limit_height: u32) -> bool {
        let shown = writer.shown();
        if self.made == Some(shown) || writer.unseen() {
            return false;
        }
        show_picture(writer, &self.picture(), None, most, limit_height);
        self.made = Some(shown);
        true
    }
}

/// Makes a watched stream's `picture` for the UI, within the largest size
/// and the limit's height, if any, and says at what size.
fn show_picture(
    writer: &mut Writer,
    picture: &crate::picture::I420<'_>,
    filmed: Option<(u64, bool)>,
    (max_width, max_height): (u32, u32),
    limit_height: u32,
) -> (u32, u32) {
    let (width, height) = (picture.width, picture.height);
    // The colours Discord's client and BACKCORD send a stream of this
    // height in.
    let colours = Colours::of_stream(height);
    let (max_width, max_height) = if limit_height > 0 {
        (
            max_width.min(limit_height * 16 / 9),
            max_height.min(limit_height),
        )
    } else {
        (max_width, max_height)
    };
    // At the size the UI shows it, smaller or larger, as Discord draws
    // a stream; within a limit, or not shown yet, as it comes.
    let made_at = writer
        .shown()
        .filter(|_| limit_height == 0)
        .map(|(bounds, grow)| crate::picture::fit_shown(width, height, bounds, grow))
        .filter(|&(width, height)| writer.fits(width, height));
    let (width, height) = if let Some(made_at) = made_at {
        made_at
    } else if writer.fits(width, height) && width <= max_width && height <= max_height {
        (width, height)
    } else {
        fit(width, height, max_width, max_height)
    };
    let fill = |pixels: &mut [u8]| picture.to_rgba_as(pixels, width, height, colours);
    match filmed {
        Some(filmed) => writer.write_filmed(width, height, filmed, fill),
        None => writer.write(width, height, fill),
    }
    (width, height)
}

/// Whether a frame come now is sooner than the limit's `fps`, if any, lets one
/// show after that of `last_shown`.
fn passed_over(fps: u32, last_shown: Option<Instant>) -> bool {
    fps > 0
        && last_shown.is_some_and(|at| {
            at.elapsed() < Duration::from_micros(1_000_000 / u64::from(fps)) * 9 / 10
        })
}

/// Shows someone's stream: whole frames from the connection, held until
/// they're due ([`Playout`]), decoded, then scaled down if they don't fit,
/// and plays its sound.
pub(super) fn watch(
    server: StreamServer,
    mut writer: Writer,
    (max_width, max_height): (u32, u32),
    sound: &Sound,
    stop: &AtomicBool,
    report: &mut dyn FnMut(Report),
) -> Result<()> {
    let mut receiver = StreamReceiver::start(server, crate::decode::DECODES.to_vec())?;
    let player = receiver.take_sounds().and_then(|sounds| {
        stream_audio::Player::start(
            sounds,
            sound.speakers.clone(),
            sound.volume.clone(),
            Some(sound.clips.clone()),
        )
        .inspect_err(|error| tracing::warn!(error = format!("{error:#}"), "watching without sound"))
        .ok()
    });
    let mut decoder: Option<Decoder> = None;
    let mut shown = false;
    let mut failures = 0u64;
    let mut playout = Playout::default();
    let mut film = Film::default();
    let mut held: std::collections::VecDeque<(Instant, stream_connection::ReceivedFrame)> =
        std::collections::VecDeque::new();
    let mut told_quality = None;
    // Since when its connection is gone.
    let mut ended: Option<Instant> = None;
    // The limit shown within (`Control::Limit`), and when a frame was
    // last shown.
    let (mut limit_height, mut limit_fps) = (0u32, 0u32);
    let mut last_shown: Option<Instant> = None;
    let mut second = crate::video_in::Second::default();
    let mut viewing = crate::video_in::Viewing::default();
    // The last picture, decoded but not made for the UI, which saw none:
    // when it was filmed.
    let mut owed: Option<Option<(u64, bool)>> = None;
    // The picture it's frozen on.
    let mut frozen: Option<Frozen> = None;
    // The size the stream last decoded at, and the frames the decoder
    // holds back for their pictures, which a clip keeps at their own size.
    let mut decoded_size = None;
    let mut unsized_frames = std::collections::VecDeque::new();
    while !stop.load(Ordering::Relaxed) {
        let quality = receiver.quality();
        if quality != told_quality {
            told_quality = quality;
            if let Some((height, fps)) = quality {
                report(Report::Quality { height, fps });
            }
        }
        while let Ok(control) = sound.controls.try_recv() {
            match control {
                Control::Volume(volume) => sound.volume.set(volume),
                Control::Lower(by) => sound.volume.lower(by),
                Control::Speakers(speakers) => {
                    if let Some(player) = &player {
                        player.move_to(speakers);
                    }
                }
                Control::Limit { height, fps } => {
                    (limit_height, limit_fps) = (height, fps);
                }
                Control::ClipLength(seconds) => sound.clips.set_seconds(seconds),
                Control::ClipWith { quality, voice } => {
                    crate::clips::set_quality(quality);
                    sound.clips.give_voice(&voice);
                }
                Control::Freeze(true) => {
                    if frozen.is_none() {
                        frozen = decoder
                            .as_mut()
                            .and_then(Decoder::last)
                            .map(|picture| Frozen::of(&picture.i420()));
                    }
                }
                // The last picture decoded is owed from here on, and shows
                // even if the stream stands still.
                Control::Freeze(false) => {
                    if frozen.take().is_some() {
                        owed.get_or_insert(None);
                    }
                }
                // What the window shows, whether or not clips are kept.
                Control::Clip(path) if crate::clips::is_still(&path) => {
                    if let Some(frozen) = &frozen {
                        sound.clips.save_still(&frozen.picture(), path);
                    } else if let Some(last) = decoder.as_mut().and_then(Decoder::last) {
                        sound.clips.save_still(&last.i420(), path);
                    } else {
                        sound.clips.save(path);
                    }
                }
                Control::Clip(path) => sound.clips.save(path),
                _ => {}
            }
        }
        if let Some(frozen) = &mut frozen {
            frozen.make(&mut writer, (max_width, max_height), limit_height);
        }
        for outcome in sound.clips.results() {
            report(Report::clipped(outcome));
        }
        // Discord ends the connection when it moves the stream to another
        // server; a new worker then takes this one's place.
        if let Link::Ended(reason) = receiver.link() {
            if ended.get_or_insert_with(Instant::now).elapsed() >= MOVE_GRACE {
                bail!("Lost the stream: {reason}");
            }
            std::thread::sleep(Duration::from_millis(50));
            continue;
        }
        // Waits for the next frame to come, or the one held to fall due.
        let wait = held.front().map_or(Duration::from_millis(100), |(due, _)| {
            due.saturating_duration_since(Instant::now())
                .min(Duration::from_millis(100))
        });
        if let Some(frame) = receiver.next(wait) {
            let due = playout.due(frame.timestamp, Instant::now());
            held.push_back((due, frame));
        }
        let due = held
            .front()
            .is_some_and(|(due, _)| *due <= Instant::now() || held.len() > PLAYOUT_HELD);
        let Some((due, frame)) = due.then(|| held.pop_front()).flatten() else {
            // Seen again: a stream that stands still sends nothing more, so
            // its last picture is made now.
            if let Some(filmed) = owed
                && frozen.is_none()
                && !writer.unseen()
                && let Some(decoder) = &mut decoder
            {
                if let Some(picture) = decoder.last() {
                    show_picture(
                        &mut writer,
                        &picture.i420(),
                        filmed,
                        (max_width, max_height),
                        limit_height,
                    );
                    owed = None;
                } else if decoder.waits_for_keyframe() {
                    // The graphics card failed as it was read.
                    receiver.request_keyframe();
                }
            }
            continue;
        };
        if decoder
            .as_ref()
            .is_none_or(|decoder| decoder.codec() != frame.codec)
        {
            decoder = Some(if sound.hardware {
                Decoder::on_gpu(frame.codec)?
            } else {
                Decoder::new(frame.codec)?
            });
            unsized_frames.clear();
            film.start_over();
        }
        let Some(decoder) = decoder.as_mut() else {
            continue;
        };
        let bytes = frame.data.len();
        viewing.decoder(decoder.engine());
        film.decoding(frame.timestamp);
        // One that won't show stays with the graphics card, unread. Should it
        // show after all, as when the window comes back meanwhile, it's read
        // then.
        let wanted = frozen.is_none() && !writer.unseen() && !passed_over(limit_fps, last_shown);
        match decoder.decode_for(&frame.data, wanted) {
            Ok(Some(picture)) => {
                if let Some((fps, kbps)) = second.frame(bytes) {
                    report(Report::Receiving {
                        width: picture.width,
                        height: picture.height,
                        fps,
                        kbps,
                        decoded: Some(viewing.decoded()),
                        inbound: receiver.inbound(),
                    });
                    if let Some(traffic) = traffic() {
                        report(traffic);
                    }
                }
                if decoded_size != Some((picture.width, picture.height)) {
                    tracing::info!(
                        width = picture.width,
                        height = picture.height,
                        said = ?picture.said,
                        full_range = picture.full_range,
                        shown_in = ?Colours::of_stream(picture.height),
                        "a watched stream's frames come at a new size"
                    );
                }
                decoded_size = Some((picture.width, picture.height));
                // Pictures let go of for this one: their frames were filmed,
                // and a clip can't do without them.
                film.skip(picture.skipped);
                for _ in 0..picture.skipped {
                    if clip_oldest(
                        &sound.clips,
                        &mut unsized_frames,
                        (picture.width, picture.height),
                    ) {
                        receiver.request_keyframe();
                    }
                }
                if clip_frame(
                    &sound.clips,
                    &mut unsized_frames,
                    (&frame, due),
                    Some((picture.width, picture.height)),
                    decoded_size,
                ) {
                    receiver.request_keyframe();
                }
            }
            Ok(None) => {
                if clip_frame(
                    &sound.clips,
                    &mut unsized_frames,
                    (&frame, due),
                    None,
                    decoded_size,
                ) {
                    receiver.request_keyframe();
                }
                continue;
            }
            Err(error) => {
                failures += 1;
                viewing.failed();
                film.start_over();
                // The first of a run, and then now and again.
                if failures == 1 || failures.is_multiple_of(100) {
                    tracing::warn!(
                        error = format!("{error:#}"),
                        failures,
                        keyframe = frame.keyframe,
                        size = frame.data.len(),
                        "a stream frame didn't decode"
                    );
                }
                receiver.request_keyframe();
                continue;
            }
        }
        let filmed = film.shown();
        // Every frame is decoded, each building on the last, but one
        // sooner than the limit's rate isn't shown.
        if passed_over(limit_fps, last_shown) {
            continue;
        }
        last_shown = Some(Instant::now());
        viewing.shown(Instant::now());
        let filmed = filmed_after(owed.take(), filmed);
        // Nobody sees it, as with the window minimised or the stream frozen:
        // decoded, as the next builds on it, but not scaled and coloured.
        if frozen.is_some() || writer.unseen() {
            owed = Some(filmed);
            continue;
        }
        let Some(picture) = decoder.last() else {
            // The graphics card failed as it was read, and the processor can't
            // go on without a keyframe.
            owed = Some(filmed);
            receiver.request_keyframe();
            continue;
        };
        let (width, height) = show_picture(
            &mut writer,
            &picture.i420(),
            filmed,
            (max_width, max_height),
            limit_height,
        );
        if !shown {
            shown = true;
            tracing::info!(width, height, codec = ?frame.codec, "showing the stream");
            report(Report::Streaming);
        }
    }
    Ok(())
}

#[cfg(test)]
mod playout_tests {
    use super::*;

    /// A frozen stream's picture is made once, and again only as large as its
    /// tile becomes, from the whole of it.
    #[test]
    fn a_frozen_picture_is_made_again_only_at_another_size() {
        let frames = crate::frames::Frames::create(640, 360).unwrap();
        let mut writer = Writer::open(&frames.path().unwrap()).unwrap();
        let (y, u, v) = (
            vec![120u8; 320 * 180],
            vec![128u8; 160 * 90],
            vec![128u8; 160 * 90],
        );
        let mut frozen = Frozen::of(&crate::picture::I420 {
            width: 320,
            height: 180,
            y: &y,
            u: &u,
            v: &v,
            strides: [320, 160, 160],
        });
        let size = |frames: &crate::frames::Frames| frames.take(|width, height, _| (width, height));
        for shown in [(160, 90), (80, 45), (320, 180)] {
            frames.show_at(Some(shown), true);
            assert!(frozen.make(&mut writer, (640, 360), 0));
            assert_eq!(size(&frames), Some(shown));
            assert!(!frozen.make(&mut writer, (640, 360), 0), "nothing changed");
            assert_eq!(size(&frames), None);
        }
    }

    #[test]
    fn a_limit_passes_over_what_comes_too_soon() {
        let ago = |millis| Instant::now().checked_sub(Duration::from_millis(millis));
        assert!(passed_over(1, ago(100)));
        assert!(!passed_over(1, ago(2000)));
        assert!(!passed_over(1, None), "the first shows");
        assert!(!passed_over(0, ago(0)), "no limit");
    }

    #[test]
    fn frames_show_at_the_pace_they_were_filmed() {
        let mut playout = Playout::default();
        let start = Instant::now();
        let first = playout.due(1000, start);
        assert_eq!(first, start + PLAYOUT_DELAY);
        // 30 fps is 3000 ticks a frame: two that arrive together still show
        // 33 ms apart.
        let burst = start + Duration::from_millis(40);
        assert_eq!(
            playout.due(4000, burst),
            first + Duration::from_micros(33_333)
        );
        assert_eq!(
            playout.due(7000, burst),
            first + Duration::from_micros(66_666)
        );
        // The clock wraps without a jump.
        let mut wrapping = Playout::default();
        let at = wrapping.due(u32::MAX - 1499, start);
        assert_eq!(
            wrapping.due(1500, start),
            at + Duration::from_micros(33_333)
        );
        // A stall starts the pace again from the frame after it.
        let later = start + Duration::from_secs(5);
        assert_eq!(playout.due(10_000, later), later + PLAYOUT_DELAY);
    }

    /// A frame held up 300 ms, as by a loss, set the pace for those after
    /// it, which came on time: the picture stayed that far behind its sound
    /// for as long as the stream went on.
    #[test]
    fn a_late_frame_doesnt_hold_the_others_back_for_good() {
        let mut playout = Playout::default();
        let start = Instant::now();
        let (mut last, mut waited) = (None::<Instant>, Duration::ZERO);
        for frame in 0..600u32 {
            let filmed = start + Duration::from_micros(u64::from(frame) * 33_333);
            let came = filmed.max(start + Duration::from_millis(300));
            let due = playout.due(frame * 3000, came);
            if let Some(last) = last {
                let apart = (due - last).abs_diff(Duration::from_micros(33_333));
                assert!(
                    apart <= Duration::from_millis(3),
                    "frame {frame}: {apart:?}"
                );
            }
            if frame == 30 {
                assert!(due - came > Duration::from_millis(350), "behind at first");
            }
            (last, waited) = (Some(due), due - came);
        }
        assert!(
            waited.abs_diff(PLAYOUT_DELAY) <= Duration::from_millis(2),
            "{waited:?}"
        );
    }
}
