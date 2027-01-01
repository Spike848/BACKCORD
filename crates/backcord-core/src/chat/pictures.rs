//! Pictures and moving pictures: their pixels, and decoding them within
//! bounds.

use super::{averaged::averaged, *};

/// A decoded, size-limited preview. BACKCORD never hands undecoded media to the UI.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    /// The picture, or an animation's first frame.
    pub rgba: Pixels,
    /// What moves; none for a still.
    pub animation: Option<Animation>,
}

/// A picture's RGBA pixels. Once the UI has said how to make its own buffers
/// ([`set_pixel_buffers`]), they're made in one, which it shows without a
/// copy; until then, and without a UI, they're a plain vector.
pub struct Pixels {
    buffer: Box<dyn PixelBuffer>,
    /// Counts them while they live ([`crate::held`]); none for no picture's.
    _held: Option<crate::held::Held>,
}

/// Memory a picture's RGBA pixels live in.
pub trait PixelBuffer: std::any::Any + Send + Sync {
    fn bytes(&self) -> &[u8];
}

impl PixelBuffer for Vec<u8> {
    fn bytes(&self) -> &[u8] {
        self
    }
}

/// Makes `rgba`, a `width` by `height` picture's pixels, a buffer: it's given
/// them to change where they are rather than in a copy.
pub type MakePixels = fn(u32, u32, Vec<u8>) -> Box<dyn PixelBuffer>;

static MAKE_PIXELS: std::sync::OnceLock<MakePixels> = std::sync::OnceLock::new();

/// Makes every picture's pixels with `make` from now on.
pub fn set_pixel_buffers(make: MakePixels) {
    let _ = MAKE_PIXELS.set(make);
}

impl Pixels {
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Self {
        let buffer = match MAKE_PIXELS.get() {
            Some(make) => make(width, height, rgba),
            None => Box::new(rgba),
        };
        let held = Some(crate::held::PICTURES.hold(buffer.bytes().len()));
        Self {
            buffer,
            _held: held,
        }
    }

    /// The buffer the pixels are in, when it's a `T`.
    pub fn buffer<T: PixelBuffer>(&self) -> Option<&T> {
        (self.buffer.as_ref() as &dyn std::any::Any).downcast_ref()
    }
}

impl Default for Pixels {
    fn default() -> Self {
        Self {
            buffer: Box::new(Vec::new()),
            _held: None,
        }
    }
}

impl std::ops::Deref for Pixels {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        self.buffer.bytes()
    }
}

impl std::fmt::Debug for Pixels {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "Pixels({} bytes)", self.len())
    }
}

impl PartialEq for Pixels {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl Eq for Pixels {}

/// An animation, kept as its file and decoded a frame at a time as it shows:
/// decoded whole, a few seconds of a GIF take tens of megabytes.
#[derive(Debug, PartialEq, Eq)]
pub struct Animation {
    /// How long each frame shows, in milliseconds.
    pub delays: Vec<u32>,
    /// How many times its file says it plays, before holding its last frame;
    /// 0 for ever.
    pub plays: u32,
    pub(super) file: AnimationFile,
    pub(super) format: AnimationFormat,
    lost: Lost,
}

/// Whether an animation's file was gone when its frames were asked for, which
/// says nothing of the picture itself.
#[derive(Debug, Default)]
struct Lost(std::sync::atomic::AtomicBool);

impl PartialEq for Lost {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for Lost {}

/// Where an animation's file is: in memory, or on disk, where BACKCORD keeps
/// the pictures it downloaded, and where it takes no memory.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum AnimationFile {
    Memory(Arc<[u8]>),
    Disk(PathBuf),
    /// As Discord's cache keeps it, perhaps encrypted, and the address it's
    /// kept for: a larger one of the same picture kept since takes its
    /// place there, and serves as well.
    #[cfg(feature = "discord")]
    Kept(backcord_discord::cache::KeptPicture, Box<str>),
}

impl AnimationFile {
    /// `data`, or `kept` when that's its file.
    fn of(data: &[u8], kept: Option<&std::path::Path>) -> Self {
        kept.map_or_else(
            || Self::Memory(Arc::from(data)),
            |file| Self::Disk(file.to_owned()),
        )
    }

