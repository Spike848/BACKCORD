//! Filming what is shared: a screen, window, camera or video file, and the
//! test pattern.

use super::*;

/// The longest a wait for a frame goes without looking whether to stop: a
/// blank stream's frames are a second apart.
const STOP_CHECK: Duration = Duration::from_millis(50);

/// Sleeps until the next frame is due, or returns false once told to stop.
fn next_frame(started: Instant, frame: u64, fps: u32, stop: &AtomicBool) -> bool {
    let due = started + Duration::from_secs(frame) / fps;
    while !stop.load(Ordering::Relaxed) {
        let wait = due.saturating_duration_since(Instant::now());
        if wait.is_zero() {
            return true;
        }
        std::thread::sleep(wait.min(STOP_CHECK));
    }
    false
}

/// Whether what's shared, `current`, is captured again for a change of
/// quality: its frames fit another size (`resized`), a camera films at
/// another rate (`paced`), or the pointer shows or hides (`cursor`). A
/// camera and a video file have no pointer, and the portal's dialog
/// (`portal`) would ask again what to share, so there it waits for the next
/// stream. A screen and a file take another rate as they are.
pub(super) fn captured_again(
    current: &Source,
    resized: bool,
    paced: bool,
    cursor: bool,
    portal: bool,
) -> bool {
    let camera = matches!(current, Source::Camera(_));
    resized
        || (paced && camera)
        || (cursor && !portal && !camera && !matches!(current, Source::File(_) | Source::Board))
}

/// Whether a shared file's picture due `at` goes out at `fps` a second at
/// most; `next` is when the next may, moved on when it does. A picture a
/// little early still goes, as files' times are rounded.
pub(super) fn paced(next: &mut Option<Instant>, at: Instant, fps: u32) -> bool {
    let interval = Duration::from_secs(1) / fps.max(1);
    let due = next.unwrap_or(at);
    if at + interval / 4 < due {
        return false;
    }
    *next = Some((due + interval).max(at));
    true
}

pub(super) fn test_pattern(
    mut sink: Sink,
    width: u32,
    height: u32,
    stop: &AtomicBool,
    report: &mut dyn FnMut(Report),
) -> Result<()> {
    let (width, height) = (width.min(640), height.min(360));
    report(Report::Sharing { width, height });
    let started = Instant::now();
    let mut frame = 0u64;
    let mut rgba = vec![0; (width * height * 4) as usize];
    let mut picture = I420Buffer::new(width, height);
    while next_frame(started, frame, sink.fps, stop) {
        let shift = (frame * 4) as u32;
        for (index, pixel) in rgba.chunks_exact_mut(4).enumerate() {
            let (x, y) = (index as u32 % width, index as u32 / width);
            let bar = ((x + shift) * 8 / width) % 8;
            let level = 255 - (y * 128 / height) as u8;
            let on = |bit: u32| if bar & bit != 0 { level } else { 32 };
            pixel.copy_from_slice(&[on(4), on(2), on(1), 255]);
        }
        let (y_stride, u_stride, v_stride) = picture.strides();
        let (y, u, v) = picture.data_mut();
        // libyuv names formats by their order in a little-endian word: its
        // ABGR is R, G, B, A in memory.
        yuv_helper::abgr_to_i420(
            &rgba,
            width * 4,
            y,
            y_stride,
            u,
            u_stride,
            v,
            v_stride,
            width as i32,
            height as i32,
        );
        sink.whole_frame(&mut picture, Instant::now())?;
        // Colour bars are all it shares.
        if sink.check(report)?.is_some() {
            sink.switched();
            report(Report::Shares {
                board: false,
                apart: false,
                another: false,
                done: sink.done(),
            });
        }
        frame += 1;
    }
    Ok(())
}

/// A blank stream's width and height: 2 by 2, the smallest picture H264
/// takes, as its colour comes in 2 by 2 blocks; one line can't be encoded.
pub(super) const BLANK_SIZE: u32 = 2;

/// Shares [`Source::Blank`]: the same black picture, at the sink's rate.
pub(super) fn blank(
    mut sink: Sink,
    stop: &AtomicBool,
    report: &mut dyn FnMut(Report),
) -> Result<()> {
    report(Report::Sharing {
        width: BLANK_SIZE,
        height: BLANK_SIZE,
    });
    let started = Instant::now();
    let mut frame = 0u64;
    let mut picture = I420Buffer::new(BLANK_SIZE, BLANK_SIZE);
    let (y, u, v) = picture.data_mut();
    // Black in the limited range video uses.
    y.fill(16);
    u.fill(128);
    v.fill(128);
    while next_frame(started, frame, sink.fps, stop) {
        sink.frame(&mut picture, Instant::now())?;
        sink.check_blank(report)?;
        frame += 1;
    }
    Ok(())
}

// libwebrtc asks the screen sharing portal over D-Bus through GIO, but
// webrtc-sys only compiles against its headers.
#[cfg(target_os = "linux")]
#[link(name = "gio-2.0")]
#[link(name = "gobject-2.0")]
#[link(name = "glib-2.0")]
unsafe extern "C" {
    fn g_main_context_iteration(
        context: *mut std::ffi::c_void,
        may_block: std::ffi::c_int,
    ) -> std::ffi::c_int;
}

/// Runs what's due on GLib's main context. The portal's D-Bus replies arrive
/// there, and nothing else runs it in this process: without this the
/// dialog never opens.
fn run_glib() {
    #[cfg(target_os = "linux")]
    // SAFETY: the default context; only the capture thread iterates it.
    while unsafe { g_main_context_iteration(std::ptr::null_mut(), 0) } != 0 {}
}

