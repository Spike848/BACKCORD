//! Go Live runs in a worker process, `backcord --stream-worker`, so screen
//! capture, video codecs and stream connections take memory only while
//! sharing or watching: the process exits when that stops and the memory
//! goes with it. Each worker shares this account's screen or shows one
//! other person's stream.
//!
//! BACKCORD starts the worker with one [`Job`] as a JSON line on its standard
//! input, and reads [`Report`]s back from its standard output. Once Discord
//! has started the stream, a [`Control::Send`] line hands the worker the
//! stream's server, and it sends the video there; a [`Control::Switch`] line
//! shares another screen, window or camera on the same stream. A `stop` line, or
//! closing its input, ends the job. Frames go to the UI through [`crate::frames`].

use std::{
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, Command, ExitStatus, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc as channel,
    },
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, bail};
use backcord_discord::{
    congestion,
    rtp::Codec,
    stream::StreamServer,
    stream_connection::{self, Link, StreamReceiver, StreamSender},
};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use livekit::webrtc::{
    native::yuv_helper,
    video_frame::{I420Buffer, VideoBuffer},
};

use crate::{
    decode::Decoder,
    encode::{self, Colours, Effort, Encoder},
    frames::{Frames, Writer},
    stream_audio, stream_media,
    voice::{Resolution, StreamQuality, StreamStats},
};

mod areas;
mod board;
mod capture;
mod glance;
mod inset;
mod job;
mod over;
mod playout;
mod rehearse;
mod showing;
mod sink;
mod worker;

pub use crate::on_air::{Area, Corner, INK_LASTS, Ink, Inset, MOST_AREAS, MOST_VIEW, Still, View};
use board::Board;
pub use board::{BOARD, PAPER};
use capture::*;
use glance::*;
use inset::Filmed;
pub use job::*;
use over::Over;
use playout::*;
use rehearse::rehearse;
use showing::{Kept, Showing, cut};
use sink::*;
pub use worker::*;

/// The argument that starts BACKCORD as a stream worker.
pub const ARGUMENT: &str = "--stream-worker";

/// Set for a worker whose UI wants to be woken for each frame: it then says
/// so on its reports' line ([`crate::frames::FRAME_LINE`]).
const FRAME_LINES: &str = "BACKCORD_FRAME_LINES";

/// How often a shared video file's thread hands its sound over while it
/// waits for the next picture: a frame of the stream's sound.
const SOUND_STEP: Duration = Duration::from_millis(20);
/// The most of a shared file's sound read before its time: more than files
/// put it ahead of its pictures by, 12 MB of it.
const SOUND_AHEAD: Duration = Duration::from_secs(30);

/// The largest frame shared at 1080p. Discord's own client trials 1080p at
/// 30 fps for accounts without Nitro, up to 5 Mbit/s (its "frontier tuning"
/// experiment); larger screens are scaled down to it.
pub const SHARE_WIDTH: u32 = 1920;
pub const SHARE_HEIGHT: u32 = 1080;
/// The largest preview of the shared screen the UI shows.
/// BACKCORD's own view of what's shared is drawn this often at most: every
/// frame of a 60 fps stream would take time from encoding it.
const PREVIEW_EVERY: Duration = Duration::from_millis(33);
pub const PREVIEW_WIDTH: u32 = 1280;
pub const PREVIEW_HEIGHT: u32 = 720;
/// The largest picture shown of a video file; larger ones are scaled down
/// to it.
pub const WATCH_WIDTH: u32 = 1920;
pub const WATCH_HEIGHT: u32 = 1080;
/// The largest picture shown of someone else's stream: 4K, so a stream of
/// 1440p, an ultrawide screen or a Nitro stream at the source's size shows
/// at its own size, as in Discord's client, rather than scaled down to
/// 1080p and back up to the window.
pub const STREAM_WIDTH: u32 = 3840;
pub const STREAM_HEIGHT: u32 = 2160;
/// The largest preview Discord shows of a stream, and how often its client
/// sends a new one.
const THUMBNAIL_WIDTH: u32 = 512;
const THUMBNAIL_HEIGHT: u32 = 288;
const THUMBNAIL_EVERY: Duration = Duration::from_secs(5 * 60);
/// How long a shared stream whose connection ended waits for a server
/// Discord moved it to.
const MOVE_GRACE: Duration = Duration::from_secs(5);
/// How often a shared screen reports how it goes out, for the call's details.
const SENDING_EVERY: Duration = Duration::from_secs(1);

/// Whether this process is a worker, rather than BACKCORD itself doing its job
/// ([`Worker::inside`]).
static OWN_PROCESS: AtomicBool = AtomicBool::new(false);