    fn open(&self) -> Option<AnimationReader> {
        match self {
            Self::Memory(data) => Some(AnimationReader::Memory(std::io::Cursor::new(data.clone()))),
            Self::Disk(path) => std::fs::File::open(path)
                .inspect_err(|error| tracing::debug!(%error, "could not read an animation"))
                .ok()
                .map(|file| AnimationReader::Disk(std::io::BufReader::new(file))),
            #[cfg(feature = "discord")]
            Self::Kept(kept, url) => kept
                .open()
                .or_else(|error| {
                    backcord_discord::cache::kept_picture(url)
                        .ok_or(error)
                        .and_then(|kept| kept.open())
                })
                .inspect_err(|error| tracing::debug!(%error, "could not read an animation"))
                .ok()
                .map(|file| AnimationReader::Kept(std::io::BufReader::new(file))),
        }
    }

    /// Whether its file went from Discord's cache since, cleared say.
    fn gone(&self) -> bool {
        match self {
            Self::Memory(_) | Self::Disk(_) => false,
            #[cfg(feature = "discord")]
            Self::Kept(kept, url) => {
                kept.length().is_none() && backcord_discord::cache::kept_picture(url).is_none()
            }
        }
    }
}

/// An animation's file, read from the start.
pub(crate) enum AnimationReader {
    Memory(std::io::Cursor<Arc<[u8]>>),
    Disk(std::io::BufReader<std::fs::File>),
    #[cfg(feature = "discord")]
    Kept(std::io::BufReader<backcord_discord::cache::KeptReader>),
}

impl std::io::Read for AnimationReader {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Memory(reader) => reader.read(buffer),
            Self::Disk(reader) => reader.read(buffer),
            #[cfg(feature = "discord")]
            Self::Kept(reader) => reader.read(buffer),
        }
    }
}

impl std::io::BufRead for AnimationReader {
    fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
        match self {
            Self::Memory(reader) => reader.fill_buf(),
            Self::Disk(reader) => reader.fill_buf(),
            #[cfg(feature = "discord")]
            Self::Kept(reader) => reader.fill_buf(),
        }
    }

    fn consume(&mut self, amount: usize) {
        match self {
            Self::Memory(reader) => reader.consume(amount),
            Self::Disk(reader) => reader.consume(amount),
            #[cfg(feature = "discord")]
            Self::Kept(reader) => reader.consume(amount),
        }
    }
}

