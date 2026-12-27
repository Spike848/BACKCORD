//! Live video: the cameras in a call and a watched Go Live stream.
//!
//! Frames reach the window without a copy. A camera's frames are made by
//! the core straight into the client's memory (`set_frame_buffers`), at the
//! size its tile shows (`Feed::show_at`); a stream's are the stream
//! worker's own slots in the shared mapping (`Frames`). Each frame becomes a
//! new image `Handle` over that memory. On the CPU the patched
//! renderer offers every picture to [`draw`] (patch 13 in
//! `vendor/iced_tiny_skia`), which recognises frames by their memory and
//! copies them into the window with libyuv, or scales them as Discord
//! samples a call's video (`backcord_core::picture_scale`), only inside
//! the damaged part, swapping red and blue as it goes, since the core
//! writes RGBA and the window is BGRA. Frames are made at the size their
//! tile shows, smaller or larger, so they're mostly copied.
//!
//! Nothing polls the window. [`frames`] waits on the core's wake for each
//! frame made (`set_frame_wake`): a camera's, from the thread that decodes
//! it, and a worker's (a watched stream, the screen shared, a message's
//! video), from the thread that reads the worker's reports, which says
//! each frame. The frames found together become the newest of their
//! sources in [`Shared`], which [`Video`] draws from, and the window is
//! redrawn once, with no message: iced builds and lays out no view for
//! them. Only a source's first frame (its tile shows video in place of the
//! avatar) and each second of a message's video (its bar says how far it's
//! got) send a message. With no video on screen it waits.

