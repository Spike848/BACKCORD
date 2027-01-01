//! Hide My Eyes (web_extras, `settings/pages/web_extras_page.rs`): the camera's
//! eyes covered with noise before a picture is shown here or sent. Faces
//! are found on the CPU with pico's cascade of pixel-comparison trees
//! (Markuš et al., "Object Detection with Pixel Intensity Comparisons
//! Organized in Decision Trees"), its `facefinder` built in
//! (`facefinder.bin`, MIT, `facefinder.LICENSE`): plain Rust,
//! no library, on a quarter-size grey copy of each picture: none goes on
//! that wasn't looked through. With no face found, or one that was there
//! lost, the whole picture is a mark of BACKCORD's own, or a picture chosen,
//! so nothing of the room shows either.
//!
//! Off, a picture passes through untouched with no copy. It's
//! process-wide, set by the window and read by the camera's thread; a Go
//! Live worker sharing a camera hears it through [`ENV`] as it starts, and
//! each change after ([`Eyes`]).

use std::{
    sync::{
        LazyLock, Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};

use tokio::sync::watch;

use crate::{camera::Sink, picture::I420};

static ON: crate::shared::Shared<bool> = crate::shared::Shared::<bool>::new(false);
/// How many times the picture shown with no face changed, so a mark made of
/// it is made again.
static PICTURE_TURN: AtomicU64 = AtomicU64::new(0);

/// Where that picture is, when one was chosen. It's read as a camera first
/// needs it, and kept only at the camera's size: whole it takes up to 64 MB.
static PICTURE_PATH: Mutex<Option<std::path::PathBuf>> = Mutex::new(None);

/// Set to `1` for a stream worker started while it's on.
pub const ENV: &str = "BACKCORD_MR2_EYES";
/// The path of the picture chosen, for a stream worker.
pub const PICTURE_ENV: &str = "BACKCORD_MR2_EYES_PICTURE";

/// The widest the grey copy faces are looked for in is.
const SEARCH_WIDTH: usize = 320;
/// How sure a face must be: the sum of its cluster's scores, as pico's
/// own sample takes it.
const SURE: f32 = 5.0;
/// A face not found keeps its place covered, wider each time, for this many
/// pictures (a tenth of a second at 30 fps); then the mark shows.
const HELD: u32 = 3;
/// Only one found in this many in a row brings the mark once lost: a hit in
/// a picture or two may be no face at all. Its place stays covered instead,
/// until it has left.
const STEADY: u32 = 3;
/// Its band widens for this many pictures at most, by then to nearly a side
/// of the face all round.
const WIDENS: u32 = 6;
/// One not found again in this many (three seconds) has left: the mark goes
/// if others are in view.
const GONE: u32 = 90;
/// After a look, it rests for this many times as long as the look took,
/// from its start: looking takes a third of a processor at most, and a slow
/// one films fewer pictures rather than send one not looked through.
const RESTS: u32 = 3;
/// The side of a square of noise, in pixels.
const GRAIN: usize = 6;
/// The largest picture taken for the mark, either side.
const PICTURE_SIDE: u32 = 4096;

/// Told of each change, for a stream worker going on to hear it.
static CHANGED: LazyLock<watch::Sender<()>> = LazyLock::new(|| watch::Sender::new(()));

/// Changes of what [`Eyes::now`] gives.
pub fn changes() -> watch::Receiver<()> {
    CHANGED.subscribe()
}

/// The switch and the picture chosen, as a stream worker is told them.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Eyes {
    pub on: bool,
    pub picture: Option<std::path::PathBuf>,
}

impl Eyes {
    /// What's chosen in this process now.
    pub fn now() -> Self {
        Self {
            on: on(),
            picture: picture_path(),
        }
    }

    /// Makes it this process's choice: on first, before a picture is read.
    #[cfg(feature = "discord")]
    pub(crate) fn apply(self) {
        set(self.on);
        if let Err(error) = set_picture(self.picture.as_deref()) {
            tracing::warn!(error, "Hide My Eyes shows its mark instead of the picture");
            let _ = set_picture(None);
        }
    }
}

/// Turns it on or off, from the next picture on.
pub fn set(on: bool) {
    ON.store(on);
    CHANGED.send_replace(());
}

pub fn on() -> bool {
    ON.load()
}

/// A stream worker: on when the window that started it was.
pub fn from_env() {
    if std::env::var_os(ENV).is_some_and(|value| value == "1") {
        set(true);
        if let Some(path) = std::env::var_os(PICTURE_ENV)
            && let Err(error) = set_picture(Some(path.as_ref()))
        {
            tracing::warn!(error, "Hide My Eyes shows its mark instead of the picture");
        }
    }
}

