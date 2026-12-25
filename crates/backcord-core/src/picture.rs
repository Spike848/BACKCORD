//! Moving pictures shown in the window, such as a camera in a call: each is
//! made at the size it's shown, straight into memory the UI shows without a
//! copy, in a few buffers [`Feed`] reuses frame after frame.

use std::{
    any::Any,
    ffi::{c_int, c_uchar},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Instant,
};

/// A picture's planes as native code lays them out; see `native/picture.c`.
#[repr(C)]
pub(crate) struct RawPicture {
    pub width: c_int,
    pub height: c_int,
    pub y: *const c_uchar,
    pub u: *const c_uchar,
    pub v: *const c_uchar,
    pub y_stride: c_int,
    pub u_stride: c_int,
    pub v_stride: c_int,
}

unsafe extern "C" {
    #[allow(clippy::too_many_arguments, reason = "the C function's parameters")]
    fn backcord_i420_scale(
        picture: *const RawPicture,
        y: *mut c_uchar,
        y_stride: c_int,
        u: *mut c_uchar,
        u_stride: c_int,
        v: *mut c_uchar,
        v_stride: c_int,
        width: c_int,
        height: c_int,
    );
    #[cfg(test)]
    fn backcord_i420_to_rgba(
        picture: *const RawPicture,
        scratch: *mut c_uchar,
        rgba: *mut c_uchar,
        stride: c_int,
        width: c_int,
        height: c_int,
        bt709: c_int,
    );
    #[allow(clippy::too_many_arguments, reason = "the C function's parameters")]
    fn backcord_argb_to_h420(
        argb: *const c_uchar,
        source_stride: c_int,
        source_width: c_int,
        source_height: c_int,
        scratch: *mut c_uchar,
        y: *mut c_uchar,
        y_stride: c_int,
        u: *mut c_uchar,
        u_stride: c_int,
        v: *mut c_uchar,
        v_stride: c_int,
        width: c_int,
        height: c_int,
    );
}

/// The colours a picture's YUV stands for, both in the limited range.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Colours {
    #[default]
    Bt601,
    Bt709,
}

impl Colours {
    /// A camera's: the matrix its stream says, when it says BT.601's or
    /// BT.709's, as a phone filming HD in BT.709 does; else BT.601's,
    /// which webcams film in and BACKCORD and Discord's clients send
    /// unsaid or say.
    pub fn of_camera(said: Option<Self>) -> Self {
        said.unwrap_or(Self::Bt601)
    }

    /// A stream's, by its height: BT.709 above 360 lines, BT.601 at or
    /// below, as Discord's client takes them whatever the stream says, so
    /// its viewers see the same colours at every quality.
    pub fn of_stream(height: u32) -> Self {
        if height > 360 {
            Self::Bt709
        } else {
            Self::Bt601
        }
    }
}

/// An ARGB picture (B, G, R, A in memory, as screens are captured) of
/// `source` size with rows `stride` bytes apart, scaled down to `width` by
/// `height` through `scratch`, which it sizes and keeps, as BT.709's I420
/// in `y`, `u` and `v` at `strides`.
#[allow(
    clippy::too_many_arguments,
    reason = "an ARGB picture in, I420 planes out"
)]
pub fn argb_to_h420(
    argb: &[u8],
    stride: u32,
    source: (u32, u32),
    scratch: &mut Vec<u8>,
    (y, u, v): (&mut [u8], &mut [u8], &mut [u8]),
    strides: (u32, u32, u32),
    width: u32,
    height: u32,
) {
    let (chroma_width, chroma_rows) = (width.div_ceil(2), height.div_ceil(2) as usize);
    assert!(source.0 >= width && source.1 >= height && stride >= source.0 * 4);
    assert!(argb.len() >= stride as usize * (source.1 as usize - 1) + source.0 as usize * 4);
    assert!(strides.0 >= width && y.len() >= strides.0 as usize * height as usize);
    assert!(strides.1 >= chroma_width && u.len() >= strides.1 as usize * chroma_rows);
    assert!(strides.2 >= chroma_width && v.len() >= strides.2 as usize * chroma_rows);
    if source != (width, height) {
        scratch.resize(width as usize * height as usize * 4, 0);
    }
    // SAFETY: the sizes were checked above, and `scratch` holds the scaled
    // picture when there is one.
    unsafe {
        backcord_argb_to_h420(
            argb.as_ptr(),
            stride as c_int,
            source.0 as c_int,
            source.1 as c_int,
            scratch.as_mut_ptr(),
            y.as_mut_ptr(),
            strides.0 as c_int,
            u.as_mut_ptr(),
            strides.1 as c_int,
            v.as_mut_ptr(),
            strides.2 as c_int,
            width as c_int,
            height as c_int,
        );
    }
}

