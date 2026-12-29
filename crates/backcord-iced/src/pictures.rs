//! Pictures in the UI's own buffers, and the pictures the client makes.
//!
//! The core decodes every picture into the format of the renderer chosen as
//! BACKCORD starts (`renderer::choose`): on the CPU tiny-skia's premultiplied
//! BGRA ([`install`]), which the patched
//! renderer copies onto the frame as it is (patch 1 in
//! `vendor/iced_tiny_skia`), on the GPU the straight RGBA iced_wgpu
//! uploads. So the one buffer the core keeps is the one the renderer reads,
//! and an image `Handle` wraps it without a copy ([`shared`]). A picture
//! drawn at another size than it came at is fitted once per size and let go
//! of with the core's picture ([`Converted`]). Moving pictures play through
//! [`Player`], their frames decoded a few ahead on threads they share
//! ([`decoding`]), on the window's one redraw clock (`animated::Animated`).

use std::{
    cell::RefCell,
    collections::HashMap,
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use backcord_core::chat::{Picture, Presence};
use iced::{
    Color, Element, Point, Rectangle, Size,
    advanced::{graphics::text::font_system, image::Handle},
    widget::{container, stack, text},
};

use crate::{
    animated::{Animated, Players},
    app::{App, Message},
    looks,
    paint::{self, fitted},
    style::{faded, hex, rounded},
    widgets::{Pic, blend::Blend},
};

/// A picture's pixels as tiny-skia draws them, premultiplied BGRA.
struct NativePixels(Vec<u8>);

impl backcord_core::chat::PixelBuffer for NativePixels {
    fn bytes(&self) -> &[u8] {
        &self.0
    }
}

/// Has the core decode pictures into the renderer's format, once the
/// renderer is chosen. The GPU keeps the core's own straight RGBA, which is
/// what iced_wgpu uploads.
pub fn install() {
    if crate::renderer::gpu() {
        iced_wgpu::set_packed(packing::still_size, packing::still_pixels);
        return;
    }
    backcord_core::chat::set_pixel_buffers(|width, height, mut pixels| {
        debug_assert_eq!(pixels.len(), width as usize * height as usize * 4);
        paint::to_native(&mut pixels);
        Box::new(NativePixels(pixels))
    });
}

/// The order of a picture's bytes: tiny-skia's where [`install`] made its
/// buffer, else the core's own RGBA (the GPU's, and the tests').
pub fn byte_order(picture: &Picture) -> backcord_core::dominant_colour::Order {
    if picture.rgba.buffer::<NativePixels>().is_some() {
        return backcord_core::dominant_colour::Order::Bgra;
    }
    backcord_core::dominant_colour::Order::Rgba
}

/// A picture's pixels as straight RGBA, as files and the desktop take them:
/// the core's own, or turned back from the ones [`install`] had made.
pub fn straight_pixels(picture: &Picture) -> std::borrow::Cow<'_, [u8]> {
    match picture.rgba.buffer::<NativePixels>() {
        Some(NativePixels(native)) => straight(native).into(),
        None => (&*picture.rgba).into(),
    }
}

/// Premultiplied BGRA as straight RGBA.
fn straight(native: &[u8]) -> Vec<u8> {
    let mut pixels = native.to_vec();
    for pixel in pixels.chunks_exact_mut(4) {
        let [b, g, r, a] = [pixel[0], pixel[1], pixel[2], pixel[3]];
        let whole = |c: u8| match a {
            0 | 255 => c,
            a => ((u16::from(c) * 255 + u16::from(a) / 2) / u16::from(a)).min(255) as u8,
        };
        pixel.copy_from_slice(&[whole(r), whole(g), whole(b), a]);
    }
    pixels
}

/// The order of the bytes of a frame [`Player`] made ([`paint::to_native`]).
pub fn frame_order() -> backcord_core::dominant_colour::Order {
    if crate::renderer::gpu() {
        backcord_core::dominant_colour::Order::Rgba
    } else {
        backcord_core::dominant_colour::Order::Bgra
    }
}

/// A pixel's own colour, its bytes in `order`.
pub fn colour_of(pixel: &[u8], order: backcord_core::dominant_colour::Order) -> Option<[u8; 3]> {
    let pixel = match order {
        backcord_core::dominant_colour::Order::Rgba => pixel.to_vec(),
        backcord_core::dominant_colour::Order::Bgra => straight(pixel),
    };
    pixel.first_chunk().copied()
}

/// A picture's pixels as a byte slice that keeps the picture alive.
struct PictureBytes(Arc<Picture>);

impl AsRef<[u8]> for PictureBytes {
    fn as_ref(&self) -> &[u8] {
        &self.0.rgba
    }
}

/// A handle on a picture's own pixels, shared with the core.
pub fn shared(picture: &Arc<Picture>) -> Handle {
    Handle::from_rgba(
        picture.width,
        picture.height,
        bytes::Bytes::from_owner(PictureBytes(picture.clone())),
    )
}

pub use crate::canvas::handle;

/// Images the client holds for the core's pictures, by the picture they
/// show: one each, let go of once the core lets go of the picture, so the
/// core's picture budget stays the budget.
pub struct Converted<T> {
    held: HashMap<usize, (Weak<Picture>, T)>,
}

impl<T> Converted<T> {
    pub fn is_empty(&self) -> bool {
        self.held.is_empty()
    }
}

impl<T> Default for Converted<T> {
    fn default() -> Self {
        Self {
            held: HashMap::new(),
        }
    }
}

impl<T: Clone> Converted<T> {
    /// The image of `picture`, made with `convert` the first time.
    pub fn get(&mut self, picture: &Arc<Picture>, convert: impl FnOnce(&Arc<Picture>) -> T) -> T {
        let key = Arc::as_ptr(picture) as usize;
        if let Some((_, image)) = self.held.get(&key) {
            return image.clone();
        }
        let image = convert(picture);
        self.held
            .insert(key, (Arc::downgrade(picture), image.clone()));
        image
    }

    /// The image of `picture`, if it was made.
    pub fn held(&self, picture: &Arc<Picture>) -> Option<T> {
        let key = Arc::as_ptr(picture) as usize;
        self.held.get(&key).map(|(_, image)| image.clone())
    }

    /// Drops images whose picture nobody holds but `self_owners` images:
    /// an image over the picture's own bytes ([`shared`]) is one owner.
    pub fn prune(&mut self, self_owners: usize) {
        self.held
            .retain(|_, (picture, _)| picture.strong_count() > self_owners);
    }
}

/// An avatar halo's pixels across, reach in pixels, level and one colour.
type HaloKey = (u32, u32, u8, Option<u32>);

/// Every picture the window keeps to draw, besides the core's own: the
/// images over the core's pixels, the copies made at other sizes, the
/// marks drawn once, and the moving pictures playing. One place lets go of
/// them all ([`Pictures::forget`]), and one guard keeps a view's
/// let-go of what it no longer shows ([`Pictures::view`]).
pub struct Pictures {
    /// Previews, and avatars that come at the size they're drawn at,
    /// sharing the core's pixels.
    pub previews: RefCell<Converted<Handle>>,
    /// Copies of other pictures, at each size they're drawn at (width,
    /// height, cut to cover).
    pub scaled: RefCell<HashMap<(u32, u32, bool), Converted<Handle>>>,
    /// Presence dots, by what they are and their ring's colour.
    pub marks: RefCell<HashMap<Mark, Handle>>,
    /// The roundness the marks were drawn at: they go when it changes.
    pub marks_round: std::cell::Cell<u32>,
    /// Emoji for the menu's quick reactions and the reactions' tooltips.
    pub emoji: RefCell<HashMap<(&'static str, u32), Option<Handle>>>,
    /// Moving pictures playing: those the last view didn't show go after
    /// it.
    pub players: Players,
    /// Copies of pictures at the sizes messages show them at.
    pub fitter: RefCell<Fitter>,
    /// The colour each avatar gives a call's tile without a camera
    /// ([`crate::ctx::Ctx::avatar_ground`]), worked out once and kept while the
    /// picture is: a colour each, not a copy.
    pub grounds: RefCell<Converted<Option<u32>>>,
    /// Avatar neon's halos round avatars ([`crate::avatar_neon`]), by the
    /// avatar's pixels across, the halo's reach in pixels, its level and
    /// its one colour (none: the avatar's own), worked out once each.
    pub halos: RefCell<HashMap<HaloKey, Converted<Option<Handle>>>>,
    /// The scale (the display's and the zoom) the copies in `scaled` and
    /// `halos` were made at: another drops them all, so a zoom step or a
    /// move to another display doesn't keep each size's copies besides.
    made_at: std::cell::Cell<f32>,
    /// The pixels the view being built may still copy to other sizes
    /// itself ([`VIEW_FIT_PIXELS`]); none between views.
    copying: std::cell::Cell<Option<u64>>,
}

impl Pictures {
    pub fn new(fitter: Fitter) -> Self {
        Self {
            previews: Default::default(),
            scaled: Default::default(),
            marks: Default::default(),
            marks_round: std::cell::Cell::new(100),
            emoji: Default::default(),
            players: Players::default(),
            fitter: RefCell::new(fitter),
            grounds: Default::default(),
            halos: Default::default(),
            made_at: std::cell::Cell::new(0.0),
            copying: std::cell::Cell::new(None),
        }
    }

    /// Copies are about to be made at `scale`: those made at another go.
    pub fn at_scale(&self, scale: f32) {
        if self.made_at.replace(scale) != scale {
            self.scaled.borrow_mut().clear();
            self.halos.borrow_mut().clear();
            self.emoji.borrow_mut().clear();
        }
    }

    /// A view is being built until the guard drops: what it shows is noted
    /// afresh, and then the moving pictures' decoders and the copies it
    /// didn't show go, whatever the view returned.
    pub fn view(&self) -> Viewing<'_> {
        self.players.begin();
        self.fitter.borrow_mut().begin();
        self.copying.set(Some(VIEW_FIT_PIXELS));
        Viewing(self)
    }

