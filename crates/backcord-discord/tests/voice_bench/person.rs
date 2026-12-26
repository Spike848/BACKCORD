//! The people of the bench: BACKCORD's own call and stream connections, with
//! a tone for a voice, numbered pictures for a camera, and a note of all that
//! reaches them.

use std::{
    collections::HashMap,
    f64::consts::TAU,
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::{JoinHandle, sleep},
    time::{Duration, Instant},
};

use backcord_discord::{
    call_video::CameraSender,
    stream_connection::{Frame, Link, SEND_CODEC, StreamReceiver, StreamSender},
    voice::{self, Call, Listener, Microphone, SAMPLE_RATE},
};

use crate::{
    CHANNEL, GUILD, PATIENCE,
    line::Line,
    lock,
    picture::{self, Picture},
    server::VoiceServer,
};

/// A thread that works until dropped.
struct Worker {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    fn start(name: &str, work: impl FnOnce(&AtomicBool) + Send + 'static) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let thread = std::thread::Builder::new()
            .name(name.into())
            .spawn(move || work(&stopped))
            .unwrap();
        Self {
            stop,
            thread: Some(thread),
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Runs one of the call's futures here, for as long as anything may take.
fn finish<T>(work: impl Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async { tokio::time::timeout(PATIENCE, work).await.expect("in time") })
}

/// What someone heard of someone else: the 20 ms with a voice in them, how
/// often the sound crossed zero in those, how many weren't the same in both
/// ears, and how many came while another voice of theirs already played.
#[derive(Clone, Copy, Debug, Default)]
pub struct Heard {
    pub frames: u32,
    crossings: u32,
    pub stereo: u32,
    pub doubled: u32,
}

impl Heard {
    /// The pitch heard, in Hz.
    pub fn pitch(self) -> f64 {
        f64::from(self.crossings) / 2.0 / (f64::from(self.frames.max(1)) * 0.02)
    }
}

/// A sample louder than this is a voice: the tones are said at 0.3 of full
/// scale, about 9800.
const VOICE: u16 = 2000;

/// Someone's ears.
#[derive(Default)]
struct Ears {
    heard: Mutex<HashMap<u64, Heard>>,
    ended: Mutex<Vec<String>>,
    /// Until when their computer sleeps.
    asleep: Mutex<Option<Instant>>,
}

/// Whether the two ears hear `samples` apart, by a twentieth or more.
fn apart(samples: &[i16]) -> bool {
    let (mut all, mut between) = (0u64, 0u64);
    for pair in samples.chunks_exact(2) {
        all += u64::from(pair[0].unsigned_abs()) + u64::from(pair[1].unsigned_abs());
        between += u64::from(pair[0].abs_diff(pair[1]));
    }
    between * 20 > all
}

impl Listener for Ears {
    fn tick(&self, voices: &[(u64, &[i16])]) {
        // The call's own thread stands still, as all of a sleeping
        // computer's do.
        let until = lock(&self.asleep).take();
        if let Some(until) = until {
            sleep(until.saturating_duration_since(Instant::now()));
        }
        let mut all = lock(&self.heard);
        for (at, (user, samples)) in voices.iter().enumerate() {
            if samples.iter().all(|sample| sample.unsigned_abs() < VOICE) {
                continue;
            }
            let left: Vec<i16> = samples.iter().copied().step_by(2).collect();
            let crossings = left
                .windows(2)
                .filter(|pair| (pair[0] < 0) != (pair[1] < 0))
                .count();
            let heard = all.entry(*user).or_default();
            heard.frames += 1;
            heard.crossings += crossings as u32;
            heard.stereo += u32::from(apart(samples));
            let twice = voices[..at].iter().any(|(other, _)| other == user);
            heard.doubled += u32::from(twice);
        }
    }

    fn disconnected(&self, reason: &str) {
        lock(&self.ended).push(reason.to_owned());
    }
}

/// What someone's shown of one other, held to what a decoder needs: each
/// picture a keyframe, or the one right after the last.
#[derive(Default)]
pub struct Screen {
    shown: Mutex<Vec<Picture>>,
    wrong: Mutex<Vec<String>>,
}

impl Screen {
    fn show(&self, data: &[u8], keyframe: bool) {
        let mut shown = lock(&self.shown);
        let last = shown.last().copied();
        let Some(picture) = Picture::read(data, keyframe) else {
            let units = picture::units(data);
            self.note(format!("a damaged picture after {last:?}: {units:x?}"));
            return;
        };
        let follows = last.is_some_and(|last| {
            (last.film, last.number.wrapping_add(1)) == (picture.film, picture.number)
        });
        if !keyframe && !follows {
            self.note(format!("{picture:?} can't be decoded after {last:?}"));
        }
        if last.is_some_and(|last| picture.film < last.film) {
            self.note(format!("the old {picture:?} after {last:?}"));
        }
        shown.push(picture);
    }

    fn note(&self, wrong: String) {
        lock(&self.wrong).push(wrong);
    }

    /// The picture on screen.
    pub fn latest(&self) -> Option<Picture> {
        lock(&self.shown).last().copied()
    }

    /// Whether a picture of `film` is on screen.
    pub fn shows(&self, film: u32) -> bool {
        self.latest().is_some_and(|picture| picture.film == film)
    }

    /// Whether a later picture than `old` is on screen.
    pub fn past(&self, old: Option<Picture>) -> bool {
        let at = |picture: Picture| (picture.film, picture.number);
        self.latest().map(at) > old.map(at)
    }

    /// Fails if anything shown was damaged, out of turn, or old.
    pub fn check(&self) {
        let wrong = lock(&self.wrong);
        assert!(wrong.is_empty(), "{wrong:#?}");
    }
}

/// Where a film goes: a call's camera or a stream.
trait Reel: Send + 'static {
    fn wants_keyframe(&self) -> bool;
    fn give(&self, frame: Frame);
}

impl Reel for CameraSender {
    fn wants_keyframe(&self) -> bool {
        self.take_keyframe_request()
    }