/// An I420 picture's planes, borrowed from whoever made it.
#[derive(Clone, Copy)]
pub struct I420<'a> {
    pub width: u32,
    pub height: u32,
    pub y: &'a [u8],
    pub u: &'a [u8],
    pub v: &'a [u8],
    /// Bytes a row of luma, then of each chroma plane.
    pub strides: [u32; 3],
}

impl<'a> I420<'a> {
    /// The planes `raw` points at, or none for an empty picture.
    ///
    /// # Safety
    /// `raw`'s planes must hold its height in rows of luma and half as many
    /// of each chroma plane, at its strides, for `'a`.
    #[cfg(any(target_os = "linux", windows))]
    pub(crate) unsafe fn from_raw(raw: &RawPicture) -> Option<Self> {
        if raw.width <= 0
            || raw.height <= 0
            || raw.y_stride <= 0
            || raw.u_stride <= 0
            || raw.v_stride <= 0
        {
            return None;
        }
        let (width, height) = (raw.width as u32, raw.height as u32);
        let chroma = height.div_ceil(2) as usize;
        // SAFETY: as the caller promised.
        let plane = |data: *const c_uchar, stride: c_int, rows: usize| unsafe {
            std::slice::from_raw_parts(data, stride as usize * rows)
        };
        Some(Self {
            width,
            height,
            y: plane(raw.y, raw.y_stride, height as usize),
            u: plane(raw.u, raw.u_stride, chroma),
            v: plane(raw.v, raw.v_stride, chroma),
            strides: [
                raw.y_stride as u32,
                raw.u_stride as u32,
                raw.v_stride as u32,
            ],
        })
    }

    pub(crate) fn raw(&self) -> RawPicture {
        RawPicture {
            width: self.width as c_int,
            height: self.height as c_int,
            y: self.y.as_ptr(),
            u: self.u.as_ptr(),
            v: self.v.as_ptr(),
            y_stride: self.strides[0] as c_int,
            u_stride: self.strides[1] as c_int,
            v_stride: self.strides[2] as c_int,
        }
    }

    /// The picture scaled to `width` by `height` (each at least 1), averaging
    /// the pixels each covers, into `buffer`, which keeps its allocation
    /// from one picture to the next.
    pub fn scaled<'b>(&self, buffer: &'b mut Vec<u8>, width: u32, height: u32) -> I420<'b> {
        let (w, h) = (self.width as usize, self.height as usize);
        let rows = [h, h.div_ceil(2), h.div_ceil(2)];
        let widths = [w, w.div_ceil(2), w.div_ceil(2)];
        for (index, plane) in [self.y, self.u, self.v].into_iter().enumerate() {
            let stride = self.strides[index] as usize;
            assert!(stride >= widths[index] && plane.len() >= stride * rows[index]);
        }
        let (width, height) = (width.max(1), height.max(1));
        let luma = width as usize * height as usize;
        let chroma_width = width.div_ceil(2);
        let chroma = chroma_width as usize * height.div_ceil(2) as usize;
        buffer.resize(luma + 2 * chroma, 0);
        let (y, rest) = buffer.split_at_mut(luma);
        let (u, v) = rest.split_at_mut(chroma);
        // SAFETY: the source's planes hold its rows at its strides, as
        // checked; each plane written holds its rows at the stride given.
        unsafe {
            backcord_i420_scale(
                &self.raw(),
                y.as_mut_ptr(),
                width as c_int,
                u.as_mut_ptr(),
                chroma_width as c_int,
                v.as_mut_ptr(),
                chroma_width as c_int,
                width as c_int,
                height as c_int,
            );
        }
        I420 {
            width,
            height,
            y,
            u,
            v,
            strides: [width, chroma_width, chroma_width],
        }
    }

    /// Writes the picture scaled to `width` by `height` as RGBA into `rgba`,
    /// `width * 4` bytes a row.
    pub fn to_rgba(&self, rgba: &mut [u8], width: u32, height: u32) {
        self.to_rgba_as(rgba, width, height, Colours::Bt601);
    }

    /// [`Self::to_rgba`], for a picture of `colours`.
    pub fn to_rgba_as(&self, rgba: &mut [u8], width: u32, height: u32, colours: Colours) {
        assert!(rgba.len() >= width as usize * height as usize * 4);
        // Read at each plane's stride, trusted to be there.
        let (w, h) = (self.width as usize, self.height as usize);
        let rows = [h, h.div_ceil(2), h.div_ceil(2)];
        let widths = [w, w.div_ceil(2), w.div_ceil(2)];
        for (index, plane) in [self.y, self.u, self.v].into_iter().enumerate() {
            let stride = self.strides[index] as usize;
            assert!(stride >= widths[index] && plane.len() >= stride * rows[index]);
        }
        // As Discord draws a call's video, at any size; libyuv's fixed point
        // colours were off (BT.709's blue clipped), and its box filter
        // sampled differently.
        crate::picture_scale::i420_to_rgba(self, rgba, width, height, colours);
    }

    /// libyuv's conversion, scaling first with its box filter (bilinear
    /// growing) when the size differs: how BACKCORD drew pictures before,
    /// kept to measure against.
    #[cfg(test)]
    pub(crate) fn libyuv_rgba(
        &self,
        scratch: &mut Vec<u8>,
        rgba: &mut [u8],
        width: u32,
        height: u32,
        colours: Colours,
    ) {
        if (width, height) != (self.width, self.height) {
            let chroma = width.div_ceil(2) as usize * height.div_ceil(2) as usize;
            scratch.resize(width as usize * height as usize + 2 * chroma, 0);
        }
        let raw = self.raw();
        // SAFETY: the planes outlive the call, `scratch` holds an I420
        // picture of the target size when it's needed, and `rgba` its RGBA.
        unsafe {
            backcord_i420_to_rgba(
                &raw,
                scratch.as_mut_ptr(),
                rgba.as_mut_ptr(),
                (width * 4) as c_int,
                width as c_int,
                height as c_int,
                c_int::from(colours == Colours::Bt709),
            );
        }
    }
}