    /// `picture` playing in the view being built, drawn at `at` within a
    /// layout of `size`.
    pub fn animated(
        &self,
        picture: &Arc<Picture>,
        size: Size,
        at: Rectangle,
        cover: bool,
    ) -> Animated<'_> {
        self.players.animated(picture, size, at, cover)
    }

    /// After the core's state changed: images of pictures it let go of go
    /// too, and the sizes none of them is kept at any more; a new scale
    /// drops every size ([`Self::at_scale`]).
    pub fn prune(&self) {
        self.previews.borrow_mut().prune(1);
        self.grounds.borrow_mut().prune(0);
        self.scaled.borrow_mut().retain(|_, converted| {
            converted.prune(0);
            !converted.is_empty()
        });
        self.halos.borrow_mut().retain(|_, converted| {
            converted.prune(0);
            !converted.is_empty()
        });
    }

    /// The window went: every picture made for it goes.
    pub fn forget(&self) {
        *self.previews.borrow_mut() = Default::default();
        *self.grounds.borrow_mut() = Default::default();
        self.scaled.borrow_mut().clear();
        self.halos.borrow_mut().clear();
        self.marks.borrow_mut().clear();
        self.emoji.borrow_mut().clear();
        self.players.clear();
        self.fitter.borrow_mut().forget();
    }

    /// What they take, for DevTools' memory table. The previews aren't here:
    /// their pixels are the core's.
    pub fn held(&self) -> Vec<backcord_core::held::Row> {
        use backcord_core::held::Row;
        let row = |name: &'static str, (bytes, count): (usize, usize)| {
            Row::new("Window's pictures", name, bytes as u64, count)
        };
        let sizes = |sizes: Vec<usize>| (sizes.iter().sum::<usize>(), sizes.len());
        let scaled = self.scaled.borrow();
        let copies = scaled
            .values()
            .flat_map(|copies| copies.held.values())
            .map(|(_, copy)| crate::canvas::pixels(copy))
            .collect();
        let halos = self.halos.borrow();
        let halos = halos
            .values()
            .flat_map(|halos| halos.held.values())
            .filter_map(|(_, halo)| halo.as_ref())
            .map(crate::canvas::pixels)
            .collect();
        let (marks, emoji) = (self.marks.borrow(), self.emoji.borrow());
        let small = marks
            .values()
            .chain(emoji.values().flatten())
            .map(crate::canvas::pixels)
            .collect();
        let fitter = self.fitter.borrow();
        let fitted = fitter
            .done
            .values()
            .map(|(_, copy)| crate::canvas::pixels(copy))
            .collect();
        let [playing, resting] = self.players.held();
        vec![
            row("Copies at the sizes shown", sizes(copies)),
            row("Copies in messages", sizes(fitted)),
            row("Neon halos", sizes(halos)),
            row("Marks and small emoji", sizes(small)),
            row("Frames of moving pictures", playing),
            row("Frames of those off screen", resting),
        ]
    }

    /// Whether nothing is kept: no image, copy, mark or player.
    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.previews.borrow().is_empty()
            && self.scaled.borrow().is_empty()
            && self.marks.borrow().is_empty()
            && self.emoji.borrow().is_empty()
            && self.players.is_empty()
            && self.fitter.borrow().is_empty()
            && self.grounds.borrow().is_empty()
            && self.halos.borrow().is_empty()
    }
}

/// A view being built ([`Pictures::view`]).
pub struct Viewing<'a>(&'a Pictures);

impl Drop for Viewing<'_> {
    fn drop(&mut self) {
        let pictures = self.0;
        pictures.copying.set(None);
        pictures.fitter.borrow_mut().end();
        pictures.players.end();
    }
}

pub(crate) mod budget;
mod decoding;
pub(crate) mod packing;
mod tape;
use decoding::{Decoding, Ready};
pub(crate) use decoding::{
    later as decode_later, spent as decode_spent, threads as decode_threads,
};

/// Plays a moving picture at its own delays, each frame in the renderer's
/// byte order and fitted to the size it's drawn at. The frames are decoded a
/// few ahead by the threads every player shares ([`decoding`]), so a redraw
/// never waits on decoding one or on reading its file. A small whole pass is
/// kept as it's drawn, and played again without decoding ([`Reel`]); a
/// larger one that loops, by those threads, as what changes from frame to
/// frame ([`tape`]); of any other, the frame showing and those few alone.
pub struct Player {
    picture: Arc<Picture>,
    frames: Frames,
    /// The size its frames come at.
    size: (u32, u32),
    index: usize,
    /// When the next frame falls due by the picture's own pace.
    due: Instant,
    /// When a frame that wasn't ready as it fell due is asked for again.
    retry: Option<Instant>,
    /// It showed a frame: its pace counts from there.
    begun: bool,
    played: u32,
    /// A pass that gave no frame (its file gone, or one that doesn't
    /// decode): it plays no more, rather than asking for a frame at once,
    /// again, for ever.
    spent: bool,
    /// It loops whatever count of plays the picture names: a profile's
    /// effect and decoration, which Discord's client loops.
    forever: bool,
    /// The least time between the frames it shows ([`Self::thrifty`]):
    /// frames due sooner are skipped, the pace kept. Zero shows each.
    gap: Duration,
    /// Its frames kept as they're drawn, to play again without decoding.
    reel: Reel,
    /// Whether its frames are cut to cover their size, else stretched.
    cover: bool,
    /// It shows one frame in this many ([`Self::show_every`]), and one in
    /// how many it was last asked to: fewer left out than a kept pass has
    /// take that pass again.
    every: usize,
    asked: usize,
    /// The frames its first pass leaves behind: another player of the
    /// picture showed them ([`Self::resumed`]).
    skip: usize,
}

/// A whole pass of a moving picture's frames as drawn, each with its delay
/// in milliseconds: played again, and again, without decoding or fitting
/// a frame.
pub type ReelFrames = Arc<[(Handle, u32)]>;

/// What a player keeps of its frames.
enum Reel {
    /// Nothing: each pass decodes them again.
    Off,
    /// The first pass's, as they come.
    Recording(Vec<(Handle, u32)>, Room),
    /// A whole pass, which it plays from; no room of its own for one that
    /// was given to play from.
    Done(ReelFrames, Option<Room>),
}

/// The most bytes of frames one thrifty player keeps as its reel; a picture
/// with more decodes each pass, as before.
pub const REEL_BYTES: usize = 6 * 1024 * 1024;
/// The same for any other player: an emoji's, a decoration's or a small
/// sticker's whole pass, which would decode for as long as it shows.
const SMALL_REEL_BYTES: usize = 1024 * 1024;
/// The bytes all players' reels take together before a thrifty one keeps
/// none: a Shop's page of previews.
const THRIFTY_ROOM: usize = 48 * 1024 * 1024;
/// The same for any other player.
const SMALL_ROOM: usize = 16 * 1024 * 1024;
/// The longest a frame shows for others left out, in milliseconds: one
/// picture slower than that shows every frame.
const SLOWEST: u64 = 200;

/// The bytes reels of players take now.
static REELED: AtomicUsize = AtomicUsize::new(0);

/// A reel's part of the room for them all, given back as it drops.
struct Room(usize);

impl Room {
    /// Room for `bytes`, if all then take no more than `most`.
    fn take(bytes: usize, most: usize) -> Option<Self> {
        let before = REELED.fetch_add(bytes, Ordering::Relaxed);
        let room = Self(bytes);
        (before.saturating_add(bytes) <= most).then_some(room)
    }

    /// Gives back all but `bytes`.
    fn shrink(&mut self, bytes: usize) {
        REELED.fetch_sub(self.0.saturating_sub(bytes), Ordering::Relaxed);
        self.0 = self.0.min(bytes);
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        REELED.fetch_sub(self.0, Ordering::Relaxed);
    }
}

/// What one frame's step of a player gave.
enum Step {
    Frame(Handle, u32),
    NotReady,
    Finished,
}

/// How long a frame not ready yet is waited for before asking again; the
/// one showing stays meanwhile.
const NOT_READY: Duration = Duration::from_millis(8);
/// The least a frame shows, whatever its file says: a hundred a second.
/// What browsers show for longer, the core gives its longer time already.
const LEAST_DELAY: u32 = 10;
/// A player later than this wasn't behind but out of sight, or its window
/// held up: it goes on from the frame it was at rather than catching up.
const AWAY: Duration = Duration::from_millis(250);

/// Where a player's frames come from.
enum Frames {
    /// Nowhere yet: decoding starts with the first frame asked for.
    Waiting {
        cover: bool,
    },
    Ahead(Decoding),
    /// None: it plays from its reel, or has finished.
    Reeled,
}

/// A frame as drawn: in the renderer's byte order, fitted to `to`.
fn drawn(mut rgba: Vec<u8>, from: (u32, u32), to: (u32, u32), cover: bool) -> Vec<u8> {
    paint::to_native(&mut rgba);
    if from == to {
        rgba
    } else {
        paint::fitted(&rgba, from, to, cover)
    }
}

impl Player {
    /// None for a still picture.
    #[cfg(test)]
    pub fn new(picture: &Arc<Picture>) -> Option<Self> {
        Self::drawn(picture, (picture.width, picture.height), false)
    }

    /// Playing `picture` drawn at `to`, fitted as `cover` says; none for a
    /// still picture.
    pub fn drawn(picture: &Arc<Picture>, to: (u32, u32), cover: bool) -> Option<Self> {
        picture.animation.as_ref()?;
        let mut player = Self {
            picture: picture.clone(),
            frames: Frames::Waiting { cover },
            size: to,
            index: 0,
            due: Instant::now(),
            retry: None,
            begun: false,
            played: 0,
            spent: false,
            forever: false,
            gap: Duration::ZERO,
            reel: Reel::Off,
            cover,
            every: 1,
            asked: 1,
            skip: 0,
        };
        player.record(SMALL_REEL_BYTES, SMALL_ROOM);
        Some(player)
    }

    /// Keeps its first pass, when a whole one takes no more than `most`
    /// and all reels then no more than `room`.
    fn record(&mut self, most: usize, room: usize) {
        if !matches!(self.reel, Reel::Off) || !matches!(self.frames, Frames::Waiting { .. }) {
            return;
        }
        // Its first pass isn't whole.
        if self.skip > 0 {
            return;
        }
        let frames = self
            .picture
            .animation
            .as_ref()
            .map_or(0, |animation| animation.delays.len());
        let frame = self.size.0 as usize * self.size.1 as usize * 4;
        let frames = frames.div_ceil(self.every);
        let bytes = frame.saturating_mul(frames);
        if bytes <= most
            && let Some(room) = Room::take(bytes, room)
        {
            self.reel = Reel::Recording(Vec::with_capacity(frames), room);
        }
    }

    /// Goes on from `place`, where another player of the picture was
    /// ([`Self::place`]), rather than from its first frame.
    pub fn resumed(mut self, (index, played): (usize, u32)) -> Self {
        if index > 0 && matches!(self.frames, Frames::Waiting { .. }) {
            self.reel = Reel::Off;
            self.index = index;
            self.skip = index;
            self.played = played;
        }
        self
    }

    /// The frame that comes next, by its place in the picture, and the
    /// passes it played: none for one that showed nothing yet, or finished.
    pub fn place(&self) -> Option<(usize, u32)> {
        self.due().filter(|_| self.begun)?;
        let index = match self.reel {
            Reel::Done(..) => self.index.saturating_mul(self.every),
            _ => self.index,
        };
        let frames = self.picture.animation.as_ref()?.delays.len();
        Some((if index < frames { index } else { 0 }, self.played))
    }