/// What a worker's process is held to while it does its job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Limits {
    /// It decodes what others sent: at most so much memory, and no other
    /// program started.
    Video,
    /// It captures and encodes: more memory, against a leak alone.
    Share,
}

/// The limits for `job`; none in BACKCORD's own process, which they'd hold
/// until it quits.
fn limits(job: &Job, own_process: bool) -> Option<Limits> {
    match job {
        _ if !own_process => None,
        Job::Share { .. } | Job::Rehearse { .. } => Some(Limits::Share),
        Job::Watch { .. } | Job::Play { .. } => Some(Limits::Video),
        Job::Glance { .. } | Job::Prove => None,
    }
}

/// Limits this process before it starts `job`, if it's a worker's.
fn confine(job: &Job) {
    match limits(job, OWN_PROCESS.load(Ordering::Relaxed)) {
        Some(Limits::Video) => crate::confine::video(),
        Some(Limits::Share) => crate::confine::share(),
        None => {}
    }
}

/// Runs this process as a stream worker until its job ends.
pub fn run() -> Result<()> {
    OWN_PROCESS.store(true, Ordering::Relaxed);
    // Windows' coordinates in real pixels, as the screen is captured in:
    // a process that doesn't say so gets them scaled with the desktop's
    // scaling, and a window's capture, cropped from the screen by them,
    // lands beside the window, a fullscreen game's above all.
    #[cfg(windows)]
    // SAFETY: no pointers; it sets this process's DPI awareness once, before
    // any window is asked about.
    unsafe {
        use windows::Win32::UI::HiDpi::{
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
        };
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    // The stream connection uses TLS; nothing else here has started it.
    let _ = crate::init_tls();
    backcord_discord::net::worker_from_env();
    if std::env::var_os(FRAME_LINES).is_some() {
        crate::frames::tell_each_frame(|| {
            let mut output = std::io::stdout().lock();
            let _ = writeln!(output, "{}", crate::frames::FRAME_LINE);
            let _ = output.flush();
        });
    }
    let mut output = std::io::stdout();
    serve(Box::new(BufReader::new(std::io::stdin())), &mut |report| {
        // BACKCORD is gone if this fails; the job ends when its input closes.
        let _ = writeln!(
            output,
            "{}",
            serde_json::to_string(&report).unwrap_or_default()
        );
        let _ = output.flush();
    });
    Ok(())
}

fn serve(mut input: Box<dyn BufRead + Send>, report: &mut dyn FnMut(Report)) {
    let mut line = String::new();
    let job = match input.read_line(&mut line) {
        Ok(_) => {
            serde_json::from_str::<Job>(&line).map_err(|error| anyhow!("unknown job: {error}"))
        }
        Err(error) => Err(error.into()),
    };
    let stop = Arc::new(AtomicBool::new(false));
    let stopper = stop.clone();
    let (controls, received) = channel::channel();
    // Before a control is read, which may say otherwise.
    if matches!(job, Ok(Job::Share { .. })) {
        crate::hide_eyes::from_env();
    }
    // Reading stdin blocks, so a thread waits for controls, the stop line or the end.
    backcord_discord::threads::on_its_own("backcord-controls", move || {
        for line in input.lines() {
            let Ok(line) = line else { break };
            if line.trim() == "stop" {
                break;
            }
            match serde_json::from_str::<Control>(&line) {
                // Not left for the job's next turn: pictures go on meanwhile.
                Ok(Control::Eyes(eyes)) => eyes.apply(),
                Ok(control) => {
                    let _ = controls.send(control);
                }
                Err(error) => tracing::warn!(%error, "unknown stream worker control"),
            }
        }
        stopper.store(true, Ordering::Relaxed);
    });
    // A stream's, whose saves are waited for once it ends.
    let mut recorder = None;
    let result = job.inspect(confine).and_then(|job| match job {
        Job::Share {
            source,
            frames,
            width,
            height,
            fps,
            effort,
            hardware,
            cursor,
            media,
            clips,
            sound,
            bitrate,
            decodes,
        } => {
            let fps = fps.clamp(1, 60);
            // Before anything is captured: sound turned off never is.
            if let Some(sound) = sound {
                sound.apply();
            }
            if bitrate.is_some() {
                stream_connection::set_stream_bitrate(bitrate);
            }
            // The camera's settings and Share to a Browser, as the window
            // has them.
            crate::camera::from_env();
            let _web = crate::browser_share::serve_for_share();
            let media = media.and_then(|path| {
                stream_media::Mix::open(&path)
                    .inspect_err(|error| {
                        tracing::warn!(
                            error = format!("{error:#}"),
                            "sharing without BACKCORD's own media"
                        );
                    })
                    .ok()
                    .map(Arc::new)
            });
            let clips = crate::clips::Recorder::new(clips);
            recorder = Some(clips.clone());
            let sink = Sink {
                veil: None,
                showing: Showing::default(),
                writer: Writer::open(&frames)?,
                controls: received,
                server: None,
                sound: !matches!(source, Source::TestPattern | Source::Blank),
                video: None,
                fps,
                effort,
                hardware,
                decodes,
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
                cursor,
                recapture: false,
                media,
                prepared: None,
                unsent: 0,
                clips,
            };
            report(Report::Ready);
            match source {
                Source::TestPattern => test_pattern(sink, width, height, &stop, report),
                Source::Blank => blank(sink, &stop, report),
                source => capture_screen(source, sink, width, height, &stop, report),
            }
        }
        Job::Watch {
            server,
            frames,
            width,
            height,
            speakers,
            volume,
            clips,
            hardware,
        } => {
            let writer = Writer::open(&frames)?;
            report(Report::Ready);
            let clips = crate::clips::Recorder::new(clips);
            recorder = Some(clips.clone());
            let sound = Sound {
                speakers,
                volume: Arc::new(stream_audio::Volume::new(volume)),
                controls: received,
                clips,
                hardware,
            };
            let watched = watch(server, writer, (width, height), &sound, &stop, report);
            last_clips(sound.controls.try_iter(), &sound.clips);
            watched
        }
        Job::Play {
            file,
            size,
            frames,
            width,
            height,
            speakers,
            volume,
            media,
            hardware,
        } => {
            let writer = Writer::open(&frames)?;
            // With the frames open, it writes no other file: it gives up the
            // right to before it reads what someone sent.
            if OWN_PROCESS.load(Ordering::Relaxed) {
                crate::confine::play();
            }
            report(Report::Ready);
            let job = crate::video_player::Playing {
                path: file,
                size,
                width,
                height,
                sound: true,
                speakers,
                volume,
                media,
                hardware,
            };
            crate::video_player::play(job, writer, received, &stop, report)
        }
        Job::Glance {
            screens,
            windows,
            width,
            height,
            live,
        } => {
            report(Report::Ready);
            glance(&screens, &windows, width, height, live, &stop, report);
            Ok(())
        }
        Job::Rehearse {
            source,
            width,
            height,
            fps,
            effort,
            hardware,
            bitrate,
        } => {
            if bitrate.is_some() {
                stream_connection::set_stream_bitrate(bitrate);
            }
            report(Report::Ready);
            let how = (effort, hardware);
            rehearse(&source, (width, height), fps, how, &stop, report)
        }
        Job::Prove => {
            report(Report::Ready);
            crate::decode::proof::prove()
        }
    });
    // A clip still being saved is finished before the process goes.
    for outcome in recorder.iter().flat_map(|recorder| recorder.finish()) {
        report(Report::clipped(outcome));
    }
    report(Report::Ended {
        error: result.err().map(|error| format!("{error:#}")),
    });
}

/// Saves the clips asked for just before a stream was told to stop, whose
/// controls its loop didn't get to.
fn last_clips(controls: impl Iterator<Item = Control>, clips: &Arc<crate::clips::Recorder>) {
    for control in controls {
        match control {
            Control::ClipLength(seconds) => clips.set_seconds(seconds),
            Control::ClipWith { quality, voice } => {
                crate::clips::set_quality(quality);
                clips.give_voice(&voice);
            }
            Control::Clip(path) => clips.save(path),
            _ => {}
        }
    }
}

/// The largest frame shared at `resolution`: its lines, as "1080p" counts
/// them, as wide as a 32:9 screen at most. A wider screen than 16:9 (an
/// ultrawide, two side by side) keeps its lines rather than shrinking to
/// fit 16:9's width: 3840 by 1080 shared at 1080p stays so, where it went
/// out at 1920 by 540; a taller one fits the lines.
fn bounds(resolution: Resolution) -> (u32, u32) {
    let lines = match resolution {
        Resolution::P1080 => SHARE_HEIGHT,
        other => other.lines(),
    };
    (lines * 32 / 9, lines)
}

/// The size `width` by `height` takes when scaled down to fit `max_width`
/// by `max_height`, keeping its shape. Codecs want even sizes.
pub fn fit(width: u32, height: u32, max_width: u32, max_height: u32) -> (u32, u32) {
    let scale = f64::min(
        1.0,
        f64::min(
            f64::from(max_width) / f64::from(width.max(1)),
            f64::from(max_height) / f64::from(height.max(1)),
        ),
    );
    let even = |value: f64| ((value as u32) & !1).max(2);
    (
        even(f64::from(width) * scale),
        even(f64::from(height) * scale),
    )
}

/// Converts an I420 picture of `colours` into RGBA pixels of its size.
fn to_rgba(picture: &I420Buffer, pixels: &mut [u8], colours: Colours) {
    let (y, u, v) = picture.data();
    let (y_stride, u_stride, v_stride) = picture.strides();
    let (width, height) = (picture.width(), picture.height());
    if colours == Colours::Bt709 {
        let planes = crate::picture::I420 {
            width,
            height,
            y,
            u,
            v,
            strides: [y_stride, u_stride, v_stride],
        };
        planes.to_rgba_as(pixels, width, height, colours);
        return;
    }
    yuv_helper::i420_to_abgr(
        y,
        y_stride,
        u,
        u_stride,
        v,
        v_stride,
        pixels,
        width * 4,
        width as i32,
        height as i32,
    );
}

/// Pixels in a report as base64: a third bigger than they are, where JSON's
/// array of numbers would be up to four times.
mod base64_pixels {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(pixels: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&STANDARD.encode(pixels))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
        // base64 has nothing JSON escapes, so the line lends it as it is.
        let text = <&str>::deserialize(deserializer)?;
        STANDARD.decode(text).map_err(serde::de::Error::custom)
    }
}