/// The size a `width` by `height` picture is drawn at to fit inside
/// `bounds`, keeping its shape, as Discord draws a call's video: larger
/// too where `grow`, rounded to whole pixels; else as [`fit`].
pub fn fit_shown(width: u32, height: u32, bounds: (u32, u32), grow: bool) -> (u32, u32) {
    if !grow {
        return fit(width, height, bounds);
    }
    let scale = f64::min(
        f64::from(bounds.0) / f64::from(width.max(1)),
        f64::from(bounds.1) / f64::from(height.max(1)),
    );
    let round = |value: f64| (value.round() as u32).max(1);
    (
        round(f64::from(width) * scale),
        round(f64::from(height) * scale),
    )
}

/// The size a `width` by `height` picture takes to fit inside `bounds`,
/// keeping its shape, never larger than it is, at even sizes.
pub fn fit(width: u32, height: u32, (max_width, max_height): (u32, u32)) -> (u32, u32) {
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

/// Unmirrored Camera: this account's own camera shows as others see it.
static UNMIRRORED: AtomicBool = AtomicBool::new(false);

/// Sets whether this account's own camera shows unmirrored, as others see
/// it, rather than as a mirror would.
pub fn set_unmirrored(on: bool) {
    UNMIRRORED.store(on, Ordering::Relaxed);
}

/// How a picture turns to stand upright: quarter turns clockwise, then a
/// flip left to right, as a phone's camera says of each frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Turn {
    /// Quarter turns clockwise, 0 to 3.
    pub turns: u8,
    pub flip: bool,
}

impl Turn {
    /// The upright size of a `width` by `height` picture.
    pub fn upright(self, width: u32, height: u32) -> (u32, u32) {
        if self.turns % 2 == 1 {
            (height, width)
        } else {
            (width, height)
        }
    }
}

/// Turns `width` by `height` RGBA pixels a quarter clockwise (`turns` 1) or
/// three quarters (3) into `upright`, `height` by `width`.
fn turn_quarter(pixels: &[u8], width: u32, height: u32, turns: u8, upright: &mut [u8]) {
    let (width, height) = (width as usize, height as usize);
    let from = pixels.as_chunks::<4>().0;
    let to = &mut upright.as_chunks_mut::<4>().0[..width * height];
    // The upright picture is `height` wide: its row y is the source's
    // column y, read bottom up for a clockwise turn, top down otherwise.
    for (y, row) in to.chunks_exact_mut(height).enumerate() {
        for (x, pixel) in row.iter_mut().enumerate() {
            let (column, line) = if turns == 1 {
                (y, height - 1 - x)
            } else {
                (width - 1 - y, x)
            };
            *pixel = from[line * width + column];
        }
    }
}

/// Memory a frame's RGBA pixels are made in, which the UI shows as it is.
pub trait FrameBuffer: Any + Send {
    fn size(&self) -> (u32, u32);
    /// The pixels to write, `width * 4` bytes a row.
    fn pixels_mut(&mut self) -> &mut [u8];
}

/// A frame buffer without a UI: a plain vector.
struct Plain {
    size: (u32, u32),
    pixels: Vec<u8>,
}

impl FrameBuffer for Plain {
    fn size(&self) -> (u32, u32) {
        self.size
    }

    fn pixels_mut(&mut self) -> &mut [u8] {
        &mut self.pixels
    }
}

/// Makes a buffer for a `width` by `height` frame.
pub type MakeFrame = fn(u32, u32) -> Box<dyn FrameBuffer>;

static MAKE_FRAME: OnceLock<MakeFrame> = OnceLock::new();

/// Makes every frame buffer with `make` from now on: the UI's own kind, so
/// it shows them without a copy.
pub fn set_frame_buffers(make: MakeFrame) {
    let _ = MAKE_FRAME.set(make);
}