    /// The bytes it holds, its picture's among them.
    pub fn bytes(&self) -> usize {
        let frame = self.size.0 as usize * self.size.1 as usize * 4;
        let reel = match &self.reel {
            Reel::Off => 0,
            Reel::Recording(frames, _) => frames.len() * frame,
            Reel::Done(reel, _) => reel.len() * frame,
        };
        let ahead = match &self.frames {
            Frames::Ahead(decoding) => decoding.bytes(),
            Frames::Waiting { .. } | Frames::Reeled => 0,
        };
        self.picture.rgba.len() + reel + ahead
    }

    /// The bytes of the frames it keeps and has ready, without its
    /// picture's.
    pub fn frame_bytes(&self) -> usize {
        self.bytes().saturating_sub(self.picture.rgba.len())
    }

    /// Playing `picture` from a reel of its frames already drawn at `to`:
    /// nothing is decoded.
    #[cfg(test)]
    pub fn reeled(picture: &Arc<Picture>, to: (u32, u32), reel: ReelFrames) -> Option<Self> {
        picture.animation.as_ref()?;
        (!reel.is_empty()).then(|| Self {
            picture: picture.clone(),
            frames: Frames::Reeled,
            size: to,
            index: 0,
            due: Instant::now(),
            retry: None,
            begun: false,
            played: 0,
            spent: false,
            forever: false,
            gap: Duration::ZERO,
            reel: Reel::Done(reel, None),
            cover: false,
            every: 1,
            asked: 1,
            skip: 0,
        })
    }

    /// Whether it's one of the small pictures the budget slows first
    /// ([`budget`]).
    pub fn small(&self) -> bool {
        self.size.0.max(self.size.1) <= budget::SMALL
    }

    /// Shows one frame in `every`, for as long as those left out would have:
    /// it moves in fewer steps, as fast as before. It never comes to hold
    /// still for it: a slow picture leaves out fewer, or none. One that
    /// plays thriftily has its own pace.
    pub fn show_every(&mut self, every: usize) {
        if !self.gap.is_zero() {
            return;
        }
        let every = every.clamp(1, self.most_left_out());
        self.asked = every;
        if every == self.every {
            return;
        }
        if matches!(self.frames, Frames::Waiting { .. }) {
            self.every = every;
            self.reel = Reel::Off;
            self.record(SMALL_REEL_BYTES, SMALL_ROOM);
            return;
        }
        match &mut self.reel {
            // Its pass is taken again, whole, as it next ends
            // ([`Self::fuller`]).
            Reel::Done(..) if every < self.every => {}
            Reel::Done(reel, room) => {
                let step = every.div_ceil(self.every);
                if reel.len().div_ceil(step) < 2 {
                    return;
                }
                let fewer: ReelFrames = reel
                    .chunks(step)
                    .map(|frames| {
                        let delay: u32 = frames.iter().map(|(_, delay)| *delay).sum();
                        (frames[0].0.clone(), delay)
                    })
                    .collect();
                if let Some(room) = room {
                    let frame = self.size.0 as usize * self.size.1 as usize * 4;
                    room.shrink(frame * fewer.len());
                }
                self.index = self.index.div_ceil(step);
                *reel = fewer;
                self.every *= step;
            }
            // The room it took holds no more frames than it began with.
            Reel::Recording(..) if every < self.every => {}
            Reel::Recording(..) | Reel::Off => {
                if let Frames::Ahead(decoding) = &self.frames {
                    decoding.show_every(every);
                }
                self.every = every;
            }
        }
    }

    /// One frame in how many it may show at the least: so that none shows
    /// for longer than [`SLOWEST`], and two of them are left to move.
    fn most_left_out(&self) -> usize {
        let Some(animation) = self.picture.animation.as_ref() else {
            return 1;
        };
        let frames = animation.delays.len();
        let pass: u64 = animation
            .delays
            .iter()
            .map(|delay| u64::from((*delay).max(LEAST_DELAY)))
            .sum();
        let delay = (pass / frames.max(1) as u64).max(1);
        ((SLOWEST / delay) as usize).min(frames / 2).max(1)
    }

    /// Its kept pass ended, and left out at least twice the frames it's now
    /// asked to: it decodes the next one, with more of them, where there's
    /// room to keep it. Whether it does.
    fn fuller(&mut self) -> bool {
        if self.asked * 2 > self.every {
            return false;
        }
        let kept = std::mem::replace(&mut self.reel, Reel::Off);
        let every = std::mem::replace(&mut self.every, self.asked);
        self.frames = Frames::Waiting { cover: self.cover };
        self.record(SMALL_REEL_BYTES, SMALL_ROOM);
        if matches!(self.reel, Reel::Off) {
            self.reel = kept;
            self.every = every;
            self.frames = Frames::Reeled;
            return false;
        }
        true
    }

    /// Shows a frame at most every `gap`, skipping those due sooner so it
    /// keeps its pace, and keeps its first pass's frames, when they come
    /// to at most [`REEL_BYTES`], to play every later pass from without
    /// decoding: for the Shop, whose previews loop.
    pub fn thrifty(mut self, gap: Duration) -> Self {
        self.gap = gap;
        self.record(REEL_BYTES, THRIFTY_ROOM);
        self
    }

    /// Its whole pass of frames, once it has played one through.
    #[cfg(test)]
    pub fn reel(&self) -> Option<ReelFrames> {
        match &self.reel {
            Reel::Done(reel, _) => Some(reel.clone()),
            _ => None,
        }
    }

    /// A pass ended: whether it plays another, counting it.
    fn again(&mut self) -> bool {
        self.played += 1;
        let plays = self
            .picture
            .animation
            .as_ref()
            .map_or(1, |animation| animation.plays);
        self.forever || plays == 0 || self.played < plays
    }

    /// The next frame, from the reel or decoded, with its delay.
    fn step(&mut self) -> Step {
        if let Reel::Done(reel, _) = &self.reel {
            let reel = reel.clone();
            let ended = self.index >= reel.len();
            if ended {
                if !self.again() {
                    return Step::Finished;
                }
                self.index = 0;
            }
            if !(ended && self.fuller()) {
                let (frame, delay) = reel[self.index].clone();
                self.index += 1;
                return Step::Frame(frame, delay);
            }
        }
        let mut pull = self.pull();
        if matches!(pull, Ready::Ended) {
            // A pass whose every frame was kept is the reel from now on:
            // the decoder goes.
            if let Reel::Recording(frames, room) = std::mem::replace(&mut self.reel, Reel::Off)
                && !frames.is_empty()
            {
                self.reel = Reel::Done(Arc::from(frames), Some(room));
                self.frames = Frames::Reeled;
                self.index = usize::MAX;
                return self.step();
            }
            if !self.again() {
                self.frames = Frames::Reeled;
                return Step::Finished;
            }
            if let Frames::Ahead(decoding) = &self.frames {
                decoding.again();
            }
            self.index = 0;
            pull = self.pull();
        }
        let (rgba, stands) = match pull {
            Ready::Frame(rgba, stands) => (rgba, stands),
            Ready::NotYet => return Step::NotReady,
            Ready::Ended | Ready::Broken => {
                self.spent = true;
                self.frames = Frames::Reeled;
                return Step::Finished;
            }
        };
        // For as long as the frames left out after it would have shown too.
        let delays = self
            .picture
            .animation
            .as_ref()
            .map_or(&[][..], |animation| animation.delays.as_slice());
        let delay: u32 = (self.index..self.index + stands)
            .map(|at| delays.get(at).copied().unwrap_or(100).max(LEAST_DELAY))
            .sum();
        self.index += stands;
        let frame = Handle::from_rgba(self.size.0, self.size.1, rgba);
        if let Reel::Recording(frames, _) = &mut self.reel {
            frames.push((frame.clone(), delay));
        }
        Step::Frame(frame, delay)
    }

    /// Whether the next frame is there to be shown, rather than still being
    /// decoded.
    pub fn ready(&self) -> bool {
        match &self.frames {
            Frames::Ahead(decoding) => decoding.ready(),
            Frames::Reeled => true,
            Frames::Waiting { .. } => false,
        }
    }

    /// The frame to show, if one is due by `now`: with a gap, the last of
    /// those due within it, so it shows no more often and keeps its pace. A
    /// redraw that came late skips the frames whose time passed meanwhile,
    /// those ready, as a video does, rather than play slower than the file.
    pub fn next_frame(&mut self, now: Instant) -> Option<Handle> {
        if now < self.due()? {
            return None;
        }
        // Its pace counts from when the frame was due, even if it wasn't
        // ready then; from now for the first, and after a time away.
        let from = if self.begun && now.saturating_duration_since(self.due) <= AWAY {
            self.due
        } else {
            now
        };
        let mut shown = None;
        let mut waited = Duration::ZERO;
        loop {
            match self.step() {
                Step::Frame(frame, delay) => {
                    shown = Some(frame);
                    waited += Duration::from_millis(u64::from(delay));
                    if waited >= self.gap && from + waited >= now {
                        break;
                    }
                }
                Step::NotReady if shown.is_none() => {
                    crate::perf::NOT_READY.fetch_add(1, Ordering::Relaxed);
                    self.retry = Some(now + NOT_READY);
                    return None;
                }
                Step::NotReady | Step::Finished => break,
            }
        }
        self.retry = None;
        let shown = shown?;
        self.begun = true;
        // From now where decoding can't keep up.
        self.due = (from + waited).max(now);
        Some(shown)
    }

    /// Loops whatever count of plays the picture names.
    pub fn forever(mut self) -> Self {
        self.forever = true;
        self
    }

    /// When the next frame is due; none once a picture that plays a set
    /// number of times has finished.
    pub fn due(&self) -> Option<Instant> {
        let animation = self.picture.animation.as_ref()?;
        (!self.spent && (self.forever || animation.plays == 0 || self.played < animation.plays))
            .then_some(self.retry.unwrap_or(self.due))
    }

    /// The size its frames come at.
    #[cfg(test)]
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Starts decoding, if it hasn't; whether it can.
    fn start(&mut self) -> bool {
        if let Frames::Waiting { cover } = self.frames {
            let once = self
                .picture
                .animation
                .as_ref()
                .is_some_and(|animation| animation.plays == 1);
            // A pass to keep, or the only one, is all it decodes.
            let loops = !matches!(self.reel, Reel::Recording(..)) && (self.forever || !once);
            match Decoding::start(
                &self.picture,
                self.size,
                cover,
                loops,
                self.every,
                self.skip,
            ) {
                Some(decoding) => {
                    self.frames = Frames::Ahead(decoding);
                }
                None => return false,
            }
        }
        true
    }