    fn give(&self, frame: Frame) {
        self.send(frame);
    }
}

impl Reel for Arc<StreamSender> {
    fn wants_keyframe(&self) -> bool {
        self.take_keyframe_request()
    }

    fn give(&self, frame: Frame) {
        self.send(frame);
    }
}

/// The 90 kHz clock every film is timed by.
fn clock() -> u32 {
    static STARTED: LazyLock<Instant> = LazyLock::new(Instant::now);
    (STARTED.elapsed().as_micros() * 90 / 1000) as u32
}

/// Films into `reel` until dropped, as an encoder does: a keyframe first and
/// whenever one is asked for. A `still` screen gives nothing else.
fn roll(film: u32, still: bool, reel: impl Reel) -> Worker {
    Worker::start("bench-film", move |stop| {
        let mut number = 0;
        while !stop.load(Ordering::Relaxed) {
            let keyframe = reel.wants_keyframe() || number == 0;
            if keyframe || !still {
                reel.give(Frame {
                    data: Picture { film, number }.encode(keyframe),
                    codec: SEND_CODEC,
                    timestamp: clock(),
                    keyframe,
                    captured: None,
                });
                number += 1;
            }
            sleep(Duration::from_millis(20));
        }
    })
}

/// Someone in a call with one other.
pub struct Person {
    pub user: u64,
    /// What they're shown of the other's camera.
    pub screen: Arc<Screen>,
    line: Line,
    ears: Arc<Ears>,
    microphone: Microphone,
    saying: Option<Worker>,
    filming: Option<Worker>,
    /// The number of their last film; who comes back goes on from it, as the
    /// others' screens expect.
    pub films: u32,
    // The call goes before its screen's worker, which ends with it.
    call: Call,
    _watching: Worker,
}

impl Person {
    /// Joins the call on `server` as `user`, over `line`, asking for the
    /// camera of `other`.
    pub fn join(server: &VoiceServer, user: u64, other: u64, line: Line) -> Self {
        let ears = Arc::new(Ears::default());
        let assigned = server.join(user, &line);
        let mut call =
            finish(Call::connect(&assigned, GUILD, CHANNEL, ears.clone())).expect("the call");
        let (microphone, input) = voice::live_microphone();
        call.play(input);
        call.want_video(HashMap::from([(other, (100, 1280 * 720))]));
        let frames = call.video_frames().expect("the cameras' frames").frames;
        let screen = Arc::new(Screen::default());
        let shown = screen.clone();
        let watching = Worker::start("bench-screen", move |stop| {
            while !stop.load(Ordering::Relaxed) {
                if let Ok(frame) = frames.recv_timeout(Duration::from_millis(20)) {
                    assert_eq!(frame.user, other);
                    shown.show(&frame.data, frame.keyframe);
                }
            }
        });
        Self {
            user,
            screen,
            line,
            ears,
            microphone,
            saying: None,
            filming: None,
            films: 0,
            call,
            _watching: watching,
        }
    }