use std::{
    any::Any,
    cell::UnsafeCell,
    collections::HashMap,
    pin::pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

use backcord_core::{
    frames::Frames,
    picture::{self, Feed, FrameBuffer, Stamp},
};
use iced::futures::{Stream, future, stream};
use iced::{
    Color, Element, Length, Rectangle, Size, Theme,
    advanced::{
        Clipboard, Layout, Shell, Widget,
        image::{self as raster, Handle},
        layout, mouse, renderer,
        widget::{Tree, tree},
    },
    window,
};
use iced_runtime::pictures::Ask;
use tokio::sync::Notify;

use backcord_iced_kit::widgets::motion::on_beat;

use crate::paint;

type Renderer = iced::Renderer;

// ---------------------------------------------------------------------------
// Frame memory, known to the renderer's hook

/// Video memory by its first byte's address, with how many live owners
/// share it: frame buffers, and handles on a stream's slots. The hook draws
/// only pictures whose bytes start here.
static VIDEO: Mutex<Option<HashMap<usize, usize>>> = Mutex::new(None);
/// Entries in `VIDEO`, so a picture costs no lock while no video is on.
static VIDEO_COUNT: AtomicUsize = AtomicUsize::new(0);

fn register(address: usize) {
    let mut video = VIDEO.lock().expect("video memory");
    let count = video.get_or_insert_default().entry(address).or_insert(0);
    if *count == 0 {
        VIDEO_COUNT.fetch_add(1, Ordering::Relaxed);
    }
    *count += 1;
}

fn unregister(address: usize) {
    let mut video = VIDEO.lock().expect("video memory");
    let Some(map) = video.as_mut() else { return };
    if let Some(count) = map.get_mut(&address) {
        *count -= 1;
        if *count == 0 {
            map.remove(&address);
            VIDEO_COUNT.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

fn is_video(address: usize) -> bool {
    VIDEO_COUNT.load(Ordering::Relaxed) > 0
        && VIDEO
            .lock()
            .expect("video memory")
            .as_ref()
            .is_some_and(|map| map.contains_key(&address))
}

/// A camera frame's pixels, written by the core's decode thread and read by
/// the renderer, which take turns by the feed's protocol rather than by a
/// lock: `Feed` keeps four buffers (one being written, one waiting, the one
/// on screen and the one before it) and hands one out to write only once
/// it's neither of the last two. The renderer reads a handle's bytes to
/// draw it, which it does only for the newest frame, and when it compares
/// two handles of the same id (`Handle`'s `PartialEq` compares ids first),
/// which happens only while that frame is on screen.
struct FrameMemory {
    pixels: UnsafeCell<Box<[u8]>>,
    /// Counts it while it lives, for DevTools' memory table.
    _held: backcord_core::held::Held,
}

// SAFETY: the decode thread writes the pixels only while the feed has the
// buffer off screen, and the UI thread reads them only while it's on screen
// or the one before; see above. Nothing else touches them.
unsafe impl Sync for FrameMemory {}

impl FrameMemory {
    fn new(length: usize) -> Arc<Self> {
        let memory = Arc::new(Self {
            pixels: UnsafeCell::new(vec![0; length].into_boxed_slice()),
            _held: backcord_core::held::FRAMES.hold(length),
        });
        register(memory.address());
        memory
    }

    fn address(&self) -> usize {
        // SAFETY: reads the box's pointer, which never changes, not the
        // pixels another thread may be writing.
        unsafe { (*self.pixels.get()).as_ptr() as usize }
    }
}

impl Drop for FrameMemory {
    fn drop(&mut self) {
        unregister(self.address());
    }
}

/// A camera frame the core makes, in the window's memory.
struct Frame {
    size: (u32, u32),
    memory: Arc<FrameMemory>,
}

impl FrameBuffer for Frame {
    fn size(&self) -> (u32, u32) {
        self.size
    }

    fn pixels_mut(&mut self) -> &mut [u8] {
        // SAFETY: the feed asks for a buffer to write only while it's off
        // screen, so no handle on it is read meanwhile; see `FrameMemory`.
        unsafe { &mut *self.memory.pixels.get() }
    }
}

/// A handle's view of a camera frame, keeping its memory.
struct FrameBytes(Arc<FrameMemory>);

impl AsRef<[u8]> for FrameBytes {
    fn as_ref(&self) -> &[u8] {
        // SAFETY: the renderer reads a frame only while it's on screen or
        // the one before, when the feed doesn't write it; see `FrameMemory`.
        // `Bytes::from_owner` takes this slice once, as the handle is made,
        // so the GPU's upload must read it in the same window: the
        // patched iced_wgpu uploads pictures up to 4K in the frame that
        // draws them (vendor/iced_wgpu/README.backcord.md), not later on its
        // worker.
        unsafe { &*self.0.pixels.get() }
    }
}

impl Frame {
    fn handle(&self) -> Handle {
        Handle::from_rgba(
            self.size.0,
            self.size.1,
            bytes::Bytes::from_owner(FrameBytes(self.memory.clone())),
        )
    }
}

/// A handle's view of a stream's slot in the shared mapping. The slot is
/// the UI's until it takes the next frame; the worker then gets it back as
/// the middle slot and writes it only after its next frame, by which time
/// the window draws the newer handle. `Shared::take` takes no frame while
/// the last one hasn't reached the window. The mapping lives while any
/// handle does.
struct SlotBytes {
    _frames: Arc<Frames>,
    address: usize,
    length: usize,
}

impl AsRef<[u8]> for SlotBytes {
    fn as_ref(&self) -> &[u8] {
        // SAFETY: `address` and `length` are the slot `Frames::take` gave,
        // inside the mapping `_frames` keeps open, and the worker doesn't
        // write the slot while the window may still read it; see above.
        unsafe { std::slice::from_raw_parts(self.address as *const u8, self.length) }
    }
}

impl Drop for SlotBytes {
    fn drop(&mut self) {
        unregister(self.address);
    }
}

// ---------------------------------------------------------------------------
// The screen's frames, for what moves by itself

/// When BACKCORD's own movements' clock began.
fn began() -> std::time::Instant {
    backcord_iced_kit::widgets::motion::began()
}

/// The time at `now` for what moves round and round (the typing dots, the
/// snow): one clock for the whole window, so a widget made again as the view
/// around it changes goes on from where it was.
pub fn loop_time(now: std::time::Instant) -> Duration {
    now.saturating_duration_since(began())
}

/// When what moves is drawn next, after the frame at `now`: at the
/// screen's next frame. The GPU's frames wait for the screen themselves
/// (its vsync). The CPU's don't, so they're asked for on a beat at the
/// screen's rate, the same for all that moves. A few times a second in Game
/// Mode, as `widgets::paced` says, and thirty times while Battery mode spares
/// the battery (`widgets::spared`): what Battery mode leaves as it is asks
/// through [`next_unspared_frame`].
pub fn next_frame(now: std::time::Instant) -> iced::window::RedrawRequest {
    use backcord_iced_kit::widgets::{game_mode, spared, sparing};
    if sparing() && !game_mode() {
        return iced::window::RedrawRequest::At(now + spared(Duration::ZERO));
    }
    next_unspared_frame(now)
}

/// [`next_frame`] for what tells of a call or of what plays (a ringing
/// call's pulse, how far a sound or a video is), which Battery mode leaves
/// at every frame of the screen. Game Mode slows it as the rest.
pub fn next_unspared_frame(now: std::time::Instant) -> iced::window::RedrawRequest {
    use iced::window::RedrawRequest;
    if backcord_iced_kit::widgets::game_mode() {
        RedrawRequest::At(now + backcord_iced_kit::widgets::paced(Duration::ZERO))
    } else if crate::renderer::gpu() {
        RedrawRequest::NextFrame
    } else {
        RedrawRequest::At(on_beat(began(), now, screen_period()))
    }
}

/// How long the screen shows a frame.
pub fn screen_period() -> Duration {
    Duration::from_secs(1) / crate::smooth::screen_rate().max(1)
}

/// Told each time a camera's frame is made.
static FRAME_MADE: Notify = Notify::const_new();

/// Has cameras' frames made in the client's memory, with a wake for each,
/// and the CPU renderer draw them (and a stream's) through [`draw`].
pub fn install() {
    picture::set_frame_buffers(|width, height| {
        Box::new(Frame {
            size: (width, height),
            memory: FrameMemory::new(width as usize * height as usize * 4),
        })
    });
    picture::set_frame_wake(|| FRAME_MADE.notify_one());
    // The GPU uploads a frame as any picture.
    if !crate::renderer::gpu() {
        iced_tiny_skia::video::set_hook(draw);
    }
}

// ---------------------------------------------------------------------------
// Drawing: libyuv from BACKCORD's libwebrtc archive

mod yuv {
    use std::ffi::c_int;

    unsafe extern "C" {
        /// Swaps the first and third byte of each pixel; may work in place.
        pub fn ABGRToARGB(
            source: *const u8,
            source_stride: c_int,
            target: *mut u8,
            target_stride: c_int,
            width: c_int,
            height: c_int,
        ) -> c_int;
    }
}

/// The renderer's hook (patch 13): a frame of ours, RGBA, copied or scaled
/// into the BGRA window, only inside the clip.
fn draw(draw: &mut iced_tiny_skia::video::Draw<'_>) -> bool {
    if !is_video(draw.source.as_ptr() as usize) {
        return false;
    }
    let [clip_x, clip_y, clip_width, clip_height] = draw.clip;
    if clip_width == 0 || clip_height == 0 || draw.width == 0 || draw.height == 0 {
        return true;
    }
    let stride = draw.target_width as usize * 4;
    let source_stride = draw.width as usize * 4;
    let at = clip_y as usize * stride + clip_x as usize * 4;
    let end = at + (clip_height as usize - 1) * stride + clip_width as usize * 4;
    if end > draw.target.len() || draw.source.len() < source_stride * draw.height as usize {
        return true;
    }
    if (draw.width, draw.height) != (draw.to_width, draw.to_height) {
        // Scaled (zoomed, or a frame made for another size), sampled as
        // Discord samples a call's video; only the clip is written.
        backcord_core::picture_scale::rgba_into_bgra(
            draw.source,
            (draw.width, draw.height),
            draw.target,
            stride,
            (draw.to_width, draw.to_height),
            (draw.x, draw.y),
            draw.clip,
        );
        return true;
    }
    // The clip within the drawn rectangle.
    let (inner_x, inner_y) = (clip_x as i32 - draw.x, clip_y as i32 - draw.y);
    // SAFETY: libyuv reads `clip_height` rows of `clip_width` pixels from
    // the source at the clip's place within the drawn rectangle, which the
    // source covers whole (`height` rows of `width` pixels, checked above)
    // when drawn one to one, and writes only the clip, which lies inside
    // the target (checked above). Source and target don't overlap: the
    // source is a frame's memory, the target the window.
    unsafe {
        // One to one: the swap is the copy.
        let from = draw
            .source
            .as_ptr()
            .add(inner_y as usize * source_stride + inner_x as usize * 4);
        yuv::ABGRToARGB(
            from,
            source_stride as _,
            draw.target.as_mut_ptr().add(at),
            stride as _,
            clip_width as _,
            clip_height as _,
        );
    }
    true
}

// ---------------------------------------------------------------------------
// Finding new frames

/// Where frames come from while they're on screen: each camera's feed, by
/// its key (a participant's id, or `camera:` and the corner's), and the
/// frames a worker writes to a shared mapping, by theirs (`stream:` and the
/// streamer's id, `share:own` for this account's screen, `clip:` and a
/// message's `{item}/{index}`).
#[derive(Default)]
pub struct Sources {
    pub feeds: Vec<(String, Feed)>,
    pub mapped: Vec<(String, Arc<Frames>)>,
    /// Sources whose last frame stays on screen, still, while no new ones
    /// are read: your own screen while the window isn't in front.
    pub held: Vec<String>,
    /// The size, in pixels, a mapped source's frames are made at while it
    /// shows in two windows, by key: a worker makes them at one size, so
    /// its widgets ask for this one, not each its own in turn.
    pub sizes: Vec<(String, (u32, u32))>,
}

impl Sources {
    pub fn is_empty(&self) -> bool {
        self.feeds.is_empty() && self.mapped.is_empty()
    }

    fn same(&self, other: &Sources) -> bool {
        self.feeds == other.feeds
            && self.held == other.held
            && self.mapped.len() == other.mapped.len()
            && self
                .mapped
                .iter()
                .zip(&other.mapped)
                .all(|((a, x), (b, y))| a == b && Arc::ptr_eq(x, y))
    }
}

/// A source's newest frame, and what its tile shows of it, kept by the
/// source rather than by the widget drawing it: a tile moves to another
/// place in the grid when someone joins or leaves, the grid starts or
/// stops scrolling, or a tile goes full screen, and iced gives a widget
/// the state of whatever stood where it now stands. Kept here, its picture
/// doesn't fade in again from its placeholder, nor take another's zoom.
struct Newest {
    handle: Handle,
    /// In pixels.
    size: (u32, u32),
    /// When its first frame came, which fades in from then.
    first: std::time::Instant,
    /// When it was filmed, as its source said, for AI Smoothness.
    stamp: Option<Stamp>,
    /// How far into a message's video it is, in milliseconds.
    time: Option<u64>,
    /// How far the wheel zoomed it: 1 is the whole picture in its tile.
    level: f32,
    /// The picture's shift from the tile's middle, in app units.
    pan: (f32, f32),
}

/// What the window and [`frames`] share.
#[derive(Default)]
pub struct Shared {
    sources: Mutex<Sources>,
    /// Each source's newest frame, by key, with its size: what [`Video`]
    /// draws.
    newest: Mutex<HashMap<String, Newest>>,
    /// The mapped sources whose last frame went out and the window hasn't
    /// taken in, by key: a slot isn't taken back from the window until it
    /// has.
    waiting: Mutex<Vec<String>>,
    /// A frame was told of while the last one waited for the window, so
    /// the window taking that one in looks again.
    skipped: AtomicBool,
    /// Since when the window has drawn none of a camera's frames, by key:
    /// minimised, or something covers its tile.
    undrawn: Mutex<HashMap<String, std::time::Instant>>,
    /// Each stream's clock against the window's, by key: when its frames
    /// were filmed, which AI Smoothness paces them by.
    clocks: Mutex<HashMap<String, Clock>>,
    /// What each window shows of them, for a new frame to redraw only the
    /// windows that show its source.
    windows: Mutex<HashMap<window::Id, Showing>>,
    changed: Notify,
    /// Whether a source was zoomed in or out since a view was made, so its
    /// tile drops its ring and name meanwhile, or shows them again.
    zoom_changed: AtomicBool,
    /// Whether nothing shows how far a message's video has got, so its
    /// frames only redraw, and how far it got since a view was last asked.
    bar_hidden: AtomicBool,
    unsaid: Mutex<Option<u64>>,
    /// Whether no window of BACKCORD's can be seen, so frames redraw none.
    unseen: AtomicBool,
    /// How many hold the sources at the size they're made at, whatever
    /// they're drawn at ([`Shared::hold`]).
    held: AtomicUsize,
}

/// Holds the sources' sizes until it's dropped ([`Shared::hold`]).
pub(crate) struct Held(Arc<Shared>);

impl std::fmt::Debug for Held {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Held")
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.0.held.fetch_sub(1, Ordering::Relaxed);
    }
}

/// The videos a window drew last.
#[derive(Default)]
struct Showing {
    /// In which of its whole frames ([`crate::swaps::drawing`]).
    time: u64,
    /// By source, the frame drawn, and whether as a picture of its own,
    /// which the next may take the place of alone.
    videos: HashMap<String, (raster::Id, bool)>,
}

/// A stream's clock against the window's: a frame's time on the stream's
/// clock and when, by the window's, it was filmed, on the line of the
/// earliest any frame came; the least any came later than that line
/// lately, and since when.
#[derive(Clone, Copy, Debug)]
struct Clock {
    micros: u64,
    at: std::time::Instant,
    least: Duration,
    since: std::time::Instant,
}

/// A camera whose frames the window hasn't drawn for this long gives it no
/// more until it draws one: each would redraw a window that shows nothing of
/// it, and the core then makes them seldom ([`Feed::unseen`]).
const UNDRAWN: Duration = Duration::from_secs(1);

/// How often a stream's clock comes forward by half the least any frame
/// came after it, so a source whose clock runs slower than the window's
/// isn't shown later and later.
const CLOCK_FOLLOWS: Duration = Duration::from_secs(10);

/// When the stream frame filmed at `micros` on its source's clock, come at
/// `now`, was filmed by the window's clock: the stream's clock, set by the
/// earliest any frame came, started over where the source's did
/// (`restart`).
fn filmed_by(
    clock: &mut Option<Clock>,
    (micros, restart): (u64, bool),
    now: std::time::Instant,
) -> Stamp {
    let line = clock
        .filter(|clock| !restart && micros >= clock.micros)
        .map(|clock| clock.at + Duration::from_micros(micros - clock.micros));
    let Some(line) = line else {
        *clock = Some(Clock {
            micros,
            at: now,
            least: Duration::MAX,
            since: now,
        });
        return Stamp {
            filmed: now,
            restart: true,
        };
    };
    let Some(mut kept) = *clock else {
        unreachable!("a line comes from a clock");
    };
    // Come before its time on the line: the line comes back to it.
    let mut filmed = line.min(now);
    kept.least = kept.least.min(now.saturating_duration_since(filmed));
    if now.saturating_duration_since(kept.since) >= CLOCK_FOLLOWS {
        if kept.least != Duration::MAX {
            filmed += kept.least / 2;
        }
        (kept.least, kept.since) = (Duration::MAX, now);
    }
    (kept.micros, kept.at) = (micros, filmed);
    *clock = Some(kept);
    Stamp {
        filmed,
        restart: false,
    }
}

/// A new frame for the window: whose, and its handle and size.
#[derive(Clone, Debug)]
struct Fresh {
    key: String,
    handle: Handle,
    size: (u32, u32),
    /// For a worker's frame, how far into a message's video it is, in
    /// milliseconds (0 for a stream's).
    time: Option<u64>,
    /// When it was filmed: as a camera's decoder or a stream's clock said;
    /// none for a frame paced as it came.
    stamp: Option<Stamp>,
}

/// What new frames ask of the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Found {
    /// Only a redraw: each is the newest of a source already showing.
    Redraw,
    /// A view: a source shows its first frame, or a message's video has
    /// got this far (milliseconds), another second, which its bar says.
    View(Option<u64>),
}

impl Shared {
    /// Looks for frames from these from now on; none stops the task looking.
    pub fn set(&self, sources: Sources) {
        // The frames of what no longer shows go.
        self.newest.lock().expect("video frames").retain(|key, _| {
            sources.feeds.iter().any(|(id, _)| id == key)
                || sources.mapped.iter().any(|(id, _)| id == key)
                || sources.held.iter().any(|id| id == key)
        });
        self.clocks
            .lock()
            .expect("video clocks")
            .retain(|key, _| sources.mapped.iter().any(|(id, _)| id == key));
        self.undrawn
            .lock()
            .expect("video undrawn")
            .retain(|key, _| sources.feeds.iter().any(|(id, _)| id == key));
        if !sources.mapped.iter().any(|(id, _)| id.starts_with("clip:")) {
            self.unsaid();
        }
        self.windows
            .lock()
            .expect("video windows")
            .retain(|_, showing| {
                showing.videos.retain(|key, _| self.has(key));
                !showing.videos.is_empty()
            });
        let mut current = self.sources.lock().expect("video sources");
        if current.same(&sources) {
            // Only read as a widget draws: the task looking goes on.
            current.sizes = sources.sizes;
            return;
        }
        *current = sources;
        self.waiting.lock().expect("video waiting").clear();
        self.changed.notify_one();
    }

    /// A frame of one colour for `key`, as if its source had sent it.
    #[cfg(test)]
    pub(crate) fn put(&self, key: &str, size: (u32, u32)) {
        let pixels = vec![255u8; (size.0 * size.1 * 4) as usize];
        let _ = self.found(vec![Fresh {
            key: key.into(),
            handle: Handle::from_rgba(size.0, size.1, pixels),
            size,
            time: None,
            stamp: None,
        }]);
    }

    /// A source's newest frame and its size.
    pub fn frame(&self, key: &str) -> Option<(Handle, (u32, u32))> {
        self.newest
            .lock()
            .expect("video frames")
            .get(key)
            .map(|newest| (newest.handle.clone(), newest.size))
    }

    /// A source's newest frame, its size, and when it was filmed.
    fn stamped(&self, key: &str) -> Option<(Handle, (u32, u32), Option<Stamp>)> {
        self.newest
            .lock()
            .expect("video frames")
            .get(key)
            .map(|newest| (newest.handle.clone(), newest.size, newest.stamp))
    }

    /// How far into a message's video its newest frame is, in
    /// milliseconds: what its bar's track reads as it's drawn.
    pub fn time_of(&self, key: &str) -> Option<u64> {
        let (id, time) = {
            let newest = self.newest.lock().expect("video frames");
            let newest = newest.get(key)?;
            (newest.handle.id(), newest.time)
        };
        // What's drawn by it is drawn again with each frame.
        self.drawn(crate::swaps::drawing(), key, id, false);
        time
    }

    /// The window being drawn, if one is, shows the frame `id` of the
    /// source `key`: as a picture `alone`, or in a way that needs all of it
    /// drawn again for the next.
    fn drawn(&self, drawing: Option<(window::Id, u64)>, key: &str, id: raster::Id, alone: bool) {
        let Some((window, time)) = drawing else {
            return;
        };
        let mut windows = self.windows.lock().expect("video windows");
        let showing = windows.entry(window).or_default();
        if showing.time != time {
            showing.time = time;
            showing.videos.clear();
        }
        let shown = showing.videos.entry(key.into()).or_insert((id, alone));
        shown.1 &= alone && shown.0 == id;
        if !shown.1 {
            crate::swaps::drew_otherwise(crate::swaps::Name::Video(key.into()));
        }
    }

    /// The windows that show an older frame than a source's newest, and
    /// whether to draw them whole or their pictures alone.
    fn behind(&self) -> Vec<(window::Id, Ask)> {
        let windows = self.windows.lock().expect("video windows");
        let newest = self.newest.lock().expect("video frames");
        windows
            .iter()
            .filter_map(|(window, showing)| {
                showing
                    .videos
                    .iter()
                    .filter(|(key, (id, _))| {
                        newest
                            .get(*key)
                            .is_some_and(|newest| newest.handle.id() != *id)
                    })
                    .map(|(_, (_, alone))| *alone)
                    .reduce(|one, other| one && other)
                    .map(|alone| (*window, if alone { Ask::Pictures } else { Ask::Whole }))
            })
            .collect()
    }

    /// When a source's first frame came, while it has one.
    pub fn first(&self, key: &str) -> Option<std::time::Instant> {
        self.newest
            .lock()
            .expect("video frames")
            .get(key)
            .map(|newest| newest.first)
    }

    /// How far the wheel zoomed a source, and where it was dragged to: 1
    /// and none while it isn't.
    fn zoom_of(&self, key: &str) -> (f32, (f32, f32)) {
        self.newest
            .lock()
            .expect("video frames")
            .get(key)
            .map_or((1.0, (0.0, 0.0)), |newest| (newest.level, newest.pan))
    }

    /// Sources stay made at the size they are, while a video goes over the
    /// whole screen or back: they're asked for at another once it's there,
    /// or gone with its window, as what's returned is dropped.
    pub(crate) fn hold(self: &Arc<Self>) -> Held {
        self.held.fetch_add(1, Ordering::Relaxed);
        Held(self.clone())
    }

    /// Whether anything holds them.
    #[cfg(test)]
    pub(crate) fn holding(&self) -> bool {
        self.held.load(Ordering::Relaxed) > 0
    }

    /// The window shows the frames of the mapped source `key` at `size`
    /// (its tile, in the window's pixels), larger than they come too where
    /// `grow`, or as they come (None); its worker makes them so. Popped
    /// out too, they're made at the size [`Sources::sizes`] has.
    fn show_at(&self, key: &str, size: Option<(u32, u32)>, grow: bool) {
        if self.held.load(Ordering::Relaxed) > 0 {
            return;
        }
        let sources = self.sources.lock().expect("video sources");
        if let Some((_, frames)) = sources.mapped.iter().find(|(id, _)| id == key) {
            let size = size.map(|own| {
                let both = sources.sizes.iter().find(|(id, _)| id == key);
                both.map_or(own, |(_, size)| *size)
            });
            frames.show_at(size, grow);
        }
    }

    /// The wheel zoomed `key` to `level`, dragged to `pan`; zoomed in
    /// or back out, it asks for a view.
    pub(crate) fn zoom_to(&self, key: &str, level: f32, pan: (f32, f32)) {
        let changed = {
            let mut newest = self.newest.lock().expect("video frames");
            let Some(newest) = newest.get_mut(key) else {
                return;
            };
            let was = newest.level > 1.0;
            (newest.level, newest.pan) = (level, pan);
            was != (level > 1.0)
        };
        if changed {
            self.zoom_changed.store(true, Ordering::Relaxed);
            self.changed.notify_one();
        }
    }

    /// Whether the wheel has `key` zoomed in.
    pub fn zoomed(&self, key: &str) -> bool {
        self.zoom_of(key).0 > 1.0
    }

    /// Whether a source has a frame to show.
    pub fn has(&self, key: &str) -> bool {
        self.newest.lock().expect("video frames").contains_key(key)
    }

    /// Takes the frames found in as their sources' newest, and says what
    /// the window must do for them.
    fn found(&self, found: Vec<Fresh>) -> Found {
        let mut newest = self.newest.lock().expect("video frames");
        let mut asked = Found::Redraw;
        for fresh in found {
            let clip = fresh.key.starts_with("clip:");
            // Its zoom and when it first came stay with it.
            let mut before = None;
            let first = match newest.get_mut(&fresh.key) {
                Some(newest) => {
                    before = newest.time;
                    (newest.handle, newest.size, newest.stamp, newest.time) =
                        (fresh.handle, fresh.size, fresh.stamp, fresh.time);
                    false
                }
                None => {
                    newest.insert(
                        fresh.key,
                        Newest {
                            handle: fresh.handle,
                            size: fresh.size,
                            first: std::time::Instant::now(),
                            stamp: fresh.stamp,
                            time: fresh.time,
                            level: 1.0,
                            pan: (0.0, 0.0),
                        },
                    );
                    true
                }
            };
            if clip {
                // Its bar's track reads the frame's time as it's drawn; the
                // words beside it, and a quest's count, change by the second.
                let second = |time: Option<u64>| time.map(|ms| ms / 1000);
                let hidden = !first && self.bar_hidden.load(Ordering::Relaxed);
                *self.unsaid.lock().expect("video time") = fresh.time.filter(|_| hidden);
                if first || !hidden && second(before) != second(fresh.time) {
                    asked = Found::View(fresh.time);
                }
            } else if first && asked == Found::Redraw {
                asked = Found::View(None);
            }
        }
        asked
    }

    /// Whether anything shows how far a message's video has got: while
    /// nothing does, its frames ask for no view.
    pub fn show_bar(&self, shown: bool) {
        self.bar_hidden.store(!shown, Ordering::Relaxed);
    }

    /// Whether no window can be seen: frames are still taken in, the newest
    /// drawn as one shows again, and redraw nothing meanwhile.
    pub fn set_unseen(&self, unseen: bool) {
        self.unseen.store(unseen, Ordering::Relaxed);
    }

    /// How far a message's video got in the frames that asked for no view,
    /// once.
    pub fn unsaid(&self) -> Option<u64> {
        self.unsaid.lock().expect("video time").take()
    }

    /// The window drew the source `key`'s newest frame, taking it in.
    pub fn taken(&self, key: &str) {
        self.undrawn.lock().expect("video undrawn").remove(key);
        self.waiting
            .lock()
            .expect("video waiting")
            .retain(|waiting| waiting != key);
        if self.skipped.swap(false, Ordering::Relaxed) {
            FRAME_MADE.notify_one();
        }
    }

    fn take(&self) -> Vec<Fresh> {
        let sources = self.sources.lock().expect("video sources");
        let mut found = Vec::new();
        let now = std::time::Instant::now();
        let mut undrawn = self.undrawn.lock().expect("video undrawn");
        for (key, feed) in &sources.feeds {
            // Only one that has a frame to draw is drawn, and says so.
            let unseen = undrawn
                .get(key)
                .is_some_and(|since| now.saturating_duration_since(*since) >= UNDRAWN);
            if unseen && self.has(key) {
                self.skipped.store(true, Ordering::Relaxed);
                continue;
            }
            let taken = feed.take_stamped(|buffer, stamp| {
                let frame = (buffer as &dyn Any).downcast_ref::<Frame>()?;
                Some((frame.handle(), frame.size, stamp))
            });
            if let Some(Some((handle, size, stamp))) = taken {
                undrawn.entry(key.clone()).or_insert(now);
                found.push(Fresh {
                    key: key.clone(),
                    handle,
                    size,
                    time: None,
                    stamp,
                });
            }
        }
        drop(undrawn);
        let mut waiting = self.waiting.lock().expect("video waiting");
        for (key, frames) in &sources.mapped {
            if waiting.contains(key) {
                self.skipped.store(true, Ordering::Relaxed);
                continue;
            }
            let taken = frames.take_timed(|width, height, pixels| {
                let address = pixels.as_ptr() as usize;
                register(address);
                let bytes = SlotBytes {
                    _frames: frames.clone(),
                    address,
                    length: pixels.len(),
                };
                Handle::from_rgba(width, height, bytes::Bytes::from_owner(bytes))
            });
            if let Some((handle, time)) = taken {
                let size = match &handle {
                    raster::Handle::Rgba { width, height, .. } => (*width, *height),
                    _ => (0, 0),
                };
                waiting.push(key.clone());
                // A stream's frames are stamped by its source's clock; others
                // by when they came, evened out by AI Smoothness.
                let filmed = backcord_core::frames::when_filmed(time);
                let stamp = filmed.map(|filmed| {
                    let mut clocks = self.clocks.lock().expect("video clocks");
                    let mut clock = clocks.get(key).copied();
                    let stamp = filmed_by(&mut clock, filmed, std::time::Instant::now());
                    if let Some(clock) = clock {
                        clocks.insert(key.clone(), clock);
                    }
                    stamp
                });
                found.push(Fresh {
                    key: key.clone(),
                    handle,
                    size,
                    time: Some(if filmed.is_some() { 0 } else { time }),
                    stamp,
                });
            }
        }
        found
    }
}

/// New frames as they come, all those found together taken in as their
/// sources' newest, and what that asks of the window.
pub fn frames(shared: Arc<Shared>) -> impl Stream<Item = Found> + Send + 'static {
    stream::unfold(shared, |shared| async move {
        loop {
            let idle = shared.sources.lock().expect("video sources").is_empty();
            if idle {
                shared.changed.notified().await;
                continue;
            }
            future::select(pin!(shared.changed.notified()), pin!(FRAME_MADE.notified())).await;
            let found = shared.take();
            let zoom = shared.zoom_changed.swap(false, Ordering::Relaxed);
            if !found.is_empty() {
                let mut asked = shared.found(found);
                if zoom && asked == Found::Redraw {
                    asked = Found::View(None);
                }
                return Some((asked, shared));
            }
            if zoom {
                return Some((Found::View(None), shared));
            }
        }
    })
}

/// The windows' frames, as [`frames`] finds them: for each a redraw of the
/// windows that show its source, of the picture alone where that's all that
/// changes ([`crate::swaps`]); and a message, made by `view`, only where the
/// view must change ([`Found::View`]).
pub fn follow<M: Send + 'static>(shared: Arc<Shared>, view: fn(Option<u64>) -> M) -> iced::Task<M> {
    let windows = Arc::clone(&shared);
    iced::Task::run(frames(shared), |found| found).then(move |found| match found {
        Found::Redraw if windows.unseen.load(Ordering::Relaxed) => iced::Task::none(),
        Found::Redraw => iced::Task::batch(windows.behind().into_iter().map(|(window, ask)| {
            iced_runtime::task::effect(iced_runtime::Action::Window(
                iced_runtime::window::Action::Run(
                    window,
                    Box::new(move |_| iced_runtime::pictures::ask(ask)),
                ),
            ))
        })),
        Found::View(time) => iced::Task::done(view(time)),
    })
}

