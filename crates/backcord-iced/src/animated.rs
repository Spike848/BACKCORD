//! A moving picture drawn one to one ([`Animated`]): on each of the
//! window's redraws while it's in view, the frame of the core's picture
//! that has fallen due, from its [`Player`].

use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};

use backcord_core::chat::Picture as CorePicture;
use iced::{
    Element, Length, Point, Rectangle, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget, image::Handle, layout, mouse, renderer, widget::Tree,
    },
    window,
};

use crate::{
    pictures::{Player, ReelFrames, SMALL_ROOM, budget, decode_spent, shared},
    widgets::{Renderer, draw_picture},
};

/// The most bytes of reels [`Players`] keeps of moving pictures no longer
/// shown, to play again without decoding when they show again: a pointer
/// going back over a Shop's card.
pub const REELS_BYTES: usize = 16 * 1024 * 1024;

/// How often the budget over all moving pictures is looked at again.
const BALANCE: Duration = Duration::from_secs(1);
/// Past this many moving pictures the frames that fall due close together
/// show in one redraw ([`Players::together`]), and past [`MANY`] those a
/// little further apart do.
const FEW: usize = 3;
const MANY: usize = 12;

/// A moving picture on screen: its decoder, made on the first redraw that
/// finds it in view, and the frame showing.
pub struct Playing {
    player: Option<Player>,
    frame: Option<Handle>,
    /// The picture's own first frame, for one with no still to show until
    /// its player has a frame.
    first: Option<Handle>,
}

/// A moving picture by its core picture and the size in the display's
/// pixels its frames are made at.
pub type PlayKey = (usize, u32, u32);

/// Moving pictures playing, one player for each picture and size however
/// many places show it, and those the view being built shows: the others'
/// players go as each view ends.
#[derive(Default)]
pub struct Players {
    playing: RefCell<HashMap<PlayKey, Playing>>,
    shown: RefCell<HashSet<PlayKey>>,
    /// The display's pixels for each unit pictures are laid out in, as
    /// [`Self::at_scale`] last heard; 0 before.
    scale: Cell<f32>,
    /// While set, the moving pictures made play thriftily
    /// ([`Player::thrifty`]) with this gap between frames.
    thrift: Cell<Option<Duration>>,
    /// A view asked for thrift: the reels stay through it.
    thrift_asked: Cell<bool>,
    /// Reels of thrifty players no longer shown, the oldest first, with
    /// their pictures, which they hold so no other takes their address.
    reels: RefCell<Reels>,
    /// One frame in how many the small pictures show ([`budget`]); 0 before
    /// the first.
    every: Cell<usize>,
    /// When the budget was last looked at, and the decoding done by then.
    balanced: Cell<Option<(Instant, u64)>>,
    /// What frames due close together are counted from.
    began: Cell<Option<Instant>>,
    /// The moving pictures made now lie under a screen over the whole
    /// window ([`Self::cover`]).
    covered: Cell<bool>,
    /// The main view is being built; what's made outside it is another
    /// window's, kept through the next main view.
    viewing: Cell<bool>,
    elsewhere: RefCell<HashSet<PlayKey>>,
}

/// Whole passes of moving pictures' frames ([`ReelFrames`]) kept after
/// their players went, by picture and size, at most [`REELS_BYTES`].
#[derive(Default)]
struct Reels {
    kept: Vec<(PlayKey, Arc<CorePicture>, ReelFrames)>,
    bytes: usize,
}

impl Reels {
    fn size(reel: &ReelFrames) -> usize {
        reel.iter()
            .map(|(frame, _)| match frame {
                Handle::Rgba { pixels, .. } => pixels.len(),
                _ => 0,
            })
            .sum()
    }

    fn keep(&mut self, key: PlayKey, picture: Arc<CorePicture>, reel: ReelFrames) {
        self.kept.retain(|(kept, _, _)| *kept != key);
        self.kept.push((key, picture, reel));
        self.bytes = self.kept.iter().map(|(_, _, reel)| Self::size(reel)).sum();
        while self.bytes > REELS_BYTES && !self.kept.is_empty() {
            let (_, _, reel) = self.kept.remove(0);
            self.bytes -= Self::size(&reel);
        }
    }

    /// The reel of `picture` at `key`'s size, taken out to play.
    fn take(&mut self, key: PlayKey, picture: &Arc<CorePicture>) -> Option<ReelFrames> {
        let at = self
            .kept
            .iter()
            .position(|(kept, held, _)| *kept == key && Arc::ptr_eq(held, picture))?;
        let (_, _, reel) = self.kept.remove(at);
        self.bytes -= Self::size(&reel);
        Some(reel)
    }

