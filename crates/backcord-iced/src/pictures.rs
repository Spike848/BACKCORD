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
//! [`Player`], a frame decoded only as it falls due, on the window's one
//! redraw clock (`animated::Animated`).

use std::{
    cell::RefCell,
    collections::HashMap,
    sync::{Arc, Weak},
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
    widgets::Pic,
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
        return;
    }
    backcord_core::chat::set_pixel_buffers(|width, height, rgba| {
        let mut pixels = rgba.to_vec();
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
        }
    }

    /// Copies are about to be made at `scale`: those made at another go.
    pub fn at_scale(&self, scale: f32) {
        if self.made_at.replace(scale) != scale {
            self.scaled.borrow_mut().clear();
            self.halos.borrow_mut().clear();
        }
    }

    /// A view is being built until the guard drops: what it shows is noted
    /// afresh, and then the moving pictures' decoders and the copies it
    /// didn't show go, whatever the view returned.
    pub fn view(&self) -> Viewing<'_> {
        self.players.begin();
        self.fitter.borrow_mut().begin();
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
        pictures.fitter.borrow_mut().end();
        pictures.players.end();
    }
}

/// Plays a moving picture at its own delays, each frame in the renderer's
/// byte order and fitted to the size it's drawn at. A small one's frames
/// are decoded as they fall due; a large one's by a thread of its own a
/// couple ahead, so a redraw never waits on decoding one. Nothing is kept
/// but the frame showing and those few.
pub struct Player {
    picture: Arc<Picture>,
    frames: Frames,
    /// The size its frames come at.
    size: (u32, u32),
    index: usize,
    due: Instant,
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
}

/// A whole pass of a moving picture's frames as drawn, each with its delay
/// in milliseconds: played again, and again, without decoding or fitting
/// a frame.
pub type ReelFrames = Arc<[(Handle, u32)]>;

/// What a player keeps of its frames.
enum Reel {
    /// Nothing: each pass decodes them again.
    Off,
    /// The first pass's, as they come, and their bytes.
    Recording(Vec<(Handle, u32)>, usize),
    /// A whole pass, which it plays from.
    Done(ReelFrames),
}

/// The most bytes of frames one player keeps as its reel; a picture with
/// more decodes each pass, as before.
pub const REEL_BYTES: usize = 6 * 1024 * 1024;

/// What one frame's step of a player gave.
enum Step {
    Frame(Handle, u32),
    NotReady,
    Finished,
}

/// Pictures of at least this many pixels play from a thread of their own.
const AHEAD_PIXELS: u64 = 160 * 160;
/// How many frames that thread holds ready.
const AHEAD: usize = 2;
/// How long a frame not ready yet is waited for before asking again; the
/// one showing stays meanwhile.
const NOT_READY: Duration = Duration::from_millis(8);

/// Where a player's frames come from.
enum Frames {
    Here {
        frames: Box<dyn Iterator<Item = Vec<u8>>>,
        from: (u32, u32),
        to: (u32, u32),
        cover: bool,
    },
    /// Frames as drawn; `None` ends a pass through them.
    Ahead(std::sync::mpsc::Receiver<Option<Vec<u8>>>),
    /// None: it plays from its reel.
    Reeled,
}

/// What asking for the next frame gave.
enum Pull {
    Frame(Vec<u8>),
    Ended,
    NotReady,
    Broken,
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

impl Frames {
    fn of(picture: &Arc<Picture>, from: (u32, u32), to: (u32, u32), cover: bool) -> Self {
        let here = || Frames::Here {
            frames: picture.frames(),
            from,
            to,
            cover,
        };
        if u64::from(from.0) * u64::from(from.1) < AHEAD_PIXELS {
            return here();
        }
        let (send, frames) = std::sync::mpsc::sync_channel(AHEAD);
        let source = picture.clone();
        // It ends once the player is gone and nothing takes its frames.
        let spawned = std::thread::Builder::new()
            .name("backcord-frames".into())
            .spawn(move || {
                loop {
                    let mut any = false;
                    for frame in source.frames() {
                        any = true;
                        if send.send(Some(drawn(frame, from, to, cover))).is_err() {
                            return;
                        }
                    }
                    if !any || send.send(None).is_err() {
                        return;
                    }
                }
            });
        match spawned {
            Ok(_) => Frames::Ahead(frames),
            Err(_) => here(),
        }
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
        let from = (picture.width, picture.height);
        Some(Self {
            picture: picture.clone(),
            frames: Frames::of(picture, from, to, cover),
            size: to,
            index: 0,
            due: Instant::now(),
            played: 0,
            spent: false,
            forever: false,
            gap: Duration::ZERO,
            reel: Reel::Off,
        })
    }

