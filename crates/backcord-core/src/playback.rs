//! The video playing in the conversation view: its file downloading to disk,
//! the worker playing it as it does ([`crate::video_player`]), and what the
//! UI shows of it. One plays at a time; dropping it stops it, and what came of
//! its file stays for a while to play again ([`crate::played`]).
//!
//! The file, a video's as a sound's ([`crate::voice_message`]), downloads in
//! parts, with HTTP Range requests, as a browser plays a video: from its start,
//! and from wherever the worker waits for bytes far from those arriving. An MP4 whose index comes after its
//! pictures, as OBS and many recorders write them, opens once its last bytes
//! arrive instead of the whole file, asked for as soon as its first bytes tell;
//! moving ahead plays from there. The gaps fill in after. A connection lost, or
//! gone quiet, is asked again for what's missing.

use std::{
    future::Future,
    io::{Seek, SeekFrom, Write},
    sync::Arc,
};

use anyhow::{Context, Result, bail};
use backcord_discord::api::{FilePart, Refused, Stalled, may_work_later};
use futures_util::{Stream, StreamExt};
use tokio::{
    sync::mpsc::{self, UnboundedReceiver, UnboundedSender},
    time::{Duration, Instant},
};

use crate::{
    chat::{Video, VideoCommand},
    played::{HEAD, Played, Reach, VIDEO, index_at},
    stream_worker::{Control, Report, WATCH_HEIGHT, WATCH_WIDTH, Worker},
    video_player::Ranges,
};

/// A download that brings nothing for this long is asked for again: sooner than
/// a file nobody waits for, as what plays stops meanwhile.
const QUIET: Duration = Duration::from_secs(10);
/// How many times in a row a part that failed is asked for again, waiting
/// twice as long each time from this.
const TRIES: u32 = 5;
const FIRST_WAIT: Duration = Duration::from_millis(500);
/// How long the download waits for what readies the file to end: its bytes are
/// the ones it would ask for.
const WARMING_WAIT: Duration = Duration::from_millis(1500);
/// The worker hears of bytes that arrived this often, or once this many
/// wait to be told: often, as a video opening waits on each of its first
/// reads.
const TELL_EVERY: Duration = Duration::from_millis(10);
const TELL_BYTES: u64 = 256 << 10;

pub struct Playback {
    pub video: Video,
    worker: Worker,
    reports: Option<UnboundedReceiver<Report>>,
    /// What the download tells the worker: bytes arrived, then the end.
    arrivals: Option<UnboundedReceiver<Control>>,
    /// Where the worker waits, for the download.
    needs: UnboundedSender<u64>,
    download: tokio::task::JoinHandle<()>,
    /// Where a screen BACKCORD shares takes the video's sound, as sharing
    /// starts and stops ([`crate::stream_media`]).
    media: tokio::sync::watch::Receiver<Option<std::path::PathBuf>>,
    _file: Arc<Played>,
}

/// What woke a playing video.
pub enum Wake {
    Report(Option<Report>),
    Arrival(Option<Control>),
    /// A screen started or stopped being shared.
    Media,
}

impl Wake {
    /// Whether it changes what the window knows of the video, rather than
    /// passing between the download and the worker.
    pub fn shows(&self) -> bool {
        !matches!(
            self,
            Self::Arrival(_) | Self::Media | Self::Report(Some(Report::Needs { .. }))
        )
    }
}

impl Playback {
    /// Starts downloading a video into `file`, where some of it may be
    /// already, and playing it as it arrives, once `warming`, which readies the
    /// file, ends. `fetch(from, to)` asks for its bytes from `from`, up to
    /// `to` when given. `size` is the file's, when known before.
    pub fn start<F, P, S, B>(
        video: Video,
        file: Arc<Played>,
        warming: Option<tokio::task::JoinHandle<()>>,
        size: Option<u64>,
        frame: (u32, u32),
        speakers: Option<String>,
        fetch: F,
    ) -> Result<Self>
    where
        F: FnMut(u64, Option<u64>) -> P + Send + 'static,
        P: Future<Output = Result<FilePart<S>>> + Send,
        S: Stream<Item = Result<B>> + Unpin + Send,
        B: std::ops::Deref<Target = [u8]> + Send,
    {
        let size = file.size().or(size);
        let path = file.path().to_path_buf();
        let mut media = crate::stream_media::follow();
        media.mark_unchanged();
        let (worker, frames, reports) = Worker::play(path, size, frame, speakers, gain(&video))?;
        let (tell, arrivals) = mpsc::unbounded_channel();
        let (needs, needed) = mpsc::unbounded_channel();
        let download = download(file.clone(), warming, size, VIDEO, fetch, (needed, tell))?;
        Ok(Self {
            video: Video {
                frames: Some(Arc::new(frames)),
                ..video
            },
            worker,
            reports: Some(reports),
            arrivals: Some(arrivals),
            needs,
            download,
            media,
            _file: file,
        })
    }

