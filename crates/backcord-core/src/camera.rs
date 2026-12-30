//! Cameras: listing them, and capturing one for a call or a Go Live stream.
//! Linux and Windows capture with libwebrtc's capture module
//! (`native/camera.cc`), through V4L2 and DirectShow, which converts each
//! frame into the same two I420 buffers.
//!
//! `BACKCORD_CAMERA_TEST_PATTERN=1` adds a camera that films moving colour bars,
//! for tests and screenshots on machines without a camera, and
//! `BACKCORD_CAMERA_TEST_DELAY_MS` makes it as slow to open as a real one.

use std::{
    pin::Pin,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc::TryRecvError,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use anyhow::{Result, bail};

use crate::{picture::I420, voice::Device};

/// The largest picture captured, and how often: 720p at 30 a second, as
/// Discord's client films without Nitro and LiveKit's default camera does.
/// Tiles in a call show less than this; the encoder sends this much.
pub const WIDTH: u32 = 1280;
pub const HEIGHT: u32 = 720;
pub const FPS: u32 = 30;

/// Virtual Camera: a picture or GIF sent in place of the camera, by its
/// file, while one is chosen.
static VIRTUAL: std::sync::RwLock<Option<std::path::PathBuf>> = std::sync::RwLock::new(None);

/// Sends `file` in place of any camera from the next time one opens, or
/// the cameras again.
pub fn set_virtual(file: Option<std::path::PathBuf>) {
    *VIRTUAL
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = file;
}

/// Whether a file is sent in place of any camera.
pub fn is_virtual() -> bool {
    virtual_file().is_some()
}

fn virtual_file() -> Option<std::path::PathBuf> {
    VIRTUAL
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

/// The Virtual Camera's id in [`list`].
const VIRTUAL_CAMERA: &str = "virtual-camera";

/// Whether `id` is the Virtual Camera, which has no file (any more): a
/// share of it films nothing, rather than another camera.
pub fn gone_virtual(id: &str) -> bool {
    id == VIRTUAL_CAMERA && virtual_file().is_none()
}

/// How a stream worker sharing a camera hears of the Virtual Camera's file
/// and of Camera Image, which the window sets in its own process.
const VIRTUAL_ENV: &str = "BACKCORD_VIRTUAL_CAMERA";
const IMAGE_ENV: &str = "BACKCORD_CAMERA_IMAGE";
/// The cameras' own looks, as JSON: each camera's id and its look as kept.
const LOOKS_ENV: &str = "BACKCORD_CAMERA_LOOKS";

/// What [`from_env`] reads in a stream worker started with these variables.
pub fn for_worker() -> Vec<(&'static str, std::ffi::OsString)> {
    let mut set = Vec::new();
    if let Some(file) = virtual_file() {
        set.push((VIRTUAL_ENV, file.into_os_string()));
    }
    let (exposure, saturation) = crate::camera_image::get();
    set.push((IMAGE_ENV, format!("{exposure} {saturation}").into()));
    let own = crate::camera_image::own();
    if !own.is_empty() {
        set.push((LOOKS_ENV, looks_written(&own).into()));
    }
    set
}

type Looks = std::collections::BTreeMap<String, crate::camera_image::Look>;

/// The cameras' own looks as a worker is told them, and read back.
fn looks_written(looks: &Looks) -> String {
    let written: serde_json::Map<_, _> = looks
        .iter()
        .map(|(id, look)| (id.clone(), look.written().into()))
        .collect();
    serde_json::Value::Object(written).to_string()
}

fn looks_read(written: &str) -> Looks {
    let kept: std::collections::BTreeMap<String, String> =
        serde_json::from_str(written).unwrap_or_default();
    kept.into_iter()
        .filter_map(|(id, look)| Some((id, crate::camera_image::Look::read(&look)?)))
        .collect()
}

/// A stream worker: the camera's settings as the window that started it
/// had them.
pub fn from_env() {
    if let Some(file) = std::env::var_os(VIRTUAL_ENV) {
        set_virtual(Some(file.into()));
    }
    if let Ok(image) = std::env::var(IMAGE_ENV)
        && let Some((exposure, saturation)) = image.split_once(' ')
        && let (Ok(exposure), Ok(saturation)) = (exposure.parse(), saturation.parse())
    {
        crate::camera_image::set(exposure, saturation);
    }
    if let Ok(looks) = std::env::var(LOOKS_ENV) {
        crate::camera_image::set_own(looks_read(&looks));
    }
}

/// The camera that films when `id` is the one chosen, among those `listed`:
/// the Virtual Camera while it has a file, else the one chosen, or the first
/// where it isn't there.
pub fn filming<'d>(id: Option<&str>, listed: &'d [Device]) -> Option<&'d Device> {
    let find = |id: &str| listed.iter().find(|device| device.id == id);
    let sent_instead = is_virtual().then(|| find(VIRTUAL_CAMERA)).flatten();
    sent_instead
        .or_else(|| id.and_then(find))
        .or_else(|| listed.first())
}

/// `sink`, given the pictures of the camera `id` as they're shown and sent.
fn changed(id: &str, sink: Sink) -> Sink {
    // Camera Image: the camera's crop, exposure and saturation, on every
    // picture. Hide My Eyes: the eyes covered, before that.
    crate::hide_eyes::hiding(crate::camera_image::adjusting(id, sink))
}

/// One of the virtual camera's pictures, as I420 planes, and how long it shows.
struct Still {
    width: u32,
    height: u32,
    y: Vec<u8>,
    u: Vec<u8>,
    v: Vec<u8>,
    shows: Duration,
}

impl Still {
    /// What its planes take in memory.
    fn bytes(&self) -> usize {
        self.y.len() + self.u.len() + self.v.len()
    }
}