static FRAME_WAKE: OnceLock<fn()> = OnceLock::new();

/// Calls `wake` each time any feed has a new frame for the UI to take, from
/// the thread that made it: a UI that draws only when told can wait for
/// frames rather than look for them. A stream worker's frames wake it too,
/// from the thread that reads the worker's reports (see
/// [`crate::frames`]).
pub fn set_frame_wake(wake: fn()) {
    let _ = FRAME_WAKE.set(wake);
}

/// Whether the UI asked to be woken for each frame.
#[cfg_attr(
    not(feature = "discord"),
    allow(dead_code, reason = "only Discord uses it")
)]
pub(crate) fn wakes_for_frames() -> bool {
    FRAME_WAKE.get().is_some()
}

/// Tells the UI a frame is there to take, if it asked.
pub(crate) fn frame_made() {
    if let Some(wake) = FRAME_WAKE.get() {
        wake();
    }
}

fn make_frame(width: u32, height: u32) -> Box<dyn FrameBuffer> {
    match MAKE_FRAME.get() {
        Some(make) => make(width, height),
        None => Box::new(Plain {
            size: (width, height),
            pixels: vec![0; width as usize * height as usize * 4],
        }),
    }
}

/// When a frame was filmed, as its source's clock says, in this machine's
/// time; and whether its source started over with it (a camera's decoder
/// from a keyframe after a loss), so nothing is made between it and the
/// frames before. AI Smoothness paces the pictures it makes by these.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub filmed: Instant,
    pub restart: bool,
}

/// The most buffers a feed keeps: one being written, one waiting for the
/// UI, the one on screen, and the one before it, which the renderer may
/// still hold until it draws the new one.
const BUFFERS: usize = 4;

/// One place on screen a moving picture shows, such as someone's tile in a
/// call: the size the UI shows it at, and its newest frame. Whoever makes
/// the pictures writes frames at that size; the UI takes the newest when it
/// draws. Neither waits on the other for longer than a swap.
#[derive(Clone, Default)]
pub struct Feed(Arc<Shared>);

#[derive(Default)]
struct Shared {
    /// The size shown, in pixels, as width and height in a word; zero while
    /// it isn't on screen.
    shown_at: AtomicU64,
    /// Whether it shows large, as the call's focused tile.
    large: AtomicBool,
    /// Made no larger than it comes, for the UI to grow (its Upscale);
    /// else made at the size it shows, larger too.
    kept_small: AtomicBool,
    buffers: Mutex<Buffers>,
    /// Told whenever the size shown changes, or whether it's large, for a
    /// sender to match.
    shown: Option<Arc<tokio::sync::Notify>>,
}

#[derive(Default)]
struct Buffers {
    /// Written and not taken yet, and when it was filmed.
    fresh: Option<Box<dyn FrameBuffer>>,
    fresh_stamp: Option<Stamp>,
    /// What the next frame written was filmed at, as its source said.
    next_stamp: Option<Stamp>,
    /// On screen, and the one before it.
    shown: Option<Box<dyn FrameBuffer>>,
    retired: Option<Box<dyn FrameBuffer>>,
    spare: Vec<Box<dyn FrameBuffer>>,
    /// Buffers made, including the one being written.
    made: usize,
    /// The frames written since the UI last took one.
    unread: crate::frames::Unread,
}

impl Buffers {
    fn give_back(&mut self, buffer: Box<dyn FrameBuffer>) {
        self.spare.push(buffer);
    }
}

impl std::fmt::Debug for Feed {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Feed")
            .field("shown_at", &self.shown_at())
            .finish_non_exhaustive()
    }
}

impl PartialEq for Feed {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Feed {}

impl Feed {
    pub fn new() -> Self {
        Self::default()
    }

    /// A feed that tells `shown` whenever the size it shows at changes, or
    /// whether it shows large, so whoever sends its pictures can send them
    /// to match, or stop.
    pub fn watched(shown: Arc<tokio::sync::Notify>) -> Self {
        Self(Arc::new(Shared {
            shown: Some(shown),
            ..Shared::default()
        }))
    }

    /// The UI shows the feed at `width` by `height` pixels, or nowhere.
    pub fn show_at(&self, size: Option<(u32, u32)>) {
        let word = size.map_or(0, |(width, height)| {
            u64::from(width) << 32 | u64::from(height)
        });
        if self.0.shown_at.swap(word, Ordering::Relaxed) != word {
            if size.is_none() {
                self.release();
            }
            if let Some(shown) = &self.0.shown {
                shown.notify_one();
            }
        }
    }

    /// The UI shows the feed large, as the tile in focus, or not.
    pub fn show_large(&self, large: bool) {
        if self.0.large.swap(large, Ordering::Relaxed) != large
            && let Some(shown) = &self.0.shown
        {
            shown.notify_one();
        }
    }

