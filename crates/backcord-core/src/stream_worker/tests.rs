//! Tests of the stream worker.

#[test]
fn a_report_that_never_ends_isnt_kept() {
    let mut reports: &[u8] = b"one\r\n\ntwo";
    let mut line = String::new();
    for expected in ["one", "", "two"] {
        assert!(next_report(&mut reports, &mut line, 8));
        assert_eq!(line, expected);
    }
    assert!(!next_report(&mut reports, &mut line, 8), "their end");
    let mut reports: &[u8] = b"a line of more\n";
    assert!(!next_report(&mut reports, &mut line, 8));
}

/// A threaded decoder hands pictures back frames late: each takes the
/// oldest frame's time; the RTP clock is followed past wrapping, and a
/// jump starts it over.
#[test]
fn a_streams_pictures_take_their_frames_times() {
    let mut film = Film::default();
    let start = u32::MAX - 3000;
    for n in 0..3 {
        film.decoding(start.wrapping_add(n * 1500));
    }
    assert_eq!(film.shown(), Some((0, true)));
    assert_eq!(film.shown(), Some((16_666, false)));
    film.decoding(start.wrapping_add(4500));
    assert_eq!(film.shown(), Some((33_333, false)), "past wrapping");
    assert_eq!(film.shown(), Some((50_000, false)));
    assert_eq!(film.shown(), None, "no frame waiting");
    film.decoding(start.wrapping_add(4500 + 5 * 90_000));
    assert_eq!(film.shown().map(|(_, restart)| restart), Some(true));
    // Two pictures let go of for a third: it still has its own time.
    let mut film = Film::default();
    for n in 0..4 {
        film.decoding(n * 1500);
    }
    assert_eq!(film.shown(), Some((0, true)));
    film.skip(2);
    assert_eq!(film.shown(), Some((50_000, false)));
}

/// A clip asked for in the same breath as the stream's end is still
/// answered for.
#[test]
fn a_clip_asked_for_as_the_stream_ends_is_saved() {
    let folder = tempfile::tempdir().unwrap();
    let clips = crate::clips::Recorder::new(5);
    let (controls, received) = channel::channel();
    controls.send(Control::Volume(1.0)).unwrap();
    controls
        .send(Control::Clip(folder.path().join("last.mp4")))
        .unwrap();
    last_clips(received.try_iter(), &clips);
    assert_eq!(clips.finish().len(), 1);
}
use super::*;

/// A worker started while the pointer is on a video waits for its job,
/// is taken once, and one that ended or expired isn't.
#[cfg(unix)]
#[test]
fn a_spare_worker_waits_for_the_next_video() {
    let spare = Spare::new();
    let start = |script: &'static str| {
        move || {
            Command::new("sh")
                .args(["-c", script])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .context("no shell")
        }
    };
    let echo = start("read job; echo \"$job\"");
    assert!(spare.warm(None, echo).is_some());
    // A fresh one waiting stays.
    assert!(spare.warm(None, || panic!("started another")).is_none());
    let mut child = spare.take(|_| true).expect("the spare");
    assert!(spare.take(|_| true).is_none(), "taken once");
    writeln!(child.stdin.as_mut().unwrap(), "play").unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    assert_eq!(line, "play\n");
    child.wait().unwrap();

    let since = spare.warm(None, echo).unwrap();
    spare.expire(since);
    assert!(spare.take(|_| true).is_none(), "expired");

    spare.warm(None, start("exit 0")).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert!(spare.take(|_| true).is_none(), "it ended");
}

/// A stream takes the spare only if it was told to connect as a worker started
/// now would be, a proxy chosen meanwhile above all, and leaves it to a video
/// otherwise. Of two streams opened at once, one alone has it.
#[test]
fn a_watched_stream_takes_only_a_spare_that_connects_as_it_would() {
    let spare = Spare::new();
    // It reads its input to its end, on every system, as a worker with no
    // job yet does.
    let waits = || {
        Command::new("sort")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .context("no sort")
    };
    let ends = |mut child: Child| {
        drop(child.stdin.take());
        child.wait().unwrap();
    };
    let straight = |told: Option<&str>| told.is_none();
    let proxied = |told: Option<&str>| told == Some("a proxy");
    assert!(spare.take(straight).is_none(), "none started");
    assert!(spare.warm(None, waits).is_some());
    assert!(spare.take(proxied).is_none(), "it would go straight");
    ends(spare.take(straight).expect("left waiting"));
    assert!(spare.take(straight).is_none(), "the second stream's own");

    // Another way chosen: the one waiting makes room at the next click.
    let first = spare.warm(None, waits).unwrap();
    let second = spare.warm(Some("a proxy".into()), waits);
    assert!(second.is_some_and(|second| second != first));
    let again = spare.warm(Some("a proxy".into()), || panic!("started another"));
    assert!(again.is_none(), "it fits");
    // The first's time is over: the second isn't let go for it.
    spare.expire(first);
    assert!(spare.take(straight).is_none());
    ends(spare.take(proxied).expect("the second"));
}

/// A watch job for a server that isn't there.
fn watching_nothing(frames: PathBuf) -> Job {
    Job::Watch {
        server: StreamServer {
            stream_key: String::new(),
            user_id: String::new(),
            session_id: String::new(),
            rtc_server_id: String::new(),
            token: String::new(),
            endpoint: String::new(),
            dave_key: None,
        },
        frames,
        width: 16,
        height: 16,
        speakers: None,
        volume: 1.0,
        clips: 0,
        hardware: false,
    }
}

/// How long a stream's worker takes to be ready once Discord answered: one
/// started then, as every stream's was, and one started at the click.
#[test]
#[ignore = "a measurement, which needs BACKCORD_STREAM_WORKER to name BACKCORD's own program"]
fn spare_worker_cost() {
    const ROUNDS: usize = 20;
    assert!(
        std::env::var_os("BACKCORD_STREAM_WORKER").is_some(),
        "name BACKCORD's program in BACKCORD_STREAM_WORKER"
    );
    let ready = |warmed: bool| {
        let mut times: Vec<Duration> = (0..ROUNDS)
            .map(|_| {
                let frames = Frames::create(16, 16).unwrap();
                let job = watching_nothing(frames.path().unwrap());
                if warmed {
                    Worker::warm();
                    // Discord's answer, longer than a start takes.
                    std::thread::sleep(Duration::from_millis(500));
                }
                let answered = Instant::now();
                let (worker, mut reports) = Worker::start(&job).unwrap();
                assert!(worker.child.is_some(), "in a process of its own");
                assert_eq!(reports.blocking_recv(), Some(Report::Ready));
                answered.elapsed()
            })
            .collect();
        times.sort();
        (times[ROUNDS / 2], times[ROUNDS - 1])
    };
    let (median, slowest) = ready(false);
    println!("started at the answer: {median:?}, slowest {slowest:?}");
    let (median, slowest) = ready(true);
    println!("started at the click: {median:?}, slowest {slowest:?}");
}

