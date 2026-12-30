//! The profile editor's cropper: a new avatar or banner is framed here
//! before it goes on, as in Discord. The whole picture lies under the frame,
//! dark around it, a circle for an avatar and the banner's shape for a
//! banner: dragged or stepped with the arrows to move it, the slider or the
//! wheel to zoom in (much further with Unlocked Avatar Zoom), then cut. A moving one plays while
//! it's framed and keeps moving once cut (`backcord_core::moving_crop`).
//! Better Image Editor also remembers the last picture and its framing for
//! each profile and kind, and opens on them.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
};

use backcord_core::chat::{Picture, ProfilePicture};
use backcord_iced_kit::i18n::tr;
use iced::{
    Alignment, Element, Length, Point, Rectangle, Size, Task, Theme, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget,
        image::Handle,
        layout, renderer,
        widget::{Tree, tree},
    },
    keyboard::{self, key::Named},
    mouse::{self, ScrollDelta},
    touch,
    widget::{container, row, slider, text},
    window,
};

use crate::{
    controls,
    ctx::Cx,
    widgets::{
        Pic, Renderer, draw_picture,
        press::{self, Role, press},
    },
};

/// A banner's shape, as Discord shows it: 680 by 240.
const BANNER: f32 = 680.0 / 240.0;
/// The cropper's picture on screen, and the frame in its middle: an avatar's
/// side, and a banner's width.
const STAGE: Size = Size::new(476.0, 300.0);
const AVATAR_SIDE: f32 = 280.0;
const BANNER_WIDTH: f32 = STAGE.width;
/// What the dialog needs round the stage, across and down: a window with
/// less room has it smaller, down to this share of it, and then scrolls.
const AROUND: Size = Size::new(88.0, 262.0);
const LEAST_SCALE: f32 = 0.4;
/// The room across the buttons take side by side, in Italian too.
const BUTTONS: f32 = 440.0;
/// How far an arrow moves the picture.
const NUDGE: f32 = 8.0;
/// How dark it is around the frame, of 255.
const SHADE: f32 = 165.0;
/// The source kept for the framing on screen, as many pixels as a square
/// this large has; one that zooms in past [`ZOOM`]; and a moving one's,
/// each of whose frames is drawn anew.
const PREVIEW_SOURCE: u32 = 1024;
const UNLOCKED_SOURCE: u32 = 2048;
const MOVING_SOURCE: u32 = 640;
/// How far in the zoom goes, and with Unlocked Avatar Zoom.
pub const ZOOM: f32 = 3.0;
pub const UNLOCKED_ZOOM: f32 = 12.0;
/// The largest picture made: an avatar's side, a banner's width.
const AVATAR_OUT: u32 = 1024;
const BANNER_OUT: u32 = 2400;
/// And a moving banner's: twice what a profile shows it at.
const MOVING_BANNER_OUT: u32 = 1360;

/// What Better Image Editor remembers for a profile's avatar or banner: the
/// picture, and how it was framed.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Framing {
    pub path: String,
    pub zoom: f32,
    pub center: (f32, f32),
}

/// The key a framing is remembered by: the kind, and the server's id for a
/// server's profile.
pub fn target(kind: ProfilePicture, server: Option<&str>) -> String {
    let kind = match kind {
        ProfilePicture::Avatar => "avatar",
        ProfilePicture::Banner => "banner",
    };
    match server {
        Some(server) => format!("{kind}:{server}"),
        None => kind.to_owned(),
    }
}

/// The framing on screen.
#[derive(Debug)]
pub struct Crop {
    kind: ProfilePicture,
    target: String,
    path: PathBuf,
    /// A picture that moves may go moving: a GIF always does, for the core
    /// to say what it takes.
    moves: bool,
    /// The picture, made smaller for the screen.
    source: Option<Arc<Picture>>,
    /// Its pixels to draw, and half as wide each time ([`levels`]).
    levels: Vec<(u32, Handle)>,
    zoom: f32,
    most: f32,
    /// The middle of what's kept, as a share of the picture's width and
    /// height.
    center: (f32, f32),
    /// The middle as the last drag began.
    held: (f32, f32),
    /// The dark around the frame, there with the picture.
    shade: Option<Handle>,
    /// It couldn't be read, or cut.
    failed: bool,
    saving: bool,
    remember: bool,
    /// The picture's number, one more for each chosen: a picture replaced
    /// may still answer its read or its cut, and a framing closed its file
    /// dialog too, which count for nothing.
    pub(crate) round: u32,
}

/// Where the arrows take the zoom, less and more: none past its ends.
fn zoom_steps(zoom: f32, most: f32) -> (Option<f32>, Option<f32>) {
    (
        (zoom > 1.0).then(|| (zoom - 0.1).max(1.0)),
        (zoom < most).then(|| (zoom + 0.1).min(most)),
    )
}

/// The next picture's number, never one another framing has.
fn next_round() -> u32 {
    static ROUNDS: AtomicU32 = AtomicU32::new(0);
    ROUNDS.fetch_add(1, Ordering::Relaxed)
}

/// A picture cut, in its file until the core takes it: with nobody to take
/// it, as the cropper closed or went to another picture meanwhile, the file
/// goes too.
#[derive(Debug)]
pub struct Made {
    path: PathBuf,
    taken: AtomicBool,
}

impl Made {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            taken: AtomicBool::new(false),
        }
    }

    /// The file, whoever has it now to remove it.
    fn take(&self) -> PathBuf {
        self.taken.store(true, Ordering::Relaxed);
        self.path.clone()
    }
}