    /// Waits for the worker or the download. Cancel safe.
    pub async fn wait(&mut self) -> Wake {
        tokio::select! {
            report = next(&mut self.reports) => Wake::Report(report),
            arrival = next(&mut self.arrivals) => Wake::Arrival(arrival),
            Ok(()) = self.media.changed() => Wake::Media,
        }
    }

    /// Takes what woke it. False once it stopped.
    pub fn handle(&mut self, wake: Wake) -> bool {
        match wake {
            Wake::Arrival(Some(control)) => {
                let _ = self.worker.tell(&control);
            }
            Wake::Arrival(None) => self.arrivals = None,
            Wake::Media => {
                let path = self.media.borrow_and_update().clone();
                let _ = self.worker.tell(&Control::Media(path));
            }
            Wake::Report(Some(Report::Needs { at })) => {
                let _ = self.needs.send(at);
            }
            Wake::Report(Some(Report::Ready)) => {
                if let Some(frames) = &self.video.frames {
                    frames.unlink();
                }
            }
            Wake::Report(Some(Report::Opened {
                duration_ms,
                width,
                height,
                sound,
            })) => {
                self.video.loading = false;
                self.video.duration_ms = duration_ms;
                self.video.size = Some((width, height));
                self.video.sound = sound;
            }
            Wake::Report(Some(Report::Finished)) => {
                self.video.playing = false;
                self.video.ended = true;
            }
            Wake::Report(Some(Report::Ended { error })) => {
                self.stopped(error);
                return false;
            }
            Wake::Report(None) => {
                self.stopped(None);
                return false;
            }
            Wake::Report(Some(
                Report::Sharing { .. }
                | Report::Shares { .. }
                | Report::Sending(_)
                | Report::Streaming
                | Report::Preview { .. }
                | Report::Quality { .. }
                | Report::Receiving { .. }
                | Report::Traffic { .. }
                | Report::Screen { .. }
                | Report::Rehearsed(_)
                | Report::Clipped { .. },
            )) => {}
        }
        true
    }

    /// The worker's gone; what it showed stays, with why. Nothing reads the
    /// rest of the file, so it stops downloading.
    fn stopped(&mut self, error: Option<String>) {
        self.download.abort();
        self.reports = None;
        self.video.playing = false;
        self.video.loading = false;
        self.video.frames = None;
        self.video.error = error;
    }

    /// Plays its sound on `speakers` from now on, or on the default ones.
    pub fn play_on(&mut self, speakers: Option<String>) {
        if let Err(error) = self.worker.tell(&Control::Speakers(speakers)) {
            tracing::debug!(error = format!("{error:#}"), "the video's worker is gone");
        }
    }

    /// Applies one of the person's controls.
    pub fn command(&mut self, command: VideoCommand) {
        // Its worker gone, it would only seem to play or move.
        let plays = matches!(
            command,
            VideoCommand::Play | VideoCommand::Pause | VideoCommand::Seek(_)
        );
        if plays && self.reports.is_none() {
            return;
        }
        let control = match command {
            VideoCommand::Play => {
                self.video.playing = true;
                self.video.ended = false;
                Control::Play
            }
            VideoCommand::Pause => {
                self.video.playing = false;
                Control::Pause
            }
            VideoCommand::Seek(time_ms) => {
                self.video.ended = false;
                Control::Seek(time_ms)
            }
            // Pictures larger than the frames file holds wouldn't show.
            VideoCommand::Size { width, height } => Control::Size {
                width: width.min(WATCH_WIDTH),
                height: height.min(WATCH_HEIGHT),
            },
            VideoCommand::Mute(muted) => {
                self.video.muted = muted;
                Control::Volume(gain(&self.video))
            }
            VideoCommand::Volume(volume) => {
                turn(&mut self.video, volume);
                Control::Volume(gain(&self.video))
            }
            VideoCommand::Speed(speed) => {
                self.video.speed = speed;
                Control::Speed(speed)
            }
            // Dropping the playback stops it.
            VideoCommand::Stop => return,
        };
        if let Err(error) = self.worker.tell(&control) {
            tracing::debug!(error = format!("{error:#}"), "the video's worker is gone");
        }
    }
}