    /// Whether pictures are made larger than they come where the feed
    /// shows larger, as Discord draws them; not while the UI grows them
    /// itself.
    pub fn grow(&self, grow: bool) {
        self.0.kept_small.store(!grow, Ordering::Relaxed);
    }

    /// Whether the UI shows the feed large.
    pub fn shown_large(&self) -> bool {
        self.0.large.load(Ordering::Relaxed)
    }

    /// The size the UI shows the feed at, in pixels, while it's on screen.
    pub fn shown_at(&self) -> Option<(u32, u32)> {
        let word = self.0.shown_at.load(Ordering::Relaxed);
        (word != 0).then_some(((word >> 32) as u32, word as u32))
    }

    /// The size a `width` by `height` picture is made at for this feed:
    /// fitted inside where it shows ([`fit_shown`]). None while it isn't
    /// on screen.
    pub fn size_for(&self, width: u32, height: u32) -> Option<(u32, u32)> {
        let grow = !self.0.kept_small.load(Ordering::Relaxed);
        self.shown_at()
            .map(|bounds| fit_shown(width, height, bounds, grow))
    }

    /// Makes the next frame, `width` by `height` RGBA pixels, with `fill`.
    pub fn write(&self, width: u32, height: u32, fill: impl FnOnce(&mut [u8])) {
        let reuse = {
            let mut buffers = self.lock();
            // A frame the UI hasn't taken was never on screen, so it's free.
            let reused = buffers.fresh.take().or_else(|| buffers.spare.pop());
            match reused {
                Some(buffer) if buffer.size() == (width, height) => Some(buffer),
                // The size changed: that buffer goes, and a new one comes.
                Some(_) => None,
                None if buffers.made >= BUFFERS => {
                    // Every buffer is on screen or about to be; drop this frame.
                    return;
                }
                None => {
                    buffers.made += 1;
                    None
                }
            }
        };
        let mut buffer = reuse.unwrap_or_else(|| make_frame(width, height));
        fill(buffer.pixels_mut());
        {
            let mut buffers = self.lock();
            // Released while this one was written: it counts again.
            buffers.made = buffers.made.max(1);
            // Unstamped, it was filmed as it was made.
            let mut stamp = buffers.next_stamp.take().unwrap_or(Stamp {
                filmed: Instant::now(),
                restart: false,
            });
            if let Some(older) = buffers.fresh.replace(buffer) {
                buffers.give_back(older);
                // A start over the UI never took is this one's.
                stamp.restart |= buffers.fresh_stamp.is_some_and(|older| older.restart);
            }
            buffers.fresh_stamp = Some(stamp);
            buffers.unread.made(Instant::now());
        }
        frame_made();
    }

    /// Whether the next frame needn't be made: the UI has taken none for a
    /// while, so nobody sees them, as with the window minimised, and the last
    /// is recent. False again as soon as the UI takes one.
    pub fn unseen(&self) -> bool {
        self.lock().unread.rests(Instant::now())
    }