/// The path of the picture chosen, as a stream worker's [`PICTURE_ENV`].
pub fn picture_path() -> Option<std::path::PathBuf> {
    PICTURE_PATH
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

/// The picture shown in place of the camera's with no face: the file at
/// `path`, or BACKCORD's mark for none. One that doesn't read is refused.
pub fn set_picture(path: Option<&std::path::Path>) -> Result<(), String> {
    // Asked with every setting beside it: the same one isn't read again.
    if picture_path().as_deref() == path {
        return Ok(());
    }
    if let Some(path) = path {
        read_picture(path)?;
    }
    *PICTURE_PATH
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = path.map(Into::into);
    PICTURE_TURN.fetch_add(1, Ordering::Relaxed);
    CHANGED.send_replace(());
    Ok(())
}

fn read_picture(path: &std::path::Path) -> Result<image::RgbaImage, String> {
    let mut reader = image::ImageReader::open(path)
        .map_err(|error| format!("The picture couldn't be opened: {error}"))?
        .with_guessed_format()
        .map_err(|error| format!("The picture couldn't be read: {error}"))?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(PICTURE_SIDE);
    limits.max_image_height = Some(PICTURE_SIDE);
    reader.limits(limits);
    let decoded = reader
        .decode()
        .map_err(|error| format!("The picture couldn't be read: {error}"))?;
    Ok(decoded.into_rgba8())
}

/// The mark `width` by `height`, of the picture at `path` when one was
/// chosen; BACKCORD's own when that was deleted since.
fn mark_from(width: u32, height: u32, path: Option<&std::path::Path>) -> Planes {
    let picture = path.and_then(|path| {
        read_picture(path)
            .inspect_err(|error| {
                tracing::warn!(error, "Hide My Eyes shows its mark instead of the picture");
            })
            .ok()
    });
    mark(width, height, picture.as_ref())
}

/// pico's cascade: trees of a depth, each internal node comparing two
/// pixels, each leaf a score; a window is a face while the running sum
/// stays over each tree's threshold.
pub struct Cascade {
    depth: u32,
    /// Four signed offsets each node, rows and columns of its two pixels
    /// in 256ths of the window's size; `4 << depth` a tree, the first four
    /// unused, as the file has them.
    codes: Vec<i8>,
    /// `1 << depth` leaves a tree.
    leaves: Vec<f32>,
    thresholds: Vec<f32>,
}

impl Cascade {
    /// Reads pico's file: 8 bytes not used, the depth and the number of
    /// trees, then each tree's nodes, leaves and threshold.
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let int = |at: usize| -> Option<i32> {
            Some(i32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
        };
        let depth = u32::try_from(int(8)?)
            .ok()
            .filter(|depth| (1..=12).contains(depth))?;
        let trees = usize::try_from(int(12)?).ok().filter(|trees| *trees > 0)?;
        let nodes = (4usize << depth) - 4;
        let leaves = 1usize << depth;
        let tree = nodes + 4 * leaves + 4;
        if bytes.len() < 16 + trees * tree {
            return None;
        }
        let mut cascade = Self {
            depth,
            codes: Vec::with_capacity(trees * (nodes + 4)),
            leaves: Vec::with_capacity(trees * leaves),
            thresholds: Vec::with_capacity(trees),
        };
        let float = |at: usize| {
            f32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
        };
        let mut at = 16;
        for _ in 0..trees {
            cascade.codes.extend([0; 4]);
            cascade
                .codes
                .extend(bytes[at..at + nodes].iter().map(|byte| *byte as i8));
            at += nodes;
            for _ in 0..leaves {
                cascade.leaves.push(float(at));
                at += 4;
            }
            cascade.thresholds.push(float(at));
            at += 4;
        }
        Some(cascade)
    }

    pub fn trees(&self) -> usize {
        self.thresholds.len()
    }

    /// The window of side `size` centred on `row`, `column` of `grey`:
    /// its score over the last threshold, or none for no face.
    fn classify(&self, row: i32, column: i32, size: i32, grey: &Grey<'_>) -> Option<f32> {
        let (row, column) = (row * 256, column * 256);
        let leaves = 1usize << self.depth;
        let pixel = |r: i32, c: i32| grey.at(r >> 8, c >> 8);
        let mut root = 0;
        let mut score = 0.0;
        for (tree, threshold) in self.thresholds.iter().enumerate() {
            let mut node = 1usize;
            for _ in 0..self.depth {
                let code = &self.codes[root + 4 * node..root + 4 * node + 4];
                let first = pixel(
                    row + i32::from(code[0]) * size,
                    column + i32::from(code[1]) * size,
                );
                let second = pixel(
                    row + i32::from(code[2]) * size,
                    column + i32::from(code[3]) * size,
                );
                node = 2 * node + usize::from(first <= second);
            }
            score += self.leaves[leaves * tree + node - leaves];
            if score <= *threshold {
                return None;
            }
            root += 4 * leaves;
        }
        Some(score - self.thresholds.last().copied().unwrap_or(0.0))
    }
}

/// The built-in face finder.
fn faces_cascade() -> Option<&'static Cascade> {
    static CASCADE: OnceLock<Option<Cascade>> = OnceLock::new();
    CASCADE
        .get_or_init(|| Cascade::parse(include_bytes!("facefinder.bin")))
        .as_ref()
}

/// A grey picture, a byte a pixel.
pub struct Grey<'a> {
    pub pixels: &'a [u8],
    pub width: usize,
    pub height: usize,
}

impl Grey<'_> {
    fn at(&self, row: i32, column: i32) -> u8 {
        let (Ok(row), Ok(column)) = (usize::try_from(row), usize::try_from(column)) else {
            return 0;
        };
        if row >= self.height || column >= self.width {
            return 0;
        }
        self.pixels[row * self.width + column]
    }
}

/// A face: its centre and the side of its square, in pixels, and how
/// sure the finder is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face {
    pub row: f32,
    pub column: f32,
    pub size: f32,
    pub score: f32,
}