impl Drop for Playback {
    fn drop(&mut self) {
        self.download.abort();
    }
}

/// Sets how loud a video plays; 0 mutes it, keeping its level for when
/// it's unmuted.
fn turn(video: &mut Video, volume: f32) {
    let volume = volume.clamp(0.0, 1.0);
    video.muted = volume == 0.0;
    if volume > 0.0 {
        video.volume = volume;
    }
}

/// What the video's sound is multiplied by. Loudness is heard roughly as
/// the square of the slider's travel, so its middle sounds half as loud.
fn gain(video: &Video) -> f32 {
    if video.muted {
        0.0
    } else {
        video.volume * video.volume
    }
}

/// The next message, or never once they ended.
async fn next<T>(messages: &mut Option<UnboundedReceiver<T>>) -> Option<T> {
    let Some(receiver) = messages else {
        return std::future::pending().await;
    };
    receiver.recv().await
}

/// Downloads a file into `file`, what of it isn't there yet, going where
/// `needed` says someone waits for a byte. `tell` hears what's there and what
/// arrives ([`Control::Arrived`]), then how it ended ([`Control::Downloaded`]).
pub(crate) fn download<F, P, S, B>(
    file: Arc<Played>,
    warming: Option<tokio::task::JoinHandle<()>>,
    size: Option<u64>,
    reach: Reach,
    fetch: F,
    (needed, tell): (UnboundedReceiver<u64>, UnboundedSender<Control>),
) -> Result<tokio::task::JoinHandle<()>>
where
    F: FnMut(u64, Option<u64>) -> P + Send + 'static,
    P: Future<Output = Result<FilePart<S>>> + Send,
    S: Stream<Item = Result<B>> + Unpin + Send,
    B: std::ops::Deref<Target = [u8]> + Send,
{
    let writer = file.writer()?;
    Ok(tokio::spawn(async move {
        if let Some(warming) = warming {
            warmed(warming, &file, &tell).await;
        }
        let mut download = Download::new(writer, file, size, reach, tell);
        let downloaded = download
            .run(fetch, needed)
            .await
            .inspect_err(|error| {
                tracing::warn!(
                    error = format!("{error:#}"),
                    "could not download what plays"
                );
            })
            .ok();
        let _ = download.tell.send(Control::Downloaded { size: downloaded });
    }))
}

/// Waits for what readies `file` to end, telling `tell` what it brings as it
/// comes; it stops when it takes too long.
async fn warmed(
    mut warming: tokio::task::JoinHandle<()>,
    file: &Played,
    tell: &UnboundedSender<Control>,
) {
    let until = Instant::now() + WARMING_WAIT;
    while tokio::time::timeout(TELL_EVERY, &mut warming)
        .await
        .is_err()
    {
        if Instant::now() >= until {
            warming.abort();
            return;
        }
        for (from, to) in file.ranges().iter() {
            let size = file.size();
            let _ = tell.send(Control::Arrived { from, to, size });
        }
    }
}

/// Waits before a part that failed is asked for again, or gives the error back
/// when asking again wouldn't help, or didn't. A server that asks to be asked
/// less isn't asked again.
async fn wait_to_retry(error: anyhow::Error, failures: &mut u32) -> Result<()> {
    let limited = error
        .downcast_ref::<Refused>()
        .is_some_and(Refused::rate_limited);
    if limited || !may_work_later(&error) || *failures >= TRIES {
        return Err(error);
    }
    tracing::debug!(
        error = format!("{error:#}"),
        failures = *failures,
        "asking again for what plays"
    );
    tokio::time::sleep(FIRST_WAIT * 2u32.pow(*failures)).await;
    *failures += 1;
    Ok(())
}