/// Whether streams encode on the GPU where it has an encoder: Settings'
/// choice, on until the UI says.
static HARDWARE: AtomicBool = AtomicBool::new(true);

/// Encodes streams started from now on with the GPU's encoder, or not.
pub fn set_hardware_encoding(on: bool) {
    HARDWARE.store(on, Ordering::Relaxed);
}

/// Whether videos decode on the graphics card: not until the window says.
static HARDWARE_DECODING: Mutex<Option<bool>> = Mutex::new(Some(false));

/// Decodes streams watched, cameras and messages' videos opened from now on
/// on the graphics card, or not; with no choice, once the card has shown that
/// it decodes as the processor does ([`card_proved`]).
pub fn set_hardware_decoding(choice: Option<bool>) {
    *HARDWARE_DECODING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = choice;
    if choice.is_none() {
        crate::decode::proof::look();
    }
}

/// What [`set_hardware_decoding`] chose last, in this process.
fn decoding_choice() -> Option<bool> {
    *HARDWARE_DECODING
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Whether what's about to play may decode on the graphics card. Left to
/// BACKCORD, the first time asked has the card checked a little later.
pub(crate) fn hardware_decoding() -> bool {
    decoding_choice().unwrap_or_else(|| {
        crate::decode::proof::ask();
        card_proved()
    })
}

/// Whether nobody chose, so the graphics card's check decides.
#[cfg(windows)]
pub(crate) fn decoding_unchosen() -> bool {
    decoding_choice().is_none()
}

/// Whether this computer's graphics card, with its driver, passed BACKCORD's
/// check of its decoding; only Windows' cards are checked.
pub fn card_proved() -> bool {
    crate::decode::proof::proved()
}

/// The longest the graphics card's check takes before it counts as failed.
#[cfg(windows)]
const PROOF_WAIT: Duration = Duration::from_secs(30);

/// [`Control::Quality`] and [`Job::Share::cursor`] in a choice saved before
/// the cursor could be hidden.
fn cursor_shown() -> bool {
    true
}

/// How hard the encoder works at `quality`.
fn effort(quality: StreamQuality) -> Effort {
    if quality.high_quality {
        Effort::High
    } else {
        Effort::Light
    }
}

/// The job sharing `source` at `quality`, its frames for the UI at `frames`.
fn share_job(
    source: Source,
    frames: PathBuf,
    quality: StreamQuality,
    hardware: bool,
    media: Option<PathBuf>,
) -> Job {
    let ((width, height), fps) = if source == Source::Blank {
        ((BLANK_SIZE, BLANK_SIZE), 1)
    } else {
        (bounds(quality.resolution), quality.fps)
    };
    Job::Share {
        source,
        frames,
        width,
        height,
        fps,
        effort: effort(quality),
        hardware,
        cursor: quality.cursor,
        media,
        clips: crate::clips::length(),
        sound: Some(SharedSound::chosen()),
        bitrate: stream_connection::stream_bitrate(),
        decodes: hardware_decoding(),
    }
}

#[cfg(test)]
mod apart_tests;
#[cfg(test)]
mod tests;