    /// Says a tone of `pitch` Hz from now on, as a microphone gives it.
    pub fn say(&mut self, pitch: f64) {
        let microphone = self.microphone.clone();
        self.saying = Some(Worker::start("bench-microphone", move |stop| {
            let rate = f64::from(SAMPLE_RATE);
            let started = Instant::now();
            // 60 ms ahead, so a late thread leaves no gap.
            let ahead = SAMPLE_RATE as usize * 60 / 1000;
            let mut said = 0;
            while !stop.load(Ordering::Relaxed) {
                let due = (started.elapsed().as_secs_f64() * rate) as usize + ahead;
                let samples: Vec<f32> = (said..due)
                    .map(|at| ((at as f64 * pitch * TAU / rate).sin() * 0.3) as f32)
                    .collect();
                microphone.push(&samples);
                said = due;
                sleep(Duration::from_millis(10));
            }
        }));
    }

    /// Turns the camera on, or changes to another while one films: the
    /// film's number.
    pub fn film(&mut self) -> u32 {
        self.films += 1;
        let sender = self.call.film(1280, 720, 30, 2500);
        // The one before closes after, as when the camera is changed.
        self.filming = Some(roll(self.films, false, sender));
        self.films
    }

    pub fn stop_filming(&mut self) {
        self.call.stop_filming();
        self.filming = None;
    }

    /// Goes to `server`, as when Discord moves the call.
    pub fn move_to(&mut self, server: &VoiceServer) {
        let assigned = server.join(self.user, &self.line);
        finish(self.call.move_to(&assigned, CHANNEL)).expect("the move");
    }

    /// Their computer sleeps for `time`: the call's thread does nothing,
    /// while what the others send goes on coming.
    pub fn sleep(&self, time: Duration) {
        *lock(&self.ears.asleep) = Some(Instant::now() + time);
    }

    /// Waits until Discord ended their connection, which the call has said
    /// once, and forgets it.
    pub fn sent_off(&self) {
        crate::until("the call says it was sent off", || {
            !lock(&self.ears.ended).is_empty()
        });
        let ended = std::mem::take(&mut *lock(&self.ears.ended));
        assert_eq!(ended.len(), 1, "{ended:?}");
    }

    /// What they heard of `user` so far.
    pub fn heard(&self, user: u64) -> Heard {
        lock(&self.ears.heard)
            .get(&user)
            .copied()
            .unwrap_or_default()
    }

    /// Whether the voice server says anyone else films.
    pub fn told_of_a_camera(&self) -> bool {
        !self.call.stats().cameras().is_empty()
    }

    /// Fails if the call dropped.
    pub fn check(&self) {
        let ended = lock(&self.ears.ended);
        assert!(ended.is_empty(), "{ended:?}");
        self.screen.check();
    }
}

/// Someone's Go Live stream, until dropped.
pub struct Stream {
    sender: Arc<StreamSender>,
    _film: Worker,
}

impl Stream {
    /// `streamer` goes live over `line`, showing `film`: on a `still`
    /// screen, a picture only when asked for one.
    pub fn start(server: &VoiceServer, streamer: u64, line: &Line, film: u32, still: bool) -> Self {
        let assigned = server.stream(streamer, streamer, line);
        let sender = StreamSender::start(assigned, 1280, 720, 30, vec![SEND_CODEC]);
        let sender = Arc::new(sender.expect("the stream"));
        Self {
            _film: roll(film, still, sender.clone()),
            sender,
        }
    }

    /// The screen changed: one new picture.
    pub fn change(&self) {
        self.sender.request_keyframe();
    }
}

/// Someone watching a stream, until dropped.
pub struct Viewer {
    pub screen: Arc<Screen>,
    _watching: Worker,
}

impl Viewer {
    pub fn watch(server: &VoiceServer, user: u64, streamer: u64, line: &Line) -> Self {
        let assigned = server.stream(streamer, user, line);
        let receiver = StreamReceiver::start(assigned, vec![SEND_CODEC]).expect("the viewer");
        let screen = Arc::new(Screen::default());
        let shown = screen.clone();
        let watching = Worker::start("bench-viewer", move |stop| {
            while !stop.load(Ordering::Relaxed) {
                if let Some(frame) = receiver.next(Duration::from_millis(20)) {
                    shown.show(&frame.data, frame.keyframe);
                } else if let Link::Ended(reason) = receiver.link() {
                    shown.note(format!("the stream ended: {reason}"));
                    return;
                }
            }
        });
        Self {
            screen,
            _watching: watching,
        }
    }
}