/// The most memory a GIF's stills take: 64 MB, about 46 frames at 720p,
/// 600 at 360p. It used to keep up to 600 frames whatever their size,
/// which at 1080p came to 1.9 GB.
const STILLS_BYTES: usize = 64 << 20;

/// The items of `items` until they've taken `most` bytes by `size`,
/// always the first; the first error ends it.
fn within<T, E>(
    items: impl Iterator<Item = std::result::Result<T, E>>,
    size: impl Fn(&T) -> usize,
    most: usize,
) -> std::result::Result<Vec<T>, E> {
    let mut kept = Vec::new();
    let mut taken = 0;
    for item in items {
        let item = item?;
        taken += size(&item);
        if taken > most && !kept.is_empty() {
            break;
        }
        kept.push(item);
    }
    Ok(kept)
}

/// `rgba` as I420, its sides made even, by BT.601's limited range.
fn still(rgba: &image::RgbaImage, shows: Duration) -> Still {
    let width = rgba.width() & !1;
    let height = rgba.height() & !1;
    let (mut y, mut u, mut v) = (
        vec![0u8; (width * height) as usize],
        vec![0u8; (width / 2 * height / 2) as usize],
        vec![0u8; (width / 2 * height / 2) as usize],
    );
    let luma = |[r, g, b, _]: [u8; 4]| {
        (16.0 + 0.257 * f32::from(r) + 0.504 * f32::from(g) + 0.098 * f32::from(b)) as u8
    };
    for row in 0..height {
        for column in 0..width {
            y[(row * width + column) as usize] = luma(rgba.get_pixel(column, row).0);
        }
    }
    for row in 0..height / 2 {
        for column in 0..width / 2 {
            let [r, g, b, _] = rgba.get_pixel(column * 2, row * 2).0;
            let (r, g, b) = (f32::from(r), f32::from(g), f32::from(b));
            let at = (row * (width / 2) + column) as usize;
            u[at] = (128.0 - 0.148 * r - 0.291 * g + 0.439 * b).clamp(0.0, 255.0) as u8;
            v[at] = (128.0 + 0.439 * r - 0.368 * g - 0.071 * b).clamp(0.0, 255.0) as u8;
        }
    }
    Still {
        width,
        height,
        y,
        u,
        v,
        shows,
    }
}

/// The pictures of `file`: a GIF's frames, else the one picture, fitted
/// within `size`.
fn stills(file: &std::path::Path, size: Size) -> Result<Vec<Still>> {
    use image::AnimationDecoder;
    let fit = |picture: image::RgbaImage| -> image::RgbaImage {
        let (width, height) = (picture.width(), picture.height());
        // A side of one pixel can't be made even: it's doubled below.
        if width <= size.0 && height <= size.1 && width >= 2 && height >= 2 {
            return picture;
        }
        let scale = (f64::from(size.0) / f64::from(width))
            .min(f64::from(size.1) / f64::from(height))
            .min(1.0);
        image::imageops::resize(
            &picture,
            ((f64::from(width) * scale) as u32).max(2),
            ((f64::from(height) * scale) as u32).max(2),
            image::imageops::FilterType::Triangle,
        )
    };
    let gif = file
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("gif"));
    if gif {
        let reader = std::io::BufReader::new(std::fs::File::open(file)?);
        // Each frame becomes its still as it's decoded, so the full
        // canvases never pile up.
        let frames = image::codecs::gif::GifDecoder::new(reader)?
            .into_frames()
            .map(|frame| {
                frame.map(|frame| {
                    let (numerator, denominator) = frame.delay().numer_denom_ms();
                    let shows =
                        Duration::from_millis(u64::from(numerator / denominator.max(1)).max(20));
                    still(&fit(frame.into_buffer()), shows)
                })
            });
        let stills = within(frames, Still::bytes, STILLS_BYTES)?;
        if !stills.is_empty() {
            return Ok(stills);
        }
    }
    let picture = image::open(file)?.to_rgba8();
    Ok(vec![still(
        &fit(picture),
        Duration::from_millis(1000 / u64::from(FPS)),
    )])
}

/// The test pattern's id and name, and its size.
const TEST_PATTERN: &str = "test-pattern";
const TEST_PATTERN_SIZE: (u32, u32) = (640, 360);