/// A share's worker is held to its own limit, one that decodes to the
/// stricter; BACKCORD doing a job itself ([`Worker::inside`]) to none.
#[test]
fn only_a_workers_own_process_is_limited() {
    let share = Job::Share {
        source: Source::Blank,
        frames: PathBuf::new(),
        width: 3840,
        height: 2160,
        fps: 60,
        effort: Effort::Light,
        hardware: true,
        cursor: true,
        media: None,
        clips: 0,
        sound: None,
        bitrate: None,
        decodes: false,
    };
    let play = Job::Play {
        file: PathBuf::new(),
        size: None,
        frames: PathBuf::new(),
        width: 16,
        height: 16,
        speakers: None,
        volume: 1.0,
        media: None,
        hardware: false,
    };
    assert_eq!(limits(&share, true), Some(Limits::Share));
    assert_eq!(limits(&play, true), Some(Limits::Video));
    let watch = watching_nothing(PathBuf::new());
    assert_eq!(limits(&watch, true), Some(Limits::Video));
    assert_eq!(limits(&Job::Prove, true), None);
    for job in [share, play, watch, Job::Prove] {
        assert_eq!(limits(&job, false), None, "{}", job.kind());
    }
    assert!(
        !OWN_PROCESS.load(Ordering::Relaxed),
        "only a worker's start says so"
    );
}

/// A worker that dies without a [`Report::Ended`] logs a warning with
/// how it ended and the job it had, and the UI still gets the popup's
/// error.
#[cfg(unix)]
#[test]
fn a_worker_that_dies_says_how() {
    use std::os::unix::fs::PermissionsExt;
    let directory = tempfile::tempdir().unwrap();
    let died = |script: &str| {
        let worker = directory.path().join("worker");
        std::fs::write(&worker, format!("#!/bin/sh\nread job\n{script}\n")).unwrap();
        std::fs::set_permissions(&worker, std::fs::Permissions::from_mode(0o755)).unwrap();
        let logged = Arc::new(Mutex::new(Vec::new()));
        let writer = logged.clone();
        let logger = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(move || Logged(writer.clone()))
            .finish();
        let _logging = tracing::subscriber::set_default(logger);
        // SAFETY: only this test starts a worker and reads the variable,
        // and no test running beside it changes the environment.
        unsafe { std::env::set_var("BACKCORD_STREAM_WORKER", &worker) };
        let (worker, mut reports) = Worker::start(&Job::Glance {
            screens: vec![],
            windows: vec![],
            width: 320,
            height: 180,
            live: false,
        })
        .unwrap();
        assert_eq!(
            reports.blocking_recv(),
            Some(Report::Ended {
                error: Some("Screen sharing stopped unexpectedly.".into())
            })
        );
        drop(worker);
        String::from_utf8(logged.lock().unwrap().clone()).unwrap()
    };

    // No core file: the shell's would be in the way.
    let log = died("ulimit -c 0; kill -SEGV $$");
    assert!(log.contains("WARN"), "{log}");
    assert!(
        log.contains("the stream worker ended without saying why"),
        "{log}"
    );
    assert!(log.contains("exit=\"signal=11 (SIGSEGV"), "{log}");
    assert!(log.contains("job=\"glance\""), "{log}");
    assert!(log.contains("size=\"up to 320x180\""), "{log}");
    assert!(log.contains("engine=\"unknown\""), "{log}");

    let log = died("exit 3");
    assert!(log.contains("exit=\"code=3\""), "{log}");
}

/// Collects a test's log.
#[cfg(unix)]
struct Logged(Arc<Mutex<Vec<u8>>>);

#[cfg(unix)]
impl Write for Logged {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(unix)]
#[test]
fn says_which_signal_ended_it() {
    use std::os::unix::process::ExitStatusExt;
    assert_eq!(how(ExitStatus::from_raw(11)), "signal=11 (SIGSEGV)");
    assert_eq!(
        how(ExitStatus::from_raw(6 | 0x80)),
        "signal=6 (SIGABRT, core dumped)"
    );
    assert_eq!(how(ExitStatus::from_raw(1 << 8)), "code=1");
}

/// The share menu's pictures come again only as they change, and stop
/// with the menu; one that's gone is let go, the rest go on.
#[test]
fn live_glances_report_only_what_changed() {
    let stop = AtomicBool::new(false);
    let (mut taken, mut reported) = (Vec::new(), Vec::new());
    let mut take = |id: u64, window: bool, first: bool| -> Result<Option<Glanced>> {
        taken.push((id, window, first));
        let round = taken.iter().filter(|(taken, ..)| *taken == id).count();
        match id {
            // Still, moving, and gone after its first.
            1 => Ok(Some((1, 1, vec![7; 4]))),
            2 => {
                if round == 3 {
                    stop.store(true, Ordering::Relaxed);
                }
                Ok(Some((1, 1, vec![round as u8; 4])))
            }
            _ if round == 1 => Ok(Some((1, 1, vec![9; 4]))),
            _ => Err(anyhow!("gone")),
        }
    };
    glance_rounds(
        vec![(1, false), (3, true), (2, true)],
        Some(Duration::ZERO),
        &stop,
        &mut take,
        &mut |report| {
            if let Report::Screen { id, .. } = report {
                reported.push(id);
            }
        },
    );
    assert_eq!(reported, [1, 3, 2, 2, 2]);
    assert_eq!(taken.iter().filter(|(id, ..)| *id == 3).count(), 2);
    assert!(taken.iter().take(3).all(|(.., first)| *first));
    assert!(taken.iter().skip(3).all(|(.., first)| !*first));

    // Once each where they aren't live.
    stop.store(false, Ordering::Relaxed);
    let mut count = 0;
    let mut take = |_: u64, _: bool, _: bool| -> Result<Option<Glanced>> {
        count += 1;
        Ok(None)
    };
    glance_rounds(vec![(1, false)], None, &stop, &mut take, &mut |_| {});
    assert_eq!(count, 1);
}

/// Where the worker can't start, the job runs in this process, and
/// stopping it ends it.
#[test]
fn a_job_runs_inside_when_no_worker_starts() {
    let (worker, mut reports) = Worker::inside(&Job::Glance {
        screens: vec![],
        windows: vec![],
        width: 32,
        height: 18,
        live: false,
    })
    .unwrap();
    drop(worker);
    loop {
        match reports.blocking_recv() {
            Some(Report::Ended { .. }) => break,
            Some(_) => {}
            None => panic!("it ended without saying so"),
        }
    }
}

