//! Small pictures of the screens and windows to pick from.

use super::*;

/// How long [`glance`] waits for a picture of a screen that isn't black,
/// before showing the last it took, or none.
const GLANCE_WAIT: Duration = Duration::from_millis(1500);

/// The least a live [`glance`] rests between its rounds, and how many times
/// what a round took: many windows, or a slow capture, come less often.
const GLANCE_REST: Duration = Duration::from_millis(1500);
const GLANCE_SHARE: u32 = 2;

/// The first build of Windows whose capture goes without the yellow frame.
const UNFRAMED_BUILD: u32 = 20348;

/// Whether the system draws a frame round a window as it's captured, as
/// Windows 10 does: pictures taken again and again would make it blink.
pub(super) fn capture_is_framed() -> bool {
    let build = backcord_discord::game_detection::system_build;
    cfg!(windows) && build().is_none_or(|build| build < UNFRAMED_BUILD)
}

/// A picture for the share menu: its size and pixels.
pub(super) type Glanced = (u32, u32, Vec<u8>);

/// Takes a picture of each of `screens`, as [`Job::Glance`] asks. A screen
/// that gives none goes without, and the rest still come.
pub(super) fn glance(
    screens: &[u64],
    windows: &[u64],
    max_width: u32,
    max_height: u32,
    live: bool,
    stop: &AtomicBool,
    report: &mut dyn FnMut(Report),
) {
    let all = screens
        .iter()
        .map(|&id| (id, false))
        .chain(windows.iter().map(|&id| (id, true)))
        .collect();
    let mut take = |id: u64, window: bool, first: bool| -> Result<Option<Glanced>> {
        let picture = glance_at(id, window, stop)?;
        // A window minimized since comes black: what it showed stays.
        let Some(mut picture) = picture.filter(|picture| first || !is_black(picture)) else {
            return Ok(None);
        };
        let (width, height) = fit(picture.width(), picture.height(), max_width, max_height);
        if (width, height) != (picture.width(), picture.height()) {
            picture = picture.scale(width as i32, height as i32);
        }
        let mut rgba = vec![0; (width * height * 4) as usize];
        to_rgba(&picture, &mut rgba, Colours::Bt601);
        Ok(Some((width, height, rgba)))
    };
    glance_rounds(all, live.then_some(GLANCE_REST), stop, &mut take, report);
}

/// Reports a picture of each of `all`, a screen or a window by its id, as
/// `take` takes it, told whether it's its first; then again after a `rest`,
/// if any, until `stop`, only those that look different from their last. One
/// that can't be taken is let go.
pub(super) fn glance_rounds(
    mut all: Vec<(u64, bool)>,
    rest: Option<Duration>,
    stop: &AtomicBool,
    take: &mut dyn FnMut(u64, bool, bool) -> Result<Option<Glanced>>,
    report: &mut dyn FnMut(Report),
) {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut last = std::collections::HashMap::new();
    let mut first = true;
    loop {
        let began = Instant::now();
        all.retain(|&(id, window)| {
            if stop.load(Ordering::Relaxed) {
                return true;
            }
            match take(id, window, first) {
                Ok(Some((width, height, rgba))) => {
                    let mut hasher = DefaultHasher::new();
                    rgba.hash(&mut hasher);
                    let look = hasher.finish();
                    if last.insert((id, window), look) != Some(look) {
                        report(Report::Screen {
                            id,
                            window,
                            width,
                            height,
                            rgba,
                        });
                    }
                    true
                }
                Ok(None) => {
                    if first {
                        tracing::info!(id, "no picture of the screen came");
                    }
                    true
                }
                Err(error) => {
                    tracing::warn!(id, "no picture of the screen: {error:#}");
                    false
                }
            }
        });
        let Some(rest) = rest.filter(|_| !all.is_empty()) else {
            return;
        };
        first = false;
        let until = Instant::now() + rest.max(began.elapsed() * GLANCE_SHARE);
        while Instant::now() < until {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        if stop.load(Ordering::Relaxed) {
            return;
        }
    }
}

/// A picture of the screen, or the `window`, listed by `id`, at its own
/// size.
pub(super) fn glance_at(id: u64, window: bool, stop: &AtomicBool) -> Result<Option<I420Buffer>> {
    use livekit::webrtc::desktop_capturer::{
        CaptureError, DesktopCaptureSourceType, DesktopCapturer, DesktopCapturerOptions,
    };
    let kind = if window {
        DesktopCaptureSourceType::Window
    } else {
        DesktopCaptureSourceType::Screen
    };
    let mut capturer = DesktopCapturer::new(DesktopCapturerOptions::new(kind))
        .context("Screen sharing isn't available on this system.")?;
    let source = capturer
        .get_source_list()
        .into_iter()
        .find(|listed| listed.id() == id)
        .context("That screen is gone.")?;
    // The last picture taken, and whether capture stopped for good.
    let taken = Arc::new(Mutex::new((None::<I420Buffer>, false)));
    let into = taken.clone();
    capturer.start_capture(Some(source), move |result| {
        let mut taken = into.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        match result {
            Ok(frame) => taken.0 = Some(picture_of(&frame)),
            Err(CaptureError::Temporary) => {}
            Err(CaptureError::Permanent) => taken.1 = true,
        }
    });
    // A screen's first picture can come black, before the system has
    // drawn it for the capturer; a window minimized stays black, and isn't
    // waited for as long.
    let deadline = Instant::now() + if window { GLANCE_WAIT / 3 } else { GLANCE_WAIT };
    loop {
        capturer.capture_frame();
        let mut taken = taken
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let lit = taken.0.as_ref().is_some_and(|picture| !is_black(picture));
        if lit || taken.1 || Instant::now() >= deadline || stop.load(Ordering::Relaxed) {
            return Ok(taken.0.take());
        }
        drop(taken);
        std::thread::sleep(Duration::from_millis(50));
    }
}