    fn pull(&mut self) -> Ready {
        if !self.start() {
            return Ready::Broken;
        }
        match &self.frames {
            Frames::Ahead(decoding) => decoding.take(),
            Frames::Waiting { .. } | Frames::Reeled => Ready::Broken,
        }
    }

    /// The next frame, as drawn, if it's due by `now`.
    #[cfg(test)]
    pub fn next(&mut self, now: Instant) -> Option<Vec<u8>> {
        match self.next_frame(now)? {
            Handle::Rgba { pixels, .. } => Some(pixels.to_vec()),
            _ => None,
        }
    }

    /// Waits until its frames ahead are ready, so what a test asks for next
    /// doesn't depend on how fast they decode.
    #[cfg(test)]
    pub fn settle(&mut self) {
        if let Frames::Waiting { .. } = self.frames {
            assert!(self.start(), "a thread");
        }
        let started = Instant::now();
        while let Frames::Ahead(decoding) = &self.frames
            && !decoding.settled()
        {
            assert!(started.elapsed() < Duration::from_secs(10), "it decodes");
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

/// Small pictures the client draws for marks: presence dots, in the
/// theme's colours. Icons are [`crate::icons::Icons`]'.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mark {
    /// A presence dot on a ring of the ground colour.
    Dot(Presence, u32),
}

pub use crate::icons::Icon;

/// Whether moving pictures play, everywhere they show: the one rule for
/// them all (`when_animated::everywhere`). While they don't, each shows its
/// first frame and nothing asks for frames.
pub fn plays(app: &App) -> bool {
    let prefs = &app.layout.prefs;
    crate::when_animated::everywhere(
        prefs.animate,
        prefs.reduce_motion == Some(true),
        app.shell.minimized,
        app.shell.focused,
    )
}

/// Themes' Neon icons and text at its default strength.
pub const NEON_ICONS: u8 = 60;

/// How strong the neon glow of the account card's and the call bar's
/// icons and text is, 0 while Themes' Neon icons and text is off.
pub fn neon(prefs: &crate::layout::Prefs) -> u8 {
    if prefs.neon_icons_on() {
        prefs.neon_icons_level().min(100)
    } else {
        0
    }
}

/// The one colour Neon icons and text glows in, when one is chosen: the
/// colour picked, or the theme's accent; none for each icon's own.
pub fn neon_tint(prefs: &crate::layout::Prefs, theme: &crate::theme::Theme) -> Option<u32> {
    prefs.neon_icons_mono.unwrap_or(false).then(|| {
        prefs
            .neon_icons_colour
            .unwrap_or(crate::theme::rgb(theme.accent))
    })
}

/// `look` in Neon icons and text's glow, its strength and its colour.
pub fn neon_on<'a>(
    look: crate::look::Look<'a>,
    prefs: &crate::layout::Prefs,
) -> crate::look::Look<'a> {
    look.neon(neon(prefs))
        .neon_tint(neon_tint(prefs, look.theme))
}

/// `ctx` with its icons in their neon glow, as the account's card and the
/// call bar draw them.
pub fn lit(ctx: crate::ctx::Ctx<'_>) -> crate::ctx::Ctx<'_> {
    crate::ctx::Ctx {
        look: neon_on(ctx.look, &ctx.layout.prefs),
        ..ctx
    }
}

/// The window's look with its icons in Neon icons and text's glow, as the
/// call's view draws its bar, its tiles' buttons and its full screen
/// button.
pub fn neon_look(app: &App) -> crate::look::Look<'_> {
    neon_on(app.look(), &app.layout.prefs)
}

/// Whether the flaming buttons' fire moves: in a loop for as long as the
/// window shows, in front or not, unless Animate is Never, or Only
/// focused or Game Mode holds a window that isn't in front.
pub fn flames_move(app: &App) -> bool {
    app.window_shows()
        && !game_mode(app)
        && match app.layout.prefs.animate {
            crate::layout::Animate::Never => false,
            crate::layout::Animate::Focused => app.shell.focused,
            crate::layout::Animate::Always | crate::layout::Animate::Pointed => true,
        }
}

/// Whether Game Mode holds BACKCORD back, as Phoenix's does: it's on (as
/// it is unless turned off), this account shows a game it plays, which
/// BACKCORD found running or a game's Rich Presence set, and the window
/// isn't in front. Moving pictures then show fewer frames ([`budget`]) and
/// what redraws on a timer does a few times a second (`widgets::paced`).
pub fn game_mode(app: &App) -> bool {
    app.layout.prefs.game_mode.unwrap_or(true)
        && !app.shell.focused
        && app.client.state().discord_playing.is_some()
}

/// Whether Battery mode spares the battery: it's on, as it isn't unless
/// turned on, and the desktop said this computer runs on its battery or
/// saves it. What only decorates then moves at fewer frames a second
/// (`widgets::spared`, [`budget::small`]), and never stops.
pub fn battery_mode(app: &App) -> bool {
    app.layout.prefs.battery_mode == Some(true) && app.shell.on_battery
}

/// What [`App::face`] draws.
pub struct Face<'a> {
    pub url: Option<&'a str>,
    pub name: &'a str,
    /// What picks the tint without a picture, when not the name: a group
    /// DM's by its room id.
    pub key: Option<&'a str>,
    pub size: f32,
    pub opacity: f32,
    pub decoration: Option<&'a str>,
    /// Whether its moving avatar and decoration play while pictures do, as
    /// they do unless something holds this one alone still.
    pub play: bool,
    /// The presence dot, the ring's colour, and where the dot goes.
    pub dot: Option<(Presence, u32, Point)>,
    /// It may have a dot, if none now: one that comes or goes fades.
    pub dotted: bool,
    /// Round whatever the roundness of avatars says.
    pub round: bool,
    /// The speaking ring, top and foot colours, and when it's lit: over the
    /// picture's edge and under its decoration, as Discord's.
    pub ring: Option<((iced::Color, iced::Color), backcord_iced_kit::tile::Lamp)>,
    /// The picture itself, for one with no address yet: just picked in the
    /// profile editor, and not saved.
    pub picked: Option<Arc<Picture>>,
}

impl<'a> Face<'a> {
    /// A face of `size` from its picture's address, or else `name`'s
    /// initial on its tint: fully drawn, with no decoration or dot.
    pub fn new(url: Option<&'a str>, name: &'a str, size: f32) -> Self {
        Self {
            url,
            name,
            key: None,
            size,
            opacity: 1.0,
            decoration: None,
            play: true,
            dot: None,
            dotted: false,
            round: false,
            ring: None,
            picked: None,
        }
    }

    /// The speaking ring, over the picture's edge, under the decoration.
    pub fn ring(
        self,
        ring: Option<((iced::Color, iced::Color), backcord_iced_kit::tile::Lamp)>,
    ) -> Self {
        Self { ring, ..self }
    }

    /// Kept round whatever the roundness of avatars says.
    #[must_use]
    pub fn round(mut self) -> Self {
        self.round = true;
        self
    }

    pub fn key(self, key: Option<&'a str>) -> Self {
        Self { key, ..self }
    }

    pub fn opacity(self, opacity: f32) -> Self {
        Self { opacity, ..self }
    }

    pub fn decoration(self, decoration: Option<&'a str>, play: bool) -> Self {
        Self {
            decoration,
            play,
            ..self
        }
    }

    pub fn dot(self, dot: Option<(Presence, u32, Point)>) -> Self {
        Self {
            dot,
            dotted: true,
            ..self
        }
    }
}