#[derive(Default)]
struct Captured {
    size: Option<(u32, u32)>,
    /// Capture stopped for good, or a frame couldn't be sent.
    failed: Option<String>,
    /// How far into itself a video file is, in milliseconds.
    place: u64,
    /// The last picture of a screen, window or board: sent again while its
    /// capturer gives the same frame, and what the next is converted into.
    picture: Option<I420Buffer>,
    /// Nobody sees the preview, or its tile may still grow: the last picture
    /// may be drawn there again ([`Sink::draw_again`]).
    undrawn: bool,
    /// The frame the last picture is of, whole and with nothing hidden in
    /// it; none where another has to be converted.
    frame: Option<Taken>,
    /// When a camera last gave a picture, or has to by; none for the rest,
    /// which give none, or the same again, while nothing moves.
    pictured: Option<Instant>,
    /// The last frame of a screen or window, while viewers may see a part
    /// of it ([`Control::View`]).
    kept: Option<Kept>,
    /// The last frame while the stream is paused and this is about to take
    /// another's place, where it can't be asked for one ([`portal_picks`]).
    waited: Option<I420Buffer>,
}

/// Which of its frames Windows' capturer gave. It gives the last one again as
/// long as nothing moves, 60 times a second, and puts each new one in the
/// other of its two buffers: the same place, with nothing marked as changed
/// in it and the pointer in it or out of it as before, is the same picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Taken {
    at: usize,
    size: (u32, u32),
    /// A pointer that leaves what's shared marks nothing.
    cursor: bool,
}

/// How long a camera shared may give no picture, once it filmed.
const CAMERA_STALLED: Duration = Duration::from_secs(5);

impl Captured {
    /// The picture of the frame `now`, `marked` where it changed: the last one
    /// if the frame is the same, or `convert`'s, given the last to write over.
    fn picture_of(
        &mut self,
        now: Option<Taken>,
        marked: bool,
        convert: impl FnOnce(Option<I420Buffer>) -> I420Buffer,
    ) -> I420Buffer {
        let same = !marked && now.is_some() && now == self.frame;
        self.frame = None;
        match self.picture.take() {
            Some(picture) if same => {
                // Counted beside those converted.
                backcord_discord::timing::record("unchanged frame", Duration::ZERO);
                picture
            }
            last => backcord_discord::timing::time("convert", || convert(last)),
        }
    }

    /// Keeps `picture`, just sent. It's `frame`'s where it has all of it;
    /// `bare` where nothing is hidden in the picture itself.
    fn keep(&mut self, picture: I420Buffer, frame: Option<Taken>, undrawn: bool, bare: bool) {
        self.frame = frame.filter(|_| bare);
        self.undrawn = undrawn;
        self.picture = Some(picture);
    }

    /// Draws the last picture in the preview if that still needs it.
    fn draw_again(&mut self, sink: &mut Sink) {
        if let Some(picture) = self.picture.as_mut().filter(|_| self.undrawn) {
            self.undrawn = sink.draw_again(picture);
            if !sink.showing.areas.is_empty() {
                // They may be hidden in it now.
                self.frame = None;
            }
        }
    }

    /// A camera unplugged says nothing: its pictures stop, and the stream
    /// stayed live on the last one.
    fn look(&mut self) {
        if self
            .pictured
            .is_some_and(|at| at.elapsed() >= CAMERA_STALLED)
        {
            self.failed
                .get_or_insert_with(|| "Your camera stopped giving pictures.".into());
        }
    }

    /// Sends the last frame kept again as viewers are moved to another part
    /// of it: a screen where nothing moves gives no other.
    fn turn(&mut self, sink: &Mutex<Sink>) {
        let Some(mut kept) = self.kept.take() else {
            return;
        };
        let mut sink = sink.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        sink.heed();
        let now = Instant::now();
        if let Some(view) = sink.showing.turned(now) {
            let mut picture = kept.picture(view);
            match sink.frame(&mut picture, now) {
                Ok(()) => self.size = Some((picture.width(), picture.height())),
                Err(error) => self.failed = Some(format!("{error:#}")),
            }
            let undrawn = sink.keeps(&picture);
            self.keep(picture, None, undrawn, false);
        }
        // Let go of once they're back to the whole.
        self.kept = sink.showing.viewing(now).then_some(kept);
    }
}

/// What was asked for in place of `current` couldn't be shared: it goes on.
fn stays(sink: &Mutex<Sink>, current: &Source, report: &mut dyn FnMut(Report)) {
    let mut sink = sink.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    // A board begun for it goes.
    sink.showing.shares(current);
    sink.switched();
    report(Report::Shares {
        board: *current == Source::Board,
        apart: current.apart(),
        another: false,
        done: sink.done(),
    });
}