    fn clear(&mut self) {
        self.kept.clear();
        self.bytes = 0;
    }
}

/// Moving pictures made while it lives play thriftily ([`Players::thrifty`]).
pub struct Thrifty<'a> {
    players: &'a Players,
    was: Option<Duration>,
}

impl Drop for Thrifty<'_> {
    fn drop(&mut self) {
        self.players.thrift.set(self.was);
    }
}

impl Players {
    /// A view begins: what it shows is noted afresh.
    pub fn begin(&self) {
        self.shown.borrow_mut().clear();
        self.thrift_asked.set(false);
        self.viewing.set(true);
    }

    /// Until the guard drops, the moving pictures made show a frame at most
    /// every `gap` and replay their frames rather than decode them again
    /// ([`Player::thrifty`]); and the reels of those no longer shown stay,
    /// up to [`REELS_BYTES`], through each view that asks for thrift, to
    /// play at once when they show again. A view that doesn't lets them go.
    pub fn thrifty(&self, gap: Duration) -> Thrifty<'_> {
        self.thrift_asked.set(true);
        Thrifty {
            players: self,
            was: self.thrift.replace(Some(gap)),
        }
    }

    /// The moving pictures made from now on are `covered` by a screen over
    /// the whole window: each keeps the frame it was at and asks for none,
    /// unless it also shows somewhere that isn't.
    pub fn cover(&self, covered: bool) {
        self.covered.set(covered);
    }

    /// Once a second, how many frames the small pictures leave out, by what
    /// all of them decode and keep; every one's, in Game Mode.
    fn balance(&self, now: Instant) {
        let spent = decode_spent();
        let Some((at, before)) = self.balanced.get() else {
            self.balanced.set(Some((now, spent)));
            return;
        };
        let took = now.saturating_duration_since(at);
        if took < BALANCE {
            return;
        }
        self.balanced.set(Some((now, spent)));
        // Microseconds over milliseconds: milliseconds a second.
        let decoding =
            spent.saturating_sub(before) / (took.as_millis() as u64).max(1) / budget::share();
        let mut playing = self.playing.borrow_mut();
        let bytes: usize = playing
            .values()
            .filter_map(|entry| entry.player.as_ref())
            .map(Player::small_pass)
            .sum();
        let game = backcord_iced_kit::widgets::game_mode();
        let every = budget::every(self.every.get().max(1), bytes, SMALL_ROOM, decoding, game);
        self.every.set(every);
        for player in playing
            .values_mut()
            .filter_map(|entry| entry.player.as_mut())
        {
            player.show_every(if game || player.small() { every } else { 1 });
        }
    }

    /// `player` joins those `playing`: where its frames and theirs are more
    /// than the budget has room for, all the small ones leave out as many.
    fn join(&self, playing: &mut HashMap<PlayKey, Playing>, player: &mut Player) {
        if !player.small() {
            return;
        }
        let others = playing.values().filter_map(|entry| entry.player.as_ref());
        let bytes = others.map(Player::small_pass).sum::<usize>() + player.small_pass();
        let before = self.every.get().max(1);
        let every = before.max(budget::for_bytes(bytes, SMALL_ROOM));
        if every > before {
            self.every.set(every);
            for other in playing
                .values_mut()
                .filter_map(|entry| entry.player.as_mut())
                .filter(|other| other.small())
            {
                other.show_every(every);
            }
        }
        player.show_every(every);
    }

    /// When a frame `due` then is asked for, with `count` pictures playing:
    /// with several, at the next of the moments they share, a few
    /// milliseconds apart, so the frames due between two of them cost one
    /// redraw. Each keeps its own pace all the same.
    fn together(&self, due: Instant, count: usize) -> Instant {
        if count <= FEW {
            return due;
        }
        let apart: u128 = if count <= MANY { 8_000_000 } else { 16_000_000 };
        let began = self.began.get().unwrap_or_else(|| {
            self.began.set(Some(due));
            due
        });
        let over = due.saturating_duration_since(began).as_nanos() % apart;
        if over == 0 {
            due
        } else {
            due + Duration::from_nanos((apart - over) as u64)
        }
    }

    /// Pictures made from now on are drawn at `scale` pixels a unit (the
    /// display's scale and the zoom), so their frames are as sharp as a
    /// still's copy.
    pub fn at_scale(&self, scale: f32) {
        self.scale.set(scale);
    }

    /// `picture` playing in the view being built, drawn at `at` within a
    /// layout of `size`. Its player starts on the first redraw that finds
    /// it in view.
    pub fn animated(
        &self,
        picture: &Arc<CorePicture>,
        size: Size,
        at: Rectangle,
        cover: bool,
    ) -> Animated<'_> {
        let mut animated = Animated::new(picture.clone(), size, at, cover, self);
        animated.pixels = frame_size(
            (picture.width, picture.height),
            animated.pixels,
            self.scale.get(),
        );
        if let Some(gap) = self.thrift.get() {
            animated.thrift = Some((gap, &self.reels));
        }
        animated.covered = self.covered.get();
        self.shown.borrow_mut().insert(animated.key());
        if !self.viewing.get() {
            self.elsewhere.borrow_mut().insert(animated.key());
        }
        animated
    }

    /// Keeps `picture`'s players, each at the frame it's showing, through
    /// a view that shows the picture but not them: the picture viewer
    /// zoomed in, which draws its still, and which zooming back out shows
    /// playing again at once.
    pub fn keep(&self, picture: &Arc<CorePicture>) {
        let at = Arc::as_ptr(picture) as usize;
        let playing = self.playing.borrow();
        self.shown
            .borrow_mut()
            .extend(playing.keys().filter(|key| key.0 == at));
    }

    /// The frame `picture` was showing as the last view ended, the largest
    /// of its players': once it plays no more it stands in for its still
    /// until that's made. Players go as the view that stops them ends.
    pub fn frame_of(&self, picture: &Arc<CorePicture>) -> Option<Handle> {
        let at = Arc::as_ptr(picture) as usize;
        let playing = self.playing.borrow();
        // A player holds its picture, so its address is no other's.
        let (_, frame) = playing
            .iter()
            .filter(|(key, entry)| key.0 == at && entry.player.is_some())
            .filter_map(|(key, entry)| Some((key.1, entry.frame.as_ref()?)))
            .max_by_key(|(width, _)| *width)?;
        Some(frame.clone())
    }

    /// A view was built: the players of what it didn't show go. A picture
    /// it shows at a new size (the window zoomed or resized) keeps the
    /// frame it was at, stretched, until its player at that size has one,
    /// so its place never goes bare meanwhile.
    pub fn end(&self) {
        self.viewing.set(false);
        let elsewhere = self.elsewhere.take();
        let shown = self.shown.borrow();
        let mut playing = self.playing.borrow_mut();
        let mut left = Vec::new();
        let mut reels = self.reels.borrow_mut();
        let thrift = self.thrift_asked.get();
        playing.retain(|key, entry| {
            let keep = shown.contains(key) || elsewhere.contains(key);
            if !keep && let Some(frame) = entry.frame.take() {
                left.push((key.0, frame));
            }
            if !keep
                && thrift
                && let Some(player) = &entry.player
                && let Some(reel) = player.reel()
            {
                reels.keep(*key, player.picture().clone(), reel);
            }
            keep
        });
        if !thrift {
            reels.clear();
        }
        // The picture is the one that went: its player held it until now,
        // so no other picture can have its address.
        for (picture, frame) in left {
            for key in shown.iter().filter(|key| key.0 == picture) {
                playing.entry(*key).or_insert_with(|| Playing {
                    player: None,
                    frame: Some(frame.clone()),
                    first: None,
                });
            }
        }
    }

    /// Every player goes.
    pub fn clear(&self) {
        self.playing.borrow_mut().clear();
        self.shown.borrow_mut().clear();
        self.reels.borrow_mut().clear();
    }

    /// The bytes of reels kept for pictures no longer shown.
    #[cfg(test)]
    pub fn reels_bytes(&self) -> usize {
        self.reels.borrow().bytes
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.playing.borrow().is_empty()
    }

    /// The moving pictures, by picture and size, the last view showed.
    #[cfg(test)]
    pub fn shown(&self) -> Vec<PlayKey> {
        self.shown.borrow().iter().copied().collect()
    }

    /// The pictures and sizes playing.
    #[cfg(test)]
    pub fn keys(&self) -> Vec<PlayKey> {
        self.playing.borrow().keys().copied().collect()
    }
}