/// A file as it downloads, in parts, into the file whoever plays it reads.
struct Download {
    file: std::fs::File,
    played: Arc<Played>,
    reach: Reach,
    /// What arrived.
    ranges: Ranges,
    /// The file's size, once known.
    size: Option<u64>,
    /// Its first bytes, up to [`HEAD`], which say where an MP4's index is.
    head: Vec<u8>,
    tell: UnboundedSender<Control>,
    /// Bytes that arrived the worker hasn't heard of, and when it last did.
    told: Option<(u64, u64)>,
    told_at: Instant,
}

impl Download {
    fn new(
        file: std::fs::File,
        played: Arc<Played>,
        size: Option<u64>,
        reach: Reach,
        tell: UnboundedSender<Control>,
    ) -> Self {
        Self {
            file,
            reach,
            ranges: played.ranges(),
            size: played.size().or(size),
            head: played.head().unwrap_or_default(),
            played,
            tell,
            told: None,
            told_at: Instant::now(),
        }
    }

    /// Downloads what's missing of the file, going where the worker waits,
    /// and returns its size.
    async fn run<F, P, S, B>(
        &mut self,
        mut fetch: F,
        mut needs: UnboundedReceiver<u64>,
    ) -> Result<u64>
    where
        F: FnMut(u64, Option<u64>) -> P,
        P: Future<Output = Result<FilePart<S>>>,
        S: Stream<Item = Result<B>> + Unpin,
        B: std::ops::Deref<Target = [u8]>,
    {
        // What's there already plays while the rest comes.
        for (from, to) in self.ranges.iter() {
            let _ = self.tell.send(Control::Arrived {
                from,
                to,
                size: self.size,
            });
        }
        let mut failures = 0;
        // Whether the file's start was read for where its end is needed.
        let mut looked = false;
        // Where the next part starts, and whether the worker waits there.
        let mut next = Some((0, false));
        // Whether the server sends parts; until it doesn't, it's asked to.
        let mut ranged = true;
        while let Some((from, waited)) = next {
            let (from, to) = self.ranges.gap(from);
            if self.size.is_some_and(|size| from >= size) {
                next = self.next_gap(0);
                continue;
            }
            let answer = tokio::time::timeout(QUIET, fetch(from, to)).await;
            let mut part = match answer.unwrap_or_else(|_| Err(Stalled.into())) {
                Ok(part) => part,
                Err(error) => {
                    wait_to_retry(error, &mut failures).await?;
                    continue;
                }
            };
            if part.start != from {
                if part.start != 0 {
                    bail!("the server sent another part of the video");
                }
                // It sends the whole file: the download goes on from the
                // start, as it is, wherever the worker waits.
                ranged = false;
            }
            self.size = self.size.or(part.size);
            self.file
                .seek(SeekFrom::Start(part.start))
                .context("could not keep the video")?;
            // Only a file whose end is known downloads out of order: the
            // last part, open, finds its end.
            let jumps = ranged && self.size.is_some();
            let mut at = part.start;
            let mut wanted = None;
            let mut heard = Instant::now();
            let ended = loop {
                let tell_at = self.told_at + TELL_EVERY;
                tokio::select! {
                    biased;
                    Some(need) = needs.recv(), if jumps => {
                        // The worker waits in one place: any it moved on
                        // from meanwhile aren't gone to first.
                        let mut last = need;
                        while let Ok(later) = needs.try_recv() {
                            last = later;
                        }
                        wanted = Some(last);
                    }
                    () = tokio::time::sleep_until(tell_at), if self.told.is_some() => self.tell_worker(),
                    chunk = part.chunks.next() => match chunk {
                        Some(Ok(chunk)) => {
                            self.write(at, &chunk)?;
                            at += chunk.len() as u64;
                            heard = Instant::now();
                        }
                        Some(Err(error)) => break Err(error),
                        None => break Ok(true),
                    },
                    () = tokio::time::sleep_until(heard + QUIET) => break Err(Stalled.into()),
                }
                // Its first bytes say what opening it reads at its end, which
                // comes before the worker gets to ask.
                if jumps && !looked && self.head.len() == HEAD {
                    looked = true;
                    wanted = wanted.or_else(|| self.end_needed());
                }
                // A wait far from what's arriving moves the download there,
                // once this part has run far enough, if it's for a wait.
                if let Some(need) = wanted
                    && (self.ranges.run(need) > 0
                        || (at <= need
                            && need < at + self.reach.near
                            && to.is_none_or(|to| need < to)))
                {
                    wanted = None;
                }
                if wanted.is_some() && (!waited || at.saturating_sub(from) >= self.reach.least_run)
                {
                    break Ok(false);
                }
            };
            // Only bytes that were missing count: a server that always sends
            // the whole file and always drops it would be asked without end.
            if self.ranges.run(from) > 0 {
                failures = 0;
            }
            let finished = match ended {
                Ok(finished) => finished,
                Err(error) => {
                    drop(part);
                    self.tell_worker();
                    wait_to_retry(error, &mut failures).await?;
                    // What came stays; the rest is asked for from there.
                    next = Some(wanted.map_or((at, waited), |need| (need, true)));
                    continue;
                }
            };
            if finished {
                if at == part.start {
                    bail!("the server sent none of the video");
                }
                // An open part, or the whole file, ends where the file does,
                // unless the server said otherwise: a part cut short is
                // asked for again.
                if to.is_none() || !ranged {
                    self.size = self.size.or(Some(at));
                }
            }
            self.tell_worker();
            next = match wanted {
                Some(need) => Some((need, true)),
                None => self.next_gap(at),
            };
        }
        self.size.context("the video's size is unknown")
    }