    /// Writes each picture it's given into this feed, at the size it shows.
    /// Off screen, pictures go nowhere, and while nobody sees them they're
    /// made once a second ([`Self::unseen`]).
    pub fn sink(&self) -> impl FnMut(&I420<'_>) + Send + 'static {
        let mut sink = self.turning_sink();
        move |picture| sink(picture, Turn::default())
    }

    /// As [`Self::sink`], mirrored, as people see themselves: a camera
    /// filming its own person shows them as a mirror would.
    pub fn mirrored_sink(&self) -> impl FnMut(&I420<'_>) + Send + 'static {
        let mut sink = self.turning_sink();
        // Unmirrored Camera shows it as others see it, from the next
        // picture on.
        move |picture| {
            let turn = Turn {
                turns: 0,
                flip: !UNMIRRORED.load(Ordering::Relaxed),
            };
            sink(picture, turn);
        }
    }

    /// As [`Self::sink`], each picture turned upright as it says first, as
    /// a phone's camera sends them, and made at the size the upright
    /// picture fits where it shows. An upright picture costs nothing more;
    /// one turned a quarter is scaled into a buffer of the shown size, kept
    /// while pictures come turned, and turned from there into the frame.
    pub fn turning_sink(&self) -> impl FnMut(&I420<'_>, Turn) + Send + 'static {
        let mut sink = self.coloured_sink();
        move |picture, turn| sink(picture, turn, Colours::Bt601)
    }

    /// As [`Self::turning_sink`], each picture in the colours given, as a
    /// camera's stream says them.
    pub fn coloured_sink(&self) -> impl FnMut(&I420<'_>, Turn, Colours) + Send + 'static {
        let feed = self.clone();
        let mut turned = vec![];
        move |picture, turn, colours| {
            if feed.unseen() {
                return;
            }
            let quarter = turn.turns % 2 == 1;
            let (upright_width, upright_height) = turn.upright(picture.width, picture.height);
            let Some((width, height)) = feed.size_for(upright_width, upright_height) else {
                return;
            };
            if !quarter {
                // Not needed while upright or upside down.
                turned = vec![];
            }
            feed.write(width, height, |rgba| {
                let rgba = &mut rgba[..width as usize * height as usize * 4];
                if quarter {
                    // Scaled as it came, on its side, then turned.
                    turned.resize(rgba.len(), 0);
                    picture.to_rgba_as(&mut turned, height, width, colours);
                    turn_quarter(&turned, height, width, turn.turns, rgba);
                } else {
                    picture.to_rgba_as(rgba, width, height, colours);
                    if turn.turns == 2 {
                        rgba.as_chunks_mut::<4>().0.reverse();
                    }
                }
                if turn.flip {
                    for row in rgba.chunks_exact_mut(width as usize * 4) {
                        row.as_chunks_mut::<4>().0.reverse();
                    }
                }
            });
        }
    }

    /// The next frame written was filmed as `stamp` says.
    pub fn stamp_next(&self, mut stamp: Stamp) {
        let mut buffers = self.lock();
        // A start over at a picture that wasn't made is this one's.
        stamp.restart |= buffers.next_stamp.is_some_and(|unmade| unmade.restart);
        buffers.next_stamp = Some(stamp);
    }

    /// Calls `show` with the newest frame, if one came since the last call.
    /// The UI shows it until the next frame it takes.
    pub fn take<T>(&self, show: impl FnOnce(&dyn FrameBuffer) -> T) -> Option<T> {
        self.take_stamped(|buffer, _| show(buffer))
    }

    /// As [`Self::take`], with when the frame was filmed, where its source
    /// said.
    pub fn take_stamped<T>(
        &self,
        show: impl FnOnce(&dyn FrameBuffer, Option<Stamp>) -> T,
    ) -> Option<T> {
        let mut buffers = self.lock();
        let fresh = buffers.fresh.take()?;
        buffers.unread.taken();
        let stamp = buffers.fresh_stamp.take();
        let shown = show(fresh.as_ref(), stamp);
        // The one before last can't be on screen any more.
        let retired = buffers.shown.replace(fresh);
        if let Some(gone) = std::mem::replace(&mut buffers.retired, retired) {
            buffers.give_back(gone);
        }
        Some(shown)
    }

    /// Lets go of every buffer, as when the picture leaves the screen. The
    /// UI keeps its own handle on what it shows.
    pub fn release(&self) {
        *self.lock() = Buffers::default();
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Buffers> {
        self.0
            .buffers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_camera_is_made_whole_inside_where_it_shows() {
        // An upright camera in a wide tile: as tall as the tile, bars beside.
        let feed = Feed::new();
        feed.show_at(Some((600, 338)));
        assert_eq!(feed.size_for(720, 1280), Some((190, 338)));
    }

    fn first(buffer: &dyn FrameBuffer) -> u8 {
        (buffer as &dyn Any)
            .downcast_ref::<Plain>()
            .map_or(0, |plain| plain.pixels[0])
    }

    #[test]
    fn the_newest_frame_shows_and_buffers_come_round_again() {
        let feed = Feed::new();
        assert_eq!(feed.size_for(1280, 720), None, "not on screen");
        feed.show_at(Some((320, 240)));
        assert_eq!(feed.size_for(1280, 720), Some((320, 180)));
        // Shown larger than it comes, it's made larger, as Discord draws
        // it; not while the UI grows it itself.
        feed.show_at(Some((1920, 1200)));
        assert_eq!(feed.size_for(1280, 720), Some((1920, 1080)));
        feed.grow(false);
        assert_eq!(feed.size_for(1280, 720), Some((1280, 720)));
        feed.grow(true);
        feed.show_at(Some((320, 240)));
        assert!(feed.take(first).is_none());
        feed.write(2, 2, |pixels| pixels.fill(1));
        feed.write(2, 2, |pixels| pixels.fill(2));
        assert_eq!(feed.take(first), Some(2), "only the newest");
        assert!(feed.take(first).is_none(), "taken once");
        for value in 3..20 {
            feed.write(2, 2, |pixels| pixels.fill(value));
            assert_eq!(feed.take(first), Some(value));
        }
        assert!(feed.lock().made <= BUFFERS, "{} buffers", feed.lock().made);
        // Off screen, the buffers go.
        feed.show_at(None);
        assert_eq!(feed.lock().made, 0);
        assert!(feed.lock().shown.is_none());
    }

    /// A camera's pictures while the window is minimised: decoded, but not
    /// scaled and coloured until the window takes one again.
    #[test]
    fn a_feed_nobody_takes_from_rests() {
        let feed = Feed::new();
        feed.show_at(Some((2, 2)));
        let mut sink = feed.sink();
        let mut film = |light: u8| {
            sink(&I420 {
                width: 2,
                height: 2,
                y: &[light; 4],
                u: &[128],
                v: &[128],
                strides: [2, 1, 1],
            });
        };
        film(40);
        // None taken for over a second, the last one made just now.
        let now = Instant::now();
        let long_ago = now.checked_sub(std::time::Duration::from_secs(5)).unwrap();
        let mut unread = crate::frames::Unread::default();
        unread.made(long_ago);
        unread.made(now);
        feed.lock().unread = unread;
        assert!(feed.unseen());
        let start = Stamp {
            filmed: now,
            restart: true,
        };
        feed.stamp_next(start);
        film(200);
        feed.stamp_next(Stamp {
            restart: false,
            ..start
        });
        let dark = feed.take(first).expect("the one made before");
        assert!(dark < 100, "{dark}");
        assert!(!feed.unseen(), "taken: they're made again");
        film(200);
        let (light, stamp) = feed
            .take_stamped(|buffer, stamp| (first(buffer), stamp.unwrap()))
            .unwrap();
        assert!(light > 150, "{light}");
        assert!(stamp.restart, "the start over it missed is told");
    }

    #[test]
    fn a_watched_feed_says_when_its_size_changes() {
        let shown = Arc::new(tokio::sync::Notify::new());
        let feed = Feed::watched(shown.clone());
        let told = || futures_util::FutureExt::now_or_never(shown.notified()).is_some();
        feed.show_at(None);
        assert!(!told(), "nothing changed");
        feed.show_at(Some((320, 180)));
        assert!(told());
        feed.show_at(Some((320, 180)));
        assert!(!told(), "the same size");
        feed.show_at(None);
        assert!(told(), "scrolled away");
        feed.show_large(true);
        assert!(told(), "in focus");
        feed.show_large(true);
        assert!(!told(), "still in focus");
    }

    #[test]
    fn each_frame_made_wakes_the_ui() {
        use std::sync::atomic::AtomicUsize;
        static WAKES: AtomicUsize = AtomicUsize::new(0);
        set_frame_wake(|| {
            WAKES.fetch_add(1, Ordering::Relaxed);
        });
        let feed = Feed::new();
        let before = WAKES.load(Ordering::Relaxed);
        feed.write(2, 2, |pixels| pixels.fill(1));
        assert!(WAKES.load(Ordering::Relaxed) > before);
        assert!(feed.take(|_| ()).is_some(), "the frame is there to take");
    }

    #[test]
    fn a_new_size_replaces_the_buffers() {
        let feed = Feed::new();
        feed.write(2, 2, |pixels| pixels.fill(1));
        feed.write(4, 2, |pixels| {
            assert_eq!(pixels.len(), 32);
            pixels.fill(5);
        });
        assert_eq!(feed.take(|buffer| buffer.size()), Some((4, 2)));
    }

    #[test]
    fn scales_a_picture_averaging_what_each_pixel_covers() {
        // 8 by 4: the left half dark, the right light; chroma mid.
        let y: Vec<u8> = (0..32)
            .map(|index| if index % 8 < 4 { 40 } else { 200 })
            .collect();
        let (u, v) = ([100u8; 8], [150u8; 8]);
        let picture = I420 {
            width: 8,
            height: 4,
            y: &y,
            u: &u,
            v: &v,
            strides: [8, 4, 4],
        };
        let mut buffer = vec![];
        let half = picture.scaled(&mut buffer, 4, 2);
        assert_eq!((half.width, half.height, half.strides), (4, 2, [4, 2, 2]));
        assert_eq!(half.y, &[40, 40, 200, 200, 40, 40, 200, 200]);
        assert_eq!((half.u, half.v), (&[100u8, 100][..], &[150u8, 150][..]));
        // The buffer is kept for the next picture.
        let capacity = buffer.capacity();
        let _ = picture.scaled(&mut buffer, 2, 2);
        assert_eq!(buffer.capacity(), capacity);
    }

    #[test]
    fn converts_and_scales_to_rgba() {
        // A 4 by 2 mid-grey picture, shown at 2 by 2.
        let (y, u, v) = ([126u8; 8], [128u8; 2], [128u8; 2]);
        let picture = I420 {
            width: 4,
            height: 2,
            y: &y,
            u: &u,
            v: &v,
            strides: [4, 2, 2],
        };
        let mut rgba = vec![0; 16];
        picture.to_rgba(&mut rgba, 2, 2);
        assert!(
            rgba.chunks(4)
                .all(|pixel| pixel[0].abs_diff(128) < 4 && pixel[3] == 255),
            "{rgba:?}"
        );
        assert_eq!(fit(1920, 1080, (640, 640)), (640, 360));
    }

    #[test]
    fn a_colour_comes_back_the_same_through_bt709() {
        // 4 by 4 of one colour, B, G, R, A in memory, sent at 2 by 2 and
        // shown as RGBA.
        let (red, green, blue) = (200u8, 90, 40);
        let argb = [blue, green, red, 255].repeat(16);
        let (mut y, mut u, mut v) = ([0u8; 4], [0u8; 1], [0u8; 1]);
        let mut scratch = vec![];
        argb_to_h420(
            &argb,
            16,
            (4, 4),
            &mut scratch,
            (&mut y, &mut u, &mut v),
            (2, 1, 1),
            2,
            2,
        );
        let picture = I420 {
            width: 2,
            height: 2,
            y: &y,
            u: &u,
            v: &v,
            strides: [2, 1, 1],
        };
        let mut rgba = vec![0; 16];
        picture.to_rgba_as(&mut rgba, 2, 2, Colours::Bt709);
        for pixel in rgba.chunks(4) {
            for (got, wanted) in pixel[..3].iter().zip([red, green, blue]) {
                assert!(got.abs_diff(wanted) <= 3, "{pixel:?}");
            }
        }
        // White and black at the ends of the limited range.
        let mut ends = [255u8, 255, 255, 255].repeat(2);
        ends.extend([0, 0, 0, 255].repeat(2));
        let (mut y, mut u, mut v) = ([0u8; 4], [0u8; 1], [0u8; 1]);
        argb_to_h420(
            &ends,
            8,
            (2, 2),
            &mut scratch,
            (&mut y, &mut u, &mut v),
            (2, 1, 1),
            2,
            2,
        );
        assert_eq!((y, u, v), ([235, 235, 16, 16], [128], [128]));
        assert_eq!(Colours::of_stream(360), Colours::Bt601);
        assert_eq!(Colours::of_camera(None), Colours::Bt601, "unsaid");
        assert_eq!(Colours::of_camera(Some(Colours::Bt601)), Colours::Bt601);
        assert_eq!(
            Colours::of_camera(Some(Colours::Bt709)),
            Colours::Bt709,
            "an HD phone's"
        );
        assert_eq!(Colours::of_stream(480), Colours::Bt709);
    }

    #[test]
    fn turns_pictures_upright() {
        // 3 by 2, pixels numbered across then down:
        //   0 1 2
        //   3 4 5
        let pixels: Vec<u8> = (0..6u8).flat_map(|n| [n, 0, 0, 255]).collect();
        let turned = |turns| {
            let mut upright = vec![0; 24];
            turn_quarter(&pixels, 3, 2, turns, &mut upright);
            upright.chunks(4).map(|pixel| pixel[0]).collect::<Vec<_>>()
        };
        // A quarter clockwise, 2 by 3:  3 0 / 4 1 / 5 2.
        assert_eq!(turned(1), [3, 0, 4, 1, 5, 2]);
        // Three quarters:  2 5 / 1 4 / 0 3.
        assert_eq!(turned(3), [2, 5, 1, 4, 0, 3]);
        assert_eq!(
            Turn {
                turns: 1,
                flip: false
            }
            .upright(1280, 720),
            (720, 1280)
        );
        assert_eq!(
            Turn {
                turns: 2,
                flip: true
            }
            .upright(1280, 720),
            (1280, 720)
        );
    }

    /// A picture sent on its side shows upright, at the size the upright
    /// picture fits the tile, and upside down or flipped as it says.
    #[test]
    fn a_turning_sink_shows_pictures_upright() {
        // 4 by 2, the left half dark and the right light.
        let y = [16, 16, 235, 235, 16, 16, 235, 235];
        let (u, v) = ([128u8; 2], [128u8; 2]);
        let picture = I420 {
            width: 4,
            height: 2,
            y: &y,
            u: &u,
            v: &v,
            strides: [4, 2, 2],
        };
        let shown = |turn: Turn| {
            let feed = Feed::new();
            // Made no larger than it came, to see its pixels.
            feed.grow(false);
            feed.show_at(Some((40, 40)));
            feed.turning_sink()(&picture, turn);
            feed.take(|buffer| {
                let plain = (buffer as &dyn Any).downcast_ref::<Plain>().unwrap();
                let (width, _) = plain.size;
                let light = |x: u32, y: u32| plain.pixels[((y * width + x) * 4) as usize] > 128;
                (plain.size, light(0, 0), light(width - 1, plain.size.1 - 1))
            })
            .unwrap()
        };
        let turns = |turns| Turn { turns, flip: false };
        assert_eq!(shown(turns(0)), ((4, 2), false, true), "as it came");
        // Clockwise, the left goes on top.
        assert_eq!(shown(turns(1)), ((2, 4), false, true), "a quarter");
        assert_eq!(shown(turns(2)), ((4, 2), true, false), "upside down");
        assert_eq!(shown(turns(3)), ((2, 4), true, false), "three quarters");
        assert_eq!(
            shown(Turn {
                turns: 0,
                flip: true
            }),
            ((4, 2), true, false),
            "flipped"
        );
    }
}