impl AsRef<Path> for Made {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

impl Drop for Made {
    fn drop(&mut self) {
        if !*self.taken.get_mut() && backcord_core::chat::is_cut(&self.path) {
            // Gone already, or locked: the next cut clears it.
            std::fs::remove_file(&self.path).ok();
        }
    }
}

/// A picture read for the framing, with what's drawn of it and round it: made
/// where the picture is read, as the window's thread would stand still for it.
#[derive(Clone, Debug)]
pub struct Ready {
    source: Arc<Picture>,
    levels: Vec<(u32, Handle)>,
    shade: Handle,
}

impl Ready {
    pub fn new(kind: ProfilePicture, source: Arc<Picture>) -> Self {
        Self {
            levels: levels(&source),
            shade: shade(kind),
            source,
        }
    }
}

/// What's done in it.
#[derive(Clone, Debug)]
pub enum Event {
    /// A picture read, by its number, with all that's drawn of it.
    Loaded(u32, Option<Box<Ready>>),
    Zoom(f32),
    /// The wheel over it, in lines.
    Scroll(f32),
    /// A drag begins, and how far from there the pointer is.
    Press,
    Drag(Vector),
    /// An arrow moves the picture.
    Nudge(Vector),
    /// Another picture: the file dialog, and what it chose in place of the
    /// picture of that number.
    Another,
    Chosen(u32, Option<PathBuf>),
    /// The framing as it was at first.
    Reset,
    /// Send the picture as it is, uncut.
    Original,
    Done,
    /// A picture cut, by its number.
    Saved(u32, Option<Arc<Made>>),
    Cancel,
}

impl Crop {
    /// Opens on `path` for `kind`, framed as `kept` says or whole, and
    /// starts reading it.
    pub fn open(
        kind: ProfilePicture,
        target: String,
        path: PathBuf,
        kept: Option<&Framing>,
        most: f32,
        moves: bool,
        remember: bool,
    ) -> (Self, Task<Event>) {
        let round = next_round();
        let same = kept.filter(|kept| std::path::Path::new(&kept.path) == path);
        let crop = Self {
            kind,
            target,
            path: path.clone(),
            moves,
            source: None,
            levels: Vec::new(),
            zoom: same.map_or(1.0, |kept| kept.zoom.clamp(1.0, most)),
            most,
            center: same.map_or((0.5, 0.5), |kept| kept.center),
            held: (0.5, 0.5),
            shade: None,
            failed: false,
            saving: false,
            remember,
            round,
        };
        (crop, load(path, kind, moves, most, round))
    }

    fn aspect(&self) -> f32 {
        match self.kind {
            ProfilePicture::Avatar => 1.0,
            ProfilePicture::Banner => BANNER,
        }
    }

    /// Where the whole picture lies on the stage.
    fn placed(&self, picture: (u32, u32)) -> Rectangle {
        let frame = frame(self.kind);
        let (share, center) = settled(picture, self.aspect(), self.zoom, self.center);
        let size = Size::new(frame.width / share.0, frame.height / share.1);
        Rectangle::new(
            Point::new(
                frame.center_x() - center.0 * size.width,
                frame.center_y() - center.1 * size.height,
            ),
            size,
        )
    }

    /// Holds the frame within the picture.
    fn settle(&mut self) {
        if let Some(source) = &self.source {
            let size = (source.width, source.height);
            (_, self.center) = settled(size, self.aspect(), self.zoom, self.center);
        }
    }

    /// The middle kept once the picture has moved `by` from where it was
    /// about `from`.
    fn move_by(&mut self, from: (f32, f32), by: Vector) {
        if let Some(source) = &self.source {
            let placed = self.placed((source.width, source.height));
            self.center = (from.0 - by.x / placed.width, from.1 - by.y / placed.height);
            self.settle();
        }
    }

    /// The pixels to draw the picture from `width` of the display's across:
    /// the fewest that are as many, as the renderer looks at four of them
    /// for each it draws and would leave the others out.
    fn level(&self, width: f32) -> Option<Handle> {
        let enough = self
            .levels
            .iter()
            .rev()
            .find(|level| level.0 as f32 >= width);
        let (_, handle) = enough.or(self.levels.first())?;
        Some(handle.clone())
    }

    fn zoom_to(&mut self, zoom: f32) {
        self.zoom = zoom.clamp(1.0, self.most);
        self.settle();
    }
}

/// The frame's place on the stage.
fn frame(kind: ProfilePicture) -> Rectangle {
    let size = match kind {
        ProfilePicture::Avatar => Size::new(AVATAR_SIDE, AVATAR_SIDE),
        ProfilePicture::Banner => Size::new(BANNER_WIDTH, BANNER_WIDTH / BANNER),
    };
    let corner = Point::new(
        (STAGE.width - size.width) / 2.0,
        (STAGE.height - size.height) / 2.0,
    );
    Rectangle::new(corner, size)
}

/// How much of a picture is kept at `aspect`, `zoom` times in from the
/// largest part that fits, as shares of its width and height; and the middle
/// of it, about `center`, held within the picture.
fn settled(
    (width, height): (u32, u32),
    aspect: f32,
    zoom: f32,
    center: (f32, f32),
) -> ((f32, f32), (f32, f32)) {
    let shape = width.max(1) as f32 / height.max(1) as f32;
    let (across, down) = if shape > aspect {
        (aspect / shape, 1.0)
    } else {
        (1.0, shape / aspect)
    };
    let share = (across / zoom.max(1.0), down / zoom.max(1.0));
    let held = |middle: f32, share: f32| middle.clamp(share / 2.0, 1.0 - share / 2.0);
    (share, (held(center.0, share.0), held(center.1, share.1)))
}

/// The dark around the frame with the frame's white line, at twice the
/// stage's size for a sharp screen.
fn shade(kind: ProfilePicture) -> Handle {
    const SHARP: f32 = 2.0;
    let frame = frame(kind);
    let (width, height) = ((STAGE.width * SHARP) as u32, (STAGE.height * SHARP) as u32);
    let half = Size::new(frame.width / 2.0, frame.height / 2.0);
    let radius = match kind {
        ProfilePicture::Avatar => half.width,
        ProfilePicture::Banner => 0.0,
    };
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let across = ((x as f32 + 0.5) / SHARP - frame.center_x()).abs();
            let down = ((y as f32 + 0.5) / SHARP - frame.center_y()).abs();
            // How far out of the frame it is, less than 0 within.
            let (dx, dy) = (across - half.width + radius, down - half.height + radius);
            let out = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - radius;
            let dark = (out * SHARP + 0.5).clamp(0.0, 1.0);
            // The line lies just within, two units wide.
            let line = ((out + 2.0) * SHARP + 0.5).clamp(0.0, 1.0) * (1.0 - dark);
            let white = (line * 255.0) as u8;
            pixels.extend([white, white, white, (line * 255.0).max(dark * SHADE) as u8]);
        }
    }
    Handle::from_rgba(width, height, pixels)
}

/// `picture`'s own pixels, then half as wide and tall each time while the
/// longer side has more than 512, by their widths.
fn levels(picture: &Arc<Picture>) -> Vec<(u32, Handle)> {
    let mut levels = vec![(picture.width, crate::pictures::shared(picture))];
    let (mut width, mut height) = (picture.width, picture.height);
    let mut last: Option<bytes::Bytes> = None;
    while width.max(height) > 512 && width.min(height) >= 2 {
        let half = bytes::Bytes::from(halved(width, last.as_deref().unwrap_or(&picture.rgba)));
        (width, height) = (width / 2, height / 2);
        levels.push((width, Handle::from_rgba(width, height, half.clone())));
        last = Some(half);
    }
    levels
}