// ---------------------------------------------------------------------------
// A frame on screen

/// A video frame fitted inside its tile, keeping its shape, the bars
/// beside it in `ground`. The picture is drawn by the renderer's hook: one
/// to one when the core made it at the tile's size, else scaled.
pub struct Video {
    /// Where its frame is, by its source's key: the newest as it's drawn.
    shared: Arc<Shared>,
    key: String,
    ground: Color,
    /// The tile's round corners, cut by drawing what's behind the tile over
    /// them: the radius and the colour behind.
    corners: Option<(u32, u32)>,
    /// The window's pixels to the app's units (the display's scale times
    /// the zoom), which frames are made in.
    scale: f32,
    /// A camera's placeholder's ground, which its first picture fades in
    /// over.
    fade: Option<Color>,
    /// Upscale or AI Upscale: drawn sharper, and larger than it was made
    /// with more detail than a stretch ([`crate::upscale`]).
    upscale: Option<crate::upscale::Kind>,
    /// AI Smoothness: pictures made between its frames, shown at the
    /// screen's rate ([`crate::smooth`]).
    smooth: bool,
    /// While it's lit the tile has its speaking ring and glow: its corners
    /// are cut by drawing nothing past them, not by painting what's behind
    /// over them, which would cover the glow.
    ringed: Option<backcord_iced_kit::tile::Lamp>,
    /// Stream Crop: the shape cut from the picture's middle, as width over
    /// height, which fills what a picture of that shape would; 0 for the
    /// tile's own shape.
    crop: Option<f32>,
    /// A zoomed picture is dragged by the pointer. Where a press means
    /// something else, as the call's corner, which a click opens the call
    /// from and a drag moves, the press goes to that.
    pan: bool,
}