/// What a camera's pictures go to, on the camera's own thread. The planes
/// last until it returns.
pub type Sink = Box<dyn FnMut(&I420<'_>) + Send>;

/// The largest picture a camera gives, and how many a second: width,
/// height, frames.
pub type Size = (u32, u32, u32);

fn test_pattern() -> bool {
    std::env::var_os("BACKCORD_CAMERA_TEST_PATTERN").is_some_and(|value| value != "0")
}

/// Held while a camera opens, through its first picture, or closes: one at
/// a time. A camera chosen while another was still opening started opening
/// beside it, the opening given up still running on its blocking thread, and
/// the device opened twice came back "in use", the camera off.
static OPENING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// How long a camera that opened has to give its first picture.
const FIRST_PICTURE: Duration = Duration::from_secs(10);

/// A camera opening for a call, until its first picture: see
/// [`Camera::start`].
pub type Opening = Option<Pin<Box<dyn Future<Output = Result<Camera>> + Send>>>;

/// The camera opened, or never while none is opening.
pub async fn opened(opening: &mut Opening) -> Result<Camera> {
    match opening {
        Some(opening) => opening.await,
        None => std::future::pending().await,
    }
}

/// The cameras on this system, without opening any of them.
pub fn list() -> Vec<Device> {
    let mut devices = vec![];
    if virtual_file().is_some() {
        devices.push(Device {
            id: VIRTUAL_CAMERA.into(),
            name: "Virtual Camera (BACKCORD)".into(),
        });
    }
    if test_pattern() {
        devices.push(Device {
            id: TEST_PATTERN.into(),
            name: "Test pattern".into(),
        });
    }
    #[cfg(any(target_os = "linux", windows))]
    native::list(&mut devices);
    devices
}

/// Why a camera didn't open where Windows' privacy settings refuse it.
#[cfg(windows)]
const REFUSED: &str = "Windows doesn't let desktop apps use your camera. Turn it on in Windows Settings, under Privacy & security, Camera.";

/// libwebrtc's capture module, through `native/camera.cc`.
#[cfg(any(target_os = "linux", windows))]
mod native {
    use std::ffi::{CStr, CString, c_char, c_int, c_void};

    use anyhow::{Context, Result, bail};

    use super::{Sink, Size};
    use crate::{
        picture::{I420, RawPicture},
        voice::Device,
    };

    #[repr(C)]
    struct RawCamera {
        _private: [u8; 0],
    }

    type RawSink = extern "C" fn(user: *mut c_void, picture: *const RawPicture);

    type RawEach = extern "C" fn(user: *mut c_void, name: *const c_char, id: *const c_char);

    /// camera.cc's `backcord_camera_mode`.
    #[repr(C)]
    struct RawMode {
        width: c_int,
        height: c_int,
        fps: c_int,
        mjpeg: c_int,
        format: *const c_char,
    }

    type RawChoose = extern "C" fn(
        modes: *const RawMode,
        count: c_int,
        width: c_int,
        height: c_int,
        fps: c_int,
    ) -> c_int;

    /// Picks the device's mode with [`super::choose_mode`], and logs it.
    extern "C" fn choose(
        modes: *const RawMode,
        count: c_int,
        width: c_int,
        height: c_int,
        fps: c_int,
    ) -> c_int {
        if modes.is_null() || count <= 0 {
            return -1;
        }
        // SAFETY: camera.cc passes `count` modes, whose format names are
        // static strings, for this call.
        let raw = unsafe { std::slice::from_raw_parts(modes, count as usize) };
        let listed: Vec<super::Mode> = raw
            .iter()
            .map(|mode| super::Mode {
                width: mode.width.max(0) as u32,
                height: mode.height.max(0) as u32,
                fps: mode.fps.max(0) as u32,
                mjpeg: mode.mjpeg != 0,
            })
            .collect();
        let wanted = (width.max(0) as u32, height.max(0) as u32, fps.max(0) as u32);
        let Some(index) = super::choose_mode(&listed, wanted) else {
            return -1;
        };
        let mode = &listed[index];
        let format = raw[index].format;
        let format = if format.is_null() {
            "?".into()
        } else {
            // SAFETY: a static, terminated string, as above.
            unsafe { CStr::from_ptr(format) }.to_string_lossy()
        };
        tracing::info!(
            width = mode.width,
            height = mode.height,
            fps = mode.fps,
            %format,
            modes = listed.len(),
            asked = ?wanted,
            "camera capture format"
        );
        index as c_int
    }

    unsafe extern "C" {
        fn backcord_camera_list(each: RawEach, user: *mut c_void);
        fn backcord_camera_open(
            id: *const c_char,
            width: c_int,
            height: c_int,
            fps: c_int,
            choose: RawChoose,
            frame: RawSink,
            user: *mut c_void,
        ) -> *mut RawCamera;
        fn backcord_camera_close(camera: *mut RawCamera);
        #[cfg(test)]
        pub(super) fn backcord_camera_limit_range(bytes: *mut u8, count: usize, chroma: c_int);
    }

    extern "C" fn listed(user: *mut c_void, name: *const c_char, id: *const c_char) {
        // SAFETY: `user` is the list being filled, and both strings are
        // terminated, for this call.
        let devices = unsafe { &mut *user.cast::<Vec<Device>>() };
        let text = |chars| {
            // SAFETY: both strings are terminated, as above.
            unsafe { CStr::from_ptr(chars) }
                .to_string_lossy()
                .into_owned()
        };
        devices.push(Device {
            id: text(id),
            name: text(name),
        });
    }

    /// Adds each camera, from one look at the devices: each look opens
    /// every video device the system has.
    pub(super) fn list(devices: &mut Vec<Device>) {
        // SAFETY: the list outlives the call, which calls back only during it.
        unsafe { backcord_camera_list(listed, std::ptr::from_mut(devices).cast()) };
    }

    /// Whether Windows' privacy settings keep desktop apps from the camera:
    /// turned off for the device, for this person's apps, or for their
    /// desktop apps, each kept as "Deny". Asked only once a camera didn't
    /// open, to say why.
    #[cfg(windows)]
    fn refused_by_windows() -> bool {
        use windows::{
            Win32::{
                Foundation::ERROR_SUCCESS,
                System::Registry::{
                    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW,
                },
            },
            core::{PCWSTR, w},
        };
        let denied = |root: HKEY, key: PCWSTR| {
            let mut value = [0u16; 16];
            let mut size = std::mem::size_of_val(&value) as u32;
            // SAFETY: the key and name are terminated, and at most `size`
            // bytes are written to `value`; a longer one is an error.
            let status = unsafe {
                RegGetValueW(
                    root,
                    key,
                    w!("Value"),
                    RRF_RT_REG_SZ,
                    None,
                    Some(value.as_mut_ptr().cast()),
                    Some(&mut size),
                )
            };
            let said = value.split(|unit| *unit == 0).next().unwrap_or_default();
            status == ERROR_SUCCESS && String::from_utf16_lossy(said) == "Deny"
        };
        let apps = w!(
            "Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\webcam"
        );
        let desktop_apps = w!(
            "Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\webcam\\NonPackaged"
        );
        denied(HKEY_LOCAL_MACHINE, apps)
            || denied(HKEY_CURRENT_USER, apps)
            || denied(HKEY_CURRENT_USER, desktop_apps)
    }

    /// A camera filming through the module until dropped.
    pub(super) struct Camera {
        raw: *mut RawCamera,
        /// Where the module sends pictures; it must outlive the camera.
        _sink: Box<Sink>,
    }

    // SAFETY: the camera is only opened and closed through this handle, from
    // whichever thread holds it; pictures arrive on the module's own thread.
    unsafe impl Send for Camera {}

    extern "C" fn deliver(user: *mut c_void, picture: *const RawPicture) {
        // SAFETY: `user` is the camera's boxed sink, alive until the camera
        // closes, which waits for its thread; the planes last for this call.
        let sink = unsafe { &mut *user.cast::<Sink>() };
        // SAFETY: the picture and its planes last for this call, as above.
        if let Some(picture) = unsafe { picture.as_ref().and_then(|raw| I420::from_raw(raw)) } {
            sink(&picture);
        }
    }

    impl Camera {
        pub(super) fn open(id: &str, (width, height, fps): Size, sink: Sink) -> Result<Self> {
            let id = CString::new(id).context("not a camera id")?;
            let mut sink = Box::new(sink);
            let user = std::ptr::from_mut::<Sink>(sink.as_mut()).cast::<c_void>();
            // SAFETY: the id is terminated, and `user` stays boxed until the
            // camera closes.
            let raw = unsafe {
                backcord_camera_open(
                    id.as_ptr(),
                    width as c_int,
                    height as c_int,
                    fps as c_int,
                    choose,
                    deliver,
                    user,
                )
            };
            if raw.is_null() {
                #[cfg(windows)]
                if refused_by_windows() {
                    bail!("{}", super::REFUSED);
                }
                bail!("Could not start your camera. It may be in use by another app.");
            }
            Ok(Self { raw, _sink: sink })
        }
    }

    impl Drop for Camera {
        fn drop(&mut self) {
            // SAFETY: opened by backcord_camera_open and closed once; no picture
            // arrives after this returns, so the sink can go.
            unsafe { backcord_camera_close(self.raw) };
        }
    }
}

/// One of a camera's modes: its size, its most frames a second (0 when
/// the device doesn't say), and whether it comes as MJPEG.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Mode {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub mjpeg: bool,
}