/// The encoder's trial says how fast it went at the size asked for, and one
/// stopped says nothing.
#[test]
fn a_rehearsal_says_how_fast_the_encoder_goes() {
    let job = Job::Rehearse {
        source: Source::TestPattern,
        width: 320,
        height: 180,
        fps: 30,
        effort: Effort::Light,
        hardware: false,
        bitrate: None,
    };
    let line = serde_json::to_string(&job).unwrap();
    assert_eq!(serde_json::from_str::<Job>(&line).unwrap(), job);
    let (worker, mut reports) = Worker::inside(&job).unwrap();
    let mut said = None;
    let error = loop {
        match reports.blocking_recv().expect("an end") {
            Report::Rehearsed(rehearsal) => said = Some(rehearsal),
            Report::Ended { error } => break error,
            _ => {}
        }
    };
    drop(worker);
    assert_eq!(error, None);
    let said = said.expect("how fast it went");
    assert_eq!((said.width, said.height), (320, 180));
    assert_eq!(
        (said.engine.as_str(), said.codec.as_str()),
        ("x264", "H264")
    );
    assert!(said.fps > 0);

    let mut reported = Vec::new();
    rehearse(
        &Source::TestPattern,
        (320, 180),
        30,
        (Effort::Light, false),
        &AtomicBool::new(true),
        &mut |report| reported.push(report),
    )
    .unwrap();
    assert!(reported.is_empty());
}