impl Video {
    /// The newest frame of the source `key` in `shared`, as it's drawn.
    pub fn new(shared: &Arc<Shared>, key: impl Into<String>, ground: Color) -> Self {
        Self {
            shared: shared.clone(),
            key: key.into(),
            ground,
            corners: None,
            scale: 1.0,
            fade: None,
            upscale: None,
            smooth: false,
            ringed: None,
            crop: None,
            pan: true,
        }
    }

    /// Whether a zoomed picture is dragged; see the field.
    pub fn pan(mut self, pan: bool) -> Self {
        self.pan = pan;
        self
    }

    /// Cut to another shape; see the field.
    pub fn crop(mut self, crop: Option<f32>) -> Self {
        self.crop = crop.filter(|shape| shape.is_finite() && *shape >= 0.0);
        self
    }

    /// The tile glows with its speaking ring while the lamp is lit; see
    /// [`Self::corners`].
    pub fn ringed(mut self, ringed: Option<backcord_iced_kit::tile::Lamp>) -> Self {
        self.ringed = ringed;
        self
    }

    /// Upscaled: sharpened, and grown with detail while it's drawn larger
    /// than its frames come, as a low quality stream or camera in a large
    /// tile, by the upscale chosen in its menu; see [`crate::upscale`].
    pub fn upscale(mut self, upscale: Option<crate::upscale::Kind>) -> Self {
        self.upscale = upscale;
        self
    }

    /// AI Smoothness, as chosen in its menu; see the field.
    pub fn smooth(mut self, smooth: bool) -> Self {
        self.smooth = smooth;
        self
    }

    /// Whether its frames are smoothed as they're drawn: on the GPU,
    /// wherever its passes run, at any size.
    fn smoothing(&self) -> bool {
        self.smooth
            && crate::renderer::gpu()
            && !crate::upscale::gpu::failed()
            && crate::smooth::gpu::smooths()
    }

    /// What of the source shows at `now` while it's smoothed, its newest
    /// frame taken in: a frame, or a picture between two.
    fn smoothed(&self, now: std::time::Instant) -> Option<crate::smooth::Show> {
        let (handle, size, stamp) = self.shared.stamped(&self.key)?;
        let raster::Handle::Rgba { id, .. } = handle else {
            return None;
        };
        self.smoothing()
            .then(|| crate::smooth::shown(&self.key, id, size, stamp, now))
    }

    /// Its first picture fades in over `ground`, as a camera's does over
    /// its placeholder (`tile_motion::VIDEO_FADE`).
    pub fn fade_from(mut self, ground: Color) -> Self {
        self.fade = Some(ground);
        self
    }

    /// Drawn in a window of `scale` pixels to the unit, which its frame
    /// was made for.
    pub fn scale(mut self, scale: f32) -> Self {
        self.scale = scale.max(0.01);
        self
    }

    pub fn corners(mut self, radius: u32, behind: u32) -> Self {
        // Square corners cut nothing: a corner of no pixels can't be drawn.
        self.corners = (radius > 0).then_some((radius, behind));
        self
    }
}

/// A source shown as a picture of its own in `window`.
struct Shown {
    shared: std::sync::Weak<Shared>,
    key: String,
    window: Option<(window::Id, u64)>,
}