/// The mode to film `wanted` (most width, height, frames a second) in, by
/// its index: the sharpest picture first, as Discord's client films. A mode
/// films smoothly at 30 a second, or at the rate asked when that's less;
/// among those, the most lines up to those asked, then the most frames up
/// to those asked, then the most pixels once scaled down to fit (so
/// 1280×720 over a 4:3 960×720), then the fewest before (the least to scale
/// away), then a
/// raw format over MJPEG, which a webcam compresses. So a camera asked for
/// 1080p at 60 that films 60 only at 640×480 films 1080p at 30 rather than
/// a blurry picture oftener. None of no modes.
pub(crate) fn choose_mode(modes: &[Mode], (width, height, fps): Size) -> Option<usize> {
    let fps = fps.max(1);
    let smooth = fps.min(30);
    let rank = |mode: &Mode| {
        let rate = if mode.fps == 0 {
            fps
        } else {
            mode.fps.min(fps)
        };
        let pixels = u64::from(mode.width) * u64::from(mode.height);
        // What's left once scaled down to fit, as camera.cc scales.
        let scale = (f64::from(width) / f64::from(mode.width))
            .min(f64::from(height) / f64::from(mode.height))
            .min(1.0);
        let fitted =
            (f64::from(mode.width) * scale) as u64 * (f64::from(mode.height) * scale) as u64;
        (
            rate >= smooth,
            mode.height.min(height),
            rate,
            fitted,
            std::cmp::Reverse(pixels),
            !mode.mjpeg,
        )
    };
    modes
        .iter()
        .enumerate()
        .filter(|(_, mode)| mode.width > 0 && mode.height > 0)
        .max_by_key(|(_, mode)| rank(mode))
        .map(|(index, _)| index)
}

/// A camera filming until dropped.
#[derive(Default)]
pub struct Camera {
    #[cfg(target_os = "linux")]
    _native: Option<native::Camera>,
    /// The thread that films, told to stop through the flag: the test
    /// pattern's, or on Windows the one holding the native camera.
    thread: Option<(Arc<AtomicBool>, JoinHandle<()>)>,
}

impl Camera {
    /// Starts filming with the camera `id`, or the first one, sending its
    /// pictures to `sink`, at a call's size: [`WIDTH`] by [`HEIGHT`] at
    /// [`FPS`].
    pub fn open(id: Option<&str>, sink: Sink) -> Result<Self> {
        Self::open_at(id, (WIDTH, HEIGHT, FPS), sink)
    }

    /// As [`Self::open`], with pictures at most `size`: a camera filming
    /// larger is scaled down to fit. The test pattern keeps its own size.
    pub fn open_at(id: Option<&str>, size: Size, sink: Sink) -> Result<Self> {
        // Hardening's Allow camera: refused, it isn't opened at all.
        if let Some(why) = crate::hardening::refusal(crate::hardening::Device::Camera) {
            bail!(why);
        }
        if let Some(file) = virtual_file() {
            return Self::virtual_camera(&file, size, changed(VIRTUAL_CAMERA, sink));
        }
        let devices = list();
        let Some(device) = filming(id, &devices) else {
            bail!("No camera found. Connect one and try again.");
        };
        let sink = changed(&device.id, sink);
        if device.id == TEST_PATTERN {
            let delay = std::env::var("BACKCORD_CAMERA_TEST_DELAY_MS").ok();
            if let Some(delay) = delay.and_then(|delay| delay.parse().ok()) {
                std::thread::sleep(Duration::from_millis(delay));
            }
            return Ok(Self::pattern(sink));
        }
        Self::native(&device.id, size, sink)
    }