/// The four-byte `pixels`, `width` a row, each two by two of them as one.
fn halved(width: u32, pixels: &[u8]) -> Vec<u8> {
    let row = width as usize * 4;
    let mut half = Vec::with_capacity(pixels.len() / 4);
    for rows in pixels.chunks_exact(row * 2) {
        let (upper, lower) = rows.split_at(row);
        for (upper, lower) in upper.chunks_exact(8).zip(lower.chunks_exact(8)) {
            for at in 0..4 {
                let sum = [upper[at], upper[at + 4], lower[at], lower[at + 4]]
                    .into_iter()
                    .map(u16::from)
                    .sum::<u16>();
                half.push(((sum + 2) / 4) as u8);
            }
        }
    }
    half
}

/// The most pixels a side for a picture of `size` to have as many as a
/// square of `side`: a panorama's height is what fills the frame.
fn longest((width, height): (u32, u32), side: u32) -> u32 {
    let (width, height) = (width.max(1) as f32, height.max(1) as f32);
    (side as f32 * (width.max(height) / width.min(height)).sqrt()) as u32
}

/// `picture` made smaller. Its colours count by how solid they are: the
/// black a clear pixel often is would leave a dark rim round what shows.
fn smaller(mut picture: image::RgbaImage, width: u32, height: u32) -> image::RgbaImage {
    for pixel in picture.pixels_mut() {
        let alpha = u32::from(pixel[3]);
        for channel in &mut pixel.0[..3] {
            *channel = ((u32::from(*channel) * alpha + 127) / 255) as u8;
        }
    }
    let filter = image::imageops::FilterType::Lanczos3;
    let mut small = image::imageops::resize(&picture, width, height, filter);
    for pixel in small.pixels_mut() {
        let alpha = u32::from(pixel[3]);
        for channel in &mut pixel.0[..3] {
            let straight = (u32::from(*channel) * 255 + alpha / 2).checked_div(alpha);
            *channel = straight.unwrap_or(0).min(255) as u8;
        }
    }
    small
}

/// Whether the picture in `data` goes moving, where it `moves` if it can.
fn goes_moving(data: &[u8], moves: bool) -> bool {
    image::guess_format(data).is_ok_and(|format| {
        (moves || format == image::ImageFormat::Gif) && backcord_core::moving_crop::moves(data)
    })
}

/// How wide and tall the picture in `data` is, as its file has it.
fn dimensions(data: &[u8]) -> Option<(u32, u32)> {
    image::ImageReader::new(std::io::Cursor::new(data))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .ok()
}

/// Reads the picture at `path` for the framing, in the background, and makes
/// all that's drawn of it there: sharp enough to be zoomed in `zoom` times.
fn load(path: PathBuf, kind: ProfilePicture, moves: bool, zoom: f32, round: u32) -> Task<Event> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || {
                let data = std::fs::read(path).ok()?;
                let size = dimensions(&data)?;
                let moving = goes_moving(&data, moves);
                let side = if moving {
                    MOVING_SOURCE
                } else if zoom > ZOOM {
                    UNLOCKED_SOURCE
                } else {
                    PREVIEW_SOURCE
                };
                let most = longest(size, side);
                let mut picture = backcord_core::chat::decode_picture(&data, most, most)?;
                if !moving {
                    picture.animation = None;
                }
                Some(Box::new(Ready::new(kind, Arc::new(picture))))
            })
            .await
            .ok()
            .flatten()
        },
        move |ready| Event::Loaded(round, ready),
    )
}

/// The part of a `width` by `height` picture kept at `aspect` (width over
/// height), `zoom` times in from the largest that fits, about `center`
/// (shares of the width and height), moved to stay within it: its left,
/// top, width and height.
pub fn crop_rect(
    (width, height): (u32, u32),
    aspect: f32,
    zoom: f32,
    center: (f32, f32),
) -> (u32, u32, u32, u32) {
    let (w, h) = (width as f32, height as f32);
    let (mut cut_w, mut cut_h) = if w / h > aspect {
        (h * aspect, h)
    } else {
        (w, w / aspect)
    };
    let zoom = zoom.max(1.0);
    cut_w = (cut_w / zoom).max(1.0);
    cut_h = (cut_h / zoom).max(1.0);
    let left = (center.0 * w - cut_w / 2.0).clamp(0.0, w - cut_w);
    let top = (center.1 * h - cut_h / 2.0).clamp(0.0, h - cut_h);
    let (cut_w, cut_h) = (cut_w.round() as u32, cut_h.round() as u32);
    let left = (left.round() as u32).min(width.saturating_sub(cut_w));
    let top = (top.round() as u32).min(height.saturating_sub(cut_h));
    (left, top, cut_w.max(1), cut_h.max(1))
}

/// Cuts the whole picture at `path` as framed and writes it in the temporary
/// folder, at most [`AVATAR_OUT`] or [`BANNER_OUT`] wide: as a GIF with all
/// its frames where it goes moving, else as a PNG in the colours it was
/// framed in, with alpha only where some of it is see-through.
fn cut(
    path: &Path,
    kind: ProfilePicture,
    zoom: f32,
    center: (f32, f32),
    moves: bool,
) -> Option<Made> {
    let (aspect, most, name) = match kind {
        ProfilePicture::Avatar => (1.0, AVATAR_OUT, "avatar"),
        ProfilePicture::Banner => (BANNER, BANNER_OUT, "banner"),
    };
    let data = std::fs::read(path).ok()?;
    if goes_moving(&data, moves) {
        let size = dimensions(&data)?;
        let most = match kind {
            ProfilePicture::Avatar => most,
            ProfilePicture::Banner => MOVING_BANNER_OUT,
        };
        let limit = backcord_core::backcord_discord::profile::PICTURE_LIMIT as usize;
        let part = crop_rect(size, aspect, zoom, center);
        let gif = backcord_core::moving_crop::cut(&data, part, most, limit)?;
        let made = Made::new(backcord_core::chat::cut_file(name, "gif"));
        std::fs::write(&made, gif).ok()?;
        return Some(made);
    }
    // Upright and in the screen's colours, as it was framed: the PNG doesn't
    // say how the photo was turned, nor whose colours it has.
    let picture = backcord_core::still::whole(&data).ok()?;
    drop(data);
    let (x, y, width, height) = crop_rect(picture.dimensions(), aspect, zoom, center);
    let kept = image::imageops::crop_imm(&picture, x, y, width, height).to_image();
    drop(picture);
    let tall = ((most as f32 / aspect).round() as u32).max(1);
    let kept: image::DynamicImage = if kept.pixels().any(|pixel| pixel[3] != 255) {
        if width > most {
            smaller(kept, most, tall).into()
        } else {
            kept.into()
        }
    } else {
        let photo = image::DynamicImage::from(kept).into_rgb8();
        if width > most {
            let filter = image::imageops::FilterType::Lanczos3;
            image::imageops::resize(&photo, most, tall, filter).into()
        } else {
            photo.into()
        }
    };
    let made = Made::new(backcord_core::chat::cut_file(name, "png"));
    kept.save_with_format(&made, image::ImageFormat::Png).ok()?;
    Some(made)
}