pub(super) fn capture_screen(
    source: Source,
    sink: Sink,
    mut max_width: u32,
    mut max_height: u32,
    stop: &AtomicBool,
    report: &mut dyn FnMut(Report),
) -> Result<()> {
    let mut fps = sink.fps;
    let mut sink = sink;
    sink.sound_of(&source);
    let sink = Arc::new(Mutex::new(sink));
    // What's shared, to capture again at another quality.
    let mut current = source.clone();
    let mut capture = Capture::start(source, &sink, max_width, max_height, 0)?;
    // A screen, window or camera to share in its place, until it gives a
    // picture, and what it is.
    let mut switching: Option<(Capture, Source)> = None;
    let mut started = Instant::now();
    let mut frame = 0u64;
    let mut reported = None;
    while next_frame(started, frame, fps, stop) {
        run_glib();
        // Paused, a screen isn't even captured once its size is known; what
        // the portal gives is kept instead, as it can't be asked for anew.
        let known = capture.seen().size.is_some();
        let paused = sink
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .showing
            .paused();
        if !paused || !known || portal_picks() {
            capture.capture_frame();
        }
        if let Some((next, _)) = &mut switching {
            next.capture_frame();
        }
        frame += 1;
        // Late by more than a frame: carry on from now rather than catch
        // up in a burst, which shows as stutter.
        let due_now = (started.elapsed().as_secs_f64() * f64::from(fps)) as u64;
        if due_now > frame + 1 {
            frame = due_now;
        }
        let mut seen = capture.seen();
        seen.look();
        seen.turn(&sink);
        if seen.undrawn {
            // In this order, as the capturer takes them.
            let mut sink = sink.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            seen.draw_again(&mut sink);
        }
        if let Some(failure) = &seen.failed {
            bail!(if reported.is_none() && portal_picks() {
                "Screen sharing was cancelled, or this desktop has no screen sharing dialog."
                    .to_owned()
            } else {
                failure.clone()
            });
        }
        if seen.size != reported
            && let Some((width, height)) = seen.size
        {
            reported = seen.size;
            report(Report::Sharing { width, height });
        }
        drop(seen);
        if let Some((next, _)) = &switching {
            let mut seen = next.seen();
            seen.look();
            if let Some(failure) = &seen.failed {
                if matches!(current, Source::Camera(_)) && capture._camera.is_none() {
                    bail!(failure.clone());
                }
                tracing::info!(failure, "sharing the same screen or window");
                drop(seen);
                switching = None;
                stays(&sink, &current, report);
            } else if seen.size.is_some() {
                drop(seen);
                let (next, source) = switching.take().expect("switching");
                capture = next;
                let another = source != current;
                let waited = capture.seen().waited.take();
                // Discord shows what's shared now, and hears its sound.
                let mut sink = sink.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                sink.sound_of(&source);
                current = source;
                if another {
                    // Paused, what goes out first is of what's shared now.
                    sink.showing.held = waited;
                    sink.taken_over();
                }
                sink.switched();
                report(Report::Shares {
                    board: current == Source::Board,
                    apart: current.apart(),
                    another,
                    done: sink.done(),
                });
                if another && sink.streaming {
                    sink.preview_due = Some(Instant::now());
                }
            }
        }
        let (switch, requested, now_fps, recapture) = {
            let mut sink = sink.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            let switch = sink.check(report)?;
            let recapture = std::mem::take(&mut sink.recapture);
            (switch, sink.requested.take(), sink.fps, recapture)
        };
        let repaced = now_fps != fps;
        if repaced {
            // The new rate's frames are counted from now.
            fps = now_fps;
            started = Instant::now();
            frame = 0;
        }
        // Another quality: what's shared, captured again where that takes
        // it, unless something else takes its place anyway.
        let resized = requested.is_some_and(|size| size != (max_width, max_height));
        if let Some(size) = requested {
            (max_width, max_height) = size;
        }
        let asked = switch.is_some();
        let switch = switch.or_else(|| {
            // What takes its place already, if something does.
            captured_again(&current, resized, repaced, recapture, portal_picks()).then(|| {
                switching
                    .as_ref()
                    .map_or_else(|| current.clone(), |(_, next)| next.clone())
            })
        });
        if let Some(source) = switch {
            // A switch asked for while another waits replaces it.
            switching = None;
            // The same camera at another size: many can't be opened twice, so
            // the one filming closes first.
            if matches!(source, Source::Camera(_)) && source == current {
                capture._camera = None;
                capture.seen().pictured = None;
            }
            // A video file only captured at another size goes on from where
            // it is: it used to start over for everyone watching.
            let from = if !asked && source == current {
                capture.seen().place
            } else {
                0
            };
            match Capture::start(source.clone(), &sink, max_width, max_height, from) {
                Ok(next) => switching = Some((next, source)),
                // With the one filming closed there's nothing to go back to.
                Err(error) if matches!(current, Source::Camera(_)) && capture._camera.is_none() => {
                    return Err(error);
                }
                Err(error) => {
                    tracing::warn!(
                        error = format!("{error:#}"),
                        "sharing the same screen or window"
                    );
                    stays(&sink, &current, report);
                }
            }
        }
    }
    Ok(())
}

/// A video file streamed from disk, read as FFmpeg asks for it.
struct OnDisk(std::io::BufReader<std::fs::File>);

impl OnDisk {
    fn open(path: &std::path::Path) -> Result<Self> {
        let file = std::fs::File::open(path)
            .with_context(|| format!("could not read {}", path.display()))?;
        Ok(Self(std::io::BufReader::new(file)))
    }
}

impl std::io::Read for OnDisk {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        std::io::Read::read(&mut self.0, buffer)
    }
}

impl std::io::Seek for OnDisk {
    fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
        std::io::Seek::seek(&mut self.0, to)
    }
}

impl crate::video::Source for OnDisk {
    fn size(&mut self) -> Option<u64> {
        self.0.get_ref().metadata().ok().map(|file| file.len())
    }
}

/// Where the whiteboard's frames go, and the size they fit in.
type BoardPlace = (Arc<Mutex<Sink>>, (u32, u32));

/// A capturer sending a screen's, window's or camera's frames to the sink.
struct Capture {
    /// A screen's or window's, which gives a frame when asked.
    capturer: Option<livekit::webrtc::desktop_capturer::DesktopCapturer>,
    /// A camera's, which sends its frames from its own thread.
    _camera: Option<crate::camera::Camera>,
    /// A video file's, which plays on its own thread.
    _file: Option<FilePlayer>,
    /// The whiteboard's place, and the size its frames fit in.
    board: Option<BoardPlace>,
    captured: Arc<Mutex<Captured>>,
}