/// The size in pixels to make a picture's frames at, shown at `shown` units
/// of `scale` pixels each: those pixels, when it has them; its own, when
/// it falls short of them but has its place's shape, which the renderer
/// then stretches once; else `shown`. Never enlarged here.
fn frame_size(picture: (u32, u32), shown: (u32, u32), scale: f32) -> (u32, u32) {
    if scale <= 1.0 {
        return shown;
    }
    let pixels = |side: u32| (side as f32 * scale).round() as u32;
    let wanted = (pixels(shown.0), pixels(shown.1));
    if picture.0.abs_diff(wanted.0) <= 2 && picture.1.abs_diff(wanted.1) <= 2 {
        picture
    } else if picture.0 >= wanted.0 && picture.1 >= wanted.1 {
        wanted
    } else if picture.0 >= shown.0 && picture.1 >= shown.1 && same_shape(picture, shown) {
        picture
    } else {
        shown
    }
}

/// Whether two sizes have one shape, up to a pixel's rounding.
pub(crate) fn same_shape(one: (u32, u32), other: (u32, u32)) -> bool {
    let across = u64::from(one.0) * u64::from(other.1);
    let down = u64::from(one.1) * u64::from(other.0);
    across.abs_diff(down) <= u64::from(one.0.max(one.1).max(other.0).max(other.1))
}