impl crate::swaps::Source for Shown {
    /// It asks for none by itself: its frames do as they come.
    fn step(&self, _now: std::time::Instant) -> crate::swaps::Step {
        crate::swaps::Step::Next(None)
    }

    fn shown(&self) -> Option<Handle> {
        Some(self.shared.upgrade()?.frame(&self.key)?.0)
    }

    fn taken(&self, frame: &Handle) {
        let Some(shared) = self.shared.upgrade() else {
            return;
        };
        if let Some((window, _)) = self.window
            && let Some(showing) = shared
                .windows
                .lock()
                .expect("video windows")
                .get_mut(&window)
            && let Some(shown) = showing.videos.get_mut(&self.key)
        {
            shown.0 = frame.id();
        }
        shared.taken(&self.key);
    }
}

/// Has `follower` show the source of `shown` as its frames come, at a redraw
/// for pictures alone: one drawn at `size`, smoothed if it's asked to be and
/// was as it was drawn (`smooths`). Else the window is drawn whole.
fn follows(
    shown: Shown,
    follower: crate::upscale::gpu::Follower,
    size: (u32, u32),
    smooths: (bool, bool),
) -> impl Fn(std::time::Instant) -> (crate::swaps::Step, bool) + 'static {
    use crate::swaps::{Source as _, Step};
    let (asked, smoothed) = smooths;
    move |now| {
        let whole = (Step::Whole, false);
        let newest = shown
            .shared
            .upgrade()
            .and_then(|shared| shared.stamped(&shown.key));
        let Some((handle, came, stamp)) = newest else {
            return whole;
        };
        if came != size
            || crate::upscale::gpu::failed()
            || smoothed != (asked && crate::smooth::gpu::smooths())
        {
            return whole;
        }
        let show =
            smoothed.then(|| crate::smooth::shown(&shown.key, handle.id(), size, stamp, now));
        let Some(new) = follower.shows(&handle, show) else {
            return whole;
        };
        if new {
            shown.taken(&handle);
        }
        if smoothed {
            // Presented at every frame of the screen, which paces it.
            (Step::Next(Some(now)), true)
        } else {
            (Step::Next(None), new)
        }
    }
}

thread_local! {
    /// Each corner's picture, by radius, colour and corner, made once.
    static CORNERS: std::cell::RefCell<HashMap<(u32, u32, u8), Handle>> = Default::default();
}

/// A `radius` square, `behind` outside the quarter circle of a tile's
/// corner (0 top left, 1 top right, 2 bottom right, 3 bottom left) and clear
/// inside it, edged by coverage.
fn corner(radius: u32, behind: u32, which: u8) -> Handle {
    CORNERS.with_borrow_mut(|corners| {
        corners
            .entry((radius, behind, which))
            .or_insert_with(|| {
                let side = radius as usize;
                let mut pixels = vec![0u8; side * side * 4];
                let [_, r, g, b] = behind.to_be_bytes();
                for y in 0..side {
                    for x in 0..side {
                        // Distance from the arc's centre, in the top-left corner's terms.
                        let (cx, cy) = match which {
                            0 => (side - x, side - y),
                            1 => (x + 1, side - y),
                            2 => (x + 1, y + 1),
                            _ => (side - x, y + 1),
                        };
                        let (dx, dy) = (cx as f32 - 0.5, cy as f32 - 0.5);
                        let outside =
                            ((dx * dx + dy * dy).sqrt() - radius as f32 + 0.5).clamp(0.0, 1.0);
                        let scale = |c: u8| (f32::from(c) * outside).round() as u8;
                        let at = (y * side + x) * 4;
                        // Premultiplied BGRA, as the window draws its pictures.
                        pixels[at..at + 4].copy_from_slice(&[
                            scale(b),
                            scale(g),
                            scale(r),
                            (outside * 255.0).round() as u8,
                        ]);
                    }
                }
                paint::finish(&mut pixels);
                Handle::from_rgba(radius, radius, pixels)
            })
            .clone()
    })
}

/// A zoomed picture being dragged: the cursor's last place. How far it's
/// zoomed, and where to, is its source's (`Shared::zoom_of`).
#[derive(Default)]
struct Zoom {
    dragging: Option<iced::Point>,
}

const MOST_ZOOM: f32 = 8.0;

/// The part of a frame `size` that Stream Crop shows in a tile `tile`:
/// its middle at the shape `crop` (width over height; 0 for the tile's),
/// as wide or as high as the frame. All of it with no crop.
fn cropped(size: (f32, f32), tile: (f32, f32), crop: Option<f32>) -> (f32, f32) {
    let Some(shape) = crop else {
        return size;
    };
    let shape = if shape > 0.0 {
        shape
    } else {
        tile.0 / tile.1.max(1.0)
    };
    if shape < size.0 / size.1 {
        ((size.1 * shape).max(1.0), size.1)
    } else {
        (size.0, (size.0 / shape).max(1.0))
    }
}

/// `tile` with its corners cut round at `radius`, as rectangles: a row a
/// unit high at each corner, narrower by where the arc crosses its middle,
/// and the band between them whole.
fn rounded_rows(tile: Rectangle, radius: f32) -> Vec<Rectangle> {
    let rows = radius.ceil() as usize;
    let mut parts = Vec::with_capacity(rows * 2 + 1);
    for row in 0..rows {
        let top = row as f32;
        let height = (radius - top).min(1.0);
        let from_centre = radius - (top + height / 2.0);
        let inset = radius
            - (radius * radius - from_centre * from_centre)
                .max(0.0)
                .sqrt();
        let width = tile.width - 2.0 * inset;
        if width <= 0.0 {
            continue;
        }
        let x = tile.x + inset;
        parts.push(Rectangle::new(
            iced::Point::new(x, tile.y + top),
            Size::new(width, height),
        ));
        parts.push(Rectangle::new(
            iced::Point::new(x, tile.y + tile.height - top - height),
            Size::new(width, height),
        ));
    }
    let middle = (tile.height - 2.0 * radius).max(0.0);
    if middle > 0.0 {
        parts.push(Rectangle::new(
            iced::Point::new(tile.x, tile.y + radius),
            Size::new(tile.width, middle),
        ));
    }
    parts
}