/// What's done in the framing; it closes as the picture goes on, or when
/// cancelled.
pub fn update(slot: &mut Option<Crop>, event: Event, cx: &mut Cx<'_>) -> Task<Event> {
    let Some(crop) = slot.as_mut() else {
        return Task::none();
    };
    match event {
        Event::Loaded(round, _) | Event::Saved(round, _) | Event::Chosen(round, _)
            if round != crop.round => {}
        // What's being cut is what was framed as Apply was pressed.
        Event::Zoom(_) | Event::Scroll(_) | Event::Drag(_) | Event::Nudge(_) | Event::Reset
            if crop.saving => {}
        Event::Loaded(_, Some(ready)) => {
            let Ready {
                source,
                levels,
                shade,
            } = *ready;
            crop.levels = levels;
            crop.shade = Some(shade);
            crop.source = Some(source);
            crop.failed = false;
            crop.settle();
        }
        Event::Loaded(_, None) => crop.failed = true,
        Event::Zoom(zoom) => crop.zoom_to(zoom),
        Event::Scroll(lines) => crop.zoom_to(crop.zoom * 1.1_f32.powf(lines)),
        Event::Press => crop.held = crop.center,
        // The picture follows the pointer.
        Event::Drag(by) => crop.move_by(crop.held, by),
        Event::Nudge(by) => crop.move_by(crop.center, by),
        Event::Reset => {
            crop.center = (0.5, 0.5);
            crop.zoom_to(1.0);
        }
        Event::Another => {
            let title = match crop.kind {
                ProfilePicture::Avatar => tr("Change Avatar"),
                ProfilePicture::Banner => tr("Change Banner"),
            };
            let round = crop.round;
            return Task::perform(
                async move {
                    crate::file_dialog::new()
                        .set_title(title)
                        .add_filter(tr("Pictures"), &["png", "jpg", "jpeg", "gif", "webp"])
                        .pick_file()
                        .await
                        .map(|file| file.path().to_owned())
                },
                move |path| Event::Chosen(round, path),
            );
        }
        Event::Chosen(_, Some(path)) => {
            crop.path.clone_from(&path);
            crop.zoom = 1.0;
            crop.center = (0.5, 0.5);
            crop.source = None;
            crop.levels.clear();
            // The last picture's failure isn't this one's, nor its cut.
            crop.failed = false;
            crop.saving = false;
            crop.round = next_round();
            return load(path, crop.kind, crop.moves, crop.most, crop.round);
        }
        Event::Chosen(_, None) => {}
        Event::Original => {
            let (kind, path) = (crop.kind, crop.path.clone());
            *slot = None;
            cx.dispatch(backcord_core::application::Action::PickProfilePicture { kind, path });
        }
        Event::Done if crop.source.is_some() && !crop.saving => {
            crop.saving = true;
            crop.failed = false;
            if crop.remember {
                let framing = Framing {
                    path: crop.path.to_string_lossy().into_owned(),
                    zoom: crop.zoom,
                    center: crop.center,
                };
                let kept = &mut cx.layout.prefs.image_framings;
                kept.insert(crop.target.clone(), framing);
                let kept = kept.clone();
                cx.keep("image_framings", kept);
            }
            let (path, kind, zoom, center) = (crop.path.clone(), crop.kind, crop.zoom, crop.center);
            let (round, moves) = (crop.round, crop.moves);
            return Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || cut(&path, kind, zoom, center, moves))
                        .await
                        .ok()
                        .flatten()
                        .map(Arc::new)
                },
                move |made| Event::Saved(round, made),
            );
        }
        Event::Done => {}
        Event::Saved(_, Some(made)) => {
            let (kind, path) = (crop.kind, made.take());
            *slot = None;
            cx.dispatch(backcord_core::application::Action::PickProfilePicture { kind, path });
        }
        Event::Saved(_, None) => {
            crop.saving = false;
            crop.failed = true;
        }
        Event::Cancel => *slot = None,
    }
    Task::none()
}

/// The picture under the frame: both drawn within the stage, however far
/// the picture reaches out of it. A drag goes on past its edges until the
/// button or the finger lifts; with the keys on no control the arrows move
/// the picture, and Enter applies.
struct Stage<'a> {
    picture: Element<'a, Event>,
    shade: Handle,
    /// How large it is, as a share of [`STAGE`].
    scale: f32,
}

/// What holds the picture, and what isn't said yet: once a frame, however
/// many moves come before it, as each has the view built.
#[derive(Default)]
struct Held {
    /// Where it was pressed, by which finger when not by the mouse.
    from: Option<Point>,
    finger: Option<touch::Finger>,
    to: Point,
    said: Point,
    /// The lines the wheel has turned.
    wheel: f32,
}

impl Stage<'_> {
    fn sides(&self) -> Size {
        Size::new(STAGE.width * self.scale, STAGE.height * self.scale)
    }

    /// Says how far the drag has gone, if that's further than was said.
    fn say(&self, held: &mut Held, shell: &mut Shell<'_, Event>) {
        if let Some(from) = held.from
            && held.to != held.said
        {
            held.said = held.to;
            shell.publish(Event::Drag((held.to - from) * (1.0 / self.scale)));
        }
    }
}