impl Face {
    /// How much two faces' squares overlap, of both together.
    fn overlap(&self, other: &Face) -> f32 {
        let span = |a: f32, b: f32, size_a: f32, size_b: f32| {
            ((a + size_a / 2.0).min(b + size_b / 2.0) - (a - size_a / 2.0).max(b - size_b / 2.0))
                .max(0.0)
        };
        let rows = span(self.row, other.row, self.size, other.size);
        let columns = span(self.column, other.column, self.size, other.size);
        let both = rows * columns;
        both / (self.size * self.size + other.size * other.size - both)
    }

    /// The band over its eyes, in pixels of a picture `width` by
    /// `height`: left, top, right, bottom, the right and bottom out of it.
    /// The eyes sit a little over the square's middle, about a third of
    /// its side apart; the band is wider and taller than them.
    pub fn eye_band(&self, width: usize, height: usize) -> (usize, usize, usize, usize) {
        self.band(width, height, 0.0)
    }

    /// [`Self::eye_band`] with `margin` pixels more on each side.
    fn band(&self, width: usize, height: usize, margin: f32) -> (usize, usize, usize, usize) {
        let clamp = |value: f32, most: usize| (value.max(0.0) as usize).min(most);
        (
            clamp(self.column - 0.45 * self.size - margin, width),
            clamp(self.row - 0.24 * self.size - margin, height),
            clamp(self.column + 0.45 * self.size + margin, width),
            clamp(self.row + 0.06 * self.size + margin, height),
        )
    }

    /// It in a picture `scale` times as large.
    fn times(&self, scale: f32) -> Self {
        Self {
            row: self.row * scale,
            column: self.column * scale,
            size: self.size * scale,
            score: self.score,
        }
    }
}

/// The faces in `grey`, each found once: windows from a fifth of its
/// shorter side to the whole of it, each a tenth of its side from the last,
/// that overlap gathered into one.
pub fn detect(grey: &Grey<'_>) -> Vec<Face> {
    let Some(cascade) = faces_cascade() else {
        return Vec::new();
    };
    detect_with(cascade, grey)
}

fn detect_with(cascade: &Cascade, grey: &Grey<'_>) -> Vec<Face> {
    candidates(cascade, grey)
        .into_iter()
        .filter(|face| face.score >= SURE)
        .collect()
}

/// The face `lost` in `grey`, looked for closer than [`detect`] does, about
/// where it was and as large; none when it isn't surely there.
fn detect_near(grey: &Grey<'_>, lost: &Face) -> Option<Face> {
    let cascade = faces_cascade()?;
    let mut found = Vec::new();
    for grown in [0.8, 0.9, 1.0, 1.1, 1.25] {
        let size = lost.size * grown;
        let step = (size * 0.05).max(1.0);
        for down in -6_i8..=6 {
            for across in -6_i8..=6 {
                let (row, column) = (
                    (lost.row + f32::from(down) * step) as i32,
                    (lost.column + f32::from(across) * step) as i32,
                );
                if let Some(score) = cascade.classify(row, column, size as i32, grey)
                    && score > 0.0
                {
                    found.push(Face {
                        row: row as f32,
                        column: column as f32,
                        size,
                        score,
                    });
                }
            }
        }
    }
    // The surest is the first.
    cluster(found).into_iter().find(|face| face.score >= SURE)
}

/// Every face found, however unsure.
fn candidates(cascade: &Cascade, grey: &Grey<'_>) -> Vec<Face> {
    let shorter = grey.width.min(grey.height) as f32;
    let mut found = Vec::new();
    let mut size = (shorter / 7.0).max(20.0);
    while size <= shorter {
        let side = size as i32;
        let step = ((size * 0.1) as i32).max(1);
        let edge = side / 2 + 1;
        let mut row = edge;
        while row <= grey.height as i32 - edge {
            let mut column = edge;
            while column <= grey.width as i32 - edge {
                if let Some(score) = cascade.classify(row, column, side, grey)
                    && score > 0.0
                {
                    found.push(Face {
                        row: row as f32,
                        column: column as f32,
                        size: side as f32,
                        score,
                    });
                }
                column += step;
            }
            row += step;
        }
        size *= 1.1;
    }
    cluster(found)
}

/// pico's clustering: the surest first, each with those overlapping it
/// by more than a fifth averaged into one, its score their sum.
fn cluster(mut found: Vec<Face>) -> Vec<Face> {
    found.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut taken = vec![false; found.len()];
    let mut faces = Vec::new();
    for first in 0..found.len() {
        if taken[first] {
            continue;
        }
        let (mut row, mut column, mut size, mut score, mut count) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for other in first..found.len() {
            if found[first].overlap(&found[other]) > 0.2 {
                taken[other] = true;
                row += found[other].row;
                column += found[other].column;
                size += found[other].size;
                score += found[other].score;
                count += 1.0;
            }
        }
        faces.push(Face {
            row: row / count,
            column: column / count,
            size: size / count,
            score,
        });
    }
    faces
}

/// A small random number maker, quick enough for each square of noise.
struct Noise(u64);

impl Noise {
    fn next(&mut self) -> u8 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 24) as u8
    }
}

/// Planes of a picture made here, with their strides.
#[derive(Default)]
struct Planes {
    width: u32,
    height: u32,
    y: Vec<u8>,
    u: Vec<u8>,
    v: Vec<u8>,
    strides: [u32; 3],
}