    /// Opens the camera `id`, or the first, as [`Self::open_at`] does, but on a
    /// blocking thread, once `replaced` has closed there and no other camera
    /// is still opening ([`OPENING`]). Resolves when the first picture has
    /// gone to `sink`, which can be a while after the camera opens. Dropped
    /// before that, it closes the camera.
    pub async fn start(
        replaced: Option<Self>,
        id: Option<String>,
        size: Size,
        mut sink: Sink,
    ) -> Result<Self> {
        let (first, came) = tokio::sync::oneshot::channel();
        let mut first = Some(first);
        let sink: Sink = Box::new(move |picture| {
            sink(picture);
            if let Some(first) = first.take() {
                let _ = first.send(());
            }
        });
        let gate = OPENING.lock().await;
        // The gate goes back with the camera, so one dropped here, the
        // opening given up, has closed before the next opens.
        let (camera, gate) = tokio::task::spawn_blocking(move || {
            drop(replaced);
            (Self::open_at(id.as_deref(), size, sink), gate)
        })
        .await?;
        let camera = camera?;
        // The sink lasts as long as the camera, so this ends with a picture,
        // or with a camera that opened and films nothing.
        if tokio::time::timeout(FIRST_PICTURE, came).await.is_err() {
            tokio::task::spawn_blocking(move || {
                drop(camera);
                drop(gate);
            });
            bail!("Could not start your camera.");
        }
        drop(gate);
        Ok(camera)
    }

    /// Closes the camera on a blocking thread: on Windows its thread is
    /// joined, which leaves DirectShow and took hundreds of milliseconds on
    /// the call's loop. The next camera to open waits for it. Off a Tokio
    /// runtime, it closes here.
    pub fn close(self) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let gate = OPENING.try_lock().ok();
        runtime.spawn_blocking(move || {
            drop(self);
            drop(gate);
        });
    }

    #[cfg(target_os = "linux")]
    fn native(id: &str, size: Size, sink: Sink) -> Result<Self> {
        Ok(Self {
            _native: Some(native::Camera::open(id, size, sink)?),
            thread: None,
        })
    }

    /// DirectShow's objects live in a COM apartment that the module joins
    /// on the thread opening the camera, and leaves on the one closing it.
    /// A thread of the camera's own does both, so no other thread's COM
    /// apartment is joined or left by mistake.
    #[cfg(windows)]
    fn native(id: &str, size: Size, sink: Sink) -> Result<Self> {
        let id = id.to_owned();
        let (opened, result) = std::sync::mpsc::sync_channel(1);
        let camera = Self::spawn(move |stop| {
            let camera = match native::Camera::open(&id, size, sink) {
                Ok(camera) => camera,
                Err(error) => {
                    let _ = opened.send(Err(error));
                    return;
                }
            };
            let _ = opened.send(Ok(()));
            while !stop.load(Ordering::Acquire) {
                std::thread::park();
            }
            drop(camera);
        })?;
        match result.recv() {
            Ok(Ok(())) => Ok(camera),
            Ok(Err(error)) => Err(error),
            Err(_) => bail!("Could not start your camera."),
        }
    }

    #[cfg(not(any(target_os = "linux", windows)))]
    fn native(_: &str, _: Size, _: Sink) -> Result<Self> {
        bail!("Cameras work on Linux and Windows for now.")
    }

    /// Runs `film` on the camera's thread until it returns; it's told to
    /// stop through the flag, and woken if parked.
    fn spawn(film: impl FnOnce(&AtomicBool) + Send + 'static) -> std::io::Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let thread = std::thread::Builder::new()
            .name("backcord-camera".into())
            .spawn(move || film(&stopped))?;
        Ok(Self {
            #[cfg(target_os = "linux")]
            _native: None,
            thread: Some((stop, thread)),
        })
    }

    /// Virtual Camera: films `file`'s pictures, a GIF's in turn, again and
    /// again, at least 15 a second so a still one keeps the call's video going.
    fn virtual_camera(file: &std::path::Path, size: Size, mut sink: Sink) -> Result<Self> {
        let stills = stills(file, size)
            .map_err(|error| anyhow::anyhow!("Couldn't read the Virtual Camera's file: {error}"))?;
        let film = move |stopped: &AtomicBool| {
            let mut next = Instant::now();
            'filming: loop {
                for still in &stills {
                    let until = next + still.shows;
                    while Instant::now() < until {
                        if stopped.load(Ordering::Relaxed) {
                            break 'filming;
                        }
                        sink(&I420 {
                            width: still.width,
                            height: still.height,
                            y: &still.y,
                            u: &still.u,
                            v: &still.v,
                            strides: [still.width, still.width / 2, still.width / 2],
                        });
                        let wait = until
                            .saturating_duration_since(Instant::now())
                            .min(Duration::from_millis(66));
                        std::thread::sleep(wait);
                    }
                    next = until;
                }
            }
        };
        Ok(Self::spawn(film)?)
    }

    /// Films moving colour bars at 30 frames a second.
    fn pattern(mut sink: Sink) -> Self {
        let film = move |stopped: &AtomicBool| {
            let (width, height) = TEST_PATTERN_SIZE;
            let chroma = (width / 2 * height / 2) as usize;
            let (mut y, u, v) = (
                vec![0u8; (width * height) as usize],
                vec![128u8; chroma],
                vec![128u8; chroma],
            );
            let started = Instant::now();
            let mut frame = 0u32;
            while !stopped.load(Ordering::Relaxed) {
                let due = started + Duration::from_secs(u64::from(frame)) / FPS;
                if let Some(wait) = due.checked_duration_since(Instant::now()) {
                    std::thread::sleep(wait);
                }
                // Grey bars sliding across, with a bright block bouncing
                // over them, so a still picture shows as one.
                for (row, line) in y.chunks_exact_mut(width as usize).enumerate() {
                    for (column, luma) in line.iter_mut().enumerate() {
                        *luma = 40 + (((column as u32 + frame * 4) / 80) % 6 * 30) as u8;
                        let block = (frame * 6) % (width - 80);
                        if (column as u32).wrapping_sub(block) < 80 && (row as u32) % 120 < 80 {
                            *luma = 235;
                        }
                    }
                }
                let picture = I420 {
                    width,
                    height,
                    y: &y,
                    u: &u,
                    v: &v,
                    strides: [width, width / 2, width / 2],
                };
                sink(&picture);
                frame += 1;
            }
        };
        Self::spawn(film).unwrap_or_default()
    }
}