/// A tint, as 0xRRGGBB, for an avatar without a picture: mid tones that
/// keep a white initial legible, the same key always the same one.
pub fn tint(key: &str) -> u32 {
    const TINTS: [u32; 8] = [
        0xc2554d, 0xb86e22, 0x3a9357, 0x2b8a98, 0x4a74c9, 0x7a5fc9, 0xb34f8c, 0x646b7a,
    ];
    let hash = key
        .to_lowercase()
        .bytes()
        .fold(0x811c_9dc5_u32, |hash, byte| {
            (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
        });
    // FNV-1a mixes its high bits far better than its low ones.
    TINTS[(hash >> 20) as usize % TINTS.len()]
}

/// The first letter, in capitals, which an avatar without a picture shows.
pub fn initials(name: &str) -> String {
    name.chars()
        .next()
        .map_or_else(|| "?".into(), |first| first.to_uppercase().collect())
}

/// The most pixels a picture has that the view copies to another size
/// itself: an avatar or emoji as Discord's CDN sends it, 256 across or
/// less. Larger ones go to the [`Fitter`].
pub(crate) const INLINE_FIT_PIXELS: u64 = 256 * 256;

/// The pixels of pictures one view copies to other sizes itself, a small
/// part of a frame's time: a screenful of avatars that come at once, or are
/// drawn at a new zoom, would hold up a frame. The others are drawn from
/// their own pixels until the fitter's thread has their copies.
pub(crate) const VIEW_FIT_PIXELS: u64 = 32 * 1024;

/// A copy of a core picture at another size: the picture, the size, and
/// whether it's cut to cover the size (else stretched to it).
pub type FitKey = (usize, u32, u32, bool);

/// A copy for the fitter's thread to make, while it's wanted.
type FitJob = (FitKey, Arc<Picture>, Arc<AtomicBool>);

/// A copy the fitter made.
#[derive(Clone)]
pub struct Fitted {
    key: FitKey,
    picture: Weak<Picture>,
    handle: Handle,
}

/// Copies of the core's pictures at the sizes messages show them at (a
/// gallery's tiles, a preview narrower than it came, a spoiler's blur),
/// made on a thread of their own so the window never waits on one, and let
/// go of once no view shows them. Until a copy comes, a picture the last
/// view drew at another size (the window zoomed or resized, its box grew
/// or shrank) is drawn from what that view drew, stretched, so its place
/// never goes bare for a frame; one drawn for the first time shows its
/// ground. A copy made comes back as a [`Fitted`].
pub struct Fitter {
    jobs: std::sync::mpsc::Sender<FitJob>,
    /// Copies made, by what they copy, with the picture so a copy of a
    /// picture the core let go of goes too.
    done: HashMap<FitKey, (Weak<Picture>, Handle)>,
    /// Asked for and not back yet, each with whether it's still wanted:
    /// one the last view didn't show is skipped by the thread, so copies of
    /// what a long scroll passed don't hold up those of what it stops on.
    asked: HashMap<FitKey, Arc<AtomicBool>>,
    /// What the view being built shows.
    shown: std::collections::HashSet<FitKey>,
    /// What the windows beside the main one showed since its last view: a
    /// view is the main window's, and theirs are built between two of them.
    elsewhere: std::collections::HashSet<FitKey>,
    /// What each picture was drawn with in the last view, and in the view
    /// being built: a copy, or the picture itself at its own size
    /// ([`Fitter::drew`]), by the picture and whether it's cut to cover.
    /// Handles on what's kept anyway, for one view more.
    last: HashMap<(usize, bool), (Weak<Picture>, Handle)>,
    drawn: HashMap<(usize, bool), (Weak<Picture>, Handle)>,
}

impl Fitter {
    /// The fitter, and the stream of copies it makes for the app to take
    /// in.
    pub fn new() -> (
        Self,
        impl iced::futures::Stream<Item = Fitted> + Send + 'static,
    ) {
        let (jobs, queue) = std::sync::mpsc::channel::<FitJob>();
        let (made, copies) = iced::futures::channel::mpsc::unbounded();
        let spawned = std::thread::Builder::new()
            .name("fitter".into())
            .spawn(move || {
                while let Ok((key, picture, wanted)) = queue.recv() {
                    if !wanted.load(Ordering::Relaxed) {
                        continue;
                    }
                    let (_, width, height, cover) = key;
                    let pixels = fitted(
                        &picture.rgba,
                        (picture.width, picture.height),
                        (width, height),
                        cover,
                    );
                    let fitted = Fitted {
                        key,
                        picture: Arc::downgrade(&picture),
                        handle: Handle::from_rgba(width, height, pixels),
                    };
                    drop(picture);
                    if made.unbounded_send(fitted).is_err() {
                        break;
                    }
                }
            });
        if let Err(error) = spawned {
            tracing::warn!("no thread to fit pictures in: {error}");
        }
        let fitter = Self {
            jobs,
            done: HashMap::new(),
            asked: Default::default(),
            shown: Default::default(),
            elsewhere: Default::default(),
            last: HashMap::new(),
            drawn: HashMap::new(),
        };
        (fitter, copies)
    }

    /// `picture` at `width` by `height`, once its copy is made, and what
    /// the last view drew of it until then ([`Fitter::stand_in`]); asks for
    /// the copy the first time.
    pub fn get(
        &mut self,
        picture: &Arc<Picture>,
        width: u32,
        height: u32,
        cover: bool,
    ) -> Option<Handle> {
        if picture.width == 0 || picture.height == 0 || width == 0 || height == 0 {
            return None;
        }
        let key = (Arc::as_ptr(picture) as usize, width, height, cover);
        self.shown.insert(key);
        let handle = match self.done.get(&key) {
            Some((_, handle)) => handle.clone(),
            None => {
                if let std::collections::hash_map::Entry::Vacant(ask) = self.asked.entry(key) {
                    let wanted = Arc::new(AtomicBool::new(true));
                    ask.insert(wanted.clone());
                    self.jobs.send((key, picture.clone(), wanted)).ok();
                }
                self.stand_in(picture, width, height, cover)?
            }
        };
        self.drew(picture, cover, &handle);
        Some(handle)
    }

    /// The copy for `key`, if it was made, to be kept by who asks.
    fn take(&mut self, key: &FitKey) -> Option<Handle> {
        self.done.remove(key).map(|(_, handle)| handle)
    }

    /// `picture` is drawn with `handle` in the view being built: a copy,
    /// or the picture itself where it's drawn at its own size, which a
    /// later view's copy at another size stands in with until it comes.
    pub fn drew(&mut self, picture: &Arc<Picture>, cover: bool, handle: &Handle) {
        self.drawn.insert(
            (Arc::as_ptr(picture) as usize, cover),
            (Arc::downgrade(picture), handle.clone()),
        );
    }

    /// What the last view drew of `picture`, to draw at `width` by
    /// `height` until its copy comes: of about the same shape, so
    /// stretching it doesn't show, and no smaller than half the size, so a
    /// spoiler's blur doesn't stand in for the picture, nor for a spoiler's
    /// blur itself, a few pixels across, which would show the picture.
    fn stand_in(
        &self,
        picture: &Arc<Picture>,
        width: u32,
        height: u32,
        cover: bool,
    ) -> Option<Handle> {
        let key = (Arc::as_ptr(picture) as usize, cover);
        let (_, handle) = self
            .drawn
            .get(&key)
            .or_else(|| self.last.get(&key))
            .filter(|(drawn, _)| drawn.strong_count() > 0)?;
        let (from_width, from_height) = match handle {
            Handle::Rgba { width, height, .. } => (*width, *height),
            _ => return None,
        };
        let shape = |width: u32, height: u32| width as f32 / height.max(1) as f32;
        let alike = (shape(from_width, from_height) / shape(width, height) - 1.0).abs() < 0.1;
        let near = from_width * 2 >= width
            && from_height * 2 >= height
            && (width.max(height) > crate::media::BLUR_SIDE
                || from_width.max(from_height) <= crate::media::BLUR_SIDE);
        (alike && near).then(|| handle.clone())
    }

    /// A copy came. One of a picture the core let go of meanwhile, or that
    /// the next view doesn't show, goes then.
    pub fn made(&mut self, fitted: Fitted) {
        self.asked.remove(&fitted.key);
        // One let go of as it was being made and asked for again comes
        // twice: the first stays, as the renderer has it already.
        self.done
            .entry(fitted.key)
            .or_insert((fitted.picture, fitted.handle));
    }

    /// The window went: every copy goes, those asked for aren't made, and
    /// one being made goes as it comes, at the next view's end.
    pub fn forget(&mut self) {
        self.done.clear();
        for (_, wanted) in self.asked.drain() {
            wanted.store(false, Ordering::Relaxed);
        }
        self.shown.clear();
        self.elsewhere.clear();
        self.last.clear();
        self.drawn.clear();
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.done.is_empty()
    }

    /// The copies of `picture` asked for, made here and now, as the thread
    /// would.
    #[cfg(test)]
    pub fn make_asked(&mut self, picture: &Arc<Picture>) {
        let at = Arc::as_ptr(picture) as usize;
        let asked: Vec<FitKey> = self
            .asked
            .keys()
            .copied()
            .filter(|key| key.0 == at)
            .collect();
        for key in asked {
            let (_, width, height, cover) = key;
            let pixels = fitted(
                &picture.rgba,
                (picture.width, picture.height),
                (width, height),
                cover,
            );
            self.made(Fitted {
                key,
                picture: Arc::downgrade(picture),
                handle: Handle::from_rgba(width, height, pixels),
            });
        }
    }

    /// The copies of `picture` made and kept.
    #[cfg(test)]
    pub fn copies(&self, picture: &Arc<Picture>) -> Vec<Handle> {
        let at = Arc::as_ptr(picture) as usize;
        self.done
            .iter()
            .filter(|(key, _)| key.0 == at)
            .map(|(_, (_, handle))| handle.clone())
            .collect()
    }

    /// The size of what the last view drew of `picture`, a copy or the
    /// picture itself.
    #[cfg(test)]
    pub fn last_drawn(&self, picture: &Arc<Picture>, cover: bool) -> Option<(u32, u32)> {
        match self.last.get(&(Arc::as_ptr(picture) as usize, cover)) {
            Some((_, Handle::Rgba { width, height, .. })) => Some((*width, *height)),
            _ => None,
        }
    }

    /// A view begins: what it shows is noted afresh.
    pub fn begin(&mut self) {
        self.elsewhere = std::mem::take(&mut self.shown);
    }

    /// A view was built: copies it didn't show, and those of pictures the
    /// core let go of, go, and those asked for it didn't show aren't made;
    /// what it drew stands in for the next view.
    pub fn end(&mut self) {
        let mut shown = std::mem::take(&mut self.shown);
        shown.extend(self.elsewhere.drain());
        self.done
            .retain(|key, (picture, _)| shown.contains(key) && picture.strong_count() > 0);
        self.asked.retain(|key, wanted| {
            let shows = shown.contains(key);
            if !shows {
                wanted.store(false, Ordering::Relaxed);
            }
            shows
        });
        self.last = std::mem::take(&mut self.drawn);
    }
}

/// Twemoji's pictures' pixels across, in the font.
const TWEMOJI_PIXELS: u32 = 72;

/// The pixels to make a picture's copy at, drawn `side` units across on a
/// display of `scale` pixels each: those, up to the `own` it has, and never
/// fewer than `side`.
fn sharp_side(side: u32, scale: f32, own: u32) -> u32 {
    ((side as f32 * scale).round() as u32).min(own).max(side)
}

/// `picture` cut to cover `width` by `height`, each pixel one of its own:
/// coarse, but it costs the pixels drawn, not the picture's.
fn rough(picture: &Picture, width: u32, height: u32) -> Option<Handle> {
    if picture.width == 0 || picture.height == 0 || width == 0 || height == 0 {
        return None;
    }
    let (own_width, own_height) = (u64::from(picture.width), u64::from(picture.height));
    let (to_width, to_height) = (u64::from(width), u64::from(height));
    // The middle, in the shape it's drawn in.
    let across = (own_height * to_width / to_height).clamp(1, own_width);
    let down = (own_width * to_height / to_width).clamp(1, own_height);
    let (left, top) = ((own_width - across) / 2, (own_height - down) / 2);
    let source: &[u8] = &picture.rgba;
    let mut pixels = Vec::with_capacity((to_width * to_height * 4) as usize);
    for y in 0..to_height {
        let row = (top + y * down / to_height) * own_width + left;
        for x in 0..to_width {
            let at = ((row + x * across / to_width) * 4) as usize;
            pixels.extend_from_slice(source.get(at..at + 4)?);
        }
    }
    Some(Handle::from_rgba(width, height, pixels))
}

impl<'a> crate::ctx::Ctx<'a> {
    /// The picture at `url` at `width` by `height`: the core's own pixels
    /// when it came at that size, else a copy made once (cut to cover the
    /// size, or stretched to it).
    pub fn picture(self, url: &str, width: u32, height: u32, cover: bool) -> Option<Handle> {
        let picture = self.state.pictures.get(url)?;
        self.fit(picture, width, height, cover)
    }

    pub fn fit(
        self,
        picture: &Arc<Picture>,
        width: u32,
        height: u32,
        cover: bool,
    ) -> Option<Handle> {
        // A page laid out only for its names never shows: no copy is made,
        // or kept, for it.
        if crate::form::is_listing() {
            return None;
        }
        if picture.width == 0 || picture.height == 0 || width == 0 || height == 0 {
            return None;
        }
        if picture.width == width && picture.height == height {
            let handle = self.pictures.previews.borrow_mut().get(picture, shared);
            self.pictures
                .fitter
                .borrow_mut()
                .drew(picture, cover, &handle);
            return Some(handle);
        }
        // A large picture drawn smaller is copied on the fitter's thread, so
        // the view never waits on scaling it: its place shows its ground,
        // at its size, until the copy comes. A small one costs less than
        // the trip.
        if u64::from(picture.width) * u64::from(picture.height) > INLINE_FIT_PIXELS {
            return self
                .pictures
                .fitter
                .borrow_mut()
                .get(picture, width, height, cover);
        }
        self.fit_here(picture, width, height, cover)
    }

    /// [`Self::fit`], cut to cover the size, for a picture that takes
    /// another's place: until its copy comes a rough one shows, so its place
    /// doesn't go bare between the two.
    pub fn fit_now(self, picture: &Arc<Picture>, width: u32, height: u32) -> Option<Handle> {
        self.fit(picture, width, height, true).or_else(|| {
            (!crate::form::is_listing())
                .then(|| rough(picture, width, height))
                .flatten()
        })
    }

    /// `picture`'s copy at `width` by `height`, made in the view being built
    /// and kept with the picture. Once the view made as many as it may
    /// ([`VIEW_FIT_PIXELS`]) the fitter's thread makes it, and the picture's
    /// own pixels show meanwhile, stretched, where they have that shape.
    pub(crate) fn fit_here(
        self,
        picture: &Arc<Picture>,
        width: u32,
        height: u32,
        cover: bool,
    ) -> Option<Handle> {
        if crate::form::is_listing() {
            return None;
        }
        self.pictures.at_scale(self.scale);
        let mut scaled = self.pictures.scaled.borrow_mut();
        let copies = scaled.entry((width, height, cover)).or_default();
        if let Some(handle) = copies.held(picture) {
            return Some(handle);
        }
        let key = (Arc::as_ptr(picture) as usize, width, height, cover);
        let mut fitter = self.pictures.fitter.borrow_mut();
        if let Some(handle) = fitter.take(&key) {
            return Some(copies.get(picture, |_| handle));
        }
        if let Some(left) = self.pictures.copying.get() {
            let takes = u64::from(picture.width) * u64::from(picture.height);
            let alike =
                crate::animated::same_shape((picture.width, picture.height), (width, height));
            // One of another shape has nothing to show meanwhile.
            if left == 0 && alike {
                let own = || self.pictures.previews.borrow_mut().get(picture, shared);
                return Some(
                    fitter
                        .get(picture, width, height, cover)
                        .unwrap_or_else(own),
                );
            }
            self.pictures.copying.set(Some(left.saturating_sub(takes)));
        }
        Some(copies.get(picture, |picture| {
            let start = std::time::Instant::now();
            let pixels = fitted(
                &picture.rgba,
                (picture.width, picture.height),
                (width, height),
                cover,
            );
            crate::perf::fitted_in_view(start.elapsed());
            Handle::from_rgba(width, height, pixels)
        }))
    }

    /// The picture at `url` for a square `side` units across, as
    /// [`Self::picture`] makes one, at the screen's pixels: made at its units
    /// it's stretched, and soft, on a display that scales. Never larger than
    /// the picture itself, which would add nothing.
    pub fn sharp_picture(self, url: &str, side: u32, cover: bool) -> Option<Handle> {
        let picture = self.state.pictures.get(url)?;
        self.sharp(picture, side, cover)
    }

    fn sharp(self, picture: &Arc<Picture>, side: u32, cover: bool) -> Option<Handle> {
        let own = if cover {
            picture.width.min(picture.height)
        } else {
            picture.width.max(picture.height)
        };
        let pixels = sharp_side(side, self.scale, own);
        self.fit(picture, pixels, pixels, cover)
    }

    /// Keeps `picture`'s copy at `width` by `height` through the view being
    /// built though it doesn't draw it, and has it made if it isn't: for a
    /// list whose filter hides what it will show again, which then shows
    /// the copy at once rather than its ground until a copy comes. A small
    /// picture's copies, made in the view, stay with it anyway.
    pub fn keep_fitted(self, picture: &Arc<Picture>, width: u32, height: u32, cover: bool) {
        let own_size = picture.width == width && picture.height == height;
        if crate::form::is_listing() {
            return;
        }
        if !own_size && u64::from(picture.width) * u64::from(picture.height) > INLINE_FIT_PIXELS {
            let _ = self
                .pictures
                .fitter
                .borrow_mut()
                .get(picture, width, height, cover);
        }
    }

    /// An animated custom emoji's picture at `url`, `side` across, playing
    /// in `players` while pictures play, its still showing until the first
    /// frame; none for a still emoji or one whose picture hasn't come.
    pub fn playing_emoji(self, url: &str, side: u32, players: &'a Players) -> Option<Animated<'a>> {
        if !self.plays || crate::form::is_listing() {
            return None;
        }
        let picture = self.state.pictures.get(url)?;
        picture.animation.as_ref()?;
        let square = Size::new(side as f32, side as f32);
        let still = self.sharp(picture, side, false);
        players.at_scale(self.scale);
        Some(
            players
                .animated(picture, square, Rectangle::with_size(square), false)
                .still(still),
        )
    }

    /// A moving picture at `url`, once it has come and while pictures play
    /// ([`pictures::plays`]), as an `Animated` drawn
    /// at `at` within a layout of `size`; until its first frame it shows the
    /// still it's given, or else the picture's own first frame where that
    /// fits as it is.
    pub fn moving(self, url: &str, size: Size, at: Rectangle, cover: bool) -> Option<Animated<'a>> {
        self.playing(self.state.pictures.get(url)?, size, at, cover)
    }

    /// [`Self::moving`], of a picture at hand; none for a still one.
    pub fn playing(
        self,
        picture: &Arc<Picture>,
        size: Size,
        at: Rectangle,
        cover: bool,
    ) -> Option<Animated<'a>> {
        if !self.plays || crate::form::is_listing() {
            return None;
        }
        picture.animation.as_ref()?;
        self.pictures.players.at_scale(self.scale);
        Some(self.pictures.animated(picture, size, at, cover))
    }

    /// A presence dot, drawn once.
    pub fn mark(self, mark: Mark) -> Option<Handle> {
        let round = backcord_iced_kit::renderer::rounds();
        if self.pictures.marks_round.replace(round) != round {
            self.pictures.marks.borrow_mut().clear();
        }
        if let Some(handle) = self.pictures.marks.borrow().get(&mark) {
            return Some(handle.clone());
        }
        let canvas = match mark {
            // The theme's green (`style::good`) for online, its idle and do not
            // disturb colours and faint for offline; the marks go when the
            // theme changes.
            Mark::Dot(presence, ring) => {
                let theme = self.look.theme;
                paint::status_dot(
                    presence,
                    ring,
                    [
                        crate::style::good(theme),
                        theme.idle,
                        theme.dnd,
                        theme.faint,
                    ]
                    .map(crate::theme::rgb),
                )?
            }
        };
        let handle = handle(canvas);
        self.pictures
            .marks
            .borrow_mut()
            .insert(mark, handle.clone());
        Some(handle)
    }

    /// An emoji's picture to draw `size` across, for the menu's quick
    /// reactions and tooltips: made once, at the screen's pixels as far as
    /// Twemoji's go, kept with the client's marks.
    pub fn emoji_picture(self, key: &'static str, size: u32) -> Option<Handle> {
        if crate::form::is_listing() {
            return None;
        }
        self.pictures.at_scale(self.scale);
        let size = sharp_side(size, self.scale, TWEMOJI_PIXELS);
        if let Some(handle) = self.pictures.emoji.borrow().get(&(key, size)) {
            return handle.clone();
        }
        let canvas = {
            let mut system = font_system().write().expect("font system");
            paint::emoji(system.raw(), key, size)
        };
        let handle = canvas.map(handle);
        self.pictures
            .emoji
            .borrow_mut()
            .insert((key, size), handle.clone());
        handle
    }

    /// An avatar's picture drawn `pixels` across: the larger copy
    /// ([`sharper`]) once it has come, for an avatar shown larger than the
    /// usual one, else the usual.
    fn avatar_picture(self, url: &str, pixels: u32) -> Option<Handle> {
        if pixels > USUAL_AVATAR
            && let Some(handle) =
                sharper(url).and_then(|large| self.picture(&large, pixels, pixels, true))
        {
            return Some(handle);
        }
        self.picture(url, pixels, pixels, true)
    }

    /// The colour a call's tile without a camera takes from someone's
    /// avatar, as Discord's Phoenix client tints it: the colour it makes as
    /// a whole (`dominant_colour::average`), worked out the first time it's
    /// asked for and kept with the picture. None until the avatar has come,
    /// and for one with no opaque pixel.
    pub fn avatar_ground(self, url: &str) -> Option<Color> {
        if crate::form::is_listing() {
            return None;
        }
        let picture = match self.state.pictures.get(url) {
            Some(picture) => picture,
            None => self.state.pictures.get(&sharper(url)?)?,
        };
        let colour = self.pictures.grounds.borrow_mut().get(picture, |picture| {
            backcord_core::dominant_colour::common(&picture.rgba, byte_order(picture))
        })?;
        Some(hex(colour))
    }

    /// Avatar neon's halo round the avatar at `url` drawn `size` across,
    /// and how far out it reaches, while Themes' Avatar neon is on and the
    /// picture has come: in the theme's accent, or the avatar's own colours
    /// round its edge, made once and kept with the picture.
    pub fn avatar_halo(self, url: &str, size: f32) -> Option<(Handle, f32)> {
        if crate::form::is_listing() {
            return None;
        }
        let prefs = &self.layout.prefs;
        if !prefs.avatar_neon.unwrap_or(false) {
            return None;
        }
        let percent = prefs
            .avatar_neon_glow
            .unwrap_or(crate::avatar_neon::DEFAULT);
        if percent == 0 {
            return None;
        }
        let level = percent.div_ceil(10).clamp(1, 10);
        let mono = prefs.avatar_neon_mono.unwrap_or(false).then(|| {
            prefs
                .avatar_neon_colour
                .unwrap_or_else(|| crate::theme::rgb(self.look.theme.accent))
        });
        let picture = match self.state.pictures.get(url) {
            Some(picture) => picture,
            None => self.state.pictures.get(&sharper(url)?)?,
        };
        let reach = crate::avatar_neon::reach(size);
        let pixels = (size * self.scale).round() as u32;
        let pad = (reach * self.scale).round() as u32;
        self.pictures.at_scale(self.scale);
        let handle = self
            .pictures
            .halos
            .borrow_mut()
            .entry((pixels, pad, level, mono))
            .or_default()
            .get(picture, |picture| {
                let colours = match mono {
                    Some(rgb) => {
                        vec![[rgb >> 16, (rgb >> 8) & 0xff, rgb & 0xff].map(|c| c as f32 / 255.0)]
                    }
                    None => crate::avatar_neon::edge_colours(
                        &picture.rgba,
                        picture.width,
                        picture.height,
                        byte_order(picture) == backcord_core::dominant_colour::Order::Bgra,
                    )?,
                };
                Some(handle(crate::avatar_neon::halo(
                    &colours, pixels, pad, level,
                )))
            })?;
        Some((handle, reach))
    }

    /// An avatar or icon: the picture once it has come, else initials on a
    /// tint; `opacity` fades both. A moving avatar plays, its still showing
    /// until its first frame.
    pub fn avatar(
        self,
        url: Option<&str>,
        name: &str,
        size: f32,
        radius: f32,
        opacity: f32,
    ) -> Element<'a, Message> {
        let square = Size::new(size, size);
        if let Some(url) = url
            && let Some(moving) = looks::moving_face(url, false)
            && let Some(moving) = self.moving(&moving, square, Rectangle::with_size(square), true)
        {
            let pixels = (size * self.scale).round() as u32;
            return moving
                .forever()
                .radius(radius)
                .opacity(opacity)
                .still(self.avatar_picture(url, pixels))
                .into();
        }
        self.avatar_tinted(url, name, name, size, radius, opacity)
    }

    /// [`App::avatar`], its tint picked by `key` rather than the name, as
    /// the inbox tints a room's by its id.
    pub fn avatar_tinted(
        self,
        url: Option<&str>,
        name: &str,
        key: &str,
        size: f32,
        radius: f32,
        opacity: f32,
    ) -> Element<'a, Message> {
        // Made at the screen's own pixels, the display's scale and the zoom
        // with it: made at the app's units, it would be stretched, and blur.
        let pixels = (size * self.scale).round() as u32;
        if let Some(handle) = url.and_then(|url| self.avatar_picture(url, pixels)) {
            return Pic::square(handle, size)
                .radius(radius)
                .opacity(opacity)
                .into();
        }
        let tint = faded(hex(tint(key)), opacity);
        container(
            text(initials(name))
                .size(size * 0.4)
                .color(faded(Color::WHITE, opacity)),
        )
        .center(size)
        .style(move |_| rounded(tint, radius))
        .into()
    }

    /// An avatar of `size` with the decoration round it (a fifth larger,
    /// centred over its edge, as Discord draws it), both playing while
    /// `play` (a moving avatar once its moving picture has come), and a
    /// presence dot ringed in `ring` at `dot`.
    pub fn face(self, face: Face<'_>) -> Element<'a, Message> {
        let Face {
            url,
            name,
            key,
            size,
            opacity,
            decoration,
            play,
            dot,
            dotted,
            round,
            ring,
            picked,
        } = face;
        // Under a decoration, drawn for a round avatar, it stays round
        // whatever the roundness of avatars says.
        let radius = if decoration.is_some() || round {
            backcord_iced_kit::renderer::ALWAYS_ROUND
        } else {
            size / 2.0
        };
        let square = Size::new(size, size);
        // A moving avatar plays, its still showing until its first frame.
        let at = Rectangle::with_size(square);
        let moving = match &picked {
            _ if !play => None,
            Some(picture) => self.playing(picture, square, at, true),
            None => url
                .and_then(backcord_core::chat::moving_banner)
                .and_then(|moving| self.moving(&moving, square, at, true)),
        };
        let pixels = (size * self.scale).round() as u32;
        let own = picked
            .as_ref()
            .and_then(|picture| self.fit_now(picture, pixels, pixels));
        let mut layers = match (moving, own) {
            (Some(moving), own) => {
                let still = own.or_else(|| url.and_then(|url| self.avatar_picture(url, pixels)));
                stack![
                    moving
                        .forever()
                        .radius(radius)
                        .opacity(opacity)
                        .still(still)
                ]
            }
            (None, Some(own)) => {
                stack![Pic::square(own, size).radius(radius).opacity(opacity)]
            }
            (None, None) => {
                stack![self.avatar_tinted(url, name, key.unwrap_or(name), size, radius, opacity)]
            }
        };
        if let Some((colours, lamp)) = ring {
            let ring =
                backcord_iced_kit::tile::Ring::new(2.0, size / 2.0, Some(colours)).lamp(lamp);
            layers = layers.push(iced::widget::container(ring).width(size).height(size));
        }
        if let Some(decoration) = decoration {
            let side = (size * 1.2).round();
            let inset = -(side - size) / 2.0;
            let at = Rectangle::new(Point::new(inset, inset), Size::new(side, side));
            let moving = (play && self.state.cosmetics.moving)
                .then(|| self.moving(&looks::animated_url(decoration), square, at, false))
                .flatten();
            if let Some(moving) = moving {
                // Looped, as Discord's client loops a decoration, with its
                // still until the first frame: a large one's comes from a
                // thread of its own, and the decoration would blink out.
                let still = self.sharp_picture(decoration, side as u32, false);
                layers = layers.push(moving.forever().still(still).opacity(opacity));
            } else if let Some(still) = self.sharp_picture(decoration, side as u32, false) {
                layers = layers.push(Pic::new(still, square).at(at).opacity(opacity));
            }
        }
        if dotted || dot.is_some() {
            let who = backcord_iced_kit::widgets::motion::key(&(url, key, name));
            layers = layers.push(self.presence_dot(who, dot, square));
        }
        layers.width(size).height(size).into()
    }

    /// `who`'s presence dot ringed in a colour at a place, over something
    /// `size` large, or none: when their presence changes, its colour and
    /// shape fade into the new one's (`widgets::blend`).
    pub fn presence_dot(self, who: u64, dot: Option<(Presence, u32, Point)>, size: Size) -> Blend {
        let shown = dot.and_then(|(presence, ring, at)| {
            let picture = self.mark(Mark::Dot(presence, ring))?;
            // The phone stands 5 px taller than the dot.
            let tall = if presence == Presence::Mobile {
                5.0
            } else {
                0.0
            };
            let at = Rectangle::new(Point::new(at.x, at.y - tall), Size::new(16.0, 16.0 + tall));
            Some((
                backcord_iced_kit::widgets::motion::key(&presence),
                picture,
                at,
            ))
        });
        Blend::new(who, shown, size)
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::Instant};

    use super::Player;

    /// A notification's file takes the colours the renderer's bytes had
    /// before it turned them, a see-through pixel's too.
    #[test]
    fn a_native_pictures_pixels_go_back_to_straight_rgba() {
        let native = [30, 20, 10, 255, 0, 0, 0, 0, 15, 10, 5, 128];
        assert_eq!(
            super::straight(&native),
            [10, 20, 30, 255, 0, 0, 0, 0, 10, 20, 30, 128]
        );
    }

    /// hello.gif, each frame due `delay` ms after the last, looping for
    /// ever.
    fn small_gif(delay: u32) -> Arc<backcord_core::chat::Picture> {
        let gif = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testing/fixtures/gifs/hello.gif"
        );
        let mut picture = backcord_core::chat::decode_picture_at(std::path::Path::new(gif), 60, 45)
            .expect("decoded");
        let animation = picture.animation.as_mut().expect("it moves");
        animation.delays.iter_mut().for_each(|due| *due = delay);
        animation.plays = 0;
        Arc::new(picture)
    }

    #[test]
    fn a_rough_copy_is_the_pictures_middle() {
        // Four pixels by two, each its column's number.
        let rgba: Vec<u8> = (0..8u8).flat_map(|at| [at % 4; 4]).collect();
        let picture = backcord_core::chat::Picture {
            width: 4,
            height: 2,
            rgba: backcord_core::chat::Pixels::new(4, 2, rgba),
            ..Default::default()
        };
        let own: &[u8] = &picture.rgba;
        let iced::advanced::image::Handle::Rgba { pixels, .. } =
            super::rough(&picture, 2, 2).expect("made")
        else {
            panic!("pixels");
        };
        assert_eq!(pixels[..8], own[4..12], "the two in the middle");
        assert!(super::rough(&picture, 0, 2).is_none());
    }

    /// A copy asked for by rows a scroll went past isn't waited for: the
    /// thread skips it, and it's asked for anew if they show again.
    #[test]
    fn a_copy_no_view_shows_any_more_isnt_wanted() {
        use std::sync::atomic::Ordering;
        let picture = small_gif(20);
        let (mut fitter, _copies) = super::Fitter::new();
        fitter.begin();
        assert!(fitter.get(&picture, 30, 20, true).is_none());
        fitter.end();
        let wanted = fitter.asked.values().next().expect("asked for").clone();
        assert!(wanted.load(Ordering::Relaxed), "while a view shows it");
        fitter.begin();
        fitter.end();
        assert!(!wanted.load(Ordering::Relaxed) && fitter.asked.is_empty());
        fitter.begin();
        assert!(fitter.get(&picture, 30, 20, true).is_none());
        assert_eq!(fitter.asked.len(), 1, "asked for again");
    }

    /// A window beside the main one is built between two of its views: a copy
    /// only that one shows is kept through the next, and let go once neither
    /// shows it.
    #[test]
    fn a_copy_another_window_shows_stays_wanted() {
        let picture = small_gif(20);
        let (mut fitter, _copies) = super::Fitter::new();
        fitter.begin();
        fitter.end();
        assert!(fitter.get(&picture, 30, 20, true).is_none());
        fitter.begin();
        fitter.end();
        assert_eq!(fitter.asked.len(), 1, "the other window shows it");
        fitter.begin();
        fitter.end();
        assert!(fitter.asked.is_empty(), "nor does that one any more");
    }

    /// The frame a picture stopped playing at shows until its still's copy
    /// comes, and never in place of a spoiler's blur.
    #[test]
    fn a_frame_stands_in_for_the_still_but_not_for_a_blur() {
        let picture = small_gif(20);
        let (mut fitter, _copies) = super::Fitter::new();
        let frame = super::Handle::from_rgba(400, 300, vec![0u8; 400 * 300 * 4]);
        fitter.begin();
        fitter.drew(&picture, false, &frame);
        let shown = fitter.get(&picture, 440, 330, false);
        assert_eq!(shown.map(|shown| shown.id()), Some(frame.id()));
        fitter.end();
        fitter.begin();
        assert!(fitter.get(&picture, 10, 8, false).is_none());
    }

    /// The Shop's previews play thriftily: a frame at most every gap, at
    /// the picture's own pace all the same, and from the second pass on
    /// from the frames the first kept, the same frames, none decoded again.
    #[test]
    fn a_thrifty_player_skips_frames_due_within_its_gap_and_replays_its_reel() {
        let picture = small_gif(20);
        let frames = picture.animation.as_ref().unwrap().delays.len();
        assert!(frames > 1);
        let size = (picture.width, picture.height);
        let second = std::time::Duration::from_secs(1);
        // How many frames show in a second of the picture's time.
        let shown = |mut player: Player| {
            let start = player.due().unwrap();
            let mut count = 0;
            while let Some(due) = player.due().filter(|due| *due < start + second) {
                player.settle();
                count += usize::from(player.next_frame(due).is_some());
            }
            (count, player)
        };
        let (every, _) = shown(Player::drawn(&picture, size, false).unwrap());
        assert_eq!(every, 50, "a frame each 20 ms");
        let thrifty = Player::drawn(&picture, size, false)
            .unwrap()
            .thrifty(std::time::Duration::from_millis(33));
        let (fewer, mut player) = shown(thrifty);
        assert_eq!(fewer, 25, "every other one: at most 30 a second");
        for _ in 0..frames {
            if player.reel().is_some() {
                break;
            }
            player.settle();
            player.next_frame(player.due().unwrap());
        }
        let reel = player.reel().expect("its first pass kept");
        assert_eq!(reel.len(), frames, "every frame, those skipped too");
        assert_eq!(
            reel.iter().map(|(_, delay)| delay).sum::<u32>(),
            20 * frames as u32
        );
        // Played from its reel: the frames shown are the reel's own.
        let mut replay = Player::reeled(&picture, size, reel.clone()).unwrap();
        let first = replay.next_frame(replay.due().unwrap()).unwrap();
        assert_eq!(first.id(), reel[0].0.id());
        let mut ids = Vec::new();
        for _ in 0..frames {
            ids.push(replay.next_frame(replay.due().unwrap()).unwrap().id());
        }
        assert_eq!(ids.last(), Some(&reel[0].0.id()), "round again");
    }

    /// A player at another size goes on from the frame the one before it was
    /// at, and then plays whole passes.
    #[test]
    fn a_player_goes_on_from_anothers_place() {
        let picture = small_gif(20);
        let frames = picture.animation.as_ref().unwrap().delays.len();
        let size = (picture.width, picture.height);
        let mut whole = Vec::new();
        let mut player = Player::drawn(&picture, size, false).unwrap();
        assert_eq!(player.place(), None, "it showed nothing yet");
        for shown in 0..frames {
            player.settle();
            whole.push(player.next(player.due().unwrap()).unwrap());
            assert_eq!(player.place(), Some(((shown + 1) % frames, 0)));
        }
        let mut other = Player::drawn(&picture, size, false)
            .unwrap()
            .resumed((2, 0));
        for at in 2..frames * 2 {
            other.settle();
            let frame = other.next(other.due().unwrap()).unwrap();
            assert!(frame == whole[at % frames], "frame {at}");
        }
    }

    #[test]
    fn a_small_pictures_copy_has_the_screens_pixels_up_to_its_own() {
        assert_eq!(super::sharp_side(22, 1.0, 64), 22);
        assert_eq!(super::sharp_side(22, 1.5, 64), 33);
        assert_eq!(
            super::sharp_side(48, 2.0, 64),
            64,
            "never larger than it is"
        );
        assert_eq!(
            super::sharp_side(22, 1.5, 16),
            22,
            "nor than asked, for a tiny one"
        );
        assert_eq!(super::sharp_side(22, 0.8, 64), 22);
    }

    /// A picture whose frames come to more than [`super::REEL_BYTES`] keeps
    /// none: it decodes each pass, as before.
    #[test]
    fn a_large_reel_is_not_kept() {
        let picture = small_gif(20);
        let frames = picture.animation.as_ref().unwrap().delays.len();
        // Drawn this large, the pass is over the budget.
        let side = ((super::REEL_BYTES / frames / 4) as f64).sqrt() as u32 + 8;
        let mut player = Player::drawn(&picture, (side, side), false)
            .unwrap()
            .thrifty(std::time::Duration::ZERO);
        let started = Instant::now();
        let mut shown = 0;
        while shown <= frames {
            player.settle();
            let due = player.due().unwrap();
            if player.next_frame(due).is_some() {
                shown += 1;
            }
            assert!(started.elapsed() < std::time::Duration::from_secs(20));
        }
        assert!(player.reel().is_none());
    }

    #[test]
    fn a_moving_picture_plays_at_the_size_drawn() {
        let gif = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testing/fixtures/gifs/hello.gif"
        );
        let picture = backcord_core::chat::decode_picture_at(std::path::Path::new(gif), 220, 165)
            .expect("decoded");
        let mut player = Player::drawn(&Arc::new(picture), (110, 80), false).expect("it moves");
        let started = Instant::now();
        let frame = loop {
            if let Some(frame) = player.next(Instant::now()) {
                break frame;
            }
            assert!(
                started.elapsed() < std::time::Duration::from_secs(2),
                "a frame came"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        assert_eq!(player.size(), (110, 80));
        assert_eq!(frame.len(), 110 * 80 * 4, "fitted to the size drawn");
    }

    /// An emoji's or a sticker's pass is kept once it played, and plays from
    /// then on with no decoder.
    #[test]
    fn a_small_picture_replays_its_frames_without_decoding() {
        let picture = small_gif(20);
        let frames = picture.animation.as_ref().unwrap().delays.len();
        let mut player = Player::new(&picture).expect("it moves");
        for _ in 0..=frames {
            player.settle();
            assert!(player.next_frame(player.due().unwrap()).is_some());
        }
        assert_eq!(player.reel().expect("its pass kept").len(), frames);
        assert!(matches!(player.frames, super::Frames::Reeled));
    }

    /// Past the budget a small picture shows fewer frames at the same speed,
    /// whether it decodes them or kept them already, and all of them again
    /// from the next pass once there's room.
    #[test]
    fn a_picture_leaves_frames_out_and_keeps_its_speed() {
        let picture = small_gif(20);
        let frames = picture.animation.as_ref().unwrap().delays.len();
        assert!(frames >= 4);
        let pass = std::time::Duration::from_millis(20 * frames as u64);
        // Plays one pass: how many frames showed, and how long it took.
        let play = |player: &mut Player| {
            let start = player.due().unwrap();
            let mut shown = 0;
            while player.due().unwrap() < start + pass {
                player.settle();
                // Decoding again, its first frame may be a moment away.
                let frame = player.next_frame(player.due().unwrap());
                shown += usize::from(frame.is_some());
            }
            (shown, player.due().unwrap() - start)
        };
        let mut player = Player::new(&picture).unwrap();
        player.show_every(2);
        assert_eq!(play(&mut player), (frames.div_ceil(2), pass), "decoded");
        assert_eq!(play(&mut player), (frames.div_ceil(2), pass), "kept");
        player.show_every(1);
        assert_eq!(play(&mut player), (frames, pass), "all of them again");
        assert_eq!(play(&mut player).0, frames);
        player.show_every(2);
        assert_eq!(play(&mut player), (frames.div_ceil(2), pass), "thinned");
    }

    /// One whose frames already show long shows them all: it never comes to
    /// hold still.
    #[test]
    fn a_slow_picture_leaves_no_frame_out() {
        let mut player = Player::new(&small_gif(150)).unwrap();
        player.show_every(super::budget::MOST);
        assert_eq!(player.every, 1);
    }

    /// Frames made for 60 a second play at 60, through the Shop's gap too.
    #[test]
    fn sixteen_millisecond_frames_keep_their_pace() {
        let picture = small_gif(16);
        let gap = std::time::Duration::from_millis(16);
        for mut player in [
            Player::new(&picture).unwrap(),
            Player::new(&picture).unwrap().thrifty(gap),
        ] {
            player.settle();
            let start = player.due().unwrap();
            for shown in 1..=60 {
                player.settle();
                assert!(player.next_frame(player.due().unwrap()).is_some());
                assert_eq!(player.due().unwrap(), start + gap * shown);
            }
        }
    }

    /// A redraw that comes late shows the frame whose time it is; a picture
    /// out of sight a while goes on from where it was.
    #[test]
    fn a_late_redraw_catches_up_and_a_time_away_does_not() {
        let ms = std::time::Duration::from_millis;
        let picture = small_gif(20);
        let mut player = Player::new(&picture).unwrap();
        let start = player.due().unwrap();
        player.settle();
        assert!(player.next_frame(start).is_some());
        player.settle();
        assert!(player.next_frame(start + ms(70)).is_some());
        assert_eq!(player.due(), Some(start + ms(80)), "the one due at 60");
        player.settle();
        let back = start + ms(5000);
        assert!(player.next_frame(back).is_some());
        assert_eq!(player.due(), Some(back + ms(20)), "the next, no rush");
    }

    #[test]
    fn a_moving_picture_whose_file_went_stops_asking_for_frames() {
        let folder = tempfile::tempdir().expect("a folder");
        let gif = folder.path().join("hello.gif");
        std::fs::copy(
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../testing/fixtures/gifs/hello.gif"
            ),
            &gif,
        )
        .expect("the fixture");
        let picture = backcord_core::chat::decode_picture_at(&gif, 220, 165).expect("decoded");
        std::fs::remove_file(&gif).expect("gone");
        let mut player = Player::new(&Arc::new(picture)).expect("it moves");
        assert!(player.due().is_some());
        // The thread that decodes finds no file: the player stops asking
        // as soon as it hears.
        let started = Instant::now();
        while player.due().is_some() {
            assert!(player.next(Instant::now()).is_none(), "no frame to give");
            assert!(
                started.elapsed() < std::time::Duration::from_secs(2),
                "and none due"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
}

/// The size Discord's avatars are asked for (`backcord_discord::ready`).
const USUAL_AVATAR: u32 = 128;
/// The larger copy's, for a profile's avatar, as Discord's client asks.
const SHARPER_AVATAR: u32 = 320;

/// A larger copy of a Discord avatar, for one shown larger than the usual
/// size: a profile's. None for other pictures.
pub fn sharper(url: &str) -> Option<String> {
    let usual = format!("size={USUAL_AVATAR}");
    (url.contains("/avatars/") && url.contains(&usual))
        .then(|| url.replace(&usual, &format!("size={SHARPER_AVATAR}")))
}

#[cfg(test)]
mod sharper_tests {
    #[test]
    fn only_avatars_have_a_sharper_copy() {
        assert_eq!(
            super::sharper("https://cdn.discordapp.com/avatars/1/abc.webp?size=128").as_deref(),
            Some("https://cdn.discordapp.com/avatars/1/abc.webp?size=320")
        );
        assert_eq!(
            super::sharper("https://cdn.discordapp.com/guilds/2/users/1/avatars/abc.webp?size=128")
                .as_deref(),
            Some("https://cdn.discordapp.com/guilds/2/users/1/avatars/abc.webp?size=320")
        );
        assert_eq!(
            super::sharper("https://cdn.discordapp.com/icons/2/abc.webp?size=128"),
            None
        );
    }
}