impl<M> Widget<M, Theme, Renderer> for Video {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Zoom>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Zoom::default())
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &iced::Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        _viewport: &Rectangle,
    ) {
        let tile = layout.bounds();
        let state = tree.state.downcast_mut::<Zoom>();
        let (level, pan) = self.shared.zoom_of(&self.key);
        let level = level.max(1.0);
        // Kept to what a tile filled by its picture lets it move, as drawing
        // clamps it: past that, dragging back would do nothing for a while.
        // Cropped, the picture reaches past its tile, by what drawing knows.
        let whole = self.crop.is_none();
        let bounded = |level: f32, pan: (f32, f32)| {
            if !whole {
                return pan;
            }
            let reach_x = (tile.width * (level - 1.0) / 2.0).max(0.0);
            let reach_y = (tile.height * (level - 1.0) / 2.0).max(0.0);
            (
                pan.0.clamp(-reach_x, reach_x),
                pan.1.clamp(-reach_y, reach_y),
            )
        };
        if let iced::Event::Window(iced::window::Event::RedrawRequested(now)) = event
            && self.fade.is_some()
            && let Some(first) = self.shared.first(&self.key)
            && now.saturating_duration_since(first)
                < backcord_iced_kit::widgets::motion::lasts(
                    backcord_iced_kit::widgets::tile_motion::VIDEO_FADE,
                )
        {
            shell.request_redraw();
        }
        // Smoothed: drawn again at every frame of the screen, so each tick
        // of its 60 a second shows, a frame come late or none come too.
        if let iced::Event::Window(iced::window::Event::RedrawRequested(now)) = event
            && self.smoothing()
            && crate::smooth::paced(&self.key)
            && crate::swaps::asks(|| crate::swaps::Name::Video(self.key.clone()), *now).is_some()
        {
            shell.request_redraw();
        }
        match event {
            iced::Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                let Some(at) = cursor.position_over(tile) else {
                    return;
                };
                if !self.shared.has(&self.key) {
                    return;
                }
                let turns = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => *y,
                    mouse::ScrollDelta::Pixels { y, .. } => *y / 40.0,
                };
                let next = (level * 1.15f32.powf(turns)).clamp(1.0, MOST_ZOOM);
                // The point under the cursor stays under it.
                let (cx, cy) = (
                    at.x - (tile.x + tile.width / 2.0),
                    at.y - (tile.y + tile.height / 2.0),
                );
                let ratio = next / level;
                let pan = if next <= 1.0 {
                    (0.0, 0.0)
                } else {
                    bounded(next, (cx - (cx - pan.0) * ratio, cy - (cy - pan.1) * ratio))
                };
                self.shared.zoom_to(&self.key, next, pan);
                if next <= 1.0 {
                    state.dragging = None;
                }
                shell.capture_event();
                shell.request_redraw();
            }
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                if level > 1.0 && self.pan =>
            {
                if let Some(at) = cursor.position_over(tile) {
                    state.dragging = Some(at);
                    shell.capture_event();
                }
            }
            iced::Event::Mouse(mouse::Event::CursorMoved { position }) => {
                if let Some(last) = state.dragging {
                    let pan = bounded(
                        level,
                        (pan.0 + position.x - last.x, pan.1 + position.y - last.y),
                    );
                    self.shared.zoom_to(&self.key, level, pan);
                    state.dragging = Some(*position);
                    shell.capture_event();
                    shell.request_redraw();
                }
            }
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                if state.dragging.is_some() =>
            {
                state.dragging = None;
                shell.capture_event();
            }
            _ => {}
        }
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::Node::new(limits.max())
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        let (level, pan) = self.shared.zoom_of(&self.key);
        let tile = layout.bounds();
        // A stream's worker makes its frames at the tile's size, as Discord
        // draws them; zoomed in, as they come, so the wheel shows detail.
        // Smoothed, as they come up to a large screen's size, whatever the
        // tile: frames that change size as tiles move start the pictures
        // over, and the network is timed at each.
        let shown = (level <= 1.0 && self.crop.is_none()).then(|| {
            let tile = (
                (tile.width * self.scale).round() as u32,
                (tile.height * self.scale).round() as u32,
            );
            if self.smooth {
                crate::call::stage::zoomed_bounds(tile)
            } else {
                tile
            }
        });
        self.shared
            .show_at(&self.key, shown, self.upscale.is_none() && !self.smooth);
        // What of the tile shows: a card or a scrolled list around it may
        // cut it, and nothing it draws, the black bars included, goes past.
        let Some(shown) = tile.intersection(viewport) else {
            return;
        };
        let Some((handle, size)) = self.shared.frame(&self.key) else {
            renderer.fill_quad(
                renderer::Quad {
                    bounds: shown,
                    ..Default::default()
                },
                self.ground,
            );
            return;
        };
        // On screen: a worker's next frame may be taken.
        self.shared.taken(&self.key);
        // Fading in, over its placeholder's ground.
        let now = std::time::Instant::now();
        let opacity = match self.fade {
            Some(ground) => {
                let first = self.shared.first(&self.key).unwrap_or(now);
                let opacity = backcord_iced_kit::widgets::motion::shown(
                    first,
                    now,
                    if backcord_iced_kit::widgets::motion::reduce_motion() {
                        std::time::Duration::ZERO
                    } else {
                        backcord_iced_kit::widgets::motion::lasts(
                            backcord_iced_kit::widgets::tile_motion::VIDEO_FADE,
                        )
                    },
                );
                if opacity < 1.0 {
                    renderer.fill_quad(
                        renderer::Quad {
                            bounds: shown,
                            ..Default::default()
                        },
                        ground,
                    );
                }
                opacity
            }
            None => 1.0,
        };
        // In the window's pixels, which the frame was made in.
        let pixels = self.scale;
        let (tile_width, tile_height) = (tile.width * pixels, tile.height * pixels);
        let (width, height) = (size.0.max(1) as f32, size.1.max(1) as f32);
        // Stream Crop: the part of the frame that shows, of the shape asked.
        let (crop_width, crop_height) =
            cropped((width, height), (tile_width, tile_height), self.crop);
        let cropped = self.crop.is_some();
        let mut scale = (tile_width / crop_width).min(tile_height / crop_height);
        // The core makes a camera's frame at the tile's size, rounded down
        // to even sides: up to two pixels short, it's drawn one to one, in
        // the middle, not stretched by a fraction.
        if !cropped
            && scale > 1.0
            && (tile_width - width).abs() <= 2.0
            && (tile_height - height).abs() <= 2.0
        {
            scale = 1.0;
        }
        // Whole pixels: the frame was made at a whole size, so one to one
        // stays one to one.
        let (drawn_width, drawn_height) = ((width * scale).round(), (height * scale).round());
        let x = (tile.x * pixels + (tile_width - drawn_width) / 2.0).round() / pixels;
        let y = (tile.y * pixels + (tile_height - drawn_height) / 2.0).round() / pixels;
        let picture = Rectangle::new(
            iced::Point::new(x, y),
            Size::new(drawn_width / pixels, drawn_height / pixels),
        );
        // Zoomed by the wheel: the picture grows round the tile's middle,
        // shifted by the drag, and never leaves the tile bare inside it.
        let cut = level > 1.0;
        // Cropped, what shows of it: its part's place in the tile's middle,
        // which the picture reaches past and is cut at.
        let window = if cropped {
            let (width, height) = (
                (crop_width * scale).round() / pixels,
                (crop_height * scale).round() / pixels,
            );
            Rectangle::new(
                iced::Point::new(
                    tile.x + (tile.width - width) / 2.0,
                    tile.y + (tile.height - height) / 2.0,
                ),
                Size::new(width, height),
            )
        } else {
            picture
        };
        let mut clip = window.intersection(&shown).unwrap_or_default();
        let picture = if cut {
            // Uncropped, it moves within its tile; cropped, within its part.
            let tile = if cropped {
                window
            } else {
                clip = shown;
                tile
            };
            let (width, height) = (picture.width * level, picture.height * level);
            let reach = |size: f32, tile: f32| ((size - tile).max(0.0)) / 2.0;
            let (reach_x, reach_y) = (reach(width, tile.width), reach(height, tile.height));
            let (pan_x, pan_y) = (
                pan.0.clamp(-reach_x, reach_x),
                pan.1.clamp(-reach_y, reach_y),
            );
            Rectangle::new(
                iced::Point::new(
                    tile.x + (tile.width - width) / 2.0 + pan_x,
                    tile.y + (tile.height - height) / 2.0 + pan_y,
                ),
                Size::new(width, height),
            )
        } else {
            picture
        };
        // The bars only, so the frame's pixels are written once.
        let whole = picture;
        let picture = if cropped { window } else { picture };
        let bars = [
            Rectangle::new(tile.position(), Size::new(tile.width, picture.y - tile.y)),
            Rectangle::new(
                iced::Point::new(tile.x, picture.y + picture.height),
                Size::new(
                    tile.width,
                    tile.y + tile.height - picture.y - picture.height,
                ),
            ),
            Rectangle::new(
                iced::Point::new(tile.x, picture.y),
                Size::new(picture.x - tile.x, picture.height),
            ),
            Rectangle::new(
                iced::Point::new(picture.x + picture.width, picture.y),
                Size::new(
                    tile.x + tile.width - picture.x - picture.width,
                    picture.height,
                ),
            ),
        ];
        // Each cut to what shows: zoomed past the tile's height, the side
        // bars would reach above and below it.
        let bars = bars
            .into_iter()
            .filter(|bar| bar.width >= 0.5 && bar.height >= 0.5)
            .filter_map(|bar| bar.intersection(&shown));
        // Glowing, the radius the corners are cut at, nothing drawn past it.
        let ringed = self.ringed.as_ref().is_some_and(|lamp| lamp.lit());
        let round = self
            .corners
            .filter(|_| ringed && !cut && !cropped)
            .map(|(radius, _)| radius.min((tile.width.min(tile.height) / 2.0) as u32) as f32)
            .filter(|&radius| radius > 0.0);
        for bar in bars {
            if bar.width >= 0.5 && bar.height >= 0.5 {
                // A bar at a tile's corner is rounded as the tile is.
                let at = |x: f32, y: f32| {
                    let near = |a: f32, b: f32| (a - b).abs() < 0.5;
                    let inside = |a: f32, from: f32, to: f32| a >= from - 0.5 && a <= to + 0.5;
                    let touches = inside(x, bar.x, bar.x + bar.width)
                        && inside(y, bar.y, bar.y + bar.height)
                        && (near(x, bar.x) || near(x, bar.x + bar.width))
                        && (near(y, bar.y) || near(y, bar.y + bar.height));
                    match round {
                        Some(radius) if touches => radius,
                        _ => 0.0,
                    }
                };
                let border = iced::Border {
                    radius: iced::border::Radius {
                        top_left: at(tile.x, tile.y),
                        top_right: at(tile.x + tile.width, tile.y),
                        bottom_right: at(tile.x + tile.width, tile.y + tile.height),
                        bottom_left: at(tile.x, tile.y + tile.height),
                    },
                    ..Default::default()
                };
                renderer.fill_quad(
                    renderer::Quad {
                        bounds: bar,
                        border,
                        ..Default::default()
                    },
                    self.ground,
                );
            }
        }
        let picture = whole;
        let cut = cut || cropped;
        if cropped && (clip.width < 0.5 || clip.height < 0.5) {
            return;
        }
        // Upscaled on the GPU: drawn through FSR's passes (AI Upscale's
        // network first), on a layer of its
        // own cut at what shows, and round at the tile's corners by the
        // shader where the tile glows.
        // Smoothed, its frames and the pictures between them go the same
        // way, upscaled or drawn as they are.
        let smoothed = self.smoothed(now);
        if (self.upscale.is_some() || smoothed.is_some())
            && crate::renderer::gpu()
            && !crate::upscale::gpu::failed()
            && iced_wgpu::primitive::ready::<crate::upscale::gpu::Upscaled>()
            && let Some(frame) = crate::upscale::gpu::Upscaled::new(
                &self.key,
                &handle,
                size,
                picture,
                round.map_or((picture, 0.0), |radius| (tile, radius)),
                opacity,
                self.upscale == Some(crate::upscale::Kind::Ai),
            )
        {
            let frame = frame
                .within(clip)
                .upscaled(self.upscale.is_some())
                .smoothed(smoothed);
            // Its next frames go in what's drawn here; fading in, the
            // window is drawn whole for its opacity.
            let drawing = crate::swaps::drawing();
            let alone = opacity >= 1.0 && {
                let shown = Shown {
                    shared: Arc::downgrade(&self.shared),
                    key: self.key.clone(),
                    window: drawing,
                };
                let smooths = (self.smooth, smoothed.is_some());
                crate::swaps::drew_video(
                    crate::swaps::Name::Video(self.key.clone()),
                    follows(shown, frame.follower(), size, smooths),
                )
            };
            self.shared.drawn(drawing, &self.key, handle.id(), alone);
            use iced_wgpu::primitive::Renderer as _;
            renderer.start_layer(clip);
            renderer.draw_primitive(clip, frame);
            renderer.end_layer();
        } else {
            // Upscaled or smoothed, it's drawn so only for now, as the
            // passes are made ready.
            let mut alone =
                self.upscale.is_none() && !self.smooth && crate::renderer::gpu() && opacity >= 1.0;
            let drawing = crate::swaps::drawing();
            if alone {
                let name = crate::swaps::Name::Video(self.key.clone());
                crate::swaps::drew(name.clone(), &handle, || {
                    std::rc::Rc::new(Shown {
                        shared: Arc::downgrade(&self.shared),
                        key: self.key.clone(),
                        window: drawing,
                    })
                });
                // Beside itself upscaled, one can't follow for both.
                alone = !crate::swaps::otherwise(&name);
            }
            self.shared.drawn(drawing, &self.key, handle.id(), alone);
            // Zoomed, the picture is cut at its tile; cropped, at its part.
            let cut = cut.then_some(if cropped { clip } else { shown });
            self.draw_picture(
                renderer, handle, size, picture, clip, cut, tile, round, opacity,
            );
        }
        self.draw_corners(renderer, tile, shown, round);
    }
}