/// A video file shared: its thread, stopped and joined when dropped.
struct FilePlayer {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for FilePlayer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Capture {
    /// Starts capturing `source`, fitting its frames in `max_width` by
    /// `max_height`; where [`portal_picks`], a screen or window the system's
    /// dialog picks. A video file plays from `from`, in milliseconds.
    fn start(
        source: Source,
        sink: &Arc<Mutex<Sink>>,
        max_width: u32,
        max_height: u32,
        from: u64,
    ) -> Result<Self> {
        let cursor = sink
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .cursor;
        if let Source::Camera(id) = &source {
            return Self::camera(id, sink, max_width, max_height);
        }
        if source == Source::Board {
            return Ok(Self::board(sink, (max_width, max_height)));
        }
        if let Source::File(path) = &source {
            return Self::file(path, sink, max_width, max_height, from);
        }
        use livekit::webrtc::desktop_capturer::{
            CaptureError, DesktopCaptureSourceType, DesktopCapturer, DesktopCapturerOptions,
        };
        let portal = portal_picks();
        let kind = match source {
            // The system's screen sharing dialog picks a screen or window.
            // libwebrtc has the generic capturer only on Linux and macOS, and
            // `portal_picks` is false elsewhere.
            #[cfg(target_os = "linux")]
            _ if portal => DesktopCaptureSourceType::Generic,
            Source::Window(_) => DesktopCaptureSourceType::Window,
            _ => DesktopCaptureSourceType::Screen,
        };
        let mut options = DesktopCapturerOptions::new(kind);
        // Windows' capturers, and the portal's cursor mode (embedded or
        // left out) on Wayland, all follow it.
        options.set_include_cursor(cursor);
        let mut capturer = DesktopCapturer::new(options)
            .context("Screen sharing isn't available on this system.")?;
        let captured = Arc::new(Mutex::new(Captured::default()));
        let (into, seen) = (sink.clone(), captured.clone());
        let source = if portal {
            None
        } else {
            let mut listed = capturer.get_source_list().into_iter();
            let found = match source {
                Source::Display(id) | Source::Window(id) => listed.find(|listed| listed.id() == id),
                _ => listed.next(),
            };
            Some(found.context("That screen or window is gone.")?)
        };
        let mut scratch = Scratch::default();
        capturer.start_capture(source, move |result| {
            let mut seen = seen.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            match result {
                // A minimized window's frame, a pixel at most a side: no
                // encoder takes one, and what showed before stays.
                Ok(frame) if frame.width() < 2 || frame.height() < 2 => seen.frame = None,
                Ok(frame) => {
                    let captured = Instant::now();
                    let view = {
                        let mut sink = into.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                        sink.heed();
                        sink.showing.take_view(captured)
                    };
                    // At the whole nothing is copied, but where no other
                    // frame can be asked for.
                    let near = view.is_some_and(|view| view != View::WHOLE);
                    let size = (frame.width() as u32, frame.height() as u32);
                    // Said of this frame, on this thread.
                    let notes = webrtc_sys::desktop_capturer::ffi::last_frame_notes();
                    let given = (notes.wgc && !near).then(|| Taken {
                        at: frame.data().as_ptr() as usize,
                        size,
                        cursor: notes.cursor,
                    });
                    if !near && !portal {
                        seen.kept = None;
                    } else if view.is_some() {
                        let most = (max_width, max_height);
                        seen.kept.get_or_insert_default().take(
                            frame.data(),
                            frame.stride(),
                            size,
                            most,
                        );
                    }
                    let part = view
                        .filter(|_| near)
                        .and_then(|view| Some((view, seen.kept.take()?)));
                    let mut picture = match part {
                        Some((view, mut kept)) => {
                            let picture =
                                backcord_discord::timing::time("convert", || kept.picture(view));
                            seen.kept = Some(kept);
                            picture
                        }
                        None => seen.picture_of(given, notes.marked, |last| {
                            let most = (max_width, max_height);
                            picture_sent(
                                frame.data(),
                                frame.stride(),
                                size,
                                most,
                                &mut scratch,
                                last,
                            )
                        }),
                    };
                    let (taken, undrawn, bare) = {
                        let mut sink = into.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                        let taken = sink.frame(&mut picture, captured);
                        if portal && sink.showing.waits() {
                            let (width, height) = (picture.width(), picture.height());
                            seen.waited = Some(picture.scale(width as i32, height as i32));
                        }
                        let bare = sink.showing.areas.is_empty();
                        (taken, sink.keeps(&picture), bare)
                    };
                    match taken {
                        Ok(()) => seen.size = Some((picture.width(), picture.height())),
                        Err(error) => seen.failed = Some(format!("{error:#}")),
                    }
                    seen.keep(picture, given, undrawn, bare);
                }
                // While the dialog is open, or between frames.
                Err(CaptureError::Temporary) => {}
                Err(CaptureError::Permanent) => {
                    seen.failed
                        .get_or_insert_with(|| "Screen sharing stopped.".into());
                }
            }
        });
        Ok(Self {
            capturer: Some(capturer),
            _camera: None,
            _file: None,
            board: None,
            captured,
        })
    }