/// A camera filming for a preview in the window until dropped. It opens and
/// closes on a thread of its own, so a slow driver never holds the window.
pub struct Preview {
    /// Whether it opened, or why it didn't; none while it opens.
    opened: Arc<OnceLock<std::result::Result<(), String>>>,
    /// Tells the thread to close it, with [`OPENING`] held for that when it
    /// was free, so the camera opening next waits.
    close: std::sync::mpsc::Sender<Option<tokio::sync::MutexGuard<'static, ()>>>,
}

/// Told as a [`Preview`]'s camera opened, or couldn't.
static SETTLED: tokio::sync::Notify = tokio::sync::Notify::const_new();

/// Waits for a [`Preview`]'s camera to have opened or failed to; at once if
/// one did since the last wait.
pub async fn preview_settled() {
    SETTLED.notified().await;
}

impl Preview {
    /// Starts opening the camera `id`, or the first, once no other camera
    /// is opening or closing, at a call's size.
    pub fn open(id: Option<String>, sink: Sink) -> Self {
        let opened = Arc::new(OnceLock::new());
        let (close, closed) = std::sync::mpsc::channel();
        let telling = opened.clone();
        let film = move || {
            let gate = OPENING.blocking_lock();
            // Closed before its turn came: it never opens.
            if !matches!(closed.try_recv(), Err(TryRecvError::Empty)) {
                return;
            }
            let camera = match Camera::open(id.as_deref(), sink) {
                Ok(camera) => camera,
                Err(error) => {
                    let _ = telling.set(Err(error.to_string()));
                    SETTLED.notify_one();
                    return;
                }
            };
            let _ = telling.set(Ok(()));
            SETTLED.notify_one();
            // Closed while it opened, it closes before the next opens.
            let gate = if matches!(closed.try_recv(), Err(TryRecvError::Empty)) {
                drop(gate);
                closed.recv().ok().flatten()
            } else {
                Some(gate)
            };
            drop(camera);
            drop(gate);
        };
        let spawned = std::thread::Builder::new()
            .name("backcord-camera-preview".into())
            .spawn(film);
        if let Err(error) = spawned {
            tracing::warn!(%error, "could not start a camera's thread");
            let _ = opened.set(Err("Could not start your camera.".to_owned()));
        }
        Self { opened, close }
    }

    /// Whether it's still opening.
    pub fn opening(&self) -> bool {
        self.opened.get().is_none()
    }