/// A moving picture: on each of the window's redraws while it's in view, it
/// shows the frame that has fallen due (fitted to the size it's drawn at)
/// and asks for a redraw when the next will. Every moving picture asks the
/// same window, so frames due together cost one repaint.
pub struct Animated<'a> {
    picture: Arc<CorePicture>,
    size: Size,
    at: Rectangle,
    /// The size its frames are made at.
    pixels: (u32, u32),
    cover: bool,
    radius: [f32; 4],
    opacity: f32,
    /// What shows until the first frame.
    still: Option<Handle>,
    /// It loops whatever count of plays the picture names.
    forever: bool,
    players: &'a Players,
    /// It lies under a screen over the whole window, and rests.
    covered: bool,
    /// It plays thriftily, with this gap, its reel kept in these.
    thrift: Option<(Duration, &'a RefCell<Reels>)>,
}

impl<'a> Animated<'a> {
    pub fn new(
        picture: Arc<CorePicture>,
        size: Size,
        at: Rectangle,
        cover: bool,
        players: &'a Players,
    ) -> Self {
        Self {
            picture,
            size,
            at,
            pixels: (at.width as u32, at.height as u32),
            cover,
            radius: [0.0; 4],
            opacity: 1.0,
            still: None,
            forever: false,
            players,
            covered: false,
            thrift: None,
        }
    }

    /// Loops whatever count of plays the picture names.
    pub fn forever(mut self) -> Self {
        self.forever = true;
        self
    }

    pub fn key(&self) -> PlayKey {
        (
            Arc::as_ptr(&self.picture) as usize,
            self.pixels.0,
            self.pixels.1,
        )
    }

    pub fn radius(mut self, radius: f32) -> Self {
        self.radius = [radius; 4];
        self
    }

    pub fn radius_each(mut self, radius: [f32; 4]) -> Self {
        self.radius = radius;
        self
    }

    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity;
        self
    }

    pub fn still(mut self, still: Option<Handle>) -> Self {
        self.still = still;
        self
    }

    /// The frame showing; until there is one the still, or the picture's
    /// own first frame.
    pub fn frame(&self) -> Option<Handle> {
        let playing = self.players.playing.borrow();
        let entry = playing.get(&self.key());
        entry
            .and_then(|entry| entry.frame.clone())
            .or_else(|| self.still.clone())
            .or_else(|| entry.and_then(|entry| entry.first.clone()))
    }
}

impl<M> Widget<M, Theme, Renderer> for Animated<'_> {
    fn size(&self) -> Size<Length> {
        Size::new(
            Length::Fixed(self.size.width),
            Length::Fixed(self.size.height),
        )
    }

    fn layout(
        &mut self,
        _tree: &mut Tree,
        _renderer: &Renderer,
        _limits: &layout::Limits,
    ) -> layout::Node {
        layout::Node::new(self.size)
    }

    fn update(
        &mut self,
        _tree: &mut Tree,
        event: &iced::Event,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        let iced::Event::Window(window::Event::RedrawRequested(now)) = event else {
            return;
        };
        if let Some(due) = self.step(layout.position(), viewport, *now) {
            shell.request_redraw_at(due);
        }
    }

    fn draw(
        &self,
        _tree: &Tree,
        renderer: &mut Renderer,
        _theme: &Theme,
        _style: &renderer::Style,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _viewport: &Rectangle,
    ) {
        self.paint(renderer, layout.position());
    }
}