    /// Films with the camera `id` into the sink, at the stream's size and
    /// frame rate at most. Each picture goes into a buffer kept for the next.
    fn camera(id: &str, sink: &Arc<Mutex<Sink>>, max_width: u32, max_height: u32) -> Result<Self> {
        anyhow::ensure!(
            !crate::camera::gone_virtual(id),
            "No camera found. Connect one and try again."
        );
        let fps = sink
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .fps;
        // As long again for the first picture, which a camera takes a while
        // to give.
        let captured = Arc::new(Mutex::new(Captured {
            pictured: Some(Instant::now() + CAMERA_STALLED),
            ..Captured::default()
        }));
        let (into, seen) = (sink.clone(), captured.clone());
        let mut kept: Option<I420Buffer> = None;
        let camera = crate::camera::Camera::open_at(
            Some(id),
            (max_width, max_height, fps),
            Box::new(move |frame| {
                let captured = Instant::now();
                let size = (frame.width, frame.height);
                if kept
                    .as_ref()
                    .is_none_or(|picture| (picture.width(), picture.height()) != size)
                {
                    kept = Some(I420Buffer::new(frame.width, frame.height));
                }
                let picture = kept.as_mut().expect("made above");
                copy_planes(frame, picture);
                // The camera fits the stream already; an odd size, which
                // codecs can't take, loses a row or a column.
                let fitted = fit(size.0, size.1, max_width, max_height);
                let taken = if fitted == size {
                    into.lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .whole_frame(picture, captured)
                } else {
                    let mut scaled = backcord_discord::timing::time("convert", || {
                        picture.scale(fitted.0 as i32, fitted.1 as i32)
                    });
                    into.lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .whole_frame(&mut scaled, captured)
                };
                let mut seen = seen.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                match taken {
                    Ok(()) => {
                        seen.size = Some(fitted);
                        seen.pictured = seen.pictured.max(Some(captured));
                    }
                    Err(error) => seen.failed = Some(format!("{error:#}")),
                }
            }),
        )?;
        Ok(Self {
            capturer: None,
            _camera: Some(camera),
            _file: None,
            board: None,
            captured,
        })
    }

