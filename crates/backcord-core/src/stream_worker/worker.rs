//! The worker process as BACKCORD holds it: started, spoken to, kept spare
//! and ended.

use super::*;

/// What tells a sharing worker to go on at `quality`.
pub(super) fn quality_control(quality: StreamQuality) -> Control {
    let (width, height) = bounds(quality.resolution);
    Control::Quality {
        width,
        height,
        fps: quality.fps.clamp(1, 60),
        effort: effort(quality),
        cursor: quality.cursor,
    }
}

/// BACKCORD's handle on a running worker. Dropping it stops the worker.
pub struct Worker {
    /// Shared with the thread reading its reports, which waits on it when
    /// it ends without saying so; none when the job runs in this process.
    pub(super) child: Option<Arc<Mutex<Child>>>,
    /// Where its controls go: the worker's input, or the pipe the job in
    /// this process reads.
    pub(super) stdin: Option<Box<dyn Write + Send>>,
    /// A share's lanes for BACKCORD's own media, kept while it shares.
    pub(super) _media: Option<stream_media::Published>,
    /// A shared or watched stream's, so this process keeps the account's
    /// voice for its clips.
    pub(super) _recorded: Option<crate::clips::Recorded>,
    /// The clips asked for that it hasn't yet said were saved, or weren't.
    pub(super) saving: Arc<AtomicUsize>,
}

#[cfg(test)]
thread_local! {
    /// The reports of the next share this thread starts, which then has no
    /// process: a test plays its worker.
    static PLAYED: std::cell::RefCell<Option<mpsc::UnboundedReceiver<Report>>> =
        const { std::cell::RefCell::new(None) };
}

/// Plays the worker of the next share this thread starts: what's sent here
/// is what it reports.
#[cfg(test)]
pub(crate) fn play_share() -> mpsc::UnboundedSender<Report> {
    let (reports, received) = mpsc::unbounded_channel();
    PLAYED.set(Some(received));
    reports
}