#[test]
fn the_worker_is_the_running_backcord() {
    // Here that's the test binary, which lists its tests and exits.
    let program = running_backcord().unwrap();
    let status = std::process::Command::new(program)
        .args(["--list", "--format", "terse"])
        .stdout(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn a_video_file_goes_to_the_worker_by_its_path() {
    let source = Source::File(PathBuf::from("/videos/trailer.mp4"));
    let line = serde_json::to_string(&source).unwrap();
    assert_eq!(serde_json::from_str::<Source>(&line).unwrap(), source);
}

#[test]
fn fits_frames_with_even_sizes() {
    assert_eq!(fit(1920, 1080, 1280, 720), (1280, 720));
    assert_eq!(fit(3440, 1440, 1280, 720), (1280, 534));
    assert_eq!(fit(801, 601, 1280, 720), (800, 600), "never larger");
}

#[test]
fn a_resolution_keeps_its_lines_on_a_wide_screen() {
    let at = |resolution, (width, height)| {
        let (max_width, max_height) = bounds(resolution);
        fit(width, height, max_width, max_height)
    };
    assert_eq!(at(Resolution::P1080, (1920, 1080)), (1920, 1080));
    assert_eq!(at(Resolution::P1080, (2560, 1440)), (1920, 1080));
    // Two 1080p screens side by side, or a 32:9 one: 1080 lines, not 540.
    assert_eq!(at(Resolution::P1080, (3840, 1080)), (3840, 1080));
    assert_eq!(at(Resolution::P1080, (5120, 1440)), (3840, 1080));
    assert_eq!(at(Resolution::P1080, (3440, 1440)), (2580, 1080));
    assert_eq!(at(Resolution::P720, (3840, 1080)), (2560, 720));
    assert_eq!(at(Resolution::Source, (3840, 2160)), (3840, 2160));
    // A tall window fits the lines.
    assert_eq!(at(Resolution::P720, (1080, 1920)), (404, 720));
}

/// With the GPU, AV1 and H265 before H264 where they open, and an
/// encoder for the first; without it, H264 alone, on x264.
#[test]
fn the_cursor_choice_reaches_the_worker_and_its_controls() {
    let hidden = StreamQuality {
        cursor: false,
        ..StreamQuality::default()
    };
    let job = share_job(
        Source::TestPattern,
        PathBuf::from("frames"),
        hidden,
        false,
        None,
    );
    assert!(matches!(job, Job::Share { cursor: false, .. }));
    let shown = share_job(
        Source::TestPattern,
        PathBuf::from("frames"),
        StreamQuality::default(),
        false,
        None,
    );
    assert!(matches!(shown, Job::Share { cursor: true, .. }));
    assert!(matches!(
        quality_control(hidden),
        Control::Quality { cursor: false, .. }
    ));
    // A job or control from before there was a choice shows it.
    let line = r#"{"share":{"source":"screen","frames":"f","width":2,"height":2,"fps":30}}"#;
    assert!(matches!(
        serde_json::from_str::<Job>(line).unwrap(),
        Job::Share { cursor: true, .. }
    ));
    let line = r#"{"quality":{"width":2,"height":2,"fps":30,"effort":"light"}}"#;
    assert!(matches!(
        serde_json::from_str::<Control>(line).unwrap(),
        Control::Quality { cursor: true, .. }
    ));
}

/// The worker is another process: the sound chosen goes with its job,
/// and a job from before it did leaves the worker's own.
#[test]
fn the_sound_chosen_goes_to_the_worker() {
    let job = share_job(
        Source::TestPattern,
        PathBuf::from("frames"),
        StreamQuality::default(),
        false,
        None,
    );
    assert!(matches!(job, Job::Share { sound: Some(_), .. }));
    let line = r#"{"share":{"source":"screen","frames":"f","width":2,"height":2,"fps":30}}"#;
    assert!(matches!(
        serde_json::from_str::<Job>(line).unwrap(),
        Job::Share {
            sound: None,
            bitrate: None,
            ..
        }
    ));
    let muted = Control::Sound(SharedSound {
        on: false,
        app: Some("Spotify".into()),
    });
    let line = serde_json::to_string(&muted).unwrap();
    assert_eq!(serde_json::from_str::<Control>(&line).unwrap(), muted);
}

/// Hide My Eyes used to reach a worker only as it started: turned on while
/// a camera was shared, the eyes went on uncovered.
#[test]
fn hide_my_eyes_reaches_a_worker_going_on() {
    let mut changes = crate::hide_eyes::changes();
    changes.mark_unchanged();
    let (input, mut feed) = std::io::pipe().unwrap();
    // The job doesn't matter: its controls are read beside it. Off, as no
    // test turns it on: it's the whole process's.
    writeln!(feed, "none").unwrap();
    serve(Box::new(BufReader::new(input)), &mut |_| {});
    let eyes = Control::Eyes(crate::hide_eyes::Eyes {
        on: false,
        picture: None,
    });
    let line = serde_json::to_string(&eyes).unwrap();
    assert_eq!(serde_json::from_str::<Control>(&line).unwrap(), eyes);
    writeln!(feed, "{line}").unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !changes.has_changed().unwrap() {
        assert!(Instant::now() < deadline, "the worker didn't hear it");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Speakers chosen in the call reach a watching worker, the default
/// ones as well.
#[test]
fn the_speakers_chosen_go_to_the_worker() {
    for speakers in [Some("{0.0.0}.{1}".to_owned()), None] {
        let chosen = Control::Speakers(speakers);
        let line = serde_json::to_string(&chosen).unwrap();
        assert_eq!(serde_json::from_str::<Control>(&line).unwrap(), chosen);
    }
}

/// Who talks in the call is heard in BACKCORD's process alone: how far
/// the stream goes down is said to the worker.
#[test]
fn attenuation_goes_to_the_worker() {
    let (mut reader, writer) = std::io::pipe().unwrap();
    let mut worker = Worker {
        child: None,
        stdin: Some(Box::new(writer)),
        _media: None,
        _recorded: None,
        saving: Arc::default(),
    };
    worker.lower(80).unwrap();
    worker.lower(0).unwrap();
    drop(worker);
    let mut said = String::new();
    std::io::Read::read_to_string(&mut reader, &mut said).unwrap();
    let said: Vec<Control> = said
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    assert_eq!(said[..2], [Control::Lower(80), Control::Lower(0)]);
}

#[test]
fn only_a_change_that_needs_it_captures_again() {
    let screen = Source::Screen;
    let camera = Source::Camera("cam".into());
    let film = Source::File(PathBuf::from("film.mp4"));
    for source in [&screen, &camera, &film] {
        assert!(captured_again(source, true, false, false, true), "resized");
        assert!(!captured_again(source, false, false, false, false));
    }
    // Another frame rate: a camera alone films anew.
    assert!(captured_again(&camera, false, true, false, false));
    assert!(!captured_again(&screen, false, true, false, false));
    assert!(!captured_again(&film, false, true, false, false));
    // The pointer: only what has one, and not through the portal.
    assert!(captured_again(&screen, false, false, true, false));
    assert!(!captured_again(&screen, false, false, true, true));
    assert!(!captured_again(&film, false, false, true, false));
    assert!(!captured_again(&camera, false, false, true, false));
}

#[test]
fn a_shared_file_keeps_to_the_streams_frame_rate() {
    let start = Instant::now();
    let sent = |file: u64, fps: u32| {
        let mut next = None;
        (0..file * 2)
            .filter(|frame| {
                let at = start + Duration::from_millis(frame * 1000 / file);
                paced(&mut next, at, fps)
            })
            .count()
    };
    assert_eq!(sent(60, 30), 60, "two seconds at 30");
    assert_eq!(sent(60, 60), 120);
    assert_eq!(sent(25, 60), 50, "all of a slower file's");
    assert!((47..=50).contains(&sent(60, 24)));
}

#[test]
fn hiding_the_cursor_captures_what_is_shared_again() {
    let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
    let (controls, received) = channel::channel();
    let mut sink = Sink {
        veil: None,
        showing: Showing::default(),
        clips: crate::clips::Recorder::new(0),
        writer: Writer::open(&frames.path().unwrap()).unwrap(),
        controls: received,
        server: None,
        sound: false,
        video: None,
        fps: 30,
        effort: Effort::Light,
        hardware: false,
        decodes: false,
        started: Instant::now(),
        streaming: false,
        preview_due: None,
        thumbnail: None,
        lost: None,
        reopen: false,
        requested: None,
        previewed: None,
        window: None,
        media_only: false,
        blur: false,
        cursor: true,
        recapture: false,
        media: None,
        prepared: None,
        unsent: 0,
    };
    // The same quality again changes nothing.
    controls
        .send(quality_control(StreamQuality::default()))
        .unwrap();
    sink.check(&mut |_| {}).unwrap();
    assert!(!sink.recapture);
    controls
        .send(quality_control(StreamQuality {
            cursor: false,
            ..StreamQuality::default()
        }))
        .unwrap();
    sink.check(&mut |_| {}).unwrap();
    assert!(sink.recapture);
    assert!(!sink.cursor);
}

#[test]
fn the_blank_stream_keeps_one_frame_a_second() {
    let frames = Frames::create(BLANK_SIZE, BLANK_SIZE).unwrap();
    let (controls, received) = channel::channel();
    let mut sink = Sink {
        veil: None,
        showing: Showing::default(),
        clips: crate::clips::Recorder::new(0),
        writer: Writer::open(&frames.path().unwrap()).unwrap(),
        controls: received,
        server: None,
        sound: false,
        video: None,
        fps: 1,
        effort: Effort::Light,
        hardware: false,
        decodes: false,
        started: Instant::now(),
        streaming: false,
        preview_due: None,
        thumbnail: None,
        lost: None,
        reopen: false,
        requested: None,
        previewed: None,
        window: None,
        media_only: false,
        blur: false,
        cursor: true,
        recapture: false,
        media: None,
        prepared: None,
        unsent: 0,
    };
    controls
        .send(quality_control(StreamQuality {
            fps: 60,
            ..StreamQuality::default()
        }))
        .unwrap();
    sink.check_blank(&mut |_| {}).unwrap();
    assert_eq!(sink.fps, 1);
    assert!(!sink.reopen);
    assert_eq!(sink.requested, None);
}

#[test]
fn offers_the_gpus_codecs_first() {
    let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
    let (_controls, received) = channel::channel();
    let mut sink = Sink {
        veil: None,
        showing: Showing::default(),
        clips: crate::clips::Recorder::new(0),
        writer: Writer::open(&frames.path().unwrap()).unwrap(),
        controls: received,
        server: None,
        sound: false,
        video: None,
        fps: 30,
        effort: Effort::Light,
        decodes: false,
        hardware: true,
        started: Instant::now(),
        streaming: false,
        preview_due: None,
        thumbnail: None,
        lost: None,
        reopen: false,
        requested: None,
        previewed: None,
        window: None,
        media_only: false,
        blur: false,
        cursor: true,
        recapture: false,
        media: None,
        prepared: None,
        unsent: 0,
    };
    let (offers, encoder) = sink.offers(320, 180).unwrap();
    eprintln!("offering {offers:?}, encoding with {}", encoder.engine());
    assert_eq!(offers.last(), Some(&Codec::H264));
    let mut order = [Codec::Av1, Codec::H265, Codec::H264].iter();
    assert!(
        offers.iter().all(|codec| order.any(|next| next == codec)),
        "in order"
    );
    assert_eq!(encoder.codec(), offers[0]);
    sink.hardware = false;
    let (offers, encoder) = sink.offers(320, 180).unwrap();
    assert_eq!((offers, encoder.engine()), (vec![Codec::H264], "x264"));
}

#[test]
fn previews_what_it_sends_at_a_smaller_size() {
    let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
    let (_controls, received) = channel::channel();
    let mut sink = Sink {
        veil: None,
        showing: Showing::default(),
        clips: crate::clips::Recorder::new(0),
        writer: Writer::open(&frames.path().unwrap()).unwrap(),
        controls: received,
        server: None,
        sound: false,
        video: None,
        fps: 30,
        effort: Effort::Light,
        hardware: false,
        decodes: false,
        started: Instant::now(),
        streaming: false,
        preview_due: None,
        thumbnail: None,
        lost: None,
        reopen: false,
        requested: None,
        previewed: None,
        window: None,
        media_only: false,
        blur: false,
        cursor: true,
        recapture: false,
        media: None,
        prepared: None,
        unsent: 0,
    };
    // A 1080p picture, mid-grey: luma and chroma halfway.
    let mut picture = I420Buffer::new(SHARE_WIDTH, SHARE_HEIGHT);
    let (y, u, v) = picture.data_mut();
    y.fill(126);
    u.fill(128);
    v.fill(128);
    sink.frame(&mut picture, Instant::now()).unwrap();
    let (width, height, first) = frames
        .take(|width, height, pixels| (width, height, pixels[..4].to_vec()))
        .unwrap();
    assert_eq!((width, height), (PREVIEW_WIDTH, PREVIEW_HEIGHT));
    assert!(
        first[..3].iter().all(|&level| level.abs_diff(128) < 4),
        "{first:?}"
    );
    assert_eq!(first[3], 255);
    assert!(
        sink.prepared.is_none(),
        "going live waits for the first frame, which opens no encoder"
    );
    sink.frame(&mut picture, Instant::now()).unwrap();
    let (offers, encoder) = sink
        .prepared
        .take()
        .expect("opened while Discord names the server");
    assert_eq!(offers, [Codec::H264]);
    assert_eq!(encoder.size(), (SHARE_WIDTH, SHARE_HEIGHT));
}

#[test]
fn switches_to_the_last_source_asked_for() {
    let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
    let (controls, received) = channel::channel();
    let mut sink = Sink {
        veil: None,
        showing: Showing::default(),
        clips: crate::clips::Recorder::new(0),
        writer: Writer::open(&frames.path().unwrap()).unwrap(),
        controls: received,
        server: None,
        sound: false,
        video: None,
        fps: 30,
        effort: Effort::Light,
        hardware: false,
        decodes: false,
        started: Instant::now(),
        streaming: false,
        preview_due: None,
        thumbnail: None,
        lost: None,
        reopen: false,
        requested: None,
        previewed: None,
        window: None,
        media_only: false,
        blur: false,
        cursor: true,
        recapture: false,
        media: None,
        prepared: None,
        unsent: 0,
    };
    let mut report = |_| {};
    assert_eq!(sink.check(&mut report).unwrap(), None);
    controls.send(Control::Switch(Source::Display(1))).unwrap();
    controls.send(Control::Switch(Source::Window(2))).unwrap();
    assert_eq!(sink.check(&mut report).unwrap(), Some(Source::Window(2)));
    assert_eq!(sink.check(&mut report).unwrap(), None);
}

#[test]
fn a_video_file_shares_only_backcords_media_until_a_screen_follows() {
    let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
    let (_controls, received) = channel::channel();
    let mut sink = Sink {
        veil: None,
        showing: Showing::default(),
        clips: crate::clips::Recorder::new(0),
        writer: Writer::open(&frames.path().unwrap()).unwrap(),
        controls: received,
        server: None,
        sound: true,
        video: None,
        fps: 30,
        effort: Effort::Light,
        hardware: false,
        decodes: false,
        started: Instant::now(),
        streaming: false,
        preview_due: None,
        thumbnail: None,
        lost: None,
        reopen: false,
        requested: None,
        previewed: None,
        window: None,
        media_only: false,
        blur: false,
        cursor: true,
        recapture: false,
        media: None,
        prepared: None,
        unsent: 0,
    };
    sink.sound_of(&Source::File(PathBuf::from("/videos/trailer.mp4")));
    assert!(sink.media_only);
    sink.sound_of(&Source::Display(1));
    assert!(!sink.media_only, "a screen's applications are heard again");
    sink.sound_of(&Source::Window(2));
    assert_eq!((sink.window, sink.media_only), (Some(2), false));
    // BACKCORD's own window goes without the call, which whoever watches
    // from it would hear twice: with what its players play alone.
    assert_eq!(sink::heard_of(&Source::Window(2), |_| true), (None, true));
    assert_eq!(
        sink::heard_of(&Source::Window(2), |_| false),
        (Some(2), false)
    );
}

#[test]
fn previews_a_stream_once_its_picture_shows() {
    let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
    let (_controls, received) = channel::channel();
    let mut sink = Sink {
        veil: None,
        showing: Showing::default(),
        clips: crate::clips::Recorder::new(0),
        writer: Writer::open(&frames.path().unwrap()).unwrap(),
        controls: received,
        server: None,
        sound: false,
        video: None,
        fps: 30,
        effort: Effort::Light,
        hardware: false,
        decodes: false,
        started: Instant::now(),
        streaming: false,
        preview_due: Some(Instant::now()),
        thumbnail: None,
        lost: None,
        reopen: false,
        requested: None,
        previewed: None,
        window: None,
        media_only: false,
        blur: false,
        cursor: true,
        recapture: false,
        media: None,
        prepared: None,
        unsent: 0,
    };
    let mut picture = I420Buffer::new(SHARE_WIDTH, SHARE_HEIGHT);
    let (y, u, v) = picture.data_mut();
    y.fill(16);
    u.fill(128);
    v.fill(128);
    sink.frame(&mut picture, Instant::now()).unwrap();
    assert_eq!(sink.thumbnail, None, "not while the screen is black");
    picture.data_mut().0.fill(126);
    sink.frame(&mut picture, Instant::now()).unwrap();
    let thumbnail = sink.thumbnail.take().expect("a preview");
    let jpeg = thumbnail
        .strip_prefix("data:image/jpeg;base64,")
        .map(|data| {
            use base64::Engine;
            base64::engine::general_purpose::STANDARD
                .decode(data)
                .unwrap()
        })
        .unwrap();
    let shown = image::load_from_memory(&jpeg).unwrap();
    assert_eq!((shown.width(), shown.height()), (512, 288));
    sink.frame(&mut picture, Instant::now()).unwrap();
    assert_eq!(sink.thumbnail, None, "the next one comes minutes later");
}

/// Behind the game it shares, BACKCORD's own view of the stream isn't
/// drawn, but for Discord's preview of it, until the window takes one.
#[test]
fn a_shared_screens_view_rests_while_nobody_sees_it() {
    let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
    let (_controls, received) = channel::channel();
    let mut sink = Sink {
        veil: None,
        showing: Showing::default(),
        clips: crate::clips::Recorder::new(0),
        writer: Writer::open(&frames.path().unwrap()).unwrap(),
        controls: received,
        server: None,
        sound: false,
        video: None,
        fps: 60,
        effort: Effort::Light,
        hardware: false,
        decodes: false,
        started: Instant::now(),
        streaming: false,
        preview_due: None,
        thumbnail: None,
        lost: None,
        reopen: false,
        requested: None,
        previewed: None,
        window: None,
        media_only: false,
        blur: false,
        cursor: true,
        recapture: false,
        media: None,
        prepared: None,
        unsent: 0,
    };
    let mut picture = I420Buffer::new(PREVIEW_WIDTH, PREVIEW_HEIGHT);
    let (y, u, v) = picture.data_mut();
    y.fill(126);
    u.fill(128);
    v.fill(128);
    sink.frame(&mut picture, Instant::now()).unwrap();
    assert!(sink.previewed.take().is_some());
    sink.writer.unread_for(Duration::from_secs(5));
    sink.frame(&mut picture, Instant::now()).unwrap();
    assert!(sink.previewed.is_none(), "not drawn");
    sink.preview_due = Some(Instant::now());
    sink.frame(&mut picture, Instant::now()).unwrap();
    assert!(sink.thumbnail.is_some(), "Discord's preview still goes out");
    sink.previewed = None;
    sink.writer.unread_for(Duration::from_secs(5));
    assert!(frames.take(|_, _, _| ()).is_some());
    sink.frame(&mut picture, Instant::now()).unwrap();
    assert!(sink.previewed.is_some(), "drawn once it's seen again");
    // With nothing new to take, the last one taken meanwhile is.
    sink.previewed = None;
    sink.writer.unread_for(Duration::from_secs(5));
    assert!(sink.draw_again(&mut picture) && sink.previewed.is_none());
    assert!(frames.take(|_, _, _| ()).is_some());
    assert!(!sink.draw_again(&mut picture) && sink.previewed.is_some());
}

/// BACKCORD's own view of its stream is made at its tile's size, no larger,
/// and made again as the tile grows, though nothing moves in what's shared;
/// Discord's preview keeps its size whatever the tile's.
#[test]
fn a_shared_screens_view_is_made_at_its_tiles_size() {
    let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
    let (_controls, received) = channel::channel();
    let mut sink = Sink {
        veil: None,
        showing: Showing::default(),
        clips: crate::clips::Recorder::new(0),
        writer: Writer::open(&frames.path().unwrap()).unwrap(),
        controls: received,
        server: None,
        sound: false,
        video: None,
        fps: 30,
        effort: Effort::Light,
        hardware: false,
        decodes: false,
        started: Instant::now(),
        streaming: false,
        preview_due: None,
        thumbnail: None,
        lost: None,
        reopen: false,
        requested: None,
        previewed: None,
        window: None,
        media_only: false,
        blur: false,
        cursor: true,
        recapture: false,
        media: None,
        prepared: None,
        unsent: 0,
    };
    let size = || frames.take(|width, height, _| (width, height));
    let mut picture = I420Buffer::new(SHARE_WIDTH, SHARE_HEIGHT);
    let (y, u, v) = picture.data_mut();
    y.fill(126);
    u.fill(128);
    v.fill(128);
    frames.show_at(Some((320, 180)), true);
    sink.preview_due = Some(Instant::now());
    sink.frame(&mut picture, Instant::now()).unwrap();
    assert_eq!(size(), Some((320, 180)));
    let sent = sink.thumbnail.take().expect("Discord's preview");
    let whole = thumbnail(&mut picture, Colours::of_stream(SHARE_HEIGHT)).unwrap();
    assert_eq!(sent, whole, "made of the whole picture, not the tile's");
    // Kept while the tile may grow, and drawn again only once it does.
    assert!(sink.keeps(&picture));
    std::thread::sleep(PREVIEW_EVERY);
    assert!(sink.draw_again(&mut picture));
    assert!(size().is_none(), "the same tile");
    frames.show_at(Some((640, 360)), true);
    assert!(sink.draw_again(&mut picture));
    assert_eq!(size(), Some((640, 360)));
    // As large as it can be, on a larger tile: no need of it any more.
    frames.show_at(Some((2560, 1440)), true);
    std::thread::sleep(PREVIEW_EVERY);
    assert!(!sink.draw_again(&mut picture));
    assert_eq!(size(), Some((PREVIEW_WIDTH, PREVIEW_HEIGHT)));
}

#[test]
fn a_clock_started_over_at_a_picture_not_made_is_the_nexts() {
    assert_eq!(filmed_after(None, Some((9, false))), Some((9, false)));
    let started_over = Some(Some((3, true)));
    assert_eq!(
        filmed_after(started_over, Some((9, false))),
        Some((9, true))
    );
    assert_eq!(filmed_after(started_over, None), None);
    assert_eq!(
        filmed_after(Some(Some((3, false))), Some((9, false))),
        Some((9, false))
    );
}

#[test]
fn serves_a_test_pattern_until_stopped() {
    let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
    let job = Job::Share {
        source: Source::TestPattern,
        frames: frames.path().unwrap(),
        width: PREVIEW_WIDTH,
        height: PREVIEW_HEIGHT,
        fps: 60,
        effort: Effort::Light,
        hardware: false,
        cursor: true,
        media: None,
        clips: 0,
        sound: None,
        bitrate: None,
        decodes: false,
    };
    let (input, mut feed) = std::io::pipe().unwrap();
    writeln!(feed, "{}", serde_json::to_string(&job).unwrap()).unwrap();
    let (sender, reports) = std::sync::mpsc::channel();
    let serving = std::thread::spawn(move || {
        serve(Box::new(BufReader::new(input)), &mut |report| {
            sender.send(report).unwrap();
        });
    });
    assert_eq!(reports.recv().unwrap(), Report::Ready);
    assert_eq!(
        reports.recv().unwrap(),
        Report::Sharing {
            width: 640,
            height: 360
        }
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    let size = loop {
        if let Some(size) = frames.take(|width, height, pixels| (width, height, pixels.len())) {
            break size;
        }
        assert!(Instant::now() < deadline, "no frame arrived");
        std::thread::sleep(Duration::from_millis(5));
    };
    assert_eq!(size, (640, 360, 640 * 360 * 4));
    writeln!(feed, "stop").unwrap();
    serving.join().unwrap();
    assert_eq!(reports.recv().unwrap(), Report::Ended { error: None });
}

#[test]
fn shares_a_camera_until_stopped() {
    // SAFETY: tests that read this variable all set it the same way.
    unsafe { std::env::set_var("BACKCORD_CAMERA_TEST_PATTERN", "1") };
    let listed = shareable();
    let camera = listed
        .iter()
        .find(|listed| listed.title == "Test pattern")
        .expect("the test pattern camera is listed");
    let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
    let job = Job::Share {
        source: camera.source.clone(),
        frames: frames.path().unwrap(),
        width: PREVIEW_WIDTH,
        height: PREVIEW_HEIGHT,
        fps: 30,
        effort: Effort::Light,
        hardware: false,
        cursor: true,
        media: None,
        clips: 0,
        sound: None,
        bitrate: None,
        decodes: false,
    };
    let (input, mut feed) = std::io::pipe().unwrap();
    writeln!(feed, "{}", serde_json::to_string(&job).unwrap()).unwrap();
    let (sender, reports) = std::sync::mpsc::channel();
    let serving = std::thread::spawn(move || {
        serve(Box::new(BufReader::new(input)), &mut |report| {
            sender.send(report).unwrap();
        });
    });
    assert_eq!(reports.recv().unwrap(), Report::Ready);
    assert_eq!(
        reports.recv_timeout(Duration::from_secs(5)).unwrap(),
        Report::Sharing {
            width: 640,
            height: 360
        }
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    let size = loop {
        if let Some(size) = frames.take(|width, height, pixels| (width, height, pixels.len())) {
            break size;
        }
        assert!(Instant::now() < deadline, "no frame arrived");
        std::thread::sleep(Duration::from_millis(5));
    };
    assert_eq!(size, (640, 360, 640 * 360 * 4));
    writeln!(feed, "stop").unwrap();
    serving.join().unwrap();
    assert_eq!(reports.recv().unwrap(), Report::Ended { error: None });
}

/// A video file of a picture for each of `colours`, 64 by 36, each
/// shown for as many milliseconds as given with it.
fn film(folder: &std::path::Path, colours: &[([u8; 3], u32)]) -> PathBuf {
    let mut gif = Vec::new();
    {
        let mut encoder = image::codecs::gif::GifEncoder::new(&mut gif);
        for &([red, green, blue], shows) in colours {
            encoder
                .encode_frame(image::Frame::from_parts(
                    image::RgbaImage::from_pixel(64, 36, image::Rgba([red, green, blue, 255])),
                    0,
                    0,
                    image::Delay::from_numer_denom_ms(shows, 1),
                ))
                .unwrap();
        }
    }
    let picture = crate::chat::decode_picture(&gif, 64, 36).unwrap();
    let path = folder.join("film.webm");
    std::fs::write(&path, crate::clip::thumbnail(&picture).unwrap()).unwrap();
    path
}

/// The job sharing the video file at `path`, shown at `frames`.
fn film_job(path: PathBuf, frames: &Frames, fps: u32) -> Job {
    Job::Share {
        source: Source::File(path),
        frames: frames.path().unwrap(),
        width: PREVIEW_WIDTH,
        height: PREVIEW_HEIGHT,
        fps,
        effort: Effort::Light,
        hardware: false,
        cursor: true,
        media: None,
        clips: 0,
        sound: None,
        bitrate: None,
        decodes: false,
    }
}

#[test]
fn a_shared_file_goes_on_where_it_was_at_another_size() {
    let folder = tempfile::tempdir().unwrap();
    // Red for half a second, then blue for three.
    let mut colours = vec![([200, 20, 20], 500)];
    colours.extend((0..15).map(|step| ([20, 20, 150 + step * 5], 200)));
    let path = film(folder.path(), &colours);
    let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
    let job = film_job(path, &frames, 30);
    let (input, mut feed) = std::io::pipe().unwrap();
    writeln!(feed, "{}", serde_json::to_string(&job).unwrap()).unwrap();
    let serving = std::thread::spawn(move || {
        serve(Box::new(BufReader::new(input)), &mut |_| {});
    });
    // The next picture this wide: whether it's blue.
    let blue = |wide: u32| {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let seen = frames.take(|width, height, pixels| {
                let middle = ((height / 2 * width + width / 2) * 4) as usize;
                (width, pixels[middle + 2] > pixels[middle])
            });
            if let Some((width, blue)) = seen
                && width == wide
            {
                break blue;
            }
            assert!(Instant::now() < deadline, "no picture {wide} wide");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    assert!(!blue(64), "red at its start");
    while !blue(64) {}
    let smaller = Control::Quality {
        width: 32,
        height: 18,
        fps: 30,
        effort: Effort::Light,
        cursor: true,
    };
    writeln!(feed, "{}", serde_json::to_string(&smaller).unwrap()).unwrap();
    let went_on = blue(32);
    writeln!(feed, "stop").unwrap();
    serving.join().unwrap();
    assert!(went_on, "it started over");
}

#[test]
fn a_shared_file_shorter_than_a_frame_plays_on() {
    let folder = tempfile::tempdir().unwrap();
    // Over long before the next picture may go, at two a second.
    let path = film(folder.path(), &[([200, 20, 20], 50), ([20, 20, 200], 50)]);
    let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
    let job = film_job(path, &frames, 2);
    let (input, mut feed) = std::io::pipe().unwrap();
    writeln!(feed, "{}", serde_json::to_string(&job).unwrap()).unwrap();
    let (sender, reports) = std::sync::mpsc::channel();
    let serving = std::thread::spawn(move || {
        serve(Box::new(BufReader::new(input)), &mut |report| {
            let _ = sender.send(report);
        });
    });
    let wait = Duration::from_secs(10);
    assert_eq!(reports.recv_timeout(wait).unwrap(), Report::Ready);
    assert_eq!(
        reports.recv_timeout(wait).unwrap(),
        Report::Sharing {
            width: 64,
            height: 36
        }
    );
    // Several times through, and the stream still goes on.
    let ended = reports.recv_timeout(Duration::from_secs(3));
    assert!(ended.is_err(), "{ended:?}");
    writeln!(feed, "stop").unwrap();
    serving.join().unwrap();
    assert_eq!(reports.recv().unwrap(), Report::Ended { error: None });
}

/// The portal picks where libwebrtc captures through it: in a Wayland
/// session, and not on X11, as on XFCE, nor where no Wayland display is
/// named, where libwebrtc captures through X11.
#[test]
fn the_portal_picks_only_in_a_wayland_session() {
    assert!(wayland_session(Some("wayland"), true));
    assert!(!wayland_session(Some("x11"), false));
    assert!(!wayland_session(Some("x11"), true));
    assert!(!wayland_session(Some("tty"), false));
    assert!(!wayland_session(None, true));
    assert!(!wayland_session(Some("wayland"), false));
}

#[test]
fn a_screen_picture_survives_its_report_line() {
    let report = Report::Screen {
        id: 7,
        window: false,
        width: 2,
        height: 1,
        rgba: vec![255, 0, 0, 255, 0, 0, 255, 255],
    };
    let line = serde_json::to_string(&report).unwrap();
    assert!(line.contains(r#""rgba":"/wAA/wAA//8=""#), "{line}");
    assert_eq!(serde_json::from_str::<Report>(&line).unwrap(), report);
}

/// Takes a picture of each listed screen, as the share menu shows them.
/// On Linux, X11 lists them: a private X server, as from `env -u
/// WAYLAND_DISPLAY XDG_SESSION_TYPE=x11 xvfb-run`, with a window as the
/// next test says.
#[test]
#[ignore = "needs a desktop where BACKCORD lists what to share"]
fn glances_at_the_listed_screens() {
    let screens: Vec<u64> = shareable()
        .into_iter()
        .filter_map(|listed| match listed.source {
            Source::Display(id) => Some(id),
            _ => None,
        })
        .collect();
    assert!(!screens.is_empty(), "no screen");
    let job = Job::Glance {
        screens: screens.clone(),
        windows: vec![],
        width: 320,
        height: 180,
        live: false,
    };
    let (input, mut feed) = std::io::pipe().unwrap();
    writeln!(feed, "{}", serde_json::to_string(&job).unwrap()).unwrap();
    let mut reports = vec![];
    serve(Box::new(BufReader::new(input)), &mut |report| {
        reports.push(report);
    });
    let pictured: Vec<u64> = reports
        .iter()
        .filter_map(|report| match report {
            Report::Screen {
                id,
                width,
                height,
                rgba,
                ..
            } => {
                eprintln!("screen {id}: {width}x{height}");
                assert!(*width <= 320 && *height <= 180);
                assert_eq!(rgba.len(), (width * height * 4) as usize);
                Some(*id)
            }
            _ => None,
        })
        .collect();
    assert_eq!(pictured, screens);
    assert_eq!(reports.last(), Some(&Report::Ended { error: None }));
}

/// Lists what there is to share, shares the first screen and the first
/// window for a moment each, then switches from the screen to the window.
/// Under Xvfb, as above, it needs a window with a title, and the
/// `WM_STATE` and `_NET_WM_WINDOW_TYPE` a window manager would give it:
/// without them libwebrtc's X11 capturer lists no window, or asks for a
/// property X doesn't know and Xlib ends the process.
#[test]
#[ignore = "needs a desktop where BACKCORD lists what to share"]
fn shares_a_listed_screen_and_window() {
    let listed = shareable();
    eprintln!("{listed:#?}");
    let first = |window: bool| {
        listed
            .iter()
            .find(|listed| matches!(listed.source, Source::Window(_)) == window)
            .map(|listed| listed.source.clone())
    };
    let sources = [
        first(false).expect("no screen"),
        first(true).expect("no window"),
    ];
    for source in sources.clone() {
        let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
        let job = Job::Share {
            source: source.clone(),
            frames: frames.path().unwrap(),
            width: PREVIEW_WIDTH,
            height: PREVIEW_HEIGHT,
            fps: 30,
            effort: Effort::Light,
            hardware: false,
            cursor: true,
            media: None,
            clips: 0,
            sound: None,
            bitrate: None,
            decodes: false,
        };
        let (input, mut feed) = std::io::pipe().unwrap();
        writeln!(feed, "{}", serde_json::to_string(&job).unwrap()).unwrap();
        let (sender, reports) = std::sync::mpsc::channel();
        let serving = std::thread::spawn(move || {
            serve(Box::new(BufReader::new(input)), &mut |report| {
                sender.send(report).unwrap();
            });
        });
        assert_eq!(reports.recv().unwrap(), Report::Ready);
        let sharing = reports.recv_timeout(Duration::from_secs(10)).unwrap();
        eprintln!("{source:?}: {sharing:?}");
        assert!(matches!(sharing, Report::Sharing { .. }), "{sharing:?}");
        // How much of the last picture isn't black, a second and a half
        // in: what's shared may still be drawing at first.
        let deadline = Instant::now() + Duration::from_millis(1500);
        let mut last = None;
        while Instant::now() < deadline {
            let taken = frames.take(|width, height, pixels| {
                let lit = pixels.chunks_exact(4).filter(|pixel| pixel[..3] != [0; 3]);
                (
                    width,
                    height,
                    lit.count() as f32 / (pixels.len() / 4).max(1) as f32,
                )
            });
            last = taken.or(last);
            std::thread::sleep(Duration::from_millis(5));
        }
        let (width, height, lit) = last.expect("no frame arrived");
        eprintln!(
            "{source:?}: {width}x{height}, {:.0}% of it isn't black",
            lit * 100.0
        );
        writeln!(feed, "stop").unwrap();
        serving.join().unwrap();
        // The size may change as capture settles.
        let ended = reports
            .iter()
            .find(|report| !matches!(report, Report::Sharing { .. }));
        assert_eq!(ended, Some(Report::Ended { error: None }));
    }
    // Switching to the window while the screen is shared.
    let [screen, window] = sources;
    let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
    let job = Job::Share {
        source: screen,
        frames: frames.path().unwrap(),
        width: PREVIEW_WIDTH,
        height: PREVIEW_HEIGHT,
        fps: 30,
        effort: Effort::Light,
        hardware: false,
        cursor: true,
        media: None,
        clips: 0,
        sound: None,
        bitrate: None,
        decodes: false,
    };
    let (input, mut feed) = std::io::pipe().unwrap();
    writeln!(feed, "{}", serde_json::to_string(&job).unwrap()).unwrap();
    let (sender, reports) = std::sync::mpsc::channel();
    let serving = std::thread::spawn(move || {
        serve(Box::new(BufReader::new(input)), &mut |report| {
            sender.send(report).unwrap();
        });
    });
    assert_eq!(reports.recv().unwrap(), Report::Ready);
    let shared = reports.recv_timeout(Duration::from_secs(10)).unwrap();
    let switch = Control::Switch(window.clone());
    writeln!(feed, "{}", serde_json::to_string(&switch).unwrap()).unwrap();
    // The screen's size may still settle first.
    let switched = loop {
        let report = reports.recv_timeout(Duration::from_secs(10)).unwrap();
        if report != shared {
            break report;
        }
    };
    eprintln!("{shared:?}, then {window:?}: {switched:?}");
    assert!(matches!(switched, Report::Sharing { .. }), "{switched:?}");
    assert_ne!(switched, shared);
    writeln!(feed, "stop").unwrap();
    serving.join().unwrap();
    // A window closed since it was listed.
    let frames = Frames::create(16, 16).unwrap();
    let gone = Job::Share {
        source: Source::Window(u64::MAX),
        frames: frames.path().unwrap(),
        width: 16,
        height: 16,
        fps: 1,
        effort: Effort::Light,
        hardware: false,
        cursor: true,
        media: None,
        clips: 0,
        sound: None,
        bitrate: None,
        decodes: false,
    };
    let mut reports = Vec::new();
    let input = format!("{}\n", serde_json::to_string(&gone).unwrap());
    serve(Box::new(std::io::Cursor::new(input)), &mut |report| {
        reports.push(report);
    });
    assert_eq!(
        reports,
        [
            Report::Ready,
            Report::Ended {
                error: Some("That screen or window is gone.".into())
            }
        ]
    );
}

/// BACKCORD's own window can be picked, and the worker, a process of its own,
/// has its picture where BACKCORD_STREAM_WORKER names BACKCORD's program.
#[cfg(windows)]
#[test]
fn backcords_own_windows_can_be_shared() {
    use windows::{
        Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DispatchMessageW, GetMessageW, MSG, WINDOW_EX_STYLE, WS_EX_TOOLWINDOW,
            WS_OVERLAPPEDWINDOW, WS_VISIBLE,
        },
        core::w,
    };
    let (sender, made) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let make = |style: WINDOW_EX_STYLE, title| {
            // SAFETY: a system class, and titles that last.
            unsafe {
                CreateWindowExW(
                    style,
                    w!("STATIC"),
                    title,
                    WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                    0,
                    0,
                    320,
                    200,
                    None,
                    None,
                    None,
                    None,
                )
            }
            .expect("a window")
        };
        let window = make(WINDOW_EX_STYLE(0), w!("BACKCORD to share"));
        make(WS_EX_TOOLWINDOW, w!("BACKCORD tool"));
        sender.send(window.0 as u64).unwrap();
        let mut message = MSG::default();
        // SAFETY: this thread's own messages.
        unsafe {
            while GetMessageW(&mut message, None, 0, 0).as_bool() {
                DispatchMessageW(&message);
            }
        }
    });
    let window = made.recv().unwrap();
    let listed = screens_and_windows();
    let ours: Vec<_> = listed
        .iter()
        .filter(|listed| listed.title.starts_with("BACKCORD t"))
        .collect();
    assert_eq!(ours.len(), 1, "{ours:?}");
    assert_eq!(ours[0].source, Source::Window(window));
    assert!(crate::audio_io::own_window(window));
    if std::env::var_os("BACKCORD_STREAM_WORKER").is_none() {
        return;
    }
    let (_worker, mut reports) = Worker::glance(vec![], vec![window], 320, 200).unwrap();
    let picture = loop {
        match reports.blocking_recv().expect("a report") {
            Report::Screen { id, rgba, .. } if id == window => break rgba,
            Report::Ended { error } => panic!("no picture: {error:?}"),
            _ => {}
        }
    };
    assert!(picture.chunks(4).any(|pixel| pixel[0] > 100), "it's black");
}