    /// Plays a video file into the stream: each picture when its time
    /// comes, fitted, and its sound into the stream's own media, which is
    /// all the stream hears; from `from` milliseconds in, then from the
    /// start again at its end.
    fn file(
        path: &std::path::Path,
        sink: &Arc<Mutex<Sink>>,
        max_width: u32,
        max_height: u32,
        mut from: u64,
    ) -> Result<Self> {
        // Read from disk as FFmpeg asks, not whole into memory: a film of
        // several gigabytes used to be read in full before it streamed.
        let data = OnDisk::open(path)?;
        let (width, height) = {
            let probe = crate::video::Video::try_open(data, false)
                .map_err(|why| anyhow::anyhow!("not a video BACKCORD can play ({why:?})"))?;
            let (width, height) = fit(probe.width, probe.height, max_width, max_height);
            (width & !1, height & !1)
        };
        anyhow::ensure!(width > 0 && height > 0, "the video has no picture");
        let (media, decodes) = {
            let sink = sink.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            (sink.media.clone(), sink.decodes)
        };
        let captured = Arc::new(Mutex::new(Captured::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let (into, seen, stopping) = (sink.clone(), captured.clone(), stop.clone());
        let path = path.to_owned();
        let thread = std::thread::Builder::new()
            .name("backcord-stream-file".into())
            .spawn(move || {
                let mut rgba = vec![0u8; width as usize * height as usize * 4];
                let mut picture = I420Buffer::new(width, height);
                // When the next picture may go, at the stream's frame rate.
                let mut next = None;
                while !stopping.load(Ordering::Relaxed) {
                    let Ok(mut video) = OnDisk::open(&path).and_then(|data| {
                        let cards = crate::decode::cards_for_files(decodes);
                        crate::video::Video::open_on(data, true, cards)
                            .map_err(|why| anyhow::anyhow!("{why:?}"))
                    }) else {
                        seen.lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner())
                            .failed = Some("the video stopped playing".into());
                        return;
                    };
                    let mut resampler = video.sound.map(|(rate, channels)| {
                        crate::video_player::Resampler::new(rate, channels)
                    });
                    video.shown_at(width, height);
                    // Only the first time through: it then starts over. A
                    // file that can't move there plays from its start.
                    let skipped = std::mem::take(&mut from);
                    let skipped = if skipped > 0 && video.seek(skipped).is_ok() {
                        skipped
                    } else {
                        0
                    };
                    let now = Instant::now();
                    let started = now
                        .checked_sub(Duration::from_millis(skipped))
                        .unwrap_or(now);
                    let mut played_any = false;
                    // The file's sound, resampled, until its time comes: it
                    // can lead or trail its pictures in the file by more than
                    // the 250 ms the mix holds, so it's handed over as it
                    // plays rather than as it's read.
                    let mut sound: std::collections::VecDeque<(Option<u64>, Vec<f32>)> =
                        std::collections::VecDeque::new();
                    let pour = |sound: &mut std::collections::VecDeque<(Option<u64>, Vec<f32>)>| {
                        let Some(media) = &media else {
                            sound.clear();
                            return;
                        };
                        while sound.front().is_some_and(|(time, _)| {
                            time.is_none_or(|ms| {
                                started + Duration::from_millis(ms) <= Instant::now()
                            })
                        }) {
                            if let Some((_, samples)) = sound.pop_front() {
                                media.push(stream_media::Lane::SharedFile, samples.into_iter());
                            }
                        }
                    };
                    while !stopping.load(Ordering::Relaxed) {
                        match video.decode() {
                            Ok(crate::video::Next::Picture(time)) => {
                                // It moved to a keyframe before where it
                                // goes on.
                                if time.is_some_and(|ms| ms < skipped) {
                                    continue;
                                }
                                // Waits for the picture's time, handing the
                                // sound over as it falls due meanwhile.
                                if let Some(due) =
                                    time.map(|ms| started + Duration::from_millis(ms))
                                {
                                    while let Some(wait) =
                                        due.checked_duration_since(Instant::now())
                                        && !wait.is_zero()
                                        && !stopping.load(Ordering::Relaxed)
                                    {
                                        pour(&mut sound);
                                        std::thread::sleep(wait.min(SOUND_STEP));
                                    }
                                }
                                pour(&mut sound);
                                if let Some(ms) = time {
                                    seen.lock()
                                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                                        .place = ms;
                                }
                                let fps = into
                                    .lock()
                                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                                    .fps;
                                let at = time.map_or_else(Instant::now, |ms| {
                                    started + Duration::from_millis(ms)
                                });
                                if !paced(&mut next, at, fps) {
                                    continue;
                                }
                                if video.picture(&mut rgba, width, height).is_err() {
                                    continue;
                                }
                                rgba_sent(&mut rgba, &mut picture);
                                let taken = into
                                    .lock()
                                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                                    .whole_frame(&mut picture, Instant::now());
                                let mut seen =
                                    seen.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                                match taken {
                                    Ok(()) => seen.size = Some((width, height)),
                                    Err(error) => seen.failed = Some(format!("{error:#}")),
                                }
                                played_any = true;
                            }
                            Ok(crate::video::Next::Sound(time)) => {
                                if time.is_some_and(|ms| ms < skipped) {
                                    continue;
                                }
                                if let (Some(resampler), Some(_)) = (resampler.as_mut(), &media) {
                                    let heard = video.sound();
                                    resampler.follow(heard.rate, heard.channels);
                                    sound.push_back((time, resampler.run(heard.samples)));
                                    pour(&mut sound);
                                    // Sound going on long after the last
                                    // picture isn't all read at once.
                                    while time.is_some_and(|ms| {
                                        started + Duration::from_millis(ms)
                                            > Instant::now() + SOUND_AHEAD
                                    }) && !stopping.load(Ordering::Relaxed)
                                    {
                                        std::thread::sleep(SOUND_STEP);
                                        pour(&mut sound);
                                    }
                                }
                            }
                            Ok(crate::video::Next::End) | Err(_) => break,
                        }
                    }
                    // The sound still to come plays out before the file
                    // starts again.
                    while !sound.is_empty() && !stopping.load(Ordering::Relaxed) {
                        pour(&mut sound);
                        std::thread::sleep(SOUND_STEP);
                    }
                    // Its last picture shows for its time too. A file of one
                    // picture, started over at once, had none due the next
                    // time through, and the stream ended as if it couldn't
                    // play.
                    while let Some(wait) =
                        next.and_then(|next: Instant| next.checked_duration_since(Instant::now()))
                        && !wait.is_zero()
                        && !stopping.load(Ordering::Relaxed)
                    {
                        std::thread::sleep(wait.min(SOUND_STEP));
                    }
                    if !played_any {
                        // It opened, but no picture came: it can't play.
                        if !stopping.load(Ordering::Relaxed) {
                            seen.lock()
                                .unwrap_or_else(|poisoned| poisoned.into_inner())
                                .failed = Some("the video stopped playing".into());
                        }
                        return;
                    }
                }
            })
            .context("could not start playing the video")?;
        Ok(Self {
            capturer: None,
            _camera: None,
            _file: Some(FilePlayer {
                stop,
                thread: Some(thread),
            }),
            board: None,
            captured,
        })
    }

    /// The whiteboard, its frames fitting `most`.
    fn board(sink: &Arc<Mutex<Sink>>, most: (u32, u32)) -> Self {
        sink.lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .showing
            .start_board();
        Self {
            capturer: None,
            _camera: None,
            _file: None,
            board: Some((sink.clone(), most)),
            captured: Arc::default(),
        }
    }

    /// Asks a screen's or window's capturer for a frame, or the whiteboard
    /// for one if it changed; a camera sends its own.
    fn capture_frame(&mut self) {
        if let Some(capturer) = &mut self.capturer {
            capturer.capture_frame();
        }
        let Some((sink, most)) = &self.board else {
            return;
        };
        // In this order, as the capturer takes them.
        let mut seen = self.seen();
        let mut sink = sink.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        match sink.board_frame(*most, seen.size.is_none()) {
            Some(Ok(picture)) => {
                seen.size = Some((picture.width(), picture.height()));
                let undrawn = sink.keeps(&picture);
                seen.keep(picture, None, undrawn, false);
            }
            Some(Err(error)) => seen.failed = Some(format!("{error:#}")),
            None => {}
        }
    }

    fn seen(&self) -> std::sync::MutexGuard<'_, Captured> {
        self.captured
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Copies a camera's picture into `picture`, of the same size.
fn copy_planes(frame: &crate::picture::I420<'_>, picture: &mut I420Buffer) {
    let (width, height) = (frame.width as usize, frame.height as usize);
    let (chroma_width, chroma_height) = (width.div_ceil(2), height.div_ceil(2));
    let (y_stride, u_stride, v_stride) = picture.strides();
    let into_strides = [y_stride, u_stride, v_stride];
    let (y, u, v) = picture.data_mut();
    for (plane, (from, into)) in [(frame.y, y), (frame.u, u), (frame.v, v)]
        .into_iter()
        .enumerate()
    {
        let (width, height) = if plane == 0 {
            (width, height)
        } else {
            (chroma_width, chroma_height)
        };
        let rows = from
            .chunks(frame.strides[plane] as usize)
            .zip(into.chunks_mut(into_strides[plane] as usize));
        for (from, into) in rows.take(height) {
            into[..width].copy_from_slice(&from[..width]);
        }
    }
}

/// Puts `rgba`, a picture of `picture`'s size, into it in the colours of a
/// stream of its height. `rgba` is spent: BT.709's has its red and blue
/// swapped on the way.
pub(super) fn rgba_sent(rgba: &mut [u8], picture: &mut I420Buffer) {
    let colours = Colours::of_stream(picture.height());
    rgba_in(rgba, picture, colours);
}

/// [`rgba_sent`], in these colours.
pub(super) fn rgba_in(rgba: &mut [u8], picture: &mut I420Buffer, colours: Colours) {
    let (width, height) = (picture.width(), picture.height());
    let strides = picture.strides();
    let (y, u, v) = picture.data_mut();
    if colours == Colours::Bt709 {
        for pixel in rgba.chunks_exact_mut(4) {
            pixel.swap(0, 2);
        }
        crate::picture::argb_to_h420(
            rgba,
            width * 4,
            (width, height),
            &mut Vec::new(),
            (y, u, v),
            strides,
            width,
            height,
        );
        return;
    }
    // libyuv's ABGR is R, G, B, A in memory.
    yuv_helper::abgr_to_i420(
        rgba,
        width * 4,
        y,
        strides.0,
        u,
        strides.1,
        v,
        strides.2,
        width as i32,
        height as i32,
    );
}

/// What a frame passes through on its way to the size it's sent at, kept
/// frame to frame.
#[derive(Default)]
struct Scratch {
    /// Scaled, still B, G, R, A, where it's sent in BT.709's colours.
    bgra: Vec<u8>,
    /// Converted at its own size, where it's sent smaller in BT.601's.
    whole: Option<I420Buffer>,
}

/// `last` to write a picture of this size over, or a new buffer.
fn buffer(last: Option<I420Buffer>, size: (u32, u32)) -> I420Buffer {
    last.filter(|last| (last.width(), last.height()) == size)
        .unwrap_or_else(|| I420Buffer::new(size.0, size.1))
}

/// A captured frame, B, G, R, A of `source` size with rows `stride` bytes
/// apart, as it's sent: scaled down to fit `most`, in the colours of a stream
/// of its height, in `last`'s buffer where that has its size. BT.709 is
/// scaled in ARGB and converted at the size sent.
fn picture_sent(
    pixels: &[u8],
    stride: u32,
    source: (u32, u32),
    most: (u32, u32),
    scratch: &mut Scratch,
    last: Option<I420Buffer>,
) -> I420Buffer {
    let (width, height) = fit(source.0, source.1, most.0, most.1);
    if Colours::of_stream(height) == Colours::Bt601 {
        if (width, height) == source {
            return picture_in(pixels, stride, buffer(last, source));
        }
        let whole = picture_in(pixels, stride, buffer(scratch.whole.take(), source));
        return scratch
            .whole
            .insert(whole)
            .scale(width as i32, height as i32);
    }
    let mut picture = buffer(last, (width, height));
    let strides = picture.strides();
    crate::picture::argb_to_h420(
        pixels,
        stride,
        source,
        &mut scratch.bgra,
        picture.data_mut(),
        strides,
        width,
        height,
    );
    picture
}

/// A captured frame as an I420 picture of its size, in BT.601's colours.
pub(super) fn picture_of(frame: &livekit::webrtc::desktop_capturer::DesktopFrame) -> I420Buffer {
    let (width, height) = (frame.width().max(1) as u32, frame.height().max(1) as u32);
    picture_in(frame.data(), frame.stride(), I420Buffer::new(width, height))
}

/// B, G, R, A `pixels` of `picture`'s size, in it in BT.601's colours.
fn picture_in(pixels: &[u8], stride: u32, mut picture: I420Buffer) -> I420Buffer {
    let (width, height) = (picture.width(), picture.height());
    let (y_stride, u_stride, v_stride) = picture.strides();
    let (y, u, v) = picture.data_mut();
    // libyuv's ARGB is B, G, R, A in memory, as the capturer's frames are.
    yuv_helper::argb_to_i420(
        pixels,
        stride,
        y,
        y_stride,
        u,
        u_stride,
        v,
        v_stride,
        width as i32,
        height as i32,
    );
    picture
}

#[cfg(test)]
mod tests {
    use super::*;

    /// B, G, R, A noise of `size`, another for each `seed`, with rows some
    /// bytes longer than the picture's.
    fn noise(size: (u32, u32), seed: u32) -> (Vec<u8>, u32) {
        let stride = size.0 * 4 + 64;
        let pixels = (0..stride * size.1)
            .map(|at| ((at ^ seed).wrapping_mul(2_654_435_761) >> 15) as u8)
            .collect();
        (pixels, stride)
    }

    fn grey(luma: u8) -> I420Buffer {
        let mut picture = I420Buffer::new(640, 360);
        let (y, u, v) = picture.data_mut();
        y.fill(luma);
        u.fill(128);
        v.fill(128);
        picture
    }

    /// A screen where nothing moves was converted again 60 times a second;
    /// anything that may have changed in it still is.
    #[test]
    fn only_a_frame_that_changed_is_converted_again() {
        let mut seen = Captured::default();
        let first = Taken {
            at: 0x1000,
            size: (640, 360),
            cursor: true,
        };
        // Whether this frame was converted, and what goes out.
        let mut give = |now: Option<Taken>, marked: bool, bare: bool, luma: u8| {
            let mut converted = false;
            let picture = seen.picture_of(now, marked, |_| {
                converted = true;
                grey(luma)
            });
            let sent = picture.data().0[0];
            seen.keep(picture, now, false, bare);
            (converted, sent)
        };
        assert_eq!(give(Some(first), false, true, 1), (true, 1));
        for _ in 0..60 {
            assert_eq!(give(Some(first), false, true, 2), (false, 1), "still");
        }
        assert_eq!(give(Some(first), true, true, 3), (true, 3), "pointer moved");
        assert_eq!(give(Some(first), false, true, 4), (false, 3));
        let left = Taken {
            cursor: false,
            ..first
        };
        assert_eq!(give(Some(left), false, true, 5), (true, 5), "pointer left");
        assert_eq!(give(Some(first), false, true, 6), (true, 6), "it's back");
        let next = Taken {
            at: 0x2000,
            ..first
        };
        assert_eq!(give(Some(next), false, true, 7), (true, 7), "a new frame");
        let larger = Taken {
            size: (800, 600),
            ..next
        };
        assert_eq!(give(Some(larger), false, true, 8), (true, 8));
        // A picture with an area hidden in it is no picture of the frame.
        assert_eq!(give(Some(larger), true, false, 9), (true, 9));
        assert_eq!(give(Some(larger), false, true, 10), (true, 10));
        // Nor is a part of it, and another capturer's says nothing.
        assert_eq!(give(None, false, true, 11), (true, 11));
        assert_eq!(give(None, false, true, 12), (true, 12));
        assert_eq!(give(Some(larger), false, true, 13), (true, 13));
        assert_eq!(give(Some(larger), false, true, 14), (false, 13));
    }

    /// Written over the last picture, a frame is the same to the last byte as
    /// in a buffer of its own, at every size and in both matrices.
    #[test]
    fn a_picture_over_the_last_is_the_same_as_a_new_one() {
        let source = (800, 600);
        for most in [(800, 600), (640, 480), (480, 360), (320, 240)] {
            let mut scratch = Scratch::default();
            let mut last = None;
            for seed in 0..3 {
                let (pixels, stride) = noise(source, seed);
                let new =
                    picture_sent(&pixels, stride, source, most, &mut Scratch::default(), None);
                let over = picture_sent(&pixels, stride, source, most, &mut scratch, last.take());
                assert!(over.data() == new.data(), "{most:?}");
                last = Some(over);
            }
        }
        // The size of what's shared changed: another buffer.
        let (pixels, stride) = noise((320, 240), 9);
        let picture = picture_sent(
            &pixels,
            stride,
            (320, 240),
            (800, 600),
            &mut Scratch::default(),
            Some(grey(16)),
        );
        assert_eq!((picture.width(), picture.height()), (320, 240));
    }

    /// The picture sent again for a still screen is as it was filmed, however
    /// the last one went out: blurred, or under this account's camera.
    #[test]
    fn a_picture_sent_leaves_as_it_was_filmed() {
        let frames = Frames::create(PREVIEW_WIDTH, PREVIEW_HEIGHT).unwrap();
        let (mut sink, controls) = super::super::showing::tests::sink(&frames);
        let filmed = Frames::create(64, 36).unwrap();
        let mut writer = Writer::open(&filmed.path().unwrap()).unwrap();
        writer.write(64, 36, |pixels| pixels[..64 * 36 * 4].fill(255));
        let inset = Inset {
            corner: Corner::BottomRight,
            percent: 25,
        };
        let shown = Control::Camera(Some((filmed.path().unwrap(), inset)));
        let mut picture = grey(90);
        for control in [shown, Control::Blur(true), Control::Blur(false)] {
            controls.send(control).unwrap();
            sink.previewed = None;
            sink.frame(&mut picture, Instant::now()).unwrap();
            assert!(picture.data() == grey(90).data());
        }
    }

    /// The page faults this process took so far.
    fn page_faults() -> u32 {
        #[cfg(windows)]
        {
            use windows::Win32::System::{
                ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
                Threading::GetCurrentProcess,
            };
            let mut counters = PROCESS_MEMORY_COUNTERS::default();
            let size = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
            // SAFETY: this process's pseudo handle, and a struct of the size
            // given for the function to fill.
            let read = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size) };
            read.map_or(0, |()| counters.PageFaultCount)
        }
        #[cfg(not(windows))]
        0
    }