impl Worker {
    /// Starts sharing `source`, with frames for the UI in a new [`Frames`].
    pub fn share(
        source: Source,
        quality: StreamQuality,
    ) -> Result<(Self, Frames, mpsc::UnboundedReceiver<Report>)> {
        #[cfg(test)]
        if let Some(reports) = PLAYED.take() {
            let worker = Self {
                child: None,
                stdin: Some(Box::new(std::io::sink())),
                _media: None,
                _recorded: None,
                saving: Arc::default(),
            };
            let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT)?;
            return Ok((worker, frames, reports));
        }
        let source = picked(source);
        let blank = source == Source::Blank;
        let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT)?;
        // Without them the stream shares other applications' sound alone.
        // A blank stream shares no sound, and its few pixels need no GPU.
        let media = (!blank)
            .then(|| {
                stream_media::Published::create()
                    .inspect_err(|error| {
                        tracing::warn!(
                            error = format!("{error:#}"),
                            "sharing without BACKCORD's own media"
                        );
                    })
                    .ok()
            })
            .flatten();
        let job = share_job(
            source,
            frames.path().context("the video frames file has no name")?,
            quality,
            HARDWARE.load(Ordering::Relaxed) && !blank,
            media.as_ref().map(stream_media::Published::path),
        );
        let (mut worker, reports) = Self::start(&job)?;
        worker._media = media;
        worker._recorded = Some(crate::clips::Recorded::new());
        Ok((worker, frames, reports))
    }

    /// Starts taking pictures of `screens` for the share menu, each fitting
    /// `width` by `height`. They come as [`Report::Screen`]s, new ones as
    /// they change until it's dropped; where the system frames what's
    /// captured, once each, then [`Report::Ended`].
    pub fn glance(
        screens: Vec<u64>,
        windows: Vec<u64>,
        width: u32,
        height: u32,
    ) -> Result<(Self, mpsc::UnboundedReceiver<Report>)> {
        Self::start(&Job::Glance {
            screens,
            windows,
            width,
            height,
            live: !capture_is_framed(),
        })
    }

    /// Tries the encoder at `quality` for a moment, as if sharing `source`,
    /// with a test picture that's sent nowhere: a [`Report::Rehearsed`] says
    /// how fast it went, then [`Report::Ended`]. Dropping it stops it.
    pub fn rehearse(
        source: Source,
        quality: StreamQuality,
    ) -> Result<(Self, mpsc::UnboundedReceiver<Report>)> {
        let (width, height) = bounds(quality.resolution);
        Self::start(&Job::Rehearse {
            source,
            width,
            height,
            fps: quality.fps,
            effort: effort(quality),
            hardware: HARDWARE.load(Ordering::Relaxed),
            bitrate: stream_connection::stream_bitrate(),
        })
    }

    /// Shares at `quality` from now on, the stream going on: frames fit
    /// its resolution, come at its rate, and the encoder works as hard.
    pub fn quality(&mut self, quality: StreamQuality) -> Result<()> {
        self.control(&quality_control(quality))
    }

    /// Starts watching the stream at `server`, with pictures for the UI in a
    /// new [`Frames`].
    pub fn watch(
        server: &StreamServer,
        speakers: Option<String>,
        volume: f32,
    ) -> Result<(Self, Frames, mpsc::UnboundedReceiver<Report>)> {
        let frames = Frames::create(STREAM_WIDTH, STREAM_HEIGHT)?;
        let job = Job::Watch {
            server: server.with_key(),
            frames: frames.path().context("the video frames file has no name")?,
            width: STREAM_WIDTH,
            height: STREAM_HEIGHT,
            speakers,
            volume,
            clips: crate::clips::length(),
            hardware: hardware_decoding(),
        };
        let (mut worker, reports) = Self::start(&job)?;
        worker._recorded = Some(crate::clips::Recorded::new());
        Ok((worker, frames, reports))
    }

    /// Starts playing the video file at `file`, which may still be
    /// downloading, with pictures that fit `width` by `height` for the UI in
    /// a new [`Frames`].
    pub fn play(
        file: PathBuf,
        size: Option<u64>,
        (width, height): (u32, u32),
        speakers: Option<String>,
        volume: f32,
    ) -> Result<(Self, Frames, mpsc::UnboundedReceiver<Report>)> {
        let frames = Frames::create(WATCH_WIDTH, WATCH_HEIGHT)?;
        let job = Job::Play {
            file,
            size,
            frames: frames.path().context("the video frames file has no name")?,
            width: width.min(WATCH_WIDTH),
            height: height.min(WATCH_HEIGHT),
            speakers,
            volume,
            media: stream_media::place(),
            hardware: hardware_decoding(),
        };
        let (worker, reports) = Self::start(&job)?;
        Ok((worker, frames, reports))
    }

    /// Checks the graphics card's decoding in a worker, waiting for its word:
    /// whether it passed. Never in this process, which a driver could take
    /// down.
    #[cfg(windows)]
    pub(crate) fn prove() -> Result<bool> {
        let (worker, mut reports) = Self::spawn(&Job::Prove)?;
        let until = Instant::now() + PROOF_WAIT;
        let failed = loop {
            match reports.try_recv() {
                Ok(Report::Ended { error }) => break error,
                Ok(_) => {}
                Err(mpsc::error::TryRecvError::Empty) if Instant::now() < until => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                Err(_) => break Some("it took too long".into()),
            }
        };
        drop(worker);
        if let Some(error) = &failed {
            tracing::info!(error, "videos decode on the processor");
        }
        Ok(failed.is_none())
    }

    /// Starts a worker for a video about to play, or a stream Discord is being
    /// asked for, so it starts at once. It blocks while the process starts:
    /// call it off the UI's thread and the call's.
    pub fn warm() {
        let network = backcord_discord::net::for_worker();
        let Some(since) = SPARE.warm(network.clone(), || {
            worker_command(network.as_deref())?
                .spawn()
                .context("could not start the stream worker")
        }) else {
            return;
        };
        let _ = std::thread::Builder::new()
            .name("backcord-stream-spare".into())
            .spawn(move || {
                std::thread::sleep(SPARE_LIFE);
                SPARE.expire(since);
            });
    }

    /// Tells a playing video worker what to do.
    pub fn tell(&mut self, control: &Control) -> Result<()> {
        self.control(control)
    }

    /// Tells a watching worker whether to play the stream's sound.
    /// Sends the shared frames blurred whole, or sharp again.
    pub fn blur(&mut self, on: bool) -> Result<()> {
        self.control(&Control::Blur(on))
    }

    /// Pauses the stream on a still picture, or goes on.
    pub fn hold(&mut self, still: Option<Still>) -> Result<()> {
        self.control(&Control::Hold(still))
    }

    /// Changes the shared whiteboard.
    pub fn board(&mut self, edit: crate::ink::Edit) -> Result<()> {
        self.control(&Control::Board(edit))
    }

    /// Has viewers see a part of what's shared, or the whole.
    pub fn view(&mut self, view: Option<View>) -> Result<()> {
        self.control(&Control::View(view))
    }

    /// Has these areas of what's shared go out smeared, and no other.
    pub fn areas(&mut self, areas: Vec<Area>) -> Result<()> {
        self.control(&Control::Areas(areas))
    }

    /// Shows this account's camera, whose pictures come through the frames at
    /// this path, over what's shared, or no more.
    pub fn camera(&mut self, camera: Option<(PathBuf, Inset)>) -> Result<()> {
        self.control(&Control::Camera(camera))
    }

    /// Tells a sharing worker what's drawn over what's shared.
    pub fn ink(&mut self, ink: Ink) -> Result<()> {
        self.control(&Control::Ink(ink))
    }

    /// Tells a sharing worker the sound chosen now. One in this process
    /// reads the choice itself.
    pub fn sound(&mut self) -> Result<()> {
        if self.child.is_none() {
            return Ok(());
        }
        self.control(&Control::Sound(SharedSound::chosen()))
    }

    /// Tells a sharing worker Hide My Eyes' switch and picture. One in this
    /// process reads them itself.
    pub fn eyes(&mut self, eyes: &crate::hide_eyes::Eyes) -> Result<()> {
        if self.child.is_none() {
            return Ok(());
        }
        self.control(&Control::Eyes(eyes.clone()))
    }

    /// Whether a clip asked for is still being saved.
    pub fn saving(&self) -> bool {
        self.saving.load(Ordering::Relaxed) > 0
    }

    /// Shows the watched stream within `limit` from now on.
    pub fn limit(&mut self, limit: crate::voice::ReceiveLimit) -> Result<()> {
        self.control(&Control::Limit {
            height: limit.height,
            fps: limit.fps,
        })
    }

    /// Tells a watching worker how loud to play the stream's sound.
    pub fn volume(&mut self, volume: f32) -> Result<()> {
        self.control(&Control::Volume(volume))
    }

    /// Tells a watching worker which speakers to play the stream's sound on.
    pub fn speakers(&mut self, speakers: Option<String>) -> Result<()> {
        self.control(&Control::Speakers(speakers))
    }

    /// Tells a watching worker how many percent quieter the stream plays
    /// while people talk, 0 once they don't.
    pub fn lower(&mut self, by: u8) -> Result<()> {
        self.control(&Control::Lower(by))
    }

    /// Has a watching worker keep the picture it shows, its sound going on,
    /// or show the stream live again.
    pub fn freeze(&mut self, on: bool) -> Result<()> {
        self.control(&Control::Freeze(on))
    }

    /// Hands the worker the server Discord started the stream on.
    pub fn send(&mut self, server: &StreamServer) -> Result<()> {
        self.control(&Control::Send(server.with_key()))
    }

    /// Keeps `seconds` of the stream for a clip from now on, 0 for none.
    pub fn clip_length(&mut self, seconds: u32) -> Result<()> {
        self.control(&Control::ClipLength(seconds))
    }

    /// Saves the seconds kept as a clip at `path`; a
    /// [`Report::Clipped`] says how it went.
    pub fn clip(&mut self, path: PathBuf) -> Result<()> {
        // A screenshot has neither.
        if path.extension().is_none_or(|extension| extension != "png") {
            self.control(&Control::ClipWith {
                quality: crate::clips::quality(),
                voice: crate::clips::recent_voice(),
            })?;
        }
        self.saving.fetch_add(1, Ordering::Relaxed);
        self.control(&Control::Clip(path)).inspect_err(|_| {
            self.saving.fetch_sub(1, Ordering::Relaxed);
        })
    }

    /// Tells a sharing worker to share `source` in place of what it shares.
    pub fn switch(&mut self, source: Source) -> Result<()> {
        self.control(&Control::Switch(picked(source)))
    }

    fn control(&mut self, control: &Control) -> Result<()> {
        let line = serde_json::to_string(control)?;
        let stdin = self
            .stdin
            .as_mut()
            .context("the stream worker has stopped")?;
        writeln!(stdin, "{line}").context("could not reach the stream worker")?;
        Ok(())
    }

    pub(super) fn start(job: &Job) -> Result<(Self, mpsc::UnboundedReceiver<Report>)> {
        match Self::spawn(job) {
            Ok(started) => Ok(started),
            // BACKCORD's file can't be started again (moved, renamed, taken
            // by an antivirus, run from where Windows can't start it):
            // the job runs in this process instead of failing.
            Err(error) => {
                tracing::warn!(
                    error = format!("{error:#}"),
                    "the stream worker didn't start; streaming in BACKCORD itself"
                );
                Self::inside(job)
            }
        }
    }

    /// Runs `job` on a thread of this process, its controls through a
    /// pipe, as the worker process would.
    pub(super) fn inside(job: &Job) -> Result<(Self, mpsc::UnboundedReceiver<Report>)> {
        let (reader, mut writer) = std::io::pipe().context("could not start streaming")?;
        let line = serde_json::to_string(job)?;
        writeln!(writer, "{line}").context("could not start streaming")?;
        if crate::picture::wakes_for_frames() {
            crate::frames::tell_each_frame(crate::picture::frame_made);
        }
        let (reports, receiver) = mpsc::unbounded_channel();
        let unexpected = job.unexpected();
        let dispatch = tracing::dispatcher::get_default(Clone::clone);
        let saving = Arc::new(AtomicUsize::new(0));
        let saved = saving.clone();
        std::thread::Builder::new()
            .name("backcord-stream-inside".into())
            .spawn(move || {
                let _logging = tracing::dispatcher::set_default(&dispatch);
                let mut ended = false;
                serve(Box::new(BufReader::new(reader)), &mut |report| {
                    ended |= matches!(report, Report::Ended { .. });
                    let clipped = matches!(report, Report::Clipped { .. });
                    let _ = reports.send(report);
                    if clipped {
                        saved.fetch_sub(1, Ordering::Relaxed);
                    }
                });
                if !ended {
                    let _ = reports.send(Report::Ended {
                        error: Some(unexpected.into()),
                    });
                }
            })
            .context("could not start streaming")?;
        Ok((
            Self {
                child: None,
                stdin: Some(Box::new(writer)),
                _media: None,
                _recorded: None,
                saving,
            },
            receiver,
        ))
    }

    fn spawn(job: &Job) -> Result<(Self, mpsc::UnboundedReceiver<Report>)> {
        let network = backcord_discord::net::for_worker();
        // A video takes the worker started for it while the pointer was on
        // it, and a watched stream the one started at the click, if it was
        // told to connect as one started now would be; a video connects to
        // nothing. A share starts its own, with the window's settings.
        let spare = match job {
            Job::Play { .. } => SPARE.take(|_| true),
            Job::Watch { .. } => SPARE.take(|told| told == network.as_deref()),
            _ => None,
        };
        let mut child = match spare {
            Some(child) => child,
            None => {
                let mut command = worker_command(network.as_deref())?;
                // The camera's settings, Share to a Browser and Hide My Eyes,
                // as the window has them.
                if matches!(job, Job::Share { .. }) {
                    command.envs(crate::camera::for_worker());
                    if let Some(config) = crate::browser_share::for_worker() {
                        command.env(crate::browser_share::ENV, config);
                    }
                    if crate::hide_eyes::on() {
                        command.env(crate::hide_eyes::ENV, "1");
                        if let Some(path) = crate::hide_eyes::picture_path() {
                            command.env(crate::hide_eyes::PICTURE_ENV, path);
                        }
                    }
                }
                command
                    .spawn()
                    .context("could not start the stream worker")?
            }
        };
        let mut stdin: Option<Box<dyn Write + Send>> = child
            .stdin
            .take()
            .map(|stdin| Box::new(stdin) as Box<dyn Write + Send>);
        let stdout = child.stdout.take();
        let line = serde_json::to_string(job)?;
        if let Some(stdin) = stdin.as_mut() {
            writeln!(stdin, "{line}").context("could not reach the stream worker")?;
        }
        let (reports, receiver) = mpsc::unbounded_channel();
        let unexpected = job.unexpected();
        let child = Arc::new(Mutex::new(child));
        let mut last = Last::new(job);
        let waited = child.clone();
        let saving = Arc::new(AtomicUsize::new(0));
        let saved = saving.clone();
        // The caller's, so a test's logger hears this thread too.
        let dispatch = tracing::dispatcher::get_default(Clone::clone);
        std::thread::Builder::new()
            .name("backcord-stream-reports".into())
            .spawn(move || {
                let _logging = tracing::dispatcher::set_default(&dispatch);
                let mut ended = false;
                let mut stdout = stdout.map(BufReader::new);
                let mut line = String::new();
                while stdout
                    .as_mut()
                    .is_some_and(|stdout| next_report(stdout, &mut line, LONGEST_REPORT))
                {
                    if line == crate::frames::FRAME_LINE {
                        crate::picture::frame_made();
                        continue;
                    }
                    match serde_json::from_str::<Report>(&line) {
                        Ok(report) => {
                            ended |= matches!(report, Report::Ended { .. });
                            last.saw(&report);
                            let clipped = matches!(report, Report::Clipped { .. });
                            // It says so of a clip asked for, or not at all.
                            if clipped && saved.load(Ordering::Relaxed) == 0 {
                                tracing::warn!("the stream worker saved a clip nobody asked for");
                                continue;
                            }
                            if reports.send(report).is_err() {
                                return;
                            }
                            if clipped {
                                saved.fetch_sub(1, Ordering::Relaxed);
                            }
                        }
                        Err(error) => tracing::warn!(%error, "unknown stream worker report"),
                    }
                }
                if !ended {
                    last.log(exited(&waited));
                    let _ = reports.send(Report::Ended {
                        error: Some(unexpected.into()),
                    });
                }
            })
            .context("could not start the stream worker")?;
        Ok((
            Self {
                child: Some(child),
                stdin,
                _media: None,
                _recorded: None,
                saving,
            },
            receiver,
        ))
    }
}