/// In a piece of text, over a custom emoji's span.
impl crate::piece::Moving for Animated<'_> {
    fn redraw(&self, at: Point, viewport: &Rectangle, now: Instant) -> Option<Instant> {
        self.step(at, viewport, now)
    }

    fn draw(&self, renderer: &mut Renderer, at: Point) {
        self.paint(renderer, at);
    }
}

impl Animated<'_> {
    /// A redraw at `now`, laid out at `origin`: the frame that fell due is
    /// made, and when the next falls due is said. One out of `viewport`, or
    /// covered, makes nothing and asks for nothing.
    fn step(&self, origin: Point, viewport: &Rectangle, now: Instant) -> Option<Instant> {
        // Rows built in the margin around the viewport don't play.
        let bounds = self.at + Vector::new(origin.x, origin.y);
        if self.covered || !bounds.intersects(viewport) {
            return None;
        }
        self.players.balance(now);
        let key = self.key();
        let mut playing = self.players.playing.borrow_mut();
        let made = playing
            .get(&key)
            .is_some_and(|entry| entry.player.is_some());
        if !made {
            let to = self.pixels;
            let player = match self.thrift {
                Some((gap, reels)) => {
                    let reel = reels.borrow_mut().take(key, &self.picture);
                    match reel {
                        Some(reel) => Player::reeled(&self.picture, to, reel),
                        None => Player::drawn(&self.picture, to, self.cover),
                    }?
                    .thrifty(gap)
                }
                None => Player::drawn(&self.picture, to, self.cover)?,
            };
            let mut player = if self.forever {
                player.forever()
            } else {
                player
            };
            self.players.join(&mut playing, &mut player);
            let entry = playing.entry(key).or_insert(Playing {
                player: None,
                frame: None,
                first: None,
            });
            entry.player = Some(player);
            // Its frames come from another thread: its place isn't bare
            // until the first does.
            let place = (self.at.width as u32, self.at.height as u32);
            if entry.frame.is_none()
                && self.still.is_none()
                && same_shape((self.picture.width, self.picture.height), place)
            {
                entry.first = Some(shared(&self.picture));
            }
        }
        let count = playing.len();
        let entry = playing.get_mut(&key)?;
        let player = entry.player.as_mut()?;
        if let Some(due) = player.due()
            && due <= now + Duration::from_millis(4)
            && let Some(frame) = player.next_frame(due.max(now))
        {
            // In the renderer's order and fitted to the size drawn already,
            // so it's copied in one to one.
            entry.frame = Some(frame);
            entry.first = None;
        }
        player.due().map(|due| self.players.together(due, count))
    }

    /// The frame showing, or the still until there is one, laid out at
    /// `origin`.
    fn paint(&self, renderer: &mut Renderer, origin: Point) {
        let bounds = self.at + Vector::new(origin.x, origin.y);
        if let Some(frame) = self.frame() {
            draw_picture(renderer, &frame, bounds, self.radius, self.opacity);
        }
    }
}