    /// Where opening the file reads next, near its end: an MP4's index after its
    /// pictures, or what [`Reach::tail`] says.
    fn end_needed(&self) -> Option<u64> {
        let size = self.size?;
        index_at(&self.head, size)
            .or_else(|| (self.reach.tail > 0).then(|| size.saturating_sub(self.reach.tail)))
    }

    /// The next bytes to fetch after `at`, then from the start; none once
    /// the file is whole.
    fn next_gap(&self, at: u64) -> Option<(u64, bool)> {
        let size = self.size?;
        [at, 0]
            .into_iter()
            .map(|from| self.ranges.gap(from).0)
            .find(|&from| from < size)
            .map(|from| (from, false))
    }

    /// Writes bytes that arrived at `at`, where the file is, telling the
    /// worker of them soon.
    fn write(&mut self, at: u64, chunk: &[u8]) -> Result<()> {
        let to = at + chunk.len() as u64;
        self.file
            .write_all(chunk)
            .context("could not keep the video")?;
        self.ranges.add(at, to);
        self.played.arrived(at, to, self.size);
        if at == self.head.len() as u64 {
            let room = HEAD - self.head.len();
            self.head.extend(chunk.iter().take(room));
        }
        self.told = match self.told {
            Some((from, end)) if end == at => Some((from, to)),
            Some(_) => {
                self.tell_worker();
                Some((at, to))
            }
            None => Some((at, to)),
        };
        if self.told.is_some_and(|(from, to)| to - from >= TELL_BYTES) {
            self.tell_worker();
        }
        Ok(())
    }