    /// Why it couldn't open, if it couldn't.
    pub fn failed(&self) -> Option<&str> {
        self.opened.get()?.as_ref().err().map(String::as_str)
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        // Only once its thread is past taking the lock itself: held here
        // before that, it would wait for it without end.
        let gate = matches!(self.opened.get(), Some(Ok(())))
            .then(|| OPENING.try_lock().ok())
            .flatten();
        let _ = self.close.send(gate);
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        if let Some((stop, thread)) = self.thread.take() {
            stop.store(true, Ordering::Release);
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(width: u32, height: u32, fps: u32, mjpeg: bool) -> Mode {
        Mode {
            width,
            height,
            fps,
            mjpeg,
        }
    }

    #[test]
    fn a_camera_films_720p_at_30_when_it_can() {
        // A typical USB webcam: raw only small, MJPEG up to 1080p.
        let modes = [
            mode(640, 480, 30, false),
            mode(1280, 720, 10, false),
            mode(640, 480, 60, true),
            mode(960, 720, 30, true),
            mode(1280, 720, 30, true),
            mode(1920, 1080, 30, true),
        ];
        let chosen = |wanted| choose_mode(&modes, wanted).map(|index| modes[index]);
        assert_eq!(chosen((1280, 720, 30)), Some(mode(1280, 720, 30, true)));
        // 60 a second only at 480p: 720p's sharpness wins over the rate.
        assert_eq!(chosen((1280, 720, 60)), Some(mode(1280, 720, 30, true)));
        // The source at 60, as saved: the tallest that films smoothly.
        assert_eq!(chosen((3840, 2160, 60)), Some(mode(1920, 1080, 30, true)));
        assert_eq!(chosen((1920, 1080, 30)), Some(mode(1920, 1080, 30, true)));
        // Smaller asked: the widest picture once scaled down to fit.
        assert_eq!(chosen((854, 480, 30)), Some(mode(1280, 720, 30, true)));
        assert_eq!(chosen((640, 480, 30)), Some(mode(640, 480, 30, false)));
        assert_eq!(choose_mode(&[], (1280, 720, 30)), None);
    }

    #[test]
    fn a_raw_mode_wins_over_mjpeg_at_the_same_size_and_rate() {
        let modes = [mode(1280, 720, 30, true), mode(1280, 720, 30, false)];
        assert_eq!(choose_mode(&modes, (1280, 720, 30)), Some(1));
        // A camera that can't film 720p smoothly films its sharpest smooth mode.
        let modes = [mode(1280, 720, 5, false), mode(640, 360, 30, false)];
        assert_eq!(choose_mode(&modes, (1280, 720, 30)), Some(1));
        // One that doesn't say its rate is taken at the rate asked.
        let modes = [mode(640, 360, 30, false), mode(1280, 720, 0, false)];
        assert_eq!(choose_mode(&modes, (1280, 720, 30)), Some(1));
    }

    #[test]
    fn a_worker_is_told_each_cameras_look() {
        let looks: Looks = [
            (
                "\\\\?\\usb#vid \"one\"".to_owned(),
                crate::camera_image::Look {
                    zoom: 150,
                    exposure: -10,
                    ..Default::default()
                },
            ),
            ("two".to_owned(), crate::camera_image::Look::default()),
        ]
        .into();
        assert_eq!(looks_read(&looks_written(&looks)), looks);
        assert_eq!(looks_read("nothing"), Looks::new());
    }

    #[test]
    fn the_camera_chosen_films_or_else_the_first() {
        let device = |id: &str| Device {
            id: id.into(),
            name: id.into(),
        };
        let listed = [device("a"), device("b")];
        let films = |id| filming(id, &listed).map(|device| device.id.as_str());
        assert_eq!(films(Some("b")), Some("b"));
        assert_eq!(films(Some("gone")), Some("a"));
        assert_eq!(films(None), Some("a"));
        assert_eq!(filming(Some("b"), &[]), None);
    }

    #[test]
    fn the_test_pattern_films_until_dropped() {
        // SAFETY: tests that read this variable all set it the same way.
        unsafe { std::env::set_var("BACKCORD_CAMERA_TEST_PATTERN", "1") };
        assert!(list().iter().any(|device| device.id == TEST_PATTERN));
        let (frames, received) = std::sync::mpsc::channel();
        let camera = Camera::open(
            Some(TEST_PATTERN),
            Box::new(move |picture| {
                let _ = frames.send((picture.width, picture.height, picture.y[0]));
            }),
        )
        .unwrap();
        let first = received.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!((first.0, first.1), TEST_PATTERN_SIZE);
        drop(camera);
        while received.try_recv().is_ok() {}
        std::thread::sleep(Duration::from_millis(100));
        assert!(received.try_recv().is_err(), "stopped");
    }

    #[test]
    fn a_preview_films_off_the_windows_thread_until_dropped() {
        // SAFETY: tests that read this variable all set it the same way.
        unsafe { std::env::set_var("BACKCORD_CAMERA_TEST_PATTERN", "1") };
        let (frames, received) = std::sync::mpsc::channel();
        let preview = Preview::open(
            Some(TEST_PATTERN.into()),
            Box::new(move |picture| {
                let _ = frames.send(picture.width);
            }),
        );
        let first = received.recv_timeout(Duration::from_secs(10));
        assert_eq!(first, Ok(TEST_PATTERN_SIZE.0));
        assert_eq!(preview.failed(), None);
        drop(preview);
        // The sink goes with the camera, once its thread closed it.
        let started = Instant::now();
        while received.recv_timeout(Duration::from_secs(5)).is_ok() {
            assert!(started.elapsed() < Duration::from_secs(5), "still films");
        }
    }

    #[test]
    fn a_virtual_cameras_smallest_picture_still_films() {
        let folder = std::env::temp_dir().join("backcord-tiny-camera");
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("tiny.png");
        image::RgbaImage::new(1, 1).save(&file).unwrap();
        let made = stills(&file, (WIDTH, HEIGHT, FPS)).unwrap();
        assert_eq!((made[0].width, made[0].height), (2, 2));
        let _ = std::fs::remove_dir_all(folder);
    }

    #[tokio::test]
    async fn starting_ends_with_the_first_picture() {
        // SAFETY: tests that read this variable all set it the same way.
        unsafe { std::env::set_var("BACKCORD_CAMERA_TEST_PATTERN", "1") };
        let pictures = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = pictures.clone();
        let sink: Sink = Box::new(move |_| {
            counted.fetch_add(1, Ordering::Relaxed);
        });
        let camera = Camera::start(None, Some(TEST_PATTERN.into()), (WIDTH, HEIGHT, FPS), sink)
            .await
            .unwrap();
        assert!(pictures.load(Ordering::Relaxed) >= 1);
        // Another replaces it, closing it first.
        let (frames, received) = std::sync::mpsc::channel();
        let sink: Sink = Box::new(move |picture| {
            let _ = frames.send(picture.width);
        });
        let _camera = Camera::start(
            Some(camera),
            Some(TEST_PATTERN.into()),
            (WIDTH, HEIGHT, FPS),
            sink,
        )
        .await
        .unwrap();
        let before = pictures.load(Ordering::Relaxed);
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(pictures.load(Ordering::Relaxed), before, "the first closed");
        assert_eq!(received.try_recv(), Ok(TEST_PATTERN_SIZE.0));
    }

    #[test]
    fn a_gifs_stills_stop_at_their_memory_not_their_count() {
        let items = (0..10).map(Ok::<usize, ()>);
        assert_eq!(within(items, |item| *item, 6), Ok(vec![0, 1, 2, 3]));
        // The first is kept however large.
        assert_eq!(
            within([Ok::<usize, ()>(100)].into_iter(), |item| *item, 6),
            Ok(vec![100])
        );
        assert_eq!(
            within([Ok(1), Err(())].into_iter(), |item| *item, 6),
            Err(())
        );
        let still = still(&image::RgbaImage::new(1280, 720), Duration::ZERO);
        assert_eq!(still.bytes(), 1280 * 720 * 3 / 2);
        assert!(
            STILLS_BYTES / still.bytes() >= 40,
            "a short 720p GIF fits whole"
        );
    }

    #[tokio::test]
    async fn a_camera_waits_for_another_still_opening() {
        // SAFETY: tests that read this variable all set it the same way.
        unsafe { std::env::set_var("BACKCORD_CAMERA_TEST_PATTERN", "1") };
        let gate = OPENING.lock().await;
        let sink: Sink = Box::new(|_| {});
        let mut start = Box::pin(Camera::start(
            None,
            Some(TEST_PATTERN.into()),
            (WIDTH, HEIGHT, FPS),
            sink,
        ));
        let waited = tokio::time::timeout(Duration::from_millis(200), &mut start).await;
        assert!(waited.is_err(), "it waits while another opens");
        drop(gate);
        let camera = tokio::time::timeout(Duration::from_secs(5), start)
            .await
            .expect("opens once the other has")
            .unwrap();
        drop(camera);
    }

    /// The full range's values in the limited range, brightness and colour, as
    /// `camera.cc` looked each byte up before it worked them out.
    #[cfg(any(target_os = "linux", windows))]
    fn limited() -> [[u8; 256]; 2] {
        let luma = |value: i32| 16 + (value * 219 + 127) / 255;
        let chroma = |value: i32| {
            let chroma = (value - 128) * 224;
            128 + (chroma + if chroma >= 0 { 127 } else { -127 }) / 255
        };
        [
            std::array::from_fn(|value| luma(value as i32) as u8),
            std::array::from_fn(|value| chroma(value as i32) as u8),
        ]
    }

    #[cfg(any(target_os = "linux", windows))]
    fn limit_range(bytes: &mut [u8], chroma: bool) {
        // SAFETY: the pointer and the length are the slice's own, which
        // nothing else reads or writes during the call.
        unsafe {
            native::backcord_camera_limit_range(bytes.as_mut_ptr(), bytes.len(), chroma.into());
        }
    }

    #[cfg(any(target_os = "linux", windows))]
    #[test]
    fn an_mjpeg_cameras_every_value_comes_into_the_limited_range() {
        for (table, chroma) in limited().iter().zip([false, true]) {
            assert_eq!((table[0], table[255]), (16, if chroma { 240 } else { 235 }));
            let mut every: Vec<u8> = (0..=255).collect();
            limit_range(&mut every, chroma);
            assert_eq!(every, table, "chroma: {chroma}");
            // Many bytes go at once, and those left over one by one: every
            // length, from every place in a block, and none beside it.
            for start in 0..32 {
                for length in 0..100 {
                    let before: Vec<u8> = (0..160u8).map(|at| at.wrapping_mul(37)).collect();
                    let mut after = before.clone();
                    limit_range(&mut after[start..start + length], chroma);
                    for (at, (after, before)) in after.iter().zip(&before).enumerate() {
                        let expected = if (start..start + length).contains(&at) {
                            table[usize::from(*before)]
                        } else {
                            *before
                        };
                        assert_eq!(*after, expected, "{at} of {length} from {start}");
                    }
                }
            }
        }
    }

    /// What a picture's range costs, looked up byte by byte as it was and as
    /// it's worked out now. The look-up here is Rust's, of the same table.
    #[cfg(any(target_os = "linux", windows))]
    #[test]
    #[ignore = "a measurement"]
    fn limit_range_cost() {
        const ROUNDS: u32 = 1000;
        let tables = limited();
        for (width, height) in [(1280, 720), (1920, 1080)] {
            let luma = width * height;
            let mut picture: Vec<u8> = (0..luma * 3 / 2).map(|at| (at * 31 % 251) as u8).collect();
            let began = Instant::now();
            for _ in 0..ROUNDS {
                let (y, uv) = std::hint::black_box(&mut picture).split_at_mut(luma);
                for (plane, table) in [y, uv].into_iter().zip(&tables) {
                    for byte in plane {
                        *byte = table[usize::from(*byte)];
                    }
                }
            }
            let looked_up = began.elapsed() / ROUNDS;
            let began = Instant::now();
            for _ in 0..ROUNDS {
                let (y, uv) = std::hint::black_box(&mut picture).split_at_mut(luma);
                limit_range(y, false);
                limit_range(uv, true);
            }
            let worked_out = began.elapsed() / ROUNDS;
            println!("{width}x{height}: looked up {looked_up:?}, worked out {worked_out:?}");
        }
    }

    /// Films the first real camera for a second, or the first whose name
    /// holds `BACKCORD_TEST_CAMERA`: run with a camera, or a V4L2 loopback
    /// device something writes to.
    #[test]
    #[ignore = "needs a camera"]
    fn films_a_real_camera() {
        let devices: Vec<Device> = list()
            .into_iter()
            .filter(|device| device.id != TEST_PATTERN)
            .collect();
        println!("cameras: {devices:?}");
        let named = std::env::var("BACKCORD_TEST_CAMERA").unwrap_or_default();
        let device = devices.iter().find(|device| device.name.contains(&named));
        let (frames, received) = std::sync::mpsc::channel();
        let camera = Camera::open(
            device.map(|device| device.id.as_str()),
            Box::new(move |picture| {
                let _ = frames.send((picture.width, picture.height));
            }),
        )
        .unwrap();
        let started = Instant::now();
        let mut count = 0;
        while started.elapsed() < Duration::from_secs(1) {
            if let Ok(size) = received.recv_timeout(Duration::from_secs(2)) {
                count += 1;
                assert!(size.0 <= WIDTH && size.1 <= HEIGHT, "{size:?}");
            }
        }
        drop(camera);
        println!("{count} frames in a second");
        assert!(count >= 10);
    }
}