impl std::io::Seek for AnimationReader {
    fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
        match self {
            Self::Memory(reader) => reader.seek(to),
            Self::Disk(reader) => reader.seek(to),
            #[cfg(feature = "discord")]
            Self::Kept(reader) => reader.seek(to),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AnimationFormat {
    Gif,
    Png,
    WebP,
    #[cfg(feature = "discord")]
    Video,
    #[cfg(feature = "discord")]
    Lottie,
}

impl Picture {
    /// An animation's frames from the first, as RGBA at the picture's size,
    /// each decoded as it's taken; none for a still.
    pub fn frames(&self) -> Box<dyn Iterator<Item = Vec<u8>>> {
        let Some(animation) = &self.animation else {
            return Box::new(std::iter::empty());
        };
        let (width, height) = (self.width, self.height);
        let Some(file) = animation.file.open() else {
            animation
                .lost
                .0
                .store(true, std::sync::atomic::Ordering::Relaxed);
            return Box::new(std::iter::empty());
        };
        let frames: Box<dyn Iterator<Item = Vec<u8>>> = match animation.format {
            #[cfg(feature = "discord")]
            AnimationFormat::Lottie => {
                let frames = match file {
                    // The JSON held already, rather than a copy of it.
                    AnimationReader::Memory(data) => {
                        crate::lottie::Frames::new(data.get_ref(), width, height)
                    }
                    file => {
                        use std::io::Read;
                        let mut data = Vec::new();
                        file.take(crate::lottie::MAX_BYTES as u64 + 1)
                            .read_to_end(&mut data)
                            .ok()
                            .and_then(|_| crate::lottie::Frames::new(&data, width, height))
                    }
                };
                match frames {
                    Some(frames) => Box::new(frames),
                    None => Box::new(std::iter::empty()),
                }
            }
            #[cfg(feature = "discord")]
            AnimationFormat::Video => crate::video::frames(file, width, height),
            format => match image_frames(file, format) {
                Some((_, frames)) => Box::new(
                    frames
                        .map_while(Result::ok)
                        .map(move |frame| shrink(frame.into_buffer(), width, height)),
                ),
                None => Box::new(std::iter::empty()),
            },
        };
        Box::new(frames.take(animation.delays.len()))
    }

    /// The bytes it takes in memory: its pixels, and an animation's file
    /// where that isn't on the disk, which can be a hundred times as much.
    pub fn bytes(&self) -> usize {
        let file = match &self.animation {
            Some(Animation {
                file: AnimationFile::Memory(data),
                ..
            }) => data.len(),
            _ => 0,
        };
        self.rgba.len() + file
    }

    /// Whether it can no longer play, as its file went: downloaded again,
    /// it does.
    pub fn stuck(&self) -> bool {
        self.animation
            .as_ref()
            .is_some_and(|animation| animation.file.gone())
    }

    /// Whether its frames were asked for and its file was gone, pruned from
    /// the cache while it played: it stands still until it's downloaded again.
    pub fn lost(&self) -> bool {
        self.animation
            .as_ref()
            .is_some_and(|animation| animation.lost.0.load(std::sync::atomic::Ordering::Relaxed))
    }

    /// [`Self::lost`], once: whoever is told downloads it again.
    pub(crate) fn take_lost(&self) -> bool {
        self.animation.as_ref().is_some_and(|animation| {
            animation
                .lost
                .0
                .swap(false, std::sync::atomic::Ordering::Relaxed)
        })
    }

    /// Plays from `data` from now on, the file it was decoded from, rather
    /// than from a copy of its own.
    #[cfg(feature = "discord")]
    pub(crate) fn share_file(&mut self, data: &Arc<[u8]>) {
        if let Some(Animation {
            file: AnimationFile::Memory(own),
            ..
        }) = &mut self.animation
            && own.len() == data.len()
        {
            own.clone_from(data);
        }
    }

    /// Reads an animation's frames from `kept` from now on, rather than
    /// keeping its bytes in memory: `kept` is the picture at `url` it was
    /// decoded from, kept on disk. One of another size isn't, and is left
    /// alone.
    #[cfg(feature = "discord")]
    pub fn read_from(&mut self, kept: backcord_discord::cache::KeptPicture, url: &str) {
        let Some(animation) = &mut self.animation else {
            return;
        };
        let AnimationFile::Memory(data) = &animation.file else {
            return;
        };
        if kept.length() == Some(data.len() as u64) {
            animation.file = AnimationFile::Kept(kept, url.into());
        }
    }
}

/// Decode an image with dimension and allocation limits, then shrink it for the timeline.
#[cfg(any(feature = "matrix", test))]
pub(crate) fn decode_preview(data: &[u8]) -> Option<Picture> {
    decode_picture(data, PREVIEW_WIDTH, PREVIEW_HEIGHT)
}

/// Decode an image for the viewer, shrunk to fit a large window.
#[cfg(any(feature = "matrix", test))]
pub(crate) fn decode_view(data: &[u8]) -> Option<Picture> {
    decode_picture(data, VIEW_WIDTH, VIEW_HEIGHT)
}

/// The longest side a decoded picture has, whatever size it's asked at:
/// 4096 px, which every GPU BACKCORD draws with takes as a texture (wgpu's
/// least `max_texture_dimension_2d` is 8192) and which no view of a
/// picture is larger than (`VIEW_WIDTH` by `VIEW_HEIGHT`).
pub const MAX_PICTURE_SIDE: u32 = 4096;

/// Decode an image with dimension and allocation limits, shrunk to fit `width`
/// by `height`. A smaller image keeps its size: enlarging it would blur it
/// and cost memory, and the viewer sizes images from their own dimensions.
pub fn decode_picture(data: &[u8], width: u32, height: u32) -> Option<Picture> {
    decode_kept_picture(data, width, height, None)
}

/// The picture in `file`, as [`decode_picture`] decodes one, read where it
/// is: none of it is copied to memory, and an animation's frames come from
/// the file as they show.
pub fn decode_picture_at(file: &std::path::Path, width: u32, height: u32) -> Option<Picture> {
    let opened = std::fs::File::open(file).ok()?;
    // SAFETY: BACKCORD's own files, which nothing changes while they're read.
    let data = unsafe { memmap2::Mmap::map(&opened) }.ok()?;
    decode_kept_picture(&data, width, height, Some(file))
}

/// A Lottie sticker's JSON, decoded as [`decode_picture`] decodes a picture.
/// Only what [`backcord_discord::ready::lottie_sticker`] names comes here:
/// ThorVG's parser never sees pictures from anyone else.
#[cfg(feature = "discord")]
pub(crate) fn decode_lottie(data: &[u8], width: u32, height: u32) -> Option<Picture> {
    decode_kept_lottie(data, width, height, None)
}

/// [`decode_lottie`] for the JSON in `file`.
#[cfg(all(test, feature = "discord"))]
pub(crate) fn decode_lottie_at(file: &std::path::Path, width: u32, height: u32) -> Option<Picture> {
    decode_kept_lottie(&std::fs::read(file).ok()?, width, height, Some(file))
}

#[cfg(feature = "discord")]
fn decode_kept_lottie(
    data: &[u8],
    width: u32,
    height: u32,
    kept: Option<&std::path::Path>,
) -> Option<Picture> {
    let mut frames = crate::lottie::Frames::new(data, width, height)?;
    Some(Picture {
        width: frames.width,
        height: frames.height,
        rgba: Pixels::new(frames.width, frames.height, frames.next()?),
        animation: Some(Animation {
            delays: std::mem::take(&mut frames.delays),
            plays: 0,
            file: AnimationFile::of(data, kept),
            format: AnimationFormat::Lottie,
            lost: Lost::default(),
        }),
    })
}

/// [`decode_picture`], with an animation reading its frames from `kept`
/// when it's `data`'s file, rather than from a copy of `data`.
fn decode_kept_picture(
    data: &[u8],
    width: u32,
    height: u32,
    kept: Option<&std::path::Path>,
) -> Option<Picture> {
    // Never larger than the GPU takes in one piece with room to spare,
    // whatever size is asked for: a picture is held as it's drawn.
    let (width, height) = (width.min(MAX_PICTURE_SIDE), height.min(MAX_PICTURE_SIDE));
    #[cfg(feature = "discord")]
    if crate::video::is_video(data) {
        return crate::video::decode_kept_animation(data, width, height, kept);
    }
    if let Ok(format) = image::guess_format(data)
        && let Some(animation) = decode_animation(data, format, width, height, kept)
    {
        return Some(animation);
    }
    let picture = crate::still::fitted(data, width, height)?;
    Some(Picture {
        width: picture.width(),
        height: picture.height(),
        rgba: Pixels::new(picture.width(), picture.height(), picture.into_raw()),
        animation: None,
    })
}

/// The sides a file waiting over the composer's text has its preview made to
/// fit.
pub const STAGED_PREVIEW: u32 = 240;

/// The picture these pixels make, as [`decode_picture`] gives the one in
/// their PNG, without packing and unpacking them.
pub fn picture_of(pixels: image::RgbaImage, width: u32, height: u32) -> Picture {
    let picture = if pixels.width() > width || pixels.height() > height {
        shrunk(image::DynamicImage::ImageRgba8(pixels), width, height)
    } else {
        pixels
    };
    Picture {
        width: picture.width(),
        height: picture.height(),
        rgba: Pixels::new(picture.width(), picture.height(), picture.into_raw()),
        animation: None,
    }
}

/// `picture` shrunk to fit `width` by `height`, keeping its shape. One
/// with see-through parts is averaged premultiplied, as a browser shrinks
/// it: averaged as it comes, the colour of its clear pixels (black, as a
/// PNG's often are) would darken its edges into a rim round it.
pub(crate) fn shrunk(picture: image::DynamicImage, width: u32, height: u32) -> image::RgbaImage {
    if picture.width() > 0 && picture.height() > 0 {
        let from = (picture.width(), picture.height());
        // The size `thumbnail` makes it.
        let scale = f64::min(
            f64::from(width) / f64::from(from.0),
            f64::from(height) / f64::from(from.1),
        );
        let side = |side: u32| ((f64::from(side) * scale).round() as u32).max(1);
        let to = (side(from.0), side(from.1));
        let small = match &picture {
            image::DynamicImage::ImageRgb8(rgb) => averaged::<3>(rgb, from, to),
            image::DynamicImage::ImageRgba8(rgba) => averaged::<4>(rgba, from, to),
            _ => None,
        };
        if let Some(small) = small.and_then(|small| image::RgbaImage::from_raw(to.0, to.1, small)) {
            return small;
        }
    }
    if !picture.color().has_alpha() {
        return picture.thumbnail(width, height).into_rgba8();
    }
    let mut rgba = picture.into_rgba8();
    premultiply(&mut rgba);
    let mut small = image::DynamicImage::ImageRgba8(rgba)
        .thumbnail(width, height)
        .into_rgba8();
    unpremultiply(&mut small);
    small
}

/// Multiplies each RGBA pixel's colour by its alpha.
pub(crate) fn premultiply(rgba: &mut [u8]) {
    for pixel in rgba.chunks_exact_mut(4) {
        let alpha = u16::from(pixel[3]);
        for channel in &mut pixel[..3] {
            *channel = ((u16::from(*channel) * alpha + 127) / 255) as u8;
        }
    }
}

/// Divides each premultiplied RGBA pixel's colour by its alpha again.
pub(crate) fn unpremultiply(rgba: &mut [u8]) {
    for pixel in rgba.chunks_exact_mut(4) {
        let alpha = u16::from(pixel[3]);
        for channel in &mut pixel[..3] {
            *channel = match alpha {
                0 => 0,
                _ => ((u16::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8,
            };
        }
    }
}

/// An SVG drawn to fit `width` by `height`, keeping its shape. Only for Discord's
/// own assets: [`decode_picture`] leaves SVGs out, as anyone can upload a file.
pub fn decode_svg(data: &[u8], width: u32, height: u32) -> Option<Picture> {
    use resvg::{tiny_skia, usvg};
    // Nothing it links to is loaded, though the asset is Discord's own.
    let tree = usvg::Tree::from_data(data, &crate::decode_limits::svg()).ok()?;
    let size = tree.size();
    let scale = (width as f32 / size.width()).min(height as f32 / size.height());
    let (w, h) = (
        ((size.width() * scale).round() as u32).max(1),
        ((size.height() * scale).round() as u32).max(1),
    );
    let mut pixmap = tiny_skia::Pixmap::new(w, h)?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    // tiny-skia keeps premultiplied colour; pictures hold straight alpha.
    let rgba: Vec<u8> = pixmap
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let pixel = pixel.demultiply();
            [pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()]
        })
        .collect();
    Some(Picture {
        width: w,
        height: h,
        rgba: Pixels::new(w, h, rgba),
        animation: None,
    })
}

/// An animated GIF, PNG or WebP, shrunk to fit `width` by `height`; none for
/// a still picture, or when its first frame fails. Only the first frame is
/// decoded: the others' timings come from their headers, so a long GIF opens
/// as fast as a short one, and a frame that fails later leaves the one
/// before it showing.
fn decode_animation(
    data: &[u8],
    format: image::ImageFormat,
    width: u32,
    height: u32,
    kept: Option<&std::path::Path>,
) -> Option<Picture> {
    use image::ImageFormat;
    let format = match format {
        ImageFormat::Gif => AnimationFormat::Gif,
        ImageFormat::Png => AnimationFormat::Png,
        ImageFormat::WebP => AnimationFormat::WebP,
        _ => return None,
    };
    let delays = frame_delays(data, format)?;
    (delays.len() > 1).then_some(())?;
    let ((full_width, full_height), mut frames) = image_frames(std::io::Cursor::new(data), format)?;
    let (width, height) = fit(full_width, full_height, width, height);
    let first = shrink(frames.next()?.ok()?.into_buffer(), width, height);
    Some(Picture {
        width,
        height,
        rgba: Pixels::new(width, height, first),
        animation: Some(Animation {
            delays,
            plays: if format == AnimationFormat::Png {
                apng_plays(data)
            } else {
                0
            },
            file: AnimationFile::of(data, kept),
            format,
            lost: Lost::default(),
        }),
    })
}

/// How long each frame of a GIF, an animated PNG or a WebP shows, in
/// milliseconds, read from the frames' headers without decoding a picture,
/// as the image crate gives them.
pub(super) fn frame_delays(data: &[u8], format: AnimationFormat) -> Option<Vec<u32>> {
    let delays = match format {
        AnimationFormat::Gif => gif_delays(data),
        AnimationFormat::Png => apng_delays(data)?,
        AnimationFormat::WebP => webp_delays(data)?,
        #[cfg(feature = "discord")]
        AnimationFormat::Video | AnimationFormat::Lottie => return None,
    };
    Some(delays.into_iter().map(shown_for).collect())
}

/// How long a frame its file gives `delay` ms shows: browsers take 10 ms or
/// less as no delay meant, and show such a frame for 100 ms. Any other is
/// kept, so what was made at 60 frames a second plays at 60.
pub(super) fn shown_for(delay: u32) -> u32 {
    if delay <= 10 { 100 } else { delay }
}

/// Whether `data`, the start of a file still downloading, holds the whole
/// first frame of a moving GIF, PNG or WebP, which [`first_frame`] then
/// decodes.
#[cfg(any(feature = "discord", test))]
pub(crate) fn has_first_frame(data: &[u8]) -> bool {
    first_frame_format(data).is_some()
}

/// The first frame of a moving picture whose file is still downloading, at
/// the size [`decode_picture`] gives the whole file's: `data` is what came
/// so far. None until the frame is all there, and for a still picture.
#[cfg(any(feature = "discord", test))]
pub(crate) fn first_frame(data: &[u8], width: u32, height: u32) -> Option<Picture> {
    let format = first_frame_format(data)?;
    let ((full_width, full_height), mut frames) = image_frames(std::io::Cursor::new(data), format)?;
    let (width, height) = fit(
        full_width,
        full_height,
        width.min(MAX_PICTURE_SIDE),
        height.min(MAX_PICTURE_SIDE),
    );
    let first = shrink(frames.next()?.ok()?.into_buffer(), width, height);
    Some(Picture {
        width,
        height,
        rgba: Pixels::new(width, height, first),
        animation: None,
    })
}

/// The format of a moving picture whose first frame is all in `data`. Read
/// from the file's blocks: a frame cut short must never show half drawn.
#[cfg(any(feature = "discord", test))]
fn first_frame_format(data: &[u8]) -> Option<AnimationFormat> {
    if data.starts_with(b"GIF8") {
        gif_first_frame_ends(data).map(|_| AnimationFormat::Gif)
    } else if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        apng_first_frame_ends(data).map(|_| AnimationFormat::Png)
    } else if data.starts_with(b"RIFF") {
        webp_first_frame_ends(data).map(|_| AnimationFormat::WebP)
    } else {
        None
    }
}

/// Where a GIF's first frame ends, once `data` reaches there.
#[cfg(any(feature = "discord", test))]
fn gif_first_frame_ends(data: &[u8]) -> Option<usize> {
    // A colour table's bytes, by the flags that announce it.
    let table = |flags: u8| {
        if flags & 0x80 == 0 {
            0
        } else {
            3usize << ((flags & 7) + 1)
        }
    };
    // Past a run of blocks, each its length first, to an empty one.
    let past = |mut at: usize| {
        loop {
            let length = usize::from(*data.get(at)?);
            at += 1 + length;
            if length == 0 {
                return Some(at);
            }
        }
    };
    let mut at = 13 + table(*data.get(10)?);
    loop {
        match *data.get(at)? {
            // An extension: its kind, then its blocks.
            0x21 => at = past(at + 2)?,
            // The frame: its place and flags, its colours, the size its
            // codes start at, then its blocks.
            0x2c => return past(at + 10 + table(*data.get(at + 9)?) + 1),
            _ => return None,
        }
    }
}

/// Where an animated PNG's first frame has surely ended, once `data`
/// reaches there: at its second frame's control chunk, whether or not its
/// default picture is one of its frames.
#[cfg(any(feature = "discord", test))]
fn apng_first_frame_ends(data: &[u8]) -> Option<usize> {
    let (mut at, mut controls) = (8usize, 0);
    loop {
        let header = data.get(at..at + 8)?;
        let size = u32::from_be_bytes(header[..4].try_into().ok()?) as usize;
        at = at.checked_add(size)?.checked_add(12)?;
        if &header[4..] == b"fcTL" && data.len() >= at {
            controls += 1;
            if controls == 2 {
                return Some(at);
            }
        }
    }
}

/// Where an animated WebP's first frame ends, once `data` reaches there.
#[cfg(any(feature = "discord", test))]
fn webp_first_frame_ends(data: &[u8]) -> Option<usize> {
    (data.get(8..12)? == b"WEBP").then_some(())?;
    let mut at = 12usize;
    loop {
        let header = data.get(at..at + 8)?;
        let size = u32::from_le_bytes(header[4..].try_into().ok()?) as usize;
        at = at.checked_add(size)?.checked_add(8 + size % 2)?;
        if &header[..4] == b"ANMF" {
            return (data.len() >= at).then_some(at);
        }
    }
}

/// A GIF's frames' delays, which it gives in hundredths of a second, up to
/// the first that fails.
fn gif_delays(data: &[u8]) -> Vec<u32> {
    let mut options = gif::DecodeOptions::new();
    options.set_color_output(gif::ColorOutput::Indexed);
    options.skip_frame_decoding(true);
    let (Ok(mut ahead), Ok(mut decoder)) =
        (options.clone().read_info(data), options.read_info(data))
    else {
        return vec![];
    };
    let mut delays = Vec::new();
    // Reading a frame sets memory aside for the size it says, up to a
    // gigabyte from a tiny file, so its size is looked at first.
    while let Ok(Some(next)) = ahead.next_frame_info()
        && u32::from(next.width).max(u32::from(next.height)) <= crate::decode_limits::SIDE
        && let Ok(Some(frame)) = decoder.read_next_frame()
    {
        delays.push(u32::from(frame.delay) * 10);
    }
    delays
}

/// An animated PNG's frames' delays, from their `fcTL` chunks, as fractions
/// of a second; as many as its `acTL` says it has. Rounding one to whole
/// milliseconds carries what's left into the next, so a sixtieth of a
/// second plays as 17, 16 and 17 ms, and the whole keeps its length.
fn apng_delays(data: &[u8]) -> Option<Vec<u32>> {
    (data.get(..8)? == b"\x89PNG\r\n\x1a\n").then_some(())?;
    let number = |bytes: &[u8]| u16::from_be_bytes([bytes[0], bytes[1]]);
    let mut count = None;
    let mut delays = Vec::new();
    let mut left = 0.0;
    let mut at = 8usize;
    while let Some(header) = data.get(at..at + 8) {
        let size = u32::from_be_bytes(header[..4].try_into().ok()?) as usize;
        let body = data.get(at + 8..(at + 8).checked_add(size)?)?;
        match &header[4..] {
            b"acTL" => count = Some(u32::from_be_bytes(body.get(..4)?.try_into().ok()?)),
            b"fcTL" => {
                let numerator = u32::from(number(body.get(20..22)?));
                let denominator = match number(body.get(22..24)?) {
                    // As the standard says.
                    0 => 100,
                    denominator => u32::from(denominator),
                };
                left += f64::from(numerator) * 1000.0 / f64::from(denominator);
                let whole = left.round();
                left -= whole;
                delays.push(whole as u32);
            }
            b"IEND" => break,
            _ => {}
        }
        // Then the chunk's checksum.
        at += 12 + size;
    }
    delays.truncate(usize::try_from(count?).ok()?);
    Some(delays)
}

/// How many times an animated PNG says it plays, from its `acTL` chunk; 0
/// for ever, as the standard says.
fn apng_plays(data: &[u8]) -> u32 {
    let mut at = 8usize;
    while let Some(header) = data.get(at..at + 8) {
        let Ok(size) = <[u8; 4]>::try_from(&header[..4]).map(u32::from_be_bytes) else {
            return 0;
        };
        if &header[4..] == b"acTL" {
            return data
                .get(at + 12..at + 16)
                .and_then(|plays| <[u8; 4]>::try_from(plays).ok())
                .map_or(0, u32::from_be_bytes);
        }
        if &header[4..] == b"IDAT" {
            return 0;
        }
        at += 12 + size as usize;
    }
    0
}

/// An animated WebP's frames' durations, in milliseconds, from their `ANMF`
/// chunks.
fn webp_delays(data: &[u8]) -> Option<Vec<u32>> {
    (data.get(..4)? == b"RIFF" && data.get(8..12)? == b"WEBP").then_some(())?;
    let mut delays = Vec::new();
    let mut at = 12usize;
    while let Some(header) = data.get(at..at + 8) {
        let size = u32::from_le_bytes(header[4..].try_into().ok()?) as usize;
        if &header[..4] == b"ANMF" {
            // After the frame's offset and size, three bytes each.
            let duration = data.get(at + 20..at + 23)?;
            delays.push(u32::from_le_bytes([
                duration[0],
                duration[1],
                duration[2],
                0,
            ]));
        }
        // Chunks are padded to an even size.
        at = at.checked_add(8 + size + size % 2)?;
    }
    Some(delays)
}

/// The size of the animated GIF, PNG or WebP in `data`, how long each of its
/// frames shows in milliseconds, and the frames; none for a still picture.
pub(crate) fn moving_frames(data: &[u8]) -> Option<((u32, u32), Vec<u32>, image::Frames<'_>)> {
    let format = match image::guess_format(data).ok()? {
        image::ImageFormat::Gif => AnimationFormat::Gif,
        image::ImageFormat::Png => AnimationFormat::Png,
        image::ImageFormat::WebP => AnimationFormat::WebP,
        _ => return None,
    };
    let delays = frame_delays(data, format)?;
    (delays.len() > 1).then_some(())?;
    let (size, frames) = image_frames(std::io::Cursor::new(data), format)?;
    Some((size, delays, frames))
}

/// The most pixels an animation's canvas, or one of its frames, has.
pub(super) const MAX_CANVAS: u64 = 4096 * 4096;

/// An animated GIF, PNG or WebP's size and frames, which decode as they're
/// taken; none for a still picture.
pub(super) fn image_frames<'a>(
    cursor: impl std::io::BufRead + std::io::Seek + 'a,
    format: AnimationFormat,
) -> Option<((u32, u32), image::Frames<'a>)> {
    // Every frame is drawn on a canvas of the full size, and a tiny file
    // can claim a huge one: these keep a sent animation from taking
    // gigabytes.
    use crate::decode_limits::SIDE;
    let fits = |(w, h): (u32, u32)| {
        (w <= SIDE && h <= SIDE && u64::from(w) * u64::from(h) <= MAX_CANVAS).then_some((w, h))
    };
    match format {
        AnimationFormat::Gif => {
            let frames = super::moving::Gif::new(cursor)?;
            let size = fits(frames.dimensions())?;
            Some((size, image::Frames::new(Box::new(frames))))
        }
        AnimationFormat::Png => {
            let frames = super::moving::Png::new(cursor)?;
            let size = fits(frames.dimensions())?;
            Some((size, image::Frames::new(Box::new(frames))))
        }
        AnimationFormat::WebP => {
            let frames = super::moving::WebP::new(cursor)?;
            let size = fits(frames.dimensions())?;
            Some((size, image::Frames::new(Box::new(frames))))
        }
        #[cfg(feature = "discord")]
        AnimationFormat::Video | AnimationFormat::Lottie => None,
    }
}