impl Planes {
    fn picture(&self) -> I420<'_> {
        I420 {
            width: self.width,
            height: self.height,
            y: &self.y,
            u: &self.u,
            v: &self.v,
            strides: self.strides,
        }
    }
}

/// A colour as video's luma and chroma (BT.601, video range).
fn yuv(red: u8, green: u8, blue: u8) -> (u8, u8, u8) {
    let (r, g, b) = (f32::from(red), f32::from(green), f32::from(blue));
    let y = 16.0 + 0.257 * r + 0.504 * g + 0.098 * b;
    let u = 128.0 - 0.148 * r - 0.291 * g + 0.439 * b;
    let v = 128.0 + 0.439 * r - 0.368 * g - 0.071 * b;
    (y.round() as u8, u.round() as u8, v.round() as u8)
}

/// What shows with no face, `width` by `height`: the picture chosen
/// stretched to fill it, or BACKCORD's mark, an eye shut under a bar on
/// its blurple.
fn mark(width: u32, height: u32, picture: Option<&image::RgbaImage>) -> Planes {
    let (w, h) = (width as usize, height as usize);
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    let mut planes = Planes {
        width,
        height,
        y: vec![0; w * h],
        u: vec![128; cw * ch],
        v: vec![128; cw * ch],
        strides: [width, cw as u32, cw as u32],
    };
    let colour_at: Box<dyn Fn(usize, usize) -> (u8, u8, u8)> = match picture {
        Some(picture) => {
            let fitted = image::imageops::resize(
                picture,
                width,
                height,
                image::imageops::FilterType::Triangle,
            );
            Box::new(move |x, y| {
                let pixel = fitted.get_pixel(x as u32, y as u32).0;
                // Over black where it's see-through.
                let alpha = u16::from(pixel[3]);
                let over = |value: u8| (u16::from(value) * alpha / 255) as u8;
                yuv(over(pixel[0]), over(pixel[1]), over(pixel[2]))
            })
        }
        None => {
            let background = yuv(0x40, 0x4e, 0xed);
            let ink = yuv(0xff, 0xff, 0xff);
            let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
            let radius = w.min(h) as f32 * 0.22;
            let thick = (radius * 0.12).max(2.0);
            Box::new(move |x, y| {
                let (dx, dy) = (x as f32 - cx, y as f32 - cy);
                // The shut eye: the lower half of a flattened ring.
                let ring = ((dx / radius).powi(2) + (dy / (radius * 0.55)).powi(2)).sqrt();
                let lid = dy >= 0.0 && ((ring - 1.0) * radius).abs() < thick / 2.0;
                // Its lashes, three short strokes below.
                let lash = (0..3).any(|index| {
                    let along = (index as f32 - 1.0) * 0.55;
                    let (lx, ly) = (along * radius, radius * 0.55 + thick);
                    (dx - lx).abs() < thick / 2.0 && dy > ly - thick && dy < ly + radius * 0.3
                });
                if lid || lash { ink } else { background }
            })
        }
    };
    for y in 0..h {
        for x in 0..w {
            let (luma, u, v) = colour_at(x, y);
            planes.y[y * w + x] = luma;
            if x % 2 == 0 && y % 2 == 0 {
                planes.u[(y / 2) * cw + x / 2] = u;
                planes.v[(y / 2) * cw + x / 2] = v;
            }
        }
    }
    planes
}

/// A face followed from one picture to the next.
#[derive(Clone, Copy, Debug)]
struct Followed {
    face: Face,
    /// The pictures in a row it was found in, up to [`STEADY`], where it
    /// stays.
    finds: u32,
    /// The pictures in a row it wasn't found in.
    misses: u32,
}

impl Followed {
    fn new(face: Face) -> Self {
        Self {
            face,
            finds: 1,
            misses: 0,
        }
    }

    fn found(&mut self, face: Face) {
        self.face = face;
        self.finds = (self.finds + 1).min(STEADY);
        self.misses = 0;
    }

    fn missed(&mut self) {
        self.misses += 1;
        if !self.steady() {
            self.finds = 0;
        }
    }

    /// Whether it's surely a face, whose loss brings the mark.
    fn steady(&self) -> bool {
        self.finds >= STEADY
    }

    /// The band over its eyes, wider and taller by each picture that missed
    /// it: it may have moved since.
    fn band(&self, width: usize, height: usize) -> (usize, usize, usize, usize) {
        let margin = 0.15 * self.misses.min(WIDENS) as f32 * self.face.size;
        self.face.band(width, height, margin)
    }

    /// How far `found` is from where it was, in sides of it; none when it's
    /// too far, or too large or small, to be the same face.
    fn far(&self, found: &Face) -> Option<f32> {
        let far = (self.face.row - found.row).hypot(self.face.column - found.column)
            / self.face.size.max(1.0);
        let reach = (0.5 + 0.1 * self.misses as f32).min(2.0);
        let grown = found.size / self.face.size.max(1.0);
        (far <= reach && (0.4..=2.5).contains(&grown)).then_some(far)
    }
}