    /// Playing `picture` from a reel of its frames already drawn at `to`:
    /// nothing is decoded.
    pub fn reeled(picture: &Arc<Picture>, to: (u32, u32), reel: ReelFrames) -> Option<Self> {
        picture.animation.as_ref()?;
        (!reel.is_empty()).then(|| Self {
            picture: picture.clone(),
            frames: Frames::Reeled,
            size: to,
            index: 0,
            due: Instant::now(),
            played: 0,
            spent: false,
            forever: false,
            gap: Duration::ZERO,
            reel: Reel::Done(reel),
        })
    }

    /// Shows a frame at most every `gap`, skipping those due sooner so it
    /// keeps its pace, and keeps its first pass's frames, when they come
    /// to at most [`REEL_BYTES`], to play every later pass from without
    /// decoding: for the Shop, whose previews loop.
    pub fn thrifty(mut self, gap: Duration) -> Self {
        self.gap = gap;
        if matches!(self.reel, Reel::Off) && self.index == 0 {
            self.reel = Reel::Recording(Vec::new(), 0);
        }
        self
    }

    /// Its whole pass of frames, once it has played one through.
    pub fn reel(&self) -> Option<ReelFrames> {
        match &self.reel {
            Reel::Done(reel) => Some(reel.clone()),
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
        if let Reel::Done(reel) = &self.reel {
            let reel = reel.clone();
            if self.index >= reel.len() {
                if !self.again() {
                    return Step::Finished;
                }
                self.index = 0;
            }
            let (frame, delay) = reel[self.index].clone();
            self.index += 1;
            return Step::Frame(frame, delay);
        }
        let mut pull = self.pull();
        if matches!(pull, Pull::Ended) {
            // A pass whose every frame was kept is the reel from now on:
            // the decoder goes, its thread with it.
            if let Reel::Recording(frames, _) = &mut self.reel {
                if !frames.is_empty() && frames.len() == self.index {
                    self.reel = Reel::Done(Arc::from(std::mem::take(frames)));
                    self.frames = Frames::Reeled;
                    self.index = usize::MAX;
                    return self.step();
                }
                self.reel = Reel::Off;
            }
            if !self.again() {
                return Step::Finished;
            }
            if let Frames::Here { frames, .. } = &mut self.frames {
                *frames = self.picture.frames();
            }
            self.index = 0;
            pull = self.pull();
        }
        let rgba = match pull {
            Pull::Frame(rgba) => rgba,
            Pull::NotReady => return Step::NotReady,
            Pull::Ended | Pull::Broken => {
                self.spent = true;
                return Step::Finished;
            }
        };
        let delay = self
            .picture
            .animation
            .as_ref()
            .and_then(|animation| animation.delays.get(self.index).copied())
            .unwrap_or(100)
            .max(20);
        self.index += 1;
        let bytes = rgba.len();
        let frame = Handle::from_rgba(self.size.0, self.size.1, rgba);
        if let Reel::Recording(frames, kept) = &mut self.reel {
            *kept += bytes;
            if *kept > REEL_BYTES {
                self.reel = Reel::Off;
            } else {
                frames.push((frame.clone(), delay));
            }
        }
        Step::Frame(frame, delay)
    }

    /// The frame to show, if one is due by `now`: with a gap, the last of
    /// those due within it, so it shows no more often and keeps its pace.
    pub fn next_frame(&mut self, now: Instant) -> Option<Handle> {
        let due = self.due()?;
        if now < due {
            return None;
        }
        let mut shown = None;
        let mut waited = 0u64;
        let gap = self.gap.as_millis() as u64;
        loop {
            match self.step() {
                Step::Frame(frame, delay) => {
                    shown = Some(frame);
                    waited += u64::from(delay);
                    if waited >= gap {
                        break;
                    }
                }
                Step::NotReady if shown.is_none() => {
                    crate::perf::NOT_READY.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    self.due = now + NOT_READY;
                    return None;
                }
                Step::NotReady | Step::Finished => break,
            }
        }
        let shown = shown?;
        // From when it was due, so the pace holds; from now after a stall.
        self.due = (due + Duration::from_millis(waited)).max(now);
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
            .then_some(self.due)
    }

    /// The size its frames come at.
    #[cfg(test)]
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// The picture it plays.
    pub fn picture(&self) -> &Arc<Picture> {
        &self.picture
    }

    fn pull(&mut self) -> Pull {
        match &mut self.frames {
            Frames::Here {
                frames,
                from,
                to,
                cover,
            } => match frames.next() {
                Some(frame) => Pull::Frame(drawn(frame, *from, *to, *cover)),
                None => Pull::Ended,
            },
            Frames::Ahead(frames) => match frames.try_recv() {
                Ok(Some(frame)) => Pull::Frame(frame),
                Ok(None) => Pull::Ended,
                Err(std::sync::mpsc::TryRecvError::Empty) => Pull::NotReady,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => Pull::Broken,
            },
            Frames::Reeled => Pull::Broken,
        }
    }

    /// The next frame, as drawn, if it's due by `now`.
    #[cfg(test)]
    pub fn next(&mut self, now: Instant) -> Option<Vec<u8>> {
        let due = self.due()?;
        if now < due {
            return None;
        }
        let mut pull = self.pull();
        if matches!(pull, Pull::Ended) {
            self.played += 1;
            let plays = self.picture.animation.as_ref()?.plays;
            if !self.forever && plays != 0 && self.played >= plays {
                return None;
            }
            if let Frames::Here { frames, .. } = &mut self.frames {
                *frames = self.picture.frames();
            }
            self.index = 0;
            pull = self.pull();
        }
        let frame = match pull {
            Pull::Frame(frame) => frame,
            Pull::NotReady => {
                crate::perf::NOT_READY.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                self.due = now + NOT_READY;
                return None;
            }
            Pull::Ended | Pull::Broken => {
                self.spent = true;
                return None;
            }
        };
        let animation = self.picture.animation.as_ref()?;
        let delay = animation
            .delays
            .get(self.index)
            .copied()
            .unwrap_or(100)
            .max(20);
        self.index += 1;
        // From when it was due, so the pace holds; from now after a stall.
        self.due = (due + Duration::from_millis(u64::from(delay))).max(now);
        Some(frame)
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

/// Whether moving pictures play, as Messages' Animate choice and the
/// window's focus say, and not while nobody is using BACKCORD, whatever
/// Animate says (`crate::away`); while they don't, each shows its first
/// frame and nothing asks for frames.
pub fn plays(app: &App) -> bool {
    if app.away.inactive || game_mode(app) {
        return false;
    }
    match app.layout.prefs.animate {
        crate::layout::Animate::Focused => app.shell.focused,
        crate::layout::Animate::Always => true,
        // Only a pointed message's, which its row turns on for itself
        // (`mp5_animate.rs`).
        crate::layout::Animate::Never | crate::layout::Animate::Pointed => false,
    }
}

/// Themes' Neon icons and text at its default strength.
pub const NEON_ICONS: u8 = 60;

/// How strong the neon glow of the account card's and the call bar's
/// icons and text is, 0 while Themes' Neon icons and text is off.
pub fn neon(prefs: &crate::layout::Prefs) -> u8 {
    if prefs.neon_icons.unwrap_or(false) {
        prefs.neon_icons_glow.unwrap_or(NEON_ICONS).min(100)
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
/// window is in front, even with nobody using it, unless Animate is Never
/// (or Game Mode, which only holds a window that isn't in front).
pub fn flames_move(app: &App) -> bool {
    app.shell.focused
        && !game_mode(app)
        && app.layout.prefs.animate != crate::layout::Animate::Never
}

/// Whether Game Mode holds BACKCORD back, as Phoenix's does: it's on (as
/// it is unless turned off), this account shows a game it plays, which
/// BACKCORD found running or a game's Rich Presence set, and the window
/// isn't in front. Moving pictures then hold still and what redraws on a
/// timer does a few times a second (`widgets::paced`).
pub fn game_mode(app: &App) -> bool {
    app.layout.prefs.game_mode.unwrap_or(true)
        && !app.shell.focused
        && app.client.state().discord_playing.is_some()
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
    /// Whether its moving avatar and decoration play: its row or card is
    /// pointed at, as Discord's play them.
    pub play: bool,
    /// The presence dot, the ring's colour, and where the dot goes.
    pub dot: Option<(Presence, u32, Point)>,
    /// Round whatever the roundness of avatars says.
    pub round: bool,
    /// The speaking ring, top and foot colours: over the picture's edge
    /// and under its decoration, as Discord's.
    pub ring: Option<(iced::Color, iced::Color)>,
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
            play: false,
            dot: None,
            round: false,
            ring: None,
        }
    }

    /// The speaking ring, over the picture's edge, under the decoration.
    pub fn ring(self, ring: Option<(iced::Color, iced::Color)>) -> Self {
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
        Self { dot, ..self }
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

/// A copy of a core picture at another size: the picture, the size, and
/// whether it's cut to cover the size (else stretched to it).
pub type FitKey = (usize, u32, u32, bool);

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
    jobs: std::sync::mpsc::Sender<(FitKey, Arc<Picture>)>,
    /// Copies made, by what they copy, with the picture so a copy of a
    /// picture the core let go of goes too.
    done: HashMap<FitKey, (Weak<Picture>, Handle)>,
    /// Asked for and not back yet.
    asked: std::collections::HashSet<FitKey>,
    /// What the view being built shows.
    shown: std::collections::HashSet<FitKey>,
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
        let (jobs, queue) = std::sync::mpsc::channel::<(FitKey, Arc<Picture>)>();
        let (made, copies) = iced::futures::channel::mpsc::unbounded();
        let spawned = std::thread::Builder::new()
            .name("fitter".into())
            .spawn(move || {
                while let Ok((key, picture)) = queue.recv() {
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
                if self.asked.insert(key) {
                    self.jobs.send((key, picture.clone())).ok();
                }
                self.stand_in(picture, width, height, cover)?
            }
        };
        self.drew(picture, cover, &handle);
        Some(handle)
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
    /// spoiler's blur doesn't stand in for the picture.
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
        (alike && from_width * 2 >= width && from_height * 2 >= height).then(|| handle.clone())
    }

    /// A copy came. One of a picture the core let go of meanwhile, or that
    /// the next view doesn't show, goes then.
    pub fn made(&mut self, fitted: Fitted) {
        self.asked.remove(&fitted.key);
        self.done
            .insert(fitted.key, (fitted.picture, fitted.handle));
    }

    /// The window went: every copy goes, and those asked for go as they
    /// come, at the next view's end.
    pub fn forget(&mut self) {
        self.done.clear();
        self.asked.clear();
        self.shown.clear();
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
            .iter()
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

    /// Whether a copy of `picture` was asked for and hasn't come.
    #[cfg(test)]
    pub fn asked_for(&self, picture: &Arc<Picture>) -> bool {
        let at = Arc::as_ptr(picture) as usize;
        self.asked.iter().any(|key| key.0 == at)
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
        self.shown.clear();
    }

    /// A view was built: copies it didn't show, and those of pictures the
    /// core let go of, go; what it drew stands in for the next view.
    pub fn end(&mut self) {
        let shown = &self.shown;
        self.done
            .retain(|key, (picture, _)| shown.contains(key) && picture.strong_count() > 0);
        self.last = std::mem::take(&mut self.drawn);
    }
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
        self.pictures.at_scale(self.scale);
        Some(
            self.pictures
                .scaled
                .borrow_mut()
                .entry((width, height, cover))
                .or_default()
                .get(picture, |picture| {
                    let start = std::time::Instant::now();
                    let pixels = fitted(
                        &picture.rgba,
                        (picture.width, picture.height),
                        (width, height),
                        cover,
                    );
                    crate::perf::fitted_in_view(start.elapsed());
                    Handle::from_rgba(width, height, pixels)
                }),
        )
    }

    /// Keeps `picture`'s copy at `width` by `height` through the view being
    /// built though it doesn't draw it, and has it made if it isn't: for a
    /// list whose filter hides what it will show again, which then shows
    /// the copy at once rather than its ground until a copy comes. A small
    /// picture's copies, made in the view, stay with it anyway.
    pub fn keep_fitted(self, picture: &Arc<Picture>, width: u32, height: u32, cover: bool) {
        let own_size = picture.width == width && picture.height == height;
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
        if !self.plays {
            return None;
        }
        let picture = self.state.pictures.get(url)?;
        picture.animation.as_ref()?;
        let square = Size::new(side as f32, side as f32);
        let still = self.fit(picture, side, side, false);
        Some(
            players
                .animated(picture, square, Rectangle::with_size(square), false)
                .still(still),
        )
    }

    /// A moving picture at `url`, once it has come and while pictures play
    /// ([`pictures::plays`]), as an `Animated` drawn
    /// at `at` within a layout of `size`; it shows nothing until its first
    /// frame unless given a still.
    pub fn moving(self, url: &str, size: Size, at: Rectangle, cover: bool) -> Option<Animated<'a>> {
        if !self.plays {
            return None;
        }
        let picture = self.state.pictures.get(url)?;
        picture.animation.as_ref()?;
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
            // The theme's live green for online, its idle and do not
            // disturb colours and faint for offline; the marks go when the
            // theme changes.
            Mark::Dot(presence, ring) => {
                let theme = self.look.theme;
                paint::status_dot(
                    presence,
                    ring,
                    [theme.live, theme.idle, theme.dnd, theme.faint].map(crate::theme::rgb),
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

    /// An emoji's picture at `size`, for the menu's quick reactions and
    /// tooltips: made once, kept with the client's marks.
    pub fn emoji_picture(self, key: &'static str, size: u32) -> Option<Handle> {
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
    /// tint; `opacity` fades both.
    pub fn avatar(
        self,
        url: Option<&str>,
        name: &str,
        size: f32,
        radius: f32,
        opacity: f32,
    ) -> Element<'a, Message> {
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
            round,
            ring,
        } = face;
        // Under a decoration, drawn for a round avatar, it stays round
        // whatever the roundness of avatars says.
        let radius = if decoration.is_some() || round {
            backcord_iced_kit::renderer::ALWAYS_ROUND
        } else {
            size / 2.0
        };
        let square = Size::new(size, size);
        // A moving avatar plays while pointed at, its still showing until
        // its first frame.
        let moving = play
            .then(|| url.and_then(backcord_core::chat::moving_banner))
            .flatten()
            .and_then(|moving| self.moving(&moving, square, Rectangle::with_size(square), true));
        let mut layers = match moving {
            Some(moving) => {
                let pixels = (size * self.scale).round() as u32;
                let still = url.and_then(|url| self.avatar_picture(url, pixels));
                stack![
                    moving
                        .forever()
                        .radius(radius)
                        .opacity(opacity)
                        .still(still)
                ]
            }
            None => {
                stack![self.avatar_tinted(url, name, key.unwrap_or(name), size, radius, opacity)]
            }
        };
        if let Some((top, bottom)) = ring {
            let ring = backcord_iced_kit::tile::Ring::new(2.0, size / 2.0, Some((top, bottom)));
            layers = layers.push(iced::widget::container(ring).width(size).height(size));
        }
        if let Some(decoration) = decoration {
            let side = (size * 1.2).round();
            let inset = -(side - size) / 2.0;
            let at = Rectangle::new(Point::new(inset, inset), Size::new(side, side));
            let moving = play
                .then(|| self.moving(&looks::animated_url(decoration), square, at, false))
                .flatten();
            if let Some(moving) = moving {
                // Looped, as Discord's client loops a decoration, with its
                // still until the first frame: a large one's comes from a
                // thread of its own, and the decoration would blink out.
                let still = self.picture(decoration, side as u32, side as u32, false);
                layers = layers.push(moving.forever().still(still).opacity(opacity));
            } else if let Some(still) = self.picture(decoration, side as u32, side as u32, false) {
                layers = layers.push(Pic::new(still, square).at(at).opacity(opacity));
            }
        }
        if let Some((presence, ring, at)) = dot
            && let Some(dot) = self.mark(Mark::Dot(presence, ring))
        {
            // The phone stands 5 px taller than the dot.
            let tall = if presence == Presence::Mobile {
                5.0
            } else {
                0.0
            };
            let at = Rectangle::new(Point::new(at.x, at.y - tall), Size::new(16.0, 16.0 + tall));
            layers = layers.push(Pic::new(dot, square).at(at));
        }
        layers.width(size).height(size).into()
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::Instant};

    use super::Player;

    /// hello.gif decoded small enough to play here, not on a thread of its
    /// own, each frame due `delay` ms after the last, looping for ever.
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
            let due = player.due().unwrap();
            if player.next_frame(due).is_some() {
                shown += 1;
            }
            assert!(started.elapsed() < std::time::Duration::from_secs(20));
        }
        assert!(player.reel().is_none());
    }

    #[test]
    fn a_large_moving_picture_plays_from_its_thread_at_the_size_drawn() {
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
        // Its frames come from a thread of their own, which finds no file
        // and ends: the player stops asking as soon as it sees that.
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