/// The longest line a worker reports: a screen's picture, as text, fits.
const LONGEST_REPORT: u64 = 64 << 20;

/// Reads a worker's next report into `line`, without its line's end; false
/// once there are no more. The worker decodes what others send: a line that
/// goes on past `most` bytes is where its reports end, rather than kept.
pub(super) fn next_report(reports: &mut impl BufRead, line: &mut String, most: u64) -> bool {
    line.clear();
    let read = std::io::Read::take(&mut *reports, most).read_line(line);
    let whole = line.ends_with('\n') || (line.len() as u64) < most;
    line.truncate(line.trim_end_matches(['\r', '\n']).len());
    whole && read.is_ok_and(|read| read > 0)
}

/// A worker with no job yet: BACKCORD's file starting again took about
/// 80 ms on Windows, a wait a video needn't have. It's started while the
/// pointer is on a video's poster, or at the click on Watch, while Discord
/// is asked for the stream ([`Worker::warm`]). It waits for its job line as
/// any worker does, and limits itself once it has it, and goes after
/// [`SPARE_LIFE`] unused.
pub(super) struct Spare {
    worker: Mutex<Option<Waiting>>,
}

/// The worker a [`Spare`] holds.
struct Waiting {
    child: Child,
    since: Instant,
    /// How it was told to connect as it started
    /// (`backcord_discord::net::for_worker`).
    network: Option<String>,
}