/// Goes on with the faces `followed` from those `found` in the next picture:
/// each is the nearest of them, or what `again` finds looking closer where it
/// was, or missed once more. Those found that were none of them are new.
fn follow(followed: &mut Vec<Followed>, found: &[Face], again: impl Fn(&Face) -> Option<Face>) {
    let mut pairs: Vec<(f32, usize, usize)> = Vec::new();
    for (at, one) in followed.iter().enumerate() {
        for (which, face) in found.iter().enumerate() {
            if let Some(far) = one.far(face) {
                pairs.push((far, at, which));
            }
        }
    }
    // What was hit once and lost takes no face from one surely followed.
    let stale = |at: usize| followed[at].misses > 0 && !followed[at].steady();
    pairs.sort_by(|a, b| stale(a.1).cmp(&stale(b.1)).then(a.0.total_cmp(&b.0)));
    let mut whose: Vec<Option<usize>> = vec![None; found.len()];
    let mut seen = vec![false; followed.len()];
    for (_, at, which) in pairs {
        if !seen[at] && whose[which].is_none() {
            seen[at] = true;
            whose[which] = Some(at);
        }
    }
    for (at, one) in followed.iter_mut().enumerate() {
        if let Some(which) = whose.iter().position(|whose| *whose == Some(at)) {
            one.found(found[which]);
            continue;
        }
        // Another's face beside it isn't it.
        match again(&one.face).filter(|face| found.iter().all(|other| face.overlap(other) <= 0.2)) {
            Some(face) => one.found(face),
            None => one.missed(),
        }
    }
    followed.retain(|one| one.misses <= GONE);
    let new = found
        .iter()
        .zip(&whose)
        .filter(|(_, whose)| whose.is_none());
    followed.extend(new.map(|(face, _)| Followed::new(*face)));
}

/// What `hiding`'s sink keeps from one picture to the next.
struct Hider {
    grey: Vec<u8>,
    copy: Planes,
    /// The faces in view, and those lost lately.
    faces: Vec<Followed>,
    /// The size of the pictures they were found in.
    size: (u32, u32),
    /// Until when no picture is looked through, nor sent.
    rests: Option<Instant>,
    noise: Noise,
    /// The mark made, and the turn of the picture chosen it was made of.
    mark: Option<(Planes, u64)>,
}

impl Hider {
    fn new() -> Self {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0x9e37_79b9, |since| since.as_nanos() as u64);
        Self {
            grey: Vec::new(),
            copy: Planes::default(),
            faces: Vec::new(),
            size: (0, 0),
            rests: None,
            noise: Noise(seed | 1),
            mark: None,
        }
    }

    /// Looks for faces in the whole of `picture`, and closer where one it
    /// followed isn't found.
    fn look(&mut self, picture: &I420<'_>) {
        if self.size != (picture.width, picture.height) {
            self.size = (picture.width, picture.height);
            self.faces.clear();
        }
        let (width, height) = (picture.width as usize, picture.height as usize);
        let stride = picture.strides[0] as usize;
        let every = width.div_ceil(SEARCH_WIDTH).max(1);
        let (grey_width, grey_height) = (width / every, height / every);
        self.grey.clear();
        for row in 0..grey_height {
            let line = row * every * stride;
            self.grey.extend(
                (0..grey_width)
                    .map(|column| picture.y.get(line + column * every).copied().unwrap_or(0)),
            );
        }
        let grey = Grey {
            pixels: &self.grey,
            width: grey_width,
            height: grey_height,
        };
        let scale = every as f32;
        let found: Vec<Face> = detect(&grey).iter().map(|face| face.times(scale)).collect();
        follow(&mut self.faces, &found, |lost| {
            detect_near(&grey, &lost.times(1.0 / scale)).map(|face| face.times(scale))
        });
    }

    /// Whether the mark shows in place of the whole picture: with no face
    /// found lately, or a steady one lost, whose eyes may be anywhere by now.
    fn marked(&self) -> bool {
        let lost = |one: &Followed| one.misses > HELD;
        self.faces.iter().all(lost) || self.faces.iter().any(|one| one.steady() && lost(one))
    }

    /// Looks through `picture` and sends it on with its eyes covered, or the
    /// mark. One that comes while it rests from the last look isn't sent at
    /// all: none goes on that wasn't looked through.
    fn take(&mut self, picture: &I420<'_>, sink: &mut Sink) {
        let now = Instant::now();
        if self.rests.is_some_and(|until| now < until) {
            return;
        }
        self.look(picture);
        self.rests = Some(now + now.elapsed() * RESTS);
        self.send(picture, sink);
    }

    /// `picture`, looked through, as it goes on.
    fn send(&mut self, picture: &I420<'_>, sink: &mut Sink) {
        if self.marked() {
            let turn = PICTURE_TURN.load(Ordering::Relaxed);
            let fits = self.mark.as_ref().is_some_and(|(planes, made)| {
                (planes.width, planes.height) == (picture.width, picture.height) && *made == turn
            });
            if !fits {
                let made = mark_from(picture.width, picture.height, picture_path().as_deref());
                self.mark = Some((made, turn));
            }
            if let Some((planes, _)) = &self.mark {
                sink(&planes.picture());
            }
            return;
        }
        let copy = &mut self.copy;
        (copy.width, copy.height, copy.strides) = (picture.width, picture.height, picture.strides);
        for (to, from) in [
            (&mut copy.y, picture.y),
            (&mut copy.u, picture.u),
            (&mut copy.v, picture.v),
        ] {
            to.clear();
            to.extend_from_slice(from);
        }
        let (width, height) = (picture.width as usize, picture.height as usize);
        for one in &self.faces {
            cover(copy, &mut self.noise, one.band(width, height));
        }
        sink(&copy.picture());
    }
}