/// Whether a frame drawn as a picture is upscaled on the CPU first: never
/// while the GPU draws, where this is the video without Upscale for as long
/// as its passes are being compiled, or paused after an error. The CPU's
/// picture is in tiny-skia's BGRA, which the GPU would show with its red and
/// blue swapped.
fn upscaled_on_cpu(upscale: bool, cut: bool, gpu: bool) -> bool {
    upscale && !cut && !gpu
}

impl Video {
    /// The frame drawn as a picture over `picture`, cut at `clip`, on a
    /// layer cut at `cut` while zoomed or cropped: on the CPU, upscaled
    /// first (made at its drawn size, or sharpened).
    #[allow(
        clippy::too_many_arguments,
        reason = "the parts of draw's layout it needs"
    )]
    fn draw_picture(
        &self,
        renderer: &mut Renderer,
        handle: Handle,
        size: (u32, u32),
        picture: Rectangle,
        clip: Rectangle,
        cut: Option<Rectangle>,
        tile: Rectangle,
        round: Option<f32>,
        opacity: f32,
    ) {
        use iced::advanced::{Renderer as _, image::Renderer as _};
        let handle = if upscaled_on_cpu(
            self.upscale.is_some(),
            cut.is_some(),
            crate::renderer::gpu(),
        ) {
            let drawn = (
                (picture.width * self.scale).round() as u32,
                (picture.height * self.scale).round() as u32,
            );
            crate::upscale::cpu(&self.key, &handle, size, drawn).unwrap_or(handle)
        } else {
            handle
        };
        if let Some(cut) = cut {
            renderer.start_layer(cut);
        }
        let image = raster::Image {
            handle,
            filter_method: raster::FilterMethod::Linear,
            rotation: iced::Radians(0.0),
            border_radius: Default::default(),
            opacity,
            snap: true,
        };
        match round {
            // Cut a row at a time at its corners' arcs, under the ring,
            // which covers the cut's steps.
            Some(radius) => {
                for part in rounded_rows(tile, radius) {
                    if let Some(part) = part.intersection(&clip) {
                        renderer.draw_image(image.clone(), picture, part);
                    }
                }
            }
            None => renderer.draw_image(image, picture, clip),
        }
        if cut.is_some() {
            renderer.end_layer();
        }
    }

    /// The tile's corners, cut round by drawing what's behind it over them,
    /// unless the tile glows (`round`), whose picture is cut itself.
    fn draw_corners(
        &self,
        renderer: &mut Renderer,
        tile: Rectangle,
        shown: Rectangle,
        round: Option<f32>,
    ) {
        use iced::advanced::{Renderer as _, image::Renderer as _};
        if let Some((radius, behind)) = self.corners.filter(|_| round.is_none()) {
            // No rounder than the renderers draw the tile's own corners
            // and its speaking ring: half its short side at most.
            let radius = radius.min((tile.width.min(tile.height) / 2.0) as u32);
            if radius == 0 {
                return;
            }
            let side = radius as f32;
            let at = [
                (tile.x, tile.y),
                (tile.x + tile.width - side, tile.y),
                (tile.x + tile.width - side, tile.y + tile.height - side),
                (tile.x, tile.y + tile.height - side),
            ];
            // On a layer of their own, drawn after the picture's: a layer
            // ended hands what comes next to the one under it, which is
            // drawn first, so a covering picture's square corners would
            // show over them.
            renderer.start_layer(shown);
            for (which, (x, y)) in at.into_iter().enumerate() {
                let bounds = Rectangle::new(
                    iced::Point::new(x.round(), y.round()),
                    Size::new(side, side),
                );
                renderer.draw_image(
                    raster::Image {
                        handle: corner(radius, behind, which as u8),
                        filter_method: raster::FilterMethod::Linear,
                        rotation: iced::Radians(0.0),
                        border_radius: Default::default(),
                        opacity: 1.0,
                        snap: true,
                    },
                    bounds,
                    bounds,
                );
            }
            renderer.end_layer();
        }
    }
}

impl<'a, M: 'a> From<Video> for Element<'a, M> {
    fn from(video: Video) -> Self {
        Element::new(video)
    }
}

#[cfg(test)]
mod frame_tests {
    use super::*;

    /// A glowing tile's picture is cut round at its corners: nothing past
    /// the arcs, all of the tile inside them, no row twice.
    #[test]
    fn a_crop_takes_the_frames_middle_at_the_shape_asked() {
        let frame = (1920.0, 1080.0);
        assert_eq!(cropped(frame, (800.0, 600.0), None), frame);
        // Narrower than the frame: its full height. Wider: its full width.
        assert_eq!(
            cropped(frame, (800.0, 600.0), Some(4.0 / 3.0)),
            (1440.0, 1080.0)
        );
        let wide = cropped(frame, (800.0, 600.0), Some(21.0 / 9.0));
        assert_eq!(wide.0, 1920.0);
        assert!((wide.1 - 822.857).abs() < 0.01);
        // The tile's own shape: nothing bare beside it.
        assert_eq!(cropped(frame, (500.0, 500.0), Some(0.0)), (1080.0, 1080.0));
    }

    #[test]
    fn a_glowing_tiles_picture_stops_at_its_round_corners() {
        let tile = Rectangle::new(iced::Point::new(10.0, 20.0), Size::new(200.0, 100.0));
        let radius = 12.0_f32;
        let parts = rounded_rows(tile, radius);
        let area: f32 = parts.iter().map(|part| part.width * part.height).sum();
        let wanted = tile.width * tile.height - (4.0 - std::f32::consts::PI) * radius * radius;
        assert!((area - wanted).abs() < 0.02 * wanted, "{area} for {wanted}");
        // The corner pixel itself is left out; the middle of an edge isn't.
        let has = |x: f32, y: f32| {
            parts
                .iter()
                .any(|part| part.contains(iced::Point::new(x, y)))
        };
        assert!(!has(10.5, 20.5) && !has(209.5, 119.5));
        assert!(has(110.0, 20.5) && has(10.5, 70.0));
        for (index, part) in parts.iter().enumerate() {
            for other in &parts[index + 1..] {
                assert!(
                    part.intersection(other)
                        .is_none_or(|both| both.height < 0.01)
                );
            }
        }
    }

    /// What moves is drawn on the screen's beat, 60 to 240 a second, evenly
    /// whatever a frame took, and never twice for one beat.
    #[test]
    fn whats_drawn_by_itself_keeps_the_screens_beat() {
        let start = std::time::Instant::now();
        for rate in [60_u32, 144, 240] {
            let period = Duration::from_secs(1) / rate;
            let mut now = start;
            for beat in 1..=rate {
                let due = on_beat(start, now, period);
                assert_eq!(due, start + period * beat, "beat {beat} at {rate} Hz");
                // Drawn up to half a frame late, or a hair early.
                now = match beat % 3 {
                    0 => due + period / 2,
                    1 => due,
                    _ => due - period / 8,
                };
            }
            // A frame that took three beats: the next is on the beat again.
            let late = start + period * 13 + period / 3;
            assert_eq!(on_beat(start, late, period), start + period * 14);
        }
    }

    fn fresh(key: &str, time: Option<u64>) -> Fresh {
        Fresh {
            key: key.into(),
            handle: Handle::from_rgba(1, 1, vec![0; 4]),
            size: (1, 1),
            time,
            stamp: None,
        }
    }

    /// A camera wider than its tile shows whole, bars over and under it,
    /// and has its corners cut round on what's behind the tile.
    #[test]
    fn a_wide_camera_is_cut_round_at_its_tiles_corners() {
        crate::tests::install_fonts();
        let shared = Arc::new(Shared::default());
        // White, so the window's byte order doesn't matter.
        let (wide, tall) = (160u32, 60u32);
        let white = vec![255u8; (wide * tall * 4) as usize];
        let _ = shared.found(vec![Fresh {
            key: "bob".into(),
            handle: Handle::from_rgba(wide, tall, white),
            size: (wide, tall),
            time: None,
            stamp: None,
        }]);
        let video = Video::new(&shared, "bob", Color::BLACK).corners(12, 0x00_ff_00);
        let tile: Element<'_, crate::app::Message> = Element::from(video);
        let mut ui = iced_test::Simulator::with_size(
            iced::Settings::default(),
            Size::new(100.0, 80.0),
            iced::widget::container(tile).width(100).height(80),
        );
        // In the window's pixels, which the simulator may scale.
        let (width, height, pixels) = crate::tests::drawn(&mut ui);
        let at = |x: u32, y: u32| {
            let i = ((y * width + x) * 4) as usize;
            [pixels[i], pixels[i + 1], pixels[i + 2]]
        };
        let (right, foot) = (width - 1, height - 1);
        for (x, y) in [(0, 0), (right, 0), (right, foot), (0, foot)] {
            assert_eq!(at(x, y), [0, 255, 0], "corner at {x},{y} is behind");
        }
        assert_eq!(
            at(width / 2, height / 2),
            [255, 255, 255],
            "the picture in the middle"
        );
    }