impl<'a, M: 'a> From<Animated<'a>> for Element<'a, M> {
    fn from(animated: Animated<'a>) -> Self {
        Element::new(animated)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The process's CPU time so far, in milliseconds, every thread's.
    fn cpu_ms() -> u64 {
        let stat = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
        let fields: Vec<&str> = stat
            .rsplit_once(')')
            .map(|(_, rest)| rest.split_whitespace().collect())
            .unwrap_or_default();
        // utime and stime, the 14th and 15th fields, in clock ticks of 10 ms.
        let ticks = |at: usize| fields.get(at).and_then(|tick| tick.parse::<u64>().ok());
        (ticks(11).unwrap_or(0) + ticks(12).unwrap_or(0)) * 10
    }

    /// Measures a pointed card's preview and the open details' playing as
    /// the window plays them, for `seconds`: redraws a second (frames due
    /// together cost one) and the CPU taken, decoding threads and all.
    /// `cargo test -p backcord-iced --lib measure_shop_previews -- --ignored --nocapture`
    #[test]
    #[ignore = "a measurement, which takes 20 seconds"]
    fn measure_shop_previews() {
        let gif = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testing/fixtures/gifs/hello.gif"
        );
        let mut picture =
            backcord_core::chat::decode_picture_at(std::path::Path::new(gif), 256, 256)
                .expect("decoded");
        // A decoration's APNG, at 50 frames a second, as many are.
        let animation = picture.animation.as_mut().unwrap();
        animation.delays.iter_mut().for_each(|delay| *delay = 20);
        animation.plays = 0;
        let picture = Arc::new(picture);
        let viewport = Rectangle::new(Point::ORIGIN, Size::new(1000.0, 1000.0));
        let seconds = 10;
        let run = |thrifty: bool| {
            let players = Players::default();
            // A card's decoration (86 px) and the details' (144 px).
            let sizes = [86.0, 144.0];
            players.begin();
            let shown: Vec<Animated<'_>> = {
                let _thrift = thrifty.then(|| players.thrifty(Duration::from_millis(33)));
                sizes
                    .iter()
                    .map(|side| {
                        let size = Size::new(*side, *side);
                        players
                            .animated(&picture, size, Rectangle::with_size(size), false)
                            .forever()
                    })
                    .collect()
            };
            players.end();
            let cpu = cpu_ms();
            let start = Instant::now();
            let mut redraws = 0u32;
            while start.elapsed() < Duration::from_secs(seconds) {
                let now = Instant::now();
                redraws += 1;
                let next = shown
                    .iter()
                    .filter_map(|animated| animated.step(Point::ORIGIN, &viewport, now))
                    .min()
                    .unwrap_or(now + Duration::from_millis(100));
                std::thread::sleep(next.saturating_duration_since(Instant::now()));
            }
            (
                f64::from(redraws) / seconds as f64,
                (cpu_ms() - cpu) as f64 / seconds as f64 / 10.0,
            )
        };
        let (before_redraws, before_cpu) = run(false);
        let (after_redraws, after_cpu) = run(true);
        println!(
            "shop previews: before {before_redraws:.1} redraws/s, {before_cpu:.2}% of a core; \
             after {after_redraws:.1} redraws/s, {after_cpu:.2}% of a core"
        );
        assert!(after_redraws <= 31.0);
    }

    /// An APNG as large as a Discord profile effect's layer, 450 by 880,
    /// of `frames` frames at 12 a second, each its own, decoded to fit
    /// `width` by `height`.
    fn effect_layer(frames: u8, width: u32, height: u32) -> Arc<CorePicture> {
        let (w, h) = (450u32, 880u32);
        let mut data = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut data, w, h);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_animated(u32::from(frames), 0).unwrap();
            let mut writer = encoder.write_header().unwrap();
            for frame in 0..frames {
                writer.set_frame_delay(83, 1000).unwrap();
                let pixels: Vec<u8> = (0..w * h)
                    .flat_map(|at| {
                        let x = (at % w) as u8;
                        [x.wrapping_add(frame * 4), (at / w) as u8, frame, 200]
                    })
                    .collect();
                writer.write_image_data(&pixels).unwrap();
            }
            writer.finish().unwrap();
        }
        Arc::new(backcord_core::chat::decode_picture(&data, width, height).expect("decoded"))
    }

    /// Measures a profile effect's preview in the Shop's details (two
    /// layers, 102 by 200) for `seconds`: as a profile card plays an
    /// effect (decoded at 340 by 680, every frame decoded each pass) and as
    /// the Shop does (decoded at 230 by 450, thrifty, later passes from the
    /// reel); redraws a second and the CPU taken, decoding threads and all.
    /// `cargo test -p backcord-iced --lib measure_shop_effect_preview -- --ignored --nocapture`
    #[test]
    #[ignore = "a measurement, which takes 20 seconds"]
    fn measure_shop_effect_preview() {
        let viewport = Rectangle::new(Point::ORIGIN, Size::new(1000.0, 1000.0));
        let seconds = 10;
        let run = |decoded: (u32, u32), thrifty: bool| {
            let layers = [
                effect_layer(60, decoded.0, decoded.1),
                effect_layer(49, decoded.0, decoded.1),
            ];
            let players = Players::default();
            let size = Size::new(102.0, 200.0);
            players.begin();
            let shown: Vec<Animated<'_>> = {
                let _thrift = thrifty.then(|| players.thrifty(Duration::from_millis(33)));
                layers
                    .iter()
                    .map(|layer| {
                        players
                            .animated(layer, size, Rectangle::with_size(size), false)
                            .forever()
                    })
                    .collect()
            };
            players.end();
            let cpu = cpu_ms();
            let start = Instant::now();
            let mut redraws = 0u32;
            while start.elapsed() < Duration::from_secs(seconds) {
                let now = Instant::now();
                redraws += 1;
                let next = shown
                    .iter()
                    .filter_map(|animated| animated.step(Point::ORIGIN, &viewport, now))
                    .min()
                    .unwrap_or(now + Duration::from_millis(100));
                std::thread::sleep(next.saturating_duration_since(Instant::now()));
            }
            (
                f64::from(redraws) / seconds as f64,
                (cpu_ms() - cpu) as f64 / seconds as f64 / 10.0,
            )
        };
        let (card_redraws, card_cpu) = run((340, 680), false);
        let (shop_redraws, shop_cpu) = run((230, 450), true);
        println!(
            "effect preview: as a profile card plays it {card_redraws:.1} redraws/s, \
             {card_cpu:.2}% of a core; as the Shop does {shop_redraws:.1} redraws/s, \
             {shop_cpu:.2}% of a core"
        );
        assert!(shop_redraws <= 13.0, "12 frames a second, the two together");
    }

    /// In the Shop (a view that asks for thrift), a card's preview that
    /// stops showing as the pointer leaves keeps its reel, and plays from
    /// it when pointed at again, nothing decoded; a view without the Shop
    /// lets the reels go.
    #[test]
    fn a_thrifty_pictures_reel_outlives_its_player_while_the_shop_shows() {
        let gif = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testing/fixtures/gifs/hello.gif"
        );
        let picture = Arc::new(
            backcord_core::chat::decode_picture_at(std::path::Path::new(gif), 60, 45)
                .expect("decoded"),
        );
        let players = Players::default();
        let viewport = Rectangle::new(Point::ORIGIN, Size::new(1000.0, 1000.0));
        let size = Size::new(picture.width as f32, picture.height as f32);
        let gap = Duration::from_millis(33);
        let shown_frame = |key: &PlayKey| {
            players
                .playing
                .borrow()
                .get(key)
                .and_then(|entry| entry.frame.as_ref().map(Handle::id))
        };
        // Pointed at: it plays a whole pass.
        players.begin();
        let first = {
            let _thrifty = players.thrifty(gap);
            players.animated(&picture, size, Rectangle::with_size(size), false)
        };
        players.end();
        let reeled = |key: &PlayKey| {
            let playing = players.playing.borrow();
            let player = playing.get(key).and_then(|entry| entry.player.as_ref());
            player.is_some_and(|player| player.reel().is_some())
        };
        let mut now = Instant::now();
        let started = now;
        while !reeled(&first.key()) {
            now = first.step(Point::ORIGIN, &viewport, now).unwrap_or(now);
            assert!(started.elapsed() < Duration::from_secs(10), "a whole pass");
            std::thread::sleep(Duration::from_millis(1));
        }
        // The pointer leaves: the Shop still shows, its reel stays.
        players.begin();
        drop(players.thrifty(gap));
        players.end();
        assert!(players.is_empty(), "its player went");
        assert!(players.reels_bytes() > 0, "its reel stayed");
        // Pointed at again: its first frame is the reel's.
        let first_kept = players.reels.borrow().kept[0].2[0].0.id();
        players.begin();
        let again = {
            let _thrifty = players.thrifty(gap);
            players.animated(&picture, size, Rectangle::with_size(size), false)
        };
        players.end();
        let _ = again.step(Point::ORIGIN, &viewport, Instant::now());
        assert_eq!(shown_frame(&again.key()), Some(first_kept));
        assert_eq!(players.reels_bytes(), 0, "taken to play");
        // The Shop closes: whatever reels were kept go.
        players.begin();
        players.end();
        assert!(players.is_empty());
        assert_eq!(players.reels_bytes(), 0);
    }

    /// Frames that fall due close together share a redraw once several
    /// pictures play, none early and none by more than a few milliseconds.
    #[test]
    fn frames_due_close_together_share_a_redraw() {
        let players = Players::default();
        let ms = Duration::from_millis;
        let start = Instant::now();
        assert_eq!(players.together(start + ms(3), FEW), start + ms(3), "alone");
        assert_eq!(players.together(start, FEW + 1), start);
        let shared = players.together(start + ms(17), FEW + 1);
        assert_eq!(shared, start + ms(24));
        assert_eq!(players.together(start + ms(22), FEW + 1), shared);
        assert_eq!(players.together(start + ms(24), FEW + 1), shared);
        assert_eq!(players.together(start + ms(17), MANY + 1), start + ms(32));
    }

    /// A picture under a screen over the whole window asks for no frame, and
    /// goes on where it also shows over it.
    #[test]
    fn a_covered_picture_rests() {
        let gif = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testing/fixtures/gifs/hello.gif"
        );
        let picture = Arc::new(
            backcord_core::chat::decode_picture_at(std::path::Path::new(gif), 60, 45)
                .expect("decoded"),
        );
        let players = Players::default();
        let viewport = Rectangle::new(Point::ORIGIN, Size::new(1000.0, 1000.0));
        let size = Size::new(picture.width as f32, picture.height as f32);
        players.begin();
        players.cover(true);
        let under = players.animated(&picture, size, Rectangle::with_size(size), false);
        players.cover(false);
        let over = players.animated(&picture, size, Rectangle::with_size(size), false);
        players.end();
        let now = Instant::now();
        assert_eq!(under.step(Point::ORIGIN, &viewport, now), None);
        assert!(players.is_empty(), "nor decodes any");
        assert!(over.step(Point::ORIGIN, &viewport, now).is_some());
    }

    /// On a display of more pixels a unit, frames are made at them, as far
    /// as the picture has them, and never enlarged.
    #[test]
    fn frames_are_made_at_the_displays_pixels() {
        assert_eq!(frame_size((498, 280), (400, 225), 1.0), (400, 225));
        assert_eq!(frame_size((128, 128), (22, 22), 1.5), (33, 33));
        assert_eq!(frame_size((599, 338), (400, 225), 1.5), (599, 338));
        // Too few for them: its own, stretched once, or its place's.
        assert_eq!(frame_size((498, 280), (400, 225), 1.5), (498, 280));
        assert_eq!(frame_size((498, 280), (200, 200), 1.5), (200, 200));
        assert_eq!(frame_size((100, 100), (160, 160), 1.5), (160, 160));
    }

    /// One given no still shows its own first frame until its player's
    /// comes.
    #[test]
    fn a_moving_picture_without_a_still_never_shows_bare() {
        let gif = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testing/fixtures/gifs/hello.gif"
        );
        let picture = Arc::new(
            backcord_core::chat::decode_picture_at(std::path::Path::new(gif), 60, 45)
                .expect("decoded"),
        );
        let players = Players::default();
        let viewport = Rectangle::new(Point::ORIGIN, Size::new(1000.0, 1000.0));
        let size = Size::new(picture.width as f32, picture.height as f32);
        players.begin();
        let shown = players.animated(&picture, size, Rectangle::with_size(size), false);
        players.end();
        let _ = shown.step(Point::ORIGIN, &viewport, Instant::now());
        assert!(shown.frame().is_some());
    }

    /// Zoomed or resized, a moving picture drawn at a new size has a new
    /// player, whose first frame comes from another thread: until it
    /// comes, the frame the picture was at shows, so it never goes bare.
    #[test]
    fn a_moving_picture_at_a_new_size_shows_its_frame_until_its_player_has_one() {
        let gif = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testing/fixtures/gifs/hello.gif"
        );
        let picture = Arc::new(
            backcord_core::chat::decode_picture_at(std::path::Path::new(gif), 220, 165)
                .expect("decoded"),
        );
        let players = Players::default();
        let viewport = Rectangle::new(Point::ORIGIN, Size::new(1000.0, 1000.0));
        let at = |width: f32, height: f32| Rectangle::with_size(Size::new(width, height));
        let frame = |key: &PlayKey| {
            players
                .playing
                .borrow()
                .get(key)
                .and_then(|entry| entry.frame.as_ref().map(Handle::id))
        };
        players.begin();
        let first = players.animated(&picture, at(220.0, 165.0).size(), at(220.0, 165.0), false);
        players.end();
        let started = Instant::now();
        while frame(&first.key()).is_none() {
            let _ = first.step(Point::ORIGIN, &viewport, Instant::now());
            assert!(started.elapsed() < Duration::from_secs(2), "a frame came");
            std::thread::sleep(Duration::from_millis(5));
        }
        let shown = frame(&first.key());
        let stopped = players.frame_of(&picture);
        assert_eq!(stopped.as_ref().map(Handle::id), shown, "for its still");
        // A step of the zoom: drawn 231 by 173.
        players.begin();
        let zoomed = players.animated(&picture, at(231.0, 173.0).size(), at(231.0, 173.0), false);
        players.end();
        assert_eq!(frame(&zoomed.key()), shown, "the frame it was at");
        assert_eq!(players.keys(), [zoomed.key()], "its old player gone");
        // Its own player starts, and its first frame replaces that one.
        let started = Instant::now();
        while frame(&zoomed.key()) == shown {
            let _ = zoomed.step(Point::ORIGIN, &viewport, Instant::now());
            assert!(started.elapsed() < Duration::from_secs(2), "its own came");
            std::thread::sleep(Duration::from_millis(5));
        }
        // Kept through views that don't draw it, as the viewer zoomed in.
        let kept = frame(&zoomed.key());
        players.begin();
        players.keep(&picture);
        players.end();
        assert_eq!(frame(&zoomed.key()), kept);
    }
}