/// Fills `band` of `planes` with squares of random grey and colour.
fn cover(planes: &mut Planes, noise: &mut Noise, band: (usize, usize, usize, usize)) {
    let (left, top, right, bottom) = band;
    let [y_stride, u_stride, v_stride] = planes.strides.map(|stride| stride as usize);
    let mut square_top = top;
    while square_top < bottom {
        let mut square_left = left;
        while square_left < right {
            let (luma, u, v) = (
                16 + noise.next() % 220,
                128 - 24 + noise.next() % 48,
                128 - 24 + noise.next() % 48,
            );
            for row in square_top..(square_top + GRAIN).min(bottom) {
                for column in square_left..(square_left + GRAIN).min(right) {
                    if let Some(pixel) = planes.y.get_mut(row * y_stride + column) {
                        *pixel = luma;
                    }
                    if row % 2 == 0 && column % 2 == 0 {
                        if let Some(pixel) = planes.u.get_mut(row / 2 * u_stride + column / 2) {
                            *pixel = u;
                        }
                        if let Some(pixel) = planes.v.get_mut(row / 2 * v_stride + column / 2) {
                            *pixel = v;
                        }
                    }
                }
            }
            square_left += GRAIN;
        }
        square_top += GRAIN;
    }
}

/// `sink`, given each picture with its eyes covered while Hide My Eyes is
/// on; untouched, with no copy, while it's off.
pub fn hiding(mut sink: Sink) -> Sink {
    let mut hider: Option<Hider> = None;
    Box::new(move |picture: &I420<'_>| {
        if !on() {
            hider = None;
            return sink(picture);
        }
        hider
            .get_or_insert_with(Hider::new)
            .take(picture, &mut sink);
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    #[test]
    fn the_built_in_cascade_reads() {
        let cascade = faces_cascade().expect("facefinder reads");
        assert_eq!(cascade.depth, 6);
        assert_eq!(cascade.trees(), 468);
        assert!(Cascade::parse(&[0; 15]).is_none());
        let mut short = include_bytes!("facefinder.bin").to_vec();
        short.truncate(short.len() - 1);
        assert!(Cascade::parse(&short).is_none(), "cut short");
    }

    #[test]
    fn nothing_is_a_face_in_flat_grey_or_stripes() {
        let flat = vec![120u8; 160 * 120];
        let grey = Grey {
            pixels: &flat,
            width: 160,
            height: 120,
        };
        assert!(detect(&grey).is_empty());
        let stripes: Vec<u8> = (0..160 * 120)
            .map(|at| if (at % 160) / 8 % 2 == 0 { 30 } else { 220 })
            .collect();
        let grey = Grey {
            pixels: &stripes,
            width: 160,
            height: 120,
        };
        assert!(detect(&grey).is_empty());
    }

    #[test]
    fn overlapping_finds_gather_into_one_face() {
        let at = |row, column, size, score| Face {
            row,
            column,
            size,
            score,
        };
        let faces = cluster(vec![
            at(100.0, 100.0, 60.0, 5.0),
            at(102.0, 98.0, 62.0, 7.0),
            at(300.0, 300.0, 60.0, 4.0),
        ]);
        assert_eq!(faces.len(), 2);
        assert_eq!(faces[0].score, 12.0);
        assert!((faces[0].row - 101.0).abs() < 0.01);
        assert_eq!(faces[1].score, 4.0);
    }

    #[test]
    fn the_eye_band_sits_over_the_face_and_inside_the_picture() {
        let face = Face {
            row: 100.0,
            column: 200.0,
            size: 100.0,
            score: 50.0,
        };
        let (left, top, right, bottom) = face.eye_band(640, 480);
        assert_eq!((left, top, right, bottom), (155, 76, 245, 106));
        let edge = Face {
            row: 5.0,
            column: 630.0,
            ..face
        };
        let (_, top, right, _) = edge.eye_band(640, 480);
        assert_eq!((top, right), (0, 640));
    }

    fn picture_of(planes: &Planes) -> (Vec<u8>, Vec<u8>) {
        (planes.y.clone(), planes.u.clone())
    }

    /// No test turns it on, as it's the whole process's and the camera's
    /// tests would see it: the hider is tried by itself.
    #[test]
    fn a_picture_passes_untouched_while_off_and_the_mark_shows_with_no_face() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let keeps = seen.clone();
        let sink: Sink = Box::new(move |picture| {
            keeps.lock().unwrap().push((
                picture.y.as_ptr() as usize,
                picture.y.to_vec(),
                picture.u.to_vec(),
            ));
        });
        let (y, u, v) = (
            vec![100u8; 64 * 48],
            vec![128u8; 32 * 24],
            vec![128u8; 32 * 24],
        );
        let picture = I420 {
            width: 64,
            height: 48,
            y: &y,
            u: &u,
            v: &v,
            strides: [64, 32, 32],
        };
        assert!(!on());
        let mut passing = hiding(sink);
        passing(&picture);
        let mut sink: Sink = Box::new({
            let keeps = seen.clone();
            move |picture| {
                keeps.lock().unwrap().push((
                    picture.y.as_ptr() as usize,
                    picture.y.to_vec(),
                    picture.u.to_vec(),
                ));
            }
        });
        Hider::new().take(&picture, &mut sink);
        let seen = seen.lock().unwrap();
        assert_eq!(seen[0].0, y.as_ptr() as usize, "the camera's own planes");
        let made = mark(64, 48, None);
        let (mark_y, mark_u) = picture_of(&made);
        assert_eq!(seen[1].1, mark_y, "no face: the mark");
        assert_eq!(seen[1].2, mark_u);
        assert!(
            mark_y.iter().any(|luma| *luma > 200),
            "the mark has its ink"
        );
    }

    fn at(row: f32, column: f32) -> Face {
        Face {
            row,
            column,
            size: 40.0,
            score: 9.0,
        }
    }

    const NOWHERE: fn(&Face) -> Option<Face> = |_| None;

    /// One face found used to stand for all: another missed beside it, of a
    /// second person or a poster's, was uncovered at once.
    #[test]
    fn a_face_missed_beside_another_stays_covered_then_the_mark_shows() {
        let mut hider = Hider::new();
        assert!(hider.marked(), "until a face is found");
        let both = [at(50.0, 50.0), at(50.0, 200.0)];
        for _ in 0..STEADY {
            follow(&mut hider.faces, &both, NOWHERE);
            assert!(!hider.marked());
        }
        let mut last = hider.faces[1].band(320, 180);
        for missed in 1..=HELD {
            // The first moves on, the second isn't found.
            follow(&mut hider.faces, &[at(50.0, 50.0 + missed as f32)], NOWHERE);
            assert_eq!(hider.faces.len(), 2);
            assert_eq!(hider.faces[0].misses, 0);
            let band = hider.faces[1].band(320, 180);
            assert!(band.0 < last.0 && band.2 > last.2, "wider each time");
            assert!(band.1 <= last.1 && band.3 > last.3, "and taller");
            assert!(!hider.marked());
            last = band;
        }
        follow(&mut hider.faces, &[at(50.0, 50.0)], NOWHERE);
        assert!(hider.marked(), "lost: nothing of the picture shows");
        // Found again, a little further on: both are covered.
        let both = [at(50.0, 50.0), at(60.0, 215.0)];
        follow(&mut hider.faces, &both, NOWHERE);
        assert!(!hider.marked());
        assert_eq!(hider.faces.len(), 2);
        assert_eq!(hider.faces[1].face, at(60.0, 215.0));
        // Walked off: the mark goes once it's been away long enough.
        for _ in 0..GONE {
            follow(&mut hider.faces, &[at(50.0, 50.0)], NOWHERE);
        }
        assert!(hider.marked());
        follow(&mut hider.faces, &[at(50.0, 50.0)], NOWHERE);
        assert!(!hider.marked());
        assert_eq!(hider.faces.len(), 1);
    }

    /// A false hit in one picture used to turn the whole picture into the
    /// mark for three seconds.
    #[test]
    fn a_face_found_once_is_covered_but_its_loss_brings_no_mark() {
        let (real, hit) = (at(50.0, 50.0), at(50.0, 200.0));
        let mut hider = Hider::new();
        for _ in 0..STEADY {
            follow(&mut hider.faces, &[real], NOWHERE);
        }
        // Found in fewer pictures in a row than it takes, twice over.
        for _ in 0..2 {
            for _ in 1..STEADY {
                follow(&mut hider.faces, &[real, hit], NOWHERE);
                assert_eq!(hider.faces.len(), 2, "covered at once");
            }
            follow(&mut hider.faces, &[real], NOWHERE);
        }
        // It may be a face all the same: its eyes stay covered till it left.
        let eyes = hit.eye_band(320, 180);
        for missed in 2..=GONE {
            follow(&mut hider.faces, &[real], NOWHERE);
            assert!(!hider.marked(), "after {missed} misses");
            let band = hider.faces[1].band(320, 180);
            assert!(band.0 < eyes.0 && band.1 < eyes.1);
            assert!(band.2 > eyes.2 && band.3 > eyes.3);
            assert!(band.0 > 100, "not over the whole picture");
        }
        follow(&mut hider.faces, &[real], NOWHERE);
        assert_eq!(hider.faces.len(), 1);

        // Alone in the picture, it leaves no face there: the mark, as before.
        let mut hider = Hider::new();
        follow(&mut hider.faces, &[hit], NOWHERE);
        for _ in 0..HELD {
            follow(&mut hider.faces, &[], NOWHERE);
            assert!(!hider.marked());
        }
        follow(&mut hider.faces, &[], NOWHERE);
        assert!(hider.marked());
    }

    /// One steady passing by where a false hit was goes on as itself.
    #[test]
    fn a_false_hit_takes_no_face_from_a_steady_one() {
        let mut faces = vec![Followed::new(at(50.0, 70.0))];
        faces[0].missed();
        let mut steady = Followed::new(at(50.0, 50.0));
        steady.finds = STEADY;
        faces.push(steady);
        follow(&mut faces, &[at(50.0, 65.0)], NOWHERE);
        assert_eq!((faces[1].face, faces[1].misses), (at(50.0, 65.0), 0));
        assert_eq!(faces[0].misses, 2);
    }

    #[test]
    fn each_face_goes_on_as_the_nearest_or_as_found_looking_closer() {
        let mut faces = Vec::new();
        follow(&mut faces, &[at(50.0, 50.0), at(50.0, 100.0)], NOWHERE);
        // Both moved to the right, the first near where the second was not.
        follow(&mut faces, &[at(50.0, 110.0), at(50.0, 62.0)], NOWHERE);
        assert_eq!(faces.len(), 2);
        assert_eq!(faces[0].face, at(50.0, 62.0));
        assert_eq!(faces[1].face, at(50.0, 110.0));
        // Missed by the whole look, found by the closer one.
        follow(&mut faces, &[at(50.0, 110.0)], |lost| {
            Some(at(lost.row, lost.column + 4.0))
        });
        assert_eq!((faces[0].face, faces[0].misses), (at(50.0, 66.0), 0));
        // The closer look came upon the other's: it's still missed.
        follow(&mut faces, &[at(50.0, 110.0)], |_| Some(at(50.0, 108.0)));
        assert_eq!(faces[0].misses, 1);
    }

    /// Every picture sent was looked through: while it rests, none is.
    #[test]
    fn a_picture_not_looked_through_is_not_sent() {
        let sent = Arc::new(Mutex::new(Vec::new()));
        let keeps = sent.clone();
        let mut sink: Sink = Box::new(move |picture| {
            keeps.lock().unwrap().push(picture.y.to_vec());
        });
        let (y, u) = (vec![100u8; 64 * 48], vec![128u8; 32 * 24]);
        let picture = I420 {
            width: 64,
            height: 48,
            y: &y,
            u: &u,
            v: &u,
            strides: [64, 32, 32],
        };
        let mut hider = Hider::new();
        hider.take(&picture, &mut sink);
        assert_eq!(sent.lock().unwrap().len(), 1);
        assert!(hider.rests.is_some());
        hider.rests = Some(Instant::now() + std::time::Duration::from_secs(60));
        hider.take(&picture, &mut sink);
        assert_eq!(sent.lock().unwrap().len(), 1, "held back");
        // A face known, missed in this flat one: its place is covered in the
        // first pictures, then the whole.
        hider.faces = vec![Followed::new(at(24.0, 32.0))];
        for _ in 0..=HELD {
            hider.rests = None;
            hider.take(&picture, &mut sink);
        }
        let sent = sent.lock().unwrap();
        let mark = mark(64, 48, None).y;
        assert_eq!(sent.len(), 2 + HELD as usize);
        assert!(sent[1] != y && sent[1] != mark, "covered");
        assert_eq!(sent[1][0], 100, "the rest shows");
        assert_eq!(sent.last(), Some(&mark));
    }

    /// Asks how long a look takes, on a picture of 720p full of edges.
    #[test]
    #[ignore = "a measurement"]
    fn how_long_a_look_takes() {
        let mut noise = Noise(7);
        let y: Vec<u8> = (0..1280 * 720).map(|_| noise.next()).collect();
        let u = vec![128u8; 640 * 360];
        let picture = I420 {
            width: 1280,
            height: 720,
            y: &y,
            u: &u,
            v: &u,
            strides: [1280, 640, 640],
        };
        let mut hider = Hider::new();
        let began = Instant::now();
        for _ in 0..50 {
            hider.look(&picture);
        }
        println!("a look: {:?}", began.elapsed() / 50);
    }

    /// A worker is told it as a line, and each change is heard of.
    #[test]
    fn the_switch_and_the_picture_reach_a_worker_whole() {
        let mut changes = changes();
        changes.mark_unchanged();
        let eyes = Eyes {
            on: true,
            picture: Some("me.png".into()),
        };
        let line = serde_json::to_string(&eyes).unwrap();
        assert_eq!(serde_json::from_str::<Eyes>(&line).unwrap(), eyes);
        // Off, as it is: no test turns it on.
        set(false);
        assert!(changes.has_changed().unwrap());
    }

    #[test]
    fn noise_covers_the_band_alone() {
        let mut planes = Planes {
            width: 32,
            height: 32,
            y: vec![100; 32 * 32],
            u: vec![128; 16 * 16],
            v: vec![128; 16 * 16],
            strides: [32, 16, 16],
        };
        cover(&mut planes, &mut Noise(7), (8, 8, 20, 14));
        let changed: Vec<(usize, usize)> = (0..32)
            .flat_map(|row| (0..32).map(move |column| (row, column)))
            .filter(|(row, column)| planes.y[row * 32 + column] != 100)
            .collect();
        assert!(!changed.is_empty());
        assert!(
            changed
                .iter()
                .all(|(row, column)| (8..14).contains(row) && (8..20).contains(column))
        );
    }

    #[test]
    fn a_chosen_picture_fills_the_mark() {
        let red = image::RgbaImage::from_pixel(4, 4, image::Rgba([255, 0, 0, 255]));
        let made = mark(8, 8, Some(&red));
        let (luma, _, v) = yuv(255, 0, 0);
        assert!(made.y.iter().all(|value| *value == luma));
        assert!(made.v.iter().all(|value| *value == v));

        // Read from its file as a camera needs it; deleted since, the mark.
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("red.png");
        red.save(&file).unwrap();
        assert_eq!(mark_from(8, 8, Some(&file)).y, made.y);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(mark_from(8, 8, Some(&file)).y, mark(8, 8, None).y);
    }
}