/// How long a spare worker waits for a job before it goes.
const SPARE_LIFE: Duration = Duration::from_secs(60);

static SPARE: Spare = Spare::new();

impl Spare {
    pub(super) const fn new() -> Self {
        Self {
            worker: Mutex::new(None),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Waiting>> {
        self.worker
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Starts a worker with `start`, told to connect as `network` says,
    /// unless one told the same waits, fresh enough to outlast the pointer
    /// resting on the poster; says when it started one.
    pub(super) fn warm(
        &self,
        network: Option<String>,
        start: impl FnOnce() -> Result<Child>,
    ) -> Option<Instant> {
        let mut spare = self.lock();
        if let Some(waiting) = spare.as_mut()
            && waiting.network == network
            && waiting.since.elapsed() < SPARE_LIFE / 2
            && matches!(waiting.child.try_wait(), Ok(None))
        {
            return None;
        }
        let child = start()
            .inspect_err(|error| {
                tracing::debug!(error = format!("{error:#}"), "no spare stream worker");
            })
            .ok()?;
        let since = Instant::now();
        let waiting = Waiting {
            child,
            since,
            network,
        };
        if let Some(old) = spare.replace(waiting) {
            retire(old.child);
        }
        Some(since)
    }

    /// The worker waiting, if it still runs, isn't too old and `fits`, by
    /// how it was told to connect. One that doesn't fit goes on waiting.
    pub(super) fn take(&self, fits: impl FnOnce(Option<&str>) -> bool) -> Option<Child> {
        let mut spare = self.lock();
        if !fits(spare.as_ref()?.network.as_deref()) {
            return None;
        }
        let Waiting {
            mut child, since, ..
        } = spare.take()?;
        drop(spare);
        if since.elapsed() < SPARE_LIFE && matches!(child.try_wait(), Ok(None)) {
            Some(child)
        } else {
            retire(child);
            None
        }
    }

    /// Lets the worker started at `since` go, if it still waits.
    pub(super) fn expire(&self, since: Instant) {
        let mut spare = self.lock();
        if spare.as_ref().is_some_and(|waiting| waiting.since == since)
            && let Some(waiting) = spare.take()
        {
            retire(waiting.child);
        }
    }
}

/// Ends a worker that never had a job: its input closes, so it reads no
/// job and ends; waiting on it, off the caller's thread, frees it.
fn retire(mut child: Child) {
    drop(child.stdin.take());
    drop(child.stdout.take());
    let _ = std::thread::Builder::new()
        .name("backcord-stream-spare".into())
        .spawn(move || {
            let _ = child.wait();
        });
}

/// A worker process, its input and reports piped, without its job, told to
/// connect as `network` says (`backcord_discord::net::for_worker`).
fn worker_command(network: Option<&str>) -> Result<Command> {
    // Tests run from their own binary, so they name BACKCORD's.
    let program = match std::env::var_os("BACKCORD_STREAM_WORKER") {
        Some(program) => PathBuf::from(program),
        None => running_backcord()?,
    };
    let mut command = Command::new(program);
    command
        .arg(ARGUMENT)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(crate::logging::for_worker());
    if crate::picture::wakes_for_frames() {
        command.env(FRAME_LINES, "1");
    }
    // A stream goes the way the call does: the proxy, the encrypted DNS and
    // Voice Relay.
    match network {
        Some(network) => command.env(backcord_discord::net::WORKER_ENV, network),
        None => command.env_remove(backcord_discord::net::WORKER_ENV),
    };
    Ok(command)
}

/// The BACKCORD that's running, to start as the worker. On Linux that's
/// `/proc/self/exe`, which still opens after a rebuild or an update replaced
/// BACKCORD's file, where its path names a deleted file; it also keeps the worker
/// the same version as the window it talks to.
pub fn running_backcord() -> Result<PathBuf> {
    if cfg!(target_os = "linux") {
        return Ok(PathBuf::from("/proc/self/exe"));
    }
    std::env::current_exe().context("could not find BACKCORD to start streaming")
}

/// What a worker's reports last said about its job, to log if it ends
/// without saying why.
struct Last {
    job: &'static str,
    /// The encoder's engine and codec, once a share reports how it goes out.
    encoder: Option<(String, String)>,
    /// The size reported, or the size the job fits in until one is.
    size: (u32, u32),
    reported: bool,
}

impl Last {
    fn new(job: &Job) -> Self {
        Self {
            job: job.kind(),
            encoder: None,
            size: job.bounds(),
            reported: false,
        }
    }

    fn saw(&mut self, report: &Report) {
        match report {
            Report::Sharing { width, height } | Report::Opened { width, height, .. } => {
                (self.size, self.reported) = ((*width, *height), true);
            }
            Report::Sending(stats) => {
                (self.size, self.reported) = ((stats.width, stats.height), true);
                self.encoder = Some((stats.engine.clone(), stats.codec.clone()));
            }
            _ => {}
        }
    }

    /// Warns that the worker ended without a [`Report::Ended`], and how.
    /// What it wrote to standard error before that is already in the log,
    /// through [`crate::logging::for_worker`].
    fn log(&self, exit: String) {
        let (width, height) = self.size;
        let (engine, codec) = self
            .encoder
            .as_ref()
            .map_or(("unknown", "unknown"), |(engine, codec)| {
                (engine.as_str(), codec.as_str())
            });
        let size = if self.reported {
            format!("{width}x{height}")
        } else {
            format!("up to {width}x{height}")
        };
        tracing::warn!(
            job = self.job,
            engine,
            codec,
            size,
            exit,
            "the stream worker ended without saying why"
        );
    }
}

/// How the worker ended, once its output closed: it has exited by then, or
/// is about to.
fn exited(child: &Mutex<Child>) -> String {
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        let waited = child.lock().map(|mut child| child.try_wait());
        match waited {
            Ok(Ok(Some(status))) => return how(status),
            Ok(Ok(None)) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Ok(Ok(None)) => return "still running".into(),
            Ok(Err(error)) => return format!("unknown ({error})"),
            Err(_) => return "unknown".into(),
        }
    }
}

/// An exit status for the log: the signal that killed it on Unix, such as
/// `signal=11 (SIGSEGV)`, or its exit code.
pub(super) fn how(status: ExitStatus) -> String {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            let core = if status.core_dumped() {
                ", core dumped"
            } else {
                ""
            };
            return match signal_name(signal) {
                Some(name) => format!("signal={signal} ({name}{core})"),
                None => format!("signal={signal}{core}"),
            };
        }
    }
    match status.code() {
        // Windows reports a crash as an NTSTATUS code, such as 0xC0000005
        // for an access violation.
        #[cfg(windows)]
        Some(code) if code < 0 => format!("code={code} ({:#010X})", code as u32),
        Some(code) => format!("code={code}"),
        None => status.to_string(),
    }
}