    #[test]
    fn only_a_first_frame_or_a_messages_video_asks_for_a_view() {
        let shared = Shared::default();
        assert_eq!(shared.found(vec![fresh("bob", None)]), Found::View(None));
        assert!(shared.has("bob"));
        // The next only redraws, the newest drawn from here.
        assert_eq!(shared.found(vec![fresh("bob", None)]), Found::Redraw);
        assert_eq!(
            shared.found(vec![fresh("clip:i/0", Some(40))]),
            Found::View(Some(40)),
            "its bar shows how far it's got"
        );
        // Within the second only its track moves, which reads the time as
        // it's drawn; the next second changes the words beside it.
        assert_eq!(
            shared.found(vec![fresh("bob", None), fresh("clip:i/0", Some(80))]),
            Found::Redraw
        );
        assert_eq!(shared.time_of("clip:i/0"), Some(80));
        let views = (1..=60)
            .filter(|frame| {
                let asked = shared.found(vec![fresh("clip:i/0", Some(frame * 33))]);
                asked != Found::Redraw
            })
            .count();
        assert_eq!(views, 1, "one view for two seconds' 60 frames");
        // Its bar hidden, it only redraws, and how far it got is kept.
        shared.show_bar(false);
        assert_eq!(
            shared.found(vec![fresh("clip:i/0", Some(3120))]),
            Found::Redraw
        );
        assert_eq!((shared.unsaid(), shared.unsaid()), (Some(3120), None));
        shared.show_bar(true);
        assert_eq!(
            shared.found(vec![fresh("clip:i/0", Some(4160))]),
            Found::View(Some(4160))
        );
        // What no longer shows goes.
        shared.set(Sources::default());
        assert!(!shared.has("bob") && shared.frame("clip:i/0").is_none());
    }

    /// A video's frame redraws the windows that show it and no other: its
    /// picture alone, or all of the window where something else is drawn by
    /// it.
    #[test]
    fn a_frame_redraws_only_the_windows_that_show_it() {
        let shared = Shared::default();
        let _ = shared.found(vec![fresh("bob", None), fresh("clip:i/0", Some(40))]);
        let (call, chat, other) = (
            window::Id::unique(),
            window::Id::unique(),
            window::Id::unique(),
        );
        let id = |key: &str| shared.frame(key).unwrap().0.id();
        let draws = |window, time, key: &str, alone| {
            shared.drawn(Some((window, time)), key, id(key), alone);
        };
        draws(call, 1, "bob", true);
        draws(chat, 1, "clip:i/0", true);
        // Its bar is drawn by the frame's time.
        draws(chat, 1, "clip:i/0", false);
        draws(other, 1, "bob", true);
        // Drawn since, the third shows him no more.
        draws(other, 2, "clip:i/0", true);
        assert!(shared.behind().is_empty(), "each shows the newest");

        let _ = shared.found(vec![fresh("bob", None)]);
        assert_eq!(shared.behind(), [(call, Ask::Pictures)]);
        // Put in the window, that's done.
        draws(call, 2, "bob", true);
        assert!(shared.behind().is_empty());

        let _ = shared.found(vec![fresh("clip:i/0", Some(80))]);
        let behind = shared.behind();
        assert_eq!(behind.len(), 2);
        assert!(behind.contains(&(chat, Ask::Whole)));
        assert!(behind.contains(&(other, Ask::Pictures)));
        // Drawn nowhere, as a tile scrolled out of sight.
        draws(call, 3, "clip:i/0", true);
        draws(chat, 2, "clip:i/0", true);
        draws(other, 3, "clip:i/0", true);
        let _ = shared.found(vec![fresh("bob", None)]);
        assert!(shared.behind().is_empty());
        // Gone, no window is kept for it.
        shared.set(Sources::default());
        assert!(shared.windows.lock().unwrap().is_empty());
    }

    /// An upscaled video's new frame goes in what its window drew, whose
    /// picture alone is drawn again; one of another size, or a source that
    /// went, has it drawn whole.
    #[test]
    fn an_upscaled_videos_frames_need_no_whole_frame() {
        use crate::swaps::Step;
        let shared = Arc::new(Shared::default());
        let _ = shared.found(vec![fresh("bob", None)]);
        let (handle, size) = shared.frame("bob").expect("it came");
        let tile = Rectangle::with_size(Size::new(8.0, 8.0));
        let drawn =
            crate::upscale::gpu::Upscaled::new("bob", &handle, size, tile, (tile, 0.0), 1.0, false)
                .expect("pixels");
        let window = Some((window::Id::unique(), 1));
        let shown = Shown {
            shared: Arc::downgrade(&shared),
            key: "bob".into(),
            window,
        };
        shared.drawn(window, "bob", handle.id(), true);
        let step = follows(shown, drawn.follower(), size, (false, false));
        let now = std::time::Instant::now();
        assert_eq!(step(now), (Step::Next(None), false), "nothing new");
        let _ = shared.found(vec![fresh("bob", None)]);
        let behind = shared.behind();
        assert_eq!((behind.len(), behind[0].1), (1, Ask::Pictures));
        assert_eq!(step(now), (Step::Next(None), true), "alone");
        assert!(shared.behind().is_empty(), "the window has it");
        assert_eq!(step(now), (Step::Next(None), false), "once");
        shared.put("bob", (2, 2));
        assert_eq!(step(now), (Step::Whole, false), "of another size");
        shared.set(Sources::default());
        assert_eq!(step(now), (Step::Whole, false), "gone");
    }

    /// A picture's fade and zoom are its source's, not its widget's: a tile
    /// made again elsewhere (someone joined, the grid reflowed) doesn't fade
    /// in again from its placeholder, nor lose or swap its zoom.
    /// A stream's frames, decoded and taken in unevenly, are stamped on the
    /// line of its source's clock, set by the earliest that came; a jump
    /// in its clock starts it over.
    #[test]
    fn a_streams_frames_are_stamped_by_its_clock() {
        let start = std::time::Instant::now();
        let mut clock = None;
        let ms = |ms: u64| Duration::from_millis(ms);
        // Filmed 1/60 s apart, come 0 to 9 ms late, the third earliest.
        let late = [5, 9, 0, 7, 3, 8];
        let stamps: Vec<Stamp> = late
            .iter()
            .enumerate()
            .map(|(n, late)| {
                let micros = n as u64 * 16_667;
                filmed_by(
                    &mut clock,
                    (micros, false),
                    start + Duration::from_micros(micros) + ms(*late),
                )
            })
            .collect();
        assert!(stamps[0].restart, "the first starts the clock");
        // From the earliest on, each is its time on the line, however late.
        let line = stamps[2].filmed - Duration::from_micros(2 * 16_667);
        for (n, stamp) in stamps.iter().enumerate().skip(2) {
            let off = stamp.filmed - (line + Duration::from_micros(n as u64 * 16_667));
            assert!(off < Duration::from_micros(2), "frame {n} off by {off:?}");
            assert!(!stamp.restart);
        }
        let jumped = filmed_by(&mut clock, (6 * 16_667, true), start + ms(200));
        assert!(
            jumped.restart,
            "a jump in the source's clock starts it over"
        );
        assert_eq!(jumped.filmed, start + ms(200));
    }

    /// Its red and blue swapped for the tenth of a second Upscale's passes
    /// took to compile.
    #[test]
    fn a_frame_the_gpu_draws_is_never_upscaled_on_the_cpu() {
        assert!(upscaled_on_cpu(true, false, false));
        assert!(!upscaled_on_cpu(true, false, true), "BGRA on the GPU");
        assert!(!upscaled_on_cpu(true, true, false), "a cut one is as it is");
        assert!(!upscaled_on_cpu(false, false, false));
    }

    /// The window minimised, or its call covered, a camera's frames neither
    /// redraw it nor are taken, until it draws the camera again.
    #[test]
    fn a_camera_not_drawn_redraws_nothing() {
        let feed = Feed::new();
        let shared = Shared::default();
        shared.set(Sources {
            feeds: vec![("bob".into(), feed.clone())],
            ..Sources::default()
        });
        let _ = shared.found(vec![fresh("bob", None)]);
        let long_ago = std::time::Instant::now().checked_sub(UNDRAWN).unwrap();
        let undrawn = || shared.undrawn.lock().unwrap().contains_key("bob");
        shared
            .undrawn
            .lock()
            .unwrap()
            .insert("bob".into(), long_ago);
        feed.write(1, 1, |pixels| pixels.fill(1));
        assert!(shared.take().is_empty());
        assert!(shared.skipped.load(Ordering::Relaxed));
        assert!(feed.take(|_| ()).is_some(), "it waits in its feed");
        // Drawn again: the task is told to look, and takes the next.
        shared.taken("bob");
        assert!(!undrawn() && !shared.skipped.load(Ordering::Relaxed));
        // Its picture gone, as with its tile, nothing is drawn to say so:
        // the next is taken all the same.
        shared
            .undrawn
            .lock()
            .unwrap()
            .insert("bob".into(), long_ago);
        shared.newest.lock().unwrap().clear();
        assert!(!shared.has("bob"));
        let _ = shared.take();
        assert!(!shared.skipped.load(Ordering::Relaxed));
    }

    #[test]
    fn a_pictures_fade_and_zoom_stay_with_its_source() {
        let shared = Shared::default();
        let _ = shared.found(vec![fresh("bob", None)]);
        let first = shared.first("bob").expect("its first frame came");
        shared.zoom_to("bob", 2.0, (5.0, -3.0));
        assert!(shared.zoomed("bob"));
        // More frames, at another size as its tile changes.
        let _ = shared.found(vec![fresh("bob", None), fresh("alice", None)]);
        assert_eq!(shared.first("bob"), Some(first), "no fade again");
        assert_eq!(shared.zoom_of("bob"), (2.0, (5.0, -3.0)));
        assert_eq!(shared.zoom_of("alice"), (1.0, (0.0, 0.0)), "hers is hers");
        // Gone from sight and back, it starts again whole.
        shared.set(Sources::default());
        let _ = shared.found(vec![fresh("bob", None)]);
        assert!(!shared.zoomed("bob"));
    }
}