/// A frame as RGBA at `width` by `height`, which it's no smaller than,
/// averaged premultiplied as [`shrunk`] does so its see-through edges
/// keep no dark rim.
pub(crate) fn shrink(mut frame: image::RgbaImage, width: u32, height: u32) -> Vec<u8> {
    if frame.dimensions() == (width, height) {
        return frame.into_raw();
    }
    if let Some(small) = averaged::<4>(&frame, frame.dimensions(), (width, height)) {
        return small;
    }
    premultiply(&mut frame);
    let mut small = image::imageops::thumbnail(&frame, width, height);
    unpremultiply(&mut small);
    small.into_raw()
}

/// `width` by `height` shrunk to fit `max_width` by `max_height`, never
/// enlarged, keeping its shape.
pub fn fit(width: u32, height: u32, max_width: u32, max_height: u32) -> (u32, u32) {
    let scale = f64::min(
        1.0,
        f64::min(
            f64::from(max_width) / f64::from(width),
            f64::from(max_height) / f64::from(height),
        ),
    );
    let side = |side: u32| ((f64::from(side) * scale).round() as u32).max(1);
    (side(width), side(height))
}

#[cfg(feature = "discord")]
impl Animation {
    /// A video's, whose frames show for `delays`: `data`, read from `kept`
    /// when that's its file.
    pub(crate) fn video(data: &[u8], kept: Option<&std::path::Path>, delays: Vec<u32>) -> Self {
        Self {
            delays,
            plays: 0,
            file: AnimationFile::of(data, kept),
            format: AnimationFormat::Video,
            lost: Lost::default(),
        }
    }
}

#[cfg(test)]
mod apng_plays_tests {
    use super::apng_plays;

    #[test]
    fn an_animated_png_says_how_many_times_it_plays() {
        let chunk = |name: &[u8; 4], body: &[u8]| {
            let mut bytes = (body.len() as u32).to_be_bytes().to_vec();
            bytes.extend_from_slice(name);
            bytes.extend_from_slice(body);
            bytes.extend_from_slice(&[0; 4]);
            bytes
        };
        let png = |plays: u32| {
            let mut data = b"\x89PNG\r\n\x1a\n".to_vec();
            data.extend(chunk(b"IHDR", &[0; 13]));
            let mut control = 2u32.to_be_bytes().to_vec();
            control.extend_from_slice(&plays.to_be_bytes());
            data.extend(chunk(b"acTL", &control));
            data.extend(chunk(b"IDAT", &[0]));
            data
        };
        assert_eq!(apng_plays(&png(1)), 1);
        assert_eq!(apng_plays(&png(0)), 0, "for ever");
        assert_eq!(apng_plays(b"not a picture"), 0);
    }
}