    /// Tells the worker of the bytes that arrived since it last heard.
    fn tell_worker(&mut self) {
        self.told_at = Instant::now();
        if let Some((from, to)) = self.told.take() {
            let _ = self.tell.send(Control::Arrived {
                from,
                to,
                size: self.size,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a served file was asked for: where each part starts and ends.
    type Asked = Arc<std::sync::Mutex<Vec<(u64, Option<u64>)>>>;
    /// A part of a served file, its chunks in memory.
    type Served = std::future::Ready<
        Result<FilePart<futures_util::stream::Iter<std::vec::IntoIter<Result<Vec<u8>>>>>>,
    >;

    /// A file served in parts, as Discord's CDN serves them or, `ranged`
    /// false, as a server that sends the whole file whatever it's asked.
    /// Its parts come 64 KB at a time, and it records what it was asked.
    fn served(
        file: Arc<Vec<u8>>,
        ranged: bool,
        asked: Asked,
    ) -> impl FnMut(u64, Option<u64>) -> Served {
        move |from, to| {
            asked.lock().unwrap().push((from, to));
            let start = if ranged { from } else { 0 };
            let end = to.filter(|_| ranged).unwrap_or(file.len() as u64);
            let chunks: Vec<_> = file[start as usize..end as usize]
                .chunks(64 << 10)
                .map(|chunk| Ok(chunk.to_vec()))
                .collect();
            std::future::ready(Ok(FilePart {
                start,
                size: Some(file.len() as u64),
                chunks: futures_util::stream::iter(chunks),
            }))
        }
    }

    /// Downloads `file` from `served`, the worker first waiting at `needs`,
    /// and gives back what was asked for, what the worker heard and the
    /// file as it ended up on disk.
    async fn download(
        file: &Arc<Vec<u8>>,
        ranged: bool,
        needs: &[u64],
    ) -> (Vec<(u64, Option<u64>)>, Vec<Control>, Vec<u8>) {
        let directory = tempfile::tempdir().unwrap();
        let played = Arc::new(Played::create(directory.path()).unwrap());
        let (tell, mut told) = mpsc::unbounded_channel();
        let (need, needed) = mpsc::unbounded_channel();
        for &at in needs {
            need.send(at).unwrap();
        }
        let mut download =
            Download::new(played.writer().unwrap(), played.clone(), None, VIDEO, tell);
        let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
        let size = download
            .run(served(file.clone(), ranged, asked.clone()), needed)
            .await
            .unwrap();
        assert_eq!(size, file.len() as u64);
        drop(download);
        let mut controls = Vec::new();
        while let Ok(control) = told.try_recv() {
            controls.push(control);
        }
        let asked = asked.lock().unwrap().clone();
        (asked, controls, std::fs::read(played.path()).unwrap())
    }

    /// What the worker heard arrived, joined.
    fn heard(controls: &[Control]) -> Ranges {
        let mut ranges = Ranges::default();
        for control in controls {
            if let Control::Arrived { from, to, .. } = control {
                ranges.add(*from, *to);
            }
        }
        ranges
    }

    fn file(size: usize) -> Arc<Vec<u8>> {
        Arc::new((0..size).map(|at| (at % 251) as u8).collect())
    }

    #[tokio::test]
    async fn the_download_goes_where_the_worker_waits() {
        let file = file(8 << 20);
        let end = file.len() as u64;
        // An index at the end: its part comes next, then the rest.
        let index = end - 100_000;
        let (asked, controls, written) = download(&file, true, &[index]).await;
        assert_eq!(asked, [(0, None), (index, None), (0, Some(index))]);
        assert_eq!(written, *file);
        assert_eq!(heard(&controls).run(0), end, "the worker heard of it all");
        assert!(
            controls.iter().all(|control| matches!(
                control,
                Control::Arrived { size: Some(size), .. } if *size == end
            )),
            "with its size"
        );
        // The index arrived first.
        assert!(matches!(
            controls[0],
            Control::Arrived { from, to, .. } if (from, to) == (index, end)
        ));
    }

    #[tokio::test]
    async fn only_the_last_place_the_worker_moved_to_is_gone_to() {
        let file = file(16 << 20);
        let end = file.len() as u64;
        let (asked, _, written) = download(&file, true, &[end / 2, end - 100_000]).await;
        assert_eq!(asked[..2], [(0, None), (end - 100_000, None)]);
        assert_eq!(written, *file);
    }

    #[tokio::test]
    async fn a_wait_close_ahead_waits_for_the_part_arriving() {
        let file = file(3 << 20);
        let (asked, _, written) = download(&file, true, &[VIDEO.near / 2]).await;
        assert_eq!(asked, [(0, None)]);
        assert_eq!(written, *file);
    }

    #[tokio::test]
    async fn a_server_without_ranges_sends_the_whole_file() {
        let file = file(8 << 20);
        let end = file.len() as u64;
        // Asked for the end, it sends it all, from the start.
        let (asked, controls, written) = download(&file, false, &[10, end - 100]).await;
        assert_eq!(asked, [(0, None), (end - 100, None)]);
        assert_eq!(written, *file);
        assert_eq!(heard(&controls).run(0), end);
    }

    #[tokio::test]
    async fn an_index_at_the_end_comes_before_the_worker_asks() {
        // ftyp, then 6 MB of pictures, then the index.
        let mut file = vec![0, 0, 0, 16];
        file.extend_from_slice(b"ftyp");
        file.resize(16, 0);
        file.extend_from_slice(&(6u32 << 20).to_be_bytes());
        file.extend_from_slice(b"mdat");
        file.resize(16 + (6 << 20), 7);
        let index = file.len() as u64;
        file.resize(file.len() + 9_000, 9);
        let file = Arc::new(file);
        let (asked, controls, written) = download(&file, true, &[]).await;
        assert_eq!(asked[..2], [(0, None), (index, None)]);
        assert_eq!(asked.len(), 3, "then the pictures: {asked:?}");
        assert_eq!(written, *file);
        assert_eq!(heard(&controls).run(0), file.len() as u64);
    }

    #[tokio::test]
    async fn what_was_played_before_isnt_downloaded_again() {
        let file = file(2 << 20);
        let size = file.len() as u64;
        let directory = tempfile::tempdir().unwrap();
        let played = Arc::new(Played::create(directory.path()).unwrap());
        let half = size / 2;
        let mut writer = played.writer().unwrap();
        writer.write_all(&file[..half as usize]).unwrap();
        played.arrived(0, half, Some(size));
        let asks: [Vec<(u64, Option<u64>)>; 2] = [vec![(half, None)], vec![]];
        for expected in asks {
            let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
            let (tell, mut told) = mpsc::unbounded_channel();
            let (_need, needed) = mpsc::unbounded_channel();
            let mut download =
                Download::new(played.writer().unwrap(), played.clone(), None, VIDEO, tell);
            let ran = download
                .run(served(file.clone(), true, asked.clone()), needed)
                .await;
            assert_eq!(ran.unwrap(), size);
            assert_eq!(*asked.lock().unwrap(), expected);
            assert!(matches!(
                told.try_recv(),
                Ok(Control::Arrived { from: 0, to, .. }) if to >= half
            ));
        }
        assert_eq!(std::fs::read(played.path()).unwrap(), *file);
    }

    #[tokio::test]
    async fn a_lost_connection_is_asked_again_for_the_rest() {
        let file = file(1 << 20);
        let size = file.len() as u64;
        let directory = tempfile::tempdir().unwrap();
        let played = Arc::new(Played::create(directory.path()).unwrap());
        let (tell, _told) = mpsc::unbounded_channel();
        let (_need, needed) = mpsc::unbounded_channel();
        let mut download =
            Download::new(played.writer().unwrap(), played.clone(), None, VIDEO, tell);
        let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
        let (sent, asks) = (file.clone(), asked.clone());
        let size_read = download
            .run(
                move |from, _| {
                    let mut asked = asks.lock().unwrap();
                    asked.push(from);
                    // The first is cut off; the second isn't answered.
                    let answer = match asked.len() {
                        1 => Ok(vec![Ok(sent[..1000].to_vec()), Err(Stalled.into())]),
                        2 => Err(anyhow::Error::from(Stalled)),
                        _ => Ok(vec![Ok(sent[from as usize..].to_vec())]),
                    };
                    std::future::ready(answer.map(|chunks: Vec<Result<Vec<u8>>>| FilePart {
                        start: from,
                        size: Some(sent.len() as u64),
                        chunks: futures_util::stream::iter(chunks),
                    }))
                },
                needed,
            )
            .await
            .unwrap();
        assert_eq!(size_read, size);
        assert_eq!(*asked.lock().unwrap(), [0, 1000, 1000]);
        assert_eq!(std::fs::read(played.path()).unwrap(), *file);
    }

    #[tokio::test]
    async fn a_file_that_is_gone_isnt_asked_for_again() {
        let mut failures = 0;
        let gone = anyhow::anyhow!("not a Discord file");
        assert!(wait_to_retry(gone, &mut failures).await.is_err());
        assert_eq!(failures, 0);
        let mut failures = TRIES;
        assert!(wait_to_retry(Stalled.into(), &mut failures).await.is_err());
    }

    #[test]
    fn the_volume_slider_turns_the_sound_and_zero_mutes_it() {
        let mut video = Video {
            room: "r".into(),
            item: "i".into(),
            index: 0,
            frames: None,
            duration_ms: None,
            size: None,
            loading: false,
            playing: true,
            ended: false,
            sound: true,
            muted: false,
            volume: 1.0,
            speed: 1.0,
            error: None,
        };
        assert_eq!(gain(&video), 1.0);
        turn(&mut video, 0.5);
        assert_eq!(gain(&video), 0.25, "half the travel sounds half as loud");
        turn(&mut video, 0.0);
        assert!(video.muted);
        assert_eq!(gain(&video), 0.0);
        video.muted = false;
        assert_eq!(gain(&video), 0.25, "unmuting brings back the level it had");
        turn(&mut video, 2.0);
        assert!(!video.muted);
        assert_eq!(gain(&video), 1.0, "it doesn't go past full");
    }
}