/// The name of a signal that commonly ends a process.
#[cfg(unix)]
fn signal_name(signal: i32) -> Option<&'static str> {
    Some(match signal {
        1 => "SIGHUP",
        2 => "SIGINT",
        3 => "SIGQUIT",
        4 => "SIGILL",
        5 => "SIGTRAP",
        6 => "SIGABRT",
        #[cfg(target_os = "linux")]
        7 => "SIGBUS",
        #[cfg(not(target_os = "linux"))]
        10 => "SIGBUS",
        8 => "SIGFPE",
        9 => "SIGKILL",
        11 => "SIGSEGV",
        13 => "SIGPIPE",
        15 => "SIGTERM",
        _ => return None,
    })
}

impl Drop for Worker {
    fn drop(&mut self) {
        if let Some(mut stdin) = self.stdin.take() {
            let _ = writeln!(stdin, "stop");
        }
        // In this process, the job stops at the line and its pipe closing.
        let Some(child) = self.child.take() else {
            return;
        };
        // Its lanes go once it's done with them.
        let media = self._media.take();
        let saving = self.saving.clone();
        let _ = std::thread::Builder::new()
            .name("backcord-stream-stop".into())
            .spawn(move || {
                end(&child, &saving);
                drop(media);
            });
    }
}

/// How long a worker told to stop has before it's ended, and one still
/// saving a clip.
const STOP_WAIT: Duration = Duration::from_secs(2);
const SAVE_WAIT: Duration = Duration::from_secs(120);

/// Waits for a worker told to stop, off the call's thread, and ends one
/// that doesn't.
fn end(child: &Mutex<Child>, saving: &AtomicUsize) {
    // The worker checks for the stop between frames.
    let told = Instant::now();
    loop {
        // Locked for a look at a time: its reports' thread asks too.
        let Ok(mut child) = child.lock() else {
            return;
        };
        if !matches!(child.try_wait(), Ok(None)) {
            return;
        }
        let most = if saving.load(Ordering::Relaxed) > 0 {
            SAVE_WAIT
        } else {
            STOP_WAIT
        };
        if told.elapsed() >= most {
            tracing::warn!("the stream worker didn't stop; ending it");
            let _ = child.kill();
            let _ = child.wait();
            return;
        }
        drop(child);
        std::thread::sleep(Duration::from_millis(10));
    }
}