    /// What a 1440p screen shared at 1080p costs a frame, converted into a new
    /// buffer each, into the last one, and not at all while nothing moves.
    #[test]
    #[ignore = "a measurement, on the GPU where there is one"]
    fn measure_stream_frame() {
        const FRAMES: u32 = 600;
        let (source, most) = ((2560, 1440), (SHARE_WIDTH, SHARE_HEIGHT));
        let screens = [noise(source, 1), noise(source, 2)];
        for (what, moves, reuses) in [
            ("moving, a new buffer each", true, false),
            ("moving, over the last", true, true),
            ("still", false, true),
        ] {
            let mut encoder = Encoder::new(
                Codec::H264,
                most.0,
                most.1,
                60,
                9000,
                Effort::Light,
                true,
                Colours::Bt709,
            )
            .unwrap();
            let mut seen = Captured::default();
            let mut scratch = Scratch::default();
            let (mut converting, mut encoding) = (Duration::ZERO, Duration::ZERO);
            let faults = page_faults();
            for frame in 0..FRAMES {
                let screen = if moves { frame as usize % 2 } else { 0 };
                let (pixels, stride) = &screens[screen];
                let now = Some(Taken {
                    at: screen,
                    size: source,
                    cursor: false,
                });
                let started = Instant::now();
                let picture = seen.picture_of(now, false, |last| {
                    let last = last.filter(|_| reuses);
                    picture_sent(pixels, *stride, source, most, &mut scratch, last)
                });
                converting += started.elapsed();
                let started = Instant::now();
                encoder
                    .encode_i420(&picture, u64::from(frame) * encode::CLOCK / 60, false)
                    .unwrap();
                encoding += started.elapsed();
                seen.keep(picture, now, false, true);
            }
            let each = |spent: Duration| spent.as_secs_f64() * 1000.0 / f64::from(FRAMES);
            eprintln!(
                "{what}: convert {:.2} ms, encode {:.2} ms ({}), {:.1} page faults a frame",
                each(converting),
                each(encoding),
                encoder.engine(),
                f64::from(page_faults().wrapping_sub(faults)) / f64::from(FRAMES),
            );
        }
    }
}