/// What a key pressed over the framing says: a button with the keys has
/// Enter to itself, and the zoom the arrows.
fn key(named: Named, repeat: bool, on: Option<Role>) -> Option<Event> {
    let arrow = |x: f32, y: f32| {
        (on != Some(Role::Slider)).then_some(Event::Nudge(Vector::new(x * NUDGE, y * NUDGE)))
    };
    match named {
        Named::ArrowLeft => arrow(-1.0, 0.0),
        Named::ArrowRight => arrow(1.0, 0.0),
        Named::ArrowUp => arrow(0.0, -1.0),
        Named::ArrowDown => arrow(0.0, 1.0),
        Named::Enter if !repeat && matches!(on, None | Some(Role::Slider)) => Some(Event::Done),
        _ => None,
    }
}

impl Widget<Event, Theme, Renderer> for Stage<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Held>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Held::default())
    }

    fn size(&self) -> Size<Length> {
        let Size { width, height } = self.sides();
        Size::new(Length::Fixed(width), Length::Fixed(height))
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.picture)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.picture));
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        _limits: &layout::Limits,
    ) -> layout::Node {
        let sides = self.sides();
        let limits = layout::Limits::new(Size::ZERO, sides);
        let picture = self
            .picture
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, &limits);
        layout::Node::with_children(sides, vec![picture])
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &iced::Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Event>,
        viewport: &Rectangle,
    ) {
        if let Some(picture) = layout.children().next() {
            self.picture.as_widget_mut().update(
                &mut tree.children[0],
                event,
                picture,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
        }
        let held = tree.state.downcast_mut::<Held>();
        let bounds = layout.bounds();
        match event {
            iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
            | iced::Event::Touch(touch::Event::FingerPressed { .. }) => {
                if held.from.is_none()
                    && let Some(at) = cursor.position_over(bounds)
                {
                    held.finger = match event {
                        iced::Event::Touch(touch::Event::FingerPressed { id, .. }) => Some(*id),
                        _ => None,
                    };
                    (held.from, held.to, held.said) = (Some(at), at, at);
                    crate::widgets::near::follows();
                    shell.publish(Event::Press);
                    shell.capture_event();
                    shell.request_redraw();
                }
            }
            iced::Event::Mouse(mouse::Event::CursorMoved { .. })
            | iced::Event::Touch(touch::Event::FingerMoved { .. }) => {
                let finger = match event {
                    iced::Event::Touch(touch::Event::FingerMoved { id, .. }) => Some(*id),
                    _ => None,
                };
                // Past what holds it the pointer floats: it's followed there
                // too.
                if held.from.is_some()
                    && held.finger == finger
                    && let Some(at) = cursor.land().position()
                {
                    held.to = at;
                    shell.capture_event();
                    shell.request_redraw();
                }
            }
            iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | iced::Event::Window(window::Event::Unfocused) => {
                self.say(held, shell);
                held.from = None;
            }
            iced::Event::Touch(
                touch::Event::FingerLifted { id, .. } | touch::Event::FingerLost { id, .. },
            ) if held.finger == Some(*id) => {
                self.say(held, shell);
                held.from = None;
            }
            iced::Event::Mouse(mouse::Event::WheelScrolled { delta }) if cursor.is_over(bounds) => {
                // A drag goes by where the picture was as it began.
                if held.from.is_none() {
                    held.wheel += match delta {
                        ScrollDelta::Lines { y, .. } => *y,
                        ScrollDelta::Pixels { y, .. } => *y / 40.0,
                    };
                    shell.request_redraw();
                }
                shell.capture_event();
            }
            iced::Event::Window(window::Event::RedrawRequested(_)) => {
                self.say(held, shell);
                let lines = std::mem::take(&mut held.wheel);
                if lines != 0.0 {
                    shell.publish(Event::Scroll(lines));
                }
            }
            iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(named),
                modifiers,
                repeat,
                ..
            }) if modifiers.is_empty() && !shell.is_event_captured() => {
                // In a drag the picture is the pointer's.
                if held.from.is_none()
                    && let Some(message) = key(*named, *repeat, press::held())
                {
                    shell.publish(message);
                    shell.capture_event();
                }
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &Renderer,
    ) -> mouse::Interaction {
        if tree.state.downcast_ref::<Held>().from.is_some() {
            mouse::Interaction::Grabbing
        } else if cursor.is_over(layout.bounds()) {
            mouse::Interaction::Grab
        } else {
            mouse::Interaction::default()
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        use iced::advanced::Renderer as _;
        let bounds = layout.bounds();
        let Some(seen) = bounds.intersection(viewport) else {
            return;
        };
        if let Some(picture) = layout.children().next() {
            renderer.with_layer(seen, |renderer| {
                self.picture.as_widget().draw(
                    &tree.children[0],
                    renderer,
                    theme,
                    style,
                    picture,
                    cursor,
                    &seen,
                );
            });
        }
        renderer.with_layer(seen, |renderer| {
            draw_picture(renderer, &self.shade, bounds, [0.0; 4], 1.0);
        });
    }
}

/// How large the stage is in a window of `room`, as a share of [`STAGE`]:
/// whole where the dialog fits round it.
fn stage_scale(room: Size) -> f32 {
    let across = (room.width - AROUND.width) / STAGE.width;
    let down = (room.height - AROUND.height) / STAGE.height;
    across.min(down).clamp(LEAST_SCALE, 1.0)
}

/// The framing's window: the picture under the frame, to drag; the zoom
/// and Reset; Another Picture, Use Original and Apply.
pub fn view<'a>(ctx: crate::ctx::Ctx<'a>, crop: &'a Crop) -> Element<'a, Event> {
    let theme = ctx.look.theme;
    let ground = theme.sunken;
    let room = ctx.look.window;
    let scale = stage_scale(room);
    let sides = Size::new(STAGE.width * scale, STAGE.height * scale);
    let picture: Element<'a, Event> = match crop.source.as_ref().zip(crop.shade.as_ref()) {
        Some((source, shade)) => {
            let at = crop.placed((source.width, source.height)) * scale;
            let still = crop.level(at.width * ctx.scale);
            let picture: Element<'a, Event> = if ctx.plays && source.animation.is_some() {
                let players = &ctx.pictures.players;
                let moving = players.zoomed(source, sides, at);
                moving.still(still).forever().into()
            } else {
                let still = still.unwrap_or_else(|| crate::pictures::shared(source));
                Pic::new(still, sides).at(at).into()
            };
            Element::new(Stage {
                picture,
                shade: shade.clone(),
                scale,
            })
        }
        None => text(if crop.failed {
            tr("BACKCORD couldn't read that picture.")
        } else {
            tr("Loading…")
        })
        .color(theme.muted)
        .into(),
    };
    let framed = container(picture)
        .center_x(sides.width)
        .center_y(sides.height)
        .style(move |_| crate::style::rounded(ground, 0.0));
    // The arrows zoom by a tenth.
    let (less, more) = zoom_steps(crop.zoom, crop.most);
    let zoom_keys = press(
        format!("{}, {:.1}×", tr("Zoom"), crop.zoom),
        Role::Slider,
        theme.text,
        None,
    )
    .choices(less.map(Event::Zoom), more.map(Event::Zoom))
    .round(4.0, 2.0);
    let zoom = row![
        text(tr("Zoom")).size(14).color(theme.secondary),
        zoom_keys.wrap(slider(1.0..=crop.most, crop.zoom, Event::Zoom).step(0.01_f32)),
        // As wide for 12.0× as for 1.0×: the slider stays put under a drag.
        text(format!("{:.1}×", crop.zoom))
            .size(14)
            .color(theme.muted)
            .width(40),
        controls::action(
            theme,
            tr("Reset"),
            controls::Kind::Ghost,
            (crop.zoom > 1.0 || crop.center != (0.5, 0.5)).then_some(Event::Reset)
        ),
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    let ghost = |label: &'static str, event: Event| -> Element<'a, Event> {
        controls::action(theme, label, controls::Kind::Ghost, Some(event)).into()
    };
    let another = ghost(tr("Another Picture"), Event::Another);
    let original = ghost(tr("Use Original"), Event::Original);
    let apply: Element<'a, Event> = controls::action(
        theme,
        if crop.saving {
            tr("Saving…")
        } else {
            tr("Apply")
        },
        controls::Kind::Primary,
        (crop.source.is_some() && !crop.saving).then_some(Event::Done),
    )
    .into();
    let buttons: Element<'a, Event> = if room.width - AROUND.width < BUTTONS {
        crate::dialog::buttons([another, original, apply])
    } else {
        row![
            another,
            original,
            iced::widget::Space::new().width(Length::Fill),
            apply
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    };
    let title = match crop.kind {
        ProfilePicture::Avatar => tr("Edit Avatar"),
        ProfilePicture::Banner => tr("Edit Banner"),
    };
    let mut body: Vec<Element<'a, Event>> = vec![
        ctx.look.dialog_head(title, Event::Cancel),
        container(framed)
            .width(Length::Fill)
            .align_x(Alignment::Center)
            .into(),
        zoom.into(),
        text(tr(
            "Drag the picture or use the arrow keys to move it; the wheel or the slider zooms.",
        ))
        .size(13)
        .color(theme.muted)
        .into(),
    ];
    if crop.failed && crop.source.is_some() {
        let words = tr("BACKCORD couldn't make the picture.");
        body.push(crate::form::error(theme, words).into());
    }
    body.push(buttons);
    ctx.look.framed(body, BANNER_WIDTH + 40.0, Event::Cancel)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The framing alone in a window, 40 px in from its corner.
    fn stage(scale: f32) -> iced_test::Simulator<'static, Event> {
        let sides = Size::new(STAGE.width * scale, STAGE.height * scale);
        let shade = shade(ProfilePicture::Avatar);
        let stage: Element<'static, Event> = Element::new(Stage {
            picture: Pic::new(shade.clone(), sides).into(),
            shade,
            scale,
        });
        iced_test::Simulator::with_size(
            iced::Settings::default(),
            Size::new(1000.0, 800.0),
            container(stage).padding(40),
        )
    }

    fn redraw() -> iced::Event {
        iced::Event::Window(window::Event::RedrawRequested(std::time::Instant::now()))
    }

    /// A drag goes on with the pointer out of the framing, says where it
    /// is once a frame, and ends as the button lifts out there.
    #[test]
    fn a_drag_goes_on_past_the_stage_until_the_button_lifts() {
        let left = mouse::Button::Left;
        let mut ui = stage(0.5);
        let mut go = |to: Point, events: &[iced::Event]| {
            ui.point_at(to);
            let moved = iced::Event::Mouse(mouse::Event::CursorMoved { position: to });
            let _ = ui.simulate(std::iter::once(moved).chain(events.iter().cloned()));
        };
        let press = iced::Event::Mouse(mouse::Event::ButtonPressed(left));
        let lift = iced::Event::Mouse(mouse::Event::ButtonReleased(left));
        go(Point::new(100.0, 100.0), &[press]);
        go(Point::new(300.0, 100.0), &[]);
        go(Point::new(700.0, 90.0), &[redraw(), redraw()]);
        go(Point::new(800.0, 100.0), &[lift]);
        go(Point::new(100.0, 100.0), &[redraw()]);
        let said: Vec<Event> = ui.into_messages().collect();
        // By twice as much, as the stage is half as large.
        assert!(
            matches!(
                said[..],
                [
                    Event::Press,
                    Event::Drag(Vector {
                        x: 1200.0,
                        y: -20.0
                    }),
                    Event::Drag(Vector { x: 1400.0, y: 0.0 }),
                ]
            ),
            "{said:?}"
        );
    }

    /// With no control in the way, Enter applies and the arrows move it.
    #[test]
    fn the_keys_move_the_picture_and_apply() {
        let mut ui = stage(1.0);
        ui.tap_key(keyboard::Key::Named(Named::ArrowLeft));
        ui.tap_key(keyboard::Key::Named(Named::Enter));
        let said: Vec<Event> = ui.into_messages().collect();
        assert!(
            matches!(said[..], [Event::Nudge(by), Event::Done] if by.x < 0.0 && by.y == 0.0),
            "{said:?}"
        );
        assert!(key(Named::Enter, true, None).is_none(), "held down");
        assert!(key(Named::Enter, false, Some(Role::Button)).is_none());
        assert!(key(Named::ArrowUp, false, Some(Role::Slider)).is_none());
        assert!(key(Named::Enter, false, Some(Role::Slider)).is_some());
    }

    /// A cut nobody took leaves no file; one taken is the core's to remove.
    #[test]
    fn a_cut_nobody_took_goes_with_its_file() {
        for taken in [false, true] {
            let name = if taken { "test-taken" } else { "test-left" };
            let path = backcord_core::chat::cut_file(name, "png");
            std::fs::write(&path, b"cut").unwrap();
            let made = Arc::new(Made::new(path.clone()));
            let message = Event::Saved(0, Some(made.clone()));
            if taken {
                assert_eq!(made.take(), path);
            }
            drop(made);
            assert!(path.exists(), "still on its way");
            drop(message);
            assert_eq!(path.exists(), taken);
            let _ = std::fs::remove_file(path);
        }
    }

    /// A panorama has the pixels to fill the frame with its height.
    #[test]
    fn a_long_picture_is_framed_as_sharp_as_a_square_one() {
        assert_eq!(longest((4000, 4000), 1024), 1024);
        assert_eq!(longest((5000, 500), 1024), 3238);
        assert_eq!(longest((500, 5000), 1024), 3238);
        let (_, height) = backcord_core::chat::fit(5000, 500, 3238, 3238);
        assert!(height as f32 > AVATAR_SIDE, "{height}");
    }

    #[test]
    fn half_a_picture_has_each_four_pixels_mean() {
        let grey = |shade: u8| [shade, shade, shade, 255];
        // Three by three: the last column and row go.
        let pixels = [10, 20, 99, 30, 40, 99, 99, 99, 99].map(grey).concat();
        assert_eq!(halved(3, &pixels), grey(25));
        let (mut crop, _) = Crop::open(
            ProfilePicture::Avatar,
            String::new(),
            "/a.png".into(),
            None,
            ZOOM,
            true,
            false,
        );
        let handle = || Handle::from_rgba(1, 1, vec![0; 4]);
        crop.levels = vec![(1024, handle()), (512, handle()), (256, handle())];
        for (width, level) in [(200.0, 2), (280.0, 1), (900.0, 0), (5000.0, 0)] {
            let picked = crop.level(width).expect("a level");
            assert_eq!(picked.id(), crop.levels[level].1.id(), "{width}");
        }
    }

    /// A picture that shows many colours and has more than one half to make.
    fn many_coloured(width: u32, height: u32) -> Arc<Picture> {
        let rgba: Vec<u8> = (0..width * height)
            .flat_map(|at| [at as u8, (at / 7) as u8, (at / 640) as u8, 255])
            .collect();
        Arc::new(Picture {
            width,
            height,
            rgba: backcord_core::chat::Pixels::new(width, height, rgba),
            ..Default::default()
        })
    }

    /// A picture comes read with its halves, each made of the one before, and
    /// the dark around the frame.
    #[test]
    fn a_picture_read_brings_all_thats_drawn_of_it() {
        let pixels = |handle: &Handle| match handle {
            Handle::Rgba { pixels, .. } => pixels.to_vec(),
            _ => panic!("pixels"),
        };
        for kind in [ProfilePicture::Avatar, ProfilePicture::Banner] {
            let ready = Ready::new(kind, many_coloured(1200, 700));
            let widths: Vec<u32> = ready.levels.iter().map(|level| level.0).collect();
            assert_eq!(widths, [1200, 600, 300]);
            assert_eq!(pixels(&ready.levels[0].1), ready.source.rgba.to_vec());
            for pair in ready.levels.windows(2) {
                assert_eq!(pixels(&pair[1].1), halved(pair[0].0, &pixels(&pair[0].1)));
            }
            assert_eq!(pixels(&ready.shade), pixels(&shade(kind)));
        }
    }

    /// What the window's thread did as a picture came, and does no more.
    #[test]
    #[ignore = "measures what a picture to crop costs; run it by name with --ignored --nocapture"]
    fn crop_cost() {
        let picture = many_coloured(UNLOCKED_SOURCE, UNLOCKED_SOURCE);
        for _ in 0..3 {
            let started = std::time::Instant::now();
            let halves = levels(&picture);
            let halved = started.elapsed();
            let started = std::time::Instant::now();
            let dark = shade(ProfilePicture::Avatar);
            println!(
                "off the window's thread now: the halves {halved:?}, the dark {:?}",
                started.elapsed()
            );
            drop((halves, dark));
        }
    }

    /// Solid white beside clear black, made smaller, stays white to its
    /// edge.
    #[test]
    fn a_see_through_picture_gets_no_dark_rim() {
        let picture = image::RgbaImage::from_fn(90, 30, |x, _| {
            image::Rgba(if x < 44 { [255; 4] } else { [0; 4] })
        });
        let small = smaller(picture, 30, 10);
        assert!(small.pixels().any(|pixel| (1..255).contains(&pixel[3])));
        for pixel in small.pixels().filter(|pixel| pixel[3] > 8) {
            assert!(pixel[0] > 230, "{pixel:?}");
        }
    }

    /// A PNG of 16 bits a channel, or with alpha it doesn't use, goes on as
    /// a photo: as it was, a banner could be over the 10 MB Discord takes.
    #[test]
    fn a_solid_picture_is_cut_without_alpha() {
        let dir = std::env::temp_dir().join(format!("backcord-crop-deep-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("deep.png");
        let deep = image::ImageBuffer::from_pixel(60, 40, image::Rgba([u16::MAX; 4]));
        image::DynamicImage::ImageRgba16(deep)
            .save(&source)
            .unwrap();
        let made = cut(&source, ProfilePicture::Avatar, 1.0, (0.5, 0.5), true).expect("cut");
        assert_eq!(image::open(&made).unwrap().color(), image::ColorType::Rgb8);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_stage_shrinks_only_where_the_dialog_has_no_room() {
        assert_eq!(stage_scale(Size::new(1000.0, 568.0)), 1.0);
        assert!(stage_scale(Size::new(800.0, 440.0)) < 0.6);
        for room in [Size::new(320.0, 700.0), Size::new(500.0, 700.0)] {
            assert!(STAGE.width * stage_scale(room) <= room.width - AROUND.width + 0.1);
        }
    }

    #[test]
    fn the_arrows_zoom_by_a_tenth_up_to_the_ends() {
        assert_eq!(zoom_steps(1.0, 4.0), (None, Some(1.1)));
        assert_eq!(zoom_steps(1.05, 4.0).0, Some(1.0));
        assert_eq!(zoom_steps(3.95, 4.0).1, Some(4.0));
        assert_eq!(zoom_steps(4.0, 4.0).1, None);
    }

    #[test]
    fn the_part_kept_has_the_shape_and_stays_in_the_picture() {
        // A wide picture, square: its height, in the middle.
        assert_eq!(
            crop_rect((400, 200), 1.0, 1.0, (0.5, 0.5)),
            (100, 0, 200, 200)
        );
        // Zoomed twice, half as big, about the middle asked.
        assert_eq!(
            crop_rect((400, 200), 1.0, 2.0, (0.5, 0.5)),
            (150, 50, 100, 100)
        );
        // Moved past the edge: held at it.
        assert_eq!(
            crop_rect((400, 200), 1.0, 2.0, (0.0, 1.0)),
            (0, 100, 100, 100)
        );
        // A banner's shape from a square picture: its width.
        let (_, top, width, height) = crop_rect((680, 680), BANNER, 1.0, (0.5, 0.5));
        assert_eq!((width, height), (680, 240));
        assert_eq!(top, 220);
        // Far in, still a pixel at least.
        let (_, _, width, height) = crop_rect((10, 10), 1.0, 100.0, (0.5, 0.5));
        assert_eq!((width, height), (1, 1));
    }

    /// The picture covers the frame wherever it's dragged, and what's under
    /// the frame is what's cut.
    #[test]
    fn whats_under_the_frame_is_whats_cut() {
        for kind in [ProfilePicture::Avatar, ProfilePicture::Banner] {
            let (mut crop, _) = Crop::open(
                kind,
                String::new(),
                "/a.png".into(),
                None,
                ZOOM,
                true,
                false,
            );
            let frame = frame(kind);
            for size in [(400, 200), (200, 400), (640, 640)] {
                for (zoom, center) in [(1.0, (0.5, 0.5)), (2.0, (0.0, 1.0)), (3.0, (0.6, 0.4))] {
                    (crop.zoom, crop.center) = (zoom, center);
                    let at = crop.placed(size);
                    assert!(at.x <= frame.x + 0.01 && at.y <= frame.y + 0.01);
                    assert!(at.x + at.width >= frame.x + frame.width - 0.01);
                    assert!(at.y + at.height >= frame.y + frame.height - 0.01);
                    let (left, top, width, _) = crop_rect(size, crop.aspect(), zoom, center);
                    let scale = at.width / size.0 as f32;
                    assert!(((frame.x - at.x) / scale - left as f32).abs() <= 1.0);
                    assert!(((frame.y - at.y) / scale - top as f32).abs() <= 1.0);
                    assert!((frame.width / scale - width as f32).abs() <= 1.0);
                }
            }
        }
    }

    #[test]
    fn a_cut_gif_still_moves() {
        let dir = std::env::temp_dir().join(format!("backcord-crop-gif-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("moving.gif");
        let gif = include_bytes!("../../../testing/fixtures/gifs/hello.gif");
        std::fs::write(&source, gif).unwrap();
        let whole = backcord_core::chat::decode_picture(gif, 4096, 4096).unwrap();
        for (kind, aspect) in [
            (ProfilePicture::Avatar, 1.0),
            (ProfilePicture::Banner, BANNER),
        ] {
            // Without Nitro too: the core says what a GIF takes.
            let made = cut(&source, kind, 1.5, (0.4, 0.5), false).expect("cut");
            assert!(backcord_core::chat::is_cut(made.as_ref()));
            let data = std::fs::read(&made).unwrap();
            let picture = backcord_core::chat::decode_picture(&data, 4096, 4096).unwrap();
            let shape = picture.width as f32 / picture.height as f32;
            assert!((shape - aspect).abs() < 0.1, "{shape}");
            let delays = |picture: &Picture| picture.animation.as_ref().unwrap().delays.len();
            assert_eq!(delays(&picture), delays(&whole));
            let _ = std::fs::remove_file(made);
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn framings_are_remembered_by_kind_and_profile() {
        assert_eq!(target(ProfilePicture::Avatar, None), "avatar");
        assert_eq!(target(ProfilePicture::Banner, Some("10")), "banner:10");
    }

    #[test]
    fn a_framing_reopens_only_on_its_own_picture() {
        let kept = Framing {
            path: "/a.png".into(),
            zoom: 50.0,
            center: (0.2, 0.3),
        };
        let (same, _) = Crop::open(
            ProfilePicture::Avatar,
            "avatar".into(),
            "/a.png".into(),
            Some(&kept),
            ZOOM,
            true,
            true,
        );
        assert_eq!(
            (same.zoom, same.center),
            (ZOOM, (0.2, 0.3)),
            "within the zoom allowed"
        );
        let (other, _) = Crop::open(
            ProfilePicture::Avatar,
            "avatar".into(),
            "/b.png".into(),
            Some(&kept),
            UNLOCKED_ZOOM,
            true,
            true,
        );
        assert_eq!((other.zoom, other.center), (1.0, (0.5, 0.5)));
    }

    /// A photo the phone wrote on its side, under a name of another kind.
    #[test]
    fn a_phone_photo_is_cut_upright() {
        let sideways = image::RgbImage::from_fn(64, 32, |x, _| {
            image::Rgb(if x < 32 { [250, 10, 10] } else { [10, 10, 250] })
        });
        let mut photo = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut photo, 100)
            .encode_image(&sideways)
            .unwrap();
        // EXIF that only says to turn it a quarter clockwise.
        let mut exif = vec![0xFF, 0xE1, 0, 34];
        exif.extend(b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01");
        exif.extend([0, 6, 0, 0, 0, 0, 0, 0]);
        photo.splice(2..2, exif);
        let dir = std::env::temp_dir().join(format!("backcord-crop-photo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("photo.webp");
        std::fs::write(&source, photo).unwrap();
        let made = cut(&source, ProfilePicture::Banner, 1.0, (0.5, 0.5), true).expect("cut");
        let picture = image::open(&made).unwrap();
        assert!(!picture.color().has_alpha(), "a photo stays one");
        let picture = picture.into_rgb8();
        assert_eq!(picture.width(), 32, "as wide as it stands");
        let top = picture.get_pixel(16, 0);
        let bottom = picture.get_pixel(16, picture.height() - 1);
        assert!(top[0] > 200 && top[2] < 60, "{top:?}");
        assert!(bottom[2] > 200 && bottom[0] < 60, "{bottom:?}");
        let _ = std::fs::remove_file(made);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_cut_picture_has_the_shape_asked() {
        let dir = std::env::temp_dir().join(format!("backcord-crop-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("wide.png");
        image::RgbaImage::new(300, 100).save(&source).unwrap();
        let made = cut(&source, ProfilePicture::Avatar, 2.0, (0.5, 0.5), true).expect("cut");
        let picture = image::open(&made).unwrap();
        assert_eq!((picture.width(), picture.height()), (50, 50));
        let _ = std::fs::remove_file(made);
        let _ = std::fs::remove_dir_all(dir);
    }
}
